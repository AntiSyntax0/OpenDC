//! The windowed game loop.

mod blueprints;
mod prefs;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use opendc_data::{Id, Registry};
use opendc_render::iso::Camera;
use opendc_render::{Atlas, Frame, SpriteRenderer, wgpu};
use opendc_sim::plant::{Facing, Kind, Place};
use opendc_sim::{Command, CommandError, SaveHeader, decode, encode};
use opendc_ui::{Event, Ui};
use web_time::Instant;
use winit::application::ApplicationHandler;
#[cfg(not(target_arch = "wasm32"))]
use winit::dpi::LogicalSize;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::KeyEvent;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{
    ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle,
};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::art::{Interface, Sprites};
use crate::audio;
use crate::cli::Options;
use crate::clock::{Clock, Speed};
use crate::daylight;
use crate::hud::Setup;
use crate::hud::{self, Action, Hud, Info, Screen, World};
use crate::keys::{Binding, KeyAction, Mods};
use crate::library::Library;
use crate::locale;
use crate::planmode::{self, Planner};
use crate::saves;
use crate::scene::{self, View, WallMode};
use crate::scripting::Scripts;
use crate::settings::TurnWith;
use crate::site_life::{self, Look};
use crate::tools::{self, Drag, Preview, Tool};
use opendc_audio::Sfx;
use opendc_data::ModScripts;

/// How often blinking lights are redrawn.
const ANIMATION_STEP: Duration = Duration::from_millis(100);
/// The same while crews are moving about.
const CREW_STEP: Duration = Duration::from_millis(33);
/// How long a paused game is left alone before it draws fewer frames.
const REST_AFTER: Duration = Duration::from_secs(2);
/// Keyboard panning speed in logical pixels per second.
const PAN_SPEED: f32 = 600.0;
/// How long the reason for a refusal stays on show.
const REFUSAL_SHOWS: Duration = Duration::from_secs(4);
/// How often a game in play saves itself.
/// Trackpad scroll distance, in logical pixels, for one zoom step. Browsers
/// report a notch of a mouse wheel as about 100 pixels.
const SCROLL_PER_STEP: f64 = if cfg!(target_arch = "wasm32") {
    100.0
} else {
    40.0
};

/// The picture of the window, for systems that show one.
fn window_icon() -> Option<winit::window::Icon> {
    let bytes = include_bytes!("../../../packaging/art/icon-64.png");
    let picture = opendc_data::Picture::decode(bytes).ok()?;
    let (width, height) = (picture.width(), picture.height());
    winit::window::Icon::from_rgba(picture.rgba().to_vec(), width, height).ok()
}

/// The first layout of saves that has cooling.
const FIRST_WITH_COOLING: u16 = 18;
/// The first layout whose gear all wants looking after.
const FIRST_WITH_UPKEEP: u16 = 22;
/// The first layout in which a computer room unit cools its whole room, and
/// open frames let hot air round.
const FIRST_WITH_DUCTS: u16 = 23;

fn present_mode(vsync: bool) -> wgpu::PresentMode {
    if vsync {
        wgpu::PresentMode::AutoVsync
    } else {
        wgpu::PresentMode::AutoNoVsync
    }
}

struct Graphics {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: SpriteRenderer,
    /// The graphics card, as it names itself.
    adapter: String,
}

