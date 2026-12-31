//! Putting parts together: one that is pressed goes to where it fits on the one
//! that is pressed next, or that it is dragged to, and turns there.

use super::{Drag, Editor};
use std::collections::HashMap;
use w3d_core::NodeId;
use w3d_core::fitting::{Hold, How, Placed, Seat, placed, seats, ways};
use w3d_core::joint::Joint;
use w3d_core::kernel::{Body, GeometryKernel, Mat4, Vec3};
use w3d_core::nest::{back, nested};
use w3d_core::reference::Piece;

/// A place on a part.
type Place = (NodeId, usize);

#[derive(Debug, Default)]
pub struct Fitting {
    known: HashMap<Body, Vec<Seat>>,
    /// The part that is to go somewhere.
    first: Option<Place>,
    over: Option<Place>,
    /// The part that is dragged by itself, to where its faces fit.
    whole: Option<NodeId>,
    /// Pressed, and where the pointer is.
    held: Option<(f64, f64)>,
    /// How many parts have still to be looked at.
    left: usize,
    /// What was put together last, which may go there another way as well.
    last: Option<Last>,
}

/// A part that was put on another.
#[derive(Clone, Debug)]
struct Last {
    ours: Place,
    theirs: Place,
    limb: NodeId,
    /// Every way that it goes there, from how it was put, once they were asked for;
    /// and which of them it is.
    ways: Vec<Placed>,
    way: usize,
}

impl Fitting {
    pub fn has_first(&self) -> bool {
        self.first.is_some()
    }

    pub fn left(&self) -> usize {
        self.left
    }
}

/// A place to be marked in the view.
#[derive(Clone, Debug, PartialEq)]
pub struct FitMark {
    /// The part it is of.
    pub part: String,
    pub at: Vec3,
    pub radius: f64,
    pub chosen: bool,
    pub over: bool,
    /// What it is: a ball, a peg, two pins.
    pub kind: &'static str,
    /// Between two pins, that way and so far apart.
    pub pins: Option<(Vec3, f64)>,
    /// Where a part goes in, and not what goes in it.
    pub hollow: bool,
}

/// How near the pointer has to be to a small one, in pixels.
const NEAR: f64 = 16.0;

impl<K: GeometryKernel> Editor<K> {
    pub fn fitting(&self) -> Option<&Fitting> {
        self.fitting.as_ref()
    }

    /// Whether what was put together last can be turned round: not if it was taken
    /// back.
    pub fn can_turn_round(&self) -> bool {
        let last = self.fitting.as_ref().and_then(|f| f.last.as_ref());
        last.is_some_and(|l| {
            self.doc.parent_of(l.ours.0) == Some(l.limb) && self.doc.parent_of(l.limb).is_some()
        })
    }

    pub(super) fn start_fitting(&mut self) -> Result<String, String> {
        if self.seen().len() < 2 {
            return Err(String::from("there are no two parts to put together"));
        }
        self.doc.clear_selection();
        self.selected_face = None;
        self.selected_edge = None;
        // What was found before is still so: a solid does not change.
        let known = self.fitting.take().map(|f| f.known).unwrap_or_default();
        self.fitting = Some(Fitting {
            known,
            left: self.seen().len(),
            ..Fitting::default()
        });
        Ok(String::from("press a part by where it goes on another"))
    }

    /// Looks at one more part, and says whether there are more. Asked every
    /// frame: a model of forty takes a few seconds, and what is found is shown.
    pub fn attend_fitting(&mut self) -> bool {
        let Some(mut fitting) = self.fitting.take() else {
            return false;
        };
        let mut left = Vec::new();
        for id in self.seen() {
            if let Ok(node) = self.doc.node(id)
                && !fitting.known.contains_key(&node.body)
            {
                left.push((id, node.body));
            }
        }
        fitting.left = left.len().saturating_sub(1);
        if let Some(&(id, body)) = left.first() {
            let found = self.doc.mesh(id).map(|mesh| seats(&Piece::of_mesh(mesh)));
            fitting.known.insert(body, found.unwrap_or_default());
        }
        self.fitting = Some(fitting);
        !left.is_empty()
    }

    fn seat(&self, (id, i): Place) -> Option<Seat> {
        let body = self.doc.node(id).ok()?.body;
        self.fitting.as_ref()?.known.get(&body)?.get(i).copied()
    }

