//! A piece as it is in its file: flat face by flat face, with no more of them
//! than it needs.
//!
//! What was sculpted is a hundred thousand triangles of a hundredth of a
//! millimetre, and what was drawn has flat sides cut in triangles for no
//! reason. An edge at a time is closed up where that leaves the surface as near
//! as it is asked to be, and what then lies on one plane is one face.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};

use w3d_kernel::{Facets, Vec3};

use crate::reference::{Piece, nearest_on};

/// How far a point is from some planes, squared and by the size of each
/// (Garland and Heckbert, *Surface Simplification Using Quadric Error Metrics*).
#[derive(Clone, Copy, Default)]
struct Planes([f64; 10]);

impl Planes {
    fn of([a, b, c]: [Vec3; 3]) -> Self {
        let n = (b - a).cross(c - a);
        let size = n.length();
        if size <= 0.0 {
            return Self::default();
        }
        let n = n * (1.0 / size);
        let d = -n.dot(a);
        let v = [n.x, n.y, n.z, d];
        let mut out = [0.0; 10];
        let mut k = 0;
        for i in 0..4 {
            for j in i..4 {
                out[k] = v[i] * v[j] * size;
                k += 1;
            }
        }
        Self(out)
    }

    fn and(self, other: Self) -> Self {
        let mut out = self.0;
        out.iter_mut().zip(other.0).for_each(|(a, b)| *a += b);
        Self(out)
    }

    fn off(&self, p: Vec3) -> f64 {
        let q = &self.0;
        let v = [p.x, p.y, p.z, 1.0];
        let mut sum = 0.0;
        let mut k = 0;
        for i in 0..4 {
            for j in i..4 {
                sum += q[k] * v[i] * v[j] * if i == j { 1.0 } else { 2.0 };
                k += 1;
            }
        }
        sum.max(0.0)
    }

    /// The point that is least off, where there is one.
    fn best(&self) -> Option<Vec3> {
        let [a, b, c, d, e, f, g, h, i, _] = self.0;
        let (x, y, z) = (Vec3::new(a, b, c), Vec3::new(b, e, f), Vec3::new(c, f, h));
        let whole = x.dot(y.cross(z));
        let size = a + e + h;
        if whole.abs() < 1.0e-4 * size.powi(3) {
            return None;
        }
        let r = Vec3::new(-d, -g, -i);
        Some((y.cross(z) * r.x + z.cross(x) * r.y + x.cross(y) * r.z) * (1.0 / whole))
    }
}

/// How many times as long as what it may be off a side is, for its ends to say
/// too little.
const WIDE: f64 = 40.0;

/// How many sides meet in one point at most. A flat face with a round edge has
/// thousands in one otherwise, all to be looked at every time.
const MOST: usize = 40;

struct Closing<'a> {
    piece: &'a Piece,
    points: Vec<Vec3>,
    triangles: Vec<Option<[u32; 3]>>,
    /// The triangles at each point.
    at: Vec<Vec<u32>>,
    planes: Vec<Planes>,
    /// How many times each point has been touched.
    age: Vec<u32>,
    /// What stays where it is.
    fixed: Vec<bool>,
    /// The points of the piece that are nearest to each triangle.
    on: Vec<Vec<Vec3>>,
    near: f64,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Next {
    off: u64,
    a: u32,
    b: u32,
    ages: (u32, u32),
}

