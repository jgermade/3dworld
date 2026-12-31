//! Putting one part on another where it was made to go: a ball in its hollow, two
//! pins in theirs, a peg in its hole, and what turns there afterwards.

use std::collections::HashMap;

use w3d_kernel::{GeometryKernel, KernelError, Mat4, Vec3};

use crate::between::{self, Made, On};
use crate::document::{Document, NodeId, Result};
use crate::joint::Joint;
use crate::nest::back;
use crate::reference::{Piece, nearest_on};
use crate::ring::{Kind, Ring, flats, rings};
use crate::round::rounds;

/// Where a part goes on another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub at: Vec3,
    pub radius: f64,
    /// Whether it takes the other, or goes in it.
    pub hollow: bool,
    /// Out of the part it is of, towards what goes on it.
    pub out: Vec3,
    pub hold: Hold,
}

/// How a part is held there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    /// By that much of a whole ball.
    Ball {
        share: f64,
    },
    Pins(Pins),
    /// A peg or a hole for one, that long. Its seat is at the foot of the peg and
    /// at the mouth of the hole.
    Bar {
        long: f64,
        /// Where it has four sides and is not round.
        side: Option<Side>,
    },
}

/// What a bar with four sides is like across.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Side {
    /// To the side that is furthest from the middle.
    pub way: Vec3,
    /// How far the next one is, for that.
    pub thin: f64,
}

impl Side {
    fn is_square(&self) -> bool {
        self.thin > 0.95
    }
}

/// Two studs, or two dimples, at two sides of something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pins {
    /// From one to the other.
    pub axis: Vec3,
    pub apart: f64,
    /// Which way each of them faces.
    pub first: Vec3,
    pub second: Vec3,
    /// How high the studs are, or how deep the dimples.
    pub high: f64,
    /// Inside of a fork: how far it is from between them to the bottom of it, and
    /// how much of it there is past them.
    pub room: f64,
    pub past: f64,
}

impl Pins {
    /// Whether they are on one line, which is one to turn about.
    pub fn in_line(&self) -> bool {
        self.first.dot(self.axis).abs() > IN_LINE
    }

    /// Whether they are inside of a fork, and not on the outside of a bar.
    pub fn is_fork(&self) -> bool {
        self.first.dot(self.axis) > 0.0
    }

    /// How much each of them faces the other.
    fn lean(&self) -> [f64; 2] {
        [self.first.dot(self.axis), -self.second.dot(self.axis)]
    }

    /// The same two, the other way about.
    fn turned_about(&self) -> Self {
        Self {
            axis: -self.axis,
            first: self.second,
            second: self.first,
            ..*self
        }
    }

    /// Whether the studs of one face what the dimples of the other do not.
    fn faces(&self, other: &Self) -> bool {
        let (a, b) = (self.lean(), other.lean());
        (0..2).all(|i| (a[i] + b[i]).abs() < 0.1)
    }
}

/// How one part goes on another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// As they are.
    Straight,
    /// With something between them, that is to be made.
    With(Between),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Between {
    /// A bar that a fork holds by each end.
    Link,
    /// A ring round a peg that fills the hole.
    Sleeve,
    /// A plug for a hole, with a hollow for a ball.
    Cup,
    /// A bar that a fork holds by one end, with a hollow for a ball in the other.
    Arm,
    /// What turns in a fork, with a hole for a peg.
    Rotor,
}

/// How much of a sphere there is of what goes on a ball: less holds nothing.
const HELD: f64 = 0.12;
/// How much there is of a ball that a cup can go round.
const WHOLE: f64 = 0.45;
/// How parallel two pins are: the cosine of 15 degrees.
const IN_LINE: f64 = 0.965;
type Range = core::ops::RangeInclusive<f64>;
/// How much smaller than its hollow a ball is made, and how much larger where
/// it is to be tight.
const FITS: Range = 0.93..=1.075;
/// The same of a stud and its dimple.
const STUD: Range = 0.9..=1.12;
/// The same of a peg and its hole.
const PEG: Range = 0.9..=1.03;
/// And with something soft between them.
const SOFT: Range = 0.64..=0.9;

impl Seat {
    /// The same one after its part went somewhere.
    #[must_use]
    pub fn moved(&self, m: &Mat4) -> Self {
        Self {
            at: m.transform_point(self.at),
            out: m.transform_vector(self.out),
            hold: match self.hold {
                Hold::Pins(p) => Hold::Pins(Pins {
                    axis: m.transform_vector(p.axis),
                    first: m.transform_vector(p.first),
                    second: m.transform_vector(p.second),
                    ..p
                }),
                Hold::Bar { long, side } => Hold::Bar {
                    long,
                    side: side.map(|s| Side {
                        way: m.transform_vector(s.way),
                        ..s
                    }),
                },
                other => other,
            },
            ..*self
        }
    }

    /// What to call it.
    pub fn kind(&self) -> &'static str {
        match (self.hold, self.hollow) {
            (Hold::Ball { .. }, false) => "Ball",
            (Hold::Ball { .. }, true) => "Hollow",
            (Hold::Bar { side: None, .. }, false) => "Peg",
            (Hold::Bar { side: None, .. }, true) => "Hole",
            (Hold::Bar { .. }, false) => "Square peg",
            (Hold::Bar { .. }, true) => "Square hole",
            (Hold::Pins(p), hollow) => match (p.in_line(), p.is_fork(), hollow) {
                (false, _, false) => "Clip studs",
                (false, _, true) => "Clip hollows",
                (true, true, false) => "Inner pins",
                (true, false, true) => "Outer hollows",
                (true, false, false) => "Ball pins",
                (true, true, true) => "Hollow pins",
            },
        }
    }

    /// Whether what turns there, or is held there, is on this.
    pub fn is_taken(&self, there: Vec3) -> bool {
        let to = there - self.at;
        let Hold::Bar { long, .. } = self.hold else {
            return to.length() < self.radius * 0.3;
        };
        // In the hole, or on the peg, and not in what the peg is on.
        let along = to.dot(self.out);
        let on = if self.hollow { -along } else { along };
        (to - self.out * along).length() < self.radius * 0.3
            && (-0.3 * self.radius..long).contains(&on)
    }

    /// How long a peg is, or how deep a hole.
    pub fn long(&self) -> f64 {
        match self.hold {
            Hold::Bar { long, .. } => long,
            _ => 0.0,
        }
    }

    /// Whether one goes on the other, and how.
    pub fn goes(&self, other: &Self) -> Option<How> {
        let (goes_in, takes) = if self.hollow {
            (other, self)
        } else {
            (self, other)
        };
        let size = goes_in.radius / takes.radius;
        let opposite = self.hollow != other.hollow;
        let with = |b| Some(How::With(b));
        match (goes_in.hold, takes.hold) {
            (Hold::Ball { .. }, Hold::Ball { .. }) => {
                (opposite && FITS.contains(&size)).then_some(How::Straight)
            }
            (Hold::Pins(a), Hold::Pins(b)) => {
                let forks = a.in_line() && b.in_line() && a.is_fork() && b.is_fork();
                // Wider than that it holds the sides of something as it is.
                let narrow = |s: &Self, p: Pins| p.apart < s.radius * 3.0;
                if forks {
                    let one = narrow(goes_in, a) && narrow(takes, b) && (0.4..2.5).contains(&size);
                    return one.then_some(How::With(Between::Link));
                }
                let near = (a.apart - b.apart).abs() < goes_in.radius * 0.25;
                let facing =
                    a.in_line() == b.in_line() && (a.faces(&b) || a.faces(&b.turned_about()));
                let one = opposite && STUD.contains(&size) && near && facing;
                one.then_some(How::Straight)
            }
            (
                Hold::Bar { long, side: a },
                Hold::Bar {
                    long: deep,
                    side: b,
                },
            ) => {
                if !opposite || long > deep * 1.35 || a.is_some() != b.is_some() {
                    None
                } else if let (Some(a), Some(b)) = (a, b) {
                    let same = (a.thin - b.thin).abs() < 0.06 && PEG.contains(&size);
                    same.then_some(How::Straight)
                } else if PEG.contains(&size) {
                    Some(How::Straight)
                } else {
                    SOFT.contains(&size).then_some(How::With(Between::Sleeve))
                }
            }
            (Hold::Ball { share }, Hold::Bar { side: None, .. }) if opposite && share > WHOLE => {
                if SOFT.contains(&size) {
                    with(Between::Cup)
                } else {
                    None
                }
            }
            _ => self.soft(other).or_else(|| other.soft(self)),
        }
    }

    /// What a fork with dimples holds that has no dimples.
    fn soft(&self, fork: &Self) -> Option<How> {
        let Hold::Pins(pins) = fork.hold else {
            return None;
        };
        if self.hollow || !fork.hollow || !pins.in_line() || !pins.is_fork() {
            return None;
        }
        let wide = self.radius * 2.0 / pins.apart;
        match self.hold {
            Hold::Ball { share } if share > WHOLE && (0.8..3.0).contains(&wide) => {
                Some(How::With(Between::Arm))
            }
            Hold::Bar { long, side: None } if wide < 0.9 && wide > 0.3 && long > pins.apart => {
                Some(How::With(Between::Rotor))
            }
            _ => None,
        }
    }
}

