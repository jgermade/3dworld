//! The document on disk.
//!
//! A `.w3d` file is a **zip** containing a JSON manifest and one geometry blob
//! per body. `FORMAT.md` at the repository root is the specification; this
//! file is one implementation of it, and the specification is the thing that
//! makes the format open — not the container.
//!
//! Three decisions shape it, and each is a thing that could have gone the
//! other way:
//!
//! - **The geometry blobs are the backend's own bytes**, and the manifest
//!   records which backend wrote them. A document written by OpenCASCADE says
//!   `occt-brep-1`, and a different kernel opening it **refuses** rather than
//!   guessing. Moving geometry between kernels is what STEP is for; a native
//!   file that silently half-converts is the worst outcome a format has.
//! - **The history is not saved.** A loaded document has nothing to undo back
//!   to. Saving it would mean saving every intermediate body the history holds
//!   alive, which is most of what `collect_garbage` exists to throw away.
//! - **This is a separate crate from `w3d-core`** so that the document keeps
//!   its no-dependency property. The document does not know what a file is,
//!   and the format does not know what a GPU is.
//!
//! **Version 2** is what this writes. It adds the three things a version-1
//! file had nowhere to put, and they are one conversation rather than three:
//! a node identity that survives a save, the tree those identities let a
//! parent name, and the unit that says what the document's numbers mean. A
//! version-1 file still loads — flat, with fresh identities, and stating no
//! unit, which is exactly what it is.

mod read_3mf;
pub mod three_mf;
pub mod zip;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use w3d_core::kernel::{GeometryKernel, Quality, Tolerance, Vec3};
use w3d_core::{Document, Outline};

/// Bumped when a reader that understands version *n* could not read a file.
/// Adding an optional field does not bump it; changing what an existing field
/// means does.
///
/// Version 2 changed one: `nodes[].geometry` became optional, because a group
/// is a node with no geometry and a version-1 reader has no idea what to do
/// with an entry that has none. Everything else it added is new — `unit`,
/// `next_uid`, `nodes[].uid`, `nodes[].parent` — and would not have needed a
/// number of its own.
pub const VERSION: u32 = 2;

/// The oldest version this build can still read. A file below it is not
/// refused by this constant — nothing is that old — it is here so that the
/// reader's version arithmetic says what it means.
pub const OLDEST_UNDERSTOOD: u32 = 1;

/// The manifest's `format`, so that a zip full of something else is refused
/// before anything is interpreted.
pub const MAGIC: &str = "w3d-document";

pub const MANIFEST: &str = "manifest.json";

#[derive(Debug)]
pub enum FormatError {
    Zip(zip::ZipError),
    /// A zip, but not one of ours.
    NotADocument(String),
    /// Ours, from a future version.
    TooNew {
        found: u32,
        understood: u32,
    },
    /// Ours, written by a different kernel.
    WrongKernel {
        file: String,
        kernel: &'static str,
    },
    Malformed(String),
    /// The nodes do not make a tree — on the way in, a file's; on the way out,
    /// a document's. One variant for both because it is one property, and a
    /// writer that cannot reach every node from the roots is as broken as a
    /// file that cannot be built from.
    NotATree(String),
    Kernel(String),
}

impl core::fmt::Display for FormatError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Zip(e) => write!(f, "{e}"),
            Self::NotADocument(what) => write!(f, "not a 3dworld document: {what}"),
            Self::TooNew { found, understood } => write!(
                f,
                "this document is version {found} and this build understands {understood}"
            ),
            Self::WrongKernel { file, kernel } => write!(
                f,
                "this document's geometry is `{file}` and this build's kernel writes \
                 `{kernel}`. Export it to STEP from a build that can open it."
            ),
            Self::Malformed(what) => write!(f, "damaged document: {what}"),
            Self::NotATree(why) => write!(f, "these nodes are not a tree: {why}"),
            Self::Kernel(what) => write!(f, "the kernel refused the geometry: {what}"),
        }
    }
}

impl core::error::Error for FormatError {}