impl Graphics {
    /// A browser answers the requests made here later, so nothing may wait
    /// for them by blocking.
    async fn new(
        display: OwnedDisplayHandle,
        window: Arc<Window>,
        atlas: Atlas,
        vsync: bool,
    ) -> Result<Self> {
        let descriptor =
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display));
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .context("no graphics adapter can draw to this window")?;
        let info = adapter.get_info();
        log::info!("rendering on {} ({:?})", info.name, info.backend);
        let mut wanted = wgpu::DeviceDescriptor::default();
        if cfg!(target_arch = "wasm32") {
            // WebGL 2 offers less than the usual minimum.
            wanted.required_limits =
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        }
        let (device, queue) = adapter
            .request_device(&wanted)
            .await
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
        config.present_mode = present_mode(vsync);
        surface.configure(&device, &config);

        let renderer = SpriteRenderer::new(&device, &queue, config.format, atlas);
        Ok(Self {
            window,
            surface,
            config,
            device,
            queue,
            renderer,
            adapter: info.name.clone(),
        })
    }

    fn viewport(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    fn set_vsync(&mut self, on: bool) {
        let mode = present_mode(on);
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    /// Draws a frame. Returns false if it was skipped.
    fn draw(&mut self, frame: &Frame) -> Result<bool> {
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
        self.renderer
            .render(&self.device, &self.queue, &target, self.viewport(), frame);
        self.window.pre_present_notify();
        self.queue.present(surface_texture);
        if reconfigure {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(true)
    }
}

/// What opening the graphics came to. A browser delivers it as an event.
type Opened = Result<Graphics>;

/// The color of the box pulled over racks to pick them.
const PICK_BOX_MARK: [u8; 4] = [80, 210, 255, 255];

/// The tiles in the box between two points of the floor, as far as a box is
/// worth showing.
/// The tiles of the site in the box between two.
fn area_tiles(
    campus: &opendc_sim::campus::Campus,
    from: (i32, i32),
    to: (i32, i32),
) -> Vec<(i32, i32)> {
    let span = |a: i32, b: i32, most: i32| a.min(b).max(0)..=a.max(b).min(most - 1);
    let across = span(from.0, to.0, campus.width());
    span(from.1, to.1, campus.height())
        .flat_map(|y| across.clone().map(move |x| (x, y)))
        .collect()
}

fn box_tiles(from: (f32, f32), to: (f32, f32)) -> impl Iterator<Item = (i32, i32)> {
    let span = |a: f32, b: f32| {
        let (low, high) = (a.min(b).floor() as i32, a.max(b).floor() as i32);
        low..=high.min(low + 63)
    };
    let across = span(from.0, to.0);
    span(from.1, to.1).flat_map(move |y| across.clone().map(move |x| (x, y)))
}

struct App {
    options: Options,
    /// Only the browser needs it, to hand over the graphics.
    #[cfg_attr(not(target_arch = "wasm32"), expect(dead_code))]
    proxy: EventLoopProxy<Opened>,
    /// Whether the windows asked for at the start are still to be opened,
    /// which waits until the screen has a size.
    starting: bool,
    graphics: Option<Graphics>,
    camera: Camera,
    cursor: Option<PhysicalPosition<f64>>,
    dragging: bool,
    held: HashSet<KeyCode>,
    /// Whether the window is the one in use.
    focused: bool,
    last_pan: Option<Instant>,
    /// Wheel movement not yet amounting to a whole step.
    scroll: f64,
    /// Taken when the window is created.
    atlas: Option<Atlas>,
    sprites: Sprites,
    interface: Interface,
    ui: Ui,
    hud: Hud,
    prefs: prefs::Prefs,
    countries: locale::Countries,
    /// The scripts of the mods that are loaded.
    scripts: Vec<ModScripts>,
    library: Library,
    blueprints: crate::blueprints::Blueprints,
    /// A blueprint on the workbench, which the map shows instead of the site.
    bench: Option<blueprints::Bench>,
    updates: prefs::Updates,
    modifiers: ModifiersState,
    /// Where a box for picking racks was started on the map.
    pick_drag: Option<(f32, f32)>,
    registry: Registry,
    /// The content as the interface shows it, in the player's language.
    shown: Registry,
    /// Music and effects.
    sound: audio::Desk,
    /// Whether an order has been heard since the interface was last used, in
    /// which case its button's click is not.
    ordered: bool,
    clock: Clock,
    planner: Planner,
    /// The plan that the tool in hand was picked up under.
    planned: Option<u32>,
    /// How many commands have been carried out, so that the planned site can
    /// be worked out again.
    changes: u64,
    /// Whether there is a game worth saving: one the player began or loaded.
    playing: bool,
    /// The menu that is up over everything, if one is.
    menu: Option<hud::Menu>,
    /// The save that Continue Game opens.
    continue_file: Option<String>,
    last_autosave: Instant,
    /// The newest news seen, to tell what is new.
    last_news: Option<Option<opendc_sim::business::News>>,
    notice: Option<(String, bool, Instant)>,
    tool: Option<Tool>,
    /// Whether the tool takes away instead of building.
    remove: bool,
    /// How the next rack is to be turned, kept from one to the next.
    facing: Facing,
    /// Whether shelving and furniture in hand runs along y. It starts along x.
    shelf_along_y: bool,
    /// Where in the world the button went down with a tool.
    drag: Option<(f32, f32)>,
    refused: Option<(CommandError, Instant)>,
    walls: WallMode,
    day_night: bool,
    /// Whether the floor is colored by temperature.
    heat: bool,
    /// The interface is hidden, for a picture of the site.
    photo: bool,
    /// Trays are not drawn, to see what is under and beside them.
    hide_trays: bool,
    started: Instant,
    next_animation: Instant,
    /// Whether the last frame had crews that are on the move.
    crews_moving: bool,
    quitting: bool,
    frames: u32,
    /// When the last frame was drawn, and whether one is owed to the limit.
    last_draw: Instant,
    /// When the player last moved the pointer, clicked, scrolled or typed.
    last_input: Instant,
    /// Frames drawn in the second so far, and the count of the last.
    fps_frames: u16,
    fps_since: Instant,
    fps_shown: u16,
    error: Option<anyhow::Error>,
}

impl App {
    /// The point of the map under the pointer, in tiles, unless the interface
    /// is in the way.
    fn world_point(&self) -> Option<(f32, f32)> {
        let graphics = self.graphics.as_ref()?;
        let cursor = self.cursor?;
        if self.ui.owns_pointer() {
            return None;
        }
        let map = scene::map_size(self.site().campus());
        let at = (cursor.x as f32, cursor.y as f32);
        let (x, y) = self.camera.screen_to_world(map, graphics.viewport(), at);
        let on_map = map.contains((x.floor() as i32, y.floor() as i32));
        on_map.then_some((x, y))
    }

    /// What the tool would do if the button were released now.
    fn pending_command(&self) -> Option<Command> {
        let tool = self.tool.as_ref()?;
        let to = self.world_point()?;
        let drag = Drag {
            from: self.drag.unwrap_or(to),
            to,
        };
        let game = self.tried_on();
        tools::command(game, &self.registry, tool, self.remove, drag, self.turned())
    }

    /// The way a rack will face, when keys turn it.
    fn turned(&self) -> Option<Facing> {
        if matches!(self.tool, Some(Tool::Shelving(_))) {
            return Some(if self.shelf_along_y {
                Facing::PosY
            } else {
                Facing::PosX
            });
        }
        (self.prefs.kept.turn_with != TurnWith::Pointer).then_some(self.facing)
    }

    /// Turns the rack in hand, if this key does that. Returns whether it did.
    fn turn_key(&mut self, code: KeyCode) -> bool {
        // Shelving and furniture only run one way or the other, so the turning
        // key swaps them: R, or Q and E when those turn racks.
        if matches!(self.tool, Some(Tool::Shelving(_))) {
            let action = self.prefs.kept.keys.action_for_press(code, self.mods());
            let turns = match self.prefs.kept.turn_with {
                TurnWith::QAndE => {
                    matches!(action, Some(KeyAction::RotateLeft | KeyAction::RotateRight))
                }
                _ => matches!(action, Some(KeyAction::TurnRack)),
            };
            if turns {
                self.shelf_along_y = !self.shelf_along_y;
            }
            return turns;
        }
        if !matches!(
            self.tool,
            Some(
                Tool::Place { wall: false, .. } | Tool::Move { wall: false, .. } | Tool::Blueprint
            )
        ) {
            return false;
        }
        let clockwise = match (
            self.prefs.kept.turn_with,
            self.prefs.kept.keys.action_for_press(code, self.mods()),
        ) {
            (TurnWith::KeyR, Some(KeyAction::TurnRack)) => !self.modifiers.shift_key(),
            (TurnWith::QAndE, Some(KeyAction::RotateLeft)) => false,
            (TurnWith::QAndE, Some(KeyAction::RotateRight)) => true,
            _ => return false,
        };
        // Three quarter turns one way make one the other way.
        self.facing = if clockwise {
            self.facing.next()
        } else {
            self.facing.next().next().next()
        };
        true
    }

    fn preview(&self) -> Option<Preview> {
        let command = self.pending_command()?;
        let pointer = self.turned().is_none();
        Some(tools::preview(
            self.tried_on(),
            &self.registry,
            &command,
            pointer,
        ))
    }

    /// Whether what is asked for now is to be planned rather than done: in
    /// planning mode, and for a click with Shift held.
    fn planning(&self) -> bool {
        self.bench.is_none() && (self.planner.on || self.modifiers.shift_key())
    }

    /// Works the planned site out again, if it is on show or a tool is to be
    /// tried on it.
    fn refresh_plan(&mut self) {
        // Equipment that only a plan has cannot be held once nothing is
        // being planned.
        if !self.planning()
            && let Some(Tool::Place { gear, .. } | Tool::Move { gear, .. }) = self.tool
            && opendc_sim::planning::is_planned(gear)
        {
            self.drop_tool();
        }
        let game = self.clock.game();
        let plan = self.hud.current_plan(game);
        let trying = self.modifiers.shift_key() && self.tool.is_some();
        // What a tool holds in one plan means nothing in another.
        if self.planner.on && self.planned != plan {
            self.planned = plan;
            self.tool = None;
            self.drag = None;
        }
        self.planner.refresh(
            &self.registry,
            game,
            plan,
            self.planner.on || trying,
            self.changes,
        );
    }

    /// Does what the player asked for, or puts it in the plan in hand.
    fn order(&mut self, command: &Command) -> bool {
        if self.bench.is_some() {
            return self.bench_order(command);
        }
        if self.planning() && opendc_sim::planning::can_plan(command) {
            let plan = match self.hud.current_plan(self.clock.game()) {
                Some(plan) => plan,
                None => {
                    let new = self.hud.start_plan(self.clock.game());
                    let number = self.clock.game().next_plan();
                    if !self.issue(&new) {
                        return false;
                    }
                    number
                }
            };
            let edit = Box::new(command.clone());
            let done = self.issue(&Command::PlanEdit { plan, edit });
            self.refresh_plan();
            return done;
        }
        if self.planner.on && !planmode::passes(command) {
            self.refuse(CommandError::NotInPlans);
            return false;
        }
        let done = self.issue(command);
        self.refresh_plan();
        done
    }

    fn refuse(&mut self, error: CommandError) {
        self.sound.effect(Sfx::Refused);
        self.ordered = true;
        self.refused = Some((error, Instant::now()));
    }

    /// Goes into planning mode, which stops the clock, or leaves it.
    fn toggle_planning(&mut self) {
        self.cancel_tool();
        // The workbench is nothing but a drawing already.
        if self.bench.is_some() {
            return;
        }
        if self.planner.on {
            self.planner.on = false;
            self.ui.close(Screen::Plans.id());
        } else {
            self.clock
                .set_speed(&self.registry, Speed::Paused, Instant::now());
            if self.hud.current_plan(self.clock.game()).is_none() {
                let new = self.hud.start_plan(self.clock.game());
                if !self.issue(&new) {
                    return;
                }
            }
            self.planner.on = true;
            self.planned = self.hud.current_plan(self.clock.game());
            Screen::Plans.open(&mut self.ui);
        }
        self.refresh_plan();
    }

    /// Where on the screen each named room is labeled, in interface pixels.
    fn room_tags(&self) -> Vec<crate::hud::RoomTag> {
        let Some(viewport) = self.graphics.as_ref().map(Graphics::viewport) else {
            return Vec::new();
        };
        if self.prefs.kept.room_names == crate::settings::RoomNames::Off || self.bench.is_some() {
            return Vec::new();
        }
        let game = self.clock.game();
        crate::hud::room_tags_of(&self.shown, game, &self.camera, viewport, self.ui_scale())
    }

    /// Where on the screen each plan is labeled, in interface pixels.
    fn plan_tags(&self) -> Vec<(u32, (i32, i32))> {
        let Some(viewport) = self.graphics.as_ref().map(Graphics::viewport) else {
            return Vec::new();
        };
        let game = self.clock.game();
        game.plans()
            .filter(|_| self.bench.is_none())
            .filter_map(|(id, plan)| {
                let tile = planmode::overlay(&self.registry, game, plan).anchor()?;
                let map = scene::map_size(game.campus());
                let at = scene::screen_point(&self.camera, map, viewport, tile);
                let scale = self.ui_scale();
                Some((id, ((at.0 / scale) as i32, (at.1 / scale) as i32)))
            })
            .collect()
    }

    fn issue(&mut self, command: &Command) -> bool {
        let designs = matches!(
            command,
            Command::SaveDesign { .. } | Command::DeleteDesign { .. }
        );
        let before = designs.then(|| self.clock.game().shop().designs().to_vec());
        let cost = self.clock.game().quote(&self.registry, command).cost;
        match self.clock.apply(&self.registry, command) {
            Ok(()) => {
                self.changes += 1;
                if let Some(sound) = audio::command_sound(command, cost) {
                    self.sound.effect(sound);
                    self.ordered = true;
                }
                // What a command changes has had its sound.
                self.listen(false);
                if let Some(before) = before {
                    let written = self
                        .library
                        .follow(&before, self.clock.game().shop().designs());
                    self.designs_written(written);
                }
                self.playing = true;
                self.refused = None;
                true
            }
            Err(error) => {
                self.refuse(error);
                false
            }
        }
    }

    /// Sounds whatever has happened in the game since it was last listened
    /// to. `time_ran` is for what happened by itself.
    fn listen(&mut self, time_ran: bool) {
        if !self.playing {
            return;
        }
        let now = Instant::now();
        for sound in self.sound.watch.hear(self.clock.game(), time_ran, now) {
            self.sound.effect(sound);
        }
    }

    /// The button came up after going down on the world with a tool.
    fn finish_drag(&mut self) {
        let command = self.pending_command();
        self.drag = None;
        if let Some(command) = command
            && self.order(&command)
        {
            if matches!(
                command,
                Command::OrderHookup { .. }
                    | Command::MoveHookup { .. }
                    | Command::Move { .. }
                    | Command::SetLobby { .. }
            ) {
                // A connection is ordered once, and a thing moved once.
                self.tool = None;
            }
            if let Some(Tool::Place { gear, wall }) = self.tool {
                // Carry on with the next rack or panel in the store. Other
                // things are placed one at a time.
                let game = self.tried_on();
                let carries_on = game
                    .plant()
                    .item(gear)
                    .is_some_and(|g| matches!(g.kind, Kind::Rack(_) | Kind::Panel(_)));
                self.tool = carries_on
                    .then(|| tools::next_to_place(game, wall))
                    .flatten();
            }
        }
        self.redraw_soon();
    }

    /// A press on the world: with a tool it starts a drag, and without one it
    /// looks at what is there. Returns whether that opened a window, which must
    /// not then take the same press.
    fn press_world(&mut self) -> bool {
        let Some(at) = self.world_point() else {
            return false;
        };
        let mut opened = false;
        match self.tool {
            None if self.picking() => self.pick_drag = Some(at),
            Some(Tool::PickRacks | Tool::SelectArea) => self.pick_drag = Some(at),
            Some(Tool::Blueprint) => {
                self.aim_blueprint(at);
                // The window that opens must not take the same press.
                opened = true;
            }
            Some(Tool::Via) => {
                self.hud
                    .toggle_via((at.0.floor() as i32, at.1.floor() as i32));
            }
            Some(_) => self.drag = Some(at),
            None => {
                let down = self.down_the_screen();
                let (game, real) = blueprints::games(&self.bench, &self.planner, &self.clock);
                let world = World {
                    registry: &self.shown,
                    game,
                    real,
                };
                // Trays not drawn (hidden, or on the workbench) cannot be clicked.
                self.hud.trays_hidden = self.bench.is_some() || self.hide_trays;
                for action in self.hud.world_click(&world, at, down) {
                    opened |= matches!(action, Action::Open(_));
                    self.apply(action);
                }
            }
        }
        opened
    }

    /// The modifier keys held, for keyboard actions. Cmd on a Mac counts as
    /// Ctrl.
    fn mods(&self) -> Mods {
        Mods::new(
            self.modifiers.control_key() || self.modifiers.super_key(),
            self.modifiers.shift_key(),
            self.modifiers.alt_key(),
        )
    }

    /// Whether the key for picking several things is held: Ctrl, or Cmd on
    /// a Mac.
    fn picking(&self) -> bool {
        self.modifiers.control_key() || self.modifiers.super_key()
    }

    /// Picks the rack that was clicked, or every rack in the box pulled.
    fn finish_picking(&mut self, from: (f32, f32)) {
        let Some(to) = self.world_point() else {
            return;
        };
        let (game, real) = blueprints::games(&self.bench, &self.planner, &self.clock);
        let world = World {
            registry: &self.shown,
            game,
            real,
        };
        let tile = |p: (f32, f32)| (p.0.floor() as i32, p.1.floor() as i32);
        if self.tool == Some(Tool::SelectArea) {
            let boxed = area_tiles(world.game.campus(), tile(from), tile(to));
            let more = self.picking();
            self.hud.pick_area(tile(from), &boxed, more);
            self.redraw_soon();
            return;
        }
        let racks: Vec<u32> = if tile(from) == tile(to) {
            // A click, which may be on the part of a rack above its tile.
            let down = self.down_the_screen();
            Hud::rack_at(&world, to, down).into_iter().collect()
        } else {
            box_tiles(from, to)
                .flat_map(|t| game.plant().standing_at(t))
                .filter(|(_, g)| matches!(g.kind, opendc_sim::plant::Kind::Rack(_)))
                .map(|(id, _)| id)
                .collect()
        };
        if self.tool == Some(Tool::PickRacks) {
            self.hud.pick_blueprint_racks(&racks);
            return;
        }
        for action in self.hud.pick_racks(&world, &racks) {
            self.apply(action);
        }
    }

    /// One art pixel down the screen, in tiles across the map.
    fn down_the_screen(&self) -> (f32, f32) {
        let map = scene::map_size(self.site().campus());
        let origin = map.unrotate(self.camera.rotation, (0.0, 0.0));
        let step = map.unrotate(self.camera.rotation, (1.0 / 32.0, 1.0 / 32.0));
        (step.0 - origin.0, step.1 - origin.1)
    }

    /// Puts down the tool for choosing a cable's way, and goes back to the
    /// rack where it was being planned.
    fn finish_via(&mut self) {
        if self.tool == Some(Tool::Via) {
            self.drop_tool();
            Screen::Rack.open(&mut self.ui);
        }
    }

    fn drop_tool(&mut self) {
        self.tool = None;
        self.drag = None;
        self.refused = None;
    }

    /// Closing the build window puts its tools away.
    fn after_windows_change(&mut self, build_was_open: bool) {
        if build_was_open
            && !self.ui.is_open(Screen::Build.id())
            && self.tool.as_ref().is_some_and(Tool::is_construction)
        {
            self.drop_tool();
        }
    }

    fn new_game(
        &mut self,
        (start, region, place): (&Id, &Id, Option<Id>),
        setup: Setup,
        names: &(String, String),
    ) -> bool {
        let minute = self.options.time.unwrap_or(8 * 60);
        match Clock::named(&self.registry, start, region, place, setup, minute, names) {
            Ok(clock) => {
                // The next new game gets new suggestions and a new seed.
                self.hud.naming = Default::default();
                self.close_bench();
                self.clock = clock;
                self.last_news = None;
                let camera = scene::default_camera(self.clock.game().campus(), self.camera.zoom);
                self.camera = camera;
                self.drop_tool();
                self.planner.forget();
                self.hud.forget_game();
                self.sound.watch.forget();
                self.share_designs();
                self.start_scripts();
                self.ui.close(Screen::NewGame.id());
                self.playing = true;
                self.menu = None;
                if self.prefs.kept.pause_on_join {
                    self.clock
                        .set_speed(&self.registry, Speed::Paused, Instant::now());
                }
                self.last_autosave = Instant::now();
                true
            }
            // The mods have been checked, so this is a bug worth reporting.
            Err(error) => {
                log::error!("{error:#}");
                false
            }
        }
    }

    /// Starts the mods' scripts for a game that has just been begun or
    /// loaded.
    fn start_scripts(&mut self) {
        let scripts = Scripts::new(&self.scripts);
        self.clock.use_scripts(&self.registry, scripts);
        self.hear_scripts();
    }

    fn hear_scripts(&mut self) {
        for said in self.clock.take_said() {
            let (text, failed) = self.hud.script_said(said);
            self.notify((text, failed));
        }
    }

    /// Closes the game and starts it again, to load other mods. Quitting
    /// saves the game in play.
    #[cfg(not(target_arch = "wasm32"))]
    fn restart(&mut self) {
        match restart_program() {
            Ok(program) => {
                self.updates.restart = Some(program);
                self.quitting = true;
            }
            Err(error) => {
                log::warn!("cannot start the game again: {error}");
                let text = self.hud.text("ui.mods.cannot_restart", "");
                self.notify((text, true));
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn restart(&mut self) {}

    /// Gives a game that has just been begun or loaded the shared designs.
    fn share_designs(&mut self) {
        let (commands, written) = self.library.adopt(self.clock.game().shop().designs());
        for command in commands {
            // One that this game has no room for stays in the library.
            if let Err(error) = self.clock.apply(&self.registry, &command) {
                log::warn!("a shared design was left out: {error:?}");
            }
        }
        self.designs_written(written);
    }

    fn designs_written(&mut self, written: std::io::Result<()>) {
        if let Err(error) = written {
            log::warn!("could not keep the server designs: {error}");
            let text = self.hud.text("ui.servers.not_shared", "");
            self.notify((text, true));
        }
    }

    /// Writes the game to a slot, and says how it went in the saves window.
    fn save(&mut self, name: &str) {
        let mods = self.hud.mods_in_play();
        let header = SaveHeader::of(&self.registry, mods, self.clock.game(), name, saves::now());
        let bytes = encode(&header, self.clock.game());
        let place = saves::place();
        let done = saves::write(&place.folder, &saves::file_name(name), &bytes);
        self.hud.show_saves(saves::list(&place.folder), &place);
        let said = self.hud.saved(name, done.err().map(|e| e.to_string()));
        self.notify(said);
    }

    /// Says something on the status bar for a few seconds.
    fn notify(&mut self, (text, failed): (String, bool)) {
        self.notice = Some((text, failed, Instant::now()));
        self.redraw_soon();
    }

    fn load(&mut self, file: &str) {
        let folder = saves::folder();
        let read = saves::read(&folder, file)
            .map_err(|e| (None, e.to_string()))
            .and_then(|bytes| {
                decode(&self.registry, &bytes).map_err(|e| {
                    let text = e.to_string();
                    (Some(e), text)
                })
            });
        match read {
            Ok(loaded) => {
                self.close_bench();
                self.clock = Clock::resume(loaded.game);
                self.last_news = None;
                let camera = scene::default_camera(self.clock.game().campus(), self.camera.zoom);
                self.camera = camera;
                self.drop_tool();
                self.planner.forget();
                self.hud.forget_game();
                self.sound.watch.forget();
                self.share_designs();
                self.ui.close(Screen::NewGame.id());
                self.ui.close(Screen::Saves.id());
                self.playing = true;
                self.menu = None;
                self.last_autosave = Instant::now();
                let said = self.hud.loaded(&loaded.header.name, loaded.other_content);
                self.notify(said);
                self.start_scripts();
                if loaded.version < FIRST_WITH_COOLING {
                    self.meet_cooling();
                } else if loaded.version < FIRST_WITH_DUCTS {
                    self.meet_changes(loaded.version);
                }
            }
            Err((error, text)) => {
                log::warn!("could not load {file}: {text}");
                let said = self.hud.load_failed(error, &text);
                self.notify(said);
            }
        }
    }

    /// A company saved before there was cooling opens paused, and is told
    /// what has come for it.
    fn meet_cooling(&mut self) {
        self.clock
            .set_speed(&self.registry, Speed::Paused, Instant::now());
        self.hud.cooling.arrived = hud::cooling::arrived_unit(&self.shown, self.clock.game());
        Screen::Cooling.open(&mut self.ui);
    }

    /// A company saved before cooling equipment wore, or before air got about
    /// as it does now, opens paused and is told what is new.
    fn meet_changes(&mut self, version: u16) {
        self.clock
            .set_speed(&self.registry, Speed::Paused, Instant::now());
        self.hud.cooling.new_upkeep = version < FIRST_WITH_UPKEEP;
        self.hud.cooling.new_airflow = true;
        Screen::Cooling.open(&mut self.ui);
    }

    /// Takes back the last thing done.
    pub fn undo(&mut self) {
        if self.bench.is_some() {
            return;
        }
        let said = if self.clock.undo(&self.registry) {
            self.changes += 1;
            self.refresh_plan();
            self.sound.effect(Sfx::Click);
            self.hud.say("ui.undo.done")
        } else {
            self.hud.say("ui.undo.none")
        };
        self.notify(said);
    }

    /// Does again what was taken back.
    pub fn redo(&mut self) {
        if self.bench.is_some() {
            return;
        }
        let said = if self.clock.redo(&self.registry) {
            self.changes += 1;
            self.refresh_plan();
            self.sound.effect(Sfx::Click);
            self.hud.say("ui.undo.redone")
        } else {
            self.hud.say("ui.undo.nothing_again")
        };
        self.notify(said);
    }

    /// Pauses or slows the clock when bad news arrives, if asked to.
    fn check_alerts(&mut self) {
        let business = self.clock.game().business();
        let last = business.news().next_back().cloned();
        // The first look, after a start or a load, only takes note.
        let Some(seen) = self.last_news.replace(last.clone()) else {
            return;
        };
        if last == seen {
            return;
        }
        let mut bad = false;
        for item in business.news().rev() {
            if Some(item) == seen.as_ref() {
                break;
            }
            bad |= crate::options::is_alert(&item.event);
        }
        use crate::options::Alerts;
        let to = match self.prefs.kept.alerts {
            Alerts::Pause if bad => Speed::Paused,
            Alerts::Slow if bad && matches!(self.clock.speed(), Speed::Fast | Speed::Fastest) => {
                Speed::Normal
            }
            _ => return,
        };
        if self.clock.speed() != to {
            self.clock.set_speed(&self.registry, to, Instant::now());
        }
    }

    /// Saves by itself, keeping the last few such saves.
    fn autosave(&mut self) {
        self.last_autosave = Instant::now();
        let settings = self.prefs.kept.autosave;
        if !self.playing || self.options.demo || !settings.on {
            return;
        }
        let minute = self.clock.minute_of_day();
        let name = format!(
            "{} {} {:02}.{:02}",
            saves::AUTOSAVE,
            self.clock.game().date(),
            minute / 60,
            minute % 60
        );
        self.save(&name);
        saves::prune_autosaves(&saves::folder(), usize::from(settings.keep));
        let place = saves::place();
        self.hud.show_saves(saves::list(&place.folder), &place);
    }

    /// The last save as the player leaves, kept under one name.
    fn autosave_on_exit(&mut self) {
        if self.playing && !self.options.demo && self.prefs.kept.autosave.on_exit {
            self.save(saves::AUTOSAVE);
        }
    }

    /// Looks at the save folder again.
    fn look_for_saves(&mut self) {
        let place = saves::place();
        let slots = saves::list(&place.folder);
        // The newest save that can be opened.
        self.continue_file = slots
            .iter()
            .find(|slot| slot.header.is_ok())
            .map(|slot| slot.file.clone());
        self.hud.show_saves(slots, &place);
    }

    /// A button of the main menu or the pause menu.
    fn menu_choice(&mut self, choice: hud::MenuChoice) {
        use hud::MenuChoice::*;
        match choice {
            Resume => self.menu = None,
            Save | Load | LoadGame => {
                self.hud.stop_browsing();
                self.look_for_saves();
                Screen::Saves.open(&mut self.ui);
            }
            Continue => {
                if let Some(file) = self.continue_file.clone() {
                    self.load(&file);
                }
            }
            New => Screen::NewGame.open(&mut self.ui),
            Settings => Screen::Settings.open(&mut self.ui),
            hud::MenuChoice::Mods => Screen::Mods.open(&mut self.ui),
            Credits => Screen::Credits.open(&mut self.ui),
            hud::MenuChoice::Feedback => Screen::Feedback.open(&mut self.ui),
            ToMain => {
                self.autosave_on_exit();
                self.playing = false;
                self.close_bench();
                self.menu = Some(hud::Menu::Main);
                self.clock
                    .set_speed(&self.registry, Speed::Paused, Instant::now());
                self.look_for_saves();
            }
            ToDesktop => self.quitting = true,
        }
    }

    /// The tile under the pointer, unless the interface is in the way.
    fn hover(&self) -> Option<(i32, i32)> {
        let graphics = self.graphics.as_ref()?;
        let cursor = self.cursor?;
        if self.ui.owns_pointer() {
            return None;
        }
        let map = scene::map_size(self.site().campus());
        self.camera
            .tile_at(map, graphics.viewport(), (cursor.x as f32, cursor.y as f32))
    }

    /// The sizes of screen this display can be set to, widest last.
    fn screen_sizes(&self) -> Vec<(u32, u32)> {
        let mut sizes: Vec<(u32, u32)> = self
            .graphics
            .as_ref()
            .and_then(|g| g.window.current_monitor())
            .map(|m| {
                m.video_modes()
                    .map(|v| (v.size().width, v.size().height))
                    .collect()
            })
            .unwrap_or_default();
        sizes.retain(|&(w, h)| w >= 1024 && h >= 600);
        sizes.sort_unstable();
        sizes.dedup();
        if sizes.is_empty() {
            sizes = crate::options::SIZES.to_vec();
        }
        sizes
    }

    /// Puts the window in the mode and size the settings ask for.
    fn apply_window(&mut self) {
        use crate::options::WindowMode;
        use winit::window::Fullscreen;
        let graphics = self.prefs.kept.graphics.clone();
        let Some(shown) = &self.graphics else {
            return;
        };
        let window = &shown.window;
        match graphics.mode {
            WindowMode::Windowed | WindowMode::Maximized => {
                window.set_fullscreen(None);
                window.set_maximized(graphics.mode == WindowMode::Maximized);
                if let (WindowMode::Windowed, Some((w, h))) = (graphics.mode, graphics.size) {
                    let _ = window.request_inner_size(PhysicalSize::new(w, h));
                }
            }
            WindowMode::Borderless => window.set_fullscreen(Some(Fullscreen::Borderless(None))),
            WindowMode::Exclusive => {
                let modes: Vec<_> = window
                    .current_monitor()
                    .map(|m| m.video_modes().collect())
                    .unwrap_or_default();
                let wanted = graphics.size;
                // The size asked for, or else the biggest, at the best rate.
                let best = modes
                    .into_iter()
                    .filter(|v| {
                        wanted.is_none_or(|(w, h)| (v.size().width, v.size().height) == (w, h))
                    })
                    .max_by_key(|v| {
                        (
                            v.size().width * v.size().height,
                            v.refresh_rate_millihertz(),
                        )
                    });
                match best {
                    Some(mode) => window.set_fullscreen(Some(Fullscreen::Exclusive(mode))),
                    None => window.set_fullscreen(Some(Fullscreen::Borderless(None))),
                }
            }
        }
        if let Some(shown) = &mut self.graphics {
            shown.set_vsync(graphics.vsync);
        }
        self.redraw_soon();
    }

    /// The shortest time between frames, if frames are limited.
    fn frame_gap(&self) -> Option<Duration> {
        if self.options.exit_after.is_some() {
            return None;
        }
        let resting =
            self.clock.speed() == Speed::Paused && self.last_input.elapsed() >= REST_AFTER;
        let limit = self.prefs.kept.graphics.limit(self.focused, resting);
        (limit > 0).then(|| Duration::from_micros(1_000_000 / u64::from(limit)))
    }

    /// Counts frames for the frame rate that can be shown.
    fn count_frame(&mut self) {
        self.fps_frames = self.fps_frames.saturating_add(1);
        if self.fps_since.elapsed() >= Duration::from_secs(1) {
            self.fps_shown = self.fps_frames;
            self.fps_frames = 0;
            self.fps_since = Instant::now();
        }
    }

    /// The light the picture is lit by.
    fn light(&self) -> daylight::Light {
        use crate::options::Visuals;
        if !self.day_night {
            return daylight::NOON;
        }
        let real = daylight::at(self.clock.minute_of_day());
        match self.prefs.kept.graphics.visuals {
            Visuals::Full => real,
            Visuals::Off => daylight::NOON,
            // Half way to plain daylight.
            Visuals::Subtle => daylight::Light {
                ambient: std::array::from_fn(|i| {
                    ((u16::from(real.ambient[i]) + u16::from(daylight::NOON.ambient[i])) / 2) as u8
                }),
                lamps: real.lamps / 2,
            },
        }
    }

    fn redraw_soon(&self) {
        if let Some(graphics) = &self.graphics {
            graphics.window.request_redraw();
        }
    }

    /// Screen pixels per interface pixel.
    fn ui_scale(&self) -> f32 {
        self.graphics.as_ref().map_or(1.0, |g| {
            hud::scale(self.prefs.scale, g.window.scale_factor(), g.viewport())
        })
    }

    /// A point of the window, in the interface's pixels.
    fn interface_point(&self, at: PhysicalPosition<f64>) -> (i32, i32) {
        let scale = f64::from(self.ui_scale());
        ((at.x / scale).floor() as i32, (at.y / scale).floor() as i32)
    }

    /// Tells the interface how big the window is and where the pointer is, both
    /// in its own pixels.
    fn sync_ui(&mut self) {
        let Some(viewport) = self.graphics.as_ref().map(Graphics::viewport) else {
            return;
        };
        let scale = self.ui_scale();
        self.ui.set_screen(hud::room(scale, viewport));
        let pointer = self.cursor.map(|c| self.interface_point(c));
        self.ui.pointer_moved(pointer);
    }

    /// Runs the interface once, drawing it onto `frame`.
    fn run_ui(
        &mut self,
        event: Event,
        preview: Option<&Preview>,
        frame: &mut Frame,
    ) -> Vec<Action> {
        let scale = self.ui_scale();
        let pointer = self
            .cursor
            .filter(|_| !self.ui.owns_pointer())
            .map(|c| self.interface_point(c));
        self.hud.updates.view = self.update_view();
        let refused = self
            .refused
            .filter(|(_, when)| when.elapsed() < REFUSAL_SHOWS)
            .map(|(error, _)| error);
        let (site, real) = blueprints::games(&self.bench, &self.planner, &self.clock);
        let shown = self.hud.shown_text(&World {
            registry: &self.shown,
            game: site,
            real,
        });
        let info = Info {
            date: self.clock.label(),
            cash: self.hud.cash_text(self.clock.game().company()),
            levels: real.levels(),
            to_separate: real.business().clients_to_separate(real.plant()),
            currency_choice: self.prefs.kept.currency.clone(),
            units_choice: self.prefs.kept.units,
            speed: self.clock.speed(),
            walls: self.walls,
            day_night: self.day_night,
            heat: self.heat,
            scale_choice: self.prefs.scale,
            turn_with: self.prefs.kept.turn_with,
            menu: self.menu,
            can_continue: self.continue_file.is_some(),
            language: self.prefs.kept.language.clone(),
            pause_on_join: self.prefs.kept.pause_on_join,
            room_names: self.prefs.kept.room_names,
            graphics: self.prefs.kept.graphics.clone(),
            autosave: self.prefs.kept.autosave,
            alerts: self.prefs.kept.alerts,
            money: self.clock.game().company().cash,
            vision: self.prefs.kept.vision,
            fps: self.prefs.kept.graphics.show_fps.then_some(self.fps_shown),
            screen_sizes: self.screen_sizes(),
            room_tags: self.room_tags(),
            keys: self.prefs.kept.keys.clone(),
            rack_names: self.prefs.kept.rack_names,
            scale_percent: (scale * 100.0).round() as u16,
            scale_trial: self.prefs.seconds_left(),
            tile: self.hover(),
            tool: self.tool.clone(),
            remove: self.remove,
            jukebox: self.sound.view(&self.prefs.kept.sound),
            planning: self
                .planner
                .on
                .then(|| self.hud.current_plan(self.clock.game()))
                .flatten()
                .and_then(|p| self.clock.game().plan(p))
                .map(|p| p.name.clone()),
            show_plans: self.prefs.kept.show_plans,
            show_weather: self.prefs.kept.weather,
            global_notes: self.prefs.kept.notes.clone(),
            plan_tags: if self.prefs.kept.show_plans && !self.planner.on {
                self.plan_tags()
            } else {
                Vec::new()
            },
            shown,
            quote: preview.and_then(Preview::label),
            moving: preview.and_then(|p| p.moving),
            refused,
            picking: self.picking(),
            notice: self
                .notice
                .as_ref()
                .filter(|(.., when)| when.elapsed() < REFUSAL_SHOWS)
                .map(|(text, failed, _)| (text.clone(), *failed)),
            pointer,
        };
        let (game, real) = blueprints::games(&self.bench, &self.planner, &self.clock);
        let world = World {
            registry: &self.shown,
            game,
            real,
        };
        frame.zoom = scale;
        let now = self.started.elapsed().as_millis() as u64;
        let (hud, interface) = (&mut self.hud, &self.interface);
        self.ui.pass(event, now, &interface.skin, frame, |pass| {
            hud.build(pass, interface, &info, &world)
        })
    }

    /// Gives the interface an input event and does what it asks for.
    fn ui_input(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        if self.photo {
            return;
        }
        self.sync_ui();
        let mut unused = Frame::new(crate::art::BACKGROUND, 1);
        let build_was_open = self.ui.is_open(Screen::Build.id());
        let windows = self.ui.windows().len();
        self.ordered = false;
        for action in self.run_ui(event, None, &mut unused) {
            self.apply(action);
        }
        self.hear_interface(windows);
        self.after_windows_change(build_was_open);
        if self.quitting {
            event_loop.exit();
        }
        self.redraw_soon();
    }

    /// A window that came or went is heard, or else a click. `windows` is
    /// how many were open before.
    fn hear_interface(&mut self, windows: usize) {
        let clicked = self.ui.take_clicked() && !self.ordered;
        let now = self.ui.windows().len();
        let sound = match now.cmp(&windows) {
            std::cmp::Ordering::Greater => Some(Sfx::Open),
            std::cmp::Ordering::Less => Some(Sfx::Close),
            std::cmp::Ordering::Equal => clicked.then_some(Sfx::Click),
        };
        if let Some(sound) = sound {
            self.sound.effect(sound);
        }
    }

    /// A key pressed while a text field has the keyboard.
    fn type_key(&mut self, event_loop: &ActiveEventLoop, event: &KeyEvent) {
        // Keys held before the field was clicked must not go on scrolling.
        self.held.clear();
        match event.physical_key {
            PhysicalKey::Code(KeyCode::Backspace) => {
                self.ui_input(event_loop, Event::Backspace);
            }
            PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => {
                self.ui_input(event_loop, Event::Enter);
            }
            PhysicalKey::Code(KeyCode::Escape) => {
                self.ui_input(event_loop, Event::Done);
            }
            _ => {
                let typed = event.text.as_deref().unwrap_or_default();
                for c in typed.chars().filter(|c| !c.is_control()) {
                    self.ui_input(event_loop, Event::Type(c));
                }
            }
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::TogglePlanning => self.toggle_planning(),
            Action::SetGraphics(graphics) => {
                self.prefs.kept.graphics = graphics;
                self.apply_window();
                self.keep_settings();
            }
            Action::SetVision(vision) => {
                self.prefs.kept.vision = vision;
                self.keep_settings();
                self.redraw_soon();
            }
            Action::SetAlerts(alerts) => {
                self.prefs.kept.alerts = alerts;
                self.keep_settings();
            }
            Action::SetAutosave(autosave) => {
                self.prefs.kept.autosave = autosave;
                self.keep_settings();
            }
            Action::SetNotes(notes) => {
                self.prefs.kept.notes = notes;
                self.keep_settings();
            }
            Action::SetShowWeather(show) => {
                self.prefs.kept.weather = show;
                self.keep_settings();
            }
            Action::SetShowPlans(show) => {
                self.prefs.kept.show_plans = show;
                self.keep_settings();
            }
            // No time passes on the workbench.
            Action::SetSpeed(_) if self.bench.is_some() => {}
            Action::SetSpeed(speed) => {
                self.clock.set_speed(&self.registry, speed, Instant::now());
            }
            Action::Toggle(screen) => {
                if screen == Screen::Saves {
                    self.hud.stop_browsing();
                    self.look_for_saves();
                }
                if screen == Screen::Tutorial {
                    self.hud.take_up_tutorial();
                }
                if screen == Screen::Blueprints && !self.ui.is_open(screen.id()) {
                    // Files may have been put in the folder since.
                    self.blueprint_action(hud::BlueprintAction::Refresh);
                }
                let build_was_open = self.ui.is_open(Screen::Build.id());
                screen.toggle(&mut self.ui);
                self.after_windows_change(build_was_open);
            }
            Action::Close(screen) => self.ui.close(screen.id()),
            Action::Open(screen) => {
                if screen == Screen::Saves {
                    self.hud.stop_browsing();
                    self.look_for_saves();
                }
                screen.open(&mut self.ui);
            }
            Action::StartTutorial {
                start,
                region,
                place,
                names,
            } => {
                // Drives that fail as often as real ones: none is likely to
                // while the player is learning. The seed is the one shown.
                let setup = Setup {
                    seed: self.hud.naming.seed(),
                    ..Setup::default()
                };
                if self.new_game((&start, &region, place), setup, &names) {
                    self.hud.begin_tutorial();
                    Screen::Tutorial.open(&mut self.ui);
                }
            }
            // The interface sees to this itself.
            Action::ShowArrays(_) | Action::ShowDrives(_) | Action::ShowParts(_) => {}
            Action::Browse(at) => {
                // The button asks with an empty path, and means somewhere
                // good to start. While looking, it is the list of drives.
                let at = if at.as_os_str().is_empty() && !self.hud.browsing() {
                    saves::home()
                } else {
                    at
                };
                let folders = saves::folders_in(&at);
                self.hud.browse(at, folders);
            }
            Action::SetSavesFolder(folder) => {
                self.prefs.kept.saves_folder = folder.map(|f| f.display().to_string());
                self.keep_settings();
                self.look_for_saves();
                let folder = blueprints::folder(self.options.demo);
                self.blueprints.set_folder(folder, &self.registry);
                self.show_library();
            }
            Action::Save(name) => {
                self.save(&name);
            }
            Action::Load(file) => self.load(&file),
            Action::DeleteSave(file) => {
                if let Err(error) = saves::delete(&saves::folder(), &file) {
                    log::warn!("could not delete {file}: {error}");
                }
                self.look_for_saves();
            }
            Action::PickTool(tool) => {
                // Taking up a tool for blueprints is part of what is being
                // done with one.
                if matches!(
                    tool,
                    Some(Tool::Blueprint | Tool::PickRacks | Tool::SelectArea)
                ) {
                    self.drop_tool();
                } else {
                    self.cancel_tool();
                }
                // A rack picked up to be moved starts the way it faces.
                if let Some(Tool::Move { gear, .. }) = tool
                    && let Some(Place::Floor { facing, .. }) =
                        self.site().plant().item(gear).map(|g| g.place)
                {
                    self.facing = facing;
                }
                // Furniture starts along x each time it is picked.
                if matches!(tool, Some(Tool::Shelving(_))) {
                    self.shelf_along_y = false;
                }
                self.tool = tool;
            }
            Action::SetRemove(remove) => self.remove = remove,
            Action::SetLanguage(code) => {
                self.prefs.kept.language = code;
                self.shown = self
                    .hud
                    .set_language(&self.registry, self.prefs.kept.language.as_deref());
                self.keep_settings();
            }
            Action::SetPauseOnJoin(on) => {
                self.prefs.kept.pause_on_join = on;
                self.keep_settings();
            }
            Action::SetTurnWith(with) => {
                self.prefs.kept.turn_with = with;
                self.keep_settings();
            }
            Action::Menu(choice) => self.menu_choice(choice),
            Action::SetRoomNames(mode) => {
                self.prefs.kept.room_names = mode;
                self.keep_settings();
            }
            Action::SetRackNames(width) => {
                self.prefs.kept.rack_names = width;
                self.keep_settings();
            }
            Action::SetMods(choice) => {
                self.prefs.kept.mods = choice;
                self.keep_settings();
            }
            Action::RestartGame => self.restart(),
            Action::LookAt((x, y)) => {
                self.camera.center = (x as f32 + 0.5, y as f32 + 0.5);
            }
            Action::SetCurrency(currency) => {
                self.prefs.kept.currency = currency;
                self.show_as_chosen();
                self.keep_settings();
            }
            Action::SetUnits(units) => {
                self.prefs.kept.units = units;
                self.show_as_chosen();
                self.keep_settings();
            }
            Action::Issue(command) => {
                self.order(&command);
            }
            Action::OpenLink(url) => {
                if let Err(error) = crate::feedback::open_link(&url) {
                    log::warn!("could not open the browser: {error}");
                    self.hud.feedback.failed = true;
                }
            }
            Action::Blueprint(action) => self.blueprint_action(action),
            Action::PlaceBlueprint(command) => self.place_blueprint(&command),
            Action::MoveArea(command) => self.move_area(&command),
            Action::NewGame {
                start,
                region,
                place,
                setup,
                names,
            } => {
                self.new_game((&start, &region, place), setup, &names);
            }
            Action::RotateLeft => {
                self.camera.rotation = self.camera.rotation.counter_clockwise();
            }
            Action::RotateRight => self.camera.rotation = self.camera.rotation.clockwise(),
            Action::ZoomIn => self.zoom_by(1, None),
            Action::ZoomOut => self.zoom_by(-1, None),
            Action::SetWalls(walls) => {
                self.walls = walls;
                self.keep_settings();
            }
            Action::SetHeatMap(on) => self.heat = on,
            Action::SetDayNight(on) => {
                self.day_night = on;
                self.keep_settings();
            }
            Action::SetScale(choice) => self.set_scale(choice),
            Action::KeepScale => self.keep_scale(),
            Action::RevertScale => self.revert_scale(),
            Action::Update(action) => self.update(action),
            Action::SetSound(sound) => {
                self.sound.apply(&sound);
                self.prefs.kept.sound = sound;
                self.keep_settings();
            }
            Action::SetKeys(keys) => {
                self.prefs.kept.keys = keys;
                self.keep_settings();
            }
            Action::Jukebox(asked) => self.sound.deck(asked),
            Action::Quit => self.quitting = true,
        }
        self.redraw_soon();
    }

    /// The world, then the interface over it.
    fn compose(&mut self, viewport: (u32, u32)) -> Frame {
        self.sync_ui();
        self.refresh_plan();
        let preview = self.preview();
        // A tool shows its own marks in place of the plain highlight.
        let hover = self.hover().filter(|_| preview.is_none());
        let pointer = (self.tool == Some(Tool::Blueprint))
            .then(|| self.world_point())
            .flatten()
            .map(|at| tools::floor_spot(at, self.turned()));
        let (game, real) = blueprints::games(&self.bench, &self.planner, &self.clock);
        let life = site_life::observe(&self.registry, game, self.clock.fraction());
        // Nothing on the site makes a sound while time stands still.
        let heard = if self.playing && self.clock.speed() != Speed::Paused {
            audio::ambient(real, &life, self.camera.center, self.camera.zoom)
        } else {
            Default::default()
        };
        self.sound.ambient(heard);
        // Survey stakes stand still, sometimes for days.
        self.crews_moving = self.clock.speed() != Speed::Paused
            && life.actors.iter().any(|a| a.look != Look::Stake);
        let mut marks = preview.as_ref().map_or_else(Vec::new, |p| p.marks.clone());
        let world = World {
            registry: &self.shown,
            game,
            real,
        };
        let mut ghosts = preview.as_ref().map_or_else(Vec::new, |p| p.ghosts.clone());
        let (placing, spots) = self.hud.blueprint_marks(game, pointer);
        ghosts.extend(placing);
        marks.extend(spots);
        if self.bench.is_some() {
            // None of the site's plans belongs there.
        } else if self.planner.on {
            // The map shows the plan as done. Marks say what it changes.
            let plan = self.hud.current_plan(real).and_then(|p| real.plan(p));
            if let Some(plan) = plan {
                marks.extend(planmode::overlay(&self.registry, real, plan).marks);
            }
        } else if self.prefs.kept.show_plans {
            for (_, plan) in real.plans() {
                let overlay = planmode::overlay(&self.registry, real, plan);
                marks.extend(overlay.marks);
                ghosts.extend(overlay.ghosts);
            }
        }
        if self.heat {
            // Under whatever else is marked.
            let mut under = hud::cooling::heat_marks(world.game);
            under.append(&mut marks);
            marks = under;
        }
        if self.ui.is_open(Screen::Cooling.id()) {
            marks.extend(self.hud.cooling.room_marks(&self.shown, world.game));
        }
        marks.extend(self.hud.route_marks(&world, self.tool == Some(Tool::Via)));
        let finance = self.ui.is_open(Screen::Finance.id());
        marks.extend(self.hud.lobby_marks(&self.shown, world.game, finance));
        if self.ui.is_open(Screen::Cabling.id()) {
            marks.extend(self.hud.pick_marks(&world));
        }
        if let (Some(from), Some(to)) = (self.pick_drag, self.world_point()) {
            marks.extend(box_tiles(from, to).map(|tile| scene::Mark::Tile(tile, PICK_BOX_MARK)));
        }
        let view = View {
            style: blueprints::games(&self.bench, &self.planner, &self.clock)
                .0
                .style(),
            walls: self.walls,
            light: self.light(),
            hover,
            marks: &marks,
            ghosts: &ghosts,
            life: &life,
            // The workbench has trays all over, which would hide what is on
            // it. They show while one is being laid or taken up.
            trays: (self.bench.is_none() && !self.hide_trays)
                || matches!(self.tool, Some(Tool::Tray(_))),
        };
        let campus = blueprints::games(&self.bench, &self.planner, &self.clock)
            .0
            .campus();
        let mut frame = if self.menu == Some(hud::Menu::Main) {
            // The picture is all that is seen.
            let mut frame = Frame::new(crate::art::BACKGROUND, 1);
            frame.set_backdrop(true);
            frame
        } else {
            scene::build_frame(&self.sprites, campus, &self.camera, viewport, view)
        };
        if self.menu == Some(hud::Menu::Pause) {
            frame.blur_here();
        }
        self.sound.in_menu(self.menu, &self.prefs.kept.sound);
        if !self.photo {
            self.run_ui(Event::Idle, preview.as_ref(), &mut frame);
        }
        frame
    }

    /// Zooms around `anchor`, or the middle of the window.
    fn zoom_by(&mut self, steps: i32, anchor: Option<PhysicalPosition<f64>>) {
        let Some(graphics) = &self.graphics else {
            return;
        };
        let viewport = graphics.viewport();
        let anchor = anchor.map_or_else(
            || (viewport.0 as f32 / 2.0, viewport.1 as f32 / 2.0),
            |c| (c.x as f32, c.y as f32),
        );
        let zoom = self.camera.zoom.saturating_add_signed(steps);
        let map = scene::map_size(self.site().campus());
        self.camera.zoom_at(map, viewport, anchor, zoom);
        self.redraw_soon();
    }

    /// Hands a key to the Keybinds window while it waits for one. Returns
    /// whether it was taken.
    fn rebinding(&mut self, event: &KeyEvent) -> bool {
        if !self.hud.keys_waiting() {
            return false;
        }
        if !self.ui.windows().contains(&Screen::Settings.id()) {
            self.hud.keys_cancel();
            return false;
        }
        if let PhysicalKey::Code(code) = event.physical_key {
            if event.state == ElementState::Pressed {
                // Modifiers alone are waited past: they go with the next key.
                let binding = Binding::new(code, self.mods());
                if !event.repeat
                    && !is_modifier(code)
                    && let Some(keys) = self.hud.keys_pressed(&self.prefs.kept.keys, binding)
                {
                    self.apply(Action::SetKeys(keys));
                }
            } else {
                self.held.remove(&code);
            }
        }
        self.redraw_soon();
        true
    }

    fn pan_from_keys(&mut self) {
        let keys = &self.prefs.kept.keys;
        let mods = self.mods();
        let held = |action| f32::from(keys.held(action, &self.held, mods));
        let x = held(KeyAction::PanRight) - held(KeyAction::PanLeft);
        let y = held(KeyAction::PanDown) - held(KeyAction::PanUp);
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
        let map = scene::map_size(self.site().campus());
        self.camera.drag(map, (-x * distance, -y * distance));
        self.redraw_soon();
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, code: KeyCode, repeat: bool) {
        if repeat {
            return;
        }
        let pressed = self.prefs.kept.keys.action_for_press(code, self.mods());
        // Under a menu, Escape is the only key.
        if self.menu.is_some() && pressed != Some(KeyAction::Back) {
            return;
        }
        if self.turn_key(code) {
            self.redraw_soon();
            return;
        }
        let speed = |speed| Some(Action::SetSpeed(speed));
        let Some(bound) = pressed else {
            return;
        };
        let action = match bound {
            KeyAction::Pause if self.bench.is_some() => None,
            KeyAction::Pause => {
                self.clock.toggle_pause(&self.registry, Instant::now());
                None
            }
            KeyAction::SpeedNormal => speed(Speed::Normal),
            KeyAction::SpeedFast => speed(Speed::Fast),
            KeyAction::SpeedFastest => speed(Speed::Fastest),
            KeyAction::Planning => Some(Action::TogglePlanning),
            KeyAction::Build => Some(Action::Toggle(Screen::Build)),
            KeyAction::Utilities => Some(Action::Toggle(Screen::Utilities)),
            KeyAction::Servers => Some(Action::Toggle(Screen::Servers)),
            KeyAction::Racks if self.tool == Some(Tool::Via) => {
                self.finish_via();
                None
            }
            KeyAction::Racks => Some(Action::Toggle(Screen::Rack)),
            KeyAction::Inventory => Some(Action::Toggle(Screen::Inventory)),
            KeyAction::Power => Some(Action::Toggle(Screen::Power)),
            KeyAction::Business => Some(Action::Toggle(Screen::Business)),
            KeyAction::Monitor => Some(Action::Toggle(Screen::Monitor)),
            KeyAction::Problems => Some(Action::Toggle(Screen::Problems)),
            KeyAction::Saves | KeyAction::QuickSave | KeyAction::QuickLoad if self.options.demo => {
                None
            }
            KeyAction::Saves => Some(Action::Toggle(Screen::Saves)),
            KeyAction::Tutorial => Some(Action::Toggle(Screen::Tutorial)),
            KeyAction::QuickSave => {
                self.playing = true;
                self.save(saves::QUICKSAVE);
                None
            }
            // Saving the game is fine from the workbench. Loading closes it.
            KeyAction::QuickLoad => {
                self.load(saves::QUICKSAVE);
                None
            }
            KeyAction::Remove => Some(Action::SetRemove(!self.remove)),
            KeyAction::Catalog => Some(Action::Toggle(Screen::Catalog)),
            KeyAction::Mods => Some(Action::Toggle(Screen::Mods)),
            KeyAction::Map => Some(Action::Toggle(Screen::Map)),
            KeyAction::Company => Some(Action::Toggle(Screen::Company)),
            KeyAction::Notes => Some(Action::Toggle(Screen::Notes)),
            KeyAction::Blueprints => Some(Action::Toggle(Screen::Blueprints)),
            KeyAction::Staff => Some(Action::Toggle(Screen::Staff)),
            KeyAction::Finance => Some(Action::Toggle(Screen::Finance)),
            KeyAction::Research => Some(Action::Toggle(Screen::Research)),
            KeyAction::Messages => Some(Action::Toggle(Screen::Log)),
            KeyAction::Glossary => Some(Action::Toggle(Screen::Glossary)),
            KeyAction::GoTo => Some(Action::Open(Screen::Palette)),
            KeyAction::Settings => Some(Action::Toggle(Screen::Settings)),
            KeyAction::RotateLeft => Some(Action::RotateLeft),
            KeyAction::RotateRight => Some(Action::RotateRight),
            KeyAction::ZoomIn => {
                self.zoom_by(1, self.cursor);
                None
            }
            KeyAction::ZoomOut => {
                self.zoom_by(-1, self.cursor);
                None
            }
            KeyAction::Walls => Some(Action::SetWalls(self.walls.next())),
            KeyAction::DayNight => Some(Action::SetDayNight(!self.day_night)),
            KeyAction::HeatMap => Some(Action::SetHeatMap(!self.heat)),
            KeyAction::Cooling => Some(Action::Toggle(Screen::Cooling)),
            KeyAction::Home => {
                let campus = blueprints::games(&self.bench, &self.planner, &self.clock)
                    .0
                    .campus();
                self.camera = scene::default_camera(campus, self.camera.zoom);
                None
            }
            KeyAction::Undo => {
                self.undo();
                None
            }
            KeyAction::Redo => {
                self.redo();
                None
            }
            KeyAction::PhotoMode => {
                self.photo = !self.photo;
                None
            }
            KeyAction::Trays => {
                self.hide_trays = !self.hide_trays;
                None
            }
            KeyAction::Back if self.photo => {
                self.photo = false;
                None
            }
            KeyAction::Back => {
                // The drag first, then the tool, the front window, and a lit
                // cable.
                if self.drag.take().is_none() {
                    if self.tool == Some(Tool::Via) {
                        self.finish_via();
                    } else if self.tool.is_some() {
                        self.cancel_tool();
                    } else if !self.ui.close_front() && self.hud.shown_link.take().is_none() {
                        // Nothing left to close: the pause menu, or back
                        // to the game from it.
                        self.menu = match self.menu {
                            None if self.playing && !self.options.demo => Some(hud::Menu::Pause),
                            Some(hud::Menu::Pause) => None,
                            other => other,
                        };
                    }
                }
                None
            }
            _ => None,
        };
        if let Some(action) = action {
            let windows = self.ui.windows().len();
            self.apply(action);
            self.hear_interface(windows);
        }
        if self.quitting {
            event_loop.exit();
        }
        self.redraw_soon();
    }
}

impl App {
    fn graphics_ready(&mut self, event_loop: &ActiveEventLoop, opened: Opened) {
        let mut graphics = match opened {
            Ok(graphics) => graphics,
            Err(error) => {
                #[cfg(target_arch = "wasm32")]
                web::fail(&format!("{error:#}"));
                self.error = Some(error);
                event_loop.exit();
                return;
            }
        };
        // Match the display density, so art is not tiny on Retina screens.
        self.camera.zoom = self.options.zoom.unwrap_or_else(|| {
            let scale = graphics.window.scale_factor().round() as u32;
            (scale.max(1) * 2).min(Camera::MAX_ZOOM)
        });
        // The size may have changed while the graphics were being opened.
        graphics.resize(graphics.window.inner_size());
        graphics.window.request_redraw();
        self.hud.feedback.adapter.clone_from(&graphics.adapter);
        self.graphics = Some(graphics);
        self.starting = true;
        self.apply_window();
    }

    /// Opens the windows asked for, once the screen they are centered on has
    /// a size.
    fn open_first_windows(&mut self) {
        self.starting = false;
        self.sync_ui();
        self.show_library();
        for screen in &self.options.open {
            screen.open(&mut self.ui);
        }
        self.menu = self.options.menu;
        // Without a start on the command line, ask for one.
        if self.options.start.is_none()
            && self.options.commands.is_empty()
            && self.options.menu.is_none()
            && !self.options.demo
        {
            self.menu = Some(hud::Menu::Main);
            self.look_for_saves();
        } else if self.options.start.is_none() && self.options.commands.is_empty() {
            Screen::NewGame.open(&mut self.ui);
            self.clock
                .set_speed(&self.registry, Speed::Paused, Instant::now());
        }
        if !self.options.demo {
            self.check_at_start();
        }
    }
}

impl ApplicationHandler<Opened> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.graphics.is_some() {
            return;
        }
        let Some(atlas) = self.atlas.take() else {
            // The graphics are already being opened.
            return;
        };
        let attributes = Window::default_attributes()
            .with_title(concat!("OpenDC ", env!("CARGO_PKG_VERSION")))
            .with_window_icon(window_icon());
        // The name that the menu entry on Linux is matched by.
        #[cfg(target_os = "linux")]
        let attributes = {
            use winit::platform::wayland::WindowAttributesExtWayland;
            WindowAttributesExtWayland::with_name(attributes, "opendc", "opendc")
        };
        // In a browser the page decides the size of the canvas.
        #[cfg(not(target_arch = "wasm32"))]
        let attributes = {
            use crate::options::WindowMode;
            let graphics = &self.prefs.kept.graphics;
            let (w, h) = graphics.size.unwrap_or((1280, 800));
            let attributes = attributes
                .with_inner_size(PhysicalSize::new(w, h))
                .with_min_inner_size(LogicalSize::new(640.0, 400.0));
            match graphics.mode {
                WindowMode::Maximized => attributes.with_maximized(true),
                WindowMode::Borderless => {
                    attributes.with_fullscreen(Some(winit::window::Fullscreen::Borderless(None)))
                }
                // Exclusive mode needs the window to find its monitor first.
                WindowMode::Windowed | WindowMode::Exclusive => attributes,
            }
        };
        #[cfg(target_arch = "wasm32")]
        let attributes = {
            use winit::platform::web::WindowAttributesExtWebSys;
            attributes.with_append(true)
        };
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => {
                let error = anyhow::Error::new(error).context("could not create a window");
                self.graphics_ready(event_loop, Err(error));
                return;
            }
        };
        let opening = Graphics::new(
            event_loop.owned_display_handle(),
            window,
            atlas,
            self.prefs.kept.graphics.vsync,
        );
        #[cfg(not(target_arch = "wasm32"))]
        self.graphics_ready(event_loop, pollster::block_on(opening));
        #[cfg(target_arch = "wasm32")]
        {
            let proxy = self.proxy.clone();
            wasm_bindgen_futures::spawn_local(async move {
                // This only fails once the game has gone.
                let _ = proxy.send_event(opening.await);
            });
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, opened: Opened) {
        self.graphics_ready(event_loop, opened);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(
            event,
            WindowEvent::CursorMoved { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
        ) {
            self.last_input = Instant::now();
        }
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
                    let map = scene::map_size(self.site().campus());
                    self.camera.drag(map, delta);
                }
                self.cursor = Some(position);
                self.sync_ui();
                self.redraw_soon();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.dragging = false;
                self.drag = None;
                self.pick_drag = None;
                self.sync_ui();
                self.redraw_soon();
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        self.sync_ui();
                        let on_world = !self.ui.owns_pointer();
                        if pressed {
                            self.drag = None;
                            let opened = on_world && self.press_world();
                            // The interface hears of any press that did not
                            // start a drag.
                            if self.drag.is_none() && self.pick_drag.is_none() && !opened {
                                self.ui_input(event_loop, Event::Press);
                            }
                        } else if let Some(from) = self.pick_drag.take() {
                            if on_world {
                                self.finish_picking(from);
                            }
                        } else if self.drag.is_some() && on_world {
                            self.finish_drag();
                        } else {
                            self.drag = None;
                            self.ui_input(event_loop, Event::Release);
                        }
                        self.redraw_soon();
                    }
                    MouseButton::Right | MouseButton::Middle => {
                        // While building, the right button takes back a drag.
                        if pressed && self.drag.take().is_some() {
                            self.redraw_soon();
                        } else {
                            self.dragging = pressed && !self.ui.owns_pointer();
                        }
                    }
                    _ => {}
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
                    if self.ui.owns_pointer() {
                        self.ui_input(event_loop, Event::Scroll(whole as i32));
                    } else {
                        self.zoom_by(whole as i32, self.cursor);
                    }
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            // The way out of a size that cannot be used.
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && (self.modifiers.control_key() || self.modifiers.super_key())
                    && matches!(
                        event.physical_key,
                        PhysicalKey::Code(KeyCode::Digit0 | KeyCode::Numpad0)
                    ) =>
            {
                self.set_scale(None);
                self.redraw_soon();
            }
            WindowEvent::KeyboardInput { event, .. } if self.rebinding(&event) => {}
            // The Go to box opens even from a text field, when its key needs
            // Ctrl or Alt and so cannot be typed.
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && self.ui.typing()
                    && (self.mods().has(Mods::CTRL) || self.mods().has(Mods::ALT))
                    && matches!(event.physical_key, PhysicalKey::Code(code)
                        if self.prefs.kept.keys.action_for_press(code, self.mods())
                            == Some(KeyAction::GoTo)) =>
            {
                Screen::Palette.open(&mut self.ui);
                self.redraw_soon();
            }
            WindowEvent::KeyboardInput { event, .. } if self.ui.typing() => {
                if event.state == ElementState::Pressed {
                    self.type_key(event_loop, &event);
                } else if let PhysicalKey::Code(code) = event.physical_key {
                    self.held.remove(&code);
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
            WindowEvent::Focused(true) => {
                self.focused = true;
                self.sound.apply(&self.prefs.kept.sound);
            }
            WindowEvent::Focused(false) => {
                self.focused = false;
                if self.prefs.kept.sound.mute_unfocused {
                    let mut quiet = self.prefs.kept.sound.clone();
                    quiet.master = 0;
                    self.sound.apply(&quiet);
                }
                self.held.clear();
                self.dragging = false;
                self.drag = None;
                self.ui.release_all();
            }
            WindowEvent::RedrawRequested => {
                let Some(viewport) = self.graphics.as_ref().map(Graphics::viewport) else {
                    return;
                };
                // A browser's canvas has no size until it is laid out.
                if self.starting && viewport.0 > 1 && viewport.1 > 1 {
                    self.open_first_windows();
                }
                if let Some(gap) = self.frame_gap()
                    && self.last_draw.elapsed() < gap
                {
                    // Too soon: the next frame comes when the limit allows.
                    return;
                }
                self.last_draw = Instant::now();
                self.count_frame();
                let frame = self.compose(viewport);
                let vision = self.prefs.kept.vision as u32;
                let Some(graphics) = &mut self.graphics else {
                    return;
                };
                graphics.renderer.set_vision(vision);
                if frame.backdrop()
                    && !graphics.renderer.has_backdrop()
                    && let Some(image) = crate::backdrop::decode()
                {
                    graphics
                        .renderer
                        .set_backdrop(&graphics.device, &graphics.queue, &image);
                }
                match graphics.draw(&frame) {
                    Ok(true) => {
                        self.frames += 1;
                        #[cfg(target_arch = "wasm32")]
                        if self.frames == 1 {
                            web::running();
                        }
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
                        #[cfg(target_arch = "wasm32")]
                        web::fail(&format!("{error:#}"));
                        self.error = Some(error);
                        event_loop.exit();
                    }
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.autosave_on_exit();
        // An update that is moving files must not be cut off.
        #[cfg(not(target_arch = "wasm32"))]
        crate::update::install::settle();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.pan_from_keys();
        self.watch_trial();
        self.watch_updates();
        self.check_by_itself();
        if self.quitting {
            event_loop.exit();
        }
        let now = Instant::now();
        let every = Duration::from_secs(u64::from(self.prefs.kept.autosave.minutes) * 60);
        if self.last_autosave.elapsed() >= every {
            self.autosave();
        }
        if now >= self.next_animation {
            self.clock.advance(&self.registry, now);
            self.check_alerts();
            self.hear_scripts();
            self.listen(true);
            let step = if self.crews_moving {
                CREW_STEP
            } else {
                ANIMATION_STEP
            };
            self.next_animation = now + step;
            self.redraw_soon();
        }
        // Frames are drawn all the time, as fast as the limit allows, so that
        // the view moves smoothly; with no limit, vsync or the card sets the pace.
        let mut wake = self.next_animation;
        match self.frame_gap() {
            Some(gap) => {
                let due = self.last_draw + gap;
                if now >= due {
                    self.redraw_soon();
                } else {
                    wake = wake.min(due);
                }
            }
            None => self.redraw_soon(),
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }
}

pub fn run(mut options: Options) -> Result<()> {
    let demo = options.demo;
    // Mods of the player's own are for the game proper.
    let kept = prefs::Prefs::open(demo, None).kept;
    let folders: Vec<_> = (!demo).then(saves::mods_folder).into_iter().collect();
    let crate::Loaded {
        outcome,
        unreadable,
        installed,
        art,
        music,
    } = crate::load_chosen(&kept.mods, &folders)?;
    let clock = crate::new_clock(&outcome.registry, &options, options.time.unwrap_or(8 * 60))?;
    let tool = crate::chosen_tool(&outcome.registry, &options)?;
    let mut hud = Hud::new(&outcome, &unreadable);
    let shown = hud.set_language(&outcome.registry, kept.language.as_deref());
    if crate::open_design(&mut hud, &shown, &options)? && !options.open.contains(&Screen::Servers) {
        options.open.push(Screen::Servers);
    }
    hud.shown_link = options.show_cable;
    if let Some(gear) = options.why {
        hud.preset_why(gear);
        if !options.open.contains(&Screen::Why) {
            options.open.push(Screen::Why);
        }
    }
    if let Some(rack) = options.rack {
        hud.preset_rack(rack, options.front, options.unit, &options.ports);
        if !options.open.contains(&Screen::Rack) {
            options.open.push(Screen::Rack);
        }
    }
    hud.demo = options.demo;
    let folder = saves::mods_folder();
    // It is there to be found, ready for mods.
    if !demo && let Err(error) = std::fs::create_dir_all(&folder) {
        log::warn!("could not make the mods folder: {error}");
    }
    hud.offer_mods(installed, kept.mods, folder.display().to_string());
    let event_loop = EventLoop::<Opened>::with_user_event()
        .build()
        .context("could not start the window system")?;
    // The demo has no sound. Opened after the window system, which on
    // Windows sets up what the two share.
    let own = saves::music_folder();
    if !demo && let Err(error) = std::fs::create_dir_all(&own) {
        log::warn!("could not make the music folder: {error}");
    }
    let mut tracks = music;
    if !demo {
        tracks.extend(audio::tracks_in(&own, "file"));
    }
    let sound = audio::Desk::open(tracks, (!demo).then_some(own.as_path()), &kept.sound, demo);
    let mut camera = scene::default_camera(clock.game().campus(), options.zoom.unwrap_or(2));
    camera.rotation = options.rotation;
    camera.center = options.center.unwrap_or(camera.center);
    let prefs = prefs::Prefs::open(demo, options.ui_scale);
    let blueprints =
        crate::blueprints::Blueprints::new(blueprints::folder(demo), &outcome.registry);
    let mut app = App {
        proxy: event_loop.create_proxy(),
        starting: false,
        atlas: Some(art.atlas),
        sprites: art.sprites,
        interface: art.interface,
        ui: Ui::new(hud::TOOLBAR_HEIGHT, hud::STATUS_HEIGHT),
        hud,
        registry: outcome.registry,
        shown,
        sound,
        ordered: false,
        updates: prefs::Updates::new(),
        modifiers: ModifiersState::empty(),
        pick_drag: None,
        clock,
        planner: Planner::default(),
        planned: None,
        changes: 0,
        playing: false,
        menu: None,
        continue_file: None,
        last_autosave: Instant::now(),
        last_news: None,
        notice: None,
        tool,
        remove: options.remove,
        facing: options.facing.unwrap_or(Facing::PosY),
        shelf_along_y: false,
        drag: None,
        refused: None,
        // What the command line asks for goes before what is kept.
        walls: if options.walls == WallMode::default() {
            prefs.kept.walls
        } else {
            options.walls
        },
        day_night: options.day_night && prefs.kept.day_night,
        heat: options.heat,
        photo: false,
        hide_trays: false,
        prefs,
        countries: locale::Countries::of_this_computer(),
        scripts: outcome.scripts,
        library: Library::open((!demo).then(saves::designs_file)),
        blueprints,
        bench: None,
        started: Instant::now(),
        next_animation: Instant::now(),
        crews_moving: false,
        last_draw: Instant::now(),
        last_input: Instant::now(),
        fps_frames: 0,
        fps_since: Instant::now(),
        fps_shown: 0,
        options,
        graphics: None,
        camera,
        cursor: None,
        dragging: false,
        held: HashSet::new(),
        focused: true,
        last_pan: None,
        scroll: 0.0,
        quitting: false,
        frames: 0,
        error: None,
    };
    app.show_as_chosen();
    play(event_loop, app)
}

#[cfg(not(target_arch = "wasm32"))]
fn play(event_loop: EventLoop<Opened>, mut app: App) -> Result<()> {
    event_loop.run_app(&mut app)?;
    if let Some(mut program) = app.updates.restart.take() {
        program.spawn().context("could not start the new build")?;
    }
    app.error.map_or(Ok(()), Err)
}

/// What starts the game as it is running now.
#[cfg(not(target_arch = "wasm32"))]
fn restart_program() -> std::io::Result<std::process::Command> {
    let running = std::env::current_exe()?;
    let image = saves::appimage(&running, |name| std::env::var_os(name));
    let from_image = image.is_some();
    let mut program = std::process::Command::new(image.unwrap_or(running));
    program.args(std::env::args_os().skip(1));
    if from_image {
        // The new run's own runtime sets these.
        for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
            program.env_remove(name);
        }
    }
    Ok(program)
}

/// The browser runs the loop, so this returns at once.
#[cfg(target_arch = "wasm32")]
fn play(event_loop: EventLoop<Opened>, app: App) -> Result<()> {
    use winit::platform::web::EventLoopExtWebSys;
    event_loop.spawn_app(app);
    Ok(())
}

/// Tells the page around the game how it is going. See `web/index.html`.
#[cfg(target_arch = "wasm32")]
pub mod web {
    use web_sys::Document;

    fn document() -> Option<Document> {
        web_sys::window()?.document()
    }

    pub fn running() {
        if let Some(body) = document().and_then(|d| d.body()) {
            // Failing to say so only leaves the loading note up.
            let _ = body.set_attribute("data-opendc", "running");
        }
    }

    pub fn fail(why: &str) {
        log::error!("{why}");
        let Some(document) = document() else {
            return;
        };
        if let Some(place) = document.get_element_by_id("failure-why") {
            place.set_text_content(Some(why));
        }
        if let Some(body) = document.body() {
            let _ = body.set_attribute("data-opendc", "failed");
        }
    }
}

/// Whether a key is Ctrl, Shift, Alt or the system key, which only change
/// another key.
fn is_modifier(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
    )
}
