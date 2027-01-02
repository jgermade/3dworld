//! The places on a solid that something else is likely to be put at: its
//! corners, the middle of a straight side, the centre of a round one, the two
//! ends of a shape of sections, and the centre of the whole.
//!
//! All of it is read off the mesh that is drawn, so that asking costs no kernel
//! call, and what is caught is what is seen.

use crate::sections::Shape;
use std::collections::BTreeMap;
use w3d_kernel::{Aabb, Mesh, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Corner,
    Middle,
    Centre,
    End,
    /// The middle of the round of an end.
    Knuckle,
    Joint,
    /// Where two lines of a sketch cross.
    Crossing,
}

impl Spot {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Corner => "corner",
            Self::Middle => "middle of an edge",
            Self::Centre => "centre",
            Self::End => "end",
            Self::Knuckle => "knuckle",
            Self::Joint => "joint",
            Self::Crossing => "crossing",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapPoint {
    pub at: Vec3,
    pub spot: Spot,
}

/// How far from round or from straight, as a part of its size, a side is still
/// taken for one. It has been through `f32`.
const TRUE: f64 = 1.0e-3;
/// More than this many is a surface and not a choice.
const MOST: usize = 160;

/// A side of the solid, as the points along it.
pub(crate) struct Side {
    pub along: Vec<Vec3>,
    pub ends: Option<(Vec3, Vec3)>,
}

/// `near` is how far apart two places are still the same one.
#[must_use]
pub fn snap_points(mesh: &Mesh, shape: Option<&Shape>, near: f64) -> Vec<SnapPoint> {
    let point = |at, spot| SnapPoint { at, spot };
    let same = |a: Vec3, b: Vec3| (a - b).length() <= near;
    let mut out: Vec<SnapPoint> = Vec::new();
    let mut add = |p: SnapPoint| {
        if !out.iter().any(|q| same(q.at, p.at)) {
            out.push(p);
        }
    };
    if let Some(shape) = shape
        && let Some((a, b)) = shape.sections.tips()
    {
        add(point(shape.place.transform_point(a), Spot::End));
        add(point(shape.place.transform_point(b), Spot::End));
        for at in shape.sections.knuckles().into_iter().flatten() {
            add(point(shape.place.transform_point(at), Spot::Knuckle));
        }
    }

    let sides = sides(mesh, near);
    if sides.len() <= MOST {
        // Where two sides that have ends meet. The seam of a cylinder has two
        // and meets no other, and nobody sees it.
        let ends: Vec<Vec3> = sides
            .iter()
            .filter_map(|s| s.ends)
            .flat_map(|(a, b)| [a, b])
            .collect();
        let corner = |p: Vec3| ends.iter().filter(|&&q| same(p, q)).count() > 1;
        for &p in ends.iter().filter(|&&p| corner(p)) {
            add(point(p, Spot::Corner));
        }
        for side in &sides {
            match side.ends {
                Some((a, b)) if side.is_straight() => {
                    if corner(a) && corner(b) {
                        add(point((a + b) * 0.5, Spot::Middle));
                    }
                }
                _ => {
                    if let Some(at) = side.centre() {
                        add(point(at, Spot::Centre));
                    }
                }
            }
        }
    }

    let mut all = Aabb::EMPTY;
    for &p in &mesh.positions {
        all.expand(place(p));
    }
    if !all.is_empty() {
        add(point(all.center(), Spot::Centre));
    }
    out
}

fn place([x, y, z]: [f32; 3]) -> Vec3 {
    Vec3::new(f64::from(x), f64::from(y), f64::from(z))
}

pub(crate) fn sides(mesh: &Mesh, near: f64) -> Vec<Side> {
    let mut found: BTreeMap<u32, Vec<[Vec3; 2]>> = BTreeMap::new();
    for line in 0..mesh.line_count() {
        // A backend that does not say which side a line is of has none.
        let Some(side) = mesh.edge_of_line(line) else {
            return Vec::new();
        };
        let at = |i: usize| place(mesh.line_positions[mesh.line_indices[i] as usize]);
        found
            .entry(side)
            .or_default()
            .push([at(line * 2), at(line * 2 + 1)]);
        if found.len() > MOST {
            return Vec::new();
        }
    }
    found
        .into_values()
        .filter_map(|lines| {
            let first = lines.first()?[0];
            let last = lines.last()?[1];
            let mut along = vec![first];
            along.extend(lines.iter().map(|l| l[1]));
            let open = (first - last).length() > near;
            Some(Side {
                along,
                ends: open.then_some((first, last)),
            })
        })
        .collect()
}

impl Side {
    pub fn is_straight(&self) -> bool {
        let long: f64 = self.along.windows(2).map(|w| (w[1] - w[0]).length()).sum();
        self.ends
            .is_some_and(|(a, b)| long - (b - a).length() <= long * TRUE)
    }

