//! Two limbs of clay given a frame and hollow armour, jointed and drawn on.

#![cfg(feature = "occt")]

use w3d_app::editor::{Button, Command, Editor, Input, ViewDirection};
use w3d_core::kernel::{BooleanOp, GeometryKernel, Mesh, Quality, Tolerance, Vec3};
use w3d_core::sections::Sections;
use w3d_core::{Armour, BallJoint, Document, NodeId};
use w3d_kernel_occt::OcctKernel;

const WORN: Armour = Armour {
    wall: 1.2,
    frame: 4.0,
    fit: -0.1,
};

fn limb(doc: &mut Document<OcctKernel>, name: &str, up: f64) -> NodeId {
    let mut sections = Sections::clay();
    sections.scale(0.8);
    sections.stretch(true, Vec3::new(0.0, 0.0, 30.0));
    sections.shift(Vec3::new(0.0, 0.0, up));
    doc.add_shape(name, sections).unwrap()
}

fn within(mesh: &Mesh) -> f64 {
    let corner = |i: u32| {
        let [x, y, z] = mesh.positions[i as usize];
        Vec3::new(f64::from(x), f64::from(y), f64::from(z))
    };
    let six: f64 = mesh
        .indices
        .chunks(3)
        .map(|t| corner(t[0]).dot(corner(t[1]).cross(corner(t[2]))))
        .sum();
    six / 6.0
}

fn volume(doc: &Document<OcctKernel>, id: NodeId) -> f64 {
    let body = doc.node(id).unwrap().body;
    // Fine, because what a line takes is little of the whole.
    let quality = Quality::new(0.002, 0.1);
    within(&doc.kernel().tessellate(body, quality).unwrap())
}

/// Whether every side of a triangle is the side of another, the other way.
fn is_closed(doc: &Document<OcctKernel>, id: NodeId) -> bool {
    let body = doc.node(id).unwrap().body;
    let quality = Quality::new(0.01, 0.35);
    let mesh = doc.kernel().tessellate(body, quality).unwrap();
    let at = |i: u32| mesh.positions[i as usize].map(f32::to_bits);
    let mut sides = std::collections::HashMap::new();
    for t in mesh.indices.chunks(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (at(a), at(b));
            if a != b {
                *sides.entry((a, b)).or_insert(0) += 1;
                *sides.entry((b, a)).or_insert(0) -= 1;
            }
        }
    }
    sides.values().all(|n| *n == 0)
}

/// What two parts have in common.
fn shared(doc: &Document<OcctKernel>, a: NodeId, b: NodeId) -> f64 {
    let mut kernel = OcctKernel::default();
    let [a, b] = [a, b].map(|id| {
        let bytes = doc.kernel().save_body(doc.node(id).unwrap().body).unwrap();
        kernel.load_body(&bytes).unwrap()
    });
    let near = Tolerance::new(1.0e-6, 1.0e-6);
    let both = kernel.boolean(BooleanOp::Intersection, a, b, near).unwrap();
    within(&kernel.tessellate(both, Quality::new(0.02, 0.2)).unwrap())
}

#[test]
fn a_shape_becomes_a_frame_and_two_halves_that_grip_it() {
    let mut doc = Document::new(OcctKernel::default());
    let id = limb(&mut doc, "thigh_l", 0.0);
    doc.set_color(id, Some([240, 195, 160])).unwrap();
    let (full, size) = (volume(&doc, id), doc.bounds(id).unwrap().size());
    let frame = doc.armour(id, &WORN).unwrap();
    assert_eq!(doc.node(frame).unwrap().name, "thigh_frame_l");
    let halves = doc.worn_over(frame);
    let names: Vec<_> = halves
        .iter()
        .map(|h| &*doc.node(*h).unwrap().name)
        .collect();
    assert_eq!(names, ["thigh_front_l", "thigh_back_l"]);
    let group = doc.parent_of(frame).unwrap();
    assert_eq!(doc.node(group).unwrap().name, "thigh_l");
    for id in [group, halves[0], halves[1], frame] {
        assert_eq!(doc.frame_of(id), frame);
    }

    let [front, back] = halves[..] else { panic!() };
    // Hollow, the same outside, and each of one piece.
    let left = volume(&doc, front) + volume(&doc, back);
    assert!(left < full * 0.62 && left > full * 0.3, "{left} of {full}");
    for id in [front, back, frame] {
        assert_eq!(doc.topology(id).unwrap().solids, 1);
    }
    let (f, b) = (doc.bounds(front).unwrap(), doc.bounds(back).unwrap());
    assert!((f.size().z - size.z).abs() < 0.01 && (b.size().x - size.x).abs() < 0.01);
    assert!(f.max.y < 0.01 && b.min.y > -0.01);
    // They hold the bar by its sides, and do not run into each other.
    let grip = shared(&doc, front, frame);
    assert!(grip > 0.05 && grip < 3.0, "{grip}");
    assert!(shared(&doc, front, back) < 1.0e-6);

    doc.undo();
    assert_eq!(doc.node(id).unwrap().name, "thigh_l");
    assert_eq!(doc.len(), 1);
}

