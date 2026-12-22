//! Project files on disk. Every edit is saved automatically shortly after it happens.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::SystemTime;

use crate::{Mode, ProjectSession, SessionEvent};
use anyhow::{Context, Result};
use nuzky_engine::{Project, edit::EditCmd};
use serde::Serialize;

pub const EXTENSION: &str = "nuzky";

/// The file next to `path` named like it with `suffix` added, such as `project.nuzky.lock`.
pub fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

pub fn data_dir() -> PathBuf {
    nuzky_engine::data_dir().unwrap_or_else(|| std::env::temp_dir().join("nuzky"))
}

pub fn projects_dir() -> PathBuf {
    data_dir().join("projects")
}

/// How the paths of `project`'s media in Nuzky's data folder start and how they have to start now, when the folder has
/// moved since they were written: iOS moves an app's folder when the app is updated or installed again. `None` while
/// the media is where the project says, or not in the folder either.
pub fn moved_media(project: &Project) -> Option<(String, String)> {
    moved_into(project, &data_dir())
}

pub(crate) fn moved_into(project: &Project, data: &Path) -> Option<(String, String)> {
    project.assets.iter().find_map(|asset| moved_from(&asset.path, data))
}

/// Where Nuzky's folder was when `path` in it was written, and where it is now (`data`), when it moved since and the
/// file came along.
pub fn moved_from(path: &str, data: &Path) -> Option<(String, String)> {
    let name = |path: Option<&Path>| path.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned());
    let here = format!("{}/", data.display());
    let marker = format!("/{}/{}/", name(data.parent())?, name(Some(data))?);
    let (before, rest) = path.split_at(path.find(&marker)? + marker.len());
    let moved = before != here && !Path::new(path).exists() && data.join(rest).exists();
    moved.then(|| (before.to_owned(), here))
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub path: String,
    pub name: String,
    pub modified_ms: u64,
    pub duration_us: i64,
}

/// The project at `path` as far as this Nuzky understands it, also one a newer Nuzky saved.
pub fn load(path: &Path) -> Result<Project> {
    let bytes = std::fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    match nuzky_engine::format::read(&bytes) {
        Ok(opened) => Ok(opened.project),
        Err(error) if error.to_string().starts_with("NEWER_FORMAT:") => Err(error),
        Err(error) => Err(error).with_context(|| format!("{} is not a Nuzky project", path.display())),
    }
}

/// The error of `open` for a project another window or an agent holds.
pub const BUSY: &str =
    "This project is open in another Nuzky window or an AI agent is editing it. Close it there first.";

pub fn open(path: &Path, events: Option<Sender<SessionEvent>>) -> Result<ProjectSession> {
    ProjectSession::open(path, Mode::Write, events)
        .map_err(|error| if error.to_string().starts_with("PROJECT_BUSY:") { anyhow::anyhow!(BUSY) } else { error })
}

pub fn create(path: &Path, project: &Project) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _lock = crate::lock_project(path, true)?;
    save(path, project)
}

/// Writes through a temporary file so a crash never leaves a half-written project.
pub fn save(path: &Path, project: &Project) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::save_project(path, project)
}

pub fn new_project_path() -> PathBuf {
    projects_dir().join(format!("{}.{EXTENSION}", nuzky_engine::edit::new_id()))
}

pub fn list() -> Vec<ProjectSummary> {
    list_in(&projects_dir())
}

pub fn list_in(dir: &Path) -> Vec<ProjectSummary> {
    let mut out: Vec<ProjectSummary> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|e| {
            let (name, duration_us) = match load(&e.path()) {
                Ok(project) => (project.name.clone(), project.duration_us()),
                // Listed all the same, so opening it says that a newer Nuzky saved it.
                Err(error) if error.to_string().starts_with("NEWER_FORMAT:") => {
                    let file: serde_json::Value =
                        std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                    let stem = || e.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    (file["name"].as_str().map_or_else(stem, str::to_owned), 0)
                }
                Err(_) => return None,
            };
            let modified = e.metadata().ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
            Some(ProjectSummary {
                path: e.path().to_string_lossy().into_owned(),
                name,
                modified_ms: modified.as_millis() as u64,
                duration_us,
            })
        })
        .collect();
    out.sort_by_key(|entry| std::cmp::Reverse(entry.modified_ms));
    out
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SavedEvent {
    pub revision: u64,
    pub error: Option<String>,
}

/// A project with the media on its timeline in the given order, in the format of the first picture: the
/// matching common format, or the picture's own shape.
pub fn project_from_media(name: &str, assets: Vec<nuzky_engine::model::Asset>) -> anyhow::Result<Project> {
    let mut project = Project::new(name);
    if let Some(first) = assets.iter().find(|a| a.kind != nuzky_engine::model::AssetKind::Audio && a.width > 0) {
        let (width, height) = canvas_for(first.width, first.height);
        project.apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None })?;
    }
    let added: Vec<String> = assets.iter().map(|a| a.id.clone()).collect();
    project.apply(EditCmd::AddAssets { assets })?;
    for id in added {
        project.apply(EditCmd::AddClip { asset_id: id, start_us: None, track_id: None })?;
    }
    crate::validate(&project)?;
    Ok(project)
}

/// The canvas that a project still empty and in the format it was created with takes from its first recording.
pub fn first_canvas(project: &Project, first: &nuzky_engine::model::Asset) -> Option<EditCmd> {
    let created = Project::new("").canvas;
    let untouched = project.assets.is_empty()
        && project.tracks.iter().all(|track| track.clips.is_empty())
        && (project.canvas.width, project.canvas.height) == (created.width, created.height);
    let (width, height) = canvas_for(first.width, first.height);
    (untouched && first.width > 0 && (width, height) != (created.width, created.height)).then_some(EditCmd::SetCanvas {
        width,
        height,
        background: None,
        background_blur: None,
        fps: None,
    })
}

/// The canvas for a picture of this size: a common format of the same shape, or 1080 on its short side.
pub fn canvas_for(width: u32, height: u32) -> (u32, u32) {
    const FORMATS: [(u32, u32); 4] = [(1080, 1920), (1920, 1080), (1080, 1080), (1080, 1350)];
    let ratio = f64::from(width) / f64::from(height.max(1));
    if let Some(&format) = FORMATS.iter().find(|(w, h)| (f64::from(*w) / f64::from(*h) / ratio - 1.0).abs() < 0.02) {
        return format;
    }
    let scale = 1080.0 / f64::from(width.min(height).max(1));
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).clamp(16, 7680) & !1;
    (side(width), side(height))
}

#[cfg(test)]
mod tests {
    #[test]
    fn new_project_from_media_takes_the_format_of_the_first_picture() {
        assert_eq!(super::canvas_for(1080, 1920), (1080, 1920));
        assert_eq!(super::canvas_for(720, 1280), (1080, 1920));
        assert_eq!(super::canvas_for(3840, 2160), (1920, 1080));
        assert_eq!(super::canvas_for(1440, 1800), (1080, 1350));
        // No common format of that shape: its own, 1080 on the short side.
        assert_eq!(super::canvas_for(4032, 3024), (1440, 1080));
        assert_eq!(super::canvas_for(1000, 21), (7680, 1080));
    }
}