    /// The centre of the circle it is, or is a part of.
    pub fn centre(&self) -> Option<Vec3> {
        let n = self.along.len();
        if n < 5 {
            return None;
        }
        let [a, b, c] = [0, n / 3, 2 * n / 3].map(|i| self.along[i]);
        let (u, v) = (b - a, c - a);
        let square = u.cross(v);
        let flat = square.dot(square);
        if flat == 0.0 {
            return None;
        }
        let at = a + (square.cross(u) * v.dot(v) + v.cross(square) * u.dot(u)) * (0.5 / flat);
        let radius = (a - at).length();
        self.along
            .iter()
            .all(|&p| ((p - at).length() - radius).abs() <= radius * TRUE)
            .then_some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(sides: &[Vec<[f32; 3]>]) -> Mesh {
        let mut mesh = Mesh::default();
        for (i, side) in sides.iter().enumerate() {
            for w in side.windows(2) {
                for p in w {
                    mesh.line_indices.push(mesh.line_positions.len() as u32);
                    mesh.line_positions.push(*p);
                    mesh.positions.push(*p);
                }
                mesh.edge_of_line.push(i as u32);
            }
        }
        mesh
    }

    fn arc(from: f32, to: f32) -> Vec<[f32; 3]> {
        (0..=12)
            .map(|i| {
                let t = (from + (to - from) * i as f32 / 12.0).to_radians();
                [7.0 + 3.0 * t.cos(), 2.0, 4.0 + 3.0 * t.sin()]
            })
            .collect()
    }

    fn spots(mesh: &Mesh, spot: Spot) -> Vec<Vec3> {
        let all = snap_points(mesh, None, 1.0e-4);
        let of = all.iter().filter(|p| p.spot == spot);
        of.map(|p| p.at).collect()
    }

    #[test]
    fn two_sides_that_meet_have_a_corner_and_a_middle_each_only_between_corners() {
        let square = [
            vec![[0., 0., 0.], [4., 0., 0.]],
            vec![[4., 0., 0.], [4., 0., 2.]],
            vec![[4., 0., 2.], [0., 0., 0.]],
        ];
        let m = mesh(&square);
        assert_eq!(spots(&m, Spot::Corner).len(), 3);
        assert_eq!(spots(&m, Spot::Middle).len(), 3);
        // The seam of a cylinder is a side by itself.
        let m = mesh(&square[..1]);
        assert!(spots(&m, Spot::Corner).is_empty() && spots(&m, Spot::Middle).is_empty());
    }

    #[test]
    fn what_is_round_or_a_part_of_it_has_its_centre() {
        for to in [360.0, 100.0] {
            let found = spots(&mesh(&[arc(0.0, to)]), Spot::Centre);
            let centre = Vec3::new(7.0, 2.0, 4.0);
            assert!((found[0] - centre).length() < 1.0e-4, "{found:?}");
        }
    }

    #[test]
    fn a_line_that_is_neither_has_only_the_middle_of_everything() {
        let wave = (0..9).map(|i| [i as f32, (i % 3) as f32, 0.0]).collect();
        let m = mesh(&[wave]);
        assert_eq!(snap_points(&m, None, 1.0e-4).len(), 1);
    }
}
