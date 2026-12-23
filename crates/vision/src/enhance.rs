//! Enlarges small or old footage and brings its edges out (`nuzky_engine::enhance`), with two small networks run as one:
//! one that stays with the picture and one that also takes blur and compression out, but paints what it takes for detail.
//! Four things keep the picture true: faces come from the first one alone, as the second redraws them; broad colours stay
//! the original's; no pixel gets darker or lighter than the original is right around it, so no line appears where there
//! was none; and where the original stands still the added detail stays with it instead of flickering.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use nuzky_engine::enhance::{self, Made, enlarged};
use nuzky_engine::media::orient;
use nuzky_engine::model::Asset;
use ort::session::Session;

use crate::frame::Frame;
use crate::lean::{put, put_varint};
use crate::matte::give_way;
use crate::models;
use crate::nets::{Yunet, check_cancel, ort_error, run};

/// How much the networks enlarge.
const NET: usize = nuzky_engine::enhance::ENLARGED as usize;
const CHANNELS: usize = 64;
const LAYERS: usize = 16;
/// How far a pixel looks around itself, a pixel per layer, so parts of a picture join without a seam.
const REACH: usize = LAYERS + 2;
/// How much of the second network goes into the picture outside faces.
const RESTORED: f32 = 0.5;
/// How far past the darkest and lightest pixel around it a pixel may go.
const BEYOND: f32 = 4.0;
/// The most pixels the network sees at once, about 1.5 GB of memory.
const PART_PIXELS: usize = 1_000_000;
const FACE_SIDE: u32 = 640;
/// How much of the detail stays from the picture before where nothing moves, and the change that counts as moving.
const STEADY: f32 = 0.7;
const MOVES: f32 = 4.0;
/// Pictures between two looks at how much steeper the edges became.
const LOOK_EVERY: u32 = 15;

/// Runs `row` on every row of `out`, `stride` values each, on all processor cores.
fn rows(out: &mut [f32], stride: usize, row: impl Fn(usize, &mut [f32]) + Sync) {
    let height = out.len() / stride.max(1);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(height.max(1));
    let part = height.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (i, block) in out.chunks_mut(part * stride).enumerate() {
            let row = &row;
            scope.spawn(move || block.chunks_mut(stride).enumerate().for_each(|(y, out)| row(i * part + y, out)));
        }
    });
}

/// A picture of `C` values a pixel, from 0 to 255 when they are colours.
#[derive(Clone)]
struct Plane<const C: usize> {
    w: usize,
    h: usize,
    data: Vec<f32>,
}

