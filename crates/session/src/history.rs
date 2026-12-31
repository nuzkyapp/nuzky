//! Versions of the project, kept in `<project>.history.jsonl` beside it so they outlive the session.
//! A version is the project after one step: an agent's run, one of the user's edits (a whole drag or
//! typing burst), an undo, a redo or a restore. Its hash is the SHA-256 of the project's compact JSON.
//! The file holds one version per line and grows by appending; a line leaves out a project an earlier
//! line holds. Once it holds twice what is kept, it is written again with only the kept versions.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::{
    Project,
    edit::{EditCmd, SplitLayout},
    format::{self, Migration},
    model::{ReelStatus, WordCorrection},
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

use super::*;

pub const HISTORY_SUFFIX: &str = ".history.jsonl";
/// The newest versions kept.
pub const MAX_VERSIONS: usize = 200;
/// Project JSON kept over all versions, each distinct project counted once.
pub const MAX_BYTES: usize = 32 << 20;
/// A longer file is not ours to read; it is started anew.
const READ_LIMIT: u64 = 4 * MAX_BYTES as u64;
/// Hex digits of a hash shown; `undo_to` takes any prefix of four or more.
const SHORT: usize = 12;

#[derive(Clone, Debug, Serialize)]
pub struct VersionInfo {
    /// Stays with the version across restarts and as older versions go.
    pub index: u64,
    pub hash: String,
    pub label: String,
    /// Unix time in milliseconds.
    pub at_ms: u64,
    /// The agent's run that made it; none for the user's own steps.
    pub run_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HistoryList {
    /// The hash of the project as it is now; a version with it is the current one.
    pub current_hash: String,
    /// Newest first.
    pub versions: Vec<VersionInfo>,
    /// Older versions kept but not listed.
    pub older: usize,
}

#[derive(Clone, Debug)]
pub enum Target {
    Index(u64),
    /// A prefix of the hash.
    Hash(String),
}

#[derive(Clone, Debug, Serialize)]
pub struct Restored {
    #[serde(flatten)]
    pub stamp: Stamp,
    pub restored: VersionInfo,
    /// False when the project already was that version.
    pub changed: bool,
}

#[derive(Clone)]
struct Version {
    index: u64,
    hash: String,
    label: String,
    at_ms: u64,
    run_id: Option<String>,
    /// The first run of the undo step its run joined, when that is another one.
    since: Option<String>,
    /// The project as Nuzky made it from another one (`keep_made`).
    made: bool,
    /// Kept beside the project, which never was it (`keep_beside`).
    beside: bool,
    /// The timeline a version kept beside the project is of; putting it in leaves the others as they are.
    timeline: Option<String>,
    json: Arc<str>,
}

impl Version {
    fn info(&self) -> VersionInfo {
        VersionInfo {
            index: self.index,
            hash: self.hash[..SHORT].to_owned(),
            label: self.label.clone(),
            at_ms: self.at_ms,
            run_id: self.run_id.clone(),
        }
    }
}

/// How the project as it is now came about, until it is kept as a version.
pub(crate) struct Tip {
    pub label: String,
    pub run_id: Option<String>,
    /// The first run of the undo step its run joined, when that is another one.
    pub since: Option<String>,
    /// When it last changed the project.
    pub at_ms: u64,
}

impl Tip {
    pub(crate) fn new(label: impl Into<String>, run_id: Option<String>) -> Self {
        Self { label: label.into(), run_id, since: None, at_ms: now_ms() }
    }

    pub(crate) fn user(label: impl Into<String>) -> Self {
        Self::new(label, None)
    }
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub(crate) enum Write {
    Append(String),
    Replace(String),
}

#[derive(Default)]
pub(crate) struct History {
    versions: Vec<Version>,
    pub(crate) tip: Option<Tip>,
    next: u64,
    /// Hashes whose project the file holds, so a later line may leave it out.
    stored: HashSet<String>,
    lines: usize,
    bytes: usize,
    /// Set when the file is torn or a write failed: the next write replaces it whole.
    pub(crate) broken: Arc<AtomicBool>,
}

#[derive(Serialize)]
struct LineOut<'a> {
    index: u64,
    hash: &'a str,
    label: &'a str,
    at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    made: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    beside: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<&'a str>,
}

#[derive(Deserialize)]
struct Line<'a> {
    index: u64,
    hash: String,
    label: String,
    at_ms: u64,
    #[serde(default)]
    run_id: Option<String>,
    #[serde(default)]
    since: Option<String>,
    #[serde(default)]
    made: bool,
    #[serde(default)]
    beside: bool,
    #[serde(default)]
    timeline: Option<String>,
    #[serde(borrow, default)]
    project: Option<&'a RawValue>,
}

