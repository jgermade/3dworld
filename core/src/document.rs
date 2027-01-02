//! The document: what the modeller edits.
//!
//! Generic over the kernel, and that is the point — nothing here names a
//! backend, and no `TopoDS_Shape` or OCCT handle can appear in this file
//! because [`w3d_kernel::Body`] is opaque. The seam holds or this file stops
//! compiling.

use crate::arena::{Arena, Id};
use crate::history::{Edit, History};
use crate::joint::Joint;
use crate::reference::eased;
use crate::sections::{Sections, Shape};
use crate::sketch::{Drawing, Outline, Sketch};
use std::collections::{HashMap, HashSet};
use w3d_kernel::{
    Aabb, Body, BooleanOp, Capability, GeometryKernel, KernelError, Mat4, Mesh, Quality, Tolerance,
    Topology, Vec3,
};

pub type NodeId = Id<Node>;

/// A node's identity **in a file**, and the only one that survives being
/// written down.
///
/// [`NodeId`] is an arena slot and a generation. It is exactly right for as
/// long as this document is in memory and worth nothing the moment it leaves:
/// two sessions that build the same document hand out the same slots for
/// different reasons, and a slot an undo is holding must not be handed out at
/// all. A `Uid` is what a parent in a `.w3d` file refers to, and what anything
/// outside the document — a selection remembered between sessions, a reference
/// from another file — has to hold.
///
/// It is a counter rather than a random number, for the property the container
/// was chosen for: two saves of the same document must produce identical
/// bytes. The counter is saved with the document and never rewinds, not even
/// when an undo takes the node that spent it — an identity handed out once may
/// already be written down somewhere this program cannot see. What it costs is
/// that two documents cannot be merged without renumbering one of them, and
/// merging documents is a feature that does not exist.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Uid(u64);

impl Uid {
    /// A node that is not in a document yet. [`Document`] stamps a real one on
    /// the way into the arena, and that is the only place identities are made.
    pub const UNASSIGNED: Uid = Uid(0);

    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// For a writer. Readers in languages whose numbers are doubles are exact
    /// to 2^53, which is more nodes than anything here will create.
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl core::fmt::Display for Uid {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// What one unit of this document's numbers means.
///
/// A document used to be unitless: `tolerance` implied a scale and nothing
/// stated one, while STEP export wrote millimetres regardless — so the
/// assumption existed, it was just nowhere anybody could read it. This is that
/// assumption written down, and a version-2 file states it.
///
/// **Nothing converts.** Changing a document's unit relabels its numbers; it
/// does not scale its geometry, which would be a rebuild. What the unit buys
/// today is that a file says what it means and that an export which cannot
/// honour it refuses — see [`Document::export_step`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Millimetre,
    Centimetre,
    Metre,
    Inch,
    Foot,
}

impl Unit {
    /// The symbol a file and a status line both use. Stable: it is written
    /// into documents, so changing one of these strings is changing the format.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Millimetre => "mm",
            Self::Centimetre => "cm",
            Self::Metre => "m",
            Self::Inch => "in",
            Self::Foot => "ft",
        }
    }

    pub fn from_symbol(symbol: &str) -> Option<Self> {
        [
            Self::Millimetre,
            Self::Centimetre,
            Self::Metre,
            Self::Inch,
            Self::Foot,
        ]
        .into_iter()
        .find(|u| u.symbol() == symbol)
    }

    /// How many millimetres one of these is. Exact for the imperial pair
    /// because the inch *is* 25.4 mm by definition, not by measurement.
    pub const fn millimetres(self) -> f64 {
        match self {
            Self::Millimetre => 1.0,
            Self::Centimetre => 10.0,
            Self::Metre => 1000.0,
            Self::Inch => 25.4,
            Self::Foot => 304.8,
        }
    }
}

/// What a push/pull actually did.
///
/// `slack` is zero when the solid is exactly what was asked for. It is not when
/// the backend could not join two coplanar sides and the prism had to be moved
/// off them — see [`Document::push_pull_face`]. It is a distance, in the
/// document's units, and it is reported rather than swallowed so that a status
/// line can say the model is approximate and by how much.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PushPull {
    pub distance: f64,
    pub slack: f64,
}

impl PushPull {
    #[must_use]
    pub fn is_exact(&self) -> bool {
        self.slack == 0.0
    }
}

/// One solid in the document, with the things a user gave it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The identity that survives a save. [`Uid::UNASSIGNED`] until the node
    /// is in a document, which is the only thing that hands them out.
    pub uid: Uid,
    pub name: String,
    pub body: Body,
    pub visible: bool,
    /// sRGB, or `None` for the modeller's default material. On a node and not on
    /// a body, because a body is geometry: two nodes may share one and be
    /// painted differently.
    pub color: Option<[u8; 3]>,
    /// Where a group turns. On a group only.
    pub joint: Option<Joint>,
    /// What the solid was made from, while it is still that solid: an operation
    /// that changes the geometry any other way than by moving it leaves none.
    pub shape: Option<Box<Shape>>,
    /// What it was drawn as, on the same terms.
    pub sketch: Option<Box<Sketch>>,
    /// Outlines and no solid. Only where there is no geometry.
    pub drawing: Option<Box<Drawing>>,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// The handle a group node carries where a body node carries geometry.
///
/// A group is a node with no solid in it, and this is how it says so. It is
/// `u32::MAX` and not `0` for a blunt reason: `0` is the first id every backend
/// here hands out — `OcctKernel`'s counter starts there — so a group used to
/// carry the handle of the *first body in the document*. Ten groups from an
/// imported assembly meant ten phantom copies of whatever that body was, drawn,
/// measured by `visible_bounds`, and kept alive by `collect_garbage` forever.
/// Nothing will allocate four billion bodies to collide with this one, and the
/// kernel's own "no body is at fault" handle is already `u32::MAX`.
pub const GROUP_BODY: Body = Body::from_raw(u32::MAX);

impl Node {
    /// Whether this node is a group — structure with no geometry of its own.
    ///
    /// Callers that walk every node and ask the kernel about each body want
    /// this: the kernel will refuse [`GROUP_BODY`], and a refusal is a worse
    /// answer than a question not asked. A drawing is one by that rule, and is
    /// told apart by [`Node::holds_parts`].
    pub fn is_group(&self) -> bool {
        self.body == GROUP_BODY
    }

    /// Whether it is there for what is inside it.
    pub fn holds_parts(&self) -> bool {
        self.is_group() && self.drawing.is_none()
    }

    pub fn new(name: impl Into<String>, body: Body) -> Self {
        Self {
            uid: Uid::UNASSIGNED,
            name: name.into(),
            body,
            visible: true,
            color: None,
            joint: None,
            shape: None,
            sketch: None,
            drawing: None,
            parent: None,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DocumentError {
    UnknownNode(NodeId),
    HistoryNotEmpty,
    Kernel(KernelError),
    /// A reparent that would put a node inside itself.
    Cycle {
        child: NodeId,
        parent: NodeId,
    },
    /// A file's nodes do not make a tree. Carries the first breach, naming the
    /// entry at fault rather than the file.
    NotATree(String),
    /// A STEP file states millimetres and this document says it is in
    /// something else. Refused rather than written wrong.
    NotMillimetres(Unit),
}

impl core::fmt::Display for DocumentError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::UnknownNode(id) => write!(f, "no such node: {id:?}"),
            Self::HistoryNotEmpty => write!(f, "cannot compact arena while history is non-empty"),
            Self::Kernel(e) => write!(f, "{e}"),
            Self::Cycle { child, parent } => write!(
                f,
                "{child:?} cannot go inside {parent:?}, because {parent:?} is already inside \
                 {child:?}"
            ),
            Self::NotATree(why) => write!(f, "these nodes are not a tree: {why}"),
            Self::NotMillimetres(unit) => write!(
                f,
                "a STEP file states millimetres and this document is in {}. Exporting it would \
                 write numbers that mean something else.",
                unit.symbol()
            ),
        }
    }
}

impl core::error::Error for DocumentError {}

impl From<KernelError> for DocumentError {
    fn from(e: KernelError) -> Self {
        Self::Kernel(e)
    }
}

pub type Result<T> = core::result::Result<T, DocumentError>;

pub struct Document<K: GeometryKernel> {
    kernel: K,
    nodes: Arena<Node>,
    selection: Vec<NodeId>,
    tolerance: Tolerance,
    quality: Quality,
    /// What one of this document's numbers means, or `None` where nobody has
    /// said — which is every version-1 file, because version 1 had nowhere to
    /// write it.
    unit: Option<Unit>,
    /// The identity the next node to arrive will take. Saved with the document
    /// and never rewound: see [`Uid`].
    next_uid: u64,
    history: History,
    /// Every body this document has ever asked the kernel for. The kernel
    /// deliberately cannot enumerate its own bodies — a narrow trait is a
    /// short list of things that can break — so the document remembers, and
    /// `collect_garbage` is the only thing that reads it.
    created: Vec<Body>,
    /// Keyed by body, not by node, which makes it permanently valid: bodies
    /// are immutable, so a body's mesh at a given quality never changes. Only
    /// a quality change or garbage collection may evict.
    meshes: HashMap<u32, Mesh>,
}