impl Closing<'_> {
    fn corners(&self, t: [u32; 3]) -> [Vec3; 3] {
        t.map(|i| self.points[i as usize])
    }

    fn beside(&self, a: u32) -> HashSet<u32> {
        let all = self.at[a as usize].iter();
        all.filter_map(|t| self.triangles[*t as usize])
            .flatten()
            .filter(|p| *p != a)
            .collect()
    }

    /// Where the two would go, and at what cost.
    fn place(&self, a: u32, b: u32) -> (f64, Vec3) {
        let planes = self.planes[a as usize].and(self.planes[b as usize]);
        let (p, q) = (self.points[a as usize], self.points[b as usize]);
        for (one, at) in [(a, p), (b, q)] {
            if self.fixed[one as usize] {
                return (planes.off(at), at);
            }
        }
        // One that is there already stays on every plane it was on.
        let mut best = (planes.off(p), p);
        let other = (planes.off(q), q);
        if other.0 < best.0 {
            best = other;
        }
        if best.0 > 1.0e-9 {
            let far = (q - p).length();
            for new in [Some((p + q) * 0.5), planes.best()].into_iter().flatten() {
                let off = planes.off(new);
                if off < best.0 && (new - p).length() < far * 2.0 {
                    best = (off, new);
                }
            }
        }
        best
    }

    fn close(&mut self, a: u32, b: u32, to: Vec3) -> bool {
        if self.fixed[a as usize] && self.fixed[b as usize] {
            return false;
        }
        // Only the two that are at the edge may have both beside them, or two
        // sides of the solid would be one.
        let (near_a, near_b) = (self.beside(a), self.beside(b));
        if near_a.len() + near_b.len() > MOST || near_a.intersection(&near_b).count() != 2 {
            return false;
        }
        let mut stay = Vec::new();
        let mut go = Vec::new();
        for (one, other) in [(a, b), (b, a)] {
            for &t in &self.at[one as usize] {
                let Some(is) = self.triangles[t as usize] else {
                    continue;
                };
                if is.contains(&other) {
                    go.push(t);
                    continue;
                }
                let was = self.corners(is);
                let new = [0, 1, 2].map(|i| if is[i] == one { to } else { was[i] });
                let side = |[p, q, r]: [Vec3; 3]| (q - p).cross(r - p);
                let (before, after) = (side(was), side(new));
                let long = (0..3)
                    .map(|i| (new[i] - new[(i + 1) % 3]).length())
                    .fold(0.0, f64::max);
                // Not turned over, and not a sliver of no width.
                if after.length() < long * long * 1.0e-3
                    || before.dot(after) < before.length() * after.length() * 0.2
                {
                    return false;
                }
                stay.push((t, one, new));
            }
        }
        let far = |p: Vec3| !self.piece.is_near(p, self.near);
        if far(to) {
            return false;
        }
        for (_, _, [p, q, r]) in &stay {
            let middle = (*p + *q + *r) * (1.0 / 3.0);
            let all = [middle, (*p + *q) * 0.5, (*q + *r) * 0.5, (*r + *p) * 0.5];
            if all.into_iter().any(far) {
                return false;
            }
        }
        // And nothing of the piece is left out: a fin is as near to a plane as
        // the plane it stands on.
        let mut left = vec![Vec::new(); stay.len()];
        let touched = go.iter().chain(stay.iter().map(|(t, ..)| t));
        for p in touched.flat_map(|t| &self.on[*t as usize]) {
            let away = |(_, _, new): &(u32, u32, [Vec3; 3])| (nearest_on(*new, *p) - *p).length();
            let all = stay.iter().map(away).enumerate();
            match all.min_by(|a, b| a.1.total_cmp(&b.1)) {
                Some((i, off)) if off <= self.near => left[i].push(*p),
                _ => return false,
            }
        }
        for ((t, ..), points) in stay.iter().zip(left) {
            self.on[*t as usize] = points;
        }
        for t in go {
            self.triangles[t as usize] = None;
            self.on[t as usize] = Vec::new();
        }
        for (t, one, _) in stay {
            if one == b {
                if let Some(is) = &mut self.triangles[t as usize] {
                    is.iter_mut().filter(|p| **p == b).for_each(|p| *p = a);
                }
                self.at[a as usize].push(t);
            }
        }
        self.at[b as usize].clear();
        let left = core::mem::take(&mut self.at[a as usize]);
        self.at[a as usize] = left
            .into_iter()
            .filter(|t| self.triangles[*t as usize].is_some())
            .collect();
        self.points[a as usize] = to;
        self.fixed[a as usize] |= self.fixed[b as usize];
        self.planes[a as usize] = self.planes[a as usize].and(self.planes[b as usize]);
        self.age[a as usize] += 1;
        self.age[b as usize] += 1;
        true
    }
}

