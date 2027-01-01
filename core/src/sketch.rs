//! What a solid was drawn as: an outline on a plane, and how far it was pulled.
//!
//! It is kept beside the solid for as long as the solid is still that, so that
//! either can be changed afterwards. Moving, turning and painting keep it; a cut
//! or a rounded edge leaves a solid that no outline says, and it goes.

use w3d_kernel::{Mat4, Mesh, Profile, Vec3};

/// In the plane's own two axes.
#[derive(Clone, Debug, PartialEq)]
pub enum Outline {
    Rectangle { min: (f64, f64), max: (f64, f64) },
    Circle { centre: (f64, f64), radius: f64 },
    Lines { corners: Vec<(f64, f64)> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sketch {
    pub outline: Outline,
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
        }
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
            Self::Lines { corners } => {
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
        }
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
        let round =
            !matches!(self.outline, Outline::Circle { .. }) || (long[0] - long[1]).abs() <= near;
        if !square || !round || long.iter().any(|&l| l <= near) {
            return self;
        }
        let back = Mat4::from_scale(Vec3::new(1.0 / long[0], 1.0 / long[1], 1.0 / long[2]));
        Self {
            outline: self.outline.scaled((long[0], long[1])),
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
        (to.height * up > 0.0).then_some(to)
    }

    /// What a kernel is asked for: an outline about its own origin, how far up
    /// it goes, and where that is taken.
    pub(crate) fn recipe(&self) -> (Profile, f64, Mat4) {
        let (profile, (x, y)) = self.outline.profile();
        let from = Vec3::new(x, y, self.height.min(0.0));
        let place = self.place.mul(&Mat4::from_translation(from));
        (profile, self.height.abs(), place)
    }

    /// [`Sketch::recipe`] with its outline moved in by `aside`, or out for less
    /// than nothing.
    pub(crate) fn recipe_aside(&self, aside: f64) -> Option<(Profile, f64, Mat4)> {
        let mut to = self.clone();
        match &mut to.outline {
            Outline::Rectangle { min, max } => {
                *min = (min.0 + aside, min.1 + aside);
                *max = (max.0 - aside, max.1 - aside);
            }
            Outline::Circle { radius, .. } => *radius -= aside,
            lines @ Outline::Lines { .. } => {
                let corners = crate::face::offset_polygon(&lines.points(), aside);
                *lines = Outline::Lines { corners };
            }
        }
        to.trouble().is_none().then(|| to.recipe())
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
        let points = self.outline.points();
        let n = points.len();
        let mut mesh = Mesh::default();
        let (low, high) = (self.height.min(0.0), self.height.max(0.0));
        let axis = |v: Vec3| self.place.transform_vector(v);
        let turned = axis(Vec3::X).dot(axis(Vec3::Y).cross(axis(Vec3::Z))) < 0.0;
        let flat = filled(&points);
        let mut face = 0;
        let mut add = |corners: &[Vec3], triangles: &[[usize; 3]], facing: Vec3| {
            let first = mesh.positions.len() as u32;
            let Some(out) = facing.normalize(0.0) else {
                return;
            };
            for p in corners {
                mesh.positions.push([p.x as f32, p.y as f32, p.z as f32]);
                mesh.normals
                    .push([out.x as f32, out.y as f32, out.z as f32]);
            }
            for &[a, b, c] in triangles {
                let (b, c) = if turned { (c, b) } else { (b, c) };
                mesh.indices
                    .extend([a, b, c].map(|i| first + u32::try_from(i).unwrap_or(0)));
                mesh.face_of_triangle.push(face);
            }
            face += 1;
        };
        let up = axis(Vec3::Z);
        let level = |z: f64| -> Vec<Vec3> { points.iter().map(|&p| self.at(p, z)).collect() };
        let (bottom, top) = (level(low), level(high));
        let under: Vec<[usize; 3]> = flat.iter().map(|&[a, b, c]| [a, c, b]).collect();
        add(&top, &flat, up);
        add(&bottom, &under, up * -1.0);
        if low < high {
            for i in 0..n {
                let j = (i + 1) % n;
                let corners = [bottom[i], bottom[j], top[j], top[i]];
                let (dx, dy) = (points[j].0 - points[i].0, points[j].1 - points[i].1);
                add(
                    &corners,
                    &[[0, 1, 2], [0, 2, 3]],
                    axis(Vec3::new(dy, -dx, 0.0)),
                );
            }
        }
        mesh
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

/// Triangles over an outline that goes counter-clockwise, an ear at a time.
fn filled(points: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let turn = |a: usize, b: usize, c: usize| area(&[points[a], points[b], points[c]]);
    let mut left: Vec<usize> = (0..points.len()).collect();
    let mut out = Vec::new();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            turn(a, b, c) > 0.0
                && !left.iter().any(|&p| {
                    ![a, b, c].contains(&p)
                        && turn(a, b, p) >= 0.0
                        && turn(b, c, p) >= 0.0
                        && turn(c, a, p) >= 0.0
                })
        });
        // One that crosses itself has none at some point, and is shown no
        // further than that.
        let Some(i) = ear else {
            // A corner that is none, on a straight side, is passed over.
            let straight =
                (0..n).find(|&i| turn(left[(i + n - 1) % n], left[i], left[(i + 1) % n]) == 0.0);
            match straight {
                Some(i) => {
                    left.remove(i);
                    continue;
                }
                None => break,
            }
        };
        out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        left.remove(i);
    }
    out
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
                    height,
                    place,
                };
                assert!((volume(&sketch.mesh()) - 60.0).abs() < 1.0e-4);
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
}
