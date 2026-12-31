//! Solids that meet at a plane, drawn so that where the two have the same edge
//! it is the very same one: the same corners, and between them the same points
//! as far along. A kernel is sure of what is the same and of what is apart, and
//! not of what is nearly the same.

use crate::reference::Loop;
use crate::trace::{self, Drawn};

type Point = (f64, f64);

/// One outline from level to level.
pub type Run = Vec<(f64, Loop)>;

/// A closed line, and how much of the way round each of its points is.
#[derive(Clone, Debug)]
struct Line {
    points: Loop,
    gone: Vec<f64>,
    round: f64,
}

fn far(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// How far on it is from one place to another, going round.
fn on(from: f64, to: f64) -> f64 {
    (to - from).rem_euclid(1.0)
}

impl Line {
    fn new(points: Loop) -> Self {
        let mut closed = points.clone();
        closed.extend(points.first().copied());
        Self {
            gone: trace::along(&closed),
            round: closed.windows(2).map(|w| far(w[0], w[1])).sum(),
            points,
        }
    }

    fn at(&self, t: f64) -> Point {
        let t = t.rem_euclid(1.0);
        let i = self
            .gone
            .partition_point(|g| *g <= t)
            .clamp(1, self.points.len())
            - 1;
        let (a, b) = (self.points[i], self.points[(i + 1) % self.points.len()]);
        let long = self.gone[i + 1] - self.gone[i];
        let t = if long > 0.0 {
            (t - self.gone[i]) / long
        } else {
            0.0
        };
        (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
    }

    /// The place nearest to a point.
    fn nearest(&self, p: Point) -> f64 {
        let n = self.points.len();
        let mut best = (f64::INFINITY, 0.0);
        for i in 0..n {
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = (dx * dx + dy * dy).max(f64::MIN_POSITIVE);
            let k = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0);
            let by = far(p, (a.0 + dx * k, a.1 + dy * k));
            if by < best.0 {
                best = (by, self.gone[i] + (self.gone[i + 1] - self.gone[i]) * k);
            }
        }
        best.1.rem_euclid(1.0)
    }

    /// Every place on it that is that near to a point, once for each time it
    /// passes.
    fn all_near(&self, p: Point, by: f64) -> Vec<f64> {
        let n = self.points.len();
        let mut all: Vec<(f64, f64)> = Vec::new();
        for i in 0..n {
            let span = self.gone[i + 1] - self.gone[i];
            let (a, b) = (self.points[i], self.points[(i + 1) % n]);
            if trace::off(p, a, b) >= by {
                continue;
            }
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = (dx * dx + dy * dy).max(f64::MIN_POSITIVE);
            let k = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / long).clamp(0.0, 1.0);
            let t = (self.gone[i] + span * k).rem_euclid(1.0);
            let off = far(p, self.at(t));
            let close = |e: &(f64, f64)| on(e.1, t).min(on(t, e.1)) * self.round < by * 3.0;
            match all.iter_mut().find(|e| close(e)) {
                Some(e) if off < e.0 => *e = (off, t),
                Some(_) => {}
                None => all.push((off, t)),
            }
        }
        all.into_iter().map(|(_, t)| t).collect()
    }

    /// The line from one place on, both ends too.
    fn part(&self, from: f64, span: f64) -> Loop {
        let mut out = vec![self.at(from)];
        let n = self.points.len();
        let mut inner: Vec<(f64, Point)> = (0..n)
            .map(|i| (on(from, self.gone[i]), self.points[i]))
            .filter(|(t, _)| *t > 1.0e-9 && *t < span - 1.0e-9)
            .collect();
        inner.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(inner.into_iter().map(|(_, p)| p));
        out.push(self.at(from + span));
        out
    }
}

/// Which place on one line is which on the next, all the way round and never
/// back: pairs of places, each as far on as the way round it is from the first,
/// from nought to one on both.
#[derive(Clone, Debug)]
struct Way {
    from: f64,
    to: f64,
    pairs: Vec<(f64, f64)>,
}

impl Way {
    fn up(&self, t: f64) -> f64 {
        Self::over(&self.pairs, on(self.from, t), |p| *p) + self.to
    }

    fn down(&self, t: f64) -> f64 {
        Self::over(&self.pairs, on(self.to, t), |p| (p.1, p.0)) + self.from
    }

    fn over(pairs: &[(f64, f64)], t: f64, way: impl Fn(&(f64, f64)) -> (f64, f64)) -> f64 {
        let i = pairs
            .partition_point(|p| way(p).0 <= t)
            .clamp(1, pairs.len() - 1);
        let (a, b) = (way(&pairs[i - 1]), way(&pairs[i]));
        let long = b.0 - a.0;
        if long > 0.0 {
            a.1 + (b.1 - a.1) * ((t - a.0) / long).clamp(0.0, 1.0)
        } else {
            a.1
        }
    }

