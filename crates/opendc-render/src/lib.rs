//! Isometric pixel-art rendering: projection, CPU images, a texture atlas and a
//! `wgpu` sprite batcher.

mod atlas;
mod gpu;
mod headless;
mod image;
pub mod iso;
pub mod rack;

pub use atlas::{Atlas, AtlasBuilder, SpriteId};
pub use gpu::{Frame, SpriteRenderer, WHITE, modulate};
pub use headless::render_offscreen;
pub use image::{Image, Rgba};

pub use wgpu;