/// How far from its true surface a part may be drawn, for its size.
const SEEN: f64 = 3.0e-4;

/// Whether a backend that gives up on a boolean by panicking can be caught at
/// it. In the page it cannot, and it takes everything with it.
const UNWINDS: bool = cfg!(not(target_arch = "wasm32"));

/// How far aside what is added or cut is made, in turn: where it is first, and
/// then off the planes it shares with the solid. Where the first can be the end
/// of the program, only the second.
fn attempts(meets: bool, unwinds: bool) -> &'static [f64] {
    if meets && !unwinds {
        &[1.0]
    } else {
        &[0.0, 1.0]
    }
}

impl<K: GeometryKernel> Document<K> {
    pub fn new(kernel: K) -> Self {
        Self {
            kernel,
            nodes: Arena::new(),
            selection: Vec::new(),
            tolerance: Tolerance::document_default(),
            quality: Quality::display_default(),
            // Millimetres because that is what this program already assumed
            // everywhere it had to choose — `export_step` writes them — and an
            // assumption stated is one a user can disagree with.
            unit: Some(Unit::Millimetre),
            next_uid: 1,
            history: History::default(),
            created: Vec::new(),
            meshes: HashMap::new(),
        }
    }

    /// Rebuilds a document from a file.
    ///
    /// Not general-purpose insertion, and deliberately one constructor rather
    /// than a sequence of mutations: a half-loaded document is not a state
    /// anything should be able to observe. The bodies must be ones this
    /// `kernel` just produced — from `GeometryKernel::load_body` — because a
    /// `Body` means nothing to any other kernel.
    ///
    /// **History starts empty.** A loaded document has nothing to undo back
    /// to, which is a property rather than an omission: the edits that built
    /// it happened in another process, and the bodies they referred to are not
    /// in this one.
    pub fn from_parts(
        kernel: K,
        tolerance: Tolerance,
        quality: Quality,
        nodes: impl IntoIterator<Item = Node>,
    ) -> Self {
        let mut doc = Self::new(kernel);
        doc.tolerance = tolerance;
        doc.quality = quality;
        for node in nodes {
            // A group is structure and carries no solid, so there is nothing
            // for the kernel to be asked about later.
            if !node.is_group() {
                doc.created.push(node.body);
            }
            doc.place(node);
        }
        doc
    }

    /// Rebuilds a document from a file that has a tree in it.
    ///
    /// [`Document::from_parts`] is this without the structure: it takes nodes
    /// that are all roots and hands each a fresh identity. This one takes the
    /// file's own identities and its parents, and is fallible because a file is
    /// not something this program gets to assume anything about — the whole of
    /// what it may assume is [`Loaded::validate`], and it is checked before the
    /// arena is touched so that a refused file leaves nothing half-built.
    ///
    /// **History starts empty**, for the reason in [`Document::from_parts`].
    pub fn from_loaded(kernel: K, loaded: Loaded) -> Result<Self> {
        loaded.validate().map_err(DocumentError::NotATree)?;

        let mut doc = Self::new(kernel);
        doc.tolerance = loaded.tolerance;
        doc.quality = loaded.quality;
        doc.unit = loaded.unit;
        doc.next_uid = loaded.next_uid.raw();

        // One pass, because `validate` has already established that a parent
        // appears before its children: the parent's `NodeId` is always in this
        // map by the time a child asks for it. That is the same rule, and for
        // the same reason, as the one the kernel seam's `Import` carries.
        let mut by_uid: HashMap<Uid, NodeId> = HashMap::new();
        for entry in loaded.nodes {
            let parent = entry.parent.map(|uid| by_uid[&uid]);
            let mut node = Node::new(entry.name, entry.body.unwrap_or(GROUP_BODY));
            node.uid = entry.uid;
            node.visible = entry.visible;
            node.color = entry.color;
            node.joint = entry.joint;
            node.shape = entry.shape;
            node.sketch = entry.sketch;
            node.drawing = entry.drawing;
            node.parent = parent;
            if !node.is_group() {
                doc.created.push(node.body);
            }
            let (id, _) = doc.place(node);
            by_uid.insert(entry.uid, id);
            if let Some(slot) = parent.and_then(|parent| doc.nodes.get_mut(parent)) {
                slot.children.push(id);
            }
        }
        Ok(doc)
    }

    pub fn kernel(&self) -> &K {
        &self.kernel
    }

    /// Whether the backend under this document does `cap` at all.
    ///
    /// Here rather than only on the kernel because the callers that need it are
    /// UI, and `document().kernel().supports(..)` asks them to reach through
    /// the seam for a question the document can answer. What it deliberately is
    /// **not** is a place to cache the answer or to add a document's own
    /// opinion: it forwards, so that there is one description of what a build
    /// does and the conformance probe is holding it.
    ///
    /// A `true` here is not a promise the next call succeeds — see
    /// [`Capability`]. It is only that the operation exists in this build, so a
    /// control can be offered rather than greyed out, and a refusal that does
    /// come back is about this solid.
    pub fn supports(&self, cap: Capability) -> bool {
        self.kernel.supports(cap)
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn tolerance(&self) -> Tolerance {
        self.tolerance
    }

    /// Changing it does not re-evaluate anything already built. A document's
    /// tolerance is the tolerance operations *from here on* are asked to
    /// respect; retrofitting it to existing geometry is a rebuild, and a
    /// rebuild is a feature that does not exist yet.
    pub fn set_tolerance(&mut self, tolerance: Tolerance) {
        self.tolerance = tolerance;
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// What one of this document's numbers means, or `None` where nothing has
    /// said. A version-1 file is the second case, and so is anything built
    /// before units existed; a new document is millimetres.
    pub fn unit(&self) -> Option<Unit> {
        self.unit
    }

    /// Relabels the document's numbers. It does **not** scale any geometry —
    /// see [`Unit`] — so this says what the numbers already meant, and a user
    /// who wanted a conversion did not get one.
    pub fn set_unit(&mut self, unit: Option<Unit>) {
        self.unit = unit;
    }

    /// The identity the next node created here will be given. Saved with the
    /// document, because a reader that resumed from the largest identity
    /// *present* would hand a deleted node's identity to a new node.
    pub fn next_uid(&self) -> Uid {
        Uid(self.next_uid)
    }

    /// Finds a node by the identity that survives a save.
    ///
    /// Linear, deliberately: a document is a few thousand nodes and an index
    /// is another thing undo would have to keep right.
    pub fn by_uid(&self, uid: Uid) -> Option<NodeId> {
        self.nodes
            .iter()
            .find(|(_, n)| n.uid == uid)
            .map(|(id, _)| id)
    }

    /// Every node, parents before children and siblings in their own order —
    /// which is the order a file must list them in, and the order an outliner
    /// draws. The `usize` beside each is its depth, zero at a root.
    ///
    /// Iterative rather than recursive on purpose: the depth of this tree is
    /// the depth of whatever file was opened, so a deep one is a stack
    /// overflow in a recursive walk and a few more pushes here.
    pub fn depth_first(&self) -> Vec<(NodeId, usize)> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<(NodeId, usize)> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.parent.is_none())
            .map(|(id, _)| (id, 0usize))
            .collect();
        stack.reverse();
        while let Some((id, depth)) = stack.pop() {
            out.push((id, depth));
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            for &child in node.children.iter().rev() {
                stack.push((child, depth + 1));
            }
        }
        out
    }

