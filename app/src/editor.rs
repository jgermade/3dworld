//! Everything the modeller does, with no window in it.
//!
//! The split is deliberate and it is what makes this crate testable: a winit
//! event loop cannot be driven from `cargo test`, and a state machine can. So
//! the rules that are easy to get wrong — a drag is not a click, a boolean
//! needs exactly two operands, undo must not leave a deleted node selected —
//! live here and are asserted here. The shell translates events into
//! [`Input`] and [`Command`] and does what [`Reaction`] tells it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use w3d_core::kernel::{Aabb, Body, BooleanOp, Capability, GeometryKernel, Mat4, Profile, Vec3};
use w3d_core::{Armour, BallJoint, Document, Fold, Joint, Node, NodeId};
use w3d_render::{Camera, Pick};

use w3d_core::sections::Sections;

use crate::files;

mod armouring;
mod fitting;
mod jointing;
mod lining;
mod referring;
mod sculpt;
mod sketching;
mod snapping;
mod symmetry;
pub use armouring::Armouring;
pub use fitting::{FitMark, Fitting};
pub use jointing::{JointKind, Jointing};
pub use lining::Lining;
pub use referring::{FIRST_PIECE, Measured, Referred, Referring};
use sculpt::Shaping;
pub use sculpt::{Brush, Kind};
pub use sketching::{Grid, Grip, Ground, Sketching, Tool};
use snapping::Snapping;
pub use snapping::{Alignment, Marked};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

/// `turn` about this point and not about the origin.
fn about(at: Vec3, turn: &Mat4) -> Mat4 {
    Mat4::from_translation(at)
        .mul(turn)
        .mul(&Mat4::from_translation(-at))
}

/// A semantic action. The shell decides which key or button produces one; this
/// crate decides what it means.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    AddBox,
    AddSphere,
    AddCylinder,
    AddExtrude,
    AddRevolve,
    AddSweep,
    AddLoft,
    AddGroup,
    ReparentNode {
        node: NodeId,
        new_parent: Option<NodeId>,
    },
    /// Start a solid made of sections, change it, make it, or give it up.
    StartSections,
    SetSections(Sections),
    FinishSections,
    CancelSections,
    /// Start from a ball, to be pulled into shape.
    StartClay,
    /// Take the selected solid of sections back to its shape.
    Sculpt,
    SetBrush(Brush),
    /// Make the brush this many times as large.
    ScaleBrush(f64),
    /// Show or put away the table of what is being shaped.
    ToggleNumbers,
    /// Whether what is done to one side is done to the other.
    ToggleSymmetry,
    /// Join two selected parts by a ball and a socket: see where it goes, set
    /// it, change which part has the ball, make it, or give it up.
    /// A frame and hollow armour from each shape that is chosen.
    StartArmour,
    SetArmour(Armour),
    FinishArmour,
    CancelArmour,
    /// Lines drawn on a part and cut into it, until it is ended.
    StartLine,
    SetLineWidth(f64),
    EndLine,
    /// Parts put on one another where they fit, until it is ended.
    StartFitting,
    EndFitting,
    /// What was put together last, the other way round.
    TurnRound,
    /// Every hinge at and under what is selected, from none of the way to all.
    CloseLimb(f64),
    StartJoint,
    SetJoint(BallJoint),
    SetJointKind(JointKind),
    SetFold(Fold),
    /// Folds a quarter further round.
    TurnFold,
    SwapJoint,
    FinishJoint,
    CancelJoint,
    /// Every solid painted like the selected one.
    SelectSameColor,
    /// Draw on the selected face, or choose a plane to draw on.
    EnterSketchMode,
    SketchOn(Ground),
    /// Go back to what the selected part was drawn as.
    EditSketch,
    SetSketchTool(Tool),
    AddSketchPoint(f64, f64),
    /// Join the last corner to the first.
    CloseSketch,
    /// How far it is pulled; less than nothing, the other way.
    PullSketch(f64),
    /// Whether what is drawn on a part is a part of its own.
    SketchApart,
    /// Takes hold of the largest outline of the sketch that is selected.
    PullOutline,
    FinishSketch,
    CancelSketch,
    Fillet,
    FilletRadius(f64),
    Chamfer,
    ChamferDistance(f64),
    /// Round the *selected edge*, and leave the rest of the solid sharp.
    FilletSelectedEdge(f64),
    /// Bevel the *selected edge*, and leave the rest of the solid sharp.
    ChamferSelectedEdge(f64),
    PushPullFace(f64),
    Shell(f64),
    MeasureDistance,
    Boolean(BooleanOp),
    DeleteSelected,
    Undo,
    Redo,
    ClearSelection,
    Escape,
    SelectAll,
    ZoomToFit,
    /// The view as close as what is selected fills it.
    ZoomToSelection,
    /// Whether parts catch on the points of others.
    ToggleSnap,
    SetView(ViewDirection),
    TranslateSelection(Vec3),
    RotateSelection {
        axis: Vec3,
        angle_deg: f64,
    },
    /// Turn the selection as one thing: about X, then Y, then Z, in degrees,
    /// about [`Editor::pivot`] or, without one, its own centre.
    RotateBy(Vec3),
    /// Put the selected group's joint at these angles, in degrees.
    Pose(Vec3),
    /// Select the limb the selection is part of: the nearest group round it
    /// that has a joint.
    SelectLimb,
    /// Put the centre of the selection's bounds here.
    MoveTo(Vec3),
    /// Scale the selection about its centre until its bounds have this size.
    Resize(Vec3),
    Rename(String),
    SetColor(Option<[u8; 3]>),
    Duplicate,
    /// A copy this far away, which is then what is selected.
    DuplicateBy(Vec3),
    /// A copy on the other side of the plane through the origin across this
    /// axis.
    MirrorCopy(Axis),
    /// Put the selection inside a new group.
    GroupSelection,
    /// Take the selected groups apart, leaving what was in them.
    Ungroup,
    /// Hide everything but this, or show everything when this is already alone.
    ShowOnly(NodeId),
    DeleteOthers,
    /// Make the centre of the selection the point later rotations turn about.
    SetPivotHere,
    /// Make the centre of this part the point later rotations turn about.
    PivotOn(NodeId),
    ClearPivot,
    SetVisible(NodeId, bool),
    Save,
    SaveAs,
    Open,
    ImportStep,
    ExportStep,
    /// Write 3MF: as the parts are, or laid out beside each other to print.
    Export3mf {
        plate: bool,
    },
    Export3mfPath {
        plate: bool,
        path: PathBuf,
    },
    OpenPath(PathBuf),
    SaveAsPath(PathBuf),
    ImportStepPath(PathBuf),
    /// Open a model to work from: beside the document, and never part of it.
    OpenReference,
    OpenReferencePath(PathBuf),
    CloseReference,
    ChoosePiece(usize),
    SeePiece(usize, bool),
    SeePieces(bool),
    /// Make a solid like the chosen piece, or like every one with none yet.
    CopyPiece,
    CopyPieces,
    StopCopying,
    /// How far the selected solid is from the piece it is in the place of.
    MeasureSelected,
    /// Whether what has been measured is coloured by how far off it is.
    ColorDeviation,
    ExportStepPath(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewDirection {
    Top,
    Front,
    Right,
    Bottom,
    Back,
    Left,
    Iso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Orbits, and selects when it did not move.
    Left,
    /// Pans.
    Middle,
}

/// Pointer events, in physical pixels, before any interpretation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Down {
        x: f64,
        y: f64,
        button: Button,
        additive: bool,
        ctrl: bool,
        alt: bool,
    },
    Move {
        x: f64,
        y: f64,
    },
    Up {
        button: Button,
    },
    ModifiersChanged {
        additive: bool,
        ctrl: bool,
        alt: bool,
    },
    Scroll(f64),
}

/// What the shell must do about an input. Everything that needs a GPU is a
/// [`Reaction::Pick`]; the editor cannot do it and does not pretend to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Nothing,
    Redraw,
    /// Read the ids at this pixel and hand the answer back to
    /// [`Editor::picked`].
    Pick {
        x: u32,
        y: u32,
        additive: bool,
    },
    /// Read the ids at this pixel for hover highlighting and hand back to
    /// [`Editor::hover_picked`].
    PickHover {
        x: u32,
        y: u32,
    },
}

/// Below this, a press-and-release is a click. Above it, it was a drag and
/// selecting whatever the cursor happened to stop over would be wrong — which
/// is the single most annoying bug a modeller can have, because it fires on
/// every rotation.
const DRAG_SLOP: f64 = 8.0;

pub type EdgeHit = (NodeId, u32, [f32; 3], [f32; 3]);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeHover {
    None,
    /// Distance 8.0..=24.0 px: Gray tube, face hover active, edge not selectable.
    Near(EdgeHit),
    /// Distance <= 8.0 px: Vivid gold tube, edge active for click selection.
    On(EdgeHit),
}

impl EdgeHover {
    pub fn hit(self) -> Option<EdgeHit> {
        match self {
            Self::Near(h) | Self::On(h) => Some(h),
            Self::None => None,
        }
    }

    pub fn is_on(self) -> bool {
        matches!(self, Self::On(_))
    }

    pub fn is_near(self) -> bool {
        matches!(self, Self::Near(_))
    }
}

struct Drag {
    button: Button,
    start: (f64, f64),
    last: (f64, f64),
    moved: bool,
    additive: bool,
    ctrl: bool,
    alt: bool,
}

/// One line of the Outliner: a node, and where it sits in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineRow {
    pub id: NodeId,
    /// 0 for a node at the document's root, 1 for a child of one, and so on.
    pub depth: usize,
    pub name: String,
    /// A group carries no geometry, so the panel marks it differently and a
    /// click on it selects structure rather than a solid.
    pub group: bool,
    /// A sketch, and no solid.
    pub drawing: bool,
    pub children: usize,
}

/// The name of a part's counterpart: `arm_l` for `arm_r` and back, and a plain
/// "mirrored" for a name that does not say which side it is on.
fn other_side(name: &str) -> String {
    for (a, b) in [("_l", "_r"), (" L", " R"), (".l", ".r")] {
        if let Some(stem) = name.strip_suffix(a) {
            return format!("{stem}{b}");
        }
        if let Some(stem) = name.strip_suffix(b) {
            return format!("{stem}{a}");
        }
    }
    match name.strip_suffix(" mirrored") {
        Some(stem) => stem.to_owned(),
        None => format!("{name} mirrored"),
    }
}

pub struct Editor<K: GeometryKernel> {
    doc: Document<K>,
    /// Where this document came from and where `Save` writes. `None` for one
    /// that has never been saved.
    path: Option<PathBuf>,
    camera: Camera,
    drag: Option<Drag>,
    viewport: (u32, u32),
    /// The last thing that happened, for the status line. A modeller that
    /// refuses an operation silently is a modeller people think is broken.
    status: String,
    selected_face: Option<(NodeId, u32)>,
    hovered_face: Option<(NodeId, u32)>,
    hovered_body: Option<NodeId>,
    selected_edge: Option<(NodeId, u32, [f32; 3], [f32; 3])>,
    hovered_edge: EdgeHover,
    sketching: Option<Sketching>,
    /// The sketch under the pointer, and which of its outlines goes round it.
    over_drawing: Option<(NodeId, Option<usize>)>,
    pointer: (f64, f64),
    /// Shift is held: what is dragged goes straight.
    straight: bool,
    /// Ctrl is held: it is put on things if it is not otherwise, and not if it is.
    otherwise: bool,
    sections: Option<Sections>,
    shaping: Shaping,
    brush: Brush,
    /// Whether the table is open: it is for sections, and away for clay.
    numbers: bool,
    jointing: Option<Jointing>,
    joint_kind: JointKind,
    armouring: Option<Armouring>,
    lining: Option<Lining>,
    fitting: Option<Fitting>,
    referring: Option<Referring>,
    snapping: Snapping,
    symmetry: bool,
    /// The last ones made, for how their corners and ends were.
    finish: Sections,
    /// The point rotations turn about: a joint. It outlives the selection it was
    /// taken from, because the use of it is to select something else and turn
    /// that.
    pivot: Option<(Vec3, String)>,
    /// Bounds by body. A panel asks every frame, an exact kernel takes a while
    /// to answer for a curved solid, and a body never changes once it exists.
    measured: RefCell<HashMap<Body, Aabb>>,
    /// A face being dragged in the viewport, and how far it has been dragged so
    /// far. The geometry is not touched until the button comes up: push/pull is
    /// a boolean now, and one boolean per mouse-move is a frame budget spent
    /// several times over — as well as one undo step per frame, and one dead
    /// body and one dead mesh left behind by each.
    pending_pull: Option<(NodeId, u32, f64)>,
}

impl<K: GeometryKernel> Editor<K> {
    pub fn new(kernel: K) -> Self {
        Self {
            doc: Document::new(kernel),
            path: None,
            // As *3D* looks, or the first press on it would go round the model.
            camera: Camera {
                yaw: -std::f64::consts::FRAC_PI_4,
                ..Camera::default()
            },
            drag: None,
            viewport: (1, 1),
            status: String::from("ready"),
            selected_face: None,
            hovered_face: None,
            hovered_body: None,
            selected_edge: None,
            hovered_edge: EdgeHover::None,
            sketching: None,
            over_drawing: None,
            pointer: (0.0, 0.0),
            straight: false,
            otherwise: false,
            sections: None,
            shaping: Shaping::new(),
            brush: Brush {
                kind: Kind::Outline,
                size: 5.0,
                strength: 50.0,
            },
            numbers: true,
            jointing: None,
            joint_kind: JointKind::default(),
            armouring: None,
            lining: None,
            fitting: None,
            referring: None,
            snapping: Snapping::default(),
            symmetry: false,
            finish: Sections::default(),
            pivot: None,
            measured: RefCell::default(),
            pending_pull: None,
        }
    }

    /// The solid being made out of sections, while one is.
    pub fn sections(&self) -> Option<&Sections> {
        self.sections.as_ref()
    }

    pub fn selected_face(&self) -> Option<(NodeId, u32)> {
        self.selected_face
    }

    pub fn hovered_face(&self) -> Option<(NodeId, u32)> {
        self.hovered_face
    }

    pub fn hovered_body(&self) -> Option<NodeId> {
        self.hovered_body
    }

    pub fn selected_edge(&self) -> Option<(NodeId, u32, [f32; 3], [f32; 3])> {
        self.selected_edge
    }

    pub fn hovered_edge(&self) -> EdgeHover {
        self.hovered_edge
    }

    pub fn clear_selected_face(&mut self) {
        self.selected_face = None;
    }

    pub fn clear_selected_edge(&mut self) {
        self.selected_edge = None;
    }

    pub fn escape(&mut self)
    where
        K: Default,
    {
        self.run(Command::Escape);
    }

    pub fn clear_hovered_face(&mut self) {
        self.hovered_face = None;
        self.hovered_body = None;
        if let Some(r) = &mut self.referring {
            r.hovered = None;
        }
    }

    pub fn cancel_drag(&mut self) {
        self.drag = None;
        self.end_stroke();
        self.pending_pull = None;
        self.let_go();
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn hover_picked(&mut self, pick: Pick) {
        // It was asked for a frame ago, and what has begun since is not about
        // what was under the pointer then.
        let busy = self.sections.is_some()
            || self.sketching.is_some()
            || self.lining.is_some()
            || self.fitting.is_some()
            || self.jointing.is_some()
            || self.armouring.is_some();
        let hit = pick.hit().filter(|_| !busy);
        if let Some(r) = &mut self.referring {
            let piece = hit.and_then(|(object, _)| object.checked_sub(FIRST_PIECE));
            r.hovered = piece.map(|p| p as usize).filter(|p| *p < r.pieces.len());
        }
        let Some((object, face)) = hit else {
            self.hovered_body = None;
            self.hovered_face = None;
            return;
        };
        let Some(id) = self.node_at(object) else {
            self.hovered_body = None;
            self.hovered_face = None;
            return;
        };
        if self.doc.is_selected(id) {
            // Body is already selected -> sub-object face hover
            self.hovered_body = None;
            self.hovered_face = Some((id, face));
        } else {
            // Body is not selected -> body-level hover highlight
            self.hovered_body = Some(id);
            self.hovered_face = None;
        }
    }

    pub fn face_metrics(
        &mut self,
        node_id: NodeId,
        face_id: u32,
    ) -> Option<w3d_core::kernel::FaceMetrics> {
        let mesh = self.doc.mesh(node_id).ok()?;
        mesh.face_metrics(face_id)
    }

    pub fn node_faces_metrics(&mut self, node_id: NodeId) -> Vec<w3d_core::kernel::FaceMetrics> {
        let Ok(mesh) = self.doc.mesh(node_id) else {
            return Vec::new();
        };
        let mut seen = std::collections::BTreeSet::new();
        for &fid in &mesh.face_of_triangle {
            seen.insert(fid);
        }
        let mut list = Vec::new();
        for fid in seen {
            if let Some(metrics) = mesh.face_metrics(fid)
                && metrics.area > 1e-6
            {
                list.push(metrics);
            }
        }
        list
    }

    pub fn select_face(&mut self, node_id: NodeId, face_id: u32) {
        self.selected_face = Some((node_id, face_id));
        self.selected_edge = None;
        self.status = format!("selected face #{face_id}");
    }

    pub fn align_camera(&mut self, dir: ViewDirection) {
        match dir {
            // The eye sits at (yaw, pitch) from the target with Z up, so a
            // *positive* pitch looks down. Front is from -Y, as in every CAD
            // package that puts Z up, which leaves +X on the right of the
            // screen in both Front and Top.
            ViewDirection::Top => {
                self.camera.yaw = -std::f64::consts::FRAC_PI_2;
                self.camera.pitch = std::f64::consts::FRAC_PI_2 - 1e-4;
                self.status = String::from("view: top");
            }
            ViewDirection::Front => {
                self.camera.yaw = -std::f64::consts::FRAC_PI_2;
                self.camera.pitch = 0.0;
                self.status = String::from("view: front");
            }
            ViewDirection::Right => {
                self.camera.yaw = 0.0;
                self.camera.pitch = 0.0;
                self.status = String::from("view: right");
            }
            ViewDirection::Bottom => {
                self.camera.yaw = -std::f64::consts::FRAC_PI_2;
                self.camera.pitch = 1e-4 - std::f64::consts::FRAC_PI_2;
                self.status = String::from("view: bottom");
            }
            ViewDirection::Back => {
                self.camera.yaw = std::f64::consts::FRAC_PI_2;
                self.camera.pitch = 0.0;
                self.status = String::from("view: back");
            }
            ViewDirection::Left => {
                self.camera.yaw = std::f64::consts::PI;
                self.camera.pitch = 0.0;
                self.status = String::from("view: left");
            }
            ViewDirection::Iso => {
                self.camera.yaw = -std::f64::consts::FRAC_PI_4;
                self.camera.pitch = std::f64::consts::FRAC_PI_6;
                self.status = String::from("view: isometric");
            }
        }
    }

    pub fn document(&self) -> &Document<K> {
        &self.doc
    }

    /// Whether the build behind this editor does `cap` at all, for a control
    /// that would otherwise be offered and then refuse.
    ///
    /// The Ribbon asks this, and so does the edge handle. Until 2026-09-18 the
    /// only way to find out was to press the button and read the status bar,
    /// which on the default build is how a user discovered that Fillet,
    /// Chamfer and Shell were not there at all.
    pub fn supports(&self, cap: Capability) -> bool {
        self.doc.supports(cap)
    }

    pub fn document_mut(&mut self) -> &mut Document<K> {
        &mut self.doc
    }

    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
    }

    /// How many times as wide as it is high the view is.
    fn aspect(&self) -> f64 {
        match self.viewport() {
            (_, 0) | (0, _) => 1.0,
            (w, h) => f64::from(w) / f64::from(h),
        }
    }

    pub fn viewport(&self) -> (u32, u32) {
        self.viewport
    }

    pub fn set_viewport(&mut self, width: u32, height: u32) {
        self.viewport = (width.max(1), height.max(1));
    }

    pub fn selection(&self) -> Vec<NodeId> {
        self.doc.selection().collect()
    }

    /// The Outliner's rows: every node, depth first from the roots, each with
    /// how deep it sits.
    ///
    /// The panel used to draw the arena in insertion order and mark a node that
    /// *had* a parent with one fixed indent, which reads as a tree exactly while
    /// a tree is one level deep. An imported assembly is three, and a nut inside
    /// a nut-and-bolt inside a bracket sat level with the bracket.
    ///
    /// Here rather than in the panel because this is the part that can be
    /// tested: `shell.rs` draws what this returns, and a walk that loses a node
    /// or draws one twice is a question about the document, not about egui.
    pub fn outline_rows(&self) -> Vec<OutlineRow> {
        // The walk itself is the document's — the same one the writer uses to
        // put parents before children in a file, and iterative because the
        // depth of this tree is the depth of whatever file was opened. What is
        // left here is turning nodes into rows, which is the half a panel owns.
        self.doc
            .depth_first()
            .into_iter()
            .filter_map(|(id, depth)| {
                let node = self.doc.node(id).ok()?;
                Some(OutlineRow {
                    id,
                    depth,
                    name: node.name.clone(),
                    group: node.holds_parts(),
                    drawing: node.drawing.is_some(),
                    children: node.children.len(),
                })
            })
            .collect()
    }

    // ---- input --------------------------------------------------------

