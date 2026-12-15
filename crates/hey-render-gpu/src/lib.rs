// Copyright (c) Vitaly Golik (mjojo)

#![forbid(unsafe_code)]

//! GPU renderer (wgpu). Draws the same `DisplayList` as the CPU reference (ADR-6) with an
#![warn(missing_docs)]
//! analytic-coverage instanced pipeline: one quad per primitive, the fragment shader reproduces
//! the CPU math (box-filter rect coverage, chamfer, centered border, erf shadow, capsule line).
//!
//! Text is drawn from an R8 glyph atlas (`atlas.rs`) with whole-pixel placement like the CPU path.
//! Large text (see [`GpuRenderer::set_sdf_text`]) is drawn from a second atlas of signed distance
//! fields (`sdf.wgsl`): one field per glyph serves every size, placed at fractional pixels.
//! Colour glyphs (emoji: `COLR`, `sbix`, `CBDT`) come from a third, RGBA atlas at every size and
//! keep their own colours; the run colour only fades them, as on the CPU.
//! Images are one RGBA8 texture each, drawn nearest-neighbour (`image.wgsl`). Output goes to an offscreen texture (tests) or a window surface.

mod atlas;

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use hey_core::{Color, Point, Rect};
use hey_draw::{
    BlendMode, Border, DisplayList, DrawCmd, ImageId, ImageStore, MaterialShape, OpticalMaterial, Transform2D, UiRenderer, Viewport,
};
use hey_text::Fonts;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Format of [`GpuRenderer::new_detached`]: the 8-bit format window surfaces offer most widely.
const SURFACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

const KIND_FILL: f32 = 0.0;
const KIND_BORDER: f32 = 1.0;
const KIND_SHADOW: f32 = 2.0;
const KIND_LINE: f32 = 3.0;

/// One primitive. 96 bytes, 6 x vec4 (no padding, so `Pod` is sound).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Instance {
    shape: [f32; 4],
    color: [f32; 4],
    /// x: chamfer, y: border half-width, z: shadow sigma / line width, w: kind.
    p: [f32; 4],
    /// Quad bounds `x0, y0, x1, y1` (whole pixels).
    bounds: [f32; 4],
    /// Inverse 2D affine matrix `[a, b, c, d]`.
    inv_mat: [f32; 4],
    /// Inverse translation and pixel scale `[tx, ty, px_scale, has_xf]`.
    inv_tr: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<Instance>() == 96);

/// One offscreen layer composite quad (`DrawCmd::PopLayer`). 16 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct LayerInst {
    /// `x`: opacity (`0..=1`), `y`: blend mode (`0..=3`), `z`, `w`: unused.
    params: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<LayerInst>() == 16);

/// One glyph quad. 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GlyphInst {
    /// Destination `x, y, w, h` in whole pixels.
    dst: [f32; 4],
    /// Atlas texel origin `x, y`; for SDF glyphs also the field size `w, h` (unused otherwise).
    src: [f32; 4],
    color: [f32; 4],
}

/// One optical SDF material quad (`DrawCmd::Material`). 112 bytes (7 x vec4).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct MatInst {
    shape: [f32; 4],
    bounds: [f32; 4],
    tint: [f32; 4],
    spec: [f32; 4],
    p0: [f32; 4],
    p1: [f32; 4],
    p2: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<MatInst>() == 112);

/// One chamfered lobe uploaded to `material.wgsl` (`group_shapes` storage buffer). 32 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuGroupShape {
    rect: [f32; 4],
    meta: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuGroupShape>() == 32);

/// One 2D `MeshGradient` quad (`DrawCmd::MeshGradient`). 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct MeshInst {
    rect: [f32; 4],
    bounds: [f32; 4],
    meta: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<MeshInst>() == 48);

/// One precomputed Hermite + Oklab vertex in `mesh.wgsl` (`nodes` storage buffer). 48 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct GpuMeshNode {
    lab_a: [f32; 4],
    d_tu: [f32; 4],
    tv_boost: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<GpuMeshNode>() == 48);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    size: [f32; 2],
    hdr: [f32; 2],
}

#[derive(Debug)]
/// Errors raised while creating the GPU renderer.
#[non_exhaustive]
pub enum GpuError {
    /// No compatible GPU adapter was found.
    NoAdapter,
    /// The device could not be created.
    Device(String),
    /// The window surface could not be created or configured.
    Surface(String),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::NoAdapter => write!(f, "no suitable GPU adapter"),
            GpuError::Device(e) => write!(f, "GPU device error: {e}"),
            GpuError::Surface(e) => write!(f, "GPU surface error: {e}"),
        }
    }
}

impl std::error::Error for GpuError {}

/// What a batch draws; decides the pipeline and bind group.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Shape,
    Material,
    Mesh,
    Glyph,
    Sdf,
    ColorGlyph,
    Image(u32),
}

// `sdf.wgsl` hard-codes the distance spread.
const _: () = assert!(hey_text::SDF_SPREAD == 8.0);

/// Default text size (pixels) from which glyphs are drawn from distance fields.
const DEFAULT_SDF_MIN_PX: f32 = 48.0;

/// A run of instances (shapes, glyphs or one image's quads) drawn under one scissor rectangle `(x, y, w, h)`.
struct Batch {
    kind: Kind,
    scissor: (u32, u32, u32, u32),
    start: u32,
    end: u32,
}

/// Ordered GPU execution step across the root target (`0`) and offscreen layers (`1..=16`).
enum Step {
    Draw { target: usize, batch: Batch },
    CompositeLayer { src_layer: usize, dst_target: usize, scissor: Option<(u32, u32, u32, u32)>, inst_idx: u32, opacity: f32 },
}

/// Appends a non-empty instance range, merging it into the previous step when compatible.
fn push_step_batch(steps: &mut Vec<Step>, target: usize, kind: Kind, scissor: (u32, u32, u32, u32), start: u32, end: u32) {
    if end == start {
        return;
    }
    if kind != Kind::Material {
        if let Some(Step::Draw { target: prev_t, batch: b }) = steps.last_mut() {
            if *prev_t == target && b.kind == kind && b.scissor == scissor && b.end == start {
                b.end = end;
                return;
            }
        }
    }
    steps.push(Step::Draw { target, batch: Batch { kind, scissor, start, end } });
}

/// A window surface and its current configuration.
struct Presenter {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    modes: Vec<wgpu::PresentMode>,
    can_copy_src: bool,
}

/// GPU renderer: draws either into an offscreen texture (headless, for tests) or into a window surface.
pub struct GpuRenderer {
    /// Kept to create a window surface later ([`GpuRenderer::attach_window`]).
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    globals: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    instances: wgpu::Buffer,
    instances_cap: u64,
    mat_pipeline: wgpu::RenderPipeline,
    mat_bgl: wgpu::BindGroupLayout,
    mat_bind: wgpu::BindGroup,
    materials: wgpu::Buffer,
    materials_cap: u64,
    group_shapes_buf: wgpu::Buffer,
    group_shapes_cap: u64,
    backdrop_tex: wgpu::Texture,
    mesh_pipeline: wgpu::RenderPipeline,
    mesh_bgl: wgpu::BindGroupLayout,
    mesh_bind: wgpu::BindGroup,
    meshes_buf: wgpu::Buffer,
    meshes_cap: u64,
    mesh_nodes_buf: wgpu::Buffer,
    mesh_nodes_cap: u64,
    layer_pipeline: wgpu::RenderPipeline,
    layer_bgl: wgpu::BindGroupLayout,
    layers_buf: wgpu::Buffer,
    layers_cap: u64,
    layer_pool: Vec<(wgpu::Texture, wgpu::BindGroup)>,
    text_pipeline: wgpu::RenderPipeline,
    text_bind: wgpu::BindGroup,
    image_pipeline: wgpu::RenderPipeline,
    image_bgl: wgpu::BindGroupLayout,
    /// Uploaded images (each bind group keeps its texture alive); cleared by `set_images`.
    image_cache: HashMap<u32, wgpu::BindGroup>,
    images: Option<Arc<ImageStore>>,
    glyphs: wgpu::Buffer,
    glyphs_cap: u64,
    atlas_tex: wgpu::Texture,
    atlas: atlas::Atlas,
    sdf_pipeline: wgpu::RenderPipeline,
    sdf_bind: wgpu::BindGroup,
    sdf_tex: wgpu::Texture,
    sdf_atlas: atlas::Atlas,
    sdf_min_px: Option<f32>,
    color_pipeline: wgpu::RenderPipeline,
    color_bind: wgpu::BindGroup,
    color_tex: wgpu::Texture,
    color_atlas: atlas::Atlas,
    /// Font store used to rasterize glyphs (text is skipped when `None`).
    pub fonts: Option<Arc<Fonts>>,
    /// Offscreen target (headless mode only).
    target: Option<wgpu::Texture>,
    /// Window surface (window mode only).
    present: Option<Presenter>,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    /// Colour the frame is cleared to.
    pub clear_color: Color,
}

