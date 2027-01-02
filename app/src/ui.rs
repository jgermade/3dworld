//! What the modeller looks like: cards that float over the scene, icons, and a
//! bar that offers what fits what is selected.
//!
//! Three rules hold it together, and each replaced something that was there:
//!
//! - **The tools are grey; what is selected is orange**, the same orange the
//!   viewport tints it with. Nothing else in the chrome has a colour, so the
//!   colours on screen are the model's.
//! - **A control is where it always is.** The bar at the bottom changes what it
//!   offers with the selection, and does not follow it about: a button that
//!   moves under the pointer is pressed by mistake.
//! - **What cannot be done now is not shown; what this build cannot do is shown
//!   grey and says why.** The two mean opposite things to a user — see
//!   [`capable`].
//!
//! Nothing from the GPU is in any signature here, so a test can draw all of it.

use egui::{Color32, Modifiers, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use w3d_core::NodeId;
use w3d_core::kernel::{BooleanOp, Capability, GeometryKernel, Vec3};

use crate::editor::{
    Armouring, Axis, Command, Editor, Ground, JointKind, Jointing, Kind, Lining, Sketching, Tool,
    ViewDirection,
};
use crate::files::execute_command;
use crate::scene::{BAND_COLORS, REFERENCE_COLOR};
use w3d_core::reference::BANDS;
use w3d_core::sections::Sections;

pub const PANEL: Color32 = Color32::from_rgb(0x1d, 0x1d, 0x1f);
const SURFACE: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2e);
const RAISED: Color32 = Color32::from_rgb(0x3e, 0x3e, 0x42);
const LINE: Color32 = Color32::from_rgb(0x36, 0x36, 0x3a);
const TEXT: Color32 = Color32::from_rgb(0xee, 0xee, 0xee);
const MUTED: Color32 = Color32::from_rgb(0xa9, 0xa9, 0xae);
/// What is selected, here and in the viewport.
/// What is being drawn when it will be cut away.
pub const CUT: Color32 = Color32::from_rgb(0xf0, 0x5a, 0x5a);
pub const MARK: Color32 = Color32::from_rgb(0xff, 0x9a, 0x3c);
/// A sketch that nothing is being done with, and the plane one is drawn on.
pub const INK: Color32 = Color32::from_rgb(0x8f, 0xd3, 0xff);
pub const PAPER: Color32 = Color32::from_rgb(0xa9, 0xb4, 0xc6);

/// A line that is thrown from one thing for another to be put on.
pub const GUIDE: Color32 = Color32::from_rgb(0xff, 0x6a, 0xd5);

/// Between the cards, and between them and the window.
const GAP: f32 = 10.0;
const LEFT: f32 = 236.0;
const RIGHT: f32 = 264.0;
/// How wide the card on the right is while something is being made.
const MAKING: f32 = 378.0;

// ---- icons -----------------------------------------------------------------

/// Drawn with a line, in a square of 16. A stroke is a run of points; a circle
/// is its centre and radius.
#[derive(Clone, Copy)]
pub struct Icon {
    lines: &'static [&'static [(f32, f32)]],
    rings: &'static [(f32, f32, f32)],
}

macro_rules! icon {
    ($name:ident, [$($line:expr),* $(,)?], [$($ring:expr),* $(,)?]) => {
        const $name: Icon = Icon { lines: &[$(&$line),*], rings: &[$($ring),*] };
    };
}

icon!(
    SQUARE,
    [[
        (2.5, 4.0),
        (13.5, 4.0),
        (13.5, 12.0),
        (2.5, 12.0),
        (2.5, 4.0)
    ]],
    []
);
icon!(CIRCLE, [], [(8.0, 8.0, 5.8)]);
icon!(
    MOVE,
    [[(3.5, 2.5), (12.8, 7.6), (8.6, 8.8), (6.6, 13.0), (3.5, 2.5)]],
    []
);
icon!(
    BOX,
    [
        [
            (8., 1.8),
            (13.8, 4.8),
            (13.8, 11.2),
            (8., 14.2),
            (2.2, 11.2),
            (2.2, 4.8),
            (8., 1.8)
        ],
        [(2.2, 4.8), (8., 7.8), (13.8, 4.8)],
        [(8., 7.8), (8., 14.2)]
    ],
    []
);
icon!(
    SPHERE,
    [[(2., 8.), (4.5, 9.8), (8., 10.4), (11.5, 9.8), (14., 8.)]],
    [(8., 8., 6.)]
);
icon!(
    CYLINDER,
    [[
        (3., 4.),
        (3., 12.),
        (5., 13.6),
        (8., 14.2),
        (11., 13.6),
        (13., 12.),
        (13., 4.),
        (11., 2.4),
        (8., 1.8),
        (5., 2.4),
        (3., 4.),
        (5., 5.6),
        (8., 6.2),
        (11., 5.6),
        (13., 4.)
    ]],
    []
);
icon!(
    CONE,
    [[
        (5.8, 2.6),
        (2.4, 11.8),
        (4.6, 13.5),
        (8., 14.1),
        (11.4, 13.5),
        (13.6, 11.8),
        (10.2, 2.6),
        (8., 2.),
        (5.8, 2.6),
        (8., 3.4),
        (10.2, 2.6)
    ]],
    []
);
icon!(
    EXTRUDE,
    [
        [(2.5, 9.5), (8., 6.8), (13.5, 9.5), (8., 12.2), (2.5, 9.5)],
        [
            (2.5, 9.5),
            (2.5, 11.5),
            (8., 14.2),
            (13.5, 11.5),
            (13.5, 9.5)
        ],
        [(8., 7.), (8., 1.6)],
        [(5.8, 3.8), (8., 1.6), (10.2, 3.8)]
    ],
    []
);
icon!(
    REVOLVE,
    [
        [(8., 1.5), (8., 14.5)],
        [
            (5.5, 4.2),
            (3., 5.6),
            (2., 8.),
            (3., 10.4),
            (5.5, 11.8),
            (10.5, 11.8),
            (13., 10.4),
            (14., 8.),
            (13., 5.6),
            (10.5, 4.2)
        ],
        [(12.4, 2.4), (10.5, 4.2), (12.4, 6.)]
    ],
    []
);
icon!(
    SWEEP,
    [[(4., 12.), (4.4, 7.5), (7., 5.), (11.6, 4.6)]],
    [(4., 12.6, 1.9), (12.6, 4.4, 1.9)]
);
icon!(
    PEN,
    [
        [
            (2.8, 13.2),
            (3.4, 10.3),
            (10.8, 2.9),
            (13.1, 5.2),
            (5.7, 12.6),
            (2.8, 13.2)
        ],
        [(9.2, 4.5), (11.5, 6.8)]
    ],
    []
);
icon!(
    GROUP,
    [[
        (1.8, 12.8),
        (1.8, 3.2),
        (6.2, 3.2),
        (7.8, 5.),
        (14.2, 5.),
        (14.2, 12.8),
        (1.8, 12.8)
    ]],
    []
);
icon!(
    UNDO,
    [
        [(6., 3.), (2.5, 6.5), (6., 10.)],
        [
            (3., 6.5),
            (9.4, 6.5),
            (12., 7.6),
            (13., 10.),
            (12., 12.6),
            (9.4, 13.7),
            (7., 13.7)
        ]
    ],
    []
);
icon!(
    REDO,
    [
        [(10., 3.), (13.5, 6.5), (10., 10.)],
        [
            (13., 6.5),
            (6.6, 6.5),
            (4., 7.6),
            (3., 10.),
            (4., 12.6),
            (6.6, 13.7),
            (9., 13.7)
        ]
    ],
    []
);
icon!(
    FIT,
    [
        [(2.5, 5.5), (2.5, 2.5), (5.5, 2.5)],
        [(10.5, 2.5), (13.5, 2.5), (13.5, 5.5)],
        [(13.5, 10.5), (13.5, 13.5), (10.5, 13.5)],
        [(5.5, 13.5), (2.5, 13.5), (2.5, 10.5)]
    ],
    [(8., 8., 2.2)]
);
icon!(
    UP,
    [
        [(3.5, 13.0), (3.5, 6.0), (12.5, 6.0)],
        [(9.5, 3.0), (12.5, 6.0), (9.5, 9.0)]
    ],
    []
);
icon!(
    SECTIONS,
    [
        [(5.5, 2.5), (10.5, 2.5)],
        [(3.0, 6.5), (13.0, 6.5)],
        [(4.5, 10.0), (11.5, 10.0)],
        [(6.0, 13.5), (10.0, 13.5)],
    ],
    []
);
icon!(
    LINES,
    [
        [
            (3.0, 3.0),
            (13.0, 3.0),
            (13.0, 13.0),
            (3.0, 13.0),
            (3.0, 3.0)
        ],
        [(3.0, 3.0), (13.0, 13.0)],
    ],
    []
);
icon!(
    GRID,
    [
        [
            (2.5, 2.5),
            (13.5, 2.5),
            (13.5, 13.5),
            (2.5, 13.5),
            (2.5, 2.5)
        ],
        [(2.5, 6.2), (13.5, 6.2)],
        [(2.5, 9.8), (13.5, 9.8)],
        [(6.2, 2.5), (6.2, 13.5)],
        [(9.8, 2.5), (9.8, 13.5)]
    ],
    []
);
icon!(
    COPY,
    [
        [
            (5.5, 5.5),
            (13.8, 5.5),
            (13.8, 13.8),
            (5.5, 13.8),
            (5.5, 5.5)
        ],
        [
            (3.4, 10.5),
            (2.2, 10.5),
            (2.2, 2.2),
            (10.5, 2.2),
            (10.5, 3.4)
        ]
    ],
    []
);
icon!(
    MIRROR,
    [
        [(8., 1.6), (8., 3.8)],
        [(8., 6.), (8., 10.)],
        [(8., 12.2), (8., 14.4)],
        [(5.8, 4.), (5.8, 12.), (1.6, 12.), (5.8, 4.)],
        [(10.2, 4.), (10.2, 12.), (14.4, 12.), (10.2, 4.)]
    ],
    []
);
icon!(
    MAGNET,
    [
        [
            (3.2, 2.2),
            (3.2, 8.6),
            (4.4, 11.6),
            (8., 13.4),
            (11.6, 11.6),
            (12.8, 8.6),
            (12.8, 2.2),
            (9.6, 2.2),
            (9.6, 8.4),
            (8., 10.),
            (6.4, 8.4),
            (6.4, 2.2),
            (3.2, 2.2)
        ],
        [(3.2, 5.2), (6.4, 5.2)],
        [(9.6, 5.2), (12.8, 5.2)]
    ],
    []
);
icon!(
    TRASH,
    [
        [(2.5, 4.5), (13.5, 4.5)],
        [(6., 4.5), (6., 2.3), (10., 2.3), (10., 4.5)],
        [(4., 4.5), (4.7, 13.7), (11.3, 13.7), (12., 4.5)]
    ],
    []
);
icon!(
    EYE,
    [[
        (1.4, 8.),
        (4., 5.),
        (8., 3.8),
        (12., 5.),
        (14.6, 8.),
        (12., 11.),
        (8., 12.2),
        (4., 11.),
        (1.4, 8.)
    ]],
    [(8., 8., 2.)]
);
icon!(
    HIDDEN,
    [
        [(1.4, 8.), (4., 10.6), (8., 11.8), (12., 10.6), (14.6, 8.)],
        [(4., 10.6), (2.9, 12.6)],
        [(8., 11.8), (8., 14.)],
        [(12., 10.6), (13.1, 12.6)]
    ],
    []
);
icon!(OPEN, [[(4., 6.), (8., 10.), (12., 6.)]], []);
icon!(CLOSED, [[(6., 4.), (10., 8.), (6., 12.)]], []);
icon!(
    ROUND,
    [[(2.5, 13.5), (2.5, 8.), (4.1, 4.1), (8., 2.5), (13.5, 2.5)]],
    []
);
icon!(
    BEVEL,
    [[(2.5, 13.5), (2.5, 7.), (7., 2.5), (13.5, 2.5)]],
    []
);
icon!(
    SHELL,
    [
        [(2.2, 3.), (13.8, 3.), (13.8, 13.5), (2.2, 13.5), (2.2, 3.)],
        [(5., 3.), (5., 10.7), (11., 10.7), (11., 3.)]
    ],
    []
);
icon!(
    PULL,
    [
        [
            (2.5, 10.5),
            (13.5, 10.5),
            (13.5, 13.5),
            (2.5, 13.5),
            (2.5, 10.5)
        ],
        [(8., 8.4), (8., 1.8)],
        [(5.5, 4.3), (8., 1.8), (10.5, 4.3)]
    ],
    []
);
icon!(
    UNITE,
    [[
        (2., 2.),
        (10., 2.),
        (10., 6.),
        (14., 6.),
        (14., 14.),
        (6., 14.),
        (6., 10.),
        (2., 10.),
        (2., 2.)
    ]],
    []
);
icon!(
    SUBTRACT,
    [
        [
            (2., 2.),
            (10., 2.),
            (10., 6.),
            (6., 6.),
            (6., 10.),
            (2., 10.),
            (2., 2.)
        ],
        [(12., 6.), (14., 6.), (14., 8.)],
        [(14., 12.), (14., 14.), (12., 14.)],
        [(8., 14.), (6., 14.), (6., 12.)]
    ],
    []
);
icon!(
    INTERSECT,
    [
        [(2., 2.), (10., 2.), (10., 10.), (2., 10.), (2., 2.)],
        [(6., 6.), (14., 6.), (14., 14.), (6., 14.), (6., 6.)],
        [(6., 10.), (10., 6.)]
    ],
    []
);
icon!(
    RULER,
    [
        [(1.8, 5.), (14.2, 5.), (14.2, 11.), (1.8, 11.), (1.8, 5.)],
        [(5., 5.), (5., 8.)],
        [(8., 5.), (8., 8.)],
        [(11., 5.), (11., 8.)]
    ],
    []
);
icon!(
    JOINT,
    [
        [(8., 1.4), (8., 4.6)],
        [(8., 11.4), (8., 14.6)],
        [(1.4, 8.), (4.6, 8.)],
        [(11.4, 8.), (14.6, 8.)]
    ],
    [(8., 8., 3.4)]
);
icon!(
    TARGET,
    [
        [(8., 1.4), (8., 5.)],
        [(8., 11.), (8., 14.6)],
        [(1.4, 8.), (5., 8.)],
        [(11., 8.), (14.6, 8.)]
    ],
    [(8., 8., 5.), (8., 8., 0.8)]
);
icon!(CHECK, [[(3., 8.5), (6.5, 12.), (13., 4.5)]], []);
icon!(
    CLAY,
    [[
        (2., 13.),
        (3., 8.),
        (6., 6.),
        (8., 2.5),
        (11., 5.),
        (13.5, 9.),
        (14., 13.),
        (2., 13.)
    ]],
    []
);
icon!(CLOSE, [[(4., 4.), (12., 12.)], [(12., 4.), (4., 12.)]], []);

impl Icon {
    fn paint(self, ui: &Ui, rect: Rect, color: Color32) {
        let k = rect.width() / 16.0;
        let at = |(x, y): (f32, f32)| rect.min + vec2(x, y) * k;
        let stroke = Stroke::new(1.35 * k.max(0.9), color);
        for line in self.lines {
            ui.painter()
                .line(line.iter().map(|&p| at(p)).collect(), stroke);
        }
        for &(x, y, r) in self.rings {
            ui.painter().circle_stroke(at((x, y)), r * k, stroke);
        }
    }
}