    /// The way from one line to another that goes least far, all told, given
    /// places that are the same on both.
    fn between(a: &Line, b: &Line, known: &[(f64, f64)]) -> Self {
        if let Some(first) = known.first() {
            let mut pairs = vec![(0.0, 0.0)];
            for (i, here) in known.iter().enumerate() {
                let next = known[(i + 1) % known.len()];
                let whole = |p: f64, q: f64| if known.len() == 1 { 1.0 } else { on(p, q) };
                let (long, far) = (whole(here.0, next.0), whole(here.1, next.1));
                let begin = pairs[pairs.len() - 1];
                let (part, _) = least(a, b, (here.0, long), (here.1, far));
                pairs.extend(
                    part.iter()
                        .map(|p| (begin.0 + p.0 * long, begin.1 + p.1 * far)),
                );
            }
            return Self {
                from: first.0,
                to: first.1,
                pairs,
            };
        }
        // From where they are nearest, of a few places round it.
        let mut best: Option<(f64, Self)> = None;
        for i in 0..8 {
            let from = f64::from(i) / 8.0;
            let to = b.nearest(a.at(from));
            let (pairs, by) = least(a, b, (from, 1.0), (to, 1.0));
            if best.as_ref().is_none_or(|b| by < b.0) {
                best = Some((by, Self { from, to, pairs }));
            }
        }
        best.map_or(
            Self {
                from: 0.0,
                to: 0.0,
                pairs: vec![(0.0, 0.0), (1.0, 1.0)],
            },
            |b| b.1,
        )
    }
}

/// Along a part of each of two lines, both from nought to one: the pairs of
/// places that are least far apart, all told, and how far that is.
fn least(a: &Line, b: &Line, of_a: (f64, f64), of_b: (f64, f64)) -> (Vec<(f64, f64)>, f64) {
    let places = |line: &Line, (from, span): (f64, f64)| -> Vec<(f64, Point)> {
        let n = ((span * 240.0) as usize).max(4);
        let mut at: Vec<f64> = (0..=n).map(|i| i as f64 / n as f64).collect();
        let own = line.gone.iter().map(|g| on(from, *g) / span.max(1.0e-12));
        at.extend(own.filter(|t| *t > 0.0 && *t < 1.0));
        at.sort_by(f64::total_cmp);
        at.dedup_by(|p, q| *p - *q < 1.0e-5);
        at.iter().map(|t| (*t, line.at(from + t * span))).collect()
    };
    let (p, q) = (places(a, of_a), places(b, of_b));
    let (n, m) = (p.len(), q.len());
    let cost = |i: usize, j: usize| {
        let by = far(p[i].1, q[j].1);
        by * by
    };
    // No further ahead on one than this.
    let wide = 0.25;
    let mut sums = vec![f64::INFINITY; n * m];
    let mut came = vec![0_u8; n * m];
    sums[0] = cost(0, 0);
    for i in 0..n {
        for j in 0..m {
            if (i == 0 && j == 0) || ((p[i].0 - q[j].0).abs() > wide && i + 1 < n && j + 1 < m) {
                continue;
            }
            let mut best = (f64::INFINITY, 0);
            if i > 0 && j > 0 && sums[(i - 1) * m + j - 1] < best.0 {
                best = (sums[(i - 1) * m + j - 1], 1);
            }
            if i > 0 && sums[(i - 1) * m + j] < best.0 {
                best = (sums[(i - 1) * m + j], 2);
            }
            if j > 0 && sums[i * m + j - 1] < best.0 {
                best = (sums[i * m + j - 1], 3);
            }
            sums[i * m + j] = best.0 + cost(i, j);
            came[i * m + j] = best.1;
        }
    }
    let (mut i, mut j) = (n - 1, m - 1);
    let mut pairs = vec![(1.0, 1.0)];
    while i + j > 0 {
        match came[i * m + j] {
            1 => (i, j) = (i - 1, j - 1),
            2 => i -= 1,
            _ => j = j.saturating_sub(1),
        }
        pairs.push((p[i].0, q[j].0));
        if came[i * m + j] == 0 {
            break;
        }
    }
    if pairs[pairs.len() - 1] != (0.0, 0.0) {
        pairs.push((0.0, 0.0));
    }
    pairs.reverse();
    // Never still on either.
    let last = (pairs.len() - 1) as f64;
    for (k, pair) in pairs.iter_mut().enumerate() {
        let much = |t: f64| t * 0.98 + k as f64 / last * 0.02;
        *pair = (much(pair.0), much(pair.1));
    }
    (pairs, sums[n * m - 1])
}

/// Where each point of a closed line is on another that is much the same.
pub fn partners(line: &Loop, other: &Loop) -> Loop {
    let (a, b) = (Line::new(line.clone()), Line::new(trace::dense(other)));
    let way = Way::between(&a, &b, &[]);
    let there = |i: usize| b.at(way.up(a.gone[i]));
    (0..line.len()).map(there).collect()
}

/// A corner from level to level.
#[derive(Clone, Debug)]
struct Corner {
    /// Where the way from one outline to the next has it. In the order they go
    /// round in, which is then the same at every level.
    raw: Vec<f64>,
    /// Where it is held at the first level, and at the last.
    held: [Option<f64>; 2],
    /// Where it is.
    at: Vec<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    First,
    Last,
}

struct Solid {
    heights: Vec<f64>,
    lines: Vec<Line>,
    /// From each to the next.
    ways: Vec<Way>,
    corners: Vec<Corner>,
}

/// How far one place is from another, whichever way round is less.
fn beside(a: f64, b: f64) -> f64 {
    on(a, b).min(on(b, a))
}

impl Solid {
    fn level(&self, end: End) -> usize {
        match end {
            End::First => 0,
            End::Last => self.lines.len() - 1,
        }
    }

