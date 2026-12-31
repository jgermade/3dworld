//! What a piece of a model is made of, seen from one side: the outlines it has
//! from there, one over another, and a run of them for each solid there is
//! between two steps of it.
//!
//! An outline that changes little by little is one solid from where it begins
//! to where it ends. Where it changes all at once there is a step in the piece,
//! and one solid ends and the next begins at that very plane.

use crate::glued::{self, Run};
use crate::reference::{Loop, Piece};
use crate::trace::{self, Drawn};
use w3d_kernel::{Profile, SketchPlane, Vec3};

type Point = (f64, f64);

/// Outlines one over another, for a solid to go through.
pub type Outlines = Vec<(Profile, SketchPlane)>;

/// How near an outline is drawn to what is there, in millimetres, in the order
/// they are worth trying: finer than any printer, and then others, for the
/// corners that two outlines have in common fall elsewhere with each.
const NEAR: [f64; 4] = [0.02, 0.05, 0.01, 0.03];

/// A way of copying a piece.
#[derive(Clone, Debug)]
pub struct Way {
    side: Side,
    near: f64,
    meet: f64,
}

impl Way {
    /// What makes the piece, looked at from that side.
    pub fn runs(&self, piece: &Piece) -> Vec<Outlines> {
        self.side.runs(piece, self.near, self.meet)
    }
}

/// How near a corner of one outline is to the side of the next to be on it, by
/// how near everything else is: what to try first, and what after where that
/// makes no solid. Letters that all but touch an edge want one or another.
pub const MEET: [f64; 3] = [0.1, 0.0, 0.5];

/// Every way a piece may be copied, the likeliest first.
pub fn ways(piece: &Piece) -> Vec<Way> {
    let sides = Side::best(piece);
    let mut all = Vec::new();
    for meet in MEET {
        for near in NEAR {
            let each = sides.iter().cloned();
            all.extend(each.map(|side| Way { side, near, meet }));
        }
    }
    all
}

/// The cosine of how much a line turns at what is a corner to the eye: 20
/// degrees.
const CORNER: f64 = 0.94;

/// How many levels are looked at, from side to side.
const LEVELS: usize = 48;

/// How many times the space between two levels is halved to find a step.
const FINER: u32 = 14;

fn far(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn area(line: &[Point]) -> f64 {
    let next = |i: usize| line[(i + 1) % line.len()];
    let twice = |i: usize| line[i].0 * next(i).1 - line[i].1 * next(i).0;
    (0..line.len()).map(twice).sum::<f64>() / 2.0
}

/// Whether no point of one closed line is further than that from the other.
fn within(a: &[Point], b: &[Point], by: f64) -> bool {
    a.iter()
        .all(|p| (0..b.len()).any(|i| trace::off(*p, b[i], b[(i + 1) % b.len()]) < by))
}

/// How near each point of a closed line is to the rest of it, but for what is
/// next to it.
fn widths(line: &[Point]) -> Vec<f64> {
    let n = line.len();
    let mut gone = vec![0.0];
    for i in 0..n {
        gone.push(gone[i] + far(line[i], line[(i + 1) % n]));
    }
    let width = |i: usize| {
        let mut least = f64::INFINITY;
        for j in 0..n {
            let along = |k: usize| {
                let by = (gone[i] - gone[k]).abs();
                by.min(gone[n] - by)
            };
            let by = trace::off(line[i], line[j], line[(j + 1) % n]);
            // Round a corner it is near itself, and as near as it is far on.
            if by < least && along(j).min(along(j + 1)) > by * 20.0 + 0.05 {
                least = by;
            }
        }
        least
    };
    (0..n).map(width).collect()
}

/// The outlines at one level.
#[derive(Clone)]
struct Level {
    at: f64,
    loops: Vec<Loop>,
}

/// The way to look at a piece, and how far it goes either way from there.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    pub plane: SketchPlane,
    pub from: f64,
    pub to: f64,
}

