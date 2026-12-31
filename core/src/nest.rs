//! How a part goes on another by their faces, where neither has a ball or a pin to
//! say it: flat on flat, in as many ways at once as there can be.

use w3d_kernel::{GeometryKernel, Mat4, Vec3};

use crate::document::{Document, NodeId, Result};
use crate::fitting::{onto, spread};
use crate::reference::Piece;
use crate::ring::{Flat, flats};

/// How many flats are looked at: of the smaller, of the one it is in, and of the
/// smaller to begin from.
const OURS: usize = 40;
const THEIRS: usize = 140;
const FROM: usize = 16;
/// The cosine of a degree, near enough: two flats that are along each other.
const ALONG: f64 = 0.999_8;
/// How many of the turns, and at each how many pairs of flats, are tried.
const TURNS: usize = 24;
const PAIRS: usize = 16;
/// How far in the other is in it, and how far out the other is beside it: of the
/// diagonal of the smaller.
const DEEP: f64 = 0.002;
const BESIDE: f64 = 0.006;

/// Where the first goes on the second so that most of their faces meet and none is
/// in the other; nothing if they do not say it.
pub fn nested(mine: &Piece, its: &Piece) -> Option<Mat4> {
    let large = |p: &Piece| p.bounds().size().length();
    if large(mine) <= large(its) {
        nest(mine, its)
    } else {
        nest(its, mine).map(|m| back(&m))
    }
}

/// What undoes a turn and a move.
pub fn back(m: &Mat4) -> Mat4 {
    let mut out = Mat4::IDENTITY;
    for r in 0..3 {
        for c in 0..3 {
            out.0[r][c] = m.0[c][r];
        }
    }
    let to = m.transform_point(Vec3::ZERO);
    out.mul(&Mat4::from_translation(-to))
}

fn nest(small: &Piece, large: &Piece) -> Option<Mat4> {
    let (ours, theirs) = (flats(small, OURS), flats(large, THEIRS));
    let size = small.bounds().size().length();
    let points = spread(small);
    let around = spread(large);
    // Of a place: what there is of it that touches, less what is in the other.
    let score = |m: &Mat4, enough: i64| {
        let mut n = 0;
        let mut there = 0;
        let undo = back(m);
        for p in &around {
            if small.holds(undo.transform_point(*p), size * DEEP) {
                n -= CLASH;
            }
        }
        for (i, p) in points.iter().enumerate() {
            // It can be no better than all that is left of it.
            if n + ((points.len() - i) as i64) <= enough {
                return (i64::MIN, 0);
            }
            let p = m.transform_point(*p);
            if large.holds(p, size * DEEP) {
                n -= CLASH;
            } else if large.is_near(p, size * BESIDE) {
                n += 1;
                there += 1;
            }
        }
        (n, there)
    };
    let mut best = (0, 0, Mat4::IDENTITY);
    for turn in turns(&ours, &theirs) {
        for by in places(&turn, &ours, &theirs, size) {
            let m = Mat4::from_translation(by).mul(&turn);
            let (n, there) = score(&m, best.0);
            if n > best.0 {
                best = (n, there, m);
            }
        }
    }
    // The middle of the play there is.
    for by in [4.0, 2.0, 1.0].map(|k| k * size * DEEP) {
        for way in [Vec3::X, Vec3::Y, Vec3::Z] {
            for by in [way * by, way * -by] {
                let m = Mat4::from_translation(by).mul(&best.2);
                let (n, there) = score(&m, best.0);
                if n > best.0 {
                    best = (n, there, m);
                }
            }
        }
    }
    (best.1 * LEAST >= points.len()).then_some(best.2)
}

/// How many places a hinge is looked at in, where it goes far.
const STEPS: f64 = 60.0;
/// What a point that is in the other counts against those that touch it.
const CLASH: i64 = 3;
/// One in so many has to touch, or it is not there that it goes.
const LEAST: usize = 10;

