"""Puts parts together with the pointer alone: drags each from where it fits.

    python3 tools/ui_assemble.py path/to/w3d DOCUMENT.w3d OUT_DIR PLAN [DISPLAY]

PLAN has a line for each part to bring, as `hollow of piece 33 > ball of piece 3
@ 2`: what is dragged, where it is let go, and, of several there that are alike,
which one from the left (or, with `down`, from the top) as seen from above. `close piece 3 80` afterwards presses
that part, selects the whole of it and slides *Close* so far. It writes
`assembled.w3d` and a picture of each stage.
"""

import os
import re
import sys

from ui_drive import Refused, Ui
from ui_replica import picture


def marks(ui, name, down=False):
    """Where that is, from the left or from the top; there may be several."""
    kind, part = re.fullmatch(r"((?:ball|hollow)(?: pins)?) of (.+)", name).groups()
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
            joined = re.fullmatch(r"(.+?) > (.+?)(?: @ (\d+)( down)?)?", line)
            if not joined:
                continue
            ours, theirs, which, down = joined.groups()
            first, there = marks(ui, ours), marks(ui, theirs, bool(down))
            if not first or not there:
                raise Refused(f"{line}: {len(first)} and {len(there)} of them")
            drag(ui, first[0], there[int(which or 1) - 1])
            print(ui.status(), flush=True)
            if "could not" in ui.status():
                raise Refused(line)
            settled(ui)
        picture(ui, "together.png")
        ui.click("Done")
        ui.click("3D")
        for line in lines:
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
