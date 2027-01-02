//! The pictures of an export in the layout its encoder takes: a plane of brightness and the colours at half the size. The
//! graphics chip makes them from the frame it drew, which leaves a phone's processor nothing to convert and less than
//! half as many bytes to copy. What comes out is what swscale makes of the frame (`export::to_yuv`).

use ffmpeg_next::util::frame;
use wgpu::util::DeviceExt as _;

/// Where the planes of a picture lie in one buffer: 8 bits in three planes (YUV420P), or for HDR 10 bits in two (P010).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    pub size: (u32, u32),
    pub deep: bool,
    /// Bytes of a row of brightness and of colour, whole words.
    rows: [u32; 2],
}

impl Layout {
    /// For a picture of even `size`.
    pub fn new((w, h): (u32, u32), deep: bool) -> Self {
        let rows = if deep { [w * 2, w * 2] } else { [w, w / 2] };
        Self { size: (w, h), deep, rows: rows.map(|bytes| bytes.next_multiple_of(4)) }
    }

    /// Where each plane starts, and where the last one ends.
    fn starts(&self) -> [u32; 4] {
        let [bright, colour] = self.rows;
        let (first, each) = (bright * self.size.1, colour * self.size.1 / 2);
        let third = if self.deep { first + each } else { first + 2 * each };
        [0, first, first + each, third]
    }

    pub fn bytes(&self) -> u64 {
        u64::from(self.starts()[3])
    }

    /// Whether a graphics chip of these `limits` can make the planes: old Android phones have ones that only draw.
    pub fn fits(&self, limits: &wgpu::Limits) -> bool {
        let groups = self.size.0.div_ceil(16).max(self.size.1.div_ceil(16));
        limits.max_storage_buffers_per_shader_stage > 0
            && limits.max_compute_invocations_per_workgroup >= 64
            && limits.max_compute_workgroups_per_dimension >= groups
            && self.bytes() <= limits.max_storage_buffer_binding_size
    }

    /// Copies the picture `planes` into `frame`, which has the layout's format and size.
    pub fn copy(&self, planes: &[u8], frame: &mut frame::Video) {
        let starts = self.starts();
        for plane in 0..frame.planes() {
            let from = self.rows[plane.min(1)] as usize;
            let (to, bytes) = (frame.stride(plane), from.min(frame.stride(plane)));
            let source = planes[starts[plane] as usize..].chunks_exact(from);
            let rows = frame.plane_height(plane) as usize;
            for (to, from) in frame.data_mut(plane).chunks_exact_mut(to).zip(source).take(rows) {
                to[..bytes].copy_from_slice(&from[..bytes]);
            }
        }
    }

