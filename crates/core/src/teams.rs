//! What a person does with their teams: founding and leaving them, the people in them, adding to a team's library and
//! using what is in it. The library is on this device (`nuzky_mcp::team_library`), so all but the people, the history
//! and deleting for good works without the internet, and `crate::team_sync` brings it to the account.
//!
//! Every function takes the `account` the window showed (`TeamsView::account`) and refuses with `ACCOUNT_CHANGED` once
//! another one is signed in.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use nuzky_engine::edit::{CaptionPreset, EditCmd, new_id};
use nuzky_engine::media::probe;
use nuzky_engine::model::{Asset, AssetKind, Credit, ProjectTeam};
use nuzky_engine::speech::OWN_ID_CHARS;
use nuzky_engine::{Project, color, text};
use nuzky_mcp::sounds::{self, Kind as SoundKind};
use nuzky_mcp::team_library::{self, Action, Change, Item, Kind, Role, Team};
use nuzky_mcp::team_style::{self, OwnRule, OwnStyle, TeamStyle};
use nuzky_mcp::templates::{ShareChoices, SharePlan, TemplateInfo};
use nuzky_mcp::{caption_styles, songs, team_looks, templates};
use nuzky_session::store;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::account::account;
use crate::library::{Library, known_projects};
use crate::luts::LutInfo;
use crate::nearby::carry;
use crate::team_sync::{self, TeamsView};

/// A font file larger than this, as system collections are, is not shared.
const MAX_FONT: u64 = 40 << 20;
const MAX_NAME: usize = 120;
/// Longest side of an item's picture in pixels: sharp on a 2× screen at the size of a card.
const PICTURE_SIDE: u32 = 360;
const PICTURES_AT_ONCE: usize = 4;
/// The template whose photo shows what a LUT does, from this part of its height on, below its titles.
const LUT_PHOTO: (&str, f32) = ("nuzky-before-and-after", 0.63);
/// Projects looked through for what a new team may want.
const PROJECTS_LOOKED_AT: usize = 60;
const MANY: usize = 30;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamMember"))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub name: String,
    pub email: String,
    pub role: Role,
    /// The person using this device.
    pub me: bool,
    pub joined_at: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamInvite"))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub id: String,
    pub email: String,
    pub expires_at: String,
}

/// Who is in a team.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamPeople"))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct People {
    pub team: Team,
    pub members: Vec<Member>,
    /// The invitations that wait, for the team's admins only.
    #[serde(default)]
    pub invites: Vec<Invite>,
}

/// Where an item's file is.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TeamFileState {
    /// Here, or the item needs none.
    Here,
    /// Not downloaded yet.
    Coming,
    /// It is not what the item says, so Nuzky does not use it.
    Unusable,
}

/// An item of a team as its library lists it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamEntry"))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub item: Item,
    pub file: TeamFileState,
    /// The item's file on this device.
    pub path: Option<String>,
    /// A small PNG of an image, and of a template once `picture` drew it.
    pub thumbnail: Option<String>,
    /// Changed here and not in the account yet.
    pub waiting: bool,
    /// Why the account did not take that change, in words.
    pub refused: Option<String>,
}

/// What adding came to.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamAdded"))]
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Added {
    /// The ids of the items, also of those the team had already.
    pub items: Vec<String>,
    /// A sentence for each thing that could not be added.
    pub failed: Vec<String>,
    /// Of what `add_own` was given, the ids whose name the team has already: added again with `replace`, they become
    /// its newer version.
    pub exists: Vec<String>,
}

/// A version of an item in its history.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamRevision"))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub revision: u64,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub meta: Value,
    pub sha256: Option<String>,
    pub author: String,
    pub at: String,
    /// False for a change somebody else's later one beat.
    pub won: bool,
    /// Its file is no longer kept, so it cannot come back.
    pub file_gone: bool,
}

/// What takes up a team's storage.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStorage"))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Storage {
    pub used_bytes: u64,
    pub limit_bytes: u64,
    pub kinds: Vec<StorageOf>,
    pub trash_bytes: u64,
    /// Earlier files of items, kept for 30 days, and files on their way.
    pub earlier_bytes: u64,
    /// What waits here for the account, and is not in `used_bytes`.
    pub waiting_bytes: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStorageOf"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StorageOf {
    pub kind: Kind,
    pub items: usize,
    pub bytes: u64,
}

/// An item made ready to be used by an edit of the window's own.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamReady"))]
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Ready {
    /// The LUT, which clips name by this id.
    Lut {
        lut: LutInfo,
    },
    CaptionStyle {
        preset: Box<CaptionPreset>,
    },
}

/// A font family the person installed, which a team can share. Fonts of the system are not offered.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamFontChoice"))]
#[derive(Clone, Debug, Serialize)]
pub struct FontChoice {
    pub family: String,
    pub paths: Vec<String>,
}

/// Something the person already has that a team may want.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamSuggestion"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// What `add_own` takes.
    pub id: String,
    pub kind: Kind,
    pub name: String,
    /// The person has to confirm that they may share it.
    pub needs_rights: bool,
    /// A template that asks something first, such as for a video in it to become an empty shot (`share_plan`).
    pub asks: bool,
    pub thumbnail: Option<String>,
    /// How much of the team's storage it takes; 0 for what goes without a file.
    pub bytes: u64,
    /// How long a sound is.
    pub duration_us: Option<i64>,
    /// Whom to credit for a sound with a licence, "Ketsa, CC BY 4.0".
    pub credit: Option<String>,
}

const RIGHTS: &str = "RIGHTS_UNCONFIRMED: Confirm first that you may share this with your team.";

fn signed_in(expected: &str) -> Result<()> {
    ensure!(
        team_library::subject()?.as_deref() == Some(expected),
        "ACCOUNT_CHANGED: You signed out or into another account meanwhile."
    );
    Ok(())
}

fn member(expected: &str, team: &str) -> Result<Team> {
    signed_in(expected)?;
    team_library::team(team)?.context("NOT_IN_TEAM: You're no longer in that team.")
}

/// Runs `work` on the team, whose every change is refused once another account than `expected` is signed in.
fn on<T>(expected: &str, team: &str, work: impl FnOnce(Team) -> Result<T>) -> Result<T> {
    team_library::as_account(expected, || {
        let done = work(member(expected, team)?)?;
        team_sync::place_looks(team);
        Ok(done)
    })
}

fn found(expected: &str, team: &str, item: &str) -> Result<Item> {
    member(expected, team)?;
    let items = team_library::library(team)?.seen();
    items.into_iter().find(|known| known.id == item).context("ITEM_GONE: The team no longer has it.")
}

/// Refused once another account than `expected` is signed in, for what a slow command does last.
pub fn still(expected: &str) -> Result<()> {
    signed_in(expected)
}

/// Slow work with a team's things that Cancel stops: reading and copying files, and downloading a song.
pub struct Work(Arc<AtomicBool>);

static WORKING: Mutex<Vec<Weak<AtomicBool>>> = Mutex::new(Vec::new());

impl Work {
    pub fn start() -> Self {
        let flag = Arc::new(AtomicBool::new(false));
        let mut working = WORKING.lock().unwrap();
        working.retain(|work| work.strong_count() > 0);
        working.push(Arc::downgrade(&flag));
        Self(flag)
    }

    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Stops all of it.
    pub fn stop() {
        for work in WORKING.lock().unwrap().iter().filter_map(Weak::upgrade) {
            work.store(true, Ordering::Relaxed);
        }
    }
}

