//! The creator's style, as the app shows and changes it, and learning from what the user does.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use nuzky_analysis::style as learning;
use nuzky_engine::model::ProjectTemplate;
use nuzky_interchange::capcut;
use nuzky_mcp::style::{
    Evidence, Moment, Store, StyleAction, StyleSettings, StyleView, TemplatePreview, TemplateView, TimelinePlan,
    moment, plan,
};
use nuzky_session::host::Host;
use nuzky_session::transcripts::TranscriptStore;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, CmdResult, err, jobs};

/// After the user's last edit of an AI's cut, learning waits this long for the next one.
pub const LEARN_AFTER: Duration = Duration::from_secs(10);

#[tauri::command]
pub async fn style_view() -> CmdResult<StyleView> {
    tauri::async_runtime::spawn_blocking(|| Store::default().view()).await.map_err(err)?.map_err(err)
}

#[tauri::command]
pub async fn style_act(action: StyleAction) -> CmdResult<StyleView> {
    tauri::async_runtime::spawn_blocking(move || Store::default().act(action)).await.map_err(err)?.map_err(err)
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
    tauri::async_runtime::spawn_blocking(move || {
        let sources: Vec<learning::Source> = evidence.iter().map(Evidence::source).collect();
        // One key per recording of a timeline file: "timeline:<file>:<recording>".
        let projects: std::collections::BTreeSet<&str> =
            evidence.iter().map(|e| e.key.rsplit_once(':').map_or(e.key.as_str(), |(file, _)| file)).collect();
        let label = match projects.len() {
            1 => "Learned from 1 project".to_owned(),
            n => format!("Learned from {n} projects"),
        };
        let store = Store::default();
        store.replace(&learning::learned(&sources), &label, Some(seen))?;
        for evidence in &evidence {
            store.keep_evidence(evidence.clone())?;
        }
        store.view()
    })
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

/// Tells the UI whenever the style changes, whoever changes it: the AI panel's agent and other
/// agents (their own processes), learning, `nuzky style learn`, another window or a text editor.
/// A change of the style or of My caption styles, whoever made it, also syncs them with the
/// Nuzky account. A change of the style or of the Transcript slider's step, which an agent can set
/// and the style can suggest, moves the slider. It looks at their files twice a second, a few
/// `stat`s each time.
pub fn watch(app: AppHandle) {
    fn stamp(paths: &[PathBuf]) -> Vec<Option<(SystemTime, u64)>> {
        paths.iter().map(|p| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())))).collect()
    }
    let style = || stamp(&Store::default().files());
    let synced = || {
        let [edit_md, versions, _] = Store::default().files();
        stamp(&[edit_md, versions, nuzky_mcp::caption_styles::path().unwrap_or_default()])
    };
    let cut_level = || {
        let [edit_md, ..] = Store::default().files();
        stamp(&[edit_md, nuzky_mcp::cut_level::path().unwrap_or_default()])
    };
    let spawned = std::thread::Builder::new().name("style-watch".into()).spawn(move || {
        let (mut last, mut last_synced, mut last_level) = (style(), synced(), cut_level());
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let now = style();
            if now != last {
                last = now;
                app.emit("style-changed", ()).ok();
            }
            let now = cut_level();
            if now != last_level {
                last_level = now;
                app.emit("cut-level-changed", ()).ok();
            }
            let now = synced();
            if now != last_synced {
                last_synced = now;
                crate::sync::nudge();
            }
        }
    });
    if let Err(error) = spawned {
        log::error!("Changes of the style made elsewhere will show only when the page opens again: {error}");
    }
}

/// Learns from the project as it is now, after the user edited an AI's cut: what it needs is taken
/// at once, and the rest runs on its own thread, so closing or switching the project never waits.
pub fn learn_edits(host: &Host) {
    let taken = host.session.state().and_then(|s| moment(&host.session, s.project, s.open_run.is_some(), true));
    learn(taken, host.transcripts.clone());
}

/// Works out and keeps what a moment taught, on its own thread. Learning never changes the style
/// itself, so a failure only loses a lesson; the page shows new suggestions through `watch`.
pub fn learn(moment: anyhow::Result<Option<Moment>>, transcripts: TranscriptStore) {
    let learned = move || -> anyhow::Result<()> {
        let Some(moment) = moment? else { return Ok(()) };
        if let Some(evidence) = moment.lesson(&transcripts)? {
            Store::default().keep_evidence(evidence)?;
        }
        Ok(())
    };
    let spawned = std::thread::Builder::new().name("style-learn".into()).spawn(move || {
        if let Err(error) = learned() {
            log::error!("Learning the style failed: {error:#}");
        }
    });
    if let Err(error) = spawned {
        log::error!("Learning the style could not start: {error}");
    }
}