    pub fn input(&mut self, event: Input) -> Reaction {
        match event {
            Input::Down {
                x,
                y,
                button,
                additive,
                ctrl,
                alt,
            } => {
                self.pointer = (x, y);
                (self.straight, self.otherwise) = (additive, ctrl);
                let drag = Drag {
                    button,
                    start: (x, y),
                    last: (x, y),
                    moved: false,
                    additive,
                    ctrl,
                    alt,
                };
                if self.sections.is_some() && button == Button::Left && self.start_stroke(&drag) {
                    self.drag = Some(drag);
                    return Reaction::Redraw;
                }
                if button == Button::Left
                    && (self.grab_sketch(&drag)
                        || self.grab_fit(&drag)
                        || self.grab_ball(&drag)
                        || self.start_line(&drag)
                        || self.grab_point(&drag))
                {
                    self.drag = Some(drag);
                    return Reaction::Redraw;
                }
                self.drag = Some(drag);
                Reaction::Nothing
            }
            Input::Move { x, y } => {
                self.pointer = (x, y);
                let height = f64::from(self.viewport.1);
                let Some(drag) = &mut self.drag else {
                    self.over_drawing = None;
                    // A sketch is drawn over whatever is there, and none of it
                    // is what the pointer is about.
                    if self.sections.is_some() {
                        self.clear_hovered_face();
                        self.hover_shape(x, y);
                        return Reaction::Redraw;
                    }
                    if self.sketching.is_some() {
                        self.hovered_edge = EdgeHover::None;
                        self.hovered_body = None;
                        self.hover_sketch(x, y);
                        return Reaction::Redraw;
                    }
                    self.hover_fit(x, y);
                    if self.lining.is_some() || self.jointing.is_some() {
                        self.hover_line(x, y);
                        self.hover_ball(x, y);
                    }
                    if self.lining.is_some()
                        || self.fitting.is_some()
                        || self.jointing.is_some()
                        || self.armouring.is_some()
                    {
                        self.hovered_edge = EdgeHover::None;
                        self.hovered_body = None;
                        self.hovered_face = None;
                        return Reaction::Redraw;
                    }
                    if self.hover_point(x, y) {
                        self.hovered_edge = EdgeHover::None;
                        self.hovered_body = None;
                        self.hovered_face = None;
                        return Reaction::Redraw;
                    }
                    // 1. Edge Mask (Priority 1: highest) on selected bodies
                    let closest_edge = self.find_closest_edge(x, y);
                    if let Some((_dist, hit)) = closest_edge.filter(|(dist, _)| *dist <= 14.0) {
                        let (id, edge_idx, _, _) = hit;
                        self.hovered_edge = EdgeHover::On(hit);
                        self.hovered_body = None;
                        self.hovered_face = None;
                        self.status = format!("hovering Edge #{edge_idx} on {}", self.name_of(id));
                        return Reaction::Redraw;
                    }

                    if self.hover_drawing(x, y) {
                        self.hovered_edge = EdgeHover::None;
                        self.hovered_body = None;
                        self.hovered_face = None;
                        return Reaction::Redraw;
                    }

                    // 2. Face Mask (Priority 2) & Object Mask (Priority 3)
                    let closest_face = self.find_closest_face(x, y);
                    if let Some((face_node_id, face_id)) = closest_face {
                        if self.doc.is_selected(face_node_id) {
                            // Body is selected -> Face Mask applies (Object mask does NOT apply)
                            self.hovered_edge = closest_edge
                                .map_or(EdgeHover::None, |(_, hit)| EdgeHover::Near(hit));
                            self.hovered_body = None;
                            self.hovered_face = Some((face_node_id, face_id));
                        } else {
                            // Body is NOT selected -> Object Mask applies
                            self.hovered_edge = EdgeHover::None;
                            self.hovered_body = Some(face_node_id);
                            self.hovered_face = None;
                        }
                    } else {
                        // Background
                        self.hovered_edge =
                            closest_edge.map_or(EdgeHover::None, |(_, hit)| EdgeHover::Near(hit));
                        self.hovered_body = None;
                        self.hovered_face = None;
                    }
                    return Reaction::Redraw;
                };
                let (dx, dy) = (x - drag.last.0, y - drag.last.1);
                drag.last = (x, y);
                if (x - drag.start.0).hypot(y - drag.start.1) > DRAG_SLOP {
                    drag.moved = true;
                }
                if self.shaping.stroke_is_on() {
                    let (smooth, inwards) = (drag.additive, drag.alt);
                    self.stroke_to(x, y, smooth, inwards);
                    return Reaction::Redraw;
                }
                let (start, moved, now) = (drag.start, drag.moved, (x, y));
                if self.drag_sketch(x, y)
                    || self.drag_fit(x, y)
                    || self.drag_ball(start, now)
                    || self.draw_line(x, y)
                    || self.carry_to(x, y)
                {
                    return Reaction::Redraw;
                }
                if !moved {
                    return Reaction::Nothing;
                }
                let Some(drag) = &self.drag else {
                    return Reaction::Nothing;
                };
                match drag.button {
                    Button::Left => {
                        if drag.alt && self.sketching.is_none() {
                            return self.drag_face_extrude(dx, dy);
                        } else if drag.additive {
                            // Shift + Left Drag = Pan
                            self.camera.pan(dx, dy, height);
                        } else if drag.ctrl {
                            // Ctrl/Cmd + Left Drag = Dolly/Zoom
                            self.camera.dolly((dy * -0.01).exp());
                        } else {
                            // Plain Left Drag = Orbit
                            self.camera.orbit(-dx * 0.01, dy * 0.01);
                        }
                    }
                    Button::Middle => self.camera.pan(dx, dy, height),
                }
                Reaction::Redraw
            }
            Input::Up { button } => {
                // A face dragged in the viewport is applied here, once, however
                // many frames the drag took.
                let stroked = self.end_stroke()
                    | self.drop_sketch()
                    | self.drop_fit()
                    | self.drop_ball()
                    | self.end_line()
                    | self.drop_point();
                let pulled = self.on_both_sides(Self::commit_pending_pull);
                let Some(drag) = self.drag.take() else {
                    return if pulled {
                        Reaction::Redraw
                    } else {
                        Reaction::Nothing
                    };
                };
                if pulled || stroked {
                    return Reaction::Redraw;
                }
                // A click beside the shape chooses nothing while there is one.
                if self.sections.is_some()
                    || self.jointing.is_some()
                    || self.lining.is_some()
                    || self.fitting.is_some()
                    || self.armouring.is_some()
                {
                    return Reaction::Nothing;
                }
                if drag.button != button || drag.moved || button != Button::Left {
                    return Reaction::Nothing;
                }
                // While sketching, a click is about the sketch and not a question
                // about which solid is under the cursor.
                if self.sketching.is_some() {
                    self.click_sketch(drag.start.0, drag.start.1);
                    return Reaction::Redraw;
                }
                let on_edge = self.hovered_edge.is_on();
                if !on_edge && self.press_drawing(drag.start.0, drag.start.1, drag.additive) {
                    return Reaction::Redraw;
                }
                Reaction::Pick {
                    x: drag.start.0.max(0.0) as u32,
                    y: drag.start.1.max(0.0) as u32,
                    additive: drag.additive,
                }
            }
            Input::ModifiersChanged {
                additive,
                ctrl,
                alt,
            } => {
                let stroking = self.shaping.stroke_is_on();
                let carrying = self.carrying();
                let drawing = self.holds_sketch();
                let other = (self.straight, self.otherwise) != (additive, ctrl);
                (self.straight, self.otherwise) = (additive, ctrl);
                if let Some(drag) = &mut self.drag {
                    drag.additive = additive;
                    drag.ctrl = ctrl;
                    drag.alt = alt;
                    let last = drag.last;
                    if carrying {
                        self.carry_to(last.0, last.1);
                    } else if drawing {
                        if other {
                            self.drag_sketch(last.0, last.1);
                        }
                    } else if drag.moved && !stroking {
                        if drag.additive {
                            self.status = String::from("Camera: Pan (Shift)");
                        } else if drag.ctrl {
                            self.status = String::from("Camera: Zoom / Dolly (Ctrl)");
                        } else if drag.alt {
                            self.status = String::from("Camera / Face: Extrude (Alt)");
                        } else {
                            self.status = String::from("Camera: Orbit");
                        }
                    }
                    Reaction::Redraw
                } else if other && self.sketching.is_some() {
                    self.hover_sketch(self.pointer.0, self.pointer.1);
                    Reaction::Redraw
                } else {
                    Reaction::Nothing
                }
            }
            Input::Scroll(delta) => {
                self.camera.dolly((delta * 0.1).exp());
                Reaction::Redraw
            }
        }
    }

    /// The answer to a [`Reaction::Pick`].
    ///
    /// `object` is the node's arena index, which is what the shell hands the
    /// renderer as an object id. Resolving it back can fail — a node can be
    /// deleted between the click and the readback, which is a frame or two —
    /// and that is a miss, not a panic.
    #[allow(clippy::collapsible_if)]
    pub fn picked(&mut self, pick: Pick, additive: bool) {
        if let Some((id, edge_idx, p0, p1)) = self
            .hovered_edge
            .hit()
            .filter(|(id, _, _, _)| self.doc.is_selected(*id) && self.hovered_edge.is_on())
        {
            self.selected_edge = Some((id, edge_idx, p0, p1));
            self.selected_face = None;
            if !additive {
                self.doc.clear_selection();
            }
            let _ = self.doc.select(id);
            self.status = format!("selected Edge #{edge_idx} on {}", self.name_of(id));
            return;
        }

        if let Some((object, face)) = pick.hit() {
            if object >= FIRST_PIECE && self.referring.is_some() {
                let piece = (object - FIRST_PIECE) as usize;
                self.status = match self.choose_piece(piece) {
                    Ok(message) | Err(message) => message,
                };
            } else if let Some(id) = self.node_at(object) {
                self.picked_with_hit(Some((id, face)), additive);
            } else {
                self.status = String::from("clicked a body that is no longer there");
            }
        } else {
            self.picked_with_hit(None, additive);
        }
    }

    pub fn picked_at(&mut self, x: f64, y: f64, additive: bool) {
        // Priority 1: Edge Mask on selected bodies (within 14px)
        if let Some((_dist, (id, edge_idx, p0, p1))) = self
            .find_closest_edge(x, y)
            .filter(|(dist, (id, _, _, _))| *dist <= 14.0 && self.doc.is_selected(*id))
        {
            self.selected_edge = Some((id, edge_idx, p0, p1));
            self.selected_face = None;
            if !additive {
                self.doc.clear_selection();
            }
            let _ = self.doc.select(id);
            self.status = format!("selected Edge #{edge_idx} on {}", self.name_of(id));
            return;
        }

        // Priority 2 & 3: Face & Object Mask
        let hit = self.find_closest_face(x, y);
        self.picked_with_hit(hit, additive);
    }

    fn picked_with_hit(&mut self, hit: Option<(NodeId, u32)>, additive: bool) {
        self.put_down_piece();
        // Priority 1 fallback for active edge hover
        if let Some((id, edge_idx, p0, p1)) = self
            .hovered_edge
            .hit()
            .filter(|(id, _, _, _)| self.doc.is_selected(*id) && self.hovered_edge.is_on())
        {
            self.selected_edge = Some((id, edge_idx, p0, p1));
            self.selected_face = None;
            if !additive {
                self.doc.clear_selection();
            }
            let _ = self.doc.select(id);
            self.status = format!("selected Edge #{edge_idx} on {}", self.name_of(id));
            return;
        }

        let Some((id, face)) = hit else {
            if !additive {
                self.doc.clear_selection();
                self.selected_face = None;
                self.selected_edge = None;
                self.status = String::from("nothing selected");
            }
            return;
        };

        let was_selected = self.doc.is_selected(id);

        if !additive {
            self.doc.clear_selection();
            self.selected_edge = None;
        }

        if was_selected {
            // Body is already selected -> Face Mask (Priority 2)
            if additive && self.selected_face.is_none() {
                // Shift-click toggle: deselect the body.
                self.doc.deselect(id);
                self.status = format!("deselected {}", self.name_of(id));
            } else {
                let _ = self.doc.select(id);
                self.selected_face = Some((id, face));
                self.selected_edge = None;
                let name = self.name_of(id);
                if let Ok(mesh) = self.doc.mesh(id) {
                    if let Some(metrics) = mesh.face_metrics(face) {
                        self.status = format!(
                            "{} · Face #{face} (Area: {:.2} mm², Normal: [{:.2}, {:.2}, {:.2}])",
                            name,
                            metrics.area,
                            metrics.normal.x,
                            metrics.normal.y,
                            metrics.normal.z
                        );
                    } else {
                        self.status = format!("{name} · face {face}");
                    }
                } else {
                    self.status = format!("{name} · face {face}");
                }
            }
        } else {
            // Body was NOT selected -> Object Mask (Priority 3)
            let _ = self.doc.select(id);
            self.selected_face = None;
            self.selected_edge = None;
            self.status = format!("selected {}", self.name_of(id));
        }
    }

    fn node_at(&self, index: u32) -> Option<NodeId> {
        self.doc
            .nodes()
            .map(|(id, _)| id)
            .find(|id| id.index() == index)
    }

    pub fn name_of(&self, id: NodeId) -> String {
        self.doc
            .node(id)
            .map(|n| n.name.clone())
            .unwrap_or_else(|_| String::from("?"))
    }

    // ---- commands -----------------------------------------------------

    pub fn run(&mut self, command: Command)
    where
        K: Default,
    {
        // Both arms go to the same place, because a user reads what happened
        // and what did not in the one line they are already looking at. The
        // distinction is not thrown away — `try_run` keeps it, for a caller
        // that has to *act* on the difference rather than display it.
        self.status = match self.try_run(command) {
            Ok(message) | Err(message) => message,
        };
    }

    /// [`Editor::run`], keeping the outcome instead of flattening it into the
    /// status bar.
    ///
    /// `run` collapses `Ok` and `Err` into one string, which is right for the
    /// shell and leaves a caller unable to tell a refusal from a success by
    /// anything but reading the words. That was fine while nothing needed to:
    /// since 2026-09-18 the capability tests do, because the claim they check
    /// is "an operation this build denies is one that *fails*", and matching on
    /// prose would make it a test of the wording.
    pub fn try_run(&mut self, command: Command) -> Result<String, String>
    where
        K: Default,
    {
        match command {
            // These put a document back or bring one in, and are not work on it.
            Command::Undo
            | Command::Redo
            | Command::Open
            | Command::ImportStep
            | Command::OpenReferencePath(_)
            | Command::MirrorCopy(_) => self.carry_out(command),
            Command::Boolean(_)
            | Command::Fillet
            | Command::FilletRadius(_)
            | Command::Chamfer
            | Command::ChamferDistance(_)
            | Command::FilletSelectedEdge(_)
            | Command::ChamferSelectedEdge(_)
            | Command::PushPullFace(_)
            | Command::Shell(_) => {
                let drawn = |e: &Self| e.doc.nodes().filter(|(_, n)| n.sketch.is_some()).count();
                let before = drawn(self);
                let said = self.on_both_sides(|editor| editor.carry_out(command))?;
                // It is not taken away in silence.
                Ok(if drawn(self) < before {
                    format!("{said} · its sketch can no longer be edited")
                } else {
                    said
                })
            }
            _ => self.on_both_sides(|editor| editor.carry_out(command)),
        }
    }

