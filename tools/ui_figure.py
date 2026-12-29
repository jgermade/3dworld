"""Builds an articulated figure in the modeller by pressing its controls.

    python3 tools/ui_figure.py robot target/release/w3d out/
    python3 tools/ui_figure.py mannequin target/release/w3d out/

A hard-edged robot or a smooth mannequin, about 150 units tall, facing -Y. Every
plate is typed in as a table of sections, painted and named by hand; one side is
mirrored into the other, limbs are given joints, and the result is posed. Both
are this project's own designs of a common kind of toy: plates over dark joints.
The build has to have OpenCASCADE behind it (`--features occt`).

Nothing here talks to the document. See `ui_drive.py`, and `ui_hand.py` for the
reckoning it prints at the end: what this would have asked of a person.
"""

import sys
import time

from ui_drive import Ui

LIMBS = (
    # group, the part it turns about, what else is in it: from the far end in.
    ("hand_l", "wrist_l", []),
    ("lowarm_l", "elbow_l", ["forearm_l", "hand_l"]),
    ("arm_l", "shoulder_l", ["uparm_l", "lowarm_l"]),
    ("footset_l", "ankle_l", ["foot_l"]),
    ("lowleg_l", "knee_l", ["shin_l", "kneecap_l", "footset_l"]),
    ("leg_l", "hip_l", ["thigh_l", "lowleg_l"]),
)


def assemble(ui, extra, head):
    """Hand in forearm in arm, foot in shin in leg, each with its joint, and
    then the other side."""
    for group, joint, rest in LIMBS:
        ui.group(group, joint, *rest, *extra.get(group, []))
        ui.joint(group, joint)
    ui.mirror("arm_l", "leg_l")
    ui.group("head", "neck", *head)
    ui.joint("head", "neck")


def balls(ui, colour, *joints):
    for name, size, at in joints:
        ui.ball(name, size, at, colour)


