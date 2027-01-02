//! Putting a part exactly where it goes, by the pointer.
//!
//! A selected part shows the points it can be held by. Held by one it follows
//! the pointer, and near a point of another part that is where it goes: an end
//! on an end, a corner on a corner. Dragged by an arrow, it catches where its
//! sides or its centre are level with those of the parts nearest to it.
//!
//! Away from any point it is level with the parts nearest to it, and a line says
//! with what. Shift keeps it to one axis, and Ctrl turns all of this off while it
//! is held, or on where it is off.
//!
//! Nothing is moved until the pointer is let go, and it is one step to undo.

use super::{Drag, Editor};
use std::collections::HashMap;
use std::rc::Rc;
use w3d_core::kernel::{Aabb, Body, GeometryKernel, Mat4, Vec3};
use w3d_core::{NodeId, SnapPoint, Spot};

/// How near the pointer takes hold of a point, in pixels.
const REACH: f64 = 12.0;
/// How near a point it is put on one. More, because the hand is moving.
const CATCH: f64 = 18.0;
/// How near an arrow catches. Less, because there is always something level.
const LEVEL: f64 = 6.0;
/// How many of the parts nearest to it one can be level with.
const NEIGHBOURS: usize = 3;
/// Of more points than these only the ones round the pointer are shown.
const SHOWN: usize = 40;
const ROUND_ABOUT: f64 = 60.0;
const LINE: &str = "line of another part";

pub(super) struct Snapping {
    pub on: bool,
    /// By body, which never changes once it exists.
    known: HashMap<Body, Rc<[SnapPoint]>>,
    over: Option<SnapPoint>,
    pointer: (f64, f64),
    carry: Option<Carry>,
}

impl Default for Snapping {
    fn default() -> Self {
        Self {
            on: true,
            known: HashMap::new(),
            over: None,
            pointer: (0.0, 0.0),
            carry: None,
        }
    }
}

#[derive(Clone, Debug)]
struct Carry {
    from: Vec3,
    start: (f64, f64),
    to: Vec3,
    caught: Option<&'static str>,
    /// What it is level with, each from there to where it is.
    lines: Vec<[Vec3; 2]>,
    /// The points of the part under the pointer, to be seen before one catches.
    offered: Vec<Vec3>,
}

/// A place that is marked in the view, and what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marked {
    pub at: Vec3,
    pub name: &'static str,
}

/// Where a part being dragged along an axis is level with another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    /// The distance to drag it for that.
    pub value: f64,
    /// A line to draw, from the one to the other.
    pub line: [Vec3; 2],
    pub name: &'static str,
}

fn off((ax, ay): (f64, f64), (bx, by): (f64, f64)) -> f64 {
    (ax - bx).hypot(ay - by)
}

impl<K: GeometryKernel> Editor<K> {
    pub fn snaps(&self) -> bool {
        self.snapping.on
    }

    /// Whether what is dragged now is put on what is there.
    pub fn catches(&self) -> bool {
        self.snapping.on != self.otherwise
    }

    /// Whether what is dragged now only goes straight.
    pub fn goes_straight(&self) -> bool {
        self.straight
    }

    /// Where in the view a place is, in pixels, and how far ahead of the eye.
    pub fn seen_at(&self, p: Vec3) -> Option<((f64, f64), f64)> {
        let (width, height) = (f64::from(self.viewport.0), f64::from(self.viewport.1));
        let eye = self.camera.eye();
        let forward = (self.camera.target - eye).normalize(0.0)?;
        let right = forward.cross(Vec3::Z).normalize(0.0)?;
        let up = right.cross(forward);
        let to = p - eye;
        let ahead = to.dot(forward);
        let half = (self.camera.fov_y * 0.5).tan() * ahead;
        (half > 0.0).then(|| {
            let x = to.dot(right) / half * height * 0.5 + width * 0.5;
            let y = height * 0.5 - to.dot(up) / half * height * 0.5;
            ((x, y), ahead)
        })
    }