// ---- pieces ----------------------------------------------------------------

/// Sets the look of every egui widget, once per context.
pub fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.interact_size.y = 26.0;
        for font in s.text_styles.values_mut() {
            font.size = font.size.max(12.5);
        }
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = PANEL;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.menu_corner_radius = 10.0.into();
        v.extreme_bg_color = SURFACE;
        v.text_edit_bg_color = Some(SURFACE);
        v.selection.bg_fill = MARK.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, MARK);
        for (w, fill) in [
            (&mut v.widgets.inactive, SURFACE),
            (&mut v.widgets.hovered, RAISED),
            (&mut v.widgets.active, RAISED),
            (&mut v.widgets.open, RAISED),
        ] {
            // What a checkbox is drawn with, which has to show on a card.
            w.bg_fill = RAISED;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.corner_radius = 7.0.into();
            w.expansion = 0.0;
        }
    });
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(12.0)
        .inner_margin(10.0)
        .shadow(egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(80),
        })
}

/// A card at a fixed place over the scene.
fn floating<R>(
    ctx: &egui::Context,
    id: &'static str,
    at: egui::Pos2,
    pivot: egui::Align2,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Area::new(egui::Id::new(id))
        .fixed_pos(at)
        .pivot(pivot)
        .constrain(false)
        .show(ctx, |ui| card().show(ui, add).inner)
}

/// The card on the right, `wide` from edge to edge.
fn side_card(
    ctx: &egui::Context,
    room: Room,
    id: &'static str,
    wide: f32,
    add: impl FnOnce(&mut Ui),
) -> Rect {
    floating(ctx, id, room.right(), egui::Align2::RIGHT_TOP, |ui| {
        ui.set_width(room.inside(wide));
        room.scrolled(ui, id, add);
    })
    .response
    .rect
}

/// Everything a hand-drawn button has in common: what it is called, that it is
/// a button, and what it looks like under a pointer or with the keyboard on it.
fn drawn(ui: &mut Ui, size: Vec2, name: &str, on: bool) -> (Response, Color32) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, name));
    let fill = if on {
        RAISED
    } else if response.hovered() || response.is_pointer_button_down_on() {
        ui.visuals().widgets.hovered.weak_bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 7.0, fill);
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 7.0, Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
    }
    let ink = if on || response.hovered() {
        TEXT
    } else {
        MUTED
    };
    (response, ink)
}

/// A button that is only an icon. Its name is on hover and for assistive
/// technology.
fn icon_button(ui: &mut Ui, icon: Icon, name: &str, keys: &str, on: bool) -> Response {
    let (response, ink) = drawn(ui, vec2(28.0, 26.0), name, on);
    icon.paint(
        ui,
        Rect::from_center_size(response.rect.center(), Vec2::splat(16.0)),
        ink,
    );
    response.on_hover_text(with_keys(name, keys))
}

/// An icon over its name: what can be added.
fn tile(ui: &mut Ui, icon: Icon, name: &str, keys: &str) -> Response {
    let size = vec2(66.0, 50.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
    let fill = if response.hovered() { RAISED } else { SURFACE };
    ui.painter().rect_filled(rect, 8.0, fill);
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 8.0, Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
    }
    let top = rect.center_top() + vec2(0.0, 17.0);
    icon.paint(ui, Rect::from_center_size(top, Vec2::splat(18.0)), TEXT);
    ui.painter().text(
        rect.center_bottom() - vec2(0.0, 6.0),
        egui::Align2::CENTER_BOTTOM,
        name,
        egui::FontId::proportional(12.0),
        MUTED,
    );
    if keys.is_empty() {
        response
    } else {
        response.on_hover_text(with_keys(name, keys))
    }
}

/// An icon beside its name: what can be done to what is selected.
fn action(ui: &mut Ui, icon: Icon, name: &str, keys: &str) -> Response {
    let font = egui::FontId::proportional(13.0);
    let text = ui.painter().layout_no_wrap(name.to_owned(), font, TEXT);
    let (response, _) = drawn(ui, vec2(text.size().x + 38.0, 30.0), name, false);
    let left = response.rect.left_center();
    icon.paint(
        ui,
        Rect::from_center_size(left + vec2(16.0, 0.0), Vec2::splat(15.0)),
        TEXT,
    );
    ui.painter()
        .galley(left + vec2(29.0, -text.size().y / 2.0), text, TEXT);
    if keys.is_empty() {
        response
    } else {
        response.on_hover_text(with_keys(name, keys))
    }
}

/// One of several, of which one is on.
fn choice(ui: &mut Ui, icon: Icon, name: &str, on: bool) -> Response {
    let font = egui::FontId::proportional(13.0);
    let text = ui.painter().layout_no_wrap(name.to_owned(), font, TEXT);
    let (response, ink) = drawn(ui, vec2(text.size().x + 38.0, 30.0), name, on);
    let left = response.rect.left_center();
    icon.paint(
        ui,
        Rect::from_center_size(left + vec2(16.0, 0.0), Vec2::splat(15.0)),
        ink,
    );
    ui.painter().galley_with_override_text_color(
        left + vec2(29.0, -text.size().y / 2.0),
        text,
        ink,
    );
    response
}

fn with_keys(name: &str, keys: &str) -> String {
    if keys.is_empty() {
        name.to_owned()
    } else {
        format!("{name}   {keys}")
    }
}

/// A control that the build behind it can actually serve.
///
/// Two reasons a control can be unavailable, and they are kept apart because
/// they mean opposite things to a user. One is about the *document*: nothing is
/// selected, no face is picked — select something and it is offered, so until
/// then it is simply not there. A missing [`Capability`] is about the *build*:
/// it will not come back today, and the only useful next step is a different
/// build. So that one is drawn, grey, and says so.
///
/// The sentence itself is [`Capability::absence`], which lives beside the enum
/// rather than here: the same words belong in a status bar, a log and a
/// tooltip, and a UI that writes its own wording is a UI where the three drift
/// apart.
fn capable<K: GeometryKernel + Default>(
    ui: &mut Ui,
    editor: &Editor<K>,
    cap: Capability,
    draw: impl FnOnce(&mut Ui) -> Response,
) -> bool {
    if editor.supports(cap) {
        return draw(ui).clicked();
    }
    let _ = ui
        .add_enabled(false, draw)
        .on_disabled_hover_text(cap.absence());
    false
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).strong().size(13.5));
}

fn muted(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(MUTED).size(12.0)
}

fn upright(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(5.0, 18.0), Sense::hover());
    ui.painter()
        .vline(rect.center().x, rect.y_range(), Stroke::new(1.0, LINE));
}

// ---- keys for a screen without them ----------------------------------------

/// Shift, Ctrl and Alt as buttons that stay down, for a screen nobody can hold
/// a key on.
///
/// The lock is put into egui's input before anything reads it, so a control
/// that asks what is held does not know there are two ways to hold it. Key
/// presses are left alone.
#[derive(Default)]
struct Locks {
    keyboard: Modifiers,
    locked: Modifiers,
    /// What egui was last told, because telling it again is a repaint.
    told: Modifiers,
}

impl egui::Plugin for Locks {
    fn debug_name(&self) -> &'static str {
        "w3d_locks"
    }

    fn input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        let now = self.keyboard | self.locked;
        if now != self.told {
            input
                .events
                .insert(0, egui::Event::ModifiersChanged(self.keyboard));
        }
        for event in &mut input.events {
            match event {
                egui::Event::ModifiersChanged(held) => {
                    self.keyboard = *held;
                    *held |= self.locked;
                }
                egui::Event::PointerButton { modifiers, .. } => *modifiers |= self.locked,
                _ => {}
            }
        }
        self.told = self.keyboard | self.locked;
    }
}

/// The keys locked on the screen.
pub fn locked(ctx: &egui::Context) -> Modifiers {
    ctx.plugin_or_default::<Locks>().lock().locked
}

fn keys_card(ctx: &egui::Context, screen: Rect, above: f32) -> Rect {
    let at = pos2(screen.left() + GAP, above - GAP);
    // One over the other, beside what can be done and not in its way.
    let keys = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.vertical(|ui| lock_keys(ui, vec2(54.0, KEY)));
    };
    floating(ctx, "w3d_keys", at, egui::Align2::LEFT_BOTTOM, keys)
        .response
        .rect
}

/// How tall a key is for a finger, and for a pointer.
const KEY: f32 = 40.0;
const SMALL_KEY: f32 = 20.0;

/// In their own order, in a row that is filled from the right.
fn keys_row(ui: &mut Ui, key: egui::Vec2) {
    let size = vec2(3.0 * key.x + 8.0, key.y);
    let order = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, order, |ui| lock_keys(ui, key));
}

fn lock_keys(ui: &mut Ui, size: egui::Vec2) {
    let ctx = &ui.ctx().clone();
    ui.spacing_mut().item_spacing.x = 4.0;
    let held = ui.input(|i| i.modifiers);
    let mut locks = locked(ctx);
    for (name, key) in [
        ("Shift", Modifiers::SHIFT),
        ("Ctrl", Modifiers::CTRL | Modifiers::COMMAND),
        ("Alt", Modifiers::ALT),
    ] {
        let on = locks.contains(key);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, format!("Lock {name}"))
        });
        let (fill, ink) = if on {
            (MARK, PANEL)
        } else if response.hovered() || held.contains(key) {
            (RAISED, TEXT)
        } else {
            (SURFACE, TEXT)
        };
        let corner = size.y * 0.2;
        ui.painter().rect_filled(rect, corner, fill);
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                corner,
                Stroke::new(1.5, TEXT),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            name,
            egui::FontId::proportional(if size.y < KEY { 11.5 } else { 13.0 }),
            ink,
        );
        if response.clicked() {
            locks = Modifiers {
                shift: locks.shift ^ key.shift,
                ctrl: locks.ctrl ^ key.ctrl,
                command: locks.command ^ key.command,
                alt: locks.alt ^ key.alt,
                ..locks
            };
            ctx.plugin_or_default::<Locks>().lock().locked = locks;
            ctx.request_repaint();
        }
        response.on_hover_text(if on {
            format!("{name} is locked: press to let it go")
        } else {
            format!("Keep {name} held")
        });
    }
}

// ---- the whole of it -------------------------------------------------------

/// What the bottom card says about the scene, which only the shell knows.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub triangles: u32,
}

/// Below this the cards at the sides, the bar between them and what is worked on
/// do not all fit: a tablet, a phone, half a screen.
const WIDE: f32 = 1150.0;
/// And below these there is room for one card and the scene under it.
const SINGLE: Vec2 = vec2(700.0, 560.0);

/// How the cards share the window.
#[derive(Clone, Copy)]
struct Room {
    screen: Rect,
    /// It has been touched, and the keys are where a thumb is.
    touch: bool,
    /// The bar goes from side to side with the cards under it, which can be put
    /// away with a button each.
    narrow: bool,
    /// One card at a time.
    single: bool,
    /// Where the cards at the sides begin.
    top: f32,
    /// Where they have to have ended.
    bottom: f32,
}

impl Room {
    fn new(screen: Rect, touch: bool) -> Self {
        Self {
            screen,
            touch,
            narrow: screen.width() < WIDE,
            single: screen.width() < SINGLE.x || screen.height() < SINGLE.y,
            top: screen.top() + GAP,
            bottom: screen.bottom() - GAP,
        }
    }

    /// The middle of what the cards at the sides leave.
    fn middle(&self) -> f32 {
        if self.narrow {
            self.screen.center().x
        } else {
            (self.screen.left() + LEFT + self.screen.right() - RIGHT) / 2.0
        }
    }

    fn left(&self) -> egui::Pos2 {
        pos2(self.screen.left() + GAP, self.top)
    }

    fn right(&self) -> egui::Pos2 {
        pos2(self.screen.right() - GAP, self.top)
    }

    /// What is inside a card `wide` from edge to edge, or as wide as there is.
    fn inside(&self, wide: f32) -> f32 {
        wide.min(self.screen.width() - 2.0 * GAP) - 22.0
    }

    /// Scrolls what is taller than its place, where a place is short.
    fn scrolled(&self, ui: &mut Ui, id: &str, add: impl FnOnce(&mut Ui)) {
        if !self.narrow {
            return add(ui);
        }
        let tall = (self.bottom - self.top - 22.0).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(tall)
            .min_scrolled_height(tall)
            .auto_shrink([false, true])
            .show(ui, add);
    }
}

/// Whether what is being made has the card on the right.
fn making<K: GeometryKernel + Default>(editor: &Editor<K>) -> bool {
    editor.jointing().is_some()
        || editor.armouring().is_some()
        || editor.lining().is_some()
        || editor.sections().is_some()
}

/// Which cards are out in a narrow window.
#[derive(Clone, Copy, PartialEq)]
struct Open {
    add: bool,
    parts: bool,
    settings: bool,
    /// Whether something was being made, whose card comes out as it begins.
    making: bool,
}

impl Open {
    const NONE: Self = Self {
        add: false,
        parts: false,
        settings: false,
        making: false,
    };

    fn id() -> egui::Id {
        egui::Id::new("w3d_open")
    }

    /// What was out, changed by what has begun or ended since.
    fn now<K: GeometryKernel + Default>(
        ctx: &egui::Context,
        editor: &Editor<K>,
        room: Room,
    ) -> Self {
        let making = making(editor);
        let mut open = ctx.data(|d| d.get_temp(Self::id())).unwrap_or(Self {
            add: true,
            parts: !room.single,
            settings: !room.single,
            making: false,
        });
        if room.single {
            if making != open.making {
                open = Self {
                    settings: making,
                    ..Self::NONE
                };
            }
            // It may have been wider a moment ago.
            if open.settings {
                open = Self {
                    settings: true,
                    ..Self::NONE
                };
            } else if open.add {
                open.parts = false;
            }
        } else if making {
            open.settings = true;
        }
        open.making = making;
        open
    }
}

/// Draws every card and returns the part of the window they leave free, which
/// is where a manipulator may be drawn and grabbed.
pub fn cards<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    editor: &mut Editor<K>,
    show_grid: &mut bool,
    show_lines: &mut bool,
    counts: Counts,
) -> Rect {
    let mut room = Room::new(
        ctx.viewport_rect(),
        ctx.input(egui::InputState::has_touch_screen),
    );
    let screen = room.screen;
    if !room.narrow {
        let bar = top_bar(ctx, room, editor, None, show_grid, show_lines);
        let add = add_card(ctx, room, editor);
        parts_card(ctx, room, add.bottom() + GAP, editor);
        // The cards of what is being made are wider than the one the bar keeps
        // clear of.
        if bar.right() + GAP + MAKING > screen.right() - GAP && making(editor) {
            room.top = bar.bottom() + GAP;
        }
        inspector(ctx, room, editor);
        let bottom = bottom_bar(ctx, room, editor, counts);
        return Rect::from_min_max(
            pos2(screen.left() + GAP + LEFT, bar.bottom()),
            pos2(screen.right() - GAP - RIGHT, bottom.top()),
        );
    }

    let mut open = Open::now(ctx, editor, room);
    let bar = top_bar(ctx, room, editor, Some(&mut open), show_grid, show_lines);
    let bottom = bottom_bar(ctx, room, editor, counts);
    room.top = bar.bottom() + GAP;
    room.bottom = bottom.top() - GAP;
    let mut free = Rect::from_min_max(
        pos2(screen.left(), bar.bottom()),
        pos2(screen.right(), bottom.top()),
    );
    let mut below = room.top;
    if open.add {
        let (before, drew) = (editor.document().changes(), editor.sketching().is_some());
        let card = add_card(ctx, room, editor);
        below = card.bottom() + GAP;
        free.min.x = card.right();
        if room.single {
            free = Rect::from_min_max(pos2(screen.left(), card.bottom()), free.max);
            // It has done what it was out for, and is over what was added.
            if before != editor.document().changes() || drew != editor.sketching().is_some() {
                open.add = false;
                ctx.request_repaint();
            }
        }
    }
    if open.parts {
        let card = parts_card(ctx, room, below, editor);
        if room.single {
            free.min.y = card.bottom();
        } else {
            free.min.x = card.right();
        }
    }
    if open.settings
        && let Some(card) = inspector(ctx, room, editor)
    {
        if room.single {
            free.min.y = card.bottom();
        } else {
            free.max.x = card.left();
        }
    }
    ctx.data_mut(|d| d.insert_temp(Open::id(), open));
    free
}

