//! Decoding mod images, with limits because they come from strangers.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;

use crate::ModSource;

const MAX_SIDE: u32 = 2048;
/// Limit for all sprite sheets together, which bounds memory use.
const MAX_TOTAL_PIXELS: u64 = 4 * 2048 * 2048;

/// A decoded image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

impl Picture {
    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Tightly packed RGBA rows, top to bottom.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Reads any PNG as 8-bit RGBA.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let fail = |e: png::DecodingError| format!("is not a usable PNG: {e}");
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let header = decoder.read_header_info().map_err(fail)?;
        let (width, height) = (header.width, header.height);
        if width > MAX_SIDE || height > MAX_SIDE {
            return Err(format!("is larger than {MAX_SIDE}x{MAX_SIDE}"));
        }
        let mut reader = decoder.read_info().map_err(fail)?;
        let size = reader.output_buffer_size().ok_or("is too large")?;
        let mut buffer = vec![0; size];
        let info = reader.next_frame(&mut buffer).map_err(fail)?;
        buffer.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => buffer,
            png::ColorType::GrayscaleAlpha => buffer
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            other => return Err(format!("has the unsupported color type {other:?}")),
        };
        if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            return Err("has an unexpected size".into());
        }
        Ok(Self {
            width,
            height,
            rgba: Arc::new(rgba),
        })
    }
}

/// Remembers decoded files while the loader retries.
#[derive(Default)]
pub(crate) struct PictureCache(BTreeMap<(String, String), Picture>);

impl PictureCache {
    /// Resolves an `[[image]]` entry written by `mod_id`, adding its size to
    /// `pixels`.
    pub(crate) fn load(
        &mut self,
        source: &ModSource,
        mod_id: &str,
        table: &toml::Table,
        pixels: &mut u64,
    ) -> Result<Picture, String> {
        let file = match table.get("file") {
            Some(toml::Value::String(file)) if table.len() == 1 => file,
            _ => return Err("an image has exactly one field, 'file'".into()),
        };
        let key = (mod_id.to_owned(), file.clone());
        let picture = match self.0.get(&key) {
            Some(found) => found.clone(),
            None => {
                let bytes = source.images.get(file).ok_or_else(|| {
                    format!("the mod has no file '{file}' (images are .png files under sprites/)")
                })?;
                let decoded = Picture::decode(bytes).map_err(|e| format!("{file} {e}"))?;
                self.0.insert(key, decoded.clone());
                decoded
            }
        };
        *pixels += u64::from(picture.width) * u64::from(picture.height);
        if *pixels > MAX_TOTAL_PIXELS {
            return Err("the mods' images are too large together".into());
        }
        Ok(picture)
    }
}
