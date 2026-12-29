//! What Nuzky keeps on disk, by group, and clearing the groups Nuzky makes again on its own. Clearing touches only the
//! named folders of Nuzky's cache, never source media, projects or the data folder. It keeps what the open project
//! uses, so the preview, waveforms and filmstrips go on as they were, and leaves work another Nuzky process is doing.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use nuzky_engine::model::{Asset, AssetKind};
use nuzky_session::{store, used};
use serde::{Deserialize, Serialize};

/// The prepared 48 kHz sound with its peaks, loudness blocks, voice and background, cleaned and
/// echo-free versions, and downloaded sounds
/// not added yet.
const SOUND: &[&str] = &["pcm", "stems", "voice", "dereverb", "sounds", "speech"];
/// Preview copies of heavy video, filmstrips, outlines of the person and of objects, measured eyes and camera motion, cover masks, project cards,
/// pictures sent to agents and what agents are told the files show.
const PICTURES: &[&str] =
    &["proxy", "strips", "matte", "object", "eyes", "motion", "masks", "posters", "samples", "attachments", "looks"];
const YOUTUBE: &[&str] = &["youtube"];
/// The sharper copies of enhanced clips, apart as they are large and take minutes to make again.
const ENHANCED: &[&str] = &["enhanced"];
/// A file being written is never removed under its writer; one left from a crash goes once it is this old.
const UNFINISHED_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// What Nuzky prepares from a project's media, each file named after the one it was made from (`media::file_key`). One
/// with another name, as the phone's filmstrips have, stays until the cache is cleared.
const PREPARED: &[&str] =
    &["pcm", "stems", "voice", "dereverb", "proxy", "strips", "matte", "held", "object", "eyes", "motion", "enhanced"];