/// How many flats of a part are looked at for the end of a peg or the floor of a
/// hole.
const FLATS: usize = 60;

/// Every place of a part that another could go on.
pub fn seats(piece: &Piece) -> Vec<Seat> {
    let mut rings = rings(piece);
    let ring = rings.iter().filter_map(|r| match r.kind {
        Kind::Dent => hole(piece, r.at, -r.out, r.radius),
        Kind::Floor => hole(piece, r.at, r.out, r.radius),
        Kind::End => peg(piece, r.at, r.out, r.radius),
        Kind::Stud => None,
    });
    let mut out: Vec<Seat> = Vec::new();
    let flat = flats(piece, FLATS);
    let size = piece.bounds().size();
    let least = size.x.max(size.y).max(size.z) * 0.03;
    let flat = flat.iter().filter_map(|f| {
        let radius = (f.area / core::f64::consts::PI).sqrt();
        if radius < least {
            return None;
        }
        peg(piece, f.at, f.out, radius).or_else(|| hole(piece, f.at, f.out, radius))
    });
    for bar in ring.chain(flat).collect::<Vec<_>>() {
        // A step in a hole, or a chamfer on a peg, is no other.
        let same = |s: &Seat| {
            let to = bar.at - s.at;
            s.hollow == bar.hollow
                && s.out.dot(bar.out) > IN_LINE
                && (to - s.out * to.dot(s.out)).length() < s.radius * 0.25
        };
        match out.iter_mut().find(|s| same(s)) {
            Some(s) if s.long() < bar.long() * 0.8 => *s = bar,
            Some(_) => {}
            None => out.push(bar),
        }
    }
    // The foot of a peg is no stud, and the mouth of a hole no dimple.
    rings.retain(|r| {
        !out.iter().any(|s| {
            let to = r.at - s.at;
            let along = to.dot(s.out);
            let off = (to - s.out * along).length();
            r.out.dot(s.out).abs() > IN_LINE && off < s.radius * 0.5 && along.abs() < s.long()
        })
    });
    out.extend(pinned(piece, &rings));
    // What goes round pins looks like a ball as well, and so does a dimple.
    let pins: Vec<(Vec3, Pins, f64)> = out
        .iter()
        .filter_map(|s| match s.hold {
            Hold::Pins(p) => Some((s.at, p, s.radius)),
            _ => None,
        })
        .collect();
    let lug = |at: Vec3, radius: f64| {
        pins.iter().any(|(mid, p, _)| {
            let to = at - *mid;
            let along = to.dot(p.axis);
            along.abs() < p.apart + radius && (to - p.axis * along).length() < radius * 0.5
        })
    };
    let round = rounds(piece).into_iter().filter(|r| r.share >= HELD);
    let mut balls: Vec<Seat> = Vec::new();
    for r in round.filter(|r| !lug(r.at, r.radius)) {
        let ball = Seat {
            at: r.at,
            radius: r.radius,
            hollow: r.hollow,
            out: if r.hollow {
                r.open
            } else {
                from_its_neck(piece, r.at, r.radius).unwrap_or(-r.open)
            },
            hold: Hold::Ball { share: r.share },
        };
        // Two halves of a ball that is a little wide of round are one.
        let near = |b: &Seat| b.hollow == r.hollow && (b.at - r.at).length() < r.radius * 0.2;
        let share = |s: &Seat| match s.hold {
            Hold::Ball { share } => share,
            _ => 0.0,
        };
        match balls.iter_mut().find(|b| near(b)) {
            Some(b) if share(b) < r.share => *b = ball,
            Some(_) => {}
            None => balls.push(ball),
        }
    }
    out.extend(balls);
    out
}

/// Which way a ball goes out from what it is on: as solid as there is all round it,
/// and not as its triangles say, which a neck may have taken any number of.
fn from_its_neck(piece: &Piece, at: Vec3, radius: f64) -> Option<Vec3> {
    const MANY: usize = 200;
    // Evenly all over it.
    let turn = core::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let ways = (0..MANY).map(|i| {
        let z = 1.0 - (2.0 * i as f64 + 1.0) / MANY as f64;
        let flat = (1.0 - z * z).sqrt();
        let (s, c) = (turn * i as f64).sin_cos();
        Vec3::new(flat * c, flat * s, z)
    });
    let neck = ways.filter(|w| piece.holds(at + *w * (radius * 1.05), 0.0));
    let (many, sum) = neck.fold((0, Vec3::ZERO), |(n, sum), w| (n + 1, sum + w));
    (many > 2).then(|| (-sum).normalize(MANY as f64 * 0.01))?
}

