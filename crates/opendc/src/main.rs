// The browser demo leaves out the command line's tools, which stay in the
// build so that there is one program.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
// No console window beside the game on Windows. Output still reaches a file or
// a pipe that it is sent to.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod art;
mod audio;
mod backdrop;
mod blueprints;
#[cfg(any(target_arch = "wasm32", test))]
mod bundled;
mod catalog;
mod cli;
mod clock;
mod daylight;
mod feedback;
mod fixtures;
mod gear;
mod history;
mod hud;
mod keys;
mod library;
mod locale;
mod mods;
mod options;
mod palette;
mod planmode;
mod saves;
mod scene;
mod script;
mod scripting;
mod settings;
mod site_life;
mod street;
mod strings;
mod tools;
mod update;
mod walk;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};
use opendc_data::{Id, LoadOutcome, Registry};
use opendc_render::{Frame, Image, render_offscreen_with};
use opendc_ui::{Event, TOOLTIP_DELAY_MS, Ui};

#[cfg(not(target_arch = "wasm32"))]
use crate::cli::Action;
use crate::cli::Options;

fn write_png(path: &Path, image: &Image) -> Result<()> {
    let file = File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
    let mut output = BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut output, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(image.as_bytes())?;
    writer.finish()?;
    output.flush()?;
    Ok(())
}

/// The loaded mods, with their sprites turned into an atlas.
pub struct Loaded {
    pub outcome: LoadOutcome,
    /// Why any mod files could not be read.
    pub unreadable: Vec<String>,
    pub installed: Vec<mods::Installed>,
    pub music: Vec<opendc_audio::Track>,
    pub art: art::Art,
}

/// Loads the chosen mods from those that ship with the game and any in
/// `folders`.
pub fn load_chosen(choice: &mods::Choice, folders: &[std::path::PathBuf]) -> Result<Loaded> {
    let playing = mods::load_chosen(choice, folders)?;
    let art = art::build(&playing.outcome.registry)?;
    if !art.missing.is_empty() {
        log::warn!("sprites missing from the mods: {}", art.missing.join(", "));
    }
    Ok(Loaded {
        outcome: playing.outcome,
        unreadable: playing.unreadable,
        installed: playing.installed,
        music: playing.music,
        art,
    })
}

/// The base game, and the examples named on the command line.
pub fn load(options: &Options) -> Result<Loaded> {
    let mut choice = mods::Choice::default();
    for id in &options.enable_mods {
        choice.set(id, true);
    }
    load_chosen(&choice, &options.mod_dirs)
}

pub use crate::hud::{starts, usual_region};

/// The start named on the command line, or else the first on offer.
pub fn chosen_start(registry: &Registry, options: &Options) -> Result<Id> {
    match &options.start {
        Some(name) => {
            let id: Id = name.parse().map_err(anyhow::Error::msg)?;
            anyhow::ensure!(registry.start.contains_key(&id), "there is no start {id}");
            Ok(id)
        }
        None => starts(registry)
            .into_iter()
            .next()
            .context("no mod offers a way to start a game"),
    }
}

/// The city named on the command line, if one was.
pub fn chosen_place(registry: &Registry, options: &Options) -> Result<Option<Id>> {
    let Some(name) = &options.place else {
        return Ok(None);
    };
    let id: Id = name.parse().map_err(anyhow::Error::msg)?;
    anyhow::ensure!(registry.place.contains_key(&id), "there is no place {id}");
    Ok(Some(id))
}

/// The region named on the command line, or else the usual one. A place
/// that was named has its own region.
pub fn chosen_region(registry: &Registry, options: &Options) -> Result<Id> {
    if options.region.is_none()
        && let Some(place) = chosen_place(registry, options)?
    {
        return Ok(registry.place[&place].spec.standard.clone());
    }
    match &options.region {
        Some(name) => {
            let id: Id = name.parse().map_err(anyhow::Error::msg)?;
            anyhow::ensure!(registry.region.contains_key(&id), "there is no region {id}");
            Ok(id)
        }
        None => Ok(usual_region()),
    }
}

