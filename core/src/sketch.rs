//! What a solid was drawn as: an outline on a plane, and how far it was pulled.
//!
//! It is kept beside the solid for as long as the solid is still that, so that
//! either can be changed afterwards. Moving, turning and painting keep it; a cut
//! or a rounded edge leaves a solid that no outline says, and it goes.
//!
//! A [`Drawing`] is the other thing: outlines that are not a solid and are there
//! for themselves, whatever becomes of what was pulled from them.

use crate::{Edge, SnapPoint, Spot, edge};
use w3d_kernel::{Aabb, Mat4, Mesh, Profile, Vec3};

/// In the plane's own two axes.
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    Rectangle {
        min: (f64, f64),
        max: (f64, f64),
    },
    Circle {
        centre: (f64, f64),
        radius: f64,
    },
    Lines {
        corners: Vec<(f64, f64)>,
    },
    /// Lines that do not close: to measure and to draw from, and nothing can be
    /// pulled from them.
    Open {
        corners: Vec<(f64, f64)>,
    },
}

/// Outlines on one plane, which stay where they are drawn: solids are pulled
/// from them, and other things are put on their points.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub outlines: Vec<Outline>,
    /// As in [`Sketch::place`].
    pub place: Mat4,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sketch {
    pub outline: Outline,
    /// Outlines inside it that are left empty.
    pub holes: Vec<Outline>,
    /// How far it is pulled from its plane; less than nothing, to the other side.
    pub height: f64,
    /// From the plane, which is `z = 0` in its own axes, to the document.
    pub place: Mat4,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Meets {
    pub sides: bool,
    pub end: bool,
}

impl Outline {
    /// The profile, and where its own origin is on the plane: a kernel's
    /// rectangle and circle are about theirs.
    pub fn profile(&self) -> (Profile, (f64, f64)) {
        match self {
            Self::Rectangle { min, max } => (
                Profile::Rectangle {
                    width: max.0 - min.0,
                    height: max.1 - min.1,
                },
                ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5),
            ),
            Self::Circle { centre, radius } => (Profile::Circle { radius: *radius }, *centre),
            Self::Lines { corners } => (
                Profile::Polygon {
                    vertices: corners.clone(),
                },
                (0.0, 0.0),
            ),
            // None, which no kernel makes anything of.
            Self::Open { .. } => (
                Profile::Polygon {
                    vertices: Vec::new(),
                },
                (0.0, 0.0),
            ),
        }
    }

    /// Whether it goes round something.
    pub fn is_closed(&self) -> bool {
        self.profile().0.validate().is_ok()
    }

    fn is_sound(&self) -> bool {
        let points = self.points();
        let numbers = points.iter().all(|p| p.0.is_finite() && p.1.is_finite());
        numbers && (self.is_closed() || matches!(self, Self::Open { .. }) && points.len() > 1)
    }

    /// How much is in it, for which of two is the smaller.
    fn area(&self) -> f64 {
        area(&self.points())
    }

    pub fn contains(&self, p: (f64, f64)) -> bool {
        if !self.is_closed() {
            return false;
        }
        let points = self.points();
        let n = points.len();
        (0..n)
            .filter(|&i| {
                let (a, b) = (points[i], points[(i + 1) % n]);
                (a.1 > p.1) != (b.1 > p.1) && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0)
            })
            .count()
            % 2
            == 1
    }

    /// Whether all of it is in `other`, and neither goes over the other's edge.
    fn is_inside(&self, other: &Self) -> bool {
        let (mine, its) = (self.points(), other.points());
        let side = |a: (f64, f64), b: (f64, f64), p: (f64, f64)| {
            (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) > 0.0
        };
        let round = |v: &[(f64, f64)]| -> Vec<[(f64, f64); 2]> {
            (0..v.len()).map(|i| [v[i], v[(i + 1) % v.len()]]).collect()
        };
        let (edges, others) = (round(&mine), round(&its));
        mine.iter().all(|&p| other.contains(p))
            && !edges.iter().any(|&[a, b]| {
                others
                    .iter()
                    .any(|&[c, d]| side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b))
            })
    }

    /// Its corners, or enough of a circle to draw it, counter-clockwise.
    pub fn points(&self) -> Vec<(f64, f64)> {
        match self {
            Self::Rectangle { min, max } => vec![*min, (max.0, min.1), *max, (min.0, max.1)],
            Self::Circle { centre, radius } => (0..64)
                .map(|i| {
                    let (sin, cos) = (f64::from(i) / 64.0 * core::f64::consts::TAU).sin_cos();
                    (centre.0 + radius * cos, centre.1 + radius * sin)
                })
                .collect(),
            Self::Open { corners } => corners.clone(),
            Self::Lines { corners } => {
                let mut corners = corners.clone();
                if area(&corners) < 0.0 {
                    corners.reverse();
                }
                corners
            }
        }
    }

    /// Where its middle is, which is where it is pulled by.
    pub fn middle(&self) -> (f64, f64) {
        match self {
            Self::Rectangle { min, max } => ((min.0 + max.0) * 0.5, (min.1 + max.1) * 0.5),
            Self::Circle { centre, .. } => *centre,
            Self::Lines { corners } | Self::Open { corners } => {
                let n = corners.len().max(1) as f64;
                let sum = corners
                    .iter()
                    .fold((0.0, 0.0), |a, c| (a.0 + c.0, a.1 + c.1));
                (sum.0 / n, sum.1 / n)
            }
        }
    }

    /// The same one in units `by` as long.
    fn scaled(&self, by: (f64, f64)) -> Self {
        let at = |p: (f64, f64)| (p.0 * by.0, p.1 * by.1);
        match self {
            Self::Rectangle { min, max } => Self::Rectangle {
                min: at(*min),
                max: at(*max),
            },
            Self::Circle { centre, radius } => Self::Circle {
                centre: at(*centre),
                radius: radius * by.0,
            },
            Self::Lines { corners } => Self::Lines {
                corners: corners.iter().map(|&c| at(c)).collect(),
            },
            Self::Open { corners } => Self::Open {
                corners: corners.iter().map(|&c| at(c)).collect(),
            },
        }
    }

    /// With its edge moved in by `aside`, or out for less than nothing.
    pub(crate) fn aside(&self, aside: f64) -> Option<Self> {
        let to = match self {
            Self::Rectangle { min, max } => Self::Rectangle {
                min: (min.0 + aside, min.1 + aside),
                max: (max.0 - aside, max.1 - aside),
            },
            Self::Circle { centre, radius } => Self::Circle {
                centre: *centre,
                radius: radius - aside,
            },
            Self::Lines { .. } => Self::Lines {
                corners: crate::face::offset_polygon(&self.points(), aside),
            },
            Self::Open { .. } => return None,
        };
        to.is_closed().then_some(to)
    }

    /// What it is made of.
    pub fn edges(&self) -> Vec<Edge> {
        if let Self::Circle { centre, radius } = *self {
            return vec![Edge::Circle { centre, radius }];
        }
        let points = self.points();
        let back = points
            .first()
            .filter(|_| !matches!(self, Self::Open { .. }));
        let round: Vec<_> = points.iter().chain(back).collect();
        let sides = round.windows(2);
        sides.map(|w| Edge::Line { a: *w[0], b: *w[1] }).collect()
    }

    /// The points of it that something is put on.
    pub fn anchors(&self) -> Vec<((f64, f64), Spot)> {
        let corners = match self {
            Self::Circle { centre, radius } => {
                let rim = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)]
                    .map(|(x, y)| ((centre.0 + x * radius, centre.1 + y * radius), Spot::End));
                return [(*centre, Spot::Centre)].into_iter().chain(rim).collect();
            }
            _ => self.points(),
        };
        let n = corners.len();
        let sides = if matches!(self, Self::Open { .. }) {
            n.saturating_sub(1)
        } else {
            n
        };
        let middles = (0..sides).map(|i| {
            let (a, b) = (corners[i], corners[(i + 1) % n]);
            (((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5), Spot::Middle)
        });
        let centre = matches!(self, Self::Rectangle { .. }).then(|| (self.middle(), Spot::Centre));
        let own = corners.iter().map(|&c| (c, Spot::Corner));
        own.chain(middles).chain(centre).collect()
    }
}

