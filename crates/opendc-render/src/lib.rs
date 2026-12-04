//! Isometric pixel-art rendering: projection, CPU images, a texture atlas and a
//! `wgpu` sprite batcher.

mod atlas;
mod frame;
mod gpu;
mod headless;
mod image;
pub mod iso;
pub mod rack;

pub use atlas::{Atlas, AtlasBuilder, SpriteId};
pub use frame::{Frame, Quad, WHITE, modulate};
pub use gpu::SpriteRenderer;
pub use headless::{render_offscreen, render_offscreen_with};
pub use image::{Image, Rgba};

pub use wgpu;
