//! What a file dialog of the frontend (src/lib/pick.ts) needs to know before it opens.

use std::path::PathBuf;

use serde::Deserialize;
use tauri::{AppHandle, Manager};

use crate::{CmdResult, err};

#[cfg(target_os = "linux")]
const MISSING: &str = "FILE_DIALOG_MISSING: This system has no window for choosing files. Install the package \
                       xdg-desktop-portal-gtk (on KDE xdg-desktop-portal-kde), log out and in again, then try once more.";

/// What the dialog is for. GTK draws the one for a folder itself when the desktop has none.
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileDialog {
    Files,
    Folder,
    Save,
}

/// The folder a file dialog starts in: `last`, where the person last picked something, while it is there. None leaves it
/// to the system, which remembers the folder itself; only Windows can open the first dialog in System32. Fails where a
/// file dialog would close unseen.
#[tauri::command]
pub async fn file_dialog_start(
    app: AppHandle,
    dialog: FileDialog,
    last: Option<PathBuf>,
) -> CmdResult<Option<PathBuf>> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(target_os = "linux")]
        if dialog != FileDialog::Folder && crate::portal::file_dialog_missing() {
            log::warn!("The desktop portal has no file dialog");
            return Err(MISSING.to_owned());
        }
        #[cfg(target_os = "macos")]
        if dialog != FileDialog::Save {
            crate::file_dialogs::prefer_icons();
        }
        if !cfg!(windows) || dialog == FileDialog::Save {
            return Ok(None);
        }
        let folders = app.path();
        Ok(first_folder([last, folders.video_dir().ok(), folders.home_dir().ok()]))
    })
    .await
    .map_err(err)?
}

fn first_folder(folders: [Option<PathBuf>; 3]) -> Option<PathBuf> {
    folders.into_iter().flatten().find(|folder| folder.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_dialog_starts_where_the_last_one_ended_else_in_videos_else_at_home() {
        let home = std::env::temp_dir().join(format!("nuzky-picker-{}", crate::new_id()));
        let (videos, last) = (home.join("Videos"), home.join("Trip"));
        let start = || first_folder([Some(last.clone()), Some(videos.clone()), Some(home.clone())]);
        assert_eq!(start(), None);
        std::fs::create_dir(&home).unwrap();
        assert_eq!(start().as_ref(), Some(&home));
        std::fs::create_dir(&videos).unwrap();
        assert_eq!(start().as_ref(), Some(&videos));
        std::fs::create_dir(&last).unwrap();
        assert_eq!(start().as_ref(), Some(&last));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
