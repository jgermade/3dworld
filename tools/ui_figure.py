"""Builds an articulated figure in the modeller by pressing its controls.

    python3 tools/ui_figure.py robot target/debug/w3d out/
    python3 tools/ui_figure.py mannequin target/debug/w3d out/

A blocky robot or a smooth mannequin, 150 units tall, facing -Y: every solid is
clicked into being, sized, placed, painted and named by hand, one side is
mirrored into the other, and the result is posed joint by joint. Both designs
are this project's own. The build has to have OpenCASCADE behind it
(`--features occt`), for the bevels.

Nothing here talks to the document. See `ui_drive.py`.
"""

import sys
import time

from ui_drive import Ui

ARM = ("shoulder_l", "uparm_l")


def limbs_into_groups(ui, arm_extra, leg_extra, fore_extra, shin_extra, hand):
    """Hand in forearm in arm, foot in shin in leg, so that a joint carries
    everything beyond it."""
    ui.group("hand_l", *hand)
    ui.group("lowarm_l", "elbow_l", "forearm_l", *fore_extra, "hand_l")
    ui.group("arm_l", *ARM, *arm_extra, "lowarm_l")
    ui.group("footset_l", "ankle_l", "foot_l")
    ui.group("lowleg_l", "knee_l", "shin_l", *shin_extra, "footset_l")
    ui.group("leg_l", "hip_l", "thigh_l", *leg_extra, "lowleg_l")
    ui.mirror("arm_l", "leg_l")


def gripping_hand(ui, colour):
    """A fist round something held along Y."""
    ui.ball("wrist_l", 6.5, (24, 0, 73.5), colour)
    ui.box("palm_l", (4, 9, 8), (26.4, 0, 66), colour, bevel=1)
    for i, y in enumerate((-3.3, -1.1, 1.1, 3.3)):
        ui.box(f"finger{i}_l", (5.5, 2, 3), (22.6, y, 62.8), colour, bevel=0.6)
        ui.box(f"tip{i}_l", (2.4, 2, 4.4), (20.4, y, 65.4), colour, bevel=0.6)
    ui.box("thumb_l", (6.5, 2.6, 2.6), (22.4, -2.4, 69.2), colour, bevel=0.7)
    return ["wrist_l", "palm_l", "thumb_l"] + [
        f"{part}{i}_l" for i in range(4) for part in ("finger", "tip")
    ]


def katana(ui):
    """Along -Y through the right fist, blade forward and curving up."""
    blade = [(0, 0), (30, 1), (60, 4), (84, 9), (90, 13), (82, 12.4), (58, 8), (29, 4.6), (0, 3.4)]
    # Drawn lengthways along X; the second turn points it forward.
    ui.plate("blade", blade, (1, 74, 11), (-22.8, -46.5, 69.6), "Grey", turn=[(90, 0, 0), (0, 0, -90)])
    ui.rod("guard", (7, 1.2, 7), (-22.8, -9, 65.6), "Black", turn=(90, 0, 0))
    ui.rod("grip", (3, 22, 3), (-22.8, 2, 65.6), "Black", turn=(90, 0, 0))
    ui.box("pommel", (3.4, 1.6, 3.4), (-22.8, 13.2, 65.6), "Grey", bevel=0.5)
    ui.group("katana", "blade", "guard", "grip", "pommel")