impl std::ops::Deref for Work {
    type Target = AtomicBool;

    fn deref(&self) -> &AtomicBool {
        &self.0
    }
}

// --- Teams and people ---------------------------------------------------------------------------

/// Asks for the teams again after a change of them, and answers what the window shows now.
fn looked(expected: &str) -> Result<TeamsView> {
    if let Err(error) = team_sync::look(&account(), expected) {
        log::warn!("Reading the teams after a change failed: {error}");
    }
    team_sync::nudge();
    Ok(team_sync::view())
}

pub fn create(expected: &str, name: &str) -> Result<Team> {
    signed_in(expected)?;
    let team: Team = account().create_team(expected, name.trim())?;
    looked(expected)?;
    Ok(team)
}

pub fn rename(expected: &str, team: &str, name: &str) -> Result<TeamsView> {
    member(expected, team)?;
    account().rename_team(expected, team, name.trim())?;
    looked(expected)
}

/// Deletes the team with its library for everyone. Projects made for it stay, as personal ones.
pub fn delete(expected: &str, team: &str) -> Result<TeamsView> {
    member(expected, team)?;
    account().delete_team(expected, team)?;
    team_sync::start_over();
    looked(expected)
}

pub fn leave(expected: &str, team: &str) -> Result<TeamsView> {
    let people = people(expected, team)?;
    let me = people.members.iter().find(|member| member.me).context("NOT_IN_TEAM: You're no longer in that team.")?;
    account().remove_team_member(expected, team, &me.id)?;
    team_sync::start_over();
    looked(expected)
}

pub fn people(expected: &str, team: &str) -> Result<People> {
    member(expected, team)?;
    Ok(account().team(expected, team)?)
}

pub fn set_role(expected: &str, team: &str, person: &str, role: Role) -> Result<People> {
    member(expected, team)?;
    account().set_team_role(expected, team, person, role)?;
    looked(expected)?;
    people(expected, team)
}

pub fn remove_member(expected: &str, team: &str, person: &str) -> Result<People> {
    member(expected, team)?;
    account().remove_team_member(expected, team, person)?;
    looked(expected)?;
    people(expected, team)
}

/// Emails an invitation, or a new one in place of the one that waits for the address.
pub fn invite(expected: &str, team: &str, email: &str) -> Result<People> {
    member(expected, team)?;
    account().invite_to_team(expected, team, email.trim())?;
    people(expected, team)
}

pub fn withdraw_invite(expected: &str, team: &str, invite: &str) -> Result<People> {
    member(expected, team)?;
    account().withdraw_team_invite(expected, team, invite)?;
    people(expected, team)
}

/// Tells Nuzky's author of content that should not be in a team.
pub fn report(expected: &str, team: &str, item: Option<&str>, reason: &str) -> Result<()> {
    member(expected, team)?;
    ensure!(!reason.trim().is_empty(), "INVALID_ARGUMENTS: say what is wrong with it");
    Ok(account().report_team(expected, team, item, reason.trim())?)
}

// --- The library --------------------------------------------------------------------------------

/// The items of a team, of `kind` or all, or those in its trash, the ones changed last first. `cache` keeps the pictures.
pub fn items(expected: &str, team: &str, kind: Option<Kind>, trashed: bool, cache: &Path) -> Result<Vec<Entry>> {
    member(expected, team)?;
    let library = team_library::library(team)?;
    let mut items = library.seen();
    items.retain(|item| item.deleted_at.is_some() == trashed && kind.is_none_or(|kind| item.kind == kind));
    let when = |item: &Item| item.updated_at.parse::<jiff::Timestamp>().ok();
    items.sort_by_cached_key(|item| std::cmp::Reverse(when(item)));
    let here = team_library::files_here(team)?;
    let entries = crate::jobs::several(items, PICTURES_AT_ONCE, |mut item| {
        let hash = item.sha256.as_deref();
        let path = hash.filter(|hash| here.contains(*hash)).and_then(|hash| team_library::file(team, hash).ok()?);
        let thumbnail = match (&path, item.kind) {
            (Some(path), Kind::Image) => image_picture(cache, hash.unwrap_or_default(), path)
                .inspect_err(|error| log::warn!("No picture of a team's image: {error:#}"))
                .ok(),
            _ => hash.map(|hash| picture_path(cache, hash)).filter(|file| file.is_file()),
        };
        let file = match hash {
            None => TeamFileState::Here,
            Some(hash) if library.unusable.contains(hash) => TeamFileState::Unusable,
            Some(_) if path.is_some() => TeamFileState::Here,
            Some(_) => TeamFileState::Coming,
        };
        // The account says how big a file is once it has it; until then the one here does.
        let size = || Some(path.as_ref()?.metadata().ok()?.len());
        item.size = item.size.or_else(size);
        let mut changes = library.pending.iter().filter(|change| change.item_id == item.id).peekable();
        Entry {
            waiting: changes.peek().is_some(),
            refused: changes.find_map(|change| change.refused.as_deref()).map(refusal),
            path: path.map(|path| path.to_string_lossy().into_owned()),
            thumbnail: thumbnail.map(|path| path.to_string_lossy().into_owned()),
            file,
            item,
        }
    });
    Ok(entries)
}

/// What takes up the team's storage, each file once, as the account last said.
pub fn storage(expected: &str, team: &str) -> Result<Storage> {
    let team = member(expected, team)?;
    let library = team_library::library(&team.id)?;
    let mut counted = HashSet::new();
    let mut size = |item: &Item| match (&item.sha256, item.size) {
        (Some(hash), Some(size)) if counted.insert(hash.clone()) => size,
        _ => 0,
    };
    let mut kinds: Vec<StorageOf> = Vec::new();
    for item in library.items.iter().filter(|item| item.deleted_at.is_none() && item.kind.has_file()) {
        let bytes = size(item);
        match kinds.iter_mut().find(|of| of.kind == item.kind) {
            Some(of) => (of.items, of.bytes) = (of.items + 1, of.bytes + bytes),
            None => kinds.push(StorageOf { kind: item.kind, items: 1, bytes }),
        }
    }
    kinds.sort_by_key(|of| std::cmp::Reverse(of.bytes));
    let trash_bytes = library.items.iter().filter(|item| item.deleted_at.is_some()).map(&mut size).sum();
    let known: u64 = kinds.iter().map(|of| of.bytes).sum::<u64>() + trash_bytes;
    let going = library.pending.iter().filter(|change| !team_sync::parked(&library, change));
    let files: HashSet<&str> = going
        .filter_map(|change| match &change.action {
            Action::Put { sha256, .. } => sha256.as_deref(),
            _ => None,
        })
        .collect();
    let waiting = files.into_iter().filter(|hash| !counted.contains(*hash));
    let on_disk = |hash: &str| team_library::file(&team.id, hash).ok()??.metadata().ok().map(|meta| meta.len());
    Ok(Storage {
        used_bytes: team.used_bytes,
        limit_bytes: team.limit_bytes,
        kinds,
        trash_bytes,
        earlier_bytes: team.used_bytes.saturating_sub(known),
        waiting_bytes: waiting.filter_map(on_disk).sum(),
    })
}

fn refusal(code: &str) -> String {
    let words = nuzky_account::teams::explain(code);
    words.split_once(": ").map_or(words, |(_, words)| words).to_owned()
}

fn picture_path(cache: &Path, hash: &str) -> PathBuf {
    cache.join("team-pictures").join(format!("{hash}.png"))
}

