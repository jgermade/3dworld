//! Where a point of a sketch goes.
//!
//! On a point there is: a corner, a middle, a centre, or where two lines cross.
//! Away from those, on the lines that everything in sight throws across the plane:
//! its sides, which go on for ever here, and the axes it is the same on both
//! sides of. Two of those at once are a point as well. And otherwise a whole step.

use super::{REACH, Sketching, round_up};
use crate::editor::Editor;
use w3d_core::kernel::{Aabb, GeometryKernel, Mat4, Vec3};
use w3d_core::{Edge, NodeId, Outline, edge};

type Flat = (f64, f64);

/// How near a line it is put on it, in pixels. Less than a point, because there
/// is always some line.
const LEVEL: f64 = 6.0;
/// How many of the parts round about throw lines: of a figure, all of them would
/// be one everywhere.
const NEARBY: usize = 3;

/// What else can be seen from the plane, as it is when a sketch is begun.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Around {
    near: f64,
    points: Vec<Flat>,
    edges: Vec<Edge>,
    /// How far each thing reaches, seen from in front.
    boxes: Vec<[Flat; 2]>,
    /// Where the two halves of the document meet.
    middle: Option<Edge>,
}

/// A line that is put on, and what it comes from.
#[derive(Clone, Copy, Debug)]
struct Guide {
    edge: Edge,
    span: [Flat; 2],
}

/// What is known of the point that is put somewhere.
#[derive(Clone, Debug, Default)]
pub(super) struct Putting {
    /// The outline it is of, which is not put on itself.
    pub not: Option<usize>,
    /// Other points of that, which are not.
    pub others: Vec<Flat>,
    /// What moves with it, from it on, and is put on lines as well.
    pub with: Vec<Flat>,
    /// Where it only goes up and down, or for `false` from side to side.
    pub upright: Option<bool>,
    /// Where it comes from, to go straight from there when that is asked.
    pub from: Option<Flat>,
    /// Straight is then that it goes as far across as up.
    pub square: bool,
}

fn reach(points: impl IntoIterator<Item = Flat>) -> Option<[Flat; 2]> {
    points.into_iter().fold(None, |all, p| {
        let [lo, hi] = all.unwrap_or([p, p]);
        Some([
            (lo.0.min(p.0), lo.1.min(p.1)),
            (hi.0.max(p.0), hi.1.max(p.1)),
        ])
    })
}

fn through(p: Flat) -> [Guide; 2] {
    [true, false].map(|level| Guide {
        edge: Edge::through(p, level),
        span: [p, p],
    })
}

/// The sides of a box, and the two lines through its middle.
fn round(&[lo, hi]: &[Flat; 2]) -> impl Iterator<Item = Guide> {
    let mid = (f64::midpoint(lo.0, hi.0), f64::midpoint(lo.1, hi.1));
    let level = [lo.1, mid.1, hi.1].map(|y| Guide {
        edge: Edge::through((lo.0, y), true),
        span: [(lo.0, y), (hi.0, y)],
    });
    let upright = [lo.0, mid.0, hi.0].map(|x| Guide {
        edge: Edge::through((x, lo.1), false),
        span: [(x, lo.1), (x, hi.1)],
    });
    level.into_iter().chain(upright)
}

fn on(edge: Edge) -> Guide {
    let span = match edge {
        Edge::Line { a, b } => [a, b],
        Edge::Circle { centre, .. } => [centre, centre],
    };
    Guide { edge, span }
}

fn thrown(outline: &Outline) -> Vec<Guide> {
    let edges = outline.edges().into_iter();
    match outline {
        Outline::Rectangle { min, max } => round(&[*min, *max]).collect(),
        Outline::Circle { centre: c, radius } => {
            let all = [(c.0 - radius, c.1 - radius), (c.0 + radius, c.1 + radius)];
            edges.map(on).chain(round(&all)).collect()
        }
        Outline::Lines { corners } | Outline::Open { corners } => edges
            .map(on)
            .chain(corners.iter().copied().flat_map(through))
            .collect(),
    }
}

