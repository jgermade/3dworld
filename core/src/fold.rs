//! Joints that fold one way: a hinge, and a ball let out to one side.
//!
//! What lets a finger close is not the pin. It is that both parts are cut away
//! slantwise on the side they fold to, each by half of how far they go: folded
//! that far the two cuts meet, and before that nothing does.

use crate::armour::{numbered, piece};
use crate::ball::BallJoint;
use crate::bench::{ASKEW, Bench, crossings};
use crate::document::{Document, Node, NodeId, Result};
use crate::joint::Joint;
use w3d_kernel::{Body, BooleanOp, GeometryKernel, KernelError, Mat4, Mesh, Vec3};

/// Which way two parts fold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fold {
    /// From the joint to the part with the ball, or with the tongue.
    pub way: Vec3,
    /// The side they close on. Square to `way`.
    pub towards: Vec3,
    /// How far, in degrees, from straight.
    pub most: f64,
}

/// The mouth of a socket is this far past its middle, as a part of its radius.
const MOUTH: f64 = 0.3;

/// Of what is round, how much more room it turns in.
const ROOM: f64 = 1.07;

/// How much of the width of a hinge its tongue is. A finger that was measured
/// has 3.0 mm in 7.5.
const TONGUE: f64 = 0.4;

impl Fold {
    /// The line it turns about: turned about this from straight, `on` stays and
    /// the other goes `towards`.
    pub fn across(&self) -> Vec3 {
        self.towards.cross(self.way)
    }

    /// The same fold with its sides square to each other.
    pub fn squared(&self) -> Option<Self> {
        let way = self.way.normalize(0.0)?;
        let towards = (self.towards - way * self.towards.dot(way)).normalize(1.0e-6)?;
        let most = self
            .most
            .is_finite()
            .then(|| self.most.clamp(10.0, 150.0))?;
        Some(Self { way, towards, most })
    }

    /// What a limb that goes `out` from here turns about: *X* closes it.
    pub fn joint(&self, at: Vec3, out: Vec3) -> Joint {
        Joint {
            x: out.cross(self.towards),
            z: out,
            ..Joint::new(at)
        }
    }
}

/// One of the two parts, in axes where it is above the joint and folds to `Y`.
struct Side {
    axes: Mat4,
    slanted: Mat4,
    /// Half as wide as what is cut away has to be, and as far as it goes.
    wide: f64,
    far: f64,
}

impl Side {
    fn new(at: Vec3, fold: &Fold, own: f64, wide: f64, far: f64) -> Self {
        let (up, y) = (fold.way * own, fold.towards);
        let x = y.cross(up);
        let of = |y: Vec3, z: Vec3| {
            Mat4([
                [x.x, y.x, z.x, at.x],
                [x.y, y.y, z.y, at.y],
                [x.z, y.z, z.z, at.z],
                [0.0, 0.0, 0.0, 1.0],
            ])
        };
        let (sin, cos) = (fold.most.to_radians() / 2.0).sin_cos();
        Self {
            axes: of(y, up),
            slanted: of(y * cos + up * sin, up * cos - y * sin),
            wide,
            far,
        }
    }

    /// Takes away what is less than `from` past the joint, on its slant too.
    fn cut<K: GeometryKernel>(
        &self,
        bench: &mut Bench<'_, K>,
        mut part: Body,
        from: f64,
    ) -> Result<Body> {
        let low = Vec3::new(-self.wide, -self.far, -self.far);
        let high = Vec3::new(self.wide, self.far, from);
        for m in [&self.axes, &self.slanted] {
            let gone = bench.block(low, high, m)?;
            part = bench.less(part, gone)?;
        }
        Ok(part)
    }
}

/// How wide a part is each way across a line through it, nearest side first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Girth {
    pub middle: Vec3,
    /// Half of it.
    pub wide: f64,
    pub deep: f64,
}