/// A new game as the command line asks for it.
pub fn new_clock(registry: &Registry, options: &Options, minute: u32) -> Result<clock::Clock> {
    let start = chosen_start(registry, options)?;
    let region = chosen_region(registry, options)?;
    let place = chosen_place(registry, options)?;
    let mut clock = clock::Clock::at(registry, &start, &region, place, Default::default(), minute)?;
    for path in &options.commands {
        script::run(registry, &mut clock, path)?;
    }
    clock.skip(registry, options.advance);
    Ok(clock)
}

pub fn chosen_tool(registry: &Registry, options: &Options) -> Result<Option<tools::Tool>> {
    options
        .tool
        .as_ref()
        .map(|name| {
            tools::Tool::named(registry, name).with_context(|| format!("there is no tool {name}"))
        })
        .transpose()
}

/// Shows the design named on the command line in the builder, if one was.
/// Returns whether it did.
pub fn open_design(hud: &mut hud::Hud, registry: &Registry, options: &Options) -> Result<bool> {
    let Some(name) = &options.design else {
        return Ok(false);
    };
    let id: Id = name.parse().map_err(anyhow::Error::msg)?;
    anyhow::ensure!(
        hud.build_preset(registry, &id),
        "there is no ready-made design {id}"
    );
    Ok(true)
}

fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let loaded = load(options)?;
    let (outcome, unreadable, art) = (loaded.outcome, loaded.unreadable, loaded.art);
    let mut choice = mods::Choice::default();
    for id in &options.enable_mods {
        choice.set(id, true);
    }
    let time = options.time.unwrap_or(12 * 60);
    let registry = &outcome.registry;
    let clock = new_clock(registry, options, time)?;
    // With a plan to look at, the picture is of planning mode.
    let in_plan = match options.plan {
        Some(plan) => Some(
            clock
                .game()
                .planned_world(registry, plan)
                .with_context(|| format!("there is no plan {plan}"))?,
        ),
        None => None,
    };
    let real = clock.game();
    let shown = in_plan.as_ref().map_or(real, |p| &p.game);
    let campus = shown.campus();
    let mut camera = scene::default_camera(campus, options.zoom.unwrap_or(2));
    camera.rotation = options.rotation;
    camera.center = options.center.unwrap_or(camera.center);
    let light = if options.day_night {
        daylight::at(clock.minute_of_day())
    } else {
        daylight::NOON
    };
    let tool = match options.tool.as_deref() {
        // The next rack or panel in the store, as a game would have it.
        Some(name @ ("rack" | "panel")) => {
            let found = tools::next_to_place(shown, name == "panel");
            Some(found.with_context(|| format!("there is no {name} in the store"))?)
        }
        _ => chosen_tool(registry, options)?,
    };
    let dragged = options.drag.map(|[a, b, c, d]| tools::Drag {
        from: (a, b),
        to: (c, d),
    });
    let preview = tool.as_ref().zip(dragged).and_then(|(tool, drag)| {
        let command = tools::command(shown, registry, tool, options.remove, drag, options.facing)?;
        let pointer = options.facing.is_none();
        Some(tools::preview(shown, registry, &command, pointer))
    });
    let mut hud = hud::Hud::new(&outcome, &unreadable);
    // A screenshot reads no player's folder, so this says where one would be.
    hud.offer_mods(loaded.installed, choice, "~/OpenDC/mods".to_owned());
    hud.demo = options.demo;
    // Only the blueprints that mods come with.
    let library = blueprints::Blueprints::new(None, registry);
    hud.show_blueprints(library.entries(), &library.broken);
    // English, as on a computer with no language set, unless one is asked for.
    let in_language = hud.set_language(registry, Some(options.language.as_deref().unwrap_or("en")));
    let world = hud::World {
        registry: &in_language,
        game: shown,
        real,
    };
    if let Some(plan) = options.plan {
        hud.choose_plan(plan);
    }
    hud.shown_link = options.show_cable;
    if let Some(tile) = options.hover {
        hud.preset_room(tile);
    }
    if let Some(gear) = options.why {
        hud.preset_why(gear);
    }
    // With the cabling window asked for too, the rack is what it works on.
    let cabling = options.open.contains(&hud::Screen::Cabling);
    if let Some(rack) = options.rack {
        if cabling {
            hud.cable_rack(&world, rack);
        } else {
            hud.preset_rack(rack, options.front, options.unit, &options.ports);
        }
    }
    let mut marks = preview.as_ref().map_or_else(Vec::new, |p| p.marks.clone());
    if options.heat {
        let mut under = hud::cooling::heat_marks(shown);
        under.append(&mut marks);
        marks = under;
    }
    marks.extend(hud.route_marks(&world, false));
    if cabling {
        marks.extend(hud.pick_marks(&world));
    }
    let life = site_life::observe(registry, shown, 0.0);
    let mut ghosts = preview.as_ref().map_or_else(Vec::new, |p| p.ghosts.clone());
    let mut plan_tags = Vec::new();
    for (id, plan) in real.plans() {
        if options.plan.is_some_and(|p| p != id) {
            continue;
        }
        let overlay = planmode::overlay(registry, real, plan);
        marks.extend(overlay.marks.iter().copied());
        if options.plan.is_none() {
            if let Some(tile) = overlay.anchor() {
                let map = scene::map_size(campus);
                plan_tags.push((id, scene::screen_point(&camera, map, options.size, tile)));
            }
            ghosts.extend(overlay.ghosts);
        }
    }
    let view = scene::View {
        style: shown.style(),
        walls: options.walls,
        light,
        hover: options.hover,
        marks: &marks,
        ghosts: &ghosts,
        life: &life,
        trays: true,
    };
    let mut frame = scene::build_frame(&art.sprites, campus, &camera, options.size, view);

    let scale = hud::scale(options.ui_scale, 1.0, options.size);
    if let Some(tab) = options.tab {
        hud.settings.show(tab);
    }
    if let Some(tab) = options.business_tab {
        hud.business.show(tab);
    }
    let backdrop = (options.menu == Some(hud::Menu::Main))
        .then(backdrop::decode)
        .flatten();
    if backdrop.is_some() {
        frame = Frame::new(art::BACKGROUND, 1);
        frame.set_backdrop(true);
    } else if options.menu == Some(hud::Menu::Pause) {
        frame.blur_here();
    }
    let mut ui = Ui::new(hud::TOOLBAR_HEIGHT, hud::STATUS_HEIGHT);
    ui.set_screen(hud::room(scale, options.size));
    for screen in &options.open {
        screen.open(&mut ui);
    }
    if options.open.contains(&hud::Screen::Tutorial) {
        hud.take_up_tutorial();
    }
    if options.open.contains(&hud::Screen::Saves) {
        let place = saves::place();
        hud.show_saves(saves::list(&place.folder), &place);
    }
    let interface_point = |(x, y): (i32, i32)| -> (i32, i32) {
        ((x as f32 / scale) as i32, (y as f32 / scale) as i32)
    };
    ui.pointer_moved(options.pointer.map(interface_point));
    if options.rack.is_some() && !cabling {
        hud::Screen::Rack.open(&mut ui);
    }
    if options.why.is_some() {
        hud::Screen::Why.open(&mut ui);
    }
    if open_design(&mut hud, &in_language, options)? {
        hud::Screen::Servers.open(&mut ui);
    }
    // A dragged tool shows its price where the drag ends.
    let drag_end = dragged.map(|drag| {
        let map = scene::map_size(campus);
        let (ox, oy) = camera.offset(map, options.size);
        let (x, y) = opendc_render::iso::project(map.rotate(camera.rotation, drag.to));
        let zoom = camera.zoom as i32;
        interface_point(((x as i32 + ox) * zoom, (y as i32 + oy) * zoom))
    });
    let info = hud::Info {
        planning: options
            .plan
            .and_then(|p| real.plan(p))
            .map(|p| p.name.clone()),
        show_plans: true,
        show_weather: true,
        global_notes: Vec::new(),
        keys: Default::default(),
        menu: options.menu,
        can_continue: true,
        language: options.language.clone(),
        pause_on_join: false,
        turn_with: settings::TurnWith::default(),
        plan_tags: plan_tags
            .into_iter()
            .map(|(id, (x, y))| (id, interface_point((x as i32, y as i32))))
            .collect(),
        jukebox: audio::Desk::open(Vec::new(), None, &Default::default(), true)
            .view(&Default::default()),
        date: clock.label(),
        cash: hud.cash_text(real.company()),
        levels: real.levels(),
        to_separate: 0,
        currency_choice: None,
        units_choice: None,
        speed: clock.speed(),
        walls: options.walls,
        day_night: options.day_night,
        heat: options.heat,
        scale_choice: options.ui_scale,
        graphics: Default::default(),
        autosave: Default::default(),
        alerts: Default::default(),
        money: real.company().cash,
        vision: Default::default(),
        fps: None,
        screen_sizes: Vec::new(),
        room_names: settings::RoomNames::default(),
        room_tags: hud::room_tags_of(&in_language, real, &camera, options.size, scale),
        rack_names: None,
        scale_percent: (scale * 100.0).round() as u16,
        scale_trial: Some(10),
        tile: options.hover,
        tool,
        remove: options.remove,
        shown: hud.shown_text(&world),
        quote: preview.as_ref().and_then(tools::Preview::label),
        moving: preview.as_ref().and_then(|p| p.moving),
        refused: None,
        notice: None,
        picking: false,
        pointer: drag_end.or_else(|| options.pointer.map(interface_point)),
    };
    let mut draw = |now, frame: &mut Frame| {
        ui.pass(Event::Idle, now, &art.interface.skin, frame, |pass| {
            hud.build(pass, &art.interface, &info, &world);
        });
    };
    // A first pass notes what the pointer is on, so that by the second its
    // tooltip is due.
    let mut first = Frame::new(art::BACKGROUND, 1);
    first.zoom = scale;
    draw(0, &mut first);
    frame.zoom = scale;
    draw(TOOLTIP_DELAY_MS, &mut frame);
    let image = render_offscreen_with(art.atlas, backdrop.as_ref(), options.size, &frame)?;
    write_png(path, &image)
}

