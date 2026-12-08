//! GX renderer: replays each decoded GX frame on an emulated embedded framebuffer (EFB).
//!
//! The GameCube draws into a 640×528 on-chip framebuffer (colour + 24-bit depth) and gets
//! results out of it only through EFB copies (BP 0x52): to a texture in RAM, which later draws
//! sample (render-to-texture: blur, depth effects, previews), or to the external framebuffer
//! (XFB) for display, optionally clearing the EFB afterwards. This module does the same on the
//! host GPU, from the frame `gc_runtime::gx` decodes:
//!
//! * batches are drawn strictly in submission order into the EFB colour/depth targets, each with
//!   its GX blend / Z state, scissor ∩ viewport rectangle and per-pixel TEV (`gx_efb.wgsl`);
//! * at each copy the EFB rectangle is converted (copy format, colour or Z source, 2×2 box
//!   filter, intensity) into a texture kept per destination address, which draws referencing
//!   that address sample (`gx_copy.wgsl`); a copy with the clear bit then clears the rectangle;
//! * the XFB copy is fitted or cropped to the window without stretching (`gx_blit.wgsl`).
//!
//! Runs in the render world as part of the camera's Core3d schedule, before the UI pass, so
//! the overlay text still draws on top.

use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource as wgpu;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::ViewTarget;
use crate::observer::Observer;
use crate::panels::{Panel, ScreenLayout, panels};
use crate::settings::Framing;
use crate::texture_pack::{PackCache, Replacement, TexturePack};
use gc_runtime::gx::{Frame, FrameShared, RT_TAG, TevState};
use std::collections::HashMap;
use std::num::NonZeroU64;
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use wgpu::{
    AddressMode, BindGroup, BindGroupEntry, BindGroupLayout, BindGroupLayoutEntry, BindingResource,
    BindingType, BlendComponent, BlendFactor, BlendOperation, BlendState, Buffer, BufferBinding,
    BufferBindingType, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites,
    CommandEncoder, CompareFunction, DepthBiasState, DepthStencilState, Extent3d, Face, FilterMode,
    FrontFace, IndexFormat, LoadOp, MultisampleState, Operations, Origin3d, PipelineLayout,
    PipelineLayoutDescriptor, PrimitiveState, RawFragmentState as FragmentState,
    RawRenderPipelineDescriptor as RenderPipelineDescriptor,
    RawVertexBufferLayout as VertexBufferLayout, RawVertexState as VertexState,
    RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor,
    RenderPipeline, Sampler, SamplerBindingType, SamplerDescriptor, ShaderModule,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, StencilState, StoreOp,
    TexelCopyBufferLayout, TexelCopyTextureInfo, Texture, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor, TextureViewDimension, VertexAttribute, VertexFormat, VertexStepMode,
};

/// The decoder's frame queue, made available to the render world.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
pub struct GxLink(pub Arc<FrameShared>);

pub struct GxRenderPlugin(pub Option<Arc<TexturePack>>);

impl Plugin for GxRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((ExtractResourcePlugin::<GxLink>::default(), ExtractResourcePlugin::<crate::settings::Settings>::default()));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .insert_resource(GxState { game_textures: GameTextureCache { pack: self.0.clone().map(PackCache::new), ..default() }, ..default() })
            .add_systems(Core3d, gx_pass.in_set(Core3dSystems::PostProcess));
    }
}

#[derive(Resource, Default)]
struct GxState {
    gpu: Option<Gpu>,
    game_textures: GameTextureCache,
    shown: u64,
    shown_aspect: Option<f32>,
    observer_gpu: Option<Gpu>,
    shown_controls: Option<(ScreenLayout, Framing, u32, u32, u32, u32)>,
}

const TEV_UNIFORM_SIZE: u64 = 640;
const TEV_STRIDE: u64 = 768;
const COPY_UNIFORM_SIZE: u64 = 80;
const COPY_STRIDE: u64 = 256;
/// Floats per vertex: clip position (4), colour 0 (4), colour 1 (4), texcoords 0..7 (16);
/// the decoder already produces vertices in this layout (`gx::GpuVertex`).
const VERTEX_FLOATS: usize = 28;
const _: () = assert!(std::mem::size_of::<gc_runtime::gx::GpuVertex>() == VERTEX_FLOATS * 4);
const EFB_COLOR: TextureFormat = TextureFormat::Rgba8Unorm;
const EFB_DEPTH: TextureFormat = TextureFormat::Depth32Float;
const CONSOLE_ASPECT: f32 = 4.0 / 3.0;
const MAX_WIDE_ASPECT: f32 = 2.5;
const HD_GPU_BUDGET: usize = 256 << 20;

/// Every input that can affect the GX pipeline set is part of its cache identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
struct TevPipelineKey {
    zmode: u32,
    blend: u32,
    viewport: Framing,
    #[serde(default)]
    mode: u8,
    scale: u32,
}

impl TevPipelineKey {
    fn new(zmode: u32, blend: u32, viewport: Framing, mode: gc_runtime::gx::ViewportMode, scale: u32) -> Self {
        Self { zmode, blend, viewport, mode: mode as u8, scale }
    }
}

fn presentation_aspect(width: f32, height: f32, framing: Framing) -> f32 {
    if framing == Framing::Wide {
        (width / height).clamp(CONSOLE_ASPECT, MAX_WIDE_ASPECT)
    } else {
        CONSOLE_ASPECT
    }
}

fn output_geometry(width: f32, height: f32, framing: Framing, aspect: f32) -> ([f32; 4], [f32; 2]) {
    match framing {
        Framing::Fit | Framing::Wide => {
            let w = width.min(height * aspect);
            let h = height.min(width / aspect);
            ([(width - w) / 2.0, (height - h) / 2.0, w, h], [1.0, 1.0])
        }
        Framing::Fill => (
            [0.0, 0.0, width, height],
            [(width / (height * aspect)).min(1.0), (height * aspect / width).min(1.0)],
        ),
    }
}

fn camera_clip_scale(aspect: f32, zoom: f32, orthographic: bool) -> [f32; 2] {
    let x = CONSOLE_ASPECT / aspect;
    if orthographic { [x, 1.0] } else { [x * zoom, zoom] }
}

fn viewport_clip_scale(mode: gc_runtime::gx::ViewportMode, aspect: f32, zoom: f32) -> [f32; 2] {
    match mode {
        gc_runtime::gx::ViewportMode::Widescreen => camera_clip_scale(aspect, zoom, false),
        gc_runtime::gx::ViewportMode::Pillarbox => camera_clip_scale(aspect, 1.0, true),
        gc_runtime::gx::ViewportMode::Stretch => [1.0, 1.0],
    }
}

fn observer_clip_offset(batch: &gc_runtime::gx::Batch, efb_width: f32, horizontal_scale: f32, eye_offset: f32) -> f32 {
    if eye_offset == 0.0 || batch.is_orthographic() || batch.viewport_mode != gc_runtime::gx::ViewportMode::Widescreen {
        return 0.0;
    }
    // Translating the eye along view X adds a constant before the perspective divide,
    // so geometry near the camera moves farther on screen than the background.
    let offset = -eye_offset * batch.proj[0] * (2.0 * batch.viewport[0] / efb_width) * horizontal_scale;
    if offset.is_finite() { offset } else { 0.0 }
}

struct Target {
    _tex: Texture,
    view: TextureView,
    size: (u32, u32),
}

