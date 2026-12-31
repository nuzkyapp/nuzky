//! The home screen's library in the app (`nuzky_core::library`): its commands, and the system Trash the projects go to.

use std::path::Path;

use anyhow::Result;
use nuzky_core::library::{Collection, DeletedCollection, Listing, ProjectPoster, Said, Shell};
use nuzky_engine::Project;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{AppState, CmdResult, err, store};

pub use nuzky_core::library::{Library, UNTITLED, key};

/// The library of the app, whose posters are kept in Nuzky's cache.
pub fn new() -> Library {
    Library::new(Shell {
        cache: store::cache_dir(),
        chats_dir: Some(crate::agent_panel::chats_dir),
        to_trash: |_, path| to_trash(path),
        remove_empty: true,
        forget_names: crate::telemetry::forget_names,
    })
}

fn current_path(state: &AppState) -> String {
    key(&state.session.lock().unwrap().path)
}

#[tauri::command]
pub async fn library(app: AppHandle) -> CmdResult<Listing> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let current = current_path(&state);
        state.library.list(&current)
    })
    .await
    .map_err(err)
}

#[tauri::command]
pub async fn project_poster(app: AppHandle, path: String) -> CmdResult<Option<ProjectPoster>> {
    tauri::async_runtime::spawn_blocking(move || app.state::<AppState>().library.poster(Path::new(&path)))
        .await
        .map_err(err)?
        .map_err(err)
}

/// The frame a card of the timeline would show, as it is now; null when it cannot be drawn.
#[tauri::command]
pub async fn export_picture(app: AppHandle, timeline_id: String, expected_epoch: String) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let host = crate::lock_session(&state.session, Some(&expected_epoch))?.host.clone();
        let project = host.session.state_on(&timeline_id).map_err(err)?.project;
        Ok(state.library.picture_url(project))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn search_said(app: AppHandle, query: String, collection: Option<String>) -> CmdResult<Said> {
    tauri::async_runtime::spawn_blocking(move || app.state::<AppState>().library.search(&query, collection.as_deref()))
        .await
        .map_err(err)
}

/// For a project that is not open here; the open one is renamed through the editor.
#[tauri::command]
pub async fn rename_project(app: AppHandle, path: String, name: String) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if key(Path::new(&path)) == current_path(&state) {
            return Err("Rename the open project in the editor.".to_string());
        }
        state.library.rename(Path::new(&path), &name).map_err(err)
    })
    .await
    .map_err(err)?
}

/// For a project that is not open here; the open one changes through `set_project_team`.
#[tauri::command]
pub async fn make_project_personal(app: AppHandle, path: String) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        if key(Path::new(&path)) == current_path(&state) {
            return Err("The open project changes in the editor.".to_string());
        }
        state.library.make_personal(Path::new(&path)).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn duplicate_project(app: AppHandle, path: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let open = {
            let current = state.session.lock().unwrap();
            (key(&current.path) == key(Path::new(&path))).then(|| state_project(&current)).transpose()?
        };
        state.library.duplicate(Path::new(&path), open).map_err(err)
    })
    .await
    .map_err(err)?
}

fn state_project(current: &crate::OpenSession) -> CmdResult<Project> {
    current.host.session.state().map(|s| s.project).map_err(err)
}

#[tauri::command(async)]
pub fn trash_projects(app: AppHandle, state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<()> {
    let current = current_path(&state);
    let failed = move |message| {
        app.emit("trash-failed", message).ok();
    };
    state.library.trash(paths.clone(), &current, failed).map_err(err)?;
    crate::nearby::trashed(&paths);
    Ok(())
}

#[tauri::command]
pub fn restore_projects(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<()> {
    state.library.restore(&paths).map_err(err)?;
    crate::nearby::restored(&paths);
    Ok(())
}

#[tauri::command]
pub fn create_collection(state: State<'_, AppState>, name: String) -> CmdResult<Collection> {
    state.library.create_collection(&name).map_err(err)
}

#[tauri::command]
pub fn rename_collection(state: State<'_, AppState>, id: String, name: String) -> CmdResult<()> {
    state.library.rename_collection(&id, &name).map_err(err)
}

#[tauri::command]
pub fn delete_collection(state: State<'_, AppState>, id: String) -> CmdResult<DeletedCollection> {
    state.library.delete_collection(&id).map_err(err)
}

#[tauri::command]
pub fn restore_collection(state: State<'_, AppState>, deleted: DeletedCollection) -> CmdResult<()> {
    state.library.restore_collection(deleted).map_err(err)
}

#[tauri::command]
pub fn set_collection(state: State<'_, AppState>, paths: Vec<String>, collection: Option<String>) -> CmdResult<()> {
    state.library.set_collection(&paths, collection.as_deref()).map_err(err)
}

/// The system Trash. The UI flows on macOS and Windows use the Trash of their own home, since Finder and the
/// Recycle Bin would put their projects in the person's own.
pub(crate) fn to_trash(path: &Path) -> Result<()> {
    #[cfg(all(any(target_os = "macos", windows), debug_assertions))]
    if crate::preview_window::flow() {
        use anyhow::Context;
        let trash = std::env::home_dir().context("no home folder")?.join(".Trash");
        std::fs::create_dir_all(&trash)?;
        return Ok(std::fs::rename(path, trash.join(path.file_name().context("the path has no file name")?))?);
    }
    #[cfg(target_os = "linux")]
    if nuzky_agent::sandbox().is_some() {
        return crate::portal::trash(path);
    }
    Ok(trash::delete(path)?)
}
