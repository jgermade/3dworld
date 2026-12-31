//! Parts put on each other with the pointer, made of real geometry.

#![cfg(feature = "occt")]

use w3d_app::editor::{Button, Command, Editor, FitMark, Input, ViewDirection};
use w3d_core::NodeId;
use w3d_core::kernel::{BooleanOp, Mat4, Vec3};
use w3d_core::reference::Piece;
use w3d_kernel_occt::OcctKernel;

type Edit = Editor<OcctKernel>;

fn at(e: &mut Edit, id: NodeId, to: Vec3) -> NodeId {
    let doc = e.document_mut();
    let from = doc.bounds(id).unwrap().center();
    doc.transform(id, &Mat4::from_translation(to - from))
        .unwrap();
    id
}

fn block(e: &mut Edit, name: &str, size: [f64; 3], to: [f64; 3]) -> NodeId {
    let [x, y, z] = size;
    let id = e.document_mut().add_box(name, Vec3::new(x, y, z)).unwrap();
    at(e, id, Vec3::new(to[0], to[1], to[2]))
}

fn ball(e: &mut Edit, name: &str, radius: f64, to: [f64; 3]) -> NodeId {
    let id = e.document_mut().add_sphere(name, radius).unwrap();
    at(e, id, Vec3::new(to[0], to[1], to[2]))
}

fn drum(e: &mut Edit, name: &str, radius: f64, long: f64, to: [f64; 3]) -> NodeId {
    let id = e.document_mut().add_cylinder(name, radius, long).unwrap();
    at(e, id, Vec3::new(to[0], to[1], to[2]))
}

fn join(e: &mut Edit, a: NodeId, b: NodeId) -> NodeId {
    let doc = e.document_mut();
    doc.boolean(BooleanOp::Union, a, b).unwrap()
}

fn cut(e: &mut Edit, a: NodeId, b: NodeId) -> NodeId {
    let doc = e.document_mut();
    doc.boolean(BooleanOp::Difference, a, b).unwrap()
}

/// A block with a hollow for a ball of 5, and a bar that ends in that ball.
fn parts(e: &mut Edit) -> [NodeId; 2] {
    let palm = block(e, "palm", [20.0, 20.0, 12.0], [0.0, 0.0, 0.0]);
    let gone = ball(e, "gone", 5.1, [0.0, 0.0, 4.0]);
    let palm = cut(e, palm, gone);
    let finger = block(e, "finger", [30.0, 4.0, 4.0], [52.0, 0.0, 4.0]);
    let end = ball(e, "ball", 5.0, [40.0, 0.0, 4.0]);
    [palm, join(e, finger, end)]
}

fn looked_at(e: &mut Edit) -> Vec<FitMark> {
    e.set_viewport(1000, 1000);
    e.run(Command::SetView(ViewDirection::Top));
    e.run(Command::ZoomToFit);
    e.run(Command::StartFitting);
    while e.attend_fitting() {}
    let mut marks = e.fit_marks();
    marks.sort_by_key(|m| m.hollow);
    marks
}

fn start(e: &mut Edit) -> [FitMark; 2] {
    looked_at(e).try_into().unwrap()
}