/// The project as a version keeps it, the same whichever of its timelines is open.
fn kept_json(project: &Project) -> serde_json::Result<String> {
    serde_json::to_string(project.settled().as_ref())
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn line(version: &Version, with_project: bool) -> String {
    let meta = LineOut {
        index: version.index,
        hash: &version.hash,
        label: &version.label,
        at_ms: version.at_ms,
        run_id: version.run_id.as_deref(),
        since: version.since.as_deref(),
        made: version.made,
        beside: version.beside,
        timeline: version.timeline.as_deref(),
    };
    let mut line = serde_json::to_string(&meta).expect("plain fields serialize");
    if with_project {
        // Verbatim, so the bytes read back are the bytes hashed.
        line.pop();
        line.push_str(",\"project\":");
        line.push_str(&version.json);
        line.push('}');
    }
    line.push('\n');
    line
}

/// What a batch of edits did, for the log: each command's type with its number and yes-or-no fields, never text.
pub(crate) fn action(cmds: &[EditCmd]) -> String {
    let mut commands: Vec<String> = cmds
        .iter()
        .take(5)
        .map(|cmd| {
            let value = serde_json::to_value(cmd).unwrap_or_default();
            let mut line = value["type"].as_str().unwrap_or("edit").to_owned();
            let fields = value.as_object().into_iter().flatten().filter(|(_, v)| v.is_number() || v.is_boolean());
            for (key, value) in fields.take(6) {
                line.push_str(&format!(" {key}={value}"));
            }
            line
        })
        .collect();
    if cmds.len() > 5 {
        commands.push(format!("+{} more", cmds.len() - 5));
    }
    commands.join(", ")
}

#[cfg(test)]
#[test]
fn action_summary_omits_private_text_and_limits_fields_and_commands() {
    let command = |value| serde_json::from_value::<EditCmd>(value).unwrap();
    let split = command(serde_json::json!({"type":"splitClip", "clipId":"private", "atUs":12400000}));
    let track = command(serde_json::json!({"type":"updateTrack", "trackId":"private", "muted":true}));
    let text = command(serde_json::json!({"type":"renameProject", "name":"private title"}));
    let assets = command(serde_json::json!({"type":"addAssets", "assets":[]}));
    assert_eq!(
        action(&[split, track, text, assets]),
        "splitClip atUs=12400000, updateTrack muted=true, renameProject, addAssets"
    );
    let many = command(serde_json::json!({
        "type":"updateClip", "clipId":"private", "text":"secret caption", "background":{"type":"none"},
        "volume":0.5, "speed":2.0, "keepPitch":true, "fadeInUs":100,
        "fadeOutUs":200, "cleanVoice":false, "dereverb":0.5, "normalize":true
    }));
    let line = action(&vec![many; 7]);
    assert_eq!(line.matches("updateClip").count(), 5);
    assert!(line.ends_with(", +2 more"));
    for cmd in line.split(", ").take(5) {
        assert_eq!(cmd.matches('=').count(), 6);
    }
    assert!(!line.contains("private") && !line.contains("secret"));
    assert_eq!(action(&[]), "");
}

/// Whether the file is a voiceover Nuzky recorded or read aloud, by the whole name it gives one, `voiceover-` and 12
/// hex digits, in whatever folder: a project copied to another device keeps the name and no more.
pub fn is_voiceover(path: &Path) -> bool {
    let id = path.file_stem().and_then(|stem| stem.to_str()).and_then(|stem| stem.strip_prefix("voiceover-"));
    let made = path.extension().is_some_and(|x| x == "wav" || x == "flac");
    made && id.is_some_and(|id| id.len() == 12 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// What a batch of the user's edits did, named by its first command.
pub(crate) fn label(cmds: &[EditCmd]) -> &'static str {
    let Some(cmd) = cmds.iter().find(|c| !matches!(c, EditCmd::OpenTimeline { .. })) else { return "Edit" };
    // Motion from the inspector first clears the keyframes it replaces.
    if cmds.iter().any(|c| matches!(c, EditCmd::ApplyMotion { .. })) {
        return "Motion";
    }
    // A sticker the project did not have yet comes after the import of its picture.
    if cmds.iter().any(|c| matches!(c, EditCmd::AddSticker { .. })) {
        return "Sticker";
    }
    // A template goes in together with the shots that fill it.
    if cmds.iter().any(|c| matches!(c, EditCmd::UseTemplate { .. })) {
        return "Use a template";
    }
    // So does media picked to replace a clip.
    if cmds.iter().any(|c| matches!(c, EditCmd::ReplaceClip { .. })) {
        return "Replace clip";
    }
    // A cut to the beat first keeps the song's track in place.
    if cmds.iter().any(|c| matches!(c, EditCmd::ReplaceMainClips { .. })) {
        return "Cut to beat";
    }
    // Speech goes in with its file, and often with captions.
    if cmds.iter().any(|c| matches!(c, EditCmd::AddAssets { assets } if assets.iter().any(|a| a.speech.is_some()))) {
        return "Read aloud";
    }
    // A dub plays on a copy of the timeline.
    if matches!(cmd, EditCmd::DuplicateTimeline { .. }) && cmds.iter().any(|c| matches!(c, EditCmd::AddAssets { .. })) {
        return "Dub";
    }
    // A recorded take goes on the timeline together with its file.
    if let [EditCmd::AddAssets { assets }, EditCmd::AddClip { .. }] = cmds
        && let [asset] = &assets[..]
        && is_voiceover(Path::new(&asset.path))
    {
        return "Voiceover";
    }
    // Choosing a take brings back the cuts holding it and cuts the other takes.
    if matches!(cmd, EditCmd::RestoreSpeechCuts { .. }) && cmds.iter().any(|c| matches!(c, EditCmd::CutSpeech { .. })) {
        return "Choose take";
    }
    // Selected main-track clips dragged together go in one at a time, and their transitions are set again after.
    if cmds.len() > 1 && matches!(cmd, EditCmd::MoveClip { .. }) {
        return "Move clips";
    }
    match cmd {
        EditCmd::AddSticker { .. } => "Sticker",
        EditCmd::AddAssets { .. } => "Import media",
        EditCmd::RemoveAsset { .. } => "Remove media",
        EditCmd::AddClip { .. } => "Add clip",
        EditCmd::ReplaceClip { .. } => "Replace clip",
        EditCmd::RelinkAssets { .. } => "Relink media",
        EditCmd::AddText { .. } => "Add text",
        EditCmd::AddPictureInPicture { .. } => "Picture in picture",
        EditCmd::AddOverlay { .. } => "Overlay",
        EditCmd::AddAdjustment { .. } => "Adjustment layer",
        EditCmd::AddShape { kind, .. } => kind.name(),
        EditCmd::AddGraphic { .. } => "Graphic",
        EditCmd::UpdateGraphic { .. } => "Change graphic",
        EditCmd::SplitScreen { layout: SplitLayout::PictureInPicture, .. } => "Picture in picture",
        EditCmd::SplitScreen { .. } => "Split screen",
        EditCmd::SetLayout { .. } => "Layout",
        EditCmd::MoveClip { .. } => "Move clip",
        EditCmd::MoveClips { .. } => "Move clips",
        EditCmd::TrimClip { .. } => "Trim clip",
        EditCmd::SplitClip { .. } => "Split",
        EditCmd::FreezeFrame { .. } => "Freeze frame",
        EditCmd::DeleteClips { .. } => "Delete",
        EditCmd::UpdateClip { speed, keep_pitch, reverse, ramp, .. }
            if speed.is_some() || keep_pitch.is_some() || reverse.is_some() || ramp.is_some() =>
        {
            "Speed"
        }
        EditCmd::UpdateClip { volume: Some(_), .. } => "Volume",
        EditCmd::UpdateClip { .. } => "Change clip",
        EditCmd::SetAnimation { .. } | EditCmd::SetLoop { .. } => "Animation",
        EditCmd::SetTransition { .. } => "Transition",
        EditCmd::SetKeyframes { .. } => "Keyframes",
        EditCmd::SetEffects { .. } => "Effects",
        EditCmd::DuplicateClip { .. } => "Duplicate",
        EditCmd::DuplicateAsLayer { .. } => "Duplicate as layer",
        EditCmd::PasteClips { .. } => "Paste",
        EditCmd::ReplaceMainClips { .. } => "Cut to beat",
        EditCmd::PasteAttributes { .. } => "Paste attributes",
        EditCmd::DetachAudio { .. } => "Detach audio",
        EditCmd::UpdateTrack { locked: Some(true), .. } => "Lock track",
        EditCmd::UpdateTrack { locked: Some(false), .. } => "Unlock track",
        EditCmd::SplitSound { .. } => "Split voice and background",
        EditCmd::ReplaceSpeech { .. } => "Change speech",
        EditCmd::UpdateTrack { .. } => "Change track",
        EditCmd::RestyleTrack { style: None, .. } => "Move text",
        EditCmd::RestyleTrack { .. } => "Restyle text",
        EditCmd::SetCanvas { fps: Some(_), .. } => "Change quality",
        EditCmd::SetCanvas { .. } => "Change format",
        EditCmd::AddCaptions { translation: Some(_), .. } => "Translate captions",
        EditCmd::AddCaptions { .. } => "Add captions",
        EditCmd::ReplaceCaptions { .. } => "Replace captions",
        EditCmd::RippleDeleteRanges { .. } | EditCmd::CutSpeech { .. } => "Cut",
        EditCmd::RestoreSpeechCuts { ids } if ids.len() == 1 => "Restore cut",
        EditCmd::RestoreSpeechCuts { .. } => "Restore cuts",
        EditCmd::SpeedUpRanges { .. } => "Speed up",
        EditCmd::RenameProject { .. } => "Rename project",
        EditCmd::SetScript { .. } => "Voiceover script",
        EditCmd::SetTemplate { template: Some(_) } => "Cut like a template",
        EditCmd::SetTemplate { template: None } => "Stop using the template",
        EditCmd::UseTemplate { .. } => "Use a template",
        EditCmd::LinkTracks { linked: true } => "Link tracks",
        EditCmd::LinkTracks { linked: false } => "Unlink tracks",
        EditCmd::CorrectWords { .. } => "Correct words",
        EditCmd::MarkKeyWord { .. } => "Key word",
        EditCmd::ZoomRanges { .. } => "Zoom",
        EditCmd::ApplyMotion { .. } => "Motion",
        EditCmd::SetThumbnail { .. } => "Thumbnail",
        EditCmd::RemoveThumbnail { .. } => "Remove thumbnail",
        EditCmd::SetReelCandidates { .. } => "Propose reels",
        EditCmd::UpdateReelCandidate { candidate } if candidate.status == ReelStatus::Made => "Make reels",
        EditCmd::UpdateReelCandidate { .. } => "Change reel",
        EditCmd::SetChapters { .. } => "Chapters",
        EditCmd::AddTimeline { .. } => "New timeline",
        EditCmd::DuplicateTimeline { .. } => "Duplicate timeline",
        EditCmd::RenameTimeline { .. } => "Rename timeline",
        EditCmd::MoveTimeline { .. } => "Move timeline",
        EditCmd::DeleteTimeline { .. } => "Delete timeline",
        EditCmd::OpenTimeline { .. } => "Open timeline",
        EditCmd::CopyClipsToTimeline { .. } => "Copy to timeline",
    }
}

/// The version in a line as `line` writes it, with its project last and unchanged. The hash alone vouches for the
/// project, whose text makes up nearly all of a long file and takes most of the time to parse; `None` for any other line.
fn as_written(text: &str) -> Option<Version> {
    let (about, project) = text.split_once(",\"project\":")?;
    let project = project.strip_suffix('}')?;
    let about = format!("{about}}}");
    let line: Line = serde_json::from_str(&about).ok()?;
    (sha256(project.as_bytes()) == line.hash).then(|| version(line, Arc::from(project)))
}

fn version(line: Line, json: Arc<str>) -> Version {
    Version {
        index: line.index,
        hash: line.hash,
        label: line.label,
        at_ms: line.at_ms,
        run_id: line.run_id,
        since: line.since,
        made: line.made,
        beside: line.beside,
        timeline: line.timeline,
        json,
    }
}

impl History {
    /// What the file holds. Lines that cannot be read are left out, and the next write replaces them.
    pub(crate) fn load(path: &Path) -> Self {
        let mut history = Self::default();
        // A link could point at another project's versions or outside the project; the first write replaces it.
        let text = match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return history,
            Ok(meta) if !meta.is_file() => Err(anyhow::anyhow!("not a plain file")),
            Ok(meta) if meta.len() > READ_LIMIT => Err(anyhow::anyhow!("{} bytes", meta.len())),
            _ => fs::read_to_string(path).context("Reading"),
        };
        let text = match text {
            Ok(text) => text,
            Err(error) => {
                eprintln!("Cannot read the versions in {}, keeping new ones only: {error:#}", path.display());
                history.broken.store(true, Ordering::Relaxed);
                return history;
            }
        };
        let mut clean = text.is_empty() || text.ends_with('\n');
        let mut projects: HashMap<String, Arc<str>> = HashMap::new();
        for text in text.lines() {
            history.lines += 1;
            if let Some(version) = as_written(text) {
                projects.insert(version.hash.clone(), version.json.clone());
                history.stored.insert(version.hash.clone());
                history.next = history.next.max(version.index.saturating_add(1));
                history.versions.push(version);
                continue;
            }
            let line = serde_json::from_str::<Line>(text).ok().filter(|line| {
                line.hash.len() == 64 && line.hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            });
            let json = line.as_ref().and_then(|line| match line.project {
                // A project changed in the file no longer matches its hash, and nothing may reuse it.
                Some(raw) if sha256(raw.get().as_bytes()) != line.hash => None,
                Some(raw) => {
                    let json: Arc<str> = Arc::from(raw.get());
                    projects.insert(line.hash.clone(), json.clone());
                    history.stored.insert(line.hash.clone());
                    Some(json)
                }
                None => projects.get(&line.hash).cloned(),
            });
            let (Some(line), Some(json)) = (line, json) else {
                clean = false;
                continue;
            };
            history.next = history.next.max(line.index.saturating_add(1));
            history.versions.push(version(line, json));
        }
        history.bytes = text.len();
        history.evict();
        if !clean {
            history.broken.store(true, Ordering::Relaxed);
        }
        history
    }

    /// The run is a step of its own again, no longer part of the one it joined; the next write replaces the file.
    pub(crate) fn split(&mut self, run_id: &str) {
        if let Some(version) = self.versions.iter_mut().rfind(|v| v.run_id.as_deref() == Some(run_id)) {
            version.since = None;
            self.broken.store(true, Ordering::Relaxed);
        }
    }

    /// Keeps `project` as the newest version unless it already is; returns what the file needs.
    pub(crate) fn push(&mut self, project: &Project, tip: Tip) -> Option<Write> {
        self.add(project, tip, false)
    }

    /// The project as it was after its newest step.
    fn newest(&self) -> Option<&Version> {
        self.versions.iter().rfind(|v| !v.beside)
    }

    fn add(&mut self, project: &Project, tip: Tip, beside: bool) -> Option<Write> {
        let json = kept_json(project).ok()?;
        let hash = sha256(json.as_bytes());
        if !beside && self.newest().is_some_and(|v| v.hash == hash) {
            return None;
        }
        let json = self.versions.iter().find(|v| v.hash == hash).map_or_else(|| Arc::from(json), |v| v.json.clone());
        let label = tip.label.chars().take(200).collect();
        let (at_ms, run_id, since) = (tip.at_ms, tip.run_id, tip.since);
        let timeline = beside.then(|| project.open_timeline().0.to_owned());
        let index = self.next;
        self.versions.push(Version { index, hash, label, at_ms, run_id, since, made: false, beside, timeline, json });
        self.next += 1;
        self.evict();
        let version = self.versions.last().expect("just pushed");
        if self.broken.swap(false, Ordering::Relaxed)
            || self.lines >= 2 * MAX_VERSIONS
            || self.bytes + version.json.len() > 2 * MAX_BYTES
        {
            self.stored.clear();
            let mut text = String::new();
            for version in &self.versions {
                text.push_str(&line(version, self.stored.insert(version.hash.clone())));
            }
            (self.lines, self.bytes) = (self.versions.len(), text.len());
            return Some(Write::Replace(text));
        }
        let line = line(version, self.stored.insert(version.hash.clone()));
        self.lines += 1;
        self.bytes += line.len();
        Some(Write::Append(line))
    }

    fn evict(&mut self) {
        let kept = |versions: &[Version]| {
            let mut seen = HashSet::new();
            versions.iter().filter(|v| seen.insert(v.hash.as_str())).map(|v| v.json.len()).sum::<usize>()
        };
        while self.versions.len() > 1 && (self.versions.len() > MAX_VERSIONS || kept(&self.versions) > MAX_BYTES) {
            self.versions.remove(0);
        }
    }

    /// With `tip`, the user's step that is not a version yet (a drag may still go on) leads the list
    /// under the index it will get, so reading never splits one step into several versions.
    pub(crate) fn list(&self, project: &Project, limit: usize, tip: Option<&Tip>) -> HistoryList {
        let current: String =
            kept_json(project).map(|json| sha256(json.as_bytes())).unwrap_or_default().chars().take(SHORT).collect();
        let tip = tip.filter(|_| self.newest().is_none_or(|v| !v.hash.starts_with(&current))).map(|tip| VersionInfo {
            index: self.next,
            hash: current.clone(),
            label: tip.label.clone(),
            at_ms: tip.at_ms,
            run_id: tip.run_id.clone(),
        });
        let versions: Vec<_> = tip.into_iter().chain(self.versions.iter().rev().map(Version::info)).collect();
        HistoryList {
            current_hash: current,
            older: versions.len().saturating_sub(limit),
            versions: versions.into_iter().take(limit).collect(),
        }
    }

    fn find(&self, target: &Target) -> Result<&Version> {
        match target {
            Target::Index(index) => self.versions.iter().rev().find(|v| v.index == *index).with_context(|| {
                format!("UNKNOWN_VERSION: version {index} is not kept; list_history shows those that are")
            }),
            Target::Hash(prefix) => {
                let prefix = prefix.trim().to_ascii_lowercase();
                ensure!(
                    prefix.len() >= 4 && prefix.bytes().all(|b| b.is_ascii_hexdigit()),
                    "INVALID_ARGUMENTS: give 4 or more hex digits of the hash"
                );
                let mut found = self.versions.iter().rev().filter(|v| v.hash.starts_with(&prefix));
                let first =
                    found.next().with_context(|| format!("UNKNOWN_VERSION: no kept version has hash {prefix}"))?;
                ensure!(
                    found.all(|v| v.hash == first.hash),
                    "UNKNOWN_VERSION: {prefix} starts several versions' hashes; give more of it"
                );
                Ok(first)
            }
        }
    }

    /// The project after the newest kept AI run, and the version before that run, with the timeline `timeline_id` open;
    /// none of a timeline that was not there yet.
    fn run_versions(&self, timeline_id: &str, migrations: &[Migration]) -> Result<Option<(Project, Option<Project>)>> {
        let Some(at) = self.versions.iter().rposition(|v| v.run_id.is_some() || v.made) else { return Ok(None) };
        let read = |v: &Version| {
            format::read_with(v.json.as_bytes(), migrations)
                .and_then(|opened| with_moved_media(&v.json, opened.project, migrations))
                .with_context(|| format!("HISTORY_CORRUPT: version {} cannot be read", v.index))
        };
        let before = self.versions[..at].iter().rfind(|v| !v.beside).map(read).transpose()?;
        let there = |mut project: Project| project.open(timeline_id).is_ok().then_some(project);
        Ok(there(read(&self.versions[at])?).map(|after| (after, before.and_then(there))))
    }

    /// The word corrections the kept AI runs made, each as the run left it. Only the corrections of each version are
    /// read, so a long history stays cheap.
    fn run_corrections(&self) -> Vec<WordCorrection> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Corrected {
            #[serde(default)]
            word_corrections: Vec<WordCorrection>,
        }
        let read =
            |v: &Version| serde_json::from_str::<Corrected>(&v.json).map(|c| c.word_corrections).unwrap_or_default();
        let mut made = Vec::new();
        for (at, version) in self.versions.iter().enumerate().filter(|(_, v)| v.run_id.is_some()) {
            let before = self.versions[..at].iter().rfind(|v| !v.beside).map(read).unwrap_or_default();
            made.extend(read(version).into_iter().filter(|correction| !before.contains(correction)));
        }
        made
    }

    /// The label of the newest version a run made.
    pub(crate) fn run_label(&self, run_id: &str) -> Option<&str> {
        self.versions.iter().rev().find(|v| v.run_id.as_deref() == Some(run_id)).map(|v| v.label.as_str())
    }
}

