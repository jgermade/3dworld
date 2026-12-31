//! The desktop's window.
//!
//! Thin by construction. Everything here that a test could have caught lives
//! in [`crate::editor`] instead, and everything the browser has as well in
//! [`crate::stage`], so what is left is a winit event loop and what it takes to
//! run the modeller from a script.

use std::sync::Arc;

use w3d_core::kernel::GeometryKernel;
use w3d_render::Gpu;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use crate::editor::{Button, Command, Input};
use crate::files::execute_command;
use crate::stage::{self, Drawn, Stage};
use crate::touch::{Held, Phase};

/// How the modeller was asked to run. A window that closes itself after a
/// fixed number of frames is what makes this crate testable on a machine with
/// no display but a virtual framebuffer.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// Where to write what is on screen, each frame. See [`crate::stage`].
    pub ui_map: Option<std::path::PathBuf>,
    /// Quit after this many frames. `None` runs until closed.
    pub frames: Option<u32>,
    /// Write the last presented frame here, as a binary PPM.
    pub screenshot: Option<String>,
    /// Commands to run at startup, so a screenshot has something in it.
    pub startup: Vec<Command>,
    /// A document to open before anything else.
    pub open: Option<std::path::PathBuf>,
    /// A STEP file to import into the document once it is open. An option
    /// rather than a command because importing needs a file that exists and
    /// a script has no dialogue to name one with.
    pub import_step: Option<std::path::PathBuf>,
    /// A 3MF to work from, as if it had been opened from the File menu.
    pub reference: Option<std::path::PathBuf>,
    /// Write the document as STEP once the startup commands have run. The
    /// headless half of the export button, and what makes a STEP file
    /// something a test can produce and read back.
    pub export_step: Option<std::path::PathBuf>,
    /// The same for 3MF, laid out to print.
    pub export_3mf: Option<std::path::PathBuf>,
    /// Save here once the startup commands have run, then carry on. Exists so
    /// that a headless run can produce a file to check.
    pub save_as: Option<std::path::PathBuf>,
    pub test_pick_face: bool,
    pub test_pick_edge: bool,
}

struct Live<K: GeometryKernel + Default> {
    window: Arc<Window>,
    stage: Stage<K>,
    egui: egui_winit::State,
    /// Where `--screenshot` copies the frame *before* it is presented. A
    /// presented surface texture is destroyed, so reading one back afterwards
    /// is a validation error — the copy has to happen in the same encoder that
    /// drew it, which also makes it exactly what was shown.
    capture: Option<wgpu::Texture>,
    options: Options,
}

pub struct Shell<K: GeometryKernel + Default> {
    options: Options,
    kernel: Option<K>,
    live: Option<Live<K>>,
    pub exit_code: i32,
}

impl<K: GeometryKernel + Default> Shell<K> {
    pub fn new(kernel: K, options: Options) -> Self {
        Self {
            options,
            kernel: Some(kernel),
            live: None,
            exit_code: 0,
        }
    }
}

const INITIAL: (u32, u32) = (1100, 720);

