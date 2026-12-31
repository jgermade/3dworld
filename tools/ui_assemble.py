"""Puts parts together with the pointer alone: drags each from where it fits.

    python3 tools/ui_assemble.py path/to/w3d DOCUMENT.w3d OUT_DIR PLAN [DISPLAY]

PLAN has a line for each part to bring, as `hollow of piece 33 > ball of piece 3
@ 2`: what is dragged, where it is let go, and, of several there that are alike,
which one from the left (or, with `down`, from the top) as it is seen; what is
dragged may say which as well. Among them, in their order:

    view Bottom               looks from there
    faces 940 760 > 645 535   drags the part at one point of the window onto the
                              one at the other, to where their faces fit
    round                     turns the last one round

And after all of them:

    bend piece 3 limb Twist 180           slides that joint there
    bend piece 3 limb Fold 20 in -40 90   the same of one that goes so far
    close piece 3 limb 80                 slides *Close* of the whole of it

It writes `assembled.w3d` and a picture of each stage.
"""

import os
import re
import sys

from ui_drive import Refused, Ui
from ui_replica import picture


def marks(ui, name, down=False):
    """Where that is, from the left or from the top; there may be several."""
    kind, part = re.fullmatch(r"([a-z ]+?) of (.+)", name).groups()
    wanted = f"{kind.capitalize()} of {part}"
    found = [box for _, n, _, box in ui.widgets() if n == wanted]
    middles = [((x0 + x1) / 2, (y0 + y1) / 2) for x0, y0, x1, y1 in found]
    return sorted(middles, key=lambda p: p[1] if down else p[0])


def settled(ui):
    """Until every part was looked at."""
    while any("to look at" in (v or n) for _, n, v, _ in ui.widgets()):
        ui.frames(2)
    ui.frames(3)


def drag(ui, a, b):
    ui._move(*a)
    ui.frames(2)
    ui._x("mousedown", "1")
    ui.frames(1)
    for part in (0.3, 0.7, 1.0):
        ui._move(a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part)
        ui.frames(1)
    ui.frames(1)
    ui._x("mouseup", "1")
    ui.actions += 1
    ui.frames(3)


def close(ui, limb, share):
    """Slides the whole of a limb that far closed, and takes it before and after."""
    # The list may be longer than its card.
    for _ in range(40):
        row = next((b for r, n, _, b in ui.widgets() if r == "Button" and n == limb), None)
        if row:
            break
        ui.wheel(3, 120, 700)
    else:
        raise Refused(f"{limb} is not in the list")
    ui.click_at((row[0] + row[2]) / 2, (row[1] + row[3]) / 2)
    ui.key("f")
    ui.frames(4)
    picture(ui, "open.png")
    _, (x0, y0, x1, y1) = next(
        (v, b) for r, n, v, b in ui.widgets() if r == "Slider" and n == "Close"
    )
    # The track is the left of it; what is written goes to its right.
    y, begin, end = (y0 + y1) / 2, x0 + 8, x0 + 162
    drag(ui, (begin, y), (begin + (end - begin) * share / 100, y))
    print(ui.status(), flush=True)
    ui.frames(4)
    picture(ui, "closed.png")


def chosen(ui, limb):
    """Presses it in the list, which may be longer than its card."""
    ui.wheel(-60, 120, 700)
    for _ in range(80):
        row = next((b for r, n, _, b in ui.widgets() if r == "Button" and n == limb), None)
        if row and 340 < row[1] and row[3] < 890:
            return ui.click_at((row[0] + row[2]) / 2, (row[1] + row[3]) / 2)
        ui.wheel(2, 120, 700)
    raise Refused(f"{limb} is not in the list")


def bend(ui, limb, name, degrees, least=-180, most=180):
    chosen(ui, limb)
    value, (x0, y0, x1, y1) = next(
        (v, b) for r, n, v, b in ui.widgets() if r == "Slider" and n == name
    )
    y, begin, end = (y0 + y1) / 2, x0 + 8, x0 + 162
    degrees = min(max(degrees, least), most)
    at = lambda d: begin + (end - begin) * (d - least) / (most - least)
    drag(ui, (at(float(value or 0)), y), (at(degrees), y))
    print(limb, ui.status(), flush=True)


def main():
    binary, document, out, plan = sys.argv[1:5]
    display = sys.argv[5] if len(sys.argv) > 5 else ":87"
    os.makedirs(out, exist_ok=True)
    with open(plan, encoding="utf-8") as f:
        lines = [line.strip() for line in f if line.strip()]
    ui = Ui(binary, out, os.path.join(out, "assembled.w3d"), display, ["--open", document])
    try:
        ui.frames(3)
        ui.click("Top")
        ui.key("f")
        ui.click("Put together")
        settled(ui)
        picture(ui, "fits.png")
        for line in lines:
            if view := re.fullmatch(r"view (.+)", line):
                other = {"Back": "Front", "Left": "Right", "Bottom": "Top"}.get(view[1])
                ui.click(other or view[1], hold=["ctrl"] if other else [])
                ui.key("f")
                ui.frames(4)
                continue
            if line == "round":
                ui.click("Turn round")
                print(ui.status(), flush=True)
                settled(ui)
                continue
            if faces := re.fullmatch(r"faces (\d+) (\d+) > (\d+) (\d+)", line):
                x0, y0, x1, y1 = map(int, faces.groups())
                picture(ui, "before-faces.png")
                drag(ui, (x0, y0), (x1, y1))
                print(ui.status(), flush=True)
                if "is held on" not in ui.status():
                    raise Refused(line)
                settled(ui)
                continue
            joined = re.fullmatch(r"(.+?)(?: @ (\d+)( down)?)? > (.+?)(?: @ (\d+)( down)?)?", line)
            if not joined:
                continue
            ours, mine, over, theirs, which, down = joined.groups()
            first, there = marks(ui, ours, bool(over)), marks(ui, theirs, bool(down))
            if not first or not there:
                raise Refused(f"{line}: {len(first)} and {len(there)} of them")
            drag(ui, first[int(mine or 1) - 1], there[int(which or 1) - 1])
            print(ui.status(), flush=True)
            if "could not" in ui.status():
                raise Refused(line)
            settled(ui)
        picture(ui, "together.png")
        ui.click("Done")
        ui.click("3D")
        for line in lines:
            if bent := re.fullmatch(r"bend (.+) (\w+) (-?\d+)(?: in (-?\d+) (\d+))?", line):
                bend(ui, bent[1], bent[2], *(int(v) for v in bent.groups()[2:] if v))
            closed = re.fullmatch(r"close (.+) (\d+)", line)
            if closed:
                close(ui, closed[1], int(closed[2]))
        ui.key("ctrl+s")
        ui.expect("saved")
    except Refused:
        picture(ui, "where-it-stopped.png")
        raise
    finally:
        ui.close()
    print(ui.hand.report())


if __name__ == "__main__":
    main()
