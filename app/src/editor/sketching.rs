//! Drawing an outline on a plane and pulling it into a solid, and going back to
//! the outline of one that was made that way.
//!
//! First a plane is chosen, one of three or a flat face of a part; then an
//! outline is dragged out on it; then it has volume, and the arrow and the marks
//! on it change it until it is done. The document hears of it once, at the end.

use super::{Drag, Editor};
use w3d_core::kernel::{Aabb, GeometryKernel, Mat4, Mesh, Vec3};
use w3d_core::sections::inverse;
use w3d_core::{NodeId, Outline, Sketch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Rectangle,
    Circle,
    Line,
}

/// A plane through the middle of the document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    Floor,
    Front,
    Side,
}

impl Ground {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Floor, "Floor"),
        (Self::Front, "Front wall"),
        (Self::Side, "Side wall"),
    ];

    fn normal(self) -> Vec3 {
        match self {
            Self::Floor => Vec3::Z,
            // Towards who looks at the front, which is from -Y.
            Self::Front => Vec3::Y * -1.0,
            Self::Side => Vec3::X,
        }
    }
}

/// What can be taken hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// The arrow, which says how far it is pulled.
    Pull,
    /// A corner of the outline, in its own order.
    Corner(usize),
    /// A side of a rectangle, from the corner of that number to the next.
    Side(usize),
    Rim,
    Middle,
}

#[derive(Clone, Debug, PartialEq)]
enum Held {
    /// A new outline, from where it was begun.
    Drawing { from: (f64, f64) },
    /// Something of the one there is, and how far off its place it was taken.
    Grip { grip: Grip, off: (f64, f64) },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Ground(Ground),
    Face(NodeId, u32),
}

type State = (Option<Outline>, f64, Vec<(f64, f64)>);

#[derive(Clone, Debug, PartialEq)]
pub struct Sketching {
    pub tool: Tool,
    /// From the plane to the document; none while it is still to be chosen.
    place: Option<Mat4>,
    /// The part whose face it is drawn on.
    on: Option<NodeId>,
    /// Whether it is a part of its own all the same.
    pub apart: bool,
    /// The solid it was, when it is being changed.
    of: Option<NodeId>,
    outline: Option<Outline>,
    height: f64,
    corners: Vec<(f64, f64)>,
    held: Option<Held>,
    over: Option<Grip>,
    choosing: Option<Place>,
    pointer: Option<(f64, f64)>,
    before: Vec<State>,
}

impl Sketching {
    fn to_choose() -> Self {
        Self {
            tool: Tool::default(),
            place: None,
            on: None,
            apart: false,
            of: None,
            outline: None,
            height: 0.0,
            corners: Vec::new(),
            held: None,
            over: None,
            choosing: None,
            pointer: None,
            before: Vec::new(),
        }
    }

    pub fn is_choosing(&self) -> bool {
        self.place.is_none()
    }

    pub fn has_outline(&self) -> bool {
        self.outline.is_some()
    }

    pub fn corners(&self) -> &[(f64, f64)] {
        &self.corners
    }

    /// Whether it is drawn on a part, and so can be added to it or cut from it.
    pub fn is_on_a_part(&self) -> bool {
        self.on.is_some()
    }

    pub fn is_cutting(&self) -> bool {
        self.on.is_some() && !self.apart && self.height < 0.0
    }

    pub fn over(&self) -> Option<Grip> {
        match &self.held {
            Some(Held::Grip { grip, .. }) => Some(*grip),
            _ => self.over,
        }
    }

    pub fn sketch(&self) -> Option<Sketch> {
        Some(Sketch {
            outline: self.outline.clone()?,
            height: self.height,
            place: self.place?,
        })
    }

    fn state(&self) -> State {
        (self.outline.clone(), self.height, self.corners.clone())
    }

    /// How high the marks of the outline are: on the end that is looked at.
    fn level(&self) -> f64 {
        self.height.max(0.0)
    }

    /// The marks of the outline, on the plane's axes.
    fn marks(&self) -> Vec<(Grip, (f64, f64))> {
        let Some(outline) = &self.outline else {
            return Vec::new();
        };
        let mut out = vec![(Grip::Middle, outline.middle())];
        match outline {
            Outline::Circle { centre, radius } => {
                for (x, y) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                    out.push((Grip::Rim, (centre.0 + x * radius, centre.1 + y * radius)));
                }
            }
            Outline::Rectangle { min, max } => {
                let c = [*min, (max.0, min.1), *max, (min.0, max.1)];
                for i in 0..4 {
                    let (a, b) = (c[i], c[(i + 1) % 4]);
                    out.push((Grip::Side(i), ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)));
                    out.push((Grip::Corner(i), a));
                }
            }
            Outline::Lines { corners } => {
                out.extend(
                    corners
                        .iter()
                        .enumerate()
                        .map(|(i, &c)| (Grip::Corner(i), c)),
                );
            }
        }
        out
    }
}

