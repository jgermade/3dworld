//! Putting one part on another where it was made to go: a ball in its hollow, or
//! two pins in theirs, and what turns there afterwards.

use std::collections::HashMap;

use w3d_kernel::{GeometryKernel, KernelError, Mat4, Vec3};

use crate::document::{Document, NodeId, Result};
use crate::joint::Joint;
use crate::reference::Piece;
use crate::round::{Round, rounds};

/// Where a part goes on another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    pub at: Vec3,
    pub radius: f64,
    /// Whether it takes the other, or goes in it.
    pub hollow: bool,
    /// Out of the part it is of, towards what goes on it.
    pub out: Vec3,
    pub hinge: Option<Pins>,
}

/// Two rounds that face away from each other, which is a hinge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pins {
    pub axis: Vec3,
    /// From the middle of one to that of the other.
    pub apart: f64,
}

/// How much of a sphere there is of what goes on a ball: less holds nothing.
const HELD: f64 = 0.12;
/// How parallel two pins are: the cosine of 15 degrees.
const IN_LINE: f64 = 0.965;
/// How much smaller than its hollow a ball is made, and how much larger where
/// it is to be tight.
const FITS: core::ops::RangeInclusive<f64> = 0.93..=1.075;

impl Seat {
    /// The same one after its part went somewhere.
    #[must_use]
    pub fn moved(&self, m: &Mat4) -> Self {
        Self {
            at: m.transform_point(self.at),
            out: m.transform_vector(self.out),
            hinge: self.hinge.map(|p| Pins {
                axis: m.transform_vector(p.axis),
                ..p
            }),
            ..*self
        }
    }

    /// Whether one goes in the other.
    pub fn fits(&self, other: &Self) -> bool {
        let (ball, hollow) = if self.hollow {
            (other, self)
        } else {
            (self, other)
        };
        let wide = match (self.hinge, other.hinge) {
            (Some(a), Some(b)) => (a.apart - b.apart).abs() < self.radius,
            (None, None) => true,
            _ => false,
        };
        wide && self.hollow != other.hollow && FITS.contains(&(ball.radius / hollow.radius))
    }
}

/// Every place of a part that another could go on.
pub fn seats(piece: &Piece) -> Vec<Seat> {
    let mut left = rounds(piece);
    let middle = piece.bounds().center();
    let mut out = Vec::new();
    let mut i = 0;
    while i < left.len() {
        let one = left[i];
        let pair = |other: &Round| {
            let line = (other.at - one.at).normalize(0.0);
            other.hollow == one.hollow
                && (other.radius - one.radius).abs() < one.radius * 0.03
                && one.open.dot(other.open) < -IN_LINE
                && line.is_some_and(|l| l.dot(one.open).abs() > IN_LINE)
        };
        let Some(j) = (i + 1..left.len()).find(|j| pair(&left[*j])) else {
            i += 1;
            continue;
        };
        let other = left.remove(j);
        left.remove(i);
        let along = other.at - one.at;
        let Some(axis) = along.normalize(0.0) else {
            continue;
        };
        let at = (one.at + other.at) * 0.5;
        let away = at - middle;
        out.push(Seat {
            at,
            radius: (one.radius + other.radius) * 0.5,
            hollow: one.hollow,
            out: (away - axis * away.dot(axis))
                .normalize(0.0)
                .unwrap_or(square_to(axis)),
            hinge: Some(Pins {
                axis,
                apart: along.length(),
            }),
        });
    }
    // Pins are thinner than what goes round them: two sides of a ball that is a
    // little wide of round are no pins.
    out.retain(|s: &Seat| {
        !left.iter().any(|r| {
            let same = r.hollow == s.hollow && (r.at - s.at).length() < r.radius * 0.2;
            same && r.share >= HELD && r.radius <= s.radius
        })
    });
    // What goes round pins, or round what they go in, looks like a ball as well,
    // and is none.
    let lug = |r: &Round, s: &Seat| {
        s.hinge.is_some_and(|p| {
            let to = r.at - s.at;
            let along = to.dot(p.axis);
            along.abs() < p.apart + r.radius && (to - p.axis * along).length() < r.radius * 0.5
        })
    };
    left.retain(|r| r.share >= HELD && (r.hollow || !out.iter().any(|s| lug(r, s))));
    out.extend(left.iter().map(|r| Seat {
        at: r.at,
        radius: r.radius,
        hollow: r.hollow,
        out: if r.hollow { r.open } else { -r.open },
        hinge: None,
    }));
    out
}