fn top_bar<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
    open: Option<&mut Open>,
    show_grid: &mut bool,
    show_lines: &mut bool,
) -> Rect {
    let at = pos2(room.middle(), room.top);
    floating(ctx, "w3d_top", at, egui::Align2::CENTER_TOP, |ui| {
        in_rows(ui, room, |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            file_menu(ui, editor);
            upright(ui);
            if let Some(open) = open {
                card_buttons(ui, room, editor, open);
                upright(ui);
            }
            if icon_button(ui, UNDO, "Undo", "Ctrl Z", false).clicked() {
                execute_command(editor, Command::Undo);
            }
            if icon_button(ui, REDO, "Redo", "Ctrl Shift Z", false).clicked() {
                execute_command(editor, Command::Redo);
            }
            upright(ui);
            // From the other side while Ctrl is down.
            let other = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
            for (axis, near, far) in [
                (0, ViewDirection::Right, ViewDirection::Left),
                (1, ViewDirection::Front, ViewDirection::Back),
                (2, ViewDirection::Top, ViewDirection::Bottom),
            ] {
                if view_button(ui, axis, if other { far } else { near }).clicked() {
                    execute_command(editor, Command::SetView(if other { far } else { near }));
                }
            }
            if text_button(ui, "3D", "3D", false)
                .on_hover_text("Look from a corner")
                .clicked()
            {
                execute_command(editor, Command::SetView(ViewDirection::Iso));
            }
            let some = !editor.selection().is_empty();
            let near = some && ui.input(|i| i.modifiers.shift);
            let (name, keys, view) = if near {
                ("See what is selected", "Shift F", Command::ZoomToSelection)
            } else {
                ("See everything", "F", Command::ZoomToFit)
            };
            let fit = icon_button(ui, FIT, name, keys, near);
            let fit = if some && !near {
                fit.on_hover_text("With Shift, only what is selected")
            } else {
                fit
            };
            if fit.clicked() {
                execute_command(editor, view);
            }
            if icon_button(ui, MAGNET, "Snap", "M", editor.snaps())
                .on_hover_text("Drag a part by one of its points. Ctrl lets it go anywhere.")
                .clicked()
            {
                execute_command(editor, Command::ToggleSnap);
            }
            if icon_button(ui, MIRROR, "Symmetry", "X", editor.symmetry()).clicked() {
                execute_command(editor, Command::ToggleSymmetry);
            }
            if icon_button(ui, GRID, "Ground grid", "", *show_grid).clicked() {
                *show_grid = !*show_grid;
            }
            if icon_button(ui, LINES, "Lines on the solids", "", *show_lines).clicked() {
                *show_lines = !*show_lines;
            }
        });
    })
    .response
    .rect
}

/// One row, or as many as it takes where there is no room for one.
fn in_rows(ui: &mut Ui, room: Room, add: impl FnOnce(&mut Ui)) {
    if room.narrow {
        ui.set_max_width(room.inside(f32::INFINITY));
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.horizontal_wrapped(add);
    } else {
        ui.horizontal(add);
    }
}

/// Brings out and puts away the cards that a wide window always shows.
fn card_buttons<K: GeometryKernel + Default>(
    ui: &mut Ui,
    room: Room,
    editor: &Editor<K>,
    open: &mut Open,
) {
    let was = *open;
    let about = was.making || !editor.selection().is_empty() || editor.chosen_piece().is_some();
    for (name, enabled) in [("Add", true), ("Parts", true), ("Settings", about)] {
        let on = match name {
            "Add" => was.add,
            "Parts" => was.parts,
            _ => was.settings && about,
        };
        let pressed = ui.add_enabled_ui(enabled, |ui| {
            text_button(ui, name, &format!("{name} card"), on)
                .on_hover_text(if on { "Put it away" } else { "Bring it out" })
                .on_disabled_hover_text("Select a part first")
                .clicked()
        });
        if !pressed.inner {
            continue;
        }
        if room.single {
            *open = Open {
                making: was.making,
                ..Open::NONE
            };
        }
        match name {
            "Add" => open.add = !on,
            "Parts" => open.parts = !on,
            _ => open.settings = !on,
        }
    }
}

/// Looks along an axis of the room: its letter, and a cube as *3D* shows it with the
/// side that is looked at filled in, which for the far ones is behind.
fn view_button(ui: &mut Ui, axis: usize, view: ViewDirection) -> Response {
    // The corners of the cube on the screen from the top one round to the right,
    // and the middle, where the nearest and the furthest are.
    const ROUND: [(f32, f32); 6] = [
        (8.0, 1.0),
        (14.0, 4.5),
        (14.0, 11.5),
        (8.0, 15.0),
        (2.0, 11.5),
        (2.0, 4.5),
    ];
    const MIDDLE: (f32, f32) = (8.0, 8.0);
    // Each side is the middle and three corners that follow each other.
    let (name, from, sign, first) = match view {
        ViewDirection::Right => ("Right", "the right", '+', 1),
        ViewDirection::Left => ("Left", "the left", '−', 4),
        ViewDirection::Front => ("Front", "the front", '−', 3),
        ViewDirection::Back => ("Back", "behind", '+', 0),
        ViewDirection::Top => ("Top", "above", '+', 5),
        ViewDirection::Bottom => ("Bottom", "below", '−', 2),
        ViewDirection::Iso => ("3D", "a corner", ' ', 0),
    };
    let (letter, colour) = AXES[axis];
    let (response, ink) = drawn(ui, vec2(38.0, 26.0), name, false);
    let rect = response.rect;
    ui.painter().text(
        rect.left_center() + vec2(10.0, 0.0),
        egui::Align2::CENTER_CENTER,
        letter,
        egui::FontId::proportional(12.5),
        colour,
    );
    let corner = rect.right_center() - vec2(20.0, 8.0);
    let at = |(x, y): (f32, f32)| corner + vec2(x, y);
    let side = [
        at(MIDDLE),
        at(ROUND[first]),
        at(ROUND[(first + 1) % 6]),
        at(ROUND[(first + 2) % 6]),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        side.to_vec(),
        colour,
        Stroke::NONE,
    ));
    let stroke = Stroke::new(1.2, ink);
    ui.painter().add(egui::Shape::closed_line(
        ROUND.iter().map(|&p| at(p)).collect(),
        stroke,
    ));
    // The edges that meet in the middle: those of the nearest corner, or of the
    // furthest when it is a side behind that is filled.
    let behind = first % 2 == 0;
    for i in 0..3 {
        let to = ROUND[(2 * i + usize::from(!behind)) % 6];
        ui.painter().line_segment([at(MIDDLE), at(to)], stroke);
    }
    response.on_hover_text(format!(
        "Look from {from} ({sign}{letter}). With Ctrl, from the other side."
    ))
}

/// A button that is only its text. `label` is what it is called where it is not
/// seen, for when the text alone does not say it.
fn text_button(ui: &mut Ui, text: &str, label: &str, on: bool) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(12.5), MUTED);
    let size = vec2(galley.size().x + 14.0, 26.0);
    let (response, ink) = drawn(ui, size, label, on);
    ui.painter().galley_with_override_text_color(
        response.rect.center() - galley.size() / 2.0,
        galley,
        ink,
    );
    response
}

fn file_menu<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    ui.menu_button("File", |ui| {
        let mut run = |ui: &mut Ui, name: &str, keys: &str, command: Command| {
            if ui
                .add(egui::Button::new(name).shortcut_text(keys).frame(false))
                .clicked()
            {
                execute_command(editor, command);
                ui.close();
            }
        };
        run(ui, "Open…", "Ctrl O", Command::Open);
        run(ui, "Save", "Ctrl S", Command::Save);
        run(ui, "Save as…", "Ctrl Shift S", Command::SaveAs);
        ui.separator();
        for (name, cap, command) in [
            ("Import STEP…", Capability::StepImport, Command::ImportStep),
            ("Export STEP…", Capability::StepExport, Command::ExportStep),
        ] {
            if capable(ui, editor, cap, |ui| {
                ui.add(egui::Button::new(name).frame(false))
            }) {
                execute_command(editor, command);
                ui.close();
            }
        }
        ui.separator();
        if ui
            .add(egui::Button::new("Work from a 3MF…").frame(false))
            .on_hover_text("See a model beside this one, copy its pieces and measure against them")
            .clicked()
        {
            execute_command(editor, Command::OpenReference);
            ui.close();
        }
        ui.separator();
        // Triangles, which every backend has: nothing to ask for.
        for (name, plate) in [
            ("Export 3MF to print…", true),
            ("Export 3MF as it stands…", false),
        ] {
            if ui.add(egui::Button::new(name).frame(false)).clicked() {
                execute_command(editor, Command::Export3mf { plate });
                ui.close();
            }
        }
    });
}

fn add_card<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
) -> Rect {
    floating(ctx, "w3d_add", room.left(), egui::Align2::LEFT_TOP, |ui| {
        ui.set_width(LEFT - 22.0);
        room.scrolled(ui, "w3d_add_all", |ui| add_tiles(ui, editor));
    })
    .response
    .rect
}

fn add_tiles<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    heading(ui, "Add");
    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
    ui.horizontal(|ui| {
        if tile(ui, BOX, "Box", "B").clicked() {
            add(ui, editor, Command::AddBox);
        }
        if tile(ui, SPHERE, "Sphere", "S").clicked() {
            add(ui, editor, Command::AddSphere);
        }
        if tile(ui, CYLINDER, "Cylinder", "C").clicked() {
            add(ui, editor, Command::AddCylinder);
        }
    });
    ui.horizontal(|ui| {
        // A loft between *two* circles, which every backend does:
        // `MultiSectionLoft` is about a third section, so guarding this
        // with it would grey out a control that works — the failure a
        // capability query is supposed to remove, arriving by way of it.
        if tile(ui, CONE, "Cone", "").clicked() {
            add(ui, editor, Command::AddLoft);
        }
        if tile(ui, PEN, "Sketch", "").clicked() {
            execute_command(editor, Command::EnterSketchMode);
        }
        if tile(ui, GROUP, "Group", "").clicked() {
            execute_command(editor, Command::AddGroup);
        }
    });
    ui.horizontal(|ui| {
        // Its outline is one curve through many sections, and a build has to
        // have both.
        let lacking = [Capability::SmoothProfile, Capability::MultiSectionLoft]
            .into_iter()
            .find(|&cap| !editor.supports(cap));
        if capable(
            ui,
            editor,
            lacking.unwrap_or(Capability::SmoothProfile),
            |ui| tile(ui, SECTIONS, "Sections", "N"),
        ) {
            execute_command(editor, Command::StartSections);
        }
        if tile(ui, EXTRUDE, "Extrusion", "").clicked() {
            add(ui, editor, Command::AddExtrude);
        }
        if tile(ui, REVOLVE, "Revolved", "").clicked() {
            add(ui, editor, Command::AddRevolve);
        }
    });
    ui.horizontal(|ui| {
        let lacking = [Capability::SmoothProfile, Capability::MultiSectionLoft]
            .into_iter()
            .find(|&cap| !editor.supports(cap));
        if capable(
            ui,
            editor,
            lacking.unwrap_or(Capability::SmoothProfile),
            |ui| tile(ui, CLAY, "Clay", ""),
        ) {
            execute_command(editor, Command::StartClay);
        }
        // Gated because this path has three points and so bends. A backend
        // that sweeps only in a straight line declines it, which is why
        // the capability is named for the bend and not for the sweep.
        if capable(ui, editor, Capability::BentSweep, |ui| {
            tile(ui, SWEEP, "Sweep", "")
        }) {
            add(ui, editor, Command::AddSweep);
        }
    });
}

/// Adds a shape, and with Shift held puts it where the selection is.
fn add<K: GeometryKernel + Default>(ui: &Ui, editor: &mut Editor<K>, shape: Command) {
    let at = ui
        .input(|i| i.modifiers.shift)
        .then(|| editor.selection_bounds().ok())
        .flatten();
    editor.document_mut().begin_transaction("Add");
    execute_command(editor, shape);
    if let Some(bounds) = at {
        execute_command(editor, Command::MoveTo(bounds.center()));
    }
    editor.document_mut().commit_transaction();
}

/// The document as a tree: click to select, Shift or Ctrl to add, the arrow to
/// fold a group and the eye to hide.
fn parts_card<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    all: Room,
    top: f32,
    editor: &mut Editor<K>,
) -> Rect {
    let end = if all.narrow {
        all.bottom - 52.0
    } else if all.touch {
        // Over the keys.
        all.bottom - 112.0 - 3.0 * (KEY + 4.0) - 18.0 - GAP
    } else {
        all.bottom - 112.0
    };
    let room = (end - top).max(60.0);
    // The model that is worked from has a list of its own under this one.
    let (room, below) = match editor.referring() {
        Some(_) => (room * 0.3, room * 0.7 - 74.0),
        None => (room, 0.0),
    };
    let at = pos2(all.left().x, top);
    floating(ctx, "w3d_parts", at, egui::Align2::LEFT_TOP, |ui| {
        ui.set_width(LEFT - 22.0);
        // An area is otherwise as tall as it first was.
        ui.set_max_height(room + 30.0 + if below > 0.0 { below + 74.0 } else { 0.0 });
        heading(ui, "Parts");
        let rows = editor.outline_rows();
        if rows.is_empty() {
            ui.label(muted("Nothing yet. Add a shape above."));
            reference_list(ui, below, editor);
            return;
        }
        let selected = editor.selection();
        let folded_id = egui::Id::new("w3d_folded");
        let mut folded: std::collections::HashSet<NodeId> =
            ui.data(|d| d.get_temp(folded_id)).unwrap_or_default();
        egui::ScrollArea::vertical()
            .id_salt("w3d_parts_list")
            .max_height(room)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                // Rows deeper than this are inside something folded.
                let mut shut: Option<usize> = None;
                for row in rows {
                    if shut.is_some_and(|depth| row.depth > depth) {
                        continue;
                    }
                    shut = None;
                    if folded.contains(&row.id) && row.children > 0 {
                        shut = Some(row.depth);
                    }
                    part_row(ui, editor, &row, &selected, &mut folded);
                }
            });
        ui.data_mut(|d| d.insert_temp(folded_id, folded));
        reference_list(ui, below, editor);
    })
    .response
    .rect
}