fn drag(e: &mut Edit, from: Vec3, to: Vec3) {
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

/// How many corners of one are in the other, further than a tenth.
fn inside(e: &mut Edit, a: NodeId, b: NodeId) -> usize {
    let doc = e.document_mut();
    let [a, b] = [a, b].map(|id| Piece::of_mesh(doc.mesh(id).unwrap()));
    a.points.iter().filter(|p| b.holds(**p, 0.1)).count()
}

fn named(e: &Edit, name: &str) -> NodeId {
    let mut all = e.document().nodes();
    all.find(|(_, n)| n.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .0
}

#[test]
fn a_ball_dragged_to_a_hollow_goes_in_it_and_turns_there() {
    let mut e = Editor::new(OcctKernel::default());
    let [palm, finger] = parts(&mut e);
    let [ball, hollow] = start(&mut e);
    assert!((ball.radius - 5.0).abs() < 0.05 && (hollow.radius - 5.1).abs() < 0.05);
    assert_eq!((ball.kind, hollow.kind), ("Ball", "Hollow"));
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
    assert!(e.can_turn_round());
    e.run(Command::Undo);
    assert!(!e.can_turn_round());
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

/// A square stem goes in a square hole to its foot, and is held there.
#[test]
fn a_square_stem_is_held_in_its_hole() {
    let mut e = Editor::new(OcctKernel::default());
    let body = block(&mut e, "body", [30.0, 30.0, 20.0], [0.0, 0.0, 0.0]);
    let gone = block(&mut e, "gone", [6.1, 6.1, 9.0], [0.0, 0.0, 6.0]);
    let body = cut(&mut e, body, gone);
    let head = block(&mut e, "head", [14.0, 16.0, 10.0], [50.0, 0.0, -10.0]);
    let stem = block(&mut e, "stem", [6.0, 6.0, 10.0], [50.0, 0.0, -2.0]);
    let head = join(&mut e, head, stem);
    let [peg, hole] = start(&mut e);
    assert_eq!((peg.kind, hole.kind), ("Square peg", "Square hole"));
    drag(&mut e, peg.at, hole.at);
    assert!(e.status().contains("is held on"), "{}", e.status());
    let there = e.document().bounds(head).unwrap();
    // The stem is 8 long, and the hole 8.5: the head is on the body.
    assert!((there.min.z - 2.0).abs() < 0.1, "{there:?}");
    assert!((there.max.z - 20.0).abs() < 0.1, "{there:?}");
    assert_eq!(inside(&mut e, head, body), 0);
    let limb = e.document().parent_of(head).unwrap();
    assert_eq!(e.document().node(limb).unwrap().joint, None);
}

/// Something soft is made for a ball and a hole that is wider than it, once, and one
/// undo takes it away again.
#[test]
fn a_cup_is_made_for_a_ball_in_a_wider_hole() {
    let mut e = Editor::new(OcctKernel::default());
    let body = block(&mut e, "body", [30.0, 30.0, 20.0], [0.0, 0.0, 0.0]);
    let gone = drum(&mut e, "gone", 4.6, 12.0, [0.0, 0.0, 6.0]);
    let body = cut(&mut e, body, gone);
    let arm = block(&mut e, "arm", [4.0, 4.0, 24.0], [50.0, 0.0, 14.0]);
    let end = ball(&mut e, "end", 3.6, [50.0, 0.0, 0.0]);
    let arm = join(&mut e, arm, end);
    let [ball, hole] = start(&mut e);
    assert_eq!((ball.kind, hole.kind), ("Ball", "Hole"));
    let many = e.document().nodes().count();
    drag(&mut e, ball.at, hole.at);
    assert!(e.status().contains("Cup 1 made"), "{}", e.status());
    let cup = named(&e, "Cup 1");
    let there = e.document().bounds(cup).unwrap();
    assert!(there.max.x < 4.6 && there.min.x > -4.6, "{there:?}");
    for (a, b) in [(cup, body), (cup, arm), (arm, body)] {
        assert_eq!(inside(&mut e, a, b), 0);
    }
    assert!(e.fit_marks().is_empty());
    e.run(Command::Undo);
    assert_eq!(e.document().nodes().count(), many);
}

/// A block and a tray with a pocket for it, that neither has a ball or a peg.
#[test]
fn a_part_dragged_by_itself_goes_where_its_faces_fit() {
    let mut e = Editor::new(OcctKernel::default());
    let mut wedge = |e: &mut Edit, more: f64, to: f64| {
        let size = [20.0 + more, 12.0 + more, 8.0 + more];
        let whole = block(e, "wedge", size, [to, 0.0, 0.0]);
        let gone = block(e, "gone", [20.0, 20.0, 20.0], [0.0, 0.0, 0.0]);
        let turn = Mat4::from_axis_angle(Vec3::Z, 0.5, 0.0);
        e.document_mut().transform(gone, &turn).unwrap();
        let off = to + 17.0 + more / 2.0;
        let gone = at(e, gone, Vec3::new(off, 4.0, 0.0));
        cut(e, whole, gone)
    };
    let tray = block(&mut e, "tray", [30.0, 22.0, 12.0], [0.0, 0.0, 0.0]);
    let room = wedge(&mut e, 0.1, 0.0);
    let room = at(&mut e, room, Vec3::new(0.0, 0.0, 4.0));
    let tray = cut(&mut e, tray, room);
    let part = wedge(&mut e, 0.0, 60.0);
    let turn = Mat4::from_axis_angle(Vec3::new(0.6, 0.0, 0.8), 1.9, 0.0);
    e.document_mut().transform(part, &turn).unwrap();
    let part = at(&mut e, part, Vec3::new(60.0, 10.0, 5.0));
    assert!(looked_at(&mut e).is_empty());
    let [from, to] = [part, tray].map(|id| e.document().bounds(id).unwrap().center());
    // On nothing it says so, and it stays.
    drag(&mut e, from, Vec3::new(30.0, -18.0, 0.0));
    assert!(e.status().starts_with("drag it onto"), "{}", e.status());
    drag(&mut e, from, to);
    assert!(e.status().contains("by their faces"), "{}", e.status());
    let there = e.document().bounds(part).unwrap();
    let c = there.center();
    assert!(
        c.x.abs() < 0.2 && c.y.abs() < 0.2 && (there.min.z).abs() < 0.2,
        "{there:?}"
    );
    assert_eq!(inside(&mut e, part, tray), 0);
    e.run(Command::Undo);
    assert!((e.document().bounds(part).unwrap().center().x - 60.0).abs() < 1.0e-6);
}

/// A shell that two dimples hold goes there more ways than one, and is asked for the
/// next one until it is where it began.
#[test]
fn what_was_put_together_is_turned_round_and_comes_back() {
    let mut e = Editor::new(OcctKernel::default());
    let bone = block(&mut e, "bone", [40.0, 8.0, 8.0], [0.0, 0.0, 0.0]);
    let mut bone = bone;
    for y in [4.8, -4.8] {
        let dimple = ball(&mut e, "dimple", 2.0, [0.0, y, 0.0]);
        bone = cut(&mut e, bone, dimple);
    }
    let shell = block(&mut e, "shell", [16.0, 16.0, 11.0], [0.0, 40.0, 1.0]);
    let room = block(&mut e, "room", [20.0, 8.2, 11.0], [0.0, 40.0, -1.4]);
    let mut shell = cut(&mut e, shell, room);
    for y in [44.9, 35.1] {
        let stud = ball(&mut e, "stud", 1.9, [0.0, y, 0.0]);
        shell = join(&mut e, shell, stud);
    }
    let marks = looked_at(&mut e);
    let find = |kind: &str| {
        let same = |m: &&FitMark| m.kind == kind;
        marks
            .iter()
            .find(same)
            .unwrap_or_else(|| panic!("no {kind}: {marks:?}"))
    };
    let (from, to) = (find("Inner pins").at, find("Outer hollows").at);
    drag(&mut e, from, to);
    let was = e.document().bounds(shell).unwrap();
    assert!(e.can_turn_round(), "{}", e.status());
    let mut seen = Vec::new();
    loop {
        e.run(Command::TurnRound);
        assert!(e.status().contains("turned round"), "{}", e.status());
        let of = e.status().split(" of the ").nth(1).unwrap();
        let many: usize = of.split(' ').next().unwrap().parse().unwrap();
        seen.push(e.document().bounds(shell).unwrap());
        if seen.len() == many {
            break;
        }
    }
    assert!(seen.len() >= 2);
    let now = seen.last().unwrap();
    assert!((now.min - was.min).length() < 1.0e-6 && (now.max - was.max).length() < 1.0e-6);
    e.run(Command::Undo);
    let before = e.document().bounds(shell).unwrap();
    assert!((before.center() - seen[seen.len() - 2].center()).length() < 1.0e-6);
}
