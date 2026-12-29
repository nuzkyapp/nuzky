//! The person's projects on their other devices (`nuzky_core::nearby`): the commands behind Your phone, the home
//! screen's copying line and the project another device edits, and the code a phone signs in with.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use nuzky_account::{Account, CodeState};
use nuzky_core::library::{Library, key};
use nuzky_core::nearby::{self, Nearby, Place, Removed, Status};
use nuzky_session::host::Host;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::{AppState, CmdResult, err};

struct Computer(AppHandle);

impl Place for Computer {
    fn account(&self) -> Account {
        nuzky_core::account::account()
    }

    fn library(&self) -> Arc<Library> {
        self.0.state::<AppState>().library.clone()
    }

    fn open(&self) -> Option<Arc<Host>> {
        Some(self.0.state::<AppState>().session.lock().unwrap().host.clone()).filter(|host| !host.session.read_only())
    }

    fn changed(&self) {
        self.0.emit("nearby-changed", nearby::nearby().map(|nearby| nearby.status()).unwrap_or_default()).ok();
    }

    fn projects_changed(&self) {
        self.0.emit("nearby-projects", ()).ok();
    }

    fn trash(&self, path: &Path) -> Result<()> {
        let state = self.0.state::<AppState>();
        let current = key(&state.session.lock().unwrap().path);
        if key(path) == current {
            // The window opens another project first, unless the person is in this one.
            self.0.emit("nearby-leave", &current).ok();
            anyhow::bail!("OPEN_HERE: the project is open on the computer");
        }
        let name = nuzky_session::store::load(path).map(|project| project.name).unwrap_or_default();
        let failed = state.library.trash_now(&[key(path)], &current)?;
        anyhow::ensure!(failed.is_empty(), "{}", failed.join(" "));
        self.0.emit("nearby-trashed", name).ok();
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<()> {
        self.trash(path)
    }

    fn hold(&self, _: &str, _: bool) {}
}

pub fn start(app: AppHandle) {
    nearby::start(Computer(app));
}

/// The projects at `paths` go to the Trash here and on the person's phone.
pub fn trashed(paths: &[String]) {
    if let Some(nearby) = nearby::nearby() {
        nearby.removed(&paths.iter().map(PathBuf::from).collect::<Vec<_>>(), Removed::Everywhere);
    }
}

pub fn restored(paths: &[String]) {
    if let Some(nearby) = nearby::nearby() {
        nearby.restored(&paths.iter().map(PathBuf::from).collect::<Vec<_>>());
    }
}

fn with<T>(work: impl FnOnce(&Nearby) -> T) -> CmdResult<T> {
    nearby::nearby().map(|nearby| work(nearby)).ok_or_else(|| "Nuzky is still starting".into())
}

#[tauri::command(async)]
pub fn nearby_status() -> Status {
    nearby::nearby().map(|nearby| nearby.fresh_status()).unwrap_or_default()
}

/// The picture of a project that is on its way here, as a data URL.
#[tauri::command(async)]
pub fn nearby_poster(id: String) -> CmdResult<Option<String>> {
    with(|nearby| nearby.poster(&id).map(|png| format!("data:image/png;base64,{}", BASE64_STANDARD.encode(png))))
}

/// Stops copying, or goes on with it.
#[tauri::command(async)]
pub fn nearby_copy(on: bool) -> CmdResult<()> {
    with(|nearby| nearby.copy(on))
}

/// Takes the open project back from the device that edits it.
#[tauri::command(async)]
pub fn nearby_edit_here() -> CmdResult<()> {
    log::info!(target: "action", "edit the project here again");
    with(Nearby::edit_here)
}

/// The code a phone signs in with.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCode {
    id: String,
    /// What the code holds, as a QR code: an SVG document.
    qr: String,
    #[cfg_attr(test, ts(type = "number"))]
    expires_in: u64,
}

/// A new code for a phone to sign in to this account with; none when signed out.
#[tauri::command]
pub async fn phone_code() -> CmdResult<Option<PhoneCode>> {
    tauri::async_runtime::spawn_blocking(|| {
        let Some(code) = nuzky_core::account::phone_code().map_err(err)? else { return Ok(None) };
        let qr = crate::remote::qr(&code.url)?;
        #[cfg(debug_assertions)]
        if let Some(path) = std::env::var_os("NUZKY_TEST_PHONE_CODE") {
            std::fs::write(path, &code.url).map_err(err)?;
        }
        Ok(Some(PhoneCode { id: code.id, qr, expires_in: code.expires_in }))
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn phone_code_state(id: String) -> CmdResult<CodeState> {
    tauri::async_runtime::spawn_blocking(move || nuzky_core::account::account().code_state(&id).map_err(err))
        .await
        .map_err(err)?
}

#[tauri::command]
pub async fn account_options() -> CmdResult<nuzky_account::Options> {
    tauri::async_runtime::spawn_blocking(|| nuzky_core::account::account().options().map_err(err)).await.map_err(err)?
}
