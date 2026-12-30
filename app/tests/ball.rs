//! A thigh and a shin that meet, made to turn about each other.

#![cfg(feature = "occt")]

use w3d_core::kernel::{BooleanOp, GeometryKernel, Mat4, Mesh, Quality, Tolerance, Vec3};
use w3d_core::sections::Sections;
use w3d_core::{BallJoint, Document, NodeId};
use w3d_kernel_occt::OcctKernel;

/// Two long limbs of clay, `gap` apart.
fn limbs(gap: f64) -> (Document<OcctKernel>, NodeId, NodeId) {
    let mut doc = Document::new(OcctKernel::default());
    let mut limb = |name: &str, way: f64| {
        let mut sections = Sections::clay();
        sections.stretch(true, Vec3::new(0.0, 0.0, 20.0));
        sections.shift(Vec3::new(0.0, 0.0, -10.0 + way * (19.9 + gap / 2.0)));
        doc.add_shape(name, sections).unwrap()
    };
    let (thigh, shin) = (limb("thigh", 1.0), limb("shin", -1.0));
    (doc, thigh, shin)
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
    let mesh = doc
        .kernel()
        .tessellate(body, Quality::new(0.02, 0.2))
        .unwrap();
    within(&mesh)
}

#[test]
fn a_ball_is_gripped_by_its_socket_and_turns_in_it() {
    // Overlapping, and with a gap that the neck and the arm have to cross.
    for gap in [-1.0, 0.5, 9.0] {
        let (mut doc, thigh, shin) = limbs(gap);
        let joint = BallJoint {
            at: doc.meeting(thigh, shin).unwrap(),
            radius: 3.0,
            fit: -0.25,
        };
        assert!(joint.at.length() < 0.01, "{joint:?}");
        doc.ball_joint(thigh, shin, &joint).unwrap();
        assert_eq!(doc.node(thigh).unwrap().name, "thigh");
        // The ball hangs below the thigh and the cup stands above the shin.
        let (up, down) = (doc.bounds(thigh).unwrap(), doc.bounds(shin).unwrap());
        assert!((up.min.z + 3.0).abs() < 0.02, "{gap}: {up:?}");
        assert!(
            (down.max.z - 2.875 * 0.3).abs() < 0.3 || gap < 0.0,
            "{gap}: {down:?}"
        );

        // They touch where the socket grips and nowhere else, straight or bent.
        let mut kernel = OcctKernel::default();
        let mut carry = |id: NodeId| {
            let bytes = doc.kernel().save_body(doc.node(id).unwrap().body).unwrap();
            kernel.load_body(&bytes).unwrap()
        };
        let (a, b) = (carry(thigh), carry(shin));
        for bend in [0.0_f64, 35.0] {
            let turn = Mat4::from_axis_angle(Vec3::X, bend.to_radians(), 1.0e-9);
            let bent = kernel.transform(b, &turn).unwrap();
            let shared = kernel
                .boolean(
                    BooleanOp::Intersection,
                    a,
                    bent,
                    Tolerance::new(1.0e-6, 1.0e-6),
                )
                .and_then(|s| kernel.tessellate(s, Quality::new(0.01, 0.2)))
                .map_or(0.0, |m| within(&m));
            // A shell an eighth of a millimetre thick over most of the ball.
            eprintln!("gap {gap}, bent {bend}: {shared:.2} mm³ shared");
            assert!(
                shared > 4.0 && shared < 14.2,
                "gap {gap}, bent {bend}: {shared}"
            );
        }
        // Undone in one step.
        let whole = volume(&doc, thigh);
        doc.undo();
        assert!((volume(&doc, thigh) - whole).abs() > 1.0);
        assert!(doc.node(shin).unwrap().shape.is_some());
    }
}

#[test]
fn a_ball_larger_than_the_part_is_refused_and_changes_nothing() {
    let (mut doc, thigh, shin) = limbs(0.0);
    let before = doc.node(thigh).unwrap().body;
    let joint = BallJoint {
        at: Vec3::ZERO,
        radius: 60.0,
        fit: 0.0,
    };
    assert!(doc.ball_joint(thigh, shin, &joint).is_err());
    assert_eq!(doc.node(thigh).unwrap().body, before);
}