impl Side {
    pub fn of(piece: &Piece, plane: SketchPlane) -> Self {
        let normal = plane.x_axis.cross(plane.y_axis);
        let along = |p: &Vec3| (*p - plane.origin).dot(normal);
        let all = piece.points.iter().map(along);
        Self {
            plane,
            from: all.clone().fold(f64::INFINITY, f64::min),
            to: all.fold(f64::NEG_INFINITY, f64::max),
        }
    }

    /// The ways worth looking at a piece from, the best first: square on to
    /// what it has most of that is flat, for its edges are then outlines and
    /// its steps are steps.
    pub fn best(piece: &Piece) -> Vec<Self> {
        let mut flats: Vec<(Vec3, f64)> = Vec::new();
        for t in &piece.triangles {
            let [a, b, c] = t.map(|i| piece.points[i as usize]);
            let normal = (b - a).cross(c - a);
            let area = normal.length() / 2.0;
            if area <= 0.0 {
                continue;
            }
            let normal = normal * (0.5 / area);
            // Both sides of a slab are the same way to look at it.
            let one = |n: &Vec3| n.dot(normal).abs() > 0.999_99;
            match flats.iter_mut().find(|(n, _)| one(n)) {
                Some((_, sum)) => *sum += area,
                None => flats.push((normal, area)),
            }
        }
        flats.sort_by(|a, b| b.1.total_cmp(&a.1));
        let whole: f64 = flats.iter().map(|f| f.1).sum();
        flats.retain(|f| f.1 > whole * 0.02);
        flats.truncate(5);
        // And as it stands, if none of them was that.
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            if flats.iter().all(|(n, _)| n.dot(axis).abs() < 0.999) {
                flats.push((axis, 0.0));
            }
        }
        let center = piece.bounds().center();
        flats
            .into_iter()
            .map(|(normal, _)| {
                let up = if normal.z.abs() < 0.9 {
                    Vec3::Z
                } else {
                    Vec3::Y
                };
                let x_axis = up.cross(normal);
                let x_axis = x_axis * (1.0 / x_axis.length());
                let plane = SketchPlane {
                    origin: center,
                    x_axis,
                    y_axis: normal.cross(x_axis),
                };
                Self::of(piece, plane)
            })
            .collect()
    }

    pub fn at(&self, level: f64) -> SketchPlane {
        let normal = self.plane.x_axis.cross(self.plane.y_axis);
        SketchPlane {
            origin: self.plane.origin + normal * level,
            ..self.plane
        }
    }

    fn level(&self, piece: &Piece, at: f64, near: f64) -> Level {
        let mut loops = piece.section(&self.at(at));
        // What is smaller than this is a crack in the model.
        loops.retain(|l| l.len() > 2 && area(l).abs() > near * near * 16.0);
        Level { at, loops }
    }

    /// Whether an outline is another a little further on, and no step is
    /// between.
    fn goes_on(&self, last: &[Point], line: &[Point]) -> bool {
        let (was, is) = (area(last), area(line));
        let step = (self.to - self.from) * 0.02;
        was * is > 0.0
            && (was - is).abs() < was.abs().max(is.abs()) * 0.12
            && within(last, line, step)
            && within(line, last, step)
    }

    /// Which of the outlines of the next level is each of this one's.
    fn matched(&self, a: &Level, b: &Level) -> Vec<Option<usize>> {
        let mut left: Vec<usize> = (0..b.loops.len()).collect();
        a.loops
            .iter()
            .map(|l| {
                let i = left.iter().position(|j| self.goes_on(l, &b.loops[*j]))?;
                Some(left.remove(i))
            })
            .collect()
    }

    /// The levels between two that are not the same, closer and closer: what
    /// changes little by little then does, and what is a step is one between
    /// two that are all but the same place.
    fn finer(
        &self,
        piece: &Piece,
        a: &Level,
        b: &Level,
        deep: u32,
        near: f64,
        out: &mut Vec<Level>,
    ) {
        let same = a.loops.len() == b.loops.len();
        if deep == 0 || same && self.matched(a, b).iter().all(Option::is_some) {
            return;
        }
        let half = self.level(piece, f64::midpoint(a.at, b.at), near);
        self.finer(piece, a, &half, deep - 1, near, out);
        out.push(half.clone());
        self.finer(piece, &half, b, deep - 1, near, out);
    }

    /// What makes the piece, from one side to the other: a run of outlines for
    /// each solid of it, and one the other way round for each hollow.
    ///
    /// `meet` is one of [`MEET`].
    pub fn runs(&self, piece: &Piece, near: f64, meet: f64) -> Vec<Outlines> {
        let (middle, half) = (
            f64::midpoint(self.from, self.to),
            (self.to - self.from) / 2.0,
        );
        // Closer together near both sides, where edges are round. The very
        // side has no inside to cut through.
        let mut levels: Vec<Level> = Vec::new();
        for i in 0..=LEVELS {
            let turn = core::f64::consts::PI * i as f64 / LEVELS as f64;
            let at = middle - (half - near / 4.0) * turn.cos();
            let here = self.level(piece, at, near);
            if let Some(last) = levels.last().cloned() {
                self.finer(piece, &last, &here, FINER, near, &mut levels);
            }
            levels.push(here);
        }
        let mut done: Vec<Run> = Vec::new();
        let mut open: Vec<Run> = Vec::new();
        for (i, level) in levels.iter().enumerate() {
            // Where there is a step, one ends and another begins at one place.
            let step = |i: usize| f64::midpoint(levels[i - 1].at, levels[i].at);
            let next = if i == 0 {
                Vec::new()
            } else {
                self.matched(&levels[i - 1], level)
            };
            let mut now: Vec<Option<Run>> = vec![None; level.loops.len()];
            for (mut run, to) in open.into_iter().zip(next) {
                match to {
                    Some(to) => {
                        run.push((level.at, level.loops[to].clone()));
                        now[to] = Some(run);
                    }
                    None => {
                        if let Some(last) = run.last_mut() {
                            last.0 = step(i);
                        }
                        done.push(run);
                    }
                }
            }
            let begin = |(k, run): (usize, Option<Run>)| {
                let at = if i == 0 { level.at } else { step(i) };
                run.unwrap_or_else(|| vec![(at, level.loops[k].clone())])
            };
            open = now.into_iter().enumerate().map(begin).collect();
        }
        done.extend(open);
        // What is left of an edge is as thin as this.
        let thin = near / 4.0;
        done.retain(|run| run.len() > 1 && run[run.len() - 1].0 - run[0].0 > thin);
        let size = |run: &Run| {
            let slabs = run.windows(2);
            let sum = slabs.map(|w| (w[1].0 - w[0].0) * (area(&w[0].1) + area(&w[1].1)));
            sum.sum::<f64>() / 2.0
        };
        done.retain(|run| size(run).abs() > near * (self.to - self.from).powi(2) * 0.01);
        // Steps that are all but at one level are, for that is what the solids on
        // either side of it go by.
        let mut heights: Vec<f64> = done
            .iter()
            .flat_map(|r| [r[0].0, r[r.len() - 1].0])
            .collect();
        heights.sort_by(f64::total_cmp);
        heights.dedup_by(|b, a| *b - *a < thin);
        for run in &mut done {
            for i in [0, run.len() - 1] {
                let at = |h: &&f64| (0.0..thin).contains(&(run[i].0 - **h));
                run[i].0 = heights.iter().find(at).copied().unwrap_or(run[i].0);
            }
            let (from, to) = (run[0].0, run[run.len() - 1].0);
            let last = run.len() - 1;
            let mut i = 0;
            run.retain(|(h, _)| {
                i += 1;
                i == 1 || i == last + 1 || (*h > from + 1.0e-4 && *h < to - 1.0e-4)
            });
            self.opened(piece, run, near);
        }
        done.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
        let drawn = glued::drawn(&done, near, meet);
        let run = |(run, drawn): (&Run, &Vec<Drawn>)| {
            let one = |i: usize| (drawn[i].profile(), self.at(run[i].0));
            kept(run, drawn, near).into_iter().map(one).collect()
        };
        done.iter().zip(&drawn).map(run).collect()
    }

    /// Where a slot has no width yet at the end of a run, both sides of it are
    /// one line and nothing says which is which: there, and only there, it is
    /// what it is a hair further in.
    fn opened(&self, piece: &Piece, run: &mut Run, near: f64) {
        let least = near * 0.15;
        for (end, way) in [(0, 1.0), (run.len() - 1, -1.0)] {
            let line = trace::dense(&run[end].1);
            let narrow: Vec<bool> = widths(&line).into_iter().map(|w| w < least).collect();
            if !narrow.contains(&true) {
                continue;
            }
            let mut wide = None;
            let mut by = near * 1.0e-3;
            while by < near * 4.0 {
                let further = self.level(piece, run[end].0 + way * by, near);
                let goes_on = |l: &Loop| self.goes_on(&line, l);
                wide = further.loops.into_iter().find(goes_on).or(wide);
                let open = |l: &Loop| widths(l).into_iter().all(|w| w >= least);
                if wide.as_ref().is_some_and(open) {
                    break;
                }
                by *= 2.0;
            }
            if let Some(wide) = wide {
                let there = glued::partners(&line, &wide);
                run[end].1 = (0..line.len())
                    .map(|i| if narrow[i] { there[i] } else { line[i] })
                    .collect();
            }
        }
    }
}

