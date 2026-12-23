//! The creator's style, as the app shows and changes it, and learning from what the user does.

use std::path::{Path, PathBuf};

use nuzky_engine::model::ProjectTemplate;
use nuzky_interchange::capcut;
use nuzky_mcp::style::{
    Store, StyleAction, StyleSettings, StyleView, TemplatePreview, TemplateView, TimelinePlan, plan,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, CmdResult, err, jobs};

use nuzky_agent::AgentId;
use nuzky_core::agent_panel::validate_model_effort;
use nuzky_core::style::Changed;
pub use nuzky_core::style::{LEARN_AFTER, learn_edits};
use nuzky_core::style_form::{self, End};

#[tauri::command]
pub async fn style_view() -> CmdResult<StyleView> {
    tauri::async_runtime::spawn_blocking(|| Store::default().view()).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub async fn style_act(action: StyleAction) -> CmdResult<StyleView> {
    tauri::async_runtime::spawn_blocking(move || Store::default().act(action)).await.map_err(err)?.map_err(err)
}

/// EDIT.md as version `index` has it.
#[tauri::command]
pub async fn style_version(index: u64) -> CmdResult<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || Store::default().version_text(index)).await.map_err(err)?.map_err(err)
}

/// Whether the style is one an older Nuzky wrote, for `rewrite_style`.
#[tauri::command]
pub async fn style_is_old() -> CmdResult<bool> {
    let old = tauri::async_runtime::spawn_blocking(|| Store::default().to_rewrite()).await.map_err(err)?;
    old.map(|old| old.is_some()).map_err(err)
}

/// Brings a style an older Nuzky wrote into today's form (`nuzky_core::style_form`), the creator's own rules with the
/// agent and model chosen in the AI panel. The style's own change event shows it.
#[tauri::command]
pub async fn rewrite_style(agent: AgentId, model: Option<String>) -> CmdResult<End> {
    validate_model_effort(model.as_deref(), None)?;
    tauri::async_runtime::spawn_blocking(move || style_form::rewrite(crate::agent_panel::asked(agent, model).as_ref()))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn style_settings() -> CmdResult<StyleSettings> {
    tauri::async_runtime::spawn_blocking(|| Store::default().settings()).await.map_err(err)
}

/// Turning learning from edits off also drops what an edit of an AI's cut would have taught 10 s later.
#[tauri::command]
pub async fn set_style_settings(settings: StyleSettings) -> CmdResult<StyleSettings> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = Store::default();
        store.save_settings(&settings)?;
        anyhow::Ok(store.settings())
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub fn start_style_learning(app: AppHandle, pairs: Vec<jobs::StylePair>) -> CmdResult<String> {
    jobs::start_style_learning(&app, pairs)
}

/// What each timeline file offers to learn from, read at once.
#[tauri::command]
pub async fn style_read_timelines(paths: Vec<String>) -> CmdResult<Vec<TimelinePlan>> {
    tauri::async_runtime::spawn_blocking(move || paths.iter().map(|p| plan(Path::new(p))).collect()).await.map_err(err)
}

/// A CapCut draft as the Learn dialog lists it.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapCutDraft {
    /// The draft's folder.
    pub path: String,
    pub name: String,
    /// Milliseconds since 1970.
    pub modified_ms: i64,
    pub duration_us: Option<i64>,
}

/// CapCut's drafts, newest first: in the folder CapCut keeps them in on this computer, or in
/// `folder`, which may also be one draft's own folder.
#[tauri::command]
pub async fn style_capcut_drafts(folder: Option<String>) -> CmdResult<Vec<CapCutDraft>> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(folder) = folder.map(PathBuf::from).or_else(capcut::default_folder) else { return Vec::new() };
        capcut::drafts(&folder)
            .into_iter()
            .map(|d| CapCutDraft {
                // As a project opened from it names it.
                path: dunce::canonicalize(&d.path).unwrap_or(d.path).display().to_string(),
                name: d.name,
                modified_ms: d.modified_ms,
                duration_us: d.duration_us,
            })
            .collect()
    })
    .await
    .map_err(err)
}