impl GpuRenderer {
    /// Creates a headless 8-bit SDR renderer. Fails when no adapter is available (callers fall back to CPU).
    pub fn new_headless(width: u32, height: u32) -> Result<Self, GpuError> {
        Self::create(wgpu::Instance::new(&wgpu::InstanceDescriptor::default()), None, width, height, FORMAT)
    }

    /// Creates a headless 16-bit float HDR / wide-gamut (`Rgba16Float`) renderer.
    pub fn new_headless_hdr(width: u32, height: u32) -> Result<Self, GpuError> {
        Self::create(wgpu::Instance::new(&wgpu::InstanceDescriptor::default()), None, width, height, HDR_FORMAT)
    }

    /// Creates a renderer without a window, in the colour format window surfaces offer most widely
    /// (`Bgra8Unorm`), to be moved onto a window later with [`attach_window`](Self::attach_window).
    /// Use it to build the renderer on a background thread; [`new_headless`](Self::new_headless) is
    /// the one for offscreen rendering and [`read_pixels`](Self::read_pixels).
    pub fn new_detached(width: u32, height: u32) -> Result<Self, GpuError> {
        Self::create(wgpu::Instance::new(&wgpu::InstanceDescriptor::default()), None, width, height, SURFACE_FORMAT)
    }

    /// Creates a renderer that presents into `window` (`Arc<winit::window::Window>` works).
    /// Fails when there is no adapter or surface (callers fall back to the CPU renderer).
    pub fn new_for_window(window: impl Into<wgpu::SurfaceTarget<'static>>, width: u32, height: u32) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window).map_err(|e| GpuError::Surface(e.to_string()))?;
        Self::create(instance, Some(surface), width, height, FORMAT)
    }

    /// Creates a window renderer negotiating a 16-bit float HDR surface (`Rgba16Float`) when supported
    /// by the display/OS, gracefully falling back to 8-bit SDR otherwise.
    pub fn new_for_window_hdr(window: impl Into<wgpu::SurfaceTarget<'static>>, width: u32, height: u32) -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window).map_err(|e| GpuError::Surface(e.to_string()))?;
        Self::create(instance, Some(surface), width, height, HDR_FORMAT)
    }

    /// Returns `true` when rendering into an extended-range HDR target (`Rgba16Float`).
    pub fn is_hdr(&self) -> bool {
        self.format == HDR_FORMAT
    }