/// The browser demo. There is no command line, and nothing is saved.
#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    // Only fails if a logger is there already.
    let _ = console_log::init_with_level(log::Level::Info);
    let started = cli::parse(std::iter::empty()).and_then(|mut options| {
        options.demo = true;
        app::run(options)
    });
    if let Err(error) = started {
        app::web::fail(&format!("{error:#}"));
    }
}

/// Logs to the terminal and, for a released game in a window, also to
/// `opendc.log` beside its settings, on every system. A panic is written there
/// with the version, the build and a backtrace, so a crash leaves a trace.
#[cfg(not(target_arch = "wasm32"))]
fn start_logging(window: bool) {
    let mut logger = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,opendc=info,opendc_render=info"),
    );
    if window && cfg!(not(debug_assertions)) {
        let file = saves::settings_file().with_file_name("opendc.log");
        let made = file.parent().map(std::fs::create_dir_all);
        if made.is_some_and(|m| m.is_ok())
            && let Ok(file) = File::create(file)
        {
            logger.target(env_logger::Target::Pipe(Box::new(Both(file))));
            let default = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |panic| {
                log::error!(
                    "OpenDC {} (build {}, commit {}) crashed: {panic}\n{}",
                    env!("CARGO_PKG_VERSION"),
                    option_env!("OPENDC_BUILD").unwrap_or("local"),
                    option_env!("OPENDC_COMMIT").unwrap_or("unknown"),
                    std::backtrace::Backtrace::force_capture()
                );
                default(panic);
            }));
        }
    }
    logger.init();
}

/// Writes the log to the file and to the terminal, if there is one.
#[cfg(not(target_arch = "wasm32"))]
struct Both(File);

#[cfg(not(target_arch = "wasm32"))]
impl std::io::Write for Both {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        // A closed or missing terminal must not stop the file from being written.
        let _ = std::io::stderr().write_all(bytes);
        self.0.write_all(bytes)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        self.0.flush()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<()> {
    let options = cli::parse(std::env::args().skip(1))?;
    start_logging(matches!(options.action, Action::Window));
    match &options.action {
        Action::Help => println!("{}", cli::HELP),
        Action::Version => println!("OpenDC {}", env!("CARGO_PKG_VERSION")),
        Action::Screenshot(path) => screenshot(&options, path)?,
        Action::CheckMods => mods::check(&options.mod_dirs)?,
        Action::CheckUpdate => update::command::check()?,
        Action::Update => update::command::update()?,
        Action::RollBack => update::command::roll_back()?,
        Action::UpdateManifest => update::command::manifest()?,
        Action::ExportMusic(folder) => audio::export(folder)?,
        Action::Window => {
            if let Err(error) = app::run(options) {
                // Where there is no terminal, the log is all there is.
                log::error!("{error:#}");
                return Err(error);
            }
        }
    }
    Ok(())
}
