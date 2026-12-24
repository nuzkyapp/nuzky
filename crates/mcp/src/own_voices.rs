//! The voices people made of their own, in Nuzky's data folder: a file each with what the model knows the voice by, and
//! beside it a few seconds the model itself said in it. Agents and the command line read text with them; making one takes
//! a person at the microphone of the app (`nuzky_core::own_voice`). No project, template, sync or report holds these files.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use nuzky_engine::media;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
use nuzky_vision::speak::Made;
use nuzky_vision::speak::{Person, Voice};
use serde::{Deserialize, Serialize};

#[cfg(not(any(target_os = "ios", target_os = "android")))]
use crate::read_aloud::write_whole;

/// 1 was made for another model and is not read.
const VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    version: u32,
    name: String,
    /// When it was made, in milliseconds since 1970.
    made_at: u64,
    numbers: Vec<f32>,
}

fn folder() -> PathBuf {
    nuzky_session::store::data_dir().join("own-voices")
}

/// The files of the voice `id`: what it is, and its clip.
fn paths(id: &str) -> [PathBuf; 2] {
    ["json", "clip"].map(|kind| folder().join(format!("{id}.{kind}")))
}

fn read(path: &Path) -> Option<(u64, Voice)> {
    let id = path.file_stem()?.to_str()?.to_owned();
    let kept: Kept = serde_json::from_slice(&std::fs::read(path).ok()?)
        .inspect_err(|error| log::warn!("The voice {id} cannot be read: {error}"))
        .ok()?;
    let [_, clip] = paths(&id);
    let whole = kept.version == VERSION && kept.numbers.len() == 192 && clip.is_file();
    let voice = Voice::own(id, kept.name, Person { numbers: kept.numbers, clip });
    (whole && voice.is_own()).then_some((kept.made_at, voice))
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

#[cfg(not(any(target_os = "ios", target_os = "android")))]
/// Keeps a voice made in the app as `id`, and answers it.
pub fn keep(id: String, name: String, made: Made) -> Result<Voice> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let [path, clip] = paths(&id);
    let bytes: Vec<u8> = made.clip.iter().flat_map(|sample| sample.to_le_bytes()).collect();
    write_whole(&clip, &bytes)?;
    let made_at = now.map_or(0, |now| now.as_millis() as u64);
    let kept = Kept { version: VERSION, name, made_at, numbers: made.numbers };
    // Written last, so a voice that is there is whole.
    write_whole(&path, &serde_json::to_vec(&kept)?)?;
    Ok(Voice::own(id, kept.name, Person { numbers: kept.numbers, clip }))
}

/// Runs `make`, which speaks with nuzky-speaker, once no other voice of it speaks on this computer; `waits` hears that
/// one does.
pub fn one_speaks<T>(cancel: &AtomicBool, mut waits: impl FnMut(), make: impl FnOnce() -> Result<T>) -> Result<T> {
    let turn = nuzky_analysis::models_dir().join(crate::read_aloud::NATURAL_TURN);
    let _turn = crate::transcript::recognition_slot(&turn, cancel, |waiting| {
        if waiting {
            waits();
        }
    })?;
    make()
}

/// Deletes the voice and what it said that is still in the folder `cache`, also as playing it left it there.
pub fn remove(id: &str, cache: &Path) -> Result<()> {
    let files = |folder: &str| {
        let files = std::fs::read_dir(cache.join(folder)).into_iter().flatten().flatten();
        files.map(|file| (file.file_name().to_string_lossy().into_owned(), file.path())).collect::<Vec<_>>()
    };
    let own = format!("{id}-");
    let said: Vec<PathBuf> =
        files("speech").into_iter().filter(|(name, _)| name.starts_with(&own)).map(|(_, path)| path).collect();
    // Named as `media::probe` names the source of a sound that is played.
    let key = |path: &PathBuf| media::file_key(&media::real_path(path).ok()?.to_string_lossy()).into();
    let keys: Vec<String> = said.iter().filter_map(key).collect();
    let played = files("pcm").into_iter().filter(|(name, _)| keys.iter().any(|key| name.contains(key)));
    for path in played.map(|(_, path)| path).chain(said.iter().cloned()).chain(paths(id)) {
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(error).with_context(|| format!("Removing {}", path.display()));
            }
            _ => {}
        }
    }
    Ok(())
}