    fn create(
        instance: wgpu::Instance,
        surface: Option<wgpu::Surface<'static>>,
        width: u32,
        height: u32,
        want: wgpu::TextureFormat,
    ) -> Result<Self, GpuError> {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: surface.as_ref(),
        }))
        .ok_or(GpuError::NoAdapter)?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default(), None))
            .map_err(|e| GpuError::Device(e.to_string()))?;
        let (width, height) = (width.max(1), height.max(1));
        // A non-sRGB surface format keeps the blending math identical to the CPU reference (gamma space).
        let (format, present) = match surface {
            None => (want, None),
            Some(surface) => {
                let caps = surface.get_capabilities(&adapter);
                let hdr_choice = (want == HDR_FORMAT).then(|| caps.formats.iter().copied().find(|&f| f == HDR_FORMAT)).flatten();
                let format = match hdr_choice {
                    Some(f) => f,
                    None => caps
                        .formats
                        .iter()
                        .copied()
                        .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
                        .ok_or_else(|| GpuError::Surface("no suitable surface format".into()))?,
                };
                (format, Some(Self::presenter(&device, surface, &caps, format, width, height)))
            }
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hey-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hey-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let attrs = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
            4 => Float32x4,
            5 => Float32x4
        ];
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &attrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hey-globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-bind"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        let instances_cap = 1024 * std::mem::size_of::<Instance>() as u64;
        let instances = Self::make_instances(&device, instances_cap);

        // Text pipeline: glyph quads sampling the R8 atlas with `textureLoad`.
        let text_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-text-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("text.wgsl").into()),
        });
        let text_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hey-text-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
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
        let text_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hey-text-layout"),
            bind_group_layouts: &[&text_bgl],
            push_constant_ranges: &[],
        });
        let gattrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];
        let text_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-text-pipeline"),
            layout: Some(&text_layout),
            vertex: wgpu::VertexState {
                module: &text_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &gattrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &text_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        // Image pipeline: same quad layout as glyphs, its own shader and a per-image bind group.
        let image_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-image-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("image.wgsl").into()),
        });
        let image_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-image-pipeline"),
            layout: Some(&text_layout),
            vertex: wgpu::VertexState {
                module: &image_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &gattrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &image_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hey-atlas"),
            size: wgpu::Extent3d { width: atlas::PAGE, height: atlas::PAGE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_tex.create_view(&Default::default());
        let text_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-text-bind"),
            layout: &text_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas_view) },
            ],
        });
        // SDF text pipeline: same quad layout and bind group layout, its own shader and atlas.
        let sdf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-sdf-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sdf.wgsl").into()),
        });
        let sdf_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-sdf-pipeline"),
            layout: Some(&text_layout),
            vertex: wgpu::VertexState {
                module: &sdf_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &gattrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &sdf_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let sdf_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hey-msdf-atlas"),
            size: wgpu::Extent3d { width: atlas::PAGE, height: atlas::PAGE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let sdf_view = sdf_tex.create_view(&Default::default());
        let sdf_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-sdf-bind"),
            layout: &text_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&sdf_view) },
            ],
        });
        // Colour glyph pipeline (emoji): same quads and layout, RGBA texels from a third atlas.
        let color_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-color-glyph-pipeline"),
            layout: Some(&text_layout),
            vertex: wgpu::VertexState {
                module: &text_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<GlyphInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &gattrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &text_shader,
                entry_point: Some("fs_color"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let color_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hey-color-atlas"),
            size: wgpu::Extent3d { width: atlas::PAGE, height: atlas::PAGE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&Default::default());
        let color_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-color-glyph-bind"),
            layout: &text_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&color_view) },
            ],
        });
        let mat_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-material-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("material.wgsl").into()),
        });
        let mat_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hey-material-bgl"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let mat_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hey-material-layout"),
            bind_group_layouts: &[&mat_bgl],
            push_constant_ranges: &[],
        });
        let mattrs = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4,
            3 => Float32x4,
            4 => Float32x4,
            5 => Float32x4,
            6 => Float32x4
        ];
        let mat_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-material-pipeline"),
            layout: Some(&mat_layout),
            vertex: wgpu::VertexState {
                module: &mat_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MatInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &mattrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &mat_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let backdrop_tex = Self::make_backdrop(&device, format, width, height);
        let group_shapes_cap = 64 * std::mem::size_of::<GpuGroupShape>() as u64;
        let group_shapes_buf = Self::make_storage(&device, group_shapes_cap);
        let mat_bind = Self::make_mat_bind(&device, &mat_bgl, &globals, &backdrop_tex, &group_shapes_buf);
        let materials_cap = 64 * std::mem::size_of::<MatInst>() as u64;
        let materials = Self::make_instances(&device, materials_cap);

        let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-mesh-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("mesh.wgsl").into()),
        });
        let mesh_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hey-mesh-bgl"),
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
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hey-mesh-layout"),
            bind_group_layouts: &[&mesh_bgl],
            push_constant_ranges: &[],
        });
        let mesh_attrs = wgpu::vertex_attr_array![
            0 => Float32x4,
            1 => Float32x4,
            2 => Float32x4
        ];
        let mesh_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-mesh-pipeline"),
            layout: Some(&mesh_layout),
            vertex: wgpu::VertexState {
                module: &mesh_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<MeshInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &mesh_attrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &mesh_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(over), write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let meshes_cap = 32 * std::mem::size_of::<MeshInst>() as u64;
        let meshes_buf = Self::make_instances(&device, meshes_cap);
        let mesh_nodes_cap = 256 * std::mem::size_of::<GpuMeshNode>() as u64;
        let mesh_nodes_buf = Self::make_storage(&device, mesh_nodes_cap);
        let mesh_bind = Self::make_mesh_bind(&device, &mesh_bgl, &globals, &mesh_nodes_buf);

        let layer_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("hey-layer-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("layer.wgsl").into()),
        });
        let layer_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("hey-layer-bgl"),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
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
        let layer_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hey-layer-layout"),
            bind_group_layouts: &[&layer_bgl],
            push_constant_ranges: &[],
        });
        let lattrs = wgpu::vertex_attr_array![0 => Float32x4];
        let layer_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("hey-layer-pipeline"),
            layout: Some(&layer_layout),
            vertex: wgpu::VertexState {
                module: &layer_shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LayerInst>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &lattrs,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &layer_shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let layers_cap = 16 * std::mem::size_of::<LayerInst>() as u64;
        let layers_buf = Self::make_instances(&device, layers_cap);

        let glyphs_cap = 1024 * std::mem::size_of::<GlyphInst>() as u64;
        let glyphs = Self::make_instances(&device, glyphs_cap);
        let target = present.is_none().then(|| Self::make_target(&device, format, width, height));
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            pipeline,
            globals,
            bind_group,
            instances,
            instances_cap,
            mat_pipeline,
            mat_bgl,
            mat_bind,
            materials,
            materials_cap,
            group_shapes_buf,
            group_shapes_cap,
            backdrop_tex,
            mesh_pipeline,
            mesh_bgl,
            mesh_bind,
            meshes_buf,
            meshes_cap,
            mesh_nodes_buf,
            mesh_nodes_cap,
            layer_pipeline,
            layer_bgl,
            layers_buf,
            layers_cap,
            layer_pool: Vec::new(),
            text_pipeline,
            text_bind,
            image_pipeline,
            image_bgl: text_bgl,
            image_cache: HashMap::new(),
            images: None,
            glyphs,
            glyphs_cap,
            atlas_tex,
            atlas: atlas::Atlas::default(),
            sdf_pipeline,
            sdf_bind,
            sdf_tex,
            sdf_atlas: atlas::Atlas::default(),
            sdf_min_px: Some(DEFAULT_SDF_MIN_PX),
            color_pipeline,
            color_bind,
            color_tex,
            color_atlas: atlas::Atlas::default(),
            fonts: None,
            target,
            present,
            format,
            width,
            height,
            clear_color: Color::rgb(0, 0, 0),
        })
    }

    /// Configures `surface` for `format` (vsync on) and wraps it.
    fn presenter(
        device: &wgpu::Device,
        surface: wgpu::Surface<'static>,
        caps: &wgpu::SurfaceCapabilities,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
    ) -> Presenter {
        let can_copy_src = caps.usages.contains(wgpu::TextureUsages::COPY_SRC);
        let usage = if can_copy_src {
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
        } else {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        };
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
        };
        surface.configure(device, &config);
        Presenter { surface, config, modes: caps.present_modes.clone(), can_copy_src }
    }

    /// Moves a headless renderer onto a window surface of `width` x `height` pixels, keeping its
    /// device, pipelines and caches. The slow part of GPU start-up (driver, adapter, device,
    /// pipelines) can so run on a background thread through [`new_detached`](Self::new_detached)
    /// while the window shows something else. Vsync is on afterwards (see [`set_vsync`](Self::set_vsync)).
    ///
    /// Fails, leaving the renderer headless, when the adapter cannot present to the window or the
    /// surface does not offer the renderer's colour format; create a window renderer directly then.
    pub fn attach_window(&mut self, window: impl Into<wgpu::SurfaceTarget<'static>>, width: u32, height: u32) -> Result<(), GpuError> {
        let surface = self.instance.create_surface(window).map_err(|e| GpuError::Surface(e.to_string()))?;
        if !self.adapter.is_surface_supported(&surface) {
            return Err(GpuError::Surface("the adapter cannot present to this window".into()));
        }
        let caps = surface.get_capabilities(&self.adapter);
        if !caps.formats.contains(&self.format) {
            return Err(GpuError::Surface(format!("the window surface does not offer {:?}", self.format)));
        }
        let (w, h) = (width.max(1), height.max(1));
        self.present = Some(Self::presenter(&self.device, surface, &caps, self.format, w, h));
        self.target = None;
        if (w, h) != (self.width, self.height) {
            self.width = w;
            self.height = h;
            self.backdrop_tex = Self::make_backdrop(&self.device, self.format, w, h);
            self.mat_bind = Self::make_mat_bind(&self.device, &self.mat_bgl, &self.globals, &self.backdrop_tex, &self.group_shapes_buf);
            self.layer_pool.clear();
        }
        Ok(())
    }

    fn make_instances(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hey-instances"),
            size,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn make_backdrop(device: &wgpu::Device, format: wgpu::TextureFormat, w: u32, h: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hey-backdrop"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn make_storage(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hey-storage"),
            size: size.max(64),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn make_mat_bind(
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        globals: &wgpu::Buffer,
        backdrop: &wgpu::Texture,
        group_shapes: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let view = backdrop.create_view(&Default::default());
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-material-bind"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: group_shapes.as_entire_binding() },
            ],
        })
    }

    fn make_mesh_bind(device: &wgpu::Device, bgl: &wgpu::BindGroupLayout, globals: &wgpu::Buffer, nodes: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-mesh-bind"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: nodes.as_entire_binding() },
            ],
        })
    }

    fn make_target(device: &wgpu::Device, format: wgpu::TextureFormat, w: u32, h: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hey-target"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    }

    fn make_layer_slot(
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        globals: &wgpu::Buffer,
        backdrop: &wgpu::Texture,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
    ) -> (wgpu::Texture, wgpu::BindGroup) {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("hey-layer"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let layer_view = tex.create_view(&Default::default());
        let backdrop_view = backdrop.create_view(&Default::default());
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hey-layer-bind"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&layer_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&backdrop_view) },
            ],
        });
        (tex, bind)
    }

    /// Next surface texture; reconfigures once after `Outdated`/`Lost` (resize, display change).
    fn acquire(device: &wgpu::Device, p: &Presenter) -> Option<wgpu::SurfaceTexture> {
        for _ in 0..2 {
            match p.surface.get_current_texture() {
                Ok(f) => return Some(f),
                Err(wgpu::SurfaceError::Outdated | wgpu::SurfaceError::Lost) => p.surface.configure(device, &p.config),
                Err(_) => return None,
            }
        }
        None
    }

    /// `true`: vsync (`Fifo`, always available). `false`: lowest-latency uncapped mode the surface supports
    /// (`Mailbox`, then `Immediate`), falling back to `Fifo`. No-op when headless.
    pub fn set_vsync(&mut self, vsync: bool) {
        let Some(p) = self.present.as_mut() else { return };
        let want = if vsync {
            wgpu::PresentMode::Fifo
        } else {
            [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
                .into_iter()
                .find(|m| p.modes.contains(m))
                .unwrap_or(wgpu::PresentMode::Fifo)
        };
        if p.config.present_mode != want {
            p.config.present_mode = want;
            p.surface.configure(&self.device, &p.config);
        }
    }

    /// Current surface size in pixels as `(width, height)`.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Reads the last rendered frame back as tightly packed RGBA8, top row first (headless mode only).
    pub fn read_pixels(&self) -> Vec<u8> {
        let target = self.target.as_ref().expect("read_pixels needs a headless renderer");
        let (w, h) = (self.width, self.height);
        let row = w * 4;
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hey-readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv().expect("map callback").expect("map readback");
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity((row * h) as usize);
        for y in 0..h as usize {
            let s = y * padded as usize;
            out.extend_from_slice(&data[s..s + row as usize]);
        }
        drop(data);
        buf.unmap();
        if self.format == SURFACE_FORMAT {
            out.as_chunks_mut::<4>().0.iter_mut().for_each(|px| px.swap(0, 2)); // BGRA -> RGBA
        }
        out
    }

    /// Reads the last rendered frame from a headless `Rgba16Float` HDR renderer as `[r, g, b, a]` `f32` pixels.
    pub fn read_pixels_hdr_f32(&self) -> Result<Vec<[f32; 4]>, GpuError> {
        if self.format != HDR_FORMAT {
            return Err(GpuError::Surface("renderer is not in Rgba16Float HDR mode".into()));
        }
        let Some(target) = self.target.as_ref() else {
            return Err(GpuError::Surface("read_pixels_hdr_f32 requires a headless renderer".into()));
        };
        let (w, h) = (self.width, self.height);
        let row = w * 8; // 4 x f16 = 8 bytes per pixel
        let padded = row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hey-hdr-readback"),
            size: (padded * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(padded), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        match rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(GpuError::Device(e.to_string())),
            Err(e) => return Err(GpuError::Device(e.to_string())),
        }
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in 0..h as usize {
            let s = y * padded as usize;
            let row_bytes = &data[s..s + row as usize];
            for px in row_bytes.as_chunks::<8>().0 {
                let r = f16_to_f32(u16::from_le_bytes([px[0], px[1]]));
                let g = f16_to_f32(u16::from_le_bytes([px[2], px[3]]));
                let b = f16_to_f32(u16::from_le_bytes([px[4], px[5]]));
                let a = f16_to_f32(u16::from_le_bytes([px[6], px[7]]));
                out.push([r, g, b, a]);
            }
        }
        drop(data);
        buf.unmap();
        Ok(out)
    }

    /// Text at or above `min_px` pixels is drawn from signed distance fields (one field per glyph for
    /// every size, fractional placement); smaller text and `None` use the bitmap atlas, which matches
    /// the CPU renderer pixel for pixel. Default: 48 px.
    pub fn set_sdf_text(&mut self, min_px: Option<f32>) {
        self.sdf_min_px = min_px;
    }

    /// Sets the image registry (drops previously uploaded textures).
    pub fn set_images(&mut self, images: Option<Arc<ImageStore>>) {
        self.images = images;
        self.image_cache.clear();
    }

    /// Uploads the image on first use and emits its quad; mirrors the CPU path (whole-pixel rect, nearest sampling).
    fn push_image(&mut self, rect: &Rect, id: ImageId, out: &mut Vec<GlyphInst>) -> Option<u32> {
        let img = self.images.as_ref()?.get(id)?;
        let (x0, y0) = (rect.x.round(), rect.y.round());
        let (w, h) = (rect.right().round() - x0, rect.bottom().round() - y0);
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (iw, ih) = (img.width, img.height);
        if !self.image_cache.contains_key(&id.0) {
            let size = wgpu::Extent3d { width: iw, height: ih, depth_or_array_layers: 1 };
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("hey-image"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            self.queue.write_texture(
                tex.as_image_copy(),
                &img.rgba,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(iw * 4), rows_per_image: Some(ih) },
                size,
            );
            let view = tex.create_view(&Default::default());
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("hey-image-bind"),
                layout: &self.image_bgl,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.globals.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                ],
            });
            self.image_cache.insert(id.0, bind);
        }
        out.push(GlyphInst { dst: [x0, y0, w, h], src: [iw as f32, ih as f32, 0.0, 0.0], color: [1.0; 4] });
        Some(id.0)
    }

    /// Rasterizes (once) and places the glyphs of a run; mirrors the CPU text path.
    fn push_text(&mut self, run: &hey_draw::GlyphRun, out: &mut Vec<GlyphInst>, color_out: &mut Vec<GlyphInst>) {
        let Some(fonts) = self.fonts.clone() else { return };
        let color = rgba(run.color);
        for g in &run.glyphs {
            if self.push_color_glyph(&fonts, run, g, color_out) {
                continue;
            }
            let id = g.id as u16;
            let key = (run.font, id, run.size_px.to_bits());
            let bmp = fonts.bitmap(run.font, id, run.size_px);
            if bmp.w == 0 || bmp.h == 0 {
                continue;
            }
            let slot = match self.atlas.get(key) {
                Some(s) => s,
                None => {
                    let s = self.atlas.alloc(key, bmp.w, bmp.h);
                    if let Some(s) = s {
                        self.queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &self.atlas_tex,
                                mip_level: 0,
                                origin: wgpu::Origin3d { x: s.x, y: s.y, z: 0 },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &bmp.data,
                            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bmp.w), rows_per_image: Some(bmp.h) },
                            wgpu::Extent3d { width: bmp.w, height: bmp.h, depth_or_array_layers: 1 },
                        );
                    }
                    s
                }
            };
            let Some(slot) = slot else { continue };
            let x0 = g.x.round() as i32 + bmp.xmin;
            let y0 = g.y.round() as i32 - bmp.ymin - bmp.h as i32;
            out.push(GlyphInst {
                dst: [x0 as f32, y0 as f32, bmp.w as f32, bmp.h as f32],
                src: [slot.x as f32, slot.y as f32, 0.0, 0.0],
                color,
            });
        }
    }

    /// Places the glyphs of a large run from distance fields (built once per glyph, any size).
    fn push_sdf_text(&mut self, run: &hey_draw::GlyphRun, out: &mut Vec<GlyphInst>, color_out: &mut Vec<GlyphInst>) {
        let Some(fonts) = self.fonts.clone() else { return };
        let color = rgba(run.color);
        for g in &run.glyphs {
            if self.push_color_glyph(&fonts, run, g, color_out) {
                continue;
            }
            let id = g.id as u16;
            let key = (run.font, id, 0);
            let field = fonts.msdf(run.font, id);
            if field.w == 0 || field.h == 0 {
                continue;
            }
            let slot = match self.sdf_atlas.get(key) {
                Some(s) => s,
                None => {
                    let s = self.sdf_atlas.alloc(key, field.w, field.h);
                    if let Some(s) = s {
                        self.queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &self.sdf_tex,
                                mip_level: 0,
                                origin: wgpu::Origin3d { x: s.x, y: s.y, z: 0 },
                                aspect: wgpu::TextureAspect::All,
                            },
                            &field.data,
                            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(field.w * 4), rows_per_image: Some(field.h) },
                            wgpu::Extent3d { width: field.w, height: field.h, depth_or_array_layers: 1 },
                        );
                    }
                    s
                }
            };
            let Some(slot) = slot else { continue };
            let k = run.size_px / field.em_px;
            let (fw, fh) = (field.w as f32, field.h as f32);
            out.push(GlyphInst {
                dst: [g.x + field.xmin as f32 * k, g.y - (field.ymin as f32 + fh) * k, fw * k, fh * k],
                src: [slot.x as f32, slot.y as f32, fw, fh],
                color,
            });
        }
    }

    /// Places `g` from the colour atlas when its font has colour data for it (emoji); `false`
    /// leaves the glyph to the monochrome paths. Whole-pixel placement, like the CPU path.
    fn push_color_glyph(&mut self, fonts: &Fonts, run: &hey_draw::GlyphRun, g: &hey_draw::Glyph, out: &mut Vec<GlyphInst>) -> bool {
        let id = g.id as u16;
        let Some(img) = fonts.color_glyph(run.font, id, run.size_px) else { return false };
        if img.w == 0 || img.h == 0 {
            return true;
        }
        let key = (run.font, id, run.size_px.to_bits());
        let slot = match self.color_atlas.get(key) {
            Some(s) => s,
            None => {
                let s = self.color_atlas.alloc(key, img.w, img.h);
                if let Some(s) = s {
                    self.queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.color_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x: s.x, y: s.y, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        &img.data,
                        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(img.w * 4), rows_per_image: Some(img.h) },
                        wgpu::Extent3d { width: img.w, height: img.h, depth_or_array_layers: 1 },
                    );
                }
                s
            }
        };
        if let Some(slot) = slot {
            let x0 = g.x.round() as i32 + img.xmin;
            let y0 = g.y.round() as i32 - img.ymin - img.h as i32;
            out.push(GlyphInst {
                dst: [x0 as f32, y0 as f32, img.w as f32, img.h as f32],
                src: [slot.x as f32, slot.y as f32, 0.0, 0.0],
                color: rgba(run.color),
            });
        }
        true
    }

    /// Converts a draw command into instances (in painting order), applying active `xf`.
    fn push_cmd(out: &mut Vec<Instance>, cmd: &DrawCmd, xf: Transform2D) {
        let is_id = xf.is_identity();
        let (inv, px_scale) = if is_id {
            (Transform2D::IDENTITY, 1.0)
        } else {
            let Some(inv) = xf.invert() else { return };
            (inv, inv.pixel_scale())
        };
        match cmd {
            DrawCmd::Rect { rect, fill, border, chamfer, shadow } => {
                if rect.w <= 0.0 || rect.h <= 0.0 {
                    return;
                }
                if let Some(s) = shadow {
                    let (sr, blur) = if is_id {
                        (rect.translate(s.offset.x, s.offset.y), s.blur)
                    } else {
                        (xf.transform_rect_bounds(rect.translate(s.offset.x, s.offset.y)), s.blur / px_scale)
                    };
                    let sigma = (blur / 2.0).max(0.01);
                    let reach = blur * 1.5 + 1.0;
                    out.push(inst(&sr, KIND_SHADOW, s.color, [0.0, 0.0, sigma, 0.0], &inflate(&sr, reach)));
                }
                let c = chamfer.max(0.0);
                if is_id {
                    out.push(inst(rect, KIND_FILL, *fill, [c, 0.0, 0.0, 0.0], &inflate(rect, 1.0)));
                    if let Some(b) = border {
                        let h = b.width / 2.0;
                        out.push(inst(rect, KIND_BORDER, b.color, [c, h, 0.0, 0.0], &inflate(rect, h + 1.0)));
                    }
                } else {
                    let bounds = inflate(&xf.transform_rect_bounds(inflate(rect, px_scale * 2.0)), 1.0);
                    out.push(inst_xf(rect, KIND_FILL, *fill, [c, 0.0, 0.0, 0.0], &bounds, inv, px_scale));
                    if let Some(b) = border {
                        let h = b.width / 2.0;
                        let b_bounds = inflate(&xf.transform_rect_bounds(inflate(rect, h + px_scale * 2.0)), 1.0);
                        out.push(inst_xf(rect, KIND_BORDER, b.color, [c, h, 0.0, 0.0], &b_bounds, inv, px_scale));
                    }
                }
            }
            DrawCmd::Line { a, b, width, color } => {
                if *width <= 0.0 {
                    return;
                }
                let (ta, tb, tw) = if is_id { (*a, *b, *width) } else { (xf.apply(*a), xf.apply(*b), *width / px_scale) };
                let h = tw / 2.0;
                let (x0, y0) = (ta.x.min(tb.x) - h - 1.0, ta.y.min(tb.y) - h - 1.0);
                let (x1, y1) = (ta.x.max(tb.x) + h + 1.0, ta.y.max(tb.y) + h + 1.0);
                out.push(Instance {
                    shape: [ta.x, ta.y, tb.x, tb.y],
                    color: rgba(*color),
                    p: [0.0, 0.0, tw, KIND_LINE],
                    bounds: [x0.floor(), y0.floor(), x1.ceil(), y1.ceil()],
                    inv_mat: [1.0, 0.0, 0.0, 1.0],
                    inv_tr: [0.0, 0.0, 1.0, 0.0],
                });
            }
            // Text, images, clips, layers and transforms are handled in `render`.
            _ => {}
        }
    }
}

