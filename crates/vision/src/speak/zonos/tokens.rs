//! Text as the voice model reads it: pieces of up to several words from its vocabulary (byte-pair encoding).

use std::collections::HashMap;
use std::ops::Range;

use anyhow::{Context, Result};
use serde_json::Value;

/// Around every text.
pub const BEFORE: usize = 2;
pub const AFTER: usize = 3;
/// The model's own numbers come before those of the vocabulary.
const OWN: usize = 4;

pub struct Tokens {
    /// The number of each single byte.
    bytes: [usize; 256],
    /// Two pieces that make a larger one: how early that is done, and its number.
    merges: HashMap<(usize, usize), (usize, usize)>,
}

impl Tokens {
    /// From the tokenizer the model's file holds, as Hugging Face keeps them.
    pub fn read(json: &str) -> Result<Self> {
        let json: Value = serde_json::from_str(json).context("Reading the voice model's vocabulary")?;
        let vocabulary = json["model"]["vocab"].as_object().context("The voice model has no vocabulary")?;
        let number = |piece: &str| vocabulary.get(piece).and_then(Value::as_u64).map(|n| OWN + n as usize);
        let mut bytes = [0; 256];
        for (byte, letter) in letters().into_iter().enumerate() {
            bytes[byte] = number(&letter.to_string()).context("The voice model's vocabulary lacks a byte")?;
        }
        let mut merges = HashMap::new();
        for (rank, pair) in json["model"]["merges"].as_array().into_iter().flatten().enumerate() {
            let (Some(a), Some(b)) = (pair[0].as_str(), pair[1].as_str()) else { continue };
            if let (Some(first), Some(second), Some(both)) = (number(a), number(b), number(&format!("{a}{b}"))) {
                merges.entry((first, second)).or_insert((rank, both));
            }
        }
        Ok(Self { bytes, merges })
    }

    /// The pieces of `text`, whose words are parted by single spaces, each with where it lies in it.
    pub fn of(&self, text: &str) -> Vec<(usize, Range<usize>)> {
        let mut tokens = Vec::new();
        for part in parts(text) {
            let mut pieces: Vec<(usize, Range<usize>)> =
                part.clone().map(|at| (self.bytes[usize::from(text.as_bytes()[at])], at..at + 1)).collect();
            loop {
                let pairs = pieces.windows(2).enumerate();
                let first = pairs.filter_map(|(i, pair)| Some((*self.merges.get(&(pair[0].0, pair[1].0))?, i))).min();
                let Some(((_, both), i)) = first else { break };
                pieces[i] = (both, pieces[i].1.start..pieces[i + 1].1.end);
                pieces.remove(i + 1);
            }
            tokens.extend(pieces);
        }
        tokens
    }
}

/// Up to three digits, and two or more marks with the space before them, are read apart from the rest.
fn parts(text: &str) -> Vec<Range<usize>> {
    let is_mark = |c: char| !c.is_whitespace() && !c.is_alphabetic() && !c.is_numeric();
    let mut parts = Vec::new();
    let (mut from, mut at) = (0, 0);
    while let Some(c) = text[at..].chars().next() {
        let run = |rest: &str, most: usize, of: &dyn Fn(char) -> bool| -> (usize, usize) {
            let run = rest.chars().take_while(|c| of(*c)).take(most);
            run.fold((0, 0), |(count, bytes), c| (count + 1, bytes + c.len_utf8()))
        };
        let digits = run(&text[at..], 3, &char::is_numeric).1;
        let space = usize::from(c == ' ');
        let (marks, bytes) = run(&text[at + space..], usize::MAX, &is_mark);
        let apart = if digits > 0 {
            digits
        } else if marks > 1 {
            space + bytes
        } else {
            0
        };
        if apart > 0 {
            parts.extend([from..at, at..at + apart]);
            at += apart;
            from = at;
        } else {
            at += c.len_utf8();
        }
    }
    parts.push(from..text.len());
    parts.retain(|part| !part.is_empty());
    parts
}

/// The letter that stands for each byte: itself when it can be seen, else one from U+0100 on.
fn letters() -> [char; 256] {
    let mut next = 0x100;
    std::array::from_fn(|byte| {
        let seen = matches!(byte, 0x21..=0x7e | 0xa1..=0xac | 0xae..=0xff);
        let code = if seen { byte as u32 } else { next };
        next += u32::from(!seen);
        char::from_u32(code).unwrap_or('?')
    })
}
