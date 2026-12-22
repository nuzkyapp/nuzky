//! Draws a 3D scene's frame on the compositor's device: the bodies with their shadows, glass, beams and glow, several
//! times over with everything moved a little, averaged into one picture the compositor then places as a layer.

use std::collections::HashMap;
use std::sync::Arc;

use wgpu::util::DeviceExt;

use super::mesh::{Mesh, P3, Vertex, add, dot, length, mul, sub, unit};
use super::{Catcher, Eye, Frame, Instance, LampKind, Layering, MAX_BOXES, MAX_LIGHTS, across};
use crate::graphics::image::Picture;

const SCENE: &str = include_str!("three.wgsl");
const POST: &str = include_str!("post.wgsl");
/// The hook of a material without code of its own.
const PLAIN: &str = "fn surface(s: Surface) -> Surface { return s; }";
const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SMOOTH: u32 = 4;
/// Samples handed to the GPU at once: a system ends an app whose work holds the GPU for seconds, as a heavy scene does
/// on a phone or an old computer.
const AT_ONCE: u32 = 4;
const AROUND_SIDE: u32 = 128;
const AROUND_LEVELS: u32 = 7;
/// Halvings of a view 1080 pixels across its shorter side for its glow; others get as many as end at the same size, so
/// the glow spreads equally far over a small preview and a large export.
const GLOW_LEVELS: usize = 6;
/// The most pixels a scene is drawn with; a larger layer shows it enlarged.
const MAX_PIXELS: f32 = 8.4e6;
/// Frames a body or picture stays on the GPU after it was last drawn.
const KEEP: u64 = 240;
/// Bytes of bodies the GPU keeps beyond those of the frame it draws.
const KEEP_BYTES: u64 = 128 << 20;

type Mat4 = [[f32; 4]; 4];

fn multiply(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|c| std::array::from_fn(|r| (0..4).map(|k| a[k][r] * b[c][k]).sum()))
}

fn inverse(m: &Mat4) -> Mat4 {
    let mut a: [[f64; 8]; 4] =
        std::array::from_fn(|r| std::array::from_fn(|c| if c < 4 { m[c][r] as f64 } else { f64::from(c - 4 == r) }));
    for k in 0..4 {
        let best = (k..4).max_by(|&x, &y| a[x][k].abs().total_cmp(&a[y][k].abs())).unwrap_or(k);
        a.swap(k, best);
        let by = if a[k][k].abs() < 1e-30 { 1e-30 } else { a[k][k] };
        a[k].iter_mut().for_each(|v| *v /= by);
        for r in (0..4).filter(|&r| r != k) {
            let (by, row) = (a[r][k], a[k]);
            a[r].iter_mut().zip(row).for_each(|(v, w)| *v -= by * w);
        }
    }
    std::array::from_fn(|c| std::array::from_fn(|r| a[r][c + 4] as f32))
}

/// The world as seen from `eye` along `ahead`, x right, y up, z towards the eye.
fn view(eye: P3, right: P3, up: P3, ahead: P3) -> Mat4 {
    let back = mul(ahead, -1.0);
    let mut out = [[0.0; 4]; 4];
    for c in 0..3 {
        out[c] = [right[c], up[c], back[c], 0.0];
    }
    out[3] = [-dot(right, eye), -dot(up, eye), -dot(back, eye), 1.0];
    out
}

/// A window [left, right, bottom, top] one unit ahead of the eye.
fn perspective([l, r, b, t]: [f32; 4], near: f32, far: f32) -> Mat4 {
    [
        [2.0 / (r - l), 0.0, 0.0, 0.0],
        [0.0, 2.0 / (t - b), 0.0, 0.0],
        [(r + l) / (r - l), (t + b) / (t - b), far / (near - far), -1.0],
        [0.0, 0.0, near * far / (near - far), 0.0],
    ]
}

fn orthographic(half: f32, near: f32, far: f32) -> Mat4 {
    [
        [1.0 / half, 0.0, 0.0, 0.0],
        [0.0, 1.0 / half, 0.0, 0.0],
        [0.0, 0.0, 1.0 / (near - far), 0.0],
        [0.0, 0.0, near / (near - far), 1.0],
    ]
}

/// Point `k` of `n` spread evenly over a disc of radius 1.
fn disc(k: u32, n: u32, turn: f32) -> [f32; 2] {
    let r = ((k as f32 + 0.5) / n as f32).sqrt();
    let (sin, cos) = (k as f32 * 2.399_963_2 + turn).sin_cos();
    [r * cos, r * sin]
}

/// How many pixels a point out of focus blurs in one of `n` samples per unit of 1/distance, 1/focus, and the most
/// it may.
fn lens(frame: &Frame, size: [f32; 2], n: u32) -> [f32; 4] {
    let eye = frame.eyes[0];
    let pixels = size[0].min(size[1]) / 2.0 / (eye.fov / 2.0).to_radians().tan();
    let gap = 1.3 * eye.aperture / 2.0 * pixels / (n as f32).sqrt();
    [gap, 1.0 / eye.focus, (gap * 0.5).clamp(1.0, (size[0].min(size[1]) * 0.02).max(1.0)), super::PERSON_ROOM]
}

/// The camera of one sample: its matrix and where it stands.
fn look(frame: &Frame, aspect: f32, size: [f32; 2], s: u32, n: u32) -> (Mat4, P3, f32) {
    look_with(frame.eyes, frame, aspect, size, s, n)
}