    /// Where something is at every level that is there at one.
    fn followed(&self, level: usize, t: f64) -> Vec<f64> {
        let mut at = vec![t.rem_euclid(1.0); self.lines.len()];
        for i in level + 1..self.lines.len() {
            at[i] = self.ways[i - 1].up(at[i - 1]).rem_euclid(1.0);
        }
        for i in (0..level).rev() {
            at[i] = self.ways[i].down(at[i + 1]).rem_euclid(1.0);
        }
        at
    }

    /// Adds a corner, in its place among the others.
    fn add(&mut self, level: usize, raw: Vec<f64>, held: [Option<f64>; 2]) {
        let first = self.corners.first().map_or(0.0, |c| c.raw[level]);
        let past = on(first, raw[level]);
        let after = |c: &Corner| on(first, c.raw[level]) > past;
        let n = self.corners.len();
        let i = self.corners.iter().position(after).unwrap_or(n);
        let at = raw.clone();
        self.corners.insert(i, Corner { raw, held, at });
    }

    /// Has a corner held at that place of one of its ends: one that is all but
    /// there, or a new one.
    fn hold(&mut self, end: End, t: f64, near: f64) {
        let level = self.level(end);
        let side = usize::from(end == End::Last);
        let round = self.lines[level].round;
        let holds = |c: &Corner| c.held[side].is_some_and(|h| beside(h, t) * round < 1.0e-6);
        if self.corners.iter().any(holds) {
            return;
        }
        // Between which of the ones that are held there it is.
        let held = || {
            let all = self.corners.iter().enumerate();
            all.filter_map(|(i, c)| Some((i, c.held[side]?)))
        };
        let before = held().min_by(|a, b| on(a.1, t).total_cmp(&on(b.1, t)));
        let after = held().min_by(|a, b| on(t, a.1).total_cmp(&on(t, b.1)));
        let n = self.corners.len();
        let fits = |i: usize| match (before, after) {
            (Some((a, _)), Some((b, _))) => {
                let on = |i: usize| (i + n - a) % n;
                on(i) > 0 && (a == b || on(i) < on(b))
            }
            _ => true,
        };
        let by = |i: &usize| beside(self.corners[*i].raw[level], t) * round;
        let close = (0..n)
            .filter(|i| self.corners[*i].held[side].is_none() && fits(*i) && by(i) < near * 12.0)
            .min_by(|a, b| by(a).total_cmp(&by(b)));
        if let Some(i) = close {
            self.corners[i].held[side] = Some(t);
            return;
        }
        let mut raw = t;
        if let (Some((a, _)), Some((b, _))) = (before, after) {
            // Where the way has it may be past one that is held elsewhere.
            let (from, to) = (self.corners[a].raw[level], self.corners[b].raw[level]);
            let span = if a == b { 1.0 } else { on(from, to) };
            if on(from, t) >= span || on(from, t) == 0.0 {
                let nearer = beside(from, t) < beside(to, t);
                raw = from + span * if nearer { 0.01 } else { 0.99 };
            }
        }
        let raw = self.followed(level, raw);
        let mut held = [None; 2];
        held[side] = Some(t);
        // Among the ones that are held on either side of it. Where many are
        // all but in one place, where each is says nothing of their order.
        let i = before.zip(after).map(|((a, _), (b, _))| {
            let from = self.corners[a].raw[level];
            let past = on(from, raw[level]);
            let many = if a == b { n } else { (b + n - a) % n };
            let next = (1..many).find(|k| on(from, self.corners[(a + k) % n].raw[level]) > past);
            a + next.unwrap_or(many)
        });
        match i {
            // Before the first is after the last.
            Some(i) => {
                let i = if i > n { i - n } else { i };
                let at = raw.clone();
                self.corners.insert(i, Corner { raw, held, at });
            }
            None => self.add(level, raw, held),
        }
    }

    /// Where a corner can be held at an end: where it is, or as far as that
    /// from the ones that are held on either side of it.
    fn between(&self, i: usize, end: End, least: f64) -> f64 {
        let (level, side, n) = (
            self.level(end),
            usize::from(end == End::Last),
            self.corners.len(),
        );
        let held = |k: usize| self.corners[k % n].held[side];
        let t = self.corners[i].raw[level];
        let Some(from) = (1..n).find_map(|k| held(i + n - k)) else {
            return t.rem_euclid(1.0);
        };
        let to = (1..n).find_map(|k| held(i + k)).unwrap_or(from);
        let span = if on(from, to) > 0.0 {
            on(from, to)
        } else {
            1.0
        };
        let mut past = on(from, t);
        if past > span {
            past = if past - span < 1.0 - past { span } else { 0.0 };
        }
        let past = if span < least * 2.0 {
            span / 2.0
        } else {
            past.clamp(least, span - least)
        };
        (from + past).rem_euclid(1.0)
    }

