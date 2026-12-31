//! Putting parts together: one that is pressed goes to where it fits on the one
//! that is pressed next, or that it is dragged to, and turns there.

use super::{Drag, Editor};
use std::collections::HashMap;
use w3d_core::NodeId;
use w3d_core::fitting::{Seat, folding, placed, seats};
use w3d_core::kernel::{Body, GeometryKernel, Vec3};
use w3d_core::reference::Piece;

/// A place on a part.
type Place = (NodeId, usize);

#[derive(Debug, Default)]
pub struct Fitting {
    known: HashMap<Body, Vec<Seat>>,
    /// The part that is to go somewhere.
    first: Option<Place>,
    over: Option<Place>,
    /// Pressed, and where the pointer is.
    held: Option<(f64, f64)>,
    /// How many parts have still to be looked at.
    left: usize,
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
    /// Two pins it folds on, and not a ball.
    pub pins: bool,
    /// Where a part goes in, and not what goes in it.
    pub hollow: bool,
}

/// How near the pointer has to be to a small one, in pixels.
const NEAR: f64 = 16.0;

impl<K: GeometryKernel> Editor<K> {
    pub fn fitting(&self) -> Option<&Fitting> {
        self.fitting.as_ref()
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
        Ok(String::from("press a part by a ball or a hollow of it"))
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
        let taken = |s: &Seat| joints.iter().any(|j| (*j - s.at).length() < s.radius * 0.2);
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
            let free = found.iter().enumerate().filter(|(_, s)| !taken(s));
            all.extend(free.map(|(i, s)| ((id, i), whole, *s)));
        }
        let first = fitting.first.and_then(|p| Some((p, self.seat(p)?)));
        let goes = |(place, whole, seat): &(Place, NodeId, Seat)| match first {
            Some((p, _)) if p == *place => true,
            Some((p, s)) => self.doc.whole_of(p.0) != *whole && s.fits(seat),
            None => all.iter().any(|(_, w, s)| w != whole && s.fits(seat)),
        };
        let open = all.iter().filter(|s| goes(s));
        open.map(|(place, _, seat)| (*place, *seat)).collect()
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
                pins: seat.hinge.is_some(),
                hollow: seat.hollow,
            })
            .collect()
    }

    /// From what is dragged to the pointer.
    pub fn fit_line(&self) -> Option<(Vec3, (f64, f64))> {
        let fitting = self.fitting.as_ref()?;
        Some((self.seat(fitting.first?)?.at, fitting.held?))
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
        self.hover_fit(drag.start.0, drag.start.1);
        let Some(fitting) = &mut self.fitting else {
            return false;
        };
        let Some(over) = fitting.over else {
            return false;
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
        if fitting.held.take().is_none() {
            return false;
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

    fn put_together(&mut self, first: Place, over: Place) -> Result<String, String> {
        let none = || String::from("one of them is not there any more");
        let ours = self.seat(first).ok_or_else(none)?;
        let theirs = self.seat(over).ok_or_else(none)?;
        let (m, mut joint) = placed(&ours, &theirs);
        if ours.hinge.is_some() {
            let mut piece = |id| {
                let mesh = self.doc.mesh(id).map_err(|e| e.to_string())?;
                Ok::<_, String>(Piece::of_mesh(mesh))
            };
            let (mine, its) = (piece(first.0)?, piece(over.0)?);
            joint = folding(joint, &mine.moved(&m), &its, &theirs);
        }
        let inside = self.held_in(first.0);
        let was = self.doc.node(first.0).map(|n| n.body);
        self.doc
            .put_on(first.0, over.0, &inside, &m, joint)
            .map_err(|e| e.to_string())?;
        // What it has is where it was, moved with it.
        if let (Ok(was), Ok(now), Some(fitting)) = (
            was,
            self.doc.node(first.0).map(|n| n.body),
            &mut self.fitting,
        ) && let Some(found) = fitting.known.get(&was)
        {
            let moved = found.iter().map(|s| s.moved(&m)).collect();
            fitting.known.insert(now, moved);
        }
        let (a, b) = (self.name_of(first.0), self.name_of(over.0));
        Ok(match joint.folds {
            Some(most) => format!("{a} folds on {b}, {most:.0}°"),
            None => format!("{a} turns on {b}"),
        })
    }
}