fn look_with(eyes: [Eye; 2], frame: &Frame, aspect: f32, size: [f32; 2], s: u32, n: u32) -> (Mat4, P3, f32) {
    let shutter = (((s * 5 + 2) % n) as f32 + 0.5) / n as f32;
    let [a, b] = eyes;
    let mix = |x: f32, y: f32| x + (y - x) * shutter;
    let mix3 = |x: P3, y: P3| std::array::from_fn(|k| mix(x[k], y[k]));
    let e = Eye {
        position: mix3(a.position, b.position),
        target: mix3(a.target, b.target),
        fov: mix(a.fov, b.fov),
        roll: mix(a.roll, b.roll),
        focus: mix(a.focus, b.focus),
        aperture: mix(a.aperture, b.aperture),
    };
    let ahead = unit(sub(e.target, e.position));
    let (right, up) = across(ahead);
    let (sin, cos) = e.roll.to_radians().sin_cos();
    let (right, up) = (add(mul(right, cos), mul(up, sin)), sub(mul(up, cos), mul(right, sin)));
    let half = (e.fov / 2.0).to_radians().tan();
    let (w, h) = (half * aspect.max(1.0), half * (1.0 / aspect).max(1.0));
    let lens = disc((s * 7 + 3) % n, n, 1.0).map(|v| v * e.aperture / 2.0);
    // Everything at the focus distance stays where it is as the eye moves over the lens.
    let (dx, dy) = (lens[0] / e.focus, lens[1] / e.focus);
    let position = add(e.position, add(mul(right, lens[0]), mul(up, lens[1])));
    // The picture moves under its pixels by less than one, which smooths edges.
    let jitter = [(s as f32 * 0.754_877_7 + 0.5).fract() - 0.5, (s as f32 * 0.569_840_3 + 0.5).fract() - 0.5];
    let (jx, jy) = (jitter[0] * 2.0 * w / size[0], jitter[1] * 2.0 * h / size[1]);
    let reach = |c: &Option<Catcher>| c.map_or(0.0, |c| c.size * 1.5);
    let far =
        length(sub(position, frame.centre)) + frame.radius.max(reach(&frame.floor)).max(reach(&frame.wall)) + 50.0;
    let window = [-w - dx + jx, w - dx + jx, -h - dy + jy, h - dy + jy];
    (multiply(&perspective(window, 0.1, far), &view(position, right, up, ahead)), position, shutter)
}

/// Where a point of the scene shows in the view, 0..1 from its top left; `None` behind the camera.
pub fn projection(frame: &Frame, aspect: f32) -> impl Fn(P3) -> Option<[f32; 2]> + use<> {
    let mut plain = frame.eyes;
    plain.iter_mut().for_each(|eye| eye.aperture = 0.0);
    let (vp, ..) = look_with(plain, frame, aspect, [1000.0; 2], 0, 1);
    move |p| {
        let at = |r: usize| vp[0][r] * p[0] + vp[1][r] * p[1] + vp[2][r] * p[2] + vp[3][r];
        let w = at(3);
        (w > 0.05).then(|| [at(0) / w / 2.0 + 0.5, 0.5 - at(1) / w / 2.0])
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LightUniform {
    pos: [f32; 4],
    dir: [f32; 4],
    color: [f32; 4],
    misc: [f32; 4],
    vp: Mat4,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    vp: Mat4,
    inv: Mat4,
    sky: Mat4,
    eye: [f32; 4],
    sky_dir: [f32; 4],
    top: [f32; 4],
    side: [f32; 4],
    bottom: [f32; 4],
    counts: [f32; 4],
    size: [f32; 4],
    to_frame: [f32; 4],
    offset: [f32; 4],
    view: [f32; 4],
    background: [f32; 4],
    mood: [f32; 4],
    floor: [f32; 4],
    floor_color: [f32; 4],
    wall: [f32; 4],
    wall_color: [f32; 4],
    centre: [f32; 4],
    rim: [f32; 4],
    lens: [f32; 4],
    lights: [LightUniform; MAX_LIGHTS],
    boxes: [[[f32; 4]; 4]; MAX_BOXES],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Caster {
    vp: Mat4,
    shutter: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct PostUniform {
    rect: [f32; 4],
    background: [f32; 4],
    mood: [f32; 4],
    overlay: [f32; 4],
    step: [f32; 4],
}

const SHADOW: &str = r#"
struct Caster { vp: mat4x4<f32>, shutter: vec4<f32> };
@group(0) @binding(0) var<uniform> caster: Caster;
@group(0) @binding(1) var linear: sampler;
@group(1) @binding(0) var picture: texture_2d<f32>;
struct Out { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs(
    @location(0) pos: vec3<f32>,
    @location(4) a0: vec4<f32>, @location(5) a1: vec4<f32>, @location(6) a2: vec4<f32>,
    @location(7) b0: vec4<f32>, @location(8) b1: vec4<f32>, @location(9) b2: vec4<f32>,
    @location(2) uv: vec2<f32>, @location(14) pull: vec4<f32>,
) -> Out {
    let k = caster.shutter.x;
    let p = vec4<f32>(pos + sign(pos) * pull.xyz, 1.0);
    var out: Out;
    out.uv = uv;
    out.clip = caster.vp * vec4<f32>(dot(mix(a0, b0, k), p), dot(mix(a1, b1, k), p), dot(mix(a2, b2, k), p), 1.0);
    return out;
}
// A picture with clear parts, such as a person cut out, casts the shadow of its outline.
@fragment
fn fs(in: Out) {
    if textureSampleLevel(picture, linear, in.uv, 0.0).a < 0.5 {
        discard;
    }
}
"#;

const VERTEX: [wgpu::VertexAttribute; 4] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32];
const INSTANCE: [wgpu::VertexAttribute; 11] = wgpu::vertex_attr_array![
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Float32x4,
    10 => Float32x4, 11 => Float32x4, 12 => Float32x4, 13 => Float32x4, 14 => Float32x4
];

fn buffers() -> [Option<wgpu::VertexBufferLayout<'static>>; 2] {
    [
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX,
        }),
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &INSTANCE,
        }),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    Solid,
    Clear,
    Glass,
}

struct Targets {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    solid: wgpu::TextureView,
    whole: wgpu::TextureView,
    sum: wgpu::TextureView,
    light: wgpu::TextureView,
    down: Vec<(wgpu::TextureView, [u32; 2])>,
    up: Vec<wgpu::TextureView>,
}

struct Body {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    used: u64,
    fleeting: bool,
}

impl Body {
    fn bytes(&self) -> u64 {
        self.vertices.size() + self.indices.size()
    }
}

struct PostPipelines {
    around: wgpu::RenderPipeline,
    copy: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    bright: wgpu::RenderPipeline,
    up: wgpu::RenderPipeline,
    finish: wgpu::RenderPipeline,
}

pub struct Three {
    globals: wgpu::BindGroupLayout,
    picture: wgpu::BindGroupLayout,
    caster: wgpu::BindGroupLayout,
    post: wgpu::BindGroupLayout,
    depth: wgpu::BindGroupLayout,
    bodies: HashMap<(Pass, u64), wgpu::RenderPipeline>,
    shadow: wgpu::RenderPipeline,
    outline: wgpu::RenderPipeline,
    planes: wgpu::RenderPipeline,
    haze: wgpu::RenderPipeline,
    lens: wgpu::RenderPipeline,
    passes: PostPipelines,
    smooth: wgpu::Sampler,
    compare: wgpu::Sampler,
    shadows: Option<([u32; 2], wgpu::Texture)>,
    around: wgpu::Texture,
    blank: wgpu::TextureView,
    targets: Vec<Targets>,
    outputs: Vec<wgpu::Texture>,
    meshes: HashMap<u64, Body>,
    pictures: HashMap<usize, (Arc<Picture>, wgpu::TextureView, u64)>,
    clock: u64,
}

fn scene_source(hook: &str) -> String {
    format!("{hook}\n{SCENE}{}", crate::gpu::HDR_WGSL)
}

/// Checks a material's own `fn surface(s: Surface) -> Surface`.
pub fn check_shader(source: &str) -> Result<(), String> {
    crate::plugin_effects::check_hook(source, &scene_source(""), PLAIN, &["nuzky_noise3", "nuzky_hash3"])
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry() -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32, kind: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(kind),
        count: None,
    }
}

