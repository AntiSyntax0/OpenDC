//! The windowed game loop.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use opendc_render::iso::Camera;
use opendc_render::{Atlas, SpriteRenderer, wgpu};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::art::Sprites;
use crate::cli::Options;
use crate::clock::Clock;
use crate::daylight;
use crate::demo::Lot;
use crate::scene::{self, MAP, View, WallMode};

/// How often blinking lights are redrawn.
const ANIMATION_STEP: Duration = Duration::from_millis(100);
/// Keyboard panning speed in logical pixels per second.
const PAN_SPEED: f32 = 600.0;
/// Trackpad scroll distance, in logical pixels, for one zoom step.
const SCROLL_PER_STEP: f64 = 40.0;

struct Graphics {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: SpriteRenderer,
    sprites: Sprites,
}

impl Graphics {
    fn new(
        event_loop: &ActiveEventLoop,
        window: Arc<Window>,
        atlas: Atlas,
        sprites: Sprites,
    ) -> Result<Self> {
        let display = Box::new(event_loop.owned_display_handle());
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(display),
        );
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no graphics adapter can draw to this window")?;
        let info = adapter.get_info();
        log::info!("rendering on {} ({:?})", info.name, info.backend);
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .context("could not open the graphics device")?;

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("the window surface is not supported")?;
        // An sRGB target would brighten the palette.
        let linear = config.format.remove_srgb_suffix();
        if surface.get_capabilities(&adapter).formats.contains(&linear) {
            config.format = linear;
        }
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        let renderer = SpriteRenderer::new(&device, &queue, config.format, atlas);
        Ok(Self {
            window,
            surface,
            config,
            device,
            queue,
            renderer,
            sprites,
        })
    }

    fn viewport(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Draws a frame. Returns false if it was skipped.
    fn draw(&mut self, lot: &Lot, camera: &Camera, view: View) -> Result<bool> {
        use wgpu::CurrentSurfaceTexture as Current;
        let (surface_texture, reconfigure) = match self.surface.get_current_texture() {
            Current::Success(texture) => (texture, false),
            Current::Suboptimal(texture) => (texture, true),
            Current::Occluded => return Ok(false),
            Current::Timeout => {
                self.window.request_redraw();
                return Ok(false);
            }
            Current::Outdated | Current::Lost => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(false);
            }
            Current::Validation => anyhow::bail!("the window surface failed validation"),
        };
        let target = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let frame = scene::build_frame(&self.sprites, lot, camera, self.viewport(), view);
        self.renderer
            .render(&self.device, &self.queue, &target, self.viewport(), &frame);
        self.window.pre_present_notify();
        self.queue.present(surface_texture);
        if reconfigure {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(true)
    }
}

struct App {
    options: Options,
    graphics: Option<Graphics>,
    camera: Camera,
    cursor: Option<PhysicalPosition<f64>>,
    dragging: bool,
    held: HashSet<KeyCode>,
    last_pan: Option<Instant>,
    scroll: f64,
    title: String,
    /// Taken when the window is created.
    art: Option<(Atlas, Sprites)>,
    lot: Lot,
    clock: Clock,
    walls: WallMode,
    day_night: bool,
    started: Instant,
    next_animation: Instant,
    frames: u32,
    error: Option<anyhow::Error>,
}

impl App {
    fn hover(&self) -> Option<(i32, i32)> {
        let graphics = self.graphics.as_ref()?;
        let cursor = self.cursor?;
        self.camera
            .tile_at(MAP, graphics.viewport(), (cursor.x as f32, cursor.y as f32))
    }

    fn redraw_soon(&self) {
        if let Some(graphics) = &self.graphics {
            graphics.window.request_redraw();
        }
    }

    /// Until the in-game UI exists, the title bar shows the view state.
    fn update_title(&mut self) {
        let tile = self
            .hover()
            .map_or_else(String::new, |(x, y)| format!(" | tile {x},{y}"));
        let title = format!(
            "OpenDC {} | {} | zoom {}x | rotation {} | walls {}{tile}",
            env!("CARGO_PKG_VERSION"),
            self.clock.label(),
            self.camera.zoom,
            u32::from(self.camera.rotation.quarter_turns()) * 90,
            self.walls.name(),
        );
        if title != self.title {
            if let Some(graphics) = &self.graphics {
                graphics.window.set_title(&title);
            }
            self.title = title;
        }
    }

    fn zoom_by(&mut self, steps: i32) {
        let Some(graphics) = &self.graphics else {
            return;
        };
        let viewport = graphics.viewport();
        let anchor = self.cursor.map_or_else(
            || (viewport.0 as f32 / 2.0, viewport.1 as f32 / 2.0),
            |c| (c.x as f32, c.y as f32),
        );
        let zoom = self.camera.zoom.saturating_add_signed(steps);
        self.camera.zoom_at(MAP, viewport, anchor, zoom);
        self.redraw_soon();
    }