    pub(super) fn points_of(&mut self, id: NodeId) -> Rc<[SnapPoint]> {
        let Ok(node) = self.doc.node(id) else {
            return Rc::new([]);
        };
        if let Some(drawing) = &node.drawing {
            return drawing.anchors(self.doc.near()).into();
        }
        let body = node.body;
        if let Some(points) = self.snapping.known.get(&body) {
            return points.clone();
        }
        let points: Rc<[SnapPoint]> = self.doc.snap_points(id).unwrap_or_default().into();
        // What was undone and made again is measured again, and is not missed.
        if self.snapping.known.len() > 4 * self.doc.len().max(64) {
            self.snapping.known.clear();
        }
        self.snapping.known.insert(body, points.clone());
        points
    }

    /// The points what is selected can be held by, while nothing is being made.
    fn held_by(&mut self) -> Vec<SnapPoint> {
        if self.selected_face.is_some()
            || self.selected_edge.is_some()
            || self.sketching.is_some()
            || self.sections.is_some()
            || self.jointing.is_some()
            || self.armouring.is_some()
            || self.lining.is_some()
            || self.fitting.is_some()
        {
            return Vec::new();
        }
        let selected = self.selection();
        let mut out: Vec<SnapPoint> = selected
            .iter()
            .filter_map(|&id| self.doc.node(id).ok()?.joint)
            .map(|j| SnapPoint {
                at: j.at,
                spot: Spot::Joint,
            })
            .collect();
        for id in self.doc.nodes_under(&selected) {
            if self.doc.node(id).is_ok_and(|n| n.holds_parts()) {
                continue;
            }
            if self.doc.node(id).is_ok_and(|n| n.visible) {
                out.extend(self.points_of(id).iter().copied());
            }
        }
        out
    }

