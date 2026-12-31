//! What goes between two parts that do not go on each other as they are: the soft
//! link that two forks hold, the sleeve round a peg that is thinner than its hole,
//! the cup a ball sits in. Made to the measure of the two, and of nothing else.

use w3d_kernel::{BooleanOp, GeometryKernel, KernelError, Mat4, Vec3};

use crate::document::{Document, NodeId, Result};
use crate::fitting::{Between, Hold, Pins, Seat, square_to, twist};
use crate::joint::Joint;
use crate::reference::Piece;

/// Something to be made, where the two parts are when they are together.
#[derive(Clone, Debug)]
pub struct Made {
    pub name: &'static str,
    /// Put together in that order, or cut out of what there is.
    solids: Vec<(BooleanOp, Solid, Mat4)>,
    pub on: On,
    /// Where the part that moves turns.
    pub joint: Joint,
}

/// Which of the two it moves with.
#[derive(Clone, Copy, Debug)]
pub enum On {
    Theirs,
    Ours,
    /// With neither: it turns on theirs, and ours on it.
    Between(Joint),
}

#[derive(Clone, Copy, Debug)]
enum Solid {
    Ball(f64),
    /// Along Z.
    Drum(f64, f64),
    Block(Vec3),
}

/// How much is left free between what is made and what it goes in or round, for
/// its size.
const FREE: f64 = 0.012;
/// How far into its cup the middle of a ball is, for its radius: past that the cup
/// closes over it, and it stays in.
const DEEP: f64 = 0.35;
/// The wall of a cup that nothing else gives a size to, for the radius of its ball.
const WALL: f64 = 0.3;

/// How far out of theirs ours is.
pub fn gap(between: Between, ours: (&Seat, &Piece), theirs: (&Seat, &Piece)) -> f64 {
    let ((ours, mine), (theirs, its)) = (ours, theirs);
    let [a, b] = [ours, theirs].map(|s| match s.hold {
        Hold::Pins(p) => p.past,
        Hold::Ball { .. } => s.radius * (1.0 + WALL),
        Hold::Bar { .. } => 0.0,
    });
    match between {
        Between::Link => (a + b) * 1.03,
        Between::Arm => {
            let (fork, piece, ball) = if ours.hollow {
                (ours, mine, theirs)
            } else {
                (theirs, its, ours)
            };
            nearest(fork, piece, ball.radius * (1.0 + WALL)).min((a + b) * 1.03)
        }
        // Enough of it in the hole, and the rest stands out.
        Between::Sleeve => {
            let (peg, hole) = if ours.hollow {
                (theirs, ours)
            } else {
                (ours, theirs)
            };
            (peg.long() - hole.long()).max(0.0)
        }
        Between::Cup => {
            let ball = if ours.hollow { theirs } else { ours };
            -ball.radius * DEEP
        }
        Between::Rotor => {
            let (peg, fork) = if ours.hollow {
                (theirs, ours)
            } else {
                (ours, theirs)
            };
            let Hold::Pins(pins) = fork.hold else {
                return 0.0;
            };
            (peg.long() - disc(fork.radius, &pins) * 0.9).max(pins.past * 1.03)
        }
    }
}

/// How near to a fork the middle of a cup can be, before the cup is in the part that
/// the fork is of.
fn nearest(fork: &Seat, piece: &Piece, cup: f64) -> f64 {
    let Hold::Pins(pins) = fork.hold else {
        return f64::INFINITY;
    };
    let side = pins.axis.cross(fork.out);
    let least = fork.radius + cup;
    let clear = |gap: &f64| {
        let at = fork.at + fork.out * *gap;
        (0..24).all(|i| {
            let (s, c) = (f64::from(i) / 24.0 * core::f64::consts::TAU).sin_cos();
            let way = pins.axis * c + side * s;
            [0.0, 0.5, 1.0].iter().all(|back| {
                let p = at + way * (cup * 1.08) - fork.out * (cup * back);
                !piece.holds(p, 0.0)
            })
        })
    };
    let mut all = (0..30).map(|i| least + cup * 0.15 * f64::from(i));
    all.find(clear).unwrap_or(f64::INFINITY)
}

/// How large what turns in a fork can be.
fn disc(radius: f64, pins: &Pins) -> f64 {
    (pins.room * 0.95).max(radius * 1.15)
}