/// The studs and the dimples that are two of a kind and face opposite ways, one
/// to each side of something.
fn pinned(piece: &Piece, rings: &[Ring]) -> Vec<Seat> {
    let pin = |r: &Ring| matches!(r.kind, Kind::Dent | Kind::Stud);
    let mut left: Vec<Ring> = Vec::new();
    for r in rings.iter().filter(|r| pin(r)) {
        let same = |o: &Ring| {
            o.kind == r.kind
                && o.out.dot(r.out) > IN_LINE
                && (o.at - r.at).length() < r.radius * 0.3
        };
        if !left.iter().any(same) {
            left.push(*r);
        }
    }
    let middle = piece.bounds().center();
    let mut out: Vec<Seat> = Vec::new();
    // Those on one line first: what is left of them may be two at a slant.
    for in_line in [true, false] {
        let mut pairs = Vec::new();
        for (i, a) in left.iter().enumerate() {
            for (j, b) in left.iter().enumerate().skip(i + 1) {
                let to = b.at - a.at;
                let Some(axis) = to.normalize(0.0) else {
                    continue;
                };
                let alike = a.kind == b.kind
                    && (a.radius - b.radius).abs() < a.radius * 0.06
                    && a.out.dot(b.out) < -0.9;
                if alike && (a.out.dot(axis).abs() > IN_LINE) == in_line {
                    pairs.push((to.length(), i, j, axis));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut gone = vec![false; left.len()];
        for (apart, i, j, axis) in pairs {
            if gone[i] || gone[j] {
                continue;
            }
            (gone[i], gone[j]) = (true, true);
            let (a, b) = (left[i], left[j]);
            let at = (a.at + b.at) * 0.5;
            let fork = in_line && a.out.dot(axis) > 0.0;
            let away = at - middle;
            let away = (away - axis * away.dot(axis))
                .normalize(0.0)
                .unwrap_or(square_to(axis));
            let radius = (a.radius + b.radius) * 0.5;
            let mut pins = Pins {
                axis,
                apart,
                first: a.out,
                second: b.out,
                high: radius * 0.2,
                room: radius,
                past: 0.0,
            };
            let out_of = if fork {
                look_in(piece, at, radius, away, &mut pins)
            } else {
                away
            };
            out.push(Seat {
                at,
                radius,
                hollow: a.kind == Kind::Dent,
                out: out_of,
                hold: Hold::Pins(pins),
            });
        }
        let mut kept = gone.into_iter();
        left.retain(|_| !kept.next().unwrap_or(false));
    }
    out
}

/// The way into a fork, which is the middle of all the ways that nothing is in, and
/// what it is like inside.
fn look_in(piece: &Piece, at: Vec3, radius: f64, away: Vec3, pins: &mut Pins) -> Vec3 {
    const MANY: usize = 72;
    let axis = pins.axis;
    let [one, other] = [axis, -axis].map(|a| piece.hit(at, a, pins.apart * 2.0));
    if let (Some(one), Some(other)) = (one, other) {
        pins.high = ((one + other) / 2.0 - pins.apart / 2.0).abs();
    }
    let side = axis.cross(away);
    let way = |i: usize| {
        let (s, c) = (i as f64 / MANY as f64 * core::f64::consts::TAU).sin_cos();
        away * c + side * s
    };
    let size = piece.bounds().size();
    let far = size.x + size.y + size.z;
    let open: Vec<bool> = (0..MANY)
        .map(|i| piece.hit(at, way(i), far).is_none())
        .collect();
    // The most of them in a row, all the way round.
    let row = |from: usize| (0..MANY).take_while(|k| open[(from + k) % MANY]).count();
    let starts = (0..MANY).filter(|i| !open[(i + MANY - 1) % MANY]);
    let most = starts.map(|i| (row(i), i)).max_by_key(|(n, _)| *n);
    let (many, from) = most.unwrap_or((0, 0));
    let out = if many == 0 {
        away
    } else {
        let middle = from as f64 + (many as f64 - 1.0) / 2.0;
        let (s, c) = (middle / MANY as f64 * core::f64::consts::TAU).sin_cos();
        away * c + side * s
    };
    pins.room = (0..MANY)
        .filter_map(|i| piece.hit(at, way(i), far))
        .fold(far, f64::min);
    let across = axis.cross(out);
    let near = piece.points.iter().map(|p| *p - at).filter(|p| {
        p.dot(axis).abs() < pins.apart * 1.5 && p.dot(across).abs() < pins.room.max(radius)
    });
    pins.past = near.map(|p| p.dot(out)).fold(0.0, f64::max);
    out
}

/// How many ways round a bar is looked at.
const WAYS: usize = 24;
/// How far from round, or from square, a bar may be: for its size.
const LIKE: f64 = 0.07;

/// How wide something is across an axis.
#[derive(Clone, Copy)]
struct Across {
    /// To the side that is furthest, if it has sides.
    radius: f64,
    side: Option<Side>,
    /// Whether it is round or has four sides, and is not something else.
    sure: bool,
}

/// How far from its axis the solid starts, or ends, there.
fn across(piece: &Piece, at: Vec3, axis: Vec3, about: f64, solid: bool) -> Across {
    let x = square_to(axis);
    let y = axis.cross(x);
    let way = |angle: f64| x * angle.cos() + y * angle.sin();
    let turn = |i: usize| i as f64 / WAYS as f64 * core::f64::consts::TAU + 0.1;
    let furthest = about * 1.9;
    let all: Vec<f64> = if piece.holds(at, 0.0) == solid {
        (0..WAYS)
            .map(|i| piece.hit(at, way(turn(i)), furthest).unwrap_or(furthest))
            .collect()
    } else {
        vec![0.0; WAYS]
    };
    let middle = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    // Most of the ways round have to say so, and not all: there may be a slot.
    let like = |sizes: &[f64], size: f64| {
        let near = |v: &&f64| (**v - size).abs() < size * LIKE;
        sizes.iter().filter(near).count() * 5 >= WAYS * 4
    };
    let radius = middle(all.clone());
    if radius <= 0.0 || radius >= furthest {
        return Across {
            radius,
            side: None,
            sure: false,
        };
    }
    if like(&all, radius) {
        return Across {
            radius,
            side: None,
            sure: true,
        };
    }
    let quarter = core::f64::consts::FRAC_PI_2;
    for k in 0..18 {
        let phase = quarter * f64::from(k) / 18.0;
        // How far each pair of sides is.
        let pair = |odd: i32| {
            let flat = |i: usize| {
                let off = turn(i) - phase;
                let which = (off / quarter).round();
                let off = off - which * quarter;
                // Its corners may be cut.
                let here = off.abs() < 0.6 && which as i32 % 2 == odd;
                here.then(|| all[i] * off.cos())
            };
            let sides: Vec<f64> = (0..WAYS).filter_map(flat).collect();
            let size = middle(sides.clone());
            let near = |v: &&f64| (**v - size).abs() < size * LIKE * 0.6;
            (sides.iter().filter(near).count() * 10 >= sides.len() * 9).then_some(size)
        };
        let (Some(a), Some(b)) = (pair(0), pair(1)) else {
            continue;
        };
        let (radius, thin, phase) = if a >= b * 0.98 {
            (a, (b / a).min(1.0), phase)
        } else {
            (b, a / b, phase + quarter)
        };
        if thin < 0.4 {
            continue;
        }
        return Across {
            radius,
            side: Some(Side {
                way: way(phase),
                thin,
            }),
            sure: true,
        };
    }
    Across {
        radius,
        side: None,
        sure: false,
    }
}

/// What most of the looks at a bar say it is.
fn most_say(looks: &[Across], share: f64) -> Option<Option<Side>> {
    let sure = looks.iter().filter(|a| a.sure);
    let square = sure.clone().filter(|a| a.side.is_some()).count();
    let all = sure.count();
    if (all as f64) < looks.len() as f64 * share {
        return None;
    }
    Some(if square * 2 > all {
        looks.iter().filter(|a| a.sure).find_map(|a| a.side)
    } else {
        None
    })
}

/// Where it changes between two depths, of which it has at the second one.
fn between_steps(from: f64, to: f64, changed: impl Fn(f64) -> bool) -> f64 {
    let (mut before, mut after) = (from, to);
    for _ in 0..6 {
        let middle = (before + after) / 2.0;
        if changed(middle) {
            after = middle;
        } else {
            before = middle;
        }
    }
    (before + after) / 2.0
}

/// The hole that goes from there that way, whichever end of it that is.
fn hole(piece: &Piece, at: Vec3, along: Vec3, radius: f64) -> Option<Seat> {
    let step = radius * 0.1;
    let shut = |p: Vec3| {
        let look = across(piece, p, along, radius, false);
        look.sure.then_some(look)
    };
    // From the mouth to the floor, or from the floor until nothing is round it.
    let from = at + along * step;
    if piece.holds(from, 0.0) {
        return None;
    }
    let to_floor = piece.hit(from, along, radius * 8.0);
    let (mouth, out, long) = if let Some(far) = to_floor {
        (at, -along, step + far)
    } else {
        let open = |far: f64| {
            let look = across(piece, at + along * far, along, radius, false);
            !look.sure || look.radius > radius * 1.5
        };
        let far = |k: i32| step * f64::from(k);
        let k = (1..60).find(|k| open(far(*k)) && open(far(*k + 1)))?;
        let long = between_steps(far(k - 1), far(k), open);
        (at + along * long, along, long)
    };
    if long < radius * 0.8 {
        return None;
    }
    let looks: Vec<Across> = (1..8)
        .filter_map(|i| shut(mouth - out * (long * f64::from(i) / 8.0)))
        .collect();
    let side = (looks.len() >= 5).then(|| most_say(&looks, 0.6))??;
    let radius = looks.iter().map(|a| a.radius).fold(f64::MAX, f64::min);
    (long > radius * 0.8).then_some(Seat {
        at: mouth,
        radius,
        hollow: true,
        out,
        hold: Hold::Bar { long, side },
    })
}

/// The peg that ends there.
fn peg(piece: &Piece, at: Vec3, out: Vec3, radius: f64) -> Option<Seat> {
    let step = radius * 0.12;
    let mut wide: f64 = radius;
    let mut looks: Vec<Across> = Vec::new();
    let mut long = None;
    for k in 1..80 {
        let deep = step * f64::from(k);
        let here = at - out * deep;
        let look = across(piece, here, out, wide, true);
        // With nothing past it, it is the whole part and no peg of one.
        if look.radius <= 0.0 || (k == 5 && looks.iter().all(|l| !l.sure)) {
            return None;
        }
        // The first of it may be a chamfer, and rings may stand on it.
        let ends = |look: &Across| {
            let wider = look.radius / wide;
            wider < 0.75 || wider > 1.22 || (!look.sure && wider > 1.06)
        };
        if k > 5 && ends(&look) {
            let look = |deep: f64| across(piece, at - out * deep, out, wide, true);
            long = Some(between_steps(deep - step, deep, |d| ends(&look(d))));
            break;
        }
        // It ends where it grows, and not as wide as it has grown.
        if k < 14 {
            wide = wide.max(look.radius);
        }
        looks.push(look);
    }
    let long = long?;
    // It is on something, and not only cut thinner at its other end.
    let past = at - out * (long + radius * 0.5);
    let x = square_to(out);
    let y = out.cross(x);
    let round = [x, y, -x, -y].map(|w| past + w * (wide * 0.7));
    if !piece.holds(past, 0.0) && !round.iter().any(|p| piece.holds(*p, 0.0)) {
        return None;
    }
    let side = most_say(&looks, 0.6)?;
    if long < wide * 0.9 || wide > radius * 1.5 {
        return None;
    }
    let side_wide = looks.iter().filter(|a| a.side.is_some());
    let wide = if side.is_some() {
        side_wide.map(|a| a.radius).fold(0.0, f64::max)
    } else {
        wide
    };
    Some(Seat {
        at: at - out * long,
        radius: wide,
        hollow: false,
        out,
        hold: Hold::Bar { long, side },
    })
}

/// The one of the three axes that is most across a direction, made square to it.
pub(crate) fn square_to(way: Vec3) -> Vec3 {
    let across = |v: &Vec3| v.dot(way).abs();
    let all = [Vec3::X, Vec3::Y, Vec3::Z];
    let axis = all
        .into_iter()
        .min_by(|a, b| across(a).total_cmp(&across(b)))
        .unwrap_or(Vec3::X);
    (axis - way * axis.dot(way))
        .normalize(0.0)
        .unwrap_or(Vec3::X)
}

/// The shortest turn from one direction to another.
fn turn_to(from: Vec3, to: Vec3) -> Mat4 {
    let angle = from.dot(to).clamp(-1.0, 1.0).acos();
    let about = from
        .cross(to)
        .normalize(1.0e-9)
        .unwrap_or_else(|| square_to(from));
    Mat4::from_axis_angle(about, angle, 0.0)
}

/// How much is left of the three axes where they were: the less it turns, the
/// more.
fn kept(m: &Mat4) -> f64 {
    let all = [Vec3::X, Vec3::Y, Vec3::Z];
    all.iter().map(|a| m.transform_vector(*a).dot(*a)).sum()
}

/// How many points of a part are looked at to know whether it is in another.
const LOOKED: usize = 500;

/// Points all over a surface, near enough as many of them on each part of it.
pub(crate) fn spread(piece: &Piece) -> Vec<Vec3> {
    spread_near(piece, Vec3::ZERO, f64::INFINITY)
}

/// The same of what of it is so near a point.
fn spread_near(piece: &Piece, at: Vec3, within: f64) -> Vec<Vec3> {
    let all = 0..piece.triangles.len();
    let near = |i: &usize| {
        within == f64::INFINITY || (nearest_on(piece.corners(*i), at) - at).length() < within
    };
    let these: Vec<usize> = all.filter(near).collect();
    let area = |i: usize| {
        let [a, b, c] = piece.corners(i);
        (b - a).cross(c - a).length()
    };
    let all: f64 = these.iter().map(|i| area(*i)).sum();
    let each = all / LOOKED as f64;
    let mut out = Vec::new();
    let mut due = 0.0;
    for i in these {
        due += area(i) / each;
        let [a, b, c] = piece.corners(i);
        let many = due.floor();
        due -= many;
        for k in 0..many as u32 {
            // Spread without a pattern that a flat face could fall in with.
            let u = (f64::from(k) * 0.754_877_67 + 0.33).fract();
            let v = (f64::from(k) * 0.569_840_29 + 0.33).fract();
            let (u, v) = if u + v > 1.0 {
                (1.0 - u, 1.0 - v)
            } else {
                (u, v)
            };
            out.push(a + (b - a) * u + (c - a) * v);
        }
    }
    out.retain(|p| within == f64::INFINITY || (*p - at).length() < within);
    out
}

/// Two parts, to be tried against each other.
struct Trial<'a> {
    ours: &'a Piece,
    theirs: &'a Piece,
    mine: Vec<Vec3>,
    its: Vec<Vec3>,
    deep: f64,
}

impl<'a> Trial<'a> {
    fn new(ours: &'a Piece, theirs: &'a Piece, deep: f64) -> Self {
        Self {
            mine: spread(ours),
            its: spread(theirs),
            ours,
            theirs,
            deep,
        }
    }

    /// How many points of either are in the other, with ours moved by `m`.
    fn clash(&self, m: &Mat4) -> usize {
        let there = |p: &&Vec3| self.theirs.holds(m.transform_point(**p), self.deep);
        let undo = back(m);
        let here = |p: &&Vec3| self.ours.holds(undo.transform_point(**p), self.deep);
        self.mine.iter().filter(there).count() + self.its.iter().filter(here).count()
    }

    /// How well one lies on the other.
    fn score(&self, m: &Mat4) -> i64 {
        self.touch(m) as i64 - self.clash(m) as i64 * 4
    }

    /// How many points of ours lie on the other.
    fn touch(&self, m: &Mat4) -> usize {
        let near = |p: &&Vec3| self.theirs.is_near(m.transform_point(**p), self.deep * 2.5);
        self.mine.iter().filter(near).count()
    }
}

/// How a part goes where it goes, and what turns there, if anything does.
#[derive(Clone, Debug)]
pub struct Placed {
    pub m: Mat4,
    pub joint: Option<Joint>,
    /// What has to be made to go between them.
    pub made: Option<Made>,
}

impl Placed {
    /// The same, or the other way round if so it folds to the side that the hinge
    /// `before` it does, and near as far: a finger closes one way.
    #[must_use]
    pub fn folding_as(
        self,
        before: &Joint,
        ours: &Seat,
        mine: Piece,
        theirs: &Seat,
        its: &Piece,
    ) -> Self {
        const NEAR_AS_FAR: f64 = 0.7;
        let to = |j: &Option<Joint>| {
            j.filter(Joint::closes)
                .map(|j| (j.x.dot(before.x), j.folds))
        };
        let Some((side, far)) = to(&self.joint).filter(|_| before.closes()) else {
            return self;
        };
        if side > -IN_LINE {
            return self;
        }
        let there = (ours.moved(&self.m), mine.moved(&self.m));
        let other = ways(&there.0, &there.1, theirs, its, self.joint);
        for way in other.into_iter().skip(1) {
            let good = to(&way.joint).is_some_and(|(side, most)| {
                side > IN_LINE && most.unwrap_or(0.0) >= far.unwrap_or(0.0) * NEAR_AS_FAR
            });
            if good {
                return Self {
                    m: way.m.mul(&self.m),
                    ..way
                };
            }
        }
        self
    }
}

/// How much a hinge is turned at a time to see where it goes.
const EACH: f64 = 5.0;
/// Further than this it is on itself, whatever there is in the way.
const FURTHEST: f64 = 150.0;
/// What turns less than this is held, and is no joint.
const HELD_STILL: f64 = 25.0;

/// What takes the part of `ours` to where it is on the part of `theirs`: turned no
/// more than it has to be, and out of the other as far as that can be.
pub fn placed(ours: &Seat, mine: &Piece, theirs: &Seat, its: &Piece, how: How) -> Placed {
    match (how, ours.hold, theirs.hold) {
        (How::With(between), ..) => {
            let gap = between::gap(between, (ours, mine), (theirs, its));
            let turns = matches!(between, Between::Sleeve | Between::Cup);
            let mut put = if turns {
                turned(ours, mine, theirs, its, gap)
            } else {
                across_a_gap(ours, mine, theirs, its, gap)
            };
            let mut made = between::made(between, &ours.moved(&put.m), theirs);
            limits(&mut put, &mut made, ours, mine, its);
            put.made = Some(made);
            put
        }
        (_, Hold::Pins(a), Hold::Pins(b)) if a.in_line() => hinged(ours, a, mine, theirs, b, its),
        (_, Hold::Pins(a), Hold::Pins(b)) => clipped(ours, a, theirs, b),
        _ => {
            let (peg, hole) = if ours.hollow {
                (theirs, ours)
            } else {
                (ours, theirs)
            };
            // What is too long for its hole stands out of it.
            let gap = (peg.long() - hole.long()).max(0.0);
            slotted(ours, mine, theirs, its).unwrap_or_else(|| turned(ours, mine, theirs, its, gap))
        }
    }
}

/// A part of a ball that is flat on two sides, in a hollow that is a slot: with flat
/// along flat it turns one way alone, and goes to the middle of how far that is.
/// Nothing is said of a ball that there is most of, which turns every way.
fn slotted(ours: &Seat, mine: &Piece, theirs: &Seat, its: &Piece) -> Option<Placed> {
    let (Hold::Ball { share: a }, Hold::Ball { share: b }) = (ours.hold, theirs.hold) else {
        return None;
    };
    if a.max(b) >= WHOLE {
        return None;
    }
    let within = ours.radius * BESIDE;
    let (a, b) = (both_ways(mine, ours), both_ways(its, theirs));
    let trial = Trial {
        ours: mine,
        theirs: its,
        mine: spread_near(mine, ours.at, within),
        its: spread_near(its, theirs.at, within),
        deep: ours.radius.min(theirs.radius) * 0.05,
    };
    let whole = Trial::new(mine, its, trial.deep);
    let there = |turn: &Mat4| to_there(ours, theirs, turn);
    let clash = |turn: &Mat4| {
        let m = there(turn);
        let near = trial.clash(&m);
        if near > LOOKED / 20 {
            near * 2
        } else {
            near + whole.clash(&m)
        }
    };
    // A slot may leave it no more than a few degrees.
    let step = 2.5;
    let many = (360.0 / step) as usize;
    let mut best: Option<(i64, Mat4, Vec3, f64)> = None;
    for a in &a {
        // Either side of it goes to either side.
        for b in b.iter().flat_map(|b| [*b, -*b]) {
            let first = turn_to(*a, b);
            let turn = |i: f64| Mat4::from_axis_angle(b, (i * step).to_radians(), 0.0).mul(&first);
            let all: Vec<usize> = (0..many).map(|i| clash(&turn(i as f64))).collect();
            // A part may be a little in the other however it is turned.
            let least = all.iter().min().copied().unwrap_or(0);
            if least > LOOKED / 10 {
                continue;
            }
            let free: Vec<bool> = all.iter().map(|n| *n <= least + LOOKED / 50).collect();
            let row = |from: usize| (0..many).take_while(|k| free[(from + k) % many]).count();
            // Each run of them from where it begins.
            for from in (0..many).filter(|i| free[*i] && !free[(i + many - 1) % many]) {
                let half = (row(from) as f64 - 1.0) / 2.0;
                let middle = turn(from as f64 + half);
                let score = trial.touch(&there(&middle)) as i64 - clash(&middle) as i64 * 2;
                if best.is_none_or(|b| score > b.0) {
                    best = Some((score, middle, b, half * step));
                }
            }
        }
    }
    let (score, turn, axis, half) = best?;
    // It is held on both sides, and does not lie by one of them.
    if score * 8 < LOOKED as i64 {
        return None;
    }
    let half = half.max(1.0);
    Some(Placed {
        m: there(&turn),
        joint: Some(Joint {
            x: axis,
            z: square_to(axis),
            folds: Some(half),
            back: half,
            ..Joint::new(theirs.at)
        }),
        made: None,
    })
}

/// How much of a part is beside a seat, for its radius.
const BESIDE: f64 = 1.8;

/// The ways across what is flat on two sides beside a seat: each of them once.
fn both_ways(piece: &Piece, seat: &Seat) -> Vec<Vec3> {
    let side = if seat.hollow { -1.0 } else { 1.0 };
    let near = |f: &crate::ring::Flat| (f.at - seat.at).length() < seat.radius * BESIDE;
    let all: Vec<_> = flats(piece, FLATS * 4).into_iter().filter(near).collect();
    let mut out: Vec<Vec3> = Vec::new();
    for f in &all {
        let known = out.iter().any(|w| w.dot(f.out).abs() > 0.999);
        // As far to one side as to the other: the sides of what is there, or of the
        // room for it, and not of what is next to it.
        let far = |f: &crate::ring::Flat| (f.at - seat.at).dot(f.out) * side;
        let other = |o: &crate::ring::Flat| {
            o.out.dot(f.out) < -0.999 && (far(o) - far(f)).abs() < seat.radius * 0.03
        };
        if !known && far(f) > 0.0 && all.iter().any(other) {
            out.push(f.out);
        }
    }
    out
}

/// The turn that takes two directions to two others with as much between them.
pub(crate) fn onto(from: [Vec3; 2], to: [Vec3; 2]) -> Mat4 {
    let frame = |[a, b]: [Vec3; 2]| {
        let side = a.cross(b).normalize(0.0).unwrap_or(square_to(a));
        [a, side, a.cross(side)]
    };
    let (from, to) = (frame(from), frame(to));
    let mut turn = [[0.0; 4]; 4];
    turn[3][3] = 1.0;
    for (r, row) in turn.iter_mut().enumerate().take(3) {
        for (c, v) in row.iter_mut().enumerate().take(3) {
            *v = (0..3).map(|k| to[k].axis(r) * from[k].axis(c)).sum();
        }
    }
    Mat4(turn)
}

/// Every other way round that two forks can look at each other, with what is
/// between them left out: the one that is out of the way and turned the least.
fn across_a_gap(ours: &Seat, mine: &Piece, theirs: &Seat, its: &Piece, gap: f64) -> Placed {
    let trial = Trial::new(mine, its, ours.radius.min(theirs.radius) * 0.12);
    let away = -theirs.out;
    let first = turn_to(ours.out, away);
    let straight = match (ours.hold, theirs.hold) {
        (Hold::Pins(a), Hold::Pins(b)) => {
            let axis = first.transform_vector(a.axis);
            let angle = axis.cross(b.axis).dot(away).atan2(axis.dot(b.axis));
            Mat4::from_axis_angle(away, angle, 0.0).mul(&first)
        }
        _ => first,
    };
    let there = |i: u32| {
        let quarter = f64::from(i) * core::f64::consts::FRAC_PI_2;
        let turn = Mat4::from_axis_angle(away, quarter, 0.0).mul(&straight);
        let out = Mat4::from_translation(theirs.out * gap);
        (out.mul(&to_there(ours, theirs, &turn)), kept(&turn))
    };
    let slack = LOOKED / 100;
    let all = (0..4).map(there).map(|(m, kept)| {
        let clash = trial.clash(&m);
        (if clash <= slack { 0 } else { clash }, kept, m)
    });
    let best = all.min_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    Placed {
        m: best.map_or(Mat4::IDENTITY, |b| b.2),
        joint: None,
        made: None,
    }
}

/// How far each hinge goes before the two parts are in each other.
fn limits(put: &mut Placed, made: &mut Made, ours: &Seat, mine: &Piece, its: &Piece) {
    let trial = Trial::new(mine, its, ours.radius * 0.12);
    let slack = trial.clash(&put.m) + LOOKED / 100;
    let m = put.m;
    let far = |joint: &Joint, by: f64| {
        let free = |k: &i32| {
            let turn = Mat4::from_axis_angle(joint.x, (f64::from(*k) * by).to_radians(), 0.0);
            trial.clash(&about(joint.at, &turn).mul(&m)) <= slack
        };
        let most = (FURTHEST / by.abs()) as i32;
        f64::from((1..=most).take_while(free).count() as i32) * by.abs()
    };
    let limit = |joint: &mut Joint| {
        // What goes all the way round is no hinge.
        if joint.folds.is_none_or(|f| f >= ROUND) {
            return;
        }
        let (on, back) = (far(joint, EACH * 2.0), far(joint, -EACH * 2.0));
        joint.folds = Some(on.max(EACH));
        joint.back = back;
    };
    if let On::Between(joint) = &mut made.on {
        limit(joint);
    }
    put.joint = Some(made.joint);
    if let Some(joint) = &mut put.joint {
        limit(joint);
    }
}

fn to_there(ours: &Seat, theirs: &Seat, turn: &Mat4) -> Mat4 {
    Mat4::from_translation(theirs.at)
        .mul(turn)
        .mul(&Mat4::from_translation(-ours.at))
}

/// Two studs that are not on one line: there is one way they go.
fn clipped(ours: &Seat, a: Pins, theirs: &Seat, b: Pins) -> Placed {
    // A stud faces what its dimple does not.
    let b = if a.faces(&b) { b } else { b.turned_about() };
    let turn = onto([a.axis, a.first], [b.axis, -b.first]);
    Placed {
        m: to_there(ours, theirs, &turn),
        joint: None,
        made: None,
    }
}

/// Two studs on one line: all the way round is tried, and where it is free is how
/// far it folds. Where it is free nowhere it is where it is least in the way and
/// lies on most of the other, and held.
fn hinged(ours: &Seat, a: Pins, mine: &Piece, theirs: &Seat, b: Pins, its: &Piece) -> Placed {
    let trial = Trial::new(mine, its, ours.radius.min(theirs.radius) * 0.12);
    let many = (360.0 / EACH) as i32;
    let wrap = |i: i32| usize::try_from(i.rem_euclid(many)).unwrap_or(0);
    let ways = [b.axis, -b.axis].map(|axis| {
        let first = turn_to(a.axis, axis);
        let out = first.transform_vector(ours.out);
        let away = -theirs.out;
        let angle = out.cross(away).dot(axis).atan2(out.dot(away));
        let straight = Mat4::from_axis_angle(axis, angle, 0.0).mul(&first);
        let at = |i: i32| {
            let turn = Mat4::from_axis_angle(axis, (f64::from(i) * EACH).to_radians(), 0.0);
            to_there(ours, theirs, &turn.mul(&straight))
        };
        let clash: Vec<usize> = (0..many).map(|i| trial.clash(&at(i))).collect();
        (axis, straight, clash)
    });
    let least = ways.iter().flat_map(|w| &w.2).min().copied().unwrap_or(0);
    let slack = least + LOOKED / 100;
    // How far each goes from straight, either way, without a stop.
    let run = |clash: &[usize], from: i32, by: i32| {
        let free = |k: &i32| clash[wrap(from + by * k)] <= slack;
        (1..=(FURTHEST / EACH) as i32).take_while(free).count() as i32
    };
    let mut best: Option<(i32, f64, usize, i32)> = None;
    for (w, (_, straight, clash)) in ways.iter().enumerate() {
        let from = (0..many).filter(|i| clash[wrap(*i)] <= slack);
        let Some(from) = from.min_by_key(|i| (*i).min(many - i)) else {
            continue;
        };
        let goes = run(clash, from, 1) + run(clash, from, -1);
        let near = kept(straight);
        if best.is_none_or(|b| (goes > b.0 + 3) || (goes >= b.0 - 3 && near > b.1 + 1.0e-6)) {
            best = Some((goes, near, w, from));
        }
    }
    let turned = |w: usize, i: f64| {
        let (axis, straight, _) = &ways[w];
        let turn = Mat4::from_axis_angle(*axis, (i * EACH).to_radians(), 0.0);
        to_there(ours, theirs, &turn.mul(straight))
    };
    if let Some((_, _, w, from)) = best.filter(|b| f64::from(b.0) * EACH >= HELD_STILL) {
        let (axis, _, clash) = &ways[w];
        let (one, other) = (run(clash, from, 1), run(clash, from, -1));
        let (x, most) = if one >= other {
            (*axis, one)
        } else {
            (-*axis, other)
        };
        let joint = Joint {
            x,
            z: theirs.out,
            folds: Some(f64::from(most.max(1)) * EACH),
            ..Joint::new(theirs.at)
        };
        return Placed {
            m: turned(w, f64::from(from)),
            joint: Some(joint),
            made: None,
        };
    }
    let m = lying(&trial, ours, a.axis, theirs, b.axis).first().copied();
    Placed {
        m: m.unwrap_or(Mat4::IDENTITY),
        joint: None,
        made: None,
    }
}

/// How many ways that a part lies on another are told apart.
const LIES: usize = 6;

/// The ways that a part lies on another that holds it by its two pins, the one that
/// it lies best in first: either end to either pin, and all the way round.
fn lying(trial: &Trial, ours: &Seat, axis: Vec3, theirs: &Seat, on: Vec3) -> Vec<Mat4> {
    let many = (360.0 / EACH) as usize;
    let mut out: Vec<(i64, Mat4)> = Vec::new();
    for on in [on, -on] {
        let first = turn_to(axis, on);
        let at = |by: f64| {
            let turn = Mat4::from_axis_angle(on, by.to_radians(), 0.0);
            to_there(ours, theirs, &turn.mul(&first))
        };
        let all: Vec<i64> = (0..many)
            .map(|i| trial.score(&at(i as f64 * EACH)))
            .collect();
        for i in 0..many {
            // Better than what is by it.
            if (1..=4).any(|k| all[(i + k) % many] > all[i] || all[(i + many - k) % many] >= all[i])
            {
                continue;
            }
            let (mut by, mut best) = (i as f64 * EACH, all[i]);
            // As fine as it matters.
            for step in [2.5, 1.25, 0.5, 0.25_f64] {
                for near in [by - step, by + step] {
                    let score = trial.score(&at(near));
                    if score > best {
                        (by, best) = (near, score);
                    }
                }
            }
            out.push((best, at(by)));
        }
    }
    out.sort_by_key(|(score, _)| core::cmp::Reverse(*score));
    out.truncate(LIES);
    out.into_iter().map(|w| w.1).collect()
}

/// All the ways that a part goes on the same place, from how it is there: its `seat`
/// is where it was put, on `theirs`, turned about `joint` if about any. Which of
/// them is meant is not in their shapes. The first is as it is.
pub fn ways(
    seat: &Seat,
    mine: &Piece,
    theirs: &Seat,
    its: &Piece,
    joint: Option<Joint>,
) -> Vec<Placed> {
    let way = |m: Mat4, joint: Option<Joint>| Placed {
        m,
        joint,
        made: None,
    };
    let mut out = vec![way(Mat4::IDENTITY, joint)];
    let half = Mat4::from_axis_angle(theirs.out, core::f64::consts::PI, 0.0);
    let m = about(theirs.at, &half);
    let (Hold::Pins(a), Hold::Pins(b)) = (seat.hold, theirs.hold) else {
        out.push(way(m, joint));
        return out;
    };
    if !b.in_line() {
        return out;
    }
    let trial = Trial::new(mine, its, seat.radius.min(theirs.radius) * 0.12);
    let Some(joint) = joint else {
        let as_it_is = |m: &Mat4| {
            let ways = [Vec3::X, Vec3::Y, Vec3::Z];
            ways.iter().all(|v| m.transform_vector(*v).dot(*v) > 0.99)
        };
        let mut all = lying(&trial, seat, a.axis, theirs, b.axis);
        all.retain(|m| !as_it_is(m));
        out.extend(all.into_iter().map(|m| way(m, None)));
        return out;
    };
    let slack = trial.clash(&m) + LOOKED / 100;
    let far = |axis: Vec3| {
        let free = |k: &i32| {
            let by = (f64::from(*k) * EACH).to_radians();
            let turn = about(joint.at, &Mat4::from_axis_angle(axis, by, 0.0));
            trial.clash(&turn.mul(&m)) <= slack
        };
        (1..=(FURTHEST / EACH) as i32).take_while(free).count()
    };
    // It goes the other way now.
    let (one, other) = (far(-joint.x), far(joint.x));
    let (x, most) = if one >= other {
        (-joint.x, one)
    } else {
        (joint.x, other)
    };
    let now = Joint {
        x,
        pose: Vec3::ZERO,
        folds: Some((most.max(1) as f64) * EACH),
        back: 0.0,
        ..joint
    };
    out.push(way(m, Some(now)));
    out
}

/// Which ways a part is the same on both sides of a plane that its seat is on.
/// What is so all the way round has no such way to go by.
fn halves(points: &[Vec3], piece: &Piece, at: Vec3, axis: Vec3) -> Vec<Vec3> {
    const MANY: usize = 36;
    let size = piece.bounds().size();
    let near = size.x.max(size.y).max(size.z) * 0.02;
    let (x, y) = (square_to(axis), axis.cross(square_to(axis)));
    let way = |i: usize| {
        let (s, c) = (i as f64 / MANY as f64 * core::f64::consts::PI).sin_cos();
        x * c + y * s
    };
    let same = |way: Vec3| {
        let other = |p: &&Vec3| piece.is_near(**p - way * ((**p - at).dot(way) * 2.0), near);
        points.iter().filter(other).count()
    };
    let score: Vec<usize> = (0..MANY).map(|i| same(way(i))).collect();
    let enough = |i: &usize| score[*i] * 100 >= points.len() * 94;
    if (0..MANY).filter(enough).count() * 3 > MANY {
        return Vec::new();
    }
    // Of a few in a row, the one that is the most so.
    let best = |i: &usize| {
        let near = [1, 2, MANY - 1, MANY - 2].map(|k| score[(i + k) % MANY]);
        near.iter().all(|n| *n <= score[*i])
    };
    (0..MANY).filter(enough).filter(best).map(way).collect()
}

/// A ball in its hollow, or a peg in its hole, that far out of it: turned about
/// itself until it is out of the way.
fn turned(ours: &Seat, mine: &Piece, theirs: &Seat, its: &Piece, gap: f64) -> Placed {
    let away = -theirs.out;
    let trial = Trial::new(mine, its, ours.radius.min(theirs.radius) * 0.12);
    let straight = turn_to(ours.out, away);
    // Two that are the same on both sides go with their middles in line.
    let mine_same = halves(&trial.mine, mine, ours.at, ours.out);
    let its_same = halves(&trial.its, its, theirs.at, theirs.out);
    let in_line = mine_same.iter().flat_map(|a| {
        let a = straight.transform_vector(*a);
        let ways = its_same.iter().flat_map(|b| [*b, -*b]);
        ways.map(move |b| {
            let angle = a.cross(b).dot(away).atan2(a.dot(b));
            Mat4::from_axis_angle(away, angle, 0.0).mul(&straight)
        })
    });
    let straight = in_line
        .max_by(|a, b| kept(a).total_cmp(&kept(b)))
        .unwrap_or(straight);
    // Square goes in square.
    let square = match (ours.hold, theirs.hold) {
        (Hold::Bar { side: Some(a), .. }, Hold::Bar { side: Some(b), .. }) => Some((a, b)),
        _ => None,
    };
    let straight = square.map_or(straight, |(a, b)| {
        let quarter = if b.is_square() { 1.0 } else { 2.0 } * core::f64::consts::FRAC_PI_2;
        let (a, b) = (straight.transform_vector(a.way), b.way);
        let angle = a.cross(b).dot(away).atan2(a.dot(b));
        let off = (angle + quarter / 2.0).rem_euclid(quarter) - quarter / 2.0;
        Mat4::from_axis_angle(away, off, 0.0).mul(&straight)
    });
    let out = theirs.out * gap;
    let there = |turn: &Mat4| Mat4::from_translation(out).mul(&to_there(ours, theirs, turn));
    let mut best = there(&straight);
    let mut least = trial.clash(&best);
    let slack = LOOKED / 100;
    let ball = |s: &Seat| matches!(s.hold, Hold::Ball { .. });
    let is_ball = ball(ours) || ball(theirs);
    let at = theirs.at + theirs.out * if is_ball { gap } else { 0.0 };
    let at = if ball(theirs) { theirs.at } else { at };
    let turn = |m: &Mat4, axis: Vec3, by: f64| {
        about(at, &Mat4::from_axis_angle(axis, by.to_radians(), 0.0)).mul(m)
    };
    if let Some((_, b)) = square {
        for i in (1..4).filter(|i| b.is_square() || *i == 2) {
            let m = turn(&there(&straight), away, 90.0 * f64::from(i));
            let clash = trial.clash(&m);
            if clash + slack < least {
                (best, least) = (m, clash);
            }
        }
        return Placed {
            m: best,
            joint: None,
            made: None,
        };
    }
    if least > slack {
        for i in 1..36 {
            // The least turn first.
            let by = f64::from((i + 1) / 2 * if i % 2 == 0 { -10 } else { 10 });
            let m = turn(&there(&straight), away, by);
            let clash = trial.clash(&m);
            if clash < least {
                (best, least) = (m, clash);
            }
        }
        let x = square_to(away);
        let axes = [away, x, away.cross(x)];
        for by in [8.0, 4.0, 2.0] {
            for _ in 0..4 {
                let was = least;
                let few = if is_ball { &axes[..] } else { &axes[..1] };
                for (axis, sign) in few.iter().flat_map(|a| [(*a, 1.0), (*a, -1.0)]) {
                    let m = turn(&best, axis, by * sign);
                    let clash = trial.clash(&m);
                    if clash < least {
                        (best, least) = (m, clash);
                    }
                }
                if least == was {
                    break;
                }
            }
        }
    }
    let joint = if is_ball {
        Joint {
            x: square_to(theirs.out),
            z: theirs.out,
            ..Joint::new(at)
        }
    } else {
        twist(at, theirs.out)
    };
    Placed {
        m: best,
        joint: Some(joint),
        made: None,
    }
}

/// All the way round, half of it either way.
const ROUND: f64 = 180.0;

/// What a peg does in its hole.
pub(crate) fn twist(at: Vec3, axis: Vec3) -> Joint {
    Joint {
        x: axis,
        z: square_to(axis),
        folds: Some(ROUND),
        back: ROUND,
        ..Joint::new(at)
    }
}

fn about(at: Vec3, turn: &Mat4) -> Mat4 {
    Mat4::from_translation(at)
        .mul(turn)
        .mul(&Mat4::from_translation(-at))
}

impl<K: GeometryKernel> Document<K> {
    /// The topmost group a part is in, or the part: what goes where it goes.
    pub fn whole_of(&self, id: NodeId) -> NodeId {
        let mut top = id;
        while let Some(up) = self.parent_of(top) {
            top = up;
        }
        top
    }

    /// Takes a part, with all that hangs from it, to where it is `placed` on `on`,
    /// and `inside` it whatever is held in it. What has to be between them is made.
    /// Gives back the limb it is now, and what was made.
    pub fn put_on(
        &mut self,
        part: NodeId,
        on: NodeId,
        inside: &[NodeId],
        placed: &Placed,
    ) -> Result<(NodeId, Option<NodeId>)> {
        let (ours, theirs) = (self.whole_of(part), self.whole_of(on));
        if ours == theirs {
            return Err(KernelError::Degenerate("the two are one already").into());
        }
        let mut bodies = self.bodies_under(&[ours]);
        bodies.extend(self.bodies_under(inside));
        self.begin_transaction("Put together");
        let done = self.put(&bodies, part, on, inside, placed);
        self.commit_transaction();
        if done.is_err() {
            self.undo();
        }
        done
    }

    fn put(
        &mut self,
        bodies: &[NodeId],
        part: NodeId,
        on: NodeId,
        inside: &[NodeId],
        placed: &Placed,
    ) -> Result<(NodeId, Option<NodeId>)> {
        let ours = self.whole_of(part);
        // Whatever a kernel may refuse comes first.
        let made = match &placed.made {
            Some(made) => Some((self.add_made(made)?, made.on)),
            None => None,
        };
        for &id in bodies {
            self.transform(id, &placed.m)?;
        }
        self.carry_joints(&[ours], &placed.m)?;
        let mut on = on;
        if let Some((id, On::Between(joint))) = made {
            self.hung(id, on, Some(joint))?;
            on = id;
        }
        let limb = self.hung(ours, on, placed.joint)?;
        match made {
            Some((id, On::Ours)) => self.reparent(id, Some(limb))?,
            Some((id, On::Theirs)) => {
                let holder = self.holder_of(on)?;
                self.reparent(id, Some(holder))?;
            }
            _ => {}
        }
        for id in inside {
            self.reparent(*id, Some(limb))?;
        }
        Ok((limb, made.map(|(id, _)| id)))
    }

    /// Has a limb, with all that hangs from it, turned round where it is.
    pub fn put_round(&mut self, limb: NodeId, placed: &Placed) -> Result<()> {
        let bodies = self.bodies_under(&[limb]);
        self.begin_transaction("Turn round");
        let done = bodies
            .iter()
            .try_for_each(|id| self.transform(*id, &placed.m))
            .and_then(|()| self.carry_joints(&[limb], &placed.m))
            .and_then(|()| self.set_joint(limb, placed.joint));
        self.commit_transaction();
        if done.is_err() {
            self.undo();
        }
        done
    }

    /// The group that a part is in, or one made for it.
    fn holder_of(&mut self, part: NodeId) -> Result<NodeId> {
        match self.parent_of(part) {
            Some(up) => Ok(up),
            None => self.limb_of(part),
        }
    }

    fn hung(&mut self, ours: NodeId, on: NodeId, joint: Option<Joint>) -> Result<NodeId> {
        let limb = self.limb_of(ours)?;
        self.set_joint(limb, joint)?;
        let holder = self.holder_of(on)?;
        self.reparent(limb, Some(holder))?;
        Ok(limb)
    }

    /// A group, or one made of a part that is in none.
    fn limb_of(&mut self, id: NodeId) -> Result<NodeId> {
        if self.node(id)?.is_group() {
            return Ok(id);
        }
        let name = format!("{} limb", self.node(id)?.name);
        let limb = self.add_group(name);
        self.reparent(id, Some(limb))?;
        Ok(limb)
    }

    /// The hinges at and under `ids`, and how far they are closed, from none at
    /// nought to as far as each goes at one.
    pub fn closed(&self, ids: &[NodeId]) -> Option<(usize, f64)> {
        let under = self.nodes_under(ids);
        let folds: Vec<f64> = under
            .into_iter()
            .filter_map(|id| self.node(id).ok()?.joint)
            .filter(Joint::closes)
            .filter_map(|j| Some(j.pose.x / j.folds?))
            .collect();
        let sum: f64 = folds.iter().sum();
        (!folds.is_empty()).then_some((folds.len(), sum / folds.len() as f64))
    }

    /// Closes every hinge at and under `ids` that far, each solid moved once.
    pub fn close(&mut self, ids: &[NodeId], share: f64) -> Result<()> {
        let mut turned: HashMap<NodeId, Mat4> = HashMap::new();
        let mut joints = Vec::new();
        let mut bodies = Vec::new();
        // Each after what it hangs from.
        for id in self.nodes_under(ids) {
            let up = self.parent_of(id).and_then(|p| turned.get(&p).copied());
            let above = up.unwrap_or(Mat4::IDENTITY);
            let node = self.node(id)?;
            let mut here = above;
            if let Some(joint) = node.joint {
                let mut now = joint;
                if let Some(most) = joint.folds.filter(|_| joint.closes()) {
                    let (posed, turn) = joint.posed(Vec3::new(most * share, 0.0, 0.0));
                    now = posed;
                    here = above.mul(&about(joint.at, &turn));
                }
                joints.push((id, now.carried(&above)));
            }
            if !node.is_group() {
                bodies.push((id, here));
            }
            turned.insert(id, here);
        }
        self.begin_transaction("Close");
        let moved = bodies
            .iter()
            .filter(|(_, m)| *m != Mat4::IDENTITY)
            .try_for_each(|(id, m)| self.transform(*id, m));
        let done = moved.and_then(|()| {
            joints
                .into_iter()
                .try_for_each(|(id, joint)| self.set_joint(id, Some(joint)))
        });
        self.commit_transaction();
        if done.is_err() {
            self.undo();
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ball(at: Vec3, out: Vec3, radius: f64, hollow: bool) -> Seat {
        Seat {
            at,
            radius,
            hollow,
            out,
            hold: Hold::Ball { share: 0.7 },
        }
    }

    fn bar(radius: f64, long: f64, hollow: bool, side: Option<f64>) -> Seat {
        let side = side.map(|thin| Side { way: Vec3::X, thin });
        Seat {
            hold: Hold::Bar { long, side },
            ..ball(Vec3::ZERO, Vec3::Z, radius, hollow)
        }
    }

    /// Two pins along Y: on the inside of a fork, or on the outside of a bar.
    fn pins(radius: f64, apart: f64, hollow: bool, fork: bool) -> Seat {
        let first = if fork { Vec3::Y } else { -Vec3::Y };
        let pins = Pins {
            axis: Vec3::Y,
            apart,
            first,
            second: -first,
            high: radius / 2.0,
            room: apart,
            past: radius * 2.0,
        };
        Seat {
            hold: Hold::Pins(pins),
            ..ball(Vec3::ZERO, Vec3::X, radius, hollow)
        }
    }

    fn block(from: Vec3, size: Vec3) -> Piece {
        let p = |i: u32| {
            let far = |bit: u32| f64::from(i >> bit & 1);
            from + Vec3::new(size.x * far(0), size.y * far(1), size.z * far(2))
        };
        let sides = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let triangles = sides.map(|[a, b, c, d]| [[a, b, c], [a, c, d]]);
        Piece::new("", (0..8).map(p).collect(), triangles.concat())
    }

    #[test]
    fn a_ball_goes_in_a_hollow_of_its_size_and_in_no_other() {
        let small = ball(Vec3::ZERO, Vec3::X, 5.0, false);
        for (radius, hollow, fits) in [
            (5.0, true, true),
            (5.2, true, true),
            (5.5, true, false),
            (4.5, true, false),
            (5.0, false, false),
        ] {
            let other = ball(Vec3::ZERO, Vec3::X, radius, hollow);
            let how = fits.then_some(How::Straight);
            assert_eq!(small.goes(&other), how, "{radius} {hollow}");
            assert_eq!(other.goes(&small), how, "{radius} {hollow}");
        }
    }

    #[test]
    fn what_goes_on_what_and_what_has_to_be_between_them() {
        use Between::{Arm, Cup, Link, Rotor, Sleeve};
        let peg = |r| bar(r, 6.0, false, None);
        let hole = |r| bar(r, 8.0, true, None);
        let fork = pins(1.4, 6.0, true, true);
        let narrow = pins(1.4, 4.0, true, true);
        let whole = ball(Vec3::ZERO, Vec3::X, 3.6, false);
        let straight = Some(How::Straight);
        let with = |b| Some(How::With(b));
        for (name, a, b, how) in [
            ("a peg in its hole", peg(3.0), hole(3.1), straight),
            (
                "one too long for it",
                bar(3.0, 20.0, false, None),
                hole(3.1),
                None,
            ),
            ("one too thick for it", peg(3.4), hole(3.1), None),
            ("a thin one", peg(2.3), hole(3.1), with(Sleeve)),
            (
                "square in square",
                bar(3.0, 6.0, false, Some(1.0)),
                bar(3.1, 8.0, true, Some(1.0)),
                straight,
            ),
            (
                "round in square",
                peg(3.0),
                bar(3.1, 8.0, true, Some(1.0)),
                None,
            ),
            (
                "studs in dimples",
                pins(1.4, 6.0, false, false),
                fork,
                straight,
            ),
            (
                "studs too far apart",
                pins(1.4, 7.0, false, false),
                fork,
                None,
            ),
            ("two forks", narrow, narrow, with(Link)),
            ("a ball in a hole", whole, hole(4.6), with(Cup)),
            ("a ball by a fork", whole, fork, with(Arm)),
            (
                "a peg in a fork",
                bar(2.0, 8.0, false, None),
                fork,
                with(Rotor),
            ),
        ] {
            assert_eq!(a.goes(&b), how, "{name}");
            assert_eq!(b.goes(&a), how, "{name}, the other way");
        }
    }

    #[test]
    fn what_is_put_on_faces_what_it_is_on() {
        let ours = ball(Vec3::new(3.0, 1.0, 0.0), Vec3::Y, 5.0, false);
        let theirs = ball(Vec3::new(20.0, 0.0, 9.0), Vec3::Z, 5.0, true);
        let mine = block(Vec3::new(1.0, -25.0, -2.0), Vec3::new(4.0, 20.0, 4.0));
        let its = block(Vec3::new(10.0, -10.0, 0.0), Vec3::new(20.0, 20.0, 4.0));
        let put = placed(&ours, &mine, &theirs, &its, How::Straight);
        let (m, joint) = (put.m, put.joint.unwrap());
        assert!(m.is_rigid(1.0e-9) && joint.is_sound() && put.made.is_none());
        assert!((m.transform_point(ours.at) - theirs.at).length() < 1.0e-9);
        assert!((m.transform_vector(ours.out) + theirs.out).length() < 1.0e-9);
        assert_eq!(joint.at, theirs.at);
    }

    /// Two bars that are on one line, with a stop over them: it folds the other way,
    /// and turned round it does so too.
    #[test]
    fn a_hinge_goes_where_nothing_is_in_the_way() {
        let lower = block(Vec3::new(-20.0, -2.0, -2.0), Vec3::new(18.0, 4.0, 4.0));
        assert!((lower.volume() - 288.0).abs() < 1.0e-9);
        let mut stop = block(Vec3::new(-20.0, -4.0, 2.5), Vec3::new(30.0, 8.0, 9.0));
        let first = stop.points.len() as u32;
        let more = lower.triangles.iter().map(|t| t.map(|i| i + first));
        stop.triangles.extend(more);
        stop.points.extend(&lower.points);
        let stop = Piece::new("", stop.points, stop.triangles);
        let upper = block(Vec3::new(2.0, -2.0, -2.0), Vec3::new(18.0, 4.0, 4.0));
        let ours = Seat {
            out: -Vec3::X,
            ..pins(1.4, 4.0, true, true)
        };
        let theirs = pins(1.4, 4.0, false, false);
        let put = placed(&ours, &upper, &theirs, &stop, How::Straight);
        let falls = |put: &Placed| {
            let joint = put.joint.unwrap();
            let (_, turn) = joint.posed(Vec3::new(60.0, 0.0, 0.0));
            turn.transform_vector(Vec3::X).z
        };
        assert!(put.joint.unwrap().folds.unwrap() >= 90.0, "{:?}", put.joint);
        assert!(falls(&put) < 0.0);
        let there = (ours.moved(&put.m), upper.moved(&put.m));
        let all = ways(&there.0, &there.1, &theirs, &stop, put.joint);
        assert_eq!(all.len(), 2);
        assert!((all[1].m.transform_vector(Vec3::Y) + Vec3::Y).length() < 1.0e-9);
        assert!(falls(&all[1]) < 0.0);
    }

    /// With nothing in the way either will do, and a finger closes one way.
    #[test]
    fn a_hinge_folds_to_the_side_that_the_one_before_it_does() {
        let lower = block(Vec3::new(-20.0, -2.0, -2.0), Vec3::new(18.0, 4.0, 4.0));
        let upper = block(Vec3::new(2.0, -2.0, -2.0), Vec3::new(18.0, 4.0, 4.0));
        let ours = Seat {
            out: -Vec3::X,
            ..pins(1.4, 4.0, true, true)
        };
        let theirs = pins(1.4, 4.0, false, false);
        for x in [Vec3::Y, -Vec3::Y] {
            let before = Joint {
                x,
                folds: Some(90.0),
                ..Joint::new(Vec3::X * -20.0)
            };
            let put = placed(&ours, &upper, &theirs, &lower, How::Straight).folding_as(
                &before,
                &ours,
                upper.clone(),
                &theirs,
                &lower,
            );
            assert!(put.joint.unwrap().x.dot(x) > 0.999, "{x:?}");
            assert!((put.m.transform_point(ours.at) - theirs.at).length() < 1.0e-9);
        }
    }

    fn doc() -> Document<w3d_kernel_fake::FakeKernel> {
        Document::new(w3d_kernel_fake::FakeKernel::default())
    }

    #[test]
    fn a_part_put_on_another_hangs_from_it_and_one_undo_takes_it_off() {
        let mut doc = doc();
        let size = Vec3::new(2.0, 2.0, 2.0);
        let [palm, finger, tip, pin] =
            ["palm", "finger", "tip", "pin"].map(|n| doc.add_box(n, size).unwrap());
        let steps = |doc: &mut Document<_>| {
            let mut n = 0;
            while doc.undo().is_some() {
                n += 1;
            }
            (0..n).for_each(|_| assert!(doc.redo().is_some()));
            n
        };
        let before = steps(&mut doc);
        let along = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));
        let hinge = |x: f64| Placed {
            m: along,
            joint: Some(Joint {
                folds: Some(90.0),
                ..Joint::new(Vec3::new(x, 0.0, 0.0))
            }),
            made: None,
        };
        let (end, _) = doc.put_on(tip, finger, &[], &hinge(4.0)).unwrap();
        let (limb, _) = doc.put_on(finger, palm, &[pin], &hinge(3.0)).unwrap();
        assert_eq!(steps(&mut doc), before + 2);
        assert_eq!(doc.whole_of(tip), doc.whole_of(palm));
        assert_eq!(doc.parent_of(end), Some(limb));
        assert_eq!(doc.parent_of(pin), Some(limb));
        assert_eq!(doc.fixed_with(finger), doc.fixed_with(pin));
        assert_eq!(doc.fixed_with(tip), [tip]);
        // What hung from it went with it, and so did what was in it.
        let x = |doc: &Document<_>, id| doc.bounds(id).unwrap().center().x;
        let from = x(&doc, palm);
        assert!((x(&doc, tip) - from - 10.0).abs() < 1.0e-9);
        assert!((x(&doc, pin) - from - 5.0).abs() < 1.0e-9);
        assert!((doc.node(end).unwrap().joint.unwrap().at.x - 9.0).abs() < 1.0e-9);
        assert!(doc.put_on(palm, tip, &[], &hinge(0.0)).is_err());

        assert_eq!(doc.closed(&[limb]), Some((2, 0.0)));
        doc.close(&[limb], 0.5).unwrap();
        assert_eq!(steps(&mut doc), before + 3);
        let (many, share) = doc.closed(&[limb]).unwrap();
        assert!(many == 2 && (share - 0.5).abs() < 1.0e-9);
        // Folded 45 degrees on the palm: its own joint is where that takes it.
        let far = doc.node(end).unwrap().joint.unwrap().at - Vec3::new(3.0, 0.0, 0.0);
        assert!((far.length() - 6.0).abs() < 1.0e-9);
        doc.close(&[limb], 0.0).unwrap();
        assert!((doc.node(end).unwrap().joint.unwrap().at.x - 9.0).abs() < 1.0e-9);
        assert!((x(&doc, tip) - from - 10.0).abs() < 1.0e-6);
        (0..4).for_each(|_| assert!(doc.undo().is_some()));
        assert_eq!(doc.parent_of(finger), None);
        assert!((x(&doc, tip) - from).abs() < 1.0e-9);
    }
}