/// The one of the three axes that is most across a direction, made square to it.
fn square_to(way: Vec3) -> Vec3 {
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

/// What takes the part of `ours` to where it is on the part of `theirs`, turned
/// no more than it has to be, and the joint there.
pub fn placed(ours: &Seat, theirs: &Seat) -> (Mat4, Joint) {
    let away = -theirs.out;
    let (turn, x) = match (ours.hinge, theirs.hinge) {
        (Some(mine), Some(its)) => {
            // Either pin goes in either hollow.
            let ways = [its.axis, -its.axis].map(|axis| {
                let first = turn_to(mine.axis, axis);
                let out = first.transform_vector(ours.out);
                let angle = out.cross(away).dot(axis).atan2(out.dot(away));
                Mat4::from_axis_angle(axis, angle, 0.0).mul(&first)
            });
            let [a, b] = ways;
            (if kept(&a) >= kept(&b) { a } else { b }, its.axis)
        }
        _ => (turn_to(ours.out, away), square_to(theirs.out)),
    };
    let m = Mat4::from_translation(theirs.at)
        .mul(&turn)
        .mul(&Mat4::from_translation(-ours.at));
    let joint = Joint {
        x,
        z: theirs.out,
        ..Joint::new(theirs.at)
    };
    (m, joint)
}

/// How far a hinge is looked at, and by how much at a time.
const FURTHEST: f64 = 150.0;
const EACH: f64 = 5.0;

/// The same hinge, closing the way that it goes further before the two parts
/// are in each other, and as far as that. `ours` is already where it goes.
pub fn folding(joint: Joint, ours: &Piece, theirs: &Piece, seat: &Seat) -> Joint {
    let deep = seat.radius * 0.25;
    // Enough to know by, spread over all there are.
    let step = (ours.points.len() / 600).max(1);
    let near: Vec<Vec3> = ours.points.iter().copied().step_by(step).collect();
    let inside = |x: Vec3, angle: f64| {
        let turn = Mat4::from_axis_angle(x, angle.to_radians(), 0.0);
        let there = near
            .iter()
            .map(|p| joint.at + turn.transform_vector(*p - joint.at));
        there.filter(|p| theirs.holds(*p, deep)).count()
    };
    let at_rest = inside(joint.x, 0.0);
    let slack = at_rest + near.len() / 100;
    let far = |x: Vec3| {
        let mut angle = 0.0;
        while angle < FURTHEST && inside(x, angle + EACH) <= slack {
            angle += EACH;
        }
        angle
    };
    let (one, other) = (far(joint.x), far(-joint.x));
    let (x, most) = if one >= other {
        (joint.x, one)
    } else {
        (-joint.x, other)
    };
    Joint {
        x,
        folds: Some(if most > 0.0 { most } else { 90.0 }),
        ..joint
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

    /// Takes a part, with all that hangs from it, to where `m` puts it on `on`,
    /// where it turns about `joint`, and `inside` it whatever is held in it.
    /// Gives back the limb it is now.
    pub fn put_on(
        &mut self,
        part: NodeId,
        on: NodeId,
        inside: &[NodeId],
        m: &Mat4,
        joint: Joint,
    ) -> Result<NodeId> {
        let (ours, theirs) = (self.whole_of(part), self.whole_of(on));
        if ours == theirs {
            return Err(KernelError::Degenerate("the two are one already").into());
        }
        // Whatever a kernel may refuse comes first.
        let mut bodies = self.bodies_under(&[ours]);
        bodies.extend(self.bodies_under(inside));
        self.begin_transaction("Put together");
        for (i, &id) in bodies.iter().enumerate() {
            if let Err(e) = self.transform(id, m) {
                self.commit_transaction();
                if i > 0 {
                    self.undo();
                }
                return Err(e);
            }
        }
        let done = self.hung(ours, theirs, on, m, joint).and_then(|limb| {
            for id in inside {
                self.reparent(*id, Some(limb))?;
            }
            Ok(limb)
        });
        self.commit_transaction();
        done
    }

    fn hung(
        &mut self,
        ours: NodeId,
        theirs: NodeId,
        on: NodeId,
        m: &Mat4,
        joint: Joint,
    ) -> Result<NodeId> {
        self.carry_joints(&[ours], m)?;
        let limb = self.limb_of(ours)?;
        self.set_joint(limb, Some(joint))?;
        let holder = if on == theirs {
            self.limb_of(on)?
        } else {
            self.parent_of(on).unwrap_or(theirs)
        };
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
                if let Some(most) = joint.folds {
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
            hinge: None,
        }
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
            assert_eq!(small.fits(&other), fits, "{radius} {hollow}");
            assert_eq!(other.fits(&small), fits, "{radius} {hollow}");
        }
    }

    #[test]
    fn what_is_put_on_faces_what_it_is_on() {
        let ours = ball(Vec3::new(3.0, 1.0, 0.0), Vec3::Y, 5.0, false);
        let theirs = ball(Vec3::new(20.0, 0.0, 9.0), Vec3::Z, 5.0, true);
        let (m, joint) = placed(&ours, &theirs);
        assert!(m.is_rigid(1.0e-9) && joint.is_sound());
        assert!((m.transform_point(ours.at) - theirs.at).length() < 1.0e-9);
        assert!((m.transform_vector(ours.out) + theirs.out).length() < 1.0e-9);
        assert_eq!(joint.at, theirs.at);
    }

    /// Two bars that are on one line, with a stop behind: it folds the other way.
    #[test]
    fn a_hinge_goes_where_nothing_is_in_the_way() {
        let bar = |from: Vec3, size: Vec3| {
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
        };
        let lower = bar(Vec3::new(-20.0, -2.0, -2.0), Vec3::new(18.0, 4.0, 4.0));
        assert!((lower.volume() - 288.0).abs() < 1.0e-9);
        let upper = bar(Vec3::new(2.0, -2.0, -2.0), Vec3::new(18.0, 4.0, 4.0));
        // Above both.
        let mut stop = bar(Vec3::new(-20.0, -4.0, 2.5), Vec3::new(30.0, 8.0, 9.0));
        let first = stop.points.len() as u32;
        let more = lower.triangles.iter().map(|t| t.map(|i| i + first));
        stop.triangles.extend(more);
        stop.points.extend(&lower.points);
        let stop = Piece::new("", stop.points, stop.triangles);
        let seat = Seat {
            hinge: Some(Pins {
                axis: Vec3::Y,
                apart: 4.0,
            }),
            ..ball(Vec3::ZERO, Vec3::X, 2.0, true)
        };
        let joint = Joint {
            x: Vec3::Y,
            z: Vec3::X,
            ..Joint::new(Vec3::ZERO)
        };
        let made = folding(joint, &upper, &stop, &seat);
        let most = made.folds.unwrap();
        assert!(most >= 90.0, "{most}");
        let tip = made
            .posed(Vec3::new(60.0, 0.0, 0.0))
            .1
            .transform_vector(Vec3::X);
        assert!(tip.z < 0.0, "{tip:?}");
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
        let hinge = |x: f64| Joint {
            folds: Some(90.0),
            ..Joint::new(Vec3::new(x, 0.0, 0.0))
        };
        let end = doc.put_on(tip, finger, &[], &along, hinge(4.0)).unwrap();
        let limb = doc
            .put_on(finger, palm, &[pin], &along, hinge(3.0))
            .unwrap();
        assert_eq!(steps(&mut doc), before + 2);
        assert_eq!(doc.whole_of(tip), doc.whole_of(palm));
        assert_eq!(doc.parent_of(end), Some(limb));
        assert_eq!(doc.parent_of(pin), Some(limb));
        // What hung from it went with it, and so did what was in it.
        let x = |doc: &Document<_>, id| doc.bounds(id).unwrap().center().x;
        let from = x(&doc, palm);
        assert!((x(&doc, tip) - from - 10.0).abs() < 1.0e-9);
        assert!((x(&doc, pin) - from - 5.0).abs() < 1.0e-9);
        assert!((doc.node(end).unwrap().joint.unwrap().at.x - 9.0).abs() < 1.0e-9);
        assert!(doc.put_on(palm, tip, &[], &along, hinge(0.0)).is_err());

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
