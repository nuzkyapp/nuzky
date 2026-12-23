//! Whose voice a recording is, as the 192 numbers ZONOS3 Mini speaks with (MECT-B2, trained by its authors): the sound as
//! 80 bands every 10 ms, blocks of small convolutions with a transformer layer each, and one mean over the recording.
//!
//! Every result is time steps × bands × channels, so a time step is always `WIDE` values and each layer one matrix product.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, ensure};
use gemm::Parallelism;
use rayon::prelude::*;
use realfft::RealFftPlanner;

use super::backbone::{VOICE, softmax};
use super::layers::{Layers, gelu, multiply, multiply_rows};
use super::weights::Gguf;
use crate::nets::check_cancel;

pub const RATE: usize = 16_000;
/// The network was trained on no more.
const LONGEST: usize = 60 * RATE;

const WINDOW: usize = 400;
const STEP: usize = 160;
const FFT: usize = 512;
const BANDS: usize = 80;
const FULL_SCALE: f32 = 32_768.0;
const PREEMPHASIS: f32 = 0.97;

const WIDE: usize = 2560;
const HIDDEN: usize = 64;
const HEADS: usize = 4;
const EXPERTS: usize = 4;
const REACH: usize = 113;
/// Time steps of attention computed at once.
const AT_ONCE: usize = 512;
const LEAST_SPREAD: f32 = 1e-7;

struct Block {
    convolutions: usize,
    channels: usize,
    /// It halves the bands, or the time steps for as long as it works.
    halves: Halves,
    /// How many times as many channels its convolutions have.
    wider: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Halves {
    Nothing,
    Bands,
    Time,
}

const fn block(convolutions: usize, channels: usize, halves: Halves, wider: usize) -> Block {
    Block { convolutions, channels, halves, wider }
}

const STAGES: [(Block, usize, Block); 4] = [
    (block(3, 32, Halves::Nothing, 4), 1, block(3, 32, Halves::Nothing, 4)),
    (block(3, 64, Halves::Bands, 2), 3, block(3, 64, Halves::Time, 2)),
    (block(3, 128, Halves::Bands, 2), 4, block(3, 128, Halves::Time, 2)),
    (block(3, 256, Halves::Bands, 1), 2, block(2, 256, Halves::Time, 1)),
];

/// The voice of `sound`, mono at `RATE`, as numbers `Zonos::say` takes.
pub fn voice_of(sound: &[f32], model: &Path, cancel: &AtomicBool) -> Result<[f32; VOICE]> {
    ensure!(sound.len() >= RATE, "The recording is shorter than a second");
    let mut net = Network(Layers(Gguf::open(model, "mect_spk")?));
    let bands = net.bands(&sound[..sound.len().min(LONGEST)])?;
    let mut x = net.convolved(&Grid { values: bands, bands: BANDS, channels: 1 }, "fe.head.conv", 32, (1, 1))?;
    net.shifted(&mut x.values, "fe.head.conv", 32)?;
    net.scaled(&mut x.values, "fe.head.bn", 32)?;
    let shares = net.0.0.values("fe.dense_w")?;
    let mut fused = vec![0.0; x.values.len()];
    for (stage, (first, more, rest)) in STAGES.iter().enumerate() {
        for (i, block) in std::iter::once(first).chain(std::iter::repeat_n(rest, *more)).enumerate() {
            check_cancel(cancel)?;
            x = net.block(x, block, &format!("fe.b{}.{i}", stage + 1))?;
        }
        let shares = &shares[stage * WIDE..][..WIDE];
        fused.par_chunks_exact_mut(WIDE).zip(x.values.par_chunks_exact(WIDE)).for_each(|(sum, row)| {
            sum.iter_mut().zip(row.iter().zip(shares)).for_each(|(sum, (x, share))| *sum += x * share);
        });
    }
    net.pooled(&fused)
}

/// Time steps, each `bands` × `channels` values.
struct Grid {
    values: Vec<f32>,
    bands: usize,
    channels: usize,
}

struct Network(Layers);

impl Network {
    /// How loud each band is every 10 ms, as Kaldi measures it, without the mean of the recording.
    fn bands(&mut self, sound: &[f32]) -> Result<Vec<f32>> {
        let window = self.0.0.values("frontend.window")?;
        let filters = self.0.0.values("frontend.mel_banks")?;
        let transform = RealFftPlanner::<f32>::new().plan_fft_forward(FFT);
        let steps = 1 + (sound.len() - WINDOW) / STEP;
        let mut bands = vec![0.0; steps * BANDS];
        bands.par_chunks_exact_mut(BANDS).enumerate().for_each(|(step, out)| {
            let part = &sound[step * STEP..][..WINDOW];
            let mean = part.iter().sum::<f32>() / WINDOW as f32;
            let at = |i: usize| (part[i] - mean) * FULL_SCALE;
            let mut input = vec![0.0; FFT];
            for i in 0..WINDOW {
                input[i] = (at(i) - PREEMPHASIS * at(i.saturating_sub(1))) * window[i];
            }
            let mut spectrum = transform.make_output_vec();
            transform.process(&mut input, &mut spectrum).expect("the sizes are those of the transform");
            for (out, filter) in out.iter_mut().zip(filters.chunks_exact(spectrum.len())) {
                let power: f32 = filter.iter().zip(&spectrum).map(|(f, x)| f * x.norm_sqr()).sum();
                *out = power.max(f32::EPSILON).ln();
            }
        });
        for band in 0..BANDS {
            let mean = bands.iter().skip(band).step_by(BANDS).sum::<f32>() / steps as f32;
            bands.iter_mut().skip(band).step_by(BANDS).for_each(|x| *x -= mean);
        }
        Ok(bands)
    }