impl<const C: usize> Plane<C> {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, data: vec![0.0; w * h * C] }
    }

    fn row(&self, y: usize) -> &[f32] {
        &self.data[y * self.w * C..][..self.w * C]
    }

    /// `f` of each pixel's place and values.
    fn map<const D: usize>(&self, f: impl Fn(usize, usize, &[f32]) -> [f32; D] + Sync) -> Plane<D> {
        let mut out = Plane::new(self.w, self.h);
        rows(&mut out.data, self.w * D, |y, row| {
            for (x, (out, value)) in
                row.as_chunks_mut::<D>().0.iter_mut().zip(self.row(y).as_chunks::<C>().0.iter()).enumerate()
            {
                out.copy_from_slice(&f(x, y, value));
            }
        });
        out
    }

    /// Enlarged `k` times without a model, as a clip that is not enhanced is drawn: bicubic.
    fn enlarge(&self, k: usize) -> Self {
        let weights: Vec<[f32; 4]> = (0..k)
            .map(|i| {
                let t = (i as f32 + 0.5) / k as f32 - 0.5;
                let t = if t < 0.0 { t + 1.0 } else { t };
                std::array::from_fn(|n| cubic(n as f32 - 1.0 - t))
            })
            .collect();
        // The first of the four pixels around an enlarged one, whose weights are those of its place in the pixel.
        let first = |i: usize| (i / k) as i64 - if (i % k) * 2 + 1 < k { 2 } else { 1 };
        let at = |i: i64, n: usize| i.clamp(0, n as i64 - 1) as usize;
        let mut wide = Self::new(self.w * k, self.h);
        rows(&mut wide.data, self.w * k * C, |y, row| {
            let from = self.row(y);
            for (x, out) in row.as_chunks_mut::<C>().0.iter_mut().enumerate() {
                let places: [usize; 4] = std::array::from_fn(|n| at(first(x) + n as i64, self.w) * C);
                for (c, out) in out.iter_mut().enumerate() {
                    *out = (0..4).map(|n| weights[x % k][n] * from[places[n] + c]).sum();
                }
            }
        });
        let mut out = Self::new(self.w * k, self.h * k);
        rows(&mut out.data, self.w * k * C, |y, row| {
            let from: [&[f32]; 4] = std::array::from_fn(|n| wide.row(at(first(y) + n as i64, self.h)));
            let weights = weights[y % k];
            for (i, out) in row.iter_mut().enumerate() {
                *out = (0..4).map(|n| weights[n] * from[n][i]).sum();
            }
        });
        out
    }

    /// Each `k` × `k` pixels averaged into one.
    fn shrink(&self, k: usize) -> Self {
        let mut out = Self::new(self.w / k, self.h / k);
        let share = 1.0 / (k * k) as f32;
        let width = out.w * C;
        rows(&mut out.data, width, |y, row| {
            for from in (0..k).map(|dy| self.row(y * k + dy)) {
                for (x, out) in row.as_chunks_mut::<C>().0.iter_mut().enumerate() {
                    for from in from[x * k * C..][..k * C].as_chunks::<C>().0.iter() {
                        out.iter_mut().zip(from).for_each(|(out, v)| *out += v * share);
                    }
                }
            }
        });
        out
    }

    fn blur(&self, sigma: f32) -> Self {
        let reach = (sigma * 3.0).ceil() as i64;
        let bell: Vec<f32> = (-reach..=reach).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
        let sum: f32 = bell.iter().sum();
        let at = |i: i64, n: usize| i.clamp(0, n as i64 - 1) as usize;
        let mut across = Self::new(self.w, self.h);
        rows(&mut across.data, self.w * C, |y, row| {
            let from = self.row(y);
            for (x, out) in row.as_chunks_mut::<C>().0.iter_mut().enumerate() {
                for (i, weight) in (-reach..=reach).zip(&bell) {
                    let from = &from[at(x as i64 + i, self.w) * C..][..C];
                    out.iter_mut().zip(from).for_each(|(out, v)| *out += v * weight / sum);
                }
            }
        });
        let mut out = Self::new(self.w, self.h);
        rows(&mut out.data, self.w * C, |y, row| {
            for (i, weight) in (-reach..=reach).zip(&bell) {
                let from = across.row(at(y as i64 + i, self.h));
                row.iter_mut().zip(from).for_each(|(out, v)| *out += v * weight / sum);
            }
        });
        out
    }

    /// The largest value within `reach` pixels, or the smallest.
    fn spread(&self, reach: i64, largest: bool) -> Self {
        let at = |i: i64, n: usize| i.clamp(0, n as i64 - 1) as usize;
        self.map(|x, y, _| {
            let mut most = [if largest { f32::MIN } else { f32::MAX }; C];
            for dy in -reach..=reach {
                let row = self.row(at(y as i64 + dy, self.h));
                for dx in -reach..=reach {
                    let from = &row[at(x as i64 + dx, self.w) * C..][..C];
                    let pick = if largest { f32::max } else { f32::min };
                    most.iter_mut().zip(from).for_each(|(most, v)| *most = pick(*most, *v));
                }
            }
            most
        })
    }
}

/// Keys' cubic, as FFmpeg and OpenCV enlarge.
fn cubic(x: f32) -> f32 {
    const A: f32 = -0.75;
    let x = x.abs();
    if x <= 1.0 {
        ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        ((A * x - 5.0 * A) * x + 8.0 * A) * x - 4.0 * A
    } else {
        0.0
    }
}

fn colours(rgba: &[u8], (w, h): (u32, u32)) -> Plane<3> {
    let mut out = Plane::new(w as usize, h as usize);
    for (out, p) in out.data.as_chunks_mut::<3>().0.iter_mut().zip(rgba.as_chunks::<4>().0) {
        out.copy_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32]);
    }
    out
}

fn pixels(colours: &Plane<3>, alpha: Option<&Plane<1>>) -> Vec<u8> {
    let byte = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
    let alpha = |i: usize| alpha.map_or(255, |a| byte(a.data[i]));
    colours
        .data
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .flat_map(|(i, p)| [byte(p[0]), byte(p[1]), byte(p[2]), alpha(i)])
        .collect()
}

/// The transparency of a picture that has any.
fn transparency(rgba: &[u8], (w, h): (u32, u32), k: usize) -> Option<Plane<1>> {
    let alpha: Vec<f32> = rgba.as_chunks::<4>().0.iter().map(|p| p[3] as f32).collect();
    alpha.iter().any(|a| *a < 255.0).then(|| Plane { w: w as usize, h: h as usize, data: alpha }.enlarge(k))
}