impl Drawing {
    pub fn is_sound(&self) -> bool {
        let placed = self.place.0.iter().flatten().all(|v| v.is_finite());
        placed && !self.outlines.is_empty() && self.outlines.iter().all(Outline::is_sound)
    }

    #[must_use]
    pub fn moved(self, m: &Mat4) -> Self {
        Self {
            place: m.mul(&self.place),
            ..self
        }
    }

    pub fn at(&self, (x, y): (f64, f64)) -> Vec3 {
        self.place.transform_point(Vec3::new(x, y, 0.0))
    }

    /// Each outline as the line to draw, in the document.
    pub fn lines(&self) -> Vec<Vec<Vec3>> {
        let line = |o: &Outline| {
            let points = o.points();
            let back = points
                .first()
                .filter(|_| !matches!(o, Outline::Open { .. }));
            points.iter().chain(back).map(|&p| self.at(p)).collect()
        };
        self.outlines.iter().map(line).collect()
    }

    pub fn bounds(&self) -> Aabb {
        let mut all = Aabb::EMPTY;
        for p in self.lines().into_iter().flatten() {
            all.expand(p);
        }
        all
    }

    /// What something else is put on: the points of its outlines, and where
    /// they cross. `near` is how far apart two places are still the same one.
    pub fn anchors(&self, near: f64) -> Vec<SnapPoint> {
        let own = self.outlines.iter().flat_map(Outline::anchors).collect();
        let edges: Vec<Edge> = self.outlines.iter().flat_map(Outline::edges).collect();
        edge::placed(edge::with_crossings(own, &edges, near), &self.place)
    }