    /// Adds the bias of `name` to every row.
    fn shifted(&mut self, x: &mut [f32], name: &str, channels: usize) -> Result<()> {
        let bias = self.0.0.values(&format!("{name}.bias"))?;
        x.par_chunks_exact_mut(channels).with_min_len(256).for_each(|row| {
            row.iter_mut().zip(&bias).for_each(|(x, b)| *x += b);
        });
        Ok(())
    }

    /// Batch norm, whose means are fixed.
    fn scaled(&mut self, x: &mut [f32], name: &str, channels: usize) -> Result<()> {
        let scale = self.0.0.values(&format!("{name}.scale"))?;
        let shift = self.0.0.values(&format!("{name}.shift"))?;
        x.par_chunks_exact_mut(channels).with_min_len(256).for_each(|row| {
            row.iter_mut().zip(scale.iter().zip(&shift)).for_each(|(x, (scale, shift))| *x = *x * scale + shift);
        });
        Ok(())
    }

    /// A 3 × 3 convolution to `channels`, each of which sees as many channels of `x` as the file has weights for, and
    /// every `apart`th time step and band.
    fn convolved(&mut self, x: &Grid, name: &str, channels: usize, apart: (usize, usize)) -> Result<Grid> {
        let slots: Vec<Vec<f32>> = if self.0.0.has(&format!("{name}.weight")) {
            vec![self.0.0.values(&format!("{name}.weight"))?]
        } else {
            (0..)
                .map(|slot| format!("{name}.w{slot}"))
                .take_while(|slot| self.0.0.has(slot))
                .collect::<Vec<_>>()
                .iter()
                .map(|slot| self.0.0.values(slot))
                .collect::<Result<_>>()?
        };
        ensure!(!slots.is_empty() && x.channels.is_multiple_of(slots.len()), "The voice model lacks {name}");
        // By channel in the file; by tap here, so each is one run over a band.
        let taps: Vec<Vec<f32>> =
            slots.iter().map(|w| (0..9).flat_map(|k| w.iter().skip(k).step_by(9).copied()).collect()).collect();
        let shared = channels * slots.len() / x.channels;
        let row = x.bands * x.channels;
        let steps = x.values.len() / row;
        let bands = x.bands.div_ceil(apart.1);
        let mut out = vec![0.0; steps.div_ceil(apart.0) * bands * channels];
        out.par_chunks_exact_mut(bands * channels).enumerate().for_each_init(
            || vec![0.0; x.bands * channels],
            |seen, (step, out)| {
                for time in 0..3 {
                    let Some(from) = (step * apart.0 + time).checked_sub(1).filter(|from| *from < steps) else {
                        continue;
                    };
                    let from = &x.values[from * row..][..row];
                    for (slot, taps) in taps.iter().enumerate() {
                        for (seen, from) in seen.chunks_exact_mut(channels).zip(from.chunks_exact(x.channels)) {
                            for (i, seen) in seen.iter_mut().enumerate() {
                                *seen = from[i / shared * slots.len() + slot];
                            }
                        }
                        for (band, out) in out.chunks_exact_mut(channels).enumerate() {
                            for near in 0..3 {
                                let Some(from) = (band * apart.1 + near).checked_sub(1).filter(|from| *from < x.bands)
                                else {
                                    continue;
                                };
                                let (seen, taps) = (
                                    &seen[from * channels..][..channels],
                                    &taps[(near * 3 + time) * channels..][..channels],
                                );
                                out.iter_mut().zip(seen.iter().zip(taps)).for_each(|(o, (x, tap))| *o += x * tap);
                            }
                        }
                    }
                }
            },
        );
        Ok(Grid { values: out, bands, channels })
    }

