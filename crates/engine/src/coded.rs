//! The pictures of a hardware video decoder drawn as they are: the graphics chip turns their brightness and colours into
//! RGB and scales them, in place of swscale (`media::to_rgba`), which leaves a phone's processor nothing to convert. Only
//! the chip reads such a picture, so it is for clips nothing else looks at.

use ffmpeg_next::util::{color, format::Pixel, frame};
use wgpu::util::DeviceExt as _;

use crate::media::{is_full_range, matrix};

/// How a picture of a plane of brightness and one of both colours at half the size (NV12, P010) lies in memory, rows
/// without padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coded {
    size: (u32, u32),
    /// Ten bits in the upper ones of 16, not eight.
    pub ten_bits: bool,
    space: color::Space,
    full_range: bool,
}

impl Coded {
    /// The picture of `f` in one piece, when the chip can read its format.
    pub fn of(f: &frame::Video) -> Option<(Self, Vec<u8>)> {
        let ten_bits = match f.format() {
            Pixel::NV12 => false,
            Pixel::P010LE => true,
            _ => return None,
        };
        let coded = Self { size: (f.width(), f.height()), ten_bits, space: matrix(f), full_range: is_full_range(f) };
        let mut data = Vec::with_capacity(coded.bytes());
        for (plane, [_, high, row]) in coded.planes().into_iter().enumerate() {
            for line in f.data(plane).chunks(f.stride(plane)).take(high as usize) {
                data.extend_from_slice(line.get(..row as usize)?);
            }
        }
        (data.len() == coded.bytes()).then_some((coded, data))
    }

    /// The width and height of each plane in its own samples and the bytes of its rows.
    fn planes(&self) -> [[u32; 3]; 2] {
        let (w, h) = self.size;
        let sample = if self.ten_bits { 2 } else { 1 };
        [[w, h, w * sample], [w.div_ceil(2), h.div_ceil(2), w.div_ceil(2) * 2 * sample]]
    }

    pub fn bytes(&self) -> usize {
        self.planes().iter().map(|[_, high, row]| *high as usize * *row as usize).sum()
    }

    /// The shares of red and blue in brightness, as swscale has them.
    fn shares(&self) -> [f32; 2] {
        match self.space {
            color::Space::BT709 => [0.2126, 0.0722],
            color::Space::BT2020NCL | color::Space::BT2020CL => [0.2627, 0.0593],
            color::Space::SMPTE240M => [0.212, 0.087],
            color::Space::FCC => [0.30, 0.11],
            _ => [0.299, 0.114],
        }
    }
}

/// Draws coded pictures on one device into textures of one format.
pub(crate) struct Converter {
    pipeline: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
}

impl Converter {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("coded"),
            source: wgpu::ShaderSource::Wgsl(include_str!("coded.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("coded"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline, format }
    }

    /// The picture `data`, which lies as `coded` says, as RGB of `size`.
    pub fn draw(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        coded: Coded,
        data: &[u8],
        (w, h): (u32, u32),
    ) -> wgpu::Texture {
        let texture = |size: (u32, u32), format, usage| wgpu::TextureDescriptor {
            label: Some("coded"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        };
        let formats = match coded.ten_bits {
            true => [wgpu::TextureFormat::R16Uint, wgpu::TextureFormat::Rg16Uint],
            false => [wgpu::TextureFormat::R8Uint, wgpu::TextureFormat::Rg8Uint],
        };
        let mut from = 0;
        let planes: Vec<wgpu::TextureView> = coded
            .planes()
            .into_iter()
            .zip(formats)
            .map(|([wide, high, row], format)| {
                let bytes = &data[from..from + high as usize * row as usize];
                from += bytes.len();
                let about = texture((wide, high), format, wgpu::TextureUsages::TEXTURE_BINDING);
                let order = wgpu::util::TextureDataOrder::LayerMajor;
                device.create_texture_with_data(queue, &about, order, bytes).create_view(&Default::default())
            })
            .collect();
        // What 8 or 10 bits hold: where black is, the span of brightness and of the colours, and their middle.
        let (unit, most) = if coded.ten_bits { (4.0, 1023.0) } else { (1.0, 255.0) };
        let (black, bright, colours) =
            if coded.full_range { (0.0, most, most) } else { (16.0 * unit, 219.0 * unit, 224.0 * unit) };
        let [red, blue] = coded.shares();
        let shift = if coded.ten_bits { 64.0 } else { 1.0 };
        let numbers = [
            [coded.size.0 as f32 / w as f32, coded.size.1 as f32 / h as f32, black, bright],
            [red, 1.0 - red - blue, blue, colours],
            [128.0 * unit, shift, 0.0, 0.0],
        ];
        let bytes: Vec<u8> = numbers.as_flattened().iter().flat_map(|v| v.to_le_bytes()).collect();
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("coded"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("coded"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&planes[0]) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&planes[1]) },
            ],
        });
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT;
        let drawn = device.create_texture(&texture((w, h), self.format, usage));
        let view = drawn.create_view(&Default::default());
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("coded"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        queue.submit(Some(encoder.finish()));
        drawn
    }
}
