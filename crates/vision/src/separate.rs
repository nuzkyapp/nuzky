//! Finds the voice in a recording with a Mel-Band RoFormer, for splitting its sound into voice and background
//! (`nuzky_engine::stems`). The model hears 11 s of sound at 44.1 kHz at once, 4 s on a phone (`Size`), as a short-time
//! Fourier transform, and answers a complex mask per band and moment; the masked sound is the voice. Windows overlap and
//! fade into each other.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use nuzky_engine::model::CHANNELS;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::nets::{ort_error, run};

const FFT: usize = 2048;
const HOP: usize = 441;
const BINS: usize = FFT / 2 + 1;

/// How much sound the model hears at once.
#[derive(Clone, Copy)]
pub struct Size {
    /// In windows of the model's own (`lean::frames_in`).
    windows: usize,
    /// How far apart its parts of the sound start, in samples at 48 kHz.
    step: usize,
}

/// The 11 s the model is built for, a part every 8 s: about 3 GB at once.
pub const COMPUTER: Size = Size { windows: 18, step: 384_000 };
/// 4 s, a part every 2.6 s: about `PHONE_MEMORY` at once, with nearly the same voice.
pub const PHONE: Size = Size { windows: 7, step: 124_800 };
pub const PHONE_MEMORY: u64 = 1_200_000_000;

impl Size {
    /// The model as it was built.
    const fn whole(self) -> bool {
        self.windows == COMPUTER.windows
    }

    const fn frames(self) -> usize {
        crate::lean::frames_in(self.windows)
    }

    /// At the model's 44.1 kHz and, below, at the caches' 48 kHz: the same time exactly.
    const fn samples(self) -> usize {
        (self.frames() - 1) * HOP
    }

    const fn samples_48k(self) -> usize {
        self.samples() / 147 * 160
    }
}
/// Quieter than -80 dBFS throughout is silence, which has no voice.
const SILENT: f32 = 1e-4;
const ASK_EVERY: Duration = Duration::from_millis(50);

/// Lets everything that prepares sound in this process split it, with the models in the folder `models` answers and
/// hearing `size` at once.
pub fn install(models: fn() -> PathBuf, size: Size) {
    nuzky_engine::stems::separate_with(move |input, out, progress| voice(size, &models(), input, out, progress));
}

/// The voice in interleaved 48 kHz stereo `input`, handed to `out` in order, as long as the input. `progress` gets the
/// share done many times a second; an error from it stops the model within a moment.
pub fn voice(
    size: Size,
    models: &Path,
    input: &[f32],
    out: &mut dyn FnMut(&[f32]) -> Result<()>,
    progress: &mut dyn FnMut(f32) -> Result<()>,
) -> Result<()> {
    crate::models::require(crate::models::SEPARATION, models)?;
    ensure!(
        size.whole() || crate::runtime::room_for(PHONE_MEMORY),
        "SPLIT_UNAVAILABLE: The phone is short of memory right now. Close other apps, then split the sound again."
    );
    progress(0.0)?;
    let mut model = Model::load(size, models)?;
    let transform = Transform::new(size);
    let (window_48k, step) = (size.samples_48k(), size.step);
    let frames = input.len() / CHANNELS;
    let fade: Vec<f32> =
        (0..window_48k).map(|i| (std::f32::consts::PI * (i as f32 + 0.5) / window_48k as f32).sin().powi(2)).collect();
    // The first window starts before the sound, so every moment of it is heard with sound around it.
    let lead = window_48k - step;
    let windows = (frames + lead).div_ceil(step);
    let mut sum = vec![0f32; window_48k * CHANNELS];
    let mut weight = vec![0f32; window_48k];
    let mut window = vec![0f32; window_48k * CHANNELS];
    for index in 0..windows {
        let start = (index * step) as i64 - lead as i64;
        window.fill(0.0);
        let from = start.max(0) as usize;
        let to = ((start + window_48k as i64) as usize).min(frames);
        let at = (from as i64 - start) as usize;
        for (heard, &sample) in window[at * CHANNELS..].iter_mut().zip(&input[from * CHANNELS..to * CHANNELS]) {
            *heard = if sample.is_finite() { sample } else { 0.0 };
        }
        if window.iter().any(|s| s.abs() > SILENT) {
            let spectrum = transform.forward(&window)?;
            let mask = model.mask(&spectrum, &mut |part| progress((index as f32 + part) / windows as f32))?;
            let found = transform.inverse(&spectrum, &mask)?;
            for (sum, (sample, fade)) in sum.iter_mut().zip(found.iter().zip(fade.iter().flat_map(|f| [f, f]))) {
                *sum += sample * fade;
            }
        }
        for (weight, fade) in weight.iter_mut().zip(&fade) {
            *weight += fade;
        }
        // What the next window no longer reaches is done.
        let done = if index + 1 == windows { window_48k } else { step };
        let end = ((start + done as i64).max(0) as usize).min(frames);
        if end > from {
            let ready: Vec<f32> = (at..at + end - from)
                .flat_map(|i| [sum[i * CHANNELS] / weight[i], sum[i * CHANNELS + 1] / weight[i]])
                .collect();
            out(&ready)?;
        }
        sum.copy_within(step * CHANNELS.., 0);
        sum[lead * CHANNELS..].fill(0.0);
        weight.copy_within(step.., 0);
        weight[lead..].fill(0.0);
        progress((index + 1) as f32 / windows as f32)?;
    }
    Ok(())
}

