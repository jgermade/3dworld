"""A jointed figure pulled out of balls of clay, without typing a number.

    python3 tools/ui_body.py target/release/w3d out/

It works as a person would: it looks at the window, sees how far an outline is
from where it should be, and drags it there. What it knows is a drawing of the
figure from the front and from the side, in pixels of the window; the program is
never told a measure. Names are typed, because a part needs one.

The build has to have OpenCASCADE behind it (`--features occt`).
"""

import math
import subprocess
import sys
import time

from ui_drive import Ui, step

MIDDLE = 800
# What of the window is neither card nor bar.
LEFT, TOP, RIGHT, BOTTOM = 262, 92, 1225, 885

# From the front, y down the window: where its middle is, then half its width
# at some heights. From the side: how far it reaches forwards and backwards.
PARTS = [
    # What the arms will be in front of comes before them. Last, how boxy.
    ("thigh_l", 33, 508, 668, [(518, 22), (556, 30), (658, 15)], [(518, 24, 24), (556, 30, 31), (658, 17, 16)], 0.25),
    ("shin_l", 34, 670, 822, [(680, 14), (712, 20), (812, 9)], [(680, 16, 14), (718, 17, 25), (812, 10, 11)], 0.25),
    ("foot_l", 35, 824, 868, [(852, 16)], [(852, 56, 20)], 0.45),
    ("head", 0, 118, 212, [(142, 31), (166, 32), (201, 18)], [(142, 36, 37), (166, 37, 34), (201, 30, 12)], 0),
    ("chest", 0, 222, 352, [(231, 50), (256, 64), (300, 60), (343, 42)], [(231, 17, 21), (270, 34, 28), (343, 24, 24)], 0.55),
    ("belly", 0, 351, 420, [(357, 34), (385, 36), (413, 38)], [(359, 22, 22), (385, 23, 22), (411, 23, 23)], 0.5),
    ("pelvis", 0, 424, 516, [(432, 44), (452, 56), (478, 44), (508, 17)], [(434, 22, 24), (462, 27, 33), (508, 17, 21)], 0.4),
    ("uparm_l", 88, 240, 376, [(249, 15), (278, 20), (367, 11)], [(290, 20, 20)], 0.25),
    ("forearm_l", 91, 378, 496, [(386, 10), (412, 16), (488, 9)], [(418, 16, 17)], 0.25),
    ("hand_l", 93, 498, 538, [(511, 12), (529, 9)], [(507, 12, 12), (520, 17, 17), (533, 15, 15)], 0.5),
]

# Which has the ball, which the socket, where it turns if not where they meet,
# and how large it is, along its slider. Then what kind it is, and how many
# quarters round from the front it folds.
JOINTS = [
    ("chest", "head", None, 0.3),
    ("chest", "belly", None, 0.35),
    ("belly", "pelvis", None, 0.35),
    ("chest", "uparm_l", (72, 266), 0.5),
    ("uparm_l", "forearm_l", None, None, "Hinge"),
    ("forearm_l", "hand_l", None, 0.5),
    ("pelvis", "thigh_l", (34, 503), 0.45),
    ("thigh_l", "shin_l", None, None, "Hinge", 2),
    ("shin_l", "foot_l", None, 0.55),
]

# From one finger to the next, in a view that a hand fills.
APART = 41

# Lines cut into the armour: the view they are drawn in, and what they are on.
# The other side follows.
LINES = [
    ("Front", "chest_front", [(0, 246), (0, 296)]),
    ("Front", "chest_front", [(5, 306), (24, 311), (43, 303), (54, 284)]),
    ("Front", "belly_front", [(0, 360), (0, 416)]),
    ("Front", "belly_front", [(5, 388), (28, 383)]),
    ("Front", "pelvis_front", [(46, 446), (27, 466), (13, 500)]),
    ("Front", "head_front", [(20, 136), (24, 160), (18, 186), (8, 202)]),
    ("Front", "thigh_front_l", [(19, 648), (33, 634), (47, 648)]),
    ("Front", "shin_front_l", [(20, 692), (34, 706), (48, 692)]),
    ("Front", "uparm_front_l", [(74, 300), (88, 309), (102, 300)]),
]

# Half a step, with the arms swinging.
POSE = [
    ("arm_l", "X", 30),
    ("lowarm_l", "Fold", 35),
    ("arm_r", "X", -40),
    ("lowarm_r", "Fold", 70),
    ("leg_l", "X", -32),
    ("lowleg_l", "Fold", 28),
    ("leg_r", "X", 18),
    ("lowleg_r", "Fold", 22),
]


