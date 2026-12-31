//! Fixture regression suite for degenerate input, tangencies, and micro-tolerances.
//!
//! B-rep kernels (and OpenCASCADE specifically) fail on degenerate geometry:
//! coincident faces, tangent surfaces, thin walls, and micro-tolerances.
//! This suite exercises these edge cases against `OcctKernel` to verify that
//! operations either succeed with clean topology or fail with a clear error,
//! never crashing, panicking, or corrupting memory.

use w3d_core::Document;
use w3d_core::kernel::{
    BooleanOp, GeometryKernel, Mat4, Mesh, Profile, Quality, SketchPlane, Tolerance, Vec3,
};
use w3d_kernel_occt::OcctKernel;

#[test]
fn coincident_faces_boolean_union_merges_adjacent_boxes() {
    let mut d = Document::new(OcctKernel::new());
    let a = d.add_box("A", Vec3::new(20.0, 20.0, 20.0)).unwrap();
    let b = d.add_box("B", Vec3::new(20.0, 20.0, 20.0)).unwrap();

    // Move B right next to A so they share the face at X = 10.0
    d.transform(b, &Mat4::from_translation(Vec3::new(20.0, 0.0, 0.0)))
        .unwrap();

    let united = d.boolean(BooleanOp::Union, a, b).unwrap();
    let topo = d.topology(united).unwrap();
    let bounds = d.bounds(united).unwrap();

    // Merged single solid of size (40, 20, 20). OCCT retains coplanar face patches
    // (10 faces total) unless shape unification (ShapeUpgrade_UnifySameDomain) is run.
    assert_eq!(topo.solids, 1);
    assert!(
        topo.faces == 10 || topo.faces == 6,
        "OCCT coplanar faces count: got {}",
        topo.faces
    );
    assert_eq!(bounds.size(), Vec3::new(40.0, 20.0, 20.0));
}

#[test]
fn coincident_faces_difference_returns_original_operand() {
    let mut d = Document::new(OcctKernel::new());
    let a = d.add_box("A", Vec3::new(20.0, 20.0, 20.0)).unwrap();
    let b = d.add_box("B", Vec3::new(20.0, 20.0, 20.0)).unwrap();

    // Move B adjacent to A (sharing face at X = 10.0)
    d.transform(b, &Mat4::from_translation(Vec3::new(20.0, 0.0, 0.0)))
        .unwrap();

    let diff = d.boolean(BooleanOp::Difference, a, b).unwrap();
    let bounds = d.bounds(diff).unwrap();
    assert_eq!(bounds.size(), Vec3::new(20.0, 20.0, 20.0));
}

#[test]
fn tangent_cylinder_to_box_face_boolean() {
    let mut d = Document::new(OcctKernel::new());
    let box_id = d.add_box("Box", Vec3::new(20.0, 20.0, 20.0)).unwrap();
    let cyl = d.add_cylinder("Cyl", 5.0, 20.0).unwrap();

    // Move cylinder so its side is tangent to the box face at X = 10.0 (center at X = 15.0)
    d.transform(cyl, &Mat4::from_translation(Vec3::new(15.0, 0.0, 0.0)))
        .unwrap();

    let united = d.boolean(BooleanOp::Union, box_id, cyl).unwrap();
    let topo = d.topology(united).unwrap();
    // Tangent 1D line contact produces a 2-solid compound in OCCT without volume penetration
    assert_eq!(topo.solids, 2);

    let mesh = d.mesh(united).unwrap();
    assert!(mesh.triangle_count() > 0);
}

#[test]
fn touching_spheres_at_a_single_point() {
    let mut d = Document::new(OcctKernel::new());
    let s1 = d.add_sphere("S1", 10.0).unwrap();
    let s2 = d.add_sphere("S2", 10.0).unwrap();

    // Distance between centers = 20.0 (touching tangentially at 1 point)
    d.transform(s2, &Mat4::from_translation(Vec3::new(20.0, 0.0, 0.0)))
        .unwrap();

    let res = d.boolean(BooleanOp::Union, s1, s2);
    assert!(
        res.is_ok(),
        "union of point-touching spheres must not panic"
    );
}

#[test]
fn thin_wall_box_primitive() {
    let mut d = Document::new(OcctKernel::new());
    // Box with 1e-4 mm thickness
    let thin = d.add_box("Thin", Vec3::new(10.0, 10.0, 1e-4)).unwrap();
    let topo = d.topology(thin).unwrap();
    assert_eq!(
        (topo.solids, topo.faces, topo.edges, topo.vertices),
        (1, 6, 12, 8)
    );

    let bounds = d.bounds(thin).unwrap();
    assert!((bounds.size().z - 1e-4).abs() < 1e-6);
}

#[test]
fn micro_radius_fillet() {
    let mut d = Document::new(OcctKernel::new());
    let box_id = d.add_box("Box", Vec3::new(10.0, 10.0, 10.0)).unwrap();

    // Extremely small fillet radius (0.01 mm)
    let filleted = d.fillet(box_id, 0.01);
    assert!(filleted.is_ok(), "micro fillet on box edges succeeds");
}

