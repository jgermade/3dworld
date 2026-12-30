//! Drawing a line on a part, which is cut into it when the pointer is let go.

use super::{Drag, Editor};
use w3d_core::NodeId;
use w3d_core::kernel::{Capability, GeometryKernel, Vec3};
use w3d_core::line::{OnSurface, steadied};

#[derive(Clone, Debug, PartialEq)]
pub struct Lining {
    pub width: f64,
    /// The widest worth offering.
    pub widest: f64,
    /// Where the pointer is on a part, before anything is pressed.
    under: Option<OnSurface>,
    on: Option<NodeId>,
    drawn: Vec<OnSurface>,
}

/// How deep a line is for its width: enough of a shadow, and short of the wall
/// of armour as thick as it usually is.
const DEEP: f64 = 0.6;

/// How near the middle, in widths of the line, is taken to mean the middle.
const CATCHES: f64 = 1.5;

fn opposite(line: &[OnSurface]) -> Vec<OnSurface> {
    let flip = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
    line.iter()
        .map(|(at, way)| (flip(*at), flip(*way)))
        .collect()
}

impl<K: GeometryKernel> Editor<K> {
    pub fn lining(&self) -> Option<&Lining> {
        self.lining.as_ref()
    }

    pub(super) fn start_lining(&mut self) -> Result<String, String> {
        if !self.supports(Capability::SmoothProfile) {
            return Err(String::from(Capability::SmoothProfile.absence()));
        }
        let all = self.doc.visible_bounds();
        if all.is_empty() {
            return Err(String::from("there is nothing to draw on"));
        }
        let size = all.size();
        let whole = size.x.max(size.y).max(size.z);
        self.lining = Some(Lining {
            width: whole / 180.0,
            widest: whole / 60.0,
            under: None,
            on: None,
            drawn: Vec::new(),
        });
        Ok(String::from("draw on a part"))
    }

    pub(super) fn set_line_width(&mut self, width: f64) -> Result<String, String> {
        let Some(line) = &mut self.lining else {
            return Err(String::from("no line is being drawn"));
        };
        line.width = width.clamp(line.widest / 10.0, line.widest);
        Ok(String::from("line width"))
    }

    /// The solids that can be seen.
    pub(super) fn seen(&self) -> Vec<NodeId> {
        let seen = self.doc.nodes().filter(|(_, n)| n.visible && !n.is_group());
        seen.map(|(id, _)| id).collect()
    }

    /// The nearest place under the pointer, on one part or on any.
    fn surface_at(&mut self, x: f64, y: f64, only: Option<NodeId>) -> Option<(NodeId, OnSurface)> {
        let seen = only.map_or_else(|| self.seen(), |id| vec![id]);
        self.surface_of(x, y, seen)
    }