fn shade([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// The colour of the band a distance is in.
fn band(off: f64) -> Color32 {
    shade(BAND_COLORS[BANDS.iter().filter(|b| off > **b).count()])
}

/// The model that is worked from, and how near the copy of each piece is.
fn reference_list<K: GeometryKernel + Default>(ui: &mut Ui, room: f32, editor: &mut Editor<K>) {
    struct Row {
        name: String,
        seen: bool,
        chosen: bool,
        refused: Option<String>,
        /// Nineteen parts in twenty of it are nearer than this.
        most: Option<f64>,
        doing: bool,
    }
    let Some(r) = editor.referring() else {
        return;
    };
    let busy = r.busy();
    let rows: Vec<Row> = (r.pieces.iter().enumerate())
        .map(|(i, p)| Row {
            name: p.name.clone(),
            seen: editor.sees_piece(i),
            chosen: r.chosen == Some(i),
            refused: p.refused.clone(),
            most: editor.measured(i).map(crate::editor::Measured::most),
            doing: busy.is_some_and(|(at, _)| at == i),
        })
        .collect();
    let title = r.name.clone();
    let (mut seen, colored) = (r.pieces.iter().any(|p| !p.is_put_away()), r.colored);
    ui.add_space(6.0);
    ui.separator();
    ui.horizontal(|ui| {
        heading(ui, "Working from");
        let says = match busy {
            Some((_, left)) if left > 0 => format!("{left} more to copy"),
            _ => title,
        };
        ui.add(egui::Label::new(muted(says)).truncate());
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        match busy {
            Some(_) => {
                if action(ui, CLOSE, "Stop copying", "").clicked() {
                    execute_command(editor, Command::StopCopying);
                }
            }
            _ => {
                if capable(ui, editor, Capability::Polyhedron, |ui| {
                    action(ui, COPY, "Copy all", "")
                }) {
                    execute_command(editor, Command::CopyPieces);
                }
            }
        }
        if icon_button(ui, TARGET, "Colour by how far off", "", colored).clicked() {
            execute_command(editor, Command::ColorDeviation);
        }
        let eye = if seen { EYE } else { HIDDEN };
        if icon_button(ui, eye, "See the model worked from", "", seen).clicked() {
            seen = !seen;
            execute_command(editor, Command::SeePieces(seen));
        }
        if icon_button(ui, CLOSE, "Close the model worked from", "", false).clicked() {
            execute_command(editor, Command::CloseReference);
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("w3d_reference_list")
        .max_height(room.max(60.0))
        .auto_shrink([false, true])
        .show_rows(ui, 24.0, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for i in range {
                let row = &rows[i];
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let eye_at = pos2(rect.right() - 13.0, rect.center().y);
                let eye_rect = Rect::from_center_size(eye_at, vec2(24.0, 24.0));
                let name_rect = Rect::from_min_max(rect.min, eye_rect.left_bottom());
                let id = ui.id().with(("piece", i));
                let mut line = ui.interact(name_rect, id, Sense::click());
                let says = match (row.most, row.doing, &row.refused) {
                    (Some(most), ..) => format!("{most:.3} mm"),
                    (_, true, _) => String::from("…"),
                    (_, _, Some(_)) => String::from("cannot"),
                    _ => String::new(),
                };
                line.widget_info(|| {
                    let kind = egui::WidgetType::Button;
                    let mut info = egui::WidgetInfo::selected(kind, true, row.chosen, &row.name);
                    info.current_text_value = (!says.is_empty()).then(|| says.clone());
                    info
                });
                if row.chosen {
                    ui.painter()
                        .rect_filled(rect, 7.0, MARK.gamma_multiply(0.28));
                } else if line.hovered() {
                    ui.painter().rect_filled(rect, 7.0, SURFACE);
                }
                let dot = pos2(rect.left() + 11.0, rect.center().y);
                match row.most {
                    Some(most) => {
                        ui.painter().circle_filled(dot, 4.0, band(most));
                    }
                    None => {
                        let ring = Stroke::new(1.5, shade(REFERENCE_COLOR));
                        ui.painter().circle_stroke(dot, 3.5, ring);
                    }
                }
                let font = egui::FontId::proportional(12.0);
                let right = pos2(name_rect.right() - 4.0, rect.center().y);
                let said =
                    ui.painter()
                        .text(right, egui::Align2::RIGHT_CENTER, says, font.clone(), MUTED);
                let ink = if row.seen { TEXT } else { MUTED };
                let mut job = egui::text::LayoutJob::simple_singleline(row.name.clone(), font, ink);
                let from = rect.left() + 22.0;
                job.wrap = egui::text::TextWrapping::truncate_at_width(said.left() - from - 6.0);
                let text = ui.painter().layout_job(job);
                let at = pos2(from, rect.center().y - text.size().y / 2.0);
                ui.painter().galley(at, text, ink);
                if let Some(why) = &row.refused {
                    line = line.on_hover_text(format!("It could not be copied: {why}"));
                }

                let eye = ui.interact(eye_rect, id.with("eye"), Sense::click());
                eye.widget_info(|| {
                    let verb = if row.seen { "Hide" } else { "Show" };
                    let name = format!("{verb} original {}", row.name);
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name)
                });
                if ui.rect_contains_pointer(rect) || !row.seen {
                    let icon = if row.seen { EYE } else { HIDDEN };
                    let at = Rect::from_center_size(eye_at, Vec2::splat(14.0));
                    icon.paint(ui, at, if eye.hovered() { TEXT } else { MUTED });
                }
                if eye.clicked() {
                    execute_command(editor, Command::SeePiece(i, !row.seen));
                }
                if line.clicked() {
                    execute_command(editor, Command::ChoosePiece(i));
                }
                if line.double_clicked() {
                    execute_command(editor, Command::ZoomToSelection);
                }
            }
        });
}

/// How far a solid is from the piece it is like, both ways, and what its
/// colours mean.
fn deviation<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>, piece: usize) {
    let Some(m) = editor.measured(piece) else {
        let r = editor.referring();
        let refused = r.and_then(|r| r.pieces[piece].refused.clone());
        let says = if editor.copy_of(piece).is_some() {
            String::from("Measuring…")
        } else if let Some(why) = refused {
            format!("It could not be copied: {why}")
        } else {
            String::from("It has no copy yet")
        };
        ui.label(muted(says));
        return;
    };
    let rows = [
        ("On average", m.mean()),
        ("95 % within", m.most()),
        ("At worst", m.worst()),
    ];
    egui::Grid::new("w3d_deviation").show(ui, |ui| {
        for (name, off) in rows {
            ui.label(muted(name));
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, band(off));
            ui.label(format!("{off:.3} mm"));
            ui.end_row();
        }
    });
    if !m.closed {
        ui.label("It has a hole in it, and would not print");
    }
    let mut colored = editor.referring().is_some_and(|r| r.colored);
    if ui.checkbox(&mut colored, "Colour by how far off").changed() {
        execute_command(editor, Command::ColorDeviation);
    }
    if colored {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, color) in BAND_COLORS.into_iter().enumerate() {
                let says = match BANDS.get(i) {
                    Some(to) => format!("{to}"),
                    None => String::from("more"),
                };
                ui.vertical(|ui| {
                    let (bar, _) = ui.allocate_exact_size(vec2(38.0, 8.0), Sense::hover());
                    ui.painter().rect_filled(bar, 2.0, shade(color));
                    ui.label(muted(says).size(10.5));
                });
            }
        });
    }
}

fn part_row<K: GeometryKernel + Default>(
    ui: &mut Ui,
    editor: &mut Editor<K>,
    row: &crate::editor::OutlineRow,
    selected: &[NodeId],
    folded: &mut std::collections::HashSet<NodeId>,
) {
    let (visible, color) = editor
        .document()
        .node(row.id)
        .map_or((true, None), |n| (n.visible, n.color));
    let is = selected.contains(&row.id);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 26.0), Sense::hover());
    let left = rect.left() + 6.0 + row.depth as f32 * 14.0;
    let eye_rect =
        Rect::from_center_size(pos2(rect.right() - 13.0, rect.center().y), vec2(24.0, 26.0));
    let arrow_rect = Rect::from_center_size(pos2(left + 5.0, rect.center().y), vec2(16.0, 26.0));

    let id = ui.id().with(row.id);
    let name_rect = Rect::from_min_max(pos2(left + 13.0, rect.top()), eye_rect.left_bottom());
    let response = ui.interact(name_rect, id, Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, is, &row.name));
    if is {
        ui.painter()
            .rect_filled(rect, 7.0, MARK.gamma_multiply(0.28));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 7.0, SURFACE);
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(rect, 7.0, Stroke::new(1.5, TEXT), egui::StrokeKind::Inside);
    }
    for depth in 0..row.depth {
        let x = rect.left() + 11.0 + depth as f32 * 14.0;
        ui.painter()
            .vline(x, rect.y_range(), Stroke::new(1.0, LINE));
    }

    let ink = if visible { TEXT } else { MUTED };
    if row.children > 0 {
        let arrow = ui.interact(arrow_rect, id.with("fold"), Sense::click());
        let shut = folded.contains(&row.id);
        arrow.widget_info(|| {
            let verb = if shut { "Unfold" } else { "Fold" };
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{verb} {}", row.name),
            )
        });
        let icon = if shut { CLOSED } else { OPEN };
        icon.paint(
            ui,
            Rect::from_center_size(arrow_rect.center(), Vec2::splat(12.0)),
            MUTED,
        );
        if arrow.clicked() && !folded.remove(&row.id) {
            folded.insert(row.id);
        }
    }
    let icon_rect = Rect::from_center_size(
        pos2(name_rect.left() + 9.0, rect.center().y),
        Vec2::splat(14.0),
    );
    if row.group {
        GROUP.paint(ui, icon_rect, MUTED);
    } else if row.drawing {
        PEN.paint(ui, icon_rect, MUTED);
    } else {
        // The part's own colour is how an eye finds it in a long list.
        let fill = color.map_or(Color32::from_rgb(184, 189, 199), |[r, g, b]| {
            Color32::from_rgb(r, g, b)
        });
        ui.painter().rect(
            icon_rect.shrink(1.5),
            3.0,
            fill,
            Stroke::new(1.0, MUTED.gamma_multiply(0.7)),
            egui::StrokeKind::Inside,
        );
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        row.name.clone(),
        egui::FontId::proportional(13.0),
        ink,
    );
    job.wrap =
        egui::text::TextWrapping::truncate_at_width(name_rect.right() - icon_rect.right() - 8.0);
    let text = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(
            icon_rect.right() + 6.0,
            rect.center().y - text.size().y / 2.0,
        ),
        text,
        ink,
    );

    let eye = ui.interact(eye_rect, id.with("eye"), Sense::click());
    eye.widget_info(|| {
        let verb = if visible { "Hide" } else { "Show" };
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            format!("{verb} {}", row.name),
        )
    });
    let over = ui.rect_contains_pointer(rect);
    if over || !visible || eye.has_focus() {
        let icon = if visible { EYE } else { HIDDEN };
        icon.paint(
            ui,
            Rect::from_center_size(eye_rect.center(), Vec2::splat(14.0)),
            if eye.hovered() { TEXT } else { MUTED },
        );
    }
    if eye.clicked() {
        // Alt is "this one and nothing else", as with the layers of a drawing.
        execute_command(
            editor,
            if ui.input(|i| i.modifiers.alt) {
                Command::ShowOnly(row.id)
            } else {
                Command::SetVisible(row.id, !visible)
            },
        );
    }

    if response.clicked() {
        // Shift or Ctrl adds, as in every list: naming two parts is what a
        // boolean and a group both start from.
        let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
        editor.select_row(row.id, add);
    }
}

// ---- the inspector ---------------------------------------------------------

const AXES: [(&str, Color32); 3] = [
    ("X", Color32::from_rgb(0xf0, 0x6a, 0x6a)),
    ("Y", Color32::from_rgb(0x6f, 0xcf, 0x7a)),
    ("Z", Color32::from_rgb(0x6f, 0xa8, 0xf5)),
];

/// Like the axis that goes through it, as the views are.
pub fn ground_colour(ground: Ground) -> Color32 {
    AXES[match ground {
        Ground::Side => 0,
        Ground::Front => 1,
        Ground::Floor => 2,
    }]
    .1
}

/// A few words over the view, by what they are about.
pub fn tag(painter: &egui::Painter, at: egui::Pos2, text: &str) {
    let font = egui::FontId::proportional(13.0);
    let text = painter.layout_no_wrap(text.to_owned(), font, TEXT);
    let around = Rect::from_min_size(at, text.size()).expand2(vec2(5.0, 2.0));
    painter.rect_filled(around, 4.0, Color32::from_black_alpha(190));
    painter.galley(at, text, TEXT);
}

/// A number that takes effect when it is finished, not while it is typed or
/// dragged: each of these is a kernel call and an undo step.
/// Where the name of a number is left for the keyboard to be put in it.
const FOCUS: &str = "w3d_focus";

fn focus_on(ctx: &egui::Context, name: String) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(FOCUS), name));
    ctx.request_repaint();
}

/// A number as it is read: two decimals at most, and none that say nothing.
fn shown(v: f64) -> String {
    let text = format!("{v:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0" } else { text }.to_owned()
}

fn number(
    ui: &mut Ui,
    name: &str,
    axis: Option<(&str, Color32)>,
    value: f64,
    range: std::ops::RangeInclusive<f64>,
    width: f32,
) -> Option<f64> {
    let id = ui.id().with(name);
    let mut draft = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(value);
    let response = ui
        .add_sized(
            [width, 26.0],
            egui::DragValue::new(&mut draft)
                .speed(0.25)
                .custom_formatter(|v, _| shown(v))
                .range(range)
                .update_while_editing(false),
        )
        .on_hover_text("Drag sideways, or click and type");
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, name.to_owned())
    });
    if let Some((letter, color)) = axis {
        ui.painter().text(
            response.rect.left_center() + vec2(7.0, 0.0),
            egui::Align2::LEFT_CENTER,
            letter,
            egui::FontId::proportional(11.0),
            color,
        );
    }
    let wanted = egui::Id::new(FOCUS);
    if ui.data(|d| d.get_temp::<String>(wanted)).as_deref() == Some(name) {
        ui.data_mut(|d| d.remove_temp::<String>(wanted));
        response.request_focus();
        // As egui does for a press or a Tab: what is typed takes its place.
        let mut state = egui::TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
        let all = egui::text::CCursor::new(shown(value).chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::default(),
                all,
            )));
        state.store(ui.ctx(), response.id);
    }
    // Tab reaches a field before what was typed in the last one has changed it,
    // and egui goes on holding the number as it was: leaving the field then
    // would put that back.
    let last = id.with("last");
    let stale = ui
        .data(|d| d.get_temp::<f64>(last))
        .is_some_and(|v| v != value);
    ui.data_mut(|d| d.insert_temp(last, value));
    if stale && response.has_focus() {
        ui.data_mut(|d| d.remove_temp::<String>(response.id));
    }
    if response.dragged() {
        ui.data_mut(|d| d.insert_temp(id, draft));
        return None;
    }
    ui.data_mut(|d| d.remove_temp::<f64>(id));
    // The same as it says already is not a change, though the value behind it
    // has more decimals than it says.
    if !(response.changed() || response.drag_stopped()) || shown(draft) == shown(value) {
        return None;
    }
    // egui reports a typed number on the frame that ends the typing and once
    // more on the next. For a size that is the same size twice; for a turn it
    // was twice the turn.
    let frame = ui.ctx().cumulative_frame_nr();
    let taken = id.with("taken");
    let before = ui.data(|d| d.get_temp::<u64>(taken));
    ui.data_mut(|d| d.insert_temp(taken, frame));
    before.is_none_or(|n| frame > n + 1).then_some(draft)
}

