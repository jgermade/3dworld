//! A ball on one part and the socket that grips it on another.
//!
//! Two parts that meet become two that turn about each other and can be
//! printed apart and pressed together. It is made of what every kernel has —
//! spheres, cylinders and booleans — so there is nothing new on the seam.

use crate::bench::{ASKEW, Bench, crossings, nearest};
use crate::document::{Document, NodeId, Result};
use w3d_kernel::{Body, BooleanOp, GeometryKernel, KernelError, Vec3};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BallJoint {
    pub at: Vec3,
    /// Of the ball.
    pub radius: f64,
    /// How much wider the socket is than the ball, across. Below nothing it
    /// grips, which is what holds a pose.
    pub fit: f64,
}

/// The mouth of the socket is this far past its middle, as a part of its
/// radius: past it, so that the ball stays in; not far, so that it goes in.
const MOUTH: f64 = 0.3;

impl BallJoint {
    pub fn socket(&self) -> f64 {
        self.radius + self.fit / 2.0
    }

    /// Of the outside of the socket.
    pub fn outside(&self) -> f64 {
        self.radius * 1.4
    }

    /// Of the hollow the socket turns in.
    pub fn room(&self) -> f64 {
        self.radius * 1.5
    }

    pub fn trouble(&self) -> Option<&'static str> {
        let numbers = [self.at.x, self.at.y, self.at.z, self.radius, self.fit];
        if !numbers.iter().all(|v| v.is_finite()) || self.radius <= 0.0 {
            Some("a ball needs a size")
        } else if self.socket() >= self.outside() || self.socket() < self.radius * 0.5 {
            Some("this fit leaves no socket round the ball")
        } else {
            None
        }
    }
}

/// How far off a part is from the middle of the ball, and which way.
#[derive(Clone, Copy)]
struct Off {
    way: Vec3,
    gap: f64,
}

/// The part with the ball: hollowed where the socket turns, then a neck out of
/// the hollow and the ball on it.
fn with_ball<K: GeometryKernel>(
    bench: &mut Bench<'_, K>,
    part: Body,
    off: Off,
    joint: &BallJoint,
) -> Result<Body> {
    let room = bench.ball(joint.room())?;
    let hollowed = bench.boolean(BooleanOp::Difference, part, room)?;
    if bench.kernel.bounds(hollowed)?.is_empty() {
        return Err(KernelError::Degenerate("the ball is too large for the part").into());
    }
    let reach = joint.room().max(off.gap) + joint.radius * 0.6;
    let neck = bench.rod(joint.radius * 0.5, off.way, 0.0, reach)?;
    let round = bench.ball(joint.radius)?;
    let pin = bench.boolean(BooleanOp::Union, round, neck)?;
    bench.boolean(BooleanOp::Union, hollowed, pin)
}

/// The other: a larger ball, hollow, open towards `mouth`, and slit so that it
/// gives as the ball goes in.
fn with_socket<K: GeometryKernel>(
    bench: &mut Bench<'_, K>,
    part: Body,
    off: Off,
    mouth: Vec3,
    joint: &BallJoint,
) -> Result<Body> {
    let r = joint.radius;
    let mut cup = bench.ball(joint.outside())?;
    if off.gap > joint.outside() {
        let arm = bench.rod(r, off.way, joint.socket(), off.gap + r * 0.6)?;
        cup = bench.boolean(BooleanOp::Union, cup, arm)?;
    }
    let full = bench.boolean(BooleanOp::Union, part, cup)?;
    let cut = joint.socket() * MOUTH;
    let way_in = bench.rod(joint.room(), mouth, cut, joint.room() * 2.0)?;
    let open = bench.boolean(BooleanOp::Difference, full, way_in)?;
    let hollow = bench.ball(joint.socket())?;
    let open = bench.boolean(BooleanOp::Difference, open, hollow)?;
    let slit = bench.slab(Vec3::new(r * 3.0, r * 0.3, r), mouth, r * 0.3)?;
    bench.boolean(BooleanOp::Difference, open, slit)
}

/// What is worn over a part of the joint: opened where the joint turns, towards
/// the other part, and where its own part reaches in to hold it.
fn opened<K: GeometryKernel>(
    bench: &mut Bench<'_, K>,
    worn: Body,
    off: Off,
    holds: f64,
    other: Vec3,
    joint: &BallJoint,
) -> Result<Body> {
    let room = joint.room();
    let turns = bench.ball(room)?;
    // A little narrower than the ball: one as wide only touches it, all the way
    // round, and what is cut there comes out with a crack in it.
    let way_out = bench.rod(room * 0.96, other, 0.0, room * 1.6)?;
    let reach = bench.rod(holds + joint.radius * 0.15, off.way, 0.0, room.max(off.gap))?;
    let mut left = worn;
    for hole in [turns, way_out, reach] {
        left = bench.less(left, hole)?;
    }
    if bench.kernel.bounds(left).is_ok_and(|b| !b.is_empty()) {
        Ok(left)
    } else {
        Err(KernelError::Degenerate("the ball is too large for the armour").into())
    }
}

