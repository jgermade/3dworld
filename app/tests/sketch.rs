//! What is drawn on a face is added or cut, wherever on the face it is.

use w3d_core::kernel::{Mat4, Quality, Vec3};
use w3d_core::{Document, Drawing, Outline, Sketch};
use w3d_kernel_truck::TruckKernel;

fn volume(d: &Document<TruckKernel>, id: w3d_core::NodeId) -> f64 {
    use w3d_core::kernel::GeometryKernel;
    let body = d.node(id).unwrap().body;
    let mesh = d
        .kernel()
        .tessellate(body, Quality::display_default())
        .unwrap();
    let p = |i: u32| {
        let q = mesh.positions[i as usize];
        Vec3::new(q[0].into(), q[1].into(), q[2].into())
    };
    mesh.indices
        .chunks(3)
        .map(|t| p(t[0]).dot(p(t[1]).cross(p(t[2]))) / 6.0)
        .sum()
}

/// Draws it on top of a box of 20 and pulls it out and in, and all the way
/// through.
fn drawn(outline: &Outline, area: f64) {
    for height in [6.0, -6.0, -20.0] {
        let mut d = Document::new(TruckKernel::new());
        let id = d.add_box("Box", Vec3::splat(20.0)).unwrap();
        let sketch = Sketch {
            outline: outline.clone(),
            holes: Vec::new(),
            height,
            place: Mat4::from_translation(Vec3::new(0.0, 0.0, 10.0)),
        };
        let said = d.sketch_onto(id, &sketch);
        let (got, due) = (volume(&d, id), 8000.0 + area * height);
        assert!(
            said.is_ok() && (got - due).abs() < 8.0,
            "{height}: {got} and not {due}: {said:?}"
        );
    }
}

fn rectangle(min: (f64, f64), max: (f64, f64)) {
    let area = (max.0 - min.0) * (max.1 - min.1);
    drawn(&Outline::Rectangle { min, max }, area);
}

fn circle(centre: (f64, f64), radius: f64) {
    let area = std::f64::consts::PI * radius * radius;
    drawn(&Outline::Circle { centre, radius }, area);
}

#[test]
fn in_the_middle() {
    rectangle((-4.0, -3.0), (4.0, 3.0));
}

#[test]
fn up_to_an_edge() {
    rectangle((-4.0, 0.0), (4.0, 10.0));
}

#[test]
fn into_a_corner() {
    rectangle((2.0, 2.0), (10.0, 10.0));
}

#[test]
fn from_side_to_side() {
    rectangle((-10.0, -3.0), (10.0, 3.0));
}

#[test]
fn round() {
    circle((0.0, 0.0), 4.0);
}

#[test]
fn round_and_to_one_side() {
    circle((5.0, 2.0), 3.0);
}

#[test]
fn round_and_touching_an_edge_is_refused_as_a_hole() {
    let mut d = Document::new(TruckKernel::new());
    let id = d.add_box("Box", Vec3::splat(20.0)).unwrap();
    let sketch = Sketch {
        outline: Outline::Circle {
            centre: (0.0, 6.0),
            radius: 4.0,
        },
        holes: Vec::new(),
        height: -6.0,
        place: Mat4::from_translation(Vec3::new(0.0, 0.0, 10.0)),
    };
    let said = d.sketch_onto(id, &sketch).unwrap_err().to_string();
    assert!(said.contains("just touches"), "{said}");
}

#[test]
fn with_lines() {
    let corners = vec![(-4.0, -4.0), (4.0, -4.0), (0.0, 5.0)];
    drawn(&Outline::Lines { corners }, 36.0);
}

fn ring(place: Mat4) -> Drawing {
    Drawing {
        outlines: vec![
            Outline::Rectangle {
                min: (-8.0, -6.0),
                max: (8.0, 6.0),
            },
            Outline::Circle {
                centre: (-3.0, 0.0),
                radius: 2.0,
            },
            Outline::Circle {
                centre: (4.0, 0.0),
                radius: 3.0,
            },
        ],
        place,
    }
}

const RING: f64 = 16.0 * 12.0 - std::f64::consts::PI * (4.0 + 9.0);

#[test]
fn what_is_inside_an_outline_is_left_empty() {
    let mut d = Document::new(TruckKernel::new());
    let region = ring(Mat4::IDENTITY).region(0).unwrap();
    assert!(d.part_under(&region).is_none());
    for height in [5.0, -5.0] {
        let sketch = Sketch {
            height,
            ..region.clone()
        };
        let id = d.add_sketch("Plate", sketch).unwrap();
        let (got, due) = (volume(&d, id), RING * 5.0);
        assert!((got - due).abs() < 4.0, "{height}: {got} and not {due}");
        // It is still what was drawn, holes and all.
        let holes = d.node(id).unwrap().sketch.as_ref().unwrap().holes.len();
        assert_eq!(holes, 2);
    }
}

#[test]
fn and_is_left_as_it_is_on_a_part() {
    for height in [6.0, -6.0] {
        let mut d = Document::new(TruckKernel::new());
        let id = d.add_box("Box", Vec3::splat(20.0)).unwrap();
        let top = Mat4::from_translation(Vec3::new(0.0, 0.0, 10.0));
        let region = ring(top).region(0).unwrap();
        assert_eq!(d.part_under(&region), Some(id));
        let sketch = Sketch { height, ..region };
        d.sketch_onto(id, &sketch).unwrap();
        let (got, due) = (volume(&d, id), 8000.0 + RING * height);
        assert!((got - due).abs() < 8.0, "{height}: {got} and not {due}");
    }
}

#[test]
fn the_part_under_it_is_the_one_whose_side_it_is_on() {
    let mut d = Document::new(TruckKernel::new());
    let id = d.add_box("Box", Vec3::splat(20.0)).unwrap();
    let square = |x: f64, z: f64| Sketch {
        outline: Outline::Rectangle {
            min: (x - 2.0, -2.0),
            max: (x + 2.0, 2.0),
        },
        holes: Vec::new(),
        height: 0.0,
        place: Mat4::from_translation(Vec3::new(0.0, 0.0, z)),
    };
    assert_eq!(d.part_under(&square(0.0, 10.0)), Some(id));
    assert_eq!(d.part_under(&square(12.0, 10.0)), None, "beside it");
    assert_eq!(d.part_under(&square(0.0, 0.0)), None, "through it");
    assert_eq!(d.part_under(&square(0.0, -10.0)), None, "from the inside");
    d.set_visible(id, false).unwrap();
    assert_eq!(d.part_under(&square(0.0, 10.0)), None, "not seen");
}