/// Keeps `project`, which Nuzky just wrote to `path` from the words of another one, as its first version, called
/// `label`: like an AI run, it is no cut of the user's, which `run_versions` tells from what they change later.
pub fn keep_made(path: &Path, project: &Project, label: &str) -> Result<()> {
    let json = serde_json::to_string(project)?;
    let version = Version {
        index: 0,
        hash: sha256(json.as_bytes()),
        label: label.to_owned(),
        at_ms: now_ms(),
        run_id: None,
        since: None,
        made: true,
        beside: false,
        timeline: None,
        json: Arc::from(json),
    };
    fs::write(storage::sidecar(path, HISTORY_SUFFIX), line(&version, true)).context("Keeping the first version")
}

/// Whether the versions beside `path` hold anything but `project`, or cannot all be read: then
/// deleting them could lose work, even when the project itself is empty now.
pub fn other_versions(path: &Path, project: &Project) -> bool {
    let history = History::load(&storage::sidecar(path, HISTORY_SUFFIX));
    let current = kept_json(project).map(|json| sha256(json.as_bytes())).unwrap_or_default();
    // A version kept in an older format is the same project when it reads as this one.
    // One a newer Nuzky kept may hold what this one does not see.
    let other = |v: &Version| {
        v.hash != current
            && format::read(v.json.as_bytes()).ok().is_none_or(|o| o.newer() || !o.project.same_as(project))
    };
    history.broken.load(Ordering::Relaxed) || history.versions.iter().any(other)
}