impl From<zip::ZipError> for FormatError {
    fn from(e: zip::ZipError) -> Self {
        Self::Zip(e)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CameraPose {
    pub eye: [f64; 3],
    pub target: [f64; 3],
    pub up: [f64; 3],
}

#[derive(Default, Clone, Debug)]
pub struct SaveOptions<'a> {
    pub camera: Option<CameraPose>,
    pub thumbnail_png: Option<&'a [u8]>,
}

pub struct LoadedDocument<K: GeometryKernel> {
    pub document: Document<K>,
    pub camera: Option<CameraPose>,
    pub thumbnail_png: Option<Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    /// What `GeometryKernel::geometry_format` said when this was written.
    geometry: String,
    tolerance: ToleranceEntry,
    quality: QualityEntry,
    /// Version 2. What one of this document's numbers means, as a symbol —
    /// `mm`, `cm`, `m`, `in`, `ft`. Absent where the document states nothing,
    /// which is what every version-1 file is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    /// Version 2, and required there. The identity the next node created in
    /// this document must take — saved rather than derived, because a reader
    /// resuming from the largest identity *present* would hand a deleted
    /// node's identity to a new node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_uid: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    camera: Option<CameraPose>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail: Option<String>,
    nodes: Vec<NodeEntry>,
}

#[derive(Serialize, Deserialize)]
struct ToleranceEntry {
    /// Model units below which two points are one point.
    linear: f64,
    /// Radians below which two directions are one direction.
    angular: f64,
}

#[derive(Serialize, Deserialize)]
struct QualityEntry {
    /// Maximum deviation of a chord from the true surface, in model units.
    sag: f64,
    /// Maximum angle between adjacent facet normals, in radians.
    max_angle: f64,
}

#[derive(Serialize, Deserialize)]
struct NodeEntry {
    /// Version 2, and required there: the identity that survives the save, and
    /// the thing `parent` refers to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    uid: Option<u64>,
    name: String,
    visible: bool,
    /// Optional in version 2: `#rrggbb`, sRGB. Absent means the default material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// Optional in version 2, and on a group only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    joint: Option<JointEntry>,
    /// Optional in version 2, and on a solid only: what it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shape: Option<ShapeEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sketch: Option<SketchEntry>,
    /// Optional in version 2, and where there is no geometry only: outlines that
    /// stand for themselves. To a program that does not know them it is a group
    /// with nothing in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drawing: Option<DrawingEntry>,
    /// Version 2. The `uid` of the node this one sits inside, and always one
    /// that appears **earlier** in `nodes` — which is what makes a cycle
    /// unrepresentable rather than something a reader has to detect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parent: Option<u64>,
    /// Version 2 made this optional: a group is a node with no geometry. A
    /// version-1 entry without it is damaged, because version 1 had no groups
    /// in it to be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    geometry: Option<String>,
}

/// The sections a solid was made through, and where it has been taken since.
#[derive(Serialize, Deserialize)]
struct ShapeEntry {
    /// The first three rows of the matrix from the sections to the document.
    place: [[f64; 4]; 3],
    corners: f64,
    faceted: bool,
    round_top: f64,
    round_bottom: f64,
    sections: Vec<SectionEntry>,
}

#[derive(Serialize, Deserialize)]
struct SectionEntry {
    height: f64,
    width: f64,
    depth: f64,
    right: f64,
    back: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pulled: Vec<f64>,
}

impl ShapeEntry {
    fn new(shape: &w3d_core::Shape) -> Self {
        let [a, b, c, _] = shape.place.0;
        let made = &shape.sections;
        Self {
            place: [a, b, c],
            corners: made.square,
            faceted: made.faceted,
            round_top: made.top,
            round_bottom: made.bottom,
            sections: made
                .list
                .iter()
                .map(|s| SectionEntry {
                    height: s.height,
                    width: s.width,
                    depth: s.depth,
                    right: s.right,
                    back: s.back,
                    pulled: s.pulled.clone(),
                })
                .collect(),
        }
    }