    /// The places that are free and have somewhere to go, or somewhere that is
    /// to go there.
    fn open_seats(&self) -> Vec<(Place, Seat)> {
        let Some(fitting) = &self.fitting else {
            return Vec::new();
        };
        let joints: Vec<Vec3> = self
            .doc
            .nodes()
            .filter_map(|(_, n)| n.joint.map(|j| j.at))
            .collect();
        let mut all = Vec::new();
        for id in self.seen() {
            let Some(found) = self
                .doc
                .node(id)
                .ok()
                .and_then(|n| fitting.known.get(&n.body))
            else {
                continue;
            };
            let whole = self.doc.whole_of(id);
            all.extend(found.iter().enumerate().map(|(i, s)| ((id, i), whole, *s)));
        }
        type There = (Place, NodeId, Seat);
        let straight =
            |a: &There, b: &There| a.0.0 != b.0.0 && a.2.goes(&b.2) == Some(How::Straight);
        // Something is made only for what nothing here was made for.
        let made_for: Vec<bool> = all
            .iter()
            .map(|a| all.iter().any(|b| straight(a, b)))
            .collect();
        let taken = |a: &There| {
            joints.iter().any(|j| a.2.is_taken(*j))
                || all
                    .iter()
                    .any(|b| a.1 == b.1 && a.2.is_taken(b.2.at) && straight(a, b))
        };
        let free: Vec<(There, bool)> = all
            .iter()
            .zip(&made_for)
            .filter(|(a, _)| !taken(a))
            .map(|(a, made)| (*a, *made))
            .collect();
        let goes = |(a, a_made): &(There, bool), (b, b_made): &(There, bool)| {
            a.1 != b.1
                && match a.2.goes(&b.2) {
                    Some(How::Straight) => true,
                    Some(How::With(_)) => !a_made && !b_made,
                    None => false,
                }
        };
        let first = fitting
            .first
            .and_then(|p| free.iter().find(|(a, _)| a.0 == p));
        let shown = |a: &(There, bool)| match first {
            Some(f) => a.0.0 == f.0.0 || goes(f, a),
            None => free.iter().any(|b| goes(a, b)),
        };
        free.iter()
            .filter(|a| shown(a))
            .map(|((place, _, seat), _)| (*place, *seat))
            .collect()
    }

    pub fn fit_marks(&self) -> Vec<FitMark> {
        let Some(fitting) = &self.fitting else {
            return Vec::new();
        };
        self.open_seats()
            .into_iter()
            .map(|(place, seat)| FitMark {
                part: self.name_of(place.0),
                at: seat.at,
                radius: seat.radius,
                chosen: fitting.first == Some(place),
                over: fitting.over == Some(place),
                kind: seat.kind(),
                pins: match seat.hold {
                    Hold::Pins(p) => Some((p.axis, p.apart)),
                    _ => None,
                },
                hollow: seat.hollow,
            })
            .collect()
    }

    /// From what is dragged to the pointer.
    pub fn fit_line(&self) -> Option<(Vec3, (f64, f64))> {
        let fitting = self.fitting.as_ref()?;
        let from = match fitting.whole {
            Some(id) => self.doc.bounds(id).ok()?.center(),
            None => self.seat(fitting.first?)?.at,
        };
        Some((from, fitting.held?))
    }

    fn seat_under(&self, x: f64, y: f64) -> Option<Place> {
        let right = self.camera_right()?;
        let mut best: Option<(f64, Place)> = None;
        for (place, seat) in self.open_seats() {
            let (Some((at, ahead)), Some((edge, _))) = (
                self.seen_at(seat.at),
                self.seen_at(seat.at + right * seat.radius),
            ) else {
                continue;
            };
            let wide = (edge.0 - at.0).hypot(edge.1 - at.1).max(NEAR);
            if (x - at.0).hypot(y - at.1) <= wide && best.is_none_or(|(b, _)| ahead < b) {
                best = Some((ahead, place));
            }
        }
        best.map(|(_, place)| place)
    }

    pub(super) fn hover_fit(&mut self, x: f64, y: f64) {
        let over = self.seat_under(x, y);
        if let Some(fitting) = &mut self.fitting {
            fitting.over = over;
        }
    }

    pub(super) fn grab_fit(&mut self, drag: &Drag) -> bool {
        if self.fitting.is_none() {
            return false;
        }
        let (x, y) = drag.start;
        self.hover_fit(x, y);
        let part = self.find_closest_face(x, y).map(|(id, _)| id);
        let Some(fitting) = &mut self.fitting else {
            return false;
        };
        let Some(over) = fitting.over else {
            if fitting.first.is_some() || part.is_none() {
                return false;
            }
            fitting.whole = part;
            fitting.held = Some(drag.start);
            return true;
        };
        fitting.held = Some(drag.start);
        if fitting.first.is_none() {
            fitting.first = Some(over);
        }
        true
    }