impl ProjectSession {
    /// The newest `limit` versions, with the user's last step first; an agent's open run becomes a
    /// version only when it ends.
    pub fn list_history(&self, limit: usize) -> Result<HistoryList> {
        let mut inner = self.inner.lock().unwrap();
        if inner.mode == Mode::ReadOnly {
            inner.refresh()?;
            let history = History::load(&storage::sidecar(&inner.path, HISTORY_SUFFIX));
            return Ok(history.list(&inner.editor.project, limit, None));
        }
        let tip = inner.history.tip.as_ref().filter(|_| inner.run.is_none());
        Ok(inner.history.list(&inner.editor.project, limit, tip))
    }

    /// The project as the newest kept AI run left it and as it was just before that run; none
    /// when no AI run was kept. A project Nuzky made from another one starts as an AI run would leave it, with
    /// nothing before. Telling them from the project now shows what the user changed.
    pub fn run_versions(&self) -> Result<Option<(Project, Option<Project>)>> {
        let inner = self.inner.lock().unwrap();
        let open = inner.editor.project.open_timeline().0;
        if inner.mode == Mode::ReadOnly {
            return History::load(&storage::sidecar(&inner.path, HISTORY_SUFFIX)).run_versions(open, inner.migrations);
        }
        inner.history.run_versions(open, inner.migrations)
    }