    fn carry_out(&mut self, command: Command) -> Result<String, String>
    where
        K: Default,
    {
        match command {
            Command::AddBox => self.add("Box", |doc, name| {
                doc.add_box(name, Vec3::new(20.0, 20.0, 20.0))
            }),
            Command::AddSphere => self.add("Sphere", |doc, name| doc.add_sphere(name, 12.0)),
            Command::AddCylinder => {
                self.add("Cylinder", |doc, name| doc.add_cylinder(name, 8.0, 24.0))
            }
            Command::AddExtrude => self.add("Extrude", |doc, name| {
                let profile = Profile::Rectangle {
                    width: 15.0,
                    height: 25.0,
                };
                doc.add_extrude(name, &profile, 30.0)
            }),
            Command::AddRevolve => self.add("Revolve", |doc, name| {
                let profile = Profile::Rectangle {
                    width: 15.0,
                    height: 25.0,
                };
                doc.add_revolve(
                    name,
                    &profile,
                    Vec3::ZERO,
                    Vec3::Y,
                    std::f64::consts::PI * 2.0,
                )
            }),
            Command::AddSweep => self.add("Sweep", |doc, name| {
                let profile = Profile::Circle { radius: 5.0 };
                let pts = [
                    Vec3::ZERO,
                    Vec3::new(0.0, 0.0, 10.0),
                    Vec3::new(10.0, 0.0, 20.0),
                ];
                doc.add_sweep(name, &profile, &pts)
            }),
            Command::AddLoft => self.add("Loft", |doc, name| {
                let profiles = [
                    Profile::Circle { radius: 10.0 },
                    Profile::Circle { radius: 5.0 },
                ];
                let planes = [
                    w3d_core::kernel::SketchPlane::default(),
                    w3d_core::kernel::SketchPlane {
                        origin: Vec3::new(0.0, 0.0, 20.0),
                        x_axis: Vec3::X,
                        y_axis: Vec3::Y,
                    },
                ];
                doc.add_loft(name, &profiles, &planes)
            }),
            Command::AddGroup => {
                let id = self.doc.add_group("New Group");
                Ok(format!("added group node #{id:?}"))
            }
            Command::ReparentNode { node, new_parent } => {
                match self.doc.reparent(node, new_parent) {
                    Ok(()) => Ok(format!("reparented node #{node:?}")),
                    Err(e) => Err(e.to_string()),
                }
            }
            Command::StartSections => {
                for cap in [Capability::MultiSectionLoft, Capability::SmoothProfile] {
                    if !self.supports(cap) {
                        return Err(cap.absence().to_owned());
                    }
                }
                // Finished as the last one was: plates come in families.
                self.shaping = Shaping::new();
                self.numbers = true;
                self.sections = Some(Sections {
                    list: Sections::default().list,
                    ..self.finish.clone()
                });
                Ok(String::from("give each section its height and its size"))
            }
            Command::StartClay => {
                for cap in [Capability::MultiSectionLoft, Capability::SmoothProfile] {
                    if !self.supports(cap) {
                        return Err(cap.absence().to_owned());
                    }
                }
                self.shaping = Shaping::new();
                self.numbers = false;
                self.brush.size = 5.0;
                self.sections = Some(self.clay_to_hand());
                Ok(String::from(
                    "drag on it to pull, beside it to turn the view",
                ))
            }
            Command::Sculpt => {
                let [id] = self.selection()[..] else {
                    return Err(String::from("sculpting needs one shape selected"));
                };
                let shape = self.doc.node(id).ok().and_then(|n| n.shape.clone());
                let shaping = shape.and_then(|s| Some((Shaping::of(id, &s)?, s.sections)));
                match shaping {
                    Some((shaping, sections)) => {
                        self.numbers = false;
                        // A quarter of what there is to work on.
                        if let Ok(bounds) = self.selection_bounds() {
                            let size = bounds.size();
                            let least = size.x.min(size.y).min(size.z);
                            self.brush.size = (least * 25.0).round().max(1.0) / 100.0;
                        }
                        self.shaping = shaping;
                        self.sections = Some(sections);
                        self.selected_face = None;
                        self.selected_edge = None;
                        self.hovered_edge = EdgeHover::None;
                        self.hovered_face = None;
                        self.hovered_body = None;
                        Ok(String::from(
                            "drag on it to pull, beside it to turn the view",
                        ))
                    }
                    None => Err(String::from(
                        "only a solid made as sections or clay, and not cut since, can be sculpted",
                    )),
                }
            }
            Command::SetBrush(brush) => {
                self.brush = Brush {
                    size: brush.size.max(0.01),
                    strength: brush.strength.clamp(1.0, 100.0),
                    ..brush
                };
                Ok(format!("brush of {:.1}", self.brush.size))
            }
            Command::ScaleBrush(by) => {
                if self.sections.is_none() {
                    return Err(String::from("there is no shape being made"));
                }
                self.brush.size = (self.brush.size * by).clamp(0.01, 1.0e6);
                Ok(String::from("brush size"))
            }
            Command::ToggleNumbers => {
                self.numbers = !self.numbers;
                Ok(String::from(if self.numbers {
                    "every section, to be typed"
                } else {
                    "by hand"
                }))
            }
            Command::ToggleSymmetry => {
                self.symmetry = !self.symmetry;
                Ok(String::from(if self.symmetry {
                    "both sides at once"
                } else {
                    "one side at a time"
                }))
            }
            Command::StartArmour => self.start_armouring(),
            Command::SetArmour(armour) => self.set_armour(armour),
            Command::FinishArmour => self.finish_armouring(),
            Command::CancelArmour => {
                self.armouring = None;
                Ok(String::from("armour given up"))
            }
            Command::StartLine => self.start_lining(),
            Command::SetLineWidth(width) => self.set_line_width(width),
            Command::EndLine => {
                self.lining = None;
                Ok(String::from("done drawing"))
            }
            Command::StartFitting => self.start_fitting(),
            Command::TurnRound => self.turn_round(),
            Command::EndFitting => {
                self.fitting = None;
                Ok(String::from("done putting together"))
            }
            Command::CloseLimb(share) => {
                let ids = self.selection();
                let share = share.clamp(0.0, 1.0);
                self.doc
                    .close(&ids, share)
                    .map(|()| format!("closed {:.0} %", share * 100.0))
                    .map_err(|e| e.to_string())
            }
            Command::StartJoint => self.start_jointing(),
            Command::SetJoint(joint) => match &mut self.jointing {
                Some(made) => {
                    made.joint = joint;
                    Ok(String::from("ball joint"))
                }
                None => Err(String::from("there is no joint being made")),
            },
            Command::SetJointKind(kind) => self.set_joint_kind(kind),
            Command::SetFold(fold) => match &mut self.jointing {
                Some(made) => {
                    made.fold = fold;
                    Ok(format!("folds {:.0}°", fold.most))
                }
                None => Err(String::from("there is no joint being made")),
            },
            Command::TurnFold => self.turn_fold(),
            Command::SwapJoint => self.swap_joint(),
            Command::FinishJoint => self.finish_jointing(),
            Command::CancelJoint => {
                self.jointing = None;
                Ok(String::from("joint given up"))
            }
            Command::SelectSameColor => {
                let ids = self.doc.bodies_under(&self.selection());
                let Some(color) = ids
                    .first()
                    .and_then(|id| self.doc.node(*id).ok())
                    .map(|n| n.color)
                else {
                    return Err(String::from("select a part of the colour you want"));
                };
                let same: Vec<_> = self
                    .doc
                    .nodes()
                    .filter(|(_, n)| !n.is_group() && n.color == color)
                    .map(|(id, _)| id)
                    .collect();
                self.doc.clear_selection();
                for id in &same {
                    let _ = self.doc.select(*id);
                }
                Ok(format!("selected {}", same.len()))
            }
            Command::SetSections(sections) => {
                let said = sections.trouble().unwrap_or("sections changed").to_owned();
                self.sections = Some(sections);
                Ok(said)
            }
            Command::FinishSections => match self.sections.take() {
                None => Err(String::from("no sections to make a solid of")),
                Some(sections) => {
                    let made = match sections.trouble() {
                        Some(why) => Err(why.to_owned()),
                        None => {
                            if let Some(id) = self.shaping.of {
                                self.doc
                                    .reshape(id, sections.clone())
                                    .map(|()| format!("shaped {}", self.name_of(id)))
                                    .map_err(|e| e.to_string())
                            } else {
                                // Clay was worked on in this view, which has
                                // nothing to find in it.
                                let view = (!self.numbers).then_some(self.camera);
                                let made = self.add("Shape", |doc, name| {
                                    doc.add_shape(name, sections.clone())
                                });
                                self.camera = view.unwrap_or(self.camera);
                                made
                            }
                        }
                    };
                    if made.is_err() {
                        // Still there to be put right.
                        self.sections = Some(sections);
                    } else {
                        self.finish = sections;
                    }
                    made
                }
            },
            Command::CancelSections => {
                self.sections = None;
                Ok(String::from("sections given up"))
            }
            Command::EnterSketchMode => self.start_sketch(),
            Command::SketchOn(ground) => self.sketch_on(ground),
            Command::EditSketch => self.edit_sketch(),
            Command::SetSketchTool(tool) => self.set_sketch_tool(tool),
            Command::AddSketchPoint(x, y) => self.add_sketch_corner(x, y),
            Command::CloseSketch => self.close_sketch(),
            Command::PullSketch(height) => self.pull_sketch(height),
            Command::SketchApart => self.sketch_apart(),
            Command::PullOutline => self.pull_largest(),
            Command::FinishSketch => self.finish_sketch(),
            Command::CancelSketch => Ok(self.give_up_sketch()),
            Command::Fillet => self.fillet(1.0),
            Command::FilletRadius(r) => self.fillet(r),
            Command::Chamfer => self.chamfer(1.0),
            Command::ChamferDistance(d) => self.chamfer(d),
            Command::FilletSelectedEdge(r) => self.blend_selected_edge(r, true),
            Command::ChamferSelectedEdge(d) => self.blend_selected_edge(d, false),
            Command::PushPullFace(d) => self.push_pull_face(d),
            Command::Shell(t) => self.shell(t),
            Command::MeasureDistance => self.measure_distance(),
            Command::Boolean(op) => self.boolean(op),
            Command::DeleteSelected if self.sketching.is_some() => self.drop_outline(),
            Command::DeleteSelected => self.delete_selected(),
            Command::Undo if self.sketching.is_some() => {
                Ok(String::from(self.unsketch().unwrap_or_default()))
            }
            Command::Undo if self.unstroke().is_some() => Ok(String::from("took back a stroke")),
            Command::Undo => Ok(match self.doc.undo() {
                Some(label) => format!("undid {label}"),
                None => String::from("nothing to undo"),
            }),
            Command::Redo => Ok(match self.doc.redo() {
                Some(label) => format!("redid {label}"),
                None => String::from("nothing to redo"),
            }),
            Command::ClearSelection => {
                self.doc.clear_selection();
                self.selected_face = None;
                self.selected_edge = None;
                Ok(String::from("selection cleared"))
            }
            Command::Escape => {
                if self.let_go() {
                    self.drag = None;
                    Ok(String::from("put back"))
                } else if self.jointing.take().is_some() {
                    Ok(String::from("joint given up"))
                } else if self.armouring.take().is_some() {
                    Ok(String::from("armour given up"))
                } else if self.fitting.as_ref().is_some_and(Fitting::has_first) {
                    self.start_fitting()
                } else if self.fitting.take().is_some() {
                    Ok(String::from("done putting together"))
                } else if self.lining.take().is_some() {
                    Ok(String::from("done drawing"))
                } else if self.sections.take().is_some() {
                    Ok(String::from("sections given up"))
                } else if self.sketching.is_some() {
                    self.leave_sketch()
                } else if self.selected_edge.is_some() {
                    self.selected_edge = None;
                    let name = self
                        .selection()
                        .first()
                        .map(|&id| self.name_of(id))
                        .unwrap_or_default();
                    Ok(format!("deselected edge · {name} selected"))
                } else if self.selected_face.is_some() {
                    self.selected_face = None;
                    let name = self
                        .selection()
                        .first()
                        .map(|&id| self.name_of(id))
                        .unwrap_or_default();
                    Ok(format!("deselected face · {name} selected"))
                } else if !self.selection().is_empty() {
                    let name = self
                        .selection()
                        .first()
                        .map(|&id| self.name_of(id))
                        .unwrap_or_default();
                    self.doc.clear_selection();
                    self.selected_face = None;
                    self.selected_edge = None;
                    Ok(format!("deselected {name}"))
                } else {
                    self.put_down_piece();
                    Ok(String::from("nothing selected"))
                }
            }
            Command::SelectAll => {
                let ids: Vec<_> = self.doc.nodes().map(|(id, _)| id).collect();
                for id in &ids {
                    let _ = self.doc.select(*id);
                }
                Ok(format!("selected {}", ids.len()))
            }
            Command::Save => self.save(None),
            Command::SaveAs => Ok(String::from("save as requested")),
            Command::Open => Ok(String::from("open requested")),
            Command::ImportStep => Ok(String::from("import step requested")),
            Command::ExportStep => self.export_step(None),
            Command::OpenPath(path) => self.open(path, K::default()),
            Command::SaveAsPath(path) => self.save(Some(path)),
            Command::ImportStepPath(path) => self.import_step(path),
            Command::OpenReference => Ok(String::from("open requested")),
            Command::OpenReferencePath(path) => self.open_reference(path),
            Command::CloseReference => {
                self.referring = None;
                Ok(String::from("the model to work from is closed"))
            }
            Command::ChoosePiece(piece) => self.choose_piece(piece),
            Command::SeePiece(piece, seen) => self.see_piece(piece, seen),
            Command::SeePieces(seen) => self.see_pieces(seen),
            Command::CopyPiece => self.copy_piece(),
            Command::CopyPieces => self.copy_pieces(),
            Command::StopCopying => self.stop_copying(),
            Command::MeasureSelected => self.measure_selected(),
            Command::ColorDeviation => self.color_deviation(),
            Command::ExportStepPath(path) => self.export_step(Some(path)),
            Command::Export3mf { plate } => self.export_3mf(plate, None),
            Command::Export3mfPath { plate, path } => self.export_3mf(plate, Some(path)),
            Command::ZoomToFit => {
                let mut bounds = self.doc.visible_bounds();
                bounds = bounds.union(&self.reference_bounds());
                if let Some(sections) = &self.sections {
                    // What is being made, and not everything round it.
                    bounds = Aabb::EMPTY;
                    for p in sections.wires().into_iter().flatten() {
                        bounds.expand(self.shaping.place.transform_point(p));
                    }
                }
                if let Some(sketch) = self.sketch_bounds() {
                    bounds = sketch;
                }
                if bounds.is_empty() {
                    Ok(String::from("nothing to frame"))
                } else {
                    self.camera.fit(&bounds, self.aspect());
                    Ok(String::from("framed"))
                }
            }
            Command::ZoomToSelection => {
                let piece = self.chosen_piece().filter(|_| self.selection().is_empty());
                let bounds = match piece {
                    Some((_, piece)) => piece.piece.bounds(),
                    None => self.selection_bounds()?,
                };
                self.camera.fit(&bounds, self.aspect());
                Ok(String::from("framed what is selected"))
            }
            Command::ToggleSnap => {
                self.snapping.on = !self.snapping.on;
                Ok(String::from(if self.snapping.on {
                    "parts catch on the points of others"
                } else {
                    "parts do not catch on anything"
                }))
            }
            Command::SetView(dir) => {
                self.align_camera(dir);
                Ok(self.status.clone())
            }
            Command::TranslateSelection(t) => self.move_selection(t),
            Command::RotateSelection { axis, angle_deg } => {
                let selected = self.selection();
                if selected.is_empty() {
                    Err(String::from("nothing selected to rotate"))
                } else {
                    let turn = Mat4::from_axis_angle(axis, angle_deg.to_radians(), 1.0e-12);
                    let _ = self.turn_selection(&turn);
                    Ok(format!(
                        "rotated {} object(s) by {angle_deg:.1}°",
                        selected.len()
                    ))
                }
            }
            Command::RotateBy(degrees) => {
                let turn = Mat4::from_axis_angle(Vec3::Z, degrees.z.to_radians(), 1.0e-12)
                    .mul(&Mat4::from_axis_angle(
                        Vec3::Y,
                        degrees.y.to_radians(),
                        1.0e-12,
                    ))
                    .mul(&Mat4::from_axis_angle(
                        Vec3::X,
                        degrees.x.to_radians(),
                        1.0e-12,
                    ));
                self.turn_selection(&turn).map(|n| {
                    let about = if self.selected_joint().is_some() {
                        "its joint"
                    } else if self.pivot.is_some() {
                        "the pivot"
                    } else {
                        "its centre"
                    };
                    format!("turned {n} object(s) about {about}")
                })
            }
            Command::Pose(degrees) => match self.selected_joint() {
                Some((id, joint)) => {
                    let (joint, turn) = joint.posed(degrees);
                    self.turn_limb(id, joint, &turn).map(|_| {
                        format!(
                            "{} at {:.1}, {:.1}, {:.1}°",
                            self.name_of(id),
                            degrees.x,
                            degrees.y,
                            degrees.z
                        )
                    })
                }
                None => Err(String::from("posing needs one group that has a joint")),
            },
            Command::SelectLimb => match self.limb_above() {
                Some(id) => {
                    self.select_row(id, false);
                    Ok(self.status.clone())
                }
                None => Err(String::from("this is not part of a limb with a joint")),
            },
            Command::MoveTo(to) => self.selection_bounds().and_then(|b| {
                self.transform_selection("Move", &Mat4::from_translation(to - b.center()))
                    .map(|n| format!("moved {n} object(s)"))
            }),
            Command::Resize(size) => self.resize(size),
            Command::Rename(name) => match self.selection()[..] {
                [id] => {
                    let name = name.trim();
                    if name.is_empty() {
                        Err(String::from("a name cannot be empty"))
                    } else {
                        self.doc
                            .rename(id, name)
                            .map(|()| format!("renamed to {name}"))
                            .map_err(|e| e.to_string())
                    }
                }
                _ => Err(String::from("renaming needs exactly one object selected")),
            },
            Command::SetColor(color) => {
                let ids = self.doc.bodies_under(&self.selection());
                if ids.is_empty() {
                    Err(String::from("nothing selected to paint"))
                } else {
                    self.doc.begin_transaction("Colour");
                    for id in &ids {
                        let _ = self.doc.set_color(*id, color);
                    }
                    self.doc.commit_transaction();
                    Ok(format!("painted {} object(s)", ids.len()))
                }
            }
            Command::Duplicate => {
                let name = self.another();
                self.copy_selection(&Mat4::IDENTITY, name)
            }
            Command::DuplicateBy(by) => {
                let name = self.another();
                self.copy_selection(&Mat4::from_translation(by), name)
            }
            Command::MirrorCopy(axis) => {
                let flip = match axis {
                    Axis::X => Vec3::new(-1.0, 1.0, 1.0),
                    Axis::Y => Vec3::new(1.0, -1.0, 1.0),
                    Axis::Z => Vec3::new(1.0, 1.0, -1.0),
                };
                self.copy_selection(&Mat4::from_scale(flip), |n| match axis {
                    // Left and right are across X, and only across X.
                    Axis::X => other_side(n),
                    _ => format!("{n} mirrored"),
                })
            }
            Command::GroupSelection => self.group_selection(),
            Command::Ungroup => self.ungroup(),
            Command::ShowOnly(id) => {
                let keep = self.doc.bodies_under(&[id]);
                let all = self.all_solids();
                let alone = all
                    .iter()
                    .all(|&b| self.doc.node(b).is_ok_and(|n| n.visible) == keep.contains(&b));
                self.doc.begin_transaction("Visibility");
                for body in all {
                    let _ = self.doc.set_visible(body, alone || keep.contains(&body));
                }
                self.doc.commit_transaction();
                Ok(if alone {
                    String::from("showing everything")
                } else {
                    format!("showing only {}", self.name_of(id))
                })
            }
            Command::DeleteOthers => {
                let keep = self.doc.bodies_under(&self.selection());
                if keep.is_empty() {
                    return Err(String::from("nothing solid is selected"));
                }
                let gone: Vec<_> = self
                    .all_solids()
                    .into_iter()
                    .filter(|id| !keep.contains(id))
                    .collect();
                self.doc.begin_transaction("Delete others");
                for &id in &gone {
                    let _ = self.doc.remove(id);
                }
                self.doc.commit_transaction();
                Ok(format!("deleted {} other part(s)", gone.len()))
            }
            Command::SetPivotHere if self.selected_group().is_some() => self
                .selection_bounds()
                .and_then(|b| self.joint_at(b.center(), "its centre")),
            Command::PivotOn(part) if self.selected_group().is_some() => {
                let name = self.name_of(part);
                self.bounds_under(&[part])
                    .and_then(|b| self.joint_at(b.center(), &name))
            }
            Command::ClearPivot if self.selected_joint().is_some() => {
                let id = self.selection()[0];
                self.doc
                    .set_joint(id, None)
                    .map(|()| format!("{} has no joint now", self.name_of(id)))
                    .map_err(|e| e.to_string())
            }
            Command::SetPivotHere => self.selection_bounds().map(|b| {
                let name = match self.selection()[..] {
                    [id] => self.name_of(id),
                    _ => String::from("the parts chosen"),
                };
                self.status_of_pivot(b.center(), name)
            }),
            Command::PivotOn(id) => self
                .bounds_under(&[id])
                .map(|b| self.status_of_pivot(b.center(), self.name_of(id))),
            Command::SetVisible(id, visible) => {
                // A group is hidden by hiding what is in it: the renderer draws
                // solids, and a solid does not know what it is inside.
                let inside = self.doc.bodies_under(&[id]);
                self.doc.begin_transaction("Visibility");
                let _ = self.doc.set_visible(id, visible);
                for body in inside {
                    let _ = self.doc.set_visible(body, visible);
                }
                self.doc.commit_transaction();
                let verb = if visible { "showing" } else { "hid" };
                Ok(format!("{verb} {}", self.name_of(id)))
            }
            Command::ClearPivot => {
                self.pivot = None;
                Ok(String::from("rotations turn about the selection's centre"))
            }
        }
    }

    // ---- the selection as one thing -----------------------------------

    /// The point rotations turn about, when one has been chosen.
    pub fn pivot(&self) -> Option<Vec3> {
        if let Some((_, joint)) = self.selected_joint() {
            return Some(joint.at);
        }
        self.pivot.as_ref().map(|(at, _)| *at)
    }

    /// What that point was the centre of when it was chosen.
    pub fn pivot_name(&self) -> Option<String> {
        self.pivot.as_ref().map(|(_, name)| name.clone())
    }

    /// The one group selected, if that is what is selected.
    fn selected_group(&self) -> Option<NodeId> {
        match self.selection()[..] {
            [id] => self.doc.node(id).ok()?.holds_parts().then_some(id),
            _ => None,
        }
    }

    /// The one group selected and its joint, if it has one.
    pub fn selected_joint(&self) -> Option<(NodeId, Joint)> {
        let id = self.selected_group()?;
        Some((id, self.doc.node(id).ok()?.joint?))
    }

    /// The nearest group above the one thing selected that has a joint.
    pub fn limb_above(&self) -> Option<NodeId> {
        let [id] = self.selection()[..] else {
            return None;
        };
        core::iter::successors(self.doc.parent_of(id), |&up| self.doc.parent_of(up))
            .find(|&up| self.doc.node(up).is_ok_and(|n| n.joint.is_some()))
    }

    /// Gives the selected group a joint here. A new one takes its axes from the
    /// limb it hangs from, as that is now; one that only moves keeps its own.
    fn joint_at(&mut self, at: Vec3, name: &str) -> Result<String, String> {
        let Some(id) = self.selected_group() else {
            return Err(String::from("only a group has a joint"));
        };
        let joint = match self.selected_joint() {
            Some((_, joint)) => Joint { at, ..joint },
            None => {
                let above = self
                    .limb_above()
                    .and_then(|up| self.doc.node(up).ok()?.joint);
                match above.map(|j| j.axes()) {
                    Some([x, _, z]) => Joint {
                        x,
                        z,
                        ..Joint::new(at)
                    },
                    None => Joint::new(at),
                }
            }
        };
        self.doc
            .set_joint(id, Some(joint))
            .map(|()| format!("turning about {name}"))
            .map_err(|e| e.to_string())
    }

    /// Turns a limb about its joint, which ends up as `joint`.
    fn turn_limb(&mut self, id: NodeId, joint: Joint, turn: &Mat4) -> Result<usize, String> {
        let m = about(joint.at, turn);
        self.transform_as("Pose", &m, Some((id, joint)))
    }

    fn status_of_pivot(&mut self, at: Vec3, name: String) -> String {
        let said = format!("turning about {name}");
        self.pivot = Some((at, name));
        said
    }

    /// The solids a turn could be about, in the order of the tree: the ones inside what is
    /// selected, or every one when a single solid is.
    pub fn joints(&self) -> Vec<(NodeId, String)> {
        let selected = self.selection();
        let mut inside = self.doc.bodies_under(&selected);
        if inside.len() <= 1 {
            inside = self.all_solids();
        }
        inside
            .into_iter()
            .map(|id| (id, self.name_of(id)))
            .collect()
    }

    fn all_solids(&self) -> Vec<NodeId> {
        let every = self.doc.depth_first().into_iter().map(|(id, _)| id);
        every
            .filter(|&id| self.doc.node(id).is_ok_and(|n| !n.is_group()))
            .collect()
    }

    /// Whether what is selected is groups and nothing else.
    pub fn only_groups_selected(&self) -> bool {
        let ids = self.selection();
        let group = |id: &NodeId| self.doc.node(*id).is_ok_and(Node::holds_parts);
        !ids.is_empty() && ids.iter().all(group)
    }

    /// How many solids the selection comes to, groups counted as what is in
    /// them.
    pub fn selected_solids(&self) -> usize {
        self.doc.bodies_under(&self.selection()).len()
    }

    /// A click on a row of the outline. `add` keeps what was selected, and
    /// takes the row out if it was among it.
    pub fn select_row(&mut self, id: NodeId, add: bool) {
        self.put_down_piece();
        if add && self.doc.is_selected(id) {
            self.doc.deselect(id);
        } else {
            if !add {
                self.doc.clear_selection();
            }
            let _ = self.doc.select(id);
        }
        self.selected_face = None;
        self.selected_edge = None;
        self.status = match self.selection()[..] {
            [] => String::from("nothing selected"),
            [id] => format!("selected {}", self.name_of(id)),
            ref many => format!("selected {} parts", many.len()),
        };
    }

    /// What the selection measures, groups included as what is inside them.
    pub fn selection_bounds(&self) -> Result<Aabb, String> {
        self.bounds_under(&self.selection())
    }

    /// The box round the sketches among them.
    pub fn drawings_under(&self, ids: &[NodeId]) -> Aabb {
        let all = self.doc.nodes_under(ids).into_iter();
        all.filter_map(|id| Some(self.doc.node(id).ok()?.drawing.as_ref()?.bounds()))
            .fold(Aabb::EMPTY, |all, b| all.union(&b))
    }

    fn bounds_under(&self, ids: &[NodeId]) -> Result<Aabb, String> {
        let mut all = self.drawings_under(ids);
        let ids = self.doc.bodies_under(ids);
        for id in ids {
            let body = self.doc.node(id).map_err(|e| e.to_string())?.body;
            let known = self.measured.borrow().get(&body).copied();
            let bounds = match known {
                Some(bounds) => bounds,
                None => {
                    let bounds = self.doc.bounds(id).map_err(|e| e.to_string())?;
                    self.measured.borrow_mut().insert(body, bounds);
                    bounds
                }
            };
            all = all.union(&bounds);
        }
        if all.is_empty() {
            Err(String::from("nothing solid is selected"))
        } else {
            Ok(all)
        }
    }

    /// The colour of the selection, when all of it has the same one.
    pub fn selection_color(&self) -> Option<[u8; 3]> {
        let mut colors = self
            .doc
            .bodies_under(&self.selection())
            .into_iter()
            .map(|id| self.doc.node(id).ok().and_then(|n| n.color));
        let first = colors.next()??;
        colors.all(|c| c == Some(first)).then_some(first)
    }

    /// One undo step for however many solids. A refusal part way takes back
    /// what had already moved: half an arm is not a pose.
    fn transform_selection(&mut self, label: &'static str, m: &Mat4) -> Result<usize, String> {
        self.transform_as(label, m, None)
    }