impl<K: GeometryKernel> Document<K> {
    /// Where two parts meet: the middle of what their boxes share, or of the
    /// gap between them.
    pub fn meeting(&self, a: NodeId, b: NodeId) -> Result<Vec3> {
        let (a, b) = (self.dressed_bounds(a)?, self.dressed_bounds(b)?);
        let lo = Vec3::new(
            a.min.x.max(b.min.x),
            a.min.y.max(b.min.y),
            a.min.z.max(b.min.z),
        );
        let hi = Vec3::new(
            a.max.x.min(b.max.x),
            a.max.y.min(b.max.y),
            a.max.z.min(b.max.z),
        );
        Ok((lo + hi) * 0.5)
    }

    /// Gives `on` a ball and `under` the socket that grips it. Both keep their
    /// names, colours and places in the tree.
    ///
    /// A cut that a kernel cannot make one way it often can another, so a
    /// failure is only one once every way of placing the round pieces has failed.
    pub fn ball_joint(&mut self, on: NodeId, under: NodeId, joint: &BallJoint) -> Result<()> {
        let mut done = self.jointed(on, under, joint, ASKEW[0]);
        for &askew in &ASKEW[1..] {
            if done.is_ok() {
                break;
            }
            done = self.jointed(on, under, joint, askew);
        }
        done
    }

    fn jointed(&mut self, on: NodeId, under: NodeId, joint: &BallJoint, askew: Vec3) -> Result<()> {
        if let Some(why) = joint.trouble() {
            return Err(KernelError::Degenerate(why).into());
        }
        let c = joint.at;
        let worn = [self.worn_over(on), self.worn_over(under)];
        let way = |doc: &mut Self, id: NodeId, bare: bool| -> Result<Vec3> {
            // A frame is a bar, and is held by the nearest of it.
            let to = if bare {
                doc.bounds(id)?.center()
            } else {
                let c = joint.at;
                nearest(doc.mesh(id)?, c).unwrap_or(c)
            };
            (to - c).normalize(doc.tolerance().linear).ok_or_else(|| {
                KernelError::Degenerate("the ball is in the middle of the part").into()
            })
        };
        let to_ball = way(self, on, worn[0].is_empty())?;
        let to_socket = way(self, under, worn[1].is_empty())?;
        // How far the part is from the middle of the ball, if that is outside
        // it: what holds the ball has to get there.
        let away = |doc: &mut Self, id: NodeId, along: Vec3| -> Result<f64> {
            let far = crossings(doc.mesh(id)?, c, along);
            Ok(if far.len().is_multiple_of(2) {
                far.first().copied().unwrap_or(0.0)
            } else {
                0.0
            })
        };
        let (ball_gap, socket_gap) = (away(self, on, to_ball)?, away(self, under, to_socket)?);
        let (a, b) = (self.node(on)?.body, self.node(under)?.body);
        let mut over = Vec::new();
        for (ids, mine) in worn.iter().zip([true, false]) {
            for &id in ids {
                over.push((id, self.node(id)?.body, mine));
            }
        }
        let tolerance = self.tolerance();
        let mut bench = Bench {
            kernel: self.kernel_mut(),
            made: Vec::new(),
            at: c,
            askew,
            tolerance,
        };
        let off = |way, gap| Off { way, gap };
        let both = with_ball(&mut bench, a, off(to_ball, ball_gap), joint).and_then(|ball| {
            let under = off(to_socket, socket_gap);
            let socket = with_socket(&mut bench, b, under, to_ball, joint)?;
            let mut open = Vec::new();
            for (id, body, mine) in over {
                let (off, holds, other) = if mine {
                    (off(to_ball, ball_gap), joint.radius * 0.5, to_socket)
                } else {
                    (under, joint.radius, to_ball)
                };
                open.push((id, opened(&mut bench, body, off, holds, other, joint)?));
            }
            Ok((ball, socket, open))
        });
        // Whether it came to anything or not, so that they can be let go of.
        for body in bench.made {
            self.track(body);
        }
        let (with_ball, with_socket, open) = both?;
        // A cut that went wrong leaves a part in two, and says nothing of it.
        for (was, is) in [(a, with_ball), (b, with_socket)] {
            let kernel = self.kernel();
            if kernel.topology(is)?.solids > kernel.topology(was)?.solids {
                return Err(KernelError::Degenerate("a part comes out in two").into());
            }
        }

        self.begin_transaction("Ball joint");
        self.remake(on, "Ball", with_ball);
        self.remake(under, "Socket", with_socket);
        for (id, body) in open {
            self.remake(id, "Armour", body);
        }
        self.commit_transaction();
        Ok(())
    }
}