const ADD: wgpu::BlendComponent = wgpu::BlendComponent {
    src_factor: wgpu::BlendFactor::Constant,
    dst_factor: wgpu::BlendFactor::One,
    operation: wgpu::BlendOperation::Add,
};

#[allow(clippy::too_many_arguments)]
fn pipeline(
    device: &wgpu::Device,
    layouts: &[&wgpu::BindGroupLayout],
    module: &wgpu::ShaderModule,
    [vs, fs]: [&str; 2],
    buffers: &[Option<wgpu::VertexBufferLayout<'static>>],
    blend: Option<wgpu::BlendState>,
    depth: Option<bool>,
) -> wgpu::RenderPipeline {
    let layouts: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().map(|l| Some(*l)).collect();
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(fs),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(&layout),
        vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
        primitive: wgpu::PrimitiveState {
            topology: if vs == "nuzky_plane_vs" {
                wgpu::PrimitiveTopology::TriangleStrip
            } else {
                wgpu::PrimitiveTopology::TriangleList
            },
            ..Default::default()
        },
        depth_stencil: depth.map(|write| wgpu::DepthStencilState {
            format: DEPTH,
            depth_write_enabled: Some(write),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: if depth.is_some() { SMOOTH } else { 1 }, ..Default::default() },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format: COLOR, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn texture(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    samples: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("three"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// Where a layer lies in the frame, 0..1 of it: its corner, and its right and down edges.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub corner: [f32; 2],
    pub right: [f32; 2],
    pub down: [f32; 2],
}

/// What a frame is drawn with.
pub struct Canvas<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    /// The frame below the layer, HLG when `hlg`.
    pub below: Option<&'a wgpu::Texture>,
    pub hlg: bool,
    /// The person of the main footage alone, over the whole frame.
    pub person: Option<&'a wgpu::Texture>,
    pub place: Place,
    /// Pixels the layer is shown with.
    pub size: (u32, u32),
    pub slot: usize,
}

struct Attach<'a> {
    view: &'a wgpu::TextureView,
    resolve: Option<&'a wgpu::TextureView>,
    clear: bool,
}

fn begin<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    color: Option<Attach>,
    depth: Option<(&wgpu::TextureView, bool)>,
) -> wgpu::RenderPass<'e> {
    let color = color.map(|c| wgpu::RenderPassColorAttachment {
        view: c.view,
        depth_slice: None,
        resolve_target: c.resolve,
        ops: wgpu::Operations {
            load: if c.clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load },
            store: wgpu::StoreOp::Store,
        },
    });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("three"),
        color_attachments: if color.is_some() { std::slice::from_ref(&color) } else { &[] },
        depth_stencil_attachment: depth.map(|(view, clear)| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations {
                load: if clear { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load },
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

impl Three {
    /// The parts that do not depend on a scene; an error is a GPU that cannot draw 3D.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Three, String> {
        scoped(device, || Three::make(device, queue))
    }

    fn make(device: &wgpu::Device, queue: &wgpu::Queue) -> Three {
        let layout = |label: &str, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let of_depth = |binding: u32, view_dimension, multisampled| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Depth,
                view_dimension,
                multisampled,
            },
            count: None,
        };
        let filtering = wgpu::SamplerBindingType::Filtering;
        let globals = layout(
            "three",
            &[
                uniform_entry(),
                of_depth(1, wgpu::TextureViewDimension::D2Array, false),
                sampler_entry(2, wgpu::SamplerBindingType::Comparison),
                texture_entry(3),
                texture_entry(4),
                sampler_entry(5, filtering),
                texture_entry(6),
            ],
        );
        let picture = layout("three picture", &[texture_entry(0)]);
        let caster = layout("three shadow", &[uniform_entry(), sampler_entry(1, filtering)]);
        let post = layout(
            "three post",
            &[
                uniform_entry(),
                texture_entry(1),
                texture_entry(2),
                texture_entry(3),
                sampler_entry(4, filtering),
                texture_entry(5),
            ],
        );
        let depth = layout("three depth", &[of_depth(0, wgpu::TextureViewDimension::D2, true)]);
        let module = |label: &str, source: String| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let scene = module("three", scene_source(PLAIN));
        let shadow_module = module("three shadow", SHADOW.to_owned());
        let post_module = module("three post", format!("{POST}{}", crate::gpu::HDR_WGSL));
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let sum = Some(wgpu::BlendState { color: ADD, alpha: ADD });
        let caster_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("three shadow"),
            bind_group_layouts: &[Some(&caster), Some(&picture)],
            immediate_size: 0,
        });
        let cast = |fragment: Option<&str>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("three shadow"),
                layout: Some(&caster_layout),
                vertex: wgpu::VertexState {
                    module: &shadow_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &buffers(),
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
                }),
                multisample: Default::default(),
                fragment: fragment.map(|entry| wgpu::FragmentState {
                    module: &shadow_module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (shadow, outline) = (cast(None), cast(Some("fs")));
        let whole = |fs: &str, blend| pipeline(device, &[&post], &post_module, ["vs", fs], &[], blend, None);
        let mut bodies = HashMap::new();
        for pass in [Pass::Solid, Pass::Clear, Pass::Glass] {
            bodies.insert((pass, 0), body_pipeline(device, &globals, &picture, &scene, pass));
        }
        let blank = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("three blank"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[0, 0, 0, 0],
        );
        Three {
            planes: pipeline(device, &[&globals], &scene, ["nuzky_plane_vs", "nuzky_plane_fs"], &[], over, Some(false)),
            lens: pipeline(device, &[&globals, &depth], &scene, ["nuzky_whole_vs", "nuzky_lens"], &[], sum, None),
            haze: pipeline(device, &[&globals, &depth], &scene, ["nuzky_whole_vs", "nuzky_haze"], &[], sum, None),
            passes: PostPipelines {
                around: whole("around", None),
                copy: whole("copy", sum),
                down: whole("down", None),
                bright: whole("bright", None),
                up: whole("up", None),
                finish: whole("finish", None),
            },
            globals,
            picture,
            caster,
            post,
            depth,
            bodies,
            shadow,
            outline,
            smooth: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("three"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            compare: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("three shadow"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            }),
            shadows: None,
            around: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("three around"),
                size: wgpu::Extent3d { width: AROUND_SIDE, height: AROUND_SIDE, depth_or_array_layers: 1 },
                mip_level_count: AROUND_LEVELS,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }),
            blank: blank.create_view(&Default::default()),
            targets: Vec::new(),
            outputs: Vec::new(),
            meshes: HashMap::new(),
            pictures: HashMap::new(),
            clock: 0,
        }
    }

    /// Makes the pipelines of the frame's own material code; the error is the GPU's.
    pub fn prepare(&mut self, device: &wgpu::Device, shaders: &[(u64, Arc<str>)]) -> Result<(), String> {
        for (key, source) in shaders {
            if self.bodies.contains_key(&(Pass::Solid, *key)) {
                continue;
            }
            let made = scoped(device, || {
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("three material"),
                    source: wgpu::ShaderSource::Wgsl(scene_source(source).into()),
                });
                [Pass::Solid, Pass::Clear, Pass::Glass]
                    .map(|pass| (pass, body_pipeline(device, &self.globals, &self.picture, &module, pass)))
            })?;
            for (pass, pipeline) in made {
                self.bodies.insert((pass, *key), pipeline);
            }
        }
        Ok(())
    }

    /// Draws `frame` and returns its picture, straight alpha, the size of the layer.
    pub fn draw(&mut self, encoder: &mut wgpu::CommandEncoder, on: &Canvas, frame: &Frame) -> wgpu::Texture {
        self.clock += 1;
        let (device, queue) = (on.device, on.queue);
        let [_, _, vw, vh] = frame.view;
        let wanted = [(on.size.0 as f32 * vw).max(1.0), (on.size.1 as f32 * vh).max(1.0)];
        let k = (MAX_PIXELS / (wanted[0] * wanted[1])).sqrt().min(1.0) * frame.detail;
        let size = wanted.map(|v| ((v * k).round() as u32).max(8));
        let t = self.target((size[0], size[1]), device);
        let maps = 1 + frame.lights.iter().filter(|l| l.shadow).count() as u32;
        let side = frame.shadow_side;
        if self.shadows.as_ref().is_none_or(|([layers, was], _)| *layers < maps || *was != side) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("three shadows"),
                size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: maps.max(2) },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            self.shadows = Some(([maps.max(2), side], texture));
        }
        for batch in &frame.batches {
            self.body(device, &batch.mesh);
        }
        for picture in frame.pictures.values() {
            self.picture_view(device, queue, picture);
        }
        let clock = self.clock;
        self.meshes.retain(|_, b| b.used + if b.fleeting { 1 } else { KEEP } > clock);
        let mut idle: Vec<(u64, u64, u64)> =
            self.meshes.iter().filter(|(_, b)| b.used < clock).map(|(id, b)| (b.used, *id, b.bytes())).collect();
        idle.sort_unstable();
        let mut kept: u64 = idle.iter().map(|(.., bytes)| bytes).sum();
        for (_, id, bytes) in idle {
            if kept <= KEEP_BYTES {
                break;
            }
            self.meshes.remove(&id);
            kept -= bytes;
        }
        self.pictures.retain(|_, p| p.2 + KEEP > clock);
        self.see_around(encoder, on);
        let output = self.output(device, on);

        let below = on.below.map(|b| b.create_view(&Default::default()));
        let shadows = &self.shadows.as_ref().expect("made above").1;
        let shadow_array = shadows.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let around = self.around.create_view(&Default::default());
        let targets = &self.targets[t];
        let instances = (!frame.instances.is_empty()).then(|| {
            let bytes = bytemuck::cast_slice(&frame.instances);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("three instances"),
                size: bytes.len() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, bytes);
            buffer
        });
        let pictures: HashMap<&String, wgpu::BindGroup> = frame
            .pictures
            .iter()
            .filter_map(|(id, p)| {
                let view = &self.pictures.get(&(Arc::as_ptr(p) as usize))?.1;
                Some((id, self.picture_group(device, view)))
            })
            .collect();
        let person = super::PERSON.to_owned();
        let mut pictures = pictures;
        if let Some(view) = on.person {
            pictures.insert(&person, self.picture_group(device, &view.create_view(&Default::default())));
        }
        let plain = self.picture_group(device, &self.blank);
        let has = |layer: Layering| frame.batches.iter().any(|b| b.layer == layer);
        let (glass, hazy) = (has(Layering::Glass), frame.lights.iter().any(|l| l.haze > 0.0));
        let depth_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("three depth"),
            layout: &self.depth,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&targets.depth),
            }],
        });
        let n = frame.samples.max(1);
        let weight = wgpu::Color { r: 1.0 / n as f64, g: 1.0 / n as f64, b: 1.0 / n as f64, a: 1.0 / n as f64 };
        for s in 0..n {
            if s > 0 && s % AT_ONCE == 0 {
                let so_far = std::mem::replace(encoder, device.create_command_encoder(&Default::default()));
                queue.submit([so_far.finish()]);
            }
            let (globals, casters) = self.sample(on, frame, size, s, n);
            let uniform = uniform(device, queue, bytemuck::bytes_of(&globals));
            let group = |solid: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("three"),
                    layout: &self.globals,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&shadow_array),
                        },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.compare) },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(below.as_ref().unwrap_or(&self.blank)),
                        },
                        wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&around) },
                        wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&self.smooth) },
                        wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(solid) },
                    ],
                })
            };
            for (layer, vp) in casters {
                let view = shadows.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                });
                let contents = Caster { vp, shutter: [globals.eye[3], 0.0, 0.0, 0.0] };
                let buffer = self::uniform(device, queue, bytemuck::bytes_of(&contents));
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("three shadow"),
                    layout: &self.caster,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) },
                    ],
                });
                let mut pass = begin(encoder, None, Some((&view, true)));
                pass.set_bind_group(0, &group, &[]);
                self.bodies_in(
                    &mut pass,
                    frame,
                    &instances,
                    |b| b.shadow,
                    |pass, b| {
                        let picture = b.picture.as_ref().and_then(|id| pictures.get(id));
                        pass.set_pipeline(if picture.is_some() { &self.outline } else { &self.shadow });
                        pass.set_bind_group(1, picture.unwrap_or(&plain), &[]);
                    },
                );
            }
            let main = group(&self.blank);
            let mut pass = begin(
                encoder,
                Some(Attach { view: &targets.color, resolve: Some(&targets.solid), clear: true }),
                Some((&targets.depth, true)),
            );
            let paint = |pass: &mut wgpu::RenderPass, group: &wgpu::BindGroup, kind: Pass, layer: Layering| {
                pass.set_bind_group(0, group, &[]);
                self.bodies_in(
                    pass,
                    frame,
                    &instances,
                    |b| b.layer == layer,
                    |pass, b| {
                        let own = self.bodies.get(&(kind, b.shader.unwrap_or(0)));
                        pass.set_pipeline(own.unwrap_or(&self.bodies[&(kind, 0)]));
                        let picture = b.picture.as_ref().and_then(|id| pictures.get(id)).unwrap_or(&plain);
                        pass.set_bind_group(1, picture, &[]);
                    },
                );
            };
            paint(&mut pass, &main, Pass::Solid, Layering::Solid);
            if frame.floor.is_some() || frame.wall.is_some() {
                pass.set_pipeline(&self.planes);
                pass.set_bind_group(0, &main, &[]);
                if frame.wall.is_some() {
                    pass.draw(0..4, 1..2);
                }
                if frame.floor.is_some() {
                    pass.draw(0..4, 0..1);
                }
            }
            if !glass {
                paint(&mut pass, &main, Pass::Clear, Layering::Clear);
            }
            drop(pass);
            let mut shown = &targets.solid;
            if glass {
                let through = group(&targets.solid);
                let mut pass = begin(
                    encoder,
                    Some(Attach { view: &targets.color, resolve: Some(&targets.whole), clear: false }),
                    Some((&targets.depth, false)),
                );
                paint(&mut pass, &through, Pass::Glass, Layering::Glass);
                paint(&mut pass, &through, Pass::Clear, Layering::Clear);
                drop(pass);
                shown = &targets.whole;
            }
            let blurred = frame.eyes.iter().any(|e| e.aperture > 0.0);
            let source = if blurred {
                group(shown)
            } else {
                self.post_group(device, queue, &PostUniform::default(), [shown, &self.blank, &self.blank, &self.blank])
            };
            let mut pass = begin(encoder, Some(Attach { view: &targets.sum, resolve: None, clear: s == 0 }), None);
            pass.set_pipeline(if blurred { &self.lens } else { &self.passes.copy });
            pass.set_blend_constant(weight);
            pass.set_bind_group(0, &source, &[]);
            if blurred {
                pass.set_bind_group(1, &depth_group, &[]);
            }
            pass.draw(0..3, 0..1);
            drop(pass);
            if s == 0 || hazy {
                let mut pass =
                    begin(encoder, Some(Attach { view: &targets.light, resolve: None, clear: s == 0 }), None);
                if hazy {
                    pass.set_pipeline(&self.haze);
                    pass.set_blend_constant(weight);
                    pass.set_bind_group(0, &main, &[]);
                    pass.set_bind_group(1, &depth_group, &[]);
                    pass.draw(0..3, 0..1);
                }
            }
        }
        self.finish(encoder, on, frame, targets, &output);
        output
    }

    /// The glow of what is bright, then the picture as the layer shows it.
    fn finish(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        on: &Canvas,
        frame: &Frame,
        targets: &Targets,
        output: &wgpu::Texture,
    ) {
        let (device, queue) = (on.device, on.queue);
        let blank = &self.blank;
        let texel =
            |[w, h]: [u32; 2]| PostUniform { step: [1.0 / w as f32, 1.0 / h as f32, 0.0, 0.0], ..Default::default() };
        let last = targets.down.len() - 1;
        for (level, (view, _)) in targets.down.iter().enumerate() {
            let (source, two, from, pipeline) = match level {
                0 => (&targets.sum, &targets.light, [targets.size.0, targets.size.1], &self.passes.bright),
                _ => (&targets.down[level - 1].0, blank, targets.down[level - 1].1, &self.passes.down),
            };
            let group = self.post_group(device, queue, &texel(from), [source, two, blank, blank]);
            self.whole(encoder, pipeline, &group, view);
        }
        for level in (0..last).rev() {
            let (below, from) = if level + 1 == last {
                (&targets.down[last].0, targets.down[last].1)
            } else {
                (&targets.up[level + 1], targets.down[level + 1].1)
            };
            // The halvings a smaller view goes without would have stayed within its pixels.
            let missing = GLOW_LEVELS as f32 - targets.down.len() as f32;
            let mut uniform = texel(from);
            uniform.step[3] = if level == 0 { (1.0 + missing).max(0.0) } else { 1.0 };
            let group = self.post_group(device, queue, &uniform, [&targets.down[level].0, below, blank, blank]);
            self.whole(encoder, &self.passes.up, &group, &targets.up[level]);
        }
        let overlay = frame.overlay.as_ref().map(|(image, rect)| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("three overlay"),
                size: wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            write(queue, &texture, 0, image.width, image.height, &image.data);
            (texture.create_view(&Default::default()), *rect)
        });
        let uniform = PostUniform {
            rect: frame.view,
            background: frame.background,
            mood: [frame.dim, frame.feather, frame.glow / GLOW_LEVELS as f32, frame.opacity],
            overlay: overlay.as_ref().map_or([0.0; 4], |(_, rect)| *rect),
            step: [frame.seconds, 0.0, frame.vignette, 0.0],
        };
        let over = overlay.as_ref().map_or(blank, |(view, _)| view);
        let group = self.post_group(device, queue, &uniform, [&targets.sum, &targets.light, &targets.up[0], over]);
        self.whole(encoder, &self.passes.finish, &group, &output.create_view(&Default::default()));
    }

    fn whole(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        group: &wgpu::BindGroup,
        view: &wgpu::TextureView,
    ) {
        let mut pass = begin(encoder, Some(Attach { view, resolve: None, clear: true }), None);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn bodies_in(
        &self,
        pass: &mut wgpu::RenderPass,
        frame: &Frame,
        instances: &Option<wgpu::Buffer>,
        which: impl Fn(&super::Batch) -> bool,
        before: impl Fn(&mut wgpu::RenderPass, &super::Batch),
    ) {
        let Some(instances) = instances else { return };
        for batch in frame.batches.iter().filter(|b| which(b)) {
            let Some(body) = self.meshes.get(&batch.mesh.id) else { continue };
            before(pass, batch);
            pass.set_vertex_buffer(0, body.vertices.slice(..));
            pass.set_vertex_buffer(1, instances.slice(..));
            pass.set_index_buffer(body.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..body.count, 0, batch.first..batch.first + batch.count);
        }
    }

    /// The footage below, small and in linear light, with ever blurrier copies.
    fn see_around(&self, encoder: &mut wgpu::CommandEncoder, on: &Canvas) {
        let Some(below) = on.below else { return };
        let level = |k: u32| {
            self.around.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: k,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let side = AROUND_SIDE as f32;
        let first = PostUniform { step: [1.0 / side, 1.0 / side, on.hlg as u8 as f32, 0.0], ..Default::default() };
        let source = below.create_view(&Default::default());
        let blank = &self.blank;
        let group = self.post_group(on.device, on.queue, &first, [&source, blank, blank, blank]);
        self.whole(encoder, &self.passes.around, &group, &level(0));
        for k in 1..AROUND_LEVELS {
            let texel = (1 << (k - 1)) as f32 / side;
            let uniform = PostUniform { step: [texel, texel, 0.0, 0.0], ..Default::default() };
            let group = self.post_group(on.device, on.queue, &uniform, [&level(k - 1), blank, blank, blank]);
            self.whole(encoder, &self.passes.down, &group, &level(k));
        }
    }

    fn post_group(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        contents: &PostUniform,
        [one, two, three, over]: [&wgpu::TextureView; 4],
    ) -> wgpu::BindGroup {
        let buffer = uniform(device, queue, bytemuck::bytes_of(contents));
        let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("three post"),
            layout: &self.post,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
                view(1, one),
                view(2, two),
                view(3, three),
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.smooth) },
                view(5, over),
            ],
        })
    }

    fn picture_group(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("three picture"),
            layout: &self.picture,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }],
        })
    }

    /// Everything one sample is drawn with, and the shadow maps it needs.
    fn sample(&self, on: &Canvas, frame: &Frame, size: [u32; 2], s: u32, n: u32) -> (Globals, Vec<(u32, Mat4)>) {
        let pixels = size.map(|v| v as f32);
        let (vp, eye, shutter) = look(frame, pixels[0] / pixels[1], pixels, s, n);
        let (centre, radius) = (frame.centre, frame.radius);
        let texel = 2.0 * radius * 1.05 / frame.shadow_side as f32;
        let from = |dir: P3, away: f32| {
            let (right, up) = across(dir);
            let eye = sub(centre, mul(dir, radius * away));
            multiply(&orthographic(radius * 1.05, 0.0, radius * (away + 40.0)), &view(eye, right, up, dir))
        };
        let mut casters = Vec::new();
        // A piece of sky for each sample: together they darken what is hidden from the sky, as corners are.
        let [x, z] = disc((s * 3 + 1) % n, n, 0.7).map(|v| v * 0.94);
        let sky_dir = unit([x, (1.0 - x * x - z * z).max(0.05).sqrt(), z + 0.25]);
        let sky = from(mul(sky_dir, -1.0), 2.0);
        casters.push((0, sky));
        let mut lights = [LightUniform {
            pos: [0.0; 4],
            dir: [0.0; 4],
            color: [0.0; 4],
            misc: [-1.0, 0.0, 1.0, 0.0],
            vp: [[0.0; 4]; 4],
        }; MAX_LIGHTS];
        for (k, (light, out)) in frame.lights.iter().zip(&mut lights).enumerate() {
            let [dx, dy] = disc((s * 5 + k as u32 * 3 + 1) % n, n, k as f32).map(|v| v * light.soft / 2.0);
            let straight = unit(sub(light.target, light.position));
            let (right, up) = across(straight);
            let position = add(light.position, add(mul(right, dx), mul(up, dy)));
            let dir = unit(sub(light.target, position));
            let reach = length(sub(light.target, light.position)).max(0.1);
            let half = (light.angle / 2.0).to_radians();
            let kind = match light.kind {
                LampKind::Directional => 0.0,
                LampKind::Spot => 1.0,
                LampKind::Point => 2.0,
            };
            let mut map = -1.0;
            let mut unit_of_map = texel;
            if light.shadow {
                let layer = casters.len() as u32;
                map = layer as f32;
                out.vp = if light.kind == LampKind::Directional {
                    from(dir, 2.0)
                } else {
                    let wide = if light.kind == LampKind::Spot { (half * 1.12).min(1.3) } else { 1.1 }.tan();
                    unit_of_map = 2.0 * reach * wide / frame.shadow_side as f32;
                    let (right, up) = across(dir);
                    let far = (reach + length(sub(centre, position)) + radius) * 3.0;
                    multiply(
                        &perspective([-wide, wide, -wide, wide], reach * 0.02, far),
                        &view(position, right, up, dir),
                    )
                };
                casters.push((layer, out.vp));
            }
            out.pos = [position[0], position[1], position[2], kind];
            out.dir = [dir[0], dir[1], dir[2], half.cos()];
            out.color = [light.color[0], light.color[1], light.color[2], (half * 0.72).cos()];
            out.misc = [map, light.haze, reach, unit_of_map];
        }
        let env = &frame.env;
        let mut boxes = [[[0.0; 4]; 4]; MAX_BOXES];
        for (b, out) in env.boxes.iter().zip(&mut boxes) {
            let (right, up) = across(mul(b.dir, -1.0));
            let share = (b.half[0] * b.half[1] * 4.0 / (4.0 * std::f32::consts::PI)).min(0.5) * 2.2;
            let axis = |a: P3, half: f32| [a[0] / half, a[1] / half, a[2] / half, 0.0];
            *out = [
                [b.dir[0], b.dir[1], b.dir[2], share],
                axis(right, b.half[0]),
                axis(up, b.half[1]),
                [b.color[0], b.color[1], b.color[2], 0.0],
            ];
        }
        let catcher = |c: &Option<Catcher>| match c {
            None => ([0.0; 4], [0.0; 4]),
            Some(c) => {
                let [r, g, b, _] = c.color.unwrap_or([0.0; 4]);
                ([c.at, if c.color.is_some() { 2.0 } else { 1.0 }, c.size, c.roughness], [r, g, b, c.strength])
            }
        };
        let (floor, floor_color) = catcher(&frame.floor);
        let (wall, wall_color) = catcher(&frame.wall);
        let with = |c: [f32; 4], w: f32| [c[0], c[1], c[2], w];
        let p = on.place;
        let globals = Globals {
            vp,
            inv: inverse(&vp),
            sky,
            eye: [eye[0], eye[1], eye[2], shutter],
            sky_dir: [sky_dir[0], sky_dir[1], sky_dir[2], env.shade],
            top: with(env.top, frame.env_intensity),
            side: with(env.side, env.footage),
            bottom: with(env.bottom, texel),
            counts: [frame.lights.len() as f32, env.boxes.len() as f32, s as f32, n as f32],
            size: [pixels[0], pixels[1], frame.seconds, on.hlg as u8 as f32],
            to_frame: [p.right[0], p.right[1], p.down[0], p.down[1]],
            offset: [p.corner[0], p.corner[1], on.below.is_some() as u8 as f32, 0.0],
            view: frame.view,
            background: frame.background,
            mood: [frame.dim, frame.feather, frame.glow, frame.opacity],
            floor,
            floor_color,
            wall,
            wall_color,
            centre: [centre[0], centre[1], centre[2], radius],
            rim: env.rim,
            lens: lens(frame, pixels, n),
            lights,
            boxes,
        };
        (globals, casters)
    }

    fn output(&mut self, device: &wgpu::Device, on: &Canvas) -> wgpu::Texture {
        let size = (on.size.0.max(1), on.size.1.max(1));
        if self.outputs.get(on.slot).is_none_or(|t| (t.width(), t.height()) != size) {
            let made = texture(device, size, 1, COLOR);
            if on.slot < self.outputs.len() {
                self.outputs[on.slot] = made;
            } else {
                self.outputs.push(made);
                return self.outputs[self.outputs.len() - 1].clone();
            }
        }
        self.outputs[on.slot].clone()
    }

    fn target(&mut self, size: (u32, u32), device: &wgpu::Device) -> usize {
        if let Some(k) = self.targets.iter().position(|t| t.size == size) {
            return k;
        }
        // A graphic that changes size every frame does not keep the textures of each.
        if self.targets.len() >= 2 {
            self.targets.remove(0);
        }
        let make = |size, samples, format| texture(device, size, samples, format).create_view(&Default::default());
        let mut down = Vec::new();
        let mut side = [size.0, size.1];
        let levels = (size.0.min(size.1) as f32 / 1080.0).log2().round() + GLOW_LEVELS as f32;
        for _ in 0..levels.clamp(2.0, 9.0) as usize {
            side = side.map(|v| (v / 2).max(1));
            down.push((make((side[0], side[1]), 1, COLOR), side));
        }
        let up = down[..down.len() - 1].iter().map(|(_, s)| make((s[0], s[1]), 1, COLOR)).collect();
        self.targets.push(Targets {
            size,
            color: make(size, SMOOTH, COLOR),
            depth: make(size, SMOOTH, DEPTH),
            solid: make(size, 1, COLOR),
            whole: make(size, 1, COLOR),
            sum: make(size, 1, COLOR),
            light: make(size, 1, COLOR),
            down,
            up,
        });
        self.targets.len() - 1
    }

    fn body(&mut self, device: &wgpu::Device, mesh: &Arc<Mesh>) {
        let clock = self.clock;
        self.meshes
            .entry(mesh.id)
            .or_insert_with(|| {
                let make = |contents: &[u8], usage| {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("three body"),
                        contents,
                        usage,
                    })
                };
                Body {
                    vertices: make(bytemuck::cast_slice(&mesh.vertices), wgpu::BufferUsages::VERTEX),
                    indices: make(bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX),
                    count: mesh.indices.len() as u32,
                    used: clock,
                    fleeting: mesh.fleeting,
                }
            })
            .used = clock;
    }

    fn picture_view(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &Arc<Picture>) {
        let clock = self.clock;
        self.pictures
            .entry(Arc::as_ptr(picture) as usize)
            .or_insert_with(|| {
                let first = &picture.levels[0];
                // Halves round up in `Picture` and down on a GPU, so only levels of the size the GPU wants are kept.
                let fits = |k: usize, l: &tiny_skia::Pixmap| {
                    l.width() == (first.width() >> k).max(1) && l.height() == (first.height() >> k).max(1)
                };
                let levels = picture.levels.iter().enumerate().take_while(|(k, l)| fits(*k, l)).count();
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("three picture"),
                    size: wgpu::Extent3d { width: first.width(), height: first.height(), depth_or_array_layers: 1 },
                    mip_level_count: levels as u32,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                for (k, level) in picture.levels.iter().take(levels).enumerate() {
                    write(queue, &texture, k as u32, level.width(), level.height(), level.data());
                }
                (picture.clone(), texture.create_view(&Default::default()), clock)
            })
            .2 = clock;
    }
}