/// How long what was prepared for a deleted project stays, so one put back soon opens as it was.
const UNUSED_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// How long a preview copy stays after the last project that shows its video was open (`nuzky_engine::proxy::used`).
const COPY_UNUSED_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// All preview copies together take at most this, about three hours of video, and at most a tenth of the disk space
/// there would be without them.
const COPIES_AT_MOST: u64 = 20_000_000_000;
/// A copy used this recently may be open in another Nuzky process, as one an agent runs.
const COPY_IN_USE: Duration = Duration::from_secs(60 * 60);

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum StorageGroupId {
    Sound,
    Pictures,
    Youtube,
    Enhanced,
    Models,
    Data,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StorageGroup {
    pub id: StorageGroupId,
    pub bytes: u64,
    /// Part of `bytes` that Clear keeps, as the open project uses it.
    pub kept_bytes: u64,
    /// Why Clear cannot run now, as a sentence that says what to do.
    pub blocked: Option<String>,
    /// The folder, for Show in folder: the data folder and the models.
    pub path: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsage {
    pub groups: Vec<StorageGroup>,
}

/// One measure or clear at a time, so two clicks never walk the same folders at once.
static WALK: Mutex<()> = Mutex::new(());

/// Why each group cannot be cleared now, as a sentence that says what to do; the first one of a group is shown.
pub type Blocked = Vec<(StorageGroupId, String)>;

/// What may be using the cache now, as the app sees it.
pub struct Busy<'a> {
    /// The AI is editing the open project.
    pub editing: bool,
    /// The kinds of the jobs that run, of the app and of the agents.
    pub jobs: &'a [String],
    /// A sound is downloading.
    pub downloading_sound: bool,
    /// Video from YouTube is open.
    pub youtube_open: bool,
}

/// Why each group cannot be cleared while `busy`.
pub fn blocked(busy: &Busy) -> Blocked {
    let mut blocked = Vec::new();
    if busy.editing {
        let reason = "Wait for the AI to finish editing. It may be using these files.";
        blocked.extend(
            [StorageGroupId::Sound, StorageGroupId::Pictures, StorageGroupId::Youtube, StorageGroupId::Enhanced]
                .map(|g| (g, reason.into())),
        );
    }
    for group in [StorageGroupId::Sound, StorageGroupId::Pictures, StorageGroupId::Enhanced] {
        if let Some(reason) = job_blocks(group, busy.jobs) {
            blocked.push((group, reason));
        }
    }
    if busy.downloading_sound {
        blocked.push((StorageGroupId::Sound, "Wait for the sound to finish downloading.".into()));
    }
    if busy.youtube_open {
        let reason = "Close Video from YouTube first. It uses these downloads.";
        blocked.extend([StorageGroupId::Youtube, StorageGroupId::Sound].map(|g| (g, reason.into())));
    }
    blocked
}

/// `STORAGE_BUSY:` with what to wait for, when something uses `group` now.
pub fn check_free(group: StorageGroupId, blocked: &Blocked) -> std::result::Result<(), String> {
    match blocked.iter().find(|(id, _)| *id == group) {
        Some((_, reason)) => Err(format!("STORAGE_BUSY: {reason}")),
        None => Ok(()),
    }
}

/// What Nuzky keeps, by group, with what Clear keeps and why it cannot clear a group now.
pub fn measure_all(cache: &Path, blocked: &Blocked, keep: &[String]) -> StorageUsage {
    let _walk = WALK.lock().unwrap();
    usage(cache, blocked, keep)
}

/// Clears `group` but what `keep` names and what is still being written, and returns the usage after it. Files
/// another program holds open, as Windows refuses to remove, stay and are still counted.
pub fn clear_group(cache: &Path, group: StorageGroupId, blocked: &Blocked, keep: &[String]) -> StorageUsage {
    let (folders, name) = match group {
        StorageGroupId::Sound => (SOUND, "sound"),
        StorageGroupId::Pictures => (PICTURES, "pictures"),
        StorageGroupId::Youtube => (YOUTUBE, "youtube"),
        StorageGroupId::Enhanced => (ENHANCED, "enhanced"),
        StorageGroupId::Models | StorageGroupId::Data => (&[][..], ""),
    };
    let _walk = WALK.lock().unwrap();
    clear(cache, folders, keep);
    log::info!(target: "action", "storage cleared {name}");
    usage(cache, blocked, keep)
}

/// Clears every folder of `cache`, a cache that holds only what Nuzky makes again, by the rules `clear_group` keeps;
/// the files at its top, such as the log, stay. Refused with `STORAGE_BUSY:` while anything blocks a group.
pub fn clear_whole(cache: &Path, blocked: &Blocked, keep: &[String], left: &[&str]) -> std::result::Result<(), String> {
    if let Some((_, reason)) = blocked.first() {
        return Err(format!("STORAGE_BUSY: {reason}"));
    }
    let _walk = WALK.lock().unwrap();
    let folders: Vec<String> = std::fs::read_dir(cache)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|folder| !left.contains(&folder.as_str()))
        .collect();
    clear(cache, &folders.iter().map(String::as_str).collect::<Vec<_>>(), keep);
    Ok(())
}