struct Hinge {
    radius: f64,
    room: f64,
    half: f64,
    tongue: f64,
    slot: f64,
    /// What keeps it together: a round stud on each side of the tongue.
    stud: f64,
    stands: f64,
    gap: f64,
}

impl Hinge {
    fn new(joint: &BallJoint, half: f64) -> Self {
        let tongue = half * TONGUE;
        Self {
            radius: joint.radius,
            room: joint.radius * ROOM,
            half,
            tongue,
            slot: tongue + joint.fit / 2.0,
            stud: half * 0.34,
            stands: half * 0.12,
            gap: joint.radius * 0.03,
        }
    }

    fn studs<K: GeometryKernel>(
        &self,
        bench: &mut Bench<'_, K>,
        across: Vec3,
        wall: f64,
        larger: f64,
    ) -> Result<[Body; 2]> {
        let at = bench.at;
        let mut one = |way: f64| {
            bench.at = at + across * (way * (wall + self.stands - self.stud));
            bench.ball(self.stud * larger)
        };
        let both = [one(1.0), one(-1.0)];
        bench.at = at;
        let [a, b] = both;
        Ok([a?, b?])
    }

    /// The part with the tongue. `bar` goes that far into it, where there is
    /// something to hold it.
    fn tongue<K: GeometryKernel>(
        &self,
        bench: &mut Bench<'_, K>,
        part: Body,
        side: &Side,
        across: Vec3,
        bar: f64,
    ) -> Result<Body> {
        let part = side.cut(bench, part, self.gap)?;
        let room = bench.rod(self.room, across, -side.wide, side.wide)?;
        let part = bench.less(part, room)?;
        let mut made = bench.rod(self.radius * 0.97, across, -self.tongue, self.tongue)?;
        let (thin, deep) = (self.tongue * 0.98, self.radius * 0.5);
        let low = Vec3::new(-thin, -deep, 0.0);
        let bar = bench.block(low, Vec3::new(thin, deep, bar), &side.axes)?;
        for more in core::iter::once(bar).chain(self.studs(bench, across, self.tongue, 1.0)?) {
            made = bench.boolean(BooleanOp::Union, made, more)?;
        }
        bench.boolean(BooleanOp::Union, part, made)
    }

    /// The part with the two cheeks the tongue goes between.
    fn cheeks<K: GeometryKernel>(
        &self,
        bench: &mut Bench<'_, K>,
        part: Body,
        side: &Side,
        across: Vec3,
        arm: Option<f64>,
    ) -> Result<Body> {
        let mut part = side.cut(bench, part, self.gap)?;
        let round = bench.rod(self.radius, across, -self.half, self.half)?;
        let mut made = round;
        if let Some(arm) = arm {
            let (wide, deep) = (self.half * 0.98, self.radius * 0.5);
            let low = Vec3::new(-wide, -deep, 0.0);
            let arm = bench.block(low, Vec3::new(wide, deep, arm), &side.axes)?;
            made = bench.boolean(BooleanOp::Union, made, arm)?;
        }
        part = bench.boolean(BooleanOp::Union, part, made)?;
        let slot = bench.rod(self.room, across, -self.slot, self.slot)?;
        part = bench.less(part, slot)?;
        for hole in self.studs(bench, across, self.slot, 1.04)? {
            part = bench.less(part, hole)?;
        }
        Ok(part)
    }

    /// What is worn over a part with a hinge in it.
    fn worn<K: GeometryKernel>(
        &self,
        bench: &mut Bench<'_, K>,
        body: Body,
        side: &Side,
        across: Vec3,
        (thick, long): (f64, f64),
    ) -> Result<Body> {
        let body = side.cut(bench, body, self.gap)?;
        let room = bench.rod(self.room, across, -side.wide, side.wide)?;
        let body = bench.less(body, room)?;
        let (thick, deep) = (thick * 1.03, self.radius * 0.53);
        let low = Vec3::new(-thick, -deep, 0.0);
        let holds = bench.block(low, Vec3::new(thick, deep, long * 1.02), &side.axes)?;
        bench.less(body, holds)
    }
}

