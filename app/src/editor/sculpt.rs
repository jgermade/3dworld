//! Shaping by hand: a drag on the shape pulls it, a drag beside it turns the
//! view.
//!
//! What is being pulled is the net of points a solid of sections is made
//! through ([`Sections`]), so what comes out is an exact solid like any other
//! and can be cut, rounded and exported. Nothing here calls the kernel: the
//! solid is made once, when the shape is finished.

use super::{Drag, Editor};
use w3d_core::NodeId;
use w3d_core::kernel::{Aabb, GeometryKernel, Mat4, Mesh, Vec3};
use w3d_core::sections::{Sections, Shape, Touch};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Adds a little wherever it passes; `Alt` takes away.
    Build,
    /// Takes hold where it is pressed, and what it holds follows the pointer.
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brush {
    pub kind: Kind,
    /// From its middle to its edge, in the document's units.
    pub size: f64,
    /// Of 100.
    pub strength: f64,
}

/// What a shape being made or changed needs besides its sections.
#[derive(Clone, Debug)]
pub(super) struct Shaping {
    /// The solid it will replace; a new one has none.
    pub of: Option<NodeId>,
    pub place: Mat4,
    inwards: Mat4,
    /// The sections as they were before each stroke, to go back to.
    pub before: Vec<Sections>,
    stroke: Option<Stroke>,
    /// Where the pointer is on the surface, and which way that faces.
    pub under: Option<(Vec3, Vec3)>,
}

#[derive(Clone, Debug)]
struct Stroke {
    /// Where the brush last touched, or took hold.
    at: Vec3,
    /// For [`Kind::Move`]: the sections it took hold of.
    held: Sections,
}

impl Shaping {
    pub fn new() -> Self {
        Self {
            of: None,
            place: Mat4::IDENTITY,
            inwards: Mat4::IDENTITY,
            before: Vec::new(),
            stroke: None,
            under: None,
        }
    }

    pub fn stroke_is_on(&self) -> bool {
        self.stroke.is_some()
    }

    pub fn of(id: NodeId, shape: &Shape) -> Option<Self> {
        Some(Self {
            of: Some(id),
            place: shape.place,
            inwards: shape.inwards()?,
            ..Self::new()
        })
    }
}

const FLIP: Vec3 = Vec3::new(-1.0, 1.0, 1.0);

impl<K: GeometryKernel> Editor<K> {
    pub fn shape_place(&self) -> Mat4 {
        self.shaping.place
    }

    pub fn brush(&self) -> Brush {
        self.brush
    }

    pub fn numbers(&self) -> bool {
        self.numbers
    }

    pub fn can_sculpt(&self) -> bool {
        let [id] = self.selection()[..] else {
            return false;
        };
        self.doc.node(id).is_ok_and(|n| n.shape.is_some())
    }

    /// The solid being shaped, which the shape is drawn in place of.
    pub fn shaped(&self) -> Option<NodeId> {
        self.sections.as_ref().and(self.shaping.of)
    }

    /// The ring of the brush on the surface, for the view to draw.
    pub fn brush_ring(&self) -> Option<Vec<Vec3>> {
        self.sections.as_ref()?;
        let (at, facing) = self.shaping.under?;
        let side = if facing.z.abs() < 0.9 {
            Vec3::Z
        } else {
            Vec3::X
        };
        let u = facing.cross(side).normalize(0.0)?;
        let v = facing.cross(u);
        Some(
            (0..=32)
                .map(|i| {
                    let (sin, cos) = (f64::from(i) / 32.0 * core::f64::consts::TAU).sin_cos();
                    at + (u * cos + v * sin) * self.brush.size
                })
                .collect(),
        )
    }

    /// The shape as triangles, in the document's axes, while there is one.
    pub fn shape_mesh(&self) -> Option<Mesh> {
        let sections = self.sections.as_ref().filter(|s| s.trouble().is_none())?;
        Some(mesh_of(&sections.net(), &self.shaping.place))
    }

    /// Where the shape is under the pointer, or just beside it: an outline is
    /// taken hold of by its edge, which nobody presses to the pixel.
    fn meets(&self, x: f64, y: f64) -> Option<(Vec3, Vec3)> {
        let mesh = self.shape_mesh()?;
        self.meets_mesh(&mesh, x, y).or_else(|| {
            [6.0, 12.0, 18.0].into_iter().find_map(|away| {
                (0..12).find_map(|i| {
                    let (sin, cos) = (f64::from(i) / 12.0 * core::f64::consts::TAU).sin_cos();
                    self.meets_mesh(&mesh, x + cos * away, y + sin * away)
                })
            })
        })
    }

