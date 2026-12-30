//! A ball on one part and the socket that grips it on another.
//!
//! Two parts that meet become two that turn about each other and can be
//! printed apart and pressed together. It is made of what every kernel has —
//! spheres, cylinders and booleans — so there is nothing new on the seam.

use crate::document::{Document, NodeId, Result};
use w3d_kernel::{Body, BooleanOp, GeometryKernel, KernelError, Mat4, Mesh, Tolerance, Vec3};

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

/// How far along a line each crossing of the solid is, nearest first.
fn crossings(mesh: &Mesh, from: Vec3, along: Vec3) -> Vec<f64> {
    let corner = |i: u32| {
        let [x, y, z] = mesh.positions[i as usize];
        Vec3::new(f64::from(x), f64::from(y), f64::from(z))
    };
    let mut out: Vec<f64> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.map(corner);
            let (ab, ac) = (b - a, c - a);
            let p = along.cross(ac);
            let det = ab.dot(p);
            if det == 0.0 {
                return None;
            }
            let to = from - a;
            let u = to.dot(p) / det;
            let q = to.cross(ab);
            let v = along.dot(q) / det;
            let far = ac.dot(q) / det;
            (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && far > 0.0).then_some(far)
        })
        .collect();
    out.sort_by(f64::total_cmp);
    out
}

/// Turns `Z` to `along`, and puts the origin at `at`.
fn standing(at: Vec3, along: Vec3) -> Mat4 {
    let aside = if along.z.abs() < 0.9 {
        Vec3::Z
    } else {
        Vec3::X
    };
    let x = aside.cross(along).normalize(0.0).unwrap_or(Vec3::X);
    let y = along.cross(x);
    Mat4([
        [x.x, y.x, along.x, at.x],
        [x.y, y.y, along.y, at.y],
        [x.z, y.z, along.z, at.z],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

/// The kernel, and every solid made with it on the way to the two wanted.
struct Bench<'a, K: GeometryKernel> {
    kernel: &'a mut K,
    made: Vec<Body>,
    /// The middle of the ball, which everything is placed from.
    at: Vec3,
    tolerance: Tolerance,
}

impl<K: GeometryKernel> Bench<'_, K> {
    fn put(&mut self, body: Body, m: &Mat4) -> Result<Body> {
        self.made.push(body);
        let body = self.kernel.transform(body, m)?;
        self.made.push(body);
        Ok(body)
    }

    fn ball(&mut self, radius: f64) -> Result<Body> {
        let body = self.kernel.create_sphere(radius)?;
        let from = self.kernel.bounds(body)?.center();
        self.put(body, &Mat4::from_translation(self.at - from))
    }

    /// From `start` to `end` along `way`, both from the middle of the ball.
    fn rod(&mut self, radius: f64, way: Vec3, start: f64, end: f64) -> Result<Body> {
        let body = self.kernel.create_cylinder(radius, end - start)?;
        let low = self.kernel.bounds(body)?;
        let foot = Vec3::new(low.center().x, low.center().y, low.min.z);
        let m = standing(self.at + way * start, way).mul(&Mat4::from_translation(foot * -1.0));
        self.put(body, &m)
    }

    fn slab(&mut self, size: Vec3, way: Vec3, along: f64) -> Result<Body> {
        let body = self.kernel.create_box(size)?;
        let from = self.kernel.bounds(body)?.center();
        let m = standing(self.at + way * along, way).mul(&Mat4::from_translation(from * -1.0));
        self.put(body, &m)
    }

    fn boolean(&mut self, op: BooleanOp, a: Body, b: Body) -> Result<Body> {
        let body = self.kernel.boolean(op, a, b, self.tolerance)?;
        self.made.push(body);
        Ok(body)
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

impl<K: GeometryKernel> Document<K> {
    /// Where two parts meet: the middle of what their boxes share, or of the
    /// gap between them.
    pub fn meeting(&self, a: NodeId, b: NodeId) -> Result<Vec3> {
        let (a, b) = (self.bounds(a)?, self.bounds(b)?);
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
    pub fn ball_joint(&mut self, on: NodeId, under: NodeId, joint: &BallJoint) -> Result<()> {
        if let Some(why) = joint.trouble() {
            return Err(KernelError::Degenerate(why).into());
        }
        let c = joint.at;
        let way = |doc: &Self, id: NodeId| -> Result<Vec3> {
            (doc.bounds(id)?.center() - c)
                .normalize(doc.tolerance().linear)
                .ok_or_else(|| {
                    KernelError::Degenerate("the ball is in the middle of the part").into()
                })
        };
        let (to_ball, to_socket) = (way(self, on)?, way(self, under)?);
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
        let tolerance = self.tolerance();
        let mut bench = Bench {
            kernel: self.kernel_mut(),
            made: Vec::new(),
            at: c,
            tolerance,
        };
        let off = |way, gap| Off { way, gap };
        let both = with_ball(&mut bench, a, off(to_ball, ball_gap), joint).and_then(|ball| {
            let under = off(to_socket, socket_gap);
            Ok((ball, with_socket(&mut bench, b, under, to_ball, joint)?))
        });
        // Whether it came to anything or not, so that they can be let go of.
        for body in bench.made {
            self.track(body);
        }
        let (with_ball, with_socket) = both?;

        self.begin_transaction("Ball joint");
        self.remake(on, "Ball", with_ball);
        self.remake(under, "Socket", with_socket);
        self.commit_transaction();
        Ok(())
    }
}
