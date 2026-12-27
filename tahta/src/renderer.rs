//! wgpu drawing pipeline tuned for minimum touch-to-photon latency:
//! no VSync wait when the platform allows it, a single frame of latency,
//! and dynamically-resized vertex/index buffers so a whole frame's stroke
//! geometry can be pushed to the GPU in one write.
//!
//! Two pipelines share one render pass: a standard alpha-blended one for
//! ink/UI, and a Max-blended one for the highlighter brush — Max blend
//! means overlapping highlighter geometry (self-overlap at stroke joints,
//! or two highlighter strokes crossing) never accumulates past one layer's
//! opacity, so the marked text underneath never gets progressively darker.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use wgpu::util::DeviceExt;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::board::PdfImage;

/// A placed picture as drawn this frame: image + screen-space
/// (top-left, size).
pub type ScreenPicture = (std::sync::Arc<PdfImage>, Vec2, Vec2);

/// Pictures the vertex buffer holds before it has to grow.
const PICTURE_CAPACITY: usize = 8;
use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::stroke::Vertex;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct Uniforms {
    screen_size: [f32; 2],
    _padding: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct TexVertex {
    position: [f32; 2],
    uv: [f32; 2],
}

/// Matches `shader.wgsl`'s `MagnifierUniforms` — `center`+`radius` in
/// screen pixels, `zoom` the same factor `magnifier.rs` uses.
#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
struct MagnifierUniforms {
    center: [f32; 2],
    radius: f32,
    zoom: f32,
}

impl TexVertex {
    const ATTRIBS: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2];

    fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<TexVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRIBS,
        }
    }
}

/// Growth factor applied when a dynamic buffer needs to be reallocated, to
/// amortize reallocation cost across frames instead of resizing every time
/// stroke geometry grows by one vertex.
const BUFFER_GROWTH_FACTOR: u64 = 2;

/// A GPU buffer that grows (never shrinks) to fit whatever's written to it
/// each frame — used for both the vertex and index streams, for both the
/// normal and highlighter draw batches.
struct DynamicBuffer {
    buffer: wgpu::Buffer,
    capacity_bytes: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl DynamicBuffer {
    fn new(device: &wgpu::Device, label: &'static str, usage: wgpu::BufferUsages, initial_capacity_bytes: u64) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: initial_capacity_bytes,
            usage,
            mapped_at_creation: false,
        });
        Self { buffer, capacity_bytes: initial_capacity_bytes, usage, label }
    }

    fn ensure_capacity(&mut self, device: &wgpu::Device, needed_bytes: u64) {
        if needed_bytes <= self.capacity_bytes {
            return;
        }
        self.capacity_bytes = needed_bytes * BUFFER_GROWTH_FACTOR;
        self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(self.label),
            size: self.capacity_bytes,
            usage: self.usage,
            mapped_at_creation: false,
        });
    }
}

/// One draw batch's GPU-side geometry buffers.
struct Batch {
    vertex: DynamicBuffer,
    index: DynamicBuffer,
}

impl Batch {
    fn new(device: &wgpu::Device, name: &'static str) -> Self {
        Self {
            vertex: DynamicBuffer::new(
                device,
                name,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                4096 * std::mem::size_of::<Vertex>() as u64,
            ),
            index: DynamicBuffer::new(
                device,
                name,
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                8192 * std::mem::size_of::<u32>() as u64,
            ),
        }
    }

