//! Drawing outlines on a plane, and pulling a solid from one of them.
//!
//! They are two things, and the first does not go on to the second by itself. A
//! plane is chosen, one of three or a flat face of a part, and drawn on for as
//! long as whoever draws likes: it is looked at from in front, nothing moves and
//! nothing has volume. Finished, it is a sketch in the document, and stays there:
//! other things are put on its points. Then, in the view, the inside of an
//! outline is pressed, and there is an arrow to pull it by.
//!
//! The document hears of either once, when it is done.

use super::{Camera, Drag, Editor};
use w3d_core::kernel::{Aabb, GeometryKernel, Mat4, Mesh, Vec3};
use w3d_core::sections::inverse;
use w3d_core::{Drawing, NodeId, Outline, Sketch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Rectangle,
    Circle,
    Line,
    /// Takes hold of what there is.
    Adjust,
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
    /// A new outline, from where it was begun, and whether there is any yet.
    Drawing { from: (f64, f64), begun: bool },
    /// Something of one there is, and how far off its place it was taken.
    Grip {
        which: usize,
        grip: Grip,
        off: (f64, f64),
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Ground(Ground),
    Face(NodeId, u32),
}

type State = (Vec<Outline>, f64, Vec<(f64, f64)>);

/// A plane, as far as it is shown: as many lines to each side of its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// One of the three, while they are to choose from.
    pub ground: Option<Ground>,
    pub place: Mat4,
    /// From its middle to its edge.
    pub half: f64,
    /// The pointer is on it.
    pub over: bool,
}

impl Grid {
    /// How many lines there are to each side, and every how many one is stronger.
    const LINES: i32 = 20;
    const STRONG: i32 = 5;

    fn at(&self, x: f64, y: f64) -> Vec3 {
        self.place.transform_point(Vec3::new(x, y, 0.0))
    }

    pub fn corners(&self) -> [Vec3; 4] {
        let h = self.half;
        [(-h, -h), (h, -h), (h, h), (-h, h)].map(|(x, y)| self.at(x, y))
    }