    /// The word corrections AI runs made in the kept versions, which are no corrections of the creator's.
    pub fn run_corrections(&self) -> Vec<WordCorrection> {
        let inner = self.inner.lock().unwrap();
        if inner.mode == Mode::ReadOnly {
            return History::load(&storage::sidecar(&inner.path, HISTORY_SUFFIX)).run_corrections();
        }
        inner.history.run_corrections()
    }

    /// The project just before an AI run and as the run left it, or the last run that joined it for the same message,
    /// from the kept versions, with a timeline it changed open.
    pub fn run_pair(&self, run_id: &str) -> Result<(Project, Project)> {
        let (versions, migrations) = {
            let inner = self.inner.lock().unwrap();
            let disk =
                (inner.mode == Mode::ReadOnly).then(|| History::load(&storage::sidecar(&inner.path, HISTORY_SUFFIX)));
            let history = disk.as_ref().unwrap_or(&inner.history);
            let first = history.versions.iter().position(|v| v.run_id.as_deref() == Some(run_id));
            let last = history
                .versions
                .iter()
                .rposition(|v| [&v.run_id, &v.since].iter().any(|id| id.as_deref() == Some(run_id)));
            let before = first.and_then(|i| history.versions[..i].iter().rposition(|v| !v.beside));
            match (before, last) {
                (Some(before), Some(after)) => {
                    ((history.versions[before].json.clone(), history.versions[after].json.clone()), inner.migrations)
                }
                _ => anyhow::bail!("RUN_UNAVAILABLE: the run or its before-project is no longer kept"),
            }
        };
        let read = |json: &str| {
            format::read_with(json.as_bytes(), migrations)
                .and_then(|opened| with_moved_media(json, opened.project, migrations))
                .context("RUN_UNAVAILABLE: the run's project cannot be read")
        };
        let (mut before, mut after) = (read(&versions.0)?, read(&versions.1)?);
        after.show_change(&before);
        // A timeline the run made has no before of its own; the one the user had then stands in for it.
        let _ = before.open(after.open_timeline().0);
        Ok((before, after))
    }