def mannequin(ui):
    white, black = "White", "Black"

    # The dark core first, and the plates over it.
    ui.shape("neck", [(119, 7.5, 7.5, 0, 1), (124, 6, 6, 0, 0.8), (131, 5.8, 5.8, 0, 0)], black)
    ui.shape("waist", [(89, 13, 9, 0, 0.4), (95, 15, 10.5, 0, 0.2), (102, 16, 11, 0, 0)], black)
    ui.shape("skull", [(129.5, 6.6, 8, 0, -2.4), (133.5, 10.6, 13.4, 0, -1.2), (139.5, 13.8, 17.4, 0, 0),
                       (145.5, 13.2, 16.8, 0, 0.5)], white, corners=12, top=5, bottom=1)
    ui.shape("chest", [(97.5, 17.5, 11.5, 0, 0.2), (104, 21.5, 14.5), (112, 26.5, 16.6, 0, 0.2),
                       (118, 26.5, 14.6, 0, 0.8), (121.5, 17, 10.5, 0, 1.1)], white, corners=38, top=1.2, bottom=1)
    ui.shape("pec_l", [(108.6, 11, 4.4, 6.2, -6.2), (111.5, 12.4, 6, 6.4, -6.2), (117, 11.6, 5, 6.4, -5)],
             white, corners=45, top=1.6, bottom=1)
    ui.mirror("pec_l")
    ui.shape("abdomen", [(85, 16.4, 11.4, 0, 0.3), (90.5, 15, 10.6, 0, 0.2), (95, 16.2, 11.2, 0, 0.1)],
             white, corners=35, top=0.9, bottom=0.9)
    ui.shape("pelvis", [(71.5, 6.4, 9.6, 0, 0.3), (75.5, 11, 13, 0, 0.4), (80, 19.4, 14.4, 0, 0.5),
                        (84, 19, 12.8, 0, 0.4)], white, corners=22, top=1, bottom=1)

    balls(ui, black,
          ("hip_l", 11, (8.4, 0.4, 75.5)), ("knee_l", 7.8, (8.8, 0.3, 43.4)), ("ankle_l", 5, (8.8, 1, 8.4)),
          ("shoulder_l", 9, (15.6, 0.7, 117)), ("elbow_l", 6, (19.8, 0.5, 96)), ("wrist_l", 4, (20.2, -0.2, 75)))

    ui.shape("cap_l", [(110, 9.6, 10.6, 19.4, 0.6), (115, 10.6, 11.8, 19, 0.6), (118.5, 9.4, 10.6, 18.2, 0.7)],
             white, corners=12, top=3.4, bottom=0.6)
    ui.shape("uparm_l", [(98.5, 6.8, 7.4, 19.8, 0.5), (104, 7.8, 8.8, 19.8, 0.5), (110, 7.6, 8.6, 19.6, 0.5)],
             white, corners=10, top=0.8, bottom=0.8)
    ui.shape("forearm_l", [(77, 4.8, 5.2, 20.2, -0.2), (85, 6.6, 7, 20.1, 0), (90.5, 7.6, 8.2, 20, 0.3),
                           (94, 6.8, 7.2, 19.9, 0.4)], white, corners=10, top=0.8, bottom=0.6)
    ui.shape("thigh_l", [(47, 8.2, 9, 8.8, 0.3), (55, 10.2, 11.8, 9, 0.1), (65, 12.6, 14.6, 9.3, 0.3),
                         (72, 12, 14, 9.6, 0.6)], white, corners=12, top=3, bottom=1)
    ui.shape("kneecap_l", [(40.6, 5, 3, 8.8, -3.2), (43.6, 6.4, 4, 8.8, -3.2), (47, 5.4, 3, 8.8, -3.4)],
             white, corners=20, top=1, bottom=1)
    ui.shape("shin_l", [(11, 5.8, 6.4, 8.8, 1), (19, 6.8, 8, 8.8, 1.3), (30, 9, 11, 8.9, 1.8),
                        (37, 8.6, 9.6, 8.9, 0.9), (40, 7.6, 8, 8.8, 0.5)], white, corners=10, top=0.8, bottom=0.6)
    ui.shape("foot_l", [(0, 7.6, 22, 9, -5.4), (2.6, 8, 21.6, 9, -5.4), (4.8, 6.8, 14.5, 8.9, -2.2),
                        (7.2, 5.6, 7.4, 8.8, 0.8)], white, corners=25, top=0.8)

    # An open hand, black as a glove. One finger, and the rest from it.
    ui.shape("palm_l", [(66, 2.8, 7.4, 20.2, -0.2), (69.5, 3.4, 7.8, 20.2, -0.2), (73, 3, 4.6, 20.2, -0.2)],
             black, corners=40, top=0.8, bottom=0.6)
    ui.shape("finger0_l", [(59.4, 1.5, 1.4, 19.6, -3), (63, 1.8, 1.7, 20, -3), (66.8, 2, 1.8, 20.2, -3)],
             black, corners=20, top=0.5, bottom=0.6)
    for i, (y, z) in enumerate(((-1.1, 62.2), (0.8, 62.6), (2.6, 63.6)), 1):
        ui.again(f"finger{i}_l", (None, y, z))
    ui.shape("thumb_l", [(62.6, 1.7, 1.7, 19.4, -6.2), (66, 2, 2.1, 19.8, -5.4), (70.4, 2.2, 2.4, 20.2, -3.2)],
             black, corners=20, top=0.5, bottom=0.6)

    assemble(ui, {
        "hand_l": ["palm_l", "thumb_l"] + [f"finger{i}_l" for i in range(4)],
        "arm_l": ["cap_l"],
    }, ["skull"])
    ui.shot("mannequin-standing-front", "Front")
    ui.shot("mannequin-standing")
    ui.save()

    # Down on the right knee, the left foot flat in front. Any order will do:
    # each limb bends about its own joint, wherever that has got to.
    ui.pose("leg_l", (-102, -6, 0))
    ui.pose("lowleg_l", (102, 0, 0))
    ui.pose("leg_r", (4, -4, 0))
    ui.pose("lowleg_r", (94, 0, 0))
    ui.pose("footset_r", (44, 0, 0))
    ui.pose("arm_l", (-34, -10, 0))
    ui.pose("lowarm_l", (-58, 0, 0))
    ui.pose("arm_r", (20, 14, 0))
    ui.pose("lowarm_r", (-28, 0, 0))
    ui.pose("head", (12, 0, 24))
    ui.stand()
    ui.shot("mannequin-kneeling")
    ui.shot("mannequin-kneeling-front", "Front")
    ui.save()


