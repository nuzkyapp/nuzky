//! The language model of ZONOS3 Mini: from a voice and a text to ten streams of sound codes, one frame of 1/15 s after
//! another. Eleven layers, each a memory of what came before (a gated delta net, in two layers attention) and a
//! feed-forward part, in all but the first two of 64 experts. Every part reads a mix of all results before it.

use std::path::Path;

use anyhow::Result;
use rayon::prelude::*;

use super::weights::{Gguf, Weights, add_scaled, dot};

const WIDTH: usize = 1024;
const LAYERS: usize = 11;
pub const STREAMS: usize = 10;
/// The sound codes, then the one that ends the speech and the one of a stream that has not started.
pub const CODES: usize = 4096;
pub const VOCABULARY: usize = CODES + 2;
pub const END: usize = CODES;
pub const NO_CODE: usize = CODES + 1;
/// The text column of a row that holds no text.
pub const NO_TEXT: usize = 8196;
pub const VOICE: usize = 192;
/// How loud, wide and fast the speech is; each has a last row for not saying.
const CONDITIONS: [usize; 3] = [10, 10, 30];

/// The gated delta nets: heads, their width, and the frames their convolution looks back.
const MEMORIES: usize = 4;
const MEMORY: usize = 128;
const INNER: usize = MEMORIES * MEMORY;
const BACK: usize = 3;
/// The attention layers: heads, their width, and how many share keys and values.
const HEADS: usize = 16;
const HEAD: usize = 32;
const SHARED: usize = 4;

const EXPERTS: usize = 64;
const LATENT: usize = 256;
const EXPERT: usize = 1536;

const EPS: f32 = 1e-5;
const SOFT_CAP: f32 = 15.0;

/// The attention head that looks at the word being said: of the four the model's authors name for Czech
/// (web/laci/zonos3_mini_heads_cs.json) the one that is at the right word most often.
const READING_LAYER: usize = 7;
const READING: usize = 12;

pub struct Backbone {
    codes: Vec<Weights>,
    text: Weights,
    voice: Weights,
    voice_bias: Vec<f32>,
    conditions: Vec<Weights>,
    /// One query for every part and one for the output, over the results so far.
    queries: Vec<f32>,
    layers: Vec<Layer>,
    norm: Vec<f32>,
    output: Weights,
}

struct Layer {
    norm: Vec<f32>,
    mixer: Mixer,
    out: Weights,
    forward_norm: Vec<f32>,
    forward: Forward,
}

enum Mixer {
    Memory { into: Weights, look_back: Vec<f32>, norm: Vec<f32>, decay: Vec<f32>, bias: Vec<f32> },
    Attention { q: Weights, k: Weights, v: Weights, gate: Weights, scale: Vec<f32> },
}

enum Forward {
    Dense { up: Weights, gate: Weights, down: Weights },
    Experts(Box<Experts>),
}

struct Experts {
    norm: Vec<f32>,
    router: Weights,
    bias: Vec<f32>,
    into: Weights,
    up: Weights,
    gate: Weights,
    down: Weights,
    out: Weights,
}

/// What a layer remembers of the frames before.
enum Past {
    Memory {
        window: Vec<f32>,
        state: Vec<f32>,
    },
    /// Keys and values, frames after another, for every group of heads.
    Attention {
        keys: Vec<f32>,
        values: Vec<f32>,
    },
}

pub struct State {
    past: Vec<Past>,
    rows: usize,
}

/// A row of input.
pub enum Row<'a> {
    Voice(&'a [f32; VOICE]),
    /// The condition of this number, not said.
    Condition(usize),
    Text(usize),
    Sound([usize; STREAMS]),
}

impl Backbone {
    pub fn load(path: &Path) -> Result<Self> {
        let mut file = Gguf::open(path, "zonos3")?;
        let layers = (0..LAYERS).map(|i| Layer::load(&mut file, i)).collect::<Result<_>>()?;
        Ok(Self {
            codes: (0..STREAMS).map(|i| file.weights(&format!("audio_embd.{i}.weight"))).collect::<Result<_>>()?,
            text: file.weights("text_embd.weight")?,
            voice: file.weights("speaker_proj.weight")?,
            voice_bias: file.values("speaker_proj.bias")?,
            conditions: (0..CONDITIONS.len())
                .map(|i| file.weights(&format!("cond_embd.{i}.weight")))
                .collect::<Result<_>>()?,
            queries: file.values("attnres_q.weight")?,
            layers,
            norm: file.values("output_norm.weight")?,
            output: file.weights("output.weight")?.expanded(),
        })
    }