    fn pan_from_keys(&mut self) {
        let held = |keys: [KeyCode; 2]| keys.iter().any(|k| self.held.contains(k));
        let axis = |negative, positive| f32::from(held(positive)) - f32::from(held(negative));
        let x = axis(
            [KeyCode::KeyA, KeyCode::ArrowLeft],
            [KeyCode::KeyD, KeyCode::ArrowRight],
        );
        let y = axis(
            [KeyCode::KeyW, KeyCode::ArrowUp],
            [KeyCode::KeyS, KeyCode::ArrowDown],
        );
        if x == 0.0 && y == 0.0 {
            self.last_pan = None;
            return;
        }
        let now = Instant::now();
        // The cap avoids a jump after the window stalls.
        let elapsed = self
            .last_pan
            .map_or(0.0, |then| (now - then).as_secs_f32().min(0.1));
        self.last_pan = Some(now);
        let scale = self
            .graphics
            .as_ref()
            .map_or(1.0, |g| g.window.scale_factor() as f32);
        let distance = PAN_SPEED * scale * elapsed;
        // Moving the view one way drags the map the other.
        self.camera.drag(MAP, (-x * distance, -y * distance));
        self.redraw_soon();
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, code: KeyCode, repeat: bool) {
        if repeat {
            return;
        }
        match code {
            KeyCode::KeyQ => self.camera.rotation = self.camera.rotation.counter_clockwise(),
            KeyCode::KeyE => self.camera.rotation = self.camera.rotation.clockwise(),
            KeyCode::Equal | KeyCode::NumpadAdd => self.zoom_by(1),
            KeyCode::Minus | KeyCode::NumpadSubtract => self.zoom_by(-1),
            KeyCode::KeyC => self.walls = self.walls.next(),
            KeyCode::KeyN => self.day_night = !self.day_night,
            KeyCode::Home => {
                self.camera = scene::default_camera(self.camera.zoom);
            }
            KeyCode::Escape => event_loop.exit(),
            _ => {}
        }
        self.redraw_soon();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.graphics.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("OpenDC")
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_min_inner_size(LogicalSize::new(640.0, 400.0));
        let result = event_loop
            .create_window(attributes)
            .context("could not create a window")
            .and_then(|window| {
                let (atlas, sprites) = self.art.take().context("the art was already used")?;
                Graphics::new(event_loop, Arc::new(window), atlas, sprites)
            });
        match result {
            Ok(graphics) => {
                // Match the display density, so art is not tiny on Retina screens.
                self.camera.zoom = self.options.zoom.unwrap_or_else(|| {
                    let scale = graphics.window.scale_factor().round() as u32;
                    (scale.max(1) * 2).min(Camera::MAX_ZOOM)
                });
                graphics.window.request_redraw();
                self.graphics = Some(graphics);
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(graphics) = &mut self.graphics {
                    graphics.resize(size);
                    graphics.window.request_redraw();
                }
            }
            WindowEvent::Occluded(false) => self.redraw_soon(),
            WindowEvent::CursorMoved { position, .. } => {
                if let (true, Some(previous)) = (self.dragging, self.cursor) {
                    let delta = (
                        (position.x - previous.x) as f32,
                        (position.y - previous.y) as f32,
                    );
                    self.camera.drag(MAP, delta);
                }
                self.cursor = Some(position);
                self.redraw_soon();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.dragging = false;
                self.redraw_soon();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if matches!(button, MouseButton::Right | MouseButton::Middle) {
                    self.dragging = state == ElementState::Pressed;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => {
                        let scale = self
                            .graphics
                            .as_ref()
                            .map_or(1.0, |g| g.window.scale_factor());
                        p.y / (SCROLL_PER_STEP * scale)
                    }
                };
                self.scroll += steps;
                let whole = self.scroll.trunc();
                if whole != 0.0 {
                    self.scroll -= whole;
                    self.zoom_by(whole as i32);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if event.state == ElementState::Pressed {
                        self.held.insert(code);
                        self.key(event_loop, code, event.repeat);
                    } else {
                        self.held.remove(&code);
                    }
                }
            }
            // Key releases are not delivered to unfocused windows.
            WindowEvent::Focused(false) => {
                self.held.clear();
                self.dragging = false;
            }
            WindowEvent::RedrawRequested => {
                self.update_title();
                let view = View {
                    walls: self.walls,
                    light: if self.day_night {
                        daylight::at(self.clock.minute_of_day())
                    } else {
                        daylight::NOON
                    },
                    animation_ms: self.started.elapsed().as_millis() as u64,
                    hover: self.hover(),
                };
                let Some(graphics) = &mut self.graphics else {
                    return;
                };
                match graphics.draw(&self.lot, &self.camera, view) {
                    Ok(true) => {
                        self.frames += 1;
                        if let Some(limit) = self.options.exit_after {
                            if self.frames >= limit {
                                log::info!("drew {} frames; exiting", self.frames);
                                event_loop.exit();
                            } else {
                                graphics.window.request_redraw();
                            }
                        }
                    }
                    Ok(false) => {}
                    Err(error) => {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.pan_from_keys();
        let now = Instant::now();
        if now >= self.next_animation {
            self.clock.advance(now);
            self.next_animation = now + ANIMATION_STEP;
            self.redraw_soon();
        }
        // Sleep until the lights next change, unless a key is moving the view.
        event_loop.set_control_flow(if self.last_pan.is_some() {
            ControlFlow::Poll
        } else {
            ControlFlow::WaitUntil(self.next_animation)
        });
    }
}

pub fn run(options: Options) -> Result<()> {
    let (registry, atlas, sprites) = crate::load_art()?;
    let clock = Clock::new(&registry, options.time.unwrap_or(8 * 60))?;
    let event_loop = EventLoop::new().context("could not start the window system")?;
    let mut camera = scene::default_camera(options.zoom.unwrap_or(2));
    camera.rotation = options.rotation;
    let mut app = App {
        art: Some((atlas, sprites)),
        lot: Lot::new(),
        clock,
        walls: options.walls,
        day_night: options.day_night,
        started: Instant::now(),
        next_animation: Instant::now(),
        options,
        graphics: None,
        camera,
        cursor: None,
        dragging: false,
        held: HashSet::new(),
        last_pan: None,
        scroll: 0.0,
        title: String::new(),
        frames: 0,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}
