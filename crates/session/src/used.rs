//! What tells whether media still needs what Nuzky prepared from it (`nuzky_core::storage::sweep`), in `used` of the
//! cache: a note for each media file of a project deleted in Nuzky, whose time says since when nobody was seen using
//! it, and a record of the media of every project opened on this computer, wherever it lies, for when it cannot be read.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use nuzky_engine::Project;
use nuzky_engine::media::path_key;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{HISTORY_SUFFIX, storage};

/// The `path_key` of each file a project names.
pub type Media = BTreeSet<String>;

/// A project opened on this computer, with all it was seen to use since.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Record {
    pub project: PathBuf,
    pub media: Media,
}

/// The media `project` names now, in its unfinished AI edit and in its versions, and whether that is all: not when the
/// project or the edit is missing, cannot be read or is damaged.
pub fn media_of(project: &Path) -> (Media, bool) {
    #[derive(Deserialize)]
    struct Whole {
        #[serde(rename = "assets")]
        _assets: Vec<IgnoredAny>,
    }
    let project = canonical(project);
    let (mut media, mut whole) = (Media::new(), true);
    for suffix in ["", ".checkpoint.json", HISTORY_SUFFIX] {
        match fs::read(storage::sidecar(&project, suffix)) {
            Ok(bytes) => {
                whole &= match suffix {
                    "" => serde_json::from_slice::<Whole>(&bytes).is_ok(),
                    HISTORY_SUFFIX => true,
                    _ => serde_json::from_slice::<serde_json::Map<String, Value>>(&bytes).is_ok(),
                };
                media.extend(named_in(&String::from_utf8_lossy(&bytes)));
            }
            Err(error) => whole &= !suffix.is_empty() && error.kind() == std::io::ErrorKind::NotFound,
        }
    }
    (media, whole)
}

/// The key of every `"path": "…"` in `json`, which may be damaged or hold several values.
fn named_in(json: &str) -> impl Iterator<Item = String> {
    json.match_indices("\"path\"").filter_map(|(at, name)| {
        let value = json[at + name.len()..].trim_start().strip_prefix(':')?;
        let path = serde_json::Deserializer::from_str(value).into_iter::<String>().next()?.ok()?;
        Some(path_key(&path))
    })
}

fn records_dir(cache: &Path) -> PathBuf {
    cache.join("used/projects")
}

fn record_path(cache: &Path, project: &Path) -> PathBuf {
    records_dir(cache).join(format!("{}.json", path_key(&project.to_string_lossy())))
}

fn canonical(project: &Path) -> PathBuf {
    dunce::canonicalize(project).unwrap_or_else(|_| project.to_owned())
}

/// Keeps the record of an open project up to date.
pub(crate) struct Recorder {
    cache: PathBuf,
    record: Record,
}

impl Recorder {
    /// The first time, with all the project's files name.
    pub(crate) fn new(cache: &Path, file: &Path) -> Self {
        let project = canonical(file);
        if let Some(record) = read_record(&record_path(cache, &project)) {
            return Self { cache: cache.to_owned(), record };
        }
        let mut recorder = Self { cache: cache.to_owned(), record: Record { project, media: Media::new() } };
        recorder.add(media_of(file).0);
        recorder
    }

    pub(crate) fn see(&mut self, project: &Project) {
        self.add(project.assets.iter().map(|asset| path_key(&asset.path)));
    }

    /// Adds what versions, as they are written, name.
    pub(crate) fn see_versions(&mut self, json: &str) {
        self.add(named_in(json));
    }

    /// Media stays in the record, as an earlier version may go on using it.
    fn add(&mut self, media: impl IntoIterator<Item = String>) {
        let mut record = self.record.clone();
        record.media.extend(media);
        if record == self.record {
            return;
        }
        let path = record_path(&self.cache, &record.project);
        let saved = fs::create_dir_all(records_dir(&self.cache)).map_err(Into::into);
        match saved.and_then(|()| storage::save(&path, &record)) {
            Ok(()) => self.record = record,
            Err(error) => log::warn!("Cannot record what a project uses: {error:#}"),
        }
    }
}

/// Records that `file`, read as `project`, uses its media.
pub fn record(cache: &Path, file: &Path, project: &Project) {
    Recorder::new(cache, file).see(project);
}

fn read_record(path: &Path) -> Option<Record> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub fn records(cache: &Path) -> Vec<Record> {
    let files = fs::read_dir(records_dir(cache)).into_iter().flatten().flatten();
    files.filter_map(|file| read_record(&file.path())).collect()
}

fn notes_dir(cache: &Path) -> PathBuf {
    cache.join("used/deleted")
}

/// Media of projects deleted in Nuzky.
pub struct Note {
    pub media: String,
    /// When it was last seen used.
    pub at: SystemTime,
    /// The deleted projects, any of which may have been put back.
    pub projects: Vec<PathBuf>,
}

/// Notes the media of `project`, which Nuzky deletes now.
pub fn deleted(cache: &Path, project: &Path) -> Result<()> {
    let (media, project) = (media_of(project).0, canonical(project));
    let dir = notes_dir(cache);
    fs::create_dir_all(&dir).context("Creating the folder of notes")?;
    for media in media {
        let path = dir.join(media);
        let mut projects = projects_in(&path);
        projects.push(project.clone());
        projects.sort();
        projects.dedup();
        fs::write(&path, serde_json::to_vec(&projects)?).context("Noting media of a deleted project")?;
    }
    fs::remove_file(record_path(cache, &project)).ok();
    Ok(())
}

fn projects_in(note: &Path) -> Vec<PathBuf> {
    fs::read(note).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Counts the time since media was last used from now.
pub fn still_used(cache: &Path, media: &str) -> Result<()> {
    let note = fs::File::options().write(true).open(notes_dir(cache).join(media));
    note.and_then(|note| note.set_modified(SystemTime::now())).context("Noting that media is used")
}

pub fn notes(cache: &Path) -> Vec<Note> {
    let files = fs::read_dir(notes_dir(cache)).into_iter().flatten().flatten();
    let note = |file: fs::DirEntry| {
        let (media, at) = (file.file_name().into_string().ok()?, file.metadata().ok()?.modified().ok()?);
        Some(Note { media, at, projects: projects_in(&file.path()) })
    };
    files.filter_map(note).collect()
}

pub fn forget(cache: &Path, media: &str) {
    fs::remove_file(notes_dir(cache).join(media)).ok();
}
