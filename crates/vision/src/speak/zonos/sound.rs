//! The sound decoder of ZONOS3 Mini: from ten codes for every 1/15 s to sound at 44.1 kHz. Five pairs of transformer
//! layers, each but the last followed by twice as many frames, then convolutions that end in two spectra of different
//! sharpness, whose sounds are mixed.
//!
//! Every result is frames × channels, one frame after another, so each layer is one matrix product.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, ensure};
use gemm::Parallelism;
use rayon::prelude::*;
use realfft::RealFftPlanner;
use realfft::num_complex::Complex;

use super::backbone::{STREAMS, softmax, turn};
use super::weights::Gguf;
use crate::nets::check_cancel;

pub const RATE: usize = 44_100;
/// Samples of a frame of codes.
pub const HOP: usize = 2940;

const LATENT: usize = 1024;
/// Channels between the semantic layers, and of all stages but the first.
const SEMANTIC: usize = 768;
const STAGES: [Stage; 5] = [
    Stage { width: 1280, heads: 20, sees: 150, doubles: true },
    Stage { width: 768, heads: 12, sees: 300, doubles: true },
    Stage { width: 768, heads: 12, sees: 480, doubles: true },
    Stage { width: 768, heads: 12, sees: 480, doubles: true },
    Stage { width: 768, heads: 12, sees: 480, doubles: false },
];
/// Frames of attention computed at once.
const AT_ONCE: usize = 256;
/// The taps of the depthwise convolutions, all but the last on earlier frames.
const TAPS: usize = 7;

/// The spectra: their sizes, how far their frames are apart at 44160 Hz, and the loudest a bin gets.
const SPECTRA: [usize; 2] = [736, 2208];
const APART: usize = 184;
const LOUDEST: f32 = 4.605_170_2;
const MIX_TAPS: usize = 127;
/// 736 samples at 44160 Hz become 735 at 44.1 kHz, each from its own filter that reaches 17 samples further.
const FROM: usize = 736;
const TO: usize = 735;
const REACH: usize = 17;

struct Stage {
    width: usize,
    heads: usize,
    /// How many frames, its own included, a frame sees.
    sees: usize,
    doubles: bool,
}

pub struct Decoder(Gguf);

