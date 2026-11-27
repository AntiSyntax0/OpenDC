mod app;
mod art;
mod catalog;
mod cli;
mod clock;
mod daylight;
mod demo;
mod hud;
mod mods;
mod scene;
mod strings;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};
use opendc_data::LoadOutcome;
use opendc_render::{Frame, Image, render_offscreen};
use opendc_ui::{Event, TOOLTIP_DELAY_MS, Ui};

use crate::cli::{Action, Options};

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

/// Loads the mods and turns their sprites into an atlas. Also returns why any
/// mod files could not be read.
pub fn load() -> Result<(LoadOutcome, Vec<String>, art::Art)> {
    let (outcome, unreadable) = mods::load_bundled()?;
    let art = art::build(&outcome.registry)?;
    if !art.missing.is_empty() {
        log::warn!("sprites missing from the mods: {}", art.missing.join(", "));
    }
    Ok((outcome, unreadable, art))
}

fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let (outcome, unreadable, art) = load()?;
    let time = options.time.unwrap_or(12 * 60);
    let clock = clock::Clock::new(&outcome.registry, time)?;
    let mut camera = scene::default_camera(options.zoom.unwrap_or(2));
    camera.rotation = options.rotation;
    let light = if options.day_night {
        daylight::at(time)
    } else {
        daylight::NOON
    };
    let view = scene::View {
        walls: options.walls,
        light,
        animation_ms: 0,
        hover: options.hover,
    };
    let lot = demo::Lot::new();
    let mut frame = scene::build_frame(&art.sprites, &lot, &camera, options.size, view);

    let scale = hud::scale(options.ui_scale, 1.0, options.size);
    let mut ui = Ui::new(hud::TOOLBAR_HEIGHT, hud::STATUS_HEIGHT);
    ui.set_screen((
        (options.size.0 / scale) as i32,
        (options.size.1 / scale) as i32,
    ));
    for screen in &options.open {
        screen.open(&mut ui);
    }
    ui.pointer_moved(
        options
            .pointer
            .map(|(x, y)| (x / scale as i32, y / scale as i32)),
    );
    let mut hud = hud::Hud::new(&outcome, &unreadable);
    let info = hud::Info {
        date: clock.label(),
        cash: catalog::money(clock.cash()),
        speed: clock.speed(),
        walls: options.walls,
        day_night: options.day_night,
        scale_choice: options.ui_scale,
        tile: options.hover,
    };
    let mut draw = |now, frame: &mut Frame| {
        ui.pass(Event::Idle, now, &art.interface.skin, frame, |pass| {
            hud.build(pass, &art.interface, &info);
        });
    };
    // A first pass notes what the pointer is on, so that by the second its
    // tooltip is due.
    draw(0, &mut Frame::new(art::BACKGROUND, scale));
    frame.zoom = scale;
    draw(TOOLTIP_DELAY_MS, &mut frame);
    write_png(path, &render_offscreen(art.atlas, options.size, &frame)?)
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,opendc=info,opendc_render=info"),
    )
    .init();
    let options = cli::parse(std::env::args().skip(1))?;
    match &options.action {
        Action::Help => println!("{}", cli::HELP),
        Action::Version => println!("OpenDC {}", env!("CARGO_PKG_VERSION")),
        Action::Screenshot(path) => screenshot(&options, path)?,
        Action::CheckMods => mods::check(&options.mod_dirs)?,
        Action::Window => app::run(options)?,
    }
    Ok(())
}
