//! The optional Nuzky account (`nuzky_core::account`): the commands behind Settings › Account. The
//! frontend gets the status only, never a token.

use nuzky_account::{Provider, Status};
use nuzky_core::account;
use tauri::AppHandle;

use crate::{CmdResult, err};

/// The account; with `renew`, its tokens renewed when they are about to expire, and then synced.
#[tauri::command]
pub async fn account_status(renew: bool) -> CmdResult<Status> {
    tauri::async_runtime::spawn_blocking(move || account::status(renew).map_err(err)).await.map_err(err)?
}

/// Opens the browser to sign in and answers once it came back, was cancelled or timed out.
#[tauri::command]
pub async fn account_sign_in(app: AppHandle, provider: Provider, another_account: bool) -> CmdResult<Status> {
    let cancel = account::begin_sign_in();
    tauri::async_runtime::spawn_blocking(move || {
        account::sign_in(provider, another_account, cancel, |url| crate::chatgpt::open_browser(&app, url)).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub fn account_cancel_sign_in() {
    account::cancel_sign_in();
}

#[tauri::command]
pub async fn account_sign_out() -> CmdResult<Status> {
    tauri::async_runtime::spawn_blocking(|| account::account().sign_out().map_err(err)).await.map_err(err)?
}

/// Opens the account's page in the browser, where the user changes their name or password or deletes the account.
#[tauri::command]
pub fn account_manage(app: AppHandle) -> CmdResult<()> {
    crate::chatgpt::open_browser(&app, &account::account().manage_url()).map_err(err)
}