impl Decoder {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self(Gguf::open(path, "mossdual_istft")?))
    }

    /// The sound of `frames`, `HOP` samples each. The weights are read one layer at a time, so it needs little memory
    /// beside the sound's own.
    pub fn sound(
        &mut self,
        frames: &[[usize; STREAMS]],
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Vec<f32>> {
        ensure!(!frames.is_empty(), "The voice said nothing");
        let mut x = self.looked_up("sem.table", "sem.bias", frames, 0)?;
        for block in 0..4 {
            self.convolve(&mut x, &format!("sem_head.{block}"))?;
        }
        x = self.linear(&x, SEMANTIC, "sem_head.out")?;
        for stream in 1..STREAMS {
            let part = self.looked_up(&format!("res.{}.table", stream - 1), "", frames, stream)?;
            x.iter_mut().zip(part).for_each(|(x, part)| *x += part);
        }
        let bias = self.0.values("res.bias")?;
        x.as_chunks_mut::<LATENT>().0.iter_mut().for_each(|row| row.iter_mut().zip(&bias).for_each(|(x, b)| *x += b));

        let mut channels = LATENT;
        // The later stages have more frames and take most of the time.
        let work: f32 = (0..STAGES.len()).map(|i| (1 << i) as f32).sum::<f32>() + 32.0;
        let mut done = 0.0;
        for (i, stage) in STAGES.iter().enumerate() {
            x = self.product(&x, channels, &format!("stage.{i}.in.weight"))?;
            for layer in 0..2 {
                check_cancel(cancel)?;
                self.attend(&mut x, stage, &format!("stage.{i}.l{layer}"))?;
                done += 0.5 * (1 << i) as f32 / work;
                progress(done);
            }
            channels = stage.width;
            if stage.doubles {
                x = self.product(&x, stage.width, &format!("stage.{i}.out.weight"))?;
                channels = x.len() / (frames.len() << i) / 2;
                x = doubled(&x, channels);
            }
        }
        for block in 0..8 {
            check_cancel(cancel)?;
            self.convolve(&mut x, &format!("head.{block}"))?;
            done += 4.0 / work;
            progress(done);
        }
        self.normalize(&mut x, SEMANTIC, "head.norm", 1e-6)?;

        let mixer = self.0.values("head.mixer.weight")?;
        let length = x.len() / SEMANTIC * APART;
        let mut mixed = vec![0f32; length];
        for (i, size) in SPECTRA.into_iter().enumerate() {
            let spectrum = self.linear(&x, SEMANTIC, &format!("head.out.{i}"))?;
            let window = self.0.values(&format!("head.window.{i}"))?;
            let sound = from_spectrum(&spectrum, size, &window, length);
            let taps = &mixer[i * MIX_TAPS..][..MIX_TAPS];
            mixed.par_iter_mut().enumerate().for_each(|(at, out)| {
                for (k, tap) in taps.iter().enumerate() {
                    if let Some(sample) = (at + k).checked_sub(MIX_TAPS / 2).and_then(|at| sound.get(at)) {
                        *out += tap * sample;
                    }
                }
            });
        }
        let filters = self.0.values("resample.kernel")?;
        Ok(resampled(&mixed, &filters))
    }

    /// Row `frame[stream]` of `table` for every frame, plus `bias` when it names one.
    fn looked_up(&mut self, table: &str, bias: &str, frames: &[[usize; STREAMS]], stream: usize) -> Result<Vec<f32>> {
        let table = self.0.weights(table)?;
        let bias = if bias.is_empty() { None } else { Some(self.0.values(bias)?) };
        let mut x = vec![0.0; frames.len() * table.cols];
        for (row, frame) in x.chunks_exact_mut(table.cols).zip(frames) {
            table.read(frame[stream], row);
            if let Some(bias) = &bias {
                row.iter_mut().zip(bias).for_each(|(x, b)| *x += b);
            }
        }
        Ok(x)
    }

    /// `x`, rows of `inputs`, times the weights `name`.
    fn product(&mut self, x: &[f32], inputs: usize, name: &str) -> Result<Vec<f32>> {
        let weights = self.0.values(name)?;
        let outputs = weights.len() / inputs;
        let mut out = vec![0.0; x.len() / inputs * outputs];
        multiply(&mut out, (x, inputs), (&weights, inputs, outputs), Parallelism::Rayon(0));
        Ok(out)
    }

    fn linear(&mut self, x: &[f32], inputs: usize, name: &str) -> Result<Vec<f32>> {
        let mut out = self.product(x, inputs, &format!("{name}.weight"))?;
        let bias = self.0.values(&format!("{name}.bias"))?;
        out.par_chunks_exact_mut(bias.len()).for_each(|row| row.iter_mut().zip(&bias).for_each(|(x, b)| *x += b));
        Ok(out)
    }

    /// Layer norm.
    fn normalize(&mut self, x: &mut [f32], channels: usize, name: &str, eps: f32) -> Result<()> {
        let weight = self.0.values(&format!("{name}.weight"))?;
        let bias = self.0.values(&format!("{name}.bias"))?;
        x.par_chunks_exact_mut(channels).for_each(|row| {
            let mean = row.iter().sum::<f32>() / channels as f32;
            let spread = row.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / channels as f32;
            let scale = 1.0 / (spread + eps).sqrt();
            row.iter_mut().zip(weight.iter().zip(&bias)).for_each(|(x, (w, b))| *x = (*x - mean) * scale * w + b);
        });
        Ok(())
    }

    /// A ConvNeXt block that looks only back.
    fn convolve(&mut self, x: &mut [f32], name: &str) -> Result<()> {
        let taps = self.0.values(&format!("{name}.dw.weight"))?;
        // By channel in the file; by tap here, so each is one run over a frame.
        let taps: Vec<f32> = (0..TAPS).flat_map(|k| taps.iter().skip(k).step_by(TAPS).copied()).collect();
        let bias = self.0.values(&format!("{name}.dw.bias"))?;
        let mut y = vec![0.0; x.len()];
        y.par_chunks_exact_mut(SEMANTIC).enumerate().for_each(|(frame, out)| {
            out.copy_from_slice(&bias);
            for (k, taps) in taps.as_chunks::<SEMANTIC>().0.iter().enumerate() {
                let Some(from) = (frame + k).checked_sub(TAPS - 1) else { continue };
                let row = &x[from * SEMANTIC..][..SEMANTIC];
                out.iter_mut().zip(row.iter().zip(taps)).for_each(|(o, (x, tap))| *o += x * tap);
            }
        });
        self.normalize(&mut y, SEMANTIC, &format!("{name}.norm"), 1e-6)?;
        y = self.linear(&y, SEMANTIC, &format!("{name}.pw1"))?;
        y.par_iter_mut().with_min_len(4096).for_each(|x| *x = gelu(*x));
        y = self.linear(&y, 2048, &format!("{name}.pw2"))?;
        x.iter_mut().zip(y).for_each(|(x, y)| *x += y);
        Ok(())
    }

    /// A transformer layer whose frames see the last `sees` ones.
    fn attend(&mut self, x: &mut [f32], stage: &Stage, name: &str) -> Result<()> {
        let Stage { width, heads, sees, .. } = *stage;
        let (frames, head) = (x.len() / width, width / heads);
        let mut y = x.to_vec();
        self.normalize(&mut y, width, &format!("{name}.norm1"), 1e-5)?;
        let read = self.product(&y, width, &format!("{name}.qkv.weight"))?;
        // Queries, keys and values of one head, frames after another.
        let part = |which: usize, of: usize, turns: bool| {
            let mut out = vec![0.0; frames * head];
            for (frame, out) in out.chunks_exact_mut(head).enumerate() {
                out.copy_from_slice(&read[frame * 3 * width + which * width + of * head..][..head]);
                if turns {
                    turn(out, frame);
                }
            }
            out
        };
        let said: Vec<Vec<f32>> = (0..heads)
            .into_par_iter()
            .map(|of| {
                let (q, k, v) = (part(0, of, true), part(1, of, true), part(2, of, false));
                let mut out = vec![0.0; frames * head];
                for from in (0..frames).step_by(AT_ONCE) {
                    let to = (from + AT_ONCE).min(frames);
                    let first = (from + 1).saturating_sub(sees);
                    let keys = to - first;
                    let mut scores = vec![0.0; (to - from) * keys];
                    let (q, k) = (&q[from * head..to * head], &k[first * head..to * head]);
                    multiply(&mut scores, (q, head), (k, head, keys), Parallelism::None);
                    for (i, scores) in scores.chunks_exact_mut(keys).enumerate() {
                        let frame = from + i;
                        for (j, score) in scores.iter_mut().enumerate() {
                            let key = first + j;
                            let seen = key <= frame && frame - key < sees;
                            *score = if seen { *score / (head as f32).sqrt() } else { f32::NEG_INFINITY };
                        }
                        softmax(scores);
                    }
                    let out = &mut out[from * head..to * head];
                    multiply_rows(out, (&scores, keys), (&v[first * head..to * head], head), Parallelism::None);
                }
                out
            })
            .collect();
        let mut together = vec![0.0; frames * width];
        together.par_chunks_exact_mut(width).enumerate().for_each(|(frame, row)| {
            for (row, said) in row.chunks_exact_mut(head).zip(&said) {
                row.copy_from_slice(&said[frame * head..][..head]);
            }
        });
        let y = self.product(&together, width, &format!("{name}.wo.weight"))?;
        self.add(x, &y, &format!("{name}.attn_scale"))?;
        let mut y = x.to_vec();
        self.normalize(&mut y, width, &format!("{name}.norm2"), 1e-5)?;
        y = self.product(&y, width, &format!("{name}.ffn1.weight"))?;
        y.par_iter_mut().with_min_len(4096).for_each(|x| *x = gelu(*x));
        y = self.product(&y, 4 * width, &format!("{name}.ffn2.weight"))?;
        self.add(x, &y, &format!("{name}.ffn_scale"))
    }

    fn add(&mut self, x: &mut [f32], y: &[f32], scale: &str) -> Result<()> {
        let scale = self.0.values(scale)?;
        for (x, y) in x.chunks_exact_mut(scale.len()).zip(y.chunks_exact(scale.len())) {
            x.iter_mut().zip(y.iter().zip(&scale)).for_each(|(x, (y, scale))| *x += y * scale);
        }
        Ok(())
    }
}

