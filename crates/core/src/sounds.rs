//! The sound library as the editor uses it: the one-clip project a sound plays from before it is added, the edits
//! that add it, and the Freesound and YouTube settings. Searching and downloading live in `nuzky_mcp::sounds`, shared
//! with agents.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Result, ensure};
use nuzky_engine::Project;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::model::{Asset, AssetKind};
use nuzky_mcp::sounds;
use serde::Serialize;

/// The asset id of the sound a preview plays.
const PREVIEW: &str = "sound-preview";

/// A project of only the sound in the file `path`, to play it apart from the open project, once its sound is
/// decoded into the cache; and how long it is.
pub fn preview_project(path: &Path, cache: &Path, stop: &AtomicBool) -> Result<(Project, i64)> {
    let asset = nuzky_engine::media::probe(path, PREVIEW.into())?;
    ensure!(asset.kind == AssetKind::Audio, "SOUND_UNAVAILABLE: this file is not a sound");
    nuzky_engine::audio::ensure_pcm(cache, &asset, |_| nuzky_session::jobs::check_cancel(stop))?;
    let mut project = Project::new("Preview");
    let duration_us = asset.duration_us;
    project.apply(EditCmd::AddAssets { assets: vec![asset] })?;
    project.apply(EditCmd::AddClip { asset_id: PREVIEW.into(), start_us: Some(0), track_id: None })?;
    Ok((project, duration_us))
}

/// The asset of the project that already is the library's sound `id`, which adding it again places another clip of.
pub fn existing(project: &Project, id: &str) -> Option<String> {
    sounds::existing(&project.assets, id).map(|a| a.id.clone())
}

/// The edits that add a sound at `start_us` on a sound track as one undo step: a clip of the project's `existing`
/// asset, or of the `downloaded` one, which joins the project with it.
pub fn add_edits(existing: Option<String>, downloaded: Option<Asset>, start_us: i64) -> Vec<EditCmd> {
    with_asset(existing, downloaded, |asset_id| EditCmd::AddClip {
        asset_id,
        start_us: Some(start_us.max(0)),
        track_id: None,
    })
}

/// The edits that put a sound in the clip `clip_id` in place of its own as one undo step: the project's `existing`
/// asset, or the `downloaded` one, which joins the project with it.
pub fn replace_edits(existing: Option<String>, downloaded: Option<Asset>, clip_id: String) -> Vec<EditCmd> {
    with_asset(existing, downloaded, |asset_id| EditCmd::ReplaceClip { clip_id, asset_id, source_in_us: None })
}

fn with_asset(
    existing: Option<String>,
    downloaded: Option<Asset>,
    edit: impl FnOnce(String) -> EditCmd,
) -> Vec<EditCmd> {
    let asset_id = existing.or_else(|| downloaded.as_ref().map(|a| a.id.clone())).unwrap_or_default();
    let mut cmds: Vec<EditCmd> =
        downloaded.into_iter().map(|asset| EditCmd::AddAssets { assets: vec![asset] }).collect();
    cmds.push(edit(asset_id));
    cmds
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundSettings {
    freesound: bool,
    has_key: bool,
    youtube_rights: bool,
}

pub fn settings() -> SoundSettings {
    let settings = sounds::settings();
    SoundSettings {
        freesound: settings.freesound,
        has_key: !settings.freesound_key.is_empty(),
        youtube_rights: settings.youtube_rights,
    }
}

/// `key` replaces the stored Freesound key; None keeps it, empty removes it. The key never comes back.
pub fn set_settings(freesound: bool, key: Option<String>) -> Result<SoundSettings> {
    let mut settings = sounds::settings();
    settings.freesound = freesound;
    if let Some(key) = key {
        settings.freesound_key = key;
    }
    sounds::save_settings(&settings)?;
    Ok(self::settings())
}

/// The user read the notice that the rights to music from YouTube links are theirs to check.
pub fn confirm_youtube_rights() -> Result<SoundSettings> {
    sounds::confirm_youtube_rights()?;
    Ok(settings())
}
