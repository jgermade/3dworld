//! The seam.
//!
//! Everything above this crate — the document, history, selection, rendering,
//! the modeller itself — is written against [`GeometryKernel`] and knows
//! nothing about which backend is underneath. That is what makes the kernel
//! decision reversible; see `AGENTS.md` § Rules that are not style.
//!
//! Two properties of the contract are load-bearing and easy to lose:
//!
//! - **Bodies are immutable.** Every operation produces a new [`Body`] and
//!   leaves its operands intact. Undo is then a matter of keeping the old
//!   handle, not of inverting an operation — which is the only version of undo
//!   a B-rep kernel can implement honestly.
//! - **Tolerance is an argument.** No operation reads a global epsilon, and no
//!   crate above this one invents one.

pub mod math;

#[cfg(feature = "conformance")]
pub mod conformance;

use core::fmt;

pub use math::{Aabb, Mat4, Vec3};

/// An opaque handle to a solid owned by a backend.
///
/// It is deliberately not an index into anything a caller can reach. Backends
/// mint these with [`Body::from_raw`]; nobody else calls it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Body(u32);

impl Body {
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Body {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "body#{}", self.0)
    }
}

/// How close is "the same".
///
/// Carried explicitly through every predicate. A kernel that reads a global
/// epsilon cannot be asked the same question twice at two scales, and a
/// document at millimetre scale and one at metre scale are the same question
/// at two scales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    /// Distance below which two points are one point, in model units.
    pub linear: f64,
    /// Angle below which two directions are one direction, in radians.
    pub angular: f64,
}

impl Tolerance {
    pub const fn new(linear: f64, angular: f64) -> Self {
        Self { linear, angular }
    }

    /// The default a *document* starts with — not a constant any predicate may
    /// reach for. Millimetre-scale modelling, matching OCCT's own default.
    pub const fn document_default() -> Self {
        Self::new(1.0e-7, 1.0e-5)
    }
}

/// How finely to approximate curved geometry for display.
///
/// This is display quality, not model precision: it is allowed to be coarse,
/// and changing it must never change the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// Maximum deviation of a chord from the true surface, in model units.
    pub sag: f64,
    /// Maximum angle between adjacent facet normals, in radians.
    pub max_angle: f64,
}

impl Quality {
    pub const fn new(sag: f64, max_angle: f64) -> Self {
        Self { sag, max_angle }
    }