/// Leaves out what is there twice, facing both ways: it has nothing in it.
fn without_flaps(triangles: Vec<[u32; 3]>) -> Vec<[u32; 3]> {
    let from_least = |[a, b, c]: [u32; 3]| {
        if a < b && a < c {
            [a, b, c]
        } else if b < c {
            [b, c, a]
        } else {
            [c, a, b]
        }
    };
    let mut many: HashMap<[u32; 3], i32> = HashMap::new();
    for t in &triangles {
        *many.entry(from_least(*t)).or_default() += 1;
    }
    let mut out = triangles;
    out.retain(|t| {
        // Those the other way are taken from them, and never the reverse.
        let [a, b, c] = from_least(*t);
        let back = many.get(&[a, c, b]).copied().unwrap_or(0);
        let Some(left) = many.get_mut(&[a, b, c]).filter(|n| **n > back) else {
            return false;
        };
        *left -= 1;
        true
    });
    out
}

/// Gives each sheet of a surface that touches itself points of its own, and says
/// which are in one place with another. `None` when it does not close.
fn part(points: &mut Vec<Vec3>, triangles: &mut Vec<[u32; 3]>) -> Option<Vec<bool>> {
    let mut fixed = vec![false; points.len()];
    while !parted(points, triangles, &mut fixed)? {}
    Some(fixed)
}