    /// Generic over the vertex type so this one buffer-management struct
    /// serves both `Vertex` (ink/UI) and `GlyphVertex` (text box text)
    /// batches — `DynamicBuffer` only ever sees raw bytes either way.
    fn upload<V: Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, vertices: &[V], indices: &[u32]) {
        self.vertex.ensure_capacity(device, (vertices.len() * std::mem::size_of::<V>()) as u64);
        self.index.ensure_capacity(device, (indices.len() * std::mem::size_of::<u32>()) as u64);
        if !vertices.is_empty() {
            queue.write_buffer(&self.vertex.buffer, 0, bytemuck::cast_slice(vertices));
        }
        if !indices.is_empty() {
            queue.write_buffer(&self.index.buffer, 0, bytemuck::cast_slice(indices));
        }
    }

    fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipeline: &'a wgpu::RenderPipeline, bind_group: &'a wgpu::BindGroup, index_count: u32) {
        self.draw_range(pass, pipeline, bind_group, 0..index_count);
    }

    /// Like `draw`, but only `range` of the index buffer — used to split
    /// the normal batch into its "page content" prefix (magnifiable) and
    /// "UI chrome" suffix (see `render`'s `content_index_count` param)
    /// without needing two separate GPU buffers.
    fn draw_range<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pipeline: &'a wgpu::RenderPipeline, bind_group: &'a wgpu::BindGroup, range: std::ops::Range<u32>) {
        if range.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex.buffer.slice(..));
        pass.set_index_buffer(self.index.buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(range, 0, 0..1);
    }
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    normal_pipeline: wgpu::RenderPipeline,
    highlighter_pipeline: wgpu::RenderPipeline,
    page_pipeline: wgpu::RenderPipeline,

    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,

    normal_batch: Batch,
    highlighter_batch: Batch,

    page_texture_bgl: wgpu::BindGroupLayout,
    page_sampler: wgpu::Sampler,
    /// One GPU texture per distinct PDF page seen so far, keyed by
    /// `PdfImage::id` — paging back and forth never re-uploads.
    page_textures: HashMap<u64, (wgpu::Texture, wgpu::BindGroup)>,
    page_quad_vertex: wgpu::Buffer,
    page_quad_index: wgpu::Buffer,
    /// Four vertices per placed picture (`board::Picture`), drawn with
    /// `page_quad_index` and a base vertex; grown when a page has more.
    picture_vertex: wgpu::Buffer,
    picture_capacity: usize,

    /// Offscreen render target the whole "page content" (background/page
    /// image/ink, not UI chrome) is re-rendered into every frame the
    /// magnifier is open, so its lens can sample real pixels — see
    /// `magnifier.rs` and `shader.wgsl::fs_magnifier`. Recreated on
    /// resize (sized to match the swapchain).
    content_texture: wgpu::Texture,
    content_view: wgpu::TextureView,
    content_bind_group: wgpu::BindGroup,

    /// Offscreen layer the highlighter batch is Max-blended into (cleared
    /// transparent every frame), then alpha-composited over the page
    /// background as one full-screen quad: overlapping marker strokes
    /// never stack up darker, yet the marker stays translucent instead of
    /// replacing the board color underneath it.
    highlight_texture: wgpu::Texture,
    highlight_view: wgpu::TextureView,
    highlight_bind_group: wgpu::BindGroup,
    highlight_composite_pipeline: wgpu::RenderPipeline,
    screen_quad_vertex: wgpu::Buffer,

    magnifier_pipeline: wgpu::RenderPipeline,
    magnifier_uniform_buffer: wgpu::Buffer,
    magnifier_uniform_bind_group: wgpu::BindGroup,
    magnifier_quad_vertex: wgpu::Buffer,

    /// Real-font text (currently just `textbox.rs`) — a single-channel
    /// coverage atlas filled from `font_atlas.rs` (`upload_glyphs`),
    /// sampled through its own alpha-blended pipeline since it's drawn
    /// as arbitrary glyph quads, not the fixed page/magnifier quad.
    glyph_pipeline: wgpu::RenderPipeline,
    glyph_batch: Batch,
    glyph_atlas_texture: wgpu::Texture,
    glyph_bind_group: wgpu::BindGroup,
}