fn rgba(c: Color) -> [f32; 4] {
    [c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0, c.a as f32 / 255.0]
}

fn inflate(r: &Rect, d: f32) -> Rect {
    Rect::new(r.x - d, r.y - d, (r.w + 2.0 * d).max(0.0), (r.h + 2.0 * d).max(0.0))
}

fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1F) as u32;
    let mant = (bits & 0x03FF) as u32;
    let f_bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = 127u32 - 14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            sign | (e << 23) | ((m & 0x03FF) << 13)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (mant << 13)
    } else {
        sign | ((exp + 112) << 23) | (mant << 13)
    };
    f32::from_bits(f_bits)
}

fn mat_inst(rect: &Rect, chamfer: f32, m: &OpticalMaterial) -> MatInst {
    let b = inflate(rect, 1.0);
    MatInst {
        shape: [rect.x, rect.y, rect.w, rect.h],
        bounds: [b.x.floor(), b.y.floor(), b.right().ceil(), b.bottom().ceil()],
        tint: rgba(m.tint),
        spec: rgba(m.specular_color),
        p0: [chamfer.max(0.0), m.blur_radius, m.refraction_px, m.bezel_width.max(1.0)],
        p1: [m.dispersion_px, m.fresnel, m.light_pos.x, m.light_pos.y],
        p2: [m.light_radius, m.hdr_boost, m.anisotropy, m.opacity],
    }
}