/// Where a line goes in and out of a solid. Through the middle of a box it meets
/// two triangles of a side at the line between them, which is once.
fn sides(mesh: &Mesh, from: Vec3, along: Vec3, near: f64) -> Vec<f64> {
    let mut all = crossings(mesh, from, along);
    all.dedup_by(|a, b| (*a - *b).abs() <= near);
    all
}

/// The parts either side, and what is worn over them, once they are made.
struct Folded {
    on: Body,
    under: Body,
    worn: Vec<(NodeId, Body)>,
}

impl<K: GeometryKernel> Document<K> {
    /// The middle of a part round `at`, and how wide it is there, looked at
    /// along `fold`. `None` where there is nothing of the part.
    pub fn girth(&mut self, id: NodeId, at: Vec3, fold: &Fold) -> Result<Option<Girth>> {
        let near = self.tolerance().linear;
        let mesh = self.mesh(id)?;
        let mut middle = at;
        let mut halves = [0.0; 2];
        // Twice: the widest is through the middle, which is found on the way.
        for _ in 0..2 {
            for (half, way) in halves.iter_mut().zip([fold.across(), fold.towards]) {
                let out = |way: Vec3| {
                    let all = sides(mesh, middle, way, near);
                    (all.len() % 2 == 1).then(|| all[0])
                };
                let (Some(a), Some(b)) = (out(way), out(way * -1.0)) else {
                    return Ok(None);
                };
                *half = (a + b) / 2.0;
                middle = middle + way * ((a - b) / 2.0);
            }
        }
        Ok(Some(Girth {
            middle,
            wide: halves[0],
            deep: halves[1],
        }))
    }

    /// How wide a part is by the joint, where it is narrowest. An armoured one
    /// is as wide as what it wears.
    fn girth_by(&mut self, id: NodeId, joint: &BallJoint, fold: &Fold, own: f64) -> Option<Girth> {
        if !self.worn_over(id).is_empty() {
            let half = self.dressed_bounds(id).ok()?.size() * 0.5;
            let out = |v: Vec3| (v.x * half.x).hypot(v.y * half.y).hypot(v.z * half.z);
            return Some(Girth {
                middle: joint.at,
                wide: out(fold.across()),
                deep: out(fold.towards),
            });
        }
        let mut found: Option<Girth> = None;
        for by in [0.4, 1.1, 1.8] {
            let at = joint.at + fold.way * (own * by * joint.radius);
            if let Ok(Some(g)) = self.girth(id, at, fold)
                && found.is_none_or(|f| g.wide < f.wide)
            {
                found = Some(g);
            }
        }
        found
    }

    /// How far it is from the joint to a part, if the joint is not inside it.
    fn gap_to(&mut self, id: NodeId, at: Vec3, along: Vec3) -> Result<f64> {
        let near = self.tolerance().linear;
        let far = sides(self.mesh(id)?, at, along, near);
        Ok(if far.len().is_multiple_of(2) {
            far.first().copied().unwrap_or(0.0)
        } else {
            0.0
        })
    }

    /// How far into a part what holds its half of a hinge goes: well into it, and
    /// not out of the other side, where there may be another hinge.
    fn root_in(&mut self, id: NodeId, at: Vec3, along: Vec3, hinge: &Hinge) -> Result<f64> {
        let near = self.tolerance().linear;
        let far = sides(self.mesh(id)?, at, along, near);
        let inside = !far.len().is_multiple_of(2);
        let starts = if inside {
            0.0
        } else {
            far.first().copied().unwrap_or(0.0)
        };
        let ends = far
            .get(usize::from(!inside))
            .copied()
            .unwrap_or(f64::INFINITY);
        let r = hinge.radius;
        Ok((starts.max(hinge.room) + r * 0.8).min(ends - r * 0.1))
    }

