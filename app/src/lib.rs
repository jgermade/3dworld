//! The modeller.
//!
//! Split on purpose, and the split is the only structural decision in here:
//!
//! - [`editor`] is what the modeller *does* — commands, selection, the rule
//!   that a drag is not a click — with no window and no GPU in it, so
//!   `cargo test` can drive it.
//! - [`stage`] is the editor, egui and a surface together, and is told what
//!   happened. The desktop and the browser have the same one.
//! - `shell` is the window on the desktop. It is thin by construction:
//!   everything it could get wrong that a test could catch has been moved out
//!   of it. The browser's is in `w3d-web`, and [`page`] is what it has to know
//!   of egui.
//!
//! [`files`] is where a document comes from and goes to, which is a path on one
//! and a download on the other.
//!
//! [`ui`] is what the cards over the scene hold, drawn without a window so that
//! a test can press them.
//!
//! [`scene`] sits between them and owns the map from the document to the GPU,
//! which neither `w3d-core` nor `w3d-render` may own — the document must not
//! know what a GPU is, and the renderer must not know what a document is.

pub mod editor;
pub mod files;
pub mod gizmo;
pub mod page;
pub mod scene;
#[cfg(not(target_arch = "wasm32"))]
pub mod shell;
pub mod stage;
pub mod touch;
pub mod ui;

pub use editor::{Button, Command, Editor, Input, Reaction};
pub use scene::Scene;
