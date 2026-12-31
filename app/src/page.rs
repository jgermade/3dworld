//! What egui is told by a page in a browser.
//!
//! `egui-winit` does this for a window. A page has its own names for things, in
//! CSS pixels and with a keyboard that may only exist while a field of text has
//! the focus. There is nothing of a browser in here, so a test can be the page.

use egui::{Event, Modifiers, PointerButton, Pos2, TouchPhase, pos2, vec2};

use crate::touch::{Held, Phase};

pub struct Page {
    egui: egui::Context,
    raw: egui::RawInput,
    keys: Modifiers,
    /// The finger that is a pointer to egui.
    finger: Option<u64>,
    at: Pos2,
    /// Whether the button that is down went down on something of egui's.
    taken: bool,
}

impl Page {
    pub fn new(egui: egui::Context) -> Self {
        Self {
            egui,
            raw: egui::RawInput::default(),
            keys: Modifiers::NONE,
            finger: None,
            at: Pos2::ZERO,
            taken: false,
        }
    }

    /// How large the canvas is, in CSS pixels, and how many of its own make one.
    pub fn sized(&mut self, width: f32, height: f32, scale: f32, most: usize) {
        let all = egui::Rect::from_min_size(Pos2::ZERO, vec2(width, height));
        self.raw.screen_rect = Some(all);
        self.raw.max_texture_side = Some(most);
        let root = self.raw.viewports.entry(egui::ViewportId::ROOT);
        root.or_default().native_pixels_per_point = Some(scale);
    }

    pub fn hold(&mut self, shift: bool, ctrl: bool, meta: bool, alt: bool) -> Held {
        self.keys = Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: meta,
            command: ctrl || meta,
        };
        self.raw.events.push(Event::ModifiersChanged(self.keys));
        Held {
            shift,
            ctrl: ctrl || meta,
            alt,
        }
    }

    /// Whether egui wants it for itself, as for all that follow.
    pub fn moved(&mut self, x: f32, y: f32) -> bool {
        self.at = pos2(x, y);
        self.raw.events.push(Event::PointerMoved(self.at));
        self.egui.egui_is_using_pointer()
    }

    pub fn button(&mut self, button: PointerButton, pressed: bool) -> bool {
        self.raw.events.push(Event::PointerButton {
            pos: self.at,
            button,
            pressed,
            modifiers: self.keys,
        });
        if pressed {
            self.taken = self.egui.egui_is_using_pointer() || self.over();
        }
        self.taken
    }

    /// Whether something of egui's is under the pointer as it is *now*. What egui
    /// says itself is about the last frame, and a page that takes a while to draw
    /// has a pointer that comes, presses and leaves between two of them.
    fn over(&self) -> bool {
        self.egui
            .layer_id_at(self.at)
            .is_some_and(|layer| layer.order != egui::Order::Background)
    }

    pub fn left(&mut self) {
        self.raw.events.push(Event::PointerGone);
    }

    pub fn touched(&mut self, phase: Phase, id: u64, x: f32, y: f32) {
        self.raw.events.push(Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId::from(id),
            phase: match phase {
                Phase::Started => TouchPhase::Start,
                Phase::Moved => TouchPhase::Move,
                Phase::Ended => TouchPhase::End,
                Phase::Cancelled => TouchPhase::Cancel,
            },
            pos: pos2(x, y),
            force: None,
        });
        // The first finger is the pointer, until it is lifted.
        if self.finger.is_some_and(|f| f != id) {
            return;
        }
        match phase {
            Phase::Started => {
                self.finger = Some(id);
                self.moved(x, y);
                self.button(PointerButton::Primary, true);
            }
            Phase::Moved => {
                self.moved(x, y);
            }
            Phase::Ended => {
                self.finger = None;
                self.moved(x, y);
                self.button(PointerButton::Primary, false);
                // And nothing is hovered by a finger that is not there.
                self.left();
            }
            Phase::Cancelled => {
                self.finger = None;
                self.left();
            }
        }
    }

    /// `lines` away from who turns it.
    pub fn scrolled(&mut self, across: f32, lines: f32) -> bool {
        self.raw.events.push(Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(across, lines),
            phase: TouchPhase::Move,
            modifiers: self.keys,
        });
        self.over()
    }

    /// A key by the name that the browser has for it. What it writes is written,
    /// unless Ctrl makes a command of it.
    pub fn key(&mut self, name: &str, pressed: bool, repeat: bool) {
        if pressed && self.keys.command {
            match name {
                "c" | "C" => self.raw.events.push(Event::Copy),
                "x" | "X" => self.raw.events.push(Event::Cut),
                _ => {}
            }
        }
        if let Some(key) = egui::Key::from_name(name) {
            self.raw.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: self.keys,
            });
        }
        if pressed && !self.keys.command && name.chars().count() == 1 {
            self.typed(name);
        }
    }

    /// Text that no key says it is, as a keyboard on a screen has it.
    pub fn typed(&mut self, text: &str) {
        self.raw.events.push(Event::Text(text.to_owned()));
    }

    pub fn pasted(&mut self, text: &str) {
        self.raw.events.push(Event::Paste(text.to_owned()));
    }

    pub fn focused(&mut self, focused: bool) {
        self.raw.focused = focused;
        self.raw.events.push(Event::WindowFocused(focused));
        if !focused {
            self.finger = None;
            self.hold(false, false, false, false);
        }
    }

    /// All of it since the last time this was asked.
    pub fn take(&mut self, seconds: f64) -> egui::RawInput {
        self.raw.time = Some(seconds);
        self.raw.take()
    }
}

