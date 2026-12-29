"""Drives the real modeller window with a pointer and a keyboard, and nothing else.

What is on screen is read from the file `w3d --ui-map` writes, which is egui's
accessibility tree: roles, names, values and rectangles. It says where a control
is. Pressing it is still xdotool moving the pointer there and clicking, so a
control that is covered, disabled or dead fails here as it would for a person.

Needs Xvfb, openbox, xdotool and ImageMagick's `import`.
"""

import os
import subprocess
import time

WIDTH, HEIGHT = 1600, 1000


class Refused(Exception):
    """The application did not do what was pressed."""


class Ui:
    def __init__(self, binary, workdir, document, display=":87"):
        self.dir = os.path.abspath(workdir)
        os.makedirs(self.dir, exist_ok=True)
        self.map = os.path.join(self.dir, "ui.tsv")
        self.env = dict(os.environ, DISPLAY=display)
        self.actions = 0
        self.children = []
        if os.path.exists(self.map):
            os.remove(self.map)
        self._start(["Xvfb", display, "-screen", "0", f"{WIDTH}x{HEIGHT}x24"])
        time.sleep(1)
        self._start(["openbox"])
        time.sleep(0.5)
        # `--save-as` names the file, so that Ctrl+S has somewhere to write: a
        # display with no desktop on it has no file dialogue to ask with.
        self.app = self._start([binary, "--ui-map", self.map, "--save-as", os.path.abspath(document)])
        self._until(lambda: os.path.exists(self.map), "a first frame", 30)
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
        return subprocess.run(
            ["xdotool", *args], env=self.env, check=True, capture_output=True, text=True
        ).stdout

    def _until(self, done, what, seconds=8):
        end = time.time() + seconds
        while not done():
            if getattr(self, "app", None) and self.app.poll() is not None:
                raise Refused(f"the application exited while waiting for {what}")
            if time.time() > end:
                raise Refused(f"timed out waiting for {what}; status: {self.status()}")
            time.sleep(0.01)

    # ---- reading ------------------------------------------------------

    def frames(self, n=3):
        """Waits for frames drawn after now."""
        for _ in range(n):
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

    def _type(self, text):
        self.actions += 1
        self._x("key", "ctrl+a")
        self._x("type", "--delay", "8", "--", text)
        self.frames(2)
        self._x("key", "Return")
        self.frames(3)

    def number(self, field, value):
        self.click(field, "SpinButton")
        self._type(f"{value:g}")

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
            for _ in range(20):
                _, (_, y0, _, y1) = self.find("Button", name)
                if y0 < 300:
                    self.wheel(-3, 100, 500)
                elif y1 > HEIGHT - 130:
                    self.wheel(3, 100, 500)
                else:
                    break
            self.click(name, hold=("ctrl",) if i else ())

    def rename(self, name):
        self.click(self.find_name_field(), "TextInput")
        self._type(name)
        self.find("Button", name)

    def find_name_field(self):
        return next(n for r, n, _, _ in self.widgets() if r == "TextInput")

    def vector(self, what, xyz):
        for axis, value in zip("XYZ", xyz):
            if value is None:
                continue
            field = f"{what} {axis}"
            # The kernel measures a squashed sphere to about half a percent.
            tolerance = max(0.02, abs(value) * 0.01)
            if abs(self.shown(field) - value) > tolerance:
                self.number(field, value)
                if abs(self.shown(field) - value) > tolerance:
                    raise Refused(f"{field} should be {value}, shows {self.shown(field)}; {self.status()}")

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
        self.click(colour)
        self.expect("painted")
        self.rename(name)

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

    def plate(self, name, outline, size, at, colour, turn=(90, 0, 0), **soft):
        """A polygon clicked out in the Top view, extruded, then stood up."""
        self.click("Top")
        self.click("Sketch")
        self.expect("entered 2D sketch mode")
        # Two clicks to learn what a pixel is worth from here, then start over.
        marks = []
        for x, y in ((500, 800), (1100, 300)):
            self.click_at(x, y)
            marks.append(tuple(map(float, self.status().split("(")[1].rstrip(")").split(","))))
        (u0, v0), (u1, v1) = marks
        self.click("Cancel sketch")
        # Points land on whole units, so the outline is drawn large: the size
        # it ends up with is typed afterwards.
        if not 150 < u1 - u0 < 600:
            self.wheel(4 if u1 - u0 <= 150 else -4, 800, 500)
            return self.plate(name, outline, size, at, colour, turn, **soft)
        us, vs = [u for u, _ in outline], [v for _, v in outline]
        scale = 420 / max(max(us) - min(us), max(vs) - min(vs))
        mid = (max(us) + min(us)) / 2, (max(vs) + min(vs)) / 2
        self.click("Sketch")
        for u, v in outline:
            self.click_at(800 + (u - mid[0]) * scale, 550 - (v - mid[1]) * scale)
            self.expect("added sketch point")
        self.click("Make solid")
        self.expect("added Sketched Solid")
        for step in [turn] if isinstance(turn[0], (int, float)) else turn:
            self.turn(step)
        self.finish(name, size, at, colour, **soft)

    def group(self, name, *members):
        self.select(*members)
        self.key("ctrl+g")
        self.expect("grouped")
        self.rename(name)

    def mirror(self, *names):
        self.select(*names)
        self.click("Mirror")
        self.expect("copied")

    def pose(self, group, joint, xyz):
        """Turns a group about the centre of one of its joints."""
        self.select(group)
        self.click("Turn about")
        # The joint has a row in the tree too; the menu is on the right.
        for role, name, _, (x0, y0, x1, y1) in self.widgets():
            if (role, name) == ("Button", joint) and x0 > WIDTH / 2:
                self.click_at((x0 + x1) / 2, (y0 + y1) / 2)
        self.expect(f"turning about {joint}")
        self.turn(xyz)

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

    def save(self):
        self.key("ctrl+s")
        self.expect("saved")