    pub fn set_quality(&mut self, quality: Quality) {
        if quality != self.quality {
            self.quality = quality;
            self.meshes.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// In arena order, which is stable and identical on every machine.
    pub fn nodes(&self) -> impl Iterator<Item = (NodeId, &Node)> {
        self.nodes.iter()
    }

    pub fn node(&self, id: NodeId) -> Result<&Node> {
        self.nodes.get(id).ok_or(DocumentError::UnknownNode(id))
    }

    fn body_of(&self, id: NodeId) -> Result<Body> {
        self.node(id).map(|n| n.body)
    }

    /// Hands out an identity that survives a save, and spends it.
    fn mint(&mut self) -> Uid {
        let uid = Uid(self.next_uid);
        self.next_uid += 1;
        uid
    }

    /// Stamps a node with an identity unless it arrived with one, and puts it
    /// in the arena.
    ///
    /// **Every way a node enters this document goes through here**, which is
    /// what makes "every node in a document has an identity" a property rather
    /// than a hope. A node that arrives with one keeps it: that is a file being
    /// loaded, and the identities in a file are the file's.
    fn place(&mut self, mut node: Node) -> (NodeId, Node) {
        if node.uid == Uid::UNASSIGNED {
            node.uid = self.mint();
        }
        let id = self.nodes.insert(node.clone());
        (id, node)
    }

    pub(crate) fn track(&mut self, body: Body) -> Body {
        self.created.push(body);
        body
    }

    /// Begins a user-grouped transaction.
    ///
    /// Multi-step operations (e.g. mouse drag transforms) grouped between
    /// `begin_transaction` and `commit_transaction` form a single undo step.
    pub fn begin_transaction(&mut self, label: &'static str) {
        self.history.begin(label);
    }

    /// Goes on with the last undo step, to be ended by `commit_transaction`:
    /// for what follows from an edit and should be taken back with it.
    pub fn reopen_transaction(&mut self) {
        self.history.reopen();
    }

    /// Commits a user-grouped transaction.
    pub fn commit_transaction(&mut self) {
        self.history.commit();
    }

    fn insert(&mut self, label: &'static str, node: Node) -> NodeId {
        self.history.begin(label);
        let (id, node) = self.place(node);
        self.history.record(Edit::Insert { id, node });
        self.history.commit();
        id
    }

    /// A node put together elsewhere in this crate.
    pub(crate) fn add_node(&mut self, label: &'static str, node: Node) -> NodeId {
        self.insert(label, node)
    }

    // ---- construction -------------------------------------------------

    pub fn add_group(&mut self, name: impl Into<String>) -> NodeId {
        self.insert("Add Group", Node::new(name, GROUP_BODY))
    }

    pub fn reparent(&mut self, child_id: NodeId, new_parent_id: Option<NodeId>) -> Result<()> {
        if !self.nodes.contains(child_id) {
            return Err(DocumentError::UnknownNode(child_id));
        }
        if let Some(parent_id) = new_parent_id {
            if !self.nodes.contains(parent_id) {
                return Err(DocumentError::UnknownNode(parent_id));
            }
            if child_id == parent_id {
                return Ok(());
            }
            // A node may not be put inside its own descendant. Refusing only
            // `child == parent` leaves the two-step version — drag A onto B,
            // then B onto A — and what it produces is a ring of nodes that no
            // longer reaches the root: the Outliner walks down from the roots
            // and would never terminate, and neither would anything else that
            // followed `parent` up. It became reachable from the mouse when the
            // Outliner learned to draw a tree.
            let mut up = Some(parent_id);
            while let Some(id) = up {
                if id == child_id {
                    return Err(DocumentError::Cycle {
                        child: child_id,
                        parent: parent_id,
                    });
                }
                up = self.nodes.get(id).and_then(|n| n.parent);
            }
        }

        let old_parent = self.nodes.get(child_id).and_then(|n| n.parent);
        if old_parent == new_parent_id {
            return Ok(());
        }

        // One transaction over up to three nodes — the child, the parent it
        // leaves, the parent it joins — because moving a node is one act and
        // half of it is not a state to undo into.
        //
        // It records history at all as of 2026-09-13. Until then this was the
        // one editing operation outside undo: a part dragged into the wrong
        // group in the Outliner stayed there, and Ctrl-Z reversed whatever the
        // user had done *before* the drag, which is worse than nothing
        // happening. Nothing in the document noticed, because the tree was
        // reachable from one button and nothing that could be undone used it.
        self.history.begin("Reparent");
        if let Some(old_p) = old_parent {
            self.amend(old_p, |n| n.children.retain(|&id| id != child_id));
        }
        self.amend(child_id, |n| n.parent = new_parent_id);
        if let Some(new_p) = new_parent_id {
            self.amend(new_p, |n| {
                if !n.children.contains(&child_id) {
                    n.children.push(child_id);
                }
            });
        }
        self.history.commit();

        Ok(())
    }

    /// Changes one node in place, recording the before and after so that undo
    /// and redo can move between them.
    ///
    /// Assumes an open transaction. A node that is not there is not an error
    /// here: every caller has already established that it is, and a silent
    /// no-op is better than a panic in a tree walk.
    fn amend(&mut self, id: NodeId, change: impl FnOnce(&mut Node)) {
        let Some(before) = self.nodes.get(id).cloned() else {
            return;
        };
        let mut after = before.clone();
        change(&mut after);
        if after == before {
            return;
        }
        if let Some(slot) = self.nodes.get_mut(id) {
            *slot = after.clone();
        }
        let (before, after) = (Box::new(before), Box::new(after));
        self.history.record(Edit::Replace { id, before, after });
    }

    pub fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        self.nodes.get(id).and_then(|n| n.parent)
    }

    pub fn children_of(&self, id: NodeId) -> &[NodeId] {
        self.nodes.get(id).map_or(&[], |n| &n.children)
    }

    pub fn add_box(&mut self, name: impl Into<String>, size: Vec3) -> Result<NodeId> {
        let body = self.kernel.create_box(size)?;
        let body = self.track(body);
        let mut node = Node::new(name, body);
        let half = size * 0.5;
        node.sketch = Some(Box::new(Sketch {
            outline: Outline::Rectangle {
                min: (-half.x, -half.y),
                max: (half.x, half.y),
            },
            holes: Vec::new(),
            height: size.z,
            place: Mat4::from_translation(Vec3::new(0.0, 0.0, -half.z)),
        }));
        Ok(self.insert("Add box", node))
    }

    pub fn add_sphere(&mut self, name: impl Into<String>, radius: f64) -> Result<NodeId> {
        let body = self.kernel.create_sphere(radius)?;
        let body = self.track(body);
        Ok(self.insert("Add sphere", Node::new(name, body)))
    }

    pub fn add_cylinder(
        &mut self,
        name: impl Into<String>,
        radius: f64,
        height: f64,
    ) -> Result<NodeId> {
        let body = self.kernel.create_cylinder(radius, height)?;
        let body = self.track(body);
        let mut node = Node::new(name, body);
        node.sketch = Some(Box::new(Sketch {
            outline: Outline::Circle {
                centre: (0.0, 0.0),
                radius,
            },
            holes: Vec::new(),
            height,
            place: Mat4::from_translation(Vec3::new(0.0, 0.0, -height * 0.5)),
        }));
        Ok(self.insert("Add cylinder", node))
    }

    pub fn add_extrude(
        &mut self,
        name: impl Into<String>,
        profile: &w3d_kernel::Profile,
        distance: f64,
    ) -> Result<NodeId> {
        let body = self.kernel.extrude(profile, distance)?;
        let body = self.track(body);
        Ok(self.insert("Add Extrude", Node::new(name, body)))
    }

    pub fn add_revolve(
        &mut self,
        name: impl Into<String>,
        profile: &w3d_kernel::Profile,
        axis_origin: Vec3,
        axis_dir: Vec3,
        angle_rad: f64,
    ) -> Result<NodeId> {
        let body = self
            .kernel
            .revolve(profile, axis_origin, axis_dir, angle_rad)?;
        let body = self.track(body);
        Ok(self.insert("Add Revolve", Node::new(name, body)))
    }

    pub fn add_sweep(
        &mut self,
        name: impl Into<String>,
        profile: &w3d_kernel::Profile,
        path_points: &[Vec3],
    ) -> Result<NodeId> {
        let body = self.kernel.sweep(profile, path_points)?;
        let body = self.track(body);
        Ok(self.insert("Add Sweep", Node::new(name, body)))
    }

    pub fn add_loft(
        &mut self,
        name: impl Into<String>,
        profiles: &[w3d_kernel::Profile],
        planes: &[w3d_kernel::SketchPlane],
    ) -> Result<NodeId> {
        let body = self.kernel.loft(profiles, planes)?;
        let body = self.track(body);
        Ok(self.insert("Add Loft", Node::new(name, body)))
    }

    /// One solid, face by flat face.
    pub fn add_polyhedron(
        &mut self,
        name: impl Into<String>,
        facets: &w3d_kernel::Facets,
    ) -> Result<NodeId> {
        let body = self.kernel.polyhedron(facets)?;
        let body = self.track(body);
        Ok(self.insert("Copy", Node::new(name, body)))
    }

    fn solid_of(&mut self, sections: &Sections, place: &Mat4) -> Result<Body> {
        let (profiles, planes) = sections.profiles();
        let mut body = self.kernel.loft(&profiles, &planes)?;
        self.track(body);
        if *place != Mat4::IDENTITY {
            body = self.kernel.transform(body, place)?;
            self.track(body);
        }
        Ok(body)
    }

    /// A solid through sections, which remembers them.
    pub fn add_shape(&mut self, name: impl Into<String>, sections: Sections) -> Result<NodeId> {
        let place = Mat4::IDENTITY;
        let body = self.solid_of(&sections, &place)?;
        let mut node = Node::new(name, body);
        node.shape = Some(Box::new(Shape { sections, place }));
        Ok(self.insert("Add Shape", node))
    }

    /// The same solid from other sections, where it is now.
    pub fn reshape(&mut self, id: NodeId, sections: Sections) -> Result<()> {
        let before = self.node(id)?.clone();
        let Some(place) = before.shape.as_ref().map(|s| s.place) else {
            return Err(KernelError::Degenerate("this solid was not made of sections").into());
        };
        let body = self.solid_of(&sections, &place)?;
        let after = Node {
            body,
            shape: Some(Box::new(Shape { sections, place })),
            ..before.clone()
        };
        self.replace(id, "Shape", before, after);
        Ok(())
    }

    fn pulled(&mut self, sketch: &Sketch) -> Result<Body> {
        if let Some(why) = sketch.trouble() {
            return Err(KernelError::Degenerate(why).into());
        }
        let (from, height) = (sketch.height.min(0.0), sketch.height.abs());
        let mut body = self.raised(&sketch.outline, &sketch.place, from, height)?;
        // Through both ends and not up to them.
        let past = height * 0.1;
        let (low, high) = (from - past, height + past * 2.0);
        for hole in &sketch.holes {
            let op = BooleanOp::Difference;
            let less = self.with_tool(op, body, hole, &sketch.place, low, high);
            let _ = self.kernel.delete(body);
            body = less?;
        }
        Ok(self.track(body))
    }

    /// `body` and what is raised from an outline, which does not stay.
    fn with_tool(
        &mut self,
        op: BooleanOp,
        body: Body,
        outline: &Outline,
        place: &Mat4,
        from: f64,
        height: f64,
    ) -> core::result::Result<Body, KernelError> {
        let tool = self.raised(outline, place, from, height)?;
        let built = self.kernel.boolean(op, body, tool, self.tolerance);
        let _ = self.kernel.delete(tool);
        built
    }

    /// An outline as a solid, from `from` over its plane to `height` above that.
    fn raised(
        &mut self,
        outline: &Outline,
        place: &Mat4,
        from: f64,
        height: f64,
    ) -> core::result::Result<Body, KernelError> {
        // A kernel's own are about their origin, and begin at it.
        let (profile, (x, y)) = outline.profile();
        let flat = self.kernel.extrude(&profile, height)?;
        let to = place.mul(&Mat4::from_translation(Vec3::new(x, y, from)));
        let solid = self.kernel.transform(flat, &to);
        let _ = self.kernel.delete(flat);
        solid
    }

    pub fn add_drawing(&mut self, name: impl Into<String>, drawing: Drawing) -> Result<NodeId> {
        if !drawing.is_sound() {
            return Err(KernelError::Degenerate("there is nothing in this sketch").into());
        }
        let mut node = Node::new(name, GROUP_BODY);
        node.drawing = Some(Box::new(drawing));
        Ok(self.insert("Draw", node))
    }

    pub fn set_drawing(&mut self, id: NodeId, drawing: Drawing) -> Result<()> {
        let before = self.node(id)?.clone();
        if before.drawing.is_none() || !drawing.is_sound() {
            return Err(KernelError::Degenerate("this is no sketch").into());
        }
        let after = Node {
            drawing: Some(Box::new(drawing)),
            ..before.clone()
        };
        self.replace(id, "Edit Sketch", before, after);
        Ok(())
    }

    /// The part that has a flat side, facing the way `sketch` is pulled up, just
    /// where it is.
    pub fn part_under(&mut self, sketch: &Sketch) -> Option<NodeId> {
        let near = self.tolerance.linear.max(self.quality.sag * 0.1);
        let up = sketch.place.transform_vector(Vec3::Z).normalize(0.0)?;
        let inside: Vec<Vec3> = (sketch.filled().iter())
            .map(|q| {
                // Not its middle, which is often just where two triangles meet.
                let part = [0.31, 0.23, 0.27, 0.19];
                let x = q.iter().zip(part).map(|(p, by)| p.0 * by).sum();
                let y = q.iter().zip(part).map(|(p, by)| p.1 * by).sum();
                sketch.at((x, y), 0.0)
            })
            .collect();
        let from = *inside.first()?;
        let solids: Vec<NodeId> = (self.nodes.iter())
            .filter(|(_, n)| n.visible && !n.is_group())
            .map(|(id, _)| id)
            .collect();
        solids.into_iter().find(|&id| {
            self.mesh(id).is_ok_and(|mesh| {
                mesh.indices.as_chunks::<3>().0.iter().any(|t| {
                    let [a, b, c] = t.map(|i| {
                        let [x, y, z] = mesh.positions[i as usize];
                        Vec3::new(x.into(), y.into(), z.into())
                    });
                    let level = |p: Vec3| (p - from).dot(up).abs() <= near;
                    // Its corners go round it as it is seen from above.
                    let left = |a: Vec3, b: Vec3, p: Vec3| (b - a).cross(p - a).dot(up) > 0.0;
                    level(a)
                        && level(b)
                        && level(c)
                        && (inside.iter()).any(|&p| left(a, b, p) && left(b, c, p) && left(c, a, p))
                })
            })
        })
    }

    /// A solid pulled from an outline, which remembers it.
    pub fn add_sketch(&mut self, name: impl Into<String>, sketch: Sketch) -> Result<NodeId> {
        let body = self.pulled(&sketch)?;
        let mut node = Node::new(name, body);
        node.sketch = Some(Box::new(sketch));
        Ok(self.insert("Sketch", node))
    }

    /// The same solid drawn another way.
    pub fn redraw(&mut self, id: NodeId, sketch: Sketch) -> Result<()> {
        let before = self.node(id)?.clone();
        if before.sketch.is_none() {
            return Err(KernelError::Degenerate("this solid has no sketch").into());
        }
        let body = self.pulled(&sketch)?;
        let after = Node {
            body,
            sketch: Some(Box::new(sketch)),
            ..before.clone()
        };
        self.replace(id, "Edit Sketch", before, after);
        Ok(())
    }

    /// What is drawn on a face of `id` and pulled out is added to it, and what
    /// is pushed in is cut from it.
    pub fn sketch_onto(&mut self, id: NodeId, sketch: &Sketch) -> Result<()> {
        if let Some(why) = sketch.trouble() {
            return Err(KernelError::Degenerate(why).into());
        }
        let before = self.node(id)?.clone();
        // Through the face and not up to it, as in `push_pull_face`.
        let size = self.kernel.bounds(before.body)?.size();
        let extent = size.x.max(size.y).max(size.z);
        let through = (extent * 2.0e-3).max(self.tolerance.linear * 10.0);
        let out = sketch.height > 0.0;
        let op = if out {
            BooleanOp::Union
        } else {
            BooleanOp::Difference
        };
        let skew = extent * 1.0e-4;
        let meets = sketch.meets(self.mesh(id)?, extent * 1.0e-3);
        if !out && meets.sides && matches!(sketch.outline, Outline::Circle { .. }) {
            return Err(KernelError::Degenerate(
                "the circle just touches the edge, which would leave a wall of no thickness: \
                 make it a little smaller or larger",
            )
            .into());
        }
        let mut built = Err(KernelError::Failed(String::from("it could not be joined")));
        for &aside in attempts(meets.sides, UNWINDS) {
            let aside = aside * skew;
            let Some(outline) = sketch.outline.aside(if out { aside } else { -aside }) else {
                break;
            };
            // Cut as far as the other side is cut through it.
            let past = if !out && meets.end { through } else { 0.0 };
            let (from, height) = if out {
                (-through, sketch.height + through - aside)
            } else {
                let end = sketch.height - past - aside;
                (end, through - end)
            };
            built = self.with_tool(op, before.body, &outline, &sketch.place, from, height);
            if built.is_ok() {
                break;
            }
        }
        let mut body = built?;
        // What is inside it is put back as it was, one at a time: a kernel that
        // does either does not always do a ring at once.
        for hole in &sketch.holes {
            let (op, from, height) = if out {
                (BooleanOp::Difference, 0.0, sketch.height + through)
            } else {
                let from = sketch.height - through;
                (BooleanOp::Union, from, -from)
            };
            let next = self.with_tool(op, body, hole, &sketch.place, from, height);
            let _ = self.kernel.delete(body);
            body = next?;
        }
        let body = self.track(body);
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        let label = if out { "Draw on" } else { "Cut out" };
        self.replace(id, label, before, after);
        Ok(())
    }

    /// Makes `twin` the reflection of `id` by `m`: its solid, its colour and
    /// whether it is seen. Its name and its place in the tree are its own.
    pub fn reflect_onto(&mut self, id: NodeId, twin: NodeId, m: &Mat4) -> Result<()> {
        let from = self.node(id)?.clone();
        let before = self.node(twin)?.clone();
        let body = if from.is_group() {
            before.body
        } else {
            let body = self.kernel.transform(from.body, m)?;
            self.track(body)
        };
        let after = Node {
            body,
            visible: from.visible,
            color: from.color,
            joint: from.joint.map(|j| j.carried(m)),
            shape: from.shape.map(|s| Box::new(s.moved(m))),
            sketch: from.sketch.map(|s| Box::new(s.moved(m))),
            drawing: from.drawing.map(|d| Box::new(d.moved(m))),
            ..before.clone()
        };
        self.replace(twin, "Reflect", before, after);
        Ok(())
    }

    // ---- editing ------------------------------------------------------

    /// Consumes both operands as *nodes* and leaves one behind. The kernel
    /// bodies underneath both survive, which is what lets undo put the nodes
    /// back without re-running the boolean.
    pub fn boolean(&mut self, op: BooleanOp, a: NodeId, b: NodeId) -> Result<NodeId> {
        let (na, nb) = (self.node(a)?.clone(), self.node(b)?.clone());
        // Everything that can fail happens before the arena is touched, so a
        // failed operation leaves no half-applied transaction behind.
        let body = self.kernel.boolean(op, na.body, nb.body, self.tolerance)?;
        let body = self.track(body);

        let color = na.color;
        let name = match op {
            BooleanOp::Union => format!("{} ∪ {}", na.name, nb.name),
            BooleanOp::Difference => format!("{} − {}", na.name, nb.name),
            BooleanOp::Intersection => format!("{} ∩ {}", na.name, nb.name),
        };
        let label = match op {
            BooleanOp::Union => "Union",
            BooleanOp::Difference => "Difference",
            BooleanOp::Intersection => "Intersection",
        };

        // The result takes the place of the first operand: a boolean between
        // two parts of an assembly leaves one part in that assembly, not a
        // loose body at the document's root.
        let parent = na.parent;

        self.history.begin(label);
        self.detach(a, &na);
        self.nodes.remove(a);
        self.history.record(Edit::Remove { id: a, node: na });
        self.detach(b, &nb);
        self.nodes.remove(b);
        self.history.record(Edit::Remove { id: b, node: nb });
        let mut node = Node::new(name, body);
        // What is left is the first of the two, cut or added to.
        node.color = color;
        let id = self.insert_child(node, parent);
        self.history.commit();
        Ok(id)
    }

    pub fn transform(&mut self, id: NodeId, m: &Mat4) -> Result<()> {
        let before = self.node(id)?.clone();
        let body = self.kernel.transform(before.body, m)?;
        let body = self.track(body);
        // It looks the same from where it went: a finger that is bent is not
        // worked out again.
        if m.is_rigid(self.tolerance.linear)
            && let Some(mesh) = self.meshes.get(&before.body.raw())
        {
            self.meshes.insert(body.raw(), mesh.moved(m));
        }
        let after = Node {
            body,
            shape: before.shape.clone().map(|s| Box::new(s.moved(m))),
            sketch: before.sketch.clone().map(|s| Box::new(s.moved(m))),
            ..before.clone()
        };
        self.replace(id, "Transform", before, after);
        Ok(())
    }

    pub fn fillet(&mut self, id: NodeId, radius: f64) -> Result<()> {
        let before = self.node(id)?.clone();
        let body = self.kernel.fillet(before.body, radius)?;
        let body = self.track(body);
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        self.replace(id, "Fillet", before, after);
        Ok(())
    }

    pub fn chamfer(&mut self, id: NodeId, distance: f64) -> Result<()> {
        let before = self.node(id)?.clone();
        let body = self.kernel.chamfer(before.body, distance)?;
        let body = self.track(body);
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        self.replace(id, "Chamfer", before, after);
        Ok(())
    }

    /// Rounds the named edges of one node's solid, and leaves the rest sharp.
    ///
    /// The undo step is labelled apart from the whole-solid `Fillet`, because a
    /// user who has just rounded one corner and one who has just rounded every
    /// corner want to read different words in the history.
    pub fn fillet_edges(&mut self, id: NodeId, edges: &[u32], radius: f64) -> Result<()> {
        let before = self.node(id)?.clone();
        let body = self.kernel.fillet_edges(before.body, edges, radius)?;
        let body = self.track(body);
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        self.replace(id, "Fillet edge", before, after);
        Ok(())
    }

    /// Bevels the named edges of one node's solid, and leaves the rest sharp.
    pub fn chamfer_edges(&mut self, id: NodeId, edges: &[u32], distance: f64) -> Result<()> {
        let before = self.node(id)?.clone();
        let body = self.kernel.chamfer_edges(before.body, edges, distance)?;
        let body = self.track(body);
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        self.replace(id, "Chamfer edge", before, after);
        Ok(())
    }

    pub fn shell(&mut self, id: NodeId, face_id: u32, thickness: f64) -> Result<()> {
        let before = self.node(id)?.clone();
        let body = self.kernel.shell(before.body, face_id, thickness)?;
        let body = self.track(body);
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        self.replace(id, "Shell", before, after);
        Ok(())
    }

    /// Pulls one planar face along its normal, adding material outward and
    /// cutting it inward — the modeller's push/pull.
    ///
    /// Until 2026-09-16 this translated the *whole body* along the face normal
    /// and reported "extruded face #n": the kernel trait has no local face
    /// operation, and the shortcut was never visible in a test because a
    /// translated box and a pulled box have the same bounds. It is built here
    /// out of what the trait does have — the face's outline from the mesh, an
    /// extrusion of that outline, and a boolean — so a backend needs nothing
    /// new and a curved face is refused instead of quietly moving the part.
    ///
    /// # Errors
    /// [`DocumentError`] for an unknown node, and the kernel's own error when
    /// the face is not flat, its outline is not a single loop, or the backend
    /// declines the boolean.
    pub fn push_pull_face(&mut self, id: NodeId, face_id: u32, distance: f64) -> Result<PushPull> {
        if !distance.is_finite() {
            return Err(KernelError::Degenerate("push/pull distance is not a number").into());
        }
        if distance == 0.0 {
            return Ok(PushPull {
                distance,
                slack: 0.0,
            });
        }
        let before = self.node(id)?.clone();
        let weld = self.tolerance.linear;
        let mesh = self.mesh(id)?;
        let face = crate::face::face_loop(mesh, face_id, weld).map_err(|e| e.kernel_error())?;

        // What was drawn stays what was drawn, with that side somewhere else.
        let drawn = before.sketch.as_ref();
        let near = self.tolerance.linear.max(f64::from(f32::EPSILON) * 4.0);
        if let Some(sketch) = drawn.and_then(|s| s.side_moved(face.normal, distance, near)) {
            let body = self.pulled(&sketch)?;
            let after = Node {
                body,
                sketch: Some(Box::new(sketch)),
                ..before.clone()
            };
            self.replace(id, "Push/Pull Face", before, after);
            return Ok(PushPull {
                distance,
                slack: 0.0,
            });
        }

        // The prism and the solid must overlap in volume rather than meet at a
        // face: two coincident planes are the case every boolean tolerance is
        // worst at. Pulling outward, the prism starts *inside* the solid by
        // `eps`, which adds nothing; cutting inward, it starts outside by the
        // same, which removes nothing. Either way the result is exact and the
        // boolean is given a real intersection to work with. `eps` has to clear
        // the tolerance a backend picks for itself, which is a fraction of the
        // body's size, not of the document's units.
        let body_extent = {
            let size = self.kernel.bounds(before.body)?.size();
            size.x.max(size.y).max(size.z)
        };
        let eps = (body_extent.max(face.extent) * 2.0e-3).max(self.tolerance.linear * 10.0);

        let outward = distance > 0.0;
        let along = if outward { face.normal } else { -face.normal };
        let (uv, x_axis, y_axis) = face.projected(along);
        let op = if outward {
            BooleanOp::Union
        } else {
            BooleanOp::Difference
        };
        let base = face.origin - along * eps;
        let placement = Mat4([
            [x_axis.x, y_axis.x, along.x, base.x],
            [x_axis.y, y_axis.y, along.y, base.y],
            [x_axis.z, y_axis.z, along.z, base.z],
            [0.0, 0.0, 0.0, 1.0],
        ]);
        let height = distance.abs() + eps;

        // Exact first. A prism that stands on the face has its sides *coplanar*
        // with the solid's own, and a backend either handles that or does not:
        // `truck-shapeops` panics on it whatever tolerance it is given, and
        // OpenCASCADE does not. So the second attempt moves the prism's sides
        // off those planes by a tenth of the tolerance the backend runs the
        // boolean at — inward when adding material, so nothing is invented;
        // outward when cutting, so nothing is left behind. The caller is told
        // which attempt answered, because a result that is right to within a
        // fraction of a tolerance is still not the result that was asked for.
        let skew = face.extent.max(body_extent) * 1.0e-4;
        let mut refused = None;
        // Its sides are the solid's own, so they always meet.
        for &attempt in attempts(true, UNWINDS) {
            let attempt = attempt * skew;
            let vertices =
                crate::face::offset_polygon(&uv, if outward { attempt } else { -attempt });
            let profile = w3d_kernel::Profile::Polygon { vertices };
            if let Err(e) = profile.validate() {
                refused = Some(e);
                break;
            }
            match self.swept_boolean(before.body, &profile, height, &placement, op) {
                Ok(body) => {
                    let body = self.track(body);
                    let after = Node {
                        body,
                        shape: None,
                        sketch: None,
                        ..before.clone()
                    };
                    self.replace(id, "Push/Pull Face", before, after);
                    return Ok(PushPull {
                        distance,
                        slack: attempt,
                    });
                }
                // A backend that declines the operation outright declines it
                // twice; only a failure on the geometry is worth a second try.
                Err(e @ (KernelError::Unsupported(_) | KernelError::Degenerate(_))) => {
                    refused = Some(e);
                    break;
                }
                Err(e) => refused = Some(e),
            }
        }
        Err(refused
            .unwrap_or_else(|| KernelError::Failed(String::from("push/pull built nothing")))
            .into())
    }

    /// Extrudes `profile` to `height`, places it with `placement`, and runs
    /// `op` against `body`. Every temporary is deleted, including on the paths
    /// that fail — a prism that outlives its boolean is a leak the garbage
    /// collector cannot see, because nothing in the document ever referred to
    /// it.
    fn swept_boolean(
        &mut self,
        body: Body,
        profile: &w3d_kernel::Profile,
        height: f64,
        placement: &Mat4,
        op: BooleanOp,
    ) -> core::result::Result<Body, KernelError> {
        let flat = self.kernel.extrude(profile, height)?;
        let prism = match self.kernel.transform(flat, placement) {
            Ok(prism) => prism,
            Err(e) => {
                let _ = self.kernel.delete(flat);
                return Err(e);
            }
        };
        let result = self.kernel.boolean(op, body, prism, self.tolerance);
        let _ = self.kernel.delete(flat);
        let _ = self.kernel.delete(prism);
        result
    }

    pub fn rename(&mut self, id: NodeId, name: impl Into<String>) -> Result<()> {
        let before = self.node(id)?.clone();
        let after = Node {
            name: name.into(),
            ..before.clone()
        };
        self.replace(id, "Rename", before, after);
        Ok(())
    }

    pub fn set_visible(&mut self, id: NodeId, visible: bool) -> Result<()> {
        let before = self.node(id)?.clone();
        let after = Node {
            visible,
            ..before.clone()
        };
        self.replace(id, "Visibility", before, after);
        Ok(())
    }

    pub fn set_color(&mut self, id: NodeId, color: Option<[u8; 3]>) -> Result<()> {
        let before = self.node(id)?.clone();
        let after = Node {
            color,
            ..before.clone()
        };
        self.replace(id, "Colour", before, after);
        Ok(())
    }

    /// Gives a group the point and axes it turns about, or takes them away.
    pub fn set_joint(&mut self, id: NodeId, joint: Option<Joint>) -> Result<()> {
        let before = self.node(id)?.clone();
        if !before.is_group() {
            return Err(KernelError::Degenerate("only a group has a joint").into());
        }
        if joint.is_some_and(|j| !j.is_sound()) {
            return Err(KernelError::Degenerate("a joint needs a place and two directions").into());
        }
        let after = Node {
            joint,
            ..before.clone()
        };
        self.replace(id, "Joint", before, after);
        Ok(())
    }

    /// Carries the joints and the drawings at and under `ids` along with solids `m` has moved.
    ///
    /// Not part of [`Document::transform`], which is about one solid: a hand
    /// that is moved on its own does not take the elbow with it.
    pub fn carry_joints(&mut self, ids: &[NodeId], m: &Mat4) -> Result<()> {
        for id in self.nodes_under(ids) {
            if let Some(joint) = self.node(id)?.joint {
                self.set_joint(id, Some(joint.carried(m)))?;
            }
            if let Some(drawing) = self.node(id)?.drawing.clone() {
                self.set_drawing(id, drawing.moved(m))?;
            }
        }
        Ok(())
    }

    /// The solids at or under `ids`, each once and in document order.
    ///
    /// What an operation on a selection acts on: selecting a group is a way of
    /// naming what is inside it, and selecting a group *and* something in it
    /// must not move that thing twice.
    pub fn bodies_under(&self, ids: &[NodeId]) -> Vec<NodeId> {
        let mut inside = self.nodes_under(ids);
        inside.retain(|&id| self.nodes.get(id).is_some_and(|n| !n.is_group()));
        inside
    }

    pub fn nodes_under(&self, ids: &[NodeId]) -> Vec<NodeId> {
        let under = |mut id: NodeId| loop {
            if ids.contains(&id) {
                return true;
            }
            match self.parent_of(id) {
                Some(parent) => id = parent,
                None => return false,
            }
        };
        self.depth_first()
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| under(id))
            .collect()
    }

