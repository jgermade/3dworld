//! What is drawn on a face is added or cut, wherever on the face it is.

use w3d_core::kernel::{Mat4, Quality, Vec3};
use w3d_core::{Document, Outline, Sketch};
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