class Hands(Ui):
    """The pointer, and eyes for one thing: the clay being worked, which is the
    only part with no colour yet."""

    parts_made = 0
    # With the view filled by a hand there is nothing opposite in it.
    near = False

    def outline(self, side=False, aside=False):
        """The clay by rows: `{y: (left, right)}`."""
        self._move(110, 960)
        self.frames(2)
        w, h = RIGHT - LEFT, BOTTOM - TOP
        crop = f"{w}x{h}+{LEFT}+{TOP}"
        raw = subprocess.run(
            ["import", "-window", self.window, "-crop", crop, "-depth", "8", "rgb:-"],
            env=self.env, check=True, capture_output=True,
        ).stdout
        first = MIDDLE - LEFT if aside and not side and not self.near else 0
        rows = {}
        for y in range(0, h, 2):
            line = raw[y * w * 3 : (y + 1) * w * 3]
            r, g, b = line[0::3], line[1::3], line[2::3]
            clay = [
                x for x in range(first, w)
                if r[x] > 95 and b[x] > r[x] - 12
            ]
            if len(clay) > 5:
                rows[TOP + y] = (LEFT + clay[0], LEFT + clay[-1])
        if not rows:
            raise RuntimeError("there is no clay to be seen")
        return rows

    @staticmethod
    def box(rows):
        return (
            min(a for a, _ in rows.values()),
            min(rows),
            max(b for _, b in rows.values()),
            max(rows),
        )

    def brush(self, kind, size=None):
        self.click(kind)
        if size is not None:
            self.slide("Brush size", size)

    def pull(self, height, wanted, right, side=False, aside=False):
        """An edge of the outline to where it should be; twice if the first
        time fell short."""
        for _ in range(2):
            rows = self.outline(side, aside)
            y = min(rows, key=lambda y: abs(y - height))
            edge = rows[y][1 if right else 0]
            if abs(edge - wanted) < 4:
                return
            self.stroke((edge, y), (wanted, y))

    @step("sculpt")
    def shape(self, name, middle, top, bottom, front, deep, boxy, colour="Skin"):
        aside = middle != 0 or self.near
        self.click("Clay")
        self.click("Front")
        # A new ball comes beside what there is, and so with one opposite.
        x0, y0, x1, y1 = self.box(self.outline(aside=self.parts_made > 0))
        self.parts_made += 1
        # As wide as it is on average, then where it goes, then as long.
        # The two sides may differ: how far to the left, and to the right.
        front = [(y, half if isinstance(half, tuple) else (half, half)) for y, half in front]
        width = sum(sum(half) for _, half in front) / len(front)
        cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
        self.brush("Scale")
        up = 200 * math.log(width / (x1 - x0))
        for _ in range(math.ceil(abs(up) / 300)):
            self.stroke((cx, cy), (cx, cy - up / math.ceil(abs(up) / 300)))
        self.brush("Place")
        self.stroke((cx, cy), (MIDDLE + middle, (top + bottom) / 2))
        self.brush("Outline")
        for end in (0, 1):
            wanted = bottom if end else top
            for _ in range(2):
                rows = self.outline(aside=aside)
                seen = max(rows) if end else min(rows)
                if abs(seen - wanted) < 4:
                    break
                # Near the end and on the shape, wherever that is.
                y = seen + (-6 if end else 6)
                self.stroke((MIDDLE + middle, y), (MIDDLE + middle, y + wanted - seen))
        # The middle first, which is most of the shape, and the ends to suit.
        def out(place):
            return abs(place[0] - (top + bottom) / 2)

        for height, (left, right) in sorted(front, key=out):
            self.pull(height, MIDDLE + middle + right, True, aside=aside)
            # In the middle the other side follows.
            if aside:
                self.pull(height, MIDDLE + middle - left, False, aside=aside)
        self.click("Right")
        for height, forwards, backwards in sorted(deep, key=out):
            self.pull(height, MIDDLE - forwards, False, side=True)
            self.pull(height, MIDDLE + backwards, True, side=True)
        if boxy:
            self.slide("Boxy", boxy)
        self.key("ctrl+Return")
        self.expect("added Shape")
        self.dress(name, colour)
        self.key("Escape")

    @step("armour")
    def armour(self, *names):
        """Hollow armour on a frame, for all of them at once."""
        self.select(*names)
        self.click("Armour")
        self.key("ctrl+Return")
        self.expect("armoured")
        self.key("Escape")

    @step("lines")
    def lines(self):
        self.click("Front")
        self.click("Line")
        for view, part, places in LINES:
            self.click(view)
            self.stroke(*[(MIDDLE + x, y) for x, y in places])
            self.expect(f"a line on {part}")
        self.click("Done drawing")
        self.key("Escape")

    # ---- the hand -----------------------------------------------------

    @step("place")
    def turned(self, at, degrees):
        """A quarter-turn or less by the ring that faces the view, in steps."""
        def on_ring(angle):
            a = math.radians(angle)
            return at[0] + 78 * math.cos(a), at[1] + 78 * math.sin(a)

        # Between the arrows, where nothing else is.
        path = [on_ring(135 + degrees * i / 6) for i in range(7)]
        self.stroke(*path, hold=("shift",))
        self.key("Return")

    @step("place")
    def slid(self, at, across, up, copy=False):
        """By the arrows, seen square on: sideways and then up."""
        x, y = at
        if across:
            # The button on the screen: held on the keyboard, some desktops take
            # the drag for moving the window.
            if copy:
                self.click("Lock Alt")
            self.stroke((x + 112, y), (x + 112 + across, y))
            if copy:
                self.click("Lock Alt")
            self.key("Return")
        if up:
            self.stroke((x + across, y - 112), (x + across, y - 112 - up))
            self.key("Return")
        return x + across, y - up

    @step("place")
    def carried(self, start, end, onto=None):
        """By one of its points, to a point of another part or to anywhere."""
        self.stroke(start, end)
        if onto:
            self.expect(f"on the {onto}")

    def green_arrow(self):
        """How high in the view the arrow to the right is."""
        raw = subprocess.run(
            ["import", "-window", self.window, "-crop", f"20x{BOTTOM - TOP}+{MIDDLE + 84}+{TOP}",
             "-depth", "8", "rgb:-"],
            env=self.env, check=True, capture_output=True,
        ).stdout
        rows = [
            i // 60 for i in range(0, len(raw), 3)
            if raw[i] < 130 and raw[i + 1] > 170 and raw[i + 2] < 150
        ]
        return TOP + sum(rows) / len(rows)

    def fingers(self):
        """Four fingers on the palm and a thumb across from them, all half closed."""
        self.click("Front")
        self.select("hand_l")
        self.key("shift+f")
        self.frames(8)
        self.wheel(4, 800, 490)
        self.stroke((1000, 700), (1000, 600), hold=("shift",))
        self.key("Escape")
        self.near = True
        # A finger beside the palm: two pieces that turn about one knuckle.
        x, y = MIDDLE + 200, 440
        half = 47
        thick = [(y, 27), (y - 46, 20), (y + 46, 20)]
        self.shape("finger_l", 200, y - 64, y + 64, thick, [(at, w, w) for at, w in thick], 0)

        def after(degrees, up):
            a = math.radians(degrees)
            return x + up * math.sin(a), y - up * math.cos(a)

        self.click("Front")
        self.select("finger_l")
        self.key("ctrl+d")
        self.turned((x, y), 75)
        self.select("finger_l")
        self.turned((x, y), 15)
        self.select("finger copy_l")
        self.carried(after(75, half), after(15, -half), "knuckle")
        # The rest goes where it looks right, and not on anything.
        self.click("Snap")
        finger = ("finger_l", "finger copy_l")
        self.select(*finger)
        self.carried(after(15, half), (MIDDLE, 480))
        # Seen from the side, one is slid to the front and there are four.
        self.click("Right")
        self.frames(5)
        at = MIDDLE, self.green_arrow()
        root = 480 - at[1]
        at = self.slid(at, -1.5 * APART, 0)
        first = at
        for up in (-10, 5, 14):
            at = self.slid(at, APART, up, copy=True)
        # The thumb is one more of the first, turned forwards.
        self.select(*finger)
        self.key("ctrl+d")
        self.turned(first, 45)
        a = math.radians(45)
        self.carried(
            (first[0] - root * math.sin(a), first[1] + root * math.cos(a)), (MIDDLE - 66, 415)
        )
        pieces = [f"finger copy {n}_l" for n in range(2, 10)]
        self.select("hand_l", *finger, *pieces)
        self.click("Unite")
        self.expect("are one")
        self.click("Snap")
        self.near = False
        self.key("Escape")

    @step("joint")
    def ball_joint(self, on, under, at, size=None, kind="Ball", quarters=0):
        self.select(on, under)
        self.click("Joint")
        # The card is as wide as the names on it, and settles after a moment.
        self.frames(3)
        self.click(kind)
        for _ in range(quarters):
            self.click("Fold another way")
        if size:
            self.slide("Hinge size" if kind == "Hinge" else "Ball size", size)
        if at:
            x, y = self.ball_seen()
            self.stroke((x, y), (MIDDLE + at[0], at[1]))
        self.key("ctrl+Return")
        self.expect("turns in")
        self.key("Escape")

    @step("joint")
    def folds_at(self, name, *places):
        """Cuts a part where it is pressed, and then what is left of it."""
        self.select(name)
        for at in places:
            self.click("Hinge")
            self.click_at(*at)
            self.key("ctrl+Return")
            self.expect("folds on")
        self.key("Escape")

    def ball_seen(self):
        """The middle of the white ring round the ball, on the side nearer to
        the right if there is one opposite."""
        left = LEFT if self.near else MIDDLE
        w = RIGHT - left
        crop = f"{w}x{BOTTOM - TOP}+{left}+{TOP}"
        raw = subprocess.run(
            ["import", "-window", self.window, "-crop", crop, "-depth", "8", "rgb:-"],
            env=self.env, check=True, capture_output=True,
        ).stdout
        white = [
            (i // 3 % w, i // 3 // w)
            for i in range(0, len(raw), 3)
            if raw[i] > 250 and raw[i + 1] > 250 and raw[i + 2] > 250
        ]
        xs, ys = [x for x, _ in white], [y for _, y in white]
        return left + (min(xs) + max(xs)) / 2, TOP + (min(ys) + max(ys)) / 2

    @step("pose")
    def fold(self, group, degrees, most=100):
        self.select(group)
        self.slide("Fold", degrees / most)

    @step("pose")
    def bend(self, group, axis, degrees):
        """Drags on the number, sideways, until it says about that."""
        self.select(group)
        for _ in range(4):
            off = degrees - self.shown(f"Bend {axis}")
            if abs(off) < 2:
                return
            _, (x0, y0, x1, y1) = self.find("SpinButton", f"Bend {axis}")
            x, y = (x0 + x1) / 2, (y0 + y1) / 2
            self.stroke((x, y), (x + max(-600, min(200, off * 4)), y))


def body(ui, only=None):
    ui.click("Clay")
    ui.click("Front")
    ui.key("f")
    ui.frames(4)
    ui.wheel(8, 500, 500)
    ui.key("Escape")
    for part in PARTS[:only]:
        ui.shape(*part)
    ui.click("Front")
    if only:
        return
    for name, members in (
        ("lowarm_l", ("forearm_l", "hand_l")),
        ("arm_l", ("uparm_l", "lowarm_l")),
        ("lowleg_l", ("shin_l", "foot_l")),
        ("leg_l", ("thigh_l", "lowleg_l")),
    ):
        ui.group(name, *members)
    # A hand is of one piece with its fingers, and as thin as they are.
    ui.armour(*[part[0] for part in PARTS if part[0] != "hand_l"])
    for joint in JOINTS:
        ui.ball_joint(*joint)
    ui.lines()
    ui.fingers()


def main():
    binary, out = sys.argv[1:3]
    only = int(sys.argv[4]) if len(sys.argv) > 4 else None
    ui = Hands(binary, out, f"{out}/body.w3d", *sys.argv[3:4])
    start = time.time()
    try:
        ui.key("ctrl+a")
        ui.key("Delete")
        ui.click("Lines on the solids")
        ui.click("Ground grid")
        ui.click("Symmetry")
        body(ui, only)
        print(f"body: {ui.actions} presses in {time.time() - start:.0f} s", flush=True)
        ui.shot("body-front", "Front")
        ui.shot("body-side", "Right")
        ui.shot("body")
        ui.click("Symmetry")
        for limb, way, degrees in POSE:
            if way == "Fold":
                ui.fold(limb, degrees)
            else:
                ui.bend(limb, way, degrees)
        ui.shot("body-walking")
        ui.save()
        print(ui.hand.report())
    except BaseException:
        subprocess.run(["import", "-window", "root", f"{out}/where-it-stopped.png"], env=ui.env)
        raise
    finally:
        ui.close()


if __name__ == "__main__":
    main()
