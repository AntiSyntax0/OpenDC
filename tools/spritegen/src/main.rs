use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use anyhow::{Context, Result};

fn main() -> Result<()> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/base");
    let output = spritegen::generate();
    fs::create_dir_all(base.join("sprites"))?;
    for sheet in &output.sheets {
        let path = base.join("sprites").join(format!("{}.png", sheet.name));
        let file = File::create(&path).with_context(|| format!("{}", path.display()))?;
        let mut file = BufWriter::new(file);
        let mut encoder = png::Encoder::new(&mut file, sheet.image.width(), sheet.image.height());
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(sheet.image.as_bytes())?;
        writer.finish()?;
        file.flush()?;
    }
    fs::write(base.join("data/sprites.toml"), &output.data)?;
    println!("wrote {} sheets", output.sheets.len());
    Ok(())
}