fn write(queue: &wgpu::Queue, texture: &wgpu::Texture, level: u32, width: u32, height: u32, data: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

fn uniform(device: &wgpu::Device, queue: &wgpu::Queue, contents: &[u8]) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("three"),
        size: contents.len() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, contents);
    buffer
}

fn body_pipeline(
    device: &wgpu::Device,
    globals: &wgpu::BindGroupLayout,
    picture: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    pass: Pass,
) -> wgpu::RenderPipeline {
    let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
    let (fs, blend, write) = match pass {
        Pass::Solid => ("nuzky_fs", None, true),
        Pass::Clear => ("nuzky_fs", over, false),
        Pass::Glass => ("nuzky_glass", over, true),
    };
    pipeline(device, &[globals, picture], module, ["nuzky_vs", fs], &buffers(), blend, Some(write))
}

/// Runs `make` so that a GPU which refuses what it asks for is an error, not a panic.
fn scoped<T>(device: &wgpu::Device, make: impl FnOnce() -> T) -> Result<T, String> {
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let made = make();
    let errors = [validation.pop(), memory.pop(), internal.pop()].map(pollster::block_on);
    match errors.into_iter().flatten().next() {
        Some(error) => Err(format!("the GPU cannot draw 3D: {error}")),
        None => Ok(made),
    }
}
