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
    # What the arms will be in front of comes before them.
    ("thigh_l", 33, 508, 668, [(518, 22), (556, 30), (658, 14)], [(518, 24, 24), (556, 30, 31), (658, 16, 15)]),
    ("shin_l", 34, 670, 822, [(680, 13), (712, 19), (812, 8)], [(680, 15, 13), (720, 17, 24), (812, 9, 10)]),
    ("foot_l", 35, 824, 868, [(852, 15)], [(852, 56, 20)]),
    ("head", 0, 118, 212, [(142, 31), (166, 32), (201, 18)], [(142, 36, 37), (166, 37, 34), (201, 30, 12)]),
    ("chest", 0, 222, 352, [(236, 50), (262, 65), (340, 34)], [(236, 18, 25), (276, 35, 30), (340, 22, 23)]),
    ("belly", 0, 350, 426, [(359, 28), (388, 35), (417, 34)], [(359, 19, 19), (388, 24, 22), (417, 22, 22)]),
    ("pelvis", 0, 424, 514, [(434, 40), (462, 53), (503, 20)], [(434, 22, 24), (462, 27, 36), (503, 17, 21)]),
    ("uparm_l", 88, 240, 376, [(249, 14), (278, 19), (367, 10)], [(292, 19, 20)]),
    ("forearm_l", 91, 378, 496, [(386, 9), (412, 15), (488, 7)], [(420, 15, 16)]),
    ("hand_l", 93, 498, 568, [(529, 11)], [(529, 17, 12)]),
]

# Which has the ball, which the socket, where it turns if not where they meet,
# and how large the ball is, along its slider.
JOINTS = [
    ("head", "chest", None, 0.25),
    ("chest", "belly", None, 0.3),
    ("belly", "pelvis", None, 0.3),
    ("chest", "uparm_l", (72, 264), 0.45),
    ("uparm_l", "forearm_l", None, 0.45),
    ("forearm_l", "hand_l", None, 0.4),
    ("pelvis", "thigh_l", (34, 502), 0.4),
    ("thigh_l", "shin_l", None, 0.45),
    ("shin_l", "foot_l", None, 0.45),
]

# Half a step, with the arms swinging.
POSE = [
    ("arm_l", "X", 30),
    ("lowarm_l", "X", -35),
    ("arm_r", "X", -40),
    ("lowarm_r", "X", -70),
    ("leg_l", "X", -32),
    ("lowleg_l", "X", 28),
    ("leg_r", "X", 18),
    ("lowleg_r", "X", 22),
]


class Hands(Ui):
    """The pointer, and eyes for one thing: the clay being worked, which is the
    only part with no colour yet."""

    parts_made = 0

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
        first = MIDDLE - LEFT if aside and not side else 0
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
    def shape(self, name, middle, top, bottom, front, deep):
        aside = middle != 0
        self.click("Clay")
        self.click("Front")
        # A new ball comes beside what there is, and so with one opposite.
        x0, y0, x1, y1 = self.box(self.outline(aside=self.parts_made > 0))
        self.parts_made += 1
        # As wide as it is on average, then where it goes, then as long.
        width = 2 * sum(half for _, half in front) / len(front)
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

        for height, half in sorted(front, key=out):
            self.pull(height, MIDDLE + middle + half, True, aside=aside)
            # In the middle the other side follows.
            if aside:
                self.pull(height, MIDDLE + middle - half, False, aside=aside)
        self.click("Right")
        for height, forwards, backwards in sorted(deep, key=out):
            self.pull(height, MIDDLE - forwards, False, side=True)
            self.pull(height, MIDDLE + backwards, True, side=True)
        self.key("ctrl+Return")
        self.expect("added Shape")
        self.dress(name, "Skin")
        self.key("Escape")

    @step("joint")
    def ball_joint(self, on, under, at, size):
        self.select(on, under)
        self.click("Ball joint")
        self.slide("Ball size", size)
        if at:
            x, y = self.ball_seen()
            self.stroke((x, y), (MIDDLE + at[0], at[1]))
        self.key("ctrl+Return")
        self.expect("turns in")
        self.key("Escape")

    def ball_seen(self):
        """The middle of the white ring round the ball, on the side nearer to
        the right."""
        w = RIGHT - MIDDLE
        crop = f"{w}x{BOTTOM - TOP}+{MIDDLE}+{TOP}"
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
        return MIDDLE + (min(xs) + max(xs)) / 2, TOP + (min(ys) + max(ys)) / 2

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
    ui.wheel(5, 500, 500)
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
    for joint in JOINTS:
        ui.ball_joint(*joint)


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
        for limb in POSE:
            ui.bend(*limb)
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