/// Removes what Nuzky prepared from media of projects deleted in Nuzky, once no project was seen using that media for
/// `UNUSED_AGE`, and files a crash left unfinished; answers the bytes that came free. Any project of `listed`, and any
/// other opened on this computer, that names the media keeps it, in an unfinished AI edit or an earlier version too, and
/// one that is away or damaged keeps what it was seen to use. Nothing goes while one of `listed` is neither readable nor
/// recorded.
pub fn sweep(cache: &Path, listed: impl FnOnce() -> Result<Vec<PathBuf>>) -> Result<u64> {
    let _walk = WALK.lock().unwrap();
    let now = SystemTime::now();
    let older = |at: SystemTime, age| now.duration_since(at).is_ok_and(|passed| passed > age);
    let mut prepared = Vec::new();
    let mut freed = 0;
    let mut remove = |path: &Path, bytes: u64| match std::fs::remove_file(path) {
        Ok(()) => freed += bytes,
        Err(error) => log::warn!("Kept {}: {error}", path.display()),
    };
    for folder in PREPARED {
        walk(&cache.join(folder), &mut |path, meta| {
            let (name, Ok(made)) = (name_of(path), meta.modified()) else { return };
            match Prepared::of(&name) {
                Some(Prepared::Unfinished) if older(made, UNFINISHED_AGE) => remove(path, meta.len()),
                Some(Prepared::From(source)) => prepared.push((path.to_owned(), meta.len(), made, source.to_owned())),
                _ => {}
            }
        });
    }
    let notes = used::notes(cache);
    if !notes.iter().any(|note| older(note.at, UNUSED_AGE)) {
        return Ok(freed);
    }
    let used = in_use(&listed()?, &used::records(cache))?;
    for used::Note { media, at, projects } in &notes {
        if used.contains(media) || projects.iter().any(|project| project.exists()) {
            used::still_used(cache, media)?;
        } else if older(*at, UNUSED_AGE) {
            let ours = prepared.iter().filter(|(_, _, made, source)| source == media && made <= at);
            ours.for_each(|(path, bytes, ..)| remove(path, *bytes));
            used::forget(cache, media);
        }
    }
    Ok(freed)
}

/// Removes the preview copies no project used for `COPY_UNUSED_AGE`, then the longest unused ones while all of them take
/// more than their share of the disk; answers the bytes that came free. `keep` gives the names the open project uses
/// (`kept`), asked again before each removal as another project may open meanwhile, and `None` when that is not known,
/// which ends the removing. Copies being made or used within the last hour stay, as do those from a time ahead of the
/// clock.
pub fn trim_copies(cache: &Path, keep: impl Fn() -> Option<Vec<String>>) -> u64 {
    let copies = cache.join("proxy");
    let free = crate::speech::free_bytes(&copies).unwrap_or(u64::MAX / 2);
    trim(&copies, |all| COPIES_AT_MOST.min((free + all) / 10), keep)
}

fn trim(copies: &Path, at_most: impl Fn(u64) -> u64, keep: impl Fn() -> Option<Vec<String>>) -> u64 {
    let _walk = WALK.lock().unwrap();
    let now = SystemTime::now();
    let mut found = Vec::new();
    walk(copies, &mut |path, meta| {
        let (name, Ok(used)) = (name_of(path), meta.modified()) else { return };
        if matches!(Prepared::of(&name), Some(Prepared::From(_))) {
            found.push((used, path.to_owned(), meta.len()));
        }
    });
    found.sort();
    let all: u64 = found.iter().map(|(.., bytes)| bytes).sum();
    let (at_most, mut freed) = (at_most(all), 0);
    for (used, path, bytes) in found {
        let unused = now.duration_since(used).unwrap_or_default();
        if unused < COPY_IN_USE || (unused < COPY_UNUSED_AGE && all - freed <= at_most) {
            break;
        }
        let Some(keep) = keep() else { break };
        let name = name_of(&path);
        if protected(copies, &keep).iter().any(|kept| name.starts_with(kept.as_str())) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => freed += bytes,
            Err(error) => log::warn!("Kept {}: {error}", path.display()),
        }
    }
    if freed > 0 {
        log::info!("freed {freed} bytes of preview copies unused for the longest");
    }
    freed
}

/// All media the projects use, by its `path_key`.
fn in_use(listed: &[PathBuf], records: &[used::Record]) -> Result<used::Media> {
    let mut used = used::Media::new();
    for project in listed.iter().chain(records.iter().map(|record| &record.project)) {
        let (media, whole) = used::media_of(project);
        used.extend(media);
        if !whole {
            let canonical = dunce::canonicalize(project).unwrap_or_else(|_| project.clone());
            let record = records.iter().find(|record| record.project == *project || record.project == canonical);
            let record = record.with_context(|| format!("{} cannot be read", project.display()))?;
            used.extend(record.media.iter().cloned());
        }
    }
    Ok(used)
}