/// Which outlines of a run are kept: not those a solid through the others goes by
/// anyway.
fn kept(run: &[(f64, Loop)], drawn: &[Drawn], near: f64) -> Vec<usize> {
    let last = run.len() - 1;
    let mut keep = vec![0, last];
    let mut sure = vec![false; run.len()];
    loop {
        let curve = Between::new(run, drawn, &keep);
        // The worst of each stretch, for one more there changes the next
        // ones and hardly any further.
        let mut more = Vec::new();
        for w in keep.windows(2) {
            let off = |i: usize| (curve.off(&run[i], &drawn[i], near / 2.0), i);
            let worst = (w[0] + 1..w[1])
                .filter(|i| !sure[*i])
                .map(off)
                .max_by(|a, b| a.0.total_cmp(&b.0));
            more.extend(worst.filter(|(by, _)| *by > near).map(|(_, i)| i));
        }
        if more.is_empty() {
            break;
        }
        for i in more {
            sure[i] = true;
            keep.push(i);
        }
        keep.sort_unstable();
    }
    keep
}

/// What a kernel has between the outlines it is given: from each point to its
/// partner in the next, a cubic that goes no further than either.
struct Between<'a> {
    /// How far along each is, and at what height.
    at: Vec<f64>,
    heights: Vec<f64>,
    rising: Vec<f64>,
    lines: Vec<&'a [Point]>,
    slopes: Vec<Vec<Point>>,
}

