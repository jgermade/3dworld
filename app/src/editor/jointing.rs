//! Making a ball joint: where, how large and how tight, before it is made.
//!
//! Nothing here calls the kernel. The ball is drawn where it would be, dragged
//! about and sized by sliding, and the solids are made once.

use super::{Drag, Editor};
use w3d_core::kernel::{GeometryKernel, Mat4, Vec3};
use w3d_core::{BallJoint, NodeId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jointing {
    /// The part that gets the ball.
    pub on: NodeId,
    /// The part that gets the socket.
    pub under: NodeId,
    pub joint: BallJoint,
    /// The largest ball worth offering for these two.
    pub largest: f64,
    held: Option<Vec3>,
    /// The pointer is where a press would take hold of it.
    pub over: bool,
}

/// What a printer has to leave for a ball to be gripped and still turn. Taken
/// as a part of the ball, and what a 6 mm one wants is a quarter of a
/// millimetre.
const GRIP: f64 = -0.25 / 6.0;

impl<K: GeometryKernel> Editor<K> {
    pub fn jointing(&self) -> Option<&Jointing> {
        self.jointing.as_ref()
    }

    /// The two solids that are chosen, an armoured part being its frame
    /// whichever piece of it was pressed.
    pub fn to_joint(&self) -> Option<[NodeId; 2]> {
        let [a, b] = self.selection()[..] else {
            return None;
        };
        let [a, b] = [a, b].map(|id| self.doc.frame_of(id));
        let solid = |id| self.doc.node(id).is_ok_and(|n| !n.is_group());
        (a != b && solid(a) && solid(b)).then_some([a, b])
    }

    pub(super) fn start_jointing(&mut self) -> Result<String, String> {
        let Some([on, under]) = self.to_joint() else {
            return Err(String::from("a ball joint is between two parts"));
        };
        let said = |e: w3d_core::DocumentError| e.to_string();
        let at = self.doc.meeting(on, under).map_err(said)?;
        let mut least = f64::INFINITY;
        for id in [on, under] {
            let size = self.doc.dressed_bounds(id).map_err(said)?.size();
            least = least.min(size.x).min(size.y).min(size.z);
        }
        let radius = least * 0.22;
        self.jointing = Some(Jointing {
            on,
            under,
            joint: BallJoint {
                at,
                radius,
                fit: 2.0 * radius * GRIP,
            },
            largest: least * 0.5,
            held: None,
            over: false,
        });
        Ok(String::from("drag the ball to where it should turn"))
    }

    pub(super) fn finish_jointing(&mut self) -> Result<String, String> {
        let Some(made) = self.jointing else {
            return Err(String::from("there is no joint being made"));
        };
        let twins = self.symmetry.then(|| self.opposite(made)).flatten();
        self.doc.begin_transaction("Ball joint");
        let mut done = self.doc.ball_joint(made.on, made.under, &made.joint);
        let one = done.is_ok();
        if let (true, Some(twin)) = (one, twins) {
            done = self.doc.ball_joint(twin.on, twin.under, &twin.joint);
        }
        self.doc.commit_transaction();
        if let Err(e) = done {
            // Both or neither.
            if one {
                self.doc.undo();
            }
            return Err(e.to_string());
        }
        self.jointing = None;
        // A limb that has no joint yet turns about this one: the one with more
        // parts to it, as an arm does on a chest, or the smaller of two, as a
        // head does.
        let sides = [(made.under, made.on), (made.on, made.under)];
        let limbs = sides.iter().filter_map(|&(id, other)| {
            let limb = self.limb_without(id, other)?;
            let size = self.bounds_under(&[limb]).ok()?.size();
            Some((
                limb,
                self.doc.bodies_under(&[limb]).len(),
                size.x * size.y * size.z,
            ))
        });
        let turns = limbs.min_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)));
        if let Some((limb, ..)) = turns {
            let joint = w3d_core::Joint::new(made.joint.at);
            self.doc.reopen_transaction();
            let _ = self.doc.set_joint(limb, Some(joint));
            self.doc.commit_transaction();
            return Ok(format!(
                "{} turns in {}, and {} bends there",
                self.name_of(made.on),
                self.name_of(made.under),
                self.name_of(limb)
            ));
        }
        Ok(format!(
            "{} turns in {}",
            self.name_of(made.on),
            self.name_of(made.under)
        ))
    }

    /// The outermost group round `id` that does not hold `other`, if it has no
    /// joint yet.
    fn limb_without(&self, id: NodeId, other: NodeId) -> Option<NodeId> {
        let mut found = None;
        let mut at = id;
        while let Some(up) = self.doc.parent_of(at) {
            if self.doc.bodies_under(&[up]).contains(&other) {
                break;
            }
            found = Some(up);
            at = up;
        }
        found.filter(|g| self.doc.node(*g).is_ok_and(|n| n.joint.is_none()))
    }

    /// The same joint on the other side, for a limb that has one and meets a
    /// part in the middle. Two limbs are followed by theirs without being told.
    fn opposite(&self, made: Jointing) -> Option<Jointing> {
        let [on, under] = [made.on, made.under].map(|id| self.twin(id));
        let (on, under) = match (on, under) {
            (Some(on), None) => (on, made.under),
            (None, Some(under)) => (made.on, under),
            _ => return None,
        };
        let at = made.joint.at;
        let joint = BallJoint {
            at: Vec3::new(-at.x, at.y, at.z),
            ..made.joint
        };
        Some(Jointing {
            on,
            under,
            joint,
            ..made
        })
    }

    fn is_on_ball(&self, x: f64, y: f64) -> bool {
        let (Some((from, along)), Some(made)) = (self.ray_at(x, y), &self.jointing) else {
            return false;
        };
        let to = made.joint.at - from;
        (to - along * to.dot(along)).length() <= made.joint.outside()
    }

    pub(super) fn hover_ball(&mut self, x: f64, y: f64) {
        let over = self.is_on_ball(x, y);
        if let Some(made) = &mut self.jointing {
            made.over = over;
        }
    }

    pub(super) fn grab_ball(&mut self, drag: &Drag) -> bool {
        if !self.is_on_ball(drag.start.0, drag.start.1) {
            return false;
        }
        let Some(made) = &mut self.jointing else {
            return false;
        };
        made.held = Some(made.joint.at);
        true
    }

    pub(super) fn drag_ball(&mut self, start: (f64, f64), to: (f64, f64)) -> bool {
        let Some(held) = self.jointing.and_then(|j| j.held) else {
            return false;
        };
        let (Some(a), Some(b)) = (self.across_view(start, held), self.across_view(to, held)) else {
            return true;
        };
        let at = self.joint_caught(held + (b - a));
        if let Some(made) = &mut self.jointing {
            made.joint.at = at;
        }
        true
    }

    pub(super) fn drop_ball(&mut self) -> bool {
        self.jointing
            .as_mut()
            .is_some_and(|j| j.held.take().is_some())
    }

    /// Under the pointer, as deep in the view as `depth` is.
    pub(super) fn across_view(&self, at: (f64, f64), depth: Vec3) -> Option<Vec3> {
        let (from, along) = self.ray_at(at.0, at.1)?;
        let ahead = (self.camera.target - self.camera.eye()).normalize(0.0)?;
        Some(from + along * ((depth - from).dot(ahead) / along.dot(ahead)))
    }

    /// The ball and the socket as rings to draw over the parts, the ball's
    /// first.
    pub fn joint_rings(&self) -> Vec<Vec<Vec3>> {
        let Some(made) = &self.jointing else {
            return Vec::new();
        };
        let ring = |radius: f64, u: Vec3, v: Vec3, m: &Mat4| -> Vec<Vec3> {
            (0..=40)
                .map(|i| {
                    let (sin, cos) = (f64::from(i) / 40.0 * core::f64::consts::TAU).sin_cos();
                    m.transform_point(made.joint.at + (u * cos + v * sin) * radius)
                })
                .collect()
        };
        let mut sides = vec![Mat4::IDENTITY];
        if self.symmetry && self.opposite(*made).is_some() {
            sides.push(Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)));
        }
        let ahead = (self.camera.target - self.camera.eye())
            .normalize(0.0)
            .unwrap_or(Vec3::Y);
        let side = ahead.cross(Vec3::Z).normalize(1.0e-3).unwrap_or(Vec3::X);
        let up = side.cross(ahead);
        let mut out = Vec::new();
        for m in &sides {
            out.push(ring(made.joint.radius, side, up, m));
            out.push(ring(made.joint.radius, Vec3::X, Vec3::Y, m));
            out.push(ring(made.joint.radius, Vec3::Y, Vec3::Z, m));
            out.push(ring(made.joint.outside(), side, up, m));
        }
        out
    }
}