    /// The files the main track of the open timeline plays in any kept version, in the order they first appear and as the newest of
    /// those versions describes them, so a take dropped since the import, even from the library, is still known.
    pub fn kept_main_assets(&self) -> Result<Vec<nuzky_engine::model::Asset>> {
        let (versions, open, migrations): (Vec<_>, _, _) = {
            let inner = self.inner.lock().unwrap();
            let disk =
                (inner.mode == Mode::ReadOnly).then(|| History::load(&storage::sidecar(&inner.path, HISTORY_SUFFIX)));
            let history = disk.as_ref().unwrap_or(&inner.history);
            let open = inner.editor.project.open_timeline().0.to_owned();
            (history.versions.iter().map(|v| v.json.clone()).collect(), open, inner.migrations)
        };
        let mut assets: Vec<nuzky_engine::model::Asset> = Vec::new();
        for json in versions {
            let mut project = format::read_with(json.as_bytes(), migrations)
                .and_then(|opened| with_moved_media(&json, opened.project, migrations))
                .context("HISTORY_CORRUPT: a kept project cannot be read")?;
            if project.open(&open).is_err() {
                continue;
            }
            for clip in project.tracks.iter().filter(|t| t.id == nuzky_engine::edit::MAIN_TRACK).flat_map(|t| &t.clips)
            {
                if let Some(asset) = project.clip_asset(clip) {
                    match assets.iter_mut().find(|a| a.id == asset.id) {
                        Some(known) => *known = asset.clone(),
                        None => assets.push(asset.clone()),
                    }
                }
            }
        }
        Ok(assets)
    }