impl Guide {
    /// From what it comes from to where it is used.
    fn to(&self, p: Flat) -> Option<[Flat; 2]> {
        let Edge::Line { a, b } = self.edge else {
            return None;
        };
        let along = |q: Flat| (q.0 - a.0) * (b.0 - a.0) + (q.1 - a.1) * (b.1 - a.1);
        let all = [self.span[0], self.span[1], p];
        let first = all
            .into_iter()
            .min_by(|a, b| along(*a).total_cmp(&along(*b)))?;
        let last = all
            .into_iter()
            .max_by(|a, b| along(*a).total_cmp(&along(*b)))?;
        Some([first, last])
    }
}

impl Sketching {
    fn edges(&self, not: Option<usize>) -> Vec<Edge> {
        let drawn = self.outlines.iter().enumerate();
        let drawn = drawn.filter(|(i, _)| Some(*i) != not);
        let line = self.corners.windows(2);
        drawn
            .flat_map(|(_, o)| o.edges())
            .chain(line.map(|w| Edge::Line { a: w[0], b: w[1] }))
            .collect()
    }

    /// Where what is drawn crosses itself and what is round about.
    pub(super) fn crossings(&self, not: Option<usize>) -> Vec<Flat> {
        let (own, near) = (self.edges(not), self.around.near);
        let mut out = edge::crossings(&own, near);
        for e in &own {
            out.extend(self.around.edges.iter().flat_map(|o| e.crosses(o, near)));
        }
        // A corner is where its two sides meet, and is there already.
        let known = self.corners_there(not);
        out.retain(|p| {
            let same = |q: &Flat| (q.0 - p.0).hypot(q.1 - p.1) <= near;
            !known.iter().any(same)
        });
        out
    }

    fn corners_there(&self, not: Option<usize>) -> Vec<Flat> {
        let drawn = self.outlines.iter().enumerate();
        drawn
            .filter(|(i, _)| Some(*i) != not)
            .flat_map(|(_, o)| o.anchors())
            .map(|(p, _)| p)
            .chain(self.corners.iter().copied())
            .chain(self.around.points.iter().copied())
            .collect()
    }

    /// What a new point is put on, but for those of the outline `not`.
    fn points(&self, not: Option<usize>) -> Vec<Flat> {
        let mut out = self.corners_there(not);
        out.extend(self.crossings(not));
        out
    }

    /// The lines that a point near `p` is put on.
    fn guides(&self, p: Flat, what: &Putting) -> Vec<Guide> {
        let drawn = self.outlines.iter().enumerate();
        let drawn = drawn.filter(|(i, _)| Some(*i) != what.not);
        let mut out: Vec<Guide> = drawn.flat_map(|(_, o)| thrown(o)).collect();
        let corners = self.corners.iter().chain(&what.others);
        out.extend(corners.copied().flat_map(through));
        let line = self.corners.windows(2);
        out.extend(line.map(|w| on(Edge::Line { a: w[0], b: w[1] })));
        out.extend(self.around.edges.iter().copied().map(on));
        let off = |[lo, hi]: &[Flat; 2]| {
            let apart = |lo: f64, hi: f64, v: f64| (lo - v).max(v - hi).max(0.0);
            apart(lo.0, hi.0, p.0).hypot(apart(lo.1, hi.1, p.1))
        };
        let mut boxes: Vec<_> = self.around.boxes.iter().map(|b| (off(b), b)).collect();
        boxes.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(boxes.iter().take(NEARBY).flat_map(|(_, b)| round(b)));
        out.extend(through((0.0, 0.0)));
        out.extend(self.around.middle.map(on));
        out
    }
}