fn mat_group_inst(area: &Rect, start: u32, count: u32, smooth_px: f32, m: &OpticalMaterial) -> MatInst {
    MatInst {
        shape: [start as f32, 0.0, -(count as f32), 0.0],
        bounds: [area.x.floor(), area.y.floor(), area.right().ceil(), area.bottom().ceil()],
        tint: rgba(m.tint),
        spec: rgba(m.specular_color),
        p0: [smooth_px.max(0.0), m.blur_radius, m.refraction_px, m.bezel_width.max(1.0)],
        p1: [m.dispersion_px, m.fresnel, m.light_pos.x, m.light_pos.y],
        p2: [m.light_radius, m.hdr_boost, m.anisotropy, m.opacity],
    }
}

fn mat_group_border_inst(area: &Rect, start: u32, count: u32, smooth_px: f32, b: &Border) -> MatInst {
    MatInst {
        shape: [start as f32, 0.0, -(count as f32), -(b.width.max(0.0) * 0.5)],
        bounds: [area.x.floor(), area.y.floor(), area.right().ceil(), area.bottom().ceil()],
        tint: rgba(b.color),
        spec: [0.0; 4],
        p0: [smooth_px.max(0.0), 0.0, 0.0, 1.0],
        p1: [0.0; 4],
        p2: [0.0, 1.0, 0.0, 1.0],
    }
}

fn inst(shape: &Rect, kind: f32, color: Color, p: [f32; 4], bounds: &Rect) -> Instance {
    Instance {
        shape: [shape.x, shape.y, shape.w, shape.h],
        color: rgba(color),
        p: [p[0], p[1], p[2], kind],
        bounds: [bounds.x.floor(), bounds.y.floor(), bounds.right().ceil(), bounds.bottom().ceil()],
        inv_mat: [1.0, 0.0, 0.0, 1.0],
        inv_tr: [0.0, 0.0, 1.0, 0.0],
    }
}

fn inst_xf(shape: &Rect, kind: f32, color: Color, p: [f32; 4], bounds: &Rect, inv: Transform2D, px_scale: f32) -> Instance {
    Instance {
        shape: [shape.x, shape.y, shape.w, shape.h],
        color: rgba(color),
        p: [p[0], p[1], p[2], kind],
        bounds: [bounds.x.floor(), bounds.y.floor(), bounds.right().ceil(), bounds.bottom().ceil()],
        inv_mat: [inv.a, inv.b, inv.c, inv.d],
        inv_tr: [inv.tx, inv.ty, px_scale, 1.0],
    }
}

fn blend_mode_id(mode: BlendMode) -> f32 {
    match mode {
        BlendMode::Normal => 0.0,
        BlendMode::Multiply => 1.0,
        BlendMode::Screen => 2.0,
        BlendMode::Plus => 3.0,
        _ => 0.0,
    }
}

