//! The `wgpu` sprite batcher.

use crate::{Atlas, Frame, Image};

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    position: [f32; 2],
    size: [f32; 2],
    origin: [f32; 2],
    /// The part of the atlas shown, in texels.
    extent: [f32; 2],
    tint: [u8; 4],
    /// Screen pixels per art pixel.
    zoom: f32,
}

/// Whole-screen drawing: a picture that fills the screen, and a blur.
struct ScreenPass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// What each of the three uses of the pass is told.
    params: [wgpu::Buffer; 3],
}

impl ScreenPass {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("screen.wgsl"));
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("screen bindings"),
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("screen pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("screen pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("screen sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("screen parameters"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Self {
            pipeline,
            layout,
            sampler,
            params,
        }
    }

    /// Something to draw with: the parameters of use `which`, and a picture.
    fn bind(
        &self,
        device: &wgpu::Device,
        which: usize,
        view: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen bindings"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.params[which].as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }
}

/// The picture behind the main menu, on the graphics card.
struct Backdrop {
    bind: wgpu::BindGroup,
    size: (u32, u32),
}

/// Two screens' worth of room for blurring what has been drawn.
struct Scenes {
    size: (u32, u32),
    format: wgpu::TextureFormat,
    first: wgpu::TextureView,
    second: wgpu::TextureView,
    /// Reads the first to blur sideways, and the second to blur up and down.
    sideways: wgpu::BindGroup,
    up_down: wgpu::BindGroup,
}

/// How strongly the picture under the pause menu is blurred and darkened.
const DIM: f32 = 0.7;

fn begin<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &'a wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("sprites"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

pub struct SpriteRenderer {
    format: wgpu::TextureFormat,
    screen: ScreenPass,
    backdrop: Option<Backdrop>,
    scenes: Option<Scenes>,
    atlas: Atlas,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    view_buffer: wgpu::Buffer,
    instances: wgpu::Buffer,
    capacity: usize,
    vision: f32,
}

const INITIAL_CAPACITY: usize = 4096;

