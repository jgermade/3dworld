//! Choosing how thick armour is before it is put on.

use super::Editor;
use w3d_core::kernel::{Capability, GeometryKernel};
use w3d_core::{Armour, NodeId};

#[derive(Clone, Debug, PartialEq)]
pub struct Armouring {
    /// Every shape that gets a frame and armour.
    pub parts: Vec<NodeId>,
    /// As it is on the thinnest of them. The frame is thicker in the others as
    /// they are, and the wall is the same in all.
    pub armour: Armour,
    /// How far the thinnest of them is across, which the sliders go by.
    pub across: f64,
}

/// Three lines of the usual nozzle, in millimetres, where a part has room.
const WALL: f64 = 1.2;
/// Of the bar against the ribs, as a part of the bar.
const GRIP: f64 = -0.025;

impl<K: GeometryKernel> Editor<K> {
    pub fn armouring(&self) -> Option<&Armouring> {
        self.armouring.as_ref()
    }

    /// What of the selection is a shape that armour can be made from.
    fn to_armour(&self) -> Vec<NodeId> {
        let shaped = |id: &NodeId| self.doc.node(*id).is_ok_and(|n| n.shape.is_some());
        let all = self.doc.bodies_under(&self.selection());
        all.into_iter().filter(shaped).collect()
    }

    pub fn can_armour(&self) -> bool {
        self.supports(Capability::SmoothProfile) && !self.to_armour().is_empty()
    }

    fn across(&self, id: NodeId) -> f64 {
        let size = self.doc.bounds(id).map(|b| b.size());
        size.map_or(0.0, |s| s.x.min(s.y))
    }

    pub(super) fn start_armouring(&mut self) -> Result<String, String> {
        let mut parts = self.to_armour();
        if parts.is_empty() {
            return Err(String::from("armour is made from shapes of clay"));
        }
        // The other side follows without being asked.
        if self.symmetry {
            let all = parts.clone();
            parts.retain(|id| {
                let twin = self.twin(*id).filter(|t| all.contains(t));
                let of = |id| all.iter().position(|a| *a == id);
                twin.is_none_or(|t| of(*id) < of(t))
            });
        }
        let across = parts
            .iter()
            .map(|id| self.across(*id))
            .fold(f64::INFINITY, f64::min);
        let frame = across * 0.45;
        self.armouring = Some(Armouring {
            parts,
            armour: Armour {
                wall: WALL.min(across * 0.16),
                frame,
                fit: frame * GRIP,
            },
            across,
        });
        Ok(String::from("armour"))
    }

    pub(super) fn set_armour(&mut self, armour: Armour) -> Result<String, String> {
        let Some(made) = &mut self.armouring else {
            return Err(String::from("there is no armour being made"));
        };
        made.armour = Armour {
            fit: armour.frame * GRIP,
            ..armour
        };
        Ok(String::from("armour"))
    }

    pub(super) fn finish_armouring(&mut self) -> Result<String, String> {
        let Some(made) = self.armouring.clone() else {
            return Err(String::from("there is no armour being made"));
        };
        self.doc.begin_transaction("Armour");
        let mut frames = Vec::new();
        let mut failed = None;
        for &id in &made.parts {
            let more = self.across(id) / made.across;
            let worn = Armour {
                wall: made.armour.wall,
                frame: made.armour.frame * more,
                fit: made.armour.fit * more,
            };
            match self.doc.armour(id, &worn) {
                Ok(frame) => frames.push(frame),
                Err(e) => {
                    failed = Some(format!("{}: {e}", self.name_of(id)));
                    break;
                }
            }
        }
        self.doc.commit_transaction();
        if let Some(why) = failed {
            // All of them or none.
            if !frames.is_empty() {
                self.doc.undo();
            }
            return Err(why);
        }
        self.armouring = None;
        self.doc.clear_selection();
        for frame in &frames {
            if let Some(group) = self.doc.parent_of(*frame) {
                let _ = self.doc.select(group);
            }
        }
        Ok(match frames[..] {
            [one] => format!("armoured {}", self.name_of(one)),
            _ => format!("armoured {} parts", frames.len()),
        })
    }
}
