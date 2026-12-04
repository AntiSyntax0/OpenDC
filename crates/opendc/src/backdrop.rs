//! The picture behind the main menu.

use opendc_render::Image;

/// The picture, as it is kept in the game.
const JPEG: &[u8] = include_bytes!("../../../packaging/art/main-menu.jpg");

/// The picture as pixels, or none if it cannot be read.
pub fn decode() -> Option<Image> {
    let mut decoder = jpeg_decoder::Decoder::new(JPEG);
    let pixels = decoder.decode().ok()?;
    let info = decoder.info()?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    let rgba = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        jpeg_decoder::PixelFormat::L8 => pixels.iter().flat_map(|&p| [p, p, p, 255]).collect(),
        _ => return None,
    };
    Some(Image::from_bytes(width, height, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_can_be_read() {
        let image = decode().expect("the menu picture decodes");
        assert!(image.width() > 1000 && image.height() > 500);
    }
}