/// What the name of a file in the folders of `PREPARED` says, exactly as Nuzky writes it.
enum Prepared<'a> {
    /// Made from the media with this `path_key`.
    From(&'a str),
    /// Being written, or left by a crash.
    Unfinished,
}

impl<'a> Prepared<'a> {
    fn of(name: &'a str) -> Option<Self> {
        // As in the name the Finder gives a copy.
        if name.contains(' ') {
            return None;
        }
        const ENDINGS: [&str; 8] = ["f32", "peaks", "blocks", "mp4", "png", "bin", "gain", "json"];
        let mut parts = name.trim_start_matches('.').split('.');
        // The sound's name starts with the id of the media in the project.
        let source = parts.next().and_then(source_of).or_else(|| parts.next().and_then(source_of));
        match (name.rsplit('.').next()?, source) {
            ("part", source) if source.is_some() || name.starts_with(".nuzky-") => Some(Self::Unfinished),
            (ending, Some(source)) if ENDINGS.contains(&ending) => Some(Self::From(source)),
            _ => None,
        }
    }
}

/// The `path_key` that ends `part` when it is a whole `media::file_key`: size, time and path, or `missing` and path.
fn source_of(part: &str) -> Option<&str> {
    let (revision, source) = part.rsplit_once('-')?;
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let time = |text: &str| text == "unknown" || digits(text.strip_prefix("pre").unwrap_or(text));
    let known = revision == "missing" || revision.split_once('-').is_some_and(|(size, at)| digits(size) && time(at));
    let key = source.len() == 16 && source.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    (known && key).then_some(source)
}

/// Whether a job of `kind` may read or write the group. A kind not named here may use every group, so a new kind of job
/// is safe before anyone thinks of it.
fn uses(kind: &str, group: StorageGroupId) -> bool {
    match kind {
        "speech-model" | "models" | "vision-models" | "separation-model" | "enhance-model" | "object-model"
        | "voice-model" | "own-voice" | "screen-recording" | "voiceover" | "signIn" | "account" | "soundSearch"
        | "library" => false,
        "audio" | "split" | "split-sound" | "speech" | "voice" | "dereverb" | "level" => group == StorageGroupId::Sound,
        "enhance" | "enhance-look" | "cover-mask" | "cover-pick" | "faces" | "reframe" | "follow" => {
            group != StorageGroupId::Sound
        }
        "proxy" | "matte" | "object" | "glance" | "eyes" | "stabilize" | "posters" | "thumbs" | "still"
        | "filmstrip" | "map" => group == StorageGroupId::Pictures,
        _ => true,
    }
}

/// A running job that may read or write the group, named in the words the UI uses.
fn job_blocks(group: StorageGroupId, kinds: &[String]) -> Option<String> {
    let kind = kinds.iter().find(|kind| uses(kind, group))?;
    let uses = match group {
        StorageGroupId::Sound => "the prepared sound",
        StorageGroupId::Enhanced => "these copies",
        _ => "these pictures",
    };
    let what = match kind.as_str() {
        "export" | "cover-export" => "the export",
        "captions" | "transcript" | "transcription" => "speech recognition",
        "style" => "learning your style",
        "audio" | "split" | "split-sound" | "speech" | "voice" | "dereverb" | "level" => {
            "Nuzky to finish preparing the sound"
        }
        "proxy" => "the preview copy of your video",
        "object" => "Nuzky to finish following the object",
        "matte" | "glance" | "cover-mask" | "cover-pick" => "Nuzky to finish finding the person",
        "eyes" => "Nuzky to finish measuring the eyes",
        "stabilize" => "Nuzky to finish measuring the camera's motion",
        "enhance" | "enhance-look" => "Nuzky to finish enhancing",
        "map" => "Nuzky to finish looking at your videos",
        "posters" | "thumbs" | "still" | "filmstrip" => "Nuzky to finish drawing the pictures",
        _ => "the analysis",
    };
    let wait =
        if what.starts_with("Nuzky") { format!("Wait for {what}") } else { format!("Wait for {what} to finish") };
    Some(format!("{wait}. It uses {uses}."))
}