    /// Copies `ids` with everything inside them, beside the originals, each
    /// solid moved by `m` and each name passed through `rename`.
    ///
    /// Returns the copies of the topmost nodes. One undo step. Every kernel
    /// call happens before the arena is touched, so a body that refuses to be
    /// transformed leaves the document as it was.
    pub fn duplicate(
        &mut self,
        ids: &[NodeId],
        m: &Mat4,
        rename: impl Fn(&str) -> String,
    ) -> Result<Vec<NodeId>> {
        for &id in ids {
            self.node(id)?;
        }
        // (original, copy to insert), parents before children.
        let mut plan: Vec<(NodeId, Node)> = Vec::new();
        for (id, _) in self.depth_first() {
            let parent = self.parent_of(id);
            let inside = parent.is_some_and(|p| plan.iter().any(|(from, _)| *from == p));
            if !inside && !ids.contains(&id) {
                continue;
            }
            let from = self.node(id)?.clone();
            let body = if from.is_group() {
                GROUP_BODY
            } else {
                let body = self.kernel.transform(from.body, m)?;
                self.track(body)
            };
            let mut copy = Node::new(rename(&from.name), body);
            copy.visible = from.visible;
            copy.color = from.color;
            copy.joint = from.joint.map(|j| j.carried(m));
            copy.shape = from.shape.map(|s| Box::new(s.moved(m)));
            copy.sketch = from.sketch.map(|s| Box::new(s.moved(m)));
            copy.drawing = from.drawing.map(|d| Box::new(d.moved(m)));
            plan.push((id, copy));
        }

        self.history.begin("Duplicate");
        let mut made: HashMap<NodeId, NodeId> = HashMap::new();
        let mut roots = Vec::new();
        for (from, copy) in plan {
            let parent = self.parent_of(from);
            let inside = parent.and_then(|p| made.get(&p).copied());
            let id = self.insert_child(copy, inside.or(parent));
            if inside.is_none() {
                roots.push(id);
            }
            made.insert(from, id);
        }
        self.history.commit();
        Ok(roots)
    }