fn image_picture(cache: &Path, hash: &str, path: &Path) -> Result<PathBuf> {
    let to = picture_path(cache, hash);
    if to.is_file() {
        return Ok(to);
    }
    let asset = probe(path, new_id())?;
    let height = PICTURE_SIDE as f32 * (asset.height as f32 / asset.width.max(asset.height).max(1) as f32);
    let (rgba, width, height) =
        crate::thumbs::frame(cache, &asset, height.max(1.0), PICTURE_SIDE)?.context("the file has no picture")?;
    let png = nuzky_engine::enhance::png(&rgba, width, height)?;
    sounds::publish(&to, |file| Ok(std::io::Write::write_all(file, &png)?))?;
    Ok(to)
}

/// A photo in the looks of a team's LUT, for its card.
fn lut_picture(cache: &Path, hash: &str, path: &Path) -> Result<PathBuf> {
    let to = picture_path(cache, hash);
    if to.is_file() {
        return Ok(to);
    }
    let photo = cache.join("team-pictures").join("photo.jpg");
    if !photo.is_file() {
        let jpg = templates::built_in_poster(LUT_PHOTO.0).context("the photo is not built in")?;
        sounds::publish(&photo, |file| Ok(std::io::Write::write_all(file, jpg)?))?;
    }
    let asset = probe(&photo, new_id())?;
    let (whole, width, tall) = crate::thumbs::frame(cache, &asset, asset.height.max(1) as f32, asset.height)?
        .context("the photo has no picture")?;
    let above = (tall as f32 * LUT_PHOTO.1) as u32;
    let (mut rgba, height) = (whole[(above * width * 4) as usize..].to_vec(), tall - above);
    let lut = color::read_cube(path).map_err(anyhow::Error::msg)?;
    color::apply_to_rgba(&mut rgba, Default::default(), Some((&lut, 1.0)));
    let png = nuzky_engine::enhance::png(&rgba, width, height)?;
    sounds::publish(&to, |file| Ok(std::io::Write::write_all(file, &png)?))?;
    Ok(to)
}

/// The small picture at `path`, one of those `items` and `suggestions` name, as a data URL.
pub fn thumbnail_url(cache: &Path, path: &Path) -> Option<String> {
    let ours = path.parent() == Some(&cache.join("team-pictures")) && path.extension().is_some_and(|x| x == "png");
    let png = ours.then(|| std::fs::read(path).ok()).flatten()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

/// A PNG of an image, a template or a LUT, drawn when it is not yet; none for what has no picture or is not downloaded.
pub fn picture(expected: &str, team: &str, item: &str, library: &Library, cache: &Path) -> Result<Option<PathBuf>> {
    let item = found(expected, team, item)?;
    let Some(hash) = item.sha256.as_deref() else { return Ok(None) };
    let Some(path) = team_library::file(team, hash)? else { return Ok(None) };
    match item.kind {
        Kind::Image => image_picture(cache, hash, &path).map(Some),
        Kind::Lut => lut_picture(cache, hash, &path).map(Some),
        Kind::Template => crate::templates::picture_file(library, &template_id(&item.id)),
        _ => Ok(None),
    }
}

/// `picture` as a data URL.
pub fn picture_url(expected: &str, team: &str, item: &str, library: &Library, cache: &Path) -> Result<Option<String>> {
    let Some(path) = picture(expected, team, item, library, cache)? else { return Ok(None) };
    let png = base64::engine::general_purpose::STANDARD.encode(std::fs::read(path)?);
    Ok(Some(format!("data:image/png;base64,{png}")))
}

/// Where the sound of a team is on this device, to listen to it.
pub fn sound_file(expected: &str, team: &str, item: &str) -> Result<PathBuf> {
    let item = found(expected, team, item)?;
    let hash = item.sha256.as_deref().filter(|_| item.kind == Kind::Sound).context("INVALID_ARGUMENTS: no sound")?;
    team_library::file(team, hash)?.with_context(|| missing(&item))
}

/// Where a font of a team is on this device, to show it in its own face.
pub fn font_file(expected: &str, team: &str, item: &str) -> Result<PathBuf> {
    let item = found(expected, team, item)?;
    let hash = item.sha256.as_deref().filter(|_| item.kind == Kind::Font).context("INVALID_ARGUMENTS: no font")?;
    team_library::file(team, hash)?.with_context(|| missing(&item))
}

/// How `nuzky_mcp::templates` names a template of a team.
fn template_id(item: &str) -> String {
    format!("team:{item}")
}

fn missing(item: &Item) -> String {
    format!("TEAM_FILE_MISSING: {} is not downloaded yet. It comes once Nuzky is online.", item.name)
}

/// Checks that the file at `path` is what an item of `kind` holds, whatever its name says, and measures it for the
/// item's `meta`. An error continues the file's name: "is a video …".
pub(crate) fn check_file(kind: Kind, path: &Path) -> Result<Map<String, Value>> {
    nuzky_session::local_media_path(&path.to_string_lossy())?;
    let media = |wanted: AssetKind, other: &'static str| {
        let asset = probe(path, new_id()).map_err(|_| anyhow::anyhow!(other))?;
        ensure!(asset.kind != AssetKind::Video, "is a video, and teams don't share videos");
        ensure!(asset.kind == wanted, other);
        Ok(asset)
    };
    let meta = match kind {
        Kind::Image => {
            let asset = media(AssetKind::Image, "is not a picture Nuzky can show")?;
            json!({ "width": asset.width, "height": asset.height })
        }
        Kind::Sound => {
            let unplayable = "is not a sound file Nuzky can play";
            let asset = media(AssetKind::Audio, unplayable)?;
            ensure!(asset.duration_us > 0, unplayable);
            json!({ "durationUs": asset.duration_us })
        }
        Kind::Font => {
            let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
            ensure!(matches!(extension.as_deref(), Some("ttf" | "otf")), "is not a TTF or OTF font");
            ensure!(path.metadata()?.len() <= MAX_FONT, "is over 40 MB, too big for a font");
            let faces = text::faces_in(std::fs::read(path)?);
            let face = faces.first().context("is not a font Nuzky can draw")?;
            json!({ "family": face.family, "weight": face.weight, "italic": face.italic })
        }
        Kind::Lut => {
            let unreadable =
                |why: String| anyhow::anyhow!("is not a LUT Nuzky can read. {}", why.trim_end_matches('.'));
            let text = color::read_cube_text(path).map_err(unreadable)?;
            color::parse_cube(&text).map_err(unreadable)?;
            json!({ "lutId": lut_id(&text) })
        }
        Kind::Template => {
            let (_, timeline) = templates::timeline_in(path).map_err(|e| anyhow::anyhow!("does not open: {e:#}"))?;
            let video = timeline.assets.iter().find(|asset| asset.kind == AssetKind::Video);
            if let Some(video) = video {
                bail!("holds the video {}, and teams don't share videos", video.name);
            }
            json!({})
        }
        Kind::Rule | Kind::Setting | Kind::CaptionStyle | Kind::YoutubeSong => bail!("is not kept as a file"),
    };
    match meta {
        Value::Object(meta) => Ok(meta),
        _ => unreachable!("written as an object above"),
    }
}