/// How many times steeper the strongest edges of `after` are than those of `before`, both twice the original's size.
fn gain(before: &Plane<3>, after: &Plane<3>) -> f32 {
    let steep = |picture: &Plane<3>| -> Plane<1> {
        let grey: Plane<1> = picture.map(|_, _, p| [0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]]);
        let at = |x: i64, y: i64| {
            grey.data[y.clamp(0, grey.h as i64 - 1) as usize * grey.w + x.clamp(0, grey.w as i64 - 1) as usize]
        };
        let slopes: Plane<1> = grey.map(|x, y, _| {
            let (x, y) = (x as i64, y as i64);
            let across = |dy| at(x + 1, y + dy) - at(x - 1, y + dy);
            let down = |dx| at(x + dx, y + 1) - at(x + dx, y - 1);
            let (gx, gy) = (across(-1) + 2.0 * across(0) + across(1), down(-1) + 2.0 * down(0) + down(1));
            [gx.hypot(gy) / 8.0]
        });
        slopes.spread(2, true)
    };
    let (before, after) = (steep(before), steep(after));
    let mut sorted = before.data.clone();
    let strong = sorted.len() * 85 / 100;
    let limit = sorted.select_nth_unstable_by(strong, f32::total_cmp).1.max(4.0);
    let mut ratios: Vec<f32> =
        before.data.iter().zip(&after.data).filter(|(b, _)| **b > limit).map(|(b, a)| a / b).collect();
    if ratios.is_empty() {
        return 1.0;
    }
    let middle = ratios.len() / 2;
    *ratios.select_nth_unstable_by(middle, f32::total_cmp).1
}

/// What the next picture takes over.
struct Before {
    source: Plane<3>,
    /// What was added to the plain enlargement.
    detail: Plane<3>,
    faces: Plane<1>,
}

struct Enhancer {
    net: Net,
    faces: Yunet,
    /// How the file's pictures are turned to show upright.
    asset: Asset,
    before: Option<Before>,
    count: u32,
    gain: f32,
}

impl Enhancer {
    fn load(models_dir: &Path, asset: &Asset, size: (u32, u32)) -> Result<Self> {
        Ok(Self {
            net: Net::load(models_dir, size)?,
            faces: Yunet::load(models_dir)?,
            asset: asset.clone(),
            before: None,
            count: 0,
            gain: 1.0,
        })
    }

    fn picture(&mut self, rgba: &[u8], size: (u32, u32), first: bool, cancel: &AtomicBool) -> Result<Made> {
        if first {
            (self.before, self.count) = (None, 0);
        }
        let k = NET;
        let source = colours(rgba, size);
        let mut faces = self.find_faces(rgba, size, cancel)?;
        if let Some(before) = &self.before {
            faces = faces.map(|x, y, f| [0.5 * f[0] + 0.5 * before.faces.row(y)[x]]);
        }
        let faces_large = faces.enlarge(k);
        let both = self.net.run(&source, cancel)?;
        let drawn: Plane<3> = both.map(|x, y, p| {
            let share = RESTORED * (1.0 - faces_large.row(y)[x].clamp(0.0, 1.0));
            std::array::from_fn(|c| p[c] + (p[3 + c] - p[c]) * share)
        });
        // The networks' own shift of broad colours, taken back out.
        let small = drawn.shrink(k);
        let shift: Plane<3> = source.map(|x, y, p| std::array::from_fn(|c| p[c] - small.row(y)[x * 3 + c]));
        let shift = shift.blur(2.0).enlarge(k);
        let (darkest, lightest) = (source.spread(1, false).enlarge(k), source.spread(1, true).enlarge(k));
        let kept = match &self.before {
            Some(before) => {
                let moved: Plane<1> = source.map(|x, y, p| {
                    let then = &before.source.row(y)[x * 3..][..3];
                    [(0..3).map(|c| (p[c] - then[c]).abs()).fold(0.0, f32::max)]
                });
                moved.blur(1.2).spread(1, true).map(|_, _, m| [STEADY * (-(m[0] / MOVES).powi(2)).exp()])
            }
            None => Plane::new(source.w, source.h),
        };
        let kept = kept.enlarge(k);
        let plain = source.enlarge(k);
        let detail: Plane<3> = drawn.map(|x, y, p| {
            let i = y * drawn.w + x;
            let kept = kept.data[i].clamp(0.0, STEADY);
            std::array::from_fn(|c| {
                let at = i * 3 + c;
                let (low, high) = (darkest.data[at] - BEYOND, lightest.data[at] + BEYOND);
                let own = (p[c] + shift.data[at]).min(high).max(low) - plain.data[at];
                let then = self.before.as_ref().map_or(0.0, |b| b.detail.data[at]);
                own * (1.0 - kept) + then * kept
            })
        });
        let after: Plane<3> = plain.map(|x, y, p| std::array::from_fn(|c| p[c] + detail.row(y)[x * 3 + c]));
        if self.count.is_multiple_of(LOOK_EVERY) {
            self.gain = gain(&plain, &after);
        }
        self.count += 1;
        let made = Made { rgba: pixels(&after, transparency(rgba, size, k).as_ref()), gain: self.gain };
        self.before = Some(Before { source, detail, faces });
        Ok(made)
    }