/// The axes that take Z to `z` and X to `x`, at a point.
fn frame(at: Vec3, x: Vec3, z: Vec3) -> Mat4 {
    let y = z.cross(x);
    Mat4([
        [x.x, y.x, z.x, at.x],
        [x.y, y.y, z.y, at.y],
        [x.z, y.z, z.z, at.z],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

fn along(at: Vec3, z: Vec3) -> Mat4 {
    frame(at, square_to(z), z)
}

/// The disc that a fork holds, without what holds it.
fn eye(fork: &Seat, pins: &Pins, out: &mut Vec<(BooleanOp, Solid, Mat4)>) {
    let wide = pins.apart * (1.0 - FREE * 2.0);
    let round = Solid::Drum(disc(fork.radius, pins), wide);
    out.push((BooleanOp::Union, round, along(fork.at, pins.axis)));
}

/// What a fork holds it by: dimples for its studs, or studs for its dimples.
fn pinned(fork: &Seat, pins: &Pins, out: &mut Vec<(BooleanOp, Solid, Mat4)>) {
    let half = pins.apart / 2.0;
    if fork.hollow {
        // Right across it, so that no face of the one lies on one of the other.
        let long = (half + pins.high * 0.85) * 2.0;
        let stud = Solid::Drum(fork.radius * 0.82, long);
        out.push((BooleanOp::Union, stud, along(fork.at, pins.axis)));
    } else {
        for way in [pins.axis, -pins.axis] {
            let deep = pins.high * 1.15;
            let at = fork.at + way * half;
            let dimple = Solid::Drum(fork.radius * (1.0 + FREE * 2.0), deep * 2.0);
            out.push((BooleanOp::Difference, dimple, along(at, way)));
        }
    }
}

fn hinge(fork: &Seat, pins: &Pins) -> Joint {
    Joint {
        x: pins.axis,
        z: fork.out,
        folds: Some(90.0),
        ..Joint::new(fork.at)
    }
}

/// Free to turn every way about a ball.
fn free(ball: &Seat) -> Joint {
    Joint {
        x: square_to(ball.out),
        z: ball.out,
        ..Joint::new(ball.at)
    }
}

/// What it takes, with `ours` already where it goes.
pub fn made(between: Between, ours: &Seat, theirs: &Seat) -> Made {
    use BooleanOp::{Difference, Union};
    let mut solids = Vec::new();
    let (goes_in, takes) = if ours.hollow {
        (theirs, ours)
    } else {
        (ours, theirs)
    };
    // The part whose hole is filled is the one that keeps what fills it.
    let filled = if ours.hollow { On::Ours } else { On::Theirs };
    let pins = |s: &Seat| match s.hold {
        Hold::Pins(p) => Some(p),
        _ => None,
    };
    let tight = 1.0 - FREE;
    let loose = 1.0 + FREE;
    match between {
        Between::Sleeve => {
            let long = goes_in.long().min(takes.long()) * 0.97;
            let mid = takes.at - takes.out * (long / 2.0);
            let m = along(mid, takes.out);
            solids.push((Union, Solid::Drum(takes.radius * tight, long), m));
            solids.push((
                Difference,
                Solid::Drum(goes_in.radius * loose, long * 1.5),
                m,
            ));
            Made {
                name: "Sleeve",
                solids,
                on: filled,
                joint: twist(takes.at, takes.out),
            }
        }
        Between::Cup => {
            let long = takes.long() * 0.97;
            let mid = takes.at - takes.out * (long / 2.0);
            let hollow = Solid::Ball(goes_in.radius * loose);
            let m = along(mid, takes.out);
            solids.push((Union, Solid::Drum(takes.radius * tight, long), m));
            solids.push((Difference, hollow, along(goes_in.at, takes.out)));
            Made {
                name: "Cup",
                solids,
                on: filled,
                joint: free(goes_in),
            }
        }
        Between::Link => {
            let (Some(a), Some(b)) = (pins(ours), pins(theirs)) else {
                return Made::nothing(ours);
            };
            eye(theirs, &b, &mut solids);
            eye(ours, &a, &mut solids);
            let to = ours.at - theirs.at;
            let z = to.normalize(0.0).unwrap_or(theirs.out);
            let crossed = a.axis.dot(b.axis).abs() < 0.5;
            let [ta, tb] = [a.apart, b.apart].map(|t| t * (1.0 - FREE * 3.0));
            let narrow = disc(ours.radius, &a).min(disc(theirs.radius, &b));
            let x = (b.axis - z * b.axis.dot(z))
                .normalize(0.0)
                .unwrap_or(square_to(z));
            let size = if crossed {
                Vec3::new(tb, ta, to.length())
            } else {
                Vec3::new(ta.min(tb), narrow * 1.3, to.length())
            };
            let mid = (ours.at + theirs.at) * 0.5;
            solids.push((Union, Solid::Block(size), frame(mid, x, z)));
            pinned(theirs, &b, &mut solids);
            pinned(ours, &a, &mut solids);
            Made {
                name: "Link",
                solids,
                on: On::Between(hinge(theirs, &b)),
                joint: hinge(ours, &a),
            }
        }
        Between::Arm | Between::Rotor => {
            let (fork, other) = if pins(ours).is_some() {
                (ours, theirs)
            } else {
                (theirs, ours)
            };
            let Some(p) = pins(fork) else {
                return Made::nothing(ours);
            };
            eye(fork, &p, &mut solids);
            let to = other.at - fork.at;
            let z = to.normalize(0.0).unwrap_or(fork.out);
            let (name, there) = if between == Between::Arm {
                // The body of the cup, and what joins it to the disc.
                let r = other.radius;
                let body = Solid::Drum(r * (1.0 + WALL), r * (1.0 + WALL + DEEP));
                let from = other.at - z * (r * (1.0 + WALL));
                let mid = (from + other.at + z * (r * DEEP)) * 0.5;
                solids.push((Union, body, along(mid, z)));
                let long = (from - fork.at).dot(z) + r * WALL / 2.0;
                let x = (p.axis - z * p.axis.dot(z))
                    .normalize(0.0)
                    .unwrap_or(square_to(z));
                let wide = disc(fork.radius, &p) * 1.4;
                let neck = Vec3::new(p.apart * (1.0 - FREE * 3.0), wide, long);
                let at = fork.at + z * (long / 2.0);
                solids.push((Union, Solid::Block(neck), frame(at, x, z)));
                pinned(fork, &p, &mut solids);
                let hollow = Solid::Ball(r * loose);
                solids.push((Difference, hollow, along(other.at, z)));
                ("Arm", free(other))
            } else {
                // Right through, however long the peg is.
                let long = disc(fork.radius, &p) * 4.0;
                let hole = Solid::Drum(other.radius * loose, long);
                pinned(fork, &p, &mut solids);
                solids.push((Difference, hole, along(fork.at, z)));
                ("Rotor", twist(other.at, other.out))
            };
            let turns = hinge(fork, &p);
            let (on, joint) = if pins(ours).is_some() {
                (On::Between(there), turns)
            } else {
                (On::Between(turns), there)
            };
            Made {
                name,
                solids,
                on,
                joint,
            }
        }
    }
}

impl Made {
    fn nothing(ours: &Seat) -> Self {
        Self {
            name: "Link",
            solids: Vec::new(),
            on: On::Theirs,
            joint: Joint::new(ours.at),
        }
    }
}

/// What is made is shown in another colour than what was there.
const COLOR: [u8; 3] = [224, 142, 54];

impl<K: GeometryKernel> Document<K> {
    pub(crate) fn add_made(&mut self, made: &Made) -> Result<NodeId> {
        let named = |n: &str| n.starts_with(made.name);
        let made_before = self
            .nodes()
            .filter(|(_, n)| !n.is_group() && named(&n.name));
        let many = made_before.count();
        let mut all: Option<NodeId> = None;
        for (op, solid, m) in &made.solids {
            let name = made.name;
            let id = match *solid {
                Solid::Ball(r) => self.add_sphere(name, r)?,
                Solid::Drum(r, h) => self.add_cylinder(name, r, h)?,
                Solid::Block(size) => self.add_box(name, size)?,
            };
            self.transform(id, m)?;
            all = Some(match all {
                Some(all) => self.boolean(*op, all, id)?,
                None => id,
            });
        }
        let id = all.ok_or(KernelError::Degenerate("there is nothing to make"))?;
        self.rename(id, format!("{} {}", made.name, many + 1))?;
        self.set_color(id, Some(COLOR))?;
        Ok(id)
    }
}