#[test]
fn a_joint_between_frames_opens_the_armour_round_it() {
    let mut doc = Document::new(OcctKernel::default());
    let thigh = limb(&mut doc, "thigh_l", 24.0);
    let shin = limb(&mut doc, "shin_l", -22.5);
    let at = doc.meeting(thigh, shin).unwrap();
    let [on, under] = [thigh, shin].map(|id| doc.armour(id, &WORN).unwrap());
    let joint = BallJoint {
        at,
        radius: 2.5,
        fit: -0.2,
    };
    doc.ball_joint(on, under, &joint).unwrap();
    let mut all = vec![on, under];
    for frame in [on, under] {
        all.extend(doc.worn_over(frame));
    }
    assert_eq!(all.len(), 6);
    for &id in &all {
        assert_eq!(
            doc.topology(id).unwrap().solids,
            1,
            "{}",
            doc.node(id).unwrap().name
        );
    }
    for &id in &all {
        assert!(is_closed(&doc, id), "{}", doc.node(id).unwrap().name);
    }
    // A ball turns in a socket and nothing else is in the way.
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            let worn = doc.worn_over(all[i]).contains(&all[j]);
            let common = shared(&doc, all[i], all[j]);
            let pair = (
                &doc.node(all[i]).unwrap().name,
                &doc.node(all[j]).unwrap().name,
            );
            if (all[i], all[j]) == (on, under) || worn {
                assert!(common > 0.0, "{pair:?}");
            } else {
                assert!(common < 1.0e-4, "{pair:?} share {common}");
            }
        }
    }

    // The wall comes to nothing where it was opened, and a line down to there
    // is as deep as anywhere.
    let front = all[2];
    let was = volume(&doc, front);
    let mesh = doc.mesh(front).unwrap().clone();
    let line: Vec<_> = (0..20)
        .map(|i| at.z + joint.room() + f64::from(i))
        .map(|z| {
            // The foremost of the mesh about there.
            let about = |p: &&[f32; 3]| p[0].abs() < 0.8 && (f64::from(p[2]) - z).abs() < 0.8;
            let near = mesh.positions.iter().filter(about);
            Vec3::new(0.0, near.map(|p| f64::from(p[1])).fold(0.0, f64::min), z)
        })
        .map(|at| (at, Vec3::new(0.0, -1.0, 0.0)))
        .collect();
    let line = w3d_core::line::steadied(&line, 0.8);
    doc.engrave(front, &[line], 0.8, 0.5).unwrap();
    let gone = was - volume(&doc, front);
    assert!(gone > 3.0, "{gone}");
}

#[test]
fn a_line_is_cut_no_deeper_than_it_was_asked() {
    let mut doc = Document::new(OcctKernel::default());
    let id = limb(&mut doc, "chest", 0.0);
    let whole = volume(&doc, id);
    let line: Vec<_> = (0..12)
        .map(|i| {
            let turn = f64::from(i - 6) * 0.15;
            let out = Vec3::new(turn.sin(), -turn.cos(), 0.0);
            // The widest of it is a circle of 8, half way up.
            (out * 8.0 + Vec3::new(0.0, 0.0, 15.0), out)
        })
        .collect();
    let line = w3d_core::line::steadied(&line, 0.8);
    doc.engrave(id, &[line], 0.8, 0.5).unwrap();
    // On something hollow, half way through at the most.
    let gone = whole - volume(&doc, id);
    // Half an oval of 0.8 by 1.0, 13 long.
    assert!(gone > 2.5 && gone < 6.0, "{gone}");
    assert_eq!(doc.topology(id).unwrap().solids, 1);
}