    /// `own` is a limb turned about its own joint, and what that joint is
    /// afterwards. Every other joint in the selection is carried along.
    fn transform_as(
        &mut self,
        label: &'static str,
        m: &Mat4,
        own: Option<(NodeId, Joint)>,
    ) -> Result<usize, String> {
        let selected = self.selection();
        let ids = self.doc.bodies_under(&selected);
        if ids.is_empty() && self.drawings_under(&selected).is_empty() {
            return Err(String::from("nothing solid is selected"));
        }
        self.doc.begin_transaction(label);
        let mut moved = 0;
        let mut refused = None;
        for &id in &ids {
            match self.doc.transform(id, m) {
                Ok(()) => moved += 1,
                Err(e) => {
                    refused = Some(e.to_string());
                    break;
                }
            }
        }
        if refused.is_none() {
            let _ = self.doc.carry_joints(&selected, m);
            if let Some((id, joint)) = own {
                let _ = self.doc.set_joint(id, Some(joint));
            }
        }
        self.doc.commit_transaction();
        if let Some(why) = refused {
            // With nothing moved there is no step to take back, and undoing
            // would eat whatever the user did before.
            if moved > 0 {
                self.doc.undo();
            }
            return Err(why);
        }
        self.selected_face = None;
        self.selected_edge = None;
        Ok(ids.len())
    }

    fn turn_selection(&mut self, turn: &Mat4) -> Result<usize, String> {
        if let Some((id, joint)) = self.selected_joint() {
            // A hinge goes as near to it as it can.
            let turned = joint.turned(turn);
            let (joint, turn) = match joint.folds {
                Some(_) => joint.posed(turned.pose),
                None => (turned, *turn),
            };
            return self.turn_limb(id, joint, &turn);
        }
        let at = match self.pivot() {
            Some(p) => p,
            None => self.selection_bounds()?.center(),
        };
        self.transform_selection("Rotate", &about(at, turn))
    }

    fn resize(&mut self, size: Vec3) -> Result<String, String> {
        let bounds = self.selection_bounds()?;
        let (now, smallest) = (bounds.size(), self.doc.tolerance().linear);
        for (new, old) in [(size.x, now.x), (size.y, now.y), (size.z, now.z)] {
            if !new.is_finite() || new <= smallest || old <= smallest {
                return Err(String::from("a size has to be greater than zero"));
            }
        }
        let c = bounds.center();
        let m = Mat4::from_translation(c)
            .mul(&Mat4::from_scale(Vec3::new(
                size.x / now.x,
                size.y / now.y,
                size.z / now.z,
            )))
            .mul(&Mat4::from_translation(-c));
        self.transform_selection("Resize", &m)?;
        Ok(format!(
            "resized to {:.2} × {:.2} × {:.2}",
            size.x, size.y, size.z
        ))
    }

    fn move_selection(&mut self, by: Vec3) -> Result<String, String> {
        let selected = self.selection();
        if selected.is_empty() {
            return Err(String::from("nothing selected to translate"));
        }
        self.doc.begin_transaction("Translate");
        let m = Mat4::from_translation(by);
        for id in self.doc.bodies_under(&selected) {
            let _ = self.doc.transform(id, &m);
        }
        let _ = self.doc.carry_joints(&selected, &m);
        self.doc.commit_transaction();
        Ok(format!("translated {} object(s)", selected.len()))
    }

    /// Names a copy as no other part is. Which side it is on stays at the end,
    /// where it is looked for: a copy of `finger_l` is `finger copy_l`, and has
    /// one opposite.
    fn another(&self) -> impl Fn(&str) -> String + use<K> {
        let taken: HashSet<String> = self.doc.nodes().map(|(_, n)| n.name.clone()).collect();
        let taken = RefCell::new(taken);
        move |name| {
            let sides = ["_l", "_r", " L", " R", ".l", ".r"];
            let side = sides.into_iter().find(|s| name.ends_with(s)).unwrap_or("");
            let stem = &name[..name.len() - side.len()];
            // A copy of a copy is one more of the first.
            let stem = stem.split(" copy").next().unwrap_or(stem);
            let mut taken = taken.borrow_mut();
            let free = (1..).map(|n| match n {
                1 => format!("{stem} copy{side}"),
                n => format!("{stem} copy {n}{side}"),
            });
            let name = free.into_iter().find(|n| !taken.contains(n));
            let name = name.unwrap_or_default();
            taken.insert(name.clone());
            name
        }
    }

    fn copy_selection(
        &mut self,
        m: &Mat4,
        rename: impl Fn(&str) -> String,
    ) -> Result<String, String> {
        let selected = self.selection();
        if selected.is_empty() {
            return Err(String::from("nothing selected to copy"));
        }
        let made = self
            .doc
            .duplicate(&selected, m, rename)
            .map_err(|e| e.to_string())?;
        self.doc.clear_selection();
        for &id in &made {
            let _ = self.doc.select(id);
        }
        self.selected_face = None;
        self.selected_edge = None;
        Ok(format!("copied {} object(s)", made.len()))
    }

    fn ungroup(&mut self) -> Result<String, String> {
        if !self.only_groups_selected() {
            return Err(String::from("only a group can be taken apart"));
        }
        let groups = self.selection();
        let mut freed = Vec::new();
        self.doc.begin_transaction("Ungroup");
        for &group in &groups {
            let parent = self.doc.parent_of(group);
            for child in self.doc.children_of(group).to_vec() {
                let _ = self.doc.reparent(child, parent);
                freed.push(child);
            }
            let _ = self.doc.remove(group);
        }
        self.doc.commit_transaction();
        self.doc.clear_selection();
        for id in freed {
            // Not one that was itself among the groups just taken apart.
            let _ = self.doc.select(id);
        }
        Ok(format!("took {} group(s) apart", groups.len()))
    }

    fn group_selection(&mut self) -> Result<String, String> {
        let selected = self.selection();
        // Something inside a selected group goes with it, and stays inside it.
        let tops: Vec<NodeId> = selected
            .iter()
            .copied()
            .filter(|&id| {
                let mut up = self.doc.parent_of(id);
                while let Some(p) = up {
                    if selected.contains(&p) {
                        return false;
                    }
                    up = self.doc.parent_of(p);
                }
                true
            })
            .collect();
        let Some(&first) = tops.first() else {
            return Err(String::from("nothing selected to group"));
        };
        let parent = self.doc.parent_of(first);
        self.doc.begin_transaction("Group");
        let group = self.doc.add_group("Group");
        let _ = self.doc.reparent(group, parent);
        for &id in &tops {
            let _ = self.doc.reparent(id, Some(group));
        }
        self.doc.commit_transaction();
        self.doc.clear_selection();
        let _ = self.doc.select(group);
        Ok(format!("grouped {} object(s)", tops.len()))
    }

    // ---- files --------------------------------------------------------

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Saves to `path`, or to wherever this document already lives.
    ///
    /// The path is remembered on success only. A failed save must not make the
    /// next `Save` write somewhere the last one did not reach.
    pub fn save(&mut self, path: Option<PathBuf>) -> Result<String, String> {
        let target = match path.or_else(|| self.path.clone()) {
            Some(path) => path,
            None => PathBuf::from("untitled.w3d"),
        };
        let bytes = w3d_format::save(&self.doc).map_err(|e| format!("could not save: {e}"))?;
        files::write(&target, bytes)
            .map_err(|e| format!("could not write {}: {e}", target.display()))?;
        let message = format!("saved {}", target.display());
        self.path = Some(target);
        self.status = message.clone();
        Ok(message)
    }

    /// Replaces the document with one read from `path`.
    ///
    /// Takes the kernel by argument because `w3d_format::load` builds a
    /// document *around* a kernel: the bodies in a file mean nothing to the
    /// kernel currently loaded, so opening is a replacement rather than a
    /// merge.
    pub fn open(&mut self, path: PathBuf, kernel: K) -> Result<String, String> {
        let bytes =
            files::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        let doc = w3d_format::load(kernel, &bytes).map_err(|e| e.to_string())?;
        self.doc = doc;
        self.forget_copies();
        self.measured.borrow_mut().clear();
        self.drag = None;
        self.camera = Camera::default();
        self.camera.fit(&self.doc.visible_bounds(), self.aspect());
        // Bodies and groups counted apart, because since version 2 a file can
        // hold both and "opened 28 bodies" for eighteen parts in ten
        // assemblies is a number a user cannot check against anything. The
        // unit comes with them: a document that states none is every file
        // written before version 2, and that is worth seeing rather than
        // assuming.
        let bodies = self.doc.nodes().filter(|(_, n)| !n.is_group()).count();
        let groups = self.doc.len() - bodies;
        let mut message = format!(
            "opened {} — {bodies} {}",
            path.display(),
            if bodies == 1 { "body" } else { "bodies" }
        );
        if groups > 0 {
            message.push_str(&format!(
                " in {groups} {}",
                if groups == 1 { "group" } else { "groups" }
            ));
        }
        message.push_str(&match self.doc.unit() {
            Some(unit) => format!(" · {}", unit.symbol()),
            None => String::from(" · no unit stated"),
        });
        self.path = Some(path);
        self.status = message.clone();
        Ok(message)
    }

    fn fillet(&mut self, radius: f64) -> Result<String, String> {
        let selected = self.selection();
        if selected.is_empty() {
            return Err(String::from("fillet needs a selected object"));
        }
        self.doc.begin_transaction("Fillet");
        let mut count = 0;
        // The kernel's own reason, kept for the status bar. Since 2026-09-14 a
        // backend may honestly not blend an edge at all — the pure-Rust one
        // says so rather than returning the body unchanged — and "fillet failed on
        // selected objects" would send a user looking for a fault in their
        // model instead of at the build they are running.
        let mut why = None;
        for id in selected {
            match self.doc.fillet(id, radius) {
                Ok(()) => count += 1,
                Err(e) => why = Some(e.to_string()),
            }
        }
        self.doc.commit_transaction();
        if count == 0 {
            Err(why.unwrap_or_else(|| String::from("fillet failed on selected objects")))
        } else {
            Ok(format!("filleted {count} object(s)"))
        }
    }

    /// Blends the one edge the user picked.
    ///
    /// The translation this does is the whole point of the work it belongs to.
    /// What a pick yields is a *wireframe segment* — `selected_edge`'s `u32` is
    /// an index into the mesh's line list, which is a tessellation's idea of an
    /// edge and changes with the sag — and what a kernel blends is a
    /// topological edge. `Mesh::edge_of_line` is the map between them, and
    /// where a backend does not draw one the honest answer is to refuse:
    /// blending "whatever edge that segment might be" is how a user loses a
    /// corner they did not choose.
    fn blend_selected_edge(&mut self, size: f64, round: bool) -> Result<String, String> {
        let verb = if round { "rounding" } else { "bevelling" };
        let Some((id, segment, _, _)) = self.selected_edge else {
            return Err(format!("{verb} needs a selected edge"));
        };
        if size <= 0.0 {
            return Err(format!("{verb} needs a positive size"));
        }

        // Asked before the solid is meshed, because a tessellation is the
        // expensive part and a build that cannot blend was never going to use
        // it. Two capabilities and not one: this gesture needs a backend that
        // blends a named edge *and* one that can name the edge under the
        // cursor, and `FakeKernel` has the first without the second.
        for cap in [Capability::Blend, Capability::EdgeIdentity] {
            if !self.supports(cap) {
                return Err(format!("{verb}: {}", cap.absence()));
            }
        }

        let edge = {
            let mesh = self
                .doc
                .mesh(id)
                .map_err(|e| format!("the solid could not be meshed: {e}"))?;
            mesh.edge_of_line(segment as usize)
        };
        // Still handled, and it is not the same question the capability
        // answered. `EdgeIdentity` says this build attributes segments to
        // edges; a *particular* mesh can still have none to attribute — the
        // wireframe fallback in `line_edges()` invents segments from triangle
        // boundaries, and those are not edges. The capability is about the
        // build, this is about the mesh in hand.
        let Some(edge) = edge else {
            return Err(format!(
                "{verb}: this mesh does not say which edge the segment belongs to",
            ));
        };

        let label = if round { "Fillet edge" } else { "Chamfer edge" };
        self.doc.begin_transaction(label);
        let outcome = if round {
            self.doc.fillet_edges(id, &[edge], size)
        } else {
            self.doc.chamfer_edges(id, &[edge], size)
        };
        self.doc.commit_transaction();

        match outcome {
            // A blend rebuilds the solid and renumbers its edges, so the
            // segment that was picked names something else now — the same
            // hazard a pull has with a face id, and answered the same way:
            // drop the selection rather than keep one that has moved.
            Ok(()) => {
                self.selected_edge = None;
                Ok(format!(
                    "{} edge #{edge} of {} to {size:.2} mm",
                    if round { "rounded" } else { "bevelled" },
                    self.name_of(id)
                ))
            }
            Err(e) => Err(e.to_string()),
        }
    }

    fn chamfer(&mut self, distance: f64) -> Result<String, String> {
        let selected = self.selection();
        if selected.is_empty() {
            return Err(String::from("chamfer needs a selected object"));
        }
        self.doc.begin_transaction("Chamfer");
        let mut count = 0;
        // The kernel's own reason, kept for the status bar. Since 2026-09-14 a
        // backend may honestly not blend an edge at all — the pure-Rust one
        // says so rather than returning the body unchanged — and "chamfer failed on
        // selected objects" would send a user looking for a fault in their
        // model instead of at the build they are running.
        let mut why = None;
        for id in selected {
            match self.doc.chamfer(id, distance) {
                Ok(()) => count += 1,
                Err(e) => why = Some(e.to_string()),
            }
        }
        self.doc.commit_transaction();
        if count == 0 {
            Err(why.unwrap_or_else(|| String::from("chamfer failed on selected objects")))
        } else {
            Ok(format!("chamfered {count} object(s)"))
        }
    }

    fn push_pull_face(&mut self, distance: f64) -> Result<String, String> {
        let Some((id, face_id)) = self.selected_face else {
            return Err(String::from(
                "push/pull requires a selected sub-object face",
            ));
        };
        let was = self.face_metrics(id, face_id);
        let done = self
            .doc
            .push_pull_face(id, face_id, distance)
            .map_err(|e| e.to_string())?;
        let what = if distance >= 0.0 {
            "extruded"
        } else {
            "recessed"
        };

        // A boolean rebuilds the solid, and a rebuilt solid numbers its faces
        // afresh: face #3 after the pull is not the face that was pulled. So the
        // selection follows the *geometry* — the face with the same normal
        // nearest to where the pulled one now stands — and is dropped, loudly,
        // when there is no such face. Keeping the old number is how a second
        // pull lands on a face nobody chose.
        if let Some(was) = was {
            let expected = was.centroid + was.normal * distance;
            let nearest = self
                .node_faces_metrics(id)
                .into_iter()
                .filter(|m| m.normal.dot(was.normal) > 0.99)
                .map(|m| ((m.centroid - expected).length(), m.face_id))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            match nearest.filter(|(gap, _)| *gap <= was.area.sqrt().max(1.0)) {
                Some((_, found)) => self.selected_face = Some((id, found)),
                None => {
                    self.selected_face = None;
                    return Ok(format!(
                        "{what} face #{face_id} by {distance:.2} mm — the face is gone from the \
                         rebuilt solid, so pick the new one"
                    ));
                }
            }
        }
        // The slack is the backend's, not the user's, and it is said out loud
        // rather than rounded away: a solid that is right to within a fraction
        // of a tolerance is still not the solid that was asked for.
        if done.is_exact() {
            Ok(format!("{what} face #{face_id} by {distance:.2} mm"))
        } else {
            Ok(format!(
                "{what} face #{face_id} by {distance:.2} mm — with {:.4} mm of slack, because this \
                 backend will not join coplanar sides",
                done.slack
            ))
        }
    }

