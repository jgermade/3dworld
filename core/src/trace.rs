//! An outline as somebody would draw it, from the many short lines that a plane
//! cuts out of a model: corners where it has them, straight where it is, and a
//! curve through a few points elsewhere.

use crate::reference::Loop;
use w3d_kernel::Profile;

type Point = (f64, f64);

/// A line that bends more than this at one place, in degrees, has a corner
/// there. Triangles that stand for something round bend less.
const CORNER: f64 = 24.0;

/// The most points between two corners.
const MOST: usize = 96;

/// What is drawn: closed, and going round what is solid the way the section
/// did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub points: Vec<Point>,
    /// How much of the way each point is from one corner to the next: zero for
    /// a corner.
    pub along: Vec<f64>,
}

impl Drawn {
    pub fn profile(&self) -> Profile {
        let vertices = self.points.clone();
        if self.along.contains(&0.0) {
            Profile::Outline {
                vertices,
                along: self.along.clone(),
            }
        } else {
            Profile::Smooth { vertices }
        }
    }
}

fn far((ax, ay): Point, (bx, by): Point) -> f64 {
    (bx - ax).hypot(by - ay)
}

/// How far a point is from the line between two others.
pub(crate) fn off(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx * dx + dy * dy;
    let along = if long > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0)
    } else {
        0.0
    };
    far(p, (a.0 + dx * along, a.1 + dy * along))
}

/// The points that a line cannot do without (Ramer, Douglas and Peucker).
fn needed(line: &[Point], near: f64) -> Vec<usize> {
    let mut keep = vec![0, line.len() - 1];
    let mut left = vec![(0, line.len() - 1)];
    while let Some((from, to)) = left.pop() {
        let worst = (from + 1..to)
            .map(|i| (off(line[i], line[from], line[to]), i))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((by, i)) = worst
            && by > near
        {
            keep.push(i);
            left.extend([(from, i), (i, to)]);
        }
    }
    keep.sort_unstable();
    keep
}

/// The way from one of the points to the next, without the next.
fn piece_of(points: &[Point], long: &[f64], closed: bool, i: usize) -> impl Iterator<Item = Point> {
    const EACH: usize = 8;
    let n = points.len();
    let slope = |i: usize| -> Point {
        let (a, c) = ((i + n - 1) % n, (i + 1) % n);
        let to = |a: usize, b: usize, long: f64| {
            let long = long.max(f64::MIN_POSITIVE);
            let (p, q) = (points[a], points[b]);
            ((q.0 - p.0) / long, (q.1 - p.1) / long)
        };
        // Through three points, and at an end through the end three.
        let mix = |p: Point, q: Point, h: f64, k: f64| {
            let t = h / (h + k).max(f64::MIN_POSITIVE);
            (p.0 + (q.0 - p.0) * t, p.1 + (q.1 - p.1) * t)
        };
        if closed || (i > 0 && i + 1 < n) {
            mix(to(a, i, long[a]), to(i, c, long[i]), long[a], long[i])
        } else if i == 0 {
            let (p, q) = (to(0, 1, long[0]), to(1, 2, long[1]));
            mix(p, q, -long[0], 2.0 * long[0] + long[1])
        } else {
            let (p, q) = (to(n - 2, n - 1, long[n - 2]), to(n - 3, n - 2, long[n - 3]));
            mix(p, q, -long[n - 2], 2.0 * long[n - 2] + long[n - 3])
        }
    };
    let (p, q, h) = (points[i], points[(i + 1) % n], long[i]);
    let (s, e) = (slope(i), slope((i + 1) % n));
    (0..EACH).map(move |k| {
        let t = k as f64 / EACH as f64;
        let (u, v) = (t * t, t * t * t);
        let one = |p: f64, q: f64, s: f64, e: f64| {
            (2.0 * v - 3.0 * u + 1.0) * p
                + (v - 2.0 * u + t) * h * s
                + (3.0 * u - 2.0 * v) * q
                + (v - u) * h * e
        };
        (one(p.0, q.0, s.0, e.0), one(p.1, q.1, s.1, e.1))
    })
}