impl<K: GeometryKernel + Default + 'static> ApplicationHandler for Shell<K> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.live.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("3dworld")
            .with_inner_size(winit::dpi::LogicalSize::new(INITIAL.0, INITIAL.1));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                eprintln!("no window: {e}");
                self.exit_code = 1;
                event_loop.exit();
                return;
            }
        };

        let instance = pollster::block_on(Gpu::instance());
        let surface = match instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(e) => {
                eprintln!("no surface: {e}");
                self.exit_code = 1;
                event_loop.exit();
                return;
            }
        };
        let gpu = match pollster::block_on(Gpu::open(&instance, Some(&surface))) {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("{e}");
                self.exit_code = 1;
                event_loop.exit();
                return;
            }
        };
        println!("{}", gpu.capabilities);
        if let Some(warning) = gpu.capabilities.degradation() {
            println!("{warning}");
        }
        if let Some(warning) = gpu.capabilities.software_rendering() {
            println!("{warning}");
        }

        let size = window.inner_size();
        // `COPY_SRC` only when a screenshot was asked for: reading back what was
        // *presented* is the only screenshot worth taking, and paying for the
        // usage on every run is not worth it.
        let usage = match self.options.screenshot {
            Some(_) => wgpu::TextureUsages::COPY_SRC,
            None => wgpu::TextureUsages::empty(),
        };
        let kernel = self.kernel.take().expect("one window");
        let mut stage = match Stage::new(gpu, surface, (size.width, size.height), usage, kernel) {
            Ok(stage) => stage,
            Err(e) => {
                eprintln!("{e}");
                self.exit_code = 1;
                event_loop.exit();
                return;
            }
        };
        let egui = egui_winit::State::new(
            stage.egui().clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let capture = capture_texture(&stage);
        let editor = &mut stage.editor;

        if let Some(path) = self.options.open.clone() {
            // A second kernel, because opening replaces the document around a
            // kernel rather than adding to the one already loaded.
            match editor.open(path, K::default()) {
                Ok(message) => println!("{message}"),
                Err(e) => {
                    eprintln!("{e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
        }
        if let Some(path) = self.options.import_step.clone() {
            match editor.import_step(path) {
                Ok(message) => println!("{message}"),
                Err(e) => {
                    eprintln!("{e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
        }
        if let Some(path) = self.options.reference.clone() {
            match editor.try_run(Command::OpenReferencePath(path)) {
                Ok(message) => {
                    println!("{message}");
                    editor.set_status(message);
                }
                Err(e) => {
                    eprintln!("{e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
        }
        for command in &self.options.startup {
            execute_command(editor, command.clone());
        }
        if self.options.test_pick_face
            && let Some(id) = editor.selection().first().copied()
        {
            editor.picked(
                w3d_render::Pick {
                    object: id.index(),
                    face: 1,
                },
                false,
            );
        }
        if let Some(path) = self.options.save_as.clone() {
            match editor.save(Some(path)) {
                Ok(message) => println!("{message}"),
                Err(e) => {
                    eprintln!("{e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
        }
        if let Some(path) = self.options.export_step.clone() {
            match editor.export_step(Some(path)) {
                Ok(message) => println!("{message}"),
                Err(e) => {
                    // A failed export is an exit code, not a status line: a
                    // build with the fake kernel cannot write STEP, and a
                    // script that asked for a file has to hear about it.
                    eprintln!("{e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
        }

        if let Some(path) = self.options.export_3mf.clone() {
            match editor.export_3mf(true, Some(path)) {
                Ok(message) => println!("{message}"),
                Err(e) => {
                    eprintln!("{e}");
                    self.exit_code = 1;
                    event_loop.exit();
                    return;
                }
            }
        }

        self.live = Some(Live {
            window,
            stage,
            egui,
            capture,
            options: self.options.clone(),
        });
        self.live.as_ref().unwrap().window.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(live) = &mut self.live else { return };

        // egui first, and it may swallow the event. A click on a button is not
        // a click in the viewport, and getting that order wrong makes every
        // button also rotate the model.
        let response = live.egui.on_window_event(&live.window, &event);
        if response.repaint {
            live.window.request_redraw();
        }

        let stage = &mut live.stage;
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                stage.resize(size.width, size.height);
                if live.capture.is_some() {
                    live.capture = capture_texture(stage);
                }
                live.window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                live.frame();
                match self.options.frames {
                    Some(limit) if live.stage.frames >= limit => {
                        if let Some(path) = &self.options.screenshot
                            && let Err(e) = live.capture(path)
                        {
                            eprintln!("no screenshot: {e}");
                            self.exit_code = 1;
                        }
                        event_loop.exit();
                    }
                    _ => live.window.request_redraw(),
                }
            }
            WindowEvent::ModifiersChanged(m) => stage.hold(held(m.state())),
            WindowEvent::CursorMoved { position, .. } => {
                stage.pointer_moved(position.x, position.y, response.consumed);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = map_button(button) else {
                    return;
                };
                stage.pointer_button(button, state == ElementState::Pressed, response.consumed);
            }
            WindowEvent::Touch(touch) => {
                let phase = match touch.phase {
                    TouchPhase::Started => Phase::Started,
                    TouchPhase::Moved => Phase::Moved,
                    TouchPhase::Ended => Phase::Ended,
                    TouchPhase::Cancelled => Phase::Cancelled,
                };
                stage.touched(phase, touch.id, (touch.location.x, touch.location.y));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / 50.0,
                };
                stage.scrolled(lines, response.consumed);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let key = match &event.logical_key {
                    Key::Character(c) => Some(stage::Key::Text(c.as_str())),
                    Key::Named(NamedKey::Delete | NamedKey::Backspace) => Some(stage::Key::Delete),
                    Key::Named(NamedKey::Escape) => Some(stage::Key::Escape),
                    _ => None,
                };
                stage.key(key.filter(|_| event.state.is_pressed()));
            }
            _ => {}
        }
        if live.stage.take_redraw() {
            live.window.request_redraw();
        }
    }
}

fn held(m: ModifiersState) -> Held {
    Held {
        shift: m.shift_key(),
        ctrl: m.control_key() || m.super_key(),
        alt: m.alt_key(),
    }
}

fn map_button(button: MouseButton) -> Option<Button> {
    match button {
        MouseButton::Left => Some(Button::Left),
        MouseButton::Middle => Some(Button::Middle),
        _ => None,
    }
}

impl<K: GeometryKernel + Default + 'static> Live<K> {
    fn frame(&mut self) {
        if self.options.test_pick_edge {
            self.stage.editor.input(Input::Move {
                x: 1100.0,
                y: 500.0,
            });
        }
        if self.options.ui_map.is_some() {
            self.stage.egui().enable_accesskit();
        }
        let raw = self.egui.take_egui_input(&self.window);
        let Drawn {
            platform,
            cursor,
            map,
            ..
        } = self.stage.frame(raw, self.capture.as_ref());
        self.window.set_cursor(match cursor {
            egui::CursorIcon::Grab => winit::window::CursorIcon::Grab,
            egui::CursorIcon::Crosshair => winit::window::CursorIcon::Crosshair,
            egui::CursorIcon::PointingHand => winit::window::CursorIcon::Pointer,
            _ => winit::window::CursorIcon::Default,
        });
        if let (Some(path), Some(map)) = (&self.options.ui_map, map) {
            // Through a rename, so that nobody reads half of one.
            let partial = path.with_extension("partial");
            if std::fs::write(&partial, map).is_ok() {
                let _ = std::fs::rename(&partial, path);
            }
        }
        self.egui.handle_platform_output(&self.window, platform);
    }

    /// Writes the last presented frame as a binary PPM.
    ///
    /// PPM because it needs no dependency and no encoder, and because the only
    /// consumer is a person or a script checking that something was drawn.
    fn capture(&self, path: &str) -> Result<(), String> {
        let Some(texture) = &self.capture else {
            return Err(String::from(
                "this surface cannot be read back: it does not support COPY_SRC",
            ));
        };
        let (width, height) = (self.stage.config().width, self.stage.config().height);
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self
            .stage
            .gpu
            .device
            .create_buffer(&wgpu::BufferDescriptor {
                label: Some("capture"),
                size: u64::from(row * height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
        let mut encoder = self
            .stage
            .gpu
            .device
            .create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.stage.gpu.queue.submit([encoder.finish()]);

        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        let _ = self
            .stage
            .gpu
            .device
            .poll(wgpu::PollType::wait_indefinitely());
        let data = slice.get_mapped_range().map_err(|e| e.to_string())?;

        let bgra = matches!(
            self.stage.config().format,
            wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
        for y in 0..height {
            let at = (y * row) as usize;
            for x in 0..width as usize {
                let p = &data[at + x * 4..at + x * 4 + 4];
                let rgb = if bgra {
                    [p[2], p[1], p[0]]
                } else {
                    [p[0], p[1], p[2]]
                };
                out.extend_from_slice(&rgb);
            }
        }
        drop(data);
        buffer.unmap();
        std::fs::write(path, out).map_err(|e| e.to_string())
    }
}

/// `None` where the surface cannot be copied from, or nobody asked for it.
fn capture_texture<K: GeometryKernel + Default + 'static>(
    stage: &Stage<K>,
) -> Option<wgpu::Texture> {
    let config = stage.config();
    if !config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
        return None;
    }
    Some(stage.gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture"),
        size: wgpu::Extent3d {
            width: config.width,
            height: config.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: config.format,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    }))
}