    pub fn start(&self) -> State {
        let past = self.layers.iter().map(|layer| match layer.mixer {
            Mixer::Memory { .. } => {
                Past::Memory { window: vec![0.0; BACK * 3 * INNER], state: vec![0.0; MEMORIES * MEMORY * MEMORY] }
            }
            Mixer::Attention { .. } => Past::Attention { keys: Vec::new(), values: Vec::new() },
        });
        State { past: past.collect(), rows: 0 }
    }

    /// Takes in one row and answers what the model makes of it, for `next`. `reading` gets how much the row looks at
    /// each of the rows from its first number on, as many as it has room for.
    pub fn step(&self, state: &mut State, row: &Row, mut reading: Option<(usize, &mut [f32])>) -> Vec<f32> {
        let mut x = self.embed(row);
        rms_norm(&mut x, EPS);
        let mut results: Vec<Vec<f32>> = Vec::with_capacity(2 * LAYERS + 1);
        let mut scores: Vec<Vec<f32>> = Vec::with_capacity(2 * LAYERS + 1);
        // The mix of all results so far that query `part` asks for, after `x` joins them.
        let mut mix = |x: Vec<f32>, part: usize| -> Vec<f32> {
            let mut normal = x.clone();
            rms_norm(&mut normal, EPS);
            scores.push(self.queries.as_chunks::<WIDTH>().0.iter().map(|query| dot(query, &normal)).collect());
            results.push(x);
            let mut shares: Vec<f32> = scores.iter().map(|s| s[part]).collect();
            softmax(&mut shares);
            let mut mixed = vec![0.0; WIDTH];
            results.iter().zip(&shares).for_each(|(result, share)| add_scaled(&mut mixed, result, *share));
            mixed
        };
        for (i, (layer, past)) in self.layers.iter().zip(&mut state.past).enumerate() {
            let mut input = mix(x, 2 * i);
            weighted_norm(&mut input, &layer.norm, EPS);
            let read = if i == READING_LAYER { reading.take() } else { None };
            let mixed = layer.remember(&input, past, state.rows, read);
            let mut input = mix(mixed, 2 * i + 1);
            weighted_norm(&mut input, &layer.forward_norm, EPS);
            x = layer.forward.run(&input);
        }
        state.rows += 1;
        mix(x, 2 * LAYERS)
    }

    /// How likely each code comes next in every stream, `VOCABULARY` values a stream.
    pub fn next(&self, mut x: Vec<f32>) -> Vec<f32> {
        weighted_norm(&mut x, &self.norm, EPS);
        let mut scores = self.output.product(&x);
        scores.iter_mut().for_each(|s| *s = (*s / SOFT_CAP).tanh() * SOFT_CAP);
        scores
    }

    fn embed(&self, row: &Row) -> Vec<f32> {
        let mut x = vec![0.0; WIDTH];
        match row {
            Row::Voice(voice) => {
                self.voice.times(0, *voice, &mut x);
                x.iter_mut().zip(&self.voice_bias).for_each(|(x, bias)| *x += bias);
            }
            Row::Condition(number) => self.conditions[*number].read(CONDITIONS[*number], &mut x),
            Row::Text(_) | Row::Sound(_) => {
                let mut one = vec![0.0; WIDTH];
                let (codes, text) = match row {
                    Row::Sound(codes) => (*codes, NO_TEXT),
                    Row::Text(text) => ([NO_CODE; STREAMS], *text),
                    _ => unreachable!(),
                };
                for (table, code) in self.codes.iter().zip(codes) {
                    table.read(code, &mut one);
                    add_scaled(&mut x, &one, 1.0);
                }
                self.text.read(text, &mut one);
                add_scaled(&mut x, &one, 1.0);
            }
        }
        x
    }
}