    /// The corners it has of its own, and the way from each level to the next.
    fn bent(&mut self, near: f64) {
        let lines: Vec<Loop> = self.lines.iter().map(|l| l.points.clone()).collect();
        let kept = trace::shared(&lines, near).1;
        let many = kept.first().map_or(0, Vec::len);
        let mut tracks: Vec<Vec<f64>> = (0..many)
            .map(|k| {
                let places = kept.iter().zip(&self.lines);
                places.map(|(kept, line)| line.gone[kept[k]]).collect()
            })
            .collect();
        // One that is suddenly elsewhere is another one, and says nothing of
        // what goes where.
        tracks.retain(|track| {
            (1..self.lines.len()).all(|i| {
                let (a, b) = (&self.lines[i - 1], &self.lines[i]);
                let up = self.heights[i] - self.heights[i - 1];
                far(a.at(track[i - 1]), b.at(track[i])) < up * 3.0 + b.round * 0.02
            })
        });
        let first = tracks.first().map_or(0.0, |t| t[0]);
        tracks.sort_by(|a, b| on(first, a[0]).total_cmp(&on(first, b[0])));
        self.ways = (1..self.lines.len())
            .map(|i| {
                let known: Vec<(f64, f64)> = tracks.iter().map(|t| (t[i - 1], t[i])).collect();
                Way::between(&self.lines[i - 1], &self.lines[i], &known)
            })
            .collect();
        for raw in tracks {
            self.add(0, raw, [None; 2]);
        }
    }

    /// Puts each corner where it is: where it is held at an end, on its way
    /// between, and none on another.
    fn settle(&mut self, gap: f64) {
        let n = self.corners.len();
        if n == 0 {
            return;
        }
        let last = self.lines.len() - 1;
        let whole = self.heights[last] - self.heights[0];
        let fade = (gap * 5.0).min(whole);
        for level in 0..=last {
            let gap = gap / self.lines[level].round;
            let (up, down) = (
                self.heights[level] - self.heights[0],
                self.heights[last] - self.heights[level],
            );
            let first = self.corners[0].raw[level];
            let off = |c: &Corner, side: usize, by: f64| {
                c.held[side].map_or(0.0, |h| {
                    let raw = c.raw[if side == 0 { 0 } else { last }];
                    let off = (h - raw + 0.5).rem_euclid(1.0) - 0.5;
                    off * (1.0 - by / fade).max(0.0)
                })
            };
            let side = if level == 0 {
                Some(0)
            } else if level == last {
                Some(1)
            } else {
                None
            };
            let still = |c: &Corner| side.is_some_and(|s| c.held[s].is_some());
            let mut at: Vec<f64> = self
                .corners
                .iter()
                .map(|c| {
                    let there = on(first, c.raw[level]);
                    if still(c) {
                        there + off(c, side.unwrap_or(0), 0.0)
                    } else {
                        there + off(c, 0, up) + off(c, 1, down)
                    }
                })
                .collect();
            // One and the same place is not all the way round from itself.
            for i in 1..n {
                if at[i] - at[i - 1] > 0.999 {
                    at[i] = at[i - 1];
                }
                if at[i - 1] - at[i] > 0.5 {
                    at[i] += 1.0;
                }
            }
            for _ in 0..400 {
                let mut moved = false;
                for i in 0..n {
                    let j = (i + 1) % n;
                    let turn = if j == 0 { 1.0 } else { 0.0 };
                    let least = gap - (at[j] + turn - at[i]);
                    let (a, b) = (still(&self.corners[i]), still(&self.corners[j]));
                    if n == 1 || least <= gap * 1.0e-3 || (a && b) {
                        continue;
                    }
                    moved = true;
                    if a {
                        at[j] += least;
                    } else if b {
                        at[i] -= least;
                    } else {
                        at[i] -= least / 2.0;
                        at[j] += least / 2.0;
                    }
                }
                if !moved {
                    break;
                }
            }
            for (c, at) in self.corners.iter_mut().zip(at) {
                c.at[level] = match side.and_then(|s| c.held[s]) {
                    Some(held) => held,
                    None => (first + at).rem_euclid(1.0),
                };
            }
        }
    }
}

/// Where the last outline of one is the first outline of another: from where
/// and how far on, on each.
#[derive(Clone, Copy)]
struct Link {
    below: usize,
    above: usize,
    a: (f64, f64),
    b: (f64, f64),
}

/// A place on a line and how far on from there, for each of two lines.
type Shared = ((f64, f64), (f64, f64));