    /// Where faces are, softly bounded, from 0 to 1. A phone stores portrait video on its side, where the model misses
    /// faces, so it looks at the picture upright.
    fn find_faces(&mut self, rgba: &[u8], size: (u32, u32), cancel: &AtomicBool) -> Result<Plane<1>> {
        let (rgba, width, height) = orient(rgba, size.0, size.1, &self.asset);
        let small = Frame { width, height, rgba }.fit(FACE_SIDE);
        let back = width as f32 / small.width as f32;
        let found: Vec<_> = self.faces.detect(&small, cancel)?.iter().map(|face| face.scaled(back).rect).collect();
        let asset = &self.asset;
        Ok(Plane::<1>::new(size.0 as usize, size.1 as usize).map(|x, y, _| {
            let (x, y) = upright(asset, size, (x as f32, y as f32));
            let most = found.iter().map(|[left, top, w, h]| {
                let (dx, dy) = ((x - left - w / 2.0) / w, (y - top - h / 2.0) / h);
                // Whole within 0.55 of its box from the middle, gone at 0.85.
                ((0.85 - dx.hypot(dy)) / 0.3).clamp(0.0, 1.0)
            });
            [most.fold(0.0, f32::max)]
        }))
    }
}

/// Where a pixel of the picture as stored, of the size `w` × `h`, is once `orient` turned it.
fn upright(asset: &Asset, (w, h): (u32, u32), (x, y): (f32, f32)) -> (f32, f32) {
    let (right, bottom) = (w as f32 - 1.0, h as f32 - 1.0);
    let (x, y, last) = match asset.rotation {
        90 => (bottom - y, x, bottom),
        180 => (right - x, bottom - y, right),
        270 => (y, right - x, bottom),
        _ => (x, y, right),
    };
    (if asset.mirror { last - x } else { x }, y)
}

/// Both networks in one, ready for parts of pictures of one size.
struct Net {
    session: Session,
    part: (usize, usize),
}

impl Net {
    fn load(models_dir: &Path, (w, h): (u32, u32)) -> Result<Self> {
        crate::runtime::require()?;
        let (w, h) = (w as usize, h as usize);
        let count = (w * h).div_ceil(PART_PIXELS);
        let rows = if count == 1 { h } else { (h.div_ceil(count) + 2 * REACH).min(h) };
        let read = |model: &models::Model| -> Result<Vec<Vec<f32>>> {
            let path = model.path(models_dir);
            let file = std::fs::read(&path).with_context(|| format!("Loading {}", path.display()))?;
            weights(&file).with_context(|| format!("{} is not the model it should be", path.display()))
        };
        let model = networks([&read(&models::ENLARGER)?, &read(&models::RESTORER)?], (w, rows));
        Ok(Self { session: session(&model)?, part: (w, rows) })
    }

    /// The picture as each network draws it, enlarged: the colours of the first one, then those of the second.
    fn run(&mut self, source: &Plane<3>, cancel: &AtomicBool) -> Result<Plane<6>> {
        let (w, rows_seen) = self.part;
        ensure!(w == source.w && rows_seen <= source.h, "The picture changed its size");
        let mut out: Plane<6> = Plane::new(source.w * NET, source.h * NET);
        let kept = if rows_seen == source.h { source.h } else { rows_seen - 2 * REACH };
        let mut top = 0;
        while top < source.h {
            let bottom = (top + kept).min(source.h);
            // Every part is as tall, so the last one starts further up.
            let from = top.saturating_sub(REACH).min(source.h - rows_seen);
            let mut input = vec![0f32; 3 * w * rows_seen];
            rows(&mut input, w, |i, row| {
                let (channel, y) = (i / rows_seen, i % rows_seen);
                let line = source.row(from + y);
                row.iter_mut().enumerate().for_each(|(x, v)| *v = line[x * 3 + channel] / 255.0);
            });
            let drawn = run(&mut self.session, &[1, 3, rows_seen, w], &input, cancel)?;
            let drawn = &drawn.first().context("The enlarging model gave no picture")?.data;
            let (width, plane) = (w * NET, w * NET * rows_seen * NET);
            ensure!(drawn.len() == 6 * plane, "Unexpected size of the enlarged picture");
            let part = &mut out.data[top * NET * width * 6..bottom * NET * width * 6];
            rows(part, width * 6, |y, row| {
                let line = ((top - from) * NET + y) * width;
                for (x, pixel) in row.as_chunks_mut::<6>().0.iter_mut().enumerate() {
                    *pixel = std::array::from_fn(|c| drawn[c * plane + line + x].clamp(0.0, 1.0) * 255.0);
                }
            });
            top = bottom;
        }
        Ok(out)
    }
}