/// The id clips name a LUT by, as `luts::import` gives it.
fn lut_id(text: &str) -> String {
    Sha256::digest(text.as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// One line of at most 120 characters for an item's name.
fn line(text: &str) -> String {
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME).collect();
    if text.trim().is_empty() { "Untitled".into() } else { text.trim().to_owned() }
}

/// What a file is added with.
#[derive(Clone, Debug, Default)]
struct Details {
    name: Option<String>,
    role: Option<SoundKind>,
    credit: Option<Credit>,
}

/// Puts the file at `path` in the team's library, to be sent, and answers its item: the one the team has when it is
/// there already, or in place of the team's older file of the same font.
fn add_file(expected: &str, team: &Team, kind: Kind, path: &Path, details: Details) -> Result<String> {
    let mut meta = check_file(kind, path)?;
    let size = path.metadata()?.len();
    ensure!(size <= team.limit_bytes, "is bigger than all the storage of the team");
    let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let name = match kind {
        Kind::Font => font_name(&meta),
        _ => stem,
    };
    let name = line(details.name.as_deref().unwrap_or(&name));
    let file_name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    meta.insert("fileName".into(), carry::plain_name(&file_name).into());
    if kind == Kind::Sound {
        meta.insert("role".into(), json!(details.role.unwrap_or(SoundKind::Music)));
        if let Some(credit) = &details.credit {
            meta.insert("credit".into(), serde_json::to_value(credit)?);
        }
    }
    // Hashed and copied before anything is said about it; another account cannot take it over (`as_account`).
    member(expected, &team.id)?;
    let extension = path.extension().and_then(|extension| extension.to_str()).map(str::to_lowercase);
    let extension = extension.filter(|x| x.len() <= 16 && x.bytes().all(|b| b.is_ascii_alphanumeric()));
    let hash = team_library::add_file(&team.id, path, extension.as_deref(), None)?;
    let known = team_library::items(&team.id, Some(kind))?;
    if let Some(same) = known.iter().find(|item| item.sha256.as_deref() == Some(&hash)) {
        return Ok(same.id.clone());
    }
    let face = |meta: &dyn Fn(&str) -> Option<Value>| (meta("family"), meta("weight"), meta("italic"));
    let mine = face(&|field| meta.get(field).cloned());
    let before = known.iter().find(|item| kind == Kind::Font && face(&|field| item.meta.get(field).cloned()) == mine);
    let before = before.map(|item| item.id.clone());
    team_library::put(&team.id, before.as_deref(), kind, &name, meta.into(), Some(hash))
}

fn font_name(meta: &Map<String, Value>) -> String {
    let weight = match meta["weight"].as_u64().unwrap_or(400) {
        ..=150 => "Thin",
        151..=250 => "ExtraLight",
        251..=350 => "Light",
        351..=450 => "Regular",
        451..=550 => "Medium",
        551..=650 => "SemiBold",
        651..=750 => "Bold",
        751..=850 => "ExtraBold",
        _ => "Black",
    };
    let italic = if meta["italic"] == true { " Italic" } else { "" };
    let family = meta["family"].as_str().unwrap_or_default();
    // Some families are named by their weight already, such as Arial Black.
    if family.ends_with(&format!(" {weight}")) {
        return format!("{family}{italic}");
    }
    format!("{family} {weight}{italic}")
}

/// Adds files to the team: images, sounds, fonts, LUTs or template files. For sounds and fonts the person has to confirm
/// the `rights` to them. A sound that is a song from YouTube is added as its link. What cannot be added is told in
/// `failed` and does not stop the others.
pub fn add_files(
    expected: &str,
    team: &str,
    kind: Kind,
    paths: &[PathBuf],
    role: Option<SoundKind>,
    rights: bool,
    cancel: &AtomicBool,
) -> Result<Added> {
    on(expected, team, |team| {
        ensure!(kind.has_file(), "INVALID_ARGUMENTS: a {kind:?} is no file");
        ensure!(rights || !matches!(kind, Kind::Sound | Kind::Font), RIGHTS);
        let mut done = Added::default();
        for path in paths {
            crate::jobs::check_cancelled(cancel)?;
            let song = (kind == Kind::Sound).then(|| songs::origin(path)).flatten();
            let ended = match song {
                Some(id) => put_song(&team, &id).map_err(|_| {
                    anyhow::anyhow!(
                        "is a song from YouTube, which a team shares as a link. Add it by its link on a computer"
                    )
                }),
                None if kind == Kind::Template => add_template_file(expected, &team.id, path),
                None => add_file(expected, &team, kind, path, Details { role, ..Details::default() }),
            };
            keep(&mut done, ended, || path.file_name().unwrap_or_default().to_string_lossy().into_owned())?;
        }
        Ok(done)
    })
}

/// Adds `ended` to `done`; what concerns more than the one thing called `name` ends it all.
fn keep(done: &mut Added, ended: Result<String>, name: impl Fn() -> String) -> Result<()> {
    const ALL: [&str; 4] = ["ACCOUNT_CHANGED", "NOT_IN_TEAM", "TEAM_UNWRITABLE", "CANCELLED"];
    match ended {
        Ok(id) => done.items.push(id),
        Err(error) if ALL.iter().any(|code| error.to_string().starts_with(code)) => return Err(error),
        Err(error) => done.failed.push(format!("{} {}.", name(), format!("{error:#}").trim_end_matches('.'))),
    }
    Ok(())
}

fn put_song(team: &Team, video_id: &str) -> Result<String> {
    let known = team_library::items(&team.id, Some(Kind::YoutubeSong))?;
    if let Some(same) = known.iter().find(|item| item.meta["videoId"] == video_id) {
        return Ok(same.id.clone());
    }
    let song = sounds::sound(&format!("youtube:{video_id}"))?;
    let title = line(&song.title);
    let meta = json!({ "videoId": video_id, "title": title, "artist": song.author, "durationUs": song.duration_us });
    team_library::put(&team.id, None, Kind::YoutubeSong, &title, meta, None)
}

/// Adds the song a YouTube link points at: the link only, and everyone's Nuzky downloads it on their computer.
pub fn add_song(expected: &str, team: &str, link: &str, rights: bool) -> Result<String> {
    on(expected, team, |team| {
        song_rights(rights)?;
        let video_id = nuzky_mcp::youtube::video_id(link)?;
        put_song(&team, &video_id)
    })
}

fn song_rights(rights: bool) -> Result<()> {
    ensure!(rights || sounds::settings().youtube_rights, RIGHTS);
    if !sounds::settings().youtube_rights {
        sounds::confirm_youtube_rights()?;
    }
    Ok(())
}

/// Adds a sound of the person's library by its id there, with whom to credit for it. `rights` are to be confirmed for
/// one without a licence.
fn add_sound(expected: &str, team: &str, id: &str, rights: bool, cache: &Path, cancel: &AtomicBool) -> Result<String> {
    let team = member(expected, team)?;
    if let Some(video) = id.strip_prefix("youtube:") {
        song_rights(rights)?;
        return put_song(&team, video);
    }
    ensure!(!id.starts_with("nuzky:"), "INVALID_ARGUMENTS: everyone has that sound in their Nuzky already");
    let sound = sounds::sound(id)?;
    ensure!(rights || sound.license.is_some(), RIGHTS);
    let stopped = || cancel.load(Ordering::Relaxed);
    let (path, sound) = sounds::fetch(id, cache, stopped, |_| ())?;
    let details = Details { name: Some(sound.title.clone()), role: Some(sound.kind), credit: sound.credit() };
    add_file(expected, &team, Kind::Sound, &path, details).map_err(|error| named(&sound.title, error))
}

fn named(name: &str, error: anyhow::Error) -> anyhow::Error {
    match error.to_string().split_once(": ") {
        Some((code, _)) if code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') => error,
        _ => anyhow::anyhow!("TEAM_FILE_REFUSED: {name} {error:#}."),
    }
}

/// The team's item of `kind` called `name`, whose place a new one takes with `replace`.
fn in_place_of(team: &str, kind: Kind, name: &str, replace: bool) -> Result<Option<String>> {
    let wanted = caption_styles::normalized(name);
    let known = team_library::items(team, Some(kind))?;
    let known = known.into_iter().find(|item| caption_styles::normalized(&item.name) == wanted);
    ensure!(known.is_none() || replace, "TEAM_ITEM_EXISTS: The team already has {name}.");
    Ok(known.map(|item| item.id))
}

/// Shares the person's own caption style called `name`; `TEAM_ITEM_EXISTS` while the team has one of that name and
/// `replace` is not set.
fn add_caption_style(expected: &str, team: &str, name: &str, replace: bool) -> Result<String> {
    member(expected, team)?;
    let wanted = caption_styles::normalized(name);
    let styles = caption_styles::list()?;
    let style = styles.into_iter().find(|style| caption_styles::normalized(&style.name) == wanted);
    let style = style.context("UNKNOWN_STYLE: that style was deleted meanwhile")?;
    let before = in_place_of(team, Kind::CaptionStyle, &style.name, replace)?;
    let meta = json!({ "preset": style });
    team_library::put(team, before.as_deref(), Kind::CaptionStyle, &style.name, meta, None)
}

/// Shares the person's own template `id` with the fonts and LUTs it needs. One with videos, or with sounds that may be
/// songs from YouTube, asks for choices first (`share_plan`).
fn add_template(team: &str, id: &str, rights: bool, replace: bool) -> Result<String> {
    templates::info(id).map_err(|_| anyhow::anyhow!("UNKNOWN_TEMPLATE: That template isn't there any more."))?;
    let choices = ShareChoices::default();
    let plan = templates::share_plan(team, id, &choices)?;
    ensure!(rights || plan.sounds.is_empty() && plan.fonts.is_empty(), RIGHTS);
    bare(templates::share(team, id, &choices, replace)?)
}

fn bare(id: String) -> Result<String> {
    Ok(id.strip_prefix("team:").unwrap_or(&id).to_owned())
}

/// Shares a template file, by way of the person's own templates, where it does not stay.
fn add_template_file(expected: &str, team: &str, path: &Path) -> Result<String> {
    let own = templates::import(path).map_err(|error| anyhow::anyhow!("does not open: {error:#}"))?;
    let shared = share_template(expected, team, &own.id, &ShareChoices::default(), true, false);
    for file in templates::files(&own.id).unwrap_or_default() {
        std::fs::remove_file(file).ok();
    }
    shared.map_err(|error| {
        let text = format!("{error:#}");
        anyhow::anyhow!("could not be shared: {}", text.split_once(": ").map_or(&*text, |(_, words)| words))
    })
}

/// What sharing the person's own template takes, once they chose as `choices` say: the videos to make empty shots, the
/// sounds to say the origin of, and what goes along or stays.
pub fn share_plan(expected: &str, team: &str, id: &str, choices: &ShareChoices) -> Result<SharePlan> {
    member(expected, team)?;
    templates::share_plan(team, id, choices)
}

/// Shares the person's own template, and answers its item. `rights` confirms those to its sounds and fonts. Refused with
/// TEMPLATE_HAS_VIDEO or SOUND_ORIGIN while the plan still asks, and with TEMPLATE_EXISTS while the team has one of that
/// name and `replace` is not set.
pub fn share_template(
    expected: &str,
    team: &str,
    id: &str,
    choices: &ShareChoices,
    rights: bool,
    replace: bool,
) -> Result<String> {
    on(expected, team, |_| {
        if !rights {
            let plan = templates::share_plan(team, id, choices)?;
            ensure!(plan.sounds.is_empty() && plan.fonts.is_empty(), RIGHTS);
        }
        bare(templates::share(team, id, choices, replace)?)
    })
}

/// The templates of a team as the templates page lists them, each with the id `team:<item>`.
pub fn team_templates(expected: &str, team: &str) -> Result<Vec<TemplateInfo>> {
    member(expected, team)?;
    templates::list_team(team)
}

/// The font families the person installed, for them to pick from, without those a team gave this device.
pub fn fonts() -> Vec<FontChoice> {
    let mut families: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (family, path) in nuzky_mcp::fonts::installed().iter().filter(|(_, path)| !team_looks::is_of_team(path)) {
        families.entry(family.clone()).or_default().push(path.to_string_lossy().into_owned());
    }
    families.into_iter().map(|(family, paths)| FontChoice { family, paths }).collect()
}

pub fn rename_item(expected: &str, team: &str, item: &str, name: &str) -> Result<()> {
    on(expected, team, |_| {
        let item = found(expected, team, item)?;
        let name = line(name);
        let mut meta = item.meta;
        if item.kind == Kind::CaptionStyle {
            meta["preset"]["name"] = name.clone().into();
        }
        team_library::put(team, Some(&item.id), item.kind, &name, meta, item.sha256).map(drop)
    })
}

/// Gives an image, a sound, a font or a LUT another file, for everyone. Videos that use the old one keep their copy.
/// `rights` confirms those to a sound or a font.
pub fn replace_file(expected: &str, team: &str, item: &str, path: &Path, rights: bool) -> Result<()> {
    on(expected, team, |team| {
        let item = found(expected, &team.id, item)?;
        let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let refused = |error: anyhow::Error| anyhow::anyhow!("TEAM_FILE_REFUSED: {file} {error:#}.");
        ensure!(
            matches!(item.kind, Kind::Image | Kind::Sound | Kind::Font | Kind::Lut),
            "INVALID_ARGUMENTS: {} is not replaced by a file",
            item.name
        );
        ensure!(rights || !matches!(item.kind, Kind::Sound | Kind::Font), RIGHTS);
        if item.kind == Kind::Sound && songs::origin(path).is_some() {
            return Err(refused(anyhow::anyhow!("is a song from YouTube, which a team shares as a link")));
        }
        let mut meta = check_file(item.kind, path).map_err(refused)?;
        meta.insert("fileName".into(), carry::plain_name(&file).into());
        if item.kind == Kind::Sound {
            meta.insert("role".into(), item.meta["role"].clone());
        }
        let name = if item.kind == Kind::Font { font_name(&meta) } else { item.name.clone() };
        let extension = path.extension().and_then(|extension| extension.to_str()).map(str::to_lowercase);
        let extension = extension.filter(|x| x.len() <= 16 && x.bytes().all(|b| b.is_ascii_alphanumeric()));
        let hash = team_library::add_file(&team.id, path, extension.as_deref(), None)?;
        if item.sha256.as_deref() == Some(&hash) {
            return Ok(());
        }
        team_library::put(&team.id, Some(&item.id), item.kind, &name, meta.into(), Some(hash)).map(drop)
    })
}

/// The person's videos that use an image, a sound or a song of the team as it is now, the last changed first.
pub fn used_in(expected: &str, team: &str, item: &str) -> Result<Vec<String>> {
    let item = found(expected, team, item)?;
    let stem = match (item.kind, item.sha256.as_deref()) {
        (Kind::Image | Kind::Sound, Some(hash)) => format!("own-{}", &hash[..OWN_ID_CHARS]),
        (Kind::YoutubeSong, _) => format!("youtube-{}", item.meta["videoId"].as_str().unwrap_or_default()),
        _ => return Ok(Vec::new()),
    };
    let uses = |project: &Project| {
        project.assets.iter().any(|asset| Path::new(&asset.path).file_stem().is_some_and(|name| *name == *stem))
    };
    let projects = newest_projects().into_iter().filter_map(|path| store::read_valid(&path).ok());
    Ok(projects.filter(|read| uses(&read.project)).map(|read| read.project.name).collect())
}

/// Puts items into the team's trash, or with `away` off back from it, which everyone may for 30 days.
pub fn trash_items(expected: &str, team: &str, items: &[String], away: bool) -> Result<()> {
    on(expected, team, |_| {
        let change = if away { team_library::trash } else { team_library::restore };
        items.iter().try_for_each(|item| change(team, item))
    })
}

/// Deletes an item for good, for everyone. Only an admin may, and only online.
pub fn purge_item(expected: &str, team: &str, item: &str) -> Result<()> {
    on(expected, team, |_| {
        let library = team_library::library(team)?;
        if library.items.iter().any(|known| known.id == item) {
            let thrown_away = |change: &&Change| change.item_id == item && change.action == Action::Trash;
            if let Some(change) = library.pending.iter().rfind(thrown_away) {
                let _: Value = account().trash_team_item(expected, team, item, team_sync::over(change))?;
            }
            account().purge_team_item(expected, team, item)?;
        }
        forget(team, |id| id == item)
    })
}

pub fn empty_trash(expected: &str, team: &str) -> Result<()> {
    on(expected, team, |_| {
        // What was put back here and not sent yet is out of the trash there first.
        let library = team_library::library(team)?;
        for item in &library.items {
            let last = library.pending.iter().rfind(|change| change.item_id == item.id);
            if let Some(change) = last.filter(|change| change.action == Action::Restore) {
                let restored = account().restore_team_item::<Value>(expected, team, &item.id, team_sync::over(change));
                // One that went for good meanwhile holds nothing up.
                if let Err(error) = restored
                    && error.refusal() != Some("NOT_FOUND")
                {
                    return Err(error.into());
                }
            }
        }
        account().empty_team_trash(expected, team)?;
        let trashed: HashSet<String> = {
            let items = team_library::library(team)?.seen().into_iter();
            items.filter(|item| item.deleted_at.is_some()).map(|item| item.id).collect()
        };
        // What was thrown away here and not sent yet stays in the trash there until it is.
        let library = team_library::library(team)?;
        let there = |id: &str| library.items.iter().any(|item| item.id == id && item.deleted_at.is_none());
        forget(team, |id| trashed.contains(id) && !there(id))
    })
}

fn forget(team: &str, gone: impl Fn(&str) -> bool) -> Result<()> {
    team_library::update(team, |library| {
        library.items.retain(|item| !gone(&item.id));
        library.pending.retain(|change| !gone(&change.item_id));
        Ok(())
    })?;
    team_sync::nudge();
    team_sync::tell();
    Ok(())
}

/// Tries the changes the account refused once more.
pub fn retry(expected: &str, team: &str) -> Result<()> {
    on(expected, team, |_| {
        team_library::update(team, |library| {
            library.pending.iter_mut().for_each(|change| change.refused = None);
            Ok(())
        })?;
        team_library::nudge();
        Ok(())
    })
}

/// Drops what was changed here of an item and the account does not have, so it is again as everyone else has it.
pub fn discard(expected: &str, team: &str, item: &str) -> Result<()> {
    on(expected, team, |_| {
        team_library::update(team, |library| {
            library.pending.retain(|change| change.item_id != item);
            Ok(())
        })?;
        team_sync::tell();
        Ok(())
    })
}

/// The versions of an item the account keeps, newest first.
pub fn history(expected: &str, team: &str, item: &str) -> Result<Vec<Revision>> {
    #[derive(Deserialize)]
    struct Answer {
        revisions: Vec<Revision>,
    }
    found(expected, team, item)?;
    let answer: Answer = account().team_item_history(expected, team, item)?;
    Ok(answer.revisions)
}

/// Makes an earlier version the item's newest one, for everyone.
pub fn revert(expected: &str, team: &str, item: &str, revision: u64) -> Result<()> {
    on(expected, team, |_| {
        #[derive(Deserialize)]
        struct Answer {
            item: Item,
        }
        found(expected, team, item)?;
        let waits = team_library::library(team)?.pending.iter().any(|change| change.item_id == item);
        ensure!(!waits, "TEAM_CHANGE_WAITING: Your own change of it isn't in the account yet. Try again once it is.");
        let answer: Answer = account().revert_team_item(expected, team, item, revision)?;
        team_library::update(team, |library| {
            team_sync::take(library, answer.item);
            Ok(())
        })?;
        team_sync::nudge();
        team_sync::tell();
        Ok(())
    })
}

// --- Its style ----------------------------------------------------------------------------------

/// One change of a team's style by a person. Deleting a rule puts it in the team's trash; its earlier versions are the
/// item's (`history`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamStyleAction"))]
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum StyleStep {
    AddRule {
        heading: String,
        text: String,
    },
    /// `was` is the text the person saw; STYLE_CHANGED when it says something else by now.
    ChangeRule {
        id: String,
        was: String,
        heading: String,
        text: String,
    },
    /// Right after the rule `after`, or first without one.
    MoveRule {
        id: String,
        after: Option<String>,
    },
    /// A rule or a value.
    Delete {
        id: String,
    },
    Restore {
        id: String,
    },
    /// An empty `value` removes the row.
    SetValue {
        name: String,
        value: String,
    },
    /// Makes what an agent proposes the team's style.
    Confirm {
        proposal: String,
    },
    Refuse {
        proposal: String,
    },
    /// Gives the team those rules of `own_style` the person chose, word for word.
    Share {
        rules: Vec<OwnRule>,
    },
}

pub fn style(expected: &str, team: &str) -> Result<TeamStyle> {
    member(expected, team)?;
    team_style::view(team)
}

pub fn change_style(expected: &str, team: &str, step: StyleStep) -> Result<TeamStyle> {
    let changed = on(expected, team, |_| match step {
        StyleStep::AddRule { heading, text } => team_style::add_rule(team, &heading, &text),
        StyleStep::ChangeRule { id, was, heading, text } => team_style::change_rule(team, &id, &was, &heading, &text),
        StyleStep::MoveRule { id, after } => team_style::move_rule(team, &id, after.as_deref()),
        StyleStep::Delete { id } => team_style::delete(team, &id),
        StyleStep::Restore { id } => {
            team_library::restore(team, &id)?;
            team_style::view(team)
        }
        StyleStep::SetValue { name, value } => team_style::set_value(team, &name, &value),
        StyleStep::Confirm { proposal } => team_style::confirm(team, &proposal),
        StyleStep::Refuse { proposal } => team_style::refuse(team, &proposal),
        StyleStep::Share { rules } => team_style::share_own(team, &rules),
    })?;
    team_sync::tell();
    Ok(changed)
}

/// What of the person's own style can go to a team, exactly as it would. Nothing leaves until `StyleStep::Share`.
pub fn own_style() -> Result<OwnStyle> {
    team_style::own_to_share()
}

// --- Using it in a project ----------------------------------------------------------------------

/// Where something of a team goes in the open project.
#[derive(Clone, Debug)]
pub enum Place {
    At(i64),
    /// In place of what the clip with this id plays.
    Clip(String),
}

/// An item of a team, for the account that asks for it.
pub struct Picked<'a> {
    pub account: &'a str,
    pub team: &'a str,
    pub item: &'a str,
}

