"""Builds an articulated figure in the modeller by pressing its controls.

    python3 tools/ui_figure.py robot target/release/w3d out/
    python3 tools/ui_figure.py mannequin target/release/w3d out/

A hard-edged robot or a smooth mannequin, about 150 units tall, facing -Y. Every
plate is typed in as a table of sections, painted and named by hand; one side is
followed by the other as it is made, limbs are given joints, and the result is posed. Both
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
    """Hand in forearm in arm, foot in shin in leg, each with its joint. The
    other side follows, and from here on the two go their own ways."""
    for group, joint, rest in LIMBS:
        ui.group(group, joint, *rest, *extra.get(group, []))
        ui.joint(group, joint)
    ui.group("head", "neck", *head)
    ui.joint("head", "neck")
    ui.click("Symmetry")
    ui.expect("one side at a time")


def balls(ui, colour, *joints):
    for name, size, at in joints:
        ui.ball(name, size, at, colour)


def katana(ui, colour):
    """Along -Y through the left fist, blade forward, its edge down."""
    blade = [(0, 0), (30, 1), (60, 4), (84, 9), (90, 13), (82, 12.4), (58, 8), (29, 4.6), (0, 3.4)]
    # Drawn lengthways along X; the second turn points it forward.
    ui.plate("blade_l", blade, (1.1, 74, 9), (19.6, -47, 71), colour, turn=[(90, 0, 0), (0, 0, -90)])
    ui.rod("guard_l", (6.4, 1.2, 6.4), (19.6, -9.6, 67.8), colour, turn=(90, 0, 0))
    ui.rod("grip_l", (2.6, 24, 2.6), (19.6, 2.4, 67.8), colour, turn=(90, 0, 0))
    ui.group("katana_l", "blade_l", "guard_l", "grip_l")


def pistol(ui, colour):
    """In the left fist of an arm that hangs: it points at the floor, and
    forward once the arm is raised."""
    ui.box("slide_l", (2.8, 3.8, 17), (19.4, -8.2, 62.5), colour, bevel=0.5)
    ui.rod("muzzle_l", (1.6, 1.6, 2), (19.4, -8.6, 53.4), colour)
    ui.box("handle_l", (2.4, 11, 4), (19.4, -1.5, 68.6), colour, bevel=0.5)
    ui.box("trigger_l", (1, 3.4, 4.6), (19.4, -5, 64), colour, bevel=0.3)
    ui.group("pistol_l", "slide_l", "muzzle_l", "handle_l", "trigger_l")


def mannequin(ui):
    white, black = "White", "Black"

    # A black core runs through every limb, and the shells over it leave a gap
    # of less than a unit where one ends and the next begins.
    ui.shape("neck", [(119.5, 9, 9, 0, 1.4), (122.6, 7.4, 7.4, 0, 1.2), (130, 6.2, 6.2, 0, 0.2)], black)
    ui.shape("core", [(74, 11, 10, 0, 0.4), (84, 15.4, 10.6, 0, 0.3), (95, 13.4, 9.4, 0, 0.1),
                      (104, 18, 12.2, 0, 0.1), (117, 21, 12, 0, 0.6)], black)
    ui.shape("skull", [(128.4, 5.8, 6.8, 0, -3.4), (132, 9.4, 11.8, 0, -2), (137, 12.8, 16, 0, -0.6),
                       (142, 14.8, 18.4, 0, 0.4), (146.5, 14.4, 17.8, 0, 0.8)], white, top=5.4, bottom=0.8)
    ui.shape("face", [(130.4, 5.4, 4, 0, -5.3), (133, 7.8, 4.4, 0, -6), (138, 9.8, 5, 0, -6.55),
                      (143, 10.4, 5, 0, -6.6), (147, 8.6, 4, 0, -6.2)], white, corners=15, top=1.2, bottom=0.8)
    ui.shape("chest", [(104.4, 21.4, 14.2, 0, 0), (111, 26, 16.4, 0, 0.2), (117.6, 26.4, 14.8, 0, 0.8),
                       (121.4, 17.5, 11, 0, 1.1)], white, corners=36, top=1.2, bottom=0.8)
    ui.shape("pec_l", [(107, 11, 5, 6.1, -5.1), (111, 12.5, 7.2, 6.3, -5.1), (115.6, 12.5, 7, 6.3, -4.4),
                       (119.4, 10.6, 5, 5.8, -2.8)], white, corners=60, top=1.4, bottom=1.4)
    ui.shape("ribs", [(97.4, 16.6, 11.4, 0, 0.1), (100.6, 18.6, 12.8), (103.6, 20.8, 13.8)],
             white, corners=34, top=0.4, bottom=0.6)
    ui.shape("belly", [(85.4, 16.8, 11.8, 0, 0.3), (90.6, 14.8, 10.8, 0, 0.2), (96, 16, 11.2, 0, 0.1)],
             white, corners=30, top=0.6, bottom=0.6)
    ui.shape("belt", [(79.4, 19.6, 14, 0, 0.4), (82, 20.6, 14.4, 0, 0.4), (84.4, 18.8, 12.8, 0, 0.3)],
             white, corners=30, top=0.4, bottom=0.6)
    ui.shape("pelvis", [(70.4, 5.6, 9.8, 0, 0.3), (74, 7, 13, 0, 0.3), (78.4, 10.4, 14.2, 0, 0.4)],
             white, corners=34, top=0.4, bottom=1)

    balls(ui, black,
          ("hip_l", 11, (8.4, 0.4, 75.5)), ("knee_l", 7.8, (8.8, 0.3, 43.4)), ("ankle_l", 5, (8.8, 1, 8.4)),
          ("shoulder_l", 9, (15.6, 0.7, 117)), ("elbow_l", 6.2, (19.8, 0.5, 96)), ("wrist_l", 4, (20.2, -0.2, 75)))

    ui.shape("cap_l", [(110.4, 9.6, 10.6, 19.4, 0.6), (115, 10.6, 11.8, 19, 0.6), (118.5, 9.4, 10.6, 18.2, 0.7)],
             white, corners=12, top=3.4, bottom=0.6)
    ui.shape("armcore_l", [(98, 5.4, 6, 19.8, 0.5), (113, 6.4, 7.2, 19.5, 0.5)], black)
    ui.shape("uparm_l", [(98.8, 6.8, 7.4, 19.8, 0.5), (104, 7.8, 8.8, 19.8, 0.5), (108.6, 7.8, 8.8, 19.6, 0.5)],
             white, corners=10, top=0.4, bottom=0.8)
    ui.shape("forearm_l", [(77.6, 4.8, 5.2, 20.2, -0.2), (85, 6.6, 7, 20.1, 0), (90.5, 7.6, 8.2, 20, 0.3),
                           (94, 6.8, 7.2, 19.9, 0.4)], white, corners=10, top=0.8, bottom=0.5)
    ui.shape("inlay_l", [(80, 1.6, 2.4, 22.35, -0.1), (86, 1.8, 3, 22.95, 0.1), (92, 1.8, 3.4, 23.1, 0.3)],
             black, corners=30, top=0.8, bottom=0.8)
    ui.shape("cuff_l", [(74.6, 5.2, 5.6, 20.2, -0.2), (76.8, 5, 5.4, 20.2, -0.2)], black, top=0.3, bottom=0.4)

    ui.shape("legcore_l", [(46, 6.2, 6.6, 8.8, 0.3), (72, 9.4, 10.6, 9.6, 0.5)], black)
    ui.shape("thighcap_l", [(64.9, 12.7, 14.7, 9.4, 0.4), (69, 12.9, 14.9, 9.6, 0.5), (72.6, 11.6, 13.6, 9.8, 0.6)],
             white, corners=12, top=2.8, bottom=0.3)
    ui.shape("thigh_l", [(47.8, 8.2, 9, 8.8, 0.3), (55, 10.2, 11.8, 9, 0.1), (63.9, 12.4, 14.4, 9.3, 0.3)],
             white, corners=12, top=0.3, bottom=1)
    ui.shape("kneerim_l", [(39.8, 6.4, 3, 8.8, -2.7), (43.6, 7.8, 4, 8.8, -2.8), (47.8, 6.8, 3, 8.8, -3)],
             black, corners=20, top=0.8, bottom=0.8)
    ui.shape("kneecap_l", [(40.6, 5, 3, 8.8, -3.4), (43.6, 6.4, 4, 8.8, -3.5), (47, 5.4, 3, 8.8, -3.6)],
             white, corners=20, top=1, bottom=1)
    ui.shape("shin_l", [(12, 6, 6.6, 8.8, 1), (19, 6.8, 8, 8.8, 1.3), (30, 9, 11.2, 8.9, 1.9),
                        (37, 8.6, 9.6, 8.9, 0.9), (40, 7.6, 8, 8.8, 0.5)], white, corners=10, top=0.8, bottom=0.4)
    ui.shape("anklet_l", [(8.6, 6.6, 7.8, 8.8, 1), (11, 6.5, 7.4, 8.8, 1)], black, top=0.4, bottom=0.6)
    ui.shape("foot_l", [(0, 7.4, 13.4, 9, -0.9), (2.6, 7.8, 13.2, 9, -0.9), (5, 6.8, 11, 8.9, -0.6),
                        (7.6, 5.4, 7.2, 8.8, 0.8)], white, corners=28, top=0.6)
    ui.shape("arch_l", [(0.5, 6.4, 6, 9.05, -8), (3.6, 5.8, 5, 9, -7.6)], black, corners=28)
    ui.shape("toe_l", [(0, 7.6, 8, 9.1, -12.2), (2.2, 7.6, 7.8, 9.1, -12.2), (4, 6.4, 5.6, 9.1, -11.4)],
             white, corners=24, top=0.6)

    # A fist that has room for a handle. One finger, and the rest from it.
    ui.shape("palm_l", [(65, 4.4, 7.6, 21, -0.2), (69, 5, 8.2, 21, -0.2), (73, 3.8, 5, 20.6, -0.2)],
             black, corners=40, top=0.8, bottom=0.8)
    ui.shape("finger0_l", [(65, 3.4, 1.9, 18.6, -3), (67.8, 4, 2, 18.4, -3), (70.2, 3.2, 1.8, 18.8, -3)],
             black, corners=25, top=0.6, bottom=0.6)
    for i, y in enumerate((-1, 1, 2.9), 1):
        ui.again(f"finger{i}_l", (None, y, None))
    ui.shape("thumb_l", [(66.8, 2.2, 2.2, 18.8, -4.8), (69.6, 2.4, 2.6, 19.4, -4.6), (72, 2.2, 2.2, 20, -3.4)],
             black, corners=20, top=0.6, bottom=0.6)
    katana(ui, black)

    assemble(ui, {
        "hand_l": ["palm_l", "thumb_l", "katana_l"] + [f"finger{i}_l" for i in range(4)],
        "lowarm_l": ["inlay_l", "cuff_l"],
        "arm_l": ["cap_l", "armcore_l"],
        "footset_l": ["anklet_l", "arch_l", "toe_l"],
        "lowleg_l": ["kneerim_l"],
        "leg_l": ["thighcap_l", "legcore_l"],
    }, ["skull", "face"])
    ui.delete("katana_l")
    ui.shot("mannequin-standing-front", "Front")
    ui.save()

    # The sword over the right shoulder, the other fist at the hip.
    ui.pose("arm_r", (-28, -44, -22))
    ui.pose("lowarm_r", (-140, 0, 0))
    ui.pose("hand_r", (-24, 13, 31))
    ui.pose("arm_l", (50, -10, -37))
    ui.pose("lowarm_l", (-85, 0, 0))
    ui.pose("hand_l", (0, 28, 0))
    ui.pose("leg_l", (-10, -13, 0))
    ui.pose("lowleg_l", (10, 0, 0))
    ui.pose("footset_l", (0, 13, 0))
    ui.pose("leg_r", (4, 12, 0))
    ui.pose("lowleg_r", (6, 0, 0))
    ui.pose("footset_r", (-8, -12, 0))
    ui.pose("head", (6, 0, 12))
    ui.stand()
    ui.shot("mannequin-sword")
    ui.shot("mannequin-sword-front", "Front")
    ui.save()


def robot(ui):
    red, black = "Red", "Black"
    hard = dict(faceted=True, corners=45)

    ui.shape("neck", [(119.5, 11, 9.4, 0, 0.6), (124.4, 9.4, 8.4, 0, 0.6), (131, 6.6, 6.6, 0, 0.2)], black, **hard)
    ui.shape("core", [(73, 11, 10), (84, 12, 9), (96, 11, 8.6), (106, 18, 10.4), (118, 23, 11)], black, **hard)
    # A tall head with a flat face plate and nothing on it.
    ui.shape("skull", [(129, 8.6, 10, 0, -1.4), (131.6, 11.6, 14.4, 0, -0.8), (138, 13.4, 16.6),
                       (145, 13.4, 16.6, 0, 0.2), (148.6, 11, 13.4, 0, 0.6)], red, top=0.8, bottom=0.4, **hard)
    ui.shape("face", [(131.8, 7, 3, 0, -6.8), (134.4, 9.2, 3, 0, -7.05), (138, 9.6, 3, 0, -7.2),
                      (145, 9.6, 3, 0, -7), (147.4, 7.6, 3, 0, -6)], red, top=0.4, bottom=0.4, **hard)

    # The chest is a block with a plate on it, and an arch cut out below both.
    ui.shape("chest", [(100.6, 20.4, 14.6), (106, 25.4, 17), (115.6, 27.6, 17.2), (120.4, 25.4, 14.8, 0, 0.3),
                       (122.4, 19.4, 12, 0, 0.5)], red, top=0.5, bottom=0.5, **hard)
    ui.shape("cutter", [(97, 15, 9, 0, -8), (103, 11.4, 9, 0, -8), (106, 6, 9, 0, -8)], "Grey", **hard)
    ui.cut("chest", "cutter")
    ui.shape("plate", [(101.4, 16, 4, 0, -6.6), (107, 20, 5, 0, -7.5), (116, 21, 4.6, 0, -7.5), (120.4, 16.6, 3, 0, -6.5)],
             red, top=0.4, bottom=0.4, **hard)
    ui.shape("cutter", [(97, 13.4, 9, 0, -8), (102.6, 10, 9, 0, -8), (105.4, 5, 9, 0, -8)], "Grey", **hard)
    ui.cut("plate", "cutter")
    ui.shape("side_l", [(99.6, 3.6, 10, 11.2, 0.8), (104.6, 4.6, 12, 12.7, 0.8), (110, 3.6, 10.6, 14, 0.8)],
             red, top=0.5, bottom=0.5, **hard)
    ui.shape("belly", [(86.4, 14, 10.4), (91.6, 12.4, 9.8), (98.6, 14, 10.4)], red, top=0.4, bottom=0.4, **hard)
    ui.shape("column", [(87, 6.4, 4, 0, -4.2), (92, 7.4, 4.4, 0, -4), (101.6, 6.4, 4, 0, -4)],
             red, top=1, bottom=0.5, **hard)
    ui.shape("belt", [(79.8, 20.6, 14.4), (82.8, 23.6, 15.6), (85.4, 20.6, 13.2, 0, 0.2)],
             red, top=0.4, bottom=0.4, **hard)
    ui.shape("pelvis", [(69.6, 6.6, 10.4), (74, 8.6, 13.8), (78.8, 12, 14.8)], red, top=0.4, bottom=0.7, **hard)

    balls(ui, black,
          ("hip_l", 11.4, (8.8, 0, 75.5)), ("knee_l", 8.4, (9.2, 0.2, 44)), ("ankle_l", 6, (9.2, 1, 9)),
          ("shoulder_l", 10, (16, 0.4, 117)), ("elbow_l", 7, (20.6, 0.3, 96.5)), ("wrist_l", 5, (20.8, 0, 75)))

    ui.shape("armcore_l", [(98, 5.4, 6, 20.6, 0.3), (114, 6.4, 7.4, 20.2, 0.3)], black, **hard)
    ui.shape("pad_l", [(112.4, 9.4, 11.6, 20.8, 0.4), (117.4, 10.8, 13, 20.6, 0.4), (122.2, 7.6, 10, 19, 0.4)],
             red, top=0.7, bottom=0.5, **hard)
    ui.shape("padfront_l", [(113.6, 3.6, 2, 19.4, -5), (117.2, 4.2, 2, 19.2, -5.6), (120.8, 3.4, 2, 18.6, -4.6)],
             black, top=0.4, bottom=0.4, **hard)
    ui.shape("uparm_l", [(98.8, 7, 7.8, 20.6, 0.3), (105, 8.2, 9.2, 20.6, 0.3), (110.8, 7.2, 8.4, 20.5, 0.3)],
             red, top=0.4, bottom=0.6, **hard)
    ui.shape("lowcore_l", [(77, 5.6, 6.2, 20.8, 0), (94, 5.6, 6.2, 20.7, 0.2)], black, **hard)
    ui.shape("forearm_l", [(83, 7, 7.8, 20.8, 0), (89, 9, 10, 20.8, 0.2), (95, 7.4, 8.4, 20.6, 0.4)],
             red, top=0.5, bottom=0.4, **hard)
    ui.shape("fin_l", [(86, 2, 5, 24.6, 0.3), (92, 2.6, 6.4, 25.1, 0.6), (100, 1.6, 3, 25.6, 1.6)],
             red, top=0.5, bottom=0.6, **hard)
    ui.shape("cuff_l", [(77, 7.4, 8.2, 20.8, 0), (80, 8, 8.8, 20.8, 0)], red, top=0.4, bottom=0.4, **hard)

    ui.shape("legcore_l", [(47, 6.4, 7, 9.2, 0.2), (72, 9.6, 11, 9.9, 0.2)], black, **hard)
    ui.shape("thighcap_l", [(65.4, 12.8, 14.8, 9.7, 0.2), (70, 13.8, 15.8, 9.9, 0.2), (75, 11.4, 13.2, 10.2, 0.3)],
             red, top=1, bottom=0.4, **hard)
    ui.shape("thigh_l", [(48.8, 8.8, 9.6, 9.2, 0.2), (56, 10.8, 12.4, 9.4, 0), (64.2, 12, 14, 9.7, 0.2)],
             red, top=0.3, bottom=0.7, **hard)
    ui.shape("kneecap_l", [(40.6, 5.6, 3.4, 9.2, -3.6), (44.4, 7.4, 4.6, 9.2, -3.6), (49.4, 5.4, 3.2, 9.2, -4)],
             red, top=0.6, bottom=0.6, **hard)
    ui.shape("shin_l", [(13.2, 7, 7.8, 9.2, 1), (21, 8.2, 10, 9.2, 1.5), (31, 10.2, 12.8, 9.4, 2), (39.4, 8.2, 9.2, 9.3, 0.7)],
             red, top=0.5, bottom=0.4, **hard)
    ui.shape("calf_l", [(24, 2, 5, 13, 2), (31, 2.6, 7.6, 14, 2.4), (38, 1.8, 5, 13.2, 1.4)],
             red, top=0.8, bottom=0.8, **hard)
    ui.shape("greave_l", [(14.2, 2.2, 4.8, 12, 0.9), (18.6, 2.2, 6, 12.6, 1.1), (22.6, 1.8, 3.6, 13, 1.4)],
             black, top=0.4, bottom=0.4, **hard)
    ui.shape("anklering_l", [(10.4, 8, 8.8, 9.2, 1), (12.4, 8.4, 9.2, 9.2, 1)], red, top=0.3, bottom=0.3, **hard)
    ui.shape("anklebox_l", [(5.6, 7.4, 8.4, 9.2, 1.4), (9.6, 6.6, 7.4, 9.2, 1.2)], black, bottom=0.4, top=0.3, **hard)
    ui.shape("foot_l", [(0, 8.6, 13.4, 9.4, 0), (3.4, 9, 13, 9.4, 0.2), (5.8, 7.6, 10, 9.3, 0.6)],
             red, top=0.4, **hard)
    ui.shape("arch_l", [(0.6, 7.2, 5, 9.4, -7), (3.8, 6.6, 5, 9.4, -6.8)], black, **hard)
    ui.shape("toe_l", [(0, 8.8, 9.4, 9.4, -12), (3, 9, 9, 9.4, -12), (5, 7.2, 6.2, 9.4, -11)],
             red, top=0.5, **hard)

    # A fist: a block, one knuckle after another, and room for a handle.
    ui.shape("palm_l", [(65, 5, 8.2, 21.4, 0), (69, 5.6, 9, 21.4, 0), (73, 4.4, 6, 21, 0)],
             black, top=0.6, bottom=0.6, **hard)
    ui.shape("finger0_l", [(65, 3.4, 1.9, 18.4, -3.2), (67.8, 4, 2.1, 18.2, -3.2), (70.2, 3.2, 1.9, 18.6, -3.2)],
             black, top=0.4, bottom=0.4, **hard)
    for i, y in enumerate((-1.1, 1, 3.1), 1):
        ui.again(f"finger{i}_l", (None, y, None))
    ui.shape("knuckle0_l", [(63.4, 3.4, 1.8, 20.6, -3.2), (66, 3.8, 2, 20.6, -3.2)],
             black, top=0.3, bottom=0.4, **hard)
    for i, y in enumerate((-1.1, 1, 3.1), 1):
        ui.again(f"knuckle{i}_l", (None, y, None))
    ui.shape("thumb_l", [(67.4, 2.4, 2.4, 18.4, -5.2), (70, 2.8, 2.8, 19.2, -5), (72.6, 2.4, 2.4, 20, -4)],
             black, top=0.4, bottom=0.4, **hard)
    pistol(ui, "Steel")

    assemble(ui, {
        "hand_l": ["palm_l", "thumb_l", "pistol_l"]
        + [f"{part}{i}_l" for part in ("finger", "knuckle") for i in range(4)],
        "lowarm_l": ["lowcore_l", "fin_l", "cuff_l"],
        "arm_l": ["armcore_l", "pad_l", "padfront_l"],
        "footset_l": ["anklebox_l", "arch_l", "toe_l"],
        "lowleg_l": ["calf_l", "greave_l", "anklering_l"],
        "leg_l": ["legcore_l", "thighcap_l"],
    }, ["skull", "face"])
    ui.delete("pistol_r")
    ui.find_row("pistol_l")
    ui.click("Hide pistol_l")
    ui.shot("robot-standing-front", "Front")
    ui.save()

    # The right fist up, the weight on the left leg.
    ui.pose("arm_r", (0, 80, 0))
    ui.pose("lowarm_r", (-8, 88, 0))
    ui.pose("arm_l", (6, -14, 0))
    ui.pose("lowarm_l", (-24, 0, 0))
    ui.pose("leg_r", (-10, 9, 0))
    ui.pose("lowleg_r", (14, 0, 0))
    ui.pose("footset_r", (-4, -9, 0))
    ui.pose("leg_l", (4, -7, 0))
    ui.pose("footset_l", (-4, 7, 0))
    ui.pose("head", (0, 0, -14))
    ui.stand()
    ui.shot("robot-greeting")

    # Now the pistol, at the end of a straight arm.
    ui.find_row("pistol_l")
    ui.click("Show pistol_l")
    ui.pose("arm_l", (-84, 12, 0))
    ui.pose("lowarm_l", (-6, 0, 0))
    ui.pose("arm_r", (24, 16, 0))
    ui.pose("lowarm_r", (-70, 0, 0))
    ui.shot("robot-aiming")
    ui.save()


def head(ui):
    """A head pulled out of a ball by its outline. Not a number is typed."""

    def at(right, up):
        # A ball ten across, framed in this window.
        return (800 + right * 22.6, 520 - up * 22.6)

    def brush(kind, size, strength):
        ui.click(kind)
        ui.slide("Brush size", size)
        ui.slide("Brush strength", strength)

    ui.click("Clay")
    ui.click("Front")
    ui.key("f")
    ui.frames(5)
    # Narrower at the temples and down to the chin, from the front.
    brush("Move", 0.86, 0.5)
    ui.stroke(at(9.9, 1), at(8.3, 1))
    ui.stroke(at(8.8, -5), at(5.6, -5))
    ui.stroke(at(5.6, -8), at(4, -8))
    ui.click("Right")
    ui.key("f")
    ui.frames(4)
    ui.stroke(at(9.9, 2), at(11, 2))
    ui.stroke(at(8.6, -5), at(5, -5))
    ui.stroke(at(5.6, -8), at(3, -8))
    ui.stroke(at(-9, -5), at(-8.4, -5))
    ui.click("Front")
    ui.key("f")
    ui.frames(4)
    # The eyes in, the nose and the lips out.
    brush("Build", 0.55, 0.6)
    ui.stroke(at(2.2, -0.6), at(4.2, -0.4), hold=("alt",))
    ui.stroke(at(4.2, -0.4), at(2.2, -0.6), hold=("alt",))
    ui.key("bracketleft")
    ui.stroke(at(0, -0.6), at(0, -3.4))
    ui.stroke(at(0, -2.4), at(0, -3.6))
    ui.stroke(at(1.2, -5.6), at(0, -5.6))
    ui.key("ctrl+Return")
    ui.expect("added Shape")
    ui.shot("head-front", "Front")
    ui.shot("head")
    ui.save()


FIGURES = {"robot": robot, "mannequin": mannequin, "head": head}


def main():
    name, binary, out = sys.argv[1:4]
    ui = Ui(binary, out, f"{out}/{name}.w3d", *sys.argv[4:5])
    start = time.time()
    try:
        # The window opens on a box that is no part of this.
        ui.key("ctrl+a")
        ui.key("Delete")
        ui.click("Lines on the solids")
        ui.click("Symmetry")
        ui.expect("both sides at once")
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