/// The slope at each value: none where it turns back, and between what it is on
/// either side where it does not.
fn gentle(at: &[f64], values: &[f64]) -> Vec<f64> {
    let n = at.len();
    let step = |i: usize| at[i + 1] - at[i];
    let rise = |i: usize| (values[i + 1] - values[i]) / step(i);
    if n == 2 {
        return vec![rise(0); 2];
    }
    let mut slopes = vec![0.0; n];
    for (i, slope) in slopes.iter_mut().enumerate().take(n - 1).skip(1) {
        let (before, after) = (rise(i - 1), rise(i));
        if before * after > 0.0 {
            let (a, b) = (2.0 * step(i) + step(i - 1), step(i) + 2.0 * step(i - 1));
            *slope = (a + b) / (a / before + b / after);
        }
    }
    let end = |near: f64, far: f64, h: f64, further: f64| {
        let slope = ((2.0 * h + further) * near - h * far) / (h + further);
        if slope * near <= 0.0 {
            0.0
        } else if near * far <= 0.0 && slope.abs() > 3.0 * near.abs() {
            3.0 * near
        } else {
            slope
        }
    };
    slopes[0] = end(rise(0), rise(1), step(0), step(1));
    slopes[n - 1] = end(rise(n - 2), rise(n - 3), step(n - 2), step(n - 3));
    slopes
}