    /// The smallest outline round a point of the plane.
    pub fn round(&self, p: (f64, f64)) -> Option<usize> {
        (0..self.outlines.len())
            .filter(|&i| self.outlines[i].contains(p))
            .min_by(|&a, &b| self.outlines[a].area().total_cmp(&self.outlines[b].area()))
    }

    pub fn largest(&self) -> Option<usize> {
        (0..self.outlines.len())
            .filter(|&i| self.outlines[i].is_closed())
            .max_by(|&a, &b| self.outlines[a].area().total_cmp(&self.outlines[b].area()))
    }

    /// What is pulled from one of its outlines: less what is drawn inside it.
    pub fn region(&self, i: usize) -> Option<Sketch> {
        let outline = self.outlines.get(i).filter(|o| o.is_closed())?;
        let inside: Vec<&Outline> = (self.outlines.iter().enumerate())
            .filter(|(j, o)| *j != i && o.is_closed() && o.is_inside(outline))
            .map(|(_, o)| o)
            .collect();
        // Not what is inside one of those.
        let holes = inside
            .iter()
            .filter(|o| !inside.iter().any(|by| o.is_inside(by)));
        Some(Sketch {
            outline: outline.clone(),
            holes: holes.map(|&o| o.clone()).collect(),
            height: 0.0,
            place: self.place,
        })
    }
}