    /// Whether the pointer is by one of them. The shell asks as well, because a
    /// handle over a point would keep the pointer from it.
    pub fn hover_point(&mut self, x: f64, y: f64) -> bool {
        if self.snapping.carry.is_some() {
            return true;
        }
        self.snapping.pointer = (x, y);
        let points = self.held_by();
        let by = points.into_iter().filter_map(|p| {
            let (at, ahead) = self.seen_at(p.at)?;
            let far = off(at, (x, y));
            (far <= REACH).then_some((far, ahead, p))
        });
        self.snapping.over = by
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(.., p)| p);
        self.snapping.over.is_some()
    }

    pub fn carrying(&self) -> bool {
        self.snapping.carry.is_some()
    }

    pub(super) fn grab_point(&mut self, drag: &Drag) -> bool {
        if !self.hover_point(drag.start.0, drag.start.1) {
            return false;
        }
        let Some(p) = self.snapping.over else {
            return false;
        };
        self.snapping.carry = Some(Carry {
            from: p.at,
            start: drag.start,
            to: p.at,
            caught: None,
            lines: Vec::new(),
            offered: Vec::new(),
        });
        true
    }

    /// What is not being moved, and does not move with what is.
    fn others(&self) -> Vec<NodeId> {
        let mut moving = self.doc.bodies_under(&self.selection());
        if self.symmetry {
            let twins: Vec<NodeId> = moving.iter().filter_map(|&id| self.twin(id)).collect();
            moving.extend(twins);
        }
        let mut seen = self.seen();
        seen.retain(|id| !moving.contains(id));
        let mut drawings = self.seen_drawings();
        let moving = self.doc.nodes_under(&self.selection());
        drawings.retain(|id| !moving.contains(id));
        seen.extend(drawings);
        seen
    }

    /// The pointer moved with a point held.
    pub(super) fn carry_to(&mut self, x: f64, y: f64) -> bool {
        let Some(mut carry) = self.snapping.carry.take() else {
            return false;
        };
        if off((x, y), carry.start) <= super::DRAG_SLOP {
            carry.to = carry.from;
            carry.caught = None;
            carry.lines.clear();
            self.snapping.carry = Some(carry);
            return true;
        }
        // As far as the pointer went, so that a point caught at its rim does
        // not jump.
        let across = |at| self.across_view(at, carry.from);
        let went = across((x, y)).zip(across(carry.start));
        let mut to = went.map_or(carry.from, |(now, then)| carry.from + (now - then));
        carry.caught = None;
        carry.offered.clear();
        carry.lines.clear();
        if self.goes_straight() {
            self.carry_straight(&mut carry, (x, y));
            to = carry.to;
        } else if self.catches() {
            let others = self.others();
            let under = self.surface_of(x, y, others.clone());
            let front = under
                .as_ref()
                .and_then(|(_, (at, _))| Some(self.seen_at(*at)?.1));
            let mut best: Option<(f64, SnapPoint)> = None;
            for id in others {
                let same = under.as_ref().is_some_and(|(on, _)| *on == id);
                for &p in self.points_of(id).iter() {
                    let Some((at, ahead)) = self.seen_at(p.at) else {
                        continue;
                    };
                    if same && carry.offered.len() < SHOWN {
                        carry.offered.push(p.at);
                    }
                    // Behind another part it is not what is pointed at.
                    if !same && front.is_some_and(|front| ahead > front) {
                        continue;
                    }
                    let far = off(at, (x, y));
                    if far <= CATCH && best.is_none_or(|(near, _)| far < near) {
                        best = Some((far, p));
                    }
                }
            }
            if let Some((_, p)) = best {
                to = p.at;
                carry.caught = Some(p.spot.name());
            } else {
                if let Some((_, (at, _))) = under {
                    to = at;
                    carry.caught = Some("surface");
                }
                let middle = Vec3::new(0.0, to.y, to.z);
                let near = self.seen_at(to).zip(self.seen_at(middle));
                if near.is_some_and(|((a, _), (b, _))| off(a, b) <= LEVEL) {
                    to = middle;
                    carry.caught = Some("middle");
                }
                if carry.caught != Some("surface") {
                    let free = [carry.caught.is_none(), true, true];
                    carry.lines = self.level_at(&mut to, carry.from, free);
                    if !carry.lines.is_empty() {
                        carry.caught = carry.caught.or(Some(LINE));
                    }
                }
            }
        }
        let by = to - carry.from;
        self.status = match carry.caught {
            Some(name) => format!("on the {name}"),
            None => format!("moved {:.2}, {:.2}, {:.2}", by.x, by.y, by.z),
        };
        carry.to = to;
        self.snapping.carry = Some(carry);
        true
    }

    /// With Shift it goes along one axis: the one that the pointer went along most.
    fn carry_straight(&mut self, carry: &mut Carry, (x, y): (f64, f64)) {
        let from = carry.from;
        carry.to = from;
        let went = (x - carry.start.0, y - carry.start.1);
        let long = self.pixel(from) * 100.0;
        let Some((at, _)) = self.seen_at(from) else {
            return;
        };
        let along = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().enumerate();
        let most = along
            .filter_map(|(i, axis)| {
                let (end, _) = self.seen_at(from + axis * long)?;
                let (dx, dy) = (end.0 - at.0, end.1 - at.1);
                let seen = dx.hypot(dy);
                // One that is looked along goes nowhere.
                let far = (went.0 * dx + went.1 * dy) / seen;
                (seen > 20.0).then_some((i, axis, far, seen))
            })
            .max_by(|a, b| a.2.abs().total_cmp(&b.2.abs()));
        let Some((i, axis, far, seen)) = most else {
            return;
        };
        let mut to = from + axis * (far / seen * long);
        if self.catches() {
            // A point that is pointed at is what it goes level with.
            let mut near: Option<(f64, Vec3)> = None;
            for id in self.others() {
                for p in self.points_of(id).iter() {
                    let far = self.seen_at(p.at).map(|(at, _)| off(at, (x, y)));
                    if let Some(far) = far.filter(|far| *far <= CATCH)
                        && near.is_none_or(|(best, _)| far < best)
                    {
                        near = Some((far, p.at));
                    }
                }
            }
            if let Some((_, p)) = near {
                to = from + axis * (p - from).dot(axis);
                carry.lines = vec![[p, to]];
            } else {
                let mut free = [false; 3];
                free[i] = true;
                carry.lines = self.level_at(&mut to, from, free);
            }
            if !carry.lines.is_empty() {
                carry.caught = Some(LINE);
            }
        }
        carry.lines.push([from, to]);
        carry.to = to;
    }

    /// Moves `to`, along the axes that are `free`, to where it is level with a
    /// side or the middle of a part near what is carried, which `was` elsewhere.
    fn level_at(&self, to: &mut Vec3, was: Vec3, free: [bool; 3]) -> Vec<[Vec3; 2]> {
        let by = *to - was;
        let Ok(mine) = self.selection_bounds() else {
            return Vec::new();
        };
        let beside = self.beside(&Aabb {
            min: mine.min + by,
            max: mine.max + by,
        });
        let ahead = (self.camera.target - self.camera.eye()).normalize(0.0);
        let reach = LEVEL * self.pixel(*to);
        let mut from = Vec::new();
        for (axis, _) in [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .zip(free)
            .filter(|a| a.1)
        {
            // Nobody sees how far away it goes.
            if ahead.is_none_or(|a| a.dot(axis).abs() > 0.95) {
                continue;
            }
            let now = to.dot(axis);
            let ways = beside.iter().flat_map(|b| {
                let (c, half) = (b.center(), b.size().dot(axis) * 0.5);
                [-half, 0.0, half].map(|v| c + axis * v)
            });
            let best = ways
                .map(|p| (p.dot(axis) - now, p))
                .filter(|(far, _)| far.abs() <= reach)
                .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()));
            if let Some((far, p)) = best {
                *to = *to + axis * far;
                from.push(p);
            }
        }
        from.into_iter().map(|p| [p, *to]).collect()
    }

    /// The lines that what is held is put on.
    pub fn snap_lines(&self) -> &[[Vec3; 2]] {
        self.snapping.carry.as_ref().map_or(&[], |c| &c.lines)
    }

    /// Lets go of it where it is. `false` when it was only pressed, which is a
    /// click like any other.
    pub(super) fn drop_point(&mut self) -> bool {
        let Some(carry) = self.snapping.carry.take() else {
            return false;
        };
        self.snapping.over = None;
        let by = carry.to - carry.from;
        if by == Vec3::ZERO {
            return self.drag.as_ref().is_some_and(|d| d.moved);
        }
        let copy = self.drag.as_ref().is_some_and(|d| d.alt);
        let done = self.on_both_sides(|e| {
            if copy {
                let name = e.another();
                e.copy_selection(&Mat4::from_translation(by), name)
            } else {
                e.move_selection(by)
            }
        });
        let on = carry.caught.map(|name| format!(", on the {name}"));
        self.status = match done {
            Ok(said) => said + &on.unwrap_or_default(),
            Err(said) => said,
        };
        true
    }

    /// Puts back what is being carried. Whether there was anything.
    pub(super) fn let_go(&mut self) -> bool {
        self.snapping.over = None;
        self.snapping.carry.take().is_some()
    }

    /// The points to show: what is selected can be held by these, or while it
    /// is held, it can be put on these.
    pub fn snap_dots(&mut self) -> Vec<Vec3> {
        if let Some(carry) = &self.snapping.carry {
            return carry.offered.clone();
        }
        let points = self.held_by();
        let few = points.len() <= SHOWN;
        let near = |p: Vec3| {
            let at = self
                .seen_at(p)
                .map(|(at, _)| off(at, self.snapping.pointer));
            at.is_some_and(|far| far <= ROUND_ABOUT)
        };
        let shown = points.iter().map(|p| p.at).filter(|&p| few || near(p));
        shown.collect()
    }

    /// The one the pointer is by, or has caught.
    pub fn snap_mark(&self) -> Option<Marked> {
        match (&self.snapping.carry, self.snapping.over) {
            (Some(carry), _) => Some(Marked {
                at: carry.to,
                name: carry.caught.unwrap_or(""),
            }),
            (None, Some(p)) => Some(Marked {
                at: p.at,
                name: p.spot.name(),
            }),
            _ => None,
        }
    }

    /// From where, and how far, what is held has been carried.
    pub fn carried(&self) -> Option<(Vec3, Vec3)> {
        let carry = self.snapping.carry.as_ref()?;
        Some((carry.from, carry.to - carry.from))
    }

    /// Where a joint that is dragged to `at` catches: the middle, and nothing
    /// of the two parts. It goes between them, and the points of a part are where
    /// a ball would be in the middle of it.
    pub(super) fn joint_caught(&self, at: Vec3) -> Vec3 {
        if !self.catches() {
            return at;
        }
        let middle = Vec3::new(0.0, at.y, at.z);
        let near = self.seen_at(at).zip(self.seen_at(middle));
        if near.is_some_and(|((a, _), (b, _))| off(a, b) <= LEVEL) {
            middle
        } else {
            at
        }
    }

    /// The parts nearest to where what is selected would be.
    fn beside(&self, moved: &Aabb) -> Vec<Aabb> {
        let gap = |b: &Aabb| {
            let apart = |a: f64, b: f64| a.max(b).max(0.0);
            Vec3::new(
                apart(b.min.x - moved.max.x, moved.min.x - b.max.x),
                apart(b.min.y - moved.max.y, moved.min.y - b.max.y),
                apart(b.min.z - moved.max.z, moved.min.z - b.max.z),
            )
            .length()
        };
        let mut beside: Vec<(f64, f64, Aabb)> = self
            .others()
            .into_iter()
            .filter_map(|id| self.bounds_under(&[id]).ok())
            .map(|b| (gap(&b), (b.center() - moved.center()).length(), b))
            .collect();
        beside.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let nearest = beside.into_iter().take(NEIGHBOURS);
        nearest.map(|(.., b)| b).collect()
    }

    /// Where along `axis`, near `value`, what is selected is level with a part
    /// beside it. `scale` is how many pixels a unit of it is.
    pub fn level_with(&self, axis: Vec3, value: f64, scale: f64) -> Option<Alignment> {
        if !self.catches() || scale <= 0.0 {
            return None;
        }
        let mine = self.selection_bounds().ok()?;
        let by = axis * value;
        let moved = Aabb {
            min: mine.min + by,
            max: mine.max + by,
        };
        let beside = self.beside(&moved);
        let along = |p: Vec3| p.dot(axis);
        let (low, centre, high) = (along(mine.min), along(mine.center()), along(mine.max));
        let mut ways: Vec<(f64, Vec3, &'static str)> = Vec::new();
        for b in &beside {
            let there = b.center();
            let (l, c, h) = (along(b.min), along(there), along(b.max));
            let at = |v: f64| there + axis * (v - c);
            ways.extend([
                (c - centre, there, "centred"),
                (l - low, at(l), "level"),
                (h - high, at(h), "level"),
                (h - low, at(h), "touching"),
                (l - high, at(l), "touching"),
            ]);
        }
        if axis == Vec3::X {
            let c = mine.center();
            ways.push((-c.x, Vec3::new(0.0, c.y, c.z), "in the middle"));
        }
        let (value, to, name) = ways
            .into_iter()
            .filter(|w| (w.0 - value).abs() * scale <= LEVEL)
            .min_by(|a, b| (a.0 - value).abs().total_cmp(&(b.0 - value).abs()))?;
        // At the same height along the axis as what it is level with.
        let c = mine.center();
        let from = c + axis * (along(to) - centre);
        Some(Alignment {
            value,
            line: [from, to],
            name,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Button, Command, Editor, Input, ViewDirection};
    use super::*;
    use w3d_core::kernel::{BooleanOp, GeometryKernel};
    use w3d_kernel_fake::FakeKernel;
    use w3d_kernel_truck::TruckKernel;

    /// Two boxes of 20, thirty apart, from the front, the first one selected.
    fn two() -> (Editor<TruckKernel>, NodeId, NodeId) {
        let mut e = Editor::new(TruckKernel::default());
        e.set_viewport(800, 600);
        e.run(Command::AddBox);
        e.run(Command::Rename(String::from("near_l")));
        e.run(Command::MoveTo(Vec3::new(20.0, 0.0, 0.0)));
        let near = e.selection()[0];
        e.run(Command::AddBox);
        e.run(Command::MoveTo(Vec3::new(50.0, 7.0, 3.0)));
        let far = e.selection()[0];
        e.run(Command::SetView(ViewDirection::Front));
        e.run(Command::ZoomToFit);
        e.document_mut().clear_selection();
        let _ = e.document_mut().select(near);
        (e, near, far)
    }

    fn drag<K: GeometryKernel>(e: &mut Editor<K>, from: Vec3, to: (f64, f64), alt: bool) {
        let (x, y) = e.seen_at(from).unwrap().0;
        e.input(Input::Move { x, y });
        e.input(Input::Down {
            x,
            y,
            button: Button::Left,
            additive: false,
            ctrl: false,
            alt,
        });
        e.input(Input::Move {
            x: f64::midpoint(x, to.0),
            y: f64::midpoint(y, to.1),
        });
        e.input(Input::Move { x: to.0, y: to.1 });
    }

    fn up<K: GeometryKernel>(e: &mut Editor<K>) {
        e.input(Input::Up {
            button: Button::Left,
        });
    }

    fn corner(e: &Editor<TruckKernel>, id: NodeId, high: Vec3) -> Vec3 {
        let b = e.document().bounds(id).unwrap();
        let s = b.size();
        b.min + Vec3::new(s.x * high.x, s.y * high.y, s.z * high.z)
    }

    #[test]
    fn what_is_seen_and_what_is_pointed_at_are_the_same_place() {
        let (e, ..) = two();
        let p = Vec3::new(31.0, -4.0, 6.0);
        let ((x, y), _) = e.seen_at(p).unwrap();
        let (from, along) = e.ray_at(x, y).unwrap();
        let to = p - from;
        assert!((to - along * to.dot(along)).length() < 1.0e-9);
    }

    #[test]
    fn a_corner_dropped_by_a_corner_is_on_it_in_every_direction() {
        let (mut e, near, far) = two();
        assert_eq!(e.snap_dots().len(), 8 + 12 + 1);
        let mine = corner(&e, near, Vec3::X);
        let its = corner(&e, far, Vec3::ZERO);
        let (x, y) = e.seen_at(its).unwrap().0;
        drag(&mut e, mine, (x + 5.0, y - 4.0), false);
        assert_eq!(e.snap_mark().unwrap().name, "corner");
        assert_eq!(e.document().bounds(near).unwrap().min.y, -10.0, "not yet");
        up(&mut e);
        let now = corner(&e, near, Vec3::X);
        assert!((now - its).length() < 1.0e-4, "{now:?} {its:?}");
        assert_eq!(e.selection(), vec![near]);
        e.run(Command::Undo);
        assert!((corner(&e, near, Vec3::X) - mine).length() < 1.0e-9);
    }

    #[test]
    fn escape_puts_it_back_and_a_press_alone_moves_nothing() {
        let (mut e, near, _) = two();
        let mine = corner(&e, near, Vec3::X);
        let body = e.document().node(near).unwrap().body;
        drag(&mut e, mine, (10.0, 10.0), false);
        e.run(Command::Escape);
        up(&mut e);
        let at = e.seen_at(mine).unwrap().0;
        drag(&mut e, mine, at, false);
        up(&mut e);
        assert_eq!(e.document().node(near).unwrap().body, body);
        assert!(e.document().is_selected(near));
    }

    #[test]
    fn with_alt_it_is_a_copy_and_with_symmetry_both_sides_have_one() {
        let (mut e, near, _) = two();
        let mine = corner(&e, near, Vec3::X);
        e.run(Command::ToggleSymmetry);
        drag(&mut e, mine, (30.0, 30.0), true);
        up(&mut e);
        let names: Vec<_> = e.document().nodes().map(|(_, n)| n.name.clone()).collect();
        assert!(names.contains(&String::from("near copy_l")), "{names:?}");
        assert!(names.contains(&String::from("near copy_r")), "{names:?}");
        // One more of the first, and no name twice.
        e.run(Command::Duplicate);
        let name = e.name_of(e.selection()[0]);
        assert_eq!(name, "near copy 2_l");
    }

    #[test]
    fn it_does_not_catch_when_told_not_to() {
        let (mut e, near, far) = two();
        e.run(Command::ToggleSnap);
        let its = corner(&e, far, Vec3::ZERO);
        let (x, y) = e.seen_at(its).unwrap().0;
        let mine = corner(&e, near, Vec3::X);
        drag(&mut e, mine, (x + 5.0, y - 4.0), false);
        assert_eq!(e.snap_mark().unwrap().name, "");
        // It stays as deep in the view as it was.
        assert!(e.carried().unwrap().1.y.abs() < 1.0e-9);
        assert!(e.level_with(Vec3::Z, 3.1, 10.0).is_none());
    }

    #[test]
    fn an_arrow_catches_where_the_two_are_level() {
        let (e, ..) = two();
        let level = |axis, value| e.level_with(axis, value, 10.0).map(|a| (a.value, a.name));
        let near = |found: Option<(f64, &str)>, value: f64, name: &str| {
            found.is_some_and(|(v, n)| (v - value).abs() < 1.0e-9 && n == name)
        };
        assert!(near(level(Vec3::Z, 2.8), 3.0, "centred"));
        assert!(near(level(Vec3::X, 10.3), 10.0, "touching"));
        assert!(near(level(Vec3::X, -20.2), -20.0, "in the middle"));
        assert_eq!(level(Vec3::X, 5.0), None);
    }

    #[test]
    fn held_by_a_point_it_is_level_with_the_other_and_with_shift_goes_straight() {
        let (mut e, near, far) = two();
        let mine = corner(&e, near, Vec3::new(1.0, 0.0, 1.0));
        let top = e.document().bounds(far).unwrap().max.z;
        let keys = |e: &mut Editor<TruckKernel>, shift, ctrl| {
            e.input(Input::ModifiersChanged {
                additive: shift,
                ctrl,
                alt: false,
            });
        };
        let to = e.seen_at(Vec3::new(35.3, mine.y, top - 0.3)).unwrap().0;
        drag(&mut e, mine, to, false);
        let now = |e: &Editor<TruckKernel>| mine + e.carried().unwrap().1;
        assert!((now(&e).z - top).abs() < 1.0e-5, "{:?}", now(&e));
        assert_eq!(e.snap_mark().unwrap().name, LINE);
        assert!(!e.snap_lines().is_empty());
        keys(&mut e, false, true);
        assert!((now(&e).z - (top - 0.3)).abs() < 1.0e-6, "{:?}", now(&e));
        // It went further across than up.
        keys(&mut e, true, true);
        assert_eq!((now(&e).z, now(&e).y), (mine.z, mine.y));
        assert!((now(&e).x - 35.3).abs() < 0.1, "{:?}", now(&e));
        // By a point of the other, as far across as that is.
        keys(&mut e, true, false);
        let its = corner(&e, far, Vec3::new(0.0, 0.0, 1.0));
        let (x, y) = e.seen_at(its).unwrap().0;
        e.input(Input::Move { x: x - 4.0, y });
        assert!((now(&e).x - its.x).abs() < 1.0e-5, "{:?}", now(&e));
        assert_eq!(now(&e).z, mine.z);
    }

    #[test]
    fn many_are_united_in_one_step_or_none_are() {
        // `truck` joins two boxes and not always a third.
        let mut e = Editor::new(FakeKernel::default());
        for at in 0..3 {
            e.run(Command::AddBox);
            e.run(Command::MoveTo(Vec3::new(f64::from(at) * 15.0, 0.0, 0.0)));
        }
        let first = e.document().nodes().next().unwrap().0;
        e.run(Command::SelectAll);
        let group = e.document_mut().add_group("limb");
        let _ = e.document_mut().select(group);
        assert!(e.try_run(Command::Boolean(BooleanOp::Union)).is_err());
        assert_eq!(e.document().len(), 4);
        let _ = e.document_mut().remove(group);
        e.run(Command::SelectAll);
        let name = e.name_of(first);
        e.run(Command::Boolean(BooleanOp::Union));
        assert_eq!(e.document().len(), 1, "{}", e.status());
        assert_eq!(e.name_of(e.selection()[0]), name);
        e.run(Command::Undo);
        assert_eq!(e.document().len(), 3);
    }
}