    /// `None` for sections no solid could be made through.
    fn read(&self) -> Option<w3d_core::Shape> {
        let [a, b, c] = self.place;
        let shape = w3d_core::Shape {
            place: w3d_core::kernel::Mat4([a, b, c, [0.0, 0.0, 0.0, 1.0]]),
            sections: w3d_core::Sections {
                list: self
                    .sections
                    .iter()
                    .map(|s| w3d_core::Section {
                        height: s.height,
                        width: s.width,
                        depth: s.depth,
                        right: s.right,
                        back: s.back,
                        pulled: s.pulled.clone(),
                    })
                    .collect(),
                square: self.corners,
                faceted: self.faceted,
                top: self.round_top,
                bottom: self.round_bottom,
            },
        };
        (shape.sections.trouble().is_none() && shape.inwards().is_some()).then_some(shape)
    }
}

/// The outline a solid was pulled from, and how far.
#[derive(Serialize, Deserialize)]
struct SketchEntry {
    /// The first three rows of the matrix from its plane to the document.
    place: [[f64; 4]; 3],
    height: f64,
    outline: OutlineEntry,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    holes: Vec<OutlineEntry>,
}

#[derive(Serialize, Deserialize)]
struct DrawingEntry {
    place: [[f64; 4]; 3],
    outlines: Vec<OutlineEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum OutlineEntry {
    Rectangle { min: (f64, f64), max: (f64, f64) },
    Circle { centre: (f64, f64), radius: f64 },
    Lines(Vec<(f64, f64)>),
    Open(Vec<(f64, f64)>),
}

impl OutlineEntry {
    fn new(outline: &Outline) -> Self {
        match outline.clone() {
            Outline::Rectangle { min, max } => Self::Rectangle { min, max },
            Outline::Circle { centre, radius } => Self::Circle { centre, radius },
            Outline::Lines { corners } => Self::Lines(corners),
            Outline::Open { corners } => Self::Open(corners),
        }
    }

    fn read(&self) -> Outline {
        match self {
            &Self::Rectangle { min, max } => Outline::Rectangle { min, max },
            &Self::Circle { centre, radius } => Outline::Circle { centre, radius },
            Self::Lines(corners) => Outline::Lines {
                corners: corners.clone(),
            },
            Self::Open(corners) => Outline::Open {
                corners: corners.clone(),
            },
        }
    }
}

fn placed([a, b, c]: [[f64; 4]; 3]) -> w3d_core::kernel::Mat4 {
    w3d_core::kernel::Mat4([a, b, c, [0.0, 0.0, 0.0, 1.0]])
}

impl DrawingEntry {
    fn new(drawing: &w3d_core::Drawing) -> Self {
        let [a, b, c, _] = drawing.place.0;
        Self {
            place: [a, b, c],
            outlines: drawing.outlines.iter().map(OutlineEntry::new).collect(),
        }
    }

    fn read(&self) -> Option<w3d_core::Drawing> {
        let drawing = w3d_core::Drawing {
            place: placed(self.place),
            outlines: self.outlines.iter().map(OutlineEntry::read).collect(),
        };
        drawing.is_sound().then_some(drawing)
    }
}

impl SketchEntry {
    fn new(sketch: &w3d_core::Sketch) -> Self {
        let [a, b, c, _] = sketch.place.0;
        Self {
            place: [a, b, c],
            height: sketch.height,
            outline: OutlineEntry::new(&sketch.outline),
            holes: sketch.holes.iter().map(OutlineEntry::new).collect(),
        }
    }