/// The picture CapCut keeps of the draft in the folder `path`, as a PNG data URL, or none.
#[tauri::command]
pub async fn capcut_draft_cover(app: AppHandle, path: String) -> CmdResult<Option<String>> {
    const MAX_COVER: u64 = 16 << 20;
    const HEIGHT: f32 = 360.0;
    let cover = Path::new(&path).join("draft_cover.jpg");
    tauri::async_runtime::spawn_blocking(move || {
        if !std::fs::metadata(&cover).is_ok_and(|m| m.is_file() && m.len() <= MAX_COVER) {
            return Ok(None);
        }
        let asset = nuzky_engine::media::probe(&cover, nuzky_engine::edit::new_id())?;
        crate::thumbs::picture(&app.state::<AppState>().cache_dir, &asset, HEIGHT)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub fn start_timeline_learning(app: AppHandle, paths: Vec<String>) -> CmdResult<String> {
    jobs::start_timeline_learning(&app, paths)
}

/// Makes what the timeline learning job `job_id` learned the style: EDIT.md as the job showed it,
/// so only over the version it was shown over; a style changed since is never replaced unseen.
/// What it learned is kept from then on, as learning from videos keeps it.
#[tauri::command]
pub async fn style_use_learned(app: AppHandle, job_id: String) -> CmdResult<StyleView> {
    let kept = app.state::<AppState>().timeline_lessons.lock().unwrap().clone();
    let (_, evidence, seen) = kept.filter(|(id, ..)| *id == job_id).ok_or("NOT_LEARNED: learn again first")?;
    tauri::async_runtime::spawn_blocking(move || nuzky_core::style::use_learned(&evidence, seen))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Measures a finished video, a file on this computer or a YouTube link, as a template, as a job.
#[tauri::command]
pub fn start_template_learning(app: AppHandle, path: Option<String>, link: Option<String>) -> CmdResult<String> {
    jobs::start_template_learning(&app, path, link)
}

/// What the template job `job_id` measured, once it is done.
#[tauri::command]
pub fn template_view(app: AppHandle, job_id: String) -> Option<TemplateView> {
    let kept = app.state::<AppState>().template.lock().unwrap().clone();
    kept.filter(|(id, _)| *id == job_id).map(|(_, template)| TemplateView::of(&template))
}

fn measured(app: &AppHandle, job_id: &str) -> CmdResult<nuzky_analysis::style::Template> {
    let kept = app.state::<AppState>().template.lock().unwrap().clone();
    kept.filter(|(id, _)| id == job_id).map(|(_, t)| t).ok_or_else(|| "NOT_MEASURED: measure the video again".into())
}

/// EDIT.md as adding the template, without `leave_out`, would make it now.
#[tauri::command]
pub async fn template_preview(app: AppHandle, job_id: String, leave_out: Vec<String>) -> CmdResult<TemplatePreview> {
    let template = measured(&app, &job_id)?;
    tauri::async_runtime::spawn_blocking(move || Store::default().adding_template(&template, &leave_out))
        .await
        .map_err(err)?
        .map_err(err)
}

/// Puts the template's rules, without `leave_out`, into the style, only over the version `seen` the preview showed.
#[tauri::command]
pub async fn template_add_to_style(
    app: AppHandle,
    job_id: String,
    leave_out: Vec<String>,
    seen: u64,
) -> CmdResult<StyleView> {
    let template = measured(&app, &job_id)?;
    tauri::async_runtime::spawn_blocking(move || Store::default().add_template(&template, &leave_out, "", Some(seen)))
        .await
        .map_err(err)?
        .map_err(err)
}

/// The template's rules, without `leave_out`, as the open project keeps them; the UI sets it as an edit.
#[tauri::command]
pub fn template_for_project(app: AppHandle, job_id: String, leave_out: Vec<String>) -> CmdResult<ProjectTemplate> {
    nuzky_mcp::style::project_template(&measured(&app, &job_id)?, &leave_out).map_err(err)
}

/// Tells the UI whenever the style or the Transcript slider's step changes, whoever changes it.
pub fn watch(app: AppHandle) {
    nuzky_core::style::watch(move |changed| {
        let event = match changed {
            Changed::Style => "style-changed",
            Changed::CutLevel => "cut-level-changed",
        };
        app.emit(event, ()).ok();
    });
}
