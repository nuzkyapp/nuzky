//! Supertonic 3 by Supertone, on ONNX Runtime: how long the text takes, the text as vectors, sound codes made from noise
//! in a few steps, and the sound. The networks answer no times of words, but the one that makes the codes looks at the
//! letters it is saying, so its file is read with what three of its heads look at as further answers.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use ort::session::Session;
use ort::value::TensorRef;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use super::chance::Chance;
use super::follow::{self, Reading};
use super::letters::Said;
use crate::nets::{cancellable, check_cancel, ort_error};

pub const RATE: u32 = 44_100;
/// Samples of a frame of codes, and the codes in it.
const HOP: usize = 3072;
const CODES: usize = 144;
/// The authors' settings for their own app.
const STEPS: usize = 8;
const SPEED: f32 = 1.05;
/// Where the codes network keeps what it looks at, and the head there that follows the letters.
const HEADS: [(&str, usize); 3] = [
    ("/vector_estimator/vector_field/main_blocks.9/attn/Softmax_output_0", 6),
    ("/vector_estimator/vector_field/main_blocks.15/attn/Softmax_output_0", 5),
    ("/vector_estimator/vector_field/main_blocks.21/attn/Softmax_output_0", 7),
];
/// How much a frame looks past the text when it looks at none of its letters.
const PAST: f32 = 0.02;

pub struct Supertonic {
    length: Session,
    text: Session,
    codes: Session,
    sound: Session,
    /// The number of each letter by its code point, none for those it does not know.
    letters: Vec<Option<i64>>,
    style: Style,
}

/// The files of the networks, the letters and the voice.
pub struct Files<'a> {
    pub length: &'a Path,
    pub text: &'a Path,
    pub codes: &'a Path,
    pub sound: &'a Path,
    pub letters: &'a Path,
    pub style: &'a Path,
}

struct Style {
    speech: Vec<f32>,
    length: Vec<f32>,
}

const SPEECH_STYLE: [usize; 3] = [1, 50, 256];
const LENGTH_STYLE: [usize; 3] = [1, 8, 16];

impl Supertonic {
    pub fn load(files: &Files) -> Result<Self> {
        let json = |path: &Path| -> Result<Value> {
            let bytes = std::fs::read(path).with_context(|| format!("Reading {}", path.display()))?;
            serde_json::from_slice(&bytes).with_context(|| format!("{} is damaged", path.display()))
        };
        let letters = json(files.letters)?;
        let letters = letters.as_array().context("The voice's letters are damaged")?;
        let style = json(files.style)?;
        let part = |name: &str, shape: [usize; 3]| -> Result<Vec<f32>> {
            let mut values = Vec::new();
            flatten(&style[name]["data"], &mut values);
            ensure!(values.len() == shape.iter().product::<usize>(), "The voice's style is damaged");
            Ok(values)
        };
        let mut codes = std::fs::read(files.codes).with_context(|| format!("Reading {}", files.codes.display()))?;
        codes.extend(answers(HEADS.map(|(name, _)| name)));
        Ok(Self {
            length: crate::nets::session(files.length, 0)?,
            text: crate::nets::session(files.text, 0)?,
            codes: crate::nets::session_of(&codes)?,
            sound: crate::nets::session(files.sound, 0)?,
            letters: letters.iter().map(|n| n.as_i64().filter(|n| *n >= 0)).collect(),
            style: Style { speech: part("style_ttl", SPEECH_STYLE)?, length: part("style_dp", LENGTH_STYLE)? },
        })
    }