/// The stretches of a line that are also of another.
///
/// It is followed and not looked up: where a slot closes, the two sides of it
/// are one place, and only the way there says which of them it is.
fn same(line: &Line, other: &Line, near: f64, by: f64) -> Vec<Shared> {
    // Every point it has, and more.
    let mut places: Vec<f64> = (0..720).map(|i| f64::from(i) / 720.0).collect();
    places.extend(line.gone.iter().filter(|g| **g < 1.0));
    places.sort_by(f64::total_cmp);
    places.dedup_by(|a, b| (*a - *b).abs() < 1.0e-9);
    let n = places.len();
    // Which of the ways along the other go on, that far along this.
    let onward = |ways: &[(f64, f64)], from: f64, t: f64| -> Vec<(f64, f64)> {
        let step = on(from, t) * line.round * 1.1 + by * 4.0;
        let here = other.all_near(line.at(t), by);
        let next = |(start, last): &(f64, f64)| {
            let past = |c: &f64| on(*last - by / other.round, *c) * other.round;
            let c = here.iter().copied().filter(|c| past(c) <= step);
            Some((*start, c.max_by(|a, b| past(a).total_cmp(&past(b)))?))
        };
        ways.iter().filter_map(next).collect()
    };
    let begin = |t: f64| -> Vec<(f64, f64)> {
        let all = other.all_near(line.at(t), by);
        all.into_iter().map(|c| (c, c)).collect()
    };
    // From a place where it is not the same, or where it turns off.
    let mut start = (0..n).find(|i| begin(places[*i]).is_empty());
    if start.is_none() {
        let mut ways = begin(places[0]);
        for i in 1..=n {
            let next = onward(&ways, places[i - 1], places[i % n]);
            if next.is_empty() {
                start = Some(i % n);
                break;
            }
            ways = next;
        }
        if start.is_none() {
            let q = |t: f64| other.nearest(line.at(t));
            let (p, q) = (q(0.0), q(0.5));
            return vec![((0.0, 0.5), (p, on(p, q))), ((0.5, 0.5), (q, on(q, p)))];
        }
    }
    let start = start.unwrap_or(0);
    let mut out: Vec<Shared> = Vec::new();
    let mut now: Option<(f64, Vec<(f64, f64)>)> = None;
    let mut began = 0;
    for k in 0..=n {
        let i = (start + k) % n;
        let (last, t) = (places[(i + n - 1) % n], places[i]);
        let mut fresh = None;
        if let Some((from, ways)) = now.take() {
            let next = onward(&ways, last, t);
            if !next.is_empty() && k < n {
                now = Some((from, next));
                continue;
            }
            // As far as it goes on between the two.
            let (mut end, mut ways, mut step) = (last, ways, on(last, t));
            for _ in 0..24 {
                step /= 2.0;
                let next = onward(&ways, end, end + step);
                if !next.is_empty() {
                    (end, ways) = (end + step, next);
                }
            }
            let end = end.rem_euclid(1.0);
            // All the way round it can end a little past where it began.
            let round = (k - began) * 2 > n;
            let all = |span: f64| if round && span < 0.25 { 1.0 } else { span };
            let span = all(on(from, end));
            let long = span * line.round;
            let best = ways.iter().map(|(p, q)| (*p, on(*p, *q))).min_by(|a, b| {
                let off = |w: &(f64, f64)| (w.1 * other.round - long).abs();
                off(a).total_cmp(&off(b))
            });
            if let Some(there) = best
                && long > by * 30.0
                && (there.1 * other.round - long).abs() < long * 0.02 + near
            {
                out.push(((from, span), there));
            }
            fresh = Some(end);
        }
        if k == n || begin(t).is_empty() {
            continue;
        }
        // It begins somewhere since the last place: as far back as it is so.
        let (mut from, mut step) = (t, on(last, t));
        let floor = fresh.map_or(step, |e| on(e, t).min(step));
        step = step.min(floor);
        let whole = step;
        for _ in 0..24 {
            step /= 2.0;
            let back = from - step;
            let ways = begin(back);
            if t - back <= whole && !onward(&ways, back, t).is_empty() {
                from = back;
            }
        }
        let ways = onward(&begin(from), from, t);
        now = Some((from.rem_euclid(1.0), ways));
        began = k;
    }
    out
}

/// All of them drawn, each with as many outlines as it has levels.
pub fn drawn(runs: &[Run], near: f64, meet: f64) -> Vec<Vec<Drawn>> {
    let mut solids: Vec<Solid> = runs
        .iter()
        .map(|run| Solid {
            heights: run.iter().map(|r| r.0).collect(),
            lines: run.iter().map(|r| Line::new(trace::dense(&r.1))).collect(),
            ways: Vec::new(),
            corners: Vec::new(),
        })
        .collect();
    let links = linked(&mut solids, near);
    for solid in &mut solids {
        solid.bent(near);
    }
    for link in &links {
        for t in [link.a.0, link.a.0 + link.a.1] {
            solids[link.below].hold(End::Last, t.rem_euclid(1.0), near);
        }
        for t in [link.b.0, link.b.0 + link.b.1] {
            solids[link.above].hold(End::First, t.rem_euclid(1.0), near);
        }
    }
    for ((below, a), (above, b)) in crossings(&solids, &links, near) {
        solids[below].hold(End::Last, a, near);
        solids[above].hold(End::First, b, near);
    }
    let met = touches(&mut solids, &links, near, meet);
    // A corner that one has where the two are the same, the other has too; and
    // that one then goes on to the next.
    for _ in 0..1000 {
        let mut more = false;
        for link in &links {
            let ends = [
                (
                    link.below,
                    End::Last,
                    link.a,
                    link.above,
                    End::First,
                    link.b,
                ),
                (
                    link.above,
                    End::First,
                    link.b,
                    link.below,
                    End::Last,
                    link.a,
                ),
            ];
            for (one, end, here, other, far_end, there) in ends {
                let level = solids[one].level(end);
                let side = usize::from(end == End::Last);
                // One all but where another is held is that one, and no more
                // use here, unless it is held at the other end: then it is as
                // near as two can be.
                let least = near * 3.0 / solids[one].lines[level].round;
                let all: Vec<f64> = solids[one]
                    .corners
                    .iter()
                    .filter_map(|c| c.held[side])
                    .collect();
                let on_top = |t: f64| all.iter().copied().find(|h| beside(*h, t) < least);
                solids[one].corners.retain(|c| {
                    c.held != [None; 2]
                        || on(here.0, c.raw[level]) >= here.1
                        || on_top(c.raw[level]).is_none()
                });
                let free = solids[one]
                    .corners
                    .iter()
                    .position(|c| c.held[side].is_none() && on(here.0, c.raw[level]) < here.1);
                if let Some(i) = free {
                    more = true;
                    let t = solids[one].between(i, end, least);
                    solids[one].corners[i].held[side] = Some(t);
                    let part = (on(here.0, t) / here.1).min(1.0);
                    let t = (there.0 + part * there.1).rem_euclid(1.0);
                    solids[other].hold(far_end, t, near);
                }
            }
        }
        if !more {
            break;
        }
    }
    for solid in &mut solids {
        if solid.corners.is_empty() {
            // It has to begin somewhere.
            let raw = solid.followed(0, 0.0);
            solid.add(0, raw, [None; 2]);
        }
        solid.settle(near * 2.0);
    }
    together(&solids, &links, &met, near)
}