#[test]
fn revolve_profile_degrees_and_bounds() {
    let mut d = Document::new(OcctKernel::new());
    let prof = w3d_core::kernel::Profile::Rectangle {
        width: 10.0,
        height: 20.0,
    };

    // An axis through the middle of the profile is the degenerate case, and it
    // belongs in this file: a profile is centred on the origin, so a turn about
    // an axis through the origin sweeps each half of it over the other and the
    // result covers itself twice. OpenCASCADE refuses it, which is the right
    // answer and the one this suite exists to pin — it is *not* a crash, and it
    // is not a solid either. This test asked for it and passed until
    // 2026-09-14, because the backend was quietly substituting a cylinder for
    // the profile and never revolving anything at all.
    let refused = d.add_revolve(
        "Degenerate",
        &prof,
        Vec3::ZERO,
        Vec3::Y,
        std::f64::consts::PI,
    );
    let message = refused
        .expect_err("a profile turned about its own middle")
        .to_string();
    assert!(
        message.contains("revolved"),
        "refused, but without saying what was wrong: {message}"
    );

    // Beside the axis it is an ordinary half tube, and the arithmetic is
    // Pappus's: half of 2 pi R A, with R = 20 and A = 200.
    let revolved = d
        .add_revolve(
            "Revolved",
            &prof,
            Vec3::new(-20.0, 0.0, 0.0),
            Vec3::Y,
            std::f64::consts::PI,
        )
        .unwrap();
    let bounds = d.bounds(revolved).unwrap();
    // The profile spans x from -5 to 5, so its distance from the axis at
    // x = -20 runs 15 to 25. Half a turn leaves the starting face where it was
    // and carries its far edge round to x = -45, so the span is 50 — not 45,
    // which is what this test asked for on its first draft and is the radius
    // rather than the reach.
    assert!((bounds.size().x - 50.0).abs() < 1e-6, "{bounds:?}");
    assert!((bounds.size().y - 20.0).abs() < 1e-6, "{bounds:?}");
    assert!((bounds.size().z - 25.0).abs() < 1e-6, "{bounds:?}");
}

#[test]
fn sweep_and_loft_degenerate_and_valid_inputs() {
    let mut d = Document::new(OcctKernel::new());
    let prof = w3d_core::kernel::Profile::Circle { radius: 5.0 };
    let pts = [Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0)];
    let swept = d.add_sweep("Swept", &prof, &pts).unwrap();
    assert!(d.bounds(swept).unwrap().size().z > 0.0);

    let profiles = [
        w3d_core::kernel::Profile::Circle { radius: 10.0 },
        w3d_core::kernel::Profile::Circle { radius: 5.0 },
    ];
    let planes = [
        w3d_core::kernel::SketchPlane::default(),
        w3d_core::kernel::SketchPlane {
            origin: Vec3::new(0.0, 0.0, 20.0),
            x_axis: Vec3::X,
            y_axis: Vec3::Y,
        },
    ];
    let lofted = d.add_loft("Lofted", &profiles, &planes).unwrap();
    assert!(d.bounds(lofted).unwrap().size().z > 0.0);
}

#[test]
fn what_two_solids_apart_have_in_common_has_an_empty_mesh() {
    let mut k = OcctKernel::new();
    let one = k.create_box(Vec3::new(1.0, 1.0, 1.0)).unwrap();
    let far = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));
    let other = k.transform(one, &far).unwrap();
    let tolerance = Tolerance::new(1.0e-6, 1.0e-6);
    // Refusing to make it is an answer as well. Reading from null is not.
    if let Ok(both) = k.boolean(BooleanOp::Intersection, one, other, tolerance) {
        let mesh = k.tessellate(both, Quality::new(0.1, 0.5)).unwrap();
        assert!(mesh.indices.is_empty() && mesh.positions.is_empty());
    }
}

/// A cut like the ones of a letter: a straight side, and a curve that comes back
/// beside it and goes `over` it, so far along.
fn crossing(z: f64, over: f64, far: f64) -> (Profile, SketchPlane) {
    let (ax, ay) = (-0.34, 0.28);
    let along = |t: f64, off: f64| (ax * t + off * 0.64, ay * t + off * 0.77);
    let mut vertices = vec![(0.0, 0.0), (ax, ay)];
    let mut places = vec![0.0, 0.0];
    for (i, (t, off)) in [(far, -over), (far - 0.15, over), (0.4, 0.02), (0.2, 0.04)]
        .into_iter()
        .enumerate()
    {
        vertices.push(along(t, -off));
        places.push((i as f64 + 1.0) / 5.0);
    }
    vertices.push((-0.06, -0.07));
    places.push(0.0);
    let plane = SketchPlane {
        origin: Vec3::new(0.0, 0.0, z),
        ..SketchPlane::default()
    };
    let outline = Profile::Outline {
        vertices,
        along: places,
    };
    (outline, plane)
}

/// The mesher leaves out one in four of these faces, or a point of the edge, and
/// says that it is done: a solid with a hole in it, which cannot be printed.
#[test]
fn a_flat_face_that_crosses_itself_by_nothing_is_still_filled() {
    for over in [0.0001, 0.0003, 0.001, 0.002, 0.004, 0.008] {
        for far in [0.75, 0.8, 0.85, 0.9, 0.95] {
            for sag in [0.1, 0.03, 0.01] {
                let mut k = OcctKernel::default();
                let run = [0.0, 1.0].map(|z| crossing(z, over, far)).to_vec();
                let body = k.stack(&[run]).unwrap();
                let mesh = k.tessellate(body, Quality::new(sag, 1.0)).unwrap();
                assert_eq!(open_sides(&mesh), 0, "over {over} at {far}, to {sag}");
            }
        }
    }
}

/// How many sides of triangles are met by none going the other way.
fn open_sides(mesh: &Mesh) -> usize {
    let mut sides = std::collections::HashMap::new();
    for t in mesh.indices.chunks(3) {
        let at = |i: usize| mesh.positions[t[i % 3] as usize].map(|v| (v + 0.0).to_bits());
        for i in 0..3 {
            let (a, b) = (at(i), at(i + 1));
            *sides.entry((a, b)).or_insert(0) += 1;
            *sides.entry((b, a)).or_insert(0) -= 1;
        }
    }
    sides.values().filter(|n| **n > 0).count()
}