    /// The longest side of what is being shaped.
    pub fn shape_extent(&self) -> f64 {
        let mut all = Aabb::EMPTY;
        for p in self.sections.iter().flat_map(|s| s.net()).flatten() {
            all.expand(p);
        }
        let size = all.size();
        size.x.max(size.y).max(size.z).clamp(0.01, 1.0e6)
    }

    fn meets_mesh(&self, mesh: &Mesh, x: f64, y: f64) -> Option<(Vec3, Vec3)> {
        let (from, along) = self.ray_at(x, y)?;
        let corner = |i: u32| {
            let [x, y, z] = mesh.positions[i as usize];
            Vec3::new(f64::from(x), f64::from(y), f64::from(z))
        };
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter_map(|t| {
                let [a, b, c] = [corner(t[0]), corner(t[1]), corner(t[2])];
                let far = super::ray_triangle_intersect(from, along, a, b, c)?;
                let facing = (b - a).cross(c - a).normalize(0.0)?;
                // The near side of it, whichever way its corners go round.
                let facing = if facing.dot(along) > 0.0 {
                    facing * -1.0
                } else {
                    facing
                };
                Some((far, facing))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(far, facing)| (from + along * far, facing))
    }

    /// Whether the pointer is over the shape. What is hovered is what a press
    /// would pull at.
    pub(super) fn hover_shape(&mut self, x: f64, y: f64) {
        self.shaping.under = self.meets(x, y);
    }

    /// A press while shaping. `false` for one that missed, which turns the view.
    pub(super) fn start_stroke(&mut self, drag: &Drag) -> bool {
        self.hover_shape(drag.start.0, drag.start.1);
        let Some((at, facing)) = self.shaping.under.filter(|_| !drag.ctrl) else {
            return false;
        };
        let Some(sections) = &mut self.sections else {
            return false;
        };
        self.shaping.before.push(sections.clone());
        for at in across(self.symmetry, at) {
            sections.ready(self.shaping.inwards.transform_point(at), self.brush.size);
        }
        self.shaping.stroke = Some(Stroke {
            at,
            held: sections.clone(),
        });
        if self.brush.kind == Kind::Build || drag.additive {
            self.dab(at, facing, drag.additive, drag.alt);
        }
        self.status = String::from(match (drag.additive, drag.alt, self.brush.kind) {
            (true, _, _) => "smoothing",
            (_, _, Kind::Move) => "moving",
            (_, true, Kind::Build) => "pushing in",
            (_, false, Kind::Build) => "pulling out",
        });
        true
    }

    fn dab(&mut self, at: Vec3, facing: Vec3, smooth: bool, inwards: bool) {
        let Some(sections) = &mut self.sections else {
            return;
        };
        let to = &self.shaping.inwards;
        let strength = self.brush.strength / 100.0;
        if smooth {
            let places = across(self.symmetry, at).map(|p| to.transform_point(p));
            sections.smooth(&places.collect::<Vec<_>>(), self.brush.size, strength);
            return;
        }
        let by = facing * (self.brush.size * 0.25 * strength * if inwards { -1.0 } else { 1.0 });
        let touches: Vec<_> = across(self.symmetry, at)
            .zip(across_way(by))
            .map(|(at, by)| Touch {
                at: to.transform_point(at),
                by: to.transform_vector(by),
            })
            .collect();
        sections.pull(&touches, self.brush.size);
    }

    /// The pointer moved with the button down on the shape.
    pub(super) fn stroke_to(&mut self, x: f64, y: f64, smooth: bool, inwards: bool) {
        let Some(stroke) = self.shaping.stroke.clone() else {
            return;
        };
        if self.brush.kind == Kind::Move && !smooth {
            // Across the view, at the depth it was taken hold of.
            let Some((from, along)) = self.ray_at(x, y) else {
                return;
            };
            let Some(ahead) = (self.camera.target - self.camera.eye()).normalize(0.0) else {
                return;
            };
            let far = (stroke.at - from).dot(ahead) / along.dot(ahead);
            let by = from + along * far - stroke.at;
            let to = &self.shaping.inwards;
            let touches: Vec<_> = across(self.symmetry, stroke.at)
                .zip(across_way(by))
                .map(|(at, by)| Touch {
                    at: to.transform_point(at),
                    by: to.transform_vector(by),
                })
                .collect();
            let mut sections = stroke.held;
            sections.pull(&touches, self.brush.size);
            self.sections = Some(sections);
            self.shaping.under = Some((stroke.at + by, ahead * -1.0));
            return;
        }
        self.hover_shape(x, y);
        let Some((at, facing)) = self.shaping.under else {
            return;
        };
        // Dabs a fifth of the brush apart, so that a slow hand and a quick one
        // leave the same mark.
        let gone = (at - stroke.at).length();
        let step = self.brush.size / 5.0;
        let dabs = (gone / step).floor().min(50.0);
        if dabs < 1.0 {
            return;
        }
        let way = (at - stroke.at) * (step / gone);
        let mut last = stroke.at;
        for _ in 0..dabs as usize {
            last = last + way;
            self.dab(last, facing, smooth, inwards);
        }
        if let Some(stroke) = &mut self.shaping.stroke {
            stroke.at = last;
        }
    }

    /// The button came up. `true` when it ended a stroke.
    pub(super) fn end_stroke(&mut self) -> bool {
        self.shaping.stroke.take().is_some()
    }

    /// Takes back the last stroke. `None` when there is none.
    pub(super) fn unstroke(&mut self) -> Option<()> {
        self.sections.as_ref()?;
        self.sections = Some(self.shaping.before.pop()?);
        self.shaping.stroke = None;
        Some(())
    }
}

/// A place, and with symmetry its reflection.
fn across(symmetry: bool, at: Vec3) -> impl Iterator<Item = Vec3> {
    let other = Vec3::new(at.x * FLIP.x, at.y, at.z);
    [Some(at), symmetry.then_some(other)].into_iter().flatten()
}

fn across_way(by: Vec3) -> impl Iterator<Item = Vec3> {
    [by, Vec3::new(by.x * FLIP.x, by.y, by.z)].into_iter()
}

fn mesh_of(net: &[Vec<Vec3>], place: &Mat4) -> Mesh {
    let mut mesh = Mesh::default();
    let around = net.first().map_or(0, Vec::len);
    let mut normals = Vec::new();
    for ring in net {
        for &p in ring {
            mesh.positions.push(place.transform_point(p).to_f32());
            normals.push(Vec3::ZERO);
        }
    }
    let point = |m: &Mesh, i: usize| {
        let [x, y, z] = m.positions[i];
        Vec3::new(f64::from(x), f64::from(y), f64::from(z))
    };
    let turned = {
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|v| place.transform_vector(v));
        x.cross(y).dot(z) < 0.0
    };
    let mut triangles = Vec::new();
    for up in 0..net.len().saturating_sub(1) {
        for k in 0..around {
            let next = (k + 1) % around;
            let [a, b] = [up * around + k, up * around + next];
            let [c, d] = [a + around, b + around];
            triangles.push([a, b, d]);
            triangles.push([a, d, c]);
        }
    }
    for t in &triangles {
        let [a, b, c] = t.map(|i| point(&mesh, i));
        let n = (b - a).cross(c - a);
        for &i in t {
            normals[i] = normals[i] + n;
        }
    }
    // The two flat ends, with corners of their own so that they look flat.
    for (ring, down) in [(net.first(), true), (net.last(), false)] {
        let Some(ring) = ring else { continue };
        let start = mesh.positions.len();
        let middle = ring.iter().fold(Vec3::ZERO, |sum, &p| sum + p) * (1.0 / ring.len() as f64);
        let facing = place.transform_vector(if down { Vec3::Z * -1.0 } else { Vec3::Z });
        for &p in ring.iter().chain([&middle]) {
            mesh.positions.push(place.transform_point(p).to_f32());
            normals.push(if turned { facing * -1.0 } else { facing });
        }
        let centre = start + ring.len();
        for k in 0..ring.len() {
            let (a, b) = (start + k, start + (k + 1) % ring.len());
            triangles.push(if down { [centre, b, a] } else { [centre, a, b] });
        }
    }
    let sign = if turned { -1.0 } else { 1.0 };
    mesh.normals = normals
        .into_iter()
        .map(|n| (n.normalize(0.0).unwrap_or(Vec3::Z) * sign).to_f32())
        .collect();
    for [a, b, c] in triangles {
        let order = if turned { [a, c, b] } else { [a, b, c] };
        mesh.indices.extend(order.map(|i| i as u32));
        mesh.face_of_triangle.push(0);
    }
    mesh
}
