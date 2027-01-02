"""Drives the real modeller window with a pointer and a keyboard, and nothing else.

What is on screen is read from the file `w3d --ui-map` writes, which is egui's
accessibility tree: roles, names, values and rectangles. It says where a control
is. Pressing it is still xdotool moving the pointer there and clicking, so a
control that is covered, disabled or dead fails here as it would for a person.

Needs Xvfb, openbox, xdotool and ImageMagick's `import`.
"""

import functools
import os
import subprocess
import time

from ui_hand import Hand

WIDTH, HEIGHT = 1600, 1000


class Refused(Exception):
    """The application did not do what was pressed."""


def step(name):
    """Files what a method presses under one kind of work, for the reckoning."""

    def named(method):
        @functools.wraps(method)
        def inner(self, *args, **kwargs):
            before, self.hand.step = self.hand.step, name
            try:
                return method(self, *args, **kwargs)
            finally:
                self.hand.step = before

        return inner

    return named


class Ui:
    def __init__(self, binary, workdir, document, display=":87", more=()):
        self.dir = os.path.abspath(workdir)
        os.makedirs(self.dir, exist_ok=True)
        self.map = os.path.join(self.dir, "ui.tsv")
        self.env = dict(os.environ, DISPLAY=display)
        self.actions = 0
        self.hand = Hand()
        self.window = None
        self.faceted = False
        self.children = []
        if os.path.exists(self.map):
            os.remove(self.map)
        self._start(["Xvfb", display, "-screen", "0", f"{WIDTH}x{HEIGHT}x24"])
        time.sleep(1)
        self._start(["openbox"])
        time.sleep(0.5)
        # `--save-as` names the file, so that Ctrl+S has somewhere to write: a
        # display with no desktop on it has no file dialogue to ask with.
        self.app = self._start([binary, "--ui-map", self.map, "--save-as", os.path.abspath(document), *more])
        self._until(lambda: os.path.exists(self.map), "a first frame", 120)
        window = self._x("search", "--sync", "--onlyvisible", "--name", "^3dworld$").split()[0]
        self._x("windowmove", window, "0", "0", "windowsize", window, str(WIDTH), str(HEIGHT))
        self._x("windowactivate", "--sync", window)
        self.frames(4)
        self.window = window

    def _start(self, argv):
        log = open(os.path.join(self.dir, os.path.basename(argv[0]) + ".log"), "w")
        child = subprocess.Popen(argv, env=self.env, stdout=log, stderr=log)
        self.children.append(child)
        return child

    def close(self):
        for child in reversed(self.children):
            child.terminate()
            child.wait()

    def _x(self, *args):
        if getattr(self, "window", None):
            self.hand.watch(args, self.widgets)
        return subprocess.run(
            # `--sync` waits for ever for what the window manager has missed.
            ["xdotool", *args], env=self.env, check=True, capture_output=True, text=True,
            timeout=30,
        ).stdout

    def _until(self, done, what, seconds=90):
        end = time.time() + seconds
        while not done():
            if getattr(self, "app", None) and self.app.poll() is not None:
                raise Refused(f"the application exited while waiting for {what}")
            if time.time() > end:
                raise Refused(f"timed out waiting for {what}; status: {self.status()}")
            time.sleep(0.01)

    # ---- reading ------------------------------------------------------

    def frames(self, n=3):
        """Waits for frames that saw what was done before now.

        One more than is asked for: what is on screen is written down once a
        frame is painted, and the next has by then been told what happened."""
        for _ in range(n + 1):
            was = os.stat(self.map).st_mtime_ns if os.path.exists(self.map) else 0
            self._until(
                lambda: os.path.exists(self.map) and os.stat(self.map).st_mtime_ns != was,
                "a frame",
            )

    def widgets(self):
        out = []
        for line in open(self.map, encoding="utf-8"):
            role, name, value, box = line.rstrip("\n").split("\t")
            out.append((role, name, value, tuple(map(float, box.split()))))
        return out

    def status(self):
        return self.widgets()[0][1] if os.path.exists(self.map) else ""

    def find(self, role, name):
        # The cards are drawn one after another, so what a press on the last of
        # them changed is on the first of them a frame later.
        for _ in range(12):
            for r, n, value, box in self.widgets():
                if r == role and n == name:
                    return value, box
            self.frames(1)
        raise Refused(f"no {role} called {name!r} on screen")

    # ---- acting -------------------------------------------------------

    def _move(self, x, y):
        self._x("mousemove", "--window", self.window, str(round(x)), str(round(y)))

    def click_at(self, x, y, *hold):
        self.actions += 1
        # The application wants to see the pointer arrive before it is pressed.
        self._move(x, y)
        self.frames(2)
        for key in hold:
            self._x("keydown", key)
        if hold:
            self.frames(1)
        self._x("mousedown", "1")
        self.frames(1)
        self._x("mouseup", "1")
        self.frames(2)
        for key in hold:
            self._x("keyup", key)

    def click(self, name, role="Button", hold=()):
        _, (x0, y0, x1, y1) = self.find(role, name)
        self.click_at((x0 + x1) / 2, (y0 + y1) / 2, *hold)

    def key(self, *keys):
        self.actions += 1
        self._x("key", *keys)
        self.frames(3)

    def wheel(self, clicks, x, y):
        self.actions += 1
        self._move(x, y)
        self.frames(2)
        self._x("click", "--repeat", str(abs(clicks)), "--delay", "30", "5" if clicks > 0 else "4")
        self.frames(12)

    def _type(self, text, end="Return", over=False):
        self.actions += 1
        if over:
            self._x("key", "ctrl+a")
        self._x("type", "--delay", "8", "--", text)
        self.frames(2)
        self._x("key", end)
        self.frames(3)

    def number(self, field, value):
        # A press on a number selects it, so what is typed takes its place.
        self.click(field, "SpinButton")
        self._type(f"{value:g}")

    @step("sculpt")
    def slide(self, name, part):
        """Presses on a slider that far along it, from 0 to 1."""
        _, (x0, y0, x1, y1) = self.find("Slider", name)
        self.click_at(x0 + (x1 - x0) * part, (y0 + y1) / 2)

    def row(self, first, values):
        """One press, then the numbers with Tab between them and Return at the
        end, so that the next key pressed is not for a number."""
        self.click(first, "SpinButton")
        for i, value in enumerate(values, 1):
            self._type(f"{value:g}", end="Return" if i == len(values) else "Tab")

    def expect(self, text):
        for _ in range(12):
            if text in self.status():
                return
            self.frames(1)
        if text not in self.status():
            raise Refused(f"expected {text!r}, the status bar says {self.status()!r}")

    # ---- what a person would call one step ----------------------------

    def select(self, *names):
        for i, name in enumerate(names):
            self.find_row(name)
            self.click(name, hold=("ctrl",) if i else ())

    def find_row(self, name):
        """Rolls the tree until the row is well inside its card."""
        was = None
        for _ in range(30):
            _, (_, y0, _, y1) = self.find("Button", name)
            if y0 == was or 340 <= y0 and y1 <= HEIGHT - 130:
                # It is there, or that is as far as the card goes.
                break
            was = y0
            # Over the first row, which is in the card however short it is: under
            # a short one the wheel is for the view.
            self.wheel(-3 if y0 < 340 else 3, 100, 335)

    def rename(self, name):
        self.click(self.find_name_field(), "TextInput")
        self._type(name, over=True)
        self.find("Button", name)

    def find_name_field(self):
        # A frame after the status bar has said what was made: see `find`.
        for _ in range(12):
            for r, n, _, _ in self.widgets():
                if r == "TextInput":
                    return n
            self.frames(1)
        raise Refused("nothing is selected that has a name")

    def vector(self, what, xyz):
        # The kernel measures a squashed sphere to about half a percent.
        def off(axis, value):
            return abs(self.shown(f"{what} {axis}") - value) > max(0.02, abs(value) * 0.01)

        for tries in range(2):
            wrong = [i for i, v in enumerate(xyz) if v is not None and off("XYZ"[i], v)]
            if not wrong:
                return
            first, last = wrong[0], wrong[-1]
            self.row(f"{what} {'XYZ'[first]}", xyz[first : last + 1])
        raise Refused(f"{what} should be {xyz}; {self.status()}")

    def shown(self, field):
        return float(self.find("SpinButton", field)[0].split()[-1])

    def finish(self, name, size, at, colour, bevel=0, round=0, tilt=None):
        """Names, sizes, softens, places and paints what is selected."""
        whole = isinstance(size, (int, float))
        if whole:
            self.click("Keep proportions", "CheckBox")
            self.vector("Size", (size, None, None))
            self.click("Keep proportions", "CheckBox")
        else:
            self.vector("Size", size)
        if bevel or round:
            self.number("Edge radius", bevel or round)
            self.click("Bevel" if bevel else "Round")
            self.expect("chamfered 1" if bevel else "filleted 1")
        # Last, because a size is measured along the axes of the room: sizing a
        # leaning rod shears it.
        if tilt:
            self.turn(tilt)
        self.vector("Position", at)
        self.dress(name, colour)

    @step("primitive")
    def primitive(self, button, name, size, at, colour, turn=None, **soft):
        self.click(button)
        self.expect("added")
        if turn:
            self.turn(turn)
        self.finish(name, size, at, colour, **soft)

    def box(self, *a, **k):
        self.primitive("Box", *a, **k)

    def ball(self, *a, **k):
        self.primitive("Sphere", *a, **k)

    def rod(self, *a, **k):
        self.primitive("Cylinder", *a, **k)

    def turn(self, xyz):
        for axis, degrees in zip("XYZ", xyz):
            if degrees:
                self.number(f"Turn by {axis}", degrees)
                self.expect("turned")

    def blank_sketch(self):
        """Corners to be clicked on the floor, which is then seen from above."""
        self.click("Sketch")
        self.click("Floor")
        self.click("Lines")
        self.expect("click the corners")

    @step("sketch")
    def plate(self, name, outline, size, at, colour, turn=(90, 0, 0), **soft):
        """A polygon clicked out in the Top view, extruded, then stood up."""
        us, vs = [u for u, _ in outline], [v for _, v in outline]
        scale = 420 / max(max(us) - min(us), max(vs) - min(vs))
        mid = (max(us) + min(us)) / 2, (max(vs) + min(vs)) / 2
        self.blank_sketch()
        for u, v in outline:
            # With Ctrl, in steps of less than a pixel; the size is typed after.
            self.click_at(800 + (u - mid[0]) * scale, 550 - (v - mid[1]) * scale, "ctrl")
            self.expect("added sketch point")
        self.click("Close")
        # The bar is as wide as what is in it, and what is in it has changed.
        self.frames(6)
        self.click("Finish sketch")
        self.expect("added Sketch ")
        sketch = self.status().split(" · ")[0].removeprefix("added ")
        self.select(sketch)
        self.click("Pull")
        self.expect("the arrow")
        self.frames(6)
        _, (x0, y0, x1, y1) = self.find("Image", "Arrow")
        x, y = (x0 + x1) / 2, (y0 + y1) / 2
        self.stroke((x, y), (x, y - 60))
        self.expect("solid")
        self.frames(6)
        self.click("Done")
        self.expect("added Solid ")
        # What is left is the part, as with any other.
        solid = self.status().removeprefix("added ")
        self.delete(sketch)
        self.select(solid)
        for step in [turn] if isinstance(turn[0], (int, float)) else turn:
            self.turn(step)
        self.finish(name, size, at, colour, **soft)

    @step("group")
    def group(self, name, *members):
        self.select(*members)
        self.key("ctrl+g")
        self.expect("grouped")
        self.rename(name)

    def delete(self, name):
        self.select(name)
        self.key("Delete")
        self.expect("deleted")

    @step("cut")
    def cut(self, name, cutter):
        """Takes one solid out of another, which keeps its name."""
        self.select(name, cutter)
        self.click("Subtract")
        self.expect("difference")
        self.rename(name)

    @step("mirror")
    def mirror(self, *names):
        self.select(*names)
        self.click("Mirror")
        self.expect("copied")

    @step("shape")
    def shape(self, name, rows, colour, corners=0, top=0, bottom=0, faceted=False):
        """A solid typed in as a table: (height, width, depth, right, back),
        from the bottom up. The colour and the name come after."""
        self.key("n")
        self.expect("give each section")
        for _ in rows[2:]:
            self.click("Add section")
        # The rows stand on screen as the sections do, the highest first, and
        # Tab goes along one and on to the next.
        order = list(reversed(rows))
        if len(rows) == 2:  # the last one added has the keyboard already
            self.click("Section 2 Height", "SpinButton")
        for i, row in enumerate(order):
            for value in (tuple(row) + (0, 0))[:5]:
                self._type(f"{value:g}", end="Tab")
            if i < len(order) - 1 and len(rows) > 2:
                self._x("key", "Tab")  # over the button that removes the row
                self.frames(1)
        for i, row in enumerate(rows):
            for column, value in zip(("Height", "Width", "Depth", "Right", "Back"), row):
                shown = self.shown(f"Section {i + 1} {column}")
                if abs(shown - value) > 0.02:
                    raise Refused(f"section {i + 1} of {name}: {column} is {shown}, not {value}")
        for field, value in (("Corners", corners), ("Round top", top), ("Round bottom", bottom)):
            # The last shape's are kept.
            if abs(self.shown(field) - value) > 0.005:
                self.number(field, value)
        if faceted != self.faceted:
            self.click("Faceted", "CheckBox")
            self.faceted = faceted
        self.key("ctrl+Return")
        self.expect("added Shape")
        self.dress(name, colour)

    def dress(self, name, colour):
        self.hand.parts += 1
        self.click(colour)
        self.expect("painted")
        self.rename(name)

    @step("copy")
    def again(self, name, by):
        """Another of what is selected, moved by typing where it goes."""
        self.key("ctrl+d")
        self.expect("copied")
        self.vector("Position", by)
        self.rename(name)
        self.hand.parts += 1

    @step("joint")
    def joint(self, group, part):
        """Gives a group the joint it turns about. Once: it is saved with it."""
        self.select(group)
        self.click("Turn about")
        # The part has a row in the tree too; the menu is on the right.
        for role, name, _, (x0, y0, x1, y1) in self.widgets():
            if (role, name) == ("Button", part) and x0 > WIDTH / 2:
                self.click_at((x0 + x1) / 2, (y0 + y1) / 2)
        self.expect(f"turning about {part}")

    @step("sculpt")
    def stroke(self, *points, hold=()):
        """Presses at the first point of the view, goes through the others and
        lets go."""
        self.actions += 1
        self._move(*points[0])
        self.frames(2)
        for key in hold:
            self._x("keydown", key)
        self._x("mousedown", "1")
        self.frames(1)
        for (x0, y0), (x1, y1) in zip(points, points[1:]):
            steps = max(2, int(max(abs(x1 - x0), abs(y1 - y0)) / 12))
            for i in range(1, steps + 1):
                self._move(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps)
                self.frames(1)
        self._x("mouseup", "1")
        for key in hold:
            self._x("keyup", key)
        self.frames(2)

    @step("pose")
    def pose(self, group, xyz):
        self.select(group)
        self.vector("Bend", xyz)

    @step("pose")
    def stand(self):
        """Everything selected, and moved up or down until it is on the ground."""
        self.key("ctrl+a")
        self.expect("selected ")
        self.vector("Position", (None, None, self.shown("Size Z") / 2))

    @step("picture")
    def shot(self, name, view="3D"):
        self.key("Escape")
        self.key("Escape")
        self.click(view)
        self.key("f")
        self._move(110, HEIGHT - 80)
        self.frames(4)
        path = os.path.join(self.dir, name + ".png")
        subprocess.run(["import", "-window", "root", path], env=self.env, check=True)
        return path

    @step("picture")
    def save(self):
        self.key("ctrl+s")
        self.expect("saved")