    pub(crate) fn kernel_mut(&mut self) -> &mut K {
        &mut self.kernel
    }

    /// Another solid in the place of a node's, which is then not the shape it
    /// was made from.
    pub(crate) fn remake(&mut self, id: NodeId, label: &'static str, body: Body) {
        let Ok(before) = self.node(id).cloned() else {
            return;
        };
        let after = Node {
            body,
            shape: None,
            sketch: None,
            ..before.clone()
        };
        self.replace(id, label, before, after);
    }

    fn replace(&mut self, id: NodeId, label: &'static str, before: Node, after: Node) {
        if before == after {
            return;
        }
        self.history.begin(label);
        if let Some(slot) = self.nodes.get_mut(id) {
            *slot = after.clone();
        }
        let (before, after) = (Box::new(before), Box::new(after));
        self.history.record(Edit::Replace { id, before, after });
        self.history.commit();
    }

    pub fn remove(&mut self, id: NodeId) -> Result<()> {
        let node = self.node(id)?.clone();
        self.history.begin("Delete");
        self.detach(id, &node);
        self.nodes.remove(id);
        self.history.record(Edit::Remove { id, node });
        self.history.commit();
        Ok(())
    }

    /// Takes a node out of the tree before it leaves the arena: its parent
    /// stops listing it, and whatever was inside it is promoted into its place.
    ///
    /// Until 2026-09-14 neither happened, and the state it left is one nothing
    /// downstream survives. A removed group's children kept a `parent` naming a
    /// slot that is no longer there, so every walk that starts at the roots —
    /// the Outliner's, and now the writer's — could not reach them: nodes that
    /// were still in the document, still drawn in the viewport, and invisible
    /// to the one panel that lists what a document contains. It became
    /// load-bearing when a file grew a tree, because a node a walk cannot reach
    /// is a node a save would silently drop.
    ///
    /// Promotion rather than deleting the subtree: a delete that takes bodies
    /// the user did not select with it is the worse of the two surprises, and
    /// this one is reversible by the same undo step.
    ///
    /// Assumes an open transaction.
    fn detach(&mut self, id: NodeId, node: &Node) {
        let promoted = node.children.clone();
        for child in &promoted {
            self.amend(*child, |n| n.parent = node.parent);
        }
        if let Some(parent) = node.parent {
            self.amend(parent, move |n| {
                match n.children.iter().position(|&c| c == id) {
                    // In its place, so that the order siblings are drawn in is
                    // the order they were in.
                    Some(at) => {
                        n.children.splice(at..=at, promoted);
                    }
                    None => n.children.extend(promoted),
                }
            });
        }
    }