impl Sketch {
    /// Why no solid can be made of it, if none can.
    pub fn trouble(&self) -> Option<&'static str> {
        if self.height == 0.0 || !self.height.is_finite() {
            return Some("it is flat: pull it up or down");
        }
        let (profile, at) = self.outline.profile();
        if !at.0.is_finite() || !at.1.is_finite() || profile.validate().is_err() {
            return Some("its outline does not close around anything");
        }
        let inside = |h: &Outline| h.is_closed() && h.is_inside(&self.outline);
        if !self.holes.iter().all(inside) {
            return Some("what is cut out of it is not all inside it");
        }
        None
    }

    #[must_use]
    pub fn moved(self, m: &Mat4) -> Self {
        Self {
            place: m.mul(&self.place),
            ..self
        }
    }

    /// A point of the plane, or off it by `z`, in the document.
    pub fn at(&self, (x, y): (f64, f64), z: f64) -> Vec3 {
        self.place.transform_point(Vec3::new(x, y, z))
    }

    /// With the size it has in the document taken into its own numbers, so that
    /// a side it says is 20 long is. Not one that leans, nor a circle that
    /// stopped being round: those are only right in the axes they have.
    #[must_use]
    pub fn to_size(self, near: f64) -> Self {
        let m = &self.place;
        let [x, y, z] = [Vec3::X, Vec3::Y, Vec3::Z].map(|a| m.transform_vector(a));
        let long = [x.length(), y.length(), z.length()];
        let square = [x.dot(y), y.dot(z), z.dot(x)]
            .iter()
            .all(|d| d.abs() <= near);
        let round = (long[0] - long[1]).abs() <= near
            || !(self.holes.iter().chain([&self.outline]))
                .any(|o| matches!(o, Outline::Circle { .. }));
        if !square || !round || long.iter().any(|&l| l <= near) {
            return self;
        }
        let back = Mat4::from_scale(Vec3::new(1.0 / long[0], 1.0 / long[1], 1.0 / long[2]));
        Self {
            outline: self.outline.scaled((long[0], long[1])),
            holes: (self.holes.iter())
                .map(|h| h.scaled((long[0], long[1])))
                .collect(),
            height: self.height * long[2],
            place: m.mul(&back),
        }
    }

    /// What it is with the flat side that faces `normal` moved out by
    /// `distance`, when that is still an outline that was pulled: the side it
    /// ends at, the one it begins at, or one of a rectangle's.
    pub(crate) fn side_moved(&self, normal: Vec3, distance: f64, near: f64) -> Option<Self> {
        let mut to = self.clone().to_size(near);
        let axis = |v: Vec3| to.place.transform_vector(v);
        let faces = |v: Vec3| (axis(v) - normal).length() <= near;
        let up = if to.height < 0.0 { -1.0 } else { 1.0 };
        if faces(Vec3::Z * up) {
            to.height += distance * up;
        } else if faces(Vec3::Z * -up) {
            to.height += distance * up;
            let back = Mat4::from_translation(Vec3::new(0.0, 0.0, -distance * up));
            to.place = to.place.mul(&back);
        } else {
            let (right, left) = (faces(Vec3::X), faces(Vec3::X * -1.0));
            let (far, close) = (faces(Vec3::Y), faces(Vec3::Y * -1.0));
            let Outline::Rectangle { min, max } = &mut to.outline else {
                return None;
            };
            match (right, left, far, close) {
                (true, ..) => max.0 += distance,
                (_, true, ..) => min.0 -= distance,
                (_, _, true, _) => max.1 += distance,
                (.., true) => min.1 -= distance,
                _ => return None,
            }
            if max.0 <= min.0 || max.1 <= min.1 {
                return None;
            }
        }
        (to.height * up > 0.0 && to.trouble().is_none()).then_some(to)
    }

    /// Where a side of it, or the end it is pulled to, is in the plane of a side
    /// of `part`: within `near`, which is when a boolean may not tell them apart.
    pub(crate) fn meets(&self, part: &Mesh, near: f64) -> Meets {
        let Some(back) = crate::sections::inverse(&self.place) else {
            return Meets::default();
        };
        let points = self.outline.points();
        let n = points.len();
        let round = match self.outline {
            Outline::Circle { centre, radius } => Some((centre, radius)),
            _ => None,
        };
        let mut meets = Meets::default();
        for t in part.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| {
                let [x, y, z] = part.positions[i as usize];
                back.transform_point(Vec3::new(x.into(), y.into(), z.into()))
            });
            let Some(facing) = (b - a).cross(c - a).normalize(0.0) else {
                continue;
            };
            if facing.z.abs() > 0.999 {
                meets.end |= (a.z - self.height).abs() <= near;
            } else if facing.z.abs() < 0.001 {
                let off = |p: (f64, f64)| facing.dot(Vec3::new(p.0, p.1, a.z) - a);
                meets.sides |= match round {
                    Some((centre, radius)) => (off(centre).abs() - radius).abs() <= near,
                    None => (0..n).any(|i| {
                        off(points[i]).abs() <= near && off(points[(i + 1) % n]).abs() <= near
                    }),
                };
            }
        }
        meets
    }

    /// The solid as triangles, without a kernel, for while it is being pulled.
    /// Flat, it is only its outline filled in.
    pub fn mesh(&self) -> Mesh {
        let mut mesh = Mesh::default();
        let (low, high) = (self.height.min(0.0), self.height.max(0.0));
        let axis = |v: Vec3| self.place.transform_vector(v);
        let turned = axis(Vec3::X).dot(axis(Vec3::Y).cross(axis(Vec3::Z))) < 0.0;
        let mut add = |face: u32, corners: [Vec3; 4], facing: Vec3| {
            let first = mesh.positions.len() as u32;
            let Some(out) = facing.normalize(0.0) else {
                return;
            };
            for p in corners {
                mesh.positions.push([p.x as f32, p.y as f32, p.z as f32]);
                mesh.normals
                    .push([out.x as f32, out.y as f32, out.z as f32]);
            }
            for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
                let (b, c) = if turned { (c, b) } else { (b, c) };
                mesh.indices.extend([a, b, c].map(|i| first + i));
                mesh.face_of_triangle.push(face);
            }
        };
        let up = axis(Vec3::Z);
        for [a, b, c, d] in self.filled() {
            add(0, [a, b, c, d].map(|p| self.at(p, high)), up);
            add(1, [a, d, c, b].map(|p| self.at(p, low)), up * -1.0);
        }
        if low < high {
            let mut face = 2;
            for (i, outline) in [&self.outline].into_iter().chain(&self.holes).enumerate() {
                let mut points = outline.points();
                if i > 0 {
                    // Round a hole what is solid is on the other side.
                    points.reverse();
                }
                let n = points.len();
                for i in 0..n {
                    let (p, q) = (points[i], points[(i + 1) % n]);
                    let corners = [(p, low), (q, low), (q, high), (p, high)];
                    let out = axis(Vec3::new(q.1 - p.1, p.0 - q.0, 0.0));
                    add(face, corners.map(|(p, z)| self.at(p, z)), out);
                    face += 1;
                }
            }
        }
        mesh
    }

    /// What is inside it and not in its holes, as four-sided pieces that go
    /// counter-clockwise: one between each two heights that have a corner.
    pub fn filled(&self) -> Vec<[(f64, f64); 4]> {
        let mut edges = Vec::new();
        for outline in [&self.outline].into_iter().chain(&self.holes) {
            let points = outline.points();
            let n = points.len();
            edges.extend((0..n).map(|i| (points[i], points[(i + 1) % n])));
        }
        let mut heights: Vec<f64> = edges.iter().map(|(a, _)| a.1).collect();
        heights.sort_by(f64::total_cmp);
        heights.dedup();
        let mut out = Vec::new();
        for pair in heights.windows(2) {
            let (low, high) = (pair[0], pair[1]);
            let mut across: Vec<(f64, f64)> = edges
                .iter()
                .filter(|(a, b)| a.1.min(b.1) <= low && a.1.max(b.1) >= high)
                .map(|(a, b)| {
                    let x = |y: f64| a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
                    (x(low), x(high))
                })
                .collect();
            across.sort_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)));
            for side in across.as_chunks::<2>().0 {
                let (left, right) = (side[0], side[1]);
                out.push([
                    (left.0, low),
                    (right.0, low),
                    (right.1, high),
                    (left.1, high),
                ]);
            }
        }
        out
    }
}