/// The points of a line that are those parts of the way along it.
pub(crate) fn placed(line: &[Point], parts: &[f64]) -> Loop {
    let gone = along(line);
    let mut i = 0;
    parts
        .iter()
        .map(|part| {
            while i + 2 < line.len() && gone[i + 1] < *part {
                i += 1;
            }
            let long = gone[i + 1] - gone[i];
            let t = if long > 0.0 {
                ((part - gone[i]) / long).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (a, b) = (line[i], line[i + 1]);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        })
        .collect()
}

/// What part of the way along a line each of its points is.
pub(crate) fn along(line: &[Point]) -> Vec<f64> {
    let mut gone = vec![0.0];
    for w in line.windows(2) {
        gone.push(gone[gone.len() - 1] + far(w[0], w[1]));
    }
    let whole = gone[gone.len() - 1].max(f64::MIN_POSITIVE);
    gone.iter_mut().for_each(|g| *g /= whole);
    gone
}

/// How far along each point has to be, the same for all of these lines, for the
/// curves through them to be that near to every one: more of them where one of
/// the lines bends.
pub(crate) fn parts(lines: &[&[Point]], near: f64) -> Vec<f64> {
    let gone: Vec<Vec<f64>> = lines.iter().map(|l| along(l)).collect();
    let mut parts = vec![0.0, 1.0];
    while parts.len() < MOST {
        // The worst place between each two, over all the lines.
        let mut worst = vec![(near, 0.0); parts.len() - 1];
        let of_all: Vec<Loop> = lines.iter().map(|l| placed(l, &parts)).collect();
        for ((line, gone), points) in lines.iter().zip(&gone).zip(&of_all) {
            let n = points.len();
            let long: Vec<f64> = parts.windows(2).map(|w| w[1] - w[0]).collect();
            let straight = n == 2;
            let mut from = 0;
            for i in 0..parts.len() - 1 {
                let mut through: Loop = if straight {
                    vec![points[0]]
                } else {
                    piece_of(points, &long, false, i).collect()
                };
                through.push(points[(i + 1) % n]);
                while from < line.len() && gone[from] <= parts[i + 1] {
                    let by = through.windows(2);
                    let by = by.map(|w| off(line[from], w[0], w[1]));
                    let by = by.fold(f64::INFINITY, f64::min);
                    if by > worst[i].0 {
                        worst[i] = (by, gone[from]);
                    }
                    from += 1;
                }
            }
        }
        let more: Vec<f64> = worst
            .iter()
            .enumerate()
            .filter(|(_, (by, _))| *by > near)
            .map(|(i, (_, at))| {
                let (a, b) = (parts[i], parts[i + 1]);
                at.clamp(a + (b - a) * 0.2, b - (b - a) * 0.2)
            })
            .collect();
        if more.is_empty() {
            break;
        }
        parts.extend(more);
        parts.sort_by(f64::total_cmp);
    }
    parts
}

/// Where a closed line has corners.
fn corners(line: &[Point], near: f64) -> Vec<usize> {
    // From the point furthest out, which no straight stretch goes through.
    let start = (0..line.len())
        .max_by(|a, b| (line[*a].0 + line[*a].1).total_cmp(&(line[*b].0 + line[*b].1)))
        .unwrap_or(0);
    let mut round: Loop = line.to_vec();
    round.rotate_left(start);
    round.push(round[0]);
    let mut keep = needed(&round, near / 4.0);
    keep.pop();
    let n = keep.len();
    let way = |a: usize, b: usize| {
        let (a, b) = (round[keep[a % n]], round[keep[b % n]]);
        (b.1 - a.1).atan2(b.0 - a.0)
    };
    let mut found: Vec<usize> = (0..n)
        .filter(|&i| {
            let turn = (way(i, i + 1) - way(i + n - 1, i)).to_degrees();
            let turn = (turn + 540.0).rem_euclid(360.0) - 180.0;
            turn.abs() > CORNER
        })
        .map(|i| (keep[i] + start) % line.len())
        .collect();
    found.sort_unstable();
    found
}

/// The corners of all the lines, each at its place in every one of them. A line
/// that is smooth where another has a corner is not worse for having one there,
/// and one that bends all at once needs no end of points if it has none.
/// First the ones that each has.
pub(crate) fn shared(lines: &[Loop], near: f64) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let bends: Vec<_> = lines.iter().map(|l| corners(l, near)).collect();
    let Some(most) = (0..lines.len()).max_by_key(|i| (bends[*i].len(), usize::MAX - i)) else {
        return (Vec::new(), Vec::new());
    };
    // From one line to the next, for a corner can go a long way in many steps.
    let mut kept: Vec<Vec<usize>> = vec![Vec::new(); lines.len()];
    kept[most] = bends[most].clone();
    let down = (0..most).rev().map(|i| (i + 1, i));
    for (from, to) in down.chain((most + 1..lines.len()).map(|i| (i - 1, i))) {
        let these: Vec<Point> = kept[from].iter().map(|i| lines[from][*i]).collect();
        kept[to] = in_order(&these, &lines[to], &bends[to]);
    }
    // One that hardly any of them has is not of the thing, but of how its
    // triangles were made.
    let has = |i: usize| {
        let all = bends.iter().zip(&kept);
        all.filter(|(b, k)| b.contains(&k[i])).count()
    };
    let every: Vec<usize> = (0..bends[most].len())
        .filter(|i| has(*i) * 10 >= lines.len())
        .collect();
    // The same one at the same place of every list, and not in the order they
    // have in each: one that goes past where a line begins is still itself.
    let of = |k: &Vec<usize>| every.iter().map(|i| k[*i]).collect();
    let all = kept.iter().map(of).collect();
    (bends, all)
}