    /// Keeps `project` as a version the project itself never was, such as a look an agent made on a copy, so it can be
    /// put in later with `begin_version_run` or `undo_to`. The project and its undo steps stay as they are.
    pub fn keep_beside(&self, project: &Project, label: &str) -> Result<VersionInfo> {
        validate(project)?;
        let mut inner = self.inner.lock().unwrap();
        inner.writable()?;
        inner.record();
        let write = inner.history.add(project, Tip::user(label), true).context("SAVE_FAILED: keeping the version")?;
        if let Some(writer) = &inner.writer {
            writer.history(write);
        }
        let version = inner.history.versions.last().map(Version::info).context("SAVE_FAILED: keeping the version")?;
        if let Some(message) = inner.run.as_ref().and_then(|run| run.message.clone()) {
            inner.beside.insert(version.index, message);
        }
        Ok(version)
    }

    /// The project of a kept version, showing the timeline that restoring it would.
    pub fn kept(&self, target: &Target) -> Result<Project> {
        let inner = self.inner.lock().unwrap();
        let (version, mut project) = inner.version(target)?;
        if version.timeline.is_none() {
            project.show_change(&inner.editor.project);
        }
        Ok(project)
    }

    /// Restores a kept version as a new undo step. The project as it was stays a version too.
    pub fn undo_to(&self, target: Target) -> Result<Restored> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        inner.record();
        let (version, mut project) = inner.version(&target)?;
        let shown = project.show_change(&inner.editor.project);
        let revision = inner.editor.revision;
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            inner.editor.replace_project_checked(project, None, validate)
        }))
        .map_err(|_| {
            anyhow::anyhow!("EDIT_REJECTED: engine failed while restoring the version; project unchanged")
        })??;
        let changed = inner.editor.revision != revision;
        if changed {
            inner.shown = Some((inner.editor.revision, shown));
            inner.changed(Origin::Restore);
            let label = format!("Restore: {}", version.label.strip_prefix("Restore: ").unwrap_or(&version.label));
            inner.editor.name_step(&label);
            inner.history.tip = Some(Tip::user(label));
            inner.record();
        }
        inner.flush()?;
        Ok(Restored { stamp: inner.stamp(), restored: version.info(), changed })
    }
}

