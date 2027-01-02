//! The lines and circles of a plane: where they cross, and where they would if
//! the lines went on for ever.

use crate::snap::{self, SnapPoint, Spot};
use w3d_kernel::{Mat4, Mesh};

type Flat = (f64, f64);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    Line { a: Flat, b: Flat },
    Circle { centre: Flat, radius: f64 },
}

impl Edge {
    /// A level line through a point, or an upright one.
    #[must_use]
    pub fn through((x, y): Flat, level: bool) -> Self {
        let (right, up) = if level { (1.0, 0.0) } else { (0.0, 1.0) };
        Self::Line {
            a: (x, y),
            b: (x + right, y + up),
        }
    }

    #[must_use]
    pub fn moved(self, by: Flat) -> Self {
        let at = |p: Flat| (p.0 + by.0, p.1 + by.1);
        match self {
            Self::Line { a, b } => Self::Line { a: at(a), b: at(b) },
            Self::Circle { centre, radius } => Self::Circle {
                centre: at(centre),
                radius,
            },
        }
    }

    pub fn is_level(&self) -> bool {
        matches!(self, Self::Line { a, b } if a.1 == b.1)
    }

    pub fn is_upright(&self) -> bool {
        matches!(self, Self::Line { a, b } if a.0 == b.0)
    }

    /// The place on it, or on where it would go on to, that is nearest to `p`.
    pub fn nearest(&self, p: Flat) -> Option<Flat> {
        match *self {
            Self::Line { a, b } => Some(self.pinned(between(a, b, share(a, b, p)?))),
            Self::Circle { centre, radius } => {
                let (x, y) = (p.0 - centre.0, p.1 - centre.1);
                let far = x.hypot(y);
                let by = radius / far;
                (far > 0.0).then_some((centre.0 + x * by, centre.1 + y * by))
            }
        }
    }

    /// Whether a place that is on it is on what there is of it.
    fn has(&self, p: Flat) -> bool {
        match *self {
            Self::Line { a, b } => share(a, b, p).is_some_and(|t| (0.0..=1.0).contains(&t)),
            Self::Circle { .. } => true,
        }
    }

    /// As it says itself, where it is level or upright: a place on it that was
    /// worked out is off by the last figure.
    fn pinned(&self, p: Flat) -> Flat {
        match *self {
            Self::Line { a, .. } if self.is_upright() => (a.0, p.1),
            Self::Line { a, .. } if self.is_level() => (p.0, a.1),
            _ => p,
        }
    }

    /// Where the two meet, as long as lines are for ever. What is no further
    /// apart than `near` touches.
    pub fn meets(&self, other: &Self, near: f64) -> Vec<Flat> {
        let found = match (*self, *other) {
            (Self::Line { a, b }, Self::Line { a: c, b: d }) => {
                let (u, v) = ((b.0 - a.0, b.1 - a.1), (d.0 - c.0, d.1 - c.1));
                let apart = u.0 * v.1 - u.1 * v.0;
                if apart == 0.0 {
                    return Vec::new();
                }
                let t = ((c.0 - a.0) * v.1 - (c.1 - a.1) * v.0) / apart;
                vec![between(a, b, t)]
            }
            (Self::Line { a, b }, Self::Circle { centre, radius })
            | (Self::Circle { centre, radius }, Self::Line { a, b }) => {
                let Some(t) = share(a, b, centre) else {
                    return Vec::new();
                };
                let foot = between(a, b, t);
                let far = (foot.0 - centre.0).hypot(foot.1 - centre.1);
                if (far - radius).abs() <= near {
                    vec![foot]
                } else if far > radius {
                    Vec::new()
                } else {
                    let long = (b.0 - a.0).hypot(b.1 - a.1);
                    let by = (radius * radius - far * far).sqrt() / long;
                    vec![between(a, b, t - by), between(a, b, t + by)]
                }
            }
            (
                Self::Circle { centre: c, radius },
                Self::Circle {
                    centre: d,
                    radius: other,
                },
            ) => {
                let (x, y) = (d.0 - c.0, d.1 - c.1);
                let far = x.hypot(y);
                if far <= near {
                    return Vec::new();
                }
                let (x, y) = (x / far, y / far);
                // How far towards the other's middle, and how far to the sides.
                let on = (far * far + radius * radius - other * other) / (2.0 * far);
                let at = |on: f64, aside: f64| (c.0 + x * on - y * aside, c.1 + y * on + x * aside);
                let apart = far - (radius + other);
                let inside = (radius - other).abs() - far;
                if apart.abs() <= near || inside.abs() <= near {
                    vec![at(if on < 0.0 { -radius } else { radius }, 0.0)]
                } else if apart > 0.0 || inside > 0.0 {
                    Vec::new()
                } else {
                    let aside = (radius * radius - on * on).max(0.0).sqrt();
                    vec![at(on, aside), at(on, -aside)]
                }
            }
        };
        let pinned = found.into_iter().map(|p| other.pinned(self.pinned(p)));
        pinned.collect()
    }

    /// Where the two cross as they are.
    pub fn crosses(&self, other: &Self, near: f64) -> Vec<Flat> {
        let mut all = self.meets(other, near);
        all.retain(|&p| self.has(p) && other.has(p));
        all
    }
}