/// The start of every cache file name made from the assets: their sound by id and file revision, their preview copy
/// and person outlines by file revision. Both come from the engine's own paths, so they follow its naming.
pub fn kept(cache: &Path, assets: &[Asset]) -> Vec<String> {
    let stem = |path: &Path| path.file_stem().map(|s| s.to_string_lossy().into_owned());
    let mut keep = Vec::new();
    for asset in assets {
        if let Some(stem) = stem(&nuzky_engine::audio::pcm_path(cache, asset)) {
            keep.push(format!("{stem}."));
        }
        if asset.kind != AssetKind::Audio {
            let proxy = nuzky_engine::proxy::proxy_path(cache, Path::new(&asset.path));
            // The file's revision, before the proxy's version; mattes start with it too.
            if let Some(key) = proxy.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('.').next()) {
                keep.push(format!("{key}."));
            }
        }
    }
    keep
}

fn usage(cache: &Path, blocked: &[(StorageGroupId, String)], keep: &[String]) -> StorageUsage {
    let reason = |id| blocked.iter().find(|(group, _)| *group == id).map(|(_, reason)| reason.clone());
    let cleared = |id, folders: &[&str]| {
        let (bytes, kept_bytes) = measure(cache, folders, keep);
        StorageGroup { id, bytes, kept_bytes, blocked: reason(id), path: None }
    };
    // The folders themselves may be links (a moved Library folder); what is inside them is walked without following any.
    let real = |dir: PathBuf| dunce::canonicalize(&dir).unwrap_or(dir);
    let data = real(store::data_dir());
    let models = real(nuzky_analysis::models_dir());
    let whole = |id, dir: &Path, bytes| StorageGroup {
        id,
        bytes,
        kept_bytes: 0,
        blocked: None,
        path: Some(dir.to_string_lossy().into_owned()),
    };
    let models_bytes = size(&models);
    // The models live inside the data folder and have a group of their own.
    let data_bytes = size(&data).saturating_sub(if models.starts_with(&data) { models_bytes } else { 0 });
    StorageUsage {
        groups: vec![
            cleared(StorageGroupId::Sound, SOUND),
            cleared(StorageGroupId::Pictures, PICTURES),
            cleared(StorageGroupId::Youtube, YOUTUBE),
            cleared(StorageGroupId::Enhanced, ENHANCED),
            whole(StorageGroupId::Models, &models, models_bytes),
            whole(StorageGroupId::Data, &data, data_bytes),
        ],
    }
}

/// Bytes in `folders` of the cache, and those of them clearing keeps.
fn measure(cache: &Path, folders: &[&str], keep: &[String]) -> (u64, u64) {
    let (mut bytes, mut kept) = (0, 0);
    for folder in folders {
        walk(&cache.join(folder), &mut |path, meta| {
            bytes += meta.len();
            if keep.iter().any(|p| name_of(path).starts_with(p.as_str())) {
                kept += meta.len();
            }
        });
    }
    (bytes, kept)
}