/// How near a mark the pointer takes it, in pixels.
const REACH: f64 = 13.0;
/// How many pixels of the view one step of a drag is at least.
const STEP: f64 = 6.0;
/// How long the arrow is, and how far from the middle it begins, as parts of how
/// high the view is.
const ARROW: f64 = 0.13;
const CLEAR: f64 = 0.025;

/// The plane that faces `normal` at `origin`: to the right along the floor and
/// then up, as somebody who stands before it has it.
fn plane(origin: Vec3, normal: Vec3) -> Option<Mat4> {
    let n = normal.normalize(0.0)?;
    let (x, y) = if n.z.abs() > 0.999 {
        let x = (Vec3::X - n * n.x).normalize(0.0)?;
        (x, n.cross(x))
    } else {
        let y = (Vec3::Z - n * n.z).normalize(0.0)?;
        (y.cross(n), y)
    };
    Some(Mat4([
        [x.x, y.x, n.x, origin.x],
        [x.y, y.y, n.y, origin.y],
        [x.z, y.z, n.z, origin.z],
        [0.0, 0.0, 0.0, 1.0],
    ]))
}

/// The nearest of 1, 2, 5, 10… that is not less.
fn round_up(size: f64) -> f64 {
    let ten = 10.0_f64.powf(size.log10().floor());
    [1.0, 2.0, 5.0]
        .map(|k| k * ten)
        .into_iter()
        .find(|s| *s >= size)
        .unwrap_or(10.0 * ten)
}

fn segment_off(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
}

