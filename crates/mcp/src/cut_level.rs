//! How tight the Transcript panel cuts: the step of its slider from Natural to Aggressive. The step the creator
//! chooses stays in Nuzky's data folder for every personal project; until they choose, the step closest to the pauses and
//! margins in the Settings of their style (EDIT.md) applies, else the middle one. A project of a team starts at the step
//! closest to the values that hold there, the team's first, and moving the slider holds for that one project. That step
//! stays beside the project library, not in the project, which may go to another device.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use nuzky_engine::Project;
use serde::{Deserialize, Serialize};

use crate::style::Defaults;
use crate::team_library;
use crate::transcript::{CUT_LEVELS, DEFAULT_CUT_LEVEL, Tightness, cut_level};

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    level: Option<u8>,
}

/// Where the step in use comes from.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CutLevelSource {
    /// The creator moved the slider, or an agent set it for them.
    Chosen,
    /// Closest to the pauses and margins of the creator's style.
    Style,
    /// Closest to those of the style of the team the project is of.
    Team,
    Default,
}

/// The step in use, 1 (Natural) to 5 (Aggressive), and what it cuts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutLevel {
    pub level: u8,
    pub source: CutLevelSource,
    pub tightness: Tightness,
}

const UNWRITABLE: &str = "CUT_LEVEL_UNWRITABLE: how tight cuts are could not be saved";

fn in_data_dir(name: &str) -> Result<PathBuf> {
    Ok(nuzky_engine::data_dir()
        .context("CUT_LEVEL_UNWRITABLE: this computer has no folder for Nuzky's data")?
        .join(name))
}

/// Where the step for personal projects is.
fn personal_path() -> Result<PathBuf> {
    in_data_dir("cut-level.json")
}

/// Where the steps of single projects of a team are, by the project's path.
fn by_project_path() -> Result<PathBuf> {
    in_data_dir("cut-levels.json")
}

/// The files the step may change in.
pub fn files() -> Vec<PathBuf> {
    [personal_path(), by_project_path()].into_iter().flatten().collect()
}

fn by_project() -> Result<BTreeMap<String, u8>> {
    nuzky_session::read_settings(&by_project_path()?, "How tight transcript cuts are in projects of a team")
}

/// The path a project is known by, as in the project library.
fn key(path: &Path) -> String {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
}

fn step(chosen: Option<u8>, mut style: Defaults) -> Result<CutLevel> {
    let (level, source) = match chosen.filter(|&l| cut_level(l).is_ok()) {
        Some(level) => (level, CutLevelSource::Chosen),
        None => match closest(style.pause_us(), style.keep_before_word_us(), style.keep_after_word_us()) {
            Some(level) if style.took_from_team() => (level, CutLevelSource::Team),
            Some(level) => (level, CutLevelSource::Style),
            None => (DEFAULT_CUT_LEVEL, CutLevelSource::Default),
        },
    };
    Ok(CutLevel { level, source, tightness: cut_level(level)? })
}

/// The step in personal projects, and while no project is open.
pub fn personal() -> Result<CutLevel> {
    let saved: Saved =
        nuzky_session::read_settings(&personal_path()?, "How tight transcript cuts are").unwrap_or_default();
    step(saved.level, Defaults::personal())
}

/// The step in the project at `path`.
pub fn of(project: &Project, path: &Path) -> Result<CutLevel> {
    if team_library::of(project).is_none() {
        return personal();
    }
    step(by_project().unwrap_or_default().get(&key(path)).copied(), Defaults::read(project))
}

/// Keeps `level` as the creator's choice for every personal project.
pub fn set_personal(level: u8) -> Result<CutLevel> {
    cut_level(level)?;
    write(&personal_path()?, &Saved { level: Some(level) })?;
    personal()
}

/// Keeps `level` as the creator's choice where the project at `path` takes it from: for it alone in a team, else for
/// every personal project.
pub fn set(project: &Project, path: &Path, level: u8) -> Result<CutLevel> {
    if team_library::of(project).is_none() {
        return set_personal(level);
    }
    cut_level(level)?;
    keep(path, level)?;
    of(project, path)
}

/// Gives the copy of a project at `to`, which an agent works on, the step chosen for the project at `from`.
pub fn carry(from: &Path, to: &Path) -> Result<()> {
    by_project()?.get(&key(from)).map_or(Ok(()), |level| keep(to, *level))
}

fn keep(path: &Path, level: u8) -> Result<()> {
    let file = by_project_path()?;
    std::fs::create_dir_all(file.parent().context(UNWRITABLE)?).context(UNWRITABLE)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(file.with_extension("lock"))
        .context(UNWRITABLE)?;
    lock.lock().context(UNWRITABLE)?;
    let mut levels = by_project()?;
    // A project outside Nuzky's folder may only be on a disk that is not connected now.
    let ours = nuzky_engine::data_dir().map(|dir| key(&dir));
    levels.retain(|path, _| {
        Path::new(path).exists() || !ours.as_ref().is_some_and(|dir| Path::new(path).starts_with(dir))
    });
    levels.insert(key(path), level);
    write(&file, &levels)
}

fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("CUT_LEVEL_UNWRITABLE: no folder for Nuzky's settings")?)
        .context(UNWRITABLE)?;
    nuzky_session::write_json_atomic(path, value).context(UNWRITABLE)
}

/// The step closest to a pause length and margins, counting each by how far apart the slider's ends set it; None
/// without any of them.
fn closest(pause: Option<i64>, before: Option<i64>, after: Option<i64>) -> Option<u8> {
    if pause.is_none() && before.is_none() && after.is_none() {
        return None;
    }
    let [natural, .., aggressive] = CUT_LEVELS;
    let off = |wanted: Option<i64>, at: i64, from: i64, to: i64| {
        wanted.map_or(0.0, |value| (value - at).abs() as f64 / (from - to) as f64)
    };
    let distance = |step: &Tightness| {
        off(pause, step.pause_us, natural.pause_us, aggressive.pause_us)
            + off(before, step.before_word_us, natural.before_word_us, aggressive.before_word_us)
            + off(after, step.after_word_us, natural.after_word_us, aggressive.after_word_us)
    };
    (1..=CUT_LEVELS.len() as u8).min_by(|&a, &b| {
        distance(&CUT_LEVELS[usize::from(a - 1)]).total_cmp(&distance(&CUT_LEVELS[usize::from(b - 1)]))
    })
}