impl Target {
    fn new(device: &RenderDevice, label: &str, size: (u32, u32), format: TextureFormat) -> Target {
        let tex = device.create_texture(&TextureDescriptor {
            label: Some(label),
            size: Extent3d { width: size.0.max(1), height: size.1.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&TextureViewDescriptor::default());
        Target { _tex: tex, view, size }
    }
}

struct GameTexture {
    view: TextureView,
    sampler_key: (u8, u8, bool),
    used: u64,
    hd_bytes: usize,
    retry_hd: bool,
}

/// Texture images are immutable and can be shared by both views. EFB copies and
/// draw uniforms remain in each view's own Gpu.
#[derive(Default)]
struct GameTextureCache {
    textures: HashMap<u64, GameTexture>,
    pack: Option<PackCache>,
    hd_gpu_bytes: usize,
    tick: u64,
}

impl GameTextureCache {
    fn begin_frame(&mut self) {
        self.tick += 1;
        if self.tick % 60 == 0 {
            let cutoff = self.tick.saturating_sub(600);
            self.textures.retain(|_, texture| {
                let keep = texture.used >= cutoff && !texture.retry_hd;
                if !keep { self.hd_gpu_bytes -= texture.hd_bytes; }
                keep
            });
        }
    }
}

struct Gpu {
    tev_module: ShaderModule,
    /// Bind-group contract (also exercised by `every_gx_bind_group_matches_the_pipeline_that_consumes_it`):
    /// `tev_bgl` → `build_tev_pipeline` / `tev_pipelines`; `copy_bgl` → `copy_pipeline`;
    /// `clear_bgl` → `clear_pipelines`; `blit_bgl` → `build_blit_pipeline` / `blit_pipelines`.
    tev_bgl: BindGroupLayout,
    tev_layout: PipelineLayout,
    /// Pipelines per GX state, viewport mode, and internal scale; shared with prewarm threads.
    tev_pipelines: Arc<Mutex<HashMap<TevPipelineKey, RenderPipeline>>>,
    copy_bgl: BindGroupLayout,
    copy_pipeline: RenderPipeline,
    clear_bgl: BindGroupLayout,
    clear_module: ShaderModule,
    clear_layout: PipelineLayout,
    clear_pipelines: HashMap<(bool, bool, bool), RenderPipeline>,
    blit_module: ShaderModule,
    blit_bgl: BindGroupLayout,
    blit_layout: PipelineLayout,
    blit_pipelines: HashMap<TextureFormat, RenderPipeline>,
    blit_sampler: Sampler,
    blit_group: Option<BindGroup>,
    /// Display parameters for the blit (gamma).
    display_buf: Buffer,

    efb: Option<(Target, Target)>,
    xfb: Option<Target>,
    /// EFB-copy textures by destination address.
    rts: HashMap<u32, Target>,
    samplers: HashMap<(u8, u8, bool), Sampler>,
    white: TextureView,
    vertex_buf: Option<Buffer>,
    index_buf: Option<Buffer>,
    tev_buf: Option<Buffer>,
    copy_buf: Buffer,
}

fn shader(device: &RenderDevice, label: &str, src: &str) -> ShaderModule {
    // PipelineCache keeps its ShaderCache private; GX builds raw dynamic pipelines from embedded WGSL.
    device.create_and_validate_shader_module(ShaderModuleDescriptor { label: Some(label), source: ShaderSource::Wgsl(src.into()) })
}

fn uniform_entry(binding: u32, size: u64) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::VERTEX_FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: NonZeroU64::new(size),
        },
        count: None,
    }
}

fn texture_entry(binding: u32, sample_type: TextureSampleType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture { sample_type, view_dimension: TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}

fn layout(device: &RenderDevice, bgl: &BindGroupLayout) -> PipelineLayout {
    device.create_pipeline_layout(&PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(bgl)], immediate_size: 0 })
}

/// GX compare function (Z mode bits 1-3).
fn compare(f: u32) -> CompareFunction {
    match f {
        0 => CompareFunction::Never,
        1 => CompareFunction::Less,
        2 => CompareFunction::Equal,
        3 => CompareFunction::LessEqual,
        4 => CompareFunction::Greater,
        5 => CompareFunction::NotEqual,
        6 => CompareFunction::GreaterEqual,
        _ => CompareFunction::Always,
    }
}

/// GX blend factor (the source side reads the destination colour for 2/3, like hardware).
fn blend_factor(f: u32, src_side: bool) -> BlendFactor {
    match f {
        0 => BlendFactor::Zero,
        1 => BlendFactor::One,
        2 if src_side => BlendFactor::Dst,
        2 => BlendFactor::Src,
        3 if src_side => BlendFactor::OneMinusDst,
        3 => BlendFactor::OneMinusSrc,
        4 => BlendFactor::SrcAlpha,
        5 => BlendFactor::OneMinusSrcAlpha,
        6 => BlendFactor::DstAlpha,
        _ => BlendFactor::OneMinusDstAlpha,
    }
}

/// Colour target state for a GX blend mode register (BP 0x41).
fn color_target(blend: u32) -> ColorTargetState {
    let enabled = blend & 1 != 0;
    let logic = (blend >> 1) & 1 != 0;
    let subtract = (blend >> 11) & 1 != 0;
    let logic_op = (blend >> 12) & 15;
    let mut write_mask = ColorWrites::empty();
    if (blend >> 3) & 1 != 0 {
        write_mask |= ColorWrites::COLOR;
    }
    if (blend >> 4) & 1 != 0 {
        write_mask |= ColorWrites::ALPHA;
    }
    let comp = |src, dst, operation| {
        let c = BlendComponent { src_factor: src, dst_factor: dst, operation };
        Some(BlendState { color: c, alpha: c })
    };
    let state = if subtract {
        comp(BlendFactor::One, BlendFactor::One, BlendOperation::ReverseSubtract)
    } else if enabled {
        comp(blend_factor((blend >> 8) & 7, true), blend_factor((blend >> 5) & 7, false), BlendOperation::Add)
    } else if logic {
        // Logic ops the blend unit can express: CLEAR, COPY, NOOP, SET.
        match logic_op {
            0 => comp(BlendFactor::Zero, BlendFactor::Zero, BlendOperation::Add),
            5 => {
                write_mask = ColorWrites::empty();
                None
            }
            15 => comp(BlendFactor::One, BlendFactor::One, BlendOperation::Max),
            _ => None,
        }
    } else {
        None
    };
    ColorTargetState { format: EFB_COLOR, blend: state, write_mask }
}