/// Does what it can in one go, and says whether that was all.
fn parted(
    points: &mut Vec<Vec3>,
    triangles: &mut Vec<[u32; 3]>,
    fixed: &mut Vec<bool>,
) -> Option<bool> {
    let mut sides: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (i, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            sides.entry((t[k], t[(k + 1) % 3])).or_default().push(i);
        }
    }
    let none = Vec::new();
    // Over each side of a triangle, the one that has the solid between the two.
    let mut over: HashMap<(usize, u32), usize> = HashMap::new();
    for (&(a, b), ours) in &sides {
        let theirs = sides.get(&(b, a)).unwrap_or(&none);
        if theirs.len() != ours.len() {
            return None;
        }
        let (p, q) = (points[a as usize], points[b as usize]);
        let along = (q - p).normalize(0.0)?;
        // From the edge out over a triangle, square to the edge.
        let out = |t: usize| {
            let far = triangles[t].into_iter().find(|c| *c != a && *c != b);
            let to = points[far.unwrap_or(a) as usize] - p;
            to - along * to.dot(along)
        };
        if let ([t], [o]) = (&ours[..], &theirs[..]) {
            over.insert((*t, a), *o);
            continue;
        }
        let mut turns = Vec::new();
        for &t in ours {
            let from = out(t);
            // Into the solid from there.
            let inward = from.cross(along);
            for &o in theirs {
                let to = out(o);
                let angle = to.dot(inward).atan2(to.dot(from));
                turns.push((angle.rem_euclid(core::f64::consts::TAU), t, o));
            }
        }
        turns.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Each has one, and is had by one.
        let mut had = HashSet::new();
        for (_, t, o) in turns {
            if !had.contains(&o) && !over.contains_key(&(t, a)) {
                had.insert(o);
                over.insert((t, a), o);
            }
        }
    }
    // Round each point from one triangle to the next, and what is left has a
    // point of its own.
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    for (i, t) in triangles.iter().enumerate() {
        t.iter().for_each(|p| at[*p as usize].push(i));
    }
    let was = triangles.to_vec();
    for (p, mut left) in at.into_iter().enumerate() {
        let here = u32::try_from(p).ok()?;
        let mut first = true;
        while let Some(&start) = left.first() {
            let mut fan = Vec::new();
            let mut t = start;
            while !fan.contains(&t) {
                fan.push(t);
                t = *over.get(&(t, here))?;
            }
            left.retain(|t| !fan.contains(t));
            if !first {
                points.push(points[p]);
                fixed.push(true);
                fixed[p] = true;
                let new = u32::try_from(points.len() - 1).ok()?;
                for t in fan {
                    let k = was[t].iter().position(|c| *c == here)?;
                    triangles[t][k] = new;
                }
            }
            first = false;
        }
    }
    // Two sheets that are one at both ends of a side still have it between them.
    // A point halfway makes it two, each with its own.
    let mut twice: Vec<(u32, u32)> = Vec::new();
    for ((a, b), ours) in &sides {
        if a < b && ours.len() > 1 {
            twice.extend(ours.iter().map(|t| {
                let k = was[*t].iter().position(|c| c == a).unwrap_or(0);
                (triangles[*t][k], triangles[*t][(k + 1) % 3])
            }));
        }
    }
    twice.sort_unstable();
    let shared: Vec<(u32, u32)> = twice
        .chunk_by(|x, y| x == y)
        .filter(|all| all.len() > 1)
        .map(|all| all[0])
        .collect();
    let mut done = true;
    let mut cut = HashSet::new();
    for (a, b) in shared {
        let has = |t: &[u32; 3], a, b| (0..3).position(|k| t[k] == a && t[(k + 1) % 3] == b);
        let ours: Vec<usize> = (0..triangles.len())
            .filter(|t| has(&triangles[*t], a, b).is_some())
            .collect();
        // One that was cut already is not the one that was looked at.
        let over_it = |t: &usize| {
            let k = has(&triangles[*t], a, b)?;
            over.get(&(*t, was.get(*t)?[k])).copied()
        };
        let theirs: Vec<Option<usize>> = ours.iter().map(over_it).collect();
        let all = ours.iter().copied().map(Some).chain(theirs);
        if all.clone().any(|t| t.is_none_or(|t| cut.contains(&t))) {
            done = false;
            continue;
        }
        cut.extend(all.flatten());
        for t in ours {
            // Who is over that side was said by the points as they were.
            let k = has(&triangles[t], a, b)?;
            let before = was.get(t)?;
            let o = *over.get(&(t, before[k]))?;
            let m = u32::try_from(points.len()).ok()?;
            points.push((points[a as usize] + points[b as usize]) * 0.5);
            fixed.push(true);
            for (t, a, b) in [(t, a, b), (o, b, a)] {
                let k = has(&triangles[t], a, b)?;
                let far = triangles[t][(k + 2) % 3];
                triangles[t] = [a, m, far];
                triangles.push([m, b, far]);
            }
        }
        fixed[a as usize] = true;
        fixed[b as usize] = true;
    }
    Some(done)
}

