//! Making a joint: where, how large, how tight and which way it folds, before it
//! is made.
//!
//! Two parts are joined by a ball, by a ball that folds to one side, or by a
//! hinge. One part is cut in two that fold on each other, wherever it is
//! pressed. Nothing here calls the kernel. The joint is drawn where it would be, dragged
//! about and sized by sliding, and the solids are made once.

use super::{Drag, Editor};
use w3d_core::kernel::{GeometryKernel, Mat4, Vec3};
use w3d_core::{BallJoint, Fold, Joint, NodeId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JointKind {
    /// Turns every way, and some way each.
    #[default]
    Ball,
    /// Turns every way a little, and to one side a lot.
    FoldingBall,
    /// Turns one way only.
    Hinge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jointing {
    /// The part that gets the ball, or the tongue of a hinge.
    pub on: NodeId,
    /// The part that gets the socket. The same one, for a part that is to be
    /// cut in two.
    pub under: NodeId,
    pub kind: JointKind,
    pub joint: BallJoint,
    pub fold: Fold,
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

/// How far a joint that folds goes unless it is told otherwise.
const FOLDS: [f64; 2] = [90.0, 100.0];

impl Jointing {
    /// Whether it is one part that is cut in two.
    pub fn is_cut(&self) -> bool {
        self.on == self.under
    }
}

/// Square to `way`, and as near to the front as that can be: it is where a
/// finger closes and an elbow bends.
fn forwards(way: Vec3) -> Vec3 {
    let front = if way.y.abs() > 0.7 * way.length() {
        -Vec3::Z
    } else {
        -Vec3::Y
    };
    let along = way.normalize(0.0).unwrap_or(Vec3::Z);
    (front - along * front.dot(along))
        .normalize(0.0)
        .unwrap_or(front)
}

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

    /// The one solid that is chosen, if a hinge can be cut into it.
    pub fn to_fold(&self) -> Option<NodeId> {
        let [id] = self.selection()[..] else {
            return None;
        };
        let bare = self.doc.frame_of(id) == id && self.doc.worn_over(id).is_empty();
        let solid = self.doc.node(id).is_ok_and(|n| !n.is_group());
        (bare && solid).then_some(id)
    }

    /// From one end of a part to the other, up if it can be: along what it was
    /// shaped from, or else the longest way of its box.
    fn length_of(&self, id: NodeId) -> Option<Vec3> {
        let node = self.doc.node(id).ok()?;
        let shaped = node.shape.as_ref().and_then(|s| {
            let (low, high) = s.sections.tips()?;
            Some(s.place.transform_point(high) - s.place.transform_point(low))
        });
        // A piece that was folded already lies the way its hinge says.
        let up = self.doc.parent_of(id);
        let beside = up.map_or(&[][..], |g| self.doc.children_of(g));
        let hinge = up.iter().chain(beside).find_map(|&g| {
            let joint = self.doc.node(g).ok()?.joint?;
            joint.folds.map(|_| joint.axes()[2])
        });
        if hinge.is_some() {
            return hinge;
        }
        let size = self.doc.dressed_bounds(id).ok()?.size();
        // Clay wider than it is high is a palm or a foot.
        let shaped = shaped.filter(|v| v.length() * 1.2 > size.x.max(size.y).max(size.z));
        let along = shaped.unwrap_or(if size.z >= size.x && size.z >= size.y {
            Vec3::Z
        } else if size.x >= size.y {
            Vec3::X
        } else {
            Vec3::Y
        });
        along.normalize(0.0)
    }

    fn start_cutting(&mut self, id: NodeId) -> Result<String, String> {
        let said = |e: w3d_core::DocumentError| e.to_string();
        let long = self.length_of(id).ok_or("this has no length to fold")?;
        let at = self.doc.bounds(id).map_err(said)?.center();
        // The end that moves is the one away from everything else.
        let others = self.doc.visible_bounds().center();
        let out = if long.dot(at - others) < -1.0e-6 * long.length() {
            -long
        } else {
            long
        };
        let fold = Fold {
            way: -out,
            towards: forwards(out),
            most: FOLDS[1],
        };
        let Some(girth) = self.doc.girth(id, at, &fold).map_err(said)? else {
            return Err(String::from("there is nothing in the middle of this part"));
        };
        self.jointing = Some(Jointing {
            on: id,
            under: id,
            kind: JointKind::Hinge,
            joint: BallJoint {
                at: girth.middle,
                radius: girth.deep * 0.9,
                fit: 0.0,
            },
            fold,
            largest: girth.deep,
            held: None,
            over: false,
        });
        Ok(String::from("press where it should fold"))
    }

    pub(super) fn set_joint_kind(&mut self, kind: JointKind) -> Result<String, String> {
        let Some(mut made) = self.jointing else {
            return Err(String::from("there is no joint being made"));
        };
        if made.is_cut() {
            return Err(String::from("one part can only be given a hinge"));
        }
        made.kind = kind;
        let least = made.largest * 2.0;
        (made.joint.radius, made.joint.fit) = match kind {
            JointKind::Ball => (least * 0.22, 2.0 * least * 0.22 * GRIP),
            JointKind::FoldingBall => (least * 0.34, 2.0 * least * 0.34 * GRIP),
            JointKind::Hinge => (least * 0.42, 0.0),
        };
        made.fold.most = FOLDS[usize::from(kind == JointKind::Hinge)];
        self.jointing = Some(made);
        self.joint_kind = kind;
        Ok(String::from(match kind {
            JointKind::Ball => "a ball, which turns every way",
            JointKind::FoldingBall => "a ball that folds to one side",
            JointKind::Hinge => "a hinge, which folds one way",
        }))
    }

    /// Folds a quarter further round.
    pub(super) fn turn_fold(&mut self) -> Result<String, String> {
        let Some(made) = &mut self.jointing else {
            return Err(String::from("there is no joint being made"));
        };
        made.fold.towards = made.fold.way.cross(made.fold.towards);
        Ok(String::from("it folds another way"))
    }

    pub(super) fn swap_joint(&mut self) -> Result<String, String> {
        let Some(made) = &mut self.jointing else {
            return Err(String::from("there is no joint being made"));
        };
        made.fold.way = -made.fold.way;
        if made.is_cut() {
            return Ok(String::from("the other end moves"));
        }
        (made.on, made.under) = (made.under, made.on);
        let on = made.on;
        Ok(format!("the ball is on {}", self.name_of(on)))
    }

    /// Where a joint in one part goes: the middle of it, at that height.
    fn within(&mut self, made: &Jointing, at: Vec3) -> Option<Vec3> {
        let girth = self.doc.girth(made.on, at, &made.fold).ok()??;
        Some(girth.middle)
    }

    pub(super) fn start_jointing(&mut self) -> Result<String, String> {
        if let Some(id) = self.to_fold() {
            return self.start_cutting(id);
        }
        let Some([on, under]) = self.to_joint() else {
            return Err(String::from("a joint is in one part or between two"));
        };
        let said = |e: w3d_core::DocumentError| e.to_string();
        let at = self.doc.meeting(on, under).map_err(said)?;
        let mut least = f64::INFINITY;
        for id in [on, under] {
            let size = self.doc.dressed_bounds(id).map_err(said)?.size();
            least = least.min(size.x).min(size.y).min(size.z);
        }
        let radius = least * 0.22;
        // The smaller of them is the one that moves, and it lies along itself.
        let volume = |id| {
            self.doc.dressed_bounds(id).map_or(0.0, |b| {
                let s = b.size();
                s.x * s.y * s.z
            })
        };
        let limb = if volume(on) < volume(under) {
            on
        } else {
            under
        };
        let out = self.length_of(limb).unwrap_or(Vec3::Z);
        let to = self.doc.dressed_bounds(limb).map_err(said)?.center() - at;
        let out = if out.dot(to) < 0.0 { -out } else { out };
        self.jointing = Some(Jointing {
            on,
            under,
            kind: JointKind::Ball,
            joint: BallJoint {
                at,
                radius,
                fit: 2.0 * radius * GRIP,
            },
            fold: Fold {
                way: if limb == on { out } else { -out },
                towards: forwards(out),
                most: FOLDS[0],
            },
            largest: least * 0.5,
            held: None,
            over: false,
        });
        // The last kind that was used is the likeliest.
        self.set_joint_kind(self.joint_kind)?;
        Ok(String::from("drag the ball to where it should turn"))
    }

    pub(super) fn finish_jointing(&mut self) -> Result<String, String> {
        let Some(made) = self.jointing else {
            return Err(String::from("there is no joint being made"));
        };
        let twins = self.symmetry.then(|| self.opposite(made)).flatten();
        self.doc.begin_transaction("Joint");
        let mut done = self.make_joint(&made);
        let one = done.is_ok();
        if let (true, Some(twin)) = (one, twins) {
            done = done.and_then(|far| self.make_joint(&twin).map(|_| far));
        }
        self.doc.commit_transaction();
        let far = match done {
            Ok(far) => far,
            Err(e) => {
                // Both or neither.
                if one {
                    self.doc.undo();
                }
                return Err(e.to_string());
            }
        };
        self.jointing = None;
        if made.is_cut() {
            // The rest of a finger is what is folded next.
            self.doc.clear_selection();
            let _ = self.doc.select(far);
            let (far, near) = (self.name_of(far), self.name_of(made.on));
            return Ok(format!("{far} folds on {near}"));
        }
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
            let at = made.joint.at;
            let own = self.doc.bodies_under(&[limb]).contains(&made.on);
            let out = made.fold.way * if own { 1.0 } else { -1.0 };
            let joint = match made.kind {
                JointKind::Ball => Joint::new(at),
                JointKind::FoldingBall => made.fold.joint(at, out),
                JointKind::Hinge => Joint {
                    folds: Some(made.fold.most),
                    ..made.fold.joint(at, out)
                },
            };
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

    /// What the kernel is asked for: the part that moves, if it is a new one.
    fn make_joint(&mut self, made: &Jointing) -> w3d_core::document::Result<NodeId> {
        let Jointing { on, under, .. } = *made;
        let (joint, fold) = (&made.joint, &made.fold);
        if made.is_cut() {
            return self.doc.hinge_in(on, joint, fold);
        }
        match made.kind {
            JointKind::Ball => self.doc.ball_joint(on, under, joint),
            JointKind::FoldingBall => self.doc.folding_ball(on, under, joint, fold),
            JointKind::Hinge => self.doc.hinge(on, under, joint, fold),
        }
        .map(|()| under)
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
            (Some(on), Some(under)) if made.is_cut() => (on, under),
            _ => return None,
        };
        let there = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
        let joint = BallJoint {
            at: there(made.joint.at),
            ..made.joint
        };
        let fold = Fold {
            way: there(made.fold.way),
            towards: there(made.fold.towards),
            ..made.fold
        };
        Some(Jointing {
            on,
            under,
            joint,
            fold,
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
        if let Some(made) = self.jointing.filter(Jointing::is_cut) {
            // Into one part it goes wherever that is pressed.
            let on = self.surface_of(drag.start.0, drag.start.1, vec![made.on]);
            let Some(at) = on.and_then(|(_, (at, _))| {
                // As far along as that, and on the line it is on now.
                let along = made.fold.way;
                let at = made.joint.at + along * (at - made.joint.at).dot(along);
                self.within(&made, at)
            }) else {
                return false;
            };
            if let Some(made) = &mut self.jointing {
                made.joint.at = at;
            }
        } else if !self.is_on_ball(drag.start.0, drag.start.1) {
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
        let at = match self.jointing.filter(Jointing::is_cut) {
            Some(made) => {
                let along = made.fold.way;
                let at = held + along * (b - a).dot(along);
                // Past the end there is no part to be in.
                match self.within(&made, at) {
                    Some(at) => at,
                    None => return true,
                }
            }
            None => self.joint_caught(held + (b - a)),
        };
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
        let flat = made.kind == JointKind::Hinge;
        let (r, way, towards) = (made.joint.radius, made.fold.way, made.fold.towards);
        for m in &sides {
            out.push(ring(r, side, up, m));
            if flat {
                // What it turns about, seen from its side.
                out.push(ring(r, way, towards, m));
                out.push(ring(r * 0.35, way, towards, m));
            } else {
                out.push(ring(r, Vec3::X, Vec3::Y, m));
                out.push(ring(r, Vec3::Y, Vec3::Z, m));
            }
            out.push(ring(made.joint.outside(), side, up, m));
        }
        out
    }

    /// Where what moves goes, for a joint that folds: from straight, round to as
    /// far as it closes, and an arrow at the end.
    pub fn fold_path(&self) -> Vec<Vec<Vec3>> {
        let Some(made) = self.jointing.filter(|j| j.kind != JointKind::Ball) else {
            return Vec::new();
        };
        let mut all = vec![made];
        all.extend(self.symmetry.then(|| self.opposite(made)).flatten());
        let mut out = Vec::new();
        for made in all {
            let (at, r, way) = (made.joint.at, made.joint.radius * 2.6, made.fold.way);
            let most = made.fold.most.to_radians();
            let on = |angle: f64, far: f64| {
                let (sin, cos) = angle.sin_cos();
                at + (made.fold.towards * sin - way * cos) * (r * far)
            };
            out.push(vec![at, on(0.0, 1.0)]);
            out.push(
                (0..=24)
                    .map(|i| on(most * f64::from(i) / 24.0, 1.0))
                    .collect(),
            );
            let back = most - 0.16;
            out.push(vec![on(back, 0.88), on(most, 1.0), on(back, 1.12)]);
        }
        out
    }
}
