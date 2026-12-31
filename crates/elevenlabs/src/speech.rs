//! Text read aloud with the voices of the user's ElevenLabs account, with the time of every word.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{ElevenLabs, request};

/// Every plan may ask for raw sound at this rate.
const RATE: u32 = 24_000;
/// The models to read with, the best first; the first one the account has and that speaks the language reads.
const MODELS: [&str; 3] = ["eleven_v4", "eleven_v3", "eleven_multilingual_v2"];
/// The longest text sent at once, about five minutes of speech. A stop or a failure costs no more than that, as the parts
/// before it are kept (`Parts`).
const LONGEST: usize = 5000;
const READ: &str = "read text aloud";

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ElevenLabsVoice"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    /// How it sounds, in ElevenLabs' words, such as "female, calm".
    pub sounds: String,
    /// The user cloned or designed it, rather than added it from ElevenLabs' library.
    pub own: bool,
    /// The code of the language whoever it was made from speaks, which it speaks best.
    #[serde(default)]
    pub native: Option<String>,
    /// A recording of it to listen to, which costs nothing.
    pub sample: Option<String>,
}

/// The parts of a long text that are read, kept in a folder until the whole text is: a part that was paid for is not
/// asked for again after a stop or a failure in a later one.
pub struct Parts {
    folder: PathBuf,
    files: Vec<PathBuf>,
}

impl Parts {
    pub fn new(folder: &Path) -> Self {
        Self { folder: folder.to_owned(), files: Vec::new() }
    }

    /// Once the whole speech is kept, its parts are not needed.
    pub fn clear(self) {
        self.files.iter().for_each(|file| drop(std::fs::remove_file(file)));
    }

    /// The answer to `body` sent to `path`, from the folder or from `ask`.
    fn answer<T: serde::de::DeserializeOwned>(
        &mut self,
        path: &str,
        body: &serde_json::Value,
        ask: impl FnOnce() -> Result<Vec<u8>>,
    ) -> Result<T> {
        let hash = Sha256::digest(format!("{path}\n{body}"));
        let hash: String = hash.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
        let file = self.folder.join(format!("part-{hash}.json"));
        self.files.push(file.clone());
        if let Some(kept) = std::fs::read(&file).ok().and_then(|answer| request::read(&answer).ok()) {
            return Ok(kept);
        }
        let answer = ask()?;
        let read = request::read(&answer)?;
        let part = self.folder.join(format!("part-{}.part", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&self.folder)
            .and_then(|()| std::fs::write(&part, &answer))
            .and_then(|()| std::fs::rename(&part, &file))
            .inspect_err(|_| drop(std::fs::remove_file(&part)))
            .context("Keeping the speech that is read so far. Free some disk space and try again")?;
        Ok(read)
    }
}

pub struct Spoken {
    /// Mono.
    pub samples: Vec<i16>,
    pub rate: u32,
    pub words: Vec<SpokenWord>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpokenWord {
    /// As it is written, with its punctuation.
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
}

#[derive(Deserialize)]
pub(crate) struct Alignment {
    characters: Vec<String>,
    character_start_times_seconds: Vec<f64>,
    character_end_times_seconds: Vec<f64>,
}

#[derive(Deserialize)]
struct Language {
    language_id: String,
    #[serde(default)]
    name: String,
}

impl Language {
    /// Without the region some models add, such as "pt-br".
    fn code(&self) -> &str {
        self.language_id.split('-').next().unwrap_or(&self.language_id)
    }
}

#[derive(Deserialize)]
struct Model {
    model_id: String,
    can_do_text_to_speech: bool,
    #[serde(default)]
    requires_alpha_access: bool,
    maximum_text_length_per_request: usize,
    languages: Vec<Language>,
}

impl ElevenLabs {
    /// The languages every voice of the account speaks, by code (ISO 639) and English name, in the order of the names.
    pub fn languages(&self) -> Result<Vec<(String, String)>> {
        let mut languages: Vec<(String, String)> = Vec::new();
        for language in self.models(&self.key()?)?.iter().flat_map(|model| &model.languages) {
            let (code, name) = (language.code(), language.name.trim());
            if !name.is_empty() && !languages.iter().any(|(c, n)| c == code || n == name) {
                languages.push((code.into(), name.into()));
            }
        }
        languages.sort_by(|a, b| a.1.cmp(&b.1));
        Ok(languages)
    }

