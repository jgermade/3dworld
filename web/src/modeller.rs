//! The modeller on a canvas.
//!
//! It is the desktop's, whole: [`w3d_app::stage::Stage`] is the editor, the
//! cards over it and the scene, and this only carries between it and a page.
//! `web/modeller.js` listens to the browser and calls what is here; nothing in
//! either decides what a click or a key does.
//!
//! All coordinates that come in are CSS pixels from the canvas's corner.

use js_sys::{Array, Object, Reflect, Uint8Array};
use w3d_app::editor::{Button, Command};
use w3d_app::files::{Kind, shelf};
use w3d_app::page::{self, Page};
use w3d_app::stage::{Key, Stage};
use w3d_app::touch::Phase;
use w3d_kernel_truck::TruckKernel;
use w3d_render::Gpu;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// Frames drawn after the last thing that happened: a card that is new is
/// measured in one and seen in the next.
const AWAKE: u8 = 3;

#[wasm_bindgen]
pub struct Modeller {
    stage: Stage<TruckKernel>,
    page: Page,
    /// Of the screen's pixels to one of CSS.
    scale: f64,
    awake: u8,
    /// When egui wants another frame though nothing happens: a caret blinks.
    next: f64,
    out: egui::PlatformOutput,
    cursor: &'static str,
    map: Option<String>,
    /// What [`w3d_core::Document::changes`] was when it was last saved.
    saved: u64,
}

/// Opens a modeller. `webgpu` asks for that and nothing else: WebGL2 is what has
/// been seen to draw this, and is what it gets otherwise.
#[wasm_bindgen(js_name = startModeller)]
pub async fn start_modeller(canvas: HtmlCanvasElement, webgpu: bool) -> Result<Modeller, JsError> {
    let size = (canvas.width().max(1), canvas.height().max(1));
    let backends = if webgpu {
        wgpu::Backends::BROWSER_WEBGPU
    } else {
        wgpu::Backends::GL
    };
    let instance = Gpu::instance_for(backends).await;
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(|e| JsError::new(&format!("no surface for this canvas: {e}")))?;
    let gpu = Gpu::open(&instance, Some(&surface))
        .await
        .map_err(|e| JsError::new(&e.to_string()))?;
    let usage = wgpu::TextureUsages::empty();
    let stage = Stage::new(gpu, surface, size, usage, TruckKernel::default())
        .map_err(|e| JsError::new(&e))?;
    let page = Page::new(stage.egui().clone());
    Ok(Modeller {
        saved: stage.editor.document().changes(),
        stage,
        page,
        scale: 1.0,
        awake: AWAKE,
        next: f64::INFINITY,
        out: egui::PlatformOutput::default(),
        cursor: "default",
        map: None,
    })
}

#[wasm_bindgen]
impl Modeller {
    /// What it draws with.
    pub fn adapter(&self) -> String {
        self.stage.gpu.capabilities.to_string()
    }

    pub fn resize(&mut self, width: f64, height: f64, scale: f64) {
        self.scale = scale;
        let [w, h] = [width, height].map(|v| (v * scale).round() as u32);
        self.stage.resize(w, h);
        let most = self.stage.gpu.device.limits().max_texture_dimension_2d as usize;
        self.page
            .sized(width as f32, height as f32, scale as f32, most);
        self.awake = AWAKE;
    }

    // ---- What happened --------------------------------------------------

    pub fn hold(&mut self, shift: bool, ctrl: bool, meta: bool, alt: bool) {
        let held = self.page.hold(shift, ctrl, meta, alt);
        self.stage.hold(held);
        self.awake = AWAKE;
    }

    #[wasm_bindgen(js_name = pointerMoved)]
    pub fn pointer_moved(&mut self, x: f64, y: f64) {
        let consumed = self.page.moved(x as f32, y as f32);
        self.stage
            .pointer_moved(x * self.scale, y * self.scale, consumed);
        self.awake = AWAKE;
    }

    /// Numbered as in a `PointerEvent`.
    #[wasm_bindgen(js_name = pointerButton)]
    pub fn pointer_button(&mut self, button: i16, pressed: bool) {
        let (egui, ours) = match button {
            0 => (egui::PointerButton::Primary, Some(Button::Left)),
            1 => (egui::PointerButton::Middle, Some(Button::Middle)),
            2 => (egui::PointerButton::Secondary, None),
            _ => return,
        };
        let consumed = self.page.button(egui, pressed);
        if let Some(button) = ours {
            self.stage.pointer_button(button, pressed, consumed);
        }
        self.awake = AWAKE;
    }

    #[wasm_bindgen(js_name = pointerLeft)]
    pub fn pointer_left(&mut self) {
        self.page.left();
        self.awake = AWAKE;
    }

    /// `phase` is 0 when it comes down, 1 as it moves, 2 when it is lifted and 3
    /// when the browser takes it for something else.
    pub fn touched(&mut self, phase: u8, id: i32, x: f64, y: f64) {
        let phase = match phase {
            0 => Phase::Started,
            1 => Phase::Moved,
            2 => Phase::Ended,
            _ => Phase::Cancelled,
        };
        let id = id as u32 as u64;
        self.page.touched(phase, id, x as f32, y as f32);
        self.stage
            .touched(phase, id, (x * self.scale, y * self.scale));
        self.awake = AWAKE;
    }

    /// In lines, away from who turns it.
    pub fn scrolled(&mut self, across: f64, lines: f64) {
        let consumed = self.page.scrolled(across as f32, lines as f32);
        self.stage.scrolled(lines, consumed);
        self.awake = AWAKE;
    }