fn cubic(h: f64, t: f64, (a, b): (f64, f64), (p, q): (f64, f64)) -> f64 {
    let l = 1.0 - t;
    a * l * l * (1.0 + 2.0 * t) + b * t * t * (3.0 - 2.0 * t) + h * t * l * (p * l - q * t)
}

impl<'a> Between<'a> {
    fn new(run: &[(f64, Loop)], drawn: &'a [Drawn], keep: &[usize]) -> Self {
        let heights: Vec<f64> = keep.iter().map(|i| run[*i].0).collect();
        let lines: Vec<&[Point]> = keep.iter().map(|i| &drawn[*i].points[..]).collect();
        let across = lines[0].len();
        let mut at = vec![0.0];
        for i in 1..keep.len() {
            let up = heights[i] - heights[i - 1];
            let pairs = lines[i].iter().zip(lines[i - 1]);
            let gone: f64 = pairs.map(|(p, q)| far(*p, *q).hypot(up)).sum();
            at.push(at[i - 1] + gone / across as f64);
        }
        let slopes = (0..across)
            .map(|k| {
                let of = |axis: fn(&Point) -> f64| {
                    let values: Vec<f64> = lines.iter().map(|l| axis(&l[k])).collect();
                    gentle(&at, &values)
                };
                of(|p| p.0).into_iter().zip(of(|p| p.1)).collect()
            })
            .collect();
        Self {
            rising: gentle(&at, &heights),
            at,
            heights,
            lines,
            slopes,
        }
    }

    /// How far what is there at that height is from the outline: from its line,
    /// along which they may slide, but for a corner, which has one place.
    /// Nearer than `enough` is not told from nearer still.
    fn off(&self, (height, there): &(f64, Loop), line: &Drawn, enough: f64) -> f64 {
        let i = self.heights.partition_point(|h| h <= height) - 1;
        let h = self.at[i + 1] - self.at[i];
        let ends = (self.heights[i], self.heights[i + 1]);
        let rising = (self.rising[i], self.rising[i + 1]);
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..30 {
            let middle = f64::midpoint(low, high);
            if cubic(h, middle, ends, rising) < *height {
                low = middle;
            } else {
                high = middle;
            }
        }
        let n = line.points.len();
        let mut at = 0;
        let off = |k: usize| {
            let mut nearest = at;
            let (a, b) = (self.lines[i][k], self.lines[i + 1][k]);
            let (s, t) = (self.slopes[k][i], self.slopes[k][i + 1]);
            let here = (
                cubic(h, low, (a.0, b.0), (s.0, t.0)),
                cubic(h, low, (a.1, b.1), (s.1, t.1)),
            );
            let p = line.points[k];
            let whole = far(p, here);
            let turns = || {
                let (a, b) = (line.points[(k + n - 1) % n], line.points[(k + 1) % n]);
                let (u, v) = ((p.0 - a.0, p.1 - a.1), (b.0 - p.0, b.1 - p.1));
                u.0 * v.0 + u.1 * v.1 < CORNER * far(p, a) * far(p, b)
            };
            if line.along[k] == 0.0 && turns() {
                return whole;
            }
            // From where the last one was, either way: that is where it is.
            let m = there.len();
            let mut least = whole;
            for by in 0..m {
                let j = if by % 2 == 0 {
                    (at + by / 2) % m
                } else {
                    (at + m - by.div_ceil(2)) % m
                };
                let off = trace::off(here, there[j], there[(j + 1) % m]);
                if off < least {
                    (least, nearest) = (off, j);
                }
                if least < enough {
                    break;
                }
            }
            at = nearest;
            least
        };
        (0..n).map(off).fold(0.0, f64::max)
    }
}