/// Which point of a line is each of these, going round it in the order they
/// are in: the nearest, and rather one where it bends.
fn in_order(these: &[Point], line: &[Point], bends: &[usize]) -> Vec<usize> {
    let (m, n) = (these.len(), line.len());
    if m == 0 || m > n {
        return Vec::new();
    }
    let round: f64 = (0..n).map(|i| far(line[i], line[(i + 1) % n])).sum();
    let rather = (round * 0.01).powi(2);
    let mut cost = vec![rather; n];
    for i in bends {
        cost[*i] = 0.0;
    }
    let far = |a: usize, i: usize| far(these[a], line[i]).powi(2) + cost[i];
    // The one there is least doubt about is where the round begins.
    let (_, first, start) = (0..m)
        .flat_map(|a| (0..n).map(move |i| (a, i)))
        .map(|(a, i)| (far(a, i), a, i))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((0.0, 0, 0));
    // The least that the first so many cost if the last of them is at each
    // point or before, and where it is.
    let mut least = vec![0.0; n];
    let mut at: Vec<Vec<usize>> = Vec::new();
    for k in 0..m {
        let mut now = vec![f64::INFINITY; n];
        let mut whence = vec![0; n];
        for i in k..n {
            let here = if k == 0 {
                if i > 0 { f64::INFINITY } else { 0.0 }
            } else {
                least[i - 1] + far((first + k) % m, (start + i) % n)
            };
            now[i] = here;
            whence[i] = i;
            if i > 0 && now[i - 1] <= here {
                now[i] = now[i - 1];
                whence[i] = whence[i - 1];
            }
        }
        least = now;
        at.push(whence);
    }
    let mut found = vec![0; m];
    let mut end = n;
    for k in (0..m).rev() {
        let i = at[k][end - 1];
        found[(first + k) % m] = (start + i) % n;
        end = i;
        if end == 0 {
            break;
        }
    }
    found
}