/// A length as it is read: no more places than it has.
fn said(length: f64) -> String {
    let text = format!("{:.2}", length.abs());
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl<K: GeometryKernel> Editor<K> {
    pub fn sketching(&self) -> Option<&Sketching> {
        self.sketching.as_ref()
    }

    /// The solid that is being drawn again, which is not shown meanwhile.
    pub(super) fn redrawn(&self) -> Option<NodeId> {
        self.sketching.as_ref()?.of
    }

    pub(super) fn sketch_mesh(&self) -> Option<Mesh> {
        Some(self.sketching.as_ref()?.sketch()?.mesh())
    }

    pub fn can_edit_sketch(&self) -> bool {
        let [id] = self.selection()[..] else {
            return false;
        };
        self.doc.node(id).is_ok_and(|n| n.sketch.is_some())
    }

    pub(super) fn start_sketch(&mut self) -> Result<String, String> {
        if let Some((id, face)) = self.selected_face {
            return self.sketch_on_face(id, face);
        }
        self.begin_sketch(Sketching::to_choose());
        self.align_camera(super::ViewDirection::Iso);
        if let Some(all) = self.sketch_bounds() {
            self.camera.fit(&all, self.aspect());
        }
        Ok(String::from("choose a plane to draw on"))
    }

    fn begin_sketch(&mut self, with: Sketching) {
        self.doc.clear_selection();
        self.selected_face = None;
        self.selected_edge = None;
        self.hovered_edge = super::EdgeHover::None;
        self.hovered_body = None;
        self.hovered_face = None;
        self.sketching = Some(with);
    }

    pub(super) fn edit_sketch(&mut self) -> Result<String, String> {
        let selected = self.selection();
        let drawn = match selected[..] {
            [id] => self.doc.node(id).ok().and_then(|n| n.sketch.clone()),
            _ => None,
        };
        let (Some(sketch), Some(&id)) = (drawn, selected.first()) else {
            return Err(String::from(
                "only a part that is still what was drawn has a sketch to edit",
            ));
        };
        let sketch = sketch.to_size(self.doc.tolerance().linear);
        self.begin_sketch(Sketching {
            place: Some(sketch.place),
            of: Some(id),
            tool: match sketch.outline {
                Outline::Rectangle { .. } => Tool::Rectangle,
                Outline::Circle { .. } => Tool::Circle,
                Outline::Lines { .. } => Tool::Line,
            },
            outline: Some(sketch.outline),
            height: sketch.height,
            ..Sketching::to_choose()
        });
        Ok(format!("editing the sketch of {}", self.name_of(id)))
    }

    pub(super) fn sketch_on(&mut self, ground: Ground) -> Result<String, String> {
        let (tool, size) = (self.tool(), self.ground_size());
        let Some(place) = plane(Vec3::ZERO, ground.normal()) else {
            return Err(String::from("there is no such plane"));
        };
        self.begin_sketch(Sketching {
            tool,
            place: Some(place),
            ..Sketching::to_choose()
        });
        self.face_plane(Vec3::ZERO, ground.normal(), size);
        Ok(self.what_to_draw())
    }

    fn sketch_on_face(&mut self, id: NodeId, face: u32) -> Result<String, String> {
        let Some(metrics) = self.face_metrics(id, face) else {
            return Err(String::from("there is no such face"));
        };
        // Flat is that it is as large as it looks from in front, for which
        // every triangle has to face the same way.
        let flat = self.node_face_is_flat(id, face, metrics.normal);
        let place = plane(metrics.centroid, metrics.normal).filter(|_| flat);
        let Some(place) = place else {
            return Err(String::from("that face is curved: choose a flat one"));
        };
        let tool = self.tool();
        self.begin_sketch(Sketching {
            tool,
            place: Some(place),
            on: Some(id),
            ..Sketching::to_choose()
        });
        self.face_plane(metrics.centroid, metrics.normal, metrics.area.sqrt());
        Ok(self.what_to_draw())
    }

    fn node_face_is_flat(&mut self, id: NodeId, face: u32, normal: Vec3) -> bool {
        let near = self.doc.tolerance().angular.max(1.0e-4);
        self.doc.mesh(id).is_ok_and(|mesh| {
            let of = |i: u32| {
                let [x, y, z] = mesh.normals[i as usize];
                Vec3::new(x.into(), y.into(), z.into())
            };
            let corners = mesh
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .zip(&mesh.face_of_triangle);
            corners
                .filter(|(_, f)| **f == face)
                .flat_map(|(t, _)| t)
                .all(|&i| (of(i) - normal).length() <= near)
        })
    }

    fn tool(&self) -> Tool {
        self.sketching.as_ref().map_or(Tool::default(), |s| s.tool)
    }

    fn what_to_draw(&self) -> String {
        String::from(match self.tool() {
            Tool::Rectangle => "drag a rectangle from corner to corner",
            Tool::Circle => "drag a circle from its middle",
            Tool::Line => "click the corners, and the first one again to close it",
        })
    }

    pub(super) fn set_sketch_tool(&mut self, tool: Tool) -> Result<String, String> {
        let Some(s) = &mut self.sketching else {
            return Err(String::from("nothing is being drawn"));
        };
        s.tool = tool;
        s.corners.clear();
        s.held = None;
        Ok(self.what_to_draw())
    }

    /// How large the planes that are offered are.
    fn ground_size(&self) -> f64 {
        let all = self.doc.visible_bounds();
        if all.is_empty() {
            return 30.0;
        }
        let far = [all.min, all.max]
            .iter()
            .flat_map(|p| [p.x.abs(), p.y.abs(), p.z.abs()])
            .fold(0.0, f64::max);
        round_up(far * 1.2)
    }

    /// The planes that are offered, each as its corners, and whether the pointer
    /// is on it. They stand like an open corner that is looked into, so that
    /// none is before another.
    pub fn grounds(&self) -> Vec<(Ground, [Vec3; 4], bool)> {
        let Some(s) = self.sketching.as_ref().filter(|s| s.is_choosing()) else {
            return Vec::new();
        };
        let eye = self.camera.eye();
        let to = |v: f64| self.ground_size().copysign(v);
        let (x, y, z) = (
            Vec3::X * to(eye.x),
            Vec3::Y * to(eye.y),
            Vec3::Z * to(eye.z),
        );
        Ground::ALL
            .iter()
            .map(|&(ground, _)| {
                let (a, b) = match ground {
                    Ground::Floor => (x, y),
                    Ground::Front => (x, z),
                    Ground::Side => (y, z),
                };
                let on = s.choosing == Some(Place::Ground(ground));
                (ground, [Vec3::ZERO, a, a + b, b], on)
            })
            .collect()
    }

    /// Looks straight at a plane, with what is round `at` in sight.
    fn face_plane(&mut self, at: Vec3, normal: Vec3, size: f64) {
        self.look_from(normal);
        let half = Vec3::splat(size * 0.55);
        let round = Aabb {
            min: at - half,
            max: at + half,
        };
        self.camera.fit(&round, self.aspect());
    }

    fn look_from(&mut self, way: Vec3) {
        let limit = std::f64::consts::FRAC_PI_2 - 1.0e-4;
        let flat = way.x.hypot(way.y);
        self.camera.pitch = way.z.atan2(flat).clamp(-limit, limit);
        self.camera.yaw = if flat > 0.01 * way.z.abs() {
            way.y.atan2(way.x)
        } else {
            -std::f64::consts::FRAC_PI_2
        };
    }

    /// From beside it, where how far it is pulled can be seen.
    fn look_aslant(&mut self) {
        let Some(sketch) = self.sketching.as_ref().and_then(Sketching::sketch) else {
            return;
        };
        let way = |v: Vec3| sketch.place.transform_vector(v).normalize(0.0);
        let (Some(x), Some(y), Some(n)) = (way(Vec3::X), way(Vec3::Y), way(Vec3::Z)) else {
            return;
        };
        // Above a wall and before a floor.
        let other = if n.z.abs() > 0.7 { y * -1.0 } else { y };
        self.look_from(n + x * 0.8 + other * 0.8);
        let mut round = Aabb::EMPTY;
        for p in sketch.outline.points() {
            round.expand(sketch.at(p, 0.0));
            round.expand(sketch.at(p, sketch.height));
        }
        let was = self.camera.distance;
        self.camera.fit(&round, self.aspect());
        // No nearer than it was, for what it is drawn on, nor filling the view,
        // for the arrow.
        let wants = (self.camera.distance * 1.5).max(was);
        self.camera.dolly(wants / self.camera.distance);
    }

    /// How much of the document a pixel is where the sketch is.
    fn pixel(&self, at: Vec3) -> f64 {
        let ahead = self.camera.target - self.camera.eye();
        let depth = ahead
            .normalize(0.0)
            .map_or(1.0, |f| (at - self.camera.eye()).dot(f));
        2.0 * depth.abs() * (self.camera.fov_y * 0.5).tan() / f64::from(self.viewport.1.max(1))
    }

    fn step(&self, at: Vec3, fine: bool) -> f64 {
        let step = round_up(self.pixel(at) * STEP);
        if fine { step / 10.0 } else { step }
    }

    /// Where the pointer is on the plane, at `level` over it.
    fn on_plane(&self, x: f64, y: f64, level: f64) -> Option<(f64, f64)> {
        let place = self.sketching.as_ref()?.place?;
        let back = inverse(&place)?;
        let (eye, dir) = self.ray_at(x, y)?;
        let (from, along) = (back.transform_point(eye), back.transform_vector(dir));
        // Edge-on, it is anywhere.
        if along.z.abs() < 1.0e-3 * along.length() {
            return None;
        }
        let t = (level - from.z) / along.z;
        (t > 0.0).then_some((from.x + along.x * t, from.y + along.y * t))
    }

    fn stepped(&self, (x, y): (f64, f64), level: f64, fine: bool) -> (f64, f64) {
        let Some(place) = self.sketching.as_ref().and_then(|s| s.place) else {
            return (x, y);
        };
        let step = self.step(place.transform_point(Vec3::new(x, y, level)), fine);
        ((x / step).round() * step, (y / step).round() * step)
    }

    /// How far up the line the arrow is on the pointer is.
    fn up_the_arrow(&self, x: f64, y: f64) -> Option<f64> {
        let sketch = self.sketching.as_ref()?.sketch()?;
        let from = sketch.at(sketch.outline.middle(), 0.0);
        let up = sketch.place.transform_vector(Vec3::Z);
        let (eye, dir) = self.ray_at(x, y)?;
        let between = from - eye;
        let (a, b, c) = (up.dot(up), up.dot(dir), dir.dot(dir));
        let (d, e) = (up.dot(between), dir.dot(between));
        let lean = a * c - b * b;
        // Looked at along itself, it has no up on the screen.
        (lean > 1.0e-3 * a * c).then_some((b * e - c * d) / lean)
    }

    /// The arrow's two ends.
    pub fn sketch_arrow(&self) -> Option<[Vec3; 2]> {
        let s = self.sketching.as_ref()?;
        let sketch = s.sketch()?;
        let from = sketch.at(sketch.outline.middle(), sketch.height);
        let up = sketch.place.transform_vector(Vec3::Z).normalize(0.0)?;
        let up = if s.height < 0.0 { up * -1.0 } else { up };
        let high = self.pixel(from) * f64::from(self.viewport.1);
        Some([from + up * (high * CLEAR), from + up * (high * ARROW)])
    }

    /// The marks that change the outline, where they are in the document.
    pub fn sketch_marks(&self) -> Vec<(Grip, Vec3)> {
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let level = s.level();
        s.marks()
            .into_iter()
            .map(|(grip, (x, y))| (grip, place.transform_point(Vec3::new(x, y, level))))
            .collect()
    }

    /// What is drawn of it over the view: its outline at both ends and the lines
    /// between, or as much as there is of it.
    pub fn sketch_lines(&self) -> Vec<Vec<Vec3>> {
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let at = |(x, y): (f64, f64), z: f64| place.transform_point(Vec3::new(x, y, z));
        let Some(outline) = &s.outline else {
            let mut line: Vec<Vec3> = s.corners.iter().map(|&c| at(c, 0.0)).collect();
            if let Some(p) = s.pointer.filter(|_| !line.is_empty()) {
                line.push(at(p, 0.0));
            }
            return vec![line];
        };
        let points = outline.points();
        let ring = |z: f64| -> Vec<Vec3> {
            let round = points.iter().chain(points.first());
            round.map(|&p| at(p, z)).collect()
        };
        let mut out = vec![ring(0.0)];
        if s.height != 0.0 {
            out.push(ring(s.height));
            let every = if matches!(outline, Outline::Circle { .. }) {
                points.len() / 4
            } else {
                1
            };
            let posts = points.iter().step_by(every.max(1));
            out.extend(posts.map(|&p| vec![at(p, 0.0), at(p, s.height)]));
        }
        out
    }

    /// Its sizes, each where it is read.
    pub fn sketch_sizes(&self) -> Vec<(String, Vec3)> {
        let Some(s) = &self.sketching else {
            return Vec::new();
        };
        let Some(sketch) = s.sketch() else {
            return Vec::new();
        };
        let level = s.level();
        let mut out = match &sketch.outline {
            Outline::Rectangle { min, max } => vec![
                (
                    said(max.0 - min.0),
                    sketch.at(((min.0 + max.0) * 0.5, min.1), level),
                ),
                (
                    said(max.1 - min.1),
                    sketch.at((max.0, (min.1 + max.1) * 0.5), level),
                ),
            ],
            Outline::Circle { centre, radius } => vec![(
                format!("Ø {}", said(radius * 2.0)),
                sketch.at((centre.0 + radius, centre.1), level),
            )],
            Outline::Lines { .. } => Vec::new(),
        };
        if s.height != 0.0
            && let Some([_, tip]) = self.sketch_arrow()
        {
            out.push((said(s.height), tip));
        }
        out
    }

    fn grip_at(&self, x: f64, y: f64) -> Option<Grip> {
        let near = |p: Vec3| self.seen_at(p).map(|(at, _)| (at.0 - x).hypot(at.1 - y));
        let marks = self.sketch_marks();
        let mark = marks
            .iter()
            .filter_map(|&(grip, p)| Some((near(p)?, grip)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(far, _)| *far <= REACH);
        let arrow = self.sketch_arrow().and_then(|[a, b]| {
            let (a, b) = (self.seen_at(a)?.0, self.seen_at(b)?.0);
            let long = (a.0 - b.0).hypot(a.1 - b.1);
            let far = segment_off((x, y), a, b);
            // End on, it would be over the mark in the middle.
            (long > REACH && far <= REACH).then_some((far, Grip::Pull))
        });
        mark.into_iter()
            .chain(arrow)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, grip)| grip)
    }

    fn place_at(&mut self, x: f64, y: f64) -> Option<Place> {
        // Whichever is nearest to the eye: a part may stand before a plane.
        let (eye, dir) = self.ray_at(x, y)?;
        let ground = self
            .grounds()
            .into_iter()
            .filter_map(|(ground, [o, a, _, b], _)| {
                let n = ground.normal();
                let t = (o - eye).dot(n) / dir.dot(n);
                let at = eye + dir * t;
                let within = |v: Vec3| (0.0..=v.dot(v)).contains(&at.dot(v));
                (t > 0.0 && within(a) && within(b)).then_some((t, ground))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let face = self.find_closest_face(x, y).and_then(|(id, face)| {
            let m = self.face_metrics(id, face)?;
            let t = (m.centroid - eye).dot(m.normal) / dir.dot(m.normal);
            Some((t, id, face))
        });
        match (ground, face) {
            (Some((g, ground)), Some((f, ..))) if g < f => Some(Place::Ground(ground)),
            (_, Some((_, id, face))) => Some(Place::Face(id, face)),
            (Some((_, ground)), None) => Some(Place::Ground(ground)),
            (None, None) => None,
        }
    }

    pub(super) fn hover_sketch(&mut self, x: f64, y: f64) {
        let Some(s) = &self.sketching else {
            return;
        };
        self.hovered_face = None;
        if s.is_choosing() {
            let place = self.place_at(x, y);
            if let Some(Place::Face(id, face)) = place {
                self.hovered_face = Some((id, face));
            }
            if let Some(s) = &mut self.sketching {
                s.choosing = place;
            }
            return;
        }
        if matches!(s.held, Some(Held::Drawing { .. })) {
            self.drag_sketch(x, y, false);
            return;
        }
        let over = self.grip_at(x, y);
        let pointer = self.on_plane(x, y, 0.0).map(|p| {
            self.at_first_corner(x, y)
                .unwrap_or(self.stepped(p, 0.0, false))
        });
        if let Some(s) = &mut self.sketching {
            s.over = over;
            s.pointer = pointer;
        }
    }

    /// The first corner, when the pointer is on it and it would close the line.
    fn at_first_corner(&self, x: f64, y: f64) -> Option<(f64, f64)> {
        let s = self.sketching.as_ref()?;
        let first = *s.corners.first().filter(|_| s.corners.len() > 2)?;
        let at = s.place?.transform_point(Vec3::new(first.0, first.1, 0.0));
        let (seen, _) = self.seen_at(at)?;
        ((seen.0 - x).hypot(seen.1 - y) <= REACH).then_some(first)
    }

    /// Whether the press is about the sketch, and not about the view.
    pub(super) fn grab_sketch(&mut self, drag: &Drag) -> bool {
        let (x, y) = drag.start;
        let Some(s) = self.sketching.as_ref().filter(|s| !s.is_choosing()) else {
            return false;
        };
        // The second of two clicks that say what a drag would.
        if matches!(s.held, Some(Held::Drawing { .. })) {
            return true;
        }
        let state = s.state();
        let held = if s.has_outline() {
            let Some(grip) = self.grip_at(x, y) else {
                return false;
            };
            let level = s.level();
            let off = if grip == Grip::Pull {
                (0.0, s.height - self.up_the_arrow(x, y).unwrap_or(s.height))
            } else {
                let mark = s.marks().into_iter().filter(|(g, _)| *g == grip);
                let Some(p) = self.on_plane(x, y, level) else {
                    return false;
                };
                let off = mark
                    .map(|(_, m)| (m.0 - p.0, m.1 - p.1))
                    .min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)));
                off.unwrap_or_default()
            };
            Held::Grip { grip, off }
        } else {
            if s.tool == Tool::Line || drag.additive || drag.ctrl || drag.alt {
                return false;
            }
            let Some(p) = self.on_plane(x, y, 0.0) else {
                self.status = String::from("the sketch plane is edge-on here; turn the view");
                return false;
            };
            Held::Drawing {
                from: self.stepped(p, 0.0, false),
            }
        };
        if let Some(s) = &mut self.sketching {
            s.before.push(state);
            s.held = Some(held);
        }
        true
    }

    pub(super) fn drag_sketch(&mut self, x: f64, y: f64, fine: bool) -> bool {
        let Some((s, held)) = self
            .sketching
            .as_ref()
            .and_then(|s| Some((s, s.held.clone()?)))
        else {
            return false;
        };
        let level = s.level();
        match held {
            Held::Drawing { from } => {
                let Some(p) = self.on_plane(x, y, 0.0) else {
                    return true;
                };
                let to = self.stepped(p, 0.0, fine);
                let outline = match s.tool {
                    Tool::Circle => Outline::Circle {
                        centre: from,
                        radius: self
                            .stepped(((to.0 - from.0).hypot(to.1 - from.1), 0.0), 0.0, fine)
                            .0,
                    },
                    _ => Outline::Rectangle {
                        min: (from.0.min(to.0), from.1.min(to.1)),
                        max: (from.0.max(to.0), from.1.max(to.1)),
                    },
                };
                let some = outline.profile().0.validate().is_ok();
                if let Some(s) = &mut self.sketching {
                    s.outline = some.then_some(outline);
                }
            }
            Held::Grip {
                grip: Grip::Pull,
                off,
            } => {
                let Some(up) = self.up_the_arrow(x, y) else {
                    self.status = String::from("turn the view to see how far it is pulled");
                    return true;
                };
                let (height, _) = self.stepped((up + off.1, 0.0), 0.0, fine);
                if let Some(s) = &mut self.sketching {
                    s.height = height;
                }
            }
            Held::Grip { grip, off } => {
                let Some(p) = self.on_plane(x, y, level) else {
                    return true;
                };
                let to = self.stepped((p.0 + off.0, p.1 + off.1), level, fine);
                if let Some(s) = &mut self.sketching
                    && let Some(outline) = &s.outline
                    && let Some(changed) = taken(outline, grip, to)
                {
                    s.outline = Some(changed);
                }
            }
        }
        self.status = self.sketch_said();
        true
    }

    fn sketch_said(&self) -> String {
        let Some(s) = &self.sketching else {
            return String::new();
        };
        let sizes: Vec<String> = self.sketch_sizes().into_iter().map(|(t, _)| t).collect();
        let does = if s.is_cutting() {
            "cuts"
        } else if s.on.is_some() && !s.apart {
            "adds"
        } else {
            "sketch"
        };
        if sizes.is_empty() && s.tool != Tool::Line {
            return self.what_to_draw();
        }
        format!("{does} {}", sizes.join(" × "))
    }

    pub(super) fn drop_sketch(&mut self) -> bool {
        let Some(s) = &mut self.sketching else {
            return false;
        };
        match &s.held {
            None => return false,
            // A click that has not gone anywhere yet: it goes on until another.
            Some(Held::Drawing { .. }) if s.outline.is_none() => {}
            Some(Held::Drawing { .. }) => {
                s.held = None;
                self.give_volume();
            }
            Some(Held::Grip { .. }) => s.held = None,
        }
        true
    }

    /// Pulls a new outline out by half of what it is across, so that there is
    /// something to take hold of.
    fn give_volume(&mut self) {
        let Some(sketch) = self.sketching.as_ref().and_then(Sketching::sketch) else {
            return;
        };
        let points = sketch.outline.points();
        let across = |of: fn(&(f64, f64)) -> f64| {
            let (low, high) = points
                .iter()
                .map(of)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| {
                    (l.min(v), h.max(v))
                });
            high - low
        };
        let least = across(|p| p.0).min(across(|p| p.1));
        let step = self.step(sketch.at(sketch.outline.middle(), 0.0), false);
        if let Some(s) = &mut self.sketching {
            s.height = ((least * 0.5 / step).round() * step).max(step);
        }
        self.look_aslant();
        self.status = self.sketch_said();
    }

    /// A click, with no drag in it.
    pub(super) fn click_sketch(&mut self, x: f64, y: f64, fine: bool) {
        let Some(s) = &self.sketching else {
            return;
        };
        if s.is_choosing() {
            let said = match self.place_at(x, y) {
                Some(Place::Ground(ground)) => self.sketch_on(ground),
                Some(Place::Face(id, face)) => self.sketch_on_face(id, face),
                None => Err(String::from("choose a plane, or a flat face of a part")),
            };
            self.status = said.unwrap_or_else(|why| why);
            return;
        }
        if s.has_outline() || s.tool != Tool::Line {
            return;
        }
        if self.at_first_corner(x, y).is_some() {
            self.status = self.close_sketch().unwrap_or_else(|why| why);
            return;
        }
        match self.on_plane(x, y, 0.0) {
            Some(p) => {
                let (u, v) = self.stepped(p, 0.0, fine);
                self.status = self.add_sketch_corner(u, v).unwrap_or_else(|why| why);
            }
            None => {
                self.status = String::from("the sketch plane is edge-on here; turn the view");
            }
        }
    }

    pub(super) fn add_sketch_corner(&mut self, u: f64, v: f64) -> Result<String, String> {
        let Some(s) = self.sketching.as_mut().filter(|s| !s.is_choosing()) else {
            return Err(String::from("choose a plane to draw on first"));
        };
        if s.has_outline() {
            return Err(String::from("there is an outline already"));
        }
        let state = s.state();
        s.before.push(state);
        s.corners.push((u, v));
        Ok(format!("added sketch point ({u:.3}, {v:.3})"))
    }

    pub(super) fn close_sketch(&mut self) -> Result<String, String> {
        let Some(s) = &mut self.sketching else {
            return Err(String::from("nothing is being drawn"));
        };
        let outline = Outline::Lines {
            corners: s.corners.clone(),
        };
        if outline.profile().0.validate().is_err() {
            return Err(String::from(
                "a line that crosses itself, or has no three corners, has no inside",
            ));
        }
        let state = s.state();
        s.before.push(state);
        s.outline = Some(outline);
        s.corners.clear();
        self.give_volume();
        Ok(self.sketch_said())
    }

    /// How far it is pulled, said and not dragged.
    pub(super) fn pull_sketch(&mut self, height: f64) -> Result<String, String> {
        let Some(s) = self.sketching.as_mut().filter(|s| s.has_outline()) else {
            return Err(String::from("there is no outline to pull"));
        };
        let state = s.state();
        s.before.push(state);
        s.height = height;
        Ok(self.sketch_said())
    }

    pub(super) fn sketch_again(&mut self) -> Result<String, String> {
        let Some((s, place)) = self.sketching.as_mut().and_then(|s| {
            let place = s.place?;
            Some((s, place))
        }) else {
            return Err(String::from("nothing is being drawn"));
        };
        let state = s.state();
        s.before.push(state);
        s.outline = None;
        s.corners.clear();
        s.held = None;
        self.look_from(place.transform_vector(Vec3::Z));
        Ok(self.what_to_draw())
    }

    pub(super) fn sketch_apart(&mut self) -> Result<String, String> {
        let Some(s) = self.sketching.as_mut().filter(|s| s.on.is_some()) else {
            return Err(String::from("it is not drawn on a part"));
        };
        s.apart = !s.apart;
        Ok(String::from(if s.apart {
            "it will be a part of its own"
        } else {
            "it will be joined to the part, or cut from it"
        }))
    }

    /// Takes back the last thing done to it. `None` when none is being drawn.
    pub(super) fn unsketch(&mut self) -> Option<&'static str> {
        let s = self.sketching.as_mut()?;
        s.held = None;
        Some(match s.before.pop() {
            Some((outline, height, corners)) => {
                let again = s.outline.is_some() && outline.is_none();
                (s.outline, s.height, s.corners) = (outline, height, corners);
                if let Some(place) = s.place.filter(|_| again) {
                    self.look_from(place.transform_vector(Vec3::Z));
                }
                "took it back"
            }
            None => "nothing drawn to take back: Esc gives the sketch up",
        })
    }

    pub(super) fn finish_sketch(&mut self) -> Result<String, String> {
        if let Some(s) = &self.sketching
            && !s.has_outline()
        {
            self.close_sketch()?;
        }
        let Some((s, sketch)) = self
            .sketching
            .as_ref()
            .and_then(|s| Some((s.clone(), s.sketch()?)))
        else {
            return Err(String::from("nothing is being drawn"));
        };
        if let Some(why) = sketch.trouble() {
            return Err(String::from(why));
        }
        let (id, said) = match (s.of, s.on.filter(|_| !s.apart)) {
            (Some(id), _) => {
                self.doc
                    .redraw(id, sketch)
                    .map_err(|e| format!("could not make that: {e}"))?;
                (id, format!("{} is what was drawn", self.name_of(id)))
            }
            (_, Some(id)) => {
                let does = if s.is_cutting() { "cut" } else { "added to" };
                self.doc.sketch_onto(id, &sketch).map_err(|e| {
                    format!("could not join it to the part, which Separate does without: {e}")
                })?;
                (id, format!("{does} {}", self.name_of(id)))
            }
            (None, None) => {
                let name = format!("Sketch {}", self.doc.len() + 1);
                let id = self
                    .doc
                    .add_sketch(name.clone(), sketch)
                    .map_err(|e| format!("could not make that: {e}"))?;
                (id, format!("added {name}"))
            }
        };
        self.sketching = None;
        self.doc.clear_selection();
        let _ = self.doc.select(id);
        Ok(said)
    }

    /// What there is to see of it, for the view to be framed.
    pub(super) fn sketch_bounds(&self) -> Option<Aabb> {
        let s = self.sketching.as_ref()?;
        let mut all = Aabb::EMPTY;
        for p in self.sketch_lines().into_iter().flatten() {
            all.expand(p);
        }
        for (_, corners, _) in self.grounds() {
            corners.into_iter().for_each(|p| all.expand(p));
        }
        if all.is_empty()
            && let Some(place) = s.place
        {
            let size = Vec3::splat(self.ground_size());
            let at = place.transform_point(Vec3::ZERO);
            all = Aabb {
                min: at - size,
                max: at + size,
            };
        }
        Some(all)
    }
}