    /// The colour of the pixel at `x`, `y` of the picture `planes`, as the frame had it in 8 bits.
    pub fn rgb(&self, planes: &[u8], x: usize, y: usize) -> [u8; 3] {
        let [_, u, v, _] = self.starts().map(|start| start as usize);
        let [bright, colour] = self.rows.map(|bytes| bytes as usize);
        let ([red, green, blue], [from_blue, from_red]) = matrix(self.deep);
        let (luma, cb, cr) = if self.deep {
            let sample = |at: usize| f32::from(u16::from_le_bytes([planes[at], planes[at + 1]]) >> 6);
            let pair = u + y / 2 * colour + x / 2 * 4;
            ((sample(y * bright + x * 2) - 64.0) / 876.0, sample(pair) - 512.0, sample(pair + 2) - 512.0)
        } else {
            let sample = |at: usize| f32::from(planes[at]);
            let at = y / 2 * colour + x / 2;
            ((sample(y * bright + x) - 16.0) / 219.0, sample(u + at) - 128.0, sample(v + at) - 128.0)
        };
        let span = if self.deep { 896.0 } else { 224.0 };
        let (b, r) = (luma + cb / span * from_blue, luma + cr / span * from_red);
        let g = (luma - red * r - blue * b) / green;
        [r, g, b].map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// The shares of red, green and blue in brightness, and how far blue and red go from it: BT.709, or BT.2020 for HDR.
fn matrix(deep: bool) -> ([f32; 3], [f32; 2]) {
    let shares = if deep { [0.2627, 0.6780, 0.0593] } else { [0.2126, 0.7152, 0.0722] };
    (shares, [2.0 * (1.0 - shares[2]), 2.0 * (1.0 - shares[0])])
}

/// Makes the planes on one device.
pub(crate) struct Planes {
    pipeline: wgpu::ComputePipeline,
    layout: Layout,
    sizes: wgpu::Buffer,
    /// The planes, which only the chip reads.
    made: wgpu::Buffer,
}

impl Planes {
    pub fn new(device: &wgpu::Device, layout: Layout) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("planes"),
            source: wgpu::ShaderSource::Wgsl(include_str!("planes.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("planes"),
            layout: None,
            module: &module,
            entry_point: Some(if layout.deep { "ten_bits" } else { "eight_bits" }),
            compilation_options: Default::default(),
            cache: None,
        });
        let ([red, green, blue], [from_blue, from_red]) = matrix(layout.deep);
        let [_, u, v, _] = layout.starts();
        let (w, h) = layout.size;
        let words = [w, h, layout.rows[0] / 4, layout.rows[1] / 4, u / 4, v / 4, 0, 0];
        let numbers = [red, green, blue, 0.0, from_blue, from_red, 0.0, 0.0];
        let bytes: Vec<u8> = words.into_iter().chain(numbers.map(f32::to_bits)).flat_map(u32::to_le_bytes).collect();
        let sizes = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("planes"),
            contents: &bytes,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let made = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("planes"),
            size: layout.bytes(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        Self { pipeline, layout, sizes, made }
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// Makes the planes of the frame `drawn` and copies them to `readback`.
    pub fn encode(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        drawn: &wgpu::TextureView,
        readback: &wgpu::Buffer,
    ) {
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("planes"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.sizes.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(drawn) },
                wgpu::BindGroupEntry { binding: 2, resource: self.made.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &group, &[]);
        let (w, h) = self.layout.size;
        let block = if self.layout.deep { 2 } else { 8 };
        pass.dispatch_workgroups(w.div_ceil(block * 8), h.div_ceil(2 * 8), 1);
        drop(pass);
        encoder.copy_buffer_to_buffer(&self.made, 0, readback, 0, self.layout.bytes());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ffmpeg_next::format::Pixel;

    use super::*;
    use crate::gpu::{Draw, Gpu, Image};

    /// An export from a phone, whose chip makes the planes, shows the colours of one from a computer, whose processor
    /// does.
    #[test]
    fn the_chip_makes_the_planes_the_processor_makes() {
        // No multiple of the eight pixels the chip takes at once.
        let (w, h) = (324u32, 182u32);
        let rgba: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let wave = |a: f32, b: f32| ((x as f32 / a).sin() * (y as f32 / b).cos() * 120.0 + 128.0) as u8;
                [wave(9.0, 14.0), wave(31.0, 7.0), if x / 40 % 2 == 0 { 250 } else { 5 }, 255]
            })
            .collect();
        let image = Image::new(w, h, Arc::new(rgba));
        for hdr in [false, true] {
            let drawn = |in_planes| {
                let mut gpu = Gpu::with_range(hdr).unwrap();
                gpu.in_planes = in_planes;
                let layer = crate::render::solid(&image, w, h);
                gpu.render(w, h, [0.0, 0.0, 0.0, 1.0], &[Draw::Layer(layer)]).unwrap()
            };
            let format = if hdr { Pixel::P010LE } else { Pixel::YUV420P };
            let (made, wanted) = (drawn(true), crate::export::converted(&drawn(false), (w, h), format, hdr));
            let layout = Layout::new((w, h), hdr);
            let mut picture = frame::Video::new(format, w, h);
            layout.copy(&made, &mut picture);
            for plane in 0..picture.planes() {
                let samples = |f: &frame::Video| -> Vec<f64> {
                    let row = f.plane_width(plane) as usize * if hdr { 2 * (1 + plane) } else { 1 };
                    let rows = f.data(plane).chunks_exact(f.stride(plane)).take(f.plane_height(plane) as usize);
                    let bytes: Vec<u8> = rows.flat_map(|line| line[..row].to_vec()).collect();
                    match hdr {
                        true => bytes.as_chunks().0.iter().map(|b| f64::from(u16::from_le_bytes(*b)) / 256.0).collect(),
                        false => bytes.into_iter().map(f64::from).collect(),
                    }
                };
                let (made, wanted) = (samples(&picture), samples(&wanted));
                let off: Vec<f64> = made.iter().zip(&wanted).map(|(a, b)| (a - b).abs()).collect();
                let (mean, most) =
                    (off.iter().sum::<f64>() / off.len() as f64, off.iter().copied().fold(0.0, f64::max));
                assert!(made.len() == wanted.len() && mean < 0.6, "HDR {hdr}, plane {plane}: {mean:.2} levels off");
                assert!(most < 12.0, "HDR {hdr}, plane {plane}: a sample is {most:.1} levels off");
            }
            let [x, y] = [150, 90];
            let (shown, own) = (layout.rgb(&made, x, y), &image.data[(y * w as usize + x) * 4..][..3]);
            assert!(hdr || shown.iter().zip(own).all(|(a, b)| a.abs_diff(*b) < 24), "{shown:?} vs {own:?}");
        }
    }
}