fn between(a: Flat, b: Flat, t: f64) -> Flat {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// How much of the way from `a` to `b` the foot of `p` is.
fn share(a: Flat, b: Flat, p: Flat) -> Option<f64> {
    let (x, y) = (b.0 - a.0, b.1 - a.1);
    let long = x * x + y * y;
    let t = ((p.0 - a.0) * x + (p.1 - a.1) * y) / long;
    t.is_finite().then_some(t)
}

/// Every place where two of them cross.
#[must_use]
pub fn crossings(edges: &[Edge], near: f64) -> Vec<Flat> {
    let pairs = edges.iter().enumerate();
    pairs
        .flat_map(|(i, a)| edges[i + 1..].iter().flat_map(|b| a.crosses(b, near)))
        .collect()
}

/// The sides of a solid that are in a plane, whose own axes `back` goes to.
#[must_use]
pub fn sides_in(mesh: &Mesh, back: &Mat4, near: f64) -> Vec<Edge> {
    let sides = snap::sides(mesh, near).into_iter();
    sides
        .filter_map(|side| {
            let flat = side.along.iter().map(|&p| back.transform_point(p));
            let mut flat = flat.filter(|p| p.z.abs() <= near);
            let whole = flat.by_ref().count() == side.along.len();
            let at = |p| {
                let p = back.transform_point(p);
                (p.x, p.y)
            };
            match side.ends.filter(|_| whole) {
                Some((a, b)) if side.is_straight() => Some(Edge::Line { a: at(a), b: at(b) }),
                // An arc would be taken for all of its circle.
                None if whole => {
                    let (centre, rim) = (at(side.centre()?), at(side.along[0]));
                    Some(Edge::Circle {
                        centre,
                        radius: (rim.0 - centre.0).hypot(rim.1 - centre.1),
                    })
                }
                _ => None,
            }
        })
        .collect()
}

/// With the places where `edges` cross, but for those there is a point at.
pub(crate) fn with_crossings(
    mut points: Vec<(Flat, Spot)>,
    edges: &[Edge],
    near: f64,
) -> Vec<(Flat, Spot)> {
    for p in crossings(edges, near) {
        let known = |q: Flat| (q.0 - p.0).hypot(q.1 - p.1) <= near;
        if !points.iter().any(|(q, _)| known(*q)) {
            points.push((p, Spot::Crossing));
        }
    }
    points
}

/// As [`SnapPoint`]s of the document.
pub(crate) fn placed(points: Vec<(Flat, Spot)>, place: &Mat4) -> Vec<SnapPoint> {
    let at = |(x, y): Flat| place.transform_point(w3d_kernel::Vec3::new(x, y, 0.0));
    let points = points.into_iter();
    points
        .map(|(p, spot)| SnapPoint { at: at(p), spot })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEAR: f64 = 1.0e-6;

    fn line(a: Flat, b: Flat) -> Edge {
        Edge::Line { a, b }
    }

    fn circle(centre: Flat, radius: f64) -> Edge {
        Edge::Circle { centre, radius }
    }

    fn are(found: &[Flat], due: &[Flat]) {
        assert_eq!(found.len(), due.len(), "{found:?}");
        for d in due {
            let there = |p: &Flat| (p.0 - d.0).hypot(p.1 - d.1) < 1.0e-9;
            assert!(found.iter().any(there), "{d:?} in {found:?}");
        }
    }

    #[test]
    fn lines_cross_where_they_are_and_meet_where_they_would_be() {
        let level = line((0.0, 2.0), (10.0, 2.0));
        let up = line((0.3, -1.0), (0.3, 7.0));
        // To the last figure, as they are level and upright.
        assert_eq!(level.crosses(&up, NEAR), [(0.3, 2.0)]);
        let short = line((4.0, 5.0), (4.0, 3.0));
        assert!(level.crosses(&short, NEAR).is_empty());
        assert_eq!(level.meets(&short, NEAR), [(4.0, 2.0)]);
        assert!(level.meets(&level.moved((1.0, 1.0)), NEAR).is_empty());
        are(
            &line((0.0, 0.0), (4.0, 4.0)).crosses(&line((0.0, 4.0), (4.0, 0.0)), NEAR),
            &[(2.0, 2.0)],
        );
    }

    #[test]
    fn round_ones_cross_twice_or_touch() {
        let c = circle((0.0, 0.0), 5.0);
        are(
            &c.crosses(&line((-9.0, 3.0), (9.0, 3.0)), NEAR),
            &[(-4.0, 3.0), (4.0, 3.0)],
        );
        // Only one of them is on what there is of the line.
        are(
            &c.crosses(&line((0.0, 3.0), (9.0, 3.0)), NEAR),
            &[(4.0, 3.0)],
        );
        are(
            &c.crosses(&line((5.0, -1.0), (5.0, 1.0)), NEAR),
            &[(5.0, 0.0)],
        );
        are(
            &c.crosses(&circle((6.0, 0.0), 5.0), NEAR),
            &[(3.0, 4.0), (3.0, -4.0)],
        );
        are(&c.crosses(&circle((7.0, 0.0), 2.0), NEAR), &[(5.0, 0.0)]);
        are(&c.crosses(&circle((3.0, 0.0), 2.0), NEAR), &[(5.0, 0.0)]);
        are(&circle((3.0, 0.0), 2.0).crosses(&c, NEAR), &[(5.0, 0.0)]);
        are(&c.crosses(&circle((1.0, 0.0), 2.0), NEAR), &[]);
        are(&c.crosses(&circle((9.0, 0.0), 2.0), NEAR), &[]);
        are(&c.crosses(&c, NEAR), &[]);
    }
}