    /// The voices of the account, the user's own first.
    pub fn voices(&self) -> Result<Vec<VoiceInfo>> {
        #[derive(Deserialize)]
        struct Page {
            voices: Vec<Voice>,
            #[serde(default)]
            has_more: bool,
            next_page_token: Option<String>,
        }
        #[derive(Deserialize)]
        struct Voice {
            voice_id: String,
            name: String,
            category: String,
            is_owner: Option<bool>,
            #[serde(default)]
            labels: std::collections::BTreeMap<String, Option<String>>,
            preview_url: Option<String>,
        }
        let key = self.key()?;
        let (mut voices, mut next) = (Vec::new(), None::<String>);
        loop {
            let token = next.map(|t| format!("&next_page_token={}", utf8_percent_encode(&t, NON_ALPHANUMERIC)));
            let path = format!("/v2/voices?page_size=100{}", token.unwrap_or_default());
            let page: Page = request::get(&self.api, &key, &path, "list your voices")?;
            voices.extend(page.voices.into_iter().map(|v| {
                VoiceInfo {
                    sounds: ["gender", "descriptive"]
                        .iter()
                        .filter_map(|label| v.labels.get(*label)?.as_deref())
                        .map(|label| label.replace('_', " "))
                        .collect::<Vec<_>>()
                        .join(", "),
                    own: v.is_owner.unwrap_or(matches!(v.category.as_str(), "cloned" | "generated")),
                    native: v.labels.get("language").cloned().flatten(),
                    id: v.voice_id,
                    name: v.name,
                    sample: v.preview_url,
                }
            }));
            next = page.next_page_token.filter(|_| page.has_more);
            if next.is_none() || voices.len() >= 1000 {
                break;
            }
        }
        voices.sort_by_key(|v| !v.own);
        Ok(voices)
    }

    /// The recording a voice is introduced with, from ElevenLabs' storage, so asked without the key.
    pub fn sample(&self, url: &str, cancel: &AtomicBool) -> Result<Vec<u8>> {
        request::fetch(&self.api, url, "play this voice", cancel)
    }

    /// Reads `text` in `language` (ISO 639-1) with a voice of the account. What is read of a long text goes to `kept`.
    pub fn speak(
        &self,
        voice: &str,
        text: &str,
        language: &str,
        kept: &mut Parts,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> Result<Spoken> {
        ensure!(voice.chars().all(|c| c.is_ascii_alphanumeric()), "UNKNOWN_VOICE: {voice} is not an ElevenLabs voice");
        let key = self.key()?;
        let (model, longest) = self.model(&key, language)?;
        let parts = split(text, longest);
        let mut spoken = Spoken { samples: Vec::new(), rate: RATE, words: Vec::new() };
        for (i, part) in parts.iter().enumerate() {
            progress(i as f32 / parts.len() as f32);
            let mut body = json!({ "text": part, "model_id": model });
            // This model finds the language out itself and goes by the words around a part; the newer ones take the
            // language, and v3 refuses to go on from another request.
            if model == "eleven_multilingual_v2" {
                body["previous_text"] = json!(i.checked_sub(1).map(|i| parts[i]));
                body["next_text"] = json!(parts.get(i + 1));
            } else {
                body["language_code"] = json!(language);
            }
            let path = format!("/v1/text-to-speech/{voice}/with-timestamps?output_format=pcm_{RATE}");
            #[derive(Deserialize)]
            struct Answer {
                audio_base64: String,
                alignment: Option<Alignment>,
            }
            let answer: Answer =
                kept.answer(&path, &body, || request::post(&self.api, &key, &path, body.clone(), READ, cancel))?;
            let sound = base64::engine::general_purpose::STANDARD
                .decode(answer.audio_base64)
                .context("SOURCE_FAILED: ElevenLabs sent speech Nuzky can't read")?;
            let from_us = spoken.samples.len() as i64 * 1_000_000 / i64::from(RATE);
            spoken.words.extend(answer.alignment.iter().flat_map(|times| words(times, from_us)));
            spoken.samples.extend(sound.as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s)));
        }
        ensure!(!spoken.samples.is_empty(), "SOUND_SILENT: ElevenLabs sent no speech. Try again.");
        Ok(spoken)
    }