/// The outline after what is held of it went to `to`, or `None` where there
/// would be nothing left of it.
fn taken(outline: &Outline, grip: Grip, to: (f64, f64)) -> Option<Outline> {
    let changed = match (outline, grip) {
        (_, Grip::Middle) => {
            let m = outline.middle();
            let by = (to.0 - m.0, to.1 - m.1);
            let at = |p: &(f64, f64)| (p.0 + by.0, p.1 + by.1);
            match outline {
                Outline::Rectangle { min, max } => Outline::Rectangle {
                    min: at(min),
                    max: at(max),
                },
                Outline::Circle { centre, radius } => Outline::Circle {
                    centre: at(centre),
                    radius: *radius,
                },
                Outline::Lines { corners } => Outline::Lines {
                    corners: corners.iter().map(at).collect(),
                },
            }
        }
        (Outline::Circle { centre, .. }, Grip::Rim) => Outline::Circle {
            centre: *centre,
            radius: (to.0 - centre.0).hypot(to.1 - centre.1),
        },
        (Outline::Lines { corners }, Grip::Corner(i)) => {
            let mut corners = corners.clone();
            *corners.get_mut(i)? = to;
            Outline::Lines { corners }
        }
        (&Outline::Rectangle { mut min, mut max }, grip) => {
            let (left, right, low, high) = match grip {
                Grip::Corner(i) => (i == 0 || i == 3, i == 1 || i == 2, i < 2, i > 1),
                Grip::Side(i) => (i == 3, i == 1, i == 0, i == 2),
                _ => return None,
            };
            if left {
                min.0 = to.0;
            }
            if right {
                max.0 = to.0;
            }
            if low {
                min.1 = to.1;
            }
            if high {
                max.1 = to.1;
            }
            if min.0 >= max.0 || min.1 >= max.1 {
                return None;
            }
            Outline::Rectangle { min, max }
        }
        _ => return None,
    };
    changed.profile().0.validate().is_ok().then_some(changed)
}
