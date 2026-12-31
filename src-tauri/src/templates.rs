//! Templates as commands: the home screen's Templates page, Save as template and new projects made from one.

use std::path::{Path, PathBuf};

use nuzky_core::templates as core;
use nuzky_engine::Project;
use nuzky_mcp::templates::{self, EmptyClip, TemplateInfo, TemplatePlan};
use tauri::{AppHandle, Manager};

use crate::library::key;
use crate::{AppState, CmdResult, Snapshot, err, store};

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> CmdResult<T> + Send + 'static) -> CmdResult<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(err)?
}

/// The project at `path` as it is now, with the open one's latest edits.
fn project_at(app: &AppHandle, path: &str) -> CmdResult<Project> {
    let state = app.state::<AppState>();
    let open = {
        let current = state.session.lock().unwrap();
        key(&current.path) == key(Path::new(path))
    };
    if open {
        return state.project();
    }
    let project = store::load(Path::new(path)).map_err(err)?;
    nuzky_session::network::check(&project).map_err(err)?;
    Ok(project)
}

#[tauri::command]
pub async fn list_templates() -> CmdResult<Vec<TemplateInfo>> {
    blocking(|| Ok(templates::list())).await
}

/// The picture of a template's card as a data URL; `None` when it cannot be drawn.
#[tauri::command]
pub async fn template_poster(app: AppHandle, id: String) -> CmdResult<Option<String>> {
    blocking(move || core::poster(&app.state::<AppState>().library, &id).map_err(err)).await
}

/// What saving the project at `path` as a template would keep and leave out.
#[tauri::command]
pub async fn template_plan(app: AppHandle, path: String) -> CmdResult<TemplatePlan> {
    blocking(move || templates::plan(&project_at(&app, &path)?).map_err(err)).await
}

/// Keeps the project at `path` as a template with the clips `empty` as its empty shots; TEMPLATE_EXISTS while the name
/// is taken and `replace` is not set.
#[tauri::command]
pub async fn save_template(
    app: AppHandle,
    path: String,
    name: String,
    empty: Vec<EmptyClip>,
    replace: bool,
) -> CmdResult<TemplateInfo> {
    log::info!(target: "action", "save a template");
    blocking(move || {
        let project = project_at(&app, &path)?;
        core::save(&app.state::<AppState>().library, project, &name, &empty, replace).map_err(err)
    })
    .await
}

/// A new project of the template, opened at once with its shots empty.
#[tauri::command]
pub async fn new_project_from_template(
    app: AppHandle,
    id: String,
    team: Option<String>,
    account: Option<String>,
) -> CmdResult<Snapshot> {
    log::info!(target: "action", "new project from a template");
    let (cache, work) = (app.state::<AppState>().cache_dir.clone(), nuzky_core::teams::Work::start());
    let mut project = blocking(move || {
        let timeline = templates::timeline_with_songs(&id, &cache, || work.stopped());
        timeline.and_then(templates::project).map_err(err)
    })
    .await?;
    let team = nuzky_core::teams::mark(account.as_deref(), team.as_deref()).map_err(err)?;
    nuzky_core::teams::made_for(&mut project, team);
    crate::open_created(&app, store::new_project_path(), &project)
}

#[tauri::command]
pub async fn import_template(path: String) -> CmdResult<TemplateInfo> {
    log::info!(target: "action", "open a template file");
    blocking(move || templates::import(Path::new(&path)).map_err(err)).await
}

/// Writes the template to `path`, which the user chose in the system's save panel.
#[tauri::command]
pub async fn export_template(id: String, path: String) -> CmdResult<()> {
    log::info!(target: "action", "save a template to a file");
    blocking(move || templates::export(&id, &PathBuf::from(path)).map_err(err)).await
}

#[tauri::command]
pub async fn rename_template(id: String, name: String) -> CmdResult<TemplateInfo> {
    blocking(move || templates::rename(&id, &name).map_err(err)).await
}

#[tauri::command]
pub async fn trash_template(id: String) -> CmdResult<()> {
    log::info!(target: "action", "move a template to the Trash");
    blocking(move || {
        for file in templates::files(&id).map_err(err)? {
            crate::library::to_trash(&file).map_err(err)?;
        }
        Ok(())
    })
    .await
}
