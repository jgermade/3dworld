//! Parts put on each other with the pointer, made of real geometry.

#![cfg(feature = "occt")]

use w3d_app::editor::{Button, Command, Editor, FitMark, Input, ViewDirection};
use w3d_core::NodeId;
use w3d_core::kernel::{BooleanOp, Mat4, Vec3};
use w3d_kernel_occt::OcctKernel;

/// A block with a hollow for a ball of 5, and a bar that ends in that ball.
fn parts(e: &mut Editor<OcctKernel>) -> [NodeId; 2] {
    let doc = e.document_mut();
    let palm = doc.add_box("palm", Vec3::new(20.0, 20.0, 12.0)).unwrap();
    let gone = doc.add_sphere("gone", 5.1).unwrap();
    let top = Vec3::new(0.0, 0.0, 4.0);
    let there = |doc: &w3d_core::Document<OcctKernel>, id, to: Vec3| {
        Mat4::from_translation(to - doc.bounds(id).unwrap().center())
    };
    let m = there(doc, gone, top);
    doc.transform(gone, &m).unwrap();
    let palm = doc.boolean(BooleanOp::Difference, palm, gone).unwrap();
    let finger = doc.add_box("finger", Vec3::new(30.0, 4.0, 4.0)).unwrap();
    let ball = doc.add_sphere("ball", 5.0).unwrap();
    for (id, at) in [(finger, 52.0), (ball, 40.0)] {
        let m = there(doc, id, Vec3::new(at, 0.0, 4.0));
        doc.transform(id, &m).unwrap();
    }
    let finger = doc.boolean(BooleanOp::Union, finger, ball).unwrap();
    [palm, finger]
}

fn start(e: &mut Editor<OcctKernel>) -> [FitMark; 2] {
    e.set_viewport(1000, 1000);
    e.run(Command::SetView(ViewDirection::Top));
    e.run(Command::ZoomToFit);
    e.run(Command::StartFitting);
    while e.attend_fitting() {}
    let mut marks = e.fit_marks();
    marks.sort_by_key(|m| m.hollow);
    marks.try_into().unwrap()
}

fn drag(e: &mut Editor<OcctKernel>, from: Vec3, to: Vec3) {
    let [from, to] = [from, to].map(|p| e.seen_at(p).unwrap().0);
    let (x, y) = from;
    e.input(Input::Move { x, y });
    e.input(Input::Down {
        x,
        y,
        button: Button::Left,
        additive: false,
        ctrl: false,
        alt: false,
    });
    for i in 1..=4 {
        let part = f64::from(i) / 4.0;
        let (x, y) = (x + (to.0 - x) * part, y + (to.1 - y) * part);
        e.input(Input::Move { x, y });
    }
    e.input(Input::Up {
        button: Button::Left,
    });
}

#[test]
fn a_ball_dragged_to_a_hollow_goes_in_it_and_turns_there() {
    let mut e = Editor::new(OcctKernel::default());
    let [palm, finger] = parts(&mut e);
    let [ball, hollow] = start(&mut e);
    assert!((ball.radius - 5.0).abs() < 0.05 && (hollow.radius - 5.1).abs() < 0.05);
    drag(&mut e, ball.at, hollow.at);
    assert!(e.status().contains("turns on"), "{}", e.status());
    let doc = e.document();
    let limb = doc.parent_of(finger).unwrap();
    let joint = doc.node(limb).unwrap().joint.unwrap();
    assert!((joint.at - hollow.at).length() < 1.0e-6);
    assert_eq!(doc.whole_of(finger), doc.whole_of(palm));
    // Out of the hollow, and not into the block.
    let all = doc.bounds(finger).unwrap();
    assert!(all.max.z > 30.0 && all.min.z > -1.1, "{all:?}");
    // Both are taken.
    assert!(e.fit_marks().is_empty());
    e.run(Command::Undo);
    assert_eq!(e.document().parent_of(finger), None);
    assert!(e.document().bounds(finger).unwrap().max.x > 60.0);
}

/// Two presses do what a drag does, and Escape between them lets go of the first.
#[test]
fn a_part_is_pressed_and_then_where_it_goes() {
    let mut e = Editor::new(OcctKernel::default());
    let [palm, finger] = parts(&mut e);
    let [ball, hollow] = start(&mut e);
    drag(&mut e, ball.at, ball.at);
    assert!(e.fitting().unwrap().has_first());
    e.run(Command::Escape);
    assert!(e.fitting().is_some_and(|f| !f.has_first()));
    while e.attend_fitting() {}
    drag(&mut e, hollow.at, hollow.at);
    drag(&mut e, ball.at, ball.at);
    // It is the block that went.
    let doc = e.document();
    assert!(doc.bounds(palm).unwrap().min.x > 20.0);
    assert!((doc.bounds(finger).unwrap().max.x - 67.0).abs() < 0.1);
    e.run(Command::Escape);
    assert!(e.fitting().is_none());
}