    pub(super) fn surface_of(
        &mut self,
        x: f64,
        y: f64,
        seen: Vec<NodeId>,
    ) -> Option<(NodeId, OnSurface)> {
        let (from, along) = self.ray_at(x, y)?;
        let mut best: Option<(f64, NodeId, Vec3)> = None;
        for id in seen {
            let Ok(mesh) = self.doc.mesh(id) else {
                continue;
            };
            let corner = |i: u32| {
                let [x, y, z] = mesh.positions[i as usize];
                Vec3::new(f64::from(x), f64::from(y), f64::from(z))
            };
            for t in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = t.map(corner);
                let Some(far) = super::ray_triangle_intersect(from, along, a, b, c) else {
                    continue;
                };
                if best.is_none_or(|(near, ..)| far < near) {
                    let facing = (b - a).cross(c - a);
                    let facing = if facing.dot(along) > 0.0 {
                        facing * -1.0
                    } else {
                        facing
                    };
                    if let Some(facing) = facing.normalize(0.0) {
                        best = Some((far, id, facing));
                    }
                }
            }
        }
        best.map(|(far, id, facing)| (id, (from + along * far, facing)))
    }

    /// With symmetry, a place by the middle of a part in the middle is in the
    /// middle: a line down the front of a chest is one line and not two that
    /// nearly meet.
    fn caught(&self, on: NodeId, (at, facing): OnSurface) -> OnSurface {
        let near = self.lining.as_ref().map_or(0.0, |l| l.width * CATCHES);
        if !self.symmetry || at.x.abs() > near || self.aside(on) {
            return (at, facing);
        }
        let flat = Vec3::new(0.0, facing.y, facing.z);
        (
            Vec3::new(0.0, at.y, at.z),
            flat.normalize(0.0).unwrap_or(facing),
        )
    }

    pub(super) fn hover_line(&mut self, x: f64, y: f64) {
        let under = self
            .surface_at(x, y, None)
            .map(|(id, at)| self.caught(id, at));
        if let Some(line) = &mut self.lining {
            line.under = under;
        }
    }

    /// Whether the pointer is on something a line can be drawn on.
    pub fn line_is_over(&self) -> bool {
        self.lining.as_ref().is_some_and(|l| l.under.is_some())
    }

    /// Rings as wide as the line, where it would begin and opposite.
    pub fn line_rings(&self) -> Vec<Vec<Vec3>> {
        let Some(line) = &self.lining else {
            return Vec::new();
        };
        let Some(at) = line.drawn.last().copied().or(line.under) else {
            return Vec::new();
        };
        let mut places = vec![at];
        if self.symmetry && at.0.x != 0.0 {
            places.extend(opposite(&[at]));
        }
        places
            .into_iter()
            .filter_map(|(at, facing)| super::sculpt::ring(at, facing, line.width))
            .collect()
    }

    /// A press while drawing. `false` for one beside everything, which turns
    /// the view.
    pub(super) fn start_line(&mut self, drag: &Drag) -> bool {
        if self.lining.is_none() || drag.ctrl {
            return false;
        }
        let Some((id, at)) = self.surface_at(drag.start.0, drag.start.1, None) else {
            return false;
        };
        let at = self.caught(id, at);
        if let Some(line) = &mut self.lining {
            line.on = Some(id);
            line.drawn = vec![at];
        }
        true
    }

    pub(super) fn draw_line(&mut self, x: f64, y: f64) -> bool {
        let Some(on) = self.lining.as_ref().and_then(|l| l.on) else {
            return false;
        };
        // Off the part it was begun on, nothing is drawn.
        if let Some((_, at)) = self.surface_at(x, y, Some(on)) {
            let at = self.caught(on, at);
            if let Some(line) = &mut self.lining {
                line.drawn.push(at);
            }
        }
        true
    }

    /// The button came up: what was drawn is cut. `true` when it ended a line.
    pub(super) fn end_line(&mut self) -> bool {
        let Some(line) = &mut self.lining else {
            return false;
        };
        let Some(on) = line.on.take() else {
            return false;
        };
        let (width, mut drawn) = (line.width, std::mem::take(&mut line.drawn));
        let middle = self.symmetry && !self.aside(on);
        // One that leaves the middle goes on into its reflection. Two that only
        // touch there are two cuts in the same place.
        let at_middle = |p: Option<&OnSurface>| p.is_some_and(|(at, _)| at.x == 0.0);
        if middle && at_middle(drawn.first()) != at_middle(drawn.last()) {
            if at_middle(drawn.last()) {
                drawn.reverse();
            }
            let mut whole = opposite(&drawn);
            whole.reverse();
            // Those in the middle are there once.
            whole.extend(drawn.into_iter().skip_while(|(at, _)| at.x == 0.0));
            drawn = whole;
        }
        let line = steadied(&drawn, width);
        if line.is_empty() {
            self.status = String::from("that line is too short: drag along the part");
            return true;
        }
        let mut lines = vec![line];
        // One that crosses the middle by itself is on both sides already.
        let crosses =
            lines[0].iter().any(|(p, _)| p.x > width) && lines[0].iter().any(|(p, _)| p.x < -width);
        let along = lines[0].iter().all(|(p, _)| p.x.abs() < width);
        if middle && !crosses && !along {
            lines.push(opposite(&lines[0]));
        }
        let cut = self.on_both_sides(|e| e.doc.engrave(on, &lines, width, width * DEEP));
        self.status = match cut {
            Ok(()) => format!("a line on {}", self.name_of(on)),
            Err(e) => format!("could not cut that line: {e}"),
        };
        true
    }

    /// What is being drawn, for the view to show over the part.
    pub fn line_drawn(&self) -> Vec<Vec<Vec3>> {
        let Some(line) = self.lining.as_ref().filter(|l| l.drawn.len() > 1) else {
            return Vec::new();
        };
        let mut lines = vec![line.drawn.clone()];
        if self.symmetry {
            lines.push(opposite(&line.drawn));
        }
        let places = |l: Vec<OnSurface>| l.into_iter().map(|(at, _)| at).collect();
        lines.into_iter().map(places).collect()
    }
}