def robot(ui):
    red, black = "Red", "Black"
    hard = dict(faceted=True, corners=45)

    ui.shape("neck", [(120, 8, 8, 0, 0.8), (131, 6.6, 6.6, 0, 0.2)], black)
    ui.shape("waist", [(84, 12, 9), (101, 14, 10)], black)
    # A tall head with a flat face and nothing on it.
    ui.shape("skull", [(129, 7.4, 9.6, 0, -1.4), (132.5, 10.6, 14, 0, -0.6), (141, 13, 16.4), (149, 11.8, 14.6, 0, 0.3)],
             red, top=1.6, bottom=0.6, **hard)
    ui.shape("chest", [(97, 17.5, 13), (103, 21.5, 15), (113, 28, 17), (120, 26.5, 14.6, 0, 0.4), (123, 18, 11, 0, 0.6)],
             red, top=0.8, bottom=0.8, **hard)
    ui.shape("plate", [(104, 14.5, 4, 0, -7.4), (110, 19.5, 5, 0, -8), (118.5, 18, 4, 0, -6.6)],
             red, top=0.7, bottom=0.7, **hard)
    ui.shape("abdomen", [(85.5, 14.4, 11.6), (91, 13, 10.8), (96, 14.6, 11.6)], red, top=0.6, bottom=0.6, **hard)
    ui.shape("pelvis", [(70.5, 7, 10), (75, 12, 13.6), (80.5, 21, 14.8), (84.5, 18.6, 12.8)],
             red, top=0.7, bottom=0.7, **hard)

    balls(ui, black,
          ("hip_l", 11.4, (8.8, 0, 75.5)), ("knee_l", 8.4, (9.2, 0.2, 44)), ("ankle_l", 6, (9.2, 1, 9)),
          ("shoulder_l", 10, (16, 0.4, 117)), ("elbow_l", 6.8, (20.6, 0.3, 96.5)), ("wrist_l", 5, (20.8, 0, 76)))

    ui.shape("pad_l", [(111.5, 9.4, 11.4, 20.6, 0.4), (117, 10.8, 13, 20.4, 0.4), (122, 7.6, 10, 18.8, 0.4)],
             red, top=0.8, bottom=0.6, **hard)
    ui.shape("uparm_l", [(98.6, 7, 7.8, 20.6, 0.3), (105, 8, 9, 20.6, 0.3), (112, 6.6, 7.8, 20.4, 0.3)],
             red, top=0.4, bottom=0.6, **hard)
    ui.shape("forearm_l", [(82.5, 6.6, 7.4, 20.8, 0), (88.5, 9, 10, 20.8, 0.2), (95, 7.4, 8.2, 20.6, 0.4)],
             red, top=0.5, bottom=0.5, **hard)
    ui.shape("cuff_l", [(77.4, 7, 7.8, 20.8, 0), (81, 7.6, 8.4, 20.8, 0)], red, top=0.4, bottom=0.4, **hard)
    ui.shape("thigh_l", [(48.4, 8.8, 9.6, 9.2, 0.2), (56, 11, 12.4, 9.4, 0), (67, 13.2, 15, 9.7, 0.2), (74, 11.6, 13.4, 9.9, 0.3)],
             red, top=1.4, bottom=0.7, **hard)
    ui.shape("kneecap_l", [(40.6, 5.6, 3.4, 9.2, -3.6), (44.4, 7.4, 4.6, 9.2, -3.6), (48.4, 6, 3.4, 9.2, -3.8)],
             red, top=0.6, bottom=0.6, **hard)
    ui.shape("shin_l", [(12, 6.8, 7.4, 9.2, 1), (20, 7.8, 9, 9.2, 1.2), (31, 10.4, 12, 9.4, 1.4), (39.6, 8.4, 9.4, 9.3, 0.6)],
             red, top=0.5, bottom=0.5, **hard)
    ui.shape("greave_l", [(14, 3.6, 2.6, 9.2, -2.6), (20, 4.6, 3, 9.2, -3), (26, 3.2, 2.6, 9.3, -3.6)],
             black, top=0.5, bottom=0.5, **hard)
    ui.shape("foot_l", [(0, 8.6, 23, 9.4, -5), (3, 9, 22.4, 9.4, -5), (5.4, 7.6, 14, 9.3, -1.6), (8, 6.4, 8.4, 9.2, 0.8)],
             red, top=0.5, **hard)

    # A fist: a block, and one knuckle after another.
    ui.shape("palm_l", [(65, 5.4, 8.2, 21.4, 0), (69, 6, 9, 21.4, 0), (73.6, 4.4, 6, 21, 0)],
             black, top=0.6, bottom=0.6, **hard)
    ui.shape("finger0_l", [(64.4, 3.4, 1.9, 18.4, -3.2), (67.4, 4, 2.1, 18.2, -3.2), (70, 3.2, 1.9, 18.4, -3.2)],
             black, top=0.4, bottom=0.4, **hard)
    for i, y in enumerate((-1.1, 1, 3.1), 1):
        ui.again(f"finger{i}_l", (None, y, None))
    ui.shape("thumb_l", [(68.6, 2.6, 2.4, 18.6, -5.2), (71, 3, 2.8, 19.2, -5), (73.4, 2.4, 2.4, 20, -4)],
             black, top=0.4, bottom=0.4, **hard)

    assemble(ui, {
        "hand_l": ["palm_l", "thumb_l"] + [f"finger{i}_l" for i in range(4)],
        "lowarm_l": ["cuff_l"],
        "arm_l": ["pad_l"],
        "lowleg_l": ["greave_l"],
    }, ["skull"])
    ui.shot("robot-standing-front", "Front")
    ui.shot("robot-standing")
    ui.save()

    # The right fist up, the weight on the left leg.
    ui.pose("arm_r", (0, 80, 0))
    ui.pose("lowarm_r", (-8, 88, 0))
    ui.pose("arm_l", (6, -14, 0))
    ui.pose("lowarm_l", (-24, 0, 0))
    ui.pose("leg_r", (-10, 9, 0))
    ui.pose("lowleg_r", (14, 0, 0))
    ui.pose("leg_l", (4, -7, 0))
    ui.pose("head", (0, 0, -14))
    ui.stand()
    ui.shot("robot-greeting")
    ui.shot("robot-greeting-front", "Front")
    ui.save()


FIGURES = {"robot": robot, "mannequin": mannequin}


def main():
    name, binary, out = sys.argv[1:4]
    ui = Ui(binary, out, f"{out}/{name}.w3d", *sys.argv[4:5])
    start = time.time()
    try:
        # The window opens on a box that is no part of this.
        ui.key("ctrl+a")
        ui.key("Delete")
        ui.click("Lines on the solids")
        FIGURES[name](ui)
        print(f"{name}: {ui.actions} presses in {time.time() - start:.0f} s")
        print(ui.hand.report())
    except BaseException:
        ui.shot("where-it-stopped")
        raise
    finally:
        ui.close()


if __name__ == "__main__":
    main()
