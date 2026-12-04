//! Rendering without a window, for screenshots and tests.

use anyhow::{Context, Result};

use crate::{Atlas, Frame, Image, SpriteRenderer};

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Renders one frame into a CPU image.
pub fn render_offscreen(atlas: Atlas, size: (u32, u32), frame: &Frame) -> Result<Image> {
    render_offscreen_with(atlas, None, size, frame)
}

/// The same, with a picture that the frame may ask to fill the screen with.
pub fn render_offscreen_with(
    atlas: Atlas,
    backdrop: Option<&Image>,
    size: (u32, u32),
    frame: &Frame,
) -> Result<Image> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    // Fall back to a software adapter on machines without a usable GPU.
    let request = |force_fallback_adapter| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter,
            ..Default::default()
        }))
    };
    let adapter = request(false)
        .or_else(|_| request(true))
        .context("no graphics adapter is available")?;
    let info = adapter.get_info();
    log::info!("rendering offscreen on {} ({:?})", info.name, info.backend);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .context("could not open the graphics device")?;

    let extent = wgpu::Extent3d {
        width: size.0,
        height: size.1,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen target"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let mut renderer = SpriteRenderer::new(&device, &queue, FORMAT, atlas);
    // For looking at the color modes without a window.
    if let Some(mode) = std::env::var("OPENDC_VISION")
        .ok()
        .and_then(|v| v.parse().ok())
    {
        renderer.set_vision(mode);
    }
    if let Some(image) = backdrop {
        renderer.set_backdrop(&device, &queue, image);
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render(&device, &queue, &view, size, frame);

    // Buffer rows must be padded to the copy alignment.
    let row = size.0 * 4;
    let padded = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(padded) * u64::from(size.1),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: None,
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);

    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .context("waiting for the GPU failed")?;
    receiver.recv()?.context("could not read back the image")?;
    let pixels = buffer
        .get_mapped_range(..)?
        .chunks_exact(padded as usize)
        .flat_map(|line| line[..row as usize].iter().copied())
        .collect();
    Ok(Image::from_bytes(size.0, size.1, pixels))
}