/// Finds where they are the same, and makes them so.
fn linked(solids: &mut [Solid], near: f64) -> Vec<Link> {
    let mut links = Vec::new();
    // Where something ends on the last outline of each: what two of the ones
    // above say is all but one place is one.
    let mut ends: Vec<Vec<f64>> = vec![Vec::new(); solids.len()];
    for above in 0..solids.len() {
        let height = solids[above].heights[0];
        let line = &solids[above].lines[0];
        let mut found = Vec::new();
        for (below, solid) in solids.iter().enumerate() {
            let last = solid.lines.len() - 1;
            if below != above && solid.heights[last] == height {
                // Where a slot was opened a little the rest is a little off too.
                let all = [0.1, 0.25, 0.5]
                    .iter()
                    .map(|much| same(line, &solid.lines[last], near, near * much))
                    .find(|all| !all.is_empty())
                    .unwrap_or_default();
                for (b, a) in all {
                    let round = solid.lines[last].round;
                    let mut one = |t: f64| {
                        let t = t.rem_euclid(1.0);
                        let by = |e: &&f64| on(**e, t).min(on(t, **e)) * round;
                        let known = ends[below].iter().find(|e| by(e) < near).copied();
                        known.unwrap_or_else(|| {
                            ends[below].push(t);
                            t
                        })
                    };
                    let (from, to) = (one(a.0), one(a.0 + a.1));
                    // All the way round ends where it begins.
                    let span = on(from, to);
                    let span = if a.1 > 0.5 && span < 0.25 { 1.0 } else { span };
                    found.push((below, (from, span), b));
                }
            }
        }
        if found.is_empty() {
            continue;
        }
        found.sort_by(|p, q| p.2.0.total_cmp(&q.2.0));
        // The line again, with the other's own points where it is the other.
        let mut points = Loop::new();
        let mut where_from = Vec::new();
        for (i, (below, a, b)) in found.iter().enumerate() {
            let last = solids[*below].lines.len() - 1;
            let part = solids[*below].lines[last].part(a.0, a.1);
            let next = found[(i + 1) % found.len()].2;
            let end = b.0 + b.1;
            let left = if found.len() == 1 {
                1.0 - b.1
            } else {
                on(end, next.0)
            };
            let from = points.len();
            points.extend(part);
            where_from.push((from, points.len() - 1));
            if left * line.round > near * 0.1 {
                let rest = line.part(end, left);
                points.extend_from_slice(&rest[1..rest.len() - 1]);
            } else {
                // The next begins where this ends.
                points.pop();
            }
        }
        let made = Line::new(points);
        for ((below, a, _), (from, to)) in found.iter().zip(where_from) {
            let (from, to) = (made.gone[from], made.gone[to]);
            links.push(Link {
                below: *below,
                above,
                a: *a,
                b: (from, to - from),
            });
        }
        solids[above].lines[0] = made;
    }
    links
}

/// A place on the last outline of one, and on the first of another.
type Meeting = ((usize, f64), (usize, f64));

/// Where a corner of one is on the side of the other, and that has none there:
/// both have it, and in one place.
fn touches(solids: &mut [Solid], links: &[Link], near: f64, meet: f64) -> Vec<Meeting> {
    let mut met = Vec::new();
    for below in 0..solids.len() {
        for above in 0..solids.len() {
            let last = solids[below].lines.len() - 1;
            if below == above || solids[below].heights[last] != solids[above].heights[0] {
                continue;
            }
            for upward in [true, false] {
                let (one, end, other, far_end) = if upward {
                    (below, End::Last, above, End::First)
                } else {
                    (above, End::First, below, End::Last)
                };
                let (level, side) = (solids[one].level(end), usize::from(end == End::Last));
                let line = solids[one].lines[level].clone();
                let corners = solids[one].corners.iter();
                let all: Vec<f64> = corners
                    .map(|c| c.held[side].unwrap_or(c.raw[level]))
                    .collect();
                for t in all {
                    let by = near * 0.5 / line.round;
                    // Where they are the same that sees to it.
                    if links.iter().any(|l| {
                        let stretch = if upward { l.a } else { l.b };
                        (l.below, l.above) == (below, above)
                            && on(stretch.0 - by, t) < stretch.1 + by * 2.0
                    }) {
                        continue;
                    }
                    let (far_level, far_side) = (
                        solids[other].level(far_end),
                        usize::from(far_end == End::Last),
                    );
                    let there = &solids[other].lines[far_level];
                    let round = there.round;
                    for u in there.all_near(line.at(t), near * meet) {
                        let has = solids[other]
                            .corners
                            .iter()
                            .map(|c| c.held[far_side].unwrap_or(c.raw[far_level]));
                        let has = has
                            .filter(|h| beside(*h, u) * round < near)
                            .min_by(|a, b| beside(*a, u).total_cmp(&beside(*b, u)));
                        let u = has.unwrap_or(u);
                        solids[one].hold(end, t, near);
                        solids[other].hold(far_end, u, near);
                        met.push(if upward {
                            ((below, t), (above, u))
                        } else {
                            ((below, u), (above, t))
                        });
                    }
                }
            }
        }
    }
    met
}