    pub(super) fn drag_fit(&mut self, x: f64, y: f64) -> bool {
        let held = |f: &Fitting| f.held.is_some();
        if !self.fitting.as_ref().is_some_and(held) {
            return false;
        }
        self.hover_fit(x, y);
        if let Some(fitting) = &mut self.fitting {
            fitting.held = Some((x, y));
        }
        true
    }

    /// Let go over another, it goes there. Over itself it was a click, and what
    /// is pressed next is where it goes.
    pub(super) fn drop_fit(&mut self) -> bool {
        let Some(fitting) = &mut self.fitting else {
            return false;
        };
        let Some((x, y)) = fitting.held.take() else {
            return false;
        };
        if let Some(part) = fitting.whole.take() {
            let on = self.find_closest_face(x, y).map(|(id, _)| id);
            self.status = match on.filter(|on| self.doc.whole_of(*on) != self.doc.whole_of(part)) {
                Some(on) => match self.nest(part, on) {
                    Ok(said) => said,
                    Err(why) => format!("could not put them together: {why}"),
                },
                None => String::from("drag it onto the part that its faces go on"),
            };
            return true;
        }
        match (fitting.first, fitting.over) {
            (Some(first), Some(over)) if first != over => {
                fitting.first = None;
                fitting.over = None;
                self.status = match self.put_together(first, over) {
                    Ok(said) => said,
                    Err(why) => format!("could not put them together: {why}"),
                };
            }
            (Some(_), Some(_)) => self.status = String::from("and now where it goes"),
            _ => fitting.first = None,
        }
        true
    }

    /// The parts that are in no group and that a part which goes with this one
    /// has wholly inside it, as a pin that was cast into it: they go too.
    fn held_in(&mut self, id: NodeId) -> Vec<NodeId> {
        let whole = self.doc.whole_of(id);
        let ours = self.doc.bodies_under(&[whole]);
        let mut loose = self.seen();
        loose.retain(|id| self.doc.whole_of(*id) == *id && *id != whole);
        let mut out = Vec::new();
        for holder in ours {
            let Ok(around) = self.doc.bounds(holder) else {
                continue;
            };
            let within = |b: &w3d_core::kernel::Aabb| {
                let axis =
                    |k| b.min.axis(k) >= around.min.axis(k) && b.max.axis(k) <= around.max.axis(k);
                (0..3).all(axis)
            };
            let mut maybe = loose.clone();
            maybe.retain(|id| !out.contains(id) && self.doc.bounds(*id).is_ok_and(|b| within(&b)));
            if maybe.is_empty() {
                continue;
            }
            let Ok(solid) = self.doc.mesh(holder).map(Piece::of_mesh) else {
                continue;
            };
            for id in maybe {
                let Ok(points) = self.doc.mesh(id).map(|m| Piece::of_mesh(m).points) else {
                    continue;
                };
                let step = (points.len() / 24).max(1);
                if points.iter().step_by(step).all(|p| solid.holds(*p, 0.0)) {
                    out.push(id);
                }
            }
        }
        out
    }

    /// Takes a part to where its faces go on those of another.
    fn nest(&mut self, part: NodeId, on: NodeId) -> Result<String, String> {
        let mut fixed = |id| self.doc.fixed(id).map_err(|e| e.to_string());
        let (mine, its) = (fixed(part)?, fixed(on)?);
        let m = nested(&mine, &its)
            .ok_or_else(|| String::from("their faces do not say where one goes on the other"))?;
        if let Some(fitting) = &mut self.fitting {
            fitting.last = None;
        }
        let put = Placed {
            m,
            joint: None,
            made: None,
        };
        self.put_there(part, on, &put)?;
        // What was turned has its places elsewhere, and is looked at again.
        self.doc.settle(part).map_err(|e| e.to_string())?;
        let (a, b) = (self.name_of(part), self.name_of(on));
        Ok(format!("{a} is held on {b}, by their faces"))
    }