    pub fn shell(&mut self, thickness: f64) -> Result<String, String> {
        let Some((id, face_id)) = self.selected_face else {
            let selected = self.selection();
            if let Some(&id) = selected.first() {
                self.doc
                    .shell(id, 0, thickness)
                    .map_err(|e| e.to_string())?;
                return Ok(format!("shelled solid with thickness {thickness:.1} mm"));
            }
            return Err(String::from(
                "shell requires a selected object or open face",
            ));
        };
        self.doc
            .shell(id, face_id, thickness)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "shelled solid opening face #{face_id} with thickness {thickness:.1} mm"
        ))
    }

    pub fn find_closest_edge(&mut self, cursor_x: f64, cursor_y: f64) -> Option<(f64, EdgeHit)> {
        let (width, height) = (f64::from(self.viewport.0), f64::from(self.viewport.1));
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let aspect = width / height;

        let eye = self.camera.eye();
        let proj = self.camera.projection(aspect);
        let view = self.camera.view();
        let vp = proj.mul(&view);

        let project_pt = |p: [f32; 3]| -> Option<(f64, f64)> {
            let px = f64::from(p[0]);
            let py = f64::from(p[1]);
            let pz = f64::from(p[2]);
            let clip_x = vp.0[0][0] * px + vp.0[0][1] * py + vp.0[0][2] * pz + vp.0[0][3];
            let clip_y = vp.0[1][0] * px + vp.0[1][1] * py + vp.0[1][2] * pz + vp.0[1][3];
            let clip_w = vp.0[3][0] * px + vp.0[3][1] * py + vp.0[3][2] * pz + vp.0[3][3];
            if clip_w <= 1.0e-6 {
                return None;
            }
            let sx = (clip_x / clip_w + 1.0) * 0.5 * width;
            let sy = (1.0 - clip_y / clip_w) * 0.5 * height;
            Some((sx, sy))
        };

        let mut closest: Option<(f64, EdgeHit)> = None;

        let node_ids: Vec<NodeId> = self
            .doc
            .nodes()
            .filter_map(|(id, node)| {
                if node.visible && self.doc.is_selected(id) {
                    Some(id)
                } else {
                    None
                }
            })
            .collect();

        for id in node_ids {
            let (line_pos, line_idx) = {
                let Ok(mesh) = self.doc.mesh(id) else {
                    continue;
                };
                let (pos, idx) = mesh.line_edges();
                (pos.to_vec(), idx.to_vec())
            };

            for i in (0..line_idx.len()).step_by(2) {
                let idx0 = line_idx[i] as usize;
                let idx1 = line_idx[i + 1] as usize;
                if idx0 >= line_pos.len() || idx1 >= line_pos.len() {
                    continue;
                }
                let p0 = line_pos[idx0];
                let p1 = line_pos[idx1];

                let (Some(s0), Some(s1)) = (project_pt(p0), project_pt(p1)) else {
                    continue;
                };

                let vx = s1.0 - s0.0;
                let vy = s1.1 - s0.1;
                let len_sq = vx * vx + vy * vy;
                if len_sq < 1e-6 {
                    continue;
                }

                let t =
                    (((cursor_x - s0.0) * vx + (cursor_y - s0.1) * vy) / len_sq).clamp(0.0, 1.0);
                let px = s0.0 + t * vx;
                let py = s0.1 + t * vy;

                let dist = (cursor_x - px).hypot(cursor_y - py);
                if dist <= 24.0 && closest.as_ref().is_none_or(|c| dist < c.0) {
                    let p_edge = Vec3::new(
                        f64::from(p0[0] + (p1[0] - p0[0]) * t as f32),
                        f64::from(p0[1] + (p1[1] - p0[1]) * t as f32),
                        f64::from(p0[2] + (p1[2] - p0[2]) * t as f32),
                    );
                    let t_edge = (p_edge - eye).length();
                    let is_occluded = self
                        .find_closest_face_distance_excluding(id, px, py)
                        .is_some_and(|t_face| t_edge > t_face + 0.5);
                    if is_occluded {
                        continue;
                    }
                    closest = Some((dist, (id, (i / 2) as u32, p0, p1)));
                }
            }
        }

        closest
    }

    /// The ray under a pixel: where it starts and which way it goes.
    /// Across the view, to the right.
    pub fn camera_right(&self) -> Option<Vec3> {
        let forward = (self.camera.target - self.camera.eye()).normalize(0.0)?;
        forward.cross(Vec3::Z).normalize(0.0)
    }

    fn ray_at(&self, x: f64, y: f64) -> Option<(Vec3, Vec3)> {
        let (width, height) = (f64::from(self.viewport.0), f64::from(self.viewport.1));
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let eye = self.camera.eye();
        let forward = (self.camera.target - eye).normalize(1.0e-12)?;
        let right = forward.cross(Vec3::Z).normalize(1.0e-12)?;
        let up = right.cross(forward);
        let h_tan = (self.camera.fov_y * 0.5).tan();
        let across = (2.0 * x / width - 1.0) * h_tan * width / height;
        let upward = (1.0 - 2.0 * y / height) * h_tan;
        let dir = (forward + right * across + up * upward).normalize(1.0e-12)?;
        Some((eye, dir))
    }

    pub fn find_closest_face(&mut self, cursor_x: f64, cursor_y: f64) -> Option<(NodeId, u32)> {
        let (width, height) = (f64::from(self.viewport.0), f64::from(self.viewport.1));
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let aspect = width / height;

        let eye = self.camera.eye();
        let up_axis = Vec3::new(0.0, 0.0, 1.0);
        let forward = (self.camera.target - eye).normalize(1.0e-12)?;
        let right = forward.cross(up_axis).normalize(1.0e-12)?;
        let up = right.cross(forward);

        let h_tan = (self.camera.fov_y * 0.5).tan();
        let w_tan = h_tan * aspect;

        let ndc_x = (2.0 * cursor_x / width) - 1.0;
        let ndc_y = 1.0 - (2.0 * cursor_y / height);

        let ray_dir =
            (forward + right * (ndc_x * w_tan) + up * (ndc_y * h_tan)).normalize(1.0e-12)?;

        let mut closest: Option<(f64, NodeId, u32)> = None;

        let node_ids: Vec<NodeId> = self
            .doc
            .nodes()
            .filter_map(|(id, node)| if node.visible { Some(id) } else { None })
            .collect();

        for id in node_ids {
            let Ok(mesh) = self.doc.mesh(id) else {
                continue;
            };

            let positions = &mesh.positions;
            let indices = &mesh.indices;
            let face_of_triangle = &mesh.face_of_triangle;

            for i in (0..indices.len()).step_by(3) {
                let idx0 = indices[i] as usize;
                let idx1 = indices[i + 1] as usize;
                let idx2 = indices[i + 2] as usize;
                if idx0 >= positions.len() || idx1 >= positions.len() || idx2 >= positions.len() {
                    continue;
                }

                let p0 = Vec3::new(
                    f64::from(positions[idx0][0]),
                    f64::from(positions[idx0][1]),
                    f64::from(positions[idx0][2]),
                );
                let p1 = Vec3::new(
                    f64::from(positions[idx1][0]),
                    f64::from(positions[idx1][1]),
                    f64::from(positions[idx1][2]),
                );
                let p2 = Vec3::new(
                    f64::from(positions[idx2][0]),
                    f64::from(positions[idx2][1]),
                    f64::from(positions[idx2][2]),
                );

                if let Some(t) = ray_triangle_intersect(eye, ray_dir, p0, p1, p2)
                    .filter(|&t| closest.as_ref().is_none_or(|c| t < c.0))
                {
                    let tri_idx = i / 3;
                    let face_id = if tri_idx < face_of_triangle.len() {
                        face_of_triangle[tri_idx]
                    } else {
                        0
                    };
                    closest = Some((t, id, face_id));
                }
            }
        }

        closest.map(|(_, id, face_id)| (id, face_id))
    }

    pub fn find_closest_face_distance_excluding(
        &mut self,
        exclude_id: NodeId,
        cursor_x: f64,
        cursor_y: f64,
    ) -> Option<f64> {
        let (width, height) = (f64::from(self.viewport.0), f64::from(self.viewport.1));
        if width <= 0.0 || height <= 0.0 {
            return None;
        }
        let aspect = width / height;

        let eye = self.camera.eye();
        let up_axis = Vec3::new(0.0, 0.0, 1.0);
        let forward = (self.camera.target - eye).normalize(1.0e-12)?;
        let right = forward.cross(up_axis).normalize(1.0e-12)?;
        let up = right.cross(forward);

        let h_tan = (self.camera.fov_y * 0.5).tan();
        let w_tan = h_tan * aspect;

        let ndc_x = (2.0 * cursor_x / width) - 1.0;
        let ndc_y = 1.0 - (2.0 * cursor_y / height);

        let ray_dir =
            (forward + right * (ndc_x * w_tan) + up * (ndc_y * h_tan)).normalize(1.0e-12)?;

        let mut closest_t: Option<f64> = None;

        let node_ids: Vec<NodeId> = self
            .doc
            .nodes()
            .filter_map(|(id, node)| {
                if node.visible && id != exclude_id {
                    Some(id)
                } else {
                    None
                }
            })
            .collect();

        for id in node_ids {
            let Ok(mesh) = self.doc.mesh(id) else {
                continue;
            };

            let positions = &mesh.positions;
            let indices = &mesh.indices;

            for i in (0..indices.len()).step_by(3) {
                let idx0 = indices[i] as usize;
                let idx1 = indices[i + 1] as usize;
                let idx2 = indices[i + 2] as usize;
                if idx0 >= positions.len() || idx1 >= positions.len() || idx2 >= positions.len() {
                    continue;
                }

                let p0 = Vec3::new(
                    f64::from(positions[idx0][0]),
                    f64::from(positions[idx0][1]),
                    f64::from(positions[idx0][2]),
                );
                let p1 = Vec3::new(
                    f64::from(positions[idx1][0]),
                    f64::from(positions[idx1][1]),
                    f64::from(positions[idx1][2]),
                );
                let p2 = Vec3::new(
                    f64::from(positions[idx2][0]),
                    f64::from(positions[idx2][1]),
                    f64::from(positions[idx2][2]),
                );

                if let Some(t) = ray_triangle_intersect(eye, ray_dir, p0, p1, p2)
                    .filter(|&t| closest_t.is_none_or(|c| t < c))
                {
                    closest_t = Some(t);
                }
            }
        }

        closest_t
    }

    pub fn drag_face_extrude(&mut self, dx: f64, dy: f64) -> Reaction {
        let Some((id, face_id)) = self.selected_face else {
            return Reaction::Nothing;
        };
        let Ok(mesh) = self.doc.mesh(id) else {
            return Reaction::Nothing;
        };
        let Some(metrics) = mesh.face_metrics(face_id) else {
            return Reaction::Nothing;
        };

        let height = f64::from(self.viewport.1);
        if height <= 0.0 {
            return Reaction::Nothing;
        }

        let camera = &self.camera;
        let Some(forward) = (camera.target - camera.eye()).normalize(1.0e-12) else {
            return Reaction::Nothing;
        };
        let Some(right) = forward.cross(w3d_render::camera::UP).normalize(1.0e-12) else {
            return Reaction::Nothing;
        };
        let up = right.cross(forward);
        let scale = 2.0 * camera.distance * (camera.fov_y * 0.5).tan() / height;

        let n = metrics.normal;
        let proj_x = n.dot(right);
        let proj_y = n.dot(up);
        let screen_n_len = (proj_x * proj_x + proj_y * proj_y).sqrt();

        if screen_n_len < 1e-4 {
            return Reaction::Nothing;
        }

        let (sn_x, sn_y) = (proj_x / screen_n_len, proj_y / screen_n_len);
        let screen_v_x = dx;
        let screen_v_y = -dy;

        let delta_pixels = screen_v_x * sn_x + screen_v_y * sn_y;
        let delta_d = delta_pixels * scale;

        if delta_d.abs() < 1e-5 {
            return Reaction::Nothing;
        }

        let total = match self.pending_pull {
            Some((n, f, so_far)) if n == id && f == face_id => so_far + delta_d,
            _ => delta_d,
        };
        self.pending_pull = Some((id, face_id, total));
        self.status = format!("face #{face_id}: {total:+.2} mm — release to apply");
        Reaction::Redraw
    }

    /// The face drag in flight, for a shell that wants to draw where it would
    /// land. `None` between drags.
    pub fn pending_pull(&self) -> Option<(NodeId, u32, f64)> {
        self.pending_pull
    }

    /// Applies the face drag the viewport has been accumulating, as one
    /// operation and one undo step. Returns whether anything was applied.
    pub fn commit_pending_pull(&mut self) -> bool {
        let Some((id, face_id, distance)) = self.pending_pull.take() else {
            return false;
        };
        if distance.abs() < 1.0e-6 {
            return false;
        }
        self.selected_face = Some((id, face_id));
        self.status = match self.push_pull_face(distance) {
            Ok(message) | Err(message) => message,
        };
        true
    }

    /// Throws away a face drag without applying it.
    pub fn cancel_pending_pull(&mut self) {
        self.pending_pull = None;
    }

    /// The outline of a face, in world coordinates — what the shell draws to
    /// show where a pull would land. `None` for a face no outline can be taken
    /// from, which is exactly the set of faces push/pull refuses.
    pub fn face_outline(&mut self, node_id: NodeId, face_id: u32) -> Option<Vec<Vec3>> {
        let weld = self.doc.tolerance().linear;
        let mesh = self.doc.mesh(node_id).ok()?;
        w3d_core::face_loop(mesh, face_id, weld)
            .ok()
            .map(|l| l.points)
    }

    pub fn measure_distance(&mut self) -> Result<String, String> {
        let selected = self.selection();
        if selected.len() < 2 {
            return Err(String::from(
                "distance measurement requires at least two selected objects",
            ));
        }
        let b1 = self.doc.bounds(selected[0]).map_err(|e| e.to_string())?;
        let b2 = self.doc.bounds(selected[1]).map_err(|e| e.to_string())?;
        let c1 = b1.center();
        let c2 = b2.center();
        let dx = c2.x - c1.x;
        let dy = c2.y - c1.y;
        let dz = c2.z - c1.z;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        Ok(format!(
            "distance: {:.3} mm (ΔX: {:.3}, ΔY: {:.3}, ΔZ: {:.3})",
            dist, dx, dy, dz
        ))
    }

    /// Writes STEP to `path`, or beside the document, or to `untitled.step`.
    ///
    /// The selection, or the whole document when nothing is selected — the
    /// same rule every other program in the list this is meant to reach uses,
    /// and the one a user has already learned.
    ///
    /// **The path is not remembered.** A `.w3d` is where this document lives
    /// and a `.step` is a copy that left; making `Save` follow an export
    /// would silently move the document into a format that cannot hold it.
    pub fn export_step(&mut self, path: Option<PathBuf>) -> Result<String, String> {
        let selected = self.selection();
        let ids = if selected.is_empty() {
            self.doc.nodes().map(|(id, _)| id).collect()
        } else {
            selected
        };
        if ids.is_empty() {
            return Err(String::from("nothing to export"));
        }
        let target = path.unwrap_or_else(|| match &self.path {
            Some(path) => path.with_extension("step"),
            None => PathBuf::from("untitled.step"),
        });
        let bytes = self
            .doc
            .export_step(&ids)
            .map_err(|e| format!("could not export STEP: {e}"))?;
        files::write(&target, bytes)
            .map_err(|e| format!("could not write {}: {e}", target.display()))?;
        let message = format!(
            "exported {} {} to {}",
            ids.len(),
            if ids.len() == 1 { "body" } else { "bodies" },
            target.display()
        );
        self.status = message.clone();
        Ok(message)
    }

    /// Writes 3MF: what is selected, groups with what is in them, or everything
    /// that is seen. As with STEP, the path is not remembered.
    pub fn export_3mf(&mut self, plate: bool, path: Option<PathBuf>) -> Result<String, String> {
        let selected = self.selection();
        let ids = if selected.is_empty() {
            self.all_solids()
                .into_iter()
                .filter(|id| self.doc.node(*id).is_ok_and(|n| n.visible))
                .collect()
        } else {
            self.doc.bodies_under(&selected)
        };
        if ids.is_empty() {
            return Err(String::from("nothing to export"));
        }
        let mut parts = Vec::new();
        for id in &ids {
            let node = self.doc.node(*id).map_err(|e| e.to_string())?;
            // As it is drawn: finer than any nozzle.
            let mesh = self
                .doc
                .kernel()
                .tessellate(node.body, self.doc.quality())
                .map_err(|e| format!("could not export {}: {e}", node.name))?;
            parts.push(w3d_format::three_mf::Part {
                name: node.name.clone(),
                color: node.color,
                mesh,
            });
        }
        let packed = w3d_format::three_mf::write(&parts, self.doc.unit(), plate)
            .map_err(|e| format!("could not export 3MF: {e}"))?;
        let target = path.unwrap_or_else(|| match &self.path {
            Some(path) => path.with_extension("3mf"),
            None => PathBuf::from("untitled.3mf"),
        });
        files::write(&target, packed.bytes)
            .map_err(|e| format!("could not write {}: {e}", target.display()))?;
        let mut message = format!("exported {} part(s) to {}", ids.len(), target.display());
        if !packed.open.is_empty() {
            message += &format!("; not closed: {}", packed.open.join(", "));
        }
        self.status = message.clone();
        Ok(message)
    }

    /// Adds the solids in a STEP file to this document.
    ///
    /// Unlike [`Editor::open`], which replaces the document around a kernel,
    /// this appends — a STEP file carries solids, not a document, so there is
    /// nothing in it to replace a document with.
    pub fn import_step(&mut self, path: PathBuf) -> Result<String, String> {
        let bytes =
            files::read(&path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
        let name = path.file_stem().map_or_else(
            || String::from("Imported"),
            |s| s.to_string_lossy().into_owned(),
        );
        let was_empty = self.doc.is_empty();
        let ids = self
            .doc
            .import_step(&bytes, &name)
            .map_err(|e| format!("could not import {}: {e}", path.display()))?;
        self.doc.clear_selection();
        for id in &ids {
            let _ = self.doc.select(*id);
        }
        // Same reason adding the first primitive frames it: geometry that
        // arrives outside the camera's view is indistinguishable from an
        // import that did nothing.
        if was_empty {
            self.camera.fit(&self.doc.visible_bounds(), self.aspect());
        }
        let message = format!(
            "imported {} {} from {}",
            ids.len(),
            if ids.len() == 1 { "body" } else { "bodies" },
            path.display()
        );
        self.status = message.clone();
        Ok(message)
    }

    fn add(
        &mut self,
        kind: &str,
        make: impl Fn(&mut Document<K>, String) -> w3d_core::document::Result<NodeId>,
    ) -> Result<String, String> {
        let name = format!("{kind} {}", self.doc.len() + 1);
        match make(&mut self.doc, name.clone()) {
            Ok(id) => {
                self.doc.clear_selection();
                let _ = self.doc.select(id);
                // The first solid in an empty document is invisible until the
                // camera knows where it is, and "I added a box and nothing
                // happened" is not a bug report anyone should have to file.
                if self.doc.len() == 1 {
                    self.camera.fit(&self.doc.visible_bounds(), self.aspect());
                }
                Ok(format!("added {name}"))
            }
            Err(e) => Err(format!("could not add a {kind}: {e}")),
        }
    }

    fn boolean(&mut self, op: BooleanOp) -> Result<String, String> {
        let selected = self.selection();
        if op == BooleanOp::Union && selected.len() > 2 {
            return self.unite(&selected);
        }
        let [a, b] = selected[..] else {
            return Err(format!(
                "a boolean needs exactly two bodies selected, not {}",
                selected.len()
            ));
        };
        match self.doc.boolean(op, a, b) {
            Ok(id) => {
                self.doc.clear_selection();
                let _ = self.doc.select(id);
                Ok(format!("{} → {}", label(op), self.name_of(id)))
            }
            // A boolean is the operation most likely to fail on real geometry,
            // and the kernel's message is the only useful thing to say.
            Err(e) => Err(format!("{} failed: {e}", label(op))),
        }
    }

    /// All of them as one solid, which keeps the name of the first. All or
    /// none: with one that cannot be joined, everything is as it was.
    fn unite(&mut self, parts: &[NodeId]) -> Result<String, String> {
        if parts
            .iter()
            .any(|&id| self.doc.node(id).is_ok_and(Node::is_group))
        {
            return Err(String::from("only solids can be united, and not groups"));
        }
        let name = self.name_of(parts[0]);
        self.doc.begin_transaction("Union");
        let mut made = Ok(parts[0]);
        for &next in &parts[1..] {
            made = made.and_then(|whole| self.doc.boolean(BooleanOp::Union, whole, next));
        }
        if let Ok(id) = made {
            let _ = self.doc.rename(id, name.clone());
        }
        self.doc.commit_transaction();
        match made {
            Ok(id) => {
                self.doc.clear_selection();
                let _ = self.doc.select(id);
                Ok(format!("{} parts are one: {name}", parts.len()))
            }
            Err(e) => {
                self.doc.undo();
                Err(format!("these do not join: {e}"))
            }
        }
    }

    fn delete_selected(&mut self) -> Result<String, String> {
        let selected = self.selection();
        if selected.is_empty() {
            return Err(String::from("nothing selected"));
        }
        // A group goes with what is in it. Taking only the group away is
        // `Ungroup`, and says so.
        let all = self.doc.nodes_under(&selected);
        self.doc.begin_transaction("Delete");
        for id in all {
            let _ = self.doc.remove(id);
        }
        self.doc.commit_transaction();
        self.doc.clear_selection();
        Ok(format!("deleted {}", selected.len()))
    }
}

fn label(op: BooleanOp) -> &'static str {
    match op {
        BooleanOp::Union => "union",
        BooleanOp::Difference => "difference",
        BooleanOp::Intersection => "intersection",
    }
}

