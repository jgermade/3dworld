//! A shin, as somebody types it: five sections and two rounded ends.

#![cfg(feature = "occt")]

use std::time::Instant;
use w3d_app::editor::{Command, Editor};
use w3d_core::sections::{Section, Sections};
use w3d_kernel_occt::OcctKernel;

#[test]
fn a_limb_of_five_sections_is_made_at_its_size() {
    let rows = [
        (11.0, 5.8, 6.4, 8.8, 1.0),
        (19.0, 6.8, 8.0, 8.8, 1.3),
        (30.0, 9.0, 11.0, 8.9, 1.8),
        (37.0, 8.6, 9.6, 8.9, 0.9),
        (40.0, 7.6, 8.0, 8.8, 0.5),
    ];
    for (square, faceted) in [(0.0, false), (10.0, false), (60.0, false), (45.0, true)] {
        let mut editor = Editor::new(OcctKernel::default());
        editor.run(Command::StartSections);
        editor.run(Command::SetSections(Sections {
            list: rows
                .map(|(height, width, depth, right, back)| Section {
                    height,
                    width,
                    depth,
                    right,
                    back,
                    ..Section::default()
                })
                .to_vec(),
            square,
            faceted,
            top: 0.8,
            bottom: 0.6,
        }));
        let start = Instant::now();
        editor.try_run(Command::FinishSections).unwrap();
        let made = start.elapsed();
        let id = editor.selection()[0];
        let triangles = editor.document_mut().mesh(id).unwrap().triangle_count();
        eprintln!(
            "square {square} faceted {faceted}: made in {made:?}, meshed by {:?}, {triangles} triangles",
            start.elapsed()
        );
        let size = editor.selection_bounds().unwrap().size();
        // What was typed and nothing more: the widest section, the two that
        // reach furthest forward and back, and the ends.
        assert!((size.x - 9.0).abs() < 0.01, "{size:?}");
        assert!((size.y - 11.2).abs() < 0.02, "{size:?}");
        assert!((size.z - 30.379).abs() < 0.01, "{size:?}");
    }
}

#[test]
fn a_ball_of_two_sections_is_as_round_as_it_says_and_no_bigger() {
    // Nearly all rounded end, which is where a surface through close sections
    // is most tempted to swing out.
    let mut editor = Editor::new(OcctKernel::default());
    editor.run(Command::StartSections);
    let section = |height| Section {
        height,
        width: 20.0,
        depth: 20.0,
        right: 0.0,
        back: 0.0,
        ..Section::default()
    };
    editor.run(Command::SetSections(Sections {
        list: vec![section(0.0), section(1.0)],
        square: 0.0,
        faceted: false,
        top: 9.5,
        bottom: 9.5,
    }));
    editor.try_run(Command::FinishSections).unwrap();
    let size = editor.selection_bounds().unwrap().size();
    assert!(size.x < 20.01 && size.y < 20.01, "{size:?}");
    assert!((19.7..=20.0).contains(&size.z), "{size:?}");
}

#[test]
fn a_ball_pulled_by_hand_is_a_solid_where_it_was_pulled_to() {
    use w3d_core::kernel::Vec3;
    use w3d_core::sections::Touch;
    let mut sections = Sections::clay();
    // A nose, and a hollow either side of it.
    for (at, by, size) in [
        (Vec3::new(0.0, -10.0, 0.0), Vec3::new(0.0, -3.0, 0.0), 2.0),
        (Vec3::new(4.0, -9.1, 2.0), Vec3::new(-0.4, 0.9, 0.0), 2.5),
        (Vec3::new(-4.0, -9.1, 2.0), Vec3::new(0.4, 0.9, 0.0), 2.5),
    ] {
        sections.ready(at, size);
        sections.pull(&[Touch { at, by }], size);
    }
    let mut editor = Editor::new(OcctKernel::default());
    editor.run(Command::StartClay);
    editor.run(Command::SetSections(sections));
    editor.try_run(Command::FinishSections).unwrap();
    let bounds = editor.selection_bounds().unwrap();
    assert!((bounds.min.y + 13.0).abs() < 0.3, "{bounds:?}");
    assert!((bounds.max.y - 10.0).abs() < 0.1, "{bounds:?}");
    assert!((bounds.max.z - 9.9).abs() < 0.01, "{bounds:?}");
}