impl Layer {
    fn load(file: &mut Gguf, i: usize) -> Result<Self> {
        let name = |part: &str| format!("blk.{i}.{part}");
        let mixer = if i == 3 || i == READING_LAYER {
            Mixer::Attention {
                q: file.weights(&name("attn_q.weight"))?,
                k: file.weights(&name("attn_k.weight"))?,
                v: file.weights(&name("attn_v.weight"))?,
                gate: file.weights(&name("attn_gate.weight"))?,
                scale: file.values(&name("attn_temp"))?,
            }
        } else {
            Mixer::Memory {
                into: file.weights(&name("gdn_in.weight"))?,
                look_back: file.values(&name("gdn_conv.weight"))?,
                norm: file.values(&name("gdn_norm.weight"))?,
                decay: file.values(&name("gdn_A_log"))?.into_iter().map(f32::exp).collect(),
                bias: file.values(&name("gdn_dt_bias"))?,
            }
        };
        let forward = if i == 0 {
            Forward::Dense {
                up: file.weights(&name("ffn_up.weight"))?.expanded(),
                gate: file.weights(&name("ffn_gate.weight"))?.expanded(),
                down: file.weights(&name("ffn_down.weight"))?.expanded(),
            }
        } else {
            Forward::Experts(Box::new(Experts {
                norm: file.values(&name("router_norm.weight"))?,
                router: file.weights(&name("router.weight"))?.expanded(),
                bias: file.values(&name("router_bias"))?,
                into: file.weights(&name("ffn_latent_down.weight"))?.expanded(),
                up: file.weights(&name("ffn_up_exps.weight"))?,
                gate: file.weights(&name("ffn_gate_exps.weight"))?,
                down: file.weights(&name("ffn_down_exps.weight"))?,
                out: file.weights(&name("ffn_latent_up.weight"))?.expanded(),
            }))
        };
        Ok(Self {
            norm: file.values(&name("attn_norm.weight"))?,
            mixer,
            out: file.weights(&name("attn_output.weight"))?,
            forward_norm: file.values(&name("ffn_norm.weight"))?,
            forward,
        })
    }

    fn remember(&self, x: &[f32], past: &mut Past, row: usize, reading: Option<(usize, &mut [f32])>) -> Vec<f32> {
        let mixed = match (&self.mixer, past) {
            (Mixer::Memory { into, look_back, norm, decay, bias }, Past::Memory { window, state }) => {
                let read = into.product(x);
                let (streams, rest) = read.split_at(3 * INNER);
                let (z, rest) = rest.split_at(INNER);
                let (fade, learn) = rest.split_at(MEMORIES);
                window.extend_from_slice(streams);
                let mut seen: Vec<f32> = look_back
                    .as_chunks::<{ BACK + 1 }>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(channel, taps)| {
                        silu(taps.iter().enumerate().map(|(t, tap)| tap * window[t * 3 * INNER + channel]).sum())
                    })
                    .collect();
                window.drain(..3 * INNER);
                let (q, rest) = seen.split_at_mut(INNER);
                let (k, v) = rest.split_at_mut(INNER);
                let mut out = vec![0.0; INNER];
                let heads = state.par_chunks_exact_mut(MEMORY * MEMORY).zip(out.par_chunks_exact_mut(MEMORY));
                let inputs =
                    q.par_chunks_exact_mut(MEMORY).zip(k.par_chunks_exact_mut(MEMORY)).zip(v.par_chunks_exact(MEMORY));
                heads.zip(inputs).enumerate().for_each(|(head, ((state, out), ((q, k), v)))| {
                    unit(q);
                    unit(k);
                    let keep = (-softplus(fade[head] + bias[head]) * decay[head]).exp();
                    let learn = sigmoid(learn[head]);
                    recall(state, q, k, v, keep, learn, out);
                    weighted_norm(out, norm, EPS);
                    out.iter_mut().zip(&z[head * MEMORY..]).for_each(|(o, z)| *o *= silu(*z));
                });
                out
            }
            (Mixer::Attention { q, k, v, gate, scale }, Past::Attention { keys, values }) => {
                let (mut q, mut k, v) = (q.product(x), k.product(x), v.product(x));
                for (q, scale) in q.as_chunks_mut::<HEAD>().0.iter_mut().zip(scale) {
                    rms_norm(q, 1e-6);
                    q.iter_mut().for_each(|q| *q *= scale);
                    turn(q, row);
                }
                for k in k.as_chunks_mut::<HEAD>().0 {
                    rms_norm(k, 1e-6);
                    turn(k, row);
                }
                keys.extend(k);
                values.extend(v);
                let step = HEAD * HEADS / SHARED;
                let sees = |head: usize, from: usize| {
                    let q = &q[head * HEAD..][..HEAD];
                    let keys = keys[from * step + head / SHARED * HEAD..].chunks(step);
                    keys.map(|k| dot(q, &k[..HEAD]) / (HEAD as f32).sqrt()).collect::<Vec<f32>>()
                };
                if let Some((from, reading)) = reading {
                    let mut seen = sees(READING, from);
                    seen.truncate(reading.len());
                    softmax(&mut seen);
                    reading.copy_from_slice(&seen);
                }
                let open = gate.product(x);
                let mut out = vec![0.0; HEADS * HEAD];
                out.par_chunks_exact_mut(HEAD).enumerate().for_each(|(head, out)| {
                    let mut seen = sees(head, 0);
                    softmax(&mut seen);
                    let values = values[head / SHARED * HEAD..].chunks(step);
                    values.zip(&seen).for_each(|(v, share)| add_scaled(out, &v[..HEAD], *share));
                    out.iter_mut().for_each(|o| *o *= sigmoid(open[head]));
                });
                out
            }
            _ => unreachable!("a layer keeps its own kind of past"),
        };
        self.out.product(&mixed)
    }
}