    /// `name` is a `KeyboardEvent`'s `key`.
    pub fn key(&mut self, name: &str, pressed: bool, repeat: bool) {
        self.page.key(name, pressed, repeat);
        let key = match name {
            "Delete" | "Backspace" => Some(Key::Delete),
            "Escape" => Some(Key::Escape),
            text if text.chars().count() == 1 => Some(Key::Text(text)),
            _ => None,
        };
        self.stage.key(key.filter(|_| pressed));
        self.awake = AWAKE;
    }

    /// What a keyboard on the screen wrote, which has no keys.
    pub fn typed(&mut self, text: &str) {
        self.page.typed(text);
        self.awake = AWAKE;
    }

    pub fn pasted(&mut self, text: &str) {
        self.page.pasted(text);
        self.awake = AWAKE;
    }

    pub fn focused(&mut self, focused: bool) {
        self.page.focused(focused);
        self.awake = AWAKE;
    }

    // ---- What is drawn --------------------------------------------------

    /// Draws, if anything is different; `seconds` is any clock that only goes on.
    pub fn frame(&mut self, seconds: f64) -> bool {
        let editor = &self.stage.editor;
        let working = editor.referring().is_some_and(|r| r.busy().is_some());
        if self.stage.take_redraw() || working {
            self.awake = self.awake.max(1);
        }
        if self.awake == 0 && seconds < self.next {
            return false;
        }
        self.awake = self.awake.saturating_sub(1);
        let raw = self.page.take(seconds);
        let drawn = self.stage.frame(raw, None);
        self.next = seconds + drawn.again.as_secs_f64();
        let over = drawn.platform.cursor_icon;
        self.cursor = page::cursor(if over == egui::CursorIcon::Default {
            drawn.cursor
        } else {
            over
        });
        if drawn.map.is_some() {
            self.map = drawn.map;
        }
        self.out = drawn.platform;
        true
    }

    /// The CSS name of what the pointer is over.
    pub fn cursor(&self) -> String {
        self.cursor.to_owned()
    }

    /// Where text is being written, as left, top, width and height, or nothing.
    pub fn writing(&self) -> Option<Vec<f32>> {
        let at = self.out.ime.as_ref()?.rect;
        Some(vec![at.min.x, at.min.y, at.width(), at.height()])
    }

    /// Text for the clipboard, once.
    pub fn copied(&mut self) -> Option<String> {
        let all = core::mem::take(&mut self.out.commands);
        all.into_iter().rev().find_map(|c| match c {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        })
    }

    pub fn status(&self) -> String {
        self.stage.editor.status().to_owned()
    }

    /// Every control on the screen: see `ui_map` in `w3d-app`. Costs a little for
    /// ever once it has been asked, so only a test does.
    pub fn map(&mut self) -> Option<String> {
        self.stage.egui().enable_accesskit();
        self.awake = AWAKE;
        self.map.clone()
    }

    // ---- Files ----------------------------------------------------------

    /// What it needs of the page: `{ open: "document" | "step" | "3mf", endings }`,
    /// `{ name }` or `{ save, bytes }`.
    pub fn wishes(&mut self) -> Result<Array, JsError> {
        let all = Array::new();
        for wish in shelf::take() {
            let out = Object::new();
            match wish {
                shelf::Wish::Open(kind) => {
                    let endings: Vec<String> =
                        kind.endings().iter().map(|e| format!(".{e}")).collect();
                    set(&out, "open", &word(kind).into())?;
                    set(&out, "endings", &endings.join(",").into())?;
                }
                shelf::Wish::Name(name) => {
                    set(&out, "name", &name.to_string_lossy().as_ref().into())?;
                }
                shelf::Wish::Save(name, bytes) => {
                    if name.extension().is_some_and(|e| e == "w3d") {
                        self.saved = self.stage.editor.document().changes();
                    }
                    set(&out, "save", &name.to_string_lossy().as_ref().into())?;
                    set(&out, "bytes", &Uint8Array::from(&bytes[..]).into())?;
                }
            }
            all.push(&out);
        }
        Ok(all)
    }

    /// A file that was chosen, for what `wishes` said it was.
    pub fn opened(&mut self, what: &str, name: &str, bytes: Vec<u8>) {
        let kinds = [Kind::Document, Kind::Step, Kind::ThreeMf];
        let Some(kind) = kinds.into_iter().find(|k| word(*k) == what) else {
            return;
        };
        let path = std::path::PathBuf::from(name);
        shelf::put(path.clone(), bytes);
        let editor = &mut self.stage.editor;
        match editor.try_run(kind.opens(path)) {
            Ok(message) => {
                editor.set_status(message);
                if kind == Kind::Document {
                    self.saved = editor.document().changes();
                }
            }
            Err(why) => editor.set_status(why),
        }
        self.stage.wants_redraw();
        self.awake = AWAKE;
    }

    /// What the document is to be called. It is saved as that.
    pub fn named(&mut self, name: &str) {
        let path = std::path::Path::new(name).with_extension("w3d");
        self.stage.editor.run(Command::SaveAsPath(path));
        self.awake = AWAKE;
    }

    /// Whether leaving would lose something.
    pub fn unsaved(&self) -> bool {
        self.stage.editor.document().changes() != self.saved
    }
}

fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::Document => "document",
        Kind::Step => "step",
        Kind::ThreeMf => "3mf",
    }
}

fn set(target: &Object, key: &str, value: &JsValue) -> Result<(), JsError> {
    Reflect::set(target, &key.into(), value)
        .map(|_| ())
        .map_err(|_| JsError::new("could not say what is needed"))
}
