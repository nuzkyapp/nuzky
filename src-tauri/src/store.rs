//! Project files on disk. Every edit is saved automatically shortly after it happens.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::SystemTime;

use anyhow::{Context, Result};
use nuzky_engine::Project;
use nuzky_session::{Mode, ProjectSession, SessionEvent};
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

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("nuzky")
}

#[cfg_attr(test, derive(ts_rs::TS))]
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
    let _lock = nuzky_session::lock_project(path, true)?;
    save(path, project)
}

/// Writes through a temporary file so a crash never leaves a half-written project.
pub fn save(path: &Path, project: &Project) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    nuzky_session::save_project(path, project)
}

pub fn new_project_path() -> PathBuf {
    projects_dir().join(format!("{}.{EXTENSION}", nuzky_engine::edit::new_id()))
}

pub fn list() -> Vec<ProjectSummary> {
    list_in(&projects_dir())
}

pub(crate) fn list_in(dir: &Path) -> Vec<ProjectSummary> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_session_owns_lock_and_reports_busy_projects() {
        let _children = crate::CHILD_SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let dir = std::env::temp_dir().join(format!("nuzky-store-{}", nuzky_engine::edit::new_id()));
        let path = dir.join("project.nuzky");
        let project = Project::new("Lock test");
        create(&path, &project).unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let desktop = open(&path, Some(tx.clone())).unwrap();
        assert!(ProjectSession::open(&path, Mode::Write, None).is_err());
        assert!(ProjectSession::open(&path, Mode::ReadOnly, None).is_ok());
        assert_eq!(load(&path).unwrap(), project);
        assert_eq!(list_in(&dir)[0].name, project.name);
        drop(desktop);
        let agent = ProjectSession::open(&path, Mode::Write, None).unwrap();
        assert_eq!(
            open(&path, Some(tx)).err().unwrap().to_string(),
            "This project is open in another Nuzky window or an AI agent is editing it. Close it there first."
        );
        drop(agent);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