    // ---- interchange --------------------------------------------------

    /// Writes these nodes as a STEP file, for another program to read.
    ///
    /// Nothing but geometry crosses: names, visibility, the tolerance, the
    /// document's structure and its history are all this document's and none
    /// of them are in a STEP file. What comes back from a round-trip is
    /// solids, in order, and that is the trade the format is for.
    pub fn export_step(&self, ids: &[NodeId]) -> Result<Vec<u8>> {
        // A STEP file states its unit and this writer states millimetres, so a
        // document that says it is in something else would be exported as
        // numbers meaning something they do not. Nothing here scales geometry
        // — that is a rebuild — so the honest answer is to refuse. A document
        // that states nothing is the case this program has always been in, and
        // millimetres is the assumption it has always made.
        if let Some(unit) = self.unit
            && unit != Unit::Millimetre
        {
            return Err(DocumentError::NotMillimetres(unit));
        }
        let bodies = ids
            .iter()
            .map(|id| self.body_of(*id))
            .collect::<Result<Vec<Body>>>()?;
        Ok(self.kernel.export_step(&bodies)?)
    }

    /// Adds one node per solid in a STEP file, in the assembly tree the file
    /// held, named after `name` where the file names nothing.
    ///
    /// **One transaction**, so an import of forty solids is one undo and not
    /// forty. That is not a general fix for grouping — every other edit here
    /// is still its own step — it is that an import has an obvious boundary
    /// and undoing it halfway is not a state anybody asked for.
    ///
    /// The nodes are appended: importing adds to the document rather than
    /// replacing it, which is the opposite of opening a `.w3d` and is the
    /// difference between the two operations. A `.w3d` carries a whole
    /// document, kernel and all; a STEP file carries solids.
    ///
    /// **A group node per assembly**, and the bodies under the group they sat
    /// in. A group is a node with no geometry, so an imported assembly costs
    /// one node per interior node of the file's tree and buys the one thing a
    /// flat import cannot offer: hiding, selecting or deleting a subassembly as
    /// the thing it is. Where the file is flat, or where a backend's reader
    /// cannot see a tree, nothing is grouped and this behaves as it did.
    ///
    /// What it does **not** do is share geometry between two placements of one
    /// part: the seam hands over a body per placement, so an assembly holding
    /// five parts eighteen times arrives as eighteen independent bodies that
    /// happen to have the same shape. The tree says how they are arranged, not
    /// that any two of them are the same thing.
    ///
    /// Returns the body nodes, not the groups — they are what a user selects,
    /// and [`Document::parent_of`] reaches the groups from any of them.
    pub fn import_step(&mut self, bytes: &[u8], name: &str) -> Result<Vec<NodeId>> {
        let imported = self.kernel.import_step(bytes)?;
        // The seam's structural rule, re-checked on this side of it. A backend
        // is obliged to hand over a tree that holds together, and this is the
        // last place that can say so with the file still in hand rather than
        // panicking on an index much later.
        if let Err(why) = imported.validate() {
            return Err(DocumentError::Kernel(KernelError::Failed(format!(
                "the imported assembly tree is not one: {why}"
            ))));
        }
        let one = imported.bodies.len() == 1;

        let is_generic = |s: &str| {
            let t = s.trim();
            t.is_empty() || t.starts_with("Open CASCADE STEP translator")
        };

        self.history.begin("Import STEP");

        // Assemblies first, and in order: the seam guarantees a parent appears
        // before its children, so the parent's `NodeId` is always already here
        // by the time a child needs it. That is the whole reason the contract
        // asks for that ordering.
        let mut groups: Vec<NodeId> = Vec::with_capacity(imported.assemblies.len());
        for (n, asm) in imported.assemblies.iter().enumerate() {
            let group_name = match &asm.name {
                Some(pname) if !is_generic(pname) => pname.clone(),
                _ => format!("{name} assembly {}", n + 1),
            };
            let parent = asm.parent.map(|p| groups[p]);
            let id = self.insert_child(Node::new(group_name, GROUP_BODY), parent);
            groups.push(id);
        }

        let mut ids = Vec::with_capacity(imported.bodies.len());
        for (n, imp) in imported.bodies.into_iter().enumerate() {
            self.created.push(imp.body);
            let node_name = match imp.name {
                Some(pname) if !is_generic(&pname) => pname,
                _ => {
                    if one {
                        name.to_string()
                    } else {
                        format!("{name} {}", n + 1)
                    }
                }
            };
            let parent = imp.parent.map(|p| groups[p]);
            ids.push(self.insert_child(Node::new(node_name, imp.body), parent));
        }
        self.history.commit();
        Ok(ids)
    }

