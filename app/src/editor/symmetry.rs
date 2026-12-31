//! Working on both sides at once.
//!
//! With symmetry on, whatever is done to a part beside the middle is done to
//! the one opposite: made, sized, painted, grouped, bent, deleted. The one
//! opposite is found by its name, which is the same rule `Mirror` names it by
//! — `arm_l` and `arm_r` — so a document needs to remember nothing, and parts
//! that were mirrored by hand are pairs already.

use super::{Editor, other_side};
use w3d_core::kernel::{GeometryKernel, Mat4, Vec3};
use w3d_core::{Node, NodeId};

fn flip() -> Mat4 {
    Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))
}

impl<K: GeometryKernel> Editor<K> {
    pub fn symmetry(&self) -> bool {
        self.symmetry
    }

    fn named(&self, name: &str, group: bool, not: NodeId) -> Option<NodeId> {
        self.doc
            .nodes()
            .find(|(id, n)| *id != not && n.name == name && n.is_group() == group)
            .map(|(id, _)| id)
    }

    pub(super) fn twin(&self, id: NodeId) -> Option<NodeId> {
        let node = self.doc.node(id).ok()?;
        self.named(&other_side(&node.name), node.is_group(), id)
    }

    /// Whether it is wholly on one side of the middle. What crosses it is
    /// symmetrical by being shaped so, and has nothing opposite.
    pub(super) fn aside(&self, id: NodeId) -> bool {
        let near = self.doc.tolerance().linear;
        self.bounds_under(&[id])
            .is_ok_and(|b| !b.is_empty() && (b.min.x >= -near || b.max.x <= near))
    }

    /// Runs `work`, and then does to the other side what it did to this one,
    /// in the same undo step.
    pub(super) fn on_both_sides<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        if !self.symmetry {
            return work(self);
        }
        let before: Vec<(NodeId, Node)> = self.doc.nodes().map(|(id, n)| (id, n.clone())).collect();
        let was = |id: NodeId| before.iter().find(|(b, _)| *b == id).map(|(_, n)| n);
        let done = work(self);

        let differs = |now: &Node, was: &Node| {
            now.name != was.name
                || now.body != was.body
                || now.color != was.color
                || now.visible != was.visible
                || now.joint != was.joint
        };
        let fresh: Vec<NodeId> = self
            .doc
            .nodes()
            .filter(|(id, _)| was(*id).is_none())
            .map(|(id, _)| id)
            .collect();
        let changed: Vec<NodeId> = self
            .doc
            .nodes()
            .filter(|(id, n)| was(*id).is_some_and(|w| differs(n, w)))
            .map(|(id, _)| id)
            .collect();
        let gone: Vec<&Node> = before
            .iter()
            .filter(|(id, _)| self.doc.node(*id).is_err())
            .map(|(_, n)| n)
            .collect();
        if fresh.is_empty() && changed.is_empty() && gone.is_empty() {
            return done;
        }

        self.doc.reopen_transaction();
        for node in gone {
            // Its pair is gone too, unless it went with it.
            let pair = self.doc.nodes().find(|(id, n)| {
                n.name == other_side(&node.name)
                    && n.is_group() == node.is_group()
                    && !fresh.contains(id)
                    && !changed.contains(id)
            });
            if let Some((id, _)) = pair {
                let _ = self.doc.remove(id);
            }
        }
        for &id in &changed {
            let Some(old) = was(id) else { continue };
            let pair = self.named(&other_side(&old.name), old.is_group(), id);
            match pair {
                // Both sides were worked on at once: that is what was asked.
                Some(pair) if changed.contains(&pair) => {}
                Some(pair) => {
                    let name = self.name_of(id);
                    if name != old.name {
                        let _ = self.doc.rename(pair, other_side(&name));
                    }
                    let _ = self.doc.reflect_onto(id, pair, &flip());
                }
                None if self.aside(id) && !self.doc.node(id).is_ok_and(Node::is_group) => {
                    self.make_twin(id);
                }
                None => {}
            }
        }
        for id in fresh {
            if self.aside(id) {
                self.make_twin(id);
            }
        }
        self.doc.commit_transaction();
        done
    }

    /// The part opposite `id`, made if there is none, and beside whatever is
    /// opposite what `id` is in.
    fn make_twin(&mut self, id: NodeId) -> Option<NodeId> {
        let twin = match self.twin(id) {
            Some(twin) => {
                let _ = self.doc.reflect_onto(id, twin, &flip());
                twin
            }
            None if self.doc.node(id).ok()?.is_group() => {
                let twin = self.doc.add_group(other_side(&self.name_of(id)));
                for child in self.doc.children_of(id).to_vec() {
                    if let Some(child) = self.make_twin(child) {
                        let _ = self.doc.reparent(child, Some(twin));
                    }
                }
                let _ = self.doc.reflect_onto(id, twin, &flip());
                twin
            }
            None => *self
                .doc
                .duplicate(&[id], &flip(), other_side)
                .ok()?
                .first()?,
        };
        if let Some(parent) = self.doc.parent_of(id) {
            let opposite = self.twin(parent).unwrap_or(parent);
            let _ = self.doc.reparent(twin, Some(opposite));
        }
        Some(twin)
    }
}