/// Where one solid and the one that begins where it ends go across each other,
/// as a place on each: what is a corner of the step between them.
fn crossings(solids: &[Solid], links: &[Link], near: f64) -> Vec<((usize, f64), (usize, f64))> {
    let mut found = Vec::new();
    for (below, one) in solids.iter().enumerate() {
        let last = one.lines.len() - 1;
        for (above, other) in solids.iter().enumerate() {
            if below == above || one.heights[last] != other.heights[0] {
                continue;
            }
            let (a, b) = (&one.lines[last], &other.lines[0]);
            // Not where they are the same, nor where that ends.
            let same = |t: f64| {
                links.iter().any(|l| {
                    let by = near * 1.5 / a.round;
                    l.below == below && l.above == above && on(l.a.0 - by, t) < l.a.1 + by * 2.0
                })
            };
            for i in 0..a.points.len() {
                let (p, q) = (a.points[i], a.points[(i + 1) % a.points.len()]);
                for j in 0..b.points.len() {
                    let (r, s) = (b.points[j], b.points[(j + 1) % b.points.len()]);
                    let (d, e) = ((q.0 - p.0, q.1 - p.1), (s.0 - r.0, s.1 - r.1));
                    let turn = d.0 * e.1 - d.1 * e.0;
                    if turn == 0.0 {
                        continue;
                    }
                    let f = (r.0 - p.0, r.1 - p.1);
                    let (t, u) = (
                        (f.0 * e.1 - f.1 * e.0) / turn,
                        (f.0 * d.1 - f.1 * d.0) / turn,
                    );
                    if !(0.0..1.0).contains(&t) || !(0.0..1.0).contains(&u) {
                        continue;
                    }
                    let t = a.gone[i] + (a.gone[i + 1] - a.gone[i]) * t;
                    let u = b.gone[j] + (b.gone[j + 1] - b.gone[j]) * u;
                    if !same(t) {
                        found.push(((below, t), (above, u)));
                    }
                }
            }
        }
    }
    found
}

