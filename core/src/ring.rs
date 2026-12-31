//! The round edges and the flats of a part: where a peg ends, a hole begins, and a
//! stud or a dimple meets the wall it is on. All of them are how one part finds
//! another.

use std::collections::HashMap;

use w3d_kernel::Vec3;

use crate::reference::Piece;

/// A sharp edge that goes round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub at: Vec3,
    pub radius: f64,
    /// Out of the solid, square to the flat that it is the edge of.
    pub out: Vec3,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It goes in from the flat round it: a dimple, or the mouth of a hole.
    Dent,
    /// It stands on the flat round it: a stud, or the foot of a peg.
    Stud,
    /// The end of something, with nothing round it.
    End,
    /// The floor of a hole.
    Floor,
}

/// An edge is sharp where the two sides of it turn by more than this: the cosine
/// of 14 degrees.
const SHARP: f64 = 0.97;
/// How far off a circle an edge of it may be, for its size.
const TRUE: f64 = 0.03;
/// How much of the way round there has to be.
const ROUND: f64 = 0.7;
/// How square to its axis a flat is: the cosine of 6 degrees.
const FLAT: f64 = 0.9945;

struct Edge {
    ends: [Vec3; 2],
    /// Which way the two sides of it face, and a corner of each that is not on it.
    sides: [(Vec3, Vec3); 2],
}

type Key = [u64; 3];

fn key(p: Vec3) -> Key {
    [p.x, p.y, p.z].map(|v| (v + 0.0).to_bits())
}

fn sharp(piece: &Piece) -> Vec<Edge> {
    let mut open: HashMap<[Key; 2], (Vec3, Vec3)> = HashMap::new();
    let mut out = Vec::new();
    for i in 0..piece.triangles.len() {
        let [a, b, c] = piece.corners(i);
        let Some(way) = (b - a).cross(c - a).normalize(0.0) else {
            continue;
        };
        for (p, q, far) in [(a, b, c), (b, c, a), (c, a, b)] {
            let Some(other) = open.remove(&[key(q), key(p)]) else {
                open.insert([key(p), key(q)], (way, far));
                continue;
            };
            if way.dot(other.0) < SHARP {
                out.push(Edge {
                    ends: [p, q],
                    sides: [(way, far), other],
                });
            }
        }
    }
    out
}

/// The circle through three points: its middle, its axis and its radius.
fn circle(a: Vec3, b: Vec3, c: Vec3) -> Option<(Vec3, Vec3, f64)> {
    let (u, v) = (b - a, c - a);
    let n = u.cross(v);
    let axis = n.normalize(u.length() * v.length() * 0.02)?;
    let to = (n.cross(u) * v.dot(v) + v.cross(n) * u.dot(u)) * (0.5 / n.dot(n));
    Some((a + to, axis, to.length()))
}

/// Every round edge there is, the largest first.
pub fn rings(piece: &Piece) -> Vec<Ring> {
    let edges = sharp(piece);
    let size = piece.bounds().size();
    let largest = size.x.max(size.y).max(size.z);
    let mut at: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        e.ends
            .iter()
            .for_each(|p| at.entry(key(*p)).or_default().push(i));
    }
    let mut taken = vec![false; edges.len()];
    let mut out = Vec::new();
    for seed in 0..edges.len() {
        if taken[seed] {
            continue;
        }
        let line = along(&edges, &at, seed);
        // As soon as it is enough of an arc to know by.
        let found = [5, 9, 17].into_iter().find_map(|many| {
            let line = &line[..line.len().min(many)];
            let (a, b, c) = (*line.first()?, line[line.len() / 2], *line.last()?);
            let (mid, axis, radius) = circle(a, b, c)?;
            if radius >= largest * 0.6 {
                return None;
            }
            // What is so far off a few of its corners is a circle by all of them.
            on(&edges, mid, axis, radius).or_else(|| {
                let (mid, axis, radius) = truer(&edges, mid, axis, radius)?;
                on(&edges, mid, axis, radius)
            })
        });
        let Some((ring, of)) = found else {
            continue;
        };
        of.iter().for_each(|i| taken[*i] = true);
        out.extend(ring);
    }
    out.sort_by(|a, b| b.radius.total_cmp(&a.radius));
    out
}

/// The corners an edge leads to, going on as straight as it can.
fn along(edges: &[Edge], at: &HashMap<Key, Vec<usize>>, seed: usize) -> Vec<Vec3> {
    let mut line = edges[seed].ends.to_vec();
    let mut last = seed;
    while line.len() < 17 {
        let (from, here) = (line[line.len() - 2], line[line.len() - 1]);
        let Some(way) = (here - from).normalize(0.0) else {
            break;
        };
        let next = at[&key(here)]
            .iter()
            .filter(|i| **i != last)
            .filter_map(|i| {
                let [p, q] = edges[*i].ends;
                let to = if key(p) == key(here) { q } else { p };
                Some(((to - here).normalize(0.0)?.dot(way), *i, to))
            });
        let Some((straight, i, to)) = next.max_by(|a, b| a.0.total_cmp(&b.0)) else {
            break;
        };
        if straight < 0.6 || key(to) == key(line[0]) {
            break;
        }
        line.push(to);
        last = i;
    }
    line
}

