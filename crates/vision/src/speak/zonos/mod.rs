//! ZONOS3 Mini by Zyphra on the processor, from its own GGUF files: a language model says a text as sound codes in a
//! voice given as 192 numbers (`backbone`), and a decoder makes the sound of them (`sound`). The numbers of a person's own
//! voice come from their recording (`person`). All three give what the reference program gives.

mod backbone;
mod layers;
pub mod person;
mod sound;
mod tokens;
mod weights;

use std::ops::Range;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;

use super::chance::Chance;
use crate::nets::check_cancel;
pub use backbone::VOICE;
use backbone::{Backbone, CODES, END, NO_CODE, Row, STREAMS, VOCABULARY};
pub use sound::{Decoder, HOP, RATE};
use tokens::Tokens;

/// How the model's authors have it choose among the likely codes.
const TEMPERATURE: f32 = 0.75;
const MOST: usize = 80;
const MASS: f32 = 0.69;
/// Codes said lately are less likely again, in the first streams, which hold the words.
const REPEATED: f32 = 2.4;
const LATELY: usize = 96;
const WATCHED: usize = 6;

/// Silence the speech starts after, as the model knows it.
const SILENCE: [usize; STREAMS] = [1918, 746, 3544, 234, 1267, 2914, 3944, 2849, 326, 1337];
pub const QUIET: usize = 3;
/// Rows before the text: the voice and three conditions.
const HEAD: usize = 4;

/// The model takes thousands of small steps one after another; with more cores they wait for each other longer than
/// they work.
const CORES: usize = 3;

pub struct Zonos {
    model: Backbone,
    tokens: Tokens,
    cores: rayon::ThreadPool,
}

/// What the model said of a text.
pub struct Take {
    /// Codes of every 1/15 s, the first `QUIET` of them silence.
    pub frames: Vec<[usize; STREAMS]>,
    /// How much every frame after that looks at each of the `tokens`, and last at the end of the text.
    pub reading: Vec<Vec<f32>>,
    /// Where each token lies in the text.
    pub tokens: Vec<Range<usize>>,
    /// It ended by itself.
    pub ended: bool,
}

impl Zonos {
    pub fn load(path: &Path) -> Result<Self> {
        let file = weights::Gguf::open(path, "zonos3")?;
        let tokens = Tokens::read(file.text("zonos3.tokenizer.json")?)?;
        let count = std::thread::available_parallelism().map_or(1, |n| n.get().min(CORES));
        let cores = rayon::ThreadPoolBuilder::new().num_threads(count).thread_name(|i| format!("voice-{i}"));
        Ok(Self { model: Backbone::load(path)?, tokens, cores: cores.build()? })
    }

    /// Says `text`, whose words are parted by single spaces. The same `seed` says it the same way.
    pub fn say(
        &self,
        text: &str,
        voice: &[f32; VOICE],
        seed: u64,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Take> {
        let tokens = self.tokens.of(text);
        let numbers = std::iter::once(tokens::BEFORE).chain(tokens.iter().map(|t| t.0)).chain([tokens::AFTER]);
        let mut state = self.model.start();
        let mut step = |row: &Row, look: Option<(usize, &mut [f32])>| {
            self.cores.install(|| self.model.step(&mut state, row, look))
        };
        step(&Row::Voice(voice), None);
        for condition in 0..HEAD - 1 {
            step(&Row::Condition(condition), None);
        }
        for number in numbers {
            check_cancel(cancel)?;
            step(&Row::Text(number), None);
        }
        // Stream `s` says the code of a frame `s` rows later than the first does.
        let mut rows: Vec<[usize; STREAMS]> =
            (0..QUIET).map(|row| std::array::from_fn(|s| if s <= row { SILENCE[s] } else { NO_CODE })).collect();
        // The tokens with the marks around them, which the model looks at before it starts and after it is done.
        let seen = tokens.len() + 2;
        let mut reading = Vec::new();
        let mut x = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let mut look = vec![0.0; seen];
            let last = (i + 1 == QUIET).then_some((HEAD, &mut look[..]));
            x = step(&Row::Sound(*row), last);
            if i + 1 == QUIET {
                reading.push(look);
            }
        }
        // Speech takes two to three frames a token; far more means the model lost its way.
        let longest = 60 + tokens.len() * 7;
        let mut chance = Chance(seed);
        let mut end = None;
        while rows.len() < longest && end.is_none_or(|end| rows.len() < end + STREAMS) {
            check_cancel(cancel)?;
            let scores = self.cores.install(|| self.model.next(x));
            let at = rows.len();
            let row: [usize; STREAMS] = std::array::from_fn(|s| {
                if s > at { NO_CODE } else { choose(&scores[s * VOCABULARY..][..VOCABULARY], &rows, s, &mut chance) }
            });
            if end.is_none() {
                end = row.iter().rposition(|code| *code == END).map(|s| at.saturating_sub(s));
            }
            rows.push(row);
            let mut look = vec![0.0; seen];
            x = step(&Row::Sound(row), Some((HEAD, &mut look)));
            reading.push(look);
            progress((at as f32 / (tokens.len() as f32 * 2.4 + 10.0)).min(0.99));
        }
        let frames = end.unwrap_or(rows.len()).min(rows.len() + 1 - STREAMS);
        let code = |frame: usize, s: usize| rows[frame + s][s].min(CODES - 1);
        let frames: Vec<[usize; STREAMS]> = (0..frames).map(|f| std::array::from_fn(|s| code(f, s))).collect();
        reading.truncate(frames.len().saturating_sub(QUIET));
        // Without the mark before the text; the one after it stays, as the model looks there once it is done.
        for look in &mut reading {
            look.remove(0);
        }
        Ok(Take { frames, reading, tokens: tokens.into_iter().map(|t| t.1).collect(), ended: end.is_some() })
    }
}

/// A code of stream `s` by how likely each is.
fn choose(scores: &[f32], rows: &[[usize; STREAMS]], s: usize, chance: &mut Chance) -> usize {
    let mut scores = scores.to_vec();
    scores[NO_CODE] = f32::NEG_INFINITY;
    if s < WATCHED {
        let mut again: Vec<usize> =
            rows[QUIET.max(rows.len().saturating_sub(LATELY))..].iter().map(|row| row[s]).collect();
        again.sort_unstable();
        again.dedup();
        for code in again.into_iter().filter(|code| *code < CODES) {
            let score = &mut scores[code];
            *score = if *score > 0.0 { *score / REPEATED } else { *score * REPEATED };
        }
    }
    let mut order: Vec<usize> = (0..VOCABULARY).collect();
    order.select_nth_unstable_by(MOST, |a, b| scores[*b].total_cmp(&scores[*a]));
    order.truncate(MOST);
    order.sort_unstable_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
    let mut shares: Vec<f32> = order.iter().map(|code| scores[*code] / TEMPERATURE).collect();
    backbone::softmax(&mut shares);
    let mut before = 0.0;
    let kept = shares.iter().take_while(|share| {
        let keep = before <= MASS;
        before += **share;
        keep
    });
    let kept = kept.count();
    let mut left = chance.next() * shares[..kept].iter().sum::<f32>();
    let chosen = shares[..kept].iter().position(|share| {
        left -= share;
        left <= 0.0
    });
    order[chosen.unwrap_or(0)]
}
