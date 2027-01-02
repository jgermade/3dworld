//! The document, history, selection and tessellation cache — everything the
//! modeller is, above the seam.
//!
//! It is generic over [`w3d_kernel::GeometryKernel`] and names no backend. The
//! whole of it is testable against `w3d-kernel-fake` with no OCCT, no browser
//! and no `.wasm` anywhere.

pub mod arena;
mod armour;
pub mod ball;
mod bench;
pub mod between;
pub mod document;
pub mod edge;
pub mod face;
pub mod facets;
pub mod fitting;
pub mod fold;
pub mod history;
pub mod joint;
pub mod line;
pub mod nest;
pub mod reference;
pub mod ring;
pub mod round;
pub mod sections;
pub mod sketch;
pub mod snap;

pub use arena::{Arena, Id};
pub use armour::Armour;
pub use ball::BallJoint;
pub use document::{
    Document, DocumentError, Loaded, LoadedNode, Node, NodeId, PushPull, Uid, Unit,
};
pub use edge::Edge;
pub use face::{FaceError, FaceLoop, face_loop};
pub use fold::{Fold, Girth};
pub use history::History;
pub use joint::Joint;
pub use sections::{Section, Sections, Shape};
pub use sketch::{Drawing, Outline, Sketch};
pub use snap::{SnapPoint, Spot};

/// Re-exported so callers need one dependency, not two, and so that the
/// kernel's vocabulary is the document's vocabulary.
pub use w3d_kernel as kernel;