/// Every frame as two, whose values took turns in it.
fn doubled(x: &[f32], channels: usize) -> Vec<f32> {
    let mut out = vec![0.0; x.len()];
    out.chunks_exact_mut(2 * channels).zip(x.chunks_exact(2 * channels)).for_each(|(out, x)| {
        let (first, second) = out.split_at_mut(channels);
        for (pair, (a, b)) in x.as_chunks::<2>().0.iter().zip(first.iter_mut().zip(second)) {
            (*a, *b) = (pair[0], pair[1]);
        }
    });
    out
}

/// `out` = `x` × the transpose of `weights`, which are `outputs` rows of `inputs`.
fn multiply(out: &mut [f32], x: (&[f32], usize), weights: (&[f32], usize, usize), cores: Parallelism) {
    let ((x, cols), (w, inputs, outputs)) = (x, weights);
    assert!(cols == inputs && w.len() == inputs * outputs && out.len() == x.len() / cols * outputs);
    product(out, (x, cols), (w, outputs), true, cores);
}

/// `out` = `x` × `y`, whose rows have `width` values.
fn multiply_rows(out: &mut [f32], x: (&[f32], usize), y: (&[f32], usize), cores: Parallelism) {
    let ((x, cols), (y, width)) = (x, y);
    assert!(y.len() == cols * width && out.len() == x.len() / cols * width);
    product(out, (x, cols), (y, width), false, cores);
}

