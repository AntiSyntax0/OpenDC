//! Packs sprites into one texture using simple shelves.

use anyhow::{Result, bail};

use crate::Image;

/// Handle to a sprite in an [`Atlas`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpriteId(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
pub struct AtlasBuilder {
    images: Vec<Image>,
}

impl AtlasBuilder {
    pub fn add(&mut self, image: Image) -> SpriteId {
        self.images.push(image);
        SpriteId(self.images.len() - 1)
    }

    /// Packs every sprite into a square `size` x `size` texture.
    pub fn build(self, size: u32) -> Result<Atlas> {
        let mut order: Vec<usize> = (0..self.images.len()).collect();
        // Stable sort: tallest first wastes the least shelf space.
        order.sort_by_key(|&i| std::cmp::Reverse(self.images[i].height()));

        let empty = Region {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
        let mut regions = vec![empty; self.images.len()];
        let mut texture = Image::new(size, size);
        let (mut x, mut y, mut shelf) = (0, 0, 0);
        for i in order {
            let image = &self.images[i];
            let (width, height) = (image.width(), image.height());
            if x + width > size {
                x = 0;
                y += shelf;
                shelf = 0;
            }
            if width > size || y + height > size {
                bail!("sprites do not fit in a {size}x{size} atlas");
            }
            texture.blit(image, x, y);
            regions[i] = Region {
                x,
                y,
                width,
                height,
            };
            x += width;
            shelf = shelf.max(height);
        }
        Ok(Atlas { texture, regions })
    }
}

pub struct Atlas {
    texture: Image,
    regions: Vec<Region>,
}

impl Atlas {
    pub(crate) fn texture(&self) -> &Image {
        &self.texture
    }

    pub(crate) fn region(&self, id: SpriteId) -> Region {
        self.regions[id.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, value: u8) -> Image {
        let mut image = Image::new(width, height);
        for y in 0..height {
            for x in 0..width {
                image.put(x, y, [value, value, value, 255]);
            }
        }
        image
    }

    #[test]
    fn packed_sprites_keep_their_pixels() {
        let mut builder = AtlasBuilder::default();
        let sizes = [(20, 8), (30, 30), (16, 16), (40, 4), (8, 25)];
        let ids: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(i, &(w, h))| builder.add(solid(w, h, i as u8 + 1)))
            .collect();
        let atlas = builder.build(64).unwrap();
        for (i, id) in ids.into_iter().enumerate() {
            let region = atlas.region(id);
            assert_eq!((region.width, region.height), sizes[i]);
            for y in region.y..region.y + region.height {
                for x in region.x..region.x + region.width {
                    assert_eq!(atlas.texture().get(x, y)[0], i as u8 + 1);
                }
            }
        }
    }

    #[test]
    fn overflow_is_an_error() {
        let mut builder = AtlasBuilder::default();
        builder.add(solid(40, 40, 1));
        builder.add(solid(40, 40, 2));
        assert!(builder.build(64).is_err());
    }
}