/// The same surface with fewer triangles, none of it further than that from
/// where it was. `None` when it is not the surface of a solid.
fn fewer(piece: &Piece, near: f64) -> Option<(Vec<Vec3>, Vec<[u32; 3]>)> {
    // What is in one place is one point.
    let mut ids: HashMap<[u64; 3], u32> = HashMap::new();
    let mut points = Vec::new();
    let which: Vec<u32> = piece
        .points
        .iter()
        .map(|p| {
            let key = [p.x, p.y, p.z].map(|v| (v + 0.0).to_bits());
            *ids.entry(key).or_insert_with(|| {
                points.push(*p);
                u32::try_from(points.len() - 1).unwrap_or(0)
            })
        })
        .collect();
    let triangles: Vec<[u32; 3]> = piece
        .triangles
        .iter()
        .map(|t| t.map(|i| which[i as usize]))
        .filter(|[a, b, c]| a != b && b != c && c != a)
        .collect();
    let mut triangles = without_flaps(triangles);
    if triangles.is_empty() {
        return None;
    }
    let fixed = part(&mut points, &mut triangles)?;
    let mut edges: Vec<(u32, u32)> = triangles
        .iter()
        .flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])])
        .filter(|(a, b)| a < b)
        .collect();
    let mut at = vec![Vec::new(); points.len()];
    let mut planes = vec![Planes::default(); points.len()];
    let mut on = vec![Vec::new(); triangles.len()];
    for (p, t) in points.iter().zip(first_of(&triangles, points.len())) {
        if let Some(t) = t {
            on[t].push(*p);
        }
    }
    // What is thin may have a corner at each end and nothing in between. Where
    // corners are close to each other they say enough.
    for (t, on) in triangles.iter().zip(&mut on) {
        let [a, b, c] = t.map(|p| points[p as usize]);
        let sides = [(a, b), (b, c), (c, a)];
        if sides.iter().any(|(p, q)| (*p - *q).length() > near * WIDE) {
            on.push((a + b + c) * (1.0 / 3.0));
            on.extend(sides.map(|(p, q)| (p + q) * 0.5));
        }
    }
    for (i, t) in triangles.iter().enumerate() {
        let here = Planes::of(t.map(|p| points[p as usize]));
        for p in t {
            at[*p as usize].push(u32::try_from(i).unwrap_or(0));
            planes[*p as usize] = planes[*p as usize].and(here);
        }
    }
    let mut work = Closing {
        piece,
        age: vec![0; points.len()],
        points,
        triangles: triangles.into_iter().map(Some).collect(),
        at,
        planes,
        fixed,
        on,
        near,
    };
    let next = |work: &Closing<'_>, a: u32, b: u32| {
        let (a, b) = (a.min(b), a.max(b));
        // Of the ones that cost nothing the shortest first, and always in one
        // order: the same piece has the same faces every time.
        let long = (work.points[a as usize] - work.points[b as usize]).length();
        let off = work.place(a, b).0 + long * 1.0e-9;
        Reverse(Next {
            off: off.to_bits(),
            a,
            b,
            ages: (work.age[a as usize], work.age[b as usize]),
        })
    };
    edges.sort_unstable();
    let mut heap: BinaryHeap<_> = edges.iter().map(|&(a, b)| next(&work, a, b)).collect();
    while let Some(Reverse(e)) = heap.pop() {
        if (work.age[e.a as usize], work.age[e.b as usize]) != e.ages {
            continue;
        }
        let to = work.place(e.a, e.b).1;
        if work.close(e.a, e.b, to) {
            let mut beside: Vec<u32> = work.beside(e.a).into_iter().collect();
            beside.sort_unstable();
            for p in beside {
                heap.push(next(&work, e.a, p));
            }
        }
    }
    Some((work.points, work.triangles.into_iter().flatten().collect()))
}

/// A triangle that each point is of.
fn first_of(triangles: &[[u32; 3]], points: usize) -> Vec<Option<usize>> {
    let mut out = vec![None; points];
    for (i, t) in triangles.iter().enumerate() {
        t.iter().for_each(|p| out[*p as usize] = Some(i));
    }
    out
}

/// The flat faces of a piece, none of it further than `near` from where it was.
/// One that a file has inside out is given the right way round: its balls would
/// be taken for hollows, and its hollows for balls.
pub fn facets(piece: &Piece, near: f64) -> Option<Facets> {
    if piece.volume() < 0.0 {
        let triangles = piece.triangles.iter().map(|[a, b, c]| [*a, *c, *b]);
        let turned = Piece::new("", piece.points.clone(), triangles.collect());
        return facets_of(&turned, near);
    }
    facets_of(piece, near)
}

fn facets_of(piece: &Piece, near: f64) -> Option<Facets> {
    let (points, mut triangles) = fewer(piece, near)?;
    widen(&points, &mut triangles);
    Some(merged(&points, &triangles))
}