    /// `None` for one no solid could be pulled from.
    fn read(&self) -> Option<w3d_core::Sketch> {
        let sketch = w3d_core::Sketch {
            place: placed(self.place),
            height: self.height,
            outline: self.outline.read(),
            holes: self.holes.iter().map(OutlineEntry::read).collect(),
        };
        let placed = self.place.iter().flatten().all(|v| v.is_finite());
        (placed && sketch.trouble().is_none()).then_some(sketch)
    }
}

/// Where a group turns: a point, two of its axes at rest, and its angles.
#[derive(Serialize, Deserialize)]
struct JointEntry {
    at: [f64; 3],
    x: [f64; 3],
    z: [f64; 3],
    pose: [f64; 3],
    /// Of a hinge: how far it closes, in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folds: Option<f64>,
    /// And how far the other way.
    #[serde(default, skip_serializing_if = "is_nought")]
    back: f64,
}

fn is_nought(v: &f64) -> bool {
    *v == 0.0
}

/// `#rrggbb` and nothing else.
fn parse_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Writes a document with default options.
pub fn save<K: GeometryKernel>(doc: &Document<K>) -> Result<Vec<u8>, FormatError> {
    save_with_options(doc, &SaveOptions::default())
}

/// Writes a document with optional camera pose and thumbnail.
pub fn save_with_options<K: GeometryKernel>(
    doc: &Document<K>,
    options: &SaveOptions<'_>,
) -> Result<Vec<u8>, FormatError> {
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut paths: BTreeMap<u32, String> = BTreeMap::new();
    let mut nodes = Vec::new();

    // Parents before children, which is the order the format requires and the
    // order a reader needs to build the tree in one pass. It is also a check:
    // a walk from the roots that does not reach every node means the document
    // holds a node nothing can see, and writing the ones it did reach would
    // lose the others quietly. Refusing to save is the visible failure.
    let order = doc.depth_first();
    if order.len() != doc.len() {
        return Err(FormatError::NotATree(format!(
            "this document has {} nodes and a walk from its roots reaches {}, so {} of them are \
             inside something that is not there",
            doc.len(),
            order.len(),
            doc.len() - order.len()
        )));
    }

    for (id, _) in order {
        let node = doc
            .node(id)
            .map_err(|e| FormatError::Malformed(e.to_string()))?;

        // A group is structure and carries no solid, so there is nothing here
        // to serialise — asking the kernel to save `GROUP_BODY` would refuse
        // the whole document. Since version 2 it is still *written*: an entry
        // with a name, an identity and no `geometry`. That is the whole of what
        // a tree in a file needs, and it is why `geometry` had to become
        // optional and the version had to move.
        let geometry = if node.is_group() {
            None
        } else {
            let raw = node.body.raw();
            Some(match paths.get(&raw) {
                Some(path) => path.clone(),
                None => {
                    let bytes = doc
                        .kernel()
                        .save_body(node.body)
                        .map_err(|e| FormatError::Kernel(e.to_string()))?;
                    let path = format!("geometry/{}.bin", paths.len());
                    entries.insert(path.clone(), bytes);
                    paths.insert(raw, path.clone());
                    path
                }
            })
        };

        let parent = match doc.parent_of(id) {
            Some(parent) => Some(
                doc.node(parent)
                    .map_err(|e| FormatError::Malformed(e.to_string()))?
                    .uid
                    .raw(),
            ),
            None => None,
        };

        nodes.push(NodeEntry {
            uid: Some(node.uid.raw()),
            name: node.name.clone(),
            visible: node.visible,
            color: node
                .color
                .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}")),
            joint: node.joint.map(|j| {
                let [at, x, z, pose] = [j.at, j.x, j.z, j.pose].map(|v| [v.x, v.y, v.z]);
                JointEntry {
                    at,
                    x,
                    z,
                    pose,
                    folds: j.folds,
                    back: j.back,
                }
            }),
            shape: node.shape.as_deref().map(ShapeEntry::new),
            sketch: node.sketch.as_deref().map(SketchEntry::new),
            drawing: node.drawing.as_deref().map(DrawingEntry::new),
            parent,
            geometry,
        });
    }

    let thumbnail_path = if let Some(thumb_bytes) = options.thumbnail_png {
        let path = String::from("thumbnail.png");
        entries.insert(path.clone(), thumb_bytes.to_vec());
        Some(path)
    } else {
        None
    };

