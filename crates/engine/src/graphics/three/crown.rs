//! The top of a head the camera cut off, rounded for a person who stands in a 3D scene: in the footage the frame's edge
//! hides the cut, in the scene it would show as a flat one.

const WGSL: &str = r#"
struct Cut { edge: vec4<f32> }; // the footage's top edge and a pixel in shares of the height, the height over the width
@group(0) @binding(0) var<uniform> cut: Cut;
@group(0) @binding(1) var person: texture_2d<f32>;
@group(0) @binding(2) var smooth_: sampler;

struct Whole { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs(@builtin(vertex_index) i: u32) -> Whole {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Whole;
    out.clip = vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
    out.uv = c;
    return out;
}

fn at(x: f32, y: f32) -> vec4<f32> {
    return textureSampleLevel(person, smooth_, vec2<f32>(x, y), 0.0);
}

// How far from `x` the person goes on along the row `y`, to the side `way`; -1 past `STEPS`.
const STEPS: i32 = 64;
const STEP: f32 = 0.006;
fn reach(x: f32, y: f32, way: f32) -> f32 {
    var before = at(x, y).a;
    for (var k = 1; k <= STEPS; k++) {
        let here = at(x + way * STEP * f32(k), y).a;
        if here < 0.5 {
            return STEP * (f32(k) - 1.0 + clamp((before - 0.5) / max(before - here, 0.001), 0.0, 1.0));
        }
        before = here;
    }
    return -1.0;
}

@fragment
fn fs(in: Whole) -> @location(0) vec4<f32> {
    let own = at(in.uv.x, in.uv.y);
    let edge = cut.edge.x;
    let pixel = cut.edge.y;
    let above = edge - in.uv.y;
    let row = edge + 2.0 * pixel;
    if above < -2.0 * pixel || above > 0.12 || at(in.uv.x, row).a < 0.5 {
        return own;
    }
    let left = reach(in.uv.x, row, -1.0);
    let right = reach(in.uv.x, row, 1.0);
    if left < 0.0 || right < 0.0 {
        return own;
    }
    let half_ = (left + right) / 2.0;
    let middle = in.uv.x + (right - left) / 2.0;
    let wide = 2.0 * half_ / cut.edge.z; // in shares of the height
    // A head grows wider below a cut near its top; one cut through the face or a body does not, and stays as it is.
    let below = row + 0.4 * wide;
    if at(middle, below).a < 0.5 {
        return own;
    }
    let l = reach(middle, below, -1.0);
    let r = reach(middle, below, 1.0);
    let grows = select((l + r) / (2.0 * half_), 2.0, l < 0.0 || r < 0.0);
    let u = (in.uv.x - middle) / half_;
    let high = 0.17 * wide * smoothstep(1.08, 1.35, grows) * (1.0 - u * u);
    let shown = clamp((high - above) / pixel + 0.5, 0.0, 1.0);
    let hair = at(in.uv.x, row + max(above, 0.0));
    return mix(own, hair, shown);
}
"#;

pub struct Crown {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl Crown {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("crown"),
            source: wgpu::ShaderSource::Wgsl(WGSL.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("crown"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, sampler }
    }

    /// Draws `person`, whose footage ends at `edge` pixels from its top, into `to` with the head rounded there.
    pub fn draw(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        person: &wgpu::Texture,
        to: &wgpu::Texture,
        edge: f32,
    ) {
        let (w, h) = (person.width() as f32, person.height() as f32);
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("crown"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&uniform, 0, bytemuck::cast_slice(&[edge / h, 1.0 / h, h / w, 0.0f32]));
        let view = person.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("crown"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let to = to.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("crown"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &to,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}
