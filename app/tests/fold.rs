//! Parts that fold on each other, made of real geometry.

#![cfg(feature = "occt")]

use w3d_app::editor::{Command, Editor};
use w3d_core::kernel::{Body, BooleanOp, GeometryKernel, Mat4, Quality, Tolerance, Vec3};
use w3d_core::sections::Sections;
use w3d_core::{BallJoint, Document, Fold, Joint, NodeId};
use w3d_kernel_occt::OcctKernel;

const CLOSES: Vec3 = Vec3::new(0.0, -1.0, 0.0);

fn volume(kernel: &OcctKernel, body: Body) -> f64 {
    let mesh = kernel.tessellate(body, Quality::new(0.01, 0.2)).unwrap();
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

/// A finger: 60 long, 14 across.
fn finger(doc: &mut Document<OcctKernel>, up: f64) -> NodeId {
    let mut sections = Sections::clay();
    sections.scale(0.7);
    sections.square = 60.0;
    sections.stretch(true, Vec3::new(0.0, 0.0, 46.0));
    sections.shift(Vec3::new(0.0, 0.0, up));
    doc.add_shape("finger", sections).unwrap()
}

/// What two parts share with `b` turned about `joint` that far.
fn shared(doc: &Document<OcctKernel>, a: NodeId, b: NodeId, joint: &Joint, degrees: f64) -> f64 {
    let mut kernel = OcctKernel::default();
    let [a, b] = [a, b].map(|id| {
        let bytes = doc.kernel().save_body(doc.node(id).unwrap().body).unwrap();
        kernel.load_body(&bytes).unwrap()
    });
    let back = Mat4::from_translation(joint.at * -1.0);
    let turn = Mat4::from_axis_angle(joint.x, degrees.to_radians(), 0.0);
    let m = Mat4::from_translation(joint.at).mul(&turn).mul(&back);
    let b = kernel.transform(b, &m).unwrap();
    let both = kernel.boolean(
        BooleanOp::Intersection,
        a,
        b,
        Tolerance::new(1.0e-7, 1.0e-7),
    );
    let both = both.unwrap();
    // Nothing at all has no bounds.
    if kernel.bounds(both).map_or(true, |b| b.is_empty()) {
        return 0.0;
    }
    volume(&kernel, both)
}

#[test]
fn a_finger_cut_twice_closes_and_its_parts_stay_out_of_each_other() {
    let mut doc = Document::new(OcctKernel::default());
    let id = finger(&mut doc, 0.0);
    let whole = volume(doc.kernel(), doc.node(id).unwrap().body);
    let fold = Fold {
        way: -Vec3::Z,
        towards: CLOSES,
        most: 100.0,
    };
    let at = |z: f64| BallJoint {
        at: Vec3::new(0.0, 0.0, z),
        radius: 5.6,
        fit: 0.0,
    };
    let mid = doc.hinge_in(id, &at(12.0), &fold).unwrap();
    let tip = doc.hinge_in(mid, &at(33.0), &fold).unwrap();
    let name = |id| doc.node(id).unwrap().name.clone();
    assert_eq!(
        [id, mid, tip].map(name),
        ["finger_1", "finger_2", "finger_3"]
    );
    let bend = |id| doc.parent_of(id).unwrap();
    assert_eq!(doc.parent_of(bend(tip)), Some(bend(mid)));
    assert_eq!(doc.parent_of(bend(mid)), Some(bend(id)));

    let mut left = 0.0;
    for id in [id, mid, tip] {
        assert_eq!(doc.topology(id).unwrap().solids, 1);
        left += volume(doc.kernel(), doc.node(id).unwrap().body);
    }
    assert!(left > whole * 0.6 && left < whole, "{left} of {whole}");
    for (a, b) in [(id, mid), (mid, tip)] {
        let joint = doc.node(bend(b)).unwrap().joint.unwrap();
        assert_eq!(joint.folds, Some(100.0));
        for degrees in [0.0, 50.0, 99.0] {
            let both = shared(&doc, a, b, &joint, degrees);
            assert!(both < 0.5, "{both} at {degrees}");
        }
        // Past that it is stopped, and it does not go back.
        assert!(shared(&doc, a, b, &joint, 125.0) > 1.0);
        assert!(shared(&doc, a, b, &joint, -20.0) > 1.0);
    }
    // One step each.
    doc.undo();
    doc.undo();
    assert_eq!(doc.len(), 1);
}

#[test]
fn a_ball_that_folds_lets_a_finger_lie_on_the_palm() {
    let mut doc = Document::new(OcctKernel::default());
    let finger = finger(&mut doc, 8.0);
    let mut palm = Sections::clay();
    palm.scale(3.0);
    palm.square = 70.0;
    palm.shift(Vec3::new(4.0, 0.0, -31.0));
    let palm = doc.add_shape("palm", palm).unwrap();
    let fold = Fold {
        way: -Vec3::Z,
        towards: CLOSES,
        most: 90.0,
    };
    let joint = BallJoint {
        at: Vec3::ZERO,
        radius: 4.6,
        fit: -0.08,
    };
    let was = volume(doc.kernel(), doc.node(palm).unwrap().body);
    doc.folding_ball(palm, finger, &joint, &fold).unwrap();
    let is = volume(doc.kernel(), doc.node(palm).unwrap().body);
    assert!(is > was * 0.9, "{is} of {was}");
    let turns = fold.joint(Vec3::ZERO, Vec3::Z);
    let straight = shared(&doc, palm, finger, &turns, 0.0);
    // The grip, and no more of it for being bent.
    assert!(straight > 0.1 && straight < 12.0, "{straight}");
    for degrees in [45.0, 89.0] {
        let both = shared(&doc, palm, finger, &turns, degrees);
        assert!(both < straight + 1.0, "{both} at {degrees}");
    }
}

#[test]
fn two_parts_that_do_not_meet_are_hinged() {
    let mut doc = Document::new(OcctKernel::default());
    let upper = finger(&mut doc, 12.0);
    let lower = finger(&mut doc, -60.0);
    let fold = Fold {
        way: Vec3::Z,
        towards: -CLOSES,
        most: 120.0,
    };
    let joint = BallJoint {
        at: Vec3::new(0.0, 0.0, -0.5),
        radius: 5.0,
        fit: 0.0,
    };
    doc.hinge(upper, lower, &joint, &fold).unwrap();
    let turns = fold.joint(joint.at, -Vec3::Z);
    for degrees in [0.0, 60.0, 119.0] {
        let both = shared(&doc, upper, lower, &turns, degrees);
        assert!(both < 0.5, "{both} at {degrees}");
    }
    for id in [upper, lower] {
        assert_eq!(doc.topology(id).unwrap().solids, 1);
    }
}

#[test]
fn two_hinges_close_together_stay_out_of_each_other() {
    let mut doc = Document::new(OcctKernel::default());
    let id = finger(&mut doc, 0.0);
    let fold = Fold {
        way: -Vec3::Z,
        towards: CLOSES,
        most: 100.0,
    };
    let at = |z: f64| BallJoint {
        at: Vec3::new(0.0, 0.0, z),
        radius: 5.6,
        fit: 0.0,
    };
    let mid = doc.hinge_in(id, &at(12.0), &fold).unwrap();
    // What holds the second would reach into the slot of the first.
    doc.hinge_in(mid, &at(26.5), &fold).unwrap();
    let bend = doc.parent_of(mid).unwrap();
    let joint = doc.node(bend).unwrap().joint.unwrap();
    for degrees in [0.0, 80.0] {
        let both = shared(&doc, id, mid, &joint, degrees);
        assert!(both < 0.05, "{both} at {degrees}");
    }
}

#[test]
fn with_symmetry_the_finger_opposite_is_cut_too() {
    let mut e = Editor::new(OcctKernel::default());
    e.run(Command::SelectAll);
    e.run(Command::DeleteSelected);
    e.run(Command::ToggleSymmetry);
    for (name, x) in [("finger_l", 30.0), ("finger_r", -30.0)] {
        let id = finger(e.document_mut(), 0.0);
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(id);
        e.run(Command::Rename(String::from(name)));
        let at = e.document().bounds(id).unwrap().center();
        e.run(Command::MoveTo(Vec3::new(x, 0.0, at.z)));
    }
    let left = e.document().nodes().find(|(_, n)| n.name == "finger_l");
    let left = left.unwrap().0;
    e.document_mut().clear_selection();
    let _ = e.document_mut().select(left);
    let before = e.document().len();
    e.run(Command::StartJoint);
    e.run(Command::FinishJoint);
    assert!(e.jointing().is_none(), "{}", e.status());
    let named = |e: &Editor<OcctKernel>, name: &str| {
        let found = e.document().nodes().find(|(_, n)| n.name == name);
        found.unwrap_or_else(|| panic!("no {name}")).0
    };
    for side in ["l", "r"] {
        named(&e, &format!("finger_1_{side}"));
        let far = named(&e, &format!("finger_2_{side}"));
        let bend = e.document().parent_of(far).unwrap();
        let joint = e.document().node(bend).unwrap().joint.unwrap();
        // Both close to the front.
        let (_, turn) = joint.posed(Vec3::new(90.0, 0.0, 0.0));
        assert!((turn.transform_vector(Vec3::Z) - CLOSES).length() < 1.0e-9);
    }
    // What is folded next is the rest of it.
    assert_eq!(e.selection(), [named(&e, "finger_2_l")]);
    e.run(Command::Undo);
    assert_eq!(e.document().len(), before);
}