/// The circle that everything near that one makes.
fn truer(edges: &[Edge], at: Vec3, axis: Vec3, radius: f64) -> Option<(Vec3, Vec3, f64)> {
    let near = |p: Vec3| {
        let to = p - at;
        let up = to.dot(axis);
        up.abs() < radius * TRUE * 3.0 && (to.length() - radius).abs() < radius * TRUE * 3.0
    };
    let of = || edges.iter().filter(|e| e.ends.iter().all(|p| near(*p)));
    let (mut all, mut mid, mut turn) = (0.0, Vec3::ZERO, Vec3::ZERO);
    for e in of() {
        let [p, q] = e.ends;
        let long = (q - p).length();
        all += long;
        mid = mid + (p + q) * (long / 2.0);
        let way = (p - at).cross(q - at);
        turn = turn + way * way.dot(axis).signum();
    }
    if all < radius * core::f64::consts::TAU * ROUND * 0.9 {
        return None;
    }
    let mid = mid * (1.0 / all);
    // Where it is not all there, its middle is not the middle of what there is.
    let mid = if all < radius * core::f64::consts::TAU * 0.96 {
        at
    } else {
        mid
    };
    let far = |e: &Edge| (e.ends[0] - mid).length() * (e.ends[1] - e.ends[0]).length();
    let radius = of().map(far).sum::<f64>() / all;
    Some((mid, turn.normalize(0.0)?, radius))
}

/// The edges on that circle, if they go round it, and what it is.
fn on(edges: &[Edge], at: Vec3, axis: Vec3, radius: f64) -> Option<(Option<Ring>, Vec<usize>)> {
    let near = |p: Vec3| {
        let to = p - at;
        let up = to.dot(axis);
        up.abs() < radius * TRUE && ((to - axis * up).length() - radius).abs() < radius * TRUE
    };
    let mut turn = 0.0;
    let mut of = Vec::new();
    let mut kinds: [(f64, f64); 4] = [(0.0, 0.0); 4];
    for (i, e) in edges.iter().enumerate() {
        if !e.ends.iter().all(|p| near(*p)) {
            continue;
        }
        let [p, q] = e.ends.map(|p| (p - at).normalize(0.0).unwrap_or(axis));
        let angle = p.dot(q).clamp(-1.0, 1.0).acos();
        turn += angle;
        of.push(i);
        let mid = (e.ends[0] + e.ends[1]) * 0.5;
        let outward = (mid - at).normalize(0.0).unwrap_or(axis);
        for k in 0..2 {
            let ((flat, far), (_, other)) = (e.sides[k], e.sides[1 - k]);
            let up = flat.dot(axis);
            if up.abs() < FLAT {
                continue;
            }
            let round_it = (far - mid).dot(outward) > 0.0;
            let rises = (other - mid).dot(flat) > 0.0;
            let kind = match (round_it, rises) {
                (true, false) => 0,
                (true, true) => 1,
                (false, false) => 2,
                (false, true) => 3,
            };
            kinds[kind].0 += angle;
            kinds[kind].1 += angle * up.signum();
        }
    }
    let whole = core::f64::consts::TAU;
    if turn < whole * ROUND {
        return None;
    }
    let best = (0..4).max_by(|a, b| kinds[*a].0.total_cmp(&kinds[*b].0))?;
    let (sure, up) = kinds[best];
    let ring = (sure > whole * ROUND * 0.7).then(|| Ring {
        at,
        radius,
        out: axis * up.signum(),
        kind: [Kind::Dent, Kind::Stud, Kind::End, Kind::Floor][best],
    });
    Some((ring, of))
}

/// A flat part of a surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flat {
    /// The middle of it.
    pub at: Vec3,
    /// Out of the solid.
    pub out: Vec3,
    pub area: f64,
}

/// Two triangles that turn less than this are one flat: the cosine of half a
/// degree.
const ONE: f64 = 0.999_96;