def robot(ui):
    red, black = "Red", "Black"

    # Trunk.
    ui.plate("chest", [(-9, 0), (9, 0), (17, 13), (17, 24), (11, 29), (-11, 29), (-17, 24), (-17, 13)],
             (34, 17, 29), (0, 0, 115), red, bevel=1.4)
    ui.plate("pec_l", [(1, 0), (10, 2), (14, 10), (12, 15), (1, 15)], (13.5, 4, 14), (7.6, -8.6, 118.5), red, bevel=1)
    ui.mirror("pec_l")
    ui.plate("core", [(-4, 6), (0, 0), (4, 6), (3, 10), (-3, 10)], (8, 4, 9), (0, -8.2, 106.5), black, bevel=0.8)
    ui.box("pack", (20, 6, 18), (0, 10, 118), black, bevel=1.5)
    ui.ball("waist", 13, (0, 0, 98), black)
    ui.plate("belly", [(-7, 0), (7, 0), (9, 5), (7, 9), (-7, 9), (-9, 5)], (17, 12, 8), (0, -1, 96), red, bevel=1)
    ui.plate("pelvis", [(-4, 0), (4, 0), (12, 9), (13, 15), (-13, 15), (-12, 9)], (25, 14, 15), (0, 0, 85), red, bevel=1.2)
    ui.plate("tasset", [(-3, 0), (3, 0), (5, 6), (4, 12), (-4, 12), (-5, 6)], (9, 3, 12), (0, -7.6, 85.5), black, bevel=0.8)

    # Head.
    ui.rod("neck", (7, 7, 9), (0, 0, 132), black)
    ui.plate("head", [(-5, 0), (5, 0), (8.5, 6), (8.5, 14), (5.5, 19), (-5.5, 19), (-8.5, 14), (-8.5, 6)],
             (15, 16, 18), (0, 0, 143), red, bevel=1.4)
    ui.plate("visor", [(-7, 5), (0, 3), (7, 5), (7, 9), (0, 8), (-7, 9)], (13, 3, 5), (0, -7.4, 144), black, bevel=0.5)
    ui.plate("jaw", [(-3, 0), (3, 0), (5, 4), (0, 6), (-5, 4)], (9, 3, 5.5), (0, -7.4, 137.2), black, bevel=0.5)
    ui.box("crest", (2.6, 15, 4), (0, 0, 152.4), red, bevel=0.9)
    ui.rod("ear_l", (2.6, 6, 6), (8, 0, 143), black, turn=(0, 90, 0))
    ui.mirror("ear_l")

    # One arm.
    ui.ball("shoulder_l", 10, (21, 0, 123), black)
    ui.plate("pad_l", [(0, 0), (9, -2), (12, 4), (9, 11), (2, 13), (0, 9)], (12, 14, 14), (25.5, 0, 125.5), red, bevel=1.3)
    ui.plate("uparm_l", [(-3, 0), (3, 0), (5, 6), (4.5, 16), (-4.5, 16), (-5, 6)], (9, 9, 16), (24, 0, 110.5), red, bevel=1.1)
    ui.ball("elbow_l", 8, (24, 0, 99), black)
    ui.plate("forearm_l", [(-3, 0), (3, 0), (5.5, 13), (4.5, 20), (-4.5, 20), (-5.5, 13)], (10.5, 10.5, 19), (24, 0, 85.5), red, bevel=1.2)
    ui.box("bracer_l", (3, 6, 12), (29.4, 0, 87), black, bevel=0.8)
    hand = gripping_hand(ui, black)

    # One leg.
    ui.ball("hip_l", 11, (9.5, 0, 80), black)
    ui.plate("thigh_l", [(-4, 0), (4, 0), (6.5, 8), (7, 22), (4, 28), (-5, 28), (-6.5, 20), (-6, 8)],
             (13, 13.5, 26), (10.5, 0, 63), red, bevel=1.4)
    ui.ball("knee_l", 10, (10.5, 0, 47), black)
    ui.plate("kneecap_l", [(-3, 0), (3, 0), (4.5, 5), (0, 9), (-4.5, 5)], (8, 3.5, 9), (10.5, -6, 47.5), red, bevel=0.8)
    ui.plate("shin_l", [(-4, 0), (4, 0), (5, 6), (7, 20), (5, 30), (-5, 30), (-7, 20), (-5, 6)],
             (13, 13, 31), (10.5, 0, 27), red, bevel=1.4)
    ui.plate("greave_l", [(-2, 0), (2, 0), (3.5, 14), (0, 20), (-3.5, 14)], (6.5, 3, 19), (10.5, -7, 27.5), black, bevel=0.7)
    ui.ball("ankle_l", 8, (10.5, 0, 9), black)
    # Its side view: +X here is forward once it has been turned.
    ui.plate("foot_l", [(0, 0), (24, 0), (24, 3), (15, 8), (3, 8), (0, 5)], (12, 26, 8), (10.5, -5, 4), red,
             turn=[(90, 0, 0), (0, 0, -90)], bevel=1)

    limbs_into_groups(ui, ["pad_l"], [], ["bracer_l"], ["kneecap_l", "greave_l"], hand)
    ui.shot("robot-standing-front", "Front")
    ui.shot("robot-standing")
    ui.save()

    # On guard: from the far end of each limb towards the trunk, because every
    # turn is about the axes of the room and not of the limb.
    katana(ui)
    ui.group("armed_r", "hand_r", "katana")
    ui.pose("armed_r", "wrist_r", (20, 0, 0))
    ui.pose("lowarm_r", "elbow_r", (-75, 0, 0))
    ui.pose("arm_r", "shoulder_r", (-25, 0, 15))
    ui.pose("lowarm_l", "elbow_l", (-50, 0, 0))
    ui.pose("arm_l", "shoulder_l", (25, -25, 0))
    ui.pose("lowleg_l", "knee_l", (35, 0, 0))
    ui.pose("leg_l", "hip_l", (-35, -8, 0))
    ui.pose("lowleg_r", "knee_r", (30, 0, 0))
    ui.pose("footset_r", "ankle_r", (-20, 0, 0))
    ui.pose("leg_r", "hip_r", (10, 12, 0))
    ui.shot("robot-guard")
    ui.shot("robot-guard-front", "Front")
    ui.save()


