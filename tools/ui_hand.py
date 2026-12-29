"""What a session with the window would have asked of a person's hands.

The driver never tires and never has to find a button, so "a script managed it"
says nothing about whether anybody would want to. This watches the same pointer
moves and key presses and prices them with the keystroke-level model of Card,
Moran and Newell (1980): a time for each press, for each move of the pointer,
for each change between mouse and keyboard, and for each decision. A move is
priced by Fitts's law, from how far it was and how big the thing at the end is.

These are the textbook times of someone who knows the program and makes no
mistakes. Nobody has been timed. They are for comparing one way of doing a thing
with another, and for finding the presses that are too small or too far.
"""

import math
from collections import defaultdict

KEY = 0.28  # one key, by an average typist who is not a secretary
BUTTON = 0.20  # the mouse button, down and up
NOTCH = 0.20  # one notch of the wheel; not in the model, taken as a button
HOMING = 0.40  # the hand from the mouse to the keyboard, or back
DECIDING = 1.35  # before each control chosen and each value typed
SMALL = 24  # pixels: the least a target may measure under WCAG 2.2, 2.5.8
FAR = 800  # pixels: half the window the figures are made in


def pointing(distance, size):
    return 0.1 + 0.15 * math.log2(distance / size + 1)


class Hand:
    def __init__(self):
        self.at = self.pressed_from = (0, 0)
        self.on = "mouse"
        self.step = "other"
        self.seconds = defaultdict(float)
        self.deciding = 0.0
        self.clicks = self.keys = self.drags = 0
        self.travel = 0.0
        self.small = defaultdict(int)
        self.far = defaultdict(int)
        self.parts = 0

    def _spend(self, seconds, device, decides=False):
        if device != self.on:
            seconds += HOMING
            self.on = device
        if decides:
            self.deciding += DECIDING
            seconds += DECIDING
        self.seconds[self.step] += seconds

    def move(self, x, y):
        self.at = (x, y)

    def press(self, widgets):
        """`widgets` as the driver reads them, at the moment of the press."""
        x, y = self.at
        under = [
            (min(x1 - x0, y1 - y0), name)
            for role, name, _, (x0, y0, x1, y1) in widgets
            if role in ("Button", "SpinButton", "TextInput", "CheckBox")
            and x0 <= x <= x1 and y0 <= y <= y1
        ]
        # A point in the view is as big as it takes to hit it on purpose.
        size, name = min(under, default=(12, ""))
        distance = math.dist(self.pressed_from, self.at)
        self.pressed_from = self.at
        self.clicks += 1
        self.travel += distance
        if name and size < SMALL:
            self.small[name] += 1
        if distance > FAR:
            self.far[name or "the view"] += 1
        self._spend(pointing(distance, max(size, 1)) + BUTTON, "mouse", decides=True)

    def wheel(self, notches):
        self._spend(notches * NOTCH, "mouse")

    def type(self, text):
        self.keys += len(text)
        self._spend(len(text) * KEY, "keyboard", decides=True)

    def key(self, chord):
        pressed = chord.count("+") + 1
        self.keys += pressed
        self._spend(pressed * KEY, "keyboard")

    def watch(self, args, widgets):
        """One call to xdotool, as the driver makes it."""
        what, rest = args[0], args[1:]
        if what == "mousemove":
            self.move(float(rest[-2]), float(rest[-1]))
        elif what == "mousedown":
            self.press(widgets())
        elif what == "click":
            self.wheel(int(rest[rest.index("--repeat") + 1]))
        elif what == "type":
            self.type(rest[-1])
        elif what == "key":
            for chord in rest:
                self.key(chord)
        elif what == "keydown":
            self.key(rest[0])

    def report(self):
        total = sum(self.seconds.values())
        lines = [
            f"{self.clicks} clicks, {self.keys} keys, {self.travel / 1000:.0f} thousand pixels of pointer",
            f"a practised person: about {total / 60:.0f} min, {self.deciding / 60:.0f} of them deciding",
        ]
        if self.parts:
            lines.append(f"{total / self.parts:.0f} s and {self.clicks / self.parts:.1f} clicks for each of {self.parts} parts")
        for step, seconds in sorted(self.seconds.items(), key=lambda kv: -kv[1]):
            lines.append(f"  {step:<10} {seconds / 60:5.1f} min  {100 * seconds / total:3.0f}%")

        def most(counts):
            top = sorted(counts.items(), key=lambda kv: -kv[1])[:6]
            return ", ".join(f"{name} ×{n}" for name, n in top) or "none"

        lines.append(f"under {SMALL} px: {sum(self.small.values())} presses ({most(self.small)})")
        lines.append(f"over {FAR} px away: {sum(self.far.values())} presses ({most(self.far)})")
        return "\n".join(lines)