    /// Inserts `node` under `parent`, recording enough for undo to reverse the
    /// link as well as the node.
    ///
    /// The link is two facts in two nodes — the child's `parent` and the
    /// parent's `children` — and both are recorded: the child's by inserting it
    /// already linked, so its `Insert` edit carries it, and the parent's as a
    /// `Replace` of the parent against itself. Undoing an import therefore
    /// leaves no group holding a child id that has been removed, which is the
    /// state that would outlive the transaction otherwise.
    ///
    /// Assumes an open transaction; the callers here all open one.
    fn insert_child(&mut self, mut node: Node, parent: Option<NodeId>) -> NodeId {
        node.parent = parent;
        let (id, node) = self.place(node);
        self.history.record(Edit::Insert { id, node });
        if let Some(parent) = parent {
            self.amend(parent, |n| n.children.push(id));
        }
        id
    }

    // ---- history ------------------------------------------------------

    /// A number that is another after every edit, undo and redo: the document is
    /// as it was saved while this is what it was then.
    pub fn changes(&self) -> u64 {
        self.history.changes()
    }

    pub fn undo(&mut self) -> Option<&'static str> {
        self.history.undo(&mut self.nodes)
    }

    pub fn redo(&mut self) -> Option<&'static str> {
        self.history.redo(&mut self.nodes)
    }

    /// Forgets every undo step. The bodies history was holding become
    /// collectable, so this is the other half of `collect_garbage` — the
    /// application decides when memory is worth more than the ability to go
    /// back.
    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    /// Compacts the document's node arena by removing dead tombstone slots and
    /// re-indexing live nodes.
    ///
    /// # Errors
    /// Returns [`DocumentError::HistoryNotEmpty`] if history is not empty.
    /// History must be cleared via [`Document::clear_history`] prior to compaction,
    /// because re-indexing slot handles invalidates history undo handles.
    ///
    /// Returns the number of freed slots.
    pub fn compact(&mut self) -> Result<usize> {
        if self.history.can_undo() || self.history.can_redo() {
            return Err(DocumentError::HistoryNotEmpty);
        }
        let freed_slots = self.nodes.slot_count() - self.nodes.len();
        let id_map = self.nodes.compact();

        // Compaction renumbers every slot, and a `NodeId` is not only held by
        // the arena: each node holds its parent's and its children's. Left
        // unremapped they name whatever now sits in the old slot — so a walk
        // from the roots reaches a node that is not there, which since the file
        // grew a tree is a document that cannot be saved. A child whose parent
        // did not survive cannot happen — `remove` detaches, and everything
        // live is in the map — but it is written as `None` rather than
        // panicking, because the alternative to a root is an unreachable node.
        let ids: Vec<NodeId> = self.nodes.iter().map(|(id, _)| id).collect();
        for id in ids {
            let Some(node) = self.nodes.get_mut(id) else {
                continue;
            };
            node.parent = node.parent.and_then(|p| id_map.get(&p).copied());
            node.children = node
                .children
                .iter()
                .filter_map(|c| id_map.get(c).copied())
                .collect();
        }

        // Remap selection set
        let mut new_selection = Vec::with_capacity(self.selection.len());
        for old_id in &self.selection {
            if let Some(new_id) = id_map.get(old_id) {
                new_selection.push(*new_id);
            }
        }
        new_selection.sort_unstable();
        new_selection.dedup();
        self.selection = new_selection;

        Ok(freed_slots)
    }

    // ---- selection ----------------------------------------------------

    /// Sorted and deduplicated, and filtered to nodes that still exist —
    /// undoing past a node's creation must not leave it selected.
    pub fn selection(&self) -> impl Iterator<Item = NodeId> {
        self.selection
            .iter()
            .copied()
            .filter(|id| self.nodes.contains(*id))
    }

    pub fn is_selected(&self, id: NodeId) -> bool {
        self.nodes.contains(id) && self.selection.binary_search(&id).is_ok()
    }

    pub fn select(&mut self, id: NodeId) -> Result<()> {
        if !self.nodes.contains(id) {
            return Err(DocumentError::UnknownNode(id));
        }
        if let Err(at) = self.selection.binary_search(&id) {
            self.selection.insert(at, id);
        }
        Ok(())
    }

    pub fn deselect(&mut self, id: NodeId) {
        if let Ok(at) = self.selection.binary_search(&id) {
            self.selection.remove(at);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    // ---- queries ------------------------------------------------------

    pub fn bounds(&self, id: NodeId) -> Result<Aabb> {
        Ok(self.kernel.bounds(self.body_of(id)?)?)
    }

    pub fn topology(&self, id: NodeId) -> Result<Topology> {
        Ok(self.kernel.topology(self.body_of(id)?)?)
    }

    /// The bounds of everything visible — what a "zoom to fit" needs.
    pub fn visible_bounds(&self) -> Aabb {
        self.nodes
            .iter()
            .filter(|(_, n)| n.visible)
            .filter_map(|(_, n)| match &n.drawing {
                Some(drawing) => Some(drawing.bounds()),
                None if n.is_group() => None,
                None => self.kernel.bounds(n.body).ok(),
            })
            .fold(Aabb::EMPTY, |acc, b| acc.union(&b))
    }

    /// The box around a body's *tessellation*: the cheap answer, for anything
    /// that asks every frame.
    ///
    /// [`Document::bounds`] asks the kernel, and `TruckKernel::bounds`
    /// tessellates the solid again at a finer sag than a viewport ever needs —
    /// measured at 2.4 seconds a call on the 6,300-triangle solid the demo
    /// builds. A manipulator that places itself on the selection asked for it
    /// once a frame, which is what took the app's smoke test past its
    /// three-minute limit. The mesh is already cached, because the renderer
    /// needs it, so this is a walk over vertices and is exact to within the
    /// tessellation's own chordal error.
    ///
    /// # Errors
    /// The same as [`Document::mesh`]: an unknown node, a group, or a backend
    /// that could not tessellate.
    pub fn mesh_bounds(&mut self, id: NodeId) -> Result<Aabb> {
        let mesh = self.mesh(id)?;
        let mut box_ = Aabb::EMPTY;
        for p in &mesh.positions {
            box_.expand(Vec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2])));
        }
        Ok(box_)
    }

    /// Tessellates on first ask and caches by body.
    pub fn mesh(&mut self, id: NodeId) -> Result<&Mesh> {
        let body = self.body_of(id)?;
        if !self.meshes.contains_key(&body.raw()) {
            // As fine as was asked, unless that is finer than can be seen on
            // something this large: 0.01 on a limb of 80 is fifty thousand
            // triangles, and a second to wait for after every change.
            let large = self.kernel.bounds(body)?.size().length();
            let quality = Quality {
                sag: self.quality.sag.max(large * SEEN),
                ..self.quality
            };
            let mesh = self.kernel.tessellate(body, quality)?;
            self.meshes.insert(body.raw(), eased(mesh));
        }
        Ok(&self.meshes[&body.raw()])
    }

    /// Where something else is likely to be put at on a solid.
    ///
    /// # Errors
    /// The same as [`Document::mesh`].
    pub fn snap_points(&mut self, id: NodeId) -> Result<Vec<crate::SnapPoint>> {
        let near = self.near();
        let shape = self.node(id)?.shape.clone();
        let mesh = self.mesh(id)?;
        Ok(crate::snap::snap_points(mesh, shape.as_deref(), near))
    }

    /// The sides of a solid that are in the plane of `place`, in its own axes,
    /// and how far the whole of it reaches there, seen from in front.
    ///
    /// # Errors
    /// The same as [`Document::mesh`].
    pub fn seen_from(&mut self, id: NodeId, back: &Mat4) -> Result<(Vec<crate::Edge>, Aabb)> {
        let near = self.near();
        let mesh = self.mesh(id)?;
        let mut all = Aabb::EMPTY;
        for &[x, y, z] in &mesh.positions {
            all.expand(back.transform_point(Vec3::new(x.into(), y.into(), z.into())));
        }
        Ok((crate::edge::sides_in(mesh, back, near), all))
    }

    /// How far apart two places of what is drawn are still the same one.
    pub fn near(&self) -> f64 {
        self.tolerance.linear.max(self.quality.sag * 0.1)
    }

    /// What this solid looks like, when something else has worked it out at this
    /// document's quality from the same outlines.
    pub fn know_mesh(&mut self, id: NodeId, mesh: Mesh) -> Result<()> {
        let body = self.node(id)?.body;
        self.meshes.insert(body.raw(), eased(mesh));
        Ok(())
    }

    pub fn cached_mesh_count(&self) -> usize {
        self.meshes.len()
    }

    // ---- storage ------------------------------------------------------

    /// Deletes every kernel body no live node and no history entry refers to,
    /// and returns how many went.
    ///
    /// This is the price of state-based undo: intermediate bodies stay alive
    /// as long as something can undo back to them. Nothing calls this
    /// automatically — when to pay it is a policy the application owns, not
    /// the document.
    pub fn collect_garbage(&mut self) -> usize {
        let referenced: HashSet<u32> = self
            .nodes
            .iter()
            .filter(|(_, n)| !n.is_group())
            .map(|(_, n)| n.body.raw())
            .chain(self.history.bodies().map(|b| b.raw()))
            .collect();

        let created = core::mem::take(&mut self.created);
        let mut deleted = 0;
        for body in created {
            if referenced.contains(&body.raw()) {
                self.created.push(body);
            } else if self.kernel.delete(body).is_ok() {
                self.meshes.remove(&body.raw());
                deleted += 1;
            }
        }
        deleted
    }
}