impl<K: GeometryKernel> Editor<K> {
    /// What can be seen from a plane, but the sketch `not`.
    pub(super) fn around(&mut self, back: &Mat4, place: &Mat4, not: Option<NodeId>) -> Around {
        let near = self.doc.near();
        let flat = |p: Vec3| {
            let p = back.transform_point(p);
            (p.z.abs() <= near, (p.x, p.y))
        };
        let mut out = Around {
            near,
            // Where x is nothing, which is a line unless the plane is that.
            middle: {
                let (x, y) = (
                    place.transform_vector(Vec3::X).x,
                    place.transform_vector(Vec3::Y).x,
                );
                let steep = x * x + y * y;
                let by = -place.transform_point(Vec3::ZERO).x / steep;
                let a = (x * by, y * by);
                (steep > 0.1).then_some(Edge::Line {
                    a,
                    b: (a.0 - y, a.1 + x),
                })
            },
            ..Around::default()
        };
        let drawings = self.seen_drawings();
        let parts = self.seen();
        let all = parts.iter().chain(&drawings).copied();
        for id in all.filter(|id| Some(*id) != not) {
            let points = self.points_of(id);
            let points = points.iter().map(|p| flat(p.at));
            out.points.extend(points.filter(|p| p.0).map(|p| p.1));
        }
        for &id in &parts {
            let Ok((edges, all)) = self.doc.seen_from(id, back) else {
                continue;
            };
            out.edges.extend(edges);
            if !all.is_empty() {
                let Aabb { min, max } = all;
                out.boxes.push([(min.x, min.y), (max.x, max.y)]);
            }
        }
        for id in drawings.into_iter().filter(|id| Some(*id) != not) {
            let Some(drawing) = self.drawing(id) else {
                continue;
            };
            for (outline, line) in drawing.outlines.iter().zip(drawing.lines()) {
                let line: Vec<(bool, Flat)> = line.into_iter().map(flat).collect();
                out.boxes.extend(reach(line.iter().map(|p| p.1)));
                if !line.iter().all(|p| p.0) {
                    continue;
                }
                if let Outline::Circle { centre, .. } = outline {
                    let centre = flat(drawing.at(*centre)).1;
                    let rim = line[0].1;
                    out.edges.push(Edge::Circle {
                        centre,
                        radius: (rim.0 - centre.0).hypot(rim.1 - centre.1),
                    });
                } else {
                    let sides = line.windows(2);
                    out.edges.extend(sides.map(|w| Edge::Line {
                        a: w[0].1,
                        b: w[1].1,
                    }));
                }
            }
        }
        let crossings = edge::crossings(&out.edges, near);
        let known = |p: &Flat| {
            let same = |q: &Flat| (q.0 - p.0).hypot(q.1 - p.1) <= near;
            out.points.iter().any(same)
        };
        let new: Vec<Flat> = crossings.into_iter().filter(|p| !known(p)).collect();
        out.points.extend(new);
        out
    }

    /// The nearest whole step to a place on a line, along it.
    fn along(&self, edge: &Edge, p: Flat, level: f64, fine: bool) -> Flat {
        let Edge::Line { a, b } = *edge else {
            return p;
        };
        let whole = self.stepped(p, level, fine);
        if edge.is_level() {
            return (whole.0, a.1);
        }
        if edge.is_upright() {
            return (a.0, whole.1);
        }
        let Some(place) = self.sketching.as_ref().and_then(|s| s.place) else {
            return p;
        };
        let step = self.step(place.transform_point(Vec3::new(p.0, p.1, level)), fine);
        let (x, y) = (b.0 - a.0, b.1 - a.1);
        // Half way between the axes it is the sides that are read.
        let one = if x.abs() == y.abs() {
            x.abs()
        } else {
            x.hypot(y)
        };
        let far = ((p.0 - a.0) * x + (p.1 - a.1) * y) / (x * x + y * y) * one;
        let t = (far / step).round() * step / one;
        (a.0 + x * t, a.1 + y * t)
    }