#[test]
fn with_symmetry_both_sides_are_armoured_jointed_and_drawn_on() {
    let mut e: Editor<OcctKernel> = Editor::new(OcctKernel::default());
    e.set_viewport(1000, 1000);
    e.run(Command::ToggleSymmetry);
    let mut add = |name: &str, x: f64, larger: f64| {
        let z = 0.0;
        let mut sections = Sections::clay();
        sections.scale(larger);
        sections.shift(Vec3::new(x, 0.0, z));
        e.run(Command::StartSections);
        e.run(Command::SetSections(sections));
        e.run(Command::FinishSections);
        e.run(Command::Rename(String::from(name)));
    };
    add("chest", 0.0, 0.9);
    add("arm_l", 17.5, 0.8);
    let named = |e: &Editor<OcctKernel>, name: &str| {
        let found = e.document().nodes().find(|(_, n)| n.name == name);
        found.map(|(id, _)| id)
    };
    assert_eq!(e.document().len(), 3);
    e.run(Command::SelectAll);
    e.run(Command::StartArmour);
    // The one opposite is not asked for twice.
    assert_eq!(e.armouring().unwrap().parts.len(), 2, "{}", e.status());
    e.run(Command::FinishArmour);
    for name in [
        "chest_frame",
        "chest_front",
        "arm_frame_l",
        "arm_back_l",
        "arm_frame_r",
    ] {
        assert!(named(&e, name).is_some(), "{name}: {}", e.status());
    }
    assert_eq!(e.document().len(), 12);

    // Any piece of an armoured part is as good as its frame.
    let body = |e: &Editor<OcctKernel>, name: &str| {
        e.document().node(named(e, name).unwrap()).unwrap().body
    };
    let before = ["arm_frame_r", "arm_front_r"].map(|n| body(&e, n));
    e.run(Command::ClearSelection);
    let (chest, arm) = (
        named(&e, "chest_front").unwrap(),
        named(&e, "arm_l").unwrap(),
    );
    e.document_mut().select(chest).unwrap();
    e.document_mut().select(arm).unwrap();
    e.run(Command::StartJoint);
    // In the middle from front to back, though one half was pressed.
    let at = e.jointing().unwrap().joint.at;
    assert!(at.y.abs() < 0.01 && at.x > 8.0, "{at:?}");
    e.run(Command::FinishJoint);
    // The smaller turns on the larger, whichever was made first.
    let bends = |name: &str| {
        let group = named(&e, name).unwrap();
        e.document().node(group).unwrap().joint.is_some()
    };
    assert!(bends("arm_l") && bends("arm_r") && !bends("chest"));
    let after = ["arm_frame_r", "arm_front_r"].map(|n| body(&e, n));
    assert!(
        before[0] != after[0] && before[1] != after[1],
        "{}",
        e.status()
    );

    // A line begun near the middle is in it, and one beside it is on both sides.
    e.run(Command::SetView(ViewDirection::Front));
    e.run(Command::ZoomToFit);
    e.run(Command::StartLine);
    let middle = (500.0, 500.0);
    e.input(Input::Move {
        x: middle.0 + 2.0,
        y: middle.1,
    });
    assert!(e.line_is_over());
    assert_eq!(e.line_rings().len(), 1);
    e.input(Input::Move {
        x: middle.0 + 60.0,
        y: middle.1,
    });
    assert_eq!(e.line_rings().len(), 2);
    e.input(Input::Move { x: 5.0, y: 5.0 });
    assert!(!e.line_is_over() && e.line_rings().is_empty());
    let was = body(&e, "chest_front");
    e.input(Input::Down {
        x: middle.0 + 40.0,
        y: middle.1 - 40.0,
        button: Button::Left,
        additive: false,
        ctrl: false,
        alt: false,
    });
    for i in 0..10 {
        let y = middle.1 - 40.0 + 8.0 * f64::from(i);
        e.input(Input::Move {
            x: middle.0 + 40.0,
            y,
        });
    }
    assert_eq!(e.line_drawn().len(), 2);
    e.input(Input::Up {
        button: Button::Left,
    });
    assert!(e.status().starts_with("a line on"), "{}", e.status());
    assert_ne!(body(&e, "chest_front"), was);
    e.run(Command::Undo);
    assert_eq!(body(&e, "chest_front"), was);
}