/// `project`, read from the kept version `json`, with its media where Nuzky's folder is now: iOS may have moved it since.
fn with_moved_media(json: &str, project: Project, migrations: &[Migration]) -> Result<Project> {
    crate::network::check(&project)?;
    match store::moved_media(&project) {
        Some((before, here)) => Ok(format::read_with(json.replace(&before, &here).as_bytes(), migrations)?.project),
        None => Ok(project),
    }
}

impl Inner {
    fn version(&self, target: &Target) -> Result<(Version, Project)> {
        let version = self.history.find(target)?.clone();
        let opened = format::read_with(version.json.as_bytes(), self.migrations)
            .with_context(|| format!("HISTORY_CORRUPT: version {} cannot be read", version.index))?;
        if opened.newer() {
            bail!(
                "NEWER_PROJECT: version {} was saved by a newer Nuzky with what this one doesn't know, which restoring it here would lose. Update Nuzky to restore it.",
                version.index
            );
        }
        let project = with_moved_media(&version.json, opened.project, self.migrations)?;
        let now = &self.editor.project;
        let project = match &version.timeline {
            Some(id) if project.has_timelines() || now.has_timelines() || now.open_timeline().0 != id => {
                now.with_timeline(id, &project).map_err(|_| {
                    anyhow::anyhow!(
                        "TIMELINE_GONE: The timeline this version was made for is no longer in the project. Undo its deletion, then use the version."
                    )
                })?
            }
            _ => project,
        };
        Ok((version, project))
    }

    /// Keeps the step that made the project as it is now as a version.
    pub(crate) fn record(&mut self) {
        let Some(tip) = self.history.tip.take() else { return };
        if let (Some(writer), Some(write)) = (&self.writer, self.history.push(&self.editor.project, tip)) {
            writer.history(write);
        }
    }

    pub(crate) fn undo_label(&self, run_id: &str) -> String {
        format!("Undo: {}", self.history.run_label(run_id).unwrap_or("AI edit"))
    }
}