    pub const fn display_default() -> Self {
        Self::new(0.01, 0.35)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BooleanOp {
    Union,
    Difference,
    Intersection,
}

/// A 2D planar profile on the XY plane centred at origin, suitable for linear extrusion or revolution.
///
/// `Rectangle` and `Circle` are centred on the origin; a `Polygon`'s vertices
/// say where it is, in the same plane.
#[derive(Clone, Debug, PartialEq)]
pub enum Profile {
    Rectangle {
        width: f64,
        height: f64,
    },
    Circle {
        radius: f64,
    },
    Polygon {
        vertices: Vec<(f64, f64)>,
    },
    /// One closed curve with no corners, through these points in order. Its
    /// side is a single face, where a polygon's is one for each edge. Needs
    /// [`Capability::SmoothProfile`].
    Smooth {
        vertices: Vec<(f64, f64)>,
    },
    /// One closed line with corners, straight between two of them that are next
    /// to each other and a curve through the points that lie between two that
    /// are not. `along` is zero for a corner, and for the others how much of the
    /// way it is to the next one: two outlines with the same points between two
    /// corners, as far along, have the very same line there. Needs
    /// [`Capability::SmoothProfile`].
    Outline {
        vertices: Vec<(f64, f64)>,
        along: Vec<f64>,
    },
}

impl Profile {
    /// Whether this describes a region at all, checked once here rather than
    /// once per backend.
    ///
    /// Every operation that takes a profile — [`GeometryKernel::extrude`],
    /// `revolve`, `sweep`, `loft` — needs the same three things of it, and none
    /// of them is about the backend: a positive size, at least three corners,
    /// and an outline that does not cross itself. The last is the one worth
    /// having in one place. A bowtie has no inside: the two halves wind
    /// opposite ways, its signed area is zero, and what a kernel builds from it
    /// is whatever its sweeper happens to do — a solid with no volume, or one
    /// folded through itself. "Inside" is the thing a profile is *for*, so a
    /// profile that does not define one is [`KernelError::Degenerate`] and the
    /// contract says so.
    pub fn validate(&self) -> Result<()> {
        self.check(polygon_crosses_itself)
    }

    /// The same, but it may touch itself: two sides of it in one place, as
    /// where a slot begins, with no width yet.
    pub fn validate_touching(&self) -> Result<()> {
        self.check(|vertices| any_two(vertices, segments_go_through))
    }

    fn check(&self, crosses_itself: impl Fn(&[(f64, f64)]) -> bool) -> Result<()> {
        match self {
            Self::Rectangle { width, height } => {
                if *width <= 0.0 || *height <= 0.0 || width.is_nan() || height.is_nan() {
                    return Err(KernelError::Degenerate(
                        "a profile's width and height must be positive",
                    ));
                }
            }
            Self::Circle { radius } => {
                if *radius <= 0.0 || radius.is_nan() {
                    return Err(KernelError::Degenerate(
                        "a profile's radius must be positive",
                    ));
                }
            }
            // The points of a smooth one are held to what a polygon's are.
            // The curve between them bulges a little further, and two sides
            // nearly touching could cross; that is the backend's to refuse.
            Self::Polygon { vertices }
            | Self::Smooth { vertices }
            | Self::Outline { vertices, .. } => {
                if let Self::Outline { along, .. } = self {
                    // From a corner each is further along than the one before.
                    let goes_on = |i: usize| {
                        let next = along[(i + 1) % along.len()];
                        next == 0.0 || (next > along[i] && next < 1.0)
                    };
                    if along.len() != vertices.len()
                        || !along.contains(&0.0)
                        || !(0..along.len()).all(goes_on)
                    {
                        return Err(KernelError::Degenerate(
                            "an outline has to say which of its points are corners",
                        ));
                    }
                }
                if vertices.len() < 3 {
                    return Err(KernelError::Degenerate(
                        "a polygon profile needs at least three vertices",
                    ));
                }
                if polygon_area(vertices).abs() <= 0.0 {
                    return Err(KernelError::Degenerate(
                        "a polygon profile encloses no area",
                    ));
                }
                if crosses_itself(vertices) {
                    return Err(KernelError::Degenerate(
                        "a polygon profile crosses itself, so it has no inside",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Twice the signed area of a polygon profile, and zero for the others.
    /// Positive is counter-clockwise, which is the winding a backend wants
    /// before it sweeps the profile into a solid — a sketch is drawn in
    /// whichever direction the user's mouse went.
    pub fn signed_area(&self) -> f64 {
        match self {
            Self::Polygon { vertices }
            | Self::Smooth { vertices }
            | Self::Outline { vertices, .. } => polygon_area(vertices) / 2.0,
            _ => 0.0,
        }
    }
}

/// Twice the signed area, by the shoelace formula.
fn polygon_area(vertices: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..vertices.len() {
        let (x0, y0) = vertices[i];
        let (x1, y1) = vertices[(i + 1) % vertices.len()];
        sum += x0 * y1 - x1 * y0;
    }
    sum
}

/// Whether any two non-adjacent edges of the outline meet.
///
/// Quadratic in the number of vertices, which is the right trade for a sketch:
/// a few dozen points, once, at the moment a solid is built.
fn polygon_crosses_itself(vertices: &[Point2]) -> bool {
    any_two(vertices, segments_cross)
}

fn any_two(vertices: &[Point2], cross: fn(Point2, Point2, Point2, Point2) -> bool) -> bool {
    let n = vertices.len();
    let seg = |i: usize| (vertices[i], vertices[(i + 1) % n]);
    for i in 0..n {
        for j in (i + 1)..n {
            // Edges that share a vertex touch by construction, and the first
            // and last edge share one too.
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (a, b) = seg(i);
            let (c, d) = seg(j);
            if cross(a, b, c, d) {
                return true;
            }
        }
    }
    false
}

type Point2 = (f64, f64);

/// Which side of the line from one point through another a third is on.
fn side((px, py): Point2, (qx, qy): Point2, (rx, ry): Point2) -> i32 {
    let v = (qx - px) * (ry - py) - (qy - py) * (rx - px);
    if v > 0.0 {
        1
    } else if v < 0.0 {
        -1
    } else {
        0
    }
}

/// Whether each has the other's two ends on either side of it.
fn segments_go_through(a: Point2, b: Point2, c: Point2, d: Point2) -> bool {
    side(c, d, a) * side(c, d, b) < 0 && side(a, b, c) * side(a, b, d) < 0
}

fn segments_cross(a: Point2, b: Point2, c: Point2, d: Point2) -> bool {
    let (d1, d2) = (side(c, d, a), side(c, d, b));
    let (d3, d4) = (side(a, b, c), side(a, b, d));
    if segments_go_through(a, b, c, d) {
        return true;
    }
    // Collinear overlap: a zero on both sides of one segment, and the point
    // inside the other's extent. Two edges of a sketch that double back along
    // each other enclose nothing, and are as much of a crossing as an X.
    let on = |(px, py): Point2, (qx, qy): Point2, (rx, ry): Point2| {
        rx.min(px) - 1.0e-12 <= qx
            && qx <= rx.max(px) + 1.0e-12
            && ry.min(py) - 1.0e-12 <= qy
            && qy <= ry.max(py) + 1.0e-12
    };
    (d1 == 0 && on(c, a, d))
        || (d2 == 0 && on(c, b, d))
        || (d3 == 0 && on(a, c, b))
        || (d4 == 0 && on(a, d, b))
}

/// A 3D sketch plane with an origin point and orthogonal X/Y basis vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SketchPlane {
    pub origin: Vec3,
    pub x_axis: Vec3,
    pub y_axis: Vec3,
}

impl Default for SketchPlane {
    fn default() -> Self {
        Self {
            origin: Vec3::ZERO,
            x_axis: Vec3::X,
            y_axis: Vec3::Y,
        }
    }
}

/// Counts only. Anything richer belongs behind a method on the trait, so that
/// no caller starts pattern-matching on a backend's own topology types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Topology {
    pub solids: u32,
    pub faces: u32,
    pub edges: u32,
    pub vertices: u32,
}

/// Triangles for the GPU, and the only place `f32` appears in this crate.
///
/// `face_of_triangle` is what makes ID-buffer picking and per-face selection
/// possible at all, so it is part of the contract rather than an extra: a
/// backend that cannot say which face a triangle came from cannot drive the
/// modeller.
///
/// **Triangles wind counter-clockwise seen from outside the body, and normals
/// point out of it.** That was the renderer's assumption from the first frame
/// and nothing said it, so a backend could satisfy every other line of this
/// contract while handing back a solid turned inside out — which one did, for
/// a fortnight, on every sphere and every cylinder it made. The conformance
/// suite's geometry half now asks the question the convention implies: the
/// volume these triangles enclose is positive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub face_of_triangle: Vec<u32>,
    pub line_positions: Vec<[f32; 3]>,
    pub line_indices: Vec<u32>,
    /// Which topological edge each wireframe segment came from — the same
    /// promise `face_of_triangle` makes, one dimension down, and the reason a
    /// blend can name an edge at all.
    ///
    /// A picked segment is a segment of *something*; without this the only
    /// thing a caller can say about it is where it is in space, and the only
    /// blend it can ask for is the one that rounds everything. It is empty, or
    /// exactly [`Mesh::line_count`] long — never partly filled, because a
    /// caller that has to test each lookup will stop testing.
    pub edge_of_line: Vec<u32>,
}

/// Calculated geometry metrics for a specific topological face on a mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceMetrics {
    pub face_id: u32,
    pub area: f64,
    pub normal: Vec3,
    pub centroid: Vec3,
    pub triangle_count: usize,
}

impl Mesh {
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn line_count(&self) -> usize {
        self.line_indices.len() / 2
    }

    /// The topological edge wireframe segment `line` belongs to, or `None` when
    /// this backend does not say.
    ///
    /// `None` is the honest answer for a mesh whose lines were invented by
    /// [`Mesh::line_edges`]'s fallback: those are triangle boundaries, not
    /// edges, and a blend asked for one of them would blend something nobody
    /// picked.
    pub fn edge_of_line(&self, line: usize) -> Option<u32> {
        if self.edge_of_line.len() == self.line_count() {
            self.edge_of_line.get(line).copied()
        } else {
            None
        }
    }

    /// Returns the wireframe line positions and indices.
    /// Falls back to extracting face boundary feature edges if line_indices is empty.
    pub fn line_edges(&self) -> (&[[f32; 3]], Vec<u32>) {
        if !self.line_positions.is_empty() && !self.line_indices.is_empty() {
            (&self.line_positions, self.line_indices.clone())
        } else {
            let mut edge_map = std::collections::HashMap::new();
            let num_triangles = self.triangle_count();
            for t in 0..num_triangles {
                let f_id = self.face_of_triangle.get(t).copied().unwrap_or(0);
                let i0 = self.indices[t * 3];
                let i1 = self.indices[t * 3 + 1];
                let i2 = self.indices[t * 3 + 2];
                for (a, b) in [(i0, i1), (i1, i2), (i2, i0)] {
                    let key = if a < b { (a, b) } else { (b, a) };
                    edge_map.entry(key).or_insert_with(Vec::new).push(f_id);
                }
            }
            let mut line_indices = Vec::new();
            for ((a, b), faces) in edge_map {
                if faces.len() == 1 || faces.iter().any(|f| *f != faces[0]) {
                    line_indices.push(a);
                    line_indices.push(b);
                }
            }
            (&self.positions, line_indices)
        }
    }

    /// Computes area, average unit normal, centroid, and triangle count for a
    /// specific face id. Returns `None` if no triangles correspond to the face id.
    pub fn face_metrics(&self, face_id: u32) -> Option<FaceMetrics> {
        let n_triangles = self.triangle_count();
        if self.face_of_triangle.len() < n_triangles {
            return None;
        }

        let mut total_area = 0.0;
        let mut normal_sum = Vec3::ZERO;
        let mut centroid_sum = Vec3::ZERO;
        let mut count = 0;

        for i in 0..n_triangles {
            if self.face_of_triangle[i] != face_id {
                continue;
            }
            let idx0 = self.indices[3 * i] as usize;
            let idx1 = self.indices[3 * i + 1] as usize;
            let idx2 = self.indices[3 * i + 2] as usize;
            if idx0 >= self.positions.len()
                || idx1 >= self.positions.len()
                || idx2 >= self.positions.len()
            {
                continue;
            }

            let p0 = Vec3::new(
                f64::from(self.positions[idx0][0]),
                f64::from(self.positions[idx0][1]),
                f64::from(self.positions[idx0][2]),
            );
            let p1 = Vec3::new(
                f64::from(self.positions[idx1][0]),
                f64::from(self.positions[idx1][1]),
                f64::from(self.positions[idx1][2]),
            );
            let p2 = Vec3::new(
                f64::from(self.positions[idx2][0]),
                f64::from(self.positions[idx2][1]),
                f64::from(self.positions[idx2][2]),
            );

            let cross = (p1 - p0).cross(p2 - p0);
            let triangle_area = 0.5 * cross.length();
            total_area += triangle_area;

            let tri_centroid = (p0 + p1 + p2) * (1.0 / 3.0);
            centroid_sum = centroid_sum + tri_centroid * triangle_area;

            if let Some(norm) = cross.normalize(1e-12) {
                normal_sum = normal_sum + norm * triangle_area;
            }
            count += 1;
        }

        if count == 0 {
            return None;
        }

        let normal = normal_sum
            .normalize(1e-12)
            .unwrap_or(Vec3::new(0.0, 0.0, 1.0));
        let centroid = if total_area > 1e-12 {
            centroid_sum * (1.0 / total_area)
        } else {
            Vec3::ZERO
        };

        Some(FaceMetrics {
            face_id,
            area: total_area,
            normal,
            centroid,
            triangle_count: count,
        })
    }
}

/// What a *build* will never do, so a caller can ask before offering it.
///
/// [`GeometryKernel::does_geometry`] is one bit, and it answers the only
/// question the conformance suite had: whether to weigh an answer or merely
/// check its shape. A **button** asks a different question, and by 2026-09-18
/// there were seven of them behind that one bit — a user pressing Shell on the
/// browser build found out it was not there by reading the status bar, which
/// is finding out by pressing.
///
/// # What this can and cannot answer
///
/// It answers *"this build never does X"*. It does **not** answer *"this build
/// will do X to this solid"*, and the difference is not a gap to be closed
/// later — it is the reason the status bar still has to report a decline.
///
/// `TruckKernel` runs a boolean, so no capability here is missing for it; it
/// declines a boolean on a body with a pole, and declines two boxes that share
/// a coplanar face, and both of those are *this operand, today*. A query that
/// tried to cover them would have to be handed the operands, at which point it
/// is the operation with the work removed — and a backend would have two code
/// paths that must agree about what it can do, which is one more than can be
/// kept true. So: a capability is a property of the build, answerable with no
/// arguments, and stable for the life of the process.
///
/// Both halves are checked. `conformance` probes every capability on every
/// backend and requires the answer and the behaviour to agree **in both
/// directions**: a `false` that the operation then performs is as much a lie as
/// a `true` that answers [`KernelError::Unsupported`]. Only `Unsupported`
/// counts as the contradiction — a probe that comes back `Degenerate` or
/// `Failed` was *attempted*, which is what `true` claimed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Capability {
    /// Rounding and bevelling an edge: [`GeometryKernel::fillet`],
    /// [`GeometryKernel::chamfer`], [`GeometryKernel::fillet_edges`] and
    /// [`GeometryKernel::chamfer_edges`].
    ///
    /// **One capability for four methods, because the contract already binds
    /// them into one.** A backend answers `Unsupported` from all four or from
    /// none; splitting the query would let a build claim two and decline two,
    /// and describe a state the seam forbids.
    Blend,
    /// Hollowing a solid: [`GeometryKernel::shell`]. Needs an offset surface,
    /// which is a feature a kernel has or has not.
    Shell,
    /// Sweeping a profile along a path that **turns** — three or more points.
    ///
    /// Named for the bend, not for the sweep, because a sweep along a straight
    /// line is a different operation with the same name and `TruckKernel` does
    /// it. A backend that declines this still sweeps; a caller offering a
    /// polyline path is the one that has to ask.
    BentSweep,
    /// Lofting through **more than two** sections.
    ///
    /// Named the same way and for the same reason: two sections is a homotopy
    /// between two wires, three is that plus a stitch, and a backend can have
    /// the first without the second.
    MultiSectionLoft,
    /// Lofts one on top of another as one solid: [`GeometryKernel::stack`].
    SteppedLoft,
    /// A profile that is one curve: [`Profile::Smooth`], in every operation
    /// that takes a profile.
    SmoothProfile,
    /// Reading a STEP file: [`GeometryKernel::import_step`].
    StepImport,
    /// Writing one: [`GeometryKernel::export_step`].
    ///
    /// Separate from [`Capability::StepImport`] although no backend yet has one
    /// without the other, because they are separate methods with separate
    /// failure modes and the conformance check that ties them together is
    /// better as a check than as a missing enum variant.
    StepExport,
    /// Whether a tessellation says which topological edge a wireframe segment
    /// came from — [`Mesh::edge_of_line`].
    ///
    /// **Not an operation, and it is here because a button needs it.** Turning
    /// a click into a per-edge blend takes two capabilities, not one: the
    /// backend must blend a named edge *and* be able to name the edge that was
    /// clicked. `FakeKernel` has the first and not the second, which is the
    /// case that proves the two are not the same question.
    EdgeIdentity,
}

impl Capability {
    /// Every capability, for a caller that reports on all of them — the
    /// conformance probe, and a build's own "what can this do" line.
    ///
    /// An array rather than an iterator so that adding a variant without
    /// adding it here is a length mismatch at compile time.
    pub const ALL: [Capability; 9] = [
        Capability::Blend,
        Capability::Shell,
        Capability::BentSweep,
        Capability::MultiSectionLoft,
        Capability::SteppedLoft,
        Capability::SmoothProfile,
        Capability::StepImport,
        Capability::StepExport,
        Capability::EdgeIdentity,
    ];

    /// What a user is missing, in words, for a tooltip on a disabled button or
    /// a line in a status bar.
    ///
    /// Phrased as the absence rather than the feature, because that is the
    /// sentence a disabled control owes: not "blending", but "this build
    /// cannot round or bevel an edge".
    pub fn absence(self) -> &'static str {
        match self {
            Capability::Blend => "this build cannot round or bevel an edge",
            Capability::Shell => "this build cannot hollow a solid",
            Capability::BentSweep => "this build sweeps along a straight path only",
            Capability::MultiSectionLoft => "this build lofts between two profiles only",
            Capability::SteppedLoft => "this build cannot make a solid with steps in one go",
            Capability::SmoothProfile => "this build cannot draw a smooth outline",
            Capability::StepImport => "this build cannot read a STEP file",
            Capability::StepExport => "this build cannot write a STEP file",
            Capability::EdgeIdentity => "this build cannot say which edge a line belongs to",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Capability::Blend => "blend",
            Capability::Shell => "shell",
            Capability::BentSweep => "bent sweep",
            Capability::MultiSectionLoft => "multi-section loft",
            Capability::SteppedLoft => "stepped loft",
            Capability::SmoothProfile => "smooth profile",
            Capability::StepImport => "STEP import",
            Capability::StepExport => "STEP export",
            Capability::EdgeIdentity => "edge identity",
        };
        f.write_str(s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum KernelError {
    /// The handle was never valid, or has been deleted.
    UnknownBody(Body),
    /// The input could not describe a solid — a zero radius, a negative extent.
    Degenerate(&'static str),
    /// A real operation this backend does not implement.
    Unsupported(&'static str),
    /// The operation was attempted and failed. Backends put their own message
    /// here; it is for a log, never for a caller to match on.
    Failed(String),
}

impl fmt::Display for KernelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownBody(b) => write!(f, "unknown or deleted {b}"),
            Self::Degenerate(what) => write!(f, "degenerate input: {what}"),
            Self::Unsupported(what) => write!(f, "unsupported by this kernel: {what}"),
            Self::Failed(msg) => write!(f, "kernel operation failed: {msg}"),
        }
    }
}

impl core::error::Error for KernelError {}

pub type Result<T> = core::result::Result<T, KernelError>;

/// What a backend must provide for the modeller above it to work.
///
/// Kept narrow on purpose. Every method here is a method some backend has to
/// implement well, so a short list is a short list of things that can be
/// wrong. Widen it when the modeller genuinely needs a capability — declared
/// here first, then implemented, then used.
pub trait GeometryKernel {
    /// For logs and for the conformance report. Not for branching on.
    fn name(&self) -> &'static str;

    /// Whether this backend's answers are geometry, or bookkeeping in the
    /// shape of geometry.
    ///
    /// `FakeKernel` answers every method in this contract without doing any
    /// geometry at all — a bounding box for a bounds, a box's mesh for a
    /// tessellation, a retained tree for a boolean — and that is what makes
    /// `core/`, `format/` and `app/` testable with no kernel installed. It is
    /// not a defect and it must not be made one.
    ///
    /// The conformance suite is in two halves because of it. The contract half
    /// runs against every backend; the geometry half — a difference removes
    /// material, a mesh encloses the volume its body has — runs only where
    /// this says `true`. Without the split, the suite either lets a bounding
    /// box pass as a boolean or fails the one backend that never claimed
    /// otherwise. There is no default: a backend says which it is.
    fn does_geometry(&self) -> bool;

    /// Whether this build does `cap` at all — see [`Capability`] for what that
    /// question means and, more to the point, what it does not.
    ///
    /// **There is no default, deliberately, and for a second reason beyond the
    /// one `does_geometry` gives.** A default would have to be `true` or
    /// `false`, and each is wrong in a way that is invisible: `true` makes a
    /// new backend claim everything until someone notices a disabled button
    /// that should be enabled — which nobody reports as a bug — and `false`
    /// makes it claim nothing, greying out controls that work. Requiring the
    /// match means a capability added to the enum stops every backend
    /// compiling, and the author of the new capability has to go and ask each
    /// one, which is the conversation this seam exists to force.
    ///
    /// Answers must not depend on the body, the arguments, or how far through
    /// the session it is: `conformance` calls this before and after the probe
    /// and requires the same answer.
    fn supports(&self, cap: Capability) -> bool;

    /// Origin-centred, `size` across.
    fn create_box(&mut self, size: Vec3) -> Result<Body>;

    /// Origin-centred.
    fn create_sphere(&mut self, radius: f64) -> Result<Body>;

    /// Origin-centred, axis along +Z.
    fn create_cylinder(&mut self, radius: f64, height: f64) -> Result<Body>;

    /// Produces a new body. `a` and `b` remain valid — see the note on
    /// immutability in the crate docs; undo depends on it.
    fn boolean(&mut self, op: BooleanOp, a: Body, b: Body, tol: Tolerance) -> Result<Body>;

    fn transform(&mut self, body: Body, m: &Mat4) -> Result<Body>;

    fn copy(&mut self, body: Body) -> Result<Body>;

    /// Releases the backend's storage. Callers must not delete a body that any
    /// history entry still refers to.
    fn delete(&mut self, body: Body) -> Result<()>;

    // The six operations below share one rule, and it is the rule this seam was
    // written for: **an operation a backend cannot perform says so.**
    // [`KernelError::Unsupported`] is a conforming answer from every one of
    // them, and returning the body unchanged — or a primitive of roughly the
    // right size — is not. It reads as a rule about honesty and it is really a
    // rule about *checks*: a suite can weigh an answer against arithmetic and
    // cannot weigh one against an intention, so a backend that substitutes
    // passes everything until somebody looks at the screen. Every one of these
    // did substitute, on both real backends, until 2026-09-14 — see
    // `RECORD/2026-09-14_00h21.a-profile-that-reaches-the-kernel.completed.md`.
    //
    // A bad *argument* is still [`KernelError::Degenerate`], and the two are
    // different sentences to a user: "this build cannot do that" sends them to
    // another build, "that radius is too big for that solid" sends them back to
    // the model.

    /// Fillets / rounds all sharp edges of a solid with the specified radius.
    ///
    /// The input `body` is unmodified; a new handle is returned for the
    /// resulting solid. If `radius <= 0.0` or exceeds the solid's bounds,
    /// returns `KernelError::Degenerate`.
    ///
    /// **Blending is declinable, and in both directions at once.** A rolling
    /// ball surface is a feature a kernel has or has not; a backend without one
    /// answers [`KernelError::Unsupported`] from `fillet` *and* `chamfer`, never
    /// from one alone — a user who can round an edge but not cut it has met a
    /// bug, not a limitation.
    fn fillet(&mut self, body: Body, radius: f64) -> Result<Body>;

    /// Chamfers / bevels all sharp edges of a solid with the specified distance.
    ///
    /// The input `body` is unmodified; a new handle is returned for the
    /// resulting solid. If `distance <= 0.0` or exceeds the solid's bounds,
    /// returns `KernelError::Degenerate`.
    ///
    /// Declinable with `fillet`, and only with it.
    fn chamfer(&mut self, body: Body, distance: f64) -> Result<Body>;

    /// Rounds *the named edges* of a solid, and leaves the rest sharp.
    ///
    /// `edges` are ids as [`Mesh::edge_of_line`] reports them — the index of
    /// the edge in the body's own edge ordering, which is the ordering
    /// [`GeometryKernel::tessellate`] numbered its wireframe against. Ids come
    /// from a tessellation of *this* body: a boolean renumbers, so an id taken
    /// before one and used after it names a different edge, exactly as a
    /// `face_id` does.
    ///
    /// **An empty `edges` is [`KernelError::Degenerate`], not "all of them".**
    /// A selection that came back empty is a bug in the caller, and the reading
    /// that blends the whole solid is the one this method exists to stop being
    /// the only option: it is what the user sees when they meant to round one
    /// corner. An id no edge has is `Degenerate` too — a bad argument, not an
    /// unsupported operation. Repeats are not an error and name one edge once;
    /// a caller mapping picked segments to edges will produce them by the
    /// dozen.
    ///
    /// Declinable exactly as [`GeometryKernel::fillet`] is, and with it: a
    /// backend with no rolling-ball surface answers [`KernelError::Unsupported`]
    /// from all four blends or from none.
    fn fillet_edges(&mut self, body: Body, edges: &[u32], radius: f64) -> Result<Body>;

    /// Bevels *the named edges* of a solid, and leaves the rest sharp.
    ///
    /// `edges`, the empty case, unknown ids and repeats are all as
    /// [`GeometryKernel::fillet_edges`] describes them. Declinable with it.
    fn chamfer_edges(&mut self, body: Body, edges: &[u32], distance: f64) -> Result<Body>;

    /// Extrudes a 2D planar profile linearly along +Z by `distance`.
    ///
    /// **The solid stands on the plane the profile was drawn on**, from `z = 0`
    /// to `z = distance`, rather than straddling it: a sketch is drawn on a face
    /// and pulled up from it. The profile is the *outline* — a
    /// [`Profile::Polygon`] extrudes to a prism over those vertices, not to a
    /// box around them.
    ///
    /// [`Profile::validate`] first: an outline that is not a region is
    /// [`KernelError::Degenerate`], by the same rule in every backend.
    fn extrude(&mut self, profile: &Profile, distance: f64) -> Result<Body>;

    /// Revolves a 2D profile around an axis passing through `axis_origin` along `axis_dir` by `angle_rad`.
    ///
    /// **The axis has to stand clear of the profile.** A profile is centred on
    /// the origin, so a turn about an axis through the origin sweeps each half
    /// of it over the other and the result covers itself twice — which is not a
    /// solid, and is [`KernelError::Degenerate`] or
    /// [`KernelError::Failed`] rather than something to interpret. Beside the
    /// axis, the volume is Pappus's: area times the distance its centroid
    /// travels.
    fn revolve(
        &mut self,
        profile: &Profile,
        axis_origin: Vec3,
        axis_dir: Vec3,
        angle_rad: f64,
    ) -> Result<Body>;

    /// Sweeps a 2D profile along a 3D path defined by `path_points`.
    ///
    /// The profile sits at the first point. A backend that can only sweep in a
    /// straight line answers [`KernelError::Unsupported`] for a path with more
    /// than two points, which is what `TruckKernel` does; the OpenCASCADE build
    /// runs the profile along the polyline as a pipe.
    fn sweep(&mut self, profile: &Profile, path_points: &[Vec3]) -> Result<Body>;

    /// Loft / transitions between multiple 2D profiles placed on specified sketch planes.
    ///
    /// One plane per profile, and at least two of each. A backend that can only
    /// join two sections answers [`KernelError::Unsupported`] for more.
    fn loft(&mut self, profiles: &[Profile], planes: &[SketchPlane]) -> Result<Body>;

    /// Several lofts one on top of another, as one solid with a step wherever
    /// one ends and the next is not the same.
    ///
    /// Each run is [`Profile::Outline`]s on parallel planes with the same
    /// normal, in the order that goes. One whose outlines go round clockwise is
    /// a hollow. Where two runs meet they have to have the *same* stretches,
    /// point by point, wherever their edges are in one place: nothing here is
    /// intersected with anything, which is why it neither guesses nor fails
    /// where a union of the same solids would. The first and the last outline
    /// of a run may touch themselves ([`Profile::validate_touching`]).
    fn stack(&mut self, runs: &[Vec<(Profile, SketchPlane)>]) -> Result<Body>;

    /// Creates a hollow/thin-walled solid by removing `face_id` with `thickness`.
    ///
    /// Needs an offset surface, which not every kernel has:
    /// [`KernelError::Unsupported`] is a conforming answer and `TruckKernel`
    /// gives it.
    fn shell(&mut self, body: Body, face_id: u32, thickness: f64) -> Result<Body>;

    fn topology(&self, body: Body) -> Result<Topology>;

    fn bounds(&self, body: Body) -> Result<Aabb>;

    fn tessellate(&self, body: Body, quality: Quality) -> Result<Mesh>;

    // ---- persistence --------------------------------------------------
    //
    // A `Body` is a handle into a backend, so a document cannot be saved by
    // writing its handles down. These three are how geometry leaves and
    // re-enters a kernel, and they are the narrowest widening that makes a
    // file possible.
    //
    // What they are deliberately **not** is an interchange format. The bytes
    // are the backend's own — OCCT writes BREP — and another backend must
    // refuse them rather than guess. That is why `geometry_format` exists and
    // why a file records it: a document written by one kernel and opened by
    // another fails with a sentence, instead of silently producing wrong
    // geometry. Moving between kernels is what STEP is for.

    /// Names the format [`GeometryKernel::save_body`] writes, for a file to
    /// record so that a different backend can refuse it.
    ///
    /// A short stable identifier with a version in it, like `occt-brep-1`.
    /// Changing what `save_body` produces means changing this, and a backend
    /// that does not keep that promise breaks every file anyone has saved.
    fn geometry_format(&self) -> &'static str;

    /// Serialises one body into bytes only this kernel need understand.
    ///
    /// Lossless: `load_body` on the result must produce a body with the same
    /// topology and the same bounds, which is what `conformance` checks.
    fn save_body(&self, body: Body) -> Result<Vec<u8>>;

    /// The inverse, producing a new body.
    ///
    /// Returns [`KernelError::Unsupported`] for bytes this kernel does not
    /// recognise and [`KernelError::Failed`] for its own bytes that are
    /// damaged — a caller can tell "wrong kernel" from "broken file", and a
    /// user deserves to know which.
    fn load_body(&mut self, bytes: &[u8]) -> Result<Body>;

    // ---- interchange --------------------------------------------------
    //
    // The pair above moves geometry *through time* — a backend's own bytes,
    // which every other backend must refuse. This pair moves it *between
    // kernels*, and it is the only thing in the contract that does. The two
    // are deliberately not one mechanism with a flag: `save_body` is lossless
    // and unreadable elsewhere, `export_step` is readable everywhere and
    // lossy, and a caller choosing between them is choosing between those two
    // sentences.
    //
    // It is also what makes the file format's refusal message honest. A `.w3d`
    // written by another kernel is refused with "export it to STEP from a
    // build that can open it", and that instruction is only true if the
    // build the user reaches for can read what the other one wrote.
    //
    // **Named for STEP, not for "an exchange format".** There is one case, and
    // an abstraction over one case hides which one it is: what a caller has to
    // know here — that units are stated in the file and nowhere else, that
    // names, history and node structure do not survive, that a solid comes
    // back with its faces renumbered — is knowledge about STEP, not about a
    // genre. A second format, if one is ever owed, gets its own pair and its
    // own paragraph of what it costs.
    //
    // **A backend may honestly not do STEP.** [`KernelError::Unsupported`]
    // from *both* of these is a conforming answer, and `conformance` requires
    // that it be both: a kernel that reads STEP but cannot write it leaves a
    // user's work stuck inside it, and one that writes but cannot read is a
    // door that only opens outwards. Half a bridge is not a bridge.

    /// Writes `bodies` into one ISO 10303-21 file — a STEP file.
    ///
    /// The unit is the backend's to state and the file's to carry: a
    /// [`Body`] is a bare number in a document that has no units, so a
    /// backend that writes STEP is deciding what those numbers meant and
    /// **must say so in the file**. Whatever it decides has to be the same
    /// decision [`GeometryKernel::import_step`] reads back, or a
    /// round-trip scales the model.
    ///
    /// Errors:
    ///
    /// - [`KernelError::Unsupported`] if this backend does not do STEP.
    /// - [`KernelError::Degenerate`] for an empty `bodies`. A STEP file with
    ///   no product in it is a file that opens with nothing in it, three
    ///   programs later, and blames the wrong one.
    /// - [`KernelError::UnknownBody`] if any handle is stale, and *before*
    ///   anything is written: a partial export is worse than a refused one.
    ///
    /// The bodies survive, like every other operation's operands.
    fn export_step(&self, bodies: &[Body]) -> Result<Vec<u8>>;

    /// Reads a STEP file, producing one body per solid in it and the assembly
    /// tree those solids sat in.
    ///
    /// One per *solid*, not one per file and not one per assembly node: the
    /// document above this crate has a node per body, and a user who imports
    /// a bracket and a bolt expects two things they can select. Curves,
    /// surfaces and free-standing shells are not solids and are dropped —
    /// this contract is about the solids.
    ///
    /// One per solid **placement**, which is not the same as one per part. An
    /// assembly holding five parts placed eighteen times imports as eighteen
    /// bodies, and the eighteen are independent: nothing here says that two of
    /// them are the same part, and nothing shares geometry between them. That
    /// is a decision rather than an oversight — a [`Body`] is what this seam
    /// deals in, and an instance of one is not a thing the contract has — and
    /// it is the reason a large assembly costs what it costs.
    ///
    /// **Never `Ok` with no bodies.** A file that imports into nothing at all
    /// is a bug report about the modeller; if there is no solid to be had, say
    /// so with [`KernelError::Failed`] and a message naming what was in the
    /// file instead.
    ///
    /// **The tree is the file's, and a backend may honestly not have one.**
    /// [`Import::assemblies`] empty with every [`ImportedBody::parent`] `None`
    /// is a conforming answer: a flat file has no tree, and a backend whose
    /// reader cannot see one says so this way rather than inventing a root.
    /// What is *not* allowed is a tree that does not hold together, and
    /// [`Import::validate`] is the whole of that rule — every index in range,
    /// and every assembly's parent earlier in the list than itself, so the
    /// structure is a forest a caller can walk in one pass without a visited
    /// set. The conformance suite calls it on everything it imports.
    ///
    /// Errors:
    ///
    /// - [`KernelError::Unsupported`] if this backend does not do STEP — and
    ///   for no other reason. Bytes that are not a STEP file at all are
    ///   [`KernelError::Failed`], because a caller has to be able to tell "this
    ///   build cannot read STEP" from "this file is not STEP" and the two
    ///   sentences send a user to different places.
    fn import_step(&mut self, bytes: &[u8]) -> Result<Import>;
}

/// What one exchange file held: a body per solid placement, and the assembly
/// tree they sat in.
///
/// The two lists are separate because an assembly node is not a solid and has
/// no [`Body`] to carry — an `ImportedBody` for it would be a body that does
/// not exist. So the tree's interior lives in `assemblies`, its leaves in
/// `bodies`, and a leaf names its parent by index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Import {
    pub bodies: Vec<ImportedBody>,
    pub assemblies: Vec<ImportedAssembly>,
}

impl Import {
    /// One solid, at the file's root, with no tree around it. What a backend
    /// that reads a flat file has to say.
    pub fn flat(bodies: Vec<ImportedBody>) -> Self {
        Self {
            bodies,
            assemblies: Vec::new(),
        }
    }

    /// The structural rule of the tree, and the whole of it.
    ///
    /// Returns the first breach as a sentence naming the index at fault, so a
    /// failure points at the entry rather than at the file. It does *not* check
    /// that the tree matches any particular file: whether the shape is right is
    /// a question for a fixture with a known answer, not for an invariant.
    pub fn validate(&self) -> core::result::Result<(), String> {
        for (i, a) in self.assemblies.iter().enumerate() {
            match a.parent {
                // Earlier in the list than itself, which is stronger than
                // "not itself": it makes a cycle unrepresentable rather than
                // detectable, so a caller may walk parents without a visited
                // set and know it terminates.
                Some(p) if p >= i => {
                    return Err(format!(
                        "assembly {i} says its parent is assembly {p}, which is not earlier in                          the list, so the tree is not one"
                    ));
                }
                _ => {}
            }
        }
        for (i, b) in self.bodies.iter().enumerate() {
            if let Some(p) = b.parent
                && p >= self.assemblies.len()
            {
                return Err(format!(
                    "body {i} says its parent is assembly {p}, and there are {} of them",
                    self.assemblies.len()
                ));
            }
        }
        Ok(())
    }
}

/// A body imported from an exchange file (e.g. STEP), carrying an optional
/// product name and where it sat in the file's assembly tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedBody {
    pub body: Body,
    pub name: Option<String>,
    /// The assembly this placement sits in, as an index into
    /// [`Import::assemblies`], or `None` for a solid at the file's root.
    pub parent: Option<usize>,
}

/// An interior node of an exchange file's assembly tree — an assembly or a
/// subassembly, which is a name and a place and no geometry of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportedAssembly {
    pub name: Option<String>,
    /// The assembly this one sits in, and always an *earlier* index into
    /// [`Import::assemblies`] than this one — see [`Import::validate`].
    pub parent: Option<usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_face_metrics_calculation() {
        let mesh = Mesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            normals: vec![
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
            face_of_triangle: vec![1, 1],
            line_positions: vec![],
            line_indices: vec![],
            edge_of_line: Vec::new(),
        };

        let metrics = mesh.face_metrics(1).expect("face metrics for face 1");
        assert_eq!(metrics.face_id, 1);
        assert!((metrics.area - 100.0).abs() < 1e-6);
        assert!((metrics.normal.x - 0.0).abs() < 1e-6);
        assert!((metrics.normal.y - 0.0).abs() < 1e-6);
        assert!((metrics.normal.z - 1.0).abs() < 1e-6);
        assert!((metrics.centroid.x - 5.0).abs() < 1e-6);
        assert!((metrics.centroid.y - 5.0).abs() < 1e-6);
        assert_eq!(metrics.triangle_count, 2);

        assert_eq!(mesh.face_metrics(99), None);
    }

    /// `validate` is the only rule the tree has, so these are its negative
    /// controls: each builds a tree that is wrong in one way and requires that
    /// the sentence back names the entry at fault. A validator nothing has
    /// ever seen reject is a validator nobody knows runs.
    #[test]
    fn import_tree_invariants_are_enforced() {
        let body = |n: u32| ImportedBody {
            body: Body::from_raw(n),
            name: None,
            parent: None,
        };
        let asm = |parent| ImportedAssembly { name: None, parent };

        // A flat file: no tree at all, and conforming.
        assert!(Import::flat(vec![body(1), body(2)]).validate().is_ok());

        // The shape a real assembly has, and the only one of these that holds.
        let good = Import {
            bodies: vec![
                ImportedBody {
                    parent: Some(1),
                    ..body(1)
                },
                ImportedBody {
                    parent: Some(0),
                    ..body(2)
                },
            ],
            assemblies: vec![asm(None), asm(Some(0))],
        };
        assert!(good.validate().is_ok(), "{:?}", good.validate());

        // A body under an assembly that is not there.
        let err = Import {
            bodies: vec![ImportedBody {
                parent: Some(3),
                ..body(1)
            }],
            assemblies: vec![asm(None)],
        }
        .validate()
        .expect_err("a parent index past the end is not a tree");
        assert!(err.contains("body 0"), "{err}");

        // An assembly that is its own parent, and a pair that are each
        // other's: both are cycles, and both are unrepresentable rather than
        // merely detectable, because a parent must be *earlier*.
        let err = Import {
            bodies: vec![body(1)],
            assemblies: vec![asm(Some(0))],
        }
        .validate()
        .expect_err("an assembly cannot be its own parent");
        assert!(err.contains("assembly 0"), "{err}");

        let err = Import {
            bodies: vec![body(1)],
            assemblies: vec![asm(Some(1)), asm(Some(0))],
        }
        .validate()
        .expect_err("two assemblies cannot hold each other");
        assert!(err.contains("assembly 0"), "{err}");
    }

    /// The validator's own fixtures. A sketch is the one place in this program
    /// where a user hands the kernel an arbitrary outline, so the predicate that
    /// decides whether it is one is worth its own negative controls.
    #[test]
    fn a_profile_that_does_not_describe_a_region_is_refused() {
        let poly = |v: &[(f64, f64)]| Profile::Polygon {
            vertices: v.to_vec(),
        };

        // The shapes a sketcher produces, and they are fine either way round.
        let l = poly(&[
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 4.0),
            (0.0, 4.0),
        ]);
        assert!(l.validate().is_ok());
        assert!((l.signed_area() - 12.0).abs() < 1e-9, "{}", l.signed_area());
        let mut backwards = vec![
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 4.0),
            (0.0, 4.0),
        ];
        backwards.reverse();
        let cw = poly(&backwards);
        assert!(cw.validate().is_ok());
        assert!(cw.signed_area() < 0.0, "clockwise is negative area");