    /// Turns what was put together last to the next way that it goes there.
    pub(super) fn turn_round(&mut self) -> Result<String, String> {
        let gone = || String::from("nothing was put together just now");
        let last = self.fitting.as_mut().and_then(|f| f.last.take());
        let mut last = last.ok_or_else(gone)?;
        if last.ways.is_empty() {
            let (Some(ours), Some(theirs)) = (self.seat(last.ours), self.seat(last.theirs)) else {
                return Err(gone());
            };
            let joint = self.doc.node(last.limb).map_err(|_| gone())?.joint;
            let mut fixed = |id| self.doc.fixed(id).map_err(|e| e.to_string());
            let (mine, its) = (fixed(last.ours.0)?, fixed(last.theirs.0)?);
            last.ways = ways(&ours, &mine, &theirs, &its, joint);
        }
        let next = (last.way + 1) % last.ways.len();
        let put = Placed {
            m: last.ways[next].m.mul(&back(&last.ways[last.way].m)),
            ..last.ways[next].clone()
        };
        let was = self.bodies_of(last.limb);
        self.doc
            .put_round(last.limb, &put)
            .map_err(|e| e.to_string())?;
        self.known_moved(was, &put.m);
        last.way = next;
        let of = last.ways.len();
        let name = self.name_of(last.ours.0);
        if let Some(fitting) = &mut self.fitting {
            fitting.last = Some(last);
        }
        let said = format!("{name} turned round: {} of the {of} ways it goes", next + 1);
        Ok(
            match put.joint.filter(Joint::closes).and_then(|j| j.folds) {
                Some(most) => format!("{said}, folds {most:.0}°"),
                None => said,
            },
        )
    }

    fn bodies_of(&self, id: NodeId) -> Vec<(NodeId, Body)> {
        let all = self.doc.bodies_under(&[id]).into_iter();
        all.filter_map(|id| Some((id, self.doc.node(id).ok()?.body)))
            .collect()
    }

    /// What was found on solids that went somewhere went with them.
    fn known_moved(&mut self, was: Vec<(NodeId, Body)>, m: &Mat4) {
        for (id, was) in was {
            let now = self.doc.node(id).map(|n| n.body);
            if let (Ok(now), Some(fitting)) = (now, &mut self.fitting)
                && let Some(found) = fitting.known.get(&was)
            {
                let moved = found.iter().map(|s| s.moved(m)).collect();
                fitting.known.insert(now, moved);
            }
        }
    }

    /// Does it, and has what was known of the part go with it. Gives back what was
    /// made to go between.
    fn put_there(
        &mut self,
        part: NodeId,
        on: NodeId,
        put: &Placed,
    ) -> Result<Option<NodeId>, String> {
        let inside = self.held_in(part);
        let was = self.bodies_of(self.doc.whole_of(part));
        let (_, made) = self
            .doc
            .put_on(part, on, &inside, put)
            .map_err(|e| e.to_string())?;
        self.known_moved(was, &put.m);
        // Nothing else goes on what was made for these two.
        if let Some(body) = made.and_then(|id| Some(self.doc.node(id).ok()?.body))
            && let Some(fitting) = &mut self.fitting
        {
            fitting.known.insert(body, Vec::new());
        }
        Ok(made)
    }

    fn put_together(&mut self, first: Place, over: Place) -> Result<String, String> {
        let none = || String::from("one of them is not there any more");
        let ours = self.seat(first).ok_or_else(none)?;
        let theirs = self.seat(over).ok_or_else(none)?;
        let how = ours
            .goes(&theirs)
            .ok_or_else(|| String::from("one does not go on the other"))?;
        // With what is fixed to each: it is in the way as well.
        let mut fixed = |id| self.doc.fixed(id).map_err(|e| e.to_string());
        let (mine, its) = (fixed(first.0)?, fixed(over.0)?);
        let mut put = placed(&ours, &mine, &theirs, &its, how);
        let limb = self.doc.parent_of(over.0);
        let before = limb.and_then(|l| self.doc.node(l).ok()?.joint);
        if let Some(before) = before {
            put = put.folding_as(&before, &ours, mine, &theirs, &its);
        }
        let made = self.put_there(first.0, over.0, &put)?;
        let once = matches!(theirs.hold, Hold::Pins(p) if !p.in_line());
        let limb = self
            .doc
            .parent_of(first.0)
            .filter(|_| made.is_none() && !once);
        if let Some(fitting) = &mut self.fitting {
            fitting.last = limb.map(|limb| Last {
                ours: first,
                theirs: over,
                limb,
                ways: Vec::new(),
                way: 0,
            });
        }
        let (a, b) = (self.name_of(first.0), self.name_of(over.0));
        let does = match put.joint {
            Some(joint) if joint.closes() => {
                format!("folds on {b}, {:.0}°", joint.folds.unwrap_or_default())
            }
            Some(_) => format!("turns on {b}"),
            None => format!("is held on {b}"),
        };
        Ok(match made {
            Some(id) => format!("{a} {does}, with {} made to go between", self.name_of(id)),
            None => format!("{a} {does}"),
        })
    }
}