/// Three of them, one for each axis. Returns the whole vector when one changed.
fn numbers(ui: &mut Ui, name: &str, v: Vec3, range: std::ops::RangeInclusive<f64>) -> Option<Vec3> {
    ui.label(muted(name));
    let width = (ui.available_width() - 12.0) / 3.0;
    ui.horizontal(|ui| {
        let mut field = |i: usize, value| {
            let label = format!("{name} {}", AXES[i].0);
            number(ui, &label, Some(AXES[i]), value, range.clone(), width)
        };
        let (x, y, z) = (field(0, v.x), field(1, v.y), field(2, v.z));
        (x.is_some() || y.is_some() || z.is_some())
            .then(|| Vec3::new(x.unwrap_or(v.x), y.unwrap_or(v.y), z.unwrap_or(v.z)))
    })
    .inner
}

const PALETTE: [(&str, [u8; 3]); 11] = [
    ("Red", [0xd6, 0x1f, 0x26]),
    ("Orange", [0xe8, 0x6a, 0x17]),
    ("Yellow", [0xe6, 0xb8, 0x22]),
    ("Green", [0x1f, 0xb5, 0x3a]),
    ("Blue", [0x1f, 0x4f, 0xc4]),
    ("Violet", [0x7a, 0x3f, 0xc0]),
    ("Skin", [0xf0, 0xc3, 0xa0]),
    ("White", [0xf2, 0xf2, 0xf0]),
    ("Grey", [0x8a, 0x8d, 0x93]),
    ("Steel", [0x5b, 0x6b, 0x80]),
    ("Black", [0x1c, 0x1c, 0x20]),
];

/// The right-hand card: name, colour, size, place and turn of whatever is
/// selected, group or solid.
fn inspector<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
) -> Option<Rect> {
    if let Some(made) = editor.jointing().copied() {
        return Some(joint_card(ctx, room, editor, made));
    }
    if let Some(made) = editor.armouring().cloned() {
        return Some(armour_card(ctx, room, editor, &made));
    }
    if let Some(line) = editor.lining().cloned() {
        return Some(line_card(ctx, room, editor, &line));
    }
    if let Some(sections) = editor.sections().cloned() {
        return Some(sections_card(ctx, room, editor, sections));
    }
    let selected = editor.selection();
    let chosen = editor.chosen_piece();
    if let Some((i, name, size)) = chosen.map(|(i, p)| (i, p.name.clone(), p.piece.bounds().size()))
        && selected.is_empty()
    {
        let card = side_card(ctx, room, "w3d_piece", RIGHT, |ui| {
            heading(ui, &name);
            ui.label(muted("A piece of the model worked from"));
            ui.label(format!("{:.1} × {:.1} × {:.1} mm", size.x, size.y, size.z));
            ui.separator();
            deviation(ui, editor, i);
        });
        return Some(card);
    }
    if selected.is_empty() {
        return None;
    }
    let card = side_card(ctx, room, "w3d_inspector", RIGHT, |ui| {
        if let [id] = selected[..] {
            name_field(ui, editor, id);
        } else {
            heading(ui, &format!("{} parts", selected.len()));
        }
        let Ok(bounds) = editor.selection_bounds() else {
            ui.label(muted(
                "An empty group. Select parts and press Group to fill one.",
            ));
            return;
        };
        // A sketch has neither a colour nor a third size.
        if editor.selected_solids() > 0 {
            ui.add_space(2.0);
            swatches(ui, editor);
            if ui
                .button("Select this colour")
                .on_hover_text("Every part painted like this one (K)")
                .clicked()
            {
                execute_command(editor, Command::SelectSameColor);
            }
            ui.separator();

            let now = bounds.size();
            let whole_id = egui::Id::new("w3d_keep_proportions");
            let mut whole = ui.data(|d| d.get_temp::<bool>(whole_id)).unwrap_or(false);
            if let Some(mut size) = numbers(ui, "Size", now, 0.01..=1.0e6) {
                if whole {
                    // Only the field that changed says how much.
                    let factor = [(size.x, now.x), (size.y, now.y), (size.z, now.z)]
                        .into_iter()
                        .find(|(new, old)| new != old)
                        .map_or(1.0, |(new, old)| new / old);
                    size = now * factor;
                }
                execute_command(editor, Command::Resize(size));
            }
            if ui.checkbox(&mut whole, "Keep proportions").changed() {
                ui.data_mut(|d| d.insert_temp(whole_id, whole));
            }
        }
        ui.add_space(4.0);
        if let Some(to) = numbers(ui, "Position", bounds.center(), -1.0e6..=1.0e6) {
            execute_command(editor, Command::MoveTo(to));
        }
        ui.separator();
        turning(ui, editor);
        if let [id] = selected[..]
            && let Some(piece) = editor.piece_like(id)
        {
            ui.separator();
            heading(ui, "How far off");
            deviation(ui, editor, piece);
        }
    });
    Some(card)
}

/// The table a solid made of sections is typed into, a row for each, from the
/// top down as they stand. Tab goes from one number to the next.
fn sections_card<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
    mut made: Sections,
) -> Rect {
    let before = made.clone();
    let (mut finish, mut cancel) = (false, false);
    let card = side_card(ctx, room, "w3d_sections", MAKING, |ui| {
        ui.horizontal(|ui| {
            heading(ui, "Shape");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if editor.numbers() && ui.button("Add section").clicked() {
                    made.grow();
                    // Straight on to what the new one needs.
                    focus_on(ctx, format!("Section {} Height", made.list.len()));
                }
            });
        });
        brush_row(ui, editor);
        if !made.faceted {
            ui.add(
                egui::Slider::new(&mut made.square, 0.0..=100.0)
                    .custom_formatter(|v, _| shown(v))
                    .text("Boxy"),
            )
            .on_hover_text("From round to square, seen from above");
        }
        if editor.numbers() {
            numbers_table(ui, room, &mut made);
        }
        ui.add_space(4.0);
        // Under the numbers and not in the bar below, which is half a window
        // away from the last thing typed.
        ui.horizontal(|ui| {
            let trouble = made.trouble();
            if trouble.is_none() && action(ui, CHECK, "Make shape", "Ctrl Enter").clicked() {
                finish = true;
            }
            if action(ui, CLOSE, "Cancel sections", "Esc").clicked() {
                cancel = true;
            }
            if let Some(why) = trouble {
                ui.label(muted(why));
            }
        });
    });
    if made != before {
        execute_command(editor, Command::SetSections(made));
    }
    // A number still being typed is taken when the keyboard leaves it, which is
    // the frame after it is told to.
    let soon = egui::Id::new("w3d_finish_soon");
    finish |= ctx.data_mut(|d| d.remove_temp::<bool>(soon)).is_some();
    if !finish && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, egui::Key::Enter)) {
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.data_mut(|d| d.insert_temp(soon, true));
        ctx.request_repaint();
    }
    if finish {
        execute_command(editor, Command::FinishSections);
    } else if cancel {
        execute_command(editor, Command::CancelSections);
    }
    card
}

/// How thick the armour is and the frame in it, before it is put on.
fn armour_card<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
    made: &Armouring,
) -> Rect {
    let mut armour = made.armour;
    let mut finish = false;
    let card = side_card(ctx, room, "w3d_armour", MAKING, |ui| {
        heading(ui, "Armour");
        ui.label(match made.parts[..] {
            [one] => format!("Over {}", editor.name_of(one)),
            _ => format!("Over {} shapes", made.parts.len()),
        });
        ui.spacing_mut().slider_width = 200.0;
        ui.add(
            egui::Slider::new(&mut armour.wall, made.across * 0.04..=made.across * 0.3)
                .custom_formatter(|v, _| format!("{v:.2}"))
                .text("Wall"),
        )
        .on_hover_text("How thick the shell is");
        ui.add(
            egui::Slider::new(&mut armour.frame, made.across * 0.15..=made.across * 0.8)
                .custom_formatter(|v, _| format!("{:.0} %", v / made.across * 100.0))
                .text("Frame"),
        )
        .on_hover_text("How thick the bar inside is, for how thick the part is");
        ui.label(muted("Two hollow halves that press onto a dark bar"));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            finish = action(ui, CHECK, "Put on armour", "Ctrl Enter").clicked();
            if action(ui, CLOSE, "Cancel armour", "Esc").clicked() {
                execute_command(editor, Command::CancelArmour);
            }
        });
    });
    if armour != made.armour && editor.armouring().is_some() {
        execute_command(editor, Command::SetArmour(armour));
    }
    if editor.armouring().is_some()
        && (finish || ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, egui::Key::Enter)))
    {
        execute_command(editor, Command::FinishArmour);
    }
    card
}

fn line_card<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
    line: &Lining,
) -> Rect {
    side_card(ctx, room, "w3d_line", MAKING, |ui| {
        heading(ui, "Line");
        ui.label(muted("Drag along a part to cut a line into it"));
        ui.spacing_mut().slider_width = 200.0;
        let mut width = line.width;
        ui.add(
            egui::Slider::new(&mut width, line.widest / 10.0..=line.widest)
                .logarithmic(true)
                .custom_formatter(|v, _| format!("{v:.2}"))
                .text("Line width"),
        );
        if width != line.width {
            execute_command(editor, Command::SetLineWidth(width));
        }
        ui.add_space(4.0);
        if action(ui, CHECK, "Done drawing", "Esc").clicked() {
            execute_command(editor, Command::EndLine);
        }
    })
}

/// What kind of joint, how large, how tight and which way it folds, while it is
/// being placed.
fn joint_card<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
    made: Jointing,
) -> Rect {
    let mut joint = made.joint;
    let mut fold = made.fold;
    let card = side_card(ctx, room, "w3d_joint", MAKING, |ui| {
        let (on, under) = (editor.name_of(made.on), editor.name_of(made.under));
        let hinge = made.kind == JointKind::Hinge;
        if made.is_cut() {
            heading(ui, "Hinge");
            ui.label(format!("Cuts {on} in two that fold on each other"));
        } else {
            heading(ui, "Joint");
            ui.horizontal(|ui| {
                for (kind, name, hint) in [
                    (JointKind::Ball, "Ball", "Turns every way, about 60° each"),
                    (
                        JointKind::FoldingBall,
                        "Folding ball",
                        "Turns every way, and lies flat to one side: a knuckle",
                    ),
                    (JointKind::Hinge, "Hinge", "Folds one way: an elbow, a knee"),
                ] {
                    let chosen = ui.selectable_label(made.kind == kind, name);
                    if chosen.on_hover_text(hint).clicked() && made.kind != kind {
                        execute_command(editor, Command::SetJointKind(kind));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if made.is_cut() {
                if ui.button("Move the other end").clicked() {
                    execute_command(editor, Command::SwapJoint);
                }
            } else {
                ui.label(if hinge {
                    format!("Tongue on {on}, cheeks on {under}")
                } else {
                    format!("Ball on {on}, socket on {under}")
                });
                if ui.button("Swap").clicked() {
                    execute_command(editor, Command::SwapJoint);
                }
            }
            if made.kind != JointKind::Ball
                && ui
                    .button("Fold another way")
                    .on_hover_text("A quarter further round")
                    .clicked()
            {
                execute_command(editor, Command::TurnFold);
            }
        });
        ui.spacing_mut().slider_width = 200.0;
        let tight = joint.fit / joint.radius;
        let mut across = joint.radius * 2.0;
        ui.add(
            egui::Slider::new(&mut across, made.largest / 5.0..=made.largest * 2.0)
                .custom_formatter(|v, _| shown(v))
                .text(if hinge { "Hinge size" } else { "Ball size" }),
        );
        if made.kind != JointKind::Ball {
            ui.add(
                egui::Slider::new(&mut fold.most, 30.0..=130.0)
                    .custom_formatter(|v, _| format!("{v:.0}°"))
                    .text("Folds"),
            )
            .on_hover_text("How far it closes. Both parts are cut away by half of it.");
        }
        // A larger ball is gripped by as much more.
        if across != joint.radius * 2.0 {
            joint.radius = across / 2.0;
            joint.fit = tight * joint.radius;
        }
        let most = (joint.radius * 0.25 * 100.0).ceil() / 100.0;
        ui.add(
            egui::Slider::new(&mut joint.fit, -most..=most)
                .custom_formatter(|v, _| format!("{v:.2}"))
                .text("Fit"),
        )
        .on_hover_text(if hinge {
            "How much wider the slot is than the tongue. Less than nothing grips."
        } else {
            "How much wider the socket is than the ball. Less than nothing grips."
        });
        ui.label(muted(if hinge && joint.fit <= 0.0 {
            "Snaps together: a stud on each side of the tongue holds it"
        } else if joint.fit < 0.0 {
            "Grips: it holds a pose once pressed together"
        } else {
            "Loose: it turns freely and holds nothing"
        }));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if action(ui, CHECK, "Make joint", "Ctrl Enter").clicked() {
                execute_command(editor, Command::FinishJoint);
            }
            if action(ui, CLOSE, "Cancel joint", "Esc").clicked() {
                execute_command(editor, Command::CancelJoint);
            }
        });
    });
    // Unless a button has just given it others.
    if editor.jointing() == Some(&made) {
        if joint != made.joint {
            execute_command(editor, Command::SetJoint(joint));
        }
        if fold != made.fold {
            execute_command(editor, Command::SetFold(fold));
        }
    }
    if editor.jointing().is_some()
        && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, egui::Key::Enter))
    {
        execute_command(editor, Command::FinishJoint);
    }
    card
}

/// Every section as numbers, for a shape that is known and not felt for.
fn numbers_table(ui: &mut Ui, room: Room, made: &mut Sections) {
    const COLUMNS: [&str; 5] = ["Height", "Width", "Depth", "Right", "Back"];
    ui.separator();
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    let cell = 60.0;
    ui.horizontal(|ui| {
        for name in COLUMNS {
            let (rect, _) = ui.allocate_exact_size(vec2(cell, 14.0), Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                name,
                egui::FontId::proportional(11.5),
                MUTED,
            );
        }
    });
    let mut gone = None;
    let removable = made.list.len() > 2;
    // Pulling puts sections in as it needs them, more than a card can hold.
    let tall = (room.screen.height() - 420.0).max(120.0);
    egui::ScrollArea::vertical()
        .max_height(tall)
        .show(ui, |ui| {
            for (i, section) in made.list.iter_mut().enumerate().rev() {
                ui.horizontal(|ui| {
                    let fields = [
                        &mut section.height,
                        &mut section.width,
                        &mut section.depth,
                        &mut section.right,
                        &mut section.back,
                    ];
                    for (name, value) in COLUMNS.into_iter().zip(fields) {
                        let least = if matches!(name, "Width" | "Depth") {
                            0.01
                        } else {
                            -1.0e6
                        };
                        let label = format!("Section {} {name}", i + 1);
                        if let Some(new) = number(ui, &label, None, *value, least..=1.0e6, cell) {
                            *value = new;
                        }
                    }
                    let name = format!("Remove section {}", i + 1);
                    if removable && icon_button(ui, CLOSE, &name, "", false).clicked() {
                        gone = Some(i);
                    }
                });
            }
        });
    if let Some(i) = gone {
        made.list.remove(i);
    }
    ui.separator();
    ui.horizontal(|ui| {
        for (name, value, most) in [
            ("Corners", &mut made.square, 100.0),
            ("Round top", &mut made.top, 1.0e6),
            ("Round bottom", &mut made.bottom, 1.0e6),
        ] {
            ui.vertical(|ui| {
                ui.label(muted(name));
                if let Some(new) = number(ui, name, None, *value, 0.0..=most, 82.0) {
                    *value = new;
                }
            });
        }
        ui.vertical(|ui| {
            ui.label(muted(""));
            ui.checkbox(&mut made.faceted, "Faceted");
        });
    });
}

