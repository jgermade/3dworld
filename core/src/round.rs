//! The balls and the hollows of a part, found in its surface: a part that was
//! drawn elsewhere does not say that it has any.

use std::collections::HashMap;

use w3d_kernel::Vec3;

use crate::reference::Piece;

/// A part of a sphere that a solid has, standing out of it or sunk in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    pub at: Vec3,
    pub radius: f64,
    /// Whether it is a hollow: what a ball goes in.
    pub hollow: bool,
    /// How much of the whole sphere there is.
    pub share: f64,
    /// Away from the middle of what there is of it: where a ball is held from,
    /// and where a hollow is open.
    pub open: Vec3,
}

/// How far off a sphere its surface may be, for its size.
const TRUE: f64 = 0.015;
/// How far what it faces may be from straight out: the cosine of 14 degrees,
/// which is how far it is on a ball of 24 sides.
const FACING: f64 = 0.97;
/// Less of a sphere than this is a dent, or the rounding of a corner.
const LEAST: f64 = 0.08;
/// How many triangles are looked from.
const SEEDS: usize = 400;

struct Skin {
    corners: Vec<[Vec3; 3]>,
    middle: Vec<Vec3>,
    /// Which way each faces.
    way: Vec<Vec3>,
    area: Vec<f64>,
    beside: Vec<Vec<usize>>,
}

impl Skin {
    fn of(piece: &Piece) -> Self {
        let mut out = Self {
            corners: Vec::new(),
            middle: Vec::new(),
            way: Vec::new(),
            area: Vec::new(),
            beside: Vec::new(),
        };
        let mut sides: HashMap<[[u64; 3]; 2], usize> = HashMap::new();
        let key = |p: Vec3| [p.x, p.y, p.z].map(|v| (v + 0.0).to_bits());
        for i in 0..piece.triangles.len() {
            let [a, b, c] = piece.corners(i);
            let facing = (b - a).cross(c - a);
            let Some(way) = facing.normalize(0.0) else {
                continue;
            };
            let here = out.corners.len();
            out.corners.push([a, b, c]);
            out.middle.push((a + b + c) * (1.0 / 3.0));
            out.way.push(way);
            out.area.push(facing.length() * 0.5);
            out.beside.push(Vec::new());
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let (p, q) = (key(p), key(q));
                match sides.remove(&[q, p]) {
                    Some(other) => {
                        out.beside[here].push(other);
                        out.beside[other].push(here);
                    }
                    None => {
                        sides.insert([p, q], here);
                    }
                }
            }
        }
        out
    }

    /// The triangles round one that go on from it without a corner.
    fn patch(&self, from: usize, most: usize) -> Vec<usize> {
        let mut all = vec![from];
        let mut i = 0;
        while i < all.len() && all.len() < most {
            for &o in &self.beside[all[i]] {
                if !all.contains(&o) && self.way[o].dot(self.way[all[i]]) > 0.85 {
                    all.push(o);
                }
            }
            i += 1;
        }
        all
    }

    /// Whether a triangle is on that sphere, and which way out.
    fn is_on(&self, t: usize, at: Vec3, radius: f64) -> Option<bool> {
        let off = |p: Vec3| ((p - at).length() - radius).abs() <= radius * TRUE;
        if !self.corners[t].into_iter().all(off) {
            return None;
        }
        let out = (self.middle[t] - at).normalize(0.0)?.dot(self.way[t]);
        (out.abs() >= FACING).then_some(out < 0.0)
    }

    fn fit(&self, of: &[usize]) -> Option<(Vec3, f64)> {
        sphere(of.iter().flat_map(|t| self.corners[*t]))
    }
}

/// The sphere that goes nearest to all of them.
fn sphere(points: impl Iterator<Item = Vec3> + Clone) -> Option<(Vec3, f64)> {
    let many = points.clone().count() as f64;
    let middle = points.clone().fold(Vec3::ZERO, |a, b| a + b) * (1.0 / many);
    // |p|² = 2 p·c + (r² - |c|²), from the middle, by least squares.
    let mut rows = [Vec3::ZERO; 3];
    let (mut right, mut mean) = (Vec3::ZERO, 0.0);
    for p in points.clone() {
        let p = p - middle;
        rows[0] = rows[0] + p * p.x;
        rows[1] = rows[1] + p * p.y;
        rows[2] = rows[2] + p * p.z;
        right = right + p * p.dot(p);
        mean += p.dot(p) / many;
    }
    let [x, y, z] = rows;
    let whole = x.dot(y.cross(z)) * 2.0;
    let c = (y.cross(z) * right.x + z.cross(x) * right.y + x.cross(y) * right.z) * (1.0 / whole);
    let radius = (mean + c.dot(c)).sqrt();
    radius.is_finite().then_some((middle + c, radius))
}

/// Every ball and hollow, the largest first.
pub fn rounds(piece: &Piece) -> Vec<Round> {
    let skin = Skin::of(piece);
    let size = piece.bounds().size();
    let largest = size.x.max(size.y).max(size.z);
    let all = skin.corners.len();
    let mut taken = vec![false; all];
    let mut out: Vec<Round> = Vec::new();
    // Spread over the list, the same ones every time.
    let step = (all / SEEDS).max(1);
    for first in 0..step.min(4) {
        for seed in (first..all).step_by(step) {
            if taken[seed] {
                continue;
            }
            let mut found = None;
            for most in [16, 48] {
                let patch = skin.patch(seed, most);
                let Some((at, radius)) = skin.fit(&patch) else {
                    continue;
                };
                let on = |t: &usize| skin.is_on(*t, at, radius).is_some();
                if radius < largest * 0.5 && patch.iter().all(on) {
                    found = Some((at, radius));
                }
            }
            let Some((mut at, mut radius)) = found else {
                continue;
            };
            // With all that is on it, it is known better.
            let mut on = Vec::new();
            for _ in 0..3 {
                let Some(hollow) = skin.is_on(seed, at, radius) else {
                    on.clear();
                    break;
                };
                on = (0..all)
                    .filter(|t| skin.is_on(*t, at, radius) == Some(hollow))
                    .collect();
                if let Some(better) = skin.fit(&on) {
                    (at, radius) = better;
                }
            }
            let area: f64 = on.iter().map(|t| skin.area[*t]).sum();
            let share = area / (4.0 * core::f64::consts::PI * radius * radius);
            if share < LEAST {
                continue;
            }
            let there = |t: &usize| (skin.middle[*t] - at) * skin.area[*t];
            let middle = on.iter().map(there).fold(Vec3::ZERO, |a, b| a + b);
            for t in &on {
                taken[*t] = true;
            }
            out.push(Round {
                at,
                radius,
                hollow: skin.is_on(seed, at, radius) == Some(true),
                share,
                open: (-middle).normalize(0.0).unwrap_or(Vec3::Z),
            });
        }
    }
    out.sort_by(|a, b| b.radius.total_cmp(&a.radius));
    out
}