    /// The sound of `said`, and where each of its spoken words is in it.
    pub fn say(
        &mut self,
        said: &Said,
        seed: u64,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<(Vec<f32>, Vec<follow::Span>)> {
        let places = said.places();
        // Letters and the marks over them apart, as the networks know them, each with the word it is of.
        let mut numbers = Vec::new();
        let mut owners = Vec::new();
        let mut put = |c: char, owner: Option<usize>| {
            if let Some(Some(number)) = self.letters.get(c as usize) {
                numbers.push(*number);
                owners.push(owner);
            }
        };
        "<cs>".chars().for_each(|c| put(c, None));
        for (at, c) in said.text.char_indices() {
            let owner = places.iter().position(|place| place.contains(&at));
            let c = match c {
                '–' | '—' | '‑' => '-',
                '“' | '”' | '„' => '"',
                '‘' | '’' | '‚' => '\'',
                other => other,
            };
            std::iter::once(c).nfkd().for_each(|c| put(c, owner));
        }
        "</cs>".chars().for_each(|c| put(c, None));
        let count = numbers.len();
        let mask = vec![1f32; count];

        let seconds = cancellable(cancel, |options| {
            let inputs = ort::inputs![
                "text_ids" => TensorRef::from_array_view(([1, count], &numbers[..])).map_err(ort_error)?,
                "style_dp" => TensorRef::from_array_view((LENGTH_STYLE, &self.style.length[..])).map_err(ort_error)?,
                "text_mask" => TensorRef::from_array_view(([1, 1, count], &mask[..])).map_err(ort_error)?,
            ];
            let outputs = self.length.run_with_options(inputs, options).map_err(ort_error)?;
            Ok(outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?.1[0] / SPEED)
        })?;
        ensure!(seconds.is_finite() && seconds > 0.0, "The voice said nothing");
        let samples = (seconds * RATE as f32) as usize;
        let frames = samples.div_ceil(HOP).max(1);

        let text = cancellable(cancel, |options| {
            let inputs = ort::inputs![
                "text_ids" => TensorRef::from_array_view(([1, count], &numbers[..])).map_err(ort_error)?,
                "style_ttl" => TensorRef::from_array_view((SPEECH_STYLE, &self.style.speech[..])).map_err(ort_error)?,
                "text_mask" => TensorRef::from_array_view(([1, 1, count], &mask[..])).map_err(ort_error)?,
            ];
            let outputs = self.text.run_with_options(inputs, options).map_err(ort_error)?;
            Ok(outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec())
        })?;
        let width = text.len() / count;

        let mut chance = Chance(seed);
        let mut codes: Vec<f32> = (0..CODES * frames).map(|_| chance.normal()).collect();
        let shown = vec![1f32; frames];
        let mut looks = Vec::new();
        for step in 0..STEPS {
            check_cancel(cancel)?;
            let (now, all) = ([step as f32], [STEPS as f32]);
            (codes, looks) = cancellable(cancel, |options| {
                let inputs = ort::inputs![
                    "noisy_latent" => TensorRef::from_array_view(([1, CODES, frames], &codes[..])).map_err(ort_error)?,
                    "text_emb" => TensorRef::from_array_view(([1, width, count], &text[..])).map_err(ort_error)?,
                    "style_ttl" => TensorRef::from_array_view((SPEECH_STYLE, &self.style.speech[..])).map_err(ort_error)?,
                    "latent_mask" => TensorRef::from_array_view(([1, 1, frames], &shown[..])).map_err(ort_error)?,
                    "text_mask" => TensorRef::from_array_view(([1, 1, count], &mask[..])).map_err(ort_error)?,
                    "current_step" => TensorRef::from_array_view(([1usize], &now[..])).map_err(ort_error)?,
                    "total_step" => TensorRef::from_array_view(([1usize], &all[..])).map_err(ort_error)?,
                ];
                let outputs = self.codes.run_with_options(inputs, options).map_err(ort_error)?;
                let codes = outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec();
                let mut looks = Vec::new();
                if step + 1 == STEPS {
                    for (name, head) in HEADS {
                        let (shape, values) = outputs[name].try_extract_tensor::<f32>().map_err(ort_error)?;
                        // Heads, then with the text and without it, then frames, then letters.
                        ensure!(shape.len() == 4 && shape[3] == count as i64, "The voice looks at its text otherwise");
                        looks.push(values[head * shape[1] as usize * frames * count..][..frames * count].to_vec());
                    }
                }
                Ok((codes, looks))
            })?;
            progress((step + 1) as f32 / (STEPS + 1) as f32);
        }
        let mut sound = cancellable(cancel, |options| {
            let inputs = ort::inputs![
                "latent" => TensorRef::from_array_view(([1, CODES, frames], &codes[..])).map_err(ort_error)?,
            ];
            let outputs = self.sound.run_with_options(inputs, options).map_err(ort_error)?;
            Ok(outputs[0].try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec())
        })?;
        sound.truncate(samples);

        let mut reading: Reading = vec![vec![0.0; places.len() + 1]; frames];
        for looks in &looks {
            for (frame, looks) in reading.iter_mut().zip(looks.chunks_exact(count)) {
                for (look, owner) in looks.iter().zip(&owners) {
                    if let Some(word) = owner {
                        frame[*word] += look;
                    }
                }
            }
        }
        let most = reading.iter().flatten().fold(0f32, |a, b| a.max(*b)).max(1e-9);
        for frame in &mut reading {
            frame.iter_mut().for_each(|look| *look /= most);
            frame[places.len()] = PAST;
            let sum: f32 = frame.iter().sum();
            frame.iter_mut().for_each(|look| *look /= sum);
        }
        let letters: Vec<usize> = places.iter().map(|place| said.text[place.clone()].chars().count()).collect();
        let spans = follow::spans(&reading, (HOP as f64 / f64::from(RATE), follow::AHEAD), &letters, &sound, RATE);
        Ok((sound, spans))
    }
}

fn flatten(value: &Value, out: &mut Vec<f32>) {
    match value {
        Value::Array(values) => values.iter().for_each(|value| flatten(value, out)),
        other => out.extend(other.as_f64().map(|value| value as f32)),
    }
}

/// What to put behind an ONNX file for its graph to also answer the values `names` it computes on the way. The format
/// is protocol buffers, where a message that comes twice is one with the lists of both: `ModelProto.graph` is field 7,
/// `GraphProto.output` field 12 and `ValueInfoProto.name` field 1.
fn answers(names: [&str; 3]) -> Vec<u8> {
    let field = |number: u8, bytes: &[u8]| {
        let mut out = vec![number << 3 | 2];
        let mut length = bytes.len();
        while length > 127 {
            out.push(length as u8 | 128);
            length >>= 7;
        }
        out.push(length as u8);
        out.extend(bytes);
        out
    };
    field(7, &names.map(|name| field(12, &field(1, name.as_bytes()))).concat())
}
