//! Recognising the speech of a recording with the time of every word.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use anyhow::Result;
use serde::Deserialize;

use crate::upload::{Told, Upload};
use crate::{ElevenLabs, request};

const MODEL: &str = "scribe_v3";

/// Whisper's codes of the languages ElevenLabs recognises with at most 5 of 100 words wrong, as it says itself
/// (https://elevenlabs.io/docs/overview/capabilities/speech-to-text, 1 Jan 2027, measured with the model before this one).
pub const EXCELLENT: [&str; 36] = [
    "be", "bs", "bg", "ca", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "gl", "de", "el", "hu", "is", "id", "it",
    "ja", "kn", "lv", "mk", "ms", "ml", "no", "pl", "pt", "ro", "ru", "sk", "es", "sv", "tr", "uk", "vi",
];

/// What was said, as ElevenLabs answered.
#[derive(Debug, Deserialize)]
pub struct Scribed {
    /// ISO 639-1 or 639-3.
    pub language_code: String,
    #[serde(default)]
    pub language_probability: f64,
    #[serde(default)]
    pub words: Vec<Token>,
}

#[derive(Debug, Deserialize)]
pub struct Token {
    pub text: String,
    #[serde(rename = "type")]
    pub kind: TokenKind,
    pub start: Option<f64>,
    pub end: Option<f64>,
    #[serde(default)]
    pub logprob: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Word,
    Spacing,
    #[serde(other)]
    Other,
}

impl Scribed {
    pub fn read(answer: &[u8]) -> Result<Self> {
        request::read(answer)
    }
}

impl ElevenLabs {
    /// Sends the recording at `sound` and waits for what is said in it, filler words and false starts included, in
    /// `language` or the one ElevenLabs hears. `sent` hears the percent that is gone. ElevenLabs charges once all of it is
    /// there, so a stop after that leaves the request running and `told` gets the answer all the same.
    pub fn transcribe(
        &self,
        sound: &Path,
        language: Option<&str>,
        cancel: &AtomicBool,
        sent: &mut dyn FnMut(u8),
        told: impl Told,
    ) -> Result<Vec<u8>> {
        let mut fields = vec![
            ("model_id", MODEL),
            ("timestamps_granularity", "word"),
            ("no_verbatim", "false"),
            ("tag_audio_events", "false"),
            ("diarize", "false"),
        ];
        fields.extend(language.map(|language| ("language_code", language)));
        let (path, what) = ("/v1/speech-to-text", "transcribe");
        Upload { path, what, fields, sound, last_answer: Duration::ZERO }.send(self, cancel, sent, told)
    }
}