    /// The models the account may read with, the best first.
    fn models(&self, key: &str) -> Result<Vec<Model>> {
        let mut models: Vec<Model> = request::get(&self.api, key, "/v1/models", READ)?;
        models.retain(|m| MODELS.contains(&m.model_id.as_str()) && m.can_do_text_to_speech && !m.requires_alpha_access);
        models.sort_by_key(|m| MODELS.iter().position(|id| *id == m.model_id));
        Ok(models)
    }

    /// The best model for the language and the longest text it reads at once.
    fn model(&self, key: &str, language: &str) -> Result<(String, usize)> {
        let models = self.models(key)?;
        let best = models.iter().find(|model| model.languages.iter().any(|spoken| spoken.code() == language));
        let best =
            best.context("LANGUAGE_NOT_SPOKEN: ElevenLabs has no voice model for this language on your account.")?;
        Ok((best.model_id.clone(), best.maximum_text_length_per_request.clamp(500, LONGEST)))
    }
}

/// The text in parts of at most `longest` characters, cut after a sentence, else between words.
pub(crate) fn split(text: &str, longest: usize) -> Vec<&str> {
    let (mut parts, mut rest) = (Vec::new(), text.trim());
    while let Some((end, _)) = rest.char_indices().nth(longest) {
        let head = &rest[..end];
        let sentence = head.rmatch_indices(['.', '!', '?', '…', '\n', '。', '！', '？']);
        let ends = |at: usize, mark: &str| mark.len() > 1 && mark != "…" || rest[at..].starts_with(char::is_whitespace);
        let cut =
            sentence.map(|(at, mark)| (at + mark.len(), mark)).find(|&(at, mark)| ends(at, mark)).map(|(at, _)| at);
        let cut = cut.or_else(|| head.rfind(char::is_whitespace)).filter(|&at| at > 0).unwrap_or(end);
        parts.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        parts.push(rest);
    }
    parts
}

/// Whether a word written without spaces, as in Chinese and Japanese, ends before `next`: after a mark, where a Japanese
/// phrase ends, which is written in hiragana, or once it is long. Captions could not be cut anywhere else.
fn ends_before(word: &str, next: &str) -> bool {
    let hiragana = |c: char| ('\u{3041}'..='\u{309f}').contains(&c);
    let spaceless = |c: char| matches!(c, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}');
    let (Some(last), Some(next)) = (word.chars().last(), next.chars().next()) else { return false };
    if !spaceless(next) || "ぁぃぅぇぉっゃゅょァィゥェォッャュョー・々".contains(next) {
        return false;
    }
    let long = word.chars().count();
    "。、，！？；：".contains(last) || long >= 4 && hiragana(last) && !hiragana(next) || long >= 8
}

pub(crate) fn words(times: &Alignment, from_us: i64) -> Vec<SpokenWord> {
    let us = |seconds: f64| from_us + (seconds * 1e6).round() as i64;
    let spans = times.character_start_times_seconds.iter().zip(&times.character_end_times_seconds);
    let mut words: Vec<SpokenWord> = Vec::new();
    let mut inside = false;
    for (letter, (&start, &end)) in times.characters.iter().zip(spans) {
        if letter.chars().all(char::is_whitespace) {
            inside = false;
        } else if let Some(word) = words.last_mut().filter(|word| inside && !ends_before(&word.text, letter)) {
            word.text += letter;
            word.end_us = us(end);
        } else {
            words.push(SpokenWord { text: letter.clone(), start_us: us(start), end_us: us(end) });
            inside = true;
        }
    }
    words
}