fn area(points: &[(f64, f64)]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            (a.0 * b.1 - b.0 * a.1) * 0.5
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn volume(mesh: &Mesh) -> f64 {
        let p = |i: u32| {
            let q = mesh.positions[i as usize];
            Vec3::new(q[0].into(), q[1].into(), q[2].into())
        };
        mesh.indices
            .chunks(3)
            .map(|t| p(t[0]).dot(p(t[1]).cross(p(t[2]))) / 6.0)
            .sum()
    }

    #[test]
    fn what_is_shown_is_closed_and_faces_outwards_whichever_way_it_is_pulled() {
        let l = Outline::Lines {
            // An L, drawn clockwise.
            corners: vec![
                (0.0, 0.0),
                (0.0, 4.0),
                (2.0, 4.0),
                (2.0, 2.0),
                (4.0, 2.0),
                (4.0, 0.0),
            ],
        };
        for height in [5.0, -5.0] {
            for place in [Mat4::IDENTITY, Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))] {
                let sketch = Sketch {
                    outline: l.clone(),
                    holes: Vec::new(),
                    height,
                    place,
                };
                assert!((volume(&sketch.mesh()) - 60.0).abs() < 1.0e-4);
                let holed = Sketch {
                    holes: vec![Outline::Rectangle {
                        min: (0.5, 0.5),
                        max: (1.5, 3.5),
                    }],
                    ..sketch
                };
                assert!((volume(&holed.mesh()) - 45.0).abs() < 1.0e-4);
            }
        }
    }

    #[test]
    fn its_numbers_are_the_size_it_was_made() {
        let sketch = Sketch {
            outline: Outline::Rectangle {
                min: (-1.0, -1.0),
                max: (1.0, 1.0),
            },
            holes: Vec::new(),
            height: 1.0,
            place: Mat4::from_translation(Vec3::new(7.0, 0.0, 0.0))
                .mul(&Mat4::from_scale(Vec3::new(10.0, 5.0, 3.0))),
        };
        let sized = sketch.to_size(1.0e-6);
        assert_eq!(
            sized.outline,
            Outline::Rectangle {
                min: (-10.0, -5.0),
                max: (10.0, 5.0),
            }
        );
        assert!((sized.height - 3.0).abs() < 1.0e-12);
        assert!((sized.at((10.0, 5.0), 3.0) - Vec3::new(17.0, 5.0, 3.0)).length() < 1.0e-12);
    }

    #[test]
    fn what_is_pressed_is_the_smallest_round_it_without_what_is_inside_it() {
        let circle = |x: f64, radius: f64| Outline::Circle {
            centre: (x, 0.0),
            radius,
        };
        let drawing = Drawing {
            outlines: vec![
                Outline::Rectangle {
                    min: (-20.0, -10.0),
                    max: (20.0, 10.0),
                },
                circle(0.0, 6.0),
                circle(0.0, 2.0),
                // Over the edge of it, and so nothing of its.
                circle(20.0, 3.0),
                Outline::Open {
                    corners: vec![(-15.0, 0.0), (-12.0, 0.0)],
                },
            ],
            place: Mat4::IDENTITY,
        };
        assert!(drawing.is_sound());
        assert_eq!(drawing.round((-15.0, 0.0)), Some(0));
        assert_eq!(drawing.round((4.0, 0.0)), Some(1));
        assert_eq!(drawing.round((0.0, 0.0)), Some(2));
        assert_eq!(drawing.round((50.0, 0.0)), None);
        assert_eq!(drawing.region(0).unwrap().holes, [circle(0.0, 6.0)]);
        assert_eq!(drawing.region(1).unwrap().holes, [circle(0.0, 2.0)]);
        assert!(drawing.region(4).is_none());
        assert_eq!(drawing.anchors(1.0e-6).len(), 9 + 3 * 5 + 3);
    }
}