/// The turns that bring most of the flats of one against those of the other.
fn turns(ours: &[Flat], theirs: &[Flat]) -> Vec<Mat4> {
    let mut out: Vec<(f64, Mat4)> = Vec::new();
    let from = &ours[..ours.len().min(FROM)];
    for (i, a) in from.iter().enumerate() {
        for b in &from[i + 1..] {
            let between = a.out.dot(b.out);
            if between.abs() > 0.95 {
                continue;
            }
            for c in theirs {
                for d in theirs {
                    if (c.out.dot(d.out) - between).abs() > 0.004 {
                        continue;
                    }
                    let turn = onto([a.out, b.out], [-c.out, -d.out]);
                    let known = |t: &(f64, Mat4)| {
                        [Vec3::X, Vec3::Y].iter().all(|v| {
                            let (a, b) = (t.1.transform_vector(*v), turn.transform_vector(*v));
                            a.dot(b) > ALONG
                        })
                    };
                    if !out.iter().any(known) {
                        out.push((met(&turn, ours, theirs), turn));
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.truncate(TURNS);
    out.into_iter().map(|t| t.1).collect()
}

/// How much there is of flats that go against another, each way of them once.
fn met(turn: &Mat4, ours: &[Flat], theirs: &[Flat]) -> f64 {
    let mut ways: Vec<Vec3> = Vec::new();
    let mut sum = 0.0;
    for a in ours {
        let out = turn.transform_vector(a.out);
        if ways.iter().any(|w| w.dot(out) > ALONG) {
            continue;
        }
        let against = theirs.iter().filter(|b| b.out.dot(out) < -ALONG);
        if let Some(area) = against.map(|b| b.area).reduce(f64::max) {
            ways.push(out);
            sum += area.min(a.area).sqrt();
        }
    }
    sum
}

/// Where three pairs of flats meet at once, so turned.
fn places(turn: &Mat4, ours: &[Flat], theirs: &[Flat], size: f64) -> Vec<Vec3> {
    let mut pairs = Vec::new();
    for a in ours {
        let out = turn.transform_vector(a.out);
        let far = turn.transform_point(a.at).dot(out);
        for b in theirs.iter().filter(|b| b.out.dot(out) < -ALONG) {
            pairs.push((out, b.at.dot(out) - far, b.area.min(a.area)));
        }
    }
    pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
    pairs.truncate(PAIRS);
    let mut seen: Vec<Vec3> = Vec::new();
    for (i, a) in pairs.iter().enumerate() {
        for (j, b) in pairs.iter().enumerate().skip(i + 1) {
            for c in &pairs[j + 1..] {
                let across = b.0.cross(c.0);
                let all = a.0.dot(across);
                if all.abs() < 0.15 {
                    continue;
                }
                let by = across * a.1 + c.0.cross(a.0) * b.1 + a.0.cross(b.0) * c.1;
                let by = by * (1.0 / all);
                if !seen.iter().any(|s| (*s - by).length() < size * DEEP) {
                    seen.push(by);
                }
            }
        }
    }
    seen
}

impl<K: GeometryKernel> Document<K> {
    /// The solids that a part is one with, and itself: those that no joint is
    /// between.
    pub fn fixed_with(&self, id: NodeId) -> Vec<NodeId> {
        let top = |id: NodeId| {
            let mut top = id;
            while let Some(up) = self.parent_of(top) {
                top = up;
                if self.node(up).is_ok_and(|n| n.joint.is_some()) {
                    break;
                }
            }
            top
        };
        let ours = top(id);
        let mut all = self.bodies_under(&[ours]);
        all.retain(|b| top(*b) == ours);
        all
    }

    /// A part and all that is fixed to it, as one.
    pub fn fixed(&mut self, id: NodeId) -> Result<Piece> {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        for id in self.fixed_with(id) {
            let one = Piece::of_mesh(self.mesh(id)?);
            let first = points.len() as u32;
            points.extend(one.points);
            triangles.extend(one.triangles.iter().map(|t| t.map(|i| i + first)));
        }
        Ok(Piece::new("", points, triangles))
    }

    /// Turns what is hinged on the same as a part to where the part leaves it room,
    /// in the undo step that put the part there. Gives back how many it turned.
    pub fn settle(&mut self, part: NodeId) -> Result<usize> {
        let whole = self.parent_of(part).and_then(|limb| self.parent_of(limb));
        let Some(holder) = whole else {
            return Ok(0);
        };
        let there = self.fixed(part)?;
        let mut turned = Vec::new();
        for limb in self.children_of(holder).to_vec() {
            let Some(joint) = self.node(limb)?.joint else {
                continue;
            };
            let first = self.bodies_under(&[limb]).first().copied();
            let (Some(most), Some(first)) = (joint.folds, first) else {
                continue;
            };
            let piece = self.fixed(first)?;
            let deep = piece.bounds().size().length() * DEEP;
            let points = spread(&piece);
            let turn = |by: f64| {
                let (now, turn) = joint.posed(Vec3::new(by, 0.0, 0.0));
                let m = Mat4::from_translation(joint.at)
                    .mul(&turn)
                    .mul(&Mat4::from_translation(-joint.at));
                (now, m)
            };
            let held = |by: f64| {
                let m = turn(by).1;
                let inside = |p: &&Vec3| there.holds(m.transform_point(**p), deep);
                points.iter().filter(inside).count()
            };
            let was = held(joint.pose.x);
            if was == 0 {
                continue;
            }
            let step = ((most + joint.back) / STEPS).max(1.0);
            let many = ((most + joint.back) / step) as usize;
            let all: Vec<(f64, usize)> = (0..=many)
                .map(|i| i as f64 * step - joint.back)
                .map(|by| (by, held(by)))
                .collect();
            let least = all.iter().map(|a| a.1).min().unwrap_or(was);
            if least >= was {
                continue;
            }
            // The middle of where it is so.
            let from = all.iter().position(|a| a.1 == least).unwrap_or(0);
            let row = all[from..].iter().take_while(|a| a.1 == least).count();
            turned.push((limb, turn(all[from + row / 2].0)));
        }
        self.reopen_transaction();
        let done = turned.iter().try_for_each(|(limb, (joint, m))| {
            for id in self.bodies_under(&[*limb]) {
                self.transform(id, m)?;
            }
            self.carry_joints(&[*limb], m)?;
            self.set_joint(*limb, Some(*joint))
        });
        self.commit_transaction();
        done.map(|()| turned.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A solid between two outlines of as many corners, one over the other.
    fn prism(low: &[Vec3], up: Vec3) -> Piece {
        let n = low.len() as u32;
        let mut points = low.to_vec();
        points.extend(low.iter().map(|p| *p + up));
        let mut all = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            all.push([i, j, n + j]);
            all.push([i, n + j, n + i]);
        }
        for i in 1..n - 1 {
            all.push([0, i + 1, i]);
            all.push([n, n + i, n + i + 1]);
        }
        Piece::new("", points, all)
    }

    fn outline(all: &[(f64, f64)]) -> Vec<Vec3> {
        all.iter().map(|(x, y)| Vec3::new(*x, *y, 0.0)).collect()
    }

    /// A wedge, and a tray with a pocket for it: a floor and four walls.
    fn wedge_and_tray() -> (Piece, Piece) {
        let shape = [(0.0, 0.0), (20.0, 0.0), (14.0, 12.0), (0.0, 12.0)];
        let wedge = prism(&outline(&shape), Vec3::Z * 8.0);
        let room = [
            (-0.05, -0.05),
            (20.08, -0.05),
            (14.04, 12.05),
            (-0.05, 12.05),
        ];
        let around = [(-4.0, -4.0), (26.0, -4.0), (18.0, 16.0), (-4.0, 16.0)];
        let (a, b) = (outline(&around), outline(&room));
        let up = Vec3::Z * 6.0;
        let floor = Vec3::Z * -3.0;
        let mut p: Vec<Vec3> = a.iter().map(|v| *v + floor).collect();
        p.extend(a.iter().map(|v| *v + up));
        p.extend(b.iter().map(|v| *v + up));
        p.extend(b.iter().copied());
        let mut t = vec![[0, 2, 1], [0, 3, 2], [12, 13, 14], [12, 14, 15]];
        for i in 0..4 {
            let j = (i + 1) % 4;
            for ring in [0, 4, 8] {
                t.push([ring + i, ring + j, ring + 4 + j]);
                t.push([ring + i, ring + 4 + j, ring + 4 + i]);
            }
        }
        (wedge, Piece::new("", p, t))
    }

    #[test]
    fn a_wedge_goes_back_in_its_pocket_from_wherever_it_is() {
        let (wedge, tray) = wedge_and_tray();
        assert!(wedge.volume() > 0.0 && tray.volume() > 0.0);
        let way = Vec3::new(1.0, 2.0, 0.5).normalize(0.0).unwrap();
        let away = Mat4::from_translation(Vec3::new(90.0, -30.0, 40.0))
            .mul(&Mat4::from_axis_angle(way, 2.1, 0.0));
        let off = wedge.clone().moved(&away);
        let m = nested(&off, &tray).unwrap();
        let home = off.moved(&m);
        for (a, b) in home.points.iter().zip(&wedge.points) {
            assert!((*a - *b).length() < 0.15, "{a:?} {b:?}");
        }
        // And the tray goes on the wedge.
        let off = tray.clone().moved(&away);
        let m = nested(&off, &wedge).unwrap();
        for (a, b) in off.moved(&m).points.iter().zip(&tray.points) {
            assert!((*a - *b).length() < 0.15, "{a:?} {b:?}");
        }
    }

    #[test]
    fn what_has_no_place_for_it_is_not_put_anywhere() {
        let (wedge, _) = wedge_and_tray();
        let shape = [(0.0, 0.0), (30.0, 0.0), (30.0, 30.0), (0.0, 30.0)];
        let block = prism(&outline(&shape), Vec3::Z * 30.0);
        assert_eq!(nested(&wedge, &block), None);
    }
}