fn instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite instances"),
        size: (capacity * size_of::<Instance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

impl SpriteRenderer {
    /// `format` should be a non-sRGB format so palette colors pass through
    /// unchanged.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        atlas: Atlas,
    ) -> Self {
        let image = atlas.texture();
        let size = wgpu::Extent3d {
            width: image.width(),
            height: image.height(),
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("sprite atlas"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            image.as_bytes(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width() * 4),
                rows_per_image: None,
            },
            size,
        );
        let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view uniform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(wgpu::include_wgsl!("sprite.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sprite bindings"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sprite bindings"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &texture.create_view(&wgpu::TextureViewDescriptor::default()),
                    ),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2,
                        4 => Unorm8x4, 5 => Float32
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            format,
            screen: ScreenPass::new(device, format),
            backdrop: None,
            scenes: None,
            atlas,
            pipeline,
            bind_group,
            view_buffer,
            instances: instance_buffer(device, INITIAL_CAPACITY),
            capacity: INITIAL_CAPACITY,
            vision: 0.0,
        }
    }

    /// How the colors are changed for the player's eyes: 0 as drawn, 1 and 2
    /// shift reds and greens, or blues, to colors that can be told apart, and
    /// 3 raises the contrast.
    pub fn set_vision(&mut self, mode: u32) {
        self.vision = mode as f32;
    }

    /// Gives the renderer a picture to fill the screen with when a frame asks
    /// for it.
    pub fn set_backdrop(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, image: &Image) {
        let size = wgpu::Extent3d {
            width: image.width(),
            height: image.height(),
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("backdrop"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            image.as_bytes(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(image.width() * 4),
                rows_per_image: None,
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.backdrop = Some(Backdrop {
            bind: self.screen.bind(device, 0, &view),
            size: (image.width(), image.height()),
        });
    }

    /// Whether there is a backdrop to draw.
    pub fn has_backdrop(&self) -> bool {
        self.backdrop.is_some()
    }

    fn scenes(&mut self, device: &wgpu::Device, viewport: (u32, u32)) -> &Scenes {
        let current = self
            .scenes
            .as_ref()
            .is_some_and(|s| s.size == viewport && s.format == self.format);
        if !current {
            let make = || {
                device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("blur target"),
                    size: wgpu::Extent3d {
                        width: viewport.0.max(1),
                        height: viewport.1.max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
            };
            let first = make().create_view(&wgpu::TextureViewDescriptor::default());
            let second = make().create_view(&wgpu::TextureViewDescriptor::default());
            self.scenes = Some(Scenes {
                size: viewport,
                format: self.format,
                sideways: self.screen.bind(device, 1, &first),
                up_down: self.screen.bind(device, 2, &second),
                first,
                second,
            });
        }
        self.scenes.as_ref().expect("just made")
    }

    /// Records and submits one frame into `target`, which is `viewport`
    /// physical pixels in size.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        viewport: (u32, u32),
        frame: &Frame,
    ) {
        let view = [viewport.0 as f32, viewport.1 as f32, self.vision, 0.0];
        queue.write_buffer(&self.view_buffer, 0, bytemuck::cast_slice(&view));

        let instances: Vec<Instance> = frame
            .quads()
            .iter()
            .map(|quad| {
                let region = self.atlas.region(quad.sprite);
                let natural = (region.width as f32, region.height as f32);
                let (size, extent) = match quad.stretch {
                    Some((w, h)) => ((w as f32, h as f32), (1.0, 1.0)),
                    None => (natural, natural),
                };
                Instance {
                    position: [quad.x as f32, quad.y as f32],
                    size: [size.0, size.1],
                    origin: [region.x as f32, region.y as f32],
                    extent: [extent.0, extent.1],
                    tint: quad.tint,
                    zoom: quad.zoom,
                }
            })
            .collect();
        if instances.len() > self.capacity {
            self.capacity = instances.len().next_power_of_two();
            self.instances = instance_buffer(device, self.capacity);
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));

        let [r, g, b, a] = frame.clear.map(|c| f64::from(c) / 255.0);
        let clear = wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a });
        let (width, height) = (viewport.0 as f32, viewport.1 as f32);
        let backdrop = frame.backdrop() && self.backdrop.is_some();
        if let (true, Some(back)) = (backdrop, &self.backdrop) {
            let (w, h) = (back.size.0 as f32, back.size.1 as f32);
            let params = [width, height, w, h, 0.0, 0.0, 1.0, 0.0];
            queue.write_buffer(&self.screen.params[0], 0, bytemuck::cast_slice(&params));
        }
        let split = frame
            .blur_at()
            .filter(|_| !backdrop)
            .map(|at| at.min(instances.len()));
        if split.is_some() {
            // Wider than the screen is high, so that it looks the same at
            // any size: the taps are this far apart.
            let step = (height / 270.0).max(1.0);
            let sideways = [width, height, 1.0, 1.0, step, 0.0, 1.0, 1.0];
            let up_down = [width, height, 1.0, 1.0, 0.0, step, DIM, 1.0];
            queue.write_buffer(&self.screen.params[1], 0, bytemuck::cast_slice(&sideways));
            queue.write_buffer(&self.screen.params[2], 0, bytemuck::cast_slice(&up_down));
            self.scenes(device, viewport);
        }

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let sprites = |pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<u32>| {
            if !range.is_empty() {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_vertex_buffer(0, self.instances.slice(..));
                pass.draw(0..4, range);
            }
        };
        let screen = |pass: &mut wgpu::RenderPass<'_>, bind: &wgpu::BindGroup| {
            pass.set_pipeline(&self.screen.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.draw(0..3, 0..1);
        };
        let count = instances.len() as u32;
        match (split, &self.scenes) {
            (Some(at), Some(scenes)) => {
                let at = at as u32;
                {
                    let mut pass = begin(&mut encoder, &scenes.first, clear);
                    sprites(&mut pass, 0..at);
                }
                {
                    let mut pass = begin(&mut encoder, &scenes.second, wgpu::LoadOp::Load);
                    screen(&mut pass, &scenes.sideways);
                }
                {
                    let mut pass = begin(&mut encoder, target, wgpu::LoadOp::Load);
                    screen(&mut pass, &scenes.up_down);
                    sprites(&mut pass, at..count);
                }
            }
            _ => {
                let mut pass = begin(&mut encoder, target, clear);
                if let (true, Some(back)) = (backdrop, &self.backdrop) {
                    screen(&mut pass, &back.bind);
                }
                sprites(&mut pass, 0..count);
            }
        }
        queue.submit([encoder.finish()]);
    }
}