/// How the pointer works on the shape in the view.
fn brush_row<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    let before = editor.brush();
    let mut brush = before;
    ui.horizontal(|ui| {
        for (name, kind, does) in [
            (
                "Outline",
                Kind::Outline,
                "Drag sideways for wider or narrower there, up or down for longer or shorter",
            ),
            ("Build", Kind::Build, "Pull out where the pointer passes"),
            (
                "Move",
                Kind::Move,
                "Drag the surface, or drag an end to make it longer or lean",
            ),
            ("Place", Kind::Place, "Take the whole shape somewhere else"),
            ("Scale", Kind::Scale, "Drag up for larger, down for smaller"),
        ] {
            if ui
                .selectable_label(brush.kind == kind, name)
                .on_hover_text(does)
                .clicked()
            {
                brush.kind = kind;
            }
        }
        upright(ui);
        let numbers = editor.numbers();
        if ui
            .selectable_label(numbers, "Numbers")
            .on_hover_text("Every section, to be typed")
            .clicked()
        {
            execute_command(editor, Command::ToggleNumbers);
        }
    });
    // Slid and not typed: how large a brush should be is seen, not known.
    let largest = editor.shape_extent().max(brush.size);
    ui.spacing_mut().slider_width = 200.0;
    ui.add(
        egui::Slider::new(&mut brush.size, largest / 100.0..=largest)
            .logarithmic(true)
            .custom_formatter(|v, _| shown(v))
            .text("Brush size"),
    )
    .on_hover_text("[ and ] make it smaller and larger");
    ui.add(
        egui::Slider::new(&mut brush.strength, 1.0..=100.0)
            .custom_formatter(|v, _| shown(v))
            .text("Brush strength"),
    );
    if brush != before {
        execute_command(editor, Command::SetBrush(brush));
    }
}

fn name_field<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>, id: NodeId) {
    let name = editor.name_of(id);
    let draft_id = egui::Id::new(("w3d_name", id));
    let mut draft = ui
        .data(|d| d.get_temp::<String>(draft_id))
        .unwrap_or_else(|| name.clone());
    let field = ui
        .add(
            egui::TextEdit::singleline(&mut draft)
                .desired_width(f32::INFINITY)
                .margin(vec2(8.0, 5.0))
                .font(egui::FontId::proportional(14.0)),
        )
        .on_hover_text("The name of this part");
    if field.lost_focus() {
        ui.data_mut(|d| d.remove_temp::<String>(draft_id));
        if draft != name {
            execute_command(editor, Command::Rename(draft));
        }
    } else if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(draft_id, draft));
    }
}

fn swatches<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    let current = editor.selection_color();
    let across = 6;
    let side = vec2((ui.available_width() - 5.0 * 6.0) / across as f32, 24.0);
    for (line, chunk) in PALETTE.chunks(across).enumerate() {
        ui.horizontal(|ui| {
            for &(name, rgb) in chunk {
                let (rect, response) = ui.allocate_exact_size(side, Sense::click());
                let on = current == Some(rgb);
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name)
                });
                let [r, g, b] = rgb;
                ui.painter()
                    .rect_filled(rect.shrink(1.0), 6.0, Color32::from_rgb(r, g, b));
                let ring = if on || response.has_focus() {
                    Stroke::new(2.0, TEXT)
                } else if response.hovered() {
                    Stroke::new(1.5, MUTED)
                } else {
                    Stroke::new(1.0, LINE)
                };
                ui.painter()
                    .rect_stroke(rect, 7.0, ring, egui::StrokeKind::Inside);
                if response.on_hover_text(name).clicked() {
                    execute_command(editor, Command::SetColor(Some(rgb)));
                }
            }
            if line == 1 {
                ui.spacing_mut().interact_size = side;
                let mut other = current.unwrap_or([184, 189, 199]);
                if ui
                    .color_edit_button_srgb(&mut other)
                    .on_hover_text("Another colour")
                    .changed()
                {
                    execute_command(editor, Command::SetColor(Some(other)));
                }
            }
        });
    }
}

/// Turning, and what about: a type-and-Enter box for each axis, and the joint.
fn turning<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    let joint = editor.selected_joint().map(|(_, joint)| joint);
    if let Some((joint, most)) = joint.and_then(|j| Some((j, j.folds?))) {
        // One way and so far: a number of which every value is a pose.
        let kept = ui.id().with("w3d_fold");
        let mut at = ui.data(|d| d.get_temp(kept)).unwrap_or(joint.pose.x);
        ui.spacing_mut().slider_width = 170.0;
        let slider = egui::Slider::new(&mut at, -joint.back..=most)
            .custom_formatter(|v, _| format!("{v:.0}°"))
            .text("Fold");
        let slid = ui.add(slider);
        if slid.dragged() {
            ui.data_mut(|d| d.insert_temp(kept, at));
        } else {
            ui.data_mut(|d| d.remove::<f64>(kept));
            if (at - joint.pose.x).abs() > 1.0e-9 {
                execute_command(editor, Command::Pose(Vec3::new(at, 0.0, 0.0)));
            }
        }
    } else if let Some(joint) = joint {
        // How far it is bent, and not how much further to bend it: a number
        // that can be read, changed, and put back.
        if let Some(pose) = numbers(ui, "Bend", joint.pose, -360.0..=360.0) {
            execute_command(editor, Command::Pose(pose));
        }
        // The same three, to be done without a number.
        ui.spacing_mut().slider_width = 170.0;
        for (axis, name) in ["Raise", "Swing", "Twist"].into_iter().enumerate() {
            let kept = ui.id().with(("w3d_bend", axis));
            let was = joint.pose.axis(axis);
            let mut at = ui.data(|d| d.get_temp(kept)).unwrap_or(was);
            let slider = egui::Slider::new(&mut at, -180.0..=180.0)
                .custom_formatter(|v, _| format!("{v:.0}°"))
                .text(name);
            let slid = ui.add(slider);
            if slid.dragged() {
                ui.data_mut(|d| d.insert_temp(kept, at));
            } else {
                ui.data_mut(|d| d.remove::<f64>(kept));
                if slid.drag_stopped() && (at - was).abs() > 1.0e-9 {
                    let mut to = [joint.pose.x, joint.pose.y, joint.pose.z];
                    to[axis] = at;
                    execute_command(editor, Command::Pose(Vec3::new(to[0], to[1], to[2])));
                }
            }
        }
    } else if let Some(turn) = numbers(ui, "Turn by", Vec3::ZERO, -360.0..=360.0) {
        execute_command(editor, Command::RotateBy(turn));
    }
    let hinges = editor.document().closed(&editor.selection());
    if let Some((many, share)) = hinges.filter(|(many, _)| *many > 1) {
        let kept = ui.id().with("w3d_close");
        let now = share * 100.0;
        let mut at = ui.data(|d| d.get_temp(kept)).unwrap_or(now);
        ui.spacing_mut().slider_width = 170.0;
        let slider = egui::Slider::new(&mut at, 0.0..=100.0)
            .custom_formatter(|v, _| format!("{v:.0} %"))
            .text("Close");
        let slid = ui
            .add(slider)
            .on_hover_text(format!("All {many} hinges that hang from here, together"));
        if slid.dragged() {
            ui.data_mut(|d| d.insert_temp(kept, at));
        } else {
            ui.data_mut(|d| d.remove::<f64>(kept));
            if (at - now).abs() > 1.0e-6 {
                execute_command(editor, Command::CloseLimb(at / 100.0));
            }
        }
    }
    let about = editor.pivot_name();
    ui.horizontal(|ui| {
        ui.label(muted("About"));
        let shown = match joint {
            Some(_) => "its joint".to_owned(),
            None => about.clone().unwrap_or_else(|| "its own centre".to_owned()),
        };
        let menu = egui::containers::menu::MenuButton::new(format!("{shown} ⏷"));
        let (response, _) = menu.ui(ui, |ui| {
            ui.set_min_width(170.0);
            if ui
                .add(egui::Button::new("its own centre").frame(false))
                .clicked()
            {
                execute_command(editor, Command::ClearPivot);
                ui.close();
            }
            ui.separator();
            ui.label(muted("A part, as a joint"));
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for (id, name) in editor.joints() {
                        if ui.add(egui::Button::new(name).frame(false)).clicked() {
                            execute_command(editor, Command::PivotOn(id));
                            ui.close();
                        }
                    }
                });
        });
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Turn about")
        });
        if joint.is_some_and(|j| j.pose != Vec3::ZERO) && ui.button("Straighten").clicked() {
            execute_command(editor, Command::Pose(Vec3::ZERO));
        }
    });
}

// ---- the bar at the bottom -------------------------------------------------

/// What can be done now with what is selected, over one line that says what
/// happened and what the mouse does.
fn bottom_bar<K: GeometryKernel + Default>(
    ctx: &egui::Context,
    room: Room,
    editor: &mut Editor<K>,
    counts: Counts,
) -> Rect {
    let screen = room.screen;
    let hint = floating(
        ctx,
        "w3d_status",
        screen.left_bottom() + vec2(GAP, -GAP),
        egui::Align2::LEFT_BOTTOM,
        |ui| {
            ui.set_width(room.inside(f32::INFINITY));
            if room.single {
                // What happened, and the keys beside it: it has no room for more.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    keys_row(ui, vec2(54.0, KEY));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let said = egui::RichText::new(editor.status()).size(12.5);
                        ui.add(egui::Label::new(said).truncate());
                    });
                });
                return;
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(editor.status()).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !room.touch {
                        keys_row(ui, vec2(42.0, SMALL_KEY));
                        upright(ui);
                    }
                    let held = ui.input(|i| i.modifiers);
                    let doing = if editor.is_putting() {
                        match (editor.snaps(), editor.sketching().map(|s| s.tool)) {
                            (true, Some(Tool::Rectangle)) => "Shift: square · Ctrl: no snap",
                            (false, Some(Tool::Rectangle)) => "Shift: square · Ctrl: snap",
                            (true, _) => "Shift: straight · Ctrl: no snap",
                            (false, _) => "Shift: straight · Ctrl: snap",
                        }
                    } else if editor.sketching().is_some() {
                        "Shift, drag: pan · Alt, drag: orbit · Ctrl: no snap · Ctrl Z: take it back"
                    } else if held.alt {
                        "Alt · Move arrow: leave a copy · Eye: only this · Drag a face: pull"
                    } else if held.command {
                        "Ctrl · Drag: zoom · Handle: fine · Click a row: add to the selection"
                    } else if held.shift {
                        "Shift · Drag: pan · Click: add to the selection · Handle: snap · \
                         Add: place it there"
                    } else if room.touch {
                        "Tap: select · Drag: turn · Two fingers: move and zoom"
                    } else {
                        "Click: select · Drag: orbit · Wheel: zoom · Shift, Ctrl, Alt: more"
                    };
                    ui.add(egui::Label::new(muted(doing)).truncate());
                    if !room.narrow {
                        upright(ui);
                        ui.label(muted(format!("{} triangles", counts.triangles)));
                    }
                });
            });
        },
    )
    .response
    .rect;
    let mut above = hint.top();
    if room.touch && !room.single {
        let keys = keys_card(ctx, screen, above);
        if room.narrow {
            above = keys.top();
        }
    }
    let at = pos2(room.middle(), above - GAP);
    floating(ctx, "w3d_actions", at, egui::Align2::CENTER_BOTTOM, |ui| {
        in_rows(ui, room, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            actions(ui, editor);
        });
    })
    .response
    .rect
}

/// What can be done with the sketch that is being drawn.
fn sketch_actions<K: GeometryKernel + Default>(
    ui: &mut Ui,
    editor: &mut Editor<K>,
    sketch: &Sketching,
) {
    if sketch.is_choosing() {
        ui.label(muted("Choose a plane to draw on, or a flat face of a part"));
        upright(ui);
        for (ground, name) in Ground::ALL {
            let button = text_button(ui, name, name, false);
            if button.hovered() {
                editor.point_at_ground(ground);
            }
            if button.clicked() {
                execute_command(editor, Command::SketchOn(ground));
            }
        }
        upright(ui);
        if action(ui, CLOSE, "Cancel sketch", "Esc").clicked() {
            execute_command(editor, Command::CancelSketch);
        }
        return;
    }
    let enter = !ui.egui_wants_keyboard_input()
        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Enter));
    if sketch.is_pulled() {
        ui.label(muted(if sketch.is_flat() {
            "Drag the arrow to pull it out or push it in"
        } else {
            "Drag the arrow · Click beside it when it is done"
        }));
        upright(ui);
        if sketch.is_on_a_part()
            && text_button(ui, "Separate", "Separate", sketch.apart)
                .on_hover_text("A part of its own, neither added to the one below nor cut from it")
                .clicked()
        {
            execute_command(editor, Command::SketchApart);
        }
        if !sketch.is_flat() && (action(ui, CHECK, "Done", "Enter").clicked() || enter) {
            execute_command(editor, Command::FinishSketch);
        }
        if action(ui, CLOSE, "Cancel", "Esc").clicked() {
            execute_command(editor, Command::CancelSketch);
        }
        return;
    }
    for (icon, name, tool) in [
        (SQUARE, "Rectangle", Tool::Rectangle),
        (CIRCLE, "Circle", Tool::Circle),
        (PEN, "Lines", Tool::Line),
        (MOVE, "Adjust", Tool::Adjust),
    ] {
        if choice(ui, icon, name, sketch.tool == tool).clicked() {
            execute_command(editor, Command::SetSketchTool(tool));
        }
    }
    upright(ui);
    let corners = sketch.corners().len();
    ui.label(muted(match (sketch.tool, corners) {
        (Tool::Rectangle, _) => "Drag from corner to corner",
        (Tool::Circle, _) => "Drag from its middle",
        (Tool::Line, 0) => "Click to place the corners",
        (Tool::Line, 1 | 2) => "Click the next corner · Esc: end the line",
        (Tool::Line, _) => "Click the first corner to close · Esc: end the line",
        (Tool::Adjust, _) => "Drag a mark, or click an outline",
    }));
    if corners >= 3 && action(ui, CHECK, "Close", "").clicked() {
        execute_command(editor, Command::CloseSketch);
    }
    if sketch.has_chosen()
        && sketch.tool == Tool::Adjust
        && icon_button(ui, TRASH, "Delete", "Del", false).clicked()
    {
        execute_command(editor, Command::DeleteSelected);
    }
    upright(ui);
    if action(ui, CHECK, "Finish sketch", "Enter").clicked() || enter {
        execute_command(editor, Command::FinishSketch);
    }
}

fn line_action<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    if capable(ui, editor, Capability::SmoothProfile, |ui| {
        action(ui, PEN, "Line", "G")
    }) {
        execute_command(editor, Command::StartLine);
    }
}