    fn convolutions(&mut self, x: &Grid, channels: usize, apart: (usize, usize), name: &str) -> Result<Grid> {
        let mut y = Grid { values: Vec::new(), bands: 0, channels: 0 };
        for half in 1..=2 {
            let (from, apart) = if half == 1 { (x, apart) } else { (&y, (1, 1)) };
            let mut next = self.convolved(from, &format!("{name}.conv{half}"), channels, apart)?;
            next.values = self.0.linear(&next.values, channels, &format!("{name}.pw{half}"))?;
            self.scaled(&mut next.values, &format!("{name}.bn{half}"), channels)?;
            next.values.par_iter_mut().with_min_len(4096).for_each(|x| *x = x.max(0.0));
            y = next;
        }
        let around = if self.0.0.has(&format!("{name}.sc.weight")) {
            // Its convolution is of single points, so those between the `apart`th ones are left out before.
            let row = x.bands * x.channels;
            let kept: Vec<f32> = x
                .values
                .chunks_exact(row)
                .step_by(apart.0)
                .flat_map(|step| step.chunks_exact(x.channels).step_by(apart.1).flatten().copied())
                .collect();
            let mut around = self.0.product(&kept, x.channels, &format!("{name}.sc.weight"))?;
            self.scaled(&mut around, &format!("{name}.sc.bn"), channels)?;
            around
        } else {
            x.values.clone()
        };
        y.values.iter_mut().zip(around).for_each(|(y, x)| *y += x);
        Ok(y)
    }

    fn block(&mut self, x: Grid, block: &Block, name: &str) -> Result<Grid> {
        let apart = match block.halves {
            Halves::Nothing => (1, 1),
            Halves::Bands => (1, 2),
            Halves::Time => (2, 1),
        };
        let wide = block.channels * block.wider;
        let mut y = self.convolutions(&x, wide, apart, &format!("{name}.cnn.0"))?;
        for i in 1..block.convolutions {
            y = self.convolutions(&y, wide, (1, 1), &format!("{name}.cnn.{i}"))?;
        }
        if block.wider > 1 {
            y.values = self.0.linear(&y.values, wide, &format!("{name}.reduce"))?;
            y.channels = WIDE / y.bands;
            self.scaled(&mut y.values, &format!("{name}.reduce.bn"), y.channels)?;
        }
        ensure!(y.bands * y.channels == WIDE, "The voice model has another shape");
        let mut h = self.0.linear(&y.values, WIDE, &format!("{name}.rproj"))?;
        self.0.normalize(&mut h, HIDDEN, &format!("{name}.rproj.ln"), 1e-6)?;
        let near = self.near(&h, name)?;
        add(&mut h, &near);
        let seen = self.attended(&h, name)?;
        add(&mut h, &seen);
        self.0.normalize(&mut h, HIDDEN, &format!("{name}.ln1"), 1e-6)?;
        let thought = self.experts(&h, name)?;
        add(&mut h, &thought);
        self.0.normalize(&mut h, HIDDEN, &format!("{name}.ln2"), 1e-6)?;
        let h = self.0.linear(&h, HIDDEN, &format!("{name}.eproj"))?;
        add(&mut y.values, &h);
        let mut out = x.values;
        out.par_chunks_exact_mut(WIDE).enumerate().for_each(|(step, out)| {
            add(out, &y.values[step / apart.0 * WIDE..][..WIDE]);
        });
        Ok(Grid { values: out, bands: y.bands, channels: y.channels })
    }

    /// A convolution along the time, which tells each step where it is.
    fn near(&mut self, h: &[f32], name: &str) -> Result<Vec<f32>> {
        let taps = self.0.0.values(&format!("{name}.pos.dw.weight"))?;
        let taps: Vec<f32> = (0..REACH).flat_map(|k| taps.iter().skip(k).step_by(REACH).copied()).collect();
        let steps = h.len() / HIDDEN;
        let mut out = vec![0.0; h.len()];
        out.par_chunks_exact_mut(HIDDEN).enumerate().for_each(|(step, out)| {
            for (k, taps) in taps.as_chunks::<HIDDEN>().0.iter().enumerate() {
                let Some(from) = (step + k).checked_sub(REACH / 2).filter(|from| *from < steps) else { continue };
                out.iter_mut().zip(h[from * HIDDEN..].iter().zip(taps)).for_each(|(o, (x, tap))| *o += x * tap);
            }
        });
        self.shifted(&mut out, &format!("{name}.pos.dw"), HIDDEN)?;
        self.scaled(&mut out, &format!("{name}.pos.bn"), HIDDEN)?;
        out.iter_mut().for_each(|x| *x = gelu(*x));
        self.0.linear(&out, HIDDEN, &format!("{name}.pos.pw"))
    }

