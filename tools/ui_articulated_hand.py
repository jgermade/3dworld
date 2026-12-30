"""A hand with every finger jointed, as large as a real one, without typing a
number.

    python3 tools/ui_articulated_hand.py target/release/w3d out/

A finger is one bar of clay that is cut in three where it is pressed, and each
cut is a hinge. The others are copies of it slid along. Each sits on the palm
on a ball that folds. Then the hand makes a sign and a fist.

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
FIRST, APART = -94, 63
# How much higher than the one before each of the others is.
STEPS = (12, -10, -26)
KNUCKLES, TIPS = 548, 262
# Where a finger folds.
CUTS = (440, 348)


def bar(name, middle, top, bottom, wide):
    """A bar that is nearly square, thinner at the tip and flat-sided."""
    # As few pulls as will do: each is a bend, and two close together a bump.
    long = bottom - top
    middle_y, tip, low = (top + bottom) / 2, top + max(long * 0.08, 20), bottom - long * 0.09
    front = [(middle_y, wide), (tip, wide - 5), (low, wide - 1)]
    deep = [(middle_y, wide + 1, wide + 1), (tip, wide - 9, wide - 5)]
    return (name, middle, top, bottom, front, deep, 0.75, COLOUR)


FINGER = bar("finger", FIRST, TIPS, KNUCKLES + 4, 28)
THUMB = bar("thumb", FIRST - 116, 414, 610, 31)
# How far to the left and to the right: the thumb comes out of the left side.
# Its front slopes back at the top, where the fingers come down.
PALM = (
    "palm", 0, KNUCKLES + 2, 806,
    [(658, (138, 116)), (578, (126, 124)), (756, (84, 76)), (790, (68, 68))],
    [(658, 50, 44), (570, 16, 36), (776, 40, 40)], 0.7, COLOUR,
)


def make(ui):
    ui.near = True
    ui.click("Clay")
    ui.click("Front")
    ui.key("f")
    ui.frames(4)
    ui.wheel(8, 500, 500)
    ui.key("Escape")
    # The thumb first: from the side the others would be before it.
    ui.shape(*THUMB)
    ui.shape(*FINGER)
    ui.shape(*PALM)
    ui.click("Front")
    ui.click("Snap")
    ui.folds_at("finger", *((MIDDLE + FIRST, y) for y in CUTS))
    # Four of them, and then each on the palm.
    at = MIDDLE + FIRST, (TIPS + KNUCKLES + 4) / 2
    fingers = [("finger_1", FIRST, KNUCKLES - 8)]
    for i, up in enumerate(STEPS):
        ui.select(("finger", "finger copy", "finger copy 2")[i])
        at = ui.slid(at, APART, up, copy=True)
        _, x, y = fingers[-1]
        fingers.append(("finger_1 copy" + (f" {i + 1}" if i else ""), x + APART, y - up))
    for name, x, y in fingers:
        ui.ball_joint("palm", name, (x, y), kind="Folding ball")
    thumb(ui)
    ui.click("Snap")


def thumb(ui):
    ui.click("Front")
    _, middle, top, bottom, *_ = THUMB
    at = MIDDLE + middle, (top + bottom) / 2
    ui.select("thumb")
    ui.turned(at, -45)
    # Its lower end on the root of the thumb.
    slope = math.sin(math.radians(45))
    half = (bottom - top) / 2
    root = MIDDLE - 134, 672
    centre = root[0] - half * slope, root[1] - half * slope
    at = ui.slid(at, centre[0] - at[0], at[1] - centre[1])
    ui.key("Escape")
    ui.folds_at("thumb", (at[0] - 6, at[1] - 6))
    ui.ball_joint("palm", "thumb_1", (root[0] - MIDDLE + 6, root[1] + 6), kind="Folding ball")


def folded(ui, which, knuckle, middle, tip):
    copy = ("", " copy", " copy 2", " copy 3")[which]
    ui.bend("finger" + copy, "X", knuckle)
    ui.fold("finger_bend_1" + copy, middle)
    ui.fold("finger_bend_2" + copy, tip)


def main():
    binary, out = sys.argv[1:3]
    ui = Hands(binary, out, f"{out}/hand.w3d", *sys.argv[3:4])
    start = time.time()

    def kept(name):
        ui.save()
        shutil.copy(f"{out}/hand.w3d", f"{out}/{name}.w3d")
        ui.shot(name, "Front")
        ui.shot(f"{name}-3d", "3D")

    try:
        ui.key("ctrl+a")
        ui.key("Delete")
        ui.click("Lines on the solids")
        ui.click("Ground grid")
        make(ui)
        print(f"hand: {ui.actions} presses in {time.time() - start:.0f} s", flush=True)
        print(ui.hand.report())
        kept("hand-open")
        for which in (1, 2):
            folded(ui, which, 80, 80, 55)
        kept("hand-sign")
        for which in (0, 3):
            folded(ui, which, 80, 80, 55)
        kept("hand-fist")
    except BaseException:
        subprocess.run(["import", "-window", "root", f"{out}/where-it-stopped.png"], env=ui.env)
        raise
    finally:
        ui.close()


if __name__ == "__main__":
    main()