struct Model {
    session: Session,
    frames: usize,
    /// How long the last window took, for progress within the next one.
    took: Duration,
}

impl Model {
    /// Without ONNX Runtime's memory arena and preplanned buffers the whole model needs about 3 GB at once instead of
    /// 4.4 GB.
    fn load(size: Size, models: &Path) -> Result<Self> {
        let path = crate::models::SEPARATOR.path(models);
        let builder = Session::builder()
            .map_err(ort_error)?
            .with_memory_pattern(false)
            .map_err(ort_error)?
            .with_intra_op_spinning(false)
            .map_err(ort_error)?
            .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
            .map_err(ort_error)?;
        let session = if size.whole() {
            let mut builder = builder;
            builder.commit_from_file(&path)
        } else {
            let file = std::fs::read(&path).with_context(|| format!("Loading {}", path.display()))?;
            let model = crate::lean::shorter(&file, size.windows)
                .context("The voice separation model is not built as expected")?;
            // The optimizations save no time here and take 0.5 GB.
            builder
                .with_optimization_level(GraphOptimizationLevel::Disable)
                .map_err(ort_error)?
                .with_config_entry("session.model_external_initializers_file_folder_path", models.to_string_lossy())
                .map_err(ort_error)?
                .commit_from_memory(&model)
        };
        let session = session.map_err(ort_error).with_context(|| format!("Loading {}", path.display()))?;
        Ok(Self { session, frames: size.frames(), took: Duration::from_secs(8) })
    }

    /// The mask of `spectrum`, laid out as the spectrum is.
    fn mask(&mut self, spectrum: &[f32], progress: &mut dyn FnMut(f32) -> Result<()>) -> Result<Vec<f32>> {
        let cancel = AtomicBool::new(false);
        let (began, took) = (Instant::now(), self.took);
        let (session, frames) = (&mut self.session, self.frames);
        let outputs = std::thread::scope(|scope| {
            let running = scope.spawn(|| run(session, &[1, BINS * CHANNELS, frames, 2], spectrum, &cancel));
            let mut stopped = None;
            while !running.is_finished() {
                std::thread::sleep(ASK_EVERY);
                let part = (began.elapsed().as_secs_f32() / took.as_secs_f32()).min(0.95);
                if stopped.is_none()
                    && let Err(error) = progress(part)
                {
                    cancel.store(true, Ordering::Relaxed);
                    stopped = Some(error);
                }
            }
            let result = running.join().unwrap_or_else(|_| Err(anyhow!("The voice separation stopped working")));
            stopped.map_or(result, Err)
        })?;
        self.took = began.elapsed();
        let mask = outputs.into_iter().next().context("The voice separation model gave no output")?;
        ensure!(mask.data.len() == spectrum.len(), "Unexpected voice mask size {:?}", mask.shape);
        Ok(mask.data)
    }
}

/// Between a window of 48 kHz sound and the spectrum the model reads: `[bin and channel][frame][real, imaginary]`.
struct Transform {
    size: Size,
    /// The whole window at each rate, to resample it without a delay: a window plays the same bands at both rates.
    whole_48k: std::sync::Arc<dyn RealToComplex<f32>>,
    whole: std::sync::Arc<dyn ComplexToReal<f32>>,
    back: std::sync::Arc<dyn RealToComplex<f32>>,
    back_48k: std::sync::Arc<dyn ComplexToReal<f32>>,
    frame: std::sync::Arc<dyn RealToComplex<f32>>,
    unframe: std::sync::Arc<dyn ComplexToReal<f32>>,
    hann: Vec<f32>,
}

