use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use nuzky_engine::{edit::new_id, recap::RecapOptions};
use nuzky_session::host::Host;
use tauri::{AppHandle, Manager};

use crate::{
    AppState,
    jobs::{Reporter, check_destination, crashed, register, unregister},
};

pub use nuzky_core::recap::RecapInfo;

fn host(app: &AppHandle, expected_epoch: Option<&str>) -> Result<Arc<Host>, String> {
    let state = app.state::<AppState>();
    Ok(crate::lock_session(&state.session, expected_epoch)?.host.clone())
}

#[tauri::command]
pub async fn recap_info(
    app: AppHandle,
    run_id: Option<String>,
    expected_epoch: Option<String>,
) -> Result<RecapInfo, String> {
    let host = host(&app, expected_epoch.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || nuzky_core::recap::info(&host, run_id.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(crate::err)
}

#[tauri::command]
pub async fn start_recap(
    app: AppHandle,
    out: PathBuf,
    run_id: Option<String>,
    end_card: bool,
    replace_existing: bool,
    replace_credits: bool,
    expected_epoch: Option<String>,
) -> Result<String, String> {
    check_destination(&out, replace_existing)?;
    let host = host(&app, expected_epoch.as_deref())?;
    let source = host.clone();
    let (recap, _) = tauri::async_runtime::spawn_blocking(move || nuzky_core::recap::build(&source, run_id.as_deref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(crate::err)?;
    let now = host.session.state().map_err(crate::err)?.project;
    nuzky_core::recap::check_sources(&recap, &now, &out).map_err(crate::err)?;
    if !replace_credits {
        nuzky_core::export::check_credits(&recap.after, &out)?;
    }
    let id = format!("export:{}", new_id());
    let state = app.state::<AppState>();
    let current = crate::lock_session(&state.session, expected_epoch.as_deref())?;
    if !Arc::ptr_eq(&host, &current.host) {
        return Err("EPOCH_CHANGED: another project is open".into());
    }
    let cancel = register(&app, &id).ok_or("An export is already running")?;
    drop(current);
    let cache = app.state::<AppState>().cache_dir.clone();
    let (worker, job_id) = (app.clone(), id.clone());
    let spawned = std::thread::Builder::new().name("recap".into()).spawn(move || {
        let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut rep = Reporter::new(&worker, &job_id, "export", format!("Exporting {name}"));
        let credits = nuzky_core::export::credits_file(&recap.after, &out);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            nuzky_core::recap::render(
                recap,
                &cache,
                &out,
                &RecapOptions { end_card, replace_existing, replace_credits },
                &cancel,
                &mut |p, phase| rep.progress(p, phase),
                &mut || crate::jobs::refresh_mattes(&worker),
            )
        }))
        .unwrap_or_else(|p| Err(crashed(&p)));
        let result = result.map(|note| {
            rep.note(note);
            rep.wrote([out.clone()].into_iter().chain(credits).collect());
            Some(out.to_string_lossy().into_owned())
        });
        rep.finish(result, cancel.load(Ordering::Relaxed));
        unregister(&worker, &job_id);
    });
    if let Err(error) = spawned {
        unregister(&app, &id);
        return Err(error.to_string());
    }
    Ok(id)
}
