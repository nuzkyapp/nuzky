use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

use crate::jobs::JobEvent;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    bytes: u64,
    modified_ms: Option<u64>,
}

/// The file at `path`, as `jobs::check_destination` sees it: anything there, a link included, is in the way.
fn destination(path: &Path) -> Option<Destination> {
    let meta = path.symlink_metadata().ok()?;
    let modified_ms =
        meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
    Some(Destination { bytes: if meta.is_file() { meta.len() } else { 0 }, modified_ms })
}

/// The size and time of what is at `path`, or `None` when nothing is there. `start_export` still refuses it without
/// replacing, for a file that appears after this answer.
#[tauri::command]
pub async fn export_destination(path: String) -> Option<Destination> {
    tauri::async_runtime::spawn_blocking(move || destination(Path::new(&path))).await.ok().flatten()
}

/// The files exports wrote since Nuzky started, the only ones `open_export` opens.
static EXPORTED: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);

fn exported(job: &JobEvent) -> Option<PathBuf> {
    let export = job.kind == "export" || job.id.starts_with("cover-export:");
    (export && job.status == "done").then(|| job.output.as_ref().map(PathBuf::from)).flatten()
}

/// Keeps the file a finished export wrote. The job reporter calls it, not the page, whose events could name any file.
pub(crate) fn remember(job: &JobEvent) {
    if let Some(path) = exported(job) {
        EXPORTED.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(path);
    }
}

/// Opens a file an export wrote in the app the system opens it with. The page cannot open any other file.
#[tauri::command]
pub fn open_export(app: AppHandle, path: String) -> Result<(), String> {
    let known = EXPORTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|set| set.contains(Path::new(&path)));
    if !known {
        return Err("Nuzky opens only the files it exported.".into());
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_is_there() {
        let dir = std::env::temp_dir().join(format!("nuzky-export-destination-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Morning run.mp4");
        assert!(destination(&file).is_none());
        std::fs::write(&file, [0u8; 31]).unwrap();
        let found = destination(&file).unwrap();
        assert_eq!(found.bytes, 31);
        assert!(found.modified_ms.unwrap() > 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_finished_exports_can_be_opened() {
        let job = |id: &str, kind: &'static str, status: &'static str| JobEvent {
            id: id.into(),
            kind,
            label: String::new(),
            status,
            progress: 1.0,
            phase: None,
            message: None,
            output: Some("/videos/run.mp4".into()),
            files: Vec::new(),
        };
        assert_eq!(exported(&job("export:1", "export", "done")), Some(PathBuf::from("/videos/run.mp4")));
        assert_eq!(exported(&job("cover-export:1", "cover", "done")), Some(PathBuf::from("/videos/run.mp4")));
        assert_eq!(exported(&job("export:1", "export", "running")), None);
        assert_eq!(exported(&job("transcript:1", "transcript", "done")), None);
        assert_eq!(exported(&job("cover-pick:1", "cover", "done")), None);
    }
}
