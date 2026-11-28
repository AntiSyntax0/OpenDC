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
    let art = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/art");
    fs::create_dir_all(&art)?;
    let pictures = spritegen::installer::files();
    for picture in &pictures {
        let path = art.join(picture.name);
        fs::write(&path, &picture.bytes).with_context(|| format!("{}", path.display()))?;
    }
    println!("wrote {} pictures for the installers", pictures.len());
    Ok(())
}