    /// Its lines, and whether each is one of the stronger.
    pub fn lines(&self) -> Vec<([Vec3; 2], bool)> {
        let h = self.half;
        (-Self::LINES..=Self::LINES)
            .flat_map(|i| {
                let v = h * f64::from(i) / f64::from(Self::LINES);
                let strong = i % Self::STRONG == 0;
                [
                    ([self.at(v, -h), self.at(v, h)], strong),
                    ([self.at(-h, v), self.at(h, v)], strong),
                ]
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sketching {
    pub tool: Tool,
    /// From the plane to the document; none while it is still to be chosen.
    place: Option<Mat4>,
    /// How much of the plane is shown.
    half: f64,
    /// Whether one outline is being pulled, and not any number drawn.
    pulled: bool,
    /// The part it is pulled out of or into.
    on: Option<NodeId>,
    /// Whether it is a part of its own all the same.
    pub apart: bool,
    /// The solid it was, when it is being changed.
    of: Option<NodeId>,
    /// The sketch in the document that is being changed, or pulled from.
    drawing: Option<NodeId>,
    /// Those of a sketch; or the one that is pulled, and then its holes.
    outlines: Vec<Outline>,
    height: f64,
    /// Of the line that is being drawn.
    corners: Vec<(f64, f64)>,
    /// What else there is in the plane to draw to.
    others: Vec<(f64, f64)>,
    held: Option<Held>,
    over: Option<(usize, Grip)>,
    chosen: Option<usize>,
    choosing: Option<Place>,
    pointer: Option<(f64, f64)>,
    /// The point it is put on, which is then not only where the pointer is.
    caught: Option<(f64, f64)>,
    before: Vec<State>,
    /// What was looked at before, to go back to.
    back: Camera,
}

impl Sketching {
    fn to_choose(back: Camera) -> Self {
        Self {
            tool: Tool::default(),
            place: None,
            half: 0.0,
            pulled: false,
            on: None,
            apart: false,
            of: None,
            drawing: None,
            outlines: Vec::new(),
            height: 0.0,
            corners: Vec::new(),
            others: Vec::new(),
            held: None,
            over: None,
            chosen: None,
            choosing: None,
            pointer: None,
            caught: None,
            before: Vec::new(),
            back,
        }
    }

    pub fn is_choosing(&self) -> bool {
        self.place.is_none()
    }

    /// Whether an outline is being pulled, and not drawn.
    pub fn is_pulled(&self) -> bool {
        self.pulled
    }

    pub fn is_flat(&self) -> bool {
        self.height == 0.0
    }

    pub fn is_empty(&self) -> bool {
        self.outlines.is_empty() && self.corners.is_empty()
    }

    pub fn corners(&self) -> &[(f64, f64)] {
        &self.corners
    }

    pub fn outlines(&self) -> &[Outline] {
        &self.outlines
    }

    pub fn has_chosen(&self) -> bool {
        self.chosen.is_some()
    }

    /// Whether it is on a part, and so can be added to it or cut from it.
    pub fn is_on_a_part(&self) -> bool {
        self.on.is_some()
    }

    pub fn is_cutting(&self) -> bool {
        self.on.is_some() && !self.apart && self.height < 0.0
    }

    pub fn over(&self) -> Option<(usize, Grip)> {
        match &self.held {
            Some(Held::Grip { which, grip, .. }) => Some((*which, *grip)),
            _ => self.over,
        }
    }

    /// What is pulled.
    pub fn sketch(&self) -> Option<Sketch> {
        let (outline, holes) = self.outlines.split_first().filter(|_| self.pulled)?;
        Some(Sketch {
            outline: outline.clone(),
            holes: holes.to_vec(),
            height: self.height,
            place: self.place?,
        })
    }

    fn state(&self) -> State {
        (self.outlines.clone(), self.height, self.corners.clone())
    }

    /// How high the marks of the outline are: on the end that is looked at.
    fn level(&self) -> f64 {
        self.height.max(0.0)
    }

    /// What can be taken hold of, on the plane's axes.
    fn marks(&self) -> Vec<(usize, Grip, (f64, f64))> {
        // What is pulled from a sketch is as it is drawn there.
        if self.pulled && self.of.is_none() {
            return Vec::new();
        }
        let all = self.outlines.iter().enumerate();
        all.flat_map(|(i, o)| marks_of(o).into_iter().map(move |(g, p)| (i, g, p)))
            .collect()
    }

    /// What a new point is put on, but for those of the outline `not`.
    fn points(&self, not: Option<usize>) -> Vec<(f64, f64)> {
        let drawn = (self.outlines.iter().enumerate())
            .filter(|(i, _)| Some(*i) != not)
            .flat_map(|(_, o)| o.anchors())
            .map(|(p, _)| p);
        drawn
            .chain(self.corners.iter().copied())
            .chain(self.others.iter().copied())
            .collect()
    }
}

fn marks_of(outline: &Outline) -> Vec<(Grip, (f64, f64))> {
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
        Outline::Lines { corners } | Outline::Open { corners } => {
            let all = corners.iter().enumerate();
            out.extend(all.map(|(i, &c)| (Grip::Corner(i), c)));
        }
    }
    out
}

/// How near a mark the pointer takes it, in pixels.
const REACH: f64 = 13.0;
/// How much of a plane fills the view, as a part of half of it: a little more
/// than reaches from its top to its bottom.
const SHOWN: f64 = 1.3;
/// How near a line of a sketch it is taken for the line, and not what is in it.
const LINE: f64 = 6.0;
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
        let node = self.doc.node(id);
        node.is_ok_and(|n| n.sketch.is_some() || n.drawing.is_some())
    }

    pub(super) fn start_sketch(&mut self) -> Result<String, String> {
        if let Some((id, face)) = self.selected_face {
            return self.sketch_on_face(id, face);
        }
        self.begin_sketch(Sketching {
            half: self.ground_size(),
            ..Sketching::to_choose(self.camera)
        });
        self.align_camera(super::ViewDirection::Iso);
        if let Some(all) = self.sketch_bounds() {
            self.camera.fit(&all, self.aspect());
            self.camera.dolly(0.87);
        }
        Ok(String::from("choose a plane to draw on"))
    }

    fn begin_sketch(&mut self, mut with: Sketching) {
        self.doc.clear_selection();
        self.selected_face = None;
        self.selected_edge = None;
        self.hovered_edge = super::EdgeHover::None;
        self.hovered_body = None;
        self.hovered_face = None;
        self.over_drawing = None;
        if let Some(place) = with.place.filter(|_| !with.pulled) {
            with.others = self.in_the_plane(&place, with.drawing);
        }
        self.sketching = Some(with);
    }

    /// The points of everything that can be seen, but the sketch `not`, that are
    /// in a plane.
    fn in_the_plane(&mut self, place: &Mat4, not: Option<NodeId>) -> Vec<(f64, f64)> {
        let Some(back) = inverse(place) else {
            return Vec::new();
        };
        let near = self
            .doc
            .tolerance()
            .linear
            .max(self.doc.quality().sag * 0.1);
        let all = self.seen().into_iter().chain(self.seen_drawings());
        let all: Vec<NodeId> = all.filter(|id| Some(*id) != not).collect();
        let mut out = Vec::new();
        for id in all {
            let points = self.points_of(id);
            let points = points.iter().map(|p| back.transform_point(p.at));
            out.extend(points.filter(|p| p.z.abs() <= near).map(|p| (p.x, p.y)));
        }
        out
    }

    /// Where it was looked at from before the sketch that there is, or is.
    fn view_before(&self) -> Camera {
        self.sketching.as_ref().map_or(self.camera, |s| s.back)
    }

    pub(super) fn edit_sketch(&mut self) -> Result<String, String> {
        let selected = self.selection();
        let node = match selected[..] {
            [id] => self.doc.node(id).ok().map(|n| (id, n.clone())),
            _ => None,
        };
        let Some((id, node)) = node.filter(|(_, n)| n.sketch.is_some() || n.drawing.is_some())
        else {
            return Err(String::from(
                "only a sketch, or a part that is still what was drawn, can be drawn again",
            ));
        };
        let new = Sketching::to_choose(self.camera);
        if let Some(drawing) = node.drawing {
            let all = drawing.outlines.iter().flat_map(Outline::points);
            let far = all.fold(0.0, |far: f64, p| far.max(p.0.abs()).max(p.1.abs()));
            let half = round_up(far * 1.2);
            let place = drawing.place;
            self.begin_sketch(Sketching {
                tool: Tool::Adjust,
                place: Some(place),
                half,
                drawing: Some(id),
                outlines: drawing.outlines,
                ..new
            });
            let normal = place.transform_vector(Vec3::Z);
            self.face_plane(place.transform_point(Vec3::ZERO), normal, half * SHOWN);
        } else if let Some(sketch) = node.sketch {
            let sketch = sketch.to_size(self.doc.tolerance().linear);
            let outline = [sketch.outline].into_iter();
            self.begin_sketch(Sketching {
                place: Some(sketch.place),
                pulled: true,
                of: Some(id),
                outlines: outline.chain(sketch.holes).collect(),
                height: sketch.height,
                ..new
            });
        }
        Ok(format!("editing the sketch of {}", self.name_of(id)))
    }

    pub(super) fn sketch_on(&mut self, ground: Ground) -> Result<String, String> {
        let (tool, half) = (self.tool(), self.ground_size());
        let Some(place) = plane(Vec3::ZERO, ground.normal()) else {
            return Err(String::from("there is no such plane"));
        };
        self.begin_sketch(Sketching {
            tool,
            place: Some(place),
            half,
            ..Sketching::to_choose(self.view_before())
        });
        self.face_plane(Vec3::ZERO, ground.normal(), half * SHOWN);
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
        let (tool, size) = (self.tool(), metrics.area.sqrt());
        self.begin_sketch(Sketching {
            tool,
            place: Some(place),
            half: round_up(size),
            ..Sketching::to_choose(self.view_before())
        });
        self.face_plane(metrics.centroid, metrics.normal, size);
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
            Tool::Adjust => "drag a mark to change it",
        })
    }

    pub(super) fn set_sketch_tool(&mut self, tool: Tool) -> Result<String, String> {
        let drawing = self.sketching.as_ref().is_some_and(|s| !s.pulled);
        if !drawing {
            return Err(String::from("nothing is being drawn"));
        }
        self.end_chain();
        if let Some(s) = &mut self.sketching {
            s.tool = tool;
            s.held = None;
            s.chosen = None;
        }
        Ok(self.what_to_draw())
    }

    /// How far the planes that are offered go to each side: as the ground does, or
    /// further when there is something further out.
    fn ground_size(&self) -> f64 {
        let all = self.doc.visible_bounds();
        if all.is_empty() {
            return 20.0;
        }
        let far = [all.min, all.max]
            .iter()
            .flat_map(|p| [p.x.abs(), p.y.abs(), p.z.abs()])
            .fold(0.0, f64::max);
        round_up(far * 1.2).max(20.0)
    }

    /// The planes to show: the three to choose from, or the one drawn on, which
    /// is the same and as large.
    pub fn grids(&self) -> Vec<Grid> {
        let Some(s) = self.sketching.as_ref().filter(|s| !s.pulled) else {
            return Vec::new();
        };
        if let Some(place) = s.place {
            return vec![Grid {
                ground: None,
                place,
                half: s.half,
                over: false,
            }];
        }
        Ground::ALL
            .iter()
            .filter_map(|&(ground, _)| {
                Some(Grid {
                    ground: Some(ground),
                    place: plane(Vec3::ZERO, ground.normal())?,
                    half: s.half,
                    over: s.choosing == Some(Place::Ground(ground)),
                })
            })
            .collect()
    }

    /// The pointer is on the button of one of them.
    pub fn point_at_ground(&mut self, ground: Ground) {
        if let Some(s) = self.sketching.as_mut().filter(|s| s.is_choosing()) {
            s.choosing = Some(Place::Ground(ground));
            self.hovered_face = None;
        }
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

    /// Back to what was looked at before it was drawn, if it can be seen and
    /// pulled from there.
    fn look_back(&mut self, back: Camera, drawn: &Drawing) {
        self.camera = back;
        let ahead = (back.target - back.eye()).normalize(0.0);
        let normal = drawn.place.transform_vector(Vec3::Z).normalize(0.0);
        let lean = ahead.zip(normal).map_or(1.0, |(a, n)| a.dot(n).abs());
        let (w, h) = (f64::from(self.viewport.0), f64::from(self.viewport.1));
        let sight = drawn.lines().iter().flatten().all(|&p| {
            self.seen_at(p)
                .is_some_and(|((x, y), _)| (0.0..=w).contains(&x) && (0.0..=h).contains(&y))
        });
        // From in front it is as flat as it was, and from beside it is a line.
        if !(0.2..0.95).contains(&lean) {
            self.align_camera(super::ViewDirection::Iso);
        } else if sight {
            return;
        }
        let all = self.doc.visible_bounds().union(&drawn.bounds());
        self.camera.fit(&all, self.aspect());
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

    /// Where a point of an outline goes: on a point there is near it, or a whole
    /// step. `not` is the outline it is of.
    fn put(&mut self, p: (f64, f64), level: f64, fine: bool, not: Option<usize>) -> (f64, f64) {
        let stepped = self.stepped(p, level, fine);
        let Some(s) = self.sketching.as_ref() else {
            return stepped;
        };
        let caught = s
            .place
            .filter(|_| self.snapping.on && !fine)
            .and_then(|place| {
                let seen = |(x, y): (f64, f64)| {
                    let at = place.transform_point(Vec3::new(x, y, level));
                    Some(self.seen_at(at)?.0)
                };
                let here = seen(p)?;
                s.points(not)
                    .into_iter()
                    .filter_map(|q| seen(q).map(|at| ((at.0 - here.0).hypot(at.1 - here.1), q)))
                    .filter(|(far, _)| *far <= REACH)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, q)| q)
            });
        if let Some(s) = &mut self.sketching {
            s.caught = caught;
        }
        caught.unwrap_or(stepped)
    }

    /// The point that what is drawn is put on.
    pub fn sketch_caught(&self) -> Option<Vec3> {
        let s = self.sketching.as_ref()?;
        let (x, y) = s.caught?;
        Some(s.place?.transform_point(Vec3::new(x, y, s.level())))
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

    /// The marks that change the outlines, where they are in the document.
    pub fn sketch_marks(&self) -> Vec<((usize, Grip), Vec3)> {
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let level = s.level();
        s.marks()
            .into_iter()
            .map(|(i, grip, (x, y))| ((i, grip), place.transform_point(Vec3::new(x, y, level))))
            .collect()
    }

    /// What is drawn of it over the view: the outlines, at both ends and with the
    /// lines between for one that is pulled.
    pub fn sketch_lines(&self) -> Vec<Vec<Vec3>> {
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let at = |(x, y): (f64, f64), z: f64| place.transform_point(Vec3::new(x, y, z));
        let mut line: Vec<Vec3> = s.corners.iter().map(|&c| at(c, 0.0)).collect();
        if let Some(p) = s.pointer.filter(|_| !line.is_empty()) {
            line.push(at(p, 0.0));
        }
        let mut out = vec![line];
        for outline in &s.outlines {
            let points = outline.points();
            let back = points
                .first()
                .filter(|_| !matches!(outline, Outline::Open { .. }));
            let ring =
                |z: f64| -> Vec<Vec3> { points.iter().chain(back).map(|&p| at(p, z)).collect() };
            out.push(ring(0.0));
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
        }
        out
    }

    /// The sizes of what is being drawn or changed, each where it is read.
    pub fn sketch_sizes(&self) -> Vec<(String, Vec3)> {
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let level = s.level();
        let at = |(x, y): (f64, f64)| place.transform_point(Vec3::new(x, y, level));
        if let (Some(a), Some(b)) = (s.corners.last(), s.pointer) {
            let long = (b.0 - a.0).hypot(b.1 - a.1);
            return if long > 0.0 {
                vec![(said(long), at(((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)))]
            } else {
                Vec::new()
            };
        }
        let which = if s.pulled { Some(0) } else { s.chosen };
        let mut out = match which.and_then(|i| s.outlines.get(i)) {
            Some(Outline::Rectangle { min, max }) => vec![
                (said(max.0 - min.0), at(((min.0 + max.0) * 0.5, min.1))),
                (said(max.1 - min.1), at((max.0, (min.1 + max.1) * 0.5))),
            ],
            Some(Outline::Circle { centre, radius }) => vec![(
                format!("Ø {}", said(radius * 2.0)),
                at((centre.0 + radius, centre.1)),
            )],
            _ => Vec::new(),
        };
        if s.height != 0.0
            && let Some([_, tip]) = self.sketch_arrow()
        {
            out.push((said(s.height), tip));
        }
        out
    }

    fn grip_at(&self, x: f64, y: f64) -> Option<(usize, Grip)> {
        let near = |p: Vec3| self.seen_at(p).map(|(at, _)| (at.0 - x).hypot(at.1 - y));
        let chosen = self.sketching.as_ref().and_then(|s| s.chosen);
        let marks = self.sketch_marks();
        let mark = marks
            .iter()
            .filter_map(|&(grip, p)| Some((near(p)?, grip)))
            // Of two in one place it is the one of the outline that is chosen.
            .min_by(|a, b| {
                let other = |grip: &(usize, Grip)| Some(grip.0) != chosen;
                a.0.total_cmp(&b.0).then(other(&a.1).cmp(&other(&b.1)))
            })
            .filter(|(far, _)| *far <= REACH);
        let arrow = self.sketch_arrow().and_then(|[a, b]| {
            let (a, b) = (self.seen_at(a)?.0, self.seen_at(b)?.0);
            let long = (a.0 - b.0).hypot(a.1 - b.1);
            let far = segment_off((x, y), a, b);
            // End on, it would be over the mark in the middle.
            (long > REACH && far <= REACH).then_some((far, (0, Grip::Pull)))
        });
        mark.into_iter()
            .chain(arrow)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, grip)| grip)
    }

    /// Where a plane is under the pointer: how far along, and where on it.
    fn meets_plane(&self, place: &Mat4, x: f64, y: f64) -> Option<(f64, (f64, f64))> {
        let back = inverse(place)?;
        let (eye, dir) = self.ray_at(x, y)?;
        let (from, along) = (back.transform_point(eye), back.transform_vector(dir));
        if along.z.abs() < 1.0e-3 * along.length() {
            return None;
        }
        let t = -from.z / along.z;
        (t > 0.0).then_some((t, (from.x + along.x * t, from.y + along.y * t)))
    }

    fn place_at(&mut self, x: f64, y: f64) -> Option<Place> {
        // Whichever is nearest to the eye: a part may stand before a plane.
        let (eye, dir) = self.ray_at(x, y)?;
        let ground = self
            .grids()
            .into_iter()
            .filter_map(|grid| {
                let (t, p) = self.meets_plane(&grid.place, x, y)?;
                let within = p.0.abs() <= grid.half && p.1.abs() <= grid.half;
                if within {
                    Some((t, grid.ground?))
                } else {
                    None
                }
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
        let (pulled, tool) = (s.pulled, s.tool);
        // A tool that draws takes hold of nothing.
        let over = self
            .grip_at(x, y)
            .filter(|_| pulled || tool == Tool::Adjust);
        let pointer = match self.on_plane(x, y, 0.0) {
            Some(p) if !pulled && tool != Tool::Adjust => Some(self.put(p, 0.0, false, None)),
            _ => None,
        };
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
        let held = if s.pulled || s.tool == Tool::Adjust {
            let Some((which, grip)) = self.grip_at(x, y) else {
                return false;
            };
            let level = s.level();
            let off = if grip == Grip::Pull {
                (0.0, s.height - self.up_the_arrow(x, y).unwrap_or(s.height))
            } else {
                let mark = s.marks().into_iter();
                let Some(p) = self.on_plane(x, y, level) else {
                    return false;
                };
                let off = mark
                    .filter(|(i, g, _)| (*i, *g) == (which, grip))
                    .map(|(.., m)| (m.0 - p.0, m.1 - p.1))
                    .min_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)));
                off.unwrap_or_default()
            };
            Held::Grip { which, grip, off }
        } else {
            if s.tool == Tool::Line || drag.additive || drag.ctrl || drag.alt {
                return false;
            }
            let Some(p) = self.on_plane(x, y, 0.0) else {
                self.status = String::from("the sketch plane is edge-on here; turn the view");
                return false;
            };
            Held::Drawing {
                from: self.put(p, 0.0, false, None),
                begun: false,
            }
        };
        if let Some(s) = &mut self.sketching {
            s.chosen = match held {
                Held::Grip { which, .. } if !s.pulled => Some(which),
                _ => None,
            };
            s.before.push(state);
            s.held = Some(held);
        }
        true
    }

    /// Whether the pointer has hold of something in a sketch, and not the view.
    pub(super) fn holds_sketch(&self) -> bool {
        self.sketching.as_ref().is_some_and(|s| s.held.is_some())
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
            Held::Drawing { from, begun } => {
                let Some(p) = self.on_plane(x, y, 0.0) else {
                    return true;
                };
                let (tool, drawn) = (s.tool, s.outlines.len().checked_sub(1));
                let to = self.put(p, 0.0, fine, drawn.filter(|_| begun));
                let caught = self.sketching.as_ref().is_some_and(|s| s.caught.is_some());
                let outline = match tool {
                    Tool::Circle => {
                        let long = (to.0 - from.0).hypot(to.1 - from.1);
                        Outline::Circle {
                            centre: from,
                            // Through the point it is put on, however long that is.
                            radius: if caught {
                                long
                            } else {
                                self.stepped((long, 0.0), 0.0, fine).0
                            },
                        }
                    }
                    _ => Outline::Rectangle {
                        min: (from.0.min(to.0), from.1.min(to.1)),
                        max: (from.0.max(to.0), from.1.max(to.1)),
                    },
                };
                let some = outline.is_closed();
                if let Some(s) = &mut self.sketching {
                    if begun {
                        s.outlines.pop();
                    }
                    if some {
                        s.outlines.push(outline);
                    }
                    s.chosen = s.outlines.len().checked_sub(1).filter(|_| some);
                    s.held = Some(Held::Drawing { from, begun: some });
                }
            }
            Held::Grip {
                grip: Grip::Pull,
                off,
                ..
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
            Held::Grip { which, grip, off } => {
                let Some(p) = self.on_plane(x, y, level) else {
                    return true;
                };
                let to = self.put((p.0 + off.0, p.1 + off.1), level, fine, Some(which));
                if let Some(s) = &mut self.sketching
                    && let Some(outline) = s.outlines.get_mut(which)
                    && let Some(changed) = taken(outline, grip, to)
                {
                    *outline = changed;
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
        if sizes.is_empty() {
            return self.what_to_draw();
        }
        let sizes = sizes.join(" × ");
        if !s.pulled {
            sizes
        } else if s.is_cutting() {
            format!("cuts {sizes}")
        } else if s.on.is_some() && !s.apart {
            format!("adds {sizes}")
        } else {
            format!("solid {sizes}")
        }
    }

    pub(super) fn drop_sketch(&mut self) -> bool {
        let Some(s) = &mut self.sketching else {
            return false;
        };
        match &s.held {
            None => return false,
            // A click that has not gone anywhere yet: it goes on until another.
            Some(Held::Drawing { begun: false, .. }) => {}
            Some(_) => {
                s.held = None;
                s.caught = None;
            }
        }
        true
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
        if s.pulled {
            // Beside it: it is as it should be.
            let from = s.drawing;
            self.status = if s.is_flat() && s.of.is_none() {
                self.sketching = None;
                String::from("left as it was")
            } else {
                self.on_both_sides(Self::finish_sketch)
                    .unwrap_or_else(|why| why)
            };
            if self.sketching.is_none() && from.is_some() {
                self.press_drawing(x, y, false);
            }
            return;
        }
        let at = self.on_plane(x, y, 0.0);
        if self.tool() == Tool::Adjust {
            if let Some(s) = &mut self.sketching {
                let drawn = s.place.zip(at).and_then(|(place, p)| {
                    let outlines = s.outlines.clone();
                    Drawing { outlines, place }.round(p)
                });
                s.chosen = drawn;
            }
            return;
        }
        if self.tool() != Tool::Line {
            return;
        }
        if self.at_first_corner(x, y).is_some() {
            self.status = self.close_sketch().unwrap_or_else(|why| why);
            return;
        }
        let Some(p) = at else {
            self.status = String::from("the sketch plane is edge-on here; turn the view");
            return;
        };
        let p = self.put(p, 0.0, fine, None);
        if let Some(s) = self.sketching.as_mut()
            && s.corners.last() == Some(&p)
        {
            // Twice in one place is that it ends there.
            self.end_chain();
            self.status = self.what_to_draw();
            return;
        }
        if self.go_on_from(p) {
            self.status = String::from("going on from the end of that line");
            return;
        }
        self.status = self.add_sketch_corner(p.0, p.1).unwrap_or_else(|why| why);
    }

    /// Takes up a line that does not close, when `p` is an end of one.
    fn go_on_from(&mut self, p: (f64, f64)) -> bool {
        let Some(s) = self.sketching.as_mut().filter(|s| s.corners.is_empty()) else {
            return false;
        };
        let end = s.outlines.iter().position(|o| {
            matches!(o, Outline::Open { corners }
                if corners.first() == Some(&p) || corners.last() == Some(&p))
        });
        let Some(i) = end else {
            return false;
        };
        let state = s.state();
        s.before.push(state);
        let mut corners = s.outlines.remove(i).points();
        if corners.last() != Some(&p) {
            corners.reverse();
        }
        s.corners = corners;
        true
    }

    /// Leaves the line that is being drawn as it is, without closing it. Whether
    /// there was one.
    fn end_chain(&mut self) -> bool {
        let Some(s) = self.sketching.as_mut().filter(|s| !s.corners.is_empty()) else {
            return false;
        };
        let state = s.state();
        s.before.push(state);
        let corners = std::mem::take(&mut s.corners);
        if corners.len() > 1 {
            s.outlines.push(Outline::Open { corners });
        }
        true
    }

    pub(super) fn add_sketch_corner(&mut self, u: f64, v: f64) -> Result<String, String> {
        let Some(s) = self.sketching.as_mut().filter(|s| !s.is_choosing()) else {
            return Err(String::from("choose a plane to draw on first"));
        };
        if s.pulled {
            return Err(String::from("that is being pulled, and not drawn"));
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
        if !outline.is_closed() {
            return Err(String::from(
                "a line that crosses itself, or has no three corners, has no inside",
            ));
        }
        let state = s.state();
        s.before.push(state);
        s.outlines.push(outline);
        s.corners.clear();
        s.pointer = None;
        Ok(String::from("closed: draw another, or finish the sketch"))
    }

    /// Takes the chosen outline out of the sketch.
    pub(super) fn drop_outline(&mut self) -> Result<String, String> {
        let Some(s) = self.sketching.as_mut().filter(|s| !s.pulled) else {
            return Err(String::from("there is nothing chosen to delete"));
        };
        let Some(i) = s.chosen.filter(|i| *i < s.outlines.len()) else {
            return Err(String::from("there is nothing chosen to delete"));
        };
        let state = s.state();
        s.before.push(state);
        s.outlines.remove(i);
        s.chosen = None;
        s.over = None;
        Ok(String::from("deleted an outline"))
    }

    /// How far it is pulled, said and not dragged.
    pub(super) fn pull_sketch(&mut self, height: f64) -> Result<String, String> {
        let Some(s) = self.sketching.as_mut().filter(|s| s.pulled) else {
            return Err(String::from("there is no outline to pull"));
        };
        let state = s.state();
        s.before.push(state);
        s.height = height;
        Ok(self.sketch_said())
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
        s.chosen = None;
        s.over = None;
        Some(match s.before.pop() {
            Some(state) => {
                (s.outlines, s.height, s.corners) = state;
                "took it back"
            }
            None => "nothing drawn to take back: Esc leaves the sketch",
        })
    }

    /// Esc: the line that is being drawn ends, and then the sketch does, with all
    /// there is in it.
    pub(super) fn leave_sketch(&mut self) -> Result<String, String> {
        let drawing = (self.sketching.as_ref()).is_some_and(|s| !s.pulled && !s.is_choosing());
        if !drawing {
            return Ok(self.give_up_sketch());
        }
        if self.end_chain() {
            return Ok(self.what_to_draw());
        }
        self.finish_sketch()
    }

    pub(super) fn give_up_sketch(&mut self) -> String {
        if let Some(s) = self.sketching.take()
            && !s.pulled
        {
            self.camera = s.back;
        }
        String::from("sketch given up")
    }

    /// Puts what is drawn in the document, and goes back to the view.
    fn finish_drawing(&mut self) -> Result<String, String> {
        self.end_chain();
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Err(String::from("choose a plane to draw on first"));
        };
        let (id, back) = (s.drawing, s.back);
        let drawing = Drawing {
            outlines: s.outlines.clone(),
            place,
        };
        if drawing.outlines.is_empty() {
            self.sketching = None;
            self.camera = back;
            return Ok(match id {
                Some(id) => {
                    let _ = self.doc.remove(id);
                    String::from("nothing is left of the sketch, and it is gone")
                }
                None => String::from("nothing was drawn"),
            });
        }
        let refused = |e: w3d_core::DocumentError| format!("could not keep that: {e}");
        let said = match id {
            Some(id) => {
                self.doc.set_drawing(id, drawing.clone()).map_err(refused)?;
                format!("changed {}", self.name_of(id))
            }
            None => {
                let name = format!("Sketch {}", self.doc.len() + 1);
                (self.doc.add_drawing(name.clone(), drawing.clone())).map_err(refused)?;
                format!("added {name}")
            }
        };
        self.sketching = None;
        self.look_back(back, &drawing);
        Ok(if drawing.outlines.iter().any(Outline::is_closed) {
            format!("{said} · click inside an outline to pull it")
        } else {
            said
        })
    }

    pub(super) fn finish_sketch(&mut self) -> Result<String, String> {
        if self.sketching.as_ref().is_some_and(|s| !s.pulled) {
            return self.finish_drawing();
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
                let name = format!("Solid {}", self.doc.len() + 1);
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
        if s.is_empty() {
            for grid in self.grids() {
                grid.corners().into_iter().for_each(|p| all.expand(p));
            }
        }
        Some(all)
    }

    // ---- the sketches there are ------------------------------------------

    pub(super) fn seen_drawings(&self) -> Vec<NodeId> {
        let seen = self.doc.nodes();
        seen.filter(|(_, n)| n.visible && n.drawing.is_some())
            .map(|(id, _)| id)
            .collect()
    }

    pub fn has_drawings(&self) -> bool {
        self.doc
            .nodes()
            .any(|(_, n)| n.visible && n.drawing.is_some())
    }

    fn drawing(&self, id: NodeId) -> Option<&Drawing> {
        self.doc.node(id).ok()?.drawing.as_deref()
    }

    /// The lines of every sketch that is seen and not being drawn, and whether it
    /// is selected or the pointer is on its line.
    pub fn drawing_lines(&self) -> Vec<(Vec<Vec3>, bool)> {
        let open = self.sketching.as_ref().filter(|s| !s.pulled);
        let open = open.and_then(|s| s.drawing);
        let mut out = Vec::new();
        for id in self.seen_drawings() {
            if Some(id) == open {
                continue;
            }
            let strong = self.doc.is_selected(id) || self.over_drawing == Some((id, None));
            if let Some(drawing) = self.drawing(id) {
                out.extend(drawing.lines().into_iter().map(|line| (line, strong)));
            }
        }
        out
    }

    /// What would be pulled by a press where the pointer is, in pieces.
    pub fn region_over(&self) -> Vec<[Vec3; 4]> {
        let Some((id, Some(i))) = self.over_drawing else {
            return Vec::new();
        };
        let Some(region) = self.drawing(id).and_then(|d| d.region(i)) else {
            return Vec::new();
        };
        let pieces = region.filled();
        pieces
            .iter()
            .map(|q| q.map(|p| region.at(p, 0.0)))
            .collect()
    }

    /// The sketch under the pointer: by its line, or by what one of its outlines
    /// goes round. Not through a part.
    fn drawing_at(&mut self, x: f64, y: f64) -> Option<(NodeId, Option<usize>)> {
        let drawings = self.seen_drawings();
        if drawings.is_empty() {
            return None;
        }
        let (eye, dir) = self.ray_at(x, y)?;
        let front = self
            .surface_of(x, y, self.seen())
            .map(|(_, (at, _))| (at - eye).dot(dir) / dir.dot(dir));
        // On a face is before it, by less than can be seen.
        let hidden = |e: &Self, t: f64| {
            let slack = e.pixel(eye + dir * t) * 2.0 / dir.length();
            front.is_some_and(|front| t > front + slack)
        };
        let mut best: Option<(f64, NodeId, Option<usize>)> = None;
        for id in drawings {
            let Some(drawing) = self.drawing(id) else {
                continue;
            };
            let met = self.meets_plane(&drawing.place, x, y);
            if met.is_some_and(|(t, _)| hidden(self, t)) {
                continue;
            }
            let on_line = drawing.lines().iter().any(|line| {
                let seen: Vec<_> = line.iter().map(|&p| self.seen_at(p).map(|s| s.0)).collect();
                seen.windows(2).any(|w| match w {
                    [Some(a), Some(b)] => segment_off((x, y), *a, *b) <= LINE,
                    _ => false,
                })
            });
            if on_line {
                return Some((id, None));
            }
            if let Some((t, p)) = met
                && let Some(i) = drawing.round(p)
                && best.is_none_or(|(before, ..)| t < before)
            {
                best = Some((t, id, Some(i)));
            }
        }
        best.map(|(_, id, i)| (id, i))
    }

    /// Whether the pointer is on a sketch.
    pub(super) fn hover_drawing(&mut self, x: f64, y: f64) -> bool {
        self.over_drawing = self.drawing_at(x, y);
        self.over_drawing.is_some()
    }

    /// A click in the view: inside an outline there is then an arrow to pull it
    /// by, and on a line the sketch is selected.
    pub(super) fn press_drawing(&mut self, x: f64, y: f64, add: bool) -> bool {
        let Some((id, which)) = self.drawing_at(x, y) else {
            return false;
        };
        match which {
            Some(i) if !add => {
                self.status = self.pull_outline(id, i).unwrap_or_else(|why| why);
            }
            _ => self.select_row(id, add),
        }
        true
    }

    /// Whether one sketch is selected and there is something in it to pull.
    pub fn can_pull_sketch(&self) -> bool {
        self.largest_outline().is_some()
    }

    fn largest_outline(&self) -> Option<(NodeId, usize)> {
        let [id] = self.selection()[..] else {
            return None;
        };
        Some((id, self.drawing(id)?.largest()?))
    }

    pub(super) fn pull_largest(&mut self) -> Result<String, String> {
        let Some((id, i)) = self.largest_outline() else {
            return Err(String::from("select a sketch with an outline that closes"));
        };
        self.pull_outline(id, i)
    }

    pub(super) fn pull_outline(&mut self, id: NodeId, i: usize) -> Result<String, String> {
        let region = self.drawing(id).and_then(|d| d.region(i));
        let Some(sketch) = region else {
            return Err(String::from("only an outline that closes can be pulled"));
        };
        let on = self.doc.part_under(&sketch);
        let outline = [sketch.outline].into_iter();
        self.begin_sketch(Sketching {
            place: Some(sketch.place),
            pulled: true,
            on,
            drawing: Some(id),
            outlines: outline.chain(sketch.holes).collect(),
            ..Sketching::to_choose(self.camera)
        });
        Ok(String::from(if on.is_some() {
            "drag the arrow: out adds to the part, and in cuts it"
        } else {
            "drag the arrow to give it volume"
        }))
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
                Outline::Open { corners } => Outline::Open {
                    corners: corners.iter().map(at).collect(),
                },
            }
        }
        (Outline::Open { corners }, Grip::Corner(i)) => {
            let mut corners = corners.clone();
            *corners.get_mut(i)? = to;
            Outline::Open { corners }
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
    let some = changed.is_closed() || matches!(changed, Outline::Open { .. });
    some.then_some(changed)
}