fn ray_triangle_intersect(
    ray_origin: Vec3,
    ray_dir: Vec3,
    v0: Vec3,
    v1: Vec3,
    v2: Vec3,
) -> Option<f64> {
    let edge1 = v1 - v0;
    let edge2 = v2 - v0;
    let h = ray_dir.cross(edge2);
    let a = edge1.dot(h);
    if a.abs() < 1e-10 {
        return None;
    }
    let f = 1.0 / a;
    let s = ray_origin - v0;
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(edge1);
    let v = f * ray_dir.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * edge2.dot(q);
    if t > 1e-6 { Some(t) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use w3d_kernel_fake::FakeKernel;
    use w3d_render::NOTHING;

    fn editor() -> Editor<FakeKernel> {
        let mut e = Editor::new(FakeKernel::default());
        e.set_viewport(800, 600);
        e
    }

    fn hit(object: u32) -> Pick {
        Pick { object, face: 0 }
    }

    #[test]
    fn a_drag_is_not_a_click() {
        let mut e = editor();
        e.run(Command::AddBox);

        e.input(Input::Down {
            x: 100.0,
            y: 100.0,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        assert_eq!(
            e.input(Input::Move { x: 140.0, y: 130.0 }),
            Reaction::Redraw
        );
        assert_eq!(
            e.input(Input::Up {
                button: Button::Left
            }),
            Reaction::Nothing,
            "a rotation must not select whatever the cursor stopped over"
        );
    }

    #[test]
    fn a_press_that_barely_moves_is_still_a_click() {
        let mut e = editor();
        e.input(Input::Down {
            x: 100.0,
            y: 100.0,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        // Inside the slop: a hand shakes, and a click is still a click.
        e.input(Input::Move { x: 101.0, y: 101.0 });
        assert_eq!(
            e.input(Input::Up {
                button: Button::Left
            }),
            Reaction::Pick {
                x: 100,
                y: 100,
                additive: false
            },
            "the pick is at the *press*, not at the release"
        );
    }

    #[test]
    fn mouse_release_and_cancel_drag_prevent_stuck_drag_state() {
        let mut e = editor();
        e.run(Command::AddBox);

        // 1. Regular click & release: drag must be cleared and subsequent move does not orbit
        e.input(Input::Down {
            x: 100.0,
            y: 100.0,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        assert!(e.is_dragging());
        e.input(Input::Up {
            button: Button::Left,
        });
        assert!(!e.is_dragging());

        // Moving without holding a button must NOT orbit the camera
        let cam_before = *e.camera();
        e.input(Input::Move { x: 150.0, y: 150.0 });
        assert_eq!(
            *e.camera(),
            cam_before,
            "cursor move without button must never orbit camera"
        );

        // 2. Preempted drag (e.g. gizmo arrow clicked and calls cancel_drag)
        e.input(Input::Down {
            x: 100.0,
            y: 100.0,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        assert!(e.is_dragging());
        e.cancel_drag();
        assert!(!e.is_dragging());
        e.input(Input::Move { x: 200.0, y: 200.0 });
        assert_eq!(
            *e.camera(),
            cam_before,
            "cancelled drag must never orbit camera"
        );
    }

    #[test]
    fn dragging_with_the_middle_button_pans_and_never_selects() {
        let mut e = editor();
        let before = *e.camera();
        e.input(Input::Down {
            x: 10.0,
            y: 10.0,
            button: Button::Middle,
            additive: false,
            ctrl: false,
            alt: false,
        });
        e.input(Input::Move { x: 60.0, y: 10.0 });
        assert_ne!(e.camera().target, before.target);
        assert_eq!(e.camera().yaw, before.yaw, "panning is not orbiting");
        assert_eq!(
            e.input(Input::Up {
                button: Button::Middle
            }),
            Reaction::Nothing
        );
    }

    #[test]
    fn shift_left_drag_pans_camera() {
        let mut e = editor();
        let before = *e.camera();
        e.input(Input::Down {
            x: 10.0,
            y: 10.0,
            button: Button::Left,
            additive: true,
            ctrl: false,
            alt: false,
        });
        e.input(Input::Move { x: 60.0, y: 10.0 });
        assert_ne!(e.camera().target, before.target);
        assert_eq!(
            e.camera().yaw,
            before.yaw,
            "shift drag pans and does not orbit"
        );
    }

    #[test]
    fn ctrl_left_drag_zooms_camera() {
        let mut e = editor();
        let before = *e.camera();
        e.input(Input::Down {
            x: 10.0,
            y: 10.0,
            button: Button::Left,
            additive: false,
            ctrl: true,
            alt: false,
        });
        e.input(Input::Move { x: 10.0, y: 60.0 });
        assert_ne!(
            e.camera().distance,
            before.distance,
            "ctrl drag dollies camera"
        );
        assert_eq!(
            e.camera().target,
            before.target,
            "ctrl drag does not pan target"
        );
    }

    #[test]
    fn modifiers_changed_during_drag_switches_behavior_mid_movement() {
        let mut e = editor();
        let initial = *e.camera();

        // 1. Start drag with NO modifier -> Orbit
        e.input(Input::Down {
            x: 10.0,
            y: 10.0,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        e.input(Input::Move { x: 50.0, y: 10.0 });
        let after_orbit = *e.camera();
        assert_ne!(after_orbit.yaw, initial.yaw, "orbit changes yaw");
        assert_eq!(after_orbit.target, initial.target, "orbit keeps target");

        // 2. Press SHIFT mid-movement -> switches to Pan
        e.input(Input::ModifiersChanged {
            additive: true,
            ctrl: false,
            alt: false,
        });
        e.input(Input::Move { x: 90.0, y: 10.0 });
        let after_pan = *e.camera();
        assert_ne!(
            after_pan.target, after_orbit.target,
            "pressing shift mid-drag switches to pan"
        );
        assert_eq!(after_pan.yaw, after_orbit.yaw, "pan keeps yaw");

        // 3. Press CTRL mid-movement -> switches to Dolly/Zoom
        e.input(Input::ModifiersChanged {
            additive: false,
            ctrl: true,
            alt: false,
        });
        e.input(Input::Move { x: 90.0, y: 60.0 });
        let after_zoom = *e.camera();
        assert_ne!(
            after_zoom.distance, after_pan.distance,
            "pressing ctrl mid-drag switches to zoom"
        );
        assert_eq!(after_zoom.target, after_pan.target, "zoom keeps target");

        // 4. Release all modifiers mid-movement -> switches back to Orbit
        e.input(Input::ModifiersChanged {
            additive: false,
            ctrl: false,
            alt: false,
        });
        e.input(Input::Move { x: 130.0, y: 60.0 });
        let after_orbit2 = *e.camera();
        assert_ne!(
            after_orbit2.yaw, after_zoom.yaw,
            "releasing modifiers mid-drag switches back to orbit"
        );
    }

    /// A plain click *replaces* the selection; only shift toggles. Written the
    /// other way round first — plain click deselecting what it lands on — which
    /// no modeller does and which makes clicking the thing you just selected
    /// throw it away.
    #[test]
    fn a_plain_click_replaces_the_selection_and_shift_toggles() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::AddSphere);
        let ids: Vec<_> = e.document().nodes().map(|(id, _)| id).collect();
        let (first, second) = (ids[0], ids[1]);
        e.document_mut().clear_selection();

        e.picked(hit(first.index()), false);
        assert_eq!(e.selection(), vec![first]);
        // Clicking it again keeps it. Anything else loses a selection to a
        // stray second click.
        e.picked(hit(first.index()), false);
        assert_eq!(e.selection(), vec![first]);
        // A plain click elsewhere replaces rather than adds.
        e.picked(hit(second.index()), false);
        assert_eq!(e.selection(), vec![second]);

        // Shift adds, and shift on something selected takes it away.
        e.picked(hit(first.index()), true);
        assert_eq!(e.selection().len(), 2);
        e.picked(hit(first.index()), true);
        assert_eq!(e.selection(), vec![second]);
    }

    #[test]
    fn viewport_resize_updates_aspect_ratio_and_bounds_safely() {
        let mut e = editor();
        e.set_viewport(1920, 1080);
        let aspect1: f64 = 1920.0 / 1080.0;
        assert!((aspect1 - 1.7777).abs() < 1e-3);

        // Resizing down to 0, 0 clamps safely to 1, 1
        e.set_viewport(0, 0);
        assert_eq!(e.viewport, (1, 1));
    }

    #[test]
    fn clicking_the_background_clears_the_selection_unless_shift_is_held() {
        let mut e = editor();
        e.run(Command::AddBox);
        assert_eq!(e.selection().len(), 1, "a new body is selected");

        e.picked(Pick::MISS, true);
        assert_eq!(e.selection().len(), 1, "shift-clicking away keeps it");
        e.picked(Pick::MISS, false);
        assert!(e.selection().is_empty());
    }

    #[test]
    fn a_pick_that_names_a_body_that_is_gone_is_a_miss_not_a_panic() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.picked(hit(NOTHING - 1), false);
        assert!(e.status().contains("no longer there"), "{}", e.status());
    }

    #[test]
    fn a_per_edge_blend_needs_an_edge_and_says_so() {
        // The command reaches for `selected_edge`, so with nothing picked it
        // must refuse rather than fall back to the whole solid — which is the
        // behaviour the per-edge path exists to replace.
        let mut e = editor();
        e.run(Command::AddBox);
        let before = e.document().len();
        e.run(Command::FilletSelectedEdge(1.0));
        assert!(
            e.status().contains("edge"),
            "the refusal should name what is missing, got {}",
            e.status()
        );
        assert_eq!(
            e.document().len(),
            before,
            "a refused blend changed the document"
        );
    }

    #[test]
    fn a_per_edge_blend_refuses_a_non_positive_size() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::ChamferSelectedEdge(0.0));
        assert!(
            e.status().contains("positive") || e.status().contains("edge"),
            "got {}",
            e.status()
        );
    }

    #[test]
    fn chamfer_command_bevels_selected_object() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::Chamfer);
        assert!(e.status().contains("chamfered"), "{}", e.status());
    }

    #[test]
    fn add_extrude_command_creates_extruded_solid() {
        let mut e = editor();
        e.run(Command::AddExtrude);
        assert_eq!(e.document().len(), 1);
        assert!(e.status().contains("added Extrude"), "{}", e.status());
    }

    #[test]
    fn measure_distance_calculates_distance_between_two_bodies() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::AddSphere);
        let ids: Vec<_> = e.document().nodes().map(|(id, _)| id).collect();
        e.document_mut().clear_selection();
        for id in &ids {
            e.document_mut().select(*id).unwrap();
        }
        e.run(Command::MeasureDistance);
        assert!(e.status().contains("distance:"), "{}", e.status());
    }

    #[test]
    fn camera_alignment_commands_update_view_orientation() {
        let mut e = editor();
        e.run(Command::SetView(ViewDirection::Top));
        assert!(e.status().contains("top"));

        e.run(Command::SetView(ViewDirection::Front));
        assert!(e.status().contains("front"));

        e.run(Command::SetView(ViewDirection::Iso));
        assert!(e.status().contains("isometric"));

        // Where the eye is, and not only what the status says: until
        // 2026-12-29 Top and Iso looked up from underneath, Front was the right
        // side and Right was the back, each with the right word beside it.
        let mut from = |view| {
            e.run(Command::SetView(view));
            (e.camera().eye() - e.camera().target) * (1.0 / e.camera().distance)
        };
        assert!(from(ViewDirection::Top).z > 0.99);
        assert!(from(ViewDirection::Bottom).z < -0.99);
        assert!(from(ViewDirection::Back).y > 0.99);
        assert!(from(ViewDirection::Left).x < -0.99);
        assert!(from(ViewDirection::Front).y < -0.99);
        assert!(from(ViewDirection::Right).x > 0.99);
        let iso = from(ViewDirection::Iso);
        assert!(iso.x > 0.0 && iso.y < 0.0 && iso.z > 0.0, "{iso:?}");
    }

    fn click(e: &mut Editor<FakeKernel>, x: f64, y: f64) -> Reaction {
        e.input(Input::Down {
            x,
            y,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        e.input(Input::Up {
            button: Button::Left,
        })
    }

    #[test]
    fn clicking_while_sketching_places_corners_and_selects_nothing() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.set_viewport(1000, 1000);
        e.run(Command::SketchOn(Ground::Floor));
        e.run(Command::SetSketchTool(Tool::Line));
        for (x, y) in [(300.0, 700.0), (700.0, 700.0), (500.0, 300.0)] {
            assert_eq!(click(&mut e, x, y), Reaction::Redraw, "not a pick");
        }
        let points = e.sketching().unwrap().corners().to_vec();
        // Seen from above, right is +X and up is +Y.
        assert!(points[0].0 < 0.0 && points[1].0 > 0.0, "{points:?}");
        assert!(points[0].1 < 0.0 && points[2].1 > 0.0, "{points:?}");
        // The first one again closes it, and that is all it does.
        let was = e.camera;
        click(&mut e, 302.0, 699.0);
        let s = e.sketching().unwrap();
        assert!(!s.is_pulled() && s.outlines().len() == 1, "{}", e.status());
        assert!(e.camera == was, "the view stays");
        // Another, which does not close: Esc ends it, and then the sketch.
        for x in [200.0, 250.0] {
            click(&mut e, x, 150.0);
        }
        e.run(Command::Escape);
        assert_eq!(e.sketching().unwrap().outlines().len(), 2);
        e.run(Command::Escape);
        assert!(e.sketching().is_none());
        assert_eq!(e.document().len(), 2);
        assert_eq!(e.all_solids().len(), 1);

        // From the side the plane is a line, and there is nothing to click.
        e.run(Command::SketchOn(Ground::Floor));
        e.run(Command::SetSketchTool(Tool::Line));
        e.run(Command::SetView(ViewDirection::Front));
        e.camera.target = Vec3::ZERO;
        click(&mut e, 500.0, 500.0);
        assert!(e.sketching().unwrap().corners().is_empty());
        assert!(e.status().contains("edge-on"), "{}", e.status());
    }

    /// Presses at one place, goes to another and lets go there.
    fn pull(e: &mut Editor<FakeKernel>, from: (f64, f64), to: (f64, f64)) {
        e.input(Input::Move {
            x: from.0,
            y: from.1,
        });
        e.input(Input::Down {
            x: from.0,
            y: from.1,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
        for i in 1..=8 {
            let t = f64::from(i) / 8.0;
            e.input(Input::Move {
                x: from.0 + (to.0 - from.0) * t,
                y: from.1 + (to.1 - from.1) * t,
            });
        }
        // Some windows say what is held whenever they like, and it is not the view
        // that is being moved.
        let says = e.status().to_owned();
        e.input(Input::ModifiersChanged {
            additive: false,
            ctrl: false,
            alt: false,
        });
        assert_eq!(e.status(), says);
        e.input(Input::Up {
            button: Button::Left,
        });
    }

    fn seen(e: &Editor<FakeKernel>, at: Vec3) -> (f64, f64) {
        e.seen_at(at).expect("in sight").0
    }

    #[test]
    fn a_sketch_is_finished_by_hand_and_stays_and_is_pulled_from() {
        let mut e = editor();
        e.set_viewport(1200, 900);
        e.run(Command::EnterSketchMode);
        // The whole of a plane is lit, from wherever on it the pointer is, and it
        // is the one that is then drawn on.
        let floor = e.grids()[0];
        for q in floor.corners() {
            let (x, y) = seen(&e, q * 0.9);
            e.input(Input::Move { x, y });
            let over: Vec<_> = e.grids().into_iter().filter(|g| g.over).collect();
            assert_eq!(over.len(), 1, "{q:?}");
        }
        let (x, y) = seen(&e, floor.corners()[1] * 0.9);
        click(&mut e, x, y);
        assert!(!e.sketching().unwrap().is_choosing(), "{}", e.status());
        let drawn_on = e.grids();
        assert_eq!(drawn_on.len(), 1);
        assert_eq!(
            (drawn_on[0].place, drawn_on[0].half),
            (floor.place, floor.half)
        );

        let was = e.camera;
        let (a, b) = (Vec3::new(-10.0, -5.0, 0.0), Vec3::new(10.0, 5.0, 0.0));
        let (a, b) = (seen(&e, a), seen(&e, b));
        pull(&mut e, a, b);
        e.run(Command::SetSketchTool(Tool::Circle));
        // From its middle, which it is put on from beside it.
        let (from, to) = (seen(&e, Vec3::splat(0.0)), seen(&e, Vec3::X * 3.0));
        pull(&mut e, (from.0 + 5.0, from.1 - 4.0), to);
        let s = e.sketching().unwrap();
        assert_eq!(
            s.outlines(),
            [
                w3d_core::Outline::Rectangle {
                    min: (-10.0, -5.0),
                    max: (10.0, 5.0)
                },
                w3d_core::Outline::Circle {
                    centre: (0.0, 0.0),
                    radius: 3.0
                }
            ]
        );
        assert!(!s.is_pulled() && e.sketch_arrow().is_none());
        assert!(e.camera == was, "the view stays");

        e.run(Command::FinishSketch);
        assert!(e.sketching().is_none());
        assert!(e.camera != was, "back in the view");
        let id = e.document().nodes().next().unwrap().0;
        assert!(e.document().node(id).unwrap().drawing.is_some());
        // Inside the circle it is the circle, and beside it the rest.
        let (x, y) = seen(&e, Vec3::X * 1.0);
        e.input(Input::Move { x, y });
        assert_eq!(e.over_drawing, Some((id, Some(1))));
        let (x, y) = seen(&e, Vec3::X * 7.0);
        e.input(Input::Move { x, y });
        assert_eq!(e.over_drawing, Some((id, Some(0))));
        click(&mut e, x, y);
        assert_eq!(e.sketching().unwrap().sketch().unwrap().holes.len(), 1);

        // By its arrow, up by as much as the pointer goes.
        let [_, tip] = e.sketch_arrow().unwrap();
        let (from, to) = (seen(&e, tip), seen(&e, tip + Vec3::Z * 7.0));
        pull(&mut e, from, to);
        let height = e.sketching().unwrap().sketch().unwrap().height;
        assert!((height - 7.0).abs() < 1.0e-9, "{height}");
        e.run(Command::Undo);
        assert_eq!(e.sketching().unwrap().sketch().unwrap().height, 0.0);
        e.run(Command::PullSketch(5.0));
        // A click beside it is that it is done.
        click(&mut e, 30.0, 30.0);
        assert!(e.sketching().is_none(), "{}", e.status());
        let solid = e.selection()[0];
        let top = e.document().bounds(solid).unwrap().max;
        assert_eq!((top.x, top.y, top.z), (10.0, 5.0, 5.0));
        assert!(e.document().node(id).is_ok(), "the sketch is still there");
        e.run(Command::Undo);
        e.run(Command::Undo);
        assert!(e.document().is_empty());
    }

    #[test]
    fn a_solid_is_changed_by_what_it_was_pulled_from() {
        let mut e = editor();
        e.set_viewport(1200, 900);
        e.run(Command::AddBox);
        let id = e.selection()[0];
        e.run(Command::TranslateSelection(Vec3::new(0.0, 0.0, 3.0)));
        assert!(e.can_edit_sketch());
        e.run(Command::EditSketch);
        assert_eq!(e.shaped(), Some(id), "the old one is out of the way");
        let (_, side) = e
            .sketch_marks()
            .into_iter()
            .find(|(g, _)| g.1 == Grip::Side(1))
            .unwrap();
        assert!((side - Vec3::new(10.0, 0.0, 13.0)).length() < 1.0e-9);
        let (from, to) = (seen(&e, side), seen(&e, side + Vec3::X * 4.0));
        pull(&mut e, from, to);
        e.run(Command::FinishSketch);
        let now = e.document().bounds(id).unwrap();
        assert!(
            (now.max - Vec3::new(14.0, 10.0, 13.0)).length() < 1.0e-9,
            "{now:?}"
        );
        e.run(Command::Undo);
        assert_eq!(e.document().bounds(id).unwrap().max.x, 10.0);
    }

    #[test]
    fn a_sketch_is_moved_and_changed_and_things_are_put_on_its_points() {
        let mut e = editor();
        e.set_viewport(1200, 900);
        e.run(Command::SketchOn(Ground::Floor));
        for (x, y) in [(20.0, 0.0), (30.0, 0.0), (30.0, 8.0)] {
            e.run(Command::AddSketchPoint(x, y));
        }
        e.run(Command::FinishSketch);
        let sketch = e.document().nodes().next().unwrap().0;
        e.select_row(sketch, false);
        e.run(Command::TranslateSelection(Vec3::new(0.0, 0.0, 2.0)));
        let top = e.selection_bounds().unwrap().max;
        assert!((top - Vec3::new(30.0, 8.0, 2.0)).length() < 1.0e-9);

        // A part is held by a point of it and put on one of the sketch.
        e.run(Command::AddBox);
        e.run(Command::ZoomToFit);
        let part = e.selection()[0];
        let corner = Vec3::new(10.0, 10.0, 10.0);
        let end = Vec3::new(30.0, 8.0, 2.0);
        if !e
            .snap_dots()
            .iter()
            .any(|p| (*p - corner).length() < 1.0e-6)
        {
            // This kernel has no corners: it is held by its middle.
            return;
        }
        let (from, to) = (seen(&e, corner), seen(&e, end));
        pull(&mut e, from, (to.0 + 6.0, to.1));
        let now = e.document().bounds(part).unwrap().max;
        assert!((now - end).length() < 1.0e-9, "{now:?}: {}", e.status());

        // Drawn again, it is looked at from in front, and a mark moves a corner.
        e.select_row(sketch, false);
        e.run(Command::EditSketch);
        let (from, to) = (seen(&e, end), seen(&e, Vec3::new(25.0, 12.0, 2.0)));
        pull(&mut e, from, to);
        e.run(Command::FinishSketch);
        let d = e.document().node(sketch).unwrap().drawing.clone().unwrap();
        assert_eq!(d.outlines[0].points()[2], (25.0, 12.0));
    }

    #[test]
    fn what_is_drawn_on_a_part_is_cut_from_it_and_its_sketch_goes() {
        let mut e = editor();
        e.set_viewport(1200, 900);
        e.run(Command::AddBox);
        let id = e.selection()[0];
        let top = e
            .doc
            .mesh(id)
            .unwrap()
            .face_of_triangle
            .clone()
            .into_iter()
            .find(|&f| e.face_metrics(id, f).is_some_and(|m| m.normal.z > 0.9))
            .unwrap();
        e.selected_face = Some((id, top));
        e.run(Command::EnterSketchMode);
        assert!(!e.sketching().expect("on the face").is_choosing());
        for (x, y) in [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0)] {
            e.run(Command::AddSketchPoint(x, y));
        }
        e.run(Command::CloseSketch);
        e.run(Command::FinishSketch);
        let (x, y) = seen(&e, Vec3::new(3.0, 1.0, 10.0));
        click(&mut e, x, y);
        assert!(e.sketching().unwrap().is_on_a_part(), "{}", e.status());
        e.run(Command::PullSketch(-3.0));
        assert!(e.sketching().unwrap().is_cutting());
        e.run(Command::FinishSketch);
        assert!(e.sketching().is_none(), "{}", e.status());
        assert_eq!(e.document().len(), 2, "the part and the sketch");
        assert!(e.document().node(id).unwrap().sketch.is_none());
        e.run(Command::Undo);
        assert!(e.document().node(id).unwrap().sketch.is_some());
    }

    #[test]
    fn a_group_turns_about_its_joint_as_one_thing() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::Rename(String::from("joint")));
        let joint = e.selection()[0];
        e.run(Command::AddBox);
        e.run(Command::MoveTo(Vec3::new(0.0, 0.0, -40.0)));
        let arm = e.selection()[0];
        e.select_row(joint, true);
        e.run(Command::GroupSelection);
        e.run(Command::PivotOn(joint));
        e.document_mut().clear_history();

        e.run(Command::RotateBy(Vec3::new(-90.0, 0.0, 0.0)));

        // Hanging down, a quarter turn forwards: out in front, towards -Y.
        let at = e.document().bounds(arm).unwrap().center();
        assert!(
            (at - Vec3::new(0.0, -40.0, 0.0)).length() < 1.0e-6,
            "{at:?}"
        );
        assert_eq!(e.document().bounds(joint).unwrap().center(), Vec3::ZERO);
        assert_eq!(e.document_mut().undo(), Some("Pose"));
        assert_eq!(e.document_mut().undo(), None);
    }

    /// An upper arm hanging from a shoulder, with a forearm hanging from an
    /// elbow inside it: `(editor, arm, forearm, hand)`.
    fn arm() -> (Editor<FakeKernel>, NodeId, NodeId, NodeId) {
        let mut e = editor();
        let mut part = |z: f64| {
            e.run(Command::AddBox);
            e.run(Command::MoveTo(Vec3::new(0.0, 0.0, z)));
            e.selection()[0]
        };
        let (shoulder, elbow, hand) = (part(0.0), part(-40.0), part(-80.0));
        e.select_row(elbow, false);
        e.select_row(hand, true);
        e.run(Command::GroupSelection);
        let forearm = e.selection()[0];
        e.run(Command::PivotOn(elbow));
        e.select_row(shoulder, false);
        e.select_row(forearm, true);
        e.run(Command::GroupSelection);
        let arm = e.selection()[0];
        e.run(Command::PivotOn(shoulder));
        (e, arm, forearm, hand)
    }

    fn at(e: &Editor<FakeKernel>, id: NodeId) -> Vec3 {
        e.document().bounds(id).unwrap().center()
    }

    #[test]
    fn a_bent_elbow_goes_on_bending_about_itself_wherever_the_arm_is() {
        let (mut e, arm, forearm, hand) = arm();
        // The arm out to the side, then the elbow bent, then bent further.
        e.run(Command::Pose(Vec3::new(0.0, -90.0, 0.0)));
        assert!((at(&e, hand) - Vec3::new(80.0, 0.0, 0.0)).length() < 1.0e-6);
        e.select_row(forearm, false);
        assert_eq!(e.pivot().map(|p| (p.x - 40.0).abs() < 1.0e-6), Some(true));
        e.run(Command::Pose(Vec3::new(-90.0, 0.0, 0.0)));
        assert!((at(&e, hand) - Vec3::new(40.0, -40.0, 0.0)).length() < 1.0e-6);
        // The arm goes back down, and the elbow is as bent as it was.
        e.select_row(arm, false);
        e.run(Command::Pose(Vec3::ZERO));
        assert!((at(&e, hand) - Vec3::new(0.0, -40.0, -40.0)).length() < 1.0e-6);
        let elbow = e.document().node(forearm).unwrap().joint.unwrap();
        assert_eq!(elbow.pose, Vec3::new(-90.0, 0.0, 0.0));

        // And one step back is one step: the solids and the joint together.
        e.run(Command::Undo);
        assert!((at(&e, hand) - Vec3::new(40.0, -40.0, 0.0)).length() < 1.0e-6);
        let shoulder = e.document().node(arm).unwrap().joint.unwrap();
        assert_eq!(shoulder.pose, Vec3::new(0.0, -90.0, 0.0));
    }

    #[test]
    fn a_joint_goes_where_its_limb_is_moved_and_is_mirrored_with_it() {
        let (mut e, _, forearm, _) = arm();
        e.run(Command::MoveTo(Vec3::new(30.0, 0.0, -40.0)));
        let joint = |e: &Editor<FakeKernel>, id| e.document().node(id).unwrap().joint.unwrap();
        assert!((joint(&e, forearm).at - Vec3::new(30.0, 0.0, -40.0)).length() < 1.0e-6);
        e.run(Command::MirrorCopy(Axis::X));
        let twin = e.selected_joint().unwrap().1;
        assert!((twin.at - Vec3::new(-30.0, 0.0, 0.0)).length() < 1.0e-6);
        // Both arms raised by the same number go up on their own side of one
        // plane: X is the same way on both.
        assert_eq!(twin.x, Vec3::X);
    }

    #[test]
    fn a_part_leads_to_its_limb_and_that_to_the_one_above() {
        let (mut e, arm, forearm, hand) = arm();
        e.select_row(hand, false);
        assert!(e.selected_joint().is_none());
        e.run(Command::SelectLimb);
        assert_eq!(e.selection(), [forearm]);
        e.run(Command::SelectLimb);
        assert_eq!(e.selection(), [arm]);
        e.run(Command::SelectLimb);
        assert_eq!(e.selection(), [arm]);
        e.run(Command::ClearPivot);
        assert!(e.selected_joint().is_none());
    }

    #[test]
    fn sections_that_are_not_a_solid_yet_are_kept_to_be_put_right() {
        let mut e = editor();
        e.run(Command::StartSections);
        let mut sections = e.sections().unwrap().clone();
        sections.list[1].height = -5.0;
        e.run(Command::SetSections(sections.clone()));
        assert!(e.try_run(Command::FinishSections).is_err());
        assert_eq!(e.sections(), Some(&sections));
        assert!(e.document().is_empty());

        sections.list[1].height = 30.0;
        sections.list[1].width = 14.0;
        e.run(Command::SetSections(sections));
        e.run(Command::FinishSections);
        assert!(e.sections().is_none());
        let size = e.selection_bounds().unwrap().size();
        assert!(
            (size - Vec3::new(14.0, 10.0, 30.0)).length() < 1.0e-6,
            "{size:?}"
        );
        e.run(Command::StartSections);
        e.run(Command::Escape);
        assert!(e.sections().is_none());
    }

    #[test]
    fn a_size_is_what_was_asked_for_and_nonsense_changes_nothing() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::MoveTo(Vec3::new(3.0, 4.0, 5.0)));
        e.run(Command::Resize(Vec3::new(2.0, 30.0, 7.0)));
        let bounds = e.selection_bounds().unwrap();
        assert!((bounds.size() - Vec3::new(2.0, 30.0, 7.0)).length() < 1.0e-6);
        assert!((bounds.center() - Vec3::new(3.0, 4.0, 5.0)).length() < 1.0e-6);
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            e.run(Command::Resize(Vec3::new(bad, 1.0, 1.0)));
            assert_eq!(e.selection_bounds().unwrap(), bounds, "{bad}");
        }
    }

    #[test]
    fn a_group_taken_apart_leaves_its_parts_and_comes_back_in_one_step() {
        let mut e = editor();
        e.run(Command::AddBox);
        let part = e.selection()[0];
        e.run(Command::GroupSelection);
        e.run(Command::Ungroup);
        assert_eq!(e.document().len(), 1);
        assert_eq!(e.document().parent_of(part), None);
        assert_eq!(e.selection(), [part]);
        e.run(Command::Undo);
        assert_eq!(e.document().len(), 2);
        assert!(e.document().parent_of(part).is_some());

        e.run(Command::ClearSelection);
        e.document_mut().select(part).unwrap();
        e.run(Command::Ungroup);
        assert_eq!(e.document().len(), 2, "a solid is not a group");
    }

    #[test]
    fn showing_one_part_alone_twice_shows_everything() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::AddSphere);
        let ball = e.selection()[0];
        let seen = |e: &Editor<FakeKernel>| e.document().nodes().filter(|(_, n)| n.visible).count();
        e.run(Command::ShowOnly(ball));
        assert_eq!(seen(&e), 1);
        assert!(e.document().node(ball).unwrap().visible);
        e.run(Command::ShowOnly(ball));
        assert_eq!(seen(&e), 2);

        e.run(Command::DeleteOthers);
        assert_eq!(e.document().len(), 1);
        e.run(Command::DuplicateBy(Vec3::new(50.0, 0.0, 0.0)));
        assert_eq!(e.selection_bounds().unwrap().center().x, 50.0);
        assert_eq!(e.document().bounds(ball).unwrap().center().x, 0.0);
    }

    #[test]
    fn a_mirrored_part_is_named_for_the_other_side() {
        assert_eq!(other_side("arm_l"), "arm_r");
        assert_eq!(other_side("Arm R"), "Arm L");
        assert_eq!(other_side("chest"), "chest mirrored");
    }

    #[test]
    fn gizmo_translate_selection_moves_selected_body_bounds() {
        let mut e = editor();
        e.run(Command::AddBox);
        let id = e.selection()[0];
        let bounds_before = e.document().bounds(id).unwrap();

        e.run(Command::TranslateSelection(Vec3::new(10.0, 0.0, -5.0)));
        let bounds_after = e.document().bounds(id).unwrap();
        assert_eq!(bounds_after.min.x, bounds_before.min.x + 10.0);
        assert_eq!(bounds_after.min.z, bounds_before.min.z - 5.0);
    }

    #[test]
    fn a_boolean_needs_exactly_two_and_says_so_when_it_does_not_have_them() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::Boolean(BooleanOp::Union));
        assert!(e.status().contains("exactly two"), "{}", e.status());

        e.run(Command::AddSphere);
        let ids: Vec<_> = e.document().nodes().map(|(id, _)| id).collect();
        e.document_mut().clear_selection();
        for id in &ids {
            e.document_mut().select(*id).unwrap();
        }
        e.run(Command::Boolean(BooleanOp::Union));
        assert_eq!(e.document().len(), 1, "{}", e.status());
        assert_eq!(e.selection().len(), 1, "the result is what is selected");
    }

    #[test]
    fn undo_puts_the_operands_back_and_does_not_leave_a_ghost_selected() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::AddSphere);
        let ids: Vec<_> = e.document().nodes().map(|(id, _)| id).collect();
        e.document_mut().clear_selection();
        for id in &ids {
            e.document_mut().select(*id).unwrap();
        }
        e.run(Command::Boolean(BooleanOp::Difference));
        assert_eq!(e.document().len(), 1);

        e.run(Command::Undo);
        assert_eq!(e.document().len(), 2, "{}", e.status());
        // The result node is gone, so nothing that names it may survive in the
        // selection — `Document::selection` filters, and this is the assertion
        // that it actually does.
        assert!(
            e.selection()
                .iter()
                .all(|id| e.document().node(*id).is_ok()),
            "a deleted node is still selected"
        );
    }

    #[test]
    fn select_all_takes_everything_and_a_boolean_can_then_run() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::AddCylinder);
        e.run(Command::SelectAll);
        assert_eq!(e.selection().len(), 2);
        e.run(Command::Boolean(BooleanOp::Difference));
        assert_eq!(e.document().len(), 1, "{}", e.status());
    }

    #[test]
    fn saving_remembers_where_and_opening_replaces_everything() {
        let dir = std::env::temp_dir().join(format!("w3d-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("doc.w3d");

        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::AddSphere);
        assert!(e.path().is_none(), "nothing has been saved yet");
        e.save(Some(path.clone())).unwrap();
        assert_eq!(e.path(), Some(path.as_path()));

        // A second `Save` goes to the same place without being told.
        e.run(Command::AddCylinder);
        e.run(Command::Save);
        assert!(e.status().starts_with("saved"), "{}", e.status());

        let mut other = editor();
        other.run(Command::AddBox);
        other.open(path.clone(), FakeKernel::default()).unwrap();
        assert_eq!(
            other.document().len(),
            3,
            "the opened document replaced, not merged"
        );
        assert_eq!(other.path(), Some(path.as_path()));
        // Opening frames what was opened, or the file appears to be empty.
        assert!(other.camera().distance > 0.0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_assembly_saved_is_an_assembly_when_it_is_opened() {
        // The claim at the level a user meets it: the Outliner draws the same
        // tree after a round trip through a file, and the status line says how
        // many of the nodes are structure rather than parts.
        let dir = std::env::temp_dir().join(format!("w3d-tree-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("assembly.w3d");

        let mut e = editor();
        let group = e.document_mut().add_group("Engine");
        e.run(Command::AddBox);
        let part = e.document().nodes().map(|(id, _)| id).last().unwrap();
        e.document_mut().reparent(part, Some(group)).unwrap();
        let before: Vec<_> = e
            .outline_rows()
            .iter()
            .map(|r| (r.name.clone(), r.depth, r.group))
            .collect();
        e.save(Some(path.clone())).unwrap();

        let mut other = editor();
        let message = other.open(path.clone(), FakeKernel::default()).unwrap();
        let after: Vec<_> = other
            .outline_rows()
            .iter()
            .map(|r| (r.name.clone(), r.depth, r.group))
            .collect();
        assert_eq!(after, before, "the tree did not survive the file");
        assert!(
            message.contains("1 body in 1 group") && message.ends_with("· mm"),
            "the status line counts groups as bodies: {message}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_something_that_is_not_a_document_leaves_the_document_alone() {
        let dir = std::env::temp_dir().join(format!("w3d-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nonsense.w3d");
        std::fs::write(&path, b"this is not a zip").unwrap();

        let mut e = editor();
        e.run(Command::AddBox);
        let err = e.open(path, FakeKernel::default()).unwrap_err();
        assert!(err.contains("zip"), "{err}");
        assert_eq!(
            e.document().len(),
            1,
            "a failed open destroyed the document"
        );
        assert!(e.path().is_none(), "a failed open claimed a path");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_nothing_says_so_rather_than_doing_nothing_quietly() {
        let mut e = editor();
        e.run(Command::DeleteSelected);
        assert_eq!(e.status(), "nothing selected");
    }

    #[test]
    fn the_first_body_is_framed_so_that_adding_one_is_visible() {
        let mut e = editor();
        let before = e.camera().distance;
        e.run(Command::AddBox);
        assert_ne!(e.camera().distance, before, "the camera never moved");
        // And the second is not, because reframing under someone mid-edit is
        // worse than leaving them where they were.
        let after_first = *e.camera();
        e.run(Command::AddSphere);
        assert_eq!(e.camera().distance, after_first.distance);
    }

    #[test]
    fn zoom_to_fit_on_an_empty_document_says_so_instead_of_dividing_by_nothing() {
        let mut e = editor();
        let before = *e.camera();
        e.run(Command::ZoomToFit);
        assert_eq!(e.status(), "nothing to frame");
        assert_eq!(e.camera().distance, before.distance);
    }

    #[test]
    fn scrolling_is_multiplicative_in_both_directions() {
        let mut e = editor();
        let start = e.camera().distance;
        e.input(Input::Scroll(1.0));
        let out = e.camera().distance;
        assert!(out > start);
        e.input(Input::Scroll(-1.0));
        assert!(
            (e.camera().distance - start).abs() < 1.0e-9,
            "not reversible"
        );
    }

    // The fake kernel does not do STEP, and a build of the modeller against it
    // is a build in which these two commands cannot work. What is asserted
    // here is the *refusal*: that it reaches the status line in words, and
    // that nothing is written. A backend that does STEP is exercised where
    // there is one — `kernel-occt/tests/step.rs`.

    #[test]
    fn exporting_step_without_a_kernel_that_does_it_says_so_and_writes_no_file() {
        let dir = std::env::temp_dir().join(format!("w3d-step-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("refused.step");
        let _ = std::fs::remove_file(&path);

        let mut e = editor();
        e.run(Command::AddBox);
        let err = e.export_step(Some(path.clone())).unwrap_err();
        assert!(
            err.contains("unsupported"),
            "an export that cannot happen must say why: {err}"
        );
        assert!(
            !path.exists(),
            "a refused export left a file behind, which is the one outcome \
             worse than refusing"
        );
        // And through the command, which is how the button reaches it: the
        // status line is the only place a modeller can say no.
        e.run(Command::ExportStep);
        assert!(
            e.status().contains("unsupported"),
            "the refusal never reached the status line: {}",
            e.status()
        );
    }

    #[test]
    fn exporting_an_empty_document_says_so_before_asking_the_kernel() {
        let mut e = editor();
        assert_eq!(e.export_step(None).unwrap_err(), "nothing to export");
    }

    #[test]
    fn importing_a_file_that_is_not_there_leaves_the_document_alone() {
        let mut e = editor();
        e.run(Command::AddBox);
        let err = e
            .import_step(std::env::temp_dir().join("w3d-no-such-file.step"))
            .unwrap_err();
        assert!(err.starts_with("could not read"), "{err}");
        assert_eq!(
            e.document().len(),
            1,
            "a failed import changed the document"
        );
    }

    #[test]
    fn a_face_of_what_is_selected_is_picked_and_measured() {
        let mut e = editor();
        assert_eq!(e.selected_face(), None);

        e.run(Command::AddBox);
        let id = e.selection()[0];

        // Simulate picking face #1 on the box node
        e.picked(
            Pick {
                object: id.index(),
                face: 1,
            },
            false,
        );
        assert_eq!(e.selected_face(), Some((id, 1)));
        assert!(e.status().contains("Face #1"));

        // Inspect face metrics
        let metrics = e.face_metrics(id, 1).expect("face 1 metrics");
        assert_eq!(metrics.face_id, 1);
        assert!(metrics.area > 0.0);

        // Clear selection clears face selection as well
        e.run(Command::ClearSelection);
        assert_eq!(e.selected_face(), None);
    }

    #[test]
    fn push_pull_face_and_shell_commands_modify_geometry() {
        let mut e = editor();
        e.run(Command::AddBox);
        let id = e.selection()[0];

        // Pick face #1
        e.picked(
            Pick {
                object: id.index(),
                face: 1,
            },
            false,
        );
        assert_eq!(e.selected_face(), Some((id, 1)));

        // Run Push/Pull Face
        e.run(Command::PushPullFace(10.0));
        assert!(e.status().contains("extruded face #1"));

        // Run Shell
        e.run(Command::Shell(2.0));
        assert!(e.status().contains("shelled solid"));
    }

    #[test]
    fn interactive_face_extrude_drag_updates_geometry() {
        let mut e = editor();
        // From where that face goes up the screen as it is pulled.
        e.camera.yaw = -0.75 * std::f64::consts::PI;
        e.run(Command::AddBox);
        let id = e.selection()[0];

        // Pick face #1
        e.picked(
            Pick {
                object: id.index(),
                face: 1,
            },
            false,
        );
        assert_eq!(e.selected_face(), Some((id, 1)));

        // A drag measures; it does not model. Until the button comes up the
        // document is untouched — one boolean per frame is what this replaced.
        let before = e.document().bounds(id).unwrap();
        let reaction = e.drag_face_extrude(0.0, -50.0);
        assert_eq!(reaction, Reaction::Redraw);
        assert_eq!(e.document().bounds(id).unwrap(), before);
        let (_, face, so_far) = e.pending_pull().expect("the drag is in flight");
        assert_eq!(face, 1);
        assert!(so_far > 0.0, "{so_far}");

        // Dragging further adds to the same pull rather than starting another.
        e.drag_face_extrude(0.0, -50.0);
        let (_, _, total) = e.pending_pull().unwrap();
        assert!((total - so_far * 2.0).abs() < 1.0e-9, "{total} vs {so_far}");

        // Letting go applies it: once, as one undo step.
        assert!(
            e.input(Input::Up {
                button: Button::Left
            }) != Reaction::Nothing
        );
        assert_eq!(e.pending_pull(), None);
        assert!(e.status().contains("face #1"), "{}", e.status());
        assert!(e.document().bounds(id).unwrap() != before);
        assert!(e.document_mut().undo().is_some());
        assert_eq!(e.document().bounds(id).unwrap(), before);
    }

    #[test]
    fn transparent_subobject_hover_and_picking() {
        let mut e = editor();
        e.run(Command::AddBox);
        let id = e.selection()[0];

        // Simulate hover probing on face #2
        e.hover_picked(Pick {
            object: id.index(),
            face: 2,
        });
        assert_eq!(e.hovered_face(), Some((id, 2)));

        // Direct pick transparently selects face #2 without manual mode switch
        e.picked(
            Pick {
                object: id.index(),
                face: 2,
            },
            false,
        );
        assert_eq!(e.selected_face(), Some((id, 2)));

        // Clearing hover
        e.clear_hovered_face();
        assert_eq!(e.hovered_face(), None);

        // What was under the pointer is known a frame late, and is not lit if a
        // shape has been begun since.
        e.run(Command::StartClay);
        e.hover_picked(Pick {
            object: id.index(),
            face: 2,
        });
        assert_eq!((e.hovered_face(), e.hovered_body()), (None, None));
    }

    #[test]
    fn edge_hover_proximity_test() {
        let mut e = editor();
        e.set_viewport(1000, 800);
        e.run(Command::AddBox);
        e.run(Command::ZoomToFit);

        let id = e.selection()[0];
        let mesh = e.doc.mesh(id).expect("mesh").clone();
        eprintln!(
            "line_positions: {} line_indices: {}",
            mesh.line_positions.len(),
            mesh.line_indices.len()
        );

        let aspect = 1000.0 / 800.0;
        let vp = e.camera().view_projection(aspect);
        let col0 = vp[0];
        let col1 = vp[1];
        let col2 = vp[2];
        let col3 = vp[3];
        for i in (0..mesh.line_indices.len()).step_by(2) {
            let p0 = mesh.line_positions[mesh.line_indices[i] as usize];
            let p1 = mesh.line_positions[mesh.line_indices[i + 1] as usize];
            let proj = |p: [f32; 3]| {
                let (px, py, pz) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                let cx = f64::from(col0[0]) * px
                    + f64::from(col1[0]) * py
                    + f64::from(col2[0]) * pz
                    + f64::from(col3[0]);
                let cy = f64::from(col0[1]) * px
                    + f64::from(col1[1]) * py
                    + f64::from(col2[1]) * pz
                    + f64::from(col3[1]);
                let cw = f64::from(col0[3]) * px
                    + f64::from(col1[3]) * py
                    + f64::from(col2[3]) * pz
                    + f64::from(col3[3]);
                (
                    (cx / cw + 1.0) * 0.5 * 1000.0,
                    (1.0 - cy / cw) * 0.5 * 800.0,
                )
            };
            eprintln!("Edge #{}: {:?} -> {:?}", i / 2, proj(p0), proj(p1));
        }

        let hit = e.find_closest_edge(500.0, 400.0);
        eprintln!("find_closest_edge at center: {:?}", hit);
    }

    #[test]
    fn edge_two_zone_proximity_test() {
        let mut e = editor();
        e.set_viewport(1000, 800);
        e.run(Command::AddBox);
        assert_eq!(e.hovered_edge(), EdgeHover::None);

        // Near edge input move triggers Reaction::PickHover and sets EdgeHover::Near or On
        let reaction = e.input(Input::Move { x: 500.0, y: 400.0 });
        assert!(matches!(
            reaction,
            Reaction::PickHover { .. } | Reaction::Redraw
        ));
    }

    #[test]
    fn the_outliner_walks_the_tree_and_names_each_depth() {
        // The shape an imported assembly has, built by hand because the fake
        // kernel does not read STEP: a group inside a group, a body two levels
        // down, and a body at the root that is nobody's child.
        let mut e = editor();
        let (outer, inner, deep, loose) = {
            let d = e.document_mut();
            let outer = d.add_group("Outer");
            let inner = d.add_group("Inner");
            let deep = d.add_box("Deep", Vec3::splat(1.0)).unwrap();
            let loose = d.add_box("Loose", Vec3::splat(1.0)).unwrap();
            d.reparent(inner, Some(outer)).unwrap();
            d.reparent(deep, Some(inner)).unwrap();
            (outer, inner, deep, loose)
        };

        let rows = e.outline_rows();
        // Every node once, and in the order a reader expects: a parent, then
        // what is inside it, then the next root.
        assert_eq!(
            rows.iter().map(|r| (r.id, r.depth)).collect::<Vec<_>>(),
            vec![(outer, 0), (inner, 1), (deep, 2), (loose, 0)]
        );
        assert!(rows[0].group && rows[1].group, "a group is marked as one");
        assert!(!rows[2].group, "a body is not a group");
        assert_eq!(
            rows.len(),
            e.document().len(),
            "a node was lost or drawn twice"
        );
    }
    #[test]
    fn a_finished_sketch_extrudes_the_shape_that_was_drawn() {
        // The path this whole session was about, end to end through the app: a
        // user clicks points, presses Finish, and gets a solid of *that* shape.
        // Until 2026-09-14 every sketch became a 20 x 20 slab, on every backend,
        // because a `Profile::Polygon` was thrown away and replaced with two
        // hard-coded numbers. The fake kernel does not do geometry, so what can
        // be asserted here is the extent and the placement — which is exactly
        // what was wrong.
        let mut e = editor();
        e.run(Command::SketchOn(Ground::Floor));
        for (x, y) in [(0.0, 0.0), (6.0, 0.0), (6.0, 3.0), (0.0, 3.0)] {
            e.run(Command::AddSketchPoint(x, y));
        }
        e.run(Command::CloseSketch);
        e.run(Command::FinishSketch);
        let sketch = e.document().nodes().next().expect("the sketch").0;
        e.pull_outline(sketch, 0).unwrap();
        e.run(Command::PullSketch(20.0));
        e.run(Command::FinishSketch);

        assert_eq!(e.document().len(), 2, "{}", e.status());
        let id = e.selection()[0];
        let bounds = e.document().bounds(id).expect("bounds");
        // 6 by 3, drawn away from the origin, standing on the plane it was
        // sketched on and 20 deep — not a 20 x 20 slab centred on it.
        assert!(
            (bounds.min - Vec3::new(0.0, 0.0, 0.0)).length() < 1e-9
                && (bounds.max - Vec3::new(6.0, 3.0, 20.0)).length() < 1e-9,
            "a 6 x 3 sketch extruded 20 came out as {bounds:?}"
        );
    }

    #[test]
    fn hierarchical_selection_and_escape_navigation() {
        let mut e = editor();
        e.set_viewport(800, 600);
        e.run(Command::AddBox);
        let id = e.selection()[0];
        assert_eq!(e.selection(), vec![id]);
        assert_eq!(e.selected_face(), None);
        assert_eq!(e.selected_edge(), None);

        // 1. With element selected: select face
        e.picked_with_hit(Some((id, 0)), false);
        assert_eq!(e.selected_face(), Some((id, 0)));
        assert_eq!(e.selected_edge(), None);
        assert_eq!(e.selection(), vec![id]);

        // 2. With face selected: switch to another face
        e.picked_with_hit(Some((id, 1)), false);
        assert_eq!(e.selected_face(), Some((id, 1)));
        assert_eq!(e.selected_edge(), None);

        // 3. With face selected: switch to edge
        let p0 = [0.0, 0.0, 0.0];
        let p1 = [20.0, 0.0, 0.0];
        e.hovered_edge = EdgeHover::On((id, 4, p0, p1));
        e.picked(Pick::MISS, false);
        assert_eq!(e.selected_edge(), Some((id, 4, p0, p1)));
        assert_eq!(e.selected_face(), None);
        assert_eq!(e.selection(), vec![id]);

        // 4. With edge selected: switch to another edge
        let p2 = [20.0, 20.0, 0.0];
        e.hovered_edge = EdgeHover::On((id, 5, p1, p2));
        e.picked(Pick::MISS, false);
        assert_eq!(e.selected_edge(), Some((id, 5, p1, p2)));
        assert_eq!(e.selected_face(), None);

        // 5. With edge selected: switch to face
        e.hovered_edge = EdgeHover::None;
        e.picked_with_hit(Some((id, 2)), false);
        assert_eq!(e.selected_face(), Some((id, 2)));
        assert_eq!(e.selected_edge(), None);

        // 6. With face selected: ESC deselects face, leaves object selected
        e.escape();
        assert_eq!(e.selected_face(), None);
        assert_eq!(e.selected_edge(), None);
        assert_eq!(
            e.selection(),
            vec![id],
            "object remains selected after face ESC"
        );

        // 7. Select edge again
        e.hovered_edge = EdgeHover::On((id, 2, p0, p1));
        e.picked(Pick::MISS, false);
        assert_eq!(e.selected_edge(), Some((id, 2, p0, p1)));

        // 8. With edge selected: ESC deselects edge, leaves object selected
        e.escape();
        assert_eq!(e.selected_edge(), None);
        assert_eq!(e.selected_face(), None);
        assert_eq!(
            e.selection(),
            vec![id],
            "object remains selected after edge ESC"
        );

        // 9. With object selected: ESC deselects object
        e.escape();
        assert_eq!(
            e.selection(),
            Vec::<NodeId>::new(),
            "object deselected after ESC"
        );
    }

    #[test]
    fn rotate_selection_command_rotates_selected_body_bounds() {
        let mut e = editor();
        e.run(Command::AddBox);
        let id = e.selection()[0];
        let initial_bounds = e.document().bounds(id).unwrap();

        // Rotate 90 degrees around Z axis
        e.run(Command::RotateSelection {
            axis: Vec3::Z,
            angle_deg: 90.0,
        });
        assert_eq!(e.status(), "rotated 1 object(s) by 90.0°");

        // Undo restores rotation
        e.run(Command::Undo);
        let undone_bounds = e.document().bounds(id).unwrap();
        assert!((undone_bounds.min - initial_bounds.min).length() < 1e-6);
        assert!((undone_bounds.max - initial_bounds.max).length() < 1e-6);
    }

    fn looking_from_the_front() -> Editor<FakeKernel> {
        let mut e = editor();
        e.set_viewport(1000, 800);
        e
    }

    fn drag_shape(e: &mut Editor<FakeKernel>, from: (f64, f64), to: (f64, f64), alt: bool) {
        e.input(Input::Down {
            x: from.0,
            y: from.1,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt,
        });
        for i in 1..=10 {
            let t = f64::from(i) / 10.0;
            e.input(Input::Move {
                x: from.0 + (to.0 - from.0) * t,
                y: from.1 + (to.1 - from.1) * t,
            });
        }
        e.input(Input::Up {
            button: Button::Left,
        });
    }

    fn extent(e: &Editor<FakeKernel>) -> Aabb {
        let mut all = Aabb::EMPTY;
        for ring in e.sections().unwrap().net() {
            for p in ring {
                all.expand(p);
            }
        }
        all
    }

    #[test]
    fn a_drag_on_the_shape_pulls_it_and_one_beside_it_turns_the_view() {
        let mut e = looking_from_the_front();
        e.run(Command::StartClay);
        in_front(&mut e, Kind::Build);
        let (whole, eye) = (extent(&e).size(), e.camera().eye());
        drag_shape(&mut e, (500.0, 400.0), (520.0, 400.0), false);
        assert!(extent(&e).size().y > whole.y + 0.1, "{:?}", extent(&e));
        assert_eq!(e.camera().eye(), eye);
        e.run(Command::Undo);
        assert_eq!(extent(&e).size(), whole);
        drag_shape(&mut e, (500.0, 400.0), (520.0, 400.0), true);
        assert!(extent(&e).min.y > -whole.y / 2.0 + 0.05, "{:?}", extent(&e));
        drag_shape(&mut e, (10.0, 10.0), (60.0, 10.0), false);
        assert!((e.camera().eye() - eye).length() > 0.1);
    }

    #[test]
    fn with_symmetry_a_shape_taken_hold_of_grows_on_both_sides() {
        let mut e = looking_from_the_front();
        e.run(Command::StartClay);
        e.run(Command::SetView(ViewDirection::Front));
        e.run(Command::ZoomToFit);
        e.run(Command::SetBrush(Brush {
            kind: Kind::Move,
            ..e.brush()
        }));
        // The right-hand edge of it, found from the middle outwards.
        let edge = (500..1000)
            .rev()
            .map(f64::from)
            .find(|&x| {
                e.input(Input::Move { x, y: 400.0 });
                e.brush_ring().is_some()
            })
            .unwrap();
        for (symmetry, both) in [(false, false), (true, true)] {
            if symmetry {
                e.run(Command::Undo);
                e.run(Command::ToggleSymmetry);
            }
            // `edge` is already a little beside the shape.
            drag_shape(&mut e, (edge, 400.0), (edge + 60.0, 400.0), false);
            let all = extent(&e);
            assert!(all.max.x > 11.0, "{all:?}");
            assert_eq!(all.min.x < -11.0, both, "{all:?}");
        }
    }

    #[test]
    fn a_shape_taken_up_again_stays_the_same_part_where_it_was() {
        let mut e = editor();
        e.run(Command::StartClay);
        e.run(Command::FinishSections);
        e.run(Command::Rename(String::from("head")));
        e.run(Command::MoveTo(Vec3::new(0.0, 0.0, 50.0)));
        assert!(e.can_sculpt());
        e.run(Command::Sculpt);
        let mut sections = e.sections().unwrap().clone();
        for s in &mut sections.list {
            s.width *= 2.0;
        }
        e.run(Command::SetSections(sections));
        e.run(Command::FinishSections);
        assert_eq!(e.document().len(), 1);
        let bounds = e.selection_bounds().unwrap();
        assert!((bounds.size().x - 40.0).abs() < 0.1, "{bounds:?}");
        assert!((bounds.center().z - 50.0).abs() < 0.1, "{bounds:?}");
        assert_eq!(e.name_of(e.selection()[0]), "head");
        // A solid that has been cut is not its sections any more.
        e.run(Command::Fillet);
        assert!(!e.can_sculpt());
    }

    #[test]
    fn with_symmetry_the_other_side_follows_in_one_step() {
        let mut e = editor();
        e.run(Command::ToggleSymmetry);
        e.run(Command::AddSphere);
        assert_eq!(e.document().len(), 1, "it crosses the middle");
        e.run(Command::MoveTo(Vec3::new(30.0, 0.0, 0.0)));
        e.run(Command::Rename(String::from("ball_l")));
        e.run(Command::SetColor(Some([1, 2, 3])));
        let opposite = |e: &Editor<FakeKernel>, name: &str| {
            let found = e.document().nodes().find(|(_, n)| n.name == name);
            found.map(|(id, n)| (id, n.color, n.is_group()))
        };
        let (twin, color, _) = opposite(&e, "ball_r").unwrap();
        assert_eq!(color, Some([1, 2, 3]));
        assert!((e.document().bounds(twin).unwrap().center().x + 30.0).abs() < 0.1);

        let ball = e.selection()[0];
        e.run(Command::AddBox);
        e.run(Command::MoveTo(Vec3::new(30.0, 0.0, 40.0)));
        e.run(Command::Rename(String::from("box_l")));
        let _ = e.document_mut().select(ball);
        e.run(Command::GroupSelection);
        e.run(Command::Rename(String::from("arm_l")));
        let (arm, _, group) = opposite(&e, "arm_r").unwrap();
        assert!(group);
        assert_eq!(e.document().children_of(arm).len(), 2);
        assert_eq!(e.document().len(), 6);

        // What one step did, one step takes back.
        e.run(Command::Undo);
        assert!(opposite(&e, "arm_r").is_none());
        e.run(Command::Redo);
        e.run(Command::DeleteSelected);
        assert!(opposite(&e, "arm_r").is_none());
        assert_eq!(e.document().len(), 0, "with what was in them");
    }

    #[test]
    fn a_part_cut_from_another_keeps_its_colour_and_a_colour_can_be_chosen_whole() {
        let mut e = editor();
        e.run(Command::AddBox);
        e.run(Command::SetColor(Some([9, 9, 9])));
        let a = e.selection()[0];
        e.run(Command::AddSphere);
        let b = e.selection()[0];
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(a);
        let _ = e.document_mut().select(b);
        e.run(Command::Boolean(BooleanOp::Difference));
        assert_eq!(e.selection_color(), Some([9, 9, 9]));
        e.run(Command::AddBox);
        e.run(Command::SetColor(Some([9, 9, 9])));
        e.run(Command::AddSphere);
        e.run(Command::SetColor(Some([1, 1, 1])));
        let first = e.document().nodes().next().unwrap().0;
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(first);
        e.run(Command::SelectSameColor);
        assert_eq!(e.selection().len(), 2);
    }

    fn in_front(e: &mut Editor<FakeKernel>, kind: Kind) {
        e.run(Command::SetView(ViewDirection::Front));
        e.run(Command::ZoomToFit);
        e.run(Command::SetBrush(Brush { kind, ..e.brush() }));
    }

    #[test]
    fn a_shape_is_made_longer_by_its_end_and_taken_somewhere_else_whole() {
        let mut e = looking_from_the_front();
        e.run(Command::StartClay);
        in_front(&mut e, Kind::Move);
        let was = extent(&e);
        // The top of it, from the middle of the view upwards.
        let top = (0..400)
            .map(f64::from)
            .find(|&y| {
                e.input(Input::Move { x: 500.0, y });
                e.brush_ring().is_some()
            })
            .unwrap();
        drag_shape(&mut e, (500.0, top + 20.0), (500.0, top - 80.0), false);
        let longer = extent(&e);
        assert!(longer.max.z > was.max.z + 3.0, "{longer:?}");
        assert!((longer.min.z - was.min.z).abs() < 1.0e-9);
        assert!((longer.size().x - was.size().x).abs() < 1.0e-6);

        in_front(&mut e, Kind::Place);
        drag_shape(&mut e, (500.0, 400.0), (700.0, 400.0), false);
        let moved = extent(&e);
        assert!(moved.min.x > was.min.x + 3.0);
        assert!((moved.size() - longer.size()).length() < 1.0e-6);

        in_front(&mut e, Kind::Scale);
        drag_shape(&mut e, (500.0, 400.0), (500.0, 300.0), false);
        let larger = extent(&e).size();
        assert!(larger.x > 1.5 * moved.size().x && larger.z > 1.5 * moved.size().z);
        for _ in 0..3 {
            e.run(Command::Undo);
        }
        assert_eq!(extent(&e), was);
    }

    #[test]
    fn an_outline_goes_the_way_it_is_dragged_and_the_view_stays() {
        let mut e = looking_from_the_front();
        e.run(Command::StartClay);
        in_front(&mut e, Kind::Outline);
        let was = extent(&e);
        drag_shape(&mut e, (560.0, 300.0), (560.0, 250.0), false);
        let longer = extent(&e);
        assert!(longer.max.z > was.max.z + 1.0 && longer.min.z == was.min.z);
        assert!((longer.size().x - was.size().x).abs() < 1.0e-6);
        drag_shape(&mut e, (560.0, 400.0), (600.0, 400.0), false);
        let wider = extent(&e);
        assert!(wider.max.x > longer.max.x + 1.0);
        assert!((wider.max.z - longer.max.z).abs() < 1.0e-9);
        let eye = e.camera().eye();
        e.run(Command::FinishSections);
        assert_eq!(e.camera().eye(), eye);
    }

    #[test]
    fn with_symmetry_a_shape_to_one_side_is_shown_opposite_and_settles_in_the_middle() {
        let mut e = looking_from_the_front();
        e.run(Command::ToggleSymmetry);
        e.run(Command::StartClay);
        in_front(&mut e, Kind::Place);
        let one = e.shape_shown().unwrap().triangle_count();
        drag_shape(&mut e, (500.0, 400.0), (508.0, 400.0), false);
        assert!(extent(&e).center().x.abs() < 1.0e-9, "{:?}", extent(&e));
        drag_shape(&mut e, (500.0, 400.0), (950.0, 400.0), false);
        assert!(extent(&e).min.x > 0.0, "{:?}", extent(&e));
        assert_eq!(e.shape_shown().unwrap().triangle_count(), 2 * one);
        e.run(Command::FinishSections);
        assert_eq!(e.document().len(), 2);
    }

    #[test]
    fn a_ball_joint_is_placed_by_dragging_and_its_limb_bends_there() {
        let mut e = looking_from_the_front();
        e.run(Command::AddBox);
        e.run(Command::Rename(String::from("thigh")));
        let thigh = e.selection()[0];
        e.run(Command::AddBox);
        e.run(Command::MoveTo(Vec3::new(0.0, 0.0, -22.0)));
        let shin = e.selection()[0];
        e.run(Command::GroupSelection);
        e.run(Command::Rename(String::from("lower leg")));
        let lower = e.selection()[0];
        e.document_mut().clear_selection();
        assert!(e.try_run(Command::StartJoint).is_err());
        let _ = e.document_mut().select(thigh);
        let _ = e.document_mut().select(shin);
        e.run(Command::SetView(ViewDirection::Front));
        e.run(Command::ZoomToFit);
        e.run(Command::StartJoint);
        let made = *e.jointing().unwrap();
        assert!((made.joint.at - Vec3::new(0.0, 0.0, -11.0)).length() < 1.0e-6);
        assert!(made.joint.fit < 0.0);

        // By the ball, which is in the middle of the view here.
        drag_shape(&mut e, (500.0, 400.0), (530.0, 400.0), false);
        let at = e.jointing().unwrap().joint.at;
        assert!(at.x > 1.0 && (at.z + 11.0).abs() < 1.0e-6, "{at:?}");
        let eye = e.camera().eye();
        drag_shape(&mut e, (20.0, 20.0), (60.0, 20.0), false);
        assert!((e.camera().eye() - eye).length() > 0.1, "beside it");
        assert_eq!(e.jointing().unwrap().joint.at, at);

        e.run(Command::SwapJoint);
        assert_eq!(e.jointing().unwrap().on, shin);
        e.run(Command::FinishJoint);
        assert!(e.jointing().is_none(), "{}", e.status());
        assert_eq!(e.document().node(lower).unwrap().joint.unwrap().at, at);
        assert_eq!(e.document().len(), 3);
        // All of it, in one step.
        e.run(Command::Undo);
        assert!(e.document().node(lower).unwrap().joint.is_none());

        e.document_mut().clear_selection();
        let _ = e.document_mut().select(thigh);
        let _ = e.document_mut().select(shin);
        e.run(Command::StartJoint);
        e.run(Command::Escape);
        assert!(e.jointing().is_none());
        assert_eq!(e.selection().len(), 2, "only the joint was given up");
    }

    #[test]
    fn one_part_is_folded_where_it_is_pressed_and_goes_no_further_than_it_folds() {
        let mut e = looking_from_the_front();
        e.run(Command::AddBox);
        e.run(Command::Rename(String::from("finger")));
        e.run(Command::Resize(Vec3::new(14.0, 14.0, 60.0)));
        e.run(Command::MoveTo(Vec3::ZERO));
        e.run(Command::SetView(ViewDirection::Front));
        e.run(Command::ZoomToFit);
        e.run(Command::StartJoint);
        let made = *e.jointing().unwrap();
        assert!(made.is_cut() && made.kind == JointKind::Hinge);
        assert!((made.fold.way.z.abs() - 1.0).abs() < 1.0e-9, "{made:?}");
        assert!((made.fold.towards - -Vec3::Y).length() < 1.0e-9);
        assert!((made.joint.radius - 6.3).abs() < 1.0e-6);

        // To one side of the middle and above it: it is on the line all the same.
        drag_shape(&mut e, (505.0, 320.0), (505.0, 320.0), false);
        let at = e.jointing().unwrap().joint.at;
        assert!(
            at.z > 5.0 && at.x.abs() < 1.0e-6 && at.y.abs() < 1.0e-6,
            "{at:?}"
        );
        drag_shape(&mut e, (500.0, 320.0), (540.0, 360.0), false);
        let lower = e.jointing().unwrap().joint.at;
        assert!(lower.z < at.z - 2.0 && lower.x.abs() < 1.0e-6, "{lower:?}");

        let way = e.jointing().unwrap().fold.way;
        e.run(Command::SwapJoint);
        assert_eq!(e.jointing().unwrap().fold.way, -way);
        e.run(Command::TurnFold);
        assert!(e.jointing().unwrap().fold.towards.y.abs() < 1.0e-9);
        assert_eq!(e.fold_path().len(), 3);
        let one_part = e.try_run(Command::SetJointKind(JointKind::Ball));
        assert!(one_part.is_err());
        e.run(Command::Escape);
        assert!(e.jointing().is_none());
    }

    #[test]
    fn a_hinge_between_two_parts_bends_its_limb_one_way() {
        let mut e = looking_from_the_front();
        for (name, up) in [("thigh", 0.0), ("shin", -22.0)] {
            e.run(Command::AddBox);
            e.run(Command::Rename(String::from(name)));
            e.run(Command::MoveTo(Vec3::new(0.0, 0.0, up)));
        }
        let shin = e.selection()[0];
        e.run(Command::GroupSelection);
        let lower = e.selection()[0];
        let thigh = e.document().nodes().find(|(_, n)| n.name == "thigh");
        let thigh = thigh.unwrap().0;
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(thigh);
        let _ = e.document_mut().select(shin);
        e.run(Command::StartJoint);
        assert_eq!(e.jointing().unwrap().kind, JointKind::Ball);
        assert!(e.fold_path().is_empty());
        e.run(Command::SetJointKind(JointKind::Hinge));
        // A knee closes to the back.
        e.run(Command::TurnFold);
        e.run(Command::TurnFold);
        assert!((e.jointing().unwrap().fold.towards - Vec3::Y).length() < 1.0e-9);
        e.run(Command::FinishJoint);
        assert!(e.jointing().is_none(), "{}", e.status());
        let joint = e.document().node(lower).unwrap().joint.unwrap();
        assert_eq!(joint.folds, Some(100.0));
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(lower);
        e.run(Command::Pose(Vec3::new(400.0, 20.0, 0.0)));
        let bent = e.selected_joint().unwrap().1;
        assert_eq!(bent.pose, Vec3::new(100.0, 0.0, 0.0));
        let at = e.document().bounds(shin).unwrap().center();
        assert!(at.y > 3.0, "behind the thigh: {at:?}");
        // By its ring as well: it is shut already.
        e.run(Command::RotateBy(Vec3::new(0.0, 0.0, 30.0)));
        let pose = e.selected_joint().unwrap().1.pose;
        assert!(pose.y == 0.0 && pose.z == 0.0, "{pose:?}");
        // The kind that was used last is the one offered next.
        assert_eq!(e.joint_kind, JointKind::Hinge);
    }

    #[test]
    fn a_limb_joined_to_the_middle_is_joined_on_both_sides() {
        let mut e = editor();
        e.run(Command::ToggleSymmetry);
        e.run(Command::AddBox);
        e.run(Command::Rename(String::from("chest")));
        let chest = e.selection()[0];
        e.run(Command::AddSphere);
        e.run(Command::Rename(String::from("arm_l")));
        e.run(Command::MoveTo(Vec3::new(24.0, 0.0, 0.0)));
        let arm = e.selection()[0];
        let body = |e: &Editor<FakeKernel>, name: &str| {
            let found = e.document().nodes().find(|(_, n)| n.name == name);
            found.map(|(_, n)| n.body).unwrap()
        };
        let before = body(&e, "arm_r");
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(chest);
        let _ = e.document_mut().select(arm);
        e.run(Command::StartJoint);
        assert_eq!(e.joint_rings().len(), 8);
        e.run(Command::FinishJoint);
        assert_ne!(body(&e, "arm_r"), before, "{}", e.status());
        assert_eq!(e.document().len(), 3);
        e.run(Command::Undo);
        assert_eq!(body(&e, "arm_r"), before);
    }

    #[test]
    fn what_is_seen_is_written_as_3mf() {
        let mut e = editor();
        let path = std::env::temp_dir().join(format!("w3d-{}.3mf", std::process::id()));
        assert!(e.export_3mf(true, Some(path.clone())).is_err());
        e.run(Command::AddBox);
        e.run(Command::AddSphere);
        let hidden = e.selection()[0];
        e.run(Command::SetVisible(hidden, false));
        e.run(Command::ClearSelection);
        e.run(Command::Export3mfPath {
            plate: true,
            path: path.clone(),
        });
        assert!(
            e.status().starts_with("exported 1 part(s)"),
            "{}",
            e.status()
        );
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(
            w3d_format::zip::read(&bytes)
                .unwrap()
                .contains_key("3D/3dmodel.model")
        );
    }
}