    fn fold_of(joint: &BallJoint, fold: &Fold) -> Result<Fold> {
        if let Some(why) = joint.trouble() {
            return Err(KernelError::Degenerate(why).into());
        }
        let square = fold.squared();
        square.ok_or_else(|| KernelError::Degenerate("a fold needs two directions").into())
    }

    /// Tries `make` with what is round turned one way after another, for a cut
    /// that cannot be made one way often can be another.
    fn folded(
        &mut self,
        at: Vec3,
        was: [Body; 2],
        make: impl Fn(&mut Bench<'_, K>) -> Result<Folded>,
    ) -> Result<Folded> {
        let mut last = None;
        for askew in ASKEW {
            let tolerance = self.tolerance();
            let mut bench = Bench {
                kernel: self.kernel_mut(),
                made: Vec::new(),
                at,
                askew,
                tolerance,
            };
            let done = make(&mut bench);
            let bodies = bench.made;
            for body in bodies {
                self.track(body);
            }
            let whole = done.and_then(|made| {
                let kernel = self.kernel();
                for (was, is) in was.iter().zip([made.on, made.under]) {
                    if kernel.bounds(is)?.is_empty() {
                        return Err(
                            KernelError::Degenerate("there is too little of a part here").into(),
                        );
                    }
                    if kernel.topology(is)?.solids > kernel.topology(*was)?.solids {
                        return Err(KernelError::Degenerate("a part comes out in two").into());
                    }
                }
                Ok(made)
            });
            match whole {
                Ok(made) => return Ok(made),
                Err(e) => last = Some(e),
            }
        }
        Err(last.unwrap_or_else(|| KernelError::Degenerate("there is no way to make this").into()))
    }

    fn bodies_worn(&self, id: NodeId) -> Result<Vec<(NodeId, Body)>> {
        let over = self.worn_over(id).into_iter();
        over.map(|id| Ok((id, self.node(id)?.body))).collect()
    }

    /// Gives `on` a tongue and `under` the cheeks it turns between.
    pub fn hinge(
        &mut self,
        on: NodeId,
        under: NodeId,
        joint: &BallJoint,
        fold: &Fold,
    ) -> Result<()> {
        let fold = Self::fold_of(joint, fold)?;
        let made = self.hinged(on, under, joint, &fold, false)?;
        self.begin_transaction("Hinge");
        self.remake(on, "Hinge", made.on);
        self.remake(under, "Hinge", made.under);
        for (id, body) in made.worn {
            self.remake(id, "Hinge", body);
        }
        self.commit_transaction();
        Ok(())
    }

    fn hinged(
        &mut self,
        on: NodeId,
        under: NodeId,
        joint: &BallJoint,
        fold: &Fold,
        one: bool,
    ) -> Result<Folded> {
        let (r, at) = (joint.radius, joint.at);
        let girths = [
            self.girth_by(on, joint, fold, 1.0),
            self.girth_by(under, joint, fold, -1.0),
        ];
        let dressed = !self.worn_over(on).is_empty() || !self.worn_over(under).is_empty();
        let narrow = girths.iter().flatten().map(|g| g.wide);
        let narrow = narrow.fold(f64::INFINITY, f64::min);
        if !narrow.is_finite() {
            return Err(KernelError::Degenerate("there is nothing of the parts here").into());
        }
        let part = if dressed { 0.6 } else { 0.94 };
        let shape = Hinge::new(joint, (narrow * part).min(r * 1.4));
        let across = fold.across();
        // All of a part that ends here, and of a wider one a place for this.
        let cut = |g: &Option<Girth>| match g {
            Some(g) if one || g.wide < narrow * 1.5 => g.wide * 1.5 + r,
            _ => narrow + r * 0.1,
        };
        let far = |doc: &Self, id: NodeId| -> Result<f64> {
            let whole = doc.dressed_bounds(id)?.size().length();
            Ok(if one { whole * 1.5 } else { whole.min(r * 8.0) })
        };
        let sides = [
            Side::new(at, fold, 1.0, cut(&girths[0]), far(self, on)?),
            Side::new(at, fold, -1.0, cut(&girths[1]), far(self, under)?),
        ];
        let reach = [
            self.root_in(on, at, fold.way, &shape)?,
            self.root_in(under, at, fold.way * -1.0, &shape)?,
        ];
        let (a, b) = (self.node(on)?.body, self.node(under)?.body);
        let worn = [self.bodies_worn(on)?, self.bodies_worn(under)?];
        self.folded(at, [a, b], |bench| {
            let on = shape.tongue(bench, a, &sides[0], across, reach[0])?;
            let arm = (!one).then_some(reach[1]);
            let under = shape.cheeks(bench, b, &sides[1], across, arm)?;
            let mut open = Vec::new();
            for (i, thick) in [(0, shape.tongue), (1, shape.half)] {
                for &(id, body) in &worn[i] {
                    let holds = (thick, reach[i]);
                    open.push((id, shape.worn(bench, body, &sides[i], across, holds)?));
                }
            }
            Ok(Folded {
                on,
                under,
                worn: open,
            })
        })
    }

    /// Cuts one part in two that fold on each other. What is on the side of
    /// `fold.way` stays what it was; the other is a new part, in a group of its
    /// own that bends here and takes along what was already hinged to it. Both
    /// are in one group with the name the part had.
    pub fn hinge_in(&mut self, id: NodeId, joint: &BallJoint, fold: &Fold) -> Result<NodeId> {
        let fold = Self::fold_of(joint, fold)?;
        if !self.worn_over(id).is_empty() {
            return Err(KernelError::Degenerate("fold a part before it has armour").into());
        }
        let made = self.hinged(id, id, joint, &fold, true)?;
        let node = self.node(id)?.clone();
        let bounds = self.bounds(id)?;
        self.begin_transaction("Hinge");
        let done = (|| {
            self.remake(id, "Hinge", made.on);
            let mut parent = self.parent_of(id);
            let (name, number) = numbered(&node.name);
            let first = number.is_none();
            let beyond: Vec<NodeId> = match parent.filter(|_| !first) {
                None => Vec::new(),
                Some(up) => self
                    .children_of(up)
                    .iter()
                    .copied()
                    .filter(|c| {
                        // Past the cut, on this very part.
                        let turns = self.node(*c).ok().and_then(|n| n.joint);
                        turns.is_some_and(|j| {
                            let from = j.at - joint.at;
                            bounds.contains(j.at, 0.0) && from.dot(fold.way) < 0.0
                        })
                    })
                    .collect(),
            };
            if first {
                let group = self.add_group(node.name.clone());
                self.reparent(group, parent)?;
                self.reparent(id, Some(group))?;
                self.rename(id, piece(&name, "1"))?;
                parent = Some(group);
            }
            let taken = |doc: &Self, name: &str| doc.nodes().any(|(_, n)| n.name == name);
            let next = (number.unwrap_or(1) + 1..)
                .find(|n| !taken(self, &piece(&name, &n.to_string())))
                .unwrap_or(2);
            let mut far = Node::new(piece(&name, &next.to_string()), made.under);
            far.color = node.color;
            let far = self.add_node("Hinge", far);
            let bend = self.add_group(piece(&name, &format!("bend_{}", next - 1)));
            self.reparent(bend, parent)?;
            self.reparent(far, Some(bend))?;
            for limb in beyond {
                self.reparent(limb, Some(bend))?;
            }
            let mut turns = fold.joint(joint.at, fold.way * -1.0);
            turns.folds = Some(fold.most);
            self.set_joint(bend, Some(turns))?;
            Ok(far)
        })();
        self.commit_transaction();
        done
    }

    /// A ball on `on` and a socket on `under`, as [`Document::ball_joint`] but
    /// open to one side, so that it folds that way as far as `fold` says. The
    /// socket goes past the middle of the ball on every other side and holds it.
    pub fn folding_ball(
        &mut self,
        on: NodeId,
        under: NodeId,
        joint: &BallJoint,
        fold: &Fold,
    ) -> Result<()> {
        let fold = Self::fold_of(joint, fold)?;
        let (r, at) = (joint.radius, joint.at);
        let girths = [
            self.girth_by(on, joint, &fold, 1.0),
            self.girth_by(under, joint, &fold, -1.0),
        ];
        let narrow = girths.iter().flatten().map(|g| g.wide);
        let narrow = narrow.fold(f64::INFINITY, f64::min).max(joint.outside());
        if !narrow.is_finite() {
            return Err(KernelError::Degenerate("there is nothing of the parts here").into());
        }
        let cut = |g: &Option<Girth>| match g {
            Some(g) if g.wide < narrow * 1.5 => g.wide * 1.5 + r,
            _ => narrow + r * 0.1,
        };
        let far = |doc: &Self, id: NodeId| -> Result<f64> {
            Ok(doc.dressed_bounds(id)?.size().length().min(r * 8.0))
        };
        let sides = [
            Side::new(at, &fold, 1.0, cut(&girths[0]), far(self, on)?),
            Side::new(at, &fold, -1.0, cut(&girths[1]), far(self, under)?),
        ];
        let ways = [fold.way, fold.way * -1.0];
        let gaps = [
            self.gap_to(on, at, ways[0])?,
            self.gap_to(under, at, ways[1])?,
        ];
        let mouth = joint.socket() * MOUTH;
        let (a, b) = (self.node(on)?.body, self.node(under)?.body);
        let worn = [self.bodies_worn(on)?, self.bodies_worn(under)?];
        let made = self.folded(at, [a, b], |bench| {
            let from = mouth + r * 0.05;
            let kept = sides[0].cut(bench, a, from)?;
            let room = bench.ball(joint.room())?;
            let kept = bench.less(kept, room)?;
            let long = joint.room().max(gaps[0]) + r * 0.6;
            let neck = bench.rod(r * 0.5, ways[0], 0.0, long)?;
            let ball = bench.ball(r)?;
            let pin = bench.boolean(BooleanOp::Union, ball, neck)?;
            let on = bench.boolean(BooleanOp::Union, kept, pin)?;

            let mut cup = bench.ball(joint.outside())?;
            if gaps[1] > joint.outside() {
                let arm = bench.rod(r, ways[1], joint.socket(), gaps[1] + r * 0.6)?;
                cup = bench.boolean(BooleanOp::Union, cup, arm)?;
            }
            let full = bench.boolean(BooleanOp::Union, b, cup)?;
            let open = sides[1].cut(bench, full, -mouth)?;
            let hollow = bench.ball(joint.socket())?;
            let open = bench.less(open, hollow)?;
            let wide = r * 0.58;
            let slot = bench.block(
                Vec3::new(-wide, 0.0, -joint.outside() * 1.1),
                Vec3::new(wide, sides[1].far, wide),
                &sides[1].axes,
            )?;
            let under = bench.less(open, slot)?;
            let mut opened = Vec::new();
            for (i, from) in [(0, from), (1, -mouth)] {
                for &(id, body) in &worn[i] {
                    let cut = sides[i].cut(bench, body, from)?;
                    let room = bench.ball(joint.room())?;
                    let cut = bench.less(cut, room)?;
                    let holds = if i == 0 { r * 0.5 } else { r } + r * 0.15;
                    let hole = bench.rod(holds, ways[i], 0.0, joint.room().max(gaps[i]))?;
                    opened.push((id, bench.less(cut, hole)?));
                }
            }
            Ok(Folded {
                on,
                under,
                worn: opened,
            })
        })?;
        self.begin_transaction("Folding ball");
        self.remake(on, "Ball", made.on);
        self.remake(under, "Socket", made.under);
        for (id, body) in made.worn {
            self.remake(id, "Armour", body);
        }
        self.commit_transaction();
        Ok(())
    }
}