/// A document as a file holds it, before anything has been built from it.
///
/// The counterpart of [`w3d_kernel::Import`] one level up: something arrived
/// from outside claiming to be a tree, and there is exactly one rule it has to
/// satisfy before any of it lands. Keeping that rule here rather than in the
/// reader is deliberate — the document is what must not be built broken, and
/// this is testable with no file, no zip and no JSON anywhere near it.
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub tolerance: Tolerance,
    pub quality: Quality,
    /// What the file said one of its numbers means, or `None` where it did not
    /// say — which is every version-1 file.
    pub unit: Option<Unit>,
    /// The identity the next node created in the rebuilt document must take.
    pub next_uid: Uid,
    /// **Parents before children**, and in the order they are to be drawn.
    pub nodes: Vec<LoadedNode>,
}

/// One node as a file holds it: an identity, a place in the tree, and the
/// geometry it stands for — or none, where it is a group.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedNode {
    pub uid: Uid,
    pub name: String,
    /// `None` for a group: structure, with no solid under it. A body must be
    /// one this document's kernel just produced, because a [`Body`] means
    /// nothing to any other kernel.
    pub body: Option<Body>,
    pub visible: bool,
    /// See [`Node::color`].
    pub color: Option<[u8; 3]>,
    /// See [`Node::joint`].
    pub joint: Option<Joint>,
    /// See [`Node::shape`].
    pub shape: Option<Box<Shape>>,
    pub sketch: Option<Box<Sketch>>,
    /// See [`Node::drawing`].
    pub drawing: Option<Box<Drawing>>,
    /// The node this one sits inside, by identity, and always one that appears
    /// **earlier in the list** — see [`Loaded::validate`].
    pub parent: Option<Uid>,
}

impl Loaded {
    /// The structural rule of a document's tree, and the whole of it.
    ///
    /// Returns the first breach as a sentence naming the entry at fault, so
    /// that a refusal points at a node rather than at the file. Four things,
    /// and each of them is a way a document could be built that nothing
    /// downstream survives:
    ///
    /// - **Every node has an identity.** `0` is what an unplaced node carries,
    ///   so a file offering it is offering a node with no name to be referred
    ///   to by.
    /// - **No two nodes share one.** Identity that is not unique is not
    ///   identity, and the second node would take the first's children.
    /// - **A parent appears earlier in the list than its children.** Stronger
    ///   than "a parent exists", and stronger on purpose: it makes a cycle
    ///   *unrepresentable* rather than detectable, so the tree can be built in
    ///   one pass with no visited set and no recursion. It is the same rule,
    ///   for the same reason, that [`w3d_kernel::Import`] carries at the seam.
    /// - **The counter is ahead of every identity present.** A file whose
    ///   counter is behind one would hand a live node's identity to the next
    ///   node created, which is the bug identity exists to prevent.
    pub fn validate(&self) -> core::result::Result<(), String> {
        let mut seen: HashMap<Uid, usize> = HashMap::with_capacity(self.nodes.len());
        for (i, node) in self.nodes.iter().enumerate() {
            if node.uid == Uid::UNASSIGNED {
                return Err(format!("node {i} has no identity"));
            }
            // The parent is looked for **before** this node is put in `seen`,
            // which is what makes "earlier in the list" exclude the node
            // itself. Doing it the other way round let a node be its own
            // parent — a one-node cycle, which is exactly the thing this rule
            // exists to make unwritable, and which the negative control caught.
            if let Some(parent) = node.parent
                && !seen.contains_key(&parent)
            {
                return Err(format!(
                    "node {i} says it is inside {parent}, which is not a node earlier in the \
                     list, so these are not a tree"
                ));
            }
            if let Some(first) = seen.insert(node.uid, i) {
                return Err(format!(
                    "node {i} and node {first} are both {}, and an identity that is not unique \
                     is not one",
                    node.uid
                ));
            }
            if node.uid >= self.next_uid {
                return Err(format!(
                    "node {i} is {} and the next identity to hand out is {}, so the next node \
                     created would be given one that is already taken",
                    node.uid, self.next_uid
                ));
            }
        }
        Ok(())
    }
}