impl Forward {
    fn run(&self, x: &[f32]) -> Vec<f32> {
        match self {
            Self::Dense { up, gate, down } => {
                let mut y = up.product(x);
                y.iter_mut().zip(gate.product(x)).for_each(|(y, gate)| *y *= silu(gate));
                down.product(&y)
            }
            Self::Experts(experts) => {
                let Experts { norm, router, bias, into, up, gate, down, out } = &**experts;
                let mut normal = x.to_vec();
                weighted_norm(&mut normal, norm, EPS);
                let scores = router.product(&normal);
                // The two experts are chosen with a balance for how often each is used, but weighed without it.
                let better = |a: &usize, b: &usize| (scores[*b] - bias[*b]).total_cmp(&(scores[*a] - bias[*a]));
                let mut order: Vec<usize> = (0..EXPERTS).collect();
                order.select_nth_unstable_by(1, better);
                let chosen = [order[0], order[1]];
                let mut shares = chosen.map(|expert| scores[expert]);
                softmax(&mut shares);
                let latent = into.product(x);
                let mut sum = vec![0.0; LATENT];
                for (expert, share) in chosen.into_iter().zip(shares) {
                    let (mut y, mut open, mut said) = (vec![0.0; EXPERT], vec![0.0; EXPERT], vec![0.0; LATENT]);
                    up.times(expert * EXPERT, &latent, &mut y);
                    gate.times(expert * EXPERT, &latent, &mut open);
                    y.iter_mut().zip(open).for_each(|(y, gate)| *y *= silu(gate));
                    down.times(expert * LATENT, &y, &mut said);
                    add_scaled(&mut sum, &said, share);
                }
                out.product(&sum)
            }
        }
    }
}

/// One step of a delta net: the memory fades, learns that `k` means `v` as far as it did not know it, and says what
/// `q` means.
fn recall(state: &mut [f32], q: &[f32], k: &[f32], v: &[f32], keep: f32, learn: f32, out: &mut [f32]) {
    for ((row, v), out) in state.as_chunks_mut::<MEMORY>().0.iter_mut().zip(v).zip(out) {
        row.iter_mut().for_each(|s| *s *= keep);
        let missing = (v - dot(row, k)) * learn;
        add_scaled(row, k, missing);
        *out = dot(row, q) / (MEMORY as f32).sqrt();
    }
}

/// Turns pairs of `x` by angles that grow with its place (rotary position embedding).
pub fn turn(x: &mut [f32], place: usize) {
    let width = x.len();
    for (i, pair) in x.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let (sin, cos) = (place as f32 * 10_000f32.powf(-2.0 * i as f32 / width as f32)).sin_cos();
        *pair = [pair[0] * cos - pair[1] * sin, pair[0] * sin + pair[1] * cos];
    }
}

fn rms_norm(x: &mut [f32], eps: f32) {
    let scale = 1.0 / (dot(x, x) / x.len() as f32 + eps).sqrt();
    x.iter_mut().for_each(|x| *x *= scale);
}

fn weighted_norm(x: &mut [f32], weight: &[f32], eps: f32) {
    rms_norm(x, eps);
    x.iter_mut().zip(weight).for_each(|(x, w)| *x *= w);
}

fn unit(x: &mut [f32]) {
    let scale = 1.0 / (dot(x, x) + 1e-6).sqrt();
    x.iter_mut().for_each(|x| *x *= scale);
}

pub fn softmax(x: &mut [f32]) {
    let most = x.iter().fold(f32::NEG_INFINITY, |a, b| a.max(*b));
    x.iter_mut().for_each(|x| *x = (*x - most).exp());
    let sum: f32 = x.iter().sum();
    x.iter_mut().for_each(|x| *x /= sum);
}

fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x).exp())
}

fn silu(x: f32) -> f32 {
    x * sigmoid(x)
}

fn softplus(x: f32) -> f32 {
    x.max(0.0) + (-x.abs()).exp().ln_1p()
}
