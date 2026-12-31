//! Working from a model: its pieces are copied into solids and measured, and
//! what they are measured against is the file and not what was made of it.
#![cfg(feature = "occt")]

use std::path::PathBuf;
use std::time::{Duration, Instant};
use w3d_app::editor::{Command, Editor};
use w3d_core::kernel::{BooleanOp, Vec3};
use w3d_kernel_occt::OcctKernel;

fn file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("w3d-{name}-{}.3mf", std::process::id()))
}

/// A block with a pin on it and a hole through both, and away from it another block.
fn sample(name: &str) -> PathBuf {
    let mut e = Editor::new(OcctKernel::default());
    let run = |e: &mut Editor<OcctKernel>, c: Command| e.try_run(c).unwrap();
    let add = |e: &mut Editor<OcctKernel>, shape, size, at| {
        run(e, shape);
        run(e, Command::Resize(size));
        run(e, Command::MoveTo(at));
        e.selection()[0]
    };
    let block = add(
        &mut e,
        Command::AddBox,
        Vec3::new(30.0, 20.0, 10.0),
        Vec3::ZERO,
    );
    let (thick, thin) = (Vec3::new(12.0, 12.0, 18.0), Vec3::new(5.0, 5.0, 60.0));
    add(
        &mut e,
        Command::AddCylinder,
        thick,
        Vec3::new(4.0, 0.0, 9.0),
    );
    e.select_row(block, true);
    run(&mut e, Command::Boolean(BooleanOp::Union));
    let whole = e.selection()[0];
    add(&mut e, Command::AddCylinder, thin, Vec3::new(4.0, 0.0, 0.0));
    e.select_row(whole, true);
    run(&mut e, Command::Boolean(BooleanOp::Difference));
    run(&mut e, Command::AddBox);
    run(&mut e, Command::MoveTo(Vec3::new(50.0, 0.0, 0.0)));
    run(&mut e, Command::ClearSelection);
    let path = file(name);
    run(
        &mut e,
        Command::Export3mfPath {
            plate: false,
            path: path.clone(),
        },
    );
    path
}

fn working_from(name: &str) -> Editor<OcctKernel> {
    let path = sample(name);
    let mut e = Editor::new(OcctKernel::default());
    let opened = e.try_run(Command::OpenReferencePath(path.clone()));
    let _ = std::fs::remove_file(path);
    opened.unwrap();
    assert!(e.document().is_empty(), "it is not part of the document");
    assert_eq!(e.referring().unwrap().pieces.len(), 2);
    e
}

fn wait(e: &mut Editor<OcctKernel>) {
    let from = Instant::now();
    while e.attend() {
        assert!(from.elapsed() < Duration::from_secs(120), "{}", e.status());
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn every_piece_is_copied_to_within_what_it_was_drawn_to() {
    let mut e = working_from("copied");
    e.try_run(Command::CopyPieces).unwrap();
    wait(&mut e);
    for i in 0..2 {
        let m = e.measured(i).unwrap_or_else(|| panic!("{}", e.status()));
        assert!(m.closed, "{i} has a hole in it");
        assert!(m.mean() < 0.02, "{i}: {}", m.mean());
        assert!(m.worst() < 0.1, "{i}: {}", m.worst());
        assert!(!e.sees_piece(i), "the copy is where it was");
        let id = e.copy_of(i).unwrap();
        let size = e.document().bounds(id).unwrap().size();
        let was = e.referring().unwrap().pieces[i].piece.bounds().size();
        assert!((size - was).length() < 0.05, "{size:?} for {was:?}");
    }

    // One step each, and what has no copy is seen again.
    e.try_run(Command::Undo).unwrap();
    // What has most in it is copied last.
    let much = |i: usize| e.referring().unwrap().pieces[i].piece.triangles.len();
    let (first, last) = if much(0) < much(1) { (0, 1) } else { (1, 0) };
    assert!(e.copy_of(last).is_none() && e.sees_piece(last));
    assert!(e.copy_of(first).is_some() && !e.sees_piece(first));
    e.try_run(Command::Undo).unwrap();
    assert!(e.document().is_empty());
}

#[test]
fn a_solid_made_by_hand_is_measured_and_again_when_it_changes() {
    let mut e = working_from("by-hand");
    e.try_run(Command::AddBox).unwrap();
    e.try_run(Command::Resize(Vec3::new(30.0, 20.0, 10.0)))
        .unwrap();
    // Where the block of the one with the pin is.
    let pieces = &e.referring().unwrap().pieces;
    let all = pieces.iter().map(|p| p.piece.bounds());
    let pinned = all.max_by(|a, b| a.size().z.total_cmp(&b.size().z));
    let corner = pinned.unwrap().min;
    let middle = corner + Vec3::new(15.0, 10.0, 5.0);
    e.try_run(Command::MoveTo(middle)).unwrap();
    let id = e.selection()[0];
    e.try_run(Command::MeasureSelected).unwrap();
    wait(&mut e);
    let piece = e.piece_like(id).expect("the one in the same place");
    // It has no pin: the top of that is as far off as it is high.
    let m = e.measured(piece).unwrap();
    assert!((m.missing.worst - 13.0).abs() < 0.05, "{:?}", m.missing);

    e.try_run(Command::Resize(Vec3::new(30.4, 20.0, 10.0)))
        .unwrap();
    assert!(e.measured(piece).is_none(), "that was another solid");
    wait(&mut e);
    let m = e.measured(piece).unwrap();
    // On its two ends, where nothing else is nearer.
    assert!((m.off.worst - 0.2).abs() < 0.02 || m.off.worst > 0.2);
}

#[test]
fn another_document_has_no_copies() {
    let mut e = working_from("another");
    e.try_run(Command::ChoosePiece(1)).unwrap();
    e.try_run(Command::CopyPiece).unwrap();
    wait(&mut e);
    assert!(e.copy_of(1).is_some());
    let path = file("another").with_extension("w3d");
    e.try_run(Command::SaveAsPath(path.clone())).unwrap();
    e.try_run(Command::OpenPath(path.clone())).unwrap();
    let _ = std::fs::remove_file(path);
    assert!(!e.document().is_empty());
    assert!(e.copy_of(1).is_none() && e.sees_piece(1));
}