/// Every stretch between two corners drawn, those that are the same as one.
fn together(solids: &[Solid], links: &[Link], met: &[Meeting], near: f64) -> Vec<Vec<Drawn>> {
    let mut first = Vec::new();
    let mut count = 0;
    for solid in solids {
        first.push(count);
        count += solid.corners.len();
    }
    let mut group: Vec<usize> = (0..count).collect();
    let mut same: Vec<(usize, usize, usize, usize)> = Vec::new();
    for link in links {
        let (a, b) = (&solids[link.below], &solids[link.above]);
        let last = a.lines.len() - 1;
        for i in 0..a.corners.len() {
            let from = a.corners[i].at[last];
            let to = a.corners[(i + 1) % a.corners.len()].at[last];
            let past = on(link.a.0, from + 1.0e-9) / link.a.1;
            let end = past + on(from, to) / link.a.1;
            if past > 1.0 - 1.0e-6 || end > 1.0 + 1.0e-6 {
                continue;
            }
            let there = |part: f64| {
                let t = link.b.0 + part * link.b.1;
                let by = |c: &Corner| on(c.at[0], t).min(on(t, c.at[0])) * b.lines[0].round;
                b.corners.iter().position(|c| by(c) < 1.0e-5)
            };
            let (Some(p), Some(q)) = (there(past), there(end)) else {
                continue;
            };
            if q != (p + 1) % b.corners.len() {
                continue;
            }
            let (mine, its) = (first[link.below] + i, first[link.above] + p);
            let (x, y) = (group[mine], group[its]);
            group.iter_mut().filter(|g| **g == x).for_each(|g| *g = y);
            same.push((link.below, i, link.above, p));
        }
    }
    let stretch = |s: usize, i: usize, level: usize| -> Loop {
        let corners = &solids[s].corners;
        let from = corners[i].at[level];
        let span = on(from, corners[(i + 1) % corners.len()].at[level]);
        let span = if corners.len() == 1 { 1.0 } else { span };
        solids[s].lines[level].part(from, span)
    };
    // The points of each stretch, for each level, without the last.
    let mut points: Vec<Vec<Loop>> = vec![Vec::new(); count];
    let mut parts: Vec<Vec<f64>> = vec![Vec::new(); count];
    let whose: Vec<(usize, usize)> = solids
        .iter()
        .enumerate()
        .flat_map(|(s, solid)| (0..solid.corners.len()).map(move |i| (s, i)))
        .collect();
    for g in 0..count {
        let members: Vec<usize> = (0..count).filter(|i| group[*i] == g).collect();
        let lines: Vec<(usize, Loop)> = members
            .iter()
            .flat_map(|m| {
                let (s, i) = whose[*m];
                (0..solids[s].lines.len()).map(move |l| (*m, stretch(s, i, l)))
            })
            .collect();
        let all: Vec<&[Point]> = lines.iter().map(|(_, line)| &line[..]).collect();
        if all.is_empty() {
            continue;
        }
        let at = trace::parts(&all, near);
        for (m, line) in &lines {
            let mut placed = trace::placed(line, &at);
            placed.pop();
            points[*m].push(placed);
        }
        for m in members {
            parts[m] = at[..at.len() - 1].to_vec();
        }
    }
    // The very same, and not only as near as numbers are.
    for &(below, i, above, k) in &same {
        let last = solids[below].lines.len() - 1;
        let own = points[first[below] + i][last].clone();
        points[first[above] + k][0] = own;
    }
    // Nor is a corner that more than one have in more than one place.
    let mut one_place: Vec<usize> = (0..count * 2).collect();
    let mut tie = |a: usize, b: usize| {
        let (a, b) = (one_place[a], one_place[b]);
        one_place
            .iter_mut()
            .filter(|p| **p == b)
            .for_each(|p| *p = a);
    };
    let next = |s: usize, i: usize| first[s] + (i + 1) % solids[s].corners.len();
    for (below, i, above, k) in &same {
        tie(first[*below] + i + count, first[*above] + k);
        tie(next(*below, *i) + count, next(*above, *k));
    }
    for ((below, t), (above, u)) in met {
        let corner = |s: usize, end: End, t: f64| {
            let (level, round) = (
                solids[s].level(end),
                solids[s].lines[solids[s].level(end)].round,
            );
            let by = |c: &Corner| beside(c.at[level], t) * round < 1.0e-5;
            solids[s].corners.iter().position(by)
        };
        if let (Some(i), Some(k)) = (
            corner(*below, End::Last, *t),
            corner(*above, End::First, *u),
        ) {
            tie(first[*below] + i + count, first[*above] + k);
        }
    }
    for node in 0..count * 2 {
        let is = one_place[node];
        if is == node {
            continue;
        }
        let level = |n: usize| {
            if n < count {
                0
            } else {
                points[n % count].len() - 1
            }
        };
        let p = points[is % count][level(is)][0];
        let l = level(node);
        points[node % count][l][0] = p;
    }
    solids
        .iter()
        .enumerate()
        .map(|(s, solid)| {
            let mine = first[s]..first[s] + solid.corners.len();
            (0..solid.lines.len())
                .map(|level| Drawn {
                    points: mine
                        .clone()
                        .flat_map(|m| points[m][level].clone())
                        .collect(),
                    along: mine.clone().flat_map(|m| parts[m].clone()).collect(),
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slab, and on it one that begins as wide, has a round bay in one side
    /// and a corner of its own where the first is straight.
    #[test]
    fn where_one_stands_on_another_they_have_the_same_edge() {
        let square = vec![(-10.0, -5.0), (10.0, -5.0), (10.0, 5.0), (-10.0, 5.0)];
        let mut bay = vec![(-10.0, -5.0), (10.0, -5.0), (10.0, 5.0), (4.0, 5.0)];
        bay.extend((1..20).map(|i| {
            let a = f64::from(-i * 9).to_radians();
            (4.0 * a.cos(), 5.0 + 4.0 * a.sin())
        }));
        bay.extend([(-4.0, 5.0), (-10.0, 5.0)]);
        let runs = [
            vec![(0.0, square.clone()), (2.0, square)],
            vec![(2.0, bay.clone()), (5.0, bay)],
        ];
        let drawn = drawn(&runs, 0.02, 0.1);
        for run in &drawn {
            assert_eq!(run[0].along, run[1].along);
            assert!(run.iter().all(|d| d.profile().validate().is_ok()));
        }
        // Six stretches of the first, for the bay's two ends are corners of it.
        let (below, above) = (&drawn[0][1], &drawn[1][0]);
        let corners = |d: &Drawn| -> Vec<Point> {
            let all = d.points.iter().zip(&d.along);
            all.filter(|(_, a)| **a == 0.0).map(|(p, _)| *p).collect()
        };
        assert_eq!(corners(below).len(), 6);
        for p in corners(below) {
            assert!(corners(above).contains(&p), "{p:?}");
        }
    }

    /// Its two tips are on the sides of what it stands on, which are straight
    /// there and have no corner of their own.
    #[test]
    fn a_corner_on_the_side_of_another_is_a_corner_of_both() {
        let square = vec![(-10.0, -5.0), (10.0, -5.0), (10.0, 5.0), (-10.0, 5.0)];
        let tips = vec![(1.0, -5.0), (6.0, 0.0), (1.0, 5.0), (-4.0, 0.0)];
        let runs = [
            vec![(0.0, square.clone()), (2.0, square)],
            vec![(2.0, tips.clone()), (5.0, tips)],
        ];
        let drawn = drawn(&runs, 0.02, 0.1);
        let below = &drawn[0][1];
        assert_eq!(below.along, [0.0; 6]);
        for tip in [(1.0, -5.0), (1.0, 5.0)] {
            assert!(below.points.contains(&tip), "{:?}", below.points);
            assert!(drawn[1][0].points.contains(&tip), "{:?}", drawn[1][0]);
        }
    }
}
