"""Copies every piece of a 3MF with the pointer alone, and says how far off each is.

    python3 tools/ui_replica.py path/to/w3d MODEL.3mf OUT_DIR [DISPLAY]

It opens the model to work from, presses "Copy all", waits, and then goes down
the list pressing each piece and reading the card that says how far its copy is
from it. Nothing is typed but Ctrl+S. It writes `copy.w3d`, pictures, and
`copy.tsv` with a row for each piece, in millimetres.

The model is named on the command line, for the same reason as the document: a
display with no desktop on it has no file dialogue to ask with.
"""

import os
import subprocess
import sys
import time

from ui_drive import Refused, Ui

LIST_X = 120


def rows(ui):
    """The pieces whose row is on screen, by the eye each has."""
    out = {}
    for role, name, _, (_, y0, _, y1) in ui.widgets():
        verb, original, piece = name.partition(" original ")
        if role == "Button" and original and verb in ("Hide", "Show"):
            out[piece] = (y0 + y1) / 2
    return out


def label(ui, after):
    """What is written to the right of a label."""
    all_ = [(v or n, box) for r, n, v, box in ui.widgets() if r == "Label"]
    for text, (_, y0, x1, y1) in all_:
        if text == after:
            middle = (y0 + y1) / 2
            beside = [(b[0], t) for t, b in all_ if b[0] >= x1 and b[1] <= middle <= b[3]]
            return min(beside)[1] if beside else None
    return None


def on_row(ui, piece):
    """What the row of a piece says: how far off 95 % of its copy is, at most."""
    return next((v for r, n, v, _ in ui.widgets() if r == "Button" and n == piece and v), None)


def read(ui, piece):
    """How far off the copy of the piece just pressed is; nothing if it has none.

    The card still says what the last one was for a frame or two, so it is held
    to what the piece's own row says.
    """
    until = time.time() + 180
    while time.time() < until:
        ui.frames(3)
        card = [label(ui, what) for what in ("On average", "95 % within", "At worst")]
        if card[1] and on_row(ui, piece) == card[1]:
            return card
        if on_row(ui, piece) == "cannot":
            return None
    raise Refused(f"{piece} is still being measured")


def picture(ui, name):
    path = os.path.join(ui.dir, name)
    subprocess.run(["import", "-window", "root", path], env=ui.env, check=True)
    return path


def names(ui):
    seen = []
    last = None
    while True:
        here = rows(ui)
        seen += [n for n in here if n not in seen]
        if list(here) == last:
            return seen
        last = list(here)
        ui.wheel(3, LIST_X, max(here.values()) - 40)


def show(ui, piece):
    """Rolls the list until that piece is well inside it."""
    way, last = -3, None
    for _ in range(80):
        here = rows(ui)
        if piece in here:
            return
        if list(here) == last:
            way = -way
        last = list(here)
        ui.wheel(way, LIST_X, max(here.values()) - 40)
    raise Refused(f"{piece} is not in the list")


def press(ui, piece):
    """By where it is: its copy has the same name in the list of parts."""
    for _ in range(4):
        ui.click_at(LIST_X, rows(ui)[piece])
        ui.frames(2)
        if ui.status() == piece:
            return
        # A row at the edge of the list is half under it.
        ui.wheel(-1, LIST_X, max(rows(ui).values()) - 40)
        show(ui, piece)
    raise Refused(f"{piece} cannot be pressed")


def main():
    binary, model, out = sys.argv[1:4]
    display = sys.argv[4] if len(sys.argv) > 4 else ":87"
    os.makedirs(out, exist_ok=True)
    ui = Ui(binary, out, os.path.join(out, "copy.w3d"), display, ["--reference", model])
    ui._x("mousemove", "--window", ui.window, "800", "900")
    try:
        ui.frames(5)
        picture(ui, "original.png")
        began = time.time()
        ui.click("Copy all")
        while any(n == "Stop copying" for _, n, _, _ in ui.widgets()):
            time.sleep(0.5)
        ui.frames(10)
        took = time.time() - began
        picture(ui, "copy.png")
        ui.click("Colour by how far off")
        ui.frames(10)
        picture(ui, "off.png")
        pieces = names(ui)
        table = []
        for piece in reversed(pieces):
            show(ui, piece)
            press(ui, piece)
            table.append((piece, *(read(ui, piece) or (None, None, None))))
        table.reverse()
        ui.click("Colour by how far off")
        ui.key("Escape")
        ui.key("ctrl+s")
        ui.expect("saved")
    except Refused:
        picture(ui, "where-it-stopped.png")
        raise
    finally:
        ui.close()
    with open(os.path.join(out, "copy.tsv"), "w", encoding="utf-8") as f:
        f.write("piece\tmean\t95 %\tworst\n")
        for row in table:
            f.write("\t".join(v or "no copy" for v in row) + "\n")
    good = [r for r in table if r[1]]
    print(f"{len(good)} of {len(table)} pieces copied in {took:.0f} s, with one press")
    for piece, *_ in (r for r in table if not r[1]):
        print(f"  no copy: {piece}")
    print(ui.hand.report() if hasattr(ui.hand, "report") else f"{ui.actions} actions")


if __name__ == "__main__":
    main()
