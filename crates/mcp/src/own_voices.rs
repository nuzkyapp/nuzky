//! The voices people made of their own, a file each in Nuzky's data folder with what the model knows the voice by. Agents
//! and the command line read text with them; making one takes a person at the microphone of the app
//! (`nuzky_core::own_voice`). No project, template, sync or report holds these files.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use nuzky_vision::speak::{Engine, Voice};
use serde::{Deserialize, Serialize};

use crate::read_aloud::write_whole;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    version: u32,
    name: String,
    /// The language of the recording.
    language: String,
    /// When it was made, in milliseconds since 1970.
    made_at: u64,
    numbers: Vec<f32>,
}

fn folder() -> PathBuf {
    nuzky_session::store::data_dir().join("own-voices")
}

fn read(path: &Path) -> Option<(u64, Voice)> {
    let id = path.file_stem()?.to_str()?.to_owned();
    let kept: Kept = serde_json::from_slice(&std::fs::read(path).ok()?)
        .inspect_err(|error| log::warn!("The voice {id} cannot be read: {error}"))
        .ok()?;
    let bytes: Vec<u8> = kept.numbers.iter().flat_map(|number| number.to_le_bytes()).collect();
    let language = if kept.language == "cs" { "cs" } else { "en" };
    let voice = Voice::own(id, kept.name, language, bytes.try_into().ok()?);
    (kept.version == VERSION && voice.is_own()).then_some((kept.made_at, voice))
}

/// Those there are, the oldest first.
pub fn all() -> Vec<Voice> {
    let files = std::fs::read_dir(folder()).into_iter().flatten().flatten().map(|file| file.path());
    let mut voices: Vec<(u64, Voice)> = files
        .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
        .filter_map(|path| read(&path))
        .collect();
    voices.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
    voices.into_iter().map(|(_, voice)| voice).collect()
}

pub fn find(id: &str) -> Option<Voice> {
    all().into_iter().find(|voice| voice.id == id)
}

/// Keeps a voice made in the app.
pub fn keep(voice: &Voice) -> Result<()> {
    let Engine::Zonos { voice: numbers } = &voice.engine else { anyhow::bail!("{} is no voice of a person", voice.id) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let kept = Kept {
        version: VERSION,
        name: voice.name.to_string(),
        language: voice.language.into(),
        made_at: now.map_or(0, |now| now.as_millis() as u64),
        numbers: numbers.as_chunks::<4>().0.iter().map(|bytes| f32::from_le_bytes(*bytes)).collect(),
    };
    write_whole(&folder().join(format!("{}.json", voice.id)), &serde_json::to_vec(&kept)?)
}

/// Deletes the voice and what it said that is still in the cache folder `speech`.
pub fn remove(voice: &Voice, speech: &Path) -> Result<()> {
    let said = std::fs::read_dir(speech).into_iter().flatten().flatten().map(|file| file.path());
    let own = format!("{}-", voice.id);
    let said = said.filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(&own)));
    for path in said.chain([folder().join(format!("{}.json", voice.id))]) {
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("Removing {}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}