/// The name CSS has for a cursor.
pub fn cursor(icon: egui::CursorIcon) -> &'static str {
    use egui::CursorIcon as C;
    match icon {
        C::None => "none",
        C::Help => "help",
        C::PointingHand => "pointer",
        C::Progress => "progress",
        C::Wait => "wait",
        C::Crosshair => "crosshair",
        C::Text => "text",
        C::Move | C::AllScroll => "move",
        C::NoDrop | C::NotAllowed => "not-allowed",
        C::Grab => "grab",
        C::Grabbing => "grabbing",
        C::ResizeHorizontal | C::ResizeColumn | C::ResizeEast | C::ResizeWest => "ew-resize",
        C::ResizeVertical | C::ResizeRow | C::ResizeNorth | C::ResizeSouth => "ns-resize",
        C::ResizeNeSw | C::ResizeNorthEast | C::ResizeSouthWest => "nesw-resize",
        C::ResizeNwSe | C::ResizeNorthWest | C::ResizeSouthEast => "nwse-resize",
        _ => "default",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A button and a field of text, one under the other, and what became of them.
    fn frame(page: &mut Page, text: &mut String, at: f64) -> bool {
        let ctx = page.egui.clone();
        let raw = page.take(at);
        let mut clicked = false;
        let mut out = ctx.run_ui(raw, |ui| {
            clicked = ui
                .add_sized([200.0, 50.0], egui::Button::new("Box"))
                .clicked();
            ui.add_sized([200.0, 50.0], egui::TextEdit::singleline(text));
        });
        // They panic if nobody takes them.
        out.textures_delta.clear();
        clicked
    }

    #[test]
    fn a_finger_presses_a_button_and_two_do_not_press_it_twice() {
        let mut page = Page::new(egui::Context::default());
        page.sized(400.0, 300.0, 2.0, 2048);
        let mut text = String::new();
        frame(&mut page, &mut text, 0.0);
        page.touched(Phase::Started, 5, 100.0, 25.0);
        page.touched(Phase::Started, 6, 120.0, 25.0);
        assert!(!frame(&mut page, &mut text, 0.1));
        page.touched(Phase::Ended, 6, 120.0, 25.0);
        assert!(!frame(&mut page, &mut text, 0.2));
        page.touched(Phase::Ended, 5, 100.0, 25.0);
        assert!(frame(&mut page, &mut text, 0.3));
        assert!(!frame(&mut page, &mut text, 0.4));
        assert_eq!(page.egui.pixels_per_point(), 2.0);
    }

    /// A pointer that comes, presses and leaves between two frames.
    #[test]
    fn what_is_pressed_on_a_card_is_the_cards_though_no_frame_saw_it_come() {
        let mut page = Page::new(egui::Context::default());
        page.sized(400.0, 300.0, 1.0, 2048);
        for at in [0.0, 0.1] {
            let raw = page.take(at);
            let ctx = page.egui.clone();
            let mut out = ctx.run_ui(raw, |ui| {
                egui::Area::new(egui::Id::new("card"))
                    .fixed_pos(pos2(10.0, 10.0))
                    .show(ui.ctx(), |ui| ui.button("Box"));
            });
            out.textures_delta.clear();
        }
        page.moved(20.0, 20.0);
        assert!(page.button(PointerButton::Primary, true));
        assert!(page.button(PointerButton::Primary, false));
        assert!(page.scrolled(0.0, 1.0));
        page.moved(300.0, 200.0);
        assert!(!page.button(PointerButton::Primary, true));
        // It goes on being the scene's when it is let go over the card.
        page.moved(20.0, 20.0);
        assert!(!page.button(PointerButton::Primary, false));
    }

    #[test]
    fn a_key_writes_and_with_ctrl_it_does_not() {
        let mut page = Page::new(egui::Context::default());
        page.sized(400.0, 300.0, 1.0, 2048);
        let mut text = String::new();
        frame(&mut page, &mut text, 0.0);
        page.moved(100.0, 85.0);
        page.button(PointerButton::Primary, true);
        page.button(PointerButton::Primary, false);
        frame(&mut page, &mut text, 0.1);
        assert!(page.egui.egui_wants_keyboard_input());
        for key in ["4", "x"] {
            page.key(key, true, false);
            page.key(key, false, false);
        }
        page.hold(false, true, false, false);
        page.key("d", true, false);
        page.hold(false, false, false, false);
        page.key("Backspace", true, false);
        page.typed("2");
        frame(&mut page, &mut text, 0.2);
        assert_eq!(text, "42");
    }
}
