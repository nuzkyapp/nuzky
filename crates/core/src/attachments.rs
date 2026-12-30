//! Pictures and videos the user attaches to a message in the AI panel: from a file they chose, or
//! pasted, which Nuzky keeps in its own data since the clipboard has no file to point at.

use crate::thumbs;
use nuzky_engine::model::{Asset, AssetKind};
use nuzky_engine::thumbnail::ImageKind;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What an attachment shows.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Video,
}

/// A picture or video attached to a message, by its file.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub path: String,
    pub kind: AttachmentKind,
    pub name: String,
    /// A small PNG data URL the panel shows.
    #[serde(default)]
    pub preview: Option<String>,
    /// How long a video is; missing for a picture, and in chats saved before it was kept.
    #[serde(default)]
    pub duration_us: Option<i64>,
}

/// About what the models look at closely; a larger picture only costs more of the user's plan.
const MODEL_SIDE: u32 = 1568;
const PREVIEW_HEIGHT: f32 = 128.0;

/// The file at `path` as an attachment called `name`, once Nuzky can read its picture.
pub fn attach(cache: &Path, path: &Path, name: String) -> Result<Attachment, String> {
    let asset = nuzky_engine::media::probe(path, String::new())
        .map_err(|_| format!("{name} isn't a picture or video Nuzky can read."))?;
    let kind = match asset.kind {
        AssetKind::Image => AttachmentKind::Image,
        AssetKind::Video => AttachmentKind::Video,
        AssetKind::Audio => return Err(format!("{name} has no picture. Attach a picture or a video.")),
    };
    let preview = thumbs::picture(cache, &asset, PREVIEW_HEIGHT).unwrap_or_else(|error| {
        log::warn!("No preview of the attachment {}: {error:#}", path.display());
        None
    });
    let duration_us = (kind == AttachmentKind::Video).then_some(asset.duration_us);
    Ok(Attachment { path: path.to_string_lossy().into_owned(), kind, name, preview, duration_us })
}

/// A file the user chose, named by its file name.
pub fn attach_file(cache: &Path, path: &Path) -> Result<Attachment, String> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    attach(cache, path, name)
}

/// What the user pasted, kept in Nuzky's data under `data_dir` since the clipboard has no file to point at, and
/// removed again when it is not a picture or video Nuzky can read. `name` is its file name, if it has one.
pub fn attach_pasted(data_dir: &Path, cache: &Path, name: Option<String>, bytes: &[u8]) -> Result<Attachment, String> {
    let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Pasted image.png".into());
    // FFmpeg tells the format by the content; the extension only names the file.
    let extension = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| e.len() <= 8 && e.bytes().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("png")
        .to_ascii_lowercase();
    let dir = data_dir.join("attachments");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.{extension}", uuid::Uuid::new_v4()));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    let attached = attach(cache, &path, name);
    if attached.is_err() {
        let _ = std::fs::remove_file(&path);
    }
    attached
}

/// The picture as the agent gets it: a JPEG no larger than the models look at, turned the way Nuzky shows
/// it, in the cache under the file it was made from, so sending it again reuses it.
pub fn model_image(cache: &Path, path: &Path) -> anyhow::Result<PathBuf> {
    use nuzky_session::hash::{FNV_OFFSET, hash_bytes};
    let meta = std::fs::metadata(path)?;
    let mtime = meta.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let mut hash = FNV_OFFSET;
    hash_bytes(&mut hash, path.as_os_str().as_encoded_bytes());
    hash_bytes(&mut hash, &meta.len().to_le_bytes());
    hash_bytes(&mut hash, &mtime.to_le_bytes());
    let out = cache.join("attachments").join(format!("{hash:016x}.jpg"));
    if out.is_file() {
        return Ok(out);
    }
    let asset: Asset = nuzky_engine::media::probe(path, String::new())?;
    let (rgba, width, height) = thumbs::frame(cache, &asset, asset.height.max(1) as f32, MODEL_SIDE)?
        .ok_or_else(|| anyhow::anyhow!("No picture"))?;
    let bytes = nuzky_engine::thumbnail::encode_rgba(&rgba, width, height, ImageKind::Jpeg)?;
    std::fs::create_dir_all(out.parent().unwrap())?;
    nuzky_engine::replace::write_whole(&out, bytes)?;
    Ok(out)
}

/// The picture as the agent gets it, as a data URL, for the panel to show larger than its preview.
pub fn picture_url(cache: &Path, path: &Path) -> anyhow::Result<String> {
    use base64::Engine;
    let jpeg = std::fs::read(model_image(cache, path)?)?;
    Ok(format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)))
}