/// The same line with no two of its points far apart.
pub(crate) fn dense(line: &[Point]) -> Loop {
    let n = line.len();
    let next = |i: usize| (line[i], line[(i + 1) % n]);
    let round: f64 = (0..n).map(|i| far(next(i).0, next(i).1)).sum();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = next(i);
        let parts = (far(a, b) / round * 240.0).ceil().max(1.0) as usize;
        out.extend((0..parts).map(|k| {
            let t = k as f64 / parts as f64;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINE: usize = 16;

    /// The curve a kernel has through points, each after that part of the way:
    /// the slope at a point is from the ones beside it.
    fn curve(points: &[Point], ends: &[f64]) -> Loop {
        let n = ends.len();
        let to = |k: usize| {
            let (a, b) = (points[k], points[k + 1]);
            ((b.0 - a.0) / ends[k], (b.1 - a.1) / ends[k])
        };
        let mix = |a: Point, b: Point, t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        let slope = |k: usize| -> Point {
            // How much of the way from one to the other is up to the first.
            let part = |a: usize, b: usize| ends[a] / (ends[a] + ends[b]);
            match k {
                0 => mix(to(0), to(1), -part(0, 1)),
                k if k == n => mix(to(n - 1), to(n - 2), -part(n - 1, n - 2)),
                k => mix(to(k - 1), to(k), part(k - 1, k)),
            }
        };
        let mut line = Vec::new();
        for k in 0..n {
            let (a, b, h) = (points[k], points[k + 1], ends[k]);
            let (p, q) = (slope(k), slope(k + 1));
            for i in 0..FINE {
                let t = i as f64 / FINE as f64;
                let (l, r) = (1.0 - t, t);
                let of = |a: f64, b: f64, p: f64, q: f64| {
                    a * l * l * (1.0 + 2.0 * t)
                        + b * r * r * (3.0 - 2.0 * t)
                        + h * (p * t * l * l - q * r * r * l)
                };
                line.push((of(a.0, b.0, p.0, q.0), of(a.1, b.1, p.1, q.1)));
            }
        }
        line.push(points[n]);
        line
    }

    /// A slab with a round end: straight, a half circle, straight.
    fn slab() -> Loop {
        let mut line = Vec::new();
        for i in 0..=40 {
            let a = (f64::from(i) * 4.5 - 90.0).to_radians();
            line.push((10.0 + 5.0 * a.cos(), 5.0 * a.sin()));
        }
        // Many points on the straight sides, as a mesh has.
        line.extend((1..20).map(|i| (10.0 - f64::from(i), 5.0)));
        line.extend([(-10.0, 5.0), (-10.0, 1.0), (-10.0, -5.0)]);
        line.extend((1..20).map(|i| (-10.0 + f64::from(i), -5.0)));
        line
    }

    #[test]
    fn points_are_where_it_bends_and_two_do_for_what_is_straight() {
        let line = slab();
        let (bends, kept) = shared(std::slice::from_ref(&line), 0.02);
        assert_eq!(bends, kept);
        let at: Vec<Point> = kept[0].iter().map(|i| line[*i]).collect();
        assert_eq!(at, [(-10.0, 5.0), (-10.0, -5.0)]);
        assert_eq!(parts(&[&line[41..61]], 0.02), [0.0, 1.0]);
        // From the last corner round to the first: straight, round, straight.
        let mut round = line[62..].to_vec();
        round.extend_from_slice(&line[..61]);
        let at = parts(&[&round], 0.02);
        assert!(at.len() < 40, "{}", at.len());
        let long: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
        let through = curve(&placed(&round, &at), &long);
        for p in &round {
            let near = through.windows(2).map(|w| off(*p, w[0], w[1]));
            let near = near.fold(f64::INFINITY, f64::min);
            assert!(near < 0.021, "{near} at {p:?}");
        }
    }
}