fn actions<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>) {
    if editor.sections().is_some() {
        let does = match editor.brush().kind {
            Kind::Outline => "sideways for wider, up or down for longer",
            Kind::Build => "pull out · Alt: push in",
            Kind::Move => "pull · Drag an end: longer or shorter",
            Kind::Place => "take it somewhere else",
            Kind::Scale => "up is larger, down is smaller",
        };
        ui.label(muted(format!(
            "Drag on the shape: {does} · Shift: smooth · Beside it: turn the view"
        )));
        return;
    }
    if let Some(made) = editor.jointing() {
        ui.label(muted(if made.is_cut() {
            "Press the part where it should fold · Beside it: turn the view"
        } else {
            "Drag the ball to where it should turn · Beside it: turn the view"
        }));
        return;
    }
    if editor.armouring().is_some() {
        ui.label(muted("Choose how thick it is, and put it on"));
        return;
    }
    if let Some(fitting) = editor.fitting() {
        ui.label(muted(if fitting.has_first() {
            "Press where it goes, or drag it there · Esc: another part"
        } else {
            "Drag from a mark to where it goes, or a part onto another by its faces · Beside them: turn the view"
        }));
        if fitting.left() > 0 {
            ui.label(muted(format!("{} parts to look at", fitting.left())));
        }
        if editor.can_turn_round() && action(ui, MIRROR, "Turn round", "").clicked() {
            execute_command(editor, Command::TurnRound);
            return;
        }
        if action(ui, CHECK, "Done", "").clicked() {
            execute_command(editor, Command::EndFitting);
        }
        return;
    }
    if editor.lining().is_some() {
        ui.label(muted(
            "Drag on a part: cut a line · Beside it, or with Ctrl: turn the view",
        ));
        return;
    }
    if let Some(sketch) = editor.sketching().cloned() {
        sketch_actions(ui, editor, &sketch);
        return;
    }
    let solids = editor.selected_solids();
    let selected = editor.selection().len();
    if selected == 0
        && let Some((i, _)) = editor.chosen_piece()
    {
        let copy = editor.copy_of(i);
        if let Some(copy) = copy {
            if action(ui, BOX, "Select its copy", "").clicked() {
                editor.select_row(copy, false);
            }
        } else if capable(ui, editor, Capability::Polyhedron, |ui| {
            action(ui, COPY, "Copy this piece", "Enter")
        }) || editor.supports(Capability::Polyhedron)
            && !ui.egui_wants_keyboard_input()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Enter))
        {
            execute_command(editor, Command::CopyPiece);
        }
        if action(ui, TARGET, "Look closer", "").clicked() {
            execute_command(editor, Command::ZoomToSelection);
        }
        return;
    }
    if selected == 0 {
        ui.label(muted(if editor.has_drawings() {
            "Click a part to work on it, or inside an outline to pull it"
        } else {
            "Click a part to work on it, or draw one"
        }));
        upright(ui);
        if action(ui, PEN, "New sketch", "").clicked() {
            execute_command(editor, Command::EnterSketchMode);
        }
        if editor.document().is_empty() {
            return;
        }
        line_action(ui, editor);
        if editor.document().len() > 1 && action(ui, JOINT, "Put together", "T").clicked() {
            execute_command(editor, Command::StartFitting);
        }
        return;
    }

    // Held, Alt puts the rarer half of the bar in the place of the usual one.
    if ui.input(|i| i.modifiers.alt) && solids > 0 {
        for (name, axis) in [
            ("Mirror X", Axis::X),
            ("Mirror Y", Axis::Y),
            ("Mirror Z", Axis::Z),
        ] {
            if action(ui, MIRROR, name, "").clicked() {
                execute_command(editor, Command::MirrorCopy(axis));
            }
        }
        upright(ui);
        if action(ui, TRASH, "Delete the others", "").clicked() {
            execute_command(editor, Command::DeleteOthers);
        }
        return;
    }

    let part = editor.selected_edge().is_none() && editor.selected_face().is_none();
    if part && editor.can_edit_sketch() {
        if action(ui, PEN, "Edit sketch", "").clicked() {
            execute_command(editor, Command::EditSketch);
        }
        if editor.can_pull_sketch() && action(ui, PULL, "Pull", "").clicked() {
            execute_command(editor, Command::PullOutline);
        }
        upright(ui);
    }
    if editor.selected_edge().is_some() {
        blend(ui, editor, true);
    } else if editor.selected_face().is_some() {
        // No capability guards this one. Push/pull is built out of an extrude
        // and a boolean, which every backend has.
        if action(ui, PULL, "Pull 5", "P").clicked() {
            execute_command(editor, Command::PushPullFace(5.0));
        }
        if action(ui, PEN, "Draw here", "").clicked() {
            execute_command(editor, Command::EnterSketchMode);
        }
    } else if selected == 2 && solids == 2 {
        for (icon, name, key, op) in [
            (UNITE, "Unite", "U", BooleanOp::Union),
            (SUBTRACT, "Subtract", "D", BooleanOp::Difference),
            (INTERSECT, "Intersect", "I", BooleanOp::Intersection),
        ] {
            if action(ui, icon, name, key).clicked() {
                execute_command(editor, Command::Boolean(op));
            }
        }
        if icon_button(ui, RULER, "Measure distance", "", false).clicked() {
            execute_command(editor, Command::MeasureDistance);
        }
    } else if selected == 1 && solids == 1 {
        blend(ui, editor, false);
        if capable(ui, editor, Capability::Shell, |ui| {
            action(ui, SHELL, "Hollow", "H")
        }) {
            execute_command(editor, Command::Shell(1.5));
        }
    }
    let whole = editor.selected_edge().is_none() && editor.selected_face().is_none();
    if whole && selected > 2 && solids == selected && action(ui, UNITE, "Unite", "U").clicked() {
        execute_command(editor, Command::Boolean(BooleanOp::Union));
    }
    if editor.to_joint().is_some() && action(ui, JOINT, "Joint", "J").clicked() {
        execute_command(editor, Command::StartJoint);
    }
    if whole && editor.to_fold().is_some() && action(ui, JOINT, "Hinge", "J").clicked() {
        execute_command(editor, Command::StartJoint);
    }
    if editor.can_armour() && action(ui, SHELL, "Armour", "A").clicked() {
        execute_command(editor, Command::StartArmour);
    }
    if whole && solids > 0 {
        line_action(ui, editor);
    }
    let only = editor
        .selection()
        .first()
        .copied()
        .filter(|_| solids == 1 && selected == 1);
    if editor.referring().is_some()
        && only.is_some_and(|id| editor.piece_like(id).is_none())
        && action(ui, TARGET, "Measure against", "").clicked()
    {
        execute_command(editor, Command::MeasureSelected);
    }
    if solids > 0 {
        if selected == 1 && solids == 1 || solids == 2 && selected == 2 {
            upright(ui);
        }
        if selected > 1 && action(ui, GROUP, "Group parts", "Ctrl G").clicked() {
            execute_command(editor, Command::GroupSelection);
        }
        if editor.only_groups_selected() && action(ui, GROUP, "Ungroup", "Ctrl Shift G").clicked() {
            execute_command(editor, Command::Ungroup);
        }
        if editor.limb_above().is_some() && action(ui, UP, "Select limb", "L").clicked() {
            execute_command(editor, Command::SelectLimb);
        }
        if editor.can_sculpt() && action(ui, CLAY, "Sculpt", "E").clicked() {
            execute_command(editor, Command::Sculpt);
        }
        if action(ui, COPY, "Duplicate", "Ctrl D").clicked() {
            execute_command(editor, Command::Duplicate);
        }
        if action(ui, MIRROR, "Mirror", "").clicked() {
            execute_command(editor, Command::MirrorCopy(Axis::X));
        }
        if icon_button(ui, JOINT, "Turn other parts about this", "", false).clicked() {
            execute_command(editor, Command::SetPivotHere);
        }
    }
    if icon_button(ui, TRASH, "Delete", "Del", false).clicked() {
        execute_command(editor, Command::DeleteSelected);
    }
}