impl Renderer {
    pub async fn new(window: Arc<Window>, font_atlas: &FontAtlas) -> Self {
        let size = window.inner_size();

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let surface = instance
            .create_surface(window)
            .expect("failed to create wgpu surface");

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .expect("no suitable GPU adapter found");

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("tahta_device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                },
                None,
            )
            .await
            .expect("failed to acquire wgpu device");

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .find(|f| f.is_srgb())
            .copied()
            .unwrap_or(surface_caps.formats[0]);

        // Prefer Mailbox (low-latency triple buffering, no tearing), then
        // Immediate (no wait at all, tearing possible), falling back to
        // whatever the platform actually supports.
        let present_mode = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
            .into_iter()
            .find(|mode| surface_caps.present_modes.contains(mode))
            .unwrap_or(surface_caps.present_modes[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tahta_uniform_buffer"),
            contents: bytemuck::bytes_of(&Uniforms {
                screen_size: [config.width as f32, config.height as f32],
                _padding: [0.0; 2],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("tahta_uniform_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    // VERTEX for the position transform every pipeline
                    // does; FRAGMENT too because `fs_magnifier` also reads
                    // `screen_size` to convert a source pixel position
                    // into the content texture's UV space.
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tahta_uniform_bind_group"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tahta_pipeline_layout"),
            bind_group_layouts: &[&uniform_bind_group_layout],
            push_constant_ranges: &[],
        });

        let primitive = wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        };

        let make_pipeline = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    buffers: &[Vertex::layout()],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: surface_format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive,
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
            })
        };

        let normal_pipeline = make_pipeline("tahta_normal_pipeline", wgpu::BlendState::ALPHA_BLENDING);

        let max_component = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Max,
        };
        let highlighter_pipeline = make_pipeline(
            "tahta_highlighter_pipeline",
            wgpu::BlendState { color: max_component, alpha: max_component },
        );

        let normal_batch = Batch::new(&device, "tahta_normal_batch");
        let highlighter_batch = Batch::new(&device, "tahta_highlighter_batch");

        let page_texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tahta_page_texture_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let page_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tahta_page_pipeline_layout"),
            bind_group_layouts: &[&uniform_bind_group_layout, &page_texture_bgl],
            push_constant_ranges: &[],
        });

        let page_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tahta_page_pipeline"),
            layout: Some(&page_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_tex",
                buffers: &[TexVertex::layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_tex",
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });

        let page_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("tahta_page_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let page_quad_vertex = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tahta_page_quad_vertex"),
            size: 4 * std::mem::size_of::<TexVertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let page_quad_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tahta_page_quad_index"),
            contents: bytemuck::cast_slice(&[0u32, 1, 2, 2, 1, 3]),
            usage: wgpu::BufferUsages::INDEX,
        });

        let picture_vertex = Self::create_picture_buffer(&device, PICTURE_CAPACITY);

        let (content_texture, content_view, content_bind_group) =
            Self::create_content_texture(&device, &page_texture_bgl, &page_sampler, surface_format, config.width, config.height);
        let (highlight_texture, highlight_view, highlight_bind_group) =
            Self::create_content_texture(&device, &page_texture_bgl, &page_sampler, surface_format, config.width, config.height);
        let highlight_composite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tahta_highlight_composite_pipeline"),
            layout: Some(&page_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_tex",
                buffers: &[TexVertex::layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_tex",
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let screen_quad_vertex = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tahta_screen_quad_vertex"),
            size: 4 * std::mem::size_of::<TexVertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let magnifier_uniform_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tahta_magnifier_uniform_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let magnifier_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tahta_magnifier_uniform_buffer"),
            size: std::mem::size_of::<MagnifierUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let magnifier_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tahta_magnifier_uniform_bind_group"),
            layout: &magnifier_uniform_bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: magnifier_uniform_buffer.as_entire_binding() }],
        });

        let magnifier_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tahta_magnifier_pipeline_layout"),
            bind_group_layouts: &[&uniform_bind_group_layout, &page_texture_bgl, &magnifier_uniform_bgl],
            push_constant_ranges: &[],
        });
        let magnifier_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tahta_magnifier_pipeline"),
            layout: Some(&magnifier_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_tex",
                buffers: &[TexVertex::layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_magnifier",
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let magnifier_quad_vertex = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tahta_magnifier_quad_vertex"),
            size: 4 * std::mem::size_of::<TexVertex>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Font atlas: `upload_glyphs` fills it as texts need new glyphs. A
        // single-channel coverage texture reusing `page_texture_bgl`'s
        // shape (texture_2d<f32> + sampler — the layout doesn't care that
        // this one's R8Unorm instead of Rgba8UnormSrgb).
        let glyph_atlas_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tahta_glyph_atlas_texture"),
            size: wgpu::Extent3d { width: font_atlas.size().0, height: font_atlas.size().1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let glyph_atlas_view = glyph_atlas_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let glyph_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tahta_glyph_bind_group"),
            layout: &page_texture_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&glyph_atlas_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&page_sampler) },
            ],
        });

        let glyph_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("tahta_glyph_pipeline_layout"),
            bind_group_layouts: &[&uniform_bind_group_layout, &page_texture_bgl],
            push_constant_ranges: &[],
        });
        let glyph_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tahta_glyph_pipeline"),
            layout: Some(&glyph_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_glyph",
                buffers: &[GlyphVertex::layout()],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_glyph",
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive,
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
        });
        let glyph_batch = Batch::new(&device, "tahta_glyph_batch");

        Self {
            surface,
            device,
            queue,
            config,
            normal_pipeline,
            highlighter_pipeline,
            page_pipeline,
            uniform_buffer,
            uniform_bind_group,
            normal_batch,
            highlighter_batch,
            page_texture_bgl,
            page_sampler,
            page_textures: HashMap::new(),
            page_quad_vertex,
            page_quad_index,
            picture_vertex,
            picture_capacity: PICTURE_CAPACITY,
            content_texture,
            content_view,
            content_bind_group,
            highlight_texture,
            highlight_view,
            highlight_bind_group,
            highlight_composite_pipeline,
            screen_quad_vertex,
            magnifier_pipeline,
            magnifier_uniform_buffer,
            magnifier_uniform_bind_group,
            magnifier_quad_vertex,
            glyph_pipeline,
            glyph_batch,
            glyph_atlas_texture,
            glyph_bind_group,
        }
    }

    /// Creates (or, on resize, recreates) the offscreen "content" texture
    /// the magnifier lens samples from — sized to match the swapchain so
    /// its pixel coordinates line up 1:1 with `Uniforms::screen_size`.
    fn create_content_texture(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, wgpu::BindGroup) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tahta_content_texture"),
            size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tahta_content_bind_group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        (texture, view, bind_group)
    }

    /// Uploads `image` to the GPU the first time it's seen; subsequent
    /// calls with the same `PdfImage::id` reuse the cached texture.
    fn ensure_page_texture(&mut self, image: &PdfImage) -> &wgpu::BindGroup {
        if !self.page_textures.contains_key(&image.id) {
            let size = wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 };
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("tahta_page_texture"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &image.rgba,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * image.width),
                    rows_per_image: Some(image.height),
                },
                size,
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("tahta_page_bind_group"),
                layout: &self.page_texture_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.page_sampler) },
                ],
            });
            self.page_textures.insert(image.id, (texture, bind_group));
        }
        &self.page_textures[&image.id].1
    }


    fn create_picture_buffer(device: &wgpu::Device, quads: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tahta_picture_vertex"),
            size: (quads * 4 * std::mem::size_of::<TexVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Draws the placed pictures (already uploaded by `render`).
    fn draw_pictures<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, pictures: &[ScreenPicture]) {
        if pictures.is_empty() {
            return;
        }
        pass.set_pipeline(&self.page_pipeline);
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        pass.set_vertex_buffer(0, self.picture_vertex.slice(..));
        pass.set_index_buffer(self.page_quad_index.slice(..), wgpu::IndexFormat::Uint32);
        for (i, (image, _, _)) in pictures.iter().enumerate() {
            pass.set_bind_group(1, &self.page_textures[&image.id].1, &[]);
            pass.draw_indexed(0..6, (i * 4) as i32, 0..1);
        }
    }

    pub fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        self.config.width = new_size.width;
        self.config.height = new_size.height;
        self.surface.configure(&self.device, &self.config);

        let (texture, view, bind_group) = Self::create_content_texture(
            &self.device,
            &self.page_texture_bgl,
            &self.page_sampler,
            self.config.format,
            self.config.width,
            self.config.height,
        );
        self.content_texture = texture;
        self.content_view = view;
        self.content_bind_group = bind_group;

        let (texture, view, bind_group) = Self::create_content_texture(
            &self.device,
            &self.page_texture_bgl,
            &self.page_sampler,
            self.config.format,
            self.config.width,
            self.config.height,
        );
        self.highlight_texture = texture;
        self.highlight_view = view;
        self.highlight_bind_group = bind_group;
    }

    /// Uploads and draws one frame: `normal` covers ink/UI (standard alpha
    /// blend) and `highlighter` covers Highlighter-brush strokes (Max
    /// blended into their own layer so marker strokes never darken each
    /// other, then composited translucently). `content_ranges`
    /// is `(background, content)`: the first `background` of `normal`'s
    /// indices are the opaque page background, drawn before the
    /// highlighter (drawing it after would hide every marker stroke); up
    /// to `content` they are the rest of the page content (ink, tool
    /// previews), drawn after it so ink sits on top of the marker; the
    /// remainder is UI chrome — see `input_handler.rs::collect_geometry`.
    /// When
    /// `magnifier_lens` is `Some((center, radius, zoom))`, the page content
    /// (page image + highlighter + that content prefix) is re-rendered into
    /// an offscreen texture first, then sampled into the lens circle
    /// between the content and chrome portions of the main pass — real
    /// pixels, not re-scaled vectors (see `magnifier.rs`).
    /// Copies newly rasterized glyphs to the GPU; `true` when the frame has
    /// to be drawn again (the atlas filled up and starts over).
    pub fn upload_glyphs(&self, font_atlas: &FontAtlas) -> bool {
        let (width, _) = font_atlas.size();
        font_atlas.upload(|row, rows, pixels| {
            self.queue.write_texture(
                wgpu::ImageCopyTexture { texture: &self.glyph_atlas_texture, mip_level: 0, origin: wgpu::Origin3d { x: 0, y: row, z: 0 }, aspect: wgpu::TextureAspect::All },
                pixels,
                wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: Some(rows) },
                wgpu::Extent3d { width, height: rows, depth_or_array_layers: 1 },
            );
        })
    }

    pub fn render(
        &mut self,
        normal: (&[Vertex], &[u32]),
        highlighter: (&[Vertex], &[u32]),
        glyph: (&[GlyphVertex], &[u32]),
        content_ranges: (usize, usize),
        layers: &[(usize, usize)],
        page_image: Option<&PdfImage>,
        pictures: &[ScreenPicture],
        magnifier_lens: Option<(Vec2, f32, f32)>,
    ) -> Result<(), wgpu::SurfaceError> {
        let (background_index_count, content_index_count) = content_ranges;
        let output = self.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        self.queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms {
                screen_size: [self.config.width as f32, self.config.height as f32],
                _padding: [0.0; 2],
            }),
        );

        self.normal_batch.upload(&self.device, &self.queue, normal.0, normal.1);
        self.highlighter_batch.upload(&self.device, &self.queue, highlighter.0, highlighter.1);
        let has_highlight = !highlighter.1.is_empty();
        if has_highlight {
            let (w, h) = (self.config.width as f32, self.config.height as f32);
            let verts = [
                TexVertex { position: [0.0, 0.0], uv: [0.0, 0.0] },
                TexVertex { position: [0.0, h], uv: [0.0, 1.0] },
                TexVertex { position: [w, 0.0], uv: [1.0, 0.0] },
                TexVertex { position: [w, h], uv: [1.0, 1.0] },
            ];
            self.queue.write_buffer(&self.screen_quad_vertex, 0, bytemuck::cast_slice(&verts));
        }
        self.glyph_batch.upload(&self.device, &self.queue, glyph.0, glyph.1);

        if let Some(image) = page_image {
            self.ensure_page_texture(image);
            let screen_size = Vec2::new(self.config.width as f32, self.config.height as f32);
            let (top_left, size) = crate::board::letterbox_rect(image.width, image.height, screen_size);
            let verts = [
                TexVertex { position: [top_left.x, top_left.y], uv: [0.0, 0.0] },
                TexVertex { position: [top_left.x, top_left.y + size.y], uv: [0.0, 1.0] },
                TexVertex { position: [top_left.x + size.x, top_left.y], uv: [1.0, 0.0] },
                TexVertex { position: [top_left.x + size.x, top_left.y + size.y], uv: [1.0, 1.0] },
            ];
            self.queue.write_buffer(&self.page_quad_vertex, 0, bytemuck::cast_slice(&verts));
        }

        if !pictures.is_empty() {
            if pictures.len() > self.picture_capacity {
                self.picture_capacity = pictures.len().next_power_of_two();
                self.picture_vertex = Self::create_picture_buffer(&self.device, self.picture_capacity);
            }
            let mut verts = Vec::with_capacity(pictures.len() * 4);
            for (image, tl, size) in pictures {
                self.ensure_page_texture(image);
                verts.extend_from_slice(&[
                    TexVertex { position: [tl.x, tl.y], uv: [0.0, 0.0] },
                    TexVertex { position: [tl.x, tl.y + size.y], uv: [0.0, 1.0] },
                    TexVertex { position: [tl.x + size.x, tl.y], uv: [1.0, 0.0] },
                    TexVertex { position: [tl.x + size.x, tl.y + size.y], uv: [1.0, 1.0] },
                ]);
            }
            self.queue.write_buffer(&self.picture_vertex, 0, bytemuck::cast_slice(&verts));
        }

        if let Some((center, radius, zoom)) = magnifier_lens {
            self.queue.write_buffer(
                &self.magnifier_uniform_buffer,
                0,
                bytemuck::bytes_of(&MagnifierUniforms { center: [center.x, center.y], radius, zoom }),
            );
            let verts = [
                TexVertex { position: [center.x - radius, center.y - radius], uv: [0.0, 0.0] },
                TexVertex { position: [center.x - radius, center.y + radius], uv: [0.0, 1.0] },
                TexVertex { position: [center.x + radius, center.y - radius], uv: [1.0, 0.0] },
                TexVertex { position: [center.x + radius, center.y + radius], uv: [1.0, 1.0] },
            ];
            self.queue.write_buffer(&self.magnifier_quad_vertex, 0, bytemuck::cast_slice(&verts));
        }

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("tahta_encoder"),
            });

        if has_highlight {
            let mut highlight_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tahta_highlight_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.highlight_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.highlighter_batch.draw(&mut highlight_pass, &self.highlighter_pipeline, &self.uniform_bind_group, highlighter.1.len() as u32);
        }

        if magnifier_lens.is_some() {
            let mut content_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tahta_content_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.content_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.05, g: 0.05, b: 0.07, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            if let Some(image) = page_image {
                let bind_group = &self.page_textures[&image.id].1;
                content_pass.set_pipeline(&self.page_pipeline);
                content_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                content_pass.set_bind_group(1, bind_group, &[]);
                content_pass.set_vertex_buffer(0, self.page_quad_vertex.slice(..));
                content_pass.set_index_buffer(self.page_quad_index.slice(..), wgpu::IndexFormat::Uint32);
                content_pass.draw_indexed(0..6, 0, 0..1);
            }
            self.normal_batch.draw_range(&mut content_pass, &self.normal_pipeline, &self.uniform_bind_group, 0..background_index_count as u32);
            self.draw_pictures(&mut content_pass, pictures);
            if has_highlight {
                content_pass.set_pipeline(&self.highlight_composite_pipeline);
                content_pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                content_pass.set_bind_group(1, &self.highlight_bind_group, &[]);
                content_pass.set_vertex_buffer(0, self.screen_quad_vertex.slice(..));
                content_pass.set_index_buffer(self.page_quad_index.slice(..), wgpu::IndexFormat::Uint32);
                content_pass.draw_indexed(0..6, 0, 0..1);
            }
            self.normal_batch.draw_range(&mut content_pass, &self.normal_pipeline, &self.uniform_bind_group, background_index_count as u32..content_index_count as u32);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tahta_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.05,
                            g: 0.05,
                            b: 0.07,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // Page image first (if any) so ink/UI drawn after it sits on top.
            if let Some(image) = page_image {
                let bind_group = &self.page_textures[&image.id].1;
                pass.set_pipeline(&self.page_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, bind_group, &[]);
                pass.set_vertex_buffer(0, self.page_quad_vertex.slice(..));
                pass.set_index_buffer(self.page_quad_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..6, 0, 0..1);
            }

            // Highlighter next (Max-blended) so it sits "under" — visually
            // behind — freshly drawn ink and UI chrome painted after it.
            self.normal_batch.draw_range(&mut pass, &self.normal_pipeline, &self.uniform_bind_group, 0..background_index_count as u32);
            // Placed pictures: on the background, under marker and ink.
            self.draw_pictures(&mut pass, pictures);
            if has_highlight {
                pass.set_pipeline(&self.highlight_composite_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, &self.highlight_bind_group, &[]);
                pass.set_vertex_buffer(0, self.screen_quad_vertex.slice(..));
                pass.set_index_buffer(self.page_quad_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..6, 0, 0..1);
            }
            self.normal_batch.draw_range(&mut pass, &self.normal_pipeline, &self.uniform_bind_group, background_index_count as u32..content_index_count as u32);

            // Magnifier lens (real pixel zoom of the content pass above)
            // between page content and UI chrome, so its own rim/handle
            // (drawn as part of the chrome range right after) sits on top
            // of the zoomed circle instead of under it.
            if magnifier_lens.is_some() {
                pass.set_pipeline(&self.magnifier_pipeline);
                pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                pass.set_bind_group(1, &self.content_bind_group, &[]);
                pass.set_bind_group(2, &self.magnifier_uniform_bind_group, &[]);
                pass.set_vertex_buffer(0, self.magnifier_quad_vertex.slice(..));
                pass.set_index_buffer(self.page_quad_index.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..6, 0, 0..1);
            }

            // UI chrome, layer by layer (`layers` = (normal, glyph) index
            // ends, one per panel in draw order): each layer's shapes, then
            // its real-font text. Drawing all text after all shapes let a
            // lower panel's text show through a panel on top of it.
            let mut n0 = content_index_count;
            let mut g0 = 0;
            let ends = layers.iter().copied().chain(std::iter::once((normal.1.len(), glyph.1.len())));
            for (n1, g1) in ends {
                let (n1, g1) = (n1.max(n0), g1.max(g0));
                self.normal_batch.draw_range(&mut pass, &self.normal_pipeline, &self.uniform_bind_group, n0 as u32..n1 as u32);
                // Two bind groups (uniform + atlas texture), so this
                // doesn't go through `Batch::draw` (which only sets one).
                if g1 > g0 {
                    pass.set_pipeline(&self.glyph_pipeline);
                    pass.set_bind_group(0, &self.uniform_bind_group, &[]);
                    pass.set_bind_group(1, &self.glyph_bind_group, &[]);
                    pass.set_vertex_buffer(0, self.glyph_batch.vertex.buffer.slice(..));
                    pass.set_index_buffer(self.glyph_batch.index.buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(g0 as u32..g1 as u32, 0, 0..1);
                }
                (n0, g0) = (n1, g1);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();

        Ok(())
    }
}