/// How far off a plane a point may be and be on it: what a file rounds to.
const FLAT: f64 = 2.0e-5;

/// Whether it is of no width, and so faces nowhere: a point on the side of
/// another triangle leaves one behind.
fn thin(of: [Vec3; 3]) -> bool {
    let [a, b, c] = of;
    let long = [(a, b), (b, c), (c, a)].map(|(p, q)| (p - q).length());
    let long = long.into_iter().fold(0.0, f64::max);
    (b - a).cross(c - a).length() <= FLAT * long
}

/// Takes the point that is on the side of another triangle into it, so that there
/// is nothing of no width between the two. A spike in the outline of a face is
/// what comes of it otherwise.
fn widen(points: &[Vec3], triangles: &mut [[u32; 3]]) {
    let of = |t: [u32; 3]| t.map(|i| points[i as usize]);
    let mut beside: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            beside.insert((t[k], t[(k + 1) % 3]), i);
        }
    }
    let mut left: Vec<usize> = (0..triangles.len())
        .filter(|i| thin(of(triangles[*i])))
        .collect();
    // One may leave another behind it, along a side with more than one on it.
    let mut most = left.len() * 8;
    while let Some(i) = left.pop().filter(|_| most > 0) {
        most -= 1;
        let t = triangles[i];
        let long = |k: &usize| {
            let [p, q] = [t[*k], t[(k + 1) % 3]].map(|i| points[i as usize]);
            (p - q).length()
        };
        let Some(k) = (0..3).max_by(|a, b| long(a).total_cmp(&long(b))) else {
            continue;
        };
        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let Some(&o) = beside.get(&(b, a)) else {
            continue;
        };
        let far = triangles[o].into_iter().find(|p| *p != a && *p != b);
        let Some(d) = far.filter(|d| *d != c && !beside.contains_key(&(c, *d))) else {
            continue;
        };
        if beside.contains_key(&(d, c)) {
            continue;
        }
        beside.remove(&(a, b));
        beside.remove(&(b, a));
        for (i, new) in [(i, [a, d, c]), (o, [d, b, c])] {
            triangles[i] = new;
            for k in 0..3 {
                beside.insert((new[k], new[(k + 1) % 3]), i);
            }
            if thin(of(new)) {
                left.push(i);
            }
        }
    }
}

fn merged(points: &[Vec3], triangles: &[[u32; 3]]) -> Facets {
    let of = |t: usize| triangles[t].map(|i| points[i as usize]);
    let side = |t: usize| {
        let [a, b, c] = of(t);
        (b - a).cross(c - a)
    };
    let mut beside: HashMap<(u32, u32), usize> = HashMap::new();
    for (i, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            beside.insert((t[k], t[(k + 1) % 3]), i);
        }
    }
    // From the largest out, over what is on its plane.
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    order.sort_by(|a, b| side(*b).length().total_cmp(&side(*a).length()));
    let mut taken = vec![false; triangles.len()];
    let mut faces = Vec::new();
    for first in order {
        if taken[first] {
            continue;
        }
        let n = side(first);
        let n = n * (1.0 / n.length());
        let from = of(first)[0];
        let mut all = vec![first];
        taken[first] = true;
        let mut i = 0;
        while i < all.len() {
            let t = triangles[all[i]];
            for k in 0..3 {
                let Some(&o) = beside.get(&(t[(k + 1) % 3], t[k])) else {
                    continue;
                };
                let flat = |p: Vec3| (p - from).dot(n).abs() <= FLAT;
                let same = side(o).dot(n) > 0.0 || thin(of(o));
                if !taken[o] && same && of(o).into_iter().all(flat) {
                    taken[o] = true;
                    all.push(o);
                }
            }
            i += 1;
        }
        match around(points, triangles, &all, n) {
            Some(loops) => faces.push(loops),
            None => faces.extend(all.iter().map(|t| vec![triangles[*t].to_vec()])),
        }
    }
    let mut out = Facets::default();
    let mut ids = HashMap::new();
    for i in faces.iter_mut().flatten().flatten() {
        *i = *ids.entry(*i).or_insert_with(|| {
            out.points.push(points[*i as usize]);
            u32::try_from(out.points.len() - 1).unwrap_or(0)
        });
    }
    out.faces = faces;
    out
}