/// On a Mac the graphics chip runs the network, about seven times as fast as the processor; elsewhere, or where it
/// cannot, the processor does, with a few cores left to the editor.
fn session(model: &[u8]) -> Result<Session> {
    #[cfg(target_os = "macos")]
    {
        use ort::ep::coreml::{ComputeUnits, CoreML, ModelFormat};
        let chip = CoreML::default()
            .with_model_format(ModelFormat::MLProgram)
            .with_compute_units(ComputeUnits::CPUAndGPU)
            .with_static_input_shapes(true)
            .build()
            .error_on_failure();
        let built = Session::builder()
            .map_err(ort_error)?
            .with_execution_providers([chip])
            .map_err(ort_error)
            .and_then(|mut builder| builder.commit_from_memory(model).map_err(ort_error));
        match built {
            Ok(session) => return Ok(session),
            Err(error) => log::warn!("Enlarging on the processor: {error:#}"),
        }
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    Session::builder()
        .map_err(ort_error)?
        .with_intra_threads((cores * 3 / 4).max(1))
        .map_err(ort_error)?
        .with_intra_op_spinning(false)
        .map_err(ort_error)?
        .commit_from_memory(model)
        .map_err(ort_error)
}

/// The published weights of a network in their order with their shapes: a convolution's weights and offsets, then the
/// slopes of its activation, which the last one has not.
fn shapes() -> Vec<(String, Vec<usize>)> {
    let mut out = Vec::new();
    for layer in 0..LAYERS + 2 {
        let from = if layer == 0 { 3 } else { CHANNELS };
        let to = if layer == LAYERS + 1 { 3 * NET * NET } else { CHANNELS };
        out.push((format!("body.{}.weight", layer * 2), vec![to, from, 3, 3]));
        out.push((format!("body.{}.bias", layer * 2), vec![to]));
        if layer <= LAYERS {
            out.push((format!("body.{}.weight", layer * 2 + 1), vec![to]));
        }
    }
    out
}

/// The numbers in a safetensors file, of 16 or 32 bits each, in the order of `shapes`; none when they are not those.
fn weights(file: &[u8]) -> Option<Vec<Vec<f32>>> {
    let length = usize::try_from(u64::from_le_bytes(file.get(..8)?.try_into().ok()?)).ok()?;
    let header: serde_json::Value = serde_json::from_slice(file.get(8..8usize.checked_add(length)?)?).ok()?;
    let numbers = &file[8 + length..];
    let read = |(name, shape): &(String, Vec<usize>)| -> Option<Vec<f32>> {
        let tensor = header.get(name)?;
        let size = |v: &serde_json::Value| usize::try_from(v.as_u64()?).ok();
        let own: Vec<usize> = tensor["shape"].as_array()?.iter().map(size).collect::<Option<_>>()?;
        let bytes = numbers.get(size(&tensor["data_offsets"][0])?..size(&tensor["data_offsets"][1])?)?;
        let values: Vec<f32> = match tensor["dtype"].as_str()? {
            "F32" => bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
            "F16" => bytes.as_chunks::<2>().0.iter().map(|b| half(u16::from_le_bytes(*b))).collect(),
            _ => return None,
        };
        (own == *shape && values.len() == shape.iter().product::<usize>()).then_some(values)
    };
    shapes().iter().map(read).collect()
}

/// A 16-bit float as 32 bits.
fn half(bits: u16) -> f32 {
    let sign = if bits >> 15 == 1 { -1.0 } else { 1.0 };
    let (exponent, fraction) = (i32::from(bits >> 10 & 31), f32::from(bits & 1023) / 1024.0);
    match exponent {
        0 => sign * fraction * 2f32.powi(-14),
        _ => sign * (1.0 + fraction) * 2f32.powi(exponent - 15),
    }
}

/// Both networks as one ONNX model for `w` × `h` pictures, whose output is the picture of the first and then of the second:
/// every size fixed, which the graphics chip needs to be fast.
fn networks(weights: [&[Vec<f32>]; 2], (w, h): (usize, usize)) -> Vec<u8> {
    const FLOAT: u64 = 1;
    let number = |out: &mut Vec<u8>, field: u64, value: u64| {
        put_varint(out, field << 3);
        put_varint(out, value);
    };
    let message = |fill: &dyn Fn(&mut Vec<u8>)| {
        let mut out = Vec::new();
        fill(&mut out);
        out
    };
    let whole = |name: &str, value: u64| {
        message(&|out| {
            put(out, 1, name.as_bytes());
            number(out, 3, value);
            number(out, 20, 2);
        })
    };
    let several = |name: &str, values: &[u64]| {
        message(&|out| {
            put(out, 1, name.as_bytes());
            values.iter().for_each(|v| number(out, 8, *v));
            number(out, 20, 7);
        })
    };
    let text = |name: &str, value: &str| {
        message(&|out| {
            put(out, 1, name.as_bytes());
            put(out, 4, value.as_bytes());
            number(out, 20, 3);
        })
    };
    let mut graph = Vec::new();
    let tensor = |graph: &mut Vec<u8>, name: &str, shape: &[usize], values: &[f32]| {
        let body = message(&|out| {
            shape.iter().for_each(|n| number(out, 1, *n as u64));
            number(out, 2, FLOAT);
            put(out, 8, name.as_bytes());
            put(out, 9, &values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>());
        });
        put(graph, 5, &body);
    };
    let node = |graph: &mut Vec<u8>, kind: &str, inputs: &[&str], output: &str, attributes: &[Vec<u8>]| {
        let body = message(&|out| {
            inputs.iter().for_each(|input| put(out, 1, input.as_bytes()));
            put(out, 2, output.as_bytes());
            put(out, 3, output.as_bytes());
            put(out, 4, kind.as_bytes());
            attributes.iter().for_each(|attribute| put(out, 5, attribute));
        });
        put(graph, 1, &body);
    };
    // Every pixel as a square of its own, to which a network adds what it draws.
    tensor(&mut graph, "scales", &[4], &[1.0, 1.0, NET as f32, NET as f32]);
    let nearest =
        [text("mode", "nearest"), text("nearest_mode", "floor"), text("coordinate_transformation_mode", "asymmetric")];
    node(&mut graph, "Resize", &["in", "", "scales"], "large", &nearest);
    let around = [several("kernel_shape", &[3, 3]), several("pads", &[1, 1, 1, 1])];
    let shapes = shapes();
    for (n, weights) in weights.into_iter().enumerate() {
        let mut last = "in".to_owned();
        for (i, layer) in weights.chunks(3).enumerate() {
            let [weight, offset, slope, conv, active] =
                ["weight", "offset", "slope", "conv", "active"].map(|part| format!("{n}/{i}/{part}"));
            tensor(&mut graph, &weight, &shapes[i * 3].1, &layer[0]);
            tensor(&mut graph, &offset, &shapes[i * 3 + 1].1, &layer[1]);
            node(&mut graph, "Conv", &[&last, &weight, &offset], &conv, &around);
            last = conv;
            if let Some(slopes) = layer.get(2) {
                tensor(&mut graph, &slope, &[CHANNELS, 1, 1], slopes);
                node(&mut graph, "PRelu", &[&last, &slope], &active, &[]);
                last = active;
            }
        }
        let [drawn, picture] = ["drawn", "picture"].map(|part| format!("{n}/{part}"));
        node(&mut graph, "DepthToSpace", &[&last], &drawn, &[whole("blocksize", NET as u64), text("mode", "CRD")]);
        node(&mut graph, "Add", &[&drawn, "large"], &picture, &[]);
    }
    node(&mut graph, "Concat", &["0/picture", "1/picture"], "out", &[whole("axis", 1)]);
    put(&mut graph, 2, b"enlarge");
    for (field, name, channels, k) in [(11, "in", 3, 1), (12, "out", 6, NET)] {
        let shape = message(&|out| {
            for n in [1, channels, h * k, w * k] {
                put(out, 1, &message(&|out| number(out, 1, n as u64)));
            }
        });
        let kind = message(&|out| {
            number(out, 1, FLOAT);
            put(out, 2, &shape);
        });
        let body = message(&|out| {
            put(out, 1, name.as_bytes());
            put(out, 2, &message(&|out| put(out, 1, &kind)));
        });
        put(&mut graph, field, &body);
    }
    message(&|out| {
        number(out, 1, 8);
        put(out, 8, &message(&|out| number(out, 2, 17)));
        put(out, 7, &graph);
    })
}

/// The chunks of files, by path.
type Parts = Vec<(String, BTreeSet<i64>)>;

/// The copies an export, a cover or a picture waits for now, by whoever asked.
static AWAITED: Mutex<Vec<(u64, Parts)>> = Mutex::new(Vec::new());

fn awaited() -> MutexGuard<'static, Vec<(u64, Parts)>> {
    AWAITED.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// While it lives, enhancing that would hold up these copies waits (`gives_way`).
pub(crate) struct Awaiting(u64);

impl Awaiting {
    pub(crate) fn start(copies: &[(Asset, BTreeSet<i64>)]) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        awaited().push((id, copies.iter().map(|(asset, chunks)| (asset.path.clone(), chunks.clone())).collect()));
        Self(id)
    }
}