/// The edits that put an image, a sound or a song of the team in a project with `assets`, as one undo step. The project
/// gets a copy of its own, so it stays when the item changes or the person leaves the team.
pub fn use_edits(
    picked: &Picked,
    assets: &[Asset],
    place: Place,
    cache: &Path,
    cancelled: impl Fn() -> bool,
    progress: impl FnMut(f32),
) -> Result<Vec<EditCmd>> {
    let team = picked.team;
    let item = found(picked.account, team, picked.item)?;
    let (known, asset) = match item.kind {
        Kind::Image | Kind::Sound => {
            let path = dunce::canonicalize(team_library::keep_for_project(team, &item)?)?;
            match assets.iter().find(|asset| Path::new(&asset.path) == path) {
                Some(asset) => (Some(asset.id.clone()), None),
                None => {
                    let mut asset = probe(&path, new_id())?;
                    asset.name = item.name.clone();
                    asset.credit = item.meta.get("credit").and_then(|credit| Credit::deserialize(credit).ok());
                    (None, Some(asset))
                }
            }
        }
        Kind::YoutubeSong => {
            let video = item.meta["videoId"].as_str().unwrap_or_default();
            ensure!(
                cfg!(not(any(target_os = "ios", target_os = "android"))),
                "SONG_ON_COMPUTER: {} comes from YouTube, and only Nuzky on a computer downloads from there.",
                item.name
            );
            let id = format!("youtube:{video}");
            match crate::sounds::existing_in(assets, &id) {
                Some(known) => (Some(known), None),
                None => {
                    let song = sounds::asset(&id, cache, cancelled, progress)?;
                    (None, Some(Asset { name: item.name.clone(), ..song }))
                }
            }
        }
        _ => bail!("INVALID_ARGUMENTS: {} is not put on the timeline", item.name),
    };
    Ok(match place {
        Place::Clip(clip) => crate::sounds::replace_edits(known, asset, clip),
        Place::At(start_us) if item.kind == Kind::Image => {
            let asset_id = known.or_else(|| asset.as_ref().map(|asset| asset.id.clone())).unwrap_or_default();
            let add = asset.map(|asset| EditCmd::AddAssets { assets: vec![asset] });
            let start_us = start_us.max(0);
            add.into_iter()
                .chain([EditCmd::AddSticker { asset_id, start_us, duration_us: None, transform: None }])
                .collect()
        }
        Place::At(start_us) => crate::sounds::add_edits(known, asset, start_us),
    })
}