        // A bowtie: two triangles winding opposite ways, no inside, and — the
        // reason area alone is not the test — a signed area of exactly zero.
        let bowtie = poly(&[(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 2.0)]);
        assert_eq!(bowtie.signed_area(), 0.0);
        assert!(matches!(bowtie.validate(), Err(KernelError::Degenerate(_))));

        // A crossing that does *not* cancel, so the area is a perfectly
        // respectable number and the outline is still not one.
        let crossed = poly(&[(0.0, 0.0), (4.0, 4.0), (0.0, 4.0), (4.0, 0.0), (2.0, 6.0)]);
        assert!(matches!(
            crossed.validate(),
            Err(KernelError::Degenerate(_))
        ));

        // Degenerate in the other ways.
        assert!(poly(&[(0.0, 0.0), (1.0, 1.0)]).validate().is_err());
        assert!(
            poly(&[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)])
                .validate()
                .is_err(),
            "three points on a line enclose nothing"
        );
        assert!(
            Profile::Rectangle {
                width: 0.0,
                height: 1.0
            }
            .validate()
            .is_err()
        );
        assert!(Profile::Circle { radius: -1.0 }.validate().is_err());
        assert!(
            Profile::Circle { radius: 1.0 }.validate().is_ok(),
            "a disc is a region"
        );
    }
}