impl Drop for Awaiting {
    fn drop(&mut self) {
        awaited().retain(|(id, _)| *id != self.0);
    }
}

/// Whether someone waits for copies while `chunks` of `asset` still hold one nobody waits for.
fn gives_way(asset: &Asset, chunks: &BTreeSet<i64>, cache_dir: &Path) -> bool {
    let first: BTreeSet<i64> = {
        let awaited = awaited();
        if awaited.is_empty() {
            return false;
        }
        let files = awaited.iter().flat_map(|(_, files)| files);
        files.filter(|(path, _)| *path == asset.path).flat_map(|(_, chunks)| chunks).copied().collect()
    };
    let later: BTreeSet<i64> = chunks.difference(&first).copied().collect();
    enhance::next_chunk(cache_dir, asset, &later).is_some()
}

/// Makes the `chunks` of one file's enhanced copy, as `nuzky_engine::enhance::missing` names them, for later: it lets the
/// file go to an export that waits for only a part of them, and goes on after it.
pub fn prepare_file(
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let mut done = 0.0;
    loop {
        while gives_way(asset, chunks, cache_dir) {
            check_cancel(cancel)?;
            std::thread::sleep(Duration::from_millis(100));
        }
        let (stop, mut waits, from) = (AtomicBool::new(false), false, done);
        let made = make_file(asset, chunks, cache_dir, models_dir, &stop, &mut |p| {
            done = from + (1.0 - from) * p;
            progress(done);
            waits = gives_way(asset, chunks, cache_dir);
            if waits || cancel.load(Ordering::Relaxed) {
                stop.store(true, Ordering::Relaxed);
            }
        });
        if made.is_ok() || !waits || cancel.load(Ordering::Relaxed) {
            return made;
        }
    }
}