    fn attended(&mut self, h: &[f32], name: &str) -> Result<Vec<f32>> {
        const HEAD: usize = HIDDEN / HEADS;
        let mut read = |part| self.0.linear(h, HIDDEN, &format!("{name}.attn.{part}"));
        let (q, k, v) = (read("q")?, read("k")?, read("v")?);
        let steps = h.len() / HIDDEN;
        let of = |all: &[f32], head: usize| -> Vec<f32> {
            all.as_chunks::<HIDDEN>().0.iter().flat_map(|row| row[head * HEAD..][..HEAD].iter().copied()).collect()
        };
        let said: Vec<Vec<f32>> = (0..HEADS)
            .into_par_iter()
            .map(|head| {
                let (q, k, v) = (of(&q, head), of(&k, head), of(&v, head));
                let mut out = vec![0.0; steps * HEAD];
                for (q, out) in q.chunks(AT_ONCE * HEAD).zip(out.chunks_mut(AT_ONCE * HEAD)) {
                    let mut scores = vec![0.0; q.len() / HEAD * steps];
                    multiply(&mut scores, (q, HEAD), (&k, HEAD, steps), Parallelism::None);
                    scores.chunks_exact_mut(steps).for_each(|scores| {
                        scores.iter_mut().for_each(|score| *score /= (HEAD as f32).sqrt());
                        softmax(scores);
                    });
                    multiply_rows(out, (&scores, steps), (&v, HEAD), Parallelism::None);
                }
                out
            })
            .collect();
        let together: Vec<f32> = (0..steps)
            .flat_map(|step| said.iter().flat_map(move |head| head[step * HEAD..][..HEAD].iter().copied()))
            .collect();
        self.0.linear(&together, HIDDEN, &format!("{name}.attn.o"))
    }

    fn experts(&mut self, h: &[f32], name: &str) -> Result<Vec<f32>> {
        let mut gates = self.0.product(h, HIDDEN, &format!("{name}.moe.gate.weight"))?;
        gates.as_chunks_mut::<EXPERTS>().0.iter_mut().for_each(|gates| softmax(gates));
        let said = self.0.product(h, HIDDEN, &format!("{name}.moe.experts.weight"))?;
        let mut out = vec![0.0; h.len()];
        for (out, (said, gates)) in out
            .as_chunks_mut::<HIDDEN>()
            .0
            .iter_mut()
            .zip(said.as_chunks::<{ HIDDEN * EXPERTS }>().0.iter().zip(gates.as_chunks::<EXPERTS>().0.iter()))
        {
            for (said, gate) in said.as_chunks::<HIDDEN>().0.iter().zip(gates) {
                out.iter_mut().zip(said).for_each(|(o, x)| *o += smooth(*x) * gate);
            }
            out.iter_mut().for_each(|x| *x = smooth(*x));
        }
        self.0.linear(&out, HIDDEN, &format!("{name}.ffn_out"))
    }

    /// The mean and the spread of every value over the recording, the telling moments counting more, as the voice.
    fn pooled(&mut self, x: &[f32]) -> Result<[f32; VOICE]> {
        let mut told = self.0.linear(x, WIDE, "pool.l1")?;
        told.iter_mut().for_each(|x| *x = x.tanh());
        let told = self.0.linear(&told, 128, "pool.l2")?;
        let both: Vec<(f32, f32)> = (0..WIDE)
            .into_par_iter()
            .map(|i| {
                let mut shares: Vec<f32> = told.iter().skip(i).step_by(WIDE).copied().collect();
                softmax(&mut shares);
                let sum = |of: fn(f32) -> f32| -> f32 {
                    x.iter().skip(i).step_by(WIDE).zip(&shares).map(|(x, share)| of(*x) * share).sum()
                };
                let mean = sum(|x| x);
                (mean, (sum(|x| x * x) - mean * mean).max(LEAST_SPREAD).sqrt())
            })
            .collect();
        let mut both: Vec<f32> = both.iter().map(|b| b.0).chain(both.iter().map(|b| b.1)).collect();
        self.scaled(&mut both, "bn", 2 * WIDE)?;
        let voice = self.0.product(&both, 2 * WIDE, "linear.weight")?;
        ensure!(voice.iter().all(|v| v.is_finite()), "The recording gave no voice");
        voice.try_into().map_err(|_| anyhow::anyhow!("The voice model has another shape"))
    }
}

fn add(x: &mut [f32], y: &[f32]) {
    x.iter_mut().zip(y).for_each(|(x, y)| *x += y);
}

/// The approximation of GELU by tanh.
fn smooth(x: f32) -> f32 {
    0.5 * x * (1.0 + (0.797_884_6 * (x + 0.044_715 * x * x * x)).tanh())
}