impl Transform {
    fn new(size: Size) -> Self {
        let mut planner = RealFftPlanner::new();
        let (window, window_48k) = (size.samples(), size.samples_48k());
        Self {
            size,
            whole_48k: planner.plan_fft_forward(window_48k),
            whole: planner.plan_fft_inverse(window),
            back: planner.plan_fft_forward(window),
            back_48k: planner.plan_fft_inverse(window_48k),
            frame: planner.plan_fft_forward(FFT),
            unframe: planner.plan_fft_inverse(FFT),
            hann: (0..FFT).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos()).collect(),
        }
    }

    fn forward(&self, window: &[f32]) -> Result<Vec<f32>> {
        let frames = self.size.frames();
        let mut spectrum = vec![0f32; BINS * CHANNELS * frames * 2];
        for channel in 0..CHANNELS {
            let samples: Vec<f32> = window.iter().skip(channel).step_by(CHANNELS).copied().collect();
            let samples = resample(samples, &*self.whole_48k, &*self.whole)?;
            // Reflected past its ends, so the first and the last frame are centred on them.
            let at = |i: i64| {
                let i = i.abs();
                let last = self.size.samples() as i64 - 1;
                samples[if i > last { 2 * last - i } else { i } as usize]
            };
            let mut bins = self.frame.make_output_vec();
            for frame in 0..frames {
                let first = (frame * HOP) as i64 - (FFT / 2) as i64;
                let mut part: Vec<f32> =
                    self.hann.iter().enumerate().map(|(i, hann)| at(first + i as i64) * hann).collect();
                self.frame.process(&mut part, &mut bins)?;
                for (bin, value) in bins.iter().enumerate() {
                    let place = ((bin * CHANNELS + channel) * frames + frame) * 2;
                    spectrum[place] = value.re;
                    spectrum[place + 1] = value.im;
                }
            }
        }
        Ok(spectrum)
    }

    fn inverse(&self, spectrum: &[f32], mask: &[f32]) -> Result<Vec<f32>> {
        let (frames, length) = (self.size.frames(), self.size.samples());
        let mut window = vec![0f32; self.size.samples_48k() * CHANNELS];
        for channel in 0..CHANNELS {
            let mut samples = vec![0f32; length + FFT];
            let mut weight = vec![0f32; length + FFT];
            let mut part = self.unframe.make_output_vec();
            for frame in 0..frames {
                let mut bins: Vec<Complex32> = (0..BINS)
                    .map(|bin| {
                        let place = ((bin * CHANNELS + channel) * frames + frame) * 2;
                        Complex32::new(spectrum[place], spectrum[place + 1])
                            * Complex32::new(mask[place], mask[place + 1])
                    })
                    .collect();
                real_ends(&mut bins);
                self.unframe.process(&mut bins, &mut part)?;
                for (i, (sample, hann)) in part.iter().zip(&self.hann).enumerate() {
                    samples[frame * HOP + i] += sample / FFT as f32 * hann;
                    weight[frame * HOP + i] += hann * hann;
                }
            }
            let samples: Vec<f32> = (FFT / 2..FFT / 2 + length).map(|i| samples[i] / weight[i].max(1e-8)).collect();
            let samples = resample(samples, &*self.back, &*self.back_48k)?;
            for (place, sample) in window.iter_mut().skip(channel).step_by(CHANNELS).zip(samples) {
                *place = sample;
            }
        }
        Ok(window)
    }
}

/// The same sound with as many samples as `to` makes, by its bands both rates hold.
fn resample(mut samples: Vec<f32>, from: &dyn RealToComplex<f32>, to: &dyn ComplexToReal<f32>) -> Result<Vec<f32>> {
    let scale = 1.0 / samples.len() as f32;
    let mut bins = from.make_output_vec();
    from.process(&mut samples, &mut bins)?;
    bins.resize(to.complex_len(), Complex32::default());
    bins.iter_mut().for_each(|bin| *bin *= scale);
    real_ends(&mut bins);
    let mut out = to.make_output_vec();
    to.process(&mut bins, &mut out)?;
    Ok(out)
}

/// The inverse transform wants its first and, of an even length, its last band real.
fn real_ends(bins: &mut [Complex32]) {
    let last = bins.len() - 1;
    bins[0].im = 0.0;
    bins[last].im = 0.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mask of one gives the sound back on the same samples, through both rates and the model's transform.
    #[test]
    fn an_open_mask_gives_the_sound_back_in_place() {
        let tone = |i: usize, hz: f32| (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin();
        let window: Vec<f32> = (0..COMPUTER.samples_48k())
            .flat_map(|i| [0.4 * tone(i, 220.0) + 0.1 * tone(i, 9_000.0), 0.3 * tone(i, 1_000.0)])
            .collect();
        let transform = Transform::new(COMPUTER);
        let spectrum = transform.forward(&window).unwrap();
        let open: Vec<f32> = (0..spectrum.len()).map(|i| if i % 2 == 0 { 1.0 } else { 0.0 }).collect();
        let back = transform.inverse(&spectrum, &open).unwrap();
        let inside = 48_000..window.len() - 48_000;
        let off = back[inside.clone()].iter().zip(&window[inside]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off < 1e-3, "{off}");
    }
}
