mod app;
mod art;
mod cli;
mod mods;
mod scene;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};
use opendc_render::{Image, render_offscreen};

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

fn screenshot(options: &Options, path: &Path) -> Result<()> {
    let (atlas, sprites) = art::build()?;
    let mut camera = scene::default_camera(options.zoom.unwrap_or(2));
    camera.rotation = options.rotation;
    let frame = scene::build_frame(&sprites, &camera, options.size, options.hover);
    write_png(path, &render_offscreen(atlas, options.size, &frame)?)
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