    /// Where a point of an outline goes.
    pub(super) fn put(&mut self, p: Flat, level: f64, what: &Putting) -> Flat {
        let fine = !self.catches();
        let straight = what.from.filter(|_| self.goes_straight());
        let mut to = self.stepped(p, level, fine);
        let (mut caught, mut lines) = (None, Vec::new());
        if let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) {
            let seen = |(x, y): Flat| {
                let at = place.transform_point(Vec3::new(x, y, level));
                Some(self.seen_at(at)?.0)
            };
            let apart = |a: Flat, b: Flat| {
                let (a, b) = (seen(a)?, seen(b)?);
                Some((a.0 - b.0).hypot(a.1 - b.1))
            };
            let near = s.around.near;
            if let Some(from) = straight {
                let (x, y) = (p.0 - from.0, p.1 - from.1);
                let edge = if what.square {
                    let to = (from.0 + 1.0_f64.copysign(x), from.1 + 1.0_f64.copysign(y));
                    Edge::Line { a: from, b: to }
                } else {
                    Edge::through(from, x.abs() >= y.abs())
                };
                let q = edge.nearest(p).unwrap_or(p);
                let guides = s.guides(q, what).into_iter().filter(|_| !fine);
                let crossed = guides
                    .flat_map(|g| edge.meets(&g.edge, near).into_iter().map(move |m| (m, g)))
                    .filter_map(|(m, g)| Some((apart(m, q)?, m, g)))
                    .filter(|(far, ..)| *far <= LEVEL)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                to = crossed.map_or_else(|| self.along(&edge, q, level, fine), |c| c.1);
                caught = crossed.map(|c| c.1);
                let span = [from, from];
                lines.extend(Guide { edge, span }.to(to));
                lines.extend(crossed.and_then(|(_, m, g)| g.to(m)));
            } else if !fine {
                let points = s.points(what.not).into_iter();
                caught = points
                    .filter_map(|q| Some((apart(p, q)?, q)))
                    .filter(|(far, _)| *far <= REACH)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, q)| q);
                if let Some(q) = caught {
                    to = q;
                } else {
                    // A line that is for what goes with it is that much aside.
                    let guides = s.guides(p, what).into_iter();
                    let guides = guides.filter(|g| match what.upright {
                        Some(true) => g.edge.is_level(),
                        Some(false) => g.edge.is_upright(),
                        None => true,
                    });
                    let mut by: Vec<(f64, Edge, Guide, Flat)> = guides
                        .flat_map(|g| {
                            let flat = g.edge.is_level() || g.edge.is_upright();
                            let with = what.with.iter().copied().filter(move |_| flat);
                            let all = [(0.0, 0.0)].into_iter().chain(with);
                            all.map(move |w| (g.edge.moved((-w.0, -w.1)), g, w))
                        })
                        .filter_map(|(edge, g, w)| Some((apart(p, edge.nearest(p)?)?, edge, g, w)))
                        .filter(|(far, ..)| *far <= LEVEL)
                        .collect();
                    by.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let pairs = by.iter().enumerate();
                    let both = pairs
                        .flat_map(|(i, a)| by[i + 1..].iter().map(move |b| (a, b)))
                        .flat_map(|(a, b)| {
                            let at = a.1.meets(&b.1, near).into_iter();
                            at.map(move |m| (m, a, b))
                        })
                        .filter_map(|(m, a, b)| Some((apart(p, m)?, m, [a, b])))
                        .filter(|(far, ..)| *far <= REACH)
                        .min_by(|a, b| a.0.total_cmp(&b.0));
                    let used = if let Some((_, m, used)) = both {
                        to = m;
                        caught = what.with.is_empty().then_some(m);
                        used.to_vec()
                    } else if let Some(one) = by.first() {
                        let on = one.1.nearest(p).unwrap_or(p);
                        to = self.along(&one.1, on, level, fine);
                        vec![one]
                    } else {
                        Vec::new()
                    };
                    for (_, _, g, w) in used {
                        lines.extend(g.to((to.0 + w.0, to.1 + w.1)));
                    }
                }
            }
        }
        if let Some(s) = &mut self.sketching {
            s.caught = caught;
            s.lines = lines;
        }
        to
    }

    /// How large a circle about `centre` is that goes to `p`: through a point
    /// there is, touching a line or another circle, or whole steps.
    pub(super) fn put_round(
        &mut self,
        centre: Flat,
        p: Flat,
        level: f64,
        not: Option<usize>,
    ) -> f64 {
        let fine = !self.catches();
        let long = |q: Flat| (q.0 - centre.0).hypot(q.1 - centre.1);
        let far = long(p);
        let mut to = self.stepped((far, 0.0), level, fine).0;
        let (mut caught, mut lines) = (None, Vec::new());
        if let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?)))
            && !fine
        {
            let pixel = self.pixel(place.transform_point(Vec3::new(p.0, p.1, level)));
            let points = s.points(not).into_iter();
            let point = points
                .map(|q| ((q.0 - p.0).hypot(q.1 - p.1), q))
                .filter(|(off, q)| *off <= REACH * pixel && long(*q) > 0.0)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, q)) = point {
                (to, caught) = (long(q), Some(q));
            } else {
                let what = Putting {
                    not,
                    ..Putting::default()
                };
                let guides = s.guides(p, &what).into_iter();
                let touch = guides
                    .flat_map(|g| {
                        // The near side of a circle, and the far one.
                        let near = g.edge.nearest(centre);
                        let far = match g.edge {
                            Edge::Circle { centre: c, .. } => {
                                near.map(|n| (2.0 * c.0 - n.0, 2.0 * c.1 - n.1))
                            }
                            Edge::Line { .. } => None,
                        };
                        near.into_iter().chain(far).map(move |t| (t, g))
                    })
                    .map(|(t, g)| ((long(t) - far).abs(), t, g))
                    .filter(|(off, t, _)| *off <= LEVEL * pixel && long(*t) > LEVEL * pixel)
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, t, g)) = touch {
                    (to, caught) = (long(t), Some(t));
                    lines.extend(g.to(t));
                }
            }
        }
        if let Some(s) = &mut self.sketching {
            s.caught = caught;
            s.lines = lines;
        }
        to
    }

    /// The point that what is drawn is put on.
    pub fn sketch_caught(&self) -> Option<Vec3> {
        let s = self.sketching.as_ref()?;
        let (x, y) = s.caught?;
        Some(s.place?.transform_point(Vec3::new(x, y, s.level())))
    }

    /// The lines that what is drawn is put on, each from what throws it.
    pub fn sketch_guides(&self) -> Vec<[Vec3; 2]> {
        let Some((s, place)) = self.sketching.as_ref().and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let at = |(x, y): Flat| place.transform_point(Vec3::new(x, y, s.level()));
        s.lines.iter().map(|line| line.map(at)).collect()
    }

    /// Where what is drawn crosses, to be seen before anything is put there.
    pub fn sketch_crossings(&self) -> Vec<Vec3> {
        let drawn = self.sketching.as_ref().filter(|s| !s.pulled);
        let Some((s, place)) = drawn.and_then(|s| Some((s, s.place?))) else {
            return Vec::new();
        };
        let at = |(x, y): Flat| place.transform_point(Vec3::new(x, y, 0.0));
        s.crossings(None).into_iter().map(at).collect()
    }

    fn step(&self, at: Vec3, fine: bool) -> f64 {
        let step = round_up(self.pixel(at) * super::STEP);
        if fine { step / 10.0 } else { step }
    }

    pub(super) fn stepped(&self, (x, y): Flat, level: f64, fine: bool) -> Flat {
        let Some(place) = self.sketching.as_ref().and_then(|s| s.place) else {
            return (x, y);
        };
        let step = self.step(place.transform_point(Vec3::new(x, y, level)), fine);
        ((x / step).round() * step, (y / step).round() * step)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Ground, Tool};
    use super::*;
    use crate::editor::{Button, Command, Input};
    use w3d_kernel_truck::TruckKernel;

    type Bench = Editor<TruckKernel>;

    fn floor() -> Bench {
        let mut e = Editor::new(TruckKernel::default());
        e.set_viewport(1200, 900);
        e.run(Command::SketchOn(Ground::Floor));
        e
    }

    fn hold(e: &mut Bench, shift: bool, ctrl: bool) {
        e.input(Input::ModifiersChanged {
            additive: shift,
            ctrl,
            alt: false,
        });
    }

    fn goes(e: &mut Bench, (x, y): Flat) {
        let (x, y) = e.seen_at(Vec3::new(x, y, 0.0)).unwrap().0;
        e.input(Input::Move { x, y });
    }

    fn down(e: &mut Bench, at: Flat) {
        goes(e, at);
        let (x, y) = e.seen_at(Vec3::new(at.0, at.1, 0.0)).unwrap().0;
        e.input(Input::Down {
            x,
            y,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt: false,
        });
    }

    fn up(e: &mut Bench) {
        e.input(Input::Up {
            button: Button::Left,
        });
    }

    fn draw(e: &mut Bench, tool: Tool, from: Flat, to: Flat) {
        e.run(Command::SetSketchTool(tool));
        down(e, from);
        goes(
            e,
            (f64::midpoint(from.0, to.0), f64::midpoint(from.1, to.1)),
        );
        goes(e, to);
        up(e);
    }

    fn lines(e: &mut Bench, corners: &[Flat]) {
        e.run(Command::SetSketchTool(Tool::Line));
        for &(x, y) in corners {
            e.run(Command::AddSketchPoint(x, y));
        }
        e.run(Command::SetSketchTool(Tool::Rectangle));
    }

    fn last(e: &Bench) -> Outline {
        e.sketching().unwrap().outlines().last().unwrap().clone()
    }

    fn corner(e: &Bench) -> Flat {
        let Outline::Rectangle { max, .. } = last(e) else {
            panic!("{:?}", last(e));
        };
        max
    }

    fn round(e: &Bench) -> (Flat, f64) {
        let Outline::Circle { centre, radius } = last(e) else {
            panic!("{:?}", last(e));
        };
        (centre, radius)
    }

    fn close(a: Flat, b: Flat) {
        assert!((a.0 - b.0).hypot(a.1 - b.1) < 1.0e-9, "{a:?} and not {b:?}");
    }

    #[test]
    fn where_two_lines_cross_is_a_point_to_draw_from_and_stays_one() {
        let mut e = floor();
        lines(&mut e, &[(0.0, 0.0), (7.0, 3.0)]);
        lines(&mut e, &[(0.0, 4.0), (7.0, 0.0)]);
        let at = (4.0, 12.0 / 7.0);
        assert_eq!(e.sketch_crossings().len(), 1);
        draw(&mut e, Tool::Circle, (4.3, 1.5), (4.0, 3.6));
        close(round(&e).0, at);
        // And the circle crosses both of them twice.
        assert_eq!(e.sketch_crossings().len(), 4, "its middle is the first");
        e.run(Command::Undo);
        e.run(Command::FinishSketch);
        let id = e.document().nodes().next().unwrap().0;
        let points = e.points_of(id);
        let crossing = points.iter().find(|p| p.spot == w3d_core::Spot::Crossing);
        let p = crossing.expect("a point in the view too").at;
        close((p.x, p.y), at);
    }

    #[test]
    fn what_is_drawn_is_level_with_what_there_is_and_ctrl_lets_it_be() {
        let mut e = floor();
        draw(&mut e, Tool::Rectangle, (1.0, 1.0), (10.0, 6.0));
        down(&mut e, (13.0, -9.0));
        goes(&mut e, (15.0, 0.0));
        goes(&mut e, (17.0, 6.3));
        assert_eq!(corner(&e), (17.0, 6.0));
        let [from, to] = e.sketch_guides()[0];
        assert_eq!((from.x, from.y, to.x, to.y), (1.0, 6.0, 17.0, 6.0));
        // With the key it is where the pointer is, and at once.
        hold(&mut e, false, true);
        let free = corner(&e);
        assert!((free.1 - 6.3).abs() < 0.06, "{free:?}");
        assert!(e.sketch_guides().is_empty());
        hold(&mut e, false, false);
        assert_eq!(corner(&e), (17.0, 6.0));
        up(&mut e);
        // Where it is off the key is for the other way round.
        e.run(Command::ToggleSnap);
        down(&mut e, (-9.0, -9.0));
        goes(&mut e, (-5.0, -3.0));
        goes(&mut e, (-3.3, 6.3));
        assert!((corner(&e).1 - 6.3).abs() < 0.06);
        hold(&mut e, false, true);
        assert_eq!(corner(&e).1, 6.0);
    }

    #[test]
    fn two_lines_at_once_are_a_point_and_a_circle_touches_one() {
        let mut e = floor();
        draw(&mut e, Tool::Rectangle, (1.0, 1.0), (4.0, 6.0));
        draw(&mut e, Tool::Rectangle, (9.0, -8.0), (12.3, -4.0));
        let right = corner(&e).0;
        // Over the one, and level with the other.
        draw(
            &mut e,
            Tool::Circle,
            (right + 0.25, 5.8),
            (right + 3.0, 5.8),
        );
        close(round(&e).0, (right, 6.0));
        // As large as goes to the side of the first.
        draw(&mut e, Tool::Circle, (8.0, 12.0), (4.2, 12.0));
        close((round(&e).1, 0.0), (4.0, 0.0));
    }

    #[test]
    fn shift_goes_straight_and_makes_a_rectangle_square() {
        let mut e = floor();
        down(&mut e, (2.0, 2.0));
        goes(&mut e, (5.0, 5.0));
        goes(&mut e, (9.0, 7.0));
        hold(&mut e, true, false);
        let (x, y) = corner(&e);
        assert!(x == y && x > 6.0, "{x} {y}");
        hold(&mut e, false, false);
        assert_eq!(corner(&e), (9.0, 7.0));
        up(&mut e);
        // A line goes on from its last corner, and stops level with a side.
        e.run(Command::SetSketchTool(Tool::Line));
        e.run(Command::AddSketchPoint(-12.0, -3.5));
        hold(&mut e, true, false);
        goes(&mut e, (9.2, -5.0));
        let [_, to] = e.sketch_guides()[0];
        assert_eq!((to.x, to.y), (9.0, -3.5));
    }

    #[test]
    fn a_part_over_the_plane_throws_its_sides_and_its_middle_on_it() {
        let mut e = Editor::new(TruckKernel::default());
        e.set_viewport(1200, 900);
        e.run(Command::AddBox);
        e.run(Command::Resize(Vec3::new(7.4, 7.4, 4.0)));
        e.run(Command::MoveTo(Vec3::new(7.0, 7.0, 30.0)));
        e.run(Command::SketchOn(Ground::Floor));
        let side = 7.0 + 3.7;
        draw(&mut e, Tool::Rectangle, (-9.0, -9.0), (side + 0.2, -1.5));
        assert!((corner(&e).0 - side).abs() < 1.0e-5, "{:?}", corner(&e));
        draw(&mut e, Tool::Rectangle, (-9.0, -9.0), (7.2, -3.3));
        assert!((corner(&e).0 - 7.0).abs() < 1.0e-5, "{:?}", corner(&e));
    }

    #[test]
    fn an_outline_that_is_moved_is_level_by_its_sides() {
        let mut e = floor();
        draw(&mut e, Tool::Rectangle, (1.0, 1.0), (4.0, 6.0));
        draw(&mut e, Tool::Rectangle, (9.0, -8.0), (12.3, -4.0));
        e.run(Command::SetSketchTool(Tool::Adjust));
        let Outline::Rectangle { min, max } = last(&e) else {
            panic!("a rectangle");
        };
        let m = (f64::midpoint(min.0, max.0), f64::midpoint(min.1, max.1));
        let half = (max.1 - min.1) * 0.5;
        down(&mut e, m);
        goes(&mut e, (m.0, 1.0));
        goes(&mut e, (m.0 + 0.1, 6.2 - half));
        let (_, top) = corner(&e);
        assert!((top - 6.0).abs() < 1.0e-9, "{top}");
        // Straight up from where it was, when that is asked.
        hold(&mut e, true, false);
        close((corner(&e).0, 0.0), (max.0, 0.0));
    }
}