/// Rounding and bevelling, with the radius beside them.
fn blend<K: GeometryKernel + Default>(ui: &mut Ui, editor: &mut Editor<K>, edge: bool) {
    let id = egui::Id::new("w3d_blend");
    let mut radius = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(1.0);
    if editor.supports(Capability::Blend)
        && let Some(r) = number(ui, "Edge radius", None, radius, 0.01..=1.0e4, 46.0)
    {
        ui.data_mut(|d| d.insert_temp(id, r));
        radius = r;
    }
    let (round, bevel) = if edge {
        ("Round edge", "Bevel edge")
    } else {
        ("Round", "Bevel")
    };
    if capable(ui, editor, Capability::Blend, |ui| {
        action(ui, ROUND, round, if edge { "" } else { "R" })
    }) {
        execute_command(
            editor,
            if edge {
                Command::FilletSelectedEdge(radius)
            } else {
                Command::FilletRadius(radius)
            },
        );
    }
    if capable(ui, editor, Capability::Blend, |ui| {
        action(ui, BEVEL, bevel, "")
    }) {
        execute_command(
            editor,
            if edge {
                Command::ChamferSelectedEdge(radius)
            } else {
                Command::ChamferDistance(radius)
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};
    use w3d_kernel_fake::FakeKernel;

    struct Bench<K: GeometryKernel + Default> {
        editor: Editor<K>,
        grid: bool,
        lines: bool,
    }

    fn editor() -> Editor<FakeKernel> {
        let mut editor = Editor::new(FakeKernel::default());
        editor.run(Command::AddBox);
        editor
    }

    /// Every card, drawn with no window over `editor`.
    fn bench<K: GeometryKernel + Default>(editor: Editor<K>) -> Harness<'static, Bench<K>> {
        bench_of(editor, vec2(1200.0, 800.0))
    }

    fn bench_of<K: GeometryKernel + Default>(
        editor: Editor<K>,
        size: Vec2,
    ) -> Harness<'static, Bench<K>> {
        let mut harness = Harness::builder().with_size(size).build_ui_state(
            |ui, bench: &mut Bench<K>| {
                style(ui.ctx());
                cards(
                    ui.ctx(),
                    &mut bench.editor,
                    &mut bench.grid,
                    &mut bench.lines,
                    Counts::default(),
                );
            },
            Bench {
                editor,
                grid: true,
                lines: true,
            },
        );
        harness.run();
        harness
    }

    /// Read from the AccessKit tree, which is what egui builds from the widget
    /// itself, and not from anything the test computed.
    fn enabled<K: GeometryKernel + Default>(harness: &Harness<'_, Bench<K>>, label: &str) -> bool {
        !harness.get_by_label(label).accesskit_node().is_disabled()
    }

    fn hover_shows<K: GeometryKernel + Default>(
        harness: &mut Harness<'_, Bench<K>>,
        label: &str,
        text: &str,
    ) -> bool {
        harness.get_by_label(label).hover();
        harness.run();
        let shown = harness.query_by_label(text).is_some();
        harness.remove_cursor();
        harness.run();
        shown
    }

    fn click<K: GeometryKernel + Default>(harness: &mut Harness<'_, Bench<K>>, label: &str) {
        harness.get_by_label(label).click();
        harness.run();
    }

    fn click_held<K: GeometryKernel + Default>(
        harness: &mut Harness<'_, Bench<K>>,
        label: &str,
        held: Modifiers,
    ) {
        harness.event(egui::Event::ModifiersChanged(held));
        harness.run();
        harness.get_by_label(label).click_modifiers(held);
        harness.run();
        harness.event(egui::Event::ModifiersChanged(held));
        harness.run();
    }

    /// The cards that are out, once it is seen that each is in the window and
    /// none is over another.
    fn cards_out<K: GeometryKernel + Default>(
        harness: &Harness<'_, Bench<K>>,
    ) -> Vec<&'static str> {
        let screen = harness.ctx.viewport_rect();
        let out: Vec<(&str, Rect)> = [
            "w3d_top",
            "w3d_add",
            "w3d_parts",
            "w3d_inspector",
            "w3d_joint",
            "w3d_actions",
            "w3d_keys",
            "w3d_status",
        ]
        .into_iter()
        .filter(|name| {
            let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new(*name));
            harness.ctx.memory(|m| m.areas().is_visible(&layer))
        })
        .filter_map(|name| {
            let rect = harness.ctx.memory(|m| m.area_rect(egui::Id::new(name)))?;
            Some((name, rect))
        })
        .collect();
        for (i, (name, rect)) in out.iter().enumerate() {
            assert!(
                screen.expand(0.5).contains_rect(*rect),
                "{name} is at {rect:?} in {screen:?}"
            );
            for (other, there) in &out[i + 1..] {
                let shared = rect.intersect(*there);
                assert!(
                    !shared.is_positive(),
                    "{name} {rect:?} is over {other} {there:?} in {screen:?}"
                );
            }
        }
        out.into_iter().map(|(name, _)| name).collect()
    }

    #[test]
    fn no_card_is_over_another_whatever_the_window() {
        for size in [
            vec2(1200.0, 800.0),
            vec2(1150.0, 700.0),
            vec2(1100.0, 700.0),
            vec2(1024.0, 720.0),
            vec2(810.0, 1050.0),
            vec2(844.0, 360.0),
            vec2(412.0, 800.0),
            vec2(360.0, 600.0),
        ]
        .into_iter()
        .flat_map(|size| [(size, false), (size, true)])
        {
            let (size, touched) = size;
            let mut harness = bench_of(Editor::new(w3d_kernel_truck::TruckKernel::new()), size);
            if touched {
                harness.event(egui::Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::Start,
                    pos: pos2(size.x * 0.6, size.y * 0.5),
                    force: None,
                });
                harness.event(egui::Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(1),
                    phase: egui::TouchPhase::End,
                    pos: pos2(size.x * 0.6, size.y * 0.5),
                    force: None,
                });
            }
            harness.run();
            let phone = size.x < SINGLE.x || size.y < SINGLE.y;
            let keys = cards_out(&harness).contains(&"w3d_keys");
            assert_eq!(keys, touched && !phone, "{size:?}");
            assert!(cards_out(&harness).contains(&"w3d_add"), "{size:?}");
            click(&mut harness, "Box");
            cards_out(&harness);
            for card in ["Parts card", "Settings card"] {
                if harness.query_by_label(card).is_some() {
                    click(&mut harness, card);
                    cards_out(&harness);
                    click(&mut harness, card);
                    cards_out(&harness);
                }
            }
            for command in [
                Command::EditSketch,
                Command::CancelSketch,
                Command::EnterSketchMode,
                Command::SketchOn(Ground::Floor),
                Command::CancelSketch,
                Command::SelectAll,
            ] {
                harness.state_mut().editor.run(command);
                harness.run();
                cards_out(&harness);
            }
            harness.state_mut().editor.run(Command::StartJoint);
            harness.run();
            assert!(cards_out(&harness).contains(&"w3d_joint"), "{size:?}");
        }
    }

    #[test]
    fn the_axes_look_along_themselves_and_with_ctrl_from_the_other_side() {
        let mut harness = bench(Editor::new(w3d_kernel_truck::TruckKernel::new()));
        harness.run();
        let from = |h: &Harness<'_, Bench<w3d_kernel_truck::TruckKernel>>| {
            let camera = h.state().editor.camera();
            camera.eye() - camera.target
        };
        click(&mut harness, "Right");
        assert!(from(&harness).x > 0.0);
        click(&mut harness, "Front");
        assert!(from(&harness).y < 0.0);
        harness.event(egui::Event::ModifiersChanged(Modifiers::COMMAND));
        harness.run();
        assert!(harness.query_by_label("Top").is_none());
        click_held(&mut harness, "Bottom", Modifiers::COMMAND);
        assert!(from(&harness).z < 0.0);
    }

    #[test]
    fn a_phone_shows_one_card_and_puts_it_away_once_a_shape_is_added() {
        let mut harness = bench_of(
            Editor::new(w3d_kernel_truck::TruckKernel::new()),
            vec2(412.0, 800.0),
        );
        harness.run();
        click(&mut harness, "Box");
        let all = ["w3d_top", "w3d_actions", "w3d_status"];
        assert_eq!(cards_out(&harness), all, "only the scene and its bars");
        click(&mut harness, "Settings card");
        assert!(cards_out(&harness).contains(&"w3d_inspector"));
        click(&mut harness, "Parts card");
        let out = cards_out(&harness);
        assert!(out.contains(&"w3d_parts") && !out.contains(&"w3d_inspector"));
        // Its keys are in the bar at the bottom.
        click(&mut harness, "Lock Shift");
        assert!(locked(&harness.ctx).shift);
    }

    /// Every control a capability guards, and whether it is in the File menu.
    /// Written out, because "the construction was applied to the right call
    /// sites" is what a record once said was read and not checked; a new gated
    /// control that is not in this list is one no test has pressed.
    const GATED: [(bool, &str, Capability); 7] = [
        (false, "Sweep", Capability::BentSweep),
        (false, "Sections", Capability::SmoothProfile),
        (false, "Round", Capability::Blend),
        (false, "Bevel", Capability::Blend),
        (false, "Hollow", Capability::Shell),
        (true, "Import STEP…", Capability::StepImport),
        (true, "Export STEP…", Capability::StepExport),
    ];

    /// Two blocks one on another, as a file to work from.
    fn working_from<K: GeometryKernel + Default>(kernel: K, file: &str) -> Editor<K> {
        let mut made = Editor::new(FakeKernel::default());
        made.run(Command::AddBox);
        let path = std::env::temp_dir().join(format!("{file}-{}.3mf", std::process::id()));
        made.run(Command::Export3mfPath {
            plate: false,
            path: path.clone(),
        });
        let mut editor = Editor::new(kernel);
        let opened = editor.try_run(Command::OpenReferencePath(path.clone()));
        let _ = std::fs::remove_file(path);
        opened.expect("it was written by this very program");
        editor
    }

    #[test]
    fn a_model_worked_from_is_listed_chosen_hidden_and_put_away_and_never_in_the_document() {
        let mut harness = bench(working_from(FakeKernel::default(), "w3d-ui-list"));
        let name = harness.state().editor.referring().unwrap().pieces[0]
            .name
            .clone();
        assert!(harness.state().editor.document().is_empty());
        click(&mut harness, &name);
        assert!(harness.state().editor.chosen_piece().is_some());
        assert!(harness.query_by_label("20.0 × 20.0 × 20.0 mm").is_some());
        harness
            .get_by_label(&format!("Hide original {name}"))
            .hover();
        click(&mut harness, &format!("Hide original {name}"));
        assert!(!harness.state().editor.sees_piece(0));
        click(&mut harness, "Close the model worked from");
        assert!(harness.state().editor.referring().is_none());
        assert!(harness.state().editor.document().is_empty());
    }

    #[test]
    fn copying_is_grey_and_says_why_where_the_build_has_no_solid_with_steps() {
        use w3d_kernel_truck::TruckKernel;
        let mut harness = bench(working_from(TruckKernel::default(), "w3d-ui-grey"));
        assert!(!enabled(&harness, "Copy all"));
        assert!(hover_shows(
            &mut harness,
            "Copy all",
            Capability::Polyhedron.absence()
        ));
        let mut harness = bench(working_from(FakeKernel::default(), "w3d-ui-not-grey"));
        assert_eq!(
            enabled(&harness, "Copy all"),
            harness.state().editor.supports(Capability::Polyhedron)
        );
        harness.run();
    }

    #[test]
    fn a_control_the_build_cannot_serve_is_grey_and_says_why_on_hover() {
        // FakeKernel is the one backend that denies *some* of these and not
        // others, so one build shows both halves.
        for (in_menu, label, cap) in GATED {
            let mut harness = bench(editor());
            if in_menu {
                click(&mut harness, "File");
            }
            let supported = harness.state().editor.supports(cap);
            assert_eq!(
                enabled(&harness, label),
                supported,
                "{label}: the widget and `supports({cap})` disagree"
            );
            assert_eq!(
                hover_shows(&mut harness, label, cap.absence()),
                !supported,
                "{label}: the absence is said on hover exactly when the build lacks {cap}"
            );
        }
        let e = editor();
        assert!(GATED.iter().any(|&(_, _, c)| e.supports(c)));
        assert!(GATED.iter().any(|&(_, _, c)| !e.supports(c)));
    }

    #[test]
    fn the_bar_offers_what_fits_the_selection_and_nothing_else() {
        let mut editor = editor();
        editor.document_mut().clear_selection();
        let mut harness = bench(editor);
        for label in ["Round", "Unite", "Duplicate", "Delete"] {
            assert!(
                harness.query_by_label(label).is_none(),
                "{label}: nothing is selected"
            );
        }

        click(&mut harness, "Box 1");
        assert!(harness.query_by_label("Round").is_some());
        assert!(
            harness.query_by_label("Unite").is_none(),
            "one solid is not two"
        );

        click(&mut harness, "Duplicate");
        let both: Vec<_> = harness
            .state()
            .editor
            .document()
            .nodes()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(both.len(), 2);
        harness.state_mut().editor.select_row(both[0], true);
        harness.run();
        assert!(harness.query_by_label("Unite").is_some());
        assert!(harness.query_by_label("Round").is_none());
    }

    #[test]
    fn a_colour_a_name_and_the_eye_reach_the_document() {
        let mut harness = bench(editor());
        click(&mut harness, "Red");
        let id = harness.state().editor.selection()[0];
        let node = |h: &Harness<'_, Bench<FakeKernel>>| {
            h.state().editor.document().node(id).unwrap().clone()
        };
        assert_eq!(node(&harness).color, Some([0xd6, 0x1f, 0x26]));
        click(&mut harness, "Hide Box 1");
        assert!(!node(&harness).visible);
        click(&mut harness, "Show Box 1");
        assert!(node(&harness).visible);
    }

    #[test]
    fn holding_alt_changes_what_the_bar_and_the_eye_do() {
        let mut editor = editor();
        editor.run(Command::AddSphere);
        let mut harness = bench(editor);
        assert!(harness.query_by_label("Mirror Y").is_none());

        harness.event(egui::Event::ModifiersChanged(Modifiers::ALT));
        harness.run();
        assert!(harness.query_by_label("Duplicate").is_none());
        click_held(&mut harness, "Mirror Y", Modifiers::ALT);
        assert_eq!(harness.state().editor.document().len(), 3);

        click_held(&mut harness, "Hide Box 1", Modifiers::ALT);
        let seen: Vec<_> = harness
            .state()
            .editor
            .document()
            .nodes()
            .filter(|(_, n)| n.visible)
            .map(|(_, n)| n.name.clone())
            .collect();
        assert_eq!(seen, ["Box 1"]);

        harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        harness.run();
        assert!(harness.query_by_label("Mirror Y").is_none());
    }

    #[test]
    fn a_key_locked_on_the_screen_is_held_until_it_is_pressed_again() {
        let mut harness = bench(editor());
        click(&mut harness, "Lock Alt");
        harness.run();
        assert!(locked(&harness.ctx).alt);
        click(&mut harness, "Mirror Y");
        click(&mut harness, "Mirror Z");
        assert_eq!(harness.state().editor.document().len(), 3);

        // The real key going down and up does not take the lock with it.
        harness.event(egui::Event::ModifiersChanged(Modifiers::ALT));
        harness.run();
        harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
        harness.run();
        assert!(harness.query_by_label("Mirror Y").is_some());

        click(&mut harness, "Lock Alt");
        harness.run();
        assert!(harness.query_by_label("Mirror Y").is_none());
        assert_eq!(locked(&harness.ctx), Modifiers::NONE);

        // Two at once, and typing is not a shortcut because of it.
        click(&mut harness, "Lock Shift");
        click(&mut harness, "Lock Ctrl");
        let both = locked(&harness.ctx);
        assert!(both.shift && both.command && !both.alt);
    }

    #[test]
    fn holding_shift_puts_a_new_shape_where_the_selection_is() {
        let mut editor = editor();
        editor.run(Command::MoveTo(Vec3::new(7.0, 8.0, 9.0)));
        editor.document_mut().clear_history();
        let mut harness = bench(editor);
        click_held(&mut harness, "Sphere", Modifiers::SHIFT);
        let editor = &mut harness.state_mut().editor;
        let at = editor.selection_bounds().unwrap().center();
        assert!((at - Vec3::new(7.0, 8.0, 9.0)).length() < 1.0e-6, "{at:?}");
        assert!(editor.document_mut().undo().is_some());
        assert_eq!(editor.document().len(), 1, "one press is one step");
    }

    #[test]
    fn a_solid_is_typed_in_as_a_table_of_sections() {
        let mut editor = editor();
        editor.run(Command::DeleteSelected);
        let mut harness = bench(editor);
        click(&mut harness, "Sections");
        click(&mut harness, "Add section");
        // No press between the two: adding one leaves the keyboard in it.
        for (value, then) in [
            ("50", egui::Key::Tab),
            ("30", egui::Key::Tab),
            ("12", egui::Key::Enter),
        ] {
            harness.run();
            harness.event(egui::Event::Text(value.to_owned()));
            harness.run();
            let held = if then == egui::Key::Enter {
                Modifiers::COMMAND
            } else {
                Modifiers::NONE
            };
            harness.key_press_modifiers(held, then);
            harness.run();
        }
        let size = harness.state().editor.selection_bounds().unwrap().size();
        assert!(
            (size - Vec3::new(30.0, 12.0, 50.0)).length() < 1.0e-6,
            "{size:?}"
        );
    }

    #[test]
    fn tab_into_a_number_that_is_about_to_change_does_not_put_the_old_one_back() {
        let mut harness = bench(editor());
        click(&mut harness, "Keep proportions");
        click(&mut harness, "Size X");
        harness.event(egui::Event::Text("8".to_owned()));
        for _ in 0..4 {
            harness.key_press(egui::Key::Tab);
            harness.run();
        }
        let size = harness.state().editor.selection_bounds().unwrap().size();
        assert!((size - Vec3::splat(8.0)).length() < 1.0e-6, "{size:?}");
    }

    #[test]
    fn a_turn_typed_once_turns_once() {
        let mut harness = bench(editor());
        harness.state_mut().editor.document_mut().clear_history();
        for _ in 0..2 {
            click(&mut harness, "Turn by X");
            harness.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
            harness.event(egui::Event::Text("90".to_owned()));
            harness.run();
            harness.key_press(egui::Key::Enter);
            harness.run();
        }
        let doc = harness.state_mut().editor.document_mut();
        assert_eq!(doc.undo(), Some("Rotate"));
        assert_eq!(
            doc.undo(),
            Some("Rotate"),
            "the same number again is another turn"
        );
        assert_eq!(doc.undo(), None, "one Enter was taken for two");
    }

    #[test]
    fn folding_a_group_puts_its_parts_away_and_keeps_them() {
        let mut editor = editor();
        editor.run(Command::GroupSelection);
        let mut harness = bench(editor);
        assert!(harness.query_by_label("Box 1").is_some());
        click(&mut harness, "Fold Group");
        assert!(harness.query_by_label("Box 1").is_none());
        assert_eq!(harness.state().editor.document().len(), 2);
        click(&mut harness, "Unfold Group");
        assert!(harness.query_by_label("Box 1").is_some());
    }

    #[test]
    fn a_joint_is_chosen_from_the_parts_of_what_is_selected() {
        let mut editor = editor();
        editor.run(Command::GroupSelection);
        let mut harness = bench(editor);
        click(&mut harness, "Turn about");
        // Its row in the tree has the same name, and comes first.
        let rows: Vec<_> = harness.get_all_by_label("Box 1").collect();
        assert_eq!(rows.len(), 2);
        rows[1].click();
        drop(rows);
        harness.run();
        assert!(harness.state().editor.selected_joint().is_some());

        // Typed, and Tab to the next: two angles, and neither asks for a click.
        click(&mut harness, "Bend X");
        for degrees in ["90", "45"] {
            harness.event(egui::Event::Text(degrees.to_owned()));
            harness.key_press(egui::Key::Tab);
            harness.run();
        }
        let pose =
            |h: &Harness<'_, Bench<FakeKernel>>| h.state().editor.selected_joint().unwrap().1.pose;
        assert_eq!(pose(&harness), Vec3::new(90.0, 45.0, 0.0));
        click(&mut harness, "Straighten");
        assert_eq!(pose(&harness), Vec3::ZERO);

        // And with no number: dragged to its end, it is half a turn.
        let slider = |h: &Harness<'_, Bench<FakeKernel>>| {
            let all: Vec<_> = h.get_all_by_label("Twist").map(|n| n.rect()).collect();
            all.into_iter()
                .max_by(|a, b| a.width().total_cmp(&b.width()))
                .unwrap()
        };
        let track = slider(&harness);
        let from = egui::pos2(track.left() + 85.0, track.center().y);
        let to = egui::pos2(track.left() + 200.0, from.y);
        harness.event(egui::Event::PointerMoved(from));
        harness.run();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        harness.event(button(from, true));
        harness.run();
        harness.event(egui::Event::PointerMoved(to));
        harness.run();
        assert_eq!(pose(&harness), Vec3::ZERO, "not before it is let go");
        harness.event(button(to, false));
        harness.run();
        assert_eq!(pose(&harness), Vec3::new(0.0, 0.0, 180.0));
    }

    /// The browser's and the default desktop build's backend, through the
    /// widgets rather than through `supports`.
    #[cfg(feature = "truck")]
    #[test]
    fn on_truck_the_cone_is_offered_and_none_of_the_six() {
        use w3d_kernel_truck::TruckKernel;
        let with_a_box = || {
            let mut editor = Editor::new(TruckKernel::default());
            editor
                .try_run(Command::AddBox)
                .expect("a box every backend can make");
            editor
        };
        for (in_menu, label, cap) in GATED {
            let mut harness = bench(with_a_box());
            if in_menu {
                click(&mut harness, "File");
            }
            assert!(!enabled(&harness, label), "{label} is offered on truck");
            assert!(
                hover_shows(&mut harness, label, cap.absence()),
                "{label} is grey on truck and does not say why"
            );
        }

        // A press on a grey button is not a press: had it gone through, truck
        // would have refused it in the status line.
        let mut harness = bench(with_a_box());
        let before = harness.state().editor.status().to_owned();
        click(&mut harness, "Round");
        assert_eq!(harness.state().editor.status(), before);

        // The negative control for the naming: `MultiSectionLoft` is false
        // here, and the two-circle cone must still be offered.
        assert!(
            !harness
                .state()
                .editor
                .supports(Capability::MultiSectionLoft)
        );
        assert!(enabled(&harness, "Cone"));
    }
}