/// `out` = `x` × `y`, whose `width` columns lie one after another when it is `turned`, else its rows do.
fn product(out: &mut [f32], (x, cols): (&[f32], usize), (y, width): (&[f32], usize), turned: bool, cores: Parallelism) {
    let rows = x.len() / cols;
    // SAFETY: the callers checked that `x` is rows × cols, `y` cols × width and `out` rows × width, and nothing else
    // refers to `out`.
    #[cfg(not(target_vendor = "apple"))]
    unsafe {
        let (across, down) = if turned { (cols as isize, 1) } else { (1, width as isize) };
        gemm::gemm(
            rows,
            width,
            cols,
            out.as_mut_ptr(),
            1,
            width as isize,
            false,
            x.as_ptr(),
            1,
            cols as isize,
            y.as_ptr(),
            across,
            down,
            0.0,
            1.0,
            false,
            false,
            false,
            cores,
        );
    }
    // Apple's own library is several times as fast there, as only it reaches the matrix unit of the processor. It takes
    // the cores it needs itself.
    #[cfg(target_vendor = "apple")]
    {
        let _ = cores;
        const ROW_AFTER_ROW: i32 = 101;
        const AS_IT_IS: i32 = 111;
        const TURNED: i32 = 112;
        let (turn, step) = if turned { (TURNED, cols) } else { (AS_IT_IS, width) };
        let [rows, cols, width, step] = [rows, cols, width, step].map(|n| n as i32);
        // SAFETY: as above.
        unsafe {
            cblas_sgemm(
                ROW_AFTER_ROW,
                AS_IT_IS,
                turn,
                rows,
                width,
                cols,
                1.0,
                x.as_ptr(),
                cols,
                y.as_ptr(),
                step,
                0.0,
                out.as_mut_ptr(),
                width,
            );
        }
    }
}

#[cfg(target_vendor = "apple")]
#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn cblas_sgemm(
        order: i32,
        turn_a: i32,
        turn_b: i32,
        rows: i32,
        width: i32,
        cols: i32,
        alpha: f32,
        a: *const f32,
        step_a: i32,
        b: *const f32,
        step_b: i32,
        beta: f32,
        c: *mut f32,
        step_c: i32,
    );
}

/// The sound of a spectrum: for every frame the loudness of its bins, then their phases.
fn from_spectrum(spectrum: &[f32], size: usize, window: &[f32], length: usize) -> Vec<f32> {
    let bins = size / 2 + 1;
    let transform = RealFftPlanner::<f32>::new().plan_fft_inverse(size);
    let parts: Vec<Vec<f32>> = spectrum
        .par_chunks_exact(2 * bins)
        .map(|frame| {
            let (loud, phase) = frame.split_at(bins);
            let mut values: Vec<Complex<f32>> =
                loud.iter().zip(phase).map(|(l, p)| Complex::from_polar(l.min(LOUDEST).exp(), *p)).collect();
            (values[0].im, values[bins - 1].im) = (0.0, 0.0);
            let mut part = vec![0.0; size];
            transform.process(&mut values, &mut part).expect("the sizes are those of the transform");
            part
        })
        .collect();
    let mut sound = vec![0f32; length + size];
    let mut weight = vec![0f32; length + size];
    for (i, part) in parts.iter().enumerate() {
        for (j, (sample, window)) in part.iter().zip(window).enumerate() {
            sound[i * APART + j] += sample / size as f32 * window;
            weight[i * APART + j] += window * window;
        }
    }
    // The first half window lies before the sound.
    sound
        .iter()
        .zip(weight)
        .skip(size / 2)
        .take(length)
        .map(|(sample, w)| if w > 0.0 { sample / w } else { 0.0 })
        .collect()
}

fn resampled(x: &[f32], filters: &[f32]) -> Vec<f32> {
    let length = (x.len() * TO).div_ceil(FROM);
    (0..length)
        .into_par_iter()
        .with_min_len(1024)
        .map(|at| {
            let filter = &filters[at % TO * (FROM + 2 * REACH)..][..FROM + 2 * REACH];
            let from = at / TO * FROM;
            let sample = |k: usize| (from + k).checked_sub(REACH).and_then(|at| x.get(at)).copied().unwrap_or(0.0);
            filter.iter().enumerate().map(|(k, tap)| tap * sample(k)).sum()
        })
        .collect()
}

/// x/2 · (1 + erf(x/√2)), the error function after Abramowitz and Stegun 7.1.26.
fn gelu(x: f32) -> f32 {
    let z = x * std::f32::consts::FRAC_1_SQRT_2;
    let u = 1.0 / (1.0 + 0.327_591_1 * z.abs());
    let sum = ((((1.061_405_4 * u - 1.453_152) * u + 1.421_413_7) * u - 0.284_496_74) * u + 0.254_829_6) * u;
    let erf = (1.0 - sum * (-z * z).exp()).copysign(z);
    0.5 * x * (1.0 + erf)
}