/// Clip rectangle -> whole-pixel scissor inside the target (same rounding as the CPU path).
fn scissor(clip: Option<Rect>, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (0i64, 0i64, w as i64, h as i64);
    if let Some(c) = clip {
        x0 = x0.max(c.x.round() as i64);
        y0 = y0.max(c.y.round() as i64);
        x1 = x1.min(c.right().round() as i64);
        y1 = y1.min(c.bottom().round() as i64);
    }
    (x1 > x0 && y1 > y0).then(|| (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
}

impl UiRenderer for GpuRenderer {
    fn resize(&mut self, width: u32, height: u32) {
        let (w, h) = (width.max(1), height.max(1));
        if (w, h) != (self.width, self.height) {
            self.width = w;
            self.height = h;
            self.backdrop_tex = Self::make_backdrop(&self.device, self.format, w, h);
            self.mat_bind = Self::make_mat_bind(&self.device, &self.mat_bgl, &self.globals, &self.backdrop_tex, &self.group_shapes_buf);
            self.layer_pool.clear();
            if let Some(p) = &mut self.present {
                p.config.width = w;
                p.config.height = h;
                p.surface.configure(&self.device, &p.config);
            } else {
                self.target = Some(Self::make_target(&self.device, self.format, w, h));
            }
        }
    }

    fn render(&mut self, list: &DisplayList, _viewport: Viewport) {
        let (w, h) = (self.width, self.height);
        if w == 0 || h == 0 {
            return;
        }
        // A page that overflowed last frame is flushed now; its glyphs are re-added on demand.
        if self.atlas.overflowed {
            self.atlas.clear();
        }
        if self.sdf_atlas.overflowed {
            self.sdf_atlas.clear();
        }
        if self.color_atlas.overflowed {
            self.color_atlas.clear();
        }
        let mut color_glyphs: Vec<GlyphInst> = Vec::new();
        let mut instances: Vec<Instance> = Vec::new();
        let mut mat_instances: Vec<MatInst> = Vec::new();
        let mut group_shapes: Vec<GpuGroupShape> = Vec::new();
        let mut mesh_instances: Vec<MeshInst> = Vec::new();
        let mut mesh_nodes: Vec<GpuMeshNode> = Vec::new();
        let mut layer_instances: Vec<LayerInst> = Vec::new();
        let mut glyphs: Vec<GlyphInst> = Vec::new();
        let mut steps: Vec<Step> = Vec::new();
        let mut active_layers: Vec<(usize, f32, BlendMode, Option<Rect>)> = Vec::new();
        let mut max_layers: usize = 0;
        let mut xforms: Vec<Transform2D> = Vec::new();
        let mut cur_xf = Transform2D::IDENTITY;

        for (cmd, clip) in list.iter_clipped() {
            if !cmd.is_finite() {
                continue;
            }
            match cmd {
                DrawCmd::PushLayer { opacity, blend } => {
                    if active_layers.len() < 16 {
                        let idx = active_layers.len();
                        max_layers = max_layers.max(idx + 1);
                        active_layers.push((idx, opacity.clamp(0.0, 1.0), *blend, clip));
                    }
                    continue;
                }
                DrawCmd::PopLayer => {
                    if let Some((src_layer, opacity, blend, layer_clip)) = active_layers.pop() {
                        let dst_target = active_layers.last().map_or(0, |&(p_idx, ..)| p_idx + 1);
                        let sc = scissor(layer_clip, w, h);
                        let inst_idx = layer_instances.len() as u32;
                        layer_instances.push(LayerInst { params: [opacity, blend_mode_id(blend), 0.0, 0.0] });
                        steps.push(Step::CompositeLayer { src_layer, dst_target, scissor: sc, inst_idx, opacity });
                    }
                    continue;
                }
                DrawCmd::PushTransform(xf) => {
                    if xforms.len() < 32 {
                        xforms.push(cur_xf);
                        cur_xf = cur_xf.then(*xf);
                    }
                    continue;
                }
                DrawCmd::PopTransform => {
                    cur_xf = xforms.pop().unwrap_or(Transform2D::IDENTITY);
                    continue;
                }
                _ => {}
            }

            let cur_target = active_layers.last().map_or(0, |&(idx, ..)| idx + 1);
            let Some(sc) = scissor(clip, w, h) else { continue };
            if let DrawCmd::Material { rect, chamfer, border, material } = cmd {
                let (tr, tc) = if cur_xf.is_identity() {
                    (*rect, *chamfer)
                } else {
                    let Some(inv) = cur_xf.invert() else { continue };
                    (cur_xf.transform_rect_bounds(*rect), *chamfer / inv.pixel_scale())
                };
                if material.opacity > 0.0 && tr.w > 0.0 && tr.h > 0.0 {
                    let m_idx = mat_instances.len() as u32;
                    mat_instances.push(mat_inst(&tr, tc, material));
                    push_step_batch(&mut steps, cur_target, Kind::Material, sc, m_idx, m_idx + 1);
                }
                if let Some(b) = border {
                    let s = instances.len() as u32;
                    let half = b.width / 2.0;
                    instances.push(inst(&tr, KIND_BORDER, b.color, [tc.max(0.0), half, 0.0, 0.0], &inflate(&tr, half + 1.0)));
                    push_step_batch(&mut steps, cur_target, Kind::Shape, sc, s, instances.len() as u32);
                }
                continue;
            }
            if let DrawCmd::MaterialGroup { shapes, smooth_px, border, material } = cmd {
                let xformed_shapes: Vec<MaterialShape>;
                let (eff_shapes, eff_smooth, eff_border) = if cur_xf.is_identity() {
                    (shapes.as_slice(), *smooth_px, *border)
                } else {
                    let Some(inv) = cur_xf.invert() else { continue };
                    let px_scale = inv.pixel_scale();
                    xformed_shapes =
                        shapes.iter().map(|s| MaterialShape::new(cur_xf.transform_rect_bounds(s.rect), s.chamfer / px_scale)).collect();
                    let tb = border.map(|b| Border { width: b.width / px_scale, color: b.color });
                    (xformed_shapes.as_slice(), *smooth_px / px_scale, tb)
                };
                let border_half = eff_border.map_or(0.0, |b| b.width.max(0.0) * 0.5);
                let Some(area) = MaterialShape::group_bounds(eff_shapes, eff_smooth, border_half + 2.0) else {
                    continue;
                };
                let g_start = group_shapes.len() as u32;
                for s in eff_shapes {
                    if s.rect.w > 0.0 && s.rect.h > 0.0 {
                        group_shapes.push(GpuGroupShape {
                            rect: [s.rect.x, s.rect.y, s.rect.w, s.rect.h],
                            meta: [s.chamfer.max(0.0), 0.0, 0.0, 0.0],
                        });
                    }
                }
                let g_count = group_shapes.len() as u32 - g_start;
                if g_count > 0 {
                    let m_start = mat_instances.len() as u32;
                    if material.opacity > 0.0 {
                        mat_instances.push(mat_group_inst(&area, g_start, g_count, eff_smooth, material));
                    }
                    if let Some(b) = eff_border {
                        if b.width > 0.0 && b.color.a > 0 {
                            mat_instances.push(mat_group_border_inst(&area, g_start, g_count, eff_smooth, &b));
                        }
                    }
                    let m_end = mat_instances.len() as u32;
                    if m_end > m_start {
                        push_step_batch(&mut steps, cur_target, Kind::Material, sc, m_start, m_end);
                    }
                }
                continue;
            }
            if let DrawCmd::MeshGradient { rect, chamfer, border, mesh } = cmd {
                if !mesh.is_valid() {
                    continue;
                }
                let (tr, tc, tb) = if cur_xf.is_identity() {
                    (*rect, *chamfer, *border)
                } else {
                    let Some(inv) = cur_xf.invert() else { continue };
                    let px_scale = inv.pixel_scale();
                    (
                        cur_xf.transform_rect_bounds(*rect),
                        *chamfer / px_scale,
                        border.map(|b| Border { width: b.width / px_scale, color: b.color }),
                    )
                };
                if tr.w > 0.0 && tr.h > 0.0 {
                    let node_offset = mesh_nodes.len() as u32;
                    let du_reg = 1.0 / (mesh.cols - 1) as f32;
                    let dv_reg = 1.0 / (mesh.rows - 1) as f32;
                    for r in 0..mesh.rows {
                        for c in 0..mesh.cols {
                            let p = mesh.points[(r * mesh.cols + c) as usize];
                            let lab = p.color.to_oklab();
                            let eff = mesh.effective_uv(c, r);
                            let reg_x = c as f32 * du_reg;
                            let reg_y = r as f32 * dv_reg;
                            mesh_nodes.push(GpuMeshNode {
                                lab_a: [lab.l, lab.a, lab.b, lab.alpha],
                                d_tu: [reg_x - eff.x, reg_y - eff.y, du_reg - p.tangent_u.x, -p.tangent_u.y],
                                tv_boost: [-p.tangent_v.x, dv_reg - p.tangent_v.y, p.hdr_boost, 0.0],
                            });
                        }
                    }
                    let b_rect = inflate(&tr, 1.0);
                    let m_idx = mesh_instances.len() as u32;
                    mesh_instances.push(MeshInst {
                        rect: [tr.x, tr.y, tr.w, tr.h],
                        bounds: [b_rect.x.floor(), b_rect.y.floor(), b_rect.right().ceil(), b_rect.bottom().ceil()],
                        meta: [tc.max(0.0), mesh.cols as f32, mesh.rows as f32, node_offset as f32],
                    });
                    push_step_batch(&mut steps, cur_target, Kind::Mesh, sc, m_idx, m_idx + 1);
                    if let Some(b) = tb {
                        let s = instances.len() as u32;
                        let half = b.width / 2.0;
                        instances.push(inst(&tr, KIND_BORDER, b.color, [tc.max(0.0), half, 0.0, 0.0], &inflate(&tr, half + 1.0)));
                        push_step_batch(&mut steps, cur_target, Kind::Shape, sc, s, instances.len() as u32);
                    }
                }
                continue;
            }
            let mut kind = Kind::Shape;
            let (start, end) = if let DrawCmd::Text(run) = cmd {
                let xformed_run;
                let eff_run = if cur_xf.is_identity() {
                    run
                } else {
                    let Some(inv) = cur_xf.invert() else { continue };
                    let px_scale = inv.pixel_scale();
                    xformed_run = hey_draw::GlyphRun {
                        font: run.font,
                        size_px: (run.size_px / px_scale).max(1.0),
                        color: run.color,
                        glyphs: run
                            .glyphs
                            .iter()
                            .map(|g| {
                                let tp = cur_xf.apply(Point::new(g.x, g.y));
                                hey_draw::Glyph { id: g.id, x: tp.x, y: tp.y }
                            })
                            .collect(),
                    };
                    &xformed_run
                };
                let start = glyphs.len() as u32;
                if self.sdf_min_px.is_some_and(|min| eff_run.size_px >= min) {
                    kind = Kind::Sdf;
                    self.push_sdf_text(eff_run, &mut glyphs, &mut color_glyphs);
                } else {
                    kind = Kind::Glyph;
                    self.push_text(eff_run, &mut glyphs, &mut color_glyphs);
                }
                if color_glyphs.is_empty() {
                    (start, glyphs.len() as u32)
                } else {
                    // The run's colour glyphs follow its monochrome ones, in their own batch.
                    push_step_batch(&mut steps, cur_target, kind, sc, start, glyphs.len() as u32);
                    kind = Kind::ColorGlyph;
                    let start = glyphs.len() as u32;
                    glyphs.append(&mut color_glyphs);
                    (start, glyphs.len() as u32)
                }
            } else if let DrawCmd::Image { rect, image } = cmd {
                let start = glyphs.len() as u32;
                let eff_rect = if cur_xf.is_identity() { *rect } else { cur_xf.transform_rect_bounds(*rect) };
                if let Some(id) = self.push_image(&eff_rect, *image, &mut glyphs) {
                    kind = Kind::Image(id);
                }
                (start, glyphs.len() as u32)
            } else {
                let start = instances.len() as u32;
                Self::push_cmd(&mut instances, cmd, cur_xf);
                (start, instances.len() as u32)
            };
            push_step_batch(&mut steps, cur_target, kind, sc, start, end);
        }

        // Auto-close any unclosed layers, matching `CpuRenderer::render`.
        while let Some((src_layer, opacity, blend, layer_clip)) = active_layers.pop() {
            let dst_target = active_layers.last().map_or(0, |&(p_idx, ..)| p_idx + 1);
            let sc = scissor(layer_clip, w, h);
            let inst_idx = layer_instances.len() as u32;
            layer_instances.push(LayerInst { params: [opacity, blend_mode_id(blend), 0.0, 0.0] });
            steps.push(Step::CompositeLayer { src_layer, dst_target, scissor: sc, inst_idx, opacity });
        }

        while self.layer_pool.len() < max_layers {
            let slot = Self::make_layer_slot(&self.device, &self.layer_bgl, &self.globals, &self.backdrop_tex, self.format, w, h);
            self.layer_pool.push(slot);
        }

        let lbytes: &[u8] = bytemuck::cast_slice(&layer_instances);
        if lbytes.len() as u64 > self.layers_cap {
            self.layers_cap = (lbytes.len() as u64).next_power_of_two();
            self.layers_buf = Self::make_instances(&self.device, self.layers_cap);
        }
        if !lbytes.is_empty() {
            self.queue.write_buffer(&self.layers_buf, 0, lbytes);
        }

        let gs_bytes: &[u8] = bytemuck::cast_slice(&group_shapes);
        if gs_bytes.len() as u64 > self.group_shapes_cap {
            self.group_shapes_cap = (gs_bytes.len() as u64).next_power_of_two();
            self.group_shapes_buf = Self::make_storage(&self.device, self.group_shapes_cap);
            self.mat_bind = Self::make_mat_bind(&self.device, &self.mat_bgl, &self.globals, &self.backdrop_tex, &self.group_shapes_buf);
        }
        if !gs_bytes.is_empty() {
            self.queue.write_buffer(&self.group_shapes_buf, 0, gs_bytes);
        }

        let mbytes: &[u8] = bytemuck::cast_slice(&mat_instances);
        if mbytes.len() as u64 > self.materials_cap {
            self.materials_cap = (mbytes.len() as u64).next_power_of_two();
            self.materials = Self::make_instances(&self.device, self.materials_cap);
        }
        if !mbytes.is_empty() {
            self.queue.write_buffer(&self.materials, 0, mbytes);
        }

        let mn_bytes: &[u8] = bytemuck::cast_slice(&mesh_nodes);
        if mn_bytes.len() as u64 > self.mesh_nodes_cap {
            self.mesh_nodes_cap = (mn_bytes.len() as u64).next_power_of_two();
            self.mesh_nodes_buf = Self::make_storage(&self.device, self.mesh_nodes_cap);
            self.mesh_bind = Self::make_mesh_bind(&self.device, &self.mesh_bgl, &self.globals, &self.mesh_nodes_buf);
        }
        if !mn_bytes.is_empty() {
            self.queue.write_buffer(&self.mesh_nodes_buf, 0, mn_bytes);
        }

        let mesh_bytes: &[u8] = bytemuck::cast_slice(&mesh_instances);
        if mesh_bytes.len() as u64 > self.meshes_cap {
            self.meshes_cap = (mesh_bytes.len() as u64).next_power_of_two();
            self.meshes_buf = Self::make_instances(&self.device, self.meshes_cap);
        }
        if !mesh_bytes.is_empty() {
            self.queue.write_buffer(&self.meshes_buf, 0, mesh_bytes);
        }
        let gbytes: &[u8] = bytemuck::cast_slice(&glyphs);
        if gbytes.len() as u64 > self.glyphs_cap {
            self.glyphs_cap = (gbytes.len() as u64).next_power_of_two();
            self.glyphs = Self::make_instances(&self.device, self.glyphs_cap);
        }
        if !gbytes.is_empty() {
            self.queue.write_buffer(&self.glyphs, 0, gbytes);
        }

        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if bytes.len() as u64 > self.instances_cap {
            self.instances_cap = (bytes.len() as u64).next_power_of_two();
            self.instances = Self::make_instances(&self.device, self.instances_cap);
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&self.instances, 0, bytes);
        }
        self.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals { size: [w as f32, h as f32], hdr: [if self.is_hdr() { 1.0 } else { 0.0 }, 0.0] }),
        );

        let frame = match &self.present {
            Some(p) => match Self::acquire(&self.device, p) {
                Some(f) => Some(f),
                None => return, // frame skipped (occluded, timed out, ...); the next redraw retries
            },
            None => None,
        };
        let (dst_tex, can_copy_backdrop) = match (&frame, &self.target, &self.present) {
            (Some(f), _, Some(p)) => (&f.texture, p.can_copy_src),
            (None, Some(t), _) => (t, true),
            _ => return,
        };
        let root_view = dst_tex.create_view(&Default::default());
        let layer_views: Vec<wgpu::TextureView> =
            self.layer_pool[..max_layers].iter().map(|(t, _)| t.create_view(&Default::default())).collect();
        let mut enc = self.device.create_command_encoder(&Default::default());
        let cc = rgba(self.clear_color);
        let root_clear_op = wgpu::LoadOp::Clear(wgpu::Color { r: cc[0] as f64, g: cc[1] as f64, b: cc[2] as f64, a: cc[3] as f64 });
        let layer_clear_op = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);

        let mut root_cleared = false;
        let mut layer_dirty = vec![false; max_layers];
        let target_tex = |target: usize| -> &wgpu::Texture {
            if target == 0 {
                dst_tex
            } else {
                &self.layer_pool[target - 1].0
            }
        };
        let target_view = |target: usize| -> &wgpu::TextureView {
            if target == 0 {
                &root_view
            } else {
                &layer_views[target - 1]
            }
        };

        let mut idx = 0usize;
        while idx < steps.len() {
            match &steps[idx] {
                Step::CompositeLayer { src_layer, dst_target, scissor, inst_idx, opacity } => {
                    let src_has_pixels = layer_dirty[*src_layer];
                    layer_dirty[*src_layer] = false;
                    if src_has_pixels && *opacity > 0.0 {
                        if let Some((x, y, sw, sh)) = *scissor {
                            if *dst_target == 0 && !root_cleared {
                                let _clear = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some("hey-pre-layer-clear"),
                                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                        view: &root_view,
                                        resolve_target: None,
                                        ops: wgpu::Operations { load: root_clear_op, store: wgpu::StoreOp::Store },
                                    })],
                                    depth_stencil_attachment: None,
                                    timestamp_writes: None,
                                    occlusion_query_set: None,
                                });
                                root_cleared = true;
                            } else if *dst_target > 0 && !layer_dirty[*dst_target - 1] {
                                let _clear = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                                    label: Some("hey-parent-layer-clear"),
                                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                        view: target_view(*dst_target),
                                        resolve_target: None,
                                        ops: wgpu::Operations { load: layer_clear_op, store: wgpu::StoreOp::Store },
                                    })],
                                    depth_stencil_attachment: None,
                                    timestamp_writes: None,
                                    occlusion_query_set: None,
                                });
                                layer_dirty[*dst_target - 1] = true;
                            }
                            if *dst_target > 0 || can_copy_backdrop {
                                enc.copy_texture_to_texture(
                                    target_tex(*dst_target).as_image_copy(),
                                    self.backdrop_tex.as_image_copy(),
                                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                                );
                            }
                            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("hey-layer-composite-pass"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: target_view(*dst_target),
                                    resolve_target: None,
                                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            pass.set_pipeline(&self.layer_pipeline);
                            pass.set_bind_group(0, &self.layer_pool[*src_layer].1, &[]);
                            pass.set_vertex_buffer(0, self.layers_buf.slice(..));
                            pass.set_scissor_rect(x, y, sw, sh);
                            pass.draw(0..6, *inst_idx..*inst_idx + 1);
                        }
                    }
                    idx += 1;
                }
                Step::Draw { target, batch } => {
                    let cur_t = *target;
                    if batch.kind == Kind::Material {
                        if cur_t == 0 && !root_cleared {
                            let _clear = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("hey-pre-material-clear"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: &root_view,
                                    resolve_target: None,
                                    ops: wgpu::Operations { load: root_clear_op, store: wgpu::StoreOp::Store },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            root_cleared = true;
                        } else if cur_t > 0 && !layer_dirty[cur_t - 1] {
                            let _clear = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("hey-layer-pre-material-clear"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: target_view(cur_t),
                                    resolve_target: None,
                                    ops: wgpu::Operations { load: layer_clear_op, store: wgpu::StoreOp::Store },
                                })],
                                depth_stencil_attachment: None,
                                timestamp_writes: None,
                                occlusion_query_set: None,
                            });
                            layer_dirty[cur_t - 1] = true;
                        }
                        if cur_t > 0 || can_copy_backdrop {
                            enc.copy_texture_to_texture(
                                target_tex(cur_t).as_image_copy(),
                                self.backdrop_tex.as_image_copy(),
                                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                            );
                        }
                    }

                    let load = if cur_t == 0 {
                        if !root_cleared {
                            root_cleared = true;
                            root_clear_op
                        } else {
                            wgpu::LoadOp::Load
                        }
                    } else if !layer_dirty[cur_t - 1] {
                        layer_dirty[cur_t - 1] = true;
                        layer_clear_op
                    } else {
                        wgpu::LoadOp::Load
                    };

                    let mut end_seg = idx + 1;
                    while let Some(Step::Draw { target: next_t, batch: next_b }) = steps.get(end_seg) {
                        if *next_t != cur_t || next_b.kind == Kind::Material {
                            break;
                        }
                        end_seg += 1;
                    }
                    {
                        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("hey-pass"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: target_view(cur_t),
                                resolve_target: None,
                                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                        });
                        let mut bound: Option<Kind> = None;
                        for step in &steps[idx..end_seg] {
                            let Step::Draw { batch: b, .. } = step else { continue };
                            if bound != Some(b.kind) {
                                match b.kind {
                                    Kind::Glyph => {
                                        pass.set_pipeline(&self.text_pipeline);
                                        pass.set_bind_group(0, &self.text_bind, &[]);
                                        pass.set_vertex_buffer(0, self.glyphs.slice(..));
                                    }
                                    Kind::Sdf => {
                                        pass.set_pipeline(&self.sdf_pipeline);
                                        pass.set_bind_group(0, &self.sdf_bind, &[]);
                                        pass.set_vertex_buffer(0, self.glyphs.slice(..));
                                    }
                                    Kind::ColorGlyph => {
                                        pass.set_pipeline(&self.color_pipeline);
                                        pass.set_bind_group(0, &self.color_bind, &[]);
                                        pass.set_vertex_buffer(0, self.glyphs.slice(..));
                                    }
                                    Kind::Image(id) => {
                                        pass.set_pipeline(&self.image_pipeline);
                                        pass.set_bind_group(0, &self.image_cache[&id], &[]);
                                        pass.set_vertex_buffer(0, self.glyphs.slice(..));
                                    }
                                    Kind::Shape => {
                                        pass.set_pipeline(&self.pipeline);
                                        pass.set_bind_group(0, &self.bind_group, &[]);
                                        pass.set_vertex_buffer(0, self.instances.slice(..));
                                    }
                                    Kind::Material => {
                                        pass.set_pipeline(&self.mat_pipeline);
                                        pass.set_bind_group(0, &self.mat_bind, &[]);
                                        pass.set_vertex_buffer(0, self.materials.slice(..));
                                    }
                                    Kind::Mesh => {
                                        pass.set_pipeline(&self.mesh_pipeline);
                                        pass.set_bind_group(0, &self.mesh_bind, &[]);
                                        pass.set_vertex_buffer(0, self.meshes_buf.slice(..));
                                    }
                                }
                                bound = Some(b.kind);
                            }
                            let (x, y, sw, sh) = b.scissor;
                            pass.set_scissor_rect(x, y, sw, sh);
                            pass.draw(0..6, b.start..b.end);
                        }
                    }
                    idx = end_seg;
                }
            }
        }

        if !root_cleared {
            let _pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hey-clear-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &root_view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: root_clear_op, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
        }

        self.queue.submit([enc.finish()]);
        if let Some(f) = frame {
            f.present();
        }
    }
}