/// Makes a LUT or a caption style of the team ready for an edit that names it.
pub fn ready(expected: &str, team: &str, item: &str) -> Result<Ready> {
    let item = found(expected, team, item)?;
    match item.kind {
        Kind::Lut => {
            let hash = item.sha256.as_deref().unwrap_or_default();
            let path = team_library::file(team, hash)?.with_context(|| missing(&item))?;
            let dir = crate::luts::dir().map_err(anyhow::Error::msg)?;
            let id = team_looks::store_lut(&dir, &path).map_err(anyhow::Error::msg)?;
            team_looks::place(team)?;
            Ok(Ready::Lut { lut: LutInfo { id, name: item.name } })
        }
        Kind::CaptionStyle => {
            let mut preset: CaptionPreset = serde_json::from_value(item.meta["preset"].clone())
                .context("NEWER_NUZKY: a newer Nuzky made this style")?;
            preset.name = item.name;
            caption_styles::check(&preset, &[])?;
            Ok(Ready::CaptionStyle { preset: Box::new(preset) })
        }
        _ => bail!("INVALID_ARGUMENTS: {} is used another way", item.name),
    }
}

/// A new project of the team made from one of its templates, its shots empty. Songs from YouTube that do not come, as on
/// a phone, are silence (`songs::missing`).
pub fn project_from_template(
    expected: &str,
    team: &str,
    item: &str,
    cache: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<Project> {
    let item = found(expected, team, item)?;
    ensure!(item.kind == Kind::Template, "INVALID_ARGUMENTS: {} is no template", item.name);
    team_library::file(team, item.sha256.as_deref().unwrap_or_default())?.with_context(|| missing(&item))?;
    let mut project = templates::project(templates::timeline_with_songs(&template_id(&item.id), cache, cancelled)?)?;
    made_for(&mut project, mark(Some(expected), Some(team))?);
    Ok(project)
}

/// How a project names `team`, once the account is in it; none for a personal project.
pub fn mark(expected: Option<&str>, team: Option<&str>) -> Result<Option<ProjectTeam>> {
    let Some(team) = team else { return Ok(None) };
    let team = member(expected.context("SIGNED_OUT: Sign in to your Nuzky account first.")?, team)?;
    Ok(Some(ProjectTeam { id: team.id, name: team.name }))
}

/// Makes a project that is not saved yet one of `team`.
pub fn made_for(project: &mut Project, team: Option<ProjectTeam>) {
    project.team = team;
    project.version = project.format();
}

// --- The first team -----------------------------------------------------------------------------

/// What the person already has that a team may want: pictures several of their videos use, as a logo is, their own sounds
/// and songs, the fonts of their videos and caption styles, their LUTs, caption styles and templates. What the team has
/// is left out; without a team, for one about to be made, nothing is.
pub fn suggestions(expected: &str, team: Option<&str>, cache: &Path) -> Result<Vec<Suggestion>> {
    signed_in(expected)?;
    let has = match team {
        Some(team) => team_library::items(&member(expected, team)?.id, None)?,
        None => Vec::new(),
    };
    let size = |path: &Path| path.metadata().map_or(0, |meta| meta.len());
    let named = |kind: Kind, name: &str| {
        let name = caption_styles::normalized(name);
        has.iter().any(|item| item.kind == kind && caption_styles::normalized(&item.name) == name)
    };
    let text = |item: &Item, field: &str| item.meta[field].as_str().unwrap_or_default().to_owned();
    let suggest = |kind: Kind, id: String, name: &str, needs_rights: bool| Suggestion {
        id,
        kind,
        name: line(name),
        needs_rights,
        asks: false,
        thumbnail: None,
        bytes: 0,
        duration_us: None,
        credit: None,
    };
    let (images, mut families) = in_projects(team);
    let mut out = Vec::new();
    for (path, name) in images {
        let hash = team_library::hash_of(&path).unwrap_or_default();
        if hash.is_empty() || has.iter().any(|item| item.sha256.as_deref() == Some(&hash)) {
            continue;
        }
        let Ok(thumbnail) = image_picture(cache, &hash, &path) else { continue };
        let (thumbnail, bytes) = (Some(thumbnail.to_string_lossy().into_owned()), size(&path));
        out.push(Suggestion {
            thumbnail,
            bytes,
            ..suggest(Kind::Image, format!("image:{}", path.display()), stem_of(&name), false)
        });
    }
    let styles = caption_styles::list()?;
    for style in styles.iter().filter(|style| !named(Kind::CaptionStyle, &style.name)) {
        out.push(suggest(Kind::CaptionStyle, format!("caption-style:{}", style.name), &style.name, false));
    }
    let own = templates::list().into_iter().filter(|template| !template.built_in && template.error.is_none());
    for template in own.filter(|template| !named(Kind::Template, &template.name)) {
        let Ok(plan) = templates::first_plan(&template.id) else { continue };
        let own = suggest(
            Kind::Template,
            format!("template:{}", template.id),
            &template.name,
            !plan.sounds.is_empty() || !plan.fonts.is_empty(),
        );
        out.push(Suggestion {
            asks: !plan.videos.is_empty() || !plan.stuck.is_empty() || !plan.unsure.is_empty(),
            bytes: templates::files(&template.id).unwrap_or_default().first().map_or(0, |file| size(file)),
            duration_us: Some(template.duration_us),
            ..own
        });
    }
    for sound in sounds::downloaded().into_iter().take(MANY) {
        let (kind, there) = match sound.id.split_once(':') {
            Some(("youtube", video)) => (Kind::YoutubeSong, has.iter().any(|item| text(item, "videoId") == video)),
            Some(("own", id)) => {
                (Kind::Sound, has.iter().any(|item| item.sha256.as_deref().is_some_and(|hash| hash.starts_with(id))))
            }
            _ => (Kind::Sound, named(Kind::Sound, &sound.title)),
        };
        if !there {
            let credit = sound.credit();
            out.push(Suggestion {
                bytes: if kind == Kind::Sound { size(&sounds::kept_at(&sound)) } else { 0 },
                duration_us: Some(sound.duration_us),
                credit: credit.as_ref().map(|credit| format!("{}, {}", credit.author, credit.license_name())),
                ..suggest(kind, format!("sound:{}", sound.id), &sound.title, credit.is_none())
            });
        }
    }
    families.extend(styles.iter().filter_map(|style| style.style.font_family.clone()));
    let mut installed: BTreeMap<String, u64> = BTreeMap::new();
    for (family, path) in nuzky_mcp::fonts::installed().iter() {
        *installed.entry(family.clone()).or_default() += size(path);
    }
    let mut families: Vec<String> = families.into_iter().filter(|family| installed.contains_key(family)).collect();
    families.sort();
    for family in families {
        if !has.iter().any(|item| item.kind == Kind::Font && text(item, "family") == family) {
            let bytes = installed[&family];
            out.push(Suggestion { bytes, ..suggest(Kind::Font, format!("font:{family}"), &family, true) });
        }
    }
    let dir = crate::luts::dir().map_err(anyhow::Error::msg)?;
    let luts = crate::luts::list(&dir).map_err(anyhow::Error::msg)?;
    for lut in luts.into_iter().filter(|lut| !has.iter().any(|item| text(item, "lutId") == lut.id)) {
        let bytes = color::lut_file(&dir, &lut.id).map_or(0, |path| size(&path));
        out.push(Suggestion { bytes, ..suggest(Kind::Lut, format!("lut:{}", lut.id), &lut.name, false) });
    }
    Ok(out)
}

fn newest_projects() -> Vec<PathBuf> {
    let mut paths = known_projects().unwrap_or_default();
    let changed = |path: &PathBuf| std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
    paths.sort_by_cached_key(|path| std::cmp::Reverse(changed(path)));
    paths.truncate(PROJECTS_LOOKED_AT);
    paths
}

/// The pictures at least two of the person's newest projects use, the most used first, and the fonts of all of them.
/// Projects of another team than `team` are left out: what is in them is that team's.
fn in_projects(team: Option<&str>) -> (Vec<(PathBuf, String)>, HashSet<String>) {
    let mut images: BTreeMap<PathBuf, (usize, String)> = BTreeMap::new();
    let mut families = HashSet::new();
    let stickers = store::data_dir().join("stickers");
    for project in newest_projects().iter().filter_map(|path| store::read_valid(path).ok()) {
        let project = project.project;
        if project.team.as_ref().is_some_and(|of| Some(of.id.as_str()) != team) {
            continue;
        }
        families.extend(nuzky_mcp::fonts::families(&project).map(str::to_owned));
        let mut seen = HashSet::new();
        for asset in project.assets.iter().filter(|asset| asset.kind == AssetKind::Image && !asset.empty_shot) {
            let path = PathBuf::from(&asset.path);
            if !path.starts_with(&stickers) && path.is_file() && seen.insert(path.clone()) {
                images.entry(path).or_insert_with(|| (0, asset.name.clone())).0 += 1;
            }
        }
    }
    let mut images: Vec<_> = images.into_iter().filter(|(_, (videos, _))| *videos > 1).collect();
    images.sort_by_key(|(_, (videos, _))| std::cmp::Reverse(*videos));
    (images.into_iter().take(MANY).map(|(path, (_, name))| (path, name)).collect(), families)
}

/// Adds things the person has, by the ids `suggestions` gives them: `image:<path>`, `sound:<id in the sound library>`,
/// `font:<family>`, `lut:<id>`, `caption-style:<name>` or `template:<id>`. `rights` confirms that they may share sounds
/// and fonts. A caption style or a template whose name the team has comes back in `exists` unless `replace` is set.
pub fn add_own(
    expected: &str,
    team: &str,
    ids: &[String],
    rights: bool,
    replace: bool,
    cache: &Path,
    cancel: &AtomicBool,
) -> Result<Added> {
    on(expected, team, |to| {
        let mut done = Added::default();
        for id in ids {
            crate::jobs::check_cancelled(cancel)?;
            let (kind, what) = id.split_once(':').context("INVALID_ARGUMENTS: no such suggestion")?;
            let ended = match kind {
                "image" => {
                    let name = in_projects_name(team, Path::new(what));
                    add_file(expected, &to, Kind::Image, Path::new(what), Details { name, ..Details::default() })
                }
                "caption-style" => add_caption_style(expected, team, what, replace),
                "template" => add_template(team, what, rights, replace),
                "sound" => add_sound(expected, team, what, rights, cache, cancel),
                "lut" => add_lut(expected, &to, what),
                "font" => {
                    let paths: Vec<PathBuf> = {
                        let fonts = nuzky_mcp::fonts::installed();
                        fonts.iter().filter(|(family, _)| family == what).map(|(_, path)| path.clone()).collect()
                    };
                    let added = add_files(expected, team, Kind::Font, &paths, None, rights, cancel)?;
                    done.items.extend(added.items);
                    done.failed.extend(added.failed);
                    continue;
                }
                _ => bail!("INVALID_ARGUMENTS: no such suggestion"),
            };
            match ended {
                // These say whose they are themselves.
                Err(error) if matches!(kind, "caption-style" | "template" | "sound") => {
                    let text = format!("{error:#}");
                    if text.starts_with("ACCOUNT_CHANGED") || text.starts_with("RIGHTS_UNCONFIRMED") {
                        return Err(error);
                    }
                    if text.starts_with("TEAM_ITEM_EXISTS") || text.starts_with("TEMPLATE_EXISTS") {
                        done.exists.push(id.clone());
                        continue;
                    }
                    done.failed.push(text.split_once(": ").map_or(text.clone(), |(_, words)| words.to_owned()));
                }
                ended => keep(&mut done, ended, || what.rsplit(['/', '\\']).next().unwrap_or(what).to_owned())?,
            }
        }
        Ok(done)
    })
}

fn in_projects_name(team: &str, path: &Path) -> Option<String> {
    in_projects(Some(team)).0.into_iter().find(|(known, _)| known == path).map(|(_, name)| stem_of(&name).to_owned())
}

/// A picture's name without the file's extension.
fn stem_of(name: &str) -> &str {
    Path::new(name).file_stem().and_then(|stem| stem.to_str()).unwrap_or(name)
}

fn add_lut(expected: &str, team: &Team, id: &str) -> Result<String> {
    let dir = crate::luts::dir().map_err(anyhow::Error::msg)?;
    let lut = crate::luts::list(&dir).map_err(anyhow::Error::msg)?.into_iter().find(|lut| lut.id == id);
    let lut = lut.context("is not in your library any more")?;
    let path = color::lut_file(&dir, id).context("is not in your library any more")?;
    add_file(expected, team, Kind::Lut, &path, Details { name: Some(lut.name), ..Details::default() })
}
