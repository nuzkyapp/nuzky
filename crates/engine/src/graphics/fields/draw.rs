//! Draws colour fields on the GPU: fields and words meet the video in one pass, so their shared edges have no gap and a
//! word changes colour exactly where its field ends.

use bytemuck::{Pod, Zeroable};

use super::{Frame, MAX_FIELDS, Quad};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FieldUniform {
    top: [f32; 4],
    foot: [f32; 4],
    color: [f32; 4],
    on: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    size: [f32; 4],
    video_top: [f32; 4],
    video_foot: [f32; 4],
    light: [f32; 4],
    shade: [f32; 4],
    over: [f32; 4],
    ink: [f32; 4],
    ground: [f32; 4],
    footage_top: [f32; 4],
    footage_foot: [f32; 4],
    fields: [FieldUniform; MAX_FIELDS],
}

fn corners([a, b, c, d]: Quad) -> [[f32; 4]; 2] {
    [[a[0], a[1], b[0], b[1]], [c[0], c[1], d[0], d[1]]]
}

/// What a frame of fields is drawn from: the frame so far, the person cut out of the footage, the things, the words and
/// the small footage of the texture.
pub struct Inputs<'a> {
    pub below: &'a wgpu::Texture,
    pub person: Option<&'a wgpu::Texture>,
    pub over: Option<&'a wgpu::Texture>,
    pub ink: Option<&'a wgpu::Texture>,
    pub ground: Option<&'a wgpu::Texture>,
    pub blank: &'a wgpu::Texture,
}

pub struct Fields {
    pipeline: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
}

impl Fields {
    /// `colors` is the compositor's code for the colours of an HDR frame.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, colors: &str) -> Self {
        let source = [colors, include_str!("fields.wgsl")].concat();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fields"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fields"),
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

    pub fn draw(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        encoder: &mut wgpu::CommandEncoder,
        frame: &Frame,
        from: &Inputs,
        to: &wgpu::Texture,
        hlg: bool,
    ) {
        let [video_top, video_foot] = corners(frame.video);
        let past = [frame.canvas[0] + 9.0, frame.canvas[1] + 9.0];
        let whole = [[-9.0, -9.0], [past[0], -9.0], past, [-9.0, past[1]]];
        let [footage_top, footage_foot] = corners(frame.footage.unwrap_or(whole));
        let mut fields = [FieldUniform::zeroed(); MAX_FIELDS];
        for (into, field) in fields.iter_mut().zip(&frame.fields) {
            let [top, foot] = corners(field.corners);
            let with = |c: [f32; 3], w: f32| [c[0], c[1], c[2], w];
            *into = FieldUniform {
                top,
                foot,
                color: with(field.color, f32::from(u8::from(field.lit))),
                on: with(field.on, frame.apart),
            };
        }
        // The part of the footage a canvas shows, enlarged and without stretching it.
        let ground = from.ground.map_or([0.0; 2], |g| {
            let (own, canvas) = (g.width() as f32 / g.height() as f32, frame.canvas[0] / frame.canvas[1]);
            let share = if own > canvas { [canvas / own, 1.0] } else { [1.0, own / canvas] };
            share.map(|s| s / 1.55)
        });
        let [r, g, b] = frame.shade;
        let uniform = Uniform {
            size: [frame.canvas[0], frame.canvas[1], to.width() as f32 / frame.canvas[0], frame.seconds],
            video_top,
            video_foot,
            light: [frame.room, f32::from(u8::from(from.person.is_some())), frame.dim, frame.texture],
            shade: [r, g, b, f32::from(u8::from(hlg))],
            over: frame.over.as_ref().map_or([0.0; 4], |o| o.1),
            ink: frame.ink.as_ref().map_or([0.0; 4], |o| o.1),
            ground: [
                ground[0],
                ground[1],
                f32::from(u8::from(from.ground.is_some())),
                frame.fields.len().min(MAX_FIELDS) as f32,
            ],
            footage_top,
            footage_foot,
            fields,
        };
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fields"),
            size: size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&uniform));
        let views = [Some(from.below), from.person, from.over, from.ink, from.ground]
            .map(|texture| texture.unwrap_or(from.blank).create_view(&Default::default()));
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }];
        entries.extend(
            views
                .iter()
                .zip(1..)
                .map(|(v, binding)| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) }),
        );
        entries.push(wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&self.sampler) });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fields"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        let to = to.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fields"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &to,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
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
