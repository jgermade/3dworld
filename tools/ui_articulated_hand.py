"""A hand with every finger jointed, as large as a real one, without typing a
number.

    python3 tools/ui_articulated_hand.py target/release/w3d out/

One finger is made of three pieces on balls. The others are copies of it slid
along, and the thumb is one more of its two upper pieces, turned aside. Then it
makes a sign with two fingers.

The build has to have OpenCASCADE behind it (`--features occt`).
"""

import math
import shutil
import subprocess
import sys
import time

from ui_body import MIDDLE, Hands

COLOUR = "Yellow"
# The first finger, by the thumb, and from one to the next.
FIRST, APART = -92, 61
# How much higher than the one before each of the others is.
STEPS = (10, -8, -24)
KNUCKLES = 545


def piece(name, bottom, long, wide):
    """A box with round corners, seen from the front, that ends at `bottom`."""
    top = bottom - long
    ends = (top + long * 0.2, bottom - long * 0.2)
    front = [((top + bottom) / 2, wide)] + [(y, wide - 3) for y in ends]
    # From the side once, in the middle: a short piece pulled three times at the
    # same side comes out with a horn on it.
    return (name, FIRST, top, bottom, front, [(front[0][0], wide, wide)], 0.6, COLOUR)


# From the palm up.
LONG = (112, 90, 74)
WIDE = (29, 28, 27)
GAP = 5
# How far along its slider the size of a ball is.
BALL = 0.68
PALM = (
    "palm", 0, KNUCKLES + 2, 830,
    [(690, 124), (575, 124), (800, 84)], [(690, 48, 48), (575, 38, 38), (800, 44, 44)], 0.75, COLOUR,
)


def make(ui):
    ui.near = True
    ui.click("Clay")
    ui.click("Front")
    ui.key("f")
    ui.frames(4)
    ui.wheel(8, 500, 500)
    ui.key("Escape")
    ui.shape(*PALM)
    bottom, joints = KNUCKLES, []
    for name, long, wide in zip(("near", "mid", "tip"), LONG, WIDE):
        ui.shape(*piece(name, bottom, long, wide))
        joints.append(bottom + GAP / 2)
        bottom -= long + GAP
    ui.click("Front")
    ui.click("Snap")
    thumb(ui)
    # Each piece turns with those beyond it.
    ui.group("end", "tip")
    ui.group("half", "mid", "end")
    ui.group("finger", "near", "half")
    ui.ball_joint("near", "mid", (FIRST, joints[1]), BALL)
    ui.ball_joint("mid", "tip", (FIRST, joints[2]), BALL)
    # Four of them, and then each on the palm: with a socket the middle of a
    # finger, where its arrows are, is somewhere else.
    at = MIDDLE + FIRST, (KNUCKLES + bottom + GAP) / 2
    fingers = [("near", FIRST, KNUCKLES)]
    for i, up in enumerate(STEPS):
        ui.select(("finger", "finger copy", "finger copy 2")[i])
        at = ui.slid(at, APART, up, copy=True)
        _, x, y = fingers[-1]
        fingers.append(("near copy" + (f" {i + 1}" if i else ""), x + APART, y - up))
    for name, x, y in fingers:
        ui.ball_joint("palm", name, (x, y), BALL)
    ui.click("Snap")


def thumb(ui):
    """The two upper pieces once more, turned aside and put by the palm."""
    low = KNUCKLES - LONG[0] - GAP
    long = LONG[1] + GAP + LONG[2]
    middle = MIDDLE + FIRST, low - long / 2
    slope = math.sin(math.radians(45))
    ui.select("mid", "tip")
    ui.key("ctrl+d")
    ui.turned(middle, -45)
    # By the knuckle of its lower end.
    held = (long / 2 - 24) * slope
    foot = MIDDLE - 128, 712
    ui.carried(
        (middle[0] + held, middle[1] + held), (foot[0] - 24 * slope, foot[1] - 24 * slope)
    )
    ui.group("thumb end", "tip copy")
    ui.group("thumb", "mid copy", "thumb end")
    up = (LONG[1] + GAP / 2) * slope
    ui.ball_joint("mid copy", "tip copy", (foot[0] - up - MIDDLE, foot[1] - up), BALL)
    ui.ball_joint("palm", "mid copy", (foot[0] - MIDDLE, foot[1]), BALL)


# Two fingers up and the others down.
SIGN = [
    ("finger copy 2", "X", 60), ("half copy 2", "X", 70), ("end copy 2", "X", 45),
    ("finger copy 3", "X", 60), ("half copy 3", "X", 70), ("end copy 3", "X", 45),
    ("finger", "Y", -8), ("finger copy", "Y", 8),
]


def main():
    binary, out = sys.argv[1:3]
    ui = Hands(binary, out, f"{out}/hand.w3d", *sys.argv[3:4])
    start = time.time()
    try:
        ui.key("ctrl+a")
        ui.key("Delete")
        ui.click("Lines on the solids")
        ui.click("Ground grid")
        make(ui)
        print(f"hand: {ui.actions} presses in {time.time() - start:.0f} s", flush=True)
        ui.save()
        shutil.copy(f"{out}/hand.w3d", f"{out}/hand-open.w3d")
        ui.shot("hand-open", "Front")
        for bend in SIGN:
            ui.bend(*bend)
        ui.shot("hand-sign", "Front")
        ui.shot("hand-sign-3d")
        ui.shot("hand-side", "Right")
        ui.save()
        print(ui.hand.report())
    except BaseException:
        subprocess.run(["import", "-window", "root", f"{out}/where-it-stopped.png"], env=ui.env)
        raise
    finally:
        ui.close()


if __name__ == "__main__":
    main()