fn tev_bytes(t: &TevState, clip_scale: [f32; 2], clip_offset: f32) -> Vec<u8> {
    let mut b = Vec::with_capacity(TEV_STRIDE as usize);
    for st in &t.stages {
        for v in st {
            b.extend_from_slice(&v.to_le_bytes());
        }
    }
    for v in t.regs.iter().chain(t.konst.iter()).flatten() {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in &t.params {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in t.fog.iter().chain(t.fog_color.iter()) {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in t.tex_size.iter().flatten() {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in t.ind.iter().chain(t.ind_cmd.iter()).chain(t.ind_mtx.iter()) {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for v in [clip_scale[0], clip_scale[1], clip_offset, 0.0] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    debug_assert_eq!(b.len() as u64, TEV_UNIFORM_SIZE);
    b.resize(TEV_STRIDE as usize, 0);
    b
}

/// A decoded copy: where it reads, where it goes, and how.
struct Copy {
    at: usize,
    xfb: bool,
    clear: bool,
    src: [u32; 4],
    dst_size: (u32, u32),
    addr: u32,
    regs: [u32; 8],
    params: Vec<u8>,
}

fn decode_copies(f: &Frame, scale: u32) -> Vec<Copy> {
    let bits = |v: u32, lo: u32, n: u32| (v >> lo) & ((1 << n) - 1);
    f.copies
        .iter()
        .enumerate()
        .map(|(k, &(at, cmd, src, size, dst))| {
            let regs = f.copy_regs.get(k).copied().unwrap_or_default();
            let xfb = cmd & (1 << 14) != 0;
            let rect = [bits(src, 0, 10), bits(src, 10, 10), bits(size, 0, 10) + 1, bits(size, 10, 10) + 1];
            let half = !xfb && (cmd >> 9) & 1 != 0;
            // Copies keep the internal resolution (like Dolphin's scaled EFB copies): the
            // destination is the source rectangle times the scale (halved by the box filter).
            let (sw, sh) = (rect[2] * scale, rect[3] * scale);
            let dst_size = if half { ((sw / 2).max(1), (sh / 2).max(1)) } else { (sw, sh) };
            let fmt = if xfb { 6 } else { bits(cmd, 4, 3) | bits(cmd, 3, 1) << 3 };
            let pixfmt = regs[0] & 7;
            let depth = pixfmt == 3;
            // flags: intensity conversion, EFB pixel format, and for display copies the output
            // gamma (BP 0x52 bits 7-8: 1.0 / 1.7 / 2.2).
            let gamma = if xfb { (cmd >> 7) & 3 } else { 0 };
            let flags = ((cmd >> 15) & 1) | (pixfmt << 8) | (gamma << 16);
            let (ar, gb, z) = (regs[1], regs[2], regs[3]);
            let clear_color = [
                (ar & 0xFF) as f32 / 255.0,
                ((gb >> 8) & 0xFF) as f32 / 255.0,
                (gb & 0xFF) as f32 / 255.0,
                ((ar >> 8) & 0xFF) as f32 / 255.0,
            ];
            let mut params = Vec::with_capacity(COPY_STRIDE as usize);
            for v in rect.iter().chain([fmt, half as u32, depth as u32, flags].iter()) {
                params.extend_from_slice(&v.to_le_bytes());
            }
            for v in clear_color.iter().chain([(z & 0xFF_FFFF) as f32 / 16_777_215.0, scale as f32, 0.0, 0.0].iter()) {
                params.extend_from_slice(&v.to_le_bytes());
            }
            // Vertical copy filter (BP 0x53/0x54, 7 x 6-bit coefficients, sum normally 64):
            // weights of the rows above / at / below each pixel. Colour copies only; reset
            // state (never programmed) acts as a plain copy.
            let (f0, f1) = (regs[6], regs[7]);
            let w = |r: u32, i: u32| ((r >> (6 * i)) & 0x3F) as f32;
            let filter = if (f0 | f1) & 0xFF_FFFF == 0 {
                [0.0, 64.0, 0.0]
            } else {
                [w(f0, 0) + w(f0, 1) + w(f0, 2), w(f0, 3), w(f1, 0) + w(f1, 1) + w(f1, 2)]
            };
            // BP 0x52 bits 0/1: clamp the filter's top / bottom rows to the source rectangle.
            let clamp = (cmd & 3) as f32;
            for v in [filter[0] / 64.0, filter[1] / 64.0, filter[2] / 64.0, clamp] {
                params.extend_from_slice(&v.to_le_bytes());
            }
            params.resize(COPY_STRIDE as usize, 0);
            Copy {
                at,
                xfb,
                clear: (cmd >> 11) & 1 != 0,
                src: rect,
                dst_size,
                addr: (dst & 0xFF_FFFF) << 5,
                regs,
                params,
            }
        })
        .collect()
}

impl Gpu {
    fn new(device: &RenderDevice, queue: &RenderQueue, viewport: Framing, scale: u32) -> Gpu {
        #[cfg(test)]
        let _ = (viewport, scale); // Prewarming is disabled in unit tests for determinism.
        let tev_module = shader(device, "gx_tev", include_str!("gx_efb.wgsl"));
        let copy_module = shader(device, "gx_copy", include_str!("gx_copy.wgsl"));
        let blit_module = shader(device, "gx_blit", include_str!("gx_blit.wgsl"));
        let float = TextureSampleType::Float { filterable: true };

        let mut tev_entries = vec![uniform_entry(0, TEV_UNIFORM_SIZE)];
        for i in 0..8 {
            tev_entries.push(texture_entry(1 + 2 * i, float));
            tev_entries.push(sampler_entry(2 + 2 * i));
        }
        let tev_bgl = device.create_bind_group_layout("gx_tev", &tev_entries);
        let tev_layout = layout(device, &tev_bgl);

        let copy_bgl = device.create_bind_group_layout(
            "gx_copy",
            &[
                uniform_entry(0, COPY_UNIFORM_SIZE),
                texture_entry(1, TextureSampleType::Float { filterable: false }),
                texture_entry(2, TextureSampleType::Depth),
            ],
        );
        let copy_layout = layout(device, &copy_bgl);
        let copy_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("gx_copy"),
            layout: Some(&copy_layout),
            vertex: VertexState { module: &copy_module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &copy_module,
                entry_point: Some("fs_copy"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState { format: EFB_COLOR, blend: None, write_mask: ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let clear_bgl = device.create_bind_group_layout("gx_clear", &[uniform_entry(0, COPY_UNIFORM_SIZE)]);
        let clear_layout = layout(device, &clear_bgl);

        let blit_bgl = device.create_bind_group_layout(
            "gx_blit",
            &[
                texture_entry(0, float),
                sampler_entry(1),
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: NonZeroU64::new(16) },
                    count: None,
                },
            ],
        );
        let blit_layout = layout(device, &blit_bgl);
        let blit_sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        });

        let white_tex = device.create_texture(&TextureDescriptor {
            label: Some("gx_white"),
            size: Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            TexelCopyTextureInfo { texture: &white_tex, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All },
            &[255; 4],
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: None },
            Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        );
        let white = white_tex.create_view(&TextureViewDescriptor::default());
        let copy_buf = device.create_buffer(&BufferDescriptor {
            label: Some("gx_copy_params"),
            size: COPY_STRIDE * 256,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Prebuild the pipelines for every GX pixel state seen in earlier sessions (plus the
        // common ones) on background threads: compiling one takes long enough to drop frames
        // when a new state first appears mid-game (e.g. a new menu or effect).
        let tev_pipelines: Arc<Mutex<HashMap<TevPipelineKey, RenderPipeline>>> = Default::default();
        #[cfg(not(test))]
        let keys = {
            let mut keys: Vec<TevPipelineKey> = COMMON_PIPELINES.iter()
                .map(|&(zmode, blend)| TevPipelineKey::new(zmode, blend, viewport, gc_runtime::gx::ViewportMode::Widescreen, scale))
                .collect();
            for key in load_pipeline_keys(viewport, scale) {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
            Arc::new(Mutex::new(keys))
        };
        #[cfg(not(test))]
        for _ in 0..2 {
            let (device, module, layout, keys, map) =
                (device.clone(), tev_module.clone(), tev_layout.clone(), keys.clone(), tev_pipelines.clone());
            let _ = std::thread::Builder::new().name("gx-pipeline-prewarm".into()).spawn(move || loop {
                let Some(key) = keys.lock().unwrap().pop() else { break };
                if map.lock().unwrap().contains_key(&key) {
                    continue;
                }
                let p = build_tev_pipeline(&device, &module, &layout, key);
                map.lock().unwrap().entry(key).or_insert(p);
            });
        }

        let display_buf = device.create_buffer(&BufferDescriptor {
            label: Some("gx_display"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut gpu = Gpu {
            display_buf,
            tev_module,
            tev_bgl,
            tev_layout,
            tev_pipelines,
            copy_bgl,
            copy_pipeline,
            clear_bgl,
            clear_module: copy_module,
            clear_layout,
            clear_pipelines: HashMap::new(),
            blit_module,
            blit_bgl,
            blit_layout,
            blit_pipelines: HashMap::new(),
            blit_sampler,
            blit_group: None,
            efb: None,
            xfb: None,
            rts: HashMap::new(),
            samplers: HashMap::new(),
            white,
            vertex_buf: None,
            index_buf: None,
            tev_buf: None,
            copy_buf,
        };
        // All 8 copy-clear variants up front (small; avoids a stall on first use).
        for k in 0..8u32 {
            gpu.clear_pipeline(device, (k & 1 != 0, k & 2 != 0, k & 4 != 0));
        }
        gpu
    }

    /// Make sure the pipeline for this draw state exists. A state never seen before compiles
    /// here (once per install: it is recorded and prebuilt in the background next time).
    fn tev_pipeline(&mut self, device: &RenderDevice, key: TevPipelineKey) {
        if self.tev_pipelines.lock().unwrap().contains_key(&key) {
            return;
        }
        let p = build_tev_pipeline(device, &self.tev_module, &self.tev_layout, key);
        self.tev_pipelines.lock().unwrap().insert(key, p);
        remember_pipeline_key(key);
    }
}

/// Where per-user data lives (same folder as controls.json).
fn data_dir() -> std::path::PathBuf {
    std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into()).join("AnimalCrossingRustPort")
}

fn pipeline_cache_path() -> std::path::PathBuf {
    data_dir().join("pipelines.json")
}

/// Common GX pixel states (inherited from the MKDD port: opaque, alpha-blended, additive, Z
/// variants). BMX's own states are learned at runtime into pipelines.json.
#[cfg(not(test))]
const COMMON_PIPELINES: &[(u32, u32)] = &[
    (0x1f, 0x501c), (0x1f, 0x5018), (0x16, 0x3118), (0x17, 0x3118), (0x0d, 0x5935), (0x0d, 0x5135),
    (0x00, 0x54bd), (0x00, 0x54ad), (0x07, 0xf4ad), (0x07, 0x34a9), (0x06, 0x34b9), (0x17, 0x34a9),
    (0x16, 0x34a9), (0x07, 0x3118), (0x00, 0x34b9), (0x00, 0x3118), (0x17, 0x34b9), (0x06, 0x3118),
];

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum StoredPipelineKey {
    Current(TevPipelineKey),
    Legacy((u32, u32)),
}

fn load_pipeline_keys(viewport: Framing, scale: u32) -> Vec<TevPipelineKey> {
    std::fs::read_to_string(pipeline_cache_path())
        .ok()
        .and_then(|t| serde_json::from_str::<Vec<StoredPipelineKey>>(&t).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|stored| match stored {
            StoredPipelineKey::Current(key) => key,
            StoredPipelineKey::Legacy((zmode, blend)) => TevPipelineKey::new(zmode, blend, viewport, gc_runtime::gx::ViewportMode::Widescreen, scale),
        })
        .collect()
}

fn remember_pipeline_key(key: TevPipelineKey) {
    let mut keys = load_pipeline_keys(key.viewport, key.scale);
    if keys.contains(&key) {
        return;
    }
    keys.push(key);
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(t) = serde_json::to_string(&keys) {
        let _ = std::fs::write(pipeline_cache_path(), t);
    }
}

fn batch_pipeline_key(batch: &gc_runtime::gx::Batch, viewport: Framing, scale: u32) -> TevPipelineKey {
    TevPipelineKey::new(batch.tev.pipe[0] | (batch.cull << 24), batch.tev.pipe[1], viewport, batch.viewport_mode, scale)
}

fn build_tev_pipeline(device: &RenderDevice, module: &ShaderModule, layout: &PipelineLayout, key: TevPipelineKey) -> RenderPipeline {
    {
        let TevPipelineKey { zmode, blend, .. } = key;
        let attrs = [
            VertexAttribute { format: VertexFormat::Float32x4, offset: 0, shader_location: 0 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 16, shader_location: 1 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 32, shader_location: 2 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 48, shader_location: 3 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 64, shader_location: 4 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 80, shader_location: 5 },
            VertexAttribute { format: VertexFormat::Float32x4, offset: 96, shader_location: 6 },
        ];
        let (depth_compare, depth_write) = if zmode & 1 != 0 {
            (compare((zmode >> 1) & 7), (zmode >> 4) & 1 != 0)
        } else {
            (CompareFunction::Always, false)
        };
        // BP GEN_MODE's hardware encodings are 1 = discard CCW, 2 = discard CW in
        // our Y-up clip space. The GX SDK swaps its public Front and Back values.
        let cull_mode = match (zmode >> 24) & 3 {
            1 => Some(Face::Front),
            2 => Some(Face::Back),
            _ => None,
        };
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("gx_tev"),
            layout: Some(layout),
            vertex: VertexState {
                module,
                entry_point: Some("vs_tev"),
                compilation_options: Default::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: (VERTEX_FLOATS * 4) as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &attrs,
                })],
            },
            primitive: PrimitiveState { front_face: FrontFace::Ccw, cull_mode, ..Default::default() },
            depth_stencil: Some(DepthStencilState {
                format: EFB_DEPTH,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(depth_compare),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module,
                entry_point: Some("fs_tev"),
                compilation_options: Default::default(),
                targets: &[Some(color_target(blend))],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

fn build_blit_pipeline(device: &RenderDevice, module: &ShaderModule, layout: &PipelineLayout, format: TextureFormat) -> RenderPipeline {
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("gx_blit"),
        layout: Some(layout),
        vertex: VertexState { module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
        primitive: PrimitiveState::default(),
        depth_stencil: None,
        multisample: MultisampleState::default(),
        fragment: Some(FragmentState {
            module,
            entry_point: Some(if format.is_srgb() { "fs_blit_srgb" } else { "fs_blit" }),
            compilation_options: Default::default(),
            targets: &[Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Gpu {
    /// Clear pipeline for (colour update, alpha update, Z update).
    fn clear_pipeline(&mut self, device: &RenderDevice, key: (bool, bool, bool)) {
        if self.clear_pipelines.contains_key(&key) {
            return;
        }
        let mut write_mask = ColorWrites::empty();
        if key.0 {
            write_mask |= ColorWrites::COLOR;
        }
        if key.1 {
            write_mask |= ColorWrites::ALPHA;
        }
        let p = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("gx_clear"),
            layout: Some(&self.clear_layout),
            vertex: VertexState { module: &self.clear_module, entry_point: Some("vs_clear"), compilation_options: Default::default(), buffers: &[] },
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: EFB_DEPTH,
                depth_write_enabled: Some(key.2),
                depth_compare: Some(CompareFunction::Always),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &self.clear_module,
                entry_point: Some("fs_clear"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState { format: EFB_COLOR, blend: None, write_mask })],
            }),
            multiview_mask: None,
            cache: None,
        });
        self.clear_pipelines.insert(key, p);
    }

    fn sampler(&mut self, device: &RenderDevice, key: (u8, u8, bool)) -> Sampler {
        let mode = |w: u8| match w {
            1 => AddressMode::Repeat,
            2 => AddressMode::MirrorRepeat,
            _ => AddressMode::ClampToEdge,
        };
        self.samplers
            .entry(key)
            .or_insert_with(|| {
                let filter = if key.2 { FilterMode::Linear } else { FilterMode::Nearest };
                device.create_sampler(&SamplerDescriptor {
                    address_mode_u: mode(key.0),
                    address_mode_v: mode(key.1),
                    mag_filter: filter,
                    min_filter: filter,
                    ..Default::default()
                })
            })
            .clone()
    }

    /// View + sampler for a texture slot key (decoded texture, EFB copy, or white).
    fn slot(&mut self, device: &RenderDevice, queue: &RenderQueue, frames: &FrameShared, cache: &mut GameTextureCache, key: Option<u64>) -> (TextureView, Sampler) {
        let Some(key) = key else {
            return (self.white.clone(), self.sampler(device, (0, 0, false)));
        };
        if key & 0xFFFF_0000_0000_0000 == RT_TAG {
            let mode = ((key >> 32) & 0xFFFF) as u32;
            let s = self.sampler(device, ((mode & 3) as u8, ((mode >> 2) & 3) as u8, (mode >> 4) & 1 != 0));
            let view = self.rts.get(&(key as u32)).map_or_else(|| self.white.clone(), |t| t.view.clone());
            return (view, s);
        }
        let tick = cache.tick;
        if let Some(t) = cache.textures.get_mut(&key) {
            t.used = tick;
            let (v, sk) = (t.view.clone(), t.sampler_key);
            return (v, self.sampler(device, sk));
        }
        let Some(t) = frames.texture(key) else {
            return (self.white.clone(), self.sampler(device, (0, 0, false)));
        };
        let replacement = match (t.replacement_key, cache.pack.as_mut()) {
            (Some(source), Some(pack)) => pack.replacement(source, tick, device.limits().max_texture_dimension_2d, |bytes| {
                Self::reserve_hd(&mut cache.textures, &mut cache.hd_gpu_bytes, tick, bytes)
            }),
            _ => Replacement::Missing,
        };
        let retry_hd = matches!(replacement, Replacement::Deferred);
        let (view, hd_bytes) = match replacement {
            Replacement::Ready(hd) => (
                Self::upload_game_texture(device, queue, hd.width, hd.height, &hd.rgba),
                hd.rgba.len(),
            ),
            _ => (Self::upload_game_texture(device, queue, t.width, t.height, t.rgba()), 0),
        };
        let sampler_key = (t.wrap_s, t.wrap_t, t.linear);
        cache.hd_gpu_bytes += hd_bytes;
        cache.textures.insert(key, GameTexture { view: view.clone(), sampler_key, used: tick, hd_bytes, retry_hd });
        (view, self.sampler(device, sampler_key))
    }

    fn upload_game_texture(device: &RenderDevice, queue: &RenderQueue, width: u32, height: u32, rgba: &[u8]) -> TextureView {
        let size = Extent3d { width, height, depth_or_array_layers: 1 };
        let tex = device.create_texture(&TextureDescriptor {
            label: Some("gx_texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            // Non-sRGB: TEV math runs on the raw (gamma-space) values like the hardware does.
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: Origin3d::ZERO, aspect: TextureAspect::All },
            rgba,
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: None },
            size,
        );
        tex.create_view(&TextureViewDescriptor::default())
    }

    fn reserve_hd(textures: &mut HashMap<u64, GameTexture>, hd_gpu_bytes: &mut usize, tick: u64, bytes: usize) -> bool {
        while *hd_gpu_bytes + bytes > HD_GPU_BUDGET {
            // Protect the current frame's bind groups and avoid churn in a steady scene.
            let old = textures.iter()
                .filter(|(_, tex)| tex.hd_bytes != 0 && tex.used < tick.saturating_sub(1))
                .min_by_key(|(key, tex)| (tex.used, **key))
                .map(|(&key, _)| key);
            let Some(old) = old.and_then(|key| textures.remove(&key)) else {
                return false;
            };
            *hd_gpu_bytes -= old.hd_bytes;
        }
        true
    }

    fn ensure_buffer(device: &RenderDevice, buf: &mut Option<Buffer>, size: u64, usage: BufferUsages, label: &str) {
        if buf.as_ref().is_none_or(|b| b.size() < size) {
            *buf = Some(device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: size.next_power_of_two().max(1 << 16),
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
    }

    /// Replay one GX frame: draws, EFB copies, clears; ends with the XFB updated.
    /// `scale`: internal resolution multiplier (the EFB and every copy are rendered that many
    /// times larger than the console's 640x528 and downsampled for display: supersampling).
    fn render_frame(&mut self, device: &RenderDevice, queue: &RenderQueue, enc: &mut CommandEncoder, frames: &FrameShared, cache: &mut GameTextureCache, f: &Frame, scale: u32, viewport: Framing, camera: (f32, f32), eye_offset: f32) {
        let scale = scale.clamp(1, 8);
        let efb_size = (f.efb[0] as u32 * scale, f.efb[1] as u32 * scale);
        if self.efb.as_ref().is_none_or(|(c, _)| c.size != efb_size) {
            let color = Target::new(device, "gx_efb_color", efb_size, EFB_COLOR);
            let depth = Target::new(device, "gx_efb_depth", efb_size, EFB_DEPTH);
            // Power-on state: black, depth at the far plane.
            enc.begin_render_pass(&RenderPassDescriptor {
                label: Some("gx_efb_init"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &color.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations { load: LoadOp::Clear(wgpu_types::Color::BLACK), store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth.view,
                    depth_ops: Some(Operations { load: LoadOp::Clear(1.0), store: StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.efb = Some((color, depth));
        }

        let copies = decode_copies(f, scale);
        for c in &copies {
            if c.xfb {
                if self.xfb.as_ref().is_none_or(|t| t.size != c.dst_size) {
                    self.xfb = Some(Target::new(device, "gx_xfb", c.dst_size, EFB_COLOR));
                    self.blit_group = None;
                }
            } else if self.rts.get(&c.addr).is_none_or(|t| t.size != c.dst_size) {
                self.rts.insert(c.addr, Target::new(device, "gx_efb_copy", c.dst_size, EFB_COLOR));
            }
        }

        // Vertices, triangle indices and TEV uniforms for every batch. The decoder's vertices
        // are already in the GPU layout: each batch is one block copy, drawn indexed with its
        // vertex block as the base.
        let total_v: usize = f.batches.iter().map(|b| b.verts.len()).sum();
        let total_i: usize = f.batches.iter().map(|b| b.indices.len()).sum();
        let mut verts: Vec<gc_runtime::gx::GpuVertex> = Vec::with_capacity(total_v);
        let mut indices: Vec<u32> = Vec::with_capacity(total_i);
        let mut tev: Vec<u8> = Vec::with_capacity(f.batches.len() * TEV_STRIDE as usize);
        let mut ranges = Vec::with_capacity(f.batches.len());
        for b in &f.batches {
            let base = verts.len() as i32;
            let start = indices.len() as u32;
            verts.extend_from_slice(&b.verts);
            indices.extend_from_slice(&b.indices);
            ranges.push((start..indices.len() as u32, base));
            let (aspect, zoom) = camera;
            let clip_scale = viewport_clip_scale(b.viewport_mode, aspect, zoom);
            let offset = observer_clip_offset(b, f.efb[0], clip_scale[0], eye_offset);
            tev.extend_from_slice(&tev_bytes(&b.tev, clip_scale, offset));
        }
        let vbytes = verts.len() * VERTEX_FLOATS * 4;
        Self::ensure_buffer(device, &mut self.vertex_buf, vbytes as u64, BufferUsages::VERTEX, "gx_vertices");
        Self::ensure_buffer(device, &mut self.index_buf, (indices.len() * 4) as u64, BufferUsages::INDEX, "gx_indices");
        Self::ensure_buffer(device, &mut self.tev_buf, tev.len() as u64, BufferUsages::UNIFORM, "gx_tev_uniforms");
        let (vbuf, ibuf, tbuf) = (self.vertex_buf.clone().unwrap(), self.index_buf.clone().unwrap(), self.tev_buf.clone().unwrap());
        if !verts.is_empty() {
            // SAFETY: GpuVertex is repr(C) plain f32 data, viewed as bytes (the GPU wants
            // little-endian f32, which is the host layout on every supported target).
            let bytes = unsafe { std::slice::from_raw_parts(verts.as_ptr() as *const u8, vbytes) };
            queue.write_buffer(&vbuf, 0, bytes);
        }
        if !indices.is_empty() {
            // SAFETY: u32 data viewed as bytes (little-endian host, as above).
            let bytes = unsafe { std::slice::from_raw_parts(indices.as_ptr() as *const u8, indices.len() * 4) };
            queue.write_buffer(&ibuf, 0, bytes);
        }
        if !tev.is_empty() {
            queue.write_buffer(&tbuf, 0, &tev);
        }
        let copy_params: Vec<u8> = copies.iter().take(256).flat_map(|c| c.params.iter().copied()).collect();
        if !copy_params.is_empty() {
            queue.write_buffer(&self.copy_buf, 0, &copy_params);
        }

        // Pipelines and bind groups (textures resolved now; EFB-copy views exist already).
        let mut groups: HashMap<[Option<u64>; 8], BindGroup> = HashMap::new();
        let mut batch_group = Vec::with_capacity(f.batches.len());
        for b in &f.batches {
            let key = batch_pipeline_key(b, viewport, scale);
            self.tev_pipeline(device, key);
            let key = b.tev.textures;
            if !groups.contains_key(&key) {
                let slots: Vec<(TextureView, Sampler)> = key.iter().map(|k| self.slot(device, queue, frames, cache, *k)).collect();
                let mut entries = vec![BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding { buffer: &tbuf, offset: 0, size: NonZeroU64::new(TEV_UNIFORM_SIZE) }),
                }];
                for (i, (v, s)) in slots.iter().enumerate() {
                    entries.push(BindGroupEntry { binding: 1 + 2 * i as u32, resource: BindingResource::TextureView(v) });
                    entries.push(BindGroupEntry { binding: 2 + 2 * i as u32, resource: BindingResource::Sampler(s) });
                }
                let g = device.create_bind_group("gx_tev", &self.tev_bgl, &entries);
                groups.insert(key, g);
            }
            batch_group.push(key);
        }
        let pipes: HashMap<TevPipelineKey, RenderPipeline> = {
            let map = self.tev_pipelines.lock().unwrap();
            f.batches.iter().map(|b| batch_pipeline_key(b, viewport, scale)).filter_map(|k| map.get(&k).map(|p| (k, p.clone()))).collect()
        };
        for c in copies.iter().filter(|c| c.clear) {
            let (z, b) = (c.regs[4], c.regs[5]);
            self.clear_pipeline(device, ((b >> 3) & 1 != 0, (b >> 4) & 1 != 0, (z >> 4) & 1 != 0));
        }
        let (efb_color, efb_depth) = {
            let (c, d) = self.efb.as_ref().unwrap();
            (c.view.clone(), d.view.clone())
        };
        let copy_group = device.create_bind_group(
            "gx_copy",
            &self.copy_bgl,
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding { buffer: &self.copy_buf, offset: 0, size: NonZeroU64::new(COPY_UNIFORM_SIZE) }),
                },
                BindGroupEntry { binding: 1, resource: BindingResource::TextureView(&efb_color) },
                BindGroupEntry { binding: 2, resource: BindingResource::TextureView(&efb_depth) },
            ],
        );
        let clear_group = device.create_bind_group(
            "gx_clear",
            &self.clear_bgl,
            &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding { buffer: &self.copy_buf, offset: 0, size: NonZeroU64::new(COPY_UNIFORM_SIZE) }),
            }],
        );

        let efb_pass = |enc: &mut CommandEncoder, label: &'static str| {
            enc.begin_render_pass(&RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &efb_color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations { load: LoadOp::Load, store: StoreOp::Store },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &efb_depth,
                    depth_ops: Some(Operations { load: LoadOp::Load, store: StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime()
        };

        let mut next = 0usize;
        let mut draw_until = |enc: &mut CommandEncoder, end: usize| {
            if next >= end {
                return;
            }
            let mut pass = efb_pass(enc, "gx_draws");
            pass.set_vertex_buffer(0, Some(vbuf.slice(..).deref().clone()));
            pass.set_index_buffer(ibuf.slice(..).deref().clone(), IndexFormat::Uint32);
            for i in next..end.min(f.batches.len()) {
                let b = &f.batches[i];
                let (r, base) = &ranges[i];
                let [mut x0, y0, mut x1, y1] = b.rect.map(|v| v * scale);
                if b.viewport_mode == gc_runtime::gx::ViewportMode::Pillarbox && camera.0 > CONSOLE_ASPECT {
                    let center = efb_size.0 as f32 / 2.0;
                    let horizontal = CONSOLE_ASPECT / camera.0;
                    x0 = (center + (x0 as f32 - center) * horizontal).floor() as u32;
                    x1 = (center + (x1 as f32 - center) * horizontal).ceil() as u32;
                }
                let (x1, y1) = (x1.min(efb_size.0), y1.min(efb_size.1));
                if r.is_empty() || x1 <= x0 || y1 <= y0 {
                    continue;
                }
                pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                let Some(pipe) = pipes.get(&batch_pipeline_key(b, viewport, scale)) else { continue };
                pass.set_pipeline(pipe);
                pass.set_bind_group(0, &groups[&batch_group[i]], &[(i as u64 * TEV_STRIDE) as u32]);
                pass.draw_indexed(r.clone(), *base, 0..1);
            }
            next = end;
        };

        for (k, c) in copies.iter().enumerate().take(256) {
            draw_until(enc, c.at);
            let offset = (k as u64 * COPY_STRIDE) as u32;
            let dst = if c.xfb { self.xfb.as_ref() } else { self.rts.get(&c.addr) };
            if let Some(dst) = dst {
                let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
                    label: Some("gx_efb_copy"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &dst.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations { load: LoadOp::Load, store: StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.copy_pipeline);
                pass.set_bind_group(0, &copy_group, &[offset]);
                pass.draw(0..3, 0..1);
            }
            if c.clear {
                let [x, y, w, h] = c.src.map(|v| v * scale);
                let (x1, y1) = ((x + w).min(efb_size.0), (y + h).min(efb_size.1));
                if x1 > x && y1 > y {
                    let (z, b) = (c.regs[4], c.regs[5]);
                    let key = ((b >> 3) & 1 != 0, (b >> 4) & 1 != 0, (z >> 4) & 1 != 0);
                    let mut pass = efb_pass(enc, "gx_efb_clear");
                    pass.set_scissor_rect(x, y, x1 - x, y1 - y);
                    pass.set_pipeline(&self.clear_pipelines[&key]);
                    pass.set_bind_group(0, &clear_group, &[offset]);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        draw_until(enc, f.batches.len());
    }

    /// Show the XFB in the window (4:3, letterboxed).
    fn blit(&mut self, device: &RenderDevice, queue: &RenderQueue, enc: &mut CommandEncoder, target: &ViewTarget, gamma: f32, framing: Framing, aspect: f32, panel: Panel, clear: bool) {
        let ([x, y, w, h], [u, v]) = output_geometry(panel.width as f32, panel.height as f32, framing, aspect);
        let disp = [gamma, u, v, 0.0].map(f32::to_le_bytes);
        queue.write_buffer(&self.display_buf, 0, disp.as_flattened());
        let format = target.main_texture_format();
        if !self.blit_pipelines.contains_key(&format) {
            let p = build_blit_pipeline(device, &self.blit_module, &self.blit_layout, format);
            self.blit_pipelines.insert(format, p);
        }
        let Some(xfb) = self.xfb.as_ref() else { return };
        if self.blit_group.is_none() {
            self.blit_group = Some(device.create_bind_group(
                "gx_blit",
                &self.blit_bgl,
                &[
                    BindGroupEntry { binding: 0, resource: BindingResource::TextureView(&xfb.view) },
                    BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&self.blit_sampler) },
                    BindGroupEntry { binding: 2, resource: self.display_buf.as_entire_binding() },
                ],
            ));
        }
        let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
            label: Some("gx_blit"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target.main_texture_view(),
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: if clear { LoadOp::Clear(wgpu_types::Color::BLACK) } else { LoadOp::Load },
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(panel.x as f32 + x, panel.y as f32 + y, w, h, 0.0, 1.0);
        pass.set_scissor_rect(panel.x, panel.y, panel.width, panel.height);
        pass.set_pipeline(&self.blit_pipelines[&format]);
        pass.set_bind_group(0, self.blit_group.as_ref().unwrap(), &[]);
        pass.draw(0..3, 0..1);
    }
}

fn gx_pass(
    view: ViewQuery<&ViewTarget>,
    link: Option<Res<GxLink>>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut st: ResMut<GxState>,
    settings: Option<Res<crate::settings::Settings>>,
    observer: Option<Res<Observer>>,
    mut ctx: RenderContext,
) {
    let target = view.into_inner();
    let Some(link) = link else { return };
    let GxState { gpu, game_textures, shown, shown_aspect, observer_gpu, shown_controls } = &mut *st;
    let (gamma, framing, zoom) = settings.as_ref().map_or((1.0, Framing::Fit, 1.0), |s| {
        (s.gamma, s.framing, s.camera_zoom as f32 / 100.0)
    });
    let scale = settings.as_ref().map_or(1, |s| s.internal_res);
    let layout = settings.as_ref().map_or(ScreenLayout::Single, |s| s.screen_layout);
    let size = target.main_texture().size();
    let [Some(primary), secondary] = panels(size.width, size.height, layout) else {
        return;
    };
    let gpu = gpu.get_or_insert_with(|| Gpu::new(&device, &queue, framing, scale));
    let aspect = presentation_aspect(primary.width as f32, primary.height as f32, framing);
    let clip_scale = camera_clip_scale(aspect, zoom, false);
    let smooth_acres = settings.as_ref().is_some_and(|s| s.smooth_acres) && clip_scale != [1.0, 1.0];
    gc_runtime::view_options::set_projection(clip_scale, smooth_acres);

    let n = link.0.count();
    let key = (layout, framing, scale, zoom.to_bits(), primary.width, primary.height);
    let frame = (n != 0 && (n != *shown || Some(key) != *shown_controls)).then(|| link.0.latest());
    let enc = ctx.command_encoder();
    if let Some(frame) = &frame {
        *shown = n;
        *shown_controls = Some(key);
        *shown_aspect = Some(aspect);
        game_textures.begin_frame();
        gpu.render_frame(&device, &queue, enc, &link.0, game_textures, frame, scale, framing, (aspect, zoom), 0.0);
    }
    gpu.blit(&device, &queue, enc, target, gamma, framing, shown_aspect.unwrap_or(aspect), primary, true);

    if let (Some(panel), Some(observer)) = (secondary, observer.as_ref()) {
        let scale = scale.min(2);
        let gpu = observer_gpu.get_or_insert_with(|| Gpu::new(&device, &queue, Framing::Fit, scale));
        if let Some(frame) = &frame {
            gpu.render_frame(&device, &queue, enc, &link.0, game_textures, frame, scale, Framing::Fit, (CONSOLE_ASPECT, zoom), observer.eye_offset);
        }
        gpu.blit(&device, &queue, enc, target, gamma, Framing::Fit, CONSOLE_ASPECT, panel, false);
    } else {
        *observer_gpu = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noop_gpu() -> (RenderDevice, RenderQueue) {
        let (device, queue) = ::wgpu::Device::noop(&::wgpu::DeviceDescriptor::default());
        (RenderDevice::new(device), RenderQueue::new(queue))
    }

    #[test]
    #[cfg_attr(miri, ignore = "wgpu device")]
    fn uploads_decoded_hd_texture_with_its_dimensions() {
        let hd = crate::texture_pack::tests::decoded_bc1_fixture();
        assert_eq!(hd.rgba, [255, 0, 0, 255].repeat(12));
        let (device, queue) = noop_gpu();
        let view = Gpu::upload_game_texture(&device, &queue, hd.width, hd.height, &hd.rgba);
        assert_eq!((view.texture().width(), view.texture().height()), (6, 2));
    }

    #[test]
    fn observer_translation_preserves_overlays_and_moves_nearby_vertices_farther() {
        use gc_runtime::gx::{Batch, ViewportMode};
        let mut batch = Batch::default();
        batch.proj[0] = 2.0;
        batch.viewport[0] = 320.0;

        let delta = observer_clip_offset(&batch, 640.0, 0.5, 20.0);
        assert_eq!(delta, -20.0);
        assert!((delta / 50.0).abs() > (delta / 500.0).abs());
        assert_eq!(observer_clip_offset(&batch, 640.0, 0.5, 0.0), 0.0);

        for mode in [ViewportMode::Pillarbox, ViewportMode::Stretch] {
            batch.viewport_mode = mode;
            assert_eq!(observer_clip_offset(&batch, 640.0, 1.0, 20.0), 0.0);
        }
    }

    #[test]
    fn fit_preserves_the_full_console_image_on_square_and_ultrawide_displays() {
        assert_eq!(output_geometry(1080.0, 1080.0, Framing::Fit, CONSOLE_ASPECT), ([0.0, 135.0, 1080.0, 810.0], [1.0, 1.0]));
        assert_eq!(output_geometry(3440.0, 1440.0, Framing::Fit, CONSOLE_ASPECT), ([760.0, 0.0, 1920.0, 1440.0], [1.0, 1.0]));
    }

    #[test]
    fn fill_crops_only_the_axis_that_would_otherwise_be_letterboxed() {
        let (_, square) = output_geometry(1080.0, 1080.0, Framing::Fill, CONSOLE_ASPECT);
        assert_eq!(square, [0.75, 1.0]);
        let (viewport, wide) = output_geometry(3440.0, 1440.0, Framing::Fill, CONSOLE_ASPECT);
        assert_eq!(viewport, [0.0, 0.0, 3440.0, 1440.0]);
        assert_eq!(wide, [1.0, 1920.0 / 3440.0]);
    }

    #[test]
    fn wide_projects_more_world_without_cropping_the_xfb() {
        let aspect = presentation_aspect(3440.0, 1440.0, Framing::Wide);
        let (viewport, sample) = output_geometry(3440.0, 1440.0, Framing::Wide, aspect);
        assert!((viewport[2] - 3440.0).abs() < 0.001);
        assert_eq!(sample, [1.0, 1.0]);
        let [x, y] = camera_clip_scale(aspect, 0.85, false);
        assert!(1.2 * x < 1.0);
        assert_eq!(y, 0.85);
        assert_eq!(camera_clip_scale(aspect, 0.85, true), camera_clip_scale(aspect, 1.0, true));
        assert_eq!(camera_clip_scale(CONSOLE_ASPECT, 1.0, false), [1.0, 1.0]);
    }

    #[test]
    fn wide_viewport_modes_cover_square_16_9_21_9_and_extreme_panorama() {
        let cases = [
            // Square displays retain the console's 4:3 camera and pillarbox the XFB.
            (1080.0, 1080.0, CONSOLE_ASPECT),
            (1920.0, 1080.0, 16.0 / 9.0),
            (2560.0, 1080.0, 2560.0 / 1080.0),
            // Cap world expansion at 2.5:1 so extreme displays do not request unbounded FOV.
            (5120.0, 1440.0, MAX_WIDE_ASPECT),
        ];
        for (width, height, expected_aspect) in cases {
            let aspect = presentation_aspect(width, height, Framing::Wide);
            assert!((aspect - expected_aspect).abs() < 0.001, "{width}x{height}: {aspect}");
            let (viewport, uv_scale) = output_geometry(width, height, Framing::Wide, aspect);
            assert!(viewport[0] >= 0.0 && viewport[1] >= 0.0);
            assert!(viewport[0] + viewport[2] <= width + 0.001);
            assert!(viewport[1] + viewport[3] <= height + 0.001);
            assert_eq!(uv_scale, [1.0, 1.0]);
        }
    }

    #[test]
    fn viewport_mode_has_distinct_contracts_for_image_geometry_and_camera() {
        let width = 3440.0;
        let height = 1440.0;
        let aspect = presentation_aspect(width, height, Framing::Wide);
        let (wide_view, wide_uv) = output_geometry(width, height, Framing::Wide, aspect);
        let (fit_view, fit_uv) = output_geometry(width, height, Framing::Fit, CONSOLE_ASPECT);
        let (fill_view, fill_uv) = output_geometry(width, height, Framing::Fill, CONSOLE_ASPECT);

        assert_eq!(wide_view, [0.0, 0.0, width, height]);
        assert_eq!(wide_uv, [1.0, 1.0]);
        assert!(fit_view[0] > 0.0 && fit_view[2] < width);
        assert_eq!(fit_uv, [1.0, 1.0]);
        assert_eq!(fill_view, [0.0, 0.0, width, height]);
        assert!(fill_uv[1] < 1.0);
        assert!(camera_clip_scale(aspect, 1.0, false)[0] < camera_clip_scale(CONSOLE_ASPECT, 1.0, false)[0]);
        assert_eq!(camera_clip_scale(aspect, 1.0, true)[1], 1.0);
    }

    /// The GX shaders parse and validate (what wgpu does at pipeline creation).
    #[test]
    fn shaders_validate() {
        for (name, src) in [
            ("gx_efb.wgsl", include_str!("gx_efb.wgsl")),
            ("gx_copy.wgsl", include_str!("gx_copy.wgsl")),
            ("gx_blit.wgsl", include_str!("gx_blit.wgsl")),
        ] {
            let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(src)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {e:?}"));
        }
    }

    #[test]
    fn embedded_shader_modules_create_with_explicit_diagnostics() {
        let (device, _queue) = noop_gpu();
        for (name, src) in [
            ("gx_efb.wgsl", include_str!("gx_efb.wgsl")),
            ("gx_copy.wgsl", include_str!("gx_copy.wgsl")),
            ("gx_blit.wgsl", include_str!("gx_blit.wgsl")),
        ] {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shader(&device, name, src)))
                .unwrap_or_else(|_| panic!("failed to create validated wgpu shader module {name}"));
        }
    }

    #[test]
    fn every_gx_bind_group_matches_the_pipeline_that_consumes_it() {
        let (device, queue) = noop_gpu();
        let gpu = Gpu::new(&device, &queue, Framing::Fit, 1);
        let tev_key = TevPipelineKey::new(0x1f, 0x501c, Framing::Fit, gc_runtime::gx::ViewportMode::Widescreen, 1);
        let tev_pipeline = build_tev_pipeline(&device, &gpu.tev_module, &gpu.tev_layout, tev_key);
        let blit_pipeline = build_blit_pipeline(&device, &gpu.blit_module, &gpu.blit_layout, EFB_COLOR);

        let sampled_color = Target::new(&device, "test_sample_color", (4, 4), EFB_COLOR);
        let depth = Target::new(&device, "test_depth", (4, 4), EFB_DEPTH);
        let output = Target::new(&device, "test_output", (4, 4), EFB_COLOR);
        let tev_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("test_tev_uniform"), size: TEV_STRIDE,
            usage: BufferUsages::UNIFORM, mapped_at_creation: false,
        });
        let copy_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("test_copy_uniform"), size: COPY_STRIDE,
            usage: BufferUsages::UNIFORM, mapped_at_creation: false,
        });
        let display_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("test_display_uniform"), size: 16,
            usage: BufferUsages::UNIFORM, mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&SamplerDescriptor::default());

        let mut tev_entries = vec![BindGroupEntry {
            binding: 0,
            resource: BindingResource::Buffer(BufferBinding {
                buffer: &tev_buffer, offset: 0, size: NonZeroU64::new(TEV_UNIFORM_SIZE),
            }),
        }];
        for slot in 0..8u32 {
            tev_entries.push(BindGroupEntry { binding: 1 + slot * 2, resource: BindingResource::TextureView(&sampled_color.view) });
            tev_entries.push(BindGroupEntry { binding: 2 + slot * 2, resource: BindingResource::Sampler(&sampler) });
        }
        let tev_group = device.create_bind_group("test_gx_tev", &gpu.tev_bgl, &tev_entries);
        let copy_group = device.create_bind_group("test_gx_copy", &gpu.copy_bgl, &[
            BindGroupEntry { binding: 0, resource: BindingResource::Buffer(BufferBinding {
                buffer: &copy_buffer, offset: 0, size: NonZeroU64::new(COPY_UNIFORM_SIZE),
            }) },
            BindGroupEntry { binding: 1, resource: BindingResource::TextureView(&sampled_color.view) },
            BindGroupEntry { binding: 2, resource: BindingResource::TextureView(&depth.view) },
        ]);
        let clear_group = device.create_bind_group("test_gx_clear", &gpu.clear_bgl, &[
            BindGroupEntry { binding: 0, resource: BindingResource::Buffer(BufferBinding {
                buffer: &copy_buffer, offset: 0, size: NonZeroU64::new(COPY_UNIFORM_SIZE),
            }) },
        ]);
        let blit_group = device.create_bind_group("test_gx_blit", &gpu.blit_bgl, &[
            BindGroupEntry { binding: 0, resource: BindingResource::TextureView(&sampled_color.view) },
            BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&gpu.blit_sampler) },
            BindGroupEntry { binding: 2, resource: display_buffer.as_entire_binding() },
        ]);
        let clear_pipeline = gpu.clear_pipelines.values().next().expect("Gpu::new creates clear pipelines");

        macro_rules! assert_group_consumed_by {
            ($pipeline:expr, $group:expr, $depth_enabled:expr, $offsets:expr) => {{
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("bind group layout test") });
                if $depth_enabled {
                    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("bind group layout test with depth"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: &output.view, depth_slice: None, resolve_target: None,
                            ops: Operations { load: LoadOp::Clear(wgpu_types::Color::BLACK), store: StoreOp::Store },
                        })],
                        depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                            view: &depth.view,
                            depth_ops: Some(Operations { load: LoadOp::Clear(1.0), store: StoreOp::Store }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
                    });
                    pass.set_pipeline($pipeline);
                    pass.set_bind_group(0, $group, $offsets);
                } else {
                    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                        label: Some("bind group layout test without depth"),
                        color_attachments: &[Some(RenderPassColorAttachment {
                            view: &output.view, depth_slice: None, resolve_target: None,
                            ops: Operations { load: LoadOp::Clear(wgpu_types::Color::BLACK), store: StoreOp::Store },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
                    });
                    pass.set_pipeline($pipeline);
                    pass.set_bind_group(0, $group, $offsets);
                }
                queue.submit([encoder.finish()]);
            }};
        }

        assert_group_consumed_by!(&tev_pipeline, &tev_group, true, &[0]);
        assert_group_consumed_by!(&gpu.copy_pipeline, &copy_group, false, &[0]);
        assert_group_consumed_by!(clear_pipeline, &clear_group, true, &[0]);
        assert_group_consumed_by!(&blit_pipeline, &blit_group, false, &[]);
    }

    #[test]
    fn tev_pipeline_cache_key_includes_viewport_mode_and_scale() {
        let key = TevPipelineKey::new(3, 5, Framing::Fit, gc_runtime::gx::ViewportMode::Widescreen, 1);
        assert_ne!(key, TevPipelineKey::new(3, 5, Framing::Fill, gc_runtime::gx::ViewportMode::Widescreen, 1));
        assert_ne!(key, TevPipelineKey::new(3, 5, Framing::Wide, gc_runtime::gx::ViewportMode::Widescreen, 1));
        assert_ne!(key, TevPipelineKey::new(3, 5, Framing::Fit, gc_runtime::gx::ViewportMode::Pillarbox, 1));
        assert_ne!(key, TevPipelineKey::new(3, 5, Framing::Fit, gc_runtime::gx::ViewportMode::Stretch, 1));
        assert_ne!(key, TevPipelineKey::new(3, 5, Framing::Fit, gc_runtime::gx::ViewportMode::Widescreen, 2));
    }

    #[test]
    fn three_viewport_modes_have_distinct_aspect_policies() {
        let aspect = 21.0 / 9.0;
        let wide = viewport_clip_scale(gc_runtime::gx::ViewportMode::Widescreen, aspect, 0.75);
        let pillarbox = viewport_clip_scale(gc_runtime::gx::ViewportMode::Pillarbox, aspect, 0.75);
        let stretch = viewport_clip_scale(gc_runtime::gx::ViewportMode::Stretch, aspect, 0.75);
        assert!(wide[0] < pillarbox[0]);
        assert_eq!(pillarbox, [CONSOLE_ASPECT / aspect, 1.0]);
        assert_eq!(stretch, [1.0, 1.0]);
    }
}