/// What goes round some triangles of a plane, the outside first, no line of it
/// through one point twice. `None` where that is more than one face.
fn around(
    points: &[Vec3],
    triangles: &[[u32; 3]],
    all: &[usize],
    n: Vec3,
) -> Option<Vec<Vec<u32>>> {
    let mut sides = BTreeSet::new();
    for t in all {
        let t = triangles[*t];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if !sides.remove(&(b, a)) {
                sides.insert((a, b));
            }
        }
    }
    let mut loops = Vec::new();
    while let Some(&(start, _)) = sides.first() {
        let mut line = vec![start];
        while let Some(&here) = line.last() {
            let Some(&(_, to)) = sides.range((here, 0)..=(here, u32::MAX)).next() else {
                break;
            };
            sides.remove(&(here, to));
            // Back where it was: that much is a line of its own.
            match line.iter().position(|p| *p == to) {
                Some(i) => {
                    loops.push(line.split_off(i));
                    line.push(to);
                }
                None => line.push(to),
            }
        }
    }
    let area = |line: &Vec<u32>| {
        let p = |i: usize| points[line[i % line.len()] as usize];
        let whole = (1..line.len() - 1).fold(Vec3::ZERO, |sum, i| {
            sum + (p(i) - p(0)).cross(p(i + 1) - p(0))
        });
        whole.dot(n)
    };
    loops.sort_by(|a, b| area(b).total_cmp(&area(a)));
    let one = loops.iter().filter(|l| area(l) > 0.0).count() == 1;
    one.then_some(loops)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block, each side of it in so many squares of two triangles.
    fn block(from: Vec3, size: Vec3, many: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        for i in 0..3 {
            for far in [false, true] {
                let (u, v) = (axes[(i + 1) % 3], axes[(i + 2) % 3]);
                let (u, v) = if far { (u, v) } else { (v, u) };
                let up = axes[i] * f64::from(u8::from(far));
                let first = points.len() as u32;
                let step = 1.0 / f64::from(many);
                for a in 0..=many {
                    for b in 0..=many {
                        let p = up + u * (f64::from(a) * step) + v * (f64::from(b) * step);
                        points.push(from + Vec3::new(p.x * size.x, p.y * size.y, p.z * size.z));
                    }
                }
                for a in 0..many {
                    for b in 0..many {
                        let at = |a: u32, b: u32| first + a * (many + 1) + b;
                        triangles.push([at(a, b), at(a + 1, b), at(a + 1, b + 1)]);
                        triangles.push([at(a, b), at(a + 1, b + 1), at(a, b + 1)]);
                    }
                }
            }
        }
        (points, triangles)
    }

    fn piece(all: impl IntoIterator<Item = (Vec<Vec3>, Vec<[u32; 3]>)>) -> Piece {
        let (mut points, mut triangles) = (Vec::new(), Vec::new());
        for (p, t) in all {
            let first = points.len() as u32;
            points.extend(p);
            triangles.extend(t.into_iter().map(|t| t.map(|i| i + first)));
        }
        Piece::new("", points, triangles)
    }

    #[test]
    fn a_block_in_a_thousand_triangles_has_six_faces() {
        let size = Vec3::new(4.0, 3.0, 2.0);
        let all = facets(&piece([block(Vec3::ZERO, size, 10)]), 0.01).unwrap();
        all.validate().unwrap();
        assert_eq!(all.faces.len(), 6);
        assert!(all.faces.iter().all(|f| f.len() == 1));
        let corner = |p: &Vec3| [p.x / 4.0, p.y / 3.0, p.z / 2.0].map(|v| v.round() == v);
        let kept = all.points.iter().filter(|p| corner(p) == [true; 3]);
        assert_eq!(kept.count(), 8);
    }

    /// Two blocks with one side in common have four faces on it, and each block
    /// keeps its own.
    #[test]
    fn what_touches_itself_along_a_side_still_closes() {
        let one = Vec3::new(1.0, 1.0, 1.0);
        for many in [1, 3] {
            let two = [Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0)].map(|at| block(at, one, many));
            let all = facets(&piece(two), 0.01).unwrap();
            all.validate().unwrap();
            assert_eq!(all.faces.len(), 12, "in {many}");
        }
    }

    /// Two blocks that share a side of three stretches, and are joined at both
    /// ends of it: a ring round a slot with no width.
    #[test]
    fn what_touches_itself_and_is_joined_beside_that_still_closes() {
        let one = Vec3::new(1.0, 1.0, 3.0);
        let two = [Vec3::ZERO, Vec3::new(1.0, 1.0, 0.0)].map(|at| block(at, one, 3));
        // A cap on both ends, out of the same squares, and without what it is on.
        let caps = [-1.0, 3.0].map(|z| block(Vec3::new(0.0, 0.0, z), Vec3::new(2.0, 2.0, 1.0), 6));
        let whole = piece(two.into_iter().chain(caps));
        let middle = |t: &[u32; 3]| {
            let sum = t
                .iter()
                .fold(Vec3::ZERO, |a, i| a + whole.points[*i as usize]);
            [sum.x, sum.y, sum.z].map(|v| (v * 1000.0).round() as i64)
        };
        let mut many = HashMap::new();
        for t in &whole.triangles {
            *many.entry(middle(t)).or_insert(0) += 1;
        }
        let kept = whole.triangles.iter().filter(|t| many[&middle(t)] == 1);
        let kept = Piece::new("", whole.points.clone(), kept.copied().collect());
        let size = kept.volume();
        assert!((size - 14.0).abs() < 1.0e-9, "{size}");
        let all = facets(&kept, 0.01).unwrap();
        all.validate().unwrap();
    }

    /// Thinner than what a copy may be off by from side to side, and a hundred
    /// times as tall: it is not flattened.
    #[test]
    fn a_fin_is_not_left_out() {
        let fin = block(Vec3::ZERO, Vec3::new(5.0, 0.009, 1.0), 4);
        let copy = facets(&piece([fin]), 0.01).unwrap();
        let top = copy.points.iter().map(|p| p.z).fold(0.0, f64::max);
        assert!(top > 0.98, "{top}");
    }

    #[test]
    fn what_is_inside_out_is_turned() {
        let (points, triangles) = block(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 2);
        let triangles = triangles.into_iter().map(|[a, b, c]| [a, c, b]);
        let piece = Piece::new("", points, triangles.collect());
        assert!(piece.volume() < 0.0);
        let all = facets(&piece, 0.01).unwrap();
        for face in &all.faces {
            let p = |i: usize| all.points[face[0][i] as usize];
            let out = (p(1) - p(0)).cross(p(2) - p(1));
            let from = p(0) - Vec3::new(0.5, 0.5, 0.5);
            assert!(out.dot(from) > 0.0);
        }
    }

    #[test]
    fn a_flap_with_nothing_in_it_is_left_out() {
        let (points, mut triangles) = block(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 2);
        let [a, b, c] = triangles[0];
        triangles.extend([[a, b, c], [a, c, b]]);
        let all = facets(&Piece::new("", points, triangles), 0.01).unwrap();
        assert_eq!(all.faces.len(), 6);
    }

    #[test]
    fn what_does_not_close_is_no_solid() {
        let (points, mut triangles) = block(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 2);
        triangles.pop();
        assert!(facets(&Piece::new("", points, triangles), 0.01).is_none());
    }
}