    let tolerance = doc.tolerance();
    let quality = doc.quality();
    let manifest = Manifest {
        format: String::from(MAGIC),
        version: VERSION,
        geometry: String::from(doc.kernel().geometry_format()),
        unit: doc.unit().map(|u| String::from(u.symbol())),
        next_uid: Some(doc.next_uid().raw()),
        tolerance: ToleranceEntry {
            linear: tolerance.linear,
            angular: tolerance.angular,
        },
        quality: QualityEntry {
            sag: quality.sag,
            max_angle: quality.max_angle,
        },
        camera: options.camera.clone(),
        thumbnail: thumbnail_path,
        nodes,
    };
    let json =
        serde_json::to_vec_pretty(&manifest).map_err(|e| FormatError::Malformed(e.to_string()))?;
    entries.insert(String::from(MANIFEST), json);

    Ok(zip::write(&entries)?)
}

/// Reads a document, using `kernel` to bring its geometry back.
pub fn load<K: GeometryKernel>(kernel: K, bytes: &[u8]) -> Result<Document<K>, FormatError> {
    Ok(load_with_metadata(kernel, bytes)?.document)
}

/// The manifest, checked for being ours and not too new — everything a reader
/// can say about a file before it has a kernel to open it with.
fn read_manifest(entries: &BTreeMap<String, Vec<u8>>) -> Result<Manifest, FormatError> {
    let raw = entries
        .get(MANIFEST)
        .ok_or_else(|| FormatError::NotADocument(format!("no {MANIFEST}")))?;
    let manifest: Manifest = serde_json::from_slice(raw)
        .map_err(|e| FormatError::NotADocument(format!("the manifest is not ours: {e}")))?;
    if manifest.format != MAGIC {
        return Err(FormatError::NotADocument(format!(
            "the manifest says `{}`",
            manifest.format
        )));
    }
    if manifest.version > VERSION {
        return Err(FormatError::TooNew {
            found: manifest.version,
            understood: VERSION,
        });
    }
    Ok(manifest)
}

/// Which kernel's geometry a document holds — `truck-json-1`, `occt-brep-1` —
/// read from its manifest without opening a single body.
///
/// For a reader that has more than one kernel and has to choose before it
/// loads: the browser's worker, which fetches OpenCASCADE only for a document
/// that needs it. A reader with one kernel does not need this — `load`
/// refuses a mismatch by name — and a reader that picks by this and then
/// loads still gets that refusal if the two disagree.
pub fn geometry_of(bytes: &[u8]) -> Result<String, FormatError> {
    Ok(read_manifest(&zip::read(bytes)?)?.geometry)
}

/// Reads a document along with metadata (camera pose, thumbnail).
pub fn load_with_metadata<K: GeometryKernel>(
    mut kernel: K,
    bytes: &[u8],
) -> Result<LoadedDocument<K>, FormatError> {
    let entries = zip::read(bytes)?;
    let manifest = read_manifest(&entries)?;
    if manifest.geometry != kernel.geometry_format() {
        return Err(FormatError::WrongKernel {
            file: manifest.geometry,
            kernel: kernel.geometry_format(),
        });
    }

    let thumbnail_png = manifest
        .thumbnail
        .as_ref()
        .and_then(|path| entries.get(path).cloned());

    // The version selects the shape of what follows. A version-1 file has no
    // identities, no tree and no unit in it, and the honest thing to do with
    // one is to read it as what it is rather than to invent the three: fresh
    // identities, every node a root, and a document that states no unit —
    // because a version-1 document did not state one and claiming millimetres
    // on its behalf is a guess with somebody's dimensions attached.
    let version_two = manifest.version >= 2;

    let unit = match (version_two, &manifest.unit) {
        (true, Some(symbol)) => Some(w3d_core::Unit::from_symbol(symbol).ok_or_else(|| {
            FormatError::Malformed(format!(
                "this document is in `{symbol}`, which this build does not know"
            ))
        })?),
        _ => None,
    };

    let mut bodies: BTreeMap<String, w3d_core::kernel::Body> = BTreeMap::new();
    let mut nodes = Vec::new();
    for (i, entry) in manifest.nodes.iter().enumerate() {
        let body = match &entry.geometry {
            Some(path) => {
                let body = match bodies.get(path) {
                    Some(body) => *body,
                    None => {
                        let blob = entries
                            .get(path)
                            .ok_or_else(|| FormatError::Malformed(format!("{path} is missing")))?;
                        let body = kernel
                            .load_body(blob)
                            .map_err(|e| FormatError::Kernel(e.to_string()))?;
                        bodies.insert(path.clone(), body);
                        body
                    }
                };
                Some(body)
            }
            // A node with no geometry is a group, and version 1 had none: an
            // entry without geometry in a version-1 file is damage, not a
            // group, and reading it as one would invent structure.
            None if version_two => None,
            None => {
                return Err(FormatError::Malformed(format!(
                    "node {i} names no geometry, and a version-1 document has nothing else a \
                     node can be"
                )));
            }
        };

        let uid = if version_two {
            w3d_core::Uid::from_raw(entry.uid.ok_or_else(|| {
                FormatError::Malformed(format!("node {i} has no `uid`, and version 2 requires one"))
            })?)
        } else {
            // One-based, so that `0` keeps meaning "not in a document yet".
            w3d_core::Uid::from_raw(i as u64 + 1)
        };

        nodes.push(w3d_core::LoadedNode {
            uid,
            name: entry.name.clone(),
            body,
            visible: entry.visible,
            color: match &entry.color {
                Some(text) => Some(parse_color(text).ok_or_else(|| {
                    FormatError::Malformed(format!(
                        "node {i} has a colour that is not #rrggbb: {text}"
                    ))
                })?),
                None => None,
            },
            joint: match &entry.joint {
                Some(j) => {
                    let [at, x, z, pose] =
                        [j.at, j.x, j.z, j.pose].map(|[x, y, z]| Vec3::new(x, y, z));
                    let joint = w3d_core::Joint {
                        at,
                        x,
                        z,
                        pose,
                        folds: j.folds,
                        back: j.back,
                    };
                    if entry.geometry.is_some() || !joint.is_sound() {
                        return Err(FormatError::Malformed(format!(
                            "node {i} has a joint that is not one: a group has it, and it needs a \
                             place and two directions"
                        )));
                    }
                    Some(joint)
                }
                None => None,
            },
            shape: match &entry.shape {
                Some(s) => {
                    let shape = s.read().filter(|_| entry.geometry.is_some());
                    Some(Box::new(shape.ok_or_else(|| {
                        FormatError::Malformed(format!(
                            "node {i} has a shape that no solid could have been made from"
                        ))
                    })?))
                }
                None => None,
            },
            sketch: match &entry.sketch {
                Some(s) => {
                    let sketch = s.read().filter(|_| entry.geometry.is_some());
                    Some(Box::new(sketch.ok_or_else(|| {
                        FormatError::Malformed(format!(
                            "node {i} has a sketch that no solid could have been pulled from"
                        ))
                    })?))
                }
                None => None,
            },
            drawing: match &entry.drawing {
                Some(d) => {
                    let drawing = d.read().filter(|_| entry.geometry.is_none());
                    Some(Box::new(drawing.ok_or_else(|| {
                        FormatError::Malformed(format!("node {i} has a drawing that is not one"))
                    })?))
                }
                None => None,
            },
            parent: if version_two {
                entry.parent.map(w3d_core::Uid::from_raw)
            } else {
                None
            },
        });
    }

    let next_uid = if version_two {
        w3d_core::Uid::from_raw(manifest.next_uid.ok_or_else(|| {
            FormatError::Malformed(String::from(
                "this document has no `next_uid`, and version 2 requires one",
            ))
        })?)
    } else {
        w3d_core::Uid::from_raw(manifest.nodes.len() as u64 + 1)
    };

    let document = Document::from_loaded(
        kernel,
        w3d_core::Loaded {
            tolerance: Tolerance::new(manifest.tolerance.linear, manifest.tolerance.angular),
            quality: Quality::new(manifest.quality.sag, manifest.quality.max_angle),
            unit,
            next_uid,
            nodes,
        },
    )
    .map_err(|e| match e {
        w3d_core::DocumentError::NotATree(why) => FormatError::NotATree(why),
        other => FormatError::Malformed(other.to_string()),
    })?;

    Ok(LoadedDocument {
        document,
        camera: manifest.camera,
        thumbnail_png,
    })
}