/// Removes every file in `folders` of the cache but those starting with a `keep` prefix, those whose lock another
/// writer holds, lock files and files still being written. Errors leave a file where it is.
fn clear(cache: &Path, folders: &[&str], keep: &[String]) {
    let now = SystemTime::now();
    for folder in folders {
        let root = cache.join(folder);
        let protected = protected(&root, keep);
        let mut dirs = Vec::new();
        walk_with_dirs(&root, &mut dirs, &mut |path, meta| {
            let name = name_of(path);
            let unfinished = (name.contains(".part") || name.ends_with(".tmp"))
                && meta
                    .modified()
                    .ok()
                    .and_then(|at| now.duration_since(at).ok())
                    .is_none_or(|age| age < UNFINISHED_AGE);
            if name.ends_with(".lock") || unfinished || protected.iter().any(|p| name.starts_with(p.as_str())) {
                return;
            }
            if let Err(error) = std::fs::remove_file(path) {
                log::warn!("Kept {}: {error}", path.display());
            }
        });
        // Deepest first; the folders themselves stay, as writers expect them.
        for dir in dirs.iter().rev() {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

/// `keep`, and the start of the files whose lock in `dir` is held, by a job of this app or another Nuzky process.
/// A lock `X.f32.lock` guards `X.f32` and what is made beside it, as its peaks `X.p1.peaks`.
fn protected(dir: &Path, keep: &[String]) -> Vec<String> {
    let mut protected = keep.to_vec();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(target) = name.strip_suffix(".lock") else { continue };
        let Ok(lock) = std::fs::File::options().read(true).write(true).open(entry.path()) else { continue };
        if let Err(std::fs::TryLockError::WouldBlock) = lock.try_lock() {
            let stem = Path::new(target).file_stem().map_or(target.into(), |s| s.to_string_lossy().into_owned());
            protected.push(stem);
        }
    }
    protected
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The bytes of every file under `dir`.
pub fn size(dir: &Path) -> u64 {
    let mut bytes = 0;
    walk(dir, &mut |_, meta| bytes += meta.len());
    bytes
}

fn walk(dir: &Path, file: &mut impl FnMut(&Path, &std::fs::Metadata)) {
    walk_with_dirs(dir, &mut Vec::new(), file);
}

/// Calls `file` with every regular file under `dir`, adding the folders under it to `dirs`. Links are neither followed
/// nor reported, so nothing outside `dir` is reached; nor is `dir` itself when it is a link.
fn walk_with_dirs(dir: &Path, dirs: &mut Vec<PathBuf>, file: &mut impl FnMut(&Path, &std::fs::Metadata)) {
    if !std::fs::symlink_metadata(dir).is_ok_and(|meta| meta.is_dir()) {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        let path = entry.path();
        if kind.is_dir() {
            dirs.push(path.clone());
            walk_with_dirs(&path, dirs, file);
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
        {
            file(&path, &meta);
        }
    }
}

#[cfg(test)]
mod tests {
    use nuzky_engine::media::path_key;

    use super::*;

    fn write(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn clearing_keeps_the_open_project_and_work_in_progress_and_never_leaves_the_cache() {
        let root = std::env::temp_dir().join(format!("storage-{}", nuzky_engine::edit::new_id()));
        let cache = root.join("cache");
        let outside = root.join("Videos/take.mov");
        write(&outside, 100);
        let open = Asset {
            id: "talk".into(),
            name: "take.mov".into(),
            path: outside.to_string_lossy().into_owned(),
            duration_us: 1_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            ..Asset::default()
        };
        let keep = kept(&cache, std::slice::from_ref(&open));
        let pcm = nuzky_engine::audio::pcm_path(&cache, &open);
        let peaks = nuzky_engine::audio::peaks_for(&pcm);
        let cleaned = nuzky_engine::voice::path_for(&cache, &pcm);
        let proxy = nuzky_engine::proxy::proxy_path(&cache, Path::new(&open.path));
        for kept in [&pcm, &peaks, &cleaned, &proxy] {
            write(kept, 10);
        }
        let other = cache.join("pcm/old.123-456-0000000000000000.v4.f32");
        let other_peaks = cache.join("pcm/old.123-456-0000000000000000.v4.p1.peaks");
        let poster = cache.join("posters/0011223344556677-1.png");
        let video = cache.join("youtube/abc/picture.mp4");
        for gone in [&other, &other_peaks, &poster, &video] {
            write(gone, 1000);
        }
        // Another Nuzky process extracts this sound now, into a part file beside it.
        let busy = cache.join("pcm/busy.9-9-0000000000000000.v4.f32");
        write(&busy.with_extension("p1.peaks"), 7);
        write(&cache.join("pcm/.nuzky-pcm-x.part"), 7);
        let lock = std::fs::File::create(cache.join("pcm/busy.9-9-0000000000000000.v4.f32.lock")).unwrap();
        lock.lock().unwrap();
        // The build scripts' folder in ~/.cache/nuzky on Linux, and a link out of the cache.
        write(&cache.join("deps/ffmpeg/lib.a"), 100);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, cache.join("pcm/link.f32")).unwrap();

        let (bytes, kept_bytes) = measure(&cache, SOUND, &keep);
        assert_eq!((bytes, kept_bytes), (2000 + 30 + 14, 30), "the sound group counts its own files only");
        let looks = cache.join("looks/other.v1.json");
        write(&looks, 7);
        clear(&cache, SOUND, &keep);
        clear(&cache, PICTURES, &keep);
        clear(&cache, YOUTUBE, &keep);

        for gone in [&other, &other_peaks, &poster, &video, &looks] {
            assert!(!gone.exists(), "{} stayed", gone.display());
        }
        assert!(!cache.join("youtube/abc").exists(), "an emptied folder stayed");
        for stays in [&pcm, &peaks, &cleaned, &proxy] {
            assert!(stays.exists(), "the open project's {} went", stays.display());
        }
        assert!(busy.with_extension("p1.peaks").exists(), "the peaks another process writes went");
        assert!(cache.join("pcm/.nuzky-pcm-x.part").exists(), "a file being written went");
        assert!(cache.join("deps/ffmpeg/lib.a").exists() && outside.exists(), "a file outside the groups went");
        #[cfg(unix)]
        assert!(std::fs::symlink_metadata(cache.join("pcm/link.f32")).is_ok() && outside.exists());
        assert_eq!(measure(&cache, SOUND, &keep).0, 30 + 14);
        drop(lock);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Preparing an hour of sound or an enhanced copy again takes minutes, and a file of the user's is lost for good.
    #[test]
    fn sweeping_removes_only_what_was_made_for_deleted_projects() {
        let root = std::env::temp_dir().join(format!("sweep-{}", nuzky_engine::edit::new_id()));
        let cache = root.join("cache");
        let old = SystemTime::now() - UNUSED_AGE - UNFINISHED_AGE;
        let set_back = |path: &Path| {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_times(std::fs::FileTimes::new().set_modified(old)).unwrap();
        };
        let made = |file: String| {
            let path = cache.join(file);
            write(&path, 10);
            set_back(&path);
            path
        };
        let from = |folder: &str, media: &str| {
            made(format!("{folder}/9-9-{}.0.v1.{}", path_key(media), if folder == "proxy" { "mp4" } else { "bin" }))
        };
        let json = |media: &str| format!(r#"{{"assets": [{{"path": "{media}"}}]}}"#);
        let project = |name: &str, media: &str| {
            let path = root.join(name);
            write(&path, 0);
            std::fs::write(&path, json(media)).unwrap();
            path
        };
        let deleted = project("deleted.nuzky", "/gone.mov");
        let all = ["/listed.mov", "/by-ai.mov", "/version.mov", "/outside.mov", "/away.mov", "/damaged.mov"];
        std::fs::write(store::sidecar(&deleted, ".checkpoint.json"), json("/gone-too.mov")).unwrap();
        let versions = all.map(|media| format!(r#"{{"index":1,"project":{}}}"#, json(media))).join("\n");
        std::fs::write(store::sidecar(&deleted, nuzky_session::HISTORY_SUFFIX), versions).unwrap();
        let listed = project("listed.nuzky", "/listed.mov");
        std::fs::write(store::sidecar(&listed, ".checkpoint.json"), json("/by-ai.mov")).unwrap();
        std::fs::write(store::sidecar(&listed, nuzky_session::HISTORY_SUFFIX), json("/version.mov") + "\n").unwrap();
        let open = |path: &Path| used::record(&cache, path, &nuzky_engine::Project::new("x"));
        let outside = project("outside.nuzky", "/outside.mov");
        let away = project("away.nuzky", "/away.mov");
        let damaged = project("damaged.nuzky", "/damaged.mov");
        [&outside, &away, &damaged].into_iter().for_each(|path| open(path));
        std::fs::remove_file(&away).unwrap();
        std::fs::write(&damaged, r#"{"assets": ["#).unwrap();

        let gone = [from("proxy", "/gone.mov"), from("matte", "/gone-too.mov"), made("pcm/.nuzky-pcm-x.part".into())];
        let stays = [
            all.map(|media| from("matte", media)).to_vec(),
            vec![
                from("proxy", "/no-project-was-seen-with-it.mov"),
                made(format!("proxy/clip-{}.mp4", path_key("/gone.mov"))),
                made(format!("proxy/9-9-{}.mov", path_key("/gone.mov"))),
                made(format!("proxy/9-9-{}.v3 copy.mp4", path_key("/gone.mov"))),
                made("proxy/film.mov.part".into()),
                made("enhanced/speed".into()),
            ],
        ]
        .concat();
        let sweep = || sweep(&cache, || Ok(vec![listed.clone(), damaged.clone()]));
        used::deleted(&cache, &deleted).unwrap();
        assert_eq!(sweep().unwrap(), 10, "only what the crash left goes in the first two weeks");
        used::notes(&cache).iter().for_each(|note| set_back(&cache.join("used/deleted").join(&note.media)));
        let unknown = super::sweep(&cache, || Ok(vec![root.join("never-seen.nuzky")]));
        assert!(unknown.is_err() && gone[0].exists());
        assert_eq!(sweep().unwrap(), 0, "a deleted project that is back uses its media again");
        std::fs::remove_file(&deleted).unwrap();
        used::notes(&cache).iter().for_each(|note| set_back(&cache.join("used/deleted").join(&note.media)));
        assert_eq!(sweep().unwrap(), 20);
        assert!(!gone.iter().any(|path| path.exists()));
        for path in stays {
            assert!(path.exists(), "{} went", path.display());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A copy that goes while its project is open makes the preview stutter, and anything else in the folder may be the
    /// user's.
    #[test]
    fn trimming_removes_the_longest_unused_preview_copies_but_none_in_use_and_nothing_else() {
        let root = std::env::temp_dir().join(format!("trim-{}", nuzky_engine::edit::new_id()));
        let copies = root.join("proxy");
        let made = |name: String, days: u64| {
            let path = copies.join(name);
            write(&path, 10);
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60)).unwrap();
            path
        };
        let copy = |media: &str, days| made(format!("9-9-{}.v2.mp4", path_key(media)), days);
        let (forgotten, open, older) = (copy("/forgotten.mov", 40), copy("/open.mov", 50), copy("/older.mov", 5));
        let (newer, now) = (copy("/newer.mov", 2), copy("/now.mov", 0));
        let foreign = [made("holiday.mp4".into(), 90), made(format!("9-9-{} copy.v2.mp4", path_key("/a.mov")), 90)];
        let keep = || Some(vec![format!("9-9-{}.", path_key("/open.mov"))]);

        assert_eq!(trim(&copies, |_| 1000, || None), 0, "nothing goes while the open project is not known");
        assert_eq!(trim(&copies, |_| 1000, keep), 10, "with room for all, only what was long unused goes");
        assert!(!forgotten.exists() && open.exists() && older.exists());
        assert_eq!(trim(&copies, |_| 30, keep), 10, "over the limit, the longest unused goes first");
        assert!(!older.exists() && newer.exists());
        let making = std::fs::File::create(copies.join(format!("{}.lock", name_of(&newer)))).unwrap();
        making.lock().unwrap();
        assert_eq!(trim(&copies, |_| 0, keep), 0, "the open project's, one being made and one just used stay");
        drop(making);
        assert_eq!(trim(&copies, |_| 0, keep), 10);
        assert!(open.exists() && now.exists() && !newer.exists());
        assert!(foreign.iter().all(|path| path.exists()));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