/// The `most` largest flats there are.
pub fn flats(piece: &Piece, most: usize) -> Vec<Flat> {
    let many = piece.triangles.len();
    let mut edges: HashMap<[Key; 2], usize> = HashMap::new();
    let mut ways = Vec::with_capacity(many);
    for i in 0..many {
        let [a, b, c] = piece.corners(i);
        ways.push((b - a).cross(c - a) * 0.5);
        for (p, q) in [(a, b), (b, c), (c, a)] {
            edges.insert([key(p), key(q)], i);
        }
    }
    let mut taken = vec![false; many];
    let mut out = Vec::new();
    for seed in 0..many {
        let Some(way) = ways[seed].normalize(0.0).filter(|_| !taken[seed]) else {
            continue;
        };
        taken[seed] = true;
        let mut left = vec![seed];
        let (mut area, mut at) = (0.0, Vec3::ZERO);
        while let Some(i) = left.pop() {
            let [a, b, c] = piece.corners(i);
            let one = ways[i].length();
            area += one;
            at = at + (a + b + c) * (one / 3.0);
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let Some(&next) = edges.get(&[key(q), key(p)]) else {
                    continue;
                };
                let flat = ways[next].normalize(0.0).is_none_or(|w| w.dot(way) > ONE);
                if !taken[next] && flat {
                    taken[next] = true;
                    left.push(next);
                }
            }
        }
        out.push(Flat {
            at: at * (1.0 / area),
            out: way,
            area,
        });
    }
    out.sort_by(|a, b| b.area.total_cmp(&a.area));
    out.truncate(most);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What goes round Z by an outline from the axis and back to it.
    fn turned(outline: &[(f64, f64)]) -> Piece {
        const MANY: u32 = 48;
        let mut points = Vec::new();
        for i in 0..MANY {
            let (s, c) = (f64::from(i) / f64::from(MANY) * core::f64::consts::TAU).sin_cos();
            points.extend(outline.iter().map(|(r, z)| Vec3::new(r * c, r * s, *z)));
        }
        let n = outline.len() as u32;
        let mut all = Vec::new();
        for i in 0..MANY {
            let (a, b) = (i * n, (i + 1) % MANY * n);
            for k in 0..n - 1 {
                all.push([a + k, b + k, b + k + 1]);
                all.push([a + k, b + k + 1, a + k + 1]);
            }
        }
        let flat = |t: &[u32; 3]| {
            let [a, b, c] = t.map(|i| points[i as usize]);
            (b - a).cross(c - a).length() < 1.0e-9
        };
        all.retain(|t| !flat(t));
        Piece::new("", points, all)
    }

    /// A drum with a peg on the top of it and a hole in the bottom.
    #[test]
    fn a_peg_and_a_hole_are_told_by_their_edges() {
        let drum = turned(&[
            (0.0, 3.0),
            (2.0, 3.0),
            (2.0, 0.0),
            (9.0, 0.0),
            (9.0, 10.0),
            (3.0, 10.0),
            (3.0, 16.0),
            (0.0, 16.0),
        ]);
        assert!(drum.volume() > 0.0);
        let all = rings(&drum);
        let find = |radius: f64, z: f64| {
            let same = |r: &&Ring| (r.radius - radius).abs() < 0.05 && (r.at.z - z).abs() < 0.05;
            all.iter()
                .find(same)
                .unwrap_or_else(|| panic!("{radius} {z}: {all:?}"))
        };
        for (radius, z, kind, up) in [
            (2.0, 0.0, Kind::Dent, -1.0),
            (2.0, 3.0, Kind::Floor, -1.0),
            (3.0, 10.0, Kind::Stud, 1.0),
            (3.0, 16.0, Kind::End, 1.0),
            (9.0, 10.0, Kind::End, 1.0),
        ] {
            let ring = find(radius, z);
            assert_eq!(ring.kind, kind, "{radius} {z}");
            assert!((ring.out - Vec3::Z * up).length() < 0.01, "{ring:?}");
        }
        let most = flats(&drum, 2);
        assert!(most[0].area > most[1].area && most.iter().all(|f| f.out.z.abs() > 0.999));
        assert!(most[0].at.z.abs() < 1.0e-9 && (most[1].at.z - 10.0).abs() < 1.0e-9);
        // And how far it is to the wall of the hole.
        let way = Vec3::new(0.8, 0.6, 0.0);
        let far = drum.hit(Vec3::Z, way, 5.0).unwrap();
        assert!((far - 2.0).abs() < 0.01, "{far}");
        assert_eq!(drum.hit(Vec3::Z, way, 1.5), None);
    }

    #[test]
    fn a_part_says_where_its_peg_and_its_hole_are() {
        let drum = turned(&[
            (0.0, 3.0),
            (2.0, 3.0),
            (2.0, 0.0),
            (9.0, 0.0),
            (9.0, 10.0),
            (3.0, 10.0),
            (3.0, 16.0),
            (0.0, 16.0),
        ]);
        let all = crate::fitting::seats(&drum);
        for (kind, radius, z, long) in [("Peg", 3.0, 10.0, 6.0), ("Hole", 2.0, 0.0, 3.0)] {
            let seat = all.iter().find(|s| s.kind() == kind);
            let seat = seat.unwrap_or_else(|| panic!("no {kind}: {all:?}"));
            assert!((seat.radius - radius).abs() < 0.06, "{seat:?}");
            assert!((seat.at.z - z).abs() < 0.05, "{seat:?}");
            assert!((seat.long() - long).abs() < 0.05, "{seat:?}");
        }
    }
}