/// Makes the `chunks` of one file's enhanced copy at once.
pub(crate) fn make_file(
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    models::require(models::ENHANCE, models_dir)?;
    let mut enhancer: Option<Enhancer> = None;
    // The first pictures wait for the network to get ready, so they do not count.
    let mut timed: Option<(Instant, u32)> = None;
    let mut enhance = |rgba: &[u8], size: (u32, u32), first: bool| {
        let enhancer = match &mut enhancer {
            Some(enhancer) => enhancer,
            None => enhancer.insert(Enhancer::load(models_dir, asset, size)?),
        };
        let made = enhancer.picture(rgba, size, first, cancel)?;
        match &mut timed {
            None => timed = Some((Instant::now(), 0)),
            Some((since, count)) => {
                *count += 1;
                if *count % 30 == 0 {
                    let speed =
                        f64::from(size.0) * f64::from(size.1) * f64::from(*count) / since.elapsed().as_secs_f64();
                    keep_speed(cache_dir, speed);
                }
            }
        }
        Ok(made)
    };
    enhance::prepare(cache_dir, asset, chunks, &mut enhance, &mut |p| {
        give_way(cancel)?;
        progress(p);
        Ok(())
    })
}

/// One picture of a file before and after, upright, the one before enlarged to the same size without a model.
pub struct Compared {
    pub before: Vec<u8>,
    pub after: Vec<u8>,
    pub size: (u32, u32),
    /// How many times steeper the edges are (`nuzky_engine::enhance::HELPS`).
    pub gain: f32,
}

/// Enhances only the picture that `asset` shows at `at_us`, without keeping it.
pub fn compare(
    asset: &Asset,
    at_us: i64,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
) -> Result<Compared> {
    models::require(models::ENHANCE, models_dir)?;
    let (picture, size) = enhance::picture_at(asset, at_us)?;
    check_cancel(cancel)?;
    let mut enhancer = Enhancer::load(models_dir, asset, size)?;
    let since = Instant::now();
    let made = enhancer.picture(&picture, size, true, cancel)?;
    if kept_speed(cache_dir).is_none() {
        let mut took = since.elapsed();
        // The graphics chip gets ready during its first picture, so a quick one is timed again.
        if took.as_secs_f32() < 1.0 {
            let since = Instant::now();
            enhancer.picture(&picture, size, true, cancel)?;
            took = since.elapsed();
        }
        keep_speed(cache_dir, f64::from(size.0) * f64::from(size.1) / took.as_secs_f64());
    }
    let (w, h) = enlarged(size);
    let before = pixels(&colours(&picture, size).enlarge(NET), transparency(&picture, size, NET).as_ref());
    let (before, ..) = orient(&before, w, h, asset);
    let (after, w, h) = orient(&made.rgba, w, h, asset);
    Ok(Compared { before, after, size: (w, h), gain: made.gain })
}

const SPEED: &str = "speed";