def mannequin(ui):
    white, black = "White", "Black"

    # Trunk: egg shapes over a ball at the waist and one at the chest.
    ui.ball("ribs", (29, 18, 30), (0, 0, 117), white)
    ui.ball("collar", (33, 13, 11), (0, 0.5, 125.5), white)
    ui.ball("pec_l", (14, 8, 11), (6.6, -6, 120), white)
    ui.mirror("pec_l")
    ui.ball("waist", 14, (0, 0, 101), black)
    ui.ball("abdomen", (20, 14, 15), (0, -0.3, 95.5), white)
    ui.ball("pelvis", (26, 16, 17), (0, 0.3, 86.5), white)
    ui.rod("neck", (6.5, 6.5, 10), (0, 0.5, 132), black, round=1)
    ui.ball("skull", (14.5, 17, 17), (0, 0, 144.5), white)
    ui.ball("jaw", (10.5, 12, 13), (0, -2.4, 140), white)
    ui.ball("nose", (2.4, 3.4, 4.6), (0, -8.2, 142.5), white)

    ui.ball("shoulder_l", 9.5, (18.6, 0, 123.5), black)
    ui.ball("cap_l", (11.5, 12, 15), (21.2, 0, 121), white)
    ui.ball("uparm_l", (9.5, 10, 24), (21.6, 0, 111), white)
    ui.ball("elbow_l", 7.6, (21.6, 0, 98.5), black)
    ui.ball("forearm_l", (9, 9.4, 25), (21.6, 0, 86.5), white)
    ui.ball("wrist_l", 5.4, (21.6, 0, 74), black)
    ui.box("palm_l", (3.6, 8, 9), (21.6, 0, 68.4), white, round=1.2)
    for i, (y, z) in enumerate(((-3, 60.6), (-1, 60), (1, 60.3), (3, 61.4))):
        ui.rod(f"finger{i}_l", (1.9, 1.9, 9), (21.4, y, z), white, round=0.7)
    ui.rod("thumb_l", (2.2, 2.2, 7.5), (21, -5, 66.6), white, tilt=(-28, 0, 0), round=0.7)

    ui.ball("hip_l", 12, (8.6, 0, 80.5), black)
    ui.ball("thigh_l", (15, 16, 38), (9, 0, 64.5), white)
    ui.ball("knee_l", 10, (9, 0, 46), black)
    ui.ball("kneecap_l", (7.5, 5, 9), (9, -3.8, 46.4), white)
    ui.ball("shin_l", (10.5, 11, 38), (9, 0.4, 28), white)
    ui.ball("calf_l", (9.5, 8, 19), (9, 3, 33), white)
    ui.ball("ankle_l", 7, (9, 0.6, 9), black)
    ui.plate("foot_l", [(0, 0), (24, 0), (24, 2.5), (14, 6.5), (4, 8), (0, 6)], (9.5, 24, 8), (9, -4.5, 4), white,
             turn=[(90, 0, 0), (0, 0, -90)], round=1.2)

    limbs_into_groups(ui, ["cap_l"], [], [], ["kneecap_l", "calf_l"],
                      ["wrist_l", "palm_l", "thumb_l"] + [f"finger{i}_l" for i in range(4)])
    ui.group("head", "neck", "skull", "jaw", "nose")
    ui.shot("mannequin-standing-front", "Front")
    ui.shot("mannequin-standing")
    ui.save()

    # Down on the right knee, the left foot flat in front.
    ui.pose("lowleg_l", "knee_l", (88, 0, 0))
    ui.pose("leg_l", "hip_l", (-88, 0, 8))
    ui.pose("footset_r", "ankle_r", (55, 0, 0))
    ui.pose("lowleg_r", "knee_r", (88, 0, 0))
    ui.pose("lowarm_l", "elbow_l", (-70, 0, 0))
    ui.pose("arm_l", "shoulder_l", (-28, -8, -20))
    ui.pose("lowarm_r", "elbow_r", (-25, 0, 0))
    ui.pose("arm_r", "shoulder_r", (22, 16, 0))
    ui.pose("head", "neck", (0, 0, 25))
    ui.shot("mannequin-kneeling")
    ui.shot("mannequin-kneeling-front", "Front")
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
        FIGURES[name](ui)
        print(f"{name}: {ui.actions} presses in {time.time() - start:.0f} s")
    except BaseException:
        ui.shot("where-it-stopped")
        raise
    finally:
        ui.close()


if __name__ == "__main__":
    main()