#[test]
fn a_line_does_not_go_through_a_wall() {
    let mut doc = Document::new(OcctKernel::default());
    let id = limb(&mut doc, "shin", 0.0);
    let frame = doc.armour(id, &WORN).unwrap();
    let front = doc.worn_over(frame)[0];
    let was = volume(&doc, front);
    // Between the ribs, and asked for deeper than the wall is thick.
    let line: Vec<_> = (0..8)
        .map(|i| Vec3::new(0.0, -8.0, 12.0 + f64::from(i)))
        .map(|at| (at, Vec3::new(0.0, -1.0, 0.0)))
        .collect();
    let steady = w3d_core::line::steadied(&line, 0.8);
    doc.engrave(front, &[steady], 0.8, 3.0).unwrap();
    let gone = was - volume(&doc, front);
    // Half an oval of 0.8 by twice half of the wall, 7 long.
    assert!(gone > 2.0 && gone < 3.4, "{gone}");
}

#[test]
fn a_line_from_the_middle_is_one_with_its_reflection() {
    let mut e: Editor<OcctKernel> = Editor::new(OcctKernel::default());
    e.set_viewport(1000, 1000);
    e.run(Command::ToggleSymmetry);
    let chest = limb(e.document_mut(), "chest", -15.0);
    e.run(Command::SetView(ViewDirection::Front));
    e.run(Command::ZoomToFit);
    let was = volume(e.document(), chest);
    e.run(Command::StartLine);
    let mut draw = |points: &[(f64, f64)]| {
        let (x, y) = points[0];
        e.input(Input::Down {
            x,
            y,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        for &(x, y) in points {
            e.input(Input::Move { x, y });
        }
        e.input(Input::Up {
            button: Button::Left,
        });
        assert!(e.status().starts_with("a line on"), "{}", e.status());
        volume(e.document(), chest)
    };
    let down: Vec<_> = (0..12)
        .map(|i| (500.0, 440.0 + 10.0 * f64::from(i)))
        .collect();
    let one = draw(&down);
    // Across the first, from the middle outwards.
    let out: Vec<_> = (0..12)
        .map(|i| (501.0 + 6.0 * f64::from(i), 500.0))
        .collect();
    let both = draw(&out);
    let (first, second) = (was - one, one - both);
    // 110 down and twice 66 across, less where they cross.
    assert!(
        first > 0.0 && second > first * 0.9 && second < first * 1.5,
        "{first} {second}"
    );
}

#[test]
fn whatever_the_shape_it_parts_in_front_and_back() {
    for (square, wide, long) in [(0.0, 1.0, 8.0), (45.0, 1.6, 0.0), (80.0, 0.6, 20.0)] {
        let mut doc = Document::new(OcctKernel::default());
        let mut sections = Sections::clay();
        sections.square = square;
        sections.stretch(true, Vec3::new(0.0, 0.0, long));
        for s in &mut sections.list {
            s.width *= wide;
        }
        let id = doc.add_shape("belly", sections).unwrap();
        let size = doc.bounds(id).unwrap().size();
        let frame = doc.armour(id, &WORN).unwrap();
        let [front, back] = doc.worn_over(frame)[..] else {
            panic!()
        };
        let [f, b] = [front, back].map(|h| doc.bounds(h).unwrap());
        assert!(f.max.y < 0.2 && b.min.y > -0.2, "{square}: {f:?} {b:?}");
        assert!(f.size().y > size.y * 0.45 && b.size().y > size.y * 0.45);
        assert!(shared(&doc, front, back) < 1.0e-6);
    }
}
