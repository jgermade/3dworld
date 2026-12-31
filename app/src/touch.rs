//! Fingers on the viewport.
//!
//! egui turns the first finger into a pointer for its own widgets. The viewport
//! is not one of them and is told here: one finger is the left button, so it
//! does whatever the locked keys on screen make a left drag do, and two fingers
//! pan with their middle and zoom with the distance between them.

use w3d_core::kernel::GeometryKernel;

use crate::editor::{Button, Editor, Input, Reaction};

/// Which of Shift, Ctrl and Alt are in force, from the keyboard or the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Started,
    Moved,
    Ended,
    Cancelled,
}

#[derive(Default)]
pub struct Fingers {
    down: Vec<(u64, (f64, f64))>,
    /// Two fingers were down. What the last of them does until it is lifted is
    /// the end of that gesture and not a drag or a click of its own.
    pinched: bool,
}

impl Fingers {
    /// `on_card` is whether the finger landed on the interface; one that did is
    /// egui's until it is lifted.
    pub fn event<K: GeometryKernel + Default>(
        &mut self,
        editor: &mut Editor<K>,
        phase: Phase,
        id: u64,
        (x, y): (f64, f64),
        held: Held,
        on_card: bool,
    ) -> Reaction {
        match phase {
            Phase::Started => {
                if on_card || self.down.len() == 2 {
                    return Reaction::Nothing;
                }
                self.down.push((id, (x, y)));
                editor.cancel_drag();
                let (at, button) = match self.span() {
                    Some((middle, _)) => {
                        self.pinched = true;
                        (middle, Button::Middle)
                    }
                    None if self.pinched => return Reaction::Nothing,
                    None => {
                        // A finger arrives without having hovered, and what a
                        // click takes is what was hovered.
                        editor.input(Input::Move { x, y });
                        ((x, y), Button::Left)
                    }
                };
                editor.input(Input::Down {
                    x: at.0,
                    y: at.1,
                    button,
                    additive: held.shift,
                    ctrl: held.ctrl,
                    alt: held.alt,
                });
                Reaction::Redraw
            }
            Phase::Moved => {
                let before = self.span();
                let Some(finger) = self.down.iter_mut().find(|(i, _)| *i == id) else {
                    return Reaction::Nothing;
                };
                finger.1 = (x, y);
                match (before, self.span()) {
                    (Some((_, was)), Some((middle, now))) => {
                        editor.input(Input::Move {
                            x: middle.0,
                            y: middle.1,
                        });
                        if was > 1.0 && now > 1.0 {
                            // `Scroll` closes in by e^(delta / 10).
                            editor.input(Input::Scroll(-10.0 * (now / was).ln()));
                        }
                        Reaction::Redraw
                    }
                    _ if self.pinched => Reaction::Nothing,
                    _ => editor.input(Input::Move { x, y }),
                }
            }
            Phase::Ended | Phase::Cancelled => {
                let before = self.down.len();
                self.down.retain(|(i, _)| *i != id);
                if self.down.len() == before {
                    return Reaction::Nothing;
                }
                let reaction = if self.pinched || phase == Phase::Cancelled {
                    editor.cancel_drag();
                    Reaction::Redraw
                } else {
                    editor.input(Input::Up {
                        button: Button::Left,
                    })
                };
                if self.down.is_empty() {
                    self.pinched = false;
                }
                reaction
            }
        }
    }

    /// The point between two fingers and how far apart they are.
    fn span(&self) -> Option<((f64, f64), f64)> {
        let [(_, a), (_, b)] = self.down[..] else {
            return None;
        };
        let middle = (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1));
        Some((middle, (a.0 - b.0).hypot(a.1 - b.1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::Command;
    use w3d_kernel_fake::FakeKernel;

    fn editor() -> Editor<FakeKernel> {
        let mut e = Editor::new(FakeKernel::default());
        e.run(Command::AddBox);
        e.set_viewport(1000, 1000);
        e
    }

    use Phase::{Ended, Moved, Started};

    #[test]
    fn one_finger_orbits_and_with_shift_locked_it_pans() {
        for (held, pans) in [
            (Held::default(), false),
            (
                Held {
                    shift: true,
                    ..Held::default()
                },
                true,
            ),
        ] {
            let mut e = editor();
            let before = *e.camera();
            let mut f = Fingers::default();
            f.event(&mut e, Started, 7, (50.0, 500.0), held, false);
            f.event(&mut e, Moved, 7, (150.0, 500.0), held, false);
            f.event(&mut e, Ended, 7, (150.0, 500.0), held, false);
            assert_eq!(e.camera().target != before.target, pans);
            assert_eq!(e.camera().yaw != before.yaw, !pans);
            assert!(!e.is_dragging());
        }
    }

    #[test]
    fn two_fingers_apart_close_in_and_lifting_one_starts_nothing() {
        let mut e = editor();
        let before = *e.camera();
        let mut f = Fingers::default();
        let held = Held::default();
        f.event(&mut e, Started, 1, (400.0, 500.0), held, false);
        f.event(&mut e, Started, 2, (600.0, 500.0), held, false);
        f.event(&mut e, Moved, 1, (300.0, 500.0), held, false);
        f.event(&mut e, Moved, 2, (700.0, 500.0), held, false);
        let after = *e.camera();
        assert!((after.distance - before.distance / 2.0).abs() < 1.0e-6);
        assert_eq!(after.yaw, before.yaw);

        f.event(&mut e, Ended, 1, (300.0, 500.0), held, false);
        f.event(&mut e, Moved, 2, (100.0, 100.0), held, false);
        let reaction = f.event(&mut e, Ended, 2, (100.0, 100.0), held, false);
        assert_eq!(reaction, Reaction::Redraw, "not a click");
        assert_eq!(e.camera().yaw, after.yaw);
    }

    #[test]
    fn a_tap_is_a_click_and_a_finger_on_a_card_is_not_the_viewports() {
        let mut e = editor();
        let mut f = Fingers::default();
        let held = Held::default();
        f.event(&mut e, Started, 1, (5.0, 5.0), held, true);
        assert!(!e.is_dragging());
        f.event(&mut e, Ended, 1, (5.0, 5.0), held, false);

        f.event(&mut e, Started, 2, (500.0, 500.0), held, false);
        assert!(e.is_dragging());
        let tapped = f.event(&mut e, Ended, 2, (500.0, 500.0), held, false);
        assert_ne!(tapped, Reaction::Nothing);
        assert!(!e.is_dragging());
    }
}
