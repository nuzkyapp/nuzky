//! Pictures and videos the user attaches to a message in the AI panel (`nuzky_core::attachments`) as commands.

use crate::{CmdResult, err, store};
use nuzky_core::attachments::{self, Attachment};
use std::path::PathBuf;

/// A file the user chose with +.
#[tauri::command]
pub async fn agent_attach_file(path: String) -> CmdResult<Attachment> {
    tauri::async_runtime::spawn_blocking(move || attachments::attach_file(&store::cache_dir(), &PathBuf::from(path)))
        .await
        .map_err(err)?
}

/// An attached file's picture for the panel to show larger, as a data URL.
#[tauri::command]
pub async fn agent_attachment_picture(path: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || attachments::picture_url(&store::cache_dir(), &PathBuf::from(path)))
        .await
        .map_err(err)?
        .map_err(err)
}

/// What the user pasted, as the request's body; `x-name` is its file name, URI-encoded.
#[tauri::command]
pub async fn agent_attach_pasted(request: tauri::ipc::Request<'_>) -> CmdResult<Attachment> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Paste the picture again.".into());
    };
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| percent_encoding::percent_decode_str(v).decode_utf8().ok().map(String::from));
    let bytes = bytes.clone();
    tauri::async_runtime::spawn_blocking(move || {
        attachments::attach_pasted(&store::data_dir(), &store::cache_dir(), name, &bytes)
    })
    .await
    .map_err(err)?
}