/// Pixels of the original this computer enhances in a second, kept beside the copies for the next estimate.
fn keep_speed(cache_dir: &Path, speed: f64) {
    let dir = cache_dir.join("enhanced");
    if speed.is_finite() && speed > 0.0 && std::fs::create_dir_all(&dir).is_ok() {
        std::fs::write(dir.join(SPEED), format!("{speed:.0}")).ok();
    }
}

fn kept_speed(cache_dir: &Path) -> Option<f64> {
    let text = std::fs::read_to_string(cache_dir.join("enhanced").join(SPEED)).ok()?;
    text.trim().parse().ok().filter(|speed| *speed > 0.0)
}

/// About how long enhancing the chunks of `files` takes here, in seconds: by how fast it went the last time, or before
/// the first time by what computers of this kind do.
pub fn seconds(cache_dir: &Path, files: &[(Asset, BTreeSet<i64>)]) -> f64 {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let usual = if cfg!(target_os = "macos") { 1_600_000.0 } else { 25_000.0 * cores };
    let speed = kept_speed(cache_dir).unwrap_or(usual);
    let pixels = |(asset, chunks): &(Asset, BTreeSet<i64>)| {
        f64::from(asset.width) * f64::from(asset.height) * enhance::pictures(asset, chunks)
    };
    files.iter().map(pixels).sum::<f64>() / speed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Networks whose layers pass nothing on draw the original enlarged: the model built here is one ONNX Runtime reads,
    /// and parts of a picture meet without a seam.
    #[test]
    fn empty_networks_give_the_picture_back_enlarged() {
        let zeros: Vec<Vec<f32>> = shapes().iter().map(|(_, shape)| vec![0.0; shape.iter().product()]).collect();
        crate::runtime::require().unwrap();
        let part = (16, 60);
        let mut net = Net { session: session(&networks([&zeros, &zeros], part)).unwrap(), part };
        let mut picture: Plane<3> = Plane::new(16, 100);
        picture.data.iter_mut().enumerate().for_each(|(i, v)| *v = (i * 7 % 256) as f32);
        let out = net.run(&picture, &AtomicBool::new(false)).unwrap();
        assert_eq!((out.w, out.h), (16 * NET, 100 * NET));
        for (y, row) in (0..out.h).map(|y| (y, out.row(y))) {
            for (i, made) in row.iter().enumerate() {
                let own = picture.row(y / NET)[i / 6 / NET * 3 + i % 3];
                assert!((made - own).abs() < 0.6, "{made} for {own} at {i}, {y}");
            }
        }
        assert_eq!([0x3c00, 0xc000, 0x3555, 0x0001].map(half), [1.0, -2.0, 0.333_251_95, 5.960_464_5e-8]);
    }

    #[test]
    fn a_pixel_is_found_where_turning_the_picture_puts_it() {
        let size = (3u32, 2u32);
        let picture: Vec<u8> = (0..6).flat_map(|i| [i, 0, 0, 255]).collect();
        for rotation in [0, 90, 180, 270] {
            for mirror in [false, true] {
                let asset = serde_json::json!({"id": "a", "name": "a", "path": "a", "kind": "video", "durationUs": 1,
                    "width": 3, "height": 2, "fps": 30.0, "hasAudio": false, "rotation": rotation, "mirror": mirror});
                let asset: Asset = serde_json::from_value(asset).unwrap();
                let (turned, w, _) = orient(&picture, size.0, size.1, &asset);
                for i in 0..6u32 {
                    let (x, y) = upright(&asset, size, ((i % 3) as f32, (i / 3) as f32));
                    assert_eq!(u32::from(turned[(y as usize * w as usize + x as usize) * 4]), i, "{rotation} {mirror}");
                }
            }
        }
    }

    #[test]
    fn enhancing_waits_only_for_an_export_that_needs_less_than_it_makes() {
        let asset = serde_json::json!({"id": "a", "name": "a", "path": "/nonexistent/way.mp4", "kind": "video",
            "durationUs": 1, "width": 3, "height": 2, "fps": 30.0, "hasAudio": false});
        let asset: Asset = serde_json::from_value(asset).unwrap();
        let (all, cache) = (BTreeSet::from([0, 1, 2]), Path::new("/nonexistent"));
        let asked = |chunks: &[i64]| Awaiting::start(&[(asset.clone(), chunks.iter().copied().collect())]);
        assert!(!gives_way(&asset, &all, cache));
        let whole = asked(&[0, 1, 2]);
        assert!(!gives_way(&asset, &all, cache), "the export needs all of it");
        drop(whole);
        let part = asked(&[2]);
        assert!(gives_way(&asset, &all, cache));
        assert!(!gives_way(&asset, &BTreeSet::from([2]), cache), "what is left is what the export needs");
        drop(part);
        assert!(!gives_way(&asset, &all, cache), "it goes on after the export has its part");
    }
}
