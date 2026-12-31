//! What the person's teams share, as this device has it: logos, music, caption styles, rules of the team's style,
//! templates, fonts and LUTs. Each team has a folder of its own in `teams`, so nothing of it mixes with the person's
//! things: `library.json` lists the items and the changes made here that the account does not have yet, and `files`
//! holds their files. It works without the network; `nuzky_core::team_sync` exchanges it with the account.
//!
//! A project never points into a team's folder, which goes with the membership: `keep_for_project` copies the file a
//! project uses into `team-media`, where it stays.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const UNWRITABLE: &str = "TEAM_UNWRITABLE: Nuzky couldn't save the team's library. Check that the disk has free space.";
const NOT_A_MEMBER: &str = "NOT_IN_TEAM: You're no longer in that team.";
const ANOTHER_ACCOUNT: &str = "ACCOUNT_CHANGED: You signed out or into another account meanwhile.";
/// A file no item names is kept this long, as it may be on its way into one.
const UNNAMED: Duration = Duration::from_secs(24 * 60 * 60);
const PART: &str = ".part-";

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamRole"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Admin,
    Member,
}

/// A team the account is in, as the server last said.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Team {
    pub id: String,
    pub name: String,
    pub role: Role,
    pub members: u32,
    pub used_bytes: u64,
    pub limit_bytes: u64,
    /// The number of the team's newest change on the server.
    pub seq: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamItemKind"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Rule,
    Setting,
    CaptionStyle,
    Image,
    Sound,
    YoutubeSong,
    Template,
    Font,
    Lut,
}

impl Kind {
    /// Whether an item of this kind is a file.
    pub fn has_file(self) -> bool {
        matches!(self, Self::Image | Self::Sound | Self::Template | Self::Font | Self::Lut)
    }
}

/// One thing a team shares. `meta` depends on the kind (`account/README.md` lists what each holds).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "TeamItem"))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = "Record<string, unknown>"))]
    pub meta: Value,
    pub sha256: Option<String>,
    pub size: Option<u64>,
    /// 0 until the account has it.
    pub revision: u64,
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub author: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

impl Item {
    /// The extension of the item's file, lowercase letters and digits only.
    pub fn extension(&self) -> Option<String> {
        let name = self.meta.get("fileName")?.as_str()?;
        let extension = Path::new(name).extension()?.to_str()?.to_lowercase();
        (extension.len() <= 16 && extension.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(extension)
    }
}

/// What a change made here does to an item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "do")]
pub enum Action {
    #[serde(rename_all = "camelCase")]
    Put {
        kind: Kind,
        name: String,
        meta: Value,
        sha256: Option<String>,
    },
    Trash,
    Restore,
}

/// A change made here that the account does not have yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub id: String,
    pub item_id: String,
    /// The item's revision the change was made over; 0 makes a new one.
    pub revision: u64,
    pub changed_at: String,
    pub action: Action,
    /// The code the account refused it with, such as `STORAGE_FULL`; it waits for the person or for room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The account it was made in, the only one it may be sent as. Two people can share a computer and a team.
    #[serde(default)]
    pub by: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Index {
    /// The account the teams are of.
    subject: Option<String>,
    teams: Vec<Team>,
    /// The teams other accounts were in when they were signed in here last, by account.
    others: BTreeMap<String, Vec<Team>>,
}

impl Index {
    /// Makes `subject` the account signed in, with the teams it was last known in.
    fn sign_in(&mut self, subject: Option<&str>) {
        if self.subject.as_deref() == subject {
            return;
        }
        let teams = subject.and_then(|subject| self.others.remove(subject)).unwrap_or_default();
        let before = std::mem::replace(&mut self.teams, teams);
        if let Some(left) = std::mem::replace(&mut self.subject, subject.map(str::to_owned)) {
            self.others.insert(left, before);
        }
    }

    fn knows(&self, team: &str) -> bool {
        self.teams.iter().chain(self.others.values().flatten()).any(|known| known.id == team)
    }
}

/// A team's library as its file keeps it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Library {
    /// The newest change of the server's that is in `items`.
    pub seq: u64,
    pub items: Vec<Item>,
    /// What the account signed in changed.
    pub pending: Vec<Change>,
    /// Files that are not what their items say, by hash, so they are not used nor downloaded again.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub unusable: BTreeSet<String>,
    /// The Nuzky that left out items it could not read, so a newer one asks for all of them again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incomplete_in: Option<String>,
    /// Changes of other accounts, which wait until their own is signed in.
    #[serde(skip)]
    others: Vec<Change>,
    /// The account signed in, which what is queued is of.
    #[serde(skip)]
    subject: Option<String>,
}

impl Library {
    /// As the account `subject` sees it: what others changed here waits aside.
    fn of(mut self, subject: Option<String>) -> Self {
        (self.pending, self.others) =
            self.pending.into_iter().partition(|change| change.by.is_none() || change.by == subject);
        self.subject = subject;
        self
    }

    /// As its file keeps it, with the changes of every account.
    fn whole(mut self) -> Self {
        self.pending.append(&mut self.others);
        self
    }

    /// The hashes of the files its items and changes name, those in the trash too.
    pub fn files(&self) -> HashSet<&str> {
        let items = self.items.iter().filter_map(|item| item.sha256.as_deref());
        let changes = self.pending.iter().chain(&self.others).filter_map(|change| match &change.action {
            Action::Put { sha256, .. } => sha256.as_deref(),
            _ => None,
        });
        items.chain(changes).collect()
    }

    /// Adds a change made here to those that wait. One that only takes back the last one leaves with it.
    pub(crate) fn queue(&mut self, item_id: &str, action: Action) -> Result<()> {
        let known = self.items.iter().find(|item| item.id == item_id);
        let revision = known.map_or(0, |item| item.revision);
        let last = self.pending.iter().rposition(|change| change.item_id == item_id);
        ensure!(
            known.is_some() || last.is_some() || matches!(action, Action::Put { .. }),
            "ITEM_GONE: The team no longer has it."
        );
        match (&action, last.map(|at| (at, &self.pending[at].action))) {
            (Action::Put { .. }, _) => self.pending.retain(|change| change.item_id != item_id),
            (Action::Restore, Some((at, Action::Trash))) | (Action::Trash, Some((at, Action::Restore))) => {
                self.pending.remove(at);
                return Ok(());
            }
            (Action::Trash, Some((_, Action::Trash))) | (Action::Restore, Some((_, Action::Restore))) => return Ok(()),
            _ => {}
        }
        self.pending.push(Change {
            id: new_uuid(),
            item_id: item_id.to_owned(),
            revision,
            changed_at: jiff::Timestamp::now().to_string(),
            action,
            refused: None,
            by: self.subject.clone(),
        });
        Ok(())
    }

    /// The items with the changes made here in them, in the trash too.
    pub fn seen(&self) -> Vec<Item> {
        let mut items = self.items.clone();
        for change in &self.pending {
            let at = items.iter().position(|item| item.id == change.item_id);
            match (&change.action, at) {
                (Action::Put { kind, name, meta, sha256 }, at) => {
                    let before = at.map(|at| items.remove(at));
                    let same_file = before.as_ref().filter(|item| item.sha256 == *sha256);
                    let item = Item {
                        id: change.item_id.clone(),
                        kind: *kind,
                        name: name.clone(),
                        meta: meta.clone(),
                        size: same_file.and_then(|item| item.size),
                        sha256: sha256.clone(),
                        revision: change.revision,
                        seq: before.as_ref().map_or(0, |item| item.seq),
                        author: before.map(|item| item.author).unwrap_or_default(),
                        updated_at: change.changed_at.clone(),
                        deleted_at: None,
                    };
                    items.insert(at.unwrap_or(items.len()), item);
                }
                (Action::Trash, Some(at)) => items[at].deleted_at = Some(change.changed_at.clone()),
                (Action::Restore, Some(at)) => items[at].deleted_at = None,
                (Action::Trash | Action::Restore, None) => {}
            }
        }
        items
    }
}

fn root() -> PathBuf {
    nuzky_session::store::data_dir().join("teams")
}

/// Where the copies projects use are kept.
pub fn media_dir() -> PathBuf {
    nuzky_session::store::data_dir().join("team-media")
}

pub(crate) fn new_uuid() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub(crate) fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(at, b)| match at {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

fn is_sha256(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn folder(team: &str) -> Result<PathBuf> {
    ensure!(is_uuid(team), "INVALID_ARGUMENTS: {team:?} is no team");
    Ok(root().join(team))
}

/// Held while a file in `teams` is read and written again, across windows and processes.
pub(crate) fn lock() -> Result<File> {
    fs::create_dir_all(root()).context(UNWRITABLE)?;
    let lock =
        OpenOptions::new().create(true).truncate(false).write(true).open(root().join("lock")).context(UNWRITABLE)?;
    lock.lock().context(UNWRITABLE)?;
    let expected = EXPECTED.with_borrow(Clone::clone);
    ensure!(expected.is_none() || subject()? == expected, ANOTHER_ACCOUNT);
    Ok(lock)
}

thread_local! {
    /// The account what this thread writes in `teams` is for.
    static EXPECTED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs `work`, whose every change of a team is refused once another account than `account` is signed in.
pub fn as_account<T>(account: &str, work: impl FnOnce() -> Result<T>) -> Result<T> {
    struct Back(Option<String>);
    impl Drop for Back {
        fn drop(&mut self) {
            EXPECTED.set(self.0.take());
        }
    }
    let _back = Back(EXPECTED.replace(Some(account.to_owned())));
    ensure!(subject()?.as_deref() == Some(account), ANOTHER_ACCOUNT);
    work()
}

fn index() -> Result<Index> {
    nuzky_session::read_settings(&root().join("index.json"), "Your list of teams")
}

/// The teams the account signed in to is in, as last heard, so they are there without the network too.
pub fn teams() -> Result<Vec<Team>> {
    Ok(index()?.teams)
}

/// The team `id`, when the account is in it.
pub fn team(id: &str) -> Result<Option<Team>> {
    Ok(teams()?.into_iter().find(|team| team.id == id))
}

/// The team whose library and style apply to `project`: none for a personal one, and none for one of a team the
/// account is no longer in, which then goes by the person's own.
pub fn of(project: &nuzky_engine::Project) -> Option<Team> {
    let named = project.team.as_ref()?;
    team(&named.id).inspect_err(|error| log::warn!("Reading the list of teams failed: {error:#}")).ok()?
}

/// The account the teams are of; none when signed out.
pub fn subject() -> Result<Option<String>> {
    Ok(index()?.subject)
}

fn write_index(before: &Index, now: &Index) -> Result<()> {
    if now != before {
        nuzky_session::write_json_atomic(&root().join("index.json"), now).context(UNWRITABLE)?;
    }
    Ok(())
}

/// Makes `subject` the account whose teams show, as last known, or with none shows no teams. What the account before it
/// has here, also the changes it did not send, waits for it unseen.
pub fn sign_in(subject: Option<&str>) -> Result<()> {
    if index()?.subject.as_deref() == subject {
        return Ok(());
    }
    let _lock = lock()?;
    let before = index()?;
    let mut now = before.clone();
    now.sign_in(subject);
    write_index(&before, &now)
}

/// Takes over what the server says of the teams of `subject`; without one nobody is signed in. Answers the teams the
/// account is no longer in, whose folders go unless another account here is in them or has changes waiting there.
pub fn set_teams(subject: Option<&str>, teams: Vec<Team>) -> Result<Vec<Team>> {
    ensure!(teams.iter().all(|team| is_uuid(&team.id)), "TEAM_INVALID: the account server named a team that is none");
    let _lock = lock()?;
    let before = index()?;
    let mut now = before.clone();
    now.sign_in(subject);
    let was = if subject.is_some() { std::mem::replace(&mut now.teams, teams) } else { Vec::new() };
    write_index(&before, &now)?;
    if let Some(subject) = subject {
        for entry in fs::read_dir(root()).context(UNWRITABLE)?.flatten() {
            let Ok(id) = entry.file_name().into_string() else { continue };
            // One that cannot go now, such as while Windows plays a file of it, goes the next time.
            if is_uuid(&id)
                && !now.teams.iter().any(|team| team.id == id)
                && let Err(error) = leave(&now, subject, &id)
            {
                log::warn!("Removing the library of a team failed: {error:#}");
            }
        }
    }
    Ok(was.into_iter().filter(|old| !now.teams.iter().any(|team| team.id == old.id)).collect())
}

/// Forgets what `account` had of a team it is not in.
fn leave(index: &Index, account: &str, team: &str) -> Result<()> {
    let folder = folder(team)?;
    let file = folder.join("library.json");
    let mut library: Library = nuzky_session::read_settings(&file, "The team's library")?;
    let changes = library.pending.len();
    library.pending.retain(|change| change.by.as_deref() != Some(account));
    if !index.knows(team) && library.pending.is_empty() {
        return fs::remove_dir_all(&folder).context(UNWRITABLE);
    }
    if library.pending.len() != changes {
        nuzky_session::write_json_atomic(&file, &library).context(UNWRITABLE)?;
    }
    Ok(())
}

/// The team's library: its items and the changes that wait to be sent.
pub fn library(team: &str) -> Result<Library> {
    let folder = folder(team)?;
    let index = index()?;
    ensure!(index.teams.iter().any(|known| known.id == team), NOT_A_MEMBER);
    let library: Library = nuzky_session::read_settings(&folder.join("library.json"), "The team's library")?;
    Ok(library.of(index.subject))
}

/// Changes the team's library in one step and returns what `change` does.
pub fn update<T>(team: &str, change: impl FnOnce(&mut Library) -> Result<T>) -> Result<T> {
    let _lock = lock()?;
    update_locked(team, change)
}

/// As `update`, while the caller holds `lock`.
pub(crate) fn update_locked<T>(team: &str, change: impl FnOnce(&mut Library) -> Result<T>) -> Result<T> {
    let mut library = library(team)?;
    let before = library.clone();
    let out = change(&mut library)?;
    if library != before {
        let folder = folder(team)?;
        fs::create_dir_all(&folder).context(UNWRITABLE)?;
        nuzky_session::write_json_atomic(&folder.join("library.json"), &library.whole()).context(UNWRITABLE)?;
    }
    Ok(out)
}

/// What the team shares, of `kind` or everything, without the trash.
pub fn items(team: &str, kind: Option<Kind>) -> Result<Vec<Item>> {
    let mut items = library(team)?.seen();
    items.retain(|item| item.deleted_at.is_none() && kind.is_none_or(|kind| item.kind == kind));
    Ok(items)
}

static NUDGE: OnceLock<fn()> = OnceLock::new();

/// Runs `nudge` after every change made here, for the app to send it soon.
pub fn on_change(nudge: fn()) {
    NUDGE.set(nudge).ok();
}

fn queue(team: &str, item_id: &str, action: Action) -> Result<()> {
    update(team, |library| library.queue(item_id, action))?;
    nudge();
    Ok(())
}

/// Says that something waits to be sent.
pub fn nudge() {
    if let Some(nudge) = NUDGE.get() {
        nudge();
    }
}

/// Adds an item, or changes the one with the id `item_id`, and returns its id. A file has to be there (`add_file`).
pub fn put(
    team: &str,
    item_id: Option<&str>,
    kind: Kind,
    name: &str,
    meta: Value,
    sha256: Option<String>,
) -> Result<String> {
    let name = name.trim();
    let least = if kind == Kind::Rule { 0 } else { 1 };
    ensure!(
        (least..=120).contains(&name.chars().count()) && !name.chars().any(char::is_control),
        "INVALID_NAME: a name is one line of 1 to 120 characters"
    );
    ensure!(kind.has_file() == sha256.is_some(), "INVALID_ARGUMENTS: a {kind:?} and its file go together");
    if let Some(sha256) = &sha256 {
        ensure!(
            file(team, sha256)?.is_some() || library(team)?.files().contains(sha256.as_str()),
            "NO_FILE: the file of {name} is not in the team's library"
        );
    }
    let id = item_id.map_or_else(new_uuid, str::to_owned);
    ensure!(is_uuid(&id), "INVALID_ARGUMENTS: {id:?} is no item");
    queue(team, &id, Action::Put { kind, name: name.to_owned(), meta, sha256 })?;
    Ok(id)
}

/// Puts an item into the team's trash, from where it can come back for 30 days.
pub fn trash(team: &str, item_id: &str) -> Result<()> {
    queue(team, item_id, Action::Trash)
}

pub fn restore(team: &str, item_id: &str) -> Result<()> {
    queue(team, item_id, Action::Restore)
}

fn files(team: &str) -> Result<PathBuf> {
    Ok(folder(team)?.join("files"))
}

/// The downloaded file with this hash, when it is there whole.
pub fn file(team: &str, sha256: &str) -> Result<Option<PathBuf>> {
    ensure!(is_sha256(sha256), "INVALID_ARGUMENTS: {sha256:?} is no file");
    let entries = match fs::read_dir(files(team)?) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("TEAM_UNREADABLE: the team's files could not be read"),
    };
    let named = |path: &PathBuf| path.file_stem().is_some_and(|stem| stem == sha256);
    Ok(entries.flatten().map(|entry| entry.path()).find(named))
}

/// The hashes of the files that are there whole.
pub fn files_here(team: &str) -> Result<HashSet<String>> {
    let entries = match fs::read_dir(files(team)?) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(HashSet::new()),
        Err(error) => return Err(error).context("TEAM_UNREADABLE: the team's files could not be read"),
    };
    let hash = |entry: fs::DirEntry| Some(entry.path().file_stem()?.to_str()?.to_owned());
    Ok(entries.flatten().filter_map(hash).filter(|hash| is_sha256(hash)).collect())
}

/// Where the item's file is while it arrives; `finish` puts it in its place.
pub fn part_of(team: &str, item: &Item) -> Result<PathBuf> {
    let dir = files(team)?;
    fs::create_dir_all(&dir).context(UNWRITABLE)?;
    Ok(dir.join(format!("{PART}{}", file_name(item)?)))
}

fn file_name(item: &Item) -> Result<String> {
    let sha256 = item.sha256.as_deref().filter(|hash| is_sha256(hash));
    let sha256 = sha256.with_context(|| format!("INVALID_ARGUMENTS: {} has no file", item.name))?;
    Ok(item.extension().map_or_else(|| sha256.to_owned(), |extension| format!("{sha256}.{extension}")))
}

/// Makes the file that arrived at `part_of`, once its hash was checked, one of the team's.
pub fn finish(team: &str, item: &Item) -> Result<()> {
    let _lock = lock()?;
    ensure!(self::team(team)?.is_some(), NOT_A_MEMBER);
    fs::rename(part_of(team, item)?, files(team)?.join(file_name(item)?)).context(UNWRITABLE)
}

/// Removes the files no item and no change names any more, such as the logo before the one the team has now.
pub fn tidy_files(team: &str) -> Result<()> {
    let _lock = lock()?;
    let library = library(team)?;
    let named = library.files();
    for entry in fs::read_dir(files(team)?).into_iter().flatten().flatten() {
        let path = entry.path();
        let hash = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| SystemTime::now().duration_since(modified).is_ok_and(|since| since > UNNAMED));
        if old && !named.contains(hash.strip_prefix(PART).unwrap_or(hash)) {
            fs::remove_file(&path).ok();
        }
    }
    Ok(())
}

/// The SHA-256 of a file, in lowercase hex.
pub fn hash_of(path: &Path) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("Reading {}", path.display()))?;
    let (mut hash, mut chunk) = (Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut chunk)? {
            0 => break,
            read => hash.update(&chunk[..read]),
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Copies the file at `from` into the team's folder, to be sent with the item that names it, and returns its hash. For
/// a download `expected` is the hash it must have. `extension` is the item's (`Item::extension`).
pub fn add_file(team: &str, from: &Path, extension: Option<&str>, expected: Option<&str>) -> Result<String> {
    ensure!(self::team(team)?.is_some(), NOT_A_MEMBER);
    let hash = hash_of(from)?;
    ensure!(
        expected.is_none_or(|expected| expected == hash),
        "TEAM_FILE_DAMAGED: a file of the team did not arrive whole"
    );
    if file(team, &hash)?.is_none() {
        let name = extension.map_or_else(|| hash.clone(), |extension| format!("{hash}.{extension}"));
        copy_whole(from, &files(team)?.join(name))?;
    }
    Ok(hash)
}

/// Copies through a file beside `to`, so `to` is never there in part, and stays after a power cut once this returns.
fn copy_whole(from: &Path, to: &Path) -> Result<()> {
    let dir = to.parent().context(UNWRITABLE)?;
    fs::create_dir_all(dir).context(UNWRITABLE)?;
    let part = dir.join(format!(".nuzky-part-{}", new_uuid()));
    // Not `fs::copy`, which would keep the time and the read-only mark of the original.
    let copied = File::open(from).and_then(|mut from| {
        let mut file = File::create(&part)?;
        std::io::copy(&mut from, &mut file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&part, to)
    });
    if copied.is_err() {
        fs::remove_file(&part).ok();
    }
    copied.context(UNWRITABLE)
}

/// The copy of the item's file for projects to use, which stays when the item changes or the account leaves the team.
/// It is called `own-<id>` like what the user adds to the sound library, by which `speech::speaks` knows music.
pub fn keep_for_project(team: &str, item: &Item) -> Result<PathBuf> {
    let sha256 = item.sha256.as_deref().with_context(|| format!("INVALID_ARGUMENTS: {} has no file", item.name))?;
    let from = file(team, sha256)?.with_context(|| {
        format!("TEAM_FILE_MISSING: {} is not downloaded yet. It comes once Nuzky is online.", item.name)
    })?;
    let id = &sha256[..nuzky_engine::speech::OWN_ID_CHARS];
    let name = item.extension().map_or_else(|| format!("own-{id}"), |extension| format!("own-{id}.{extension}"));
    let to = media_dir().join(name);
    if fs::metadata(&to).map(|m| m.len()).ok() != Some(fs::metadata(&from)?.len()) {
        copy_whole(&from, &to)?;
    }
    Ok(to)
}

pub(crate) fn meta_text<'a>(item: &'a Item, field: &str) -> &'a str {
    item.meta.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// The rules among `items` in their order, without the trash.
pub(crate) fn rules_of(items: &[Item]) -> Vec<Item> {
    let mut rules: Vec<Item> =
        items.iter().filter(|item| item.kind == Kind::Rule && item.deleted_at.is_none()).cloned().collect();
    let order = |item: &Item| item.meta.get("order").and_then(Value::as_f64).unwrap_or(f64::MAX);
    rules.sort_by(|a, b| order(a).total_cmp(&order(b)).then_with(|| a.id.cmp(&b.id)));
    rules
}

/// The rows of Settings among `items`, without the trash. Two people who set the same row while one was offline made two
/// items of it: the newer one holds.
pub(crate) fn settings_of(items: &[Item]) -> Vec<Item> {
    let mut settings: Vec<Item> =
        items.iter().filter(|item| item.kind == Kind::Setting && item.deleted_at.is_none()).cloned().collect();
    settings.sort_by_key(|item| std::cmp::Reverse(item.updated_at.parse::<jiff::Timestamp>().ok()));
    let mut seen = std::collections::HashSet::new();
    settings.retain(|item| seen.insert(item.name.clone()));
    settings.sort_by(|a, b| a.name.cmp(&b.name));
    settings
}

/// A row of Settings: its name and value.
pub type Row = (String, String);

/// The rules of the team's style by heading, in their order, and the rows of its Settings.
pub fn style(team: &str) -> Result<(Vec<Item>, Vec<Row>)> {
    let items = library(team)?.seen();
    let settings = settings_of(&items);
    Ok((
        rules_of(&items),
        settings.iter().map(|item| (item.name.clone(), meta_text(item, "value").to_owned())).collect(),
    ))
}

/// The team's style as an EDIT.md to read, none while it says nothing.
pub fn edit_md(team: &str) -> Result<Option<String>> {
    let (rules, settings) = style(team)?;
    if rules.is_empty() && settings.is_empty() {
        return Ok(None);
    }
    let mut sections: Vec<(&str, Vec<&str>)> = Vec::new();
    for rule in &rules {
        match sections.iter_mut().find(|(name, _)| *name == rule.name) {
            Some((_, texts)) => texts.push(meta_text(rule, "text")),
            None => sections.push((&rule.name, vec![meta_text(rule, "text")])),
        }
    }
    let mut out: Vec<String> =
        sections.into_iter().map(|(name, texts)| format!("## {name}\n\n{}", texts.join("\n\n"))).collect();
    if !settings.is_empty() {
        out.push(nuzky_analysis::style::settings_block(&settings).trim_end().to_owned());
    }
    Ok(Some(format!("{}\n", out.join("\n\n"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Two people share a computer and a team: what one of them changed offline waits for them through the other's
    /// sign-in, neither shown to nor sent as the other.
    #[test]
    fn a_change_waits_for_the_account_that_made_it() {
        let [marta, petr] = ["marta", "petr"].map(|name| Some(name.to_owned()));
        let rule = |text: &str| Action::Put {
            kind: Kind::Rule,
            name: "Cuts".into(),
            meta: json!({ "text": text }),
            sha256: None,
        };
        let texts = |library: &Library| -> Vec<String> {
            library.seen().iter().map(|item| meta_text(item, "text").to_owned()).collect()
        };
        let mut library = Library::default().of(petr.clone());
        library.queue(&new_uuid(), rule("Petr's")).unwrap();

        let kept = serde_json::to_string(&library.whole()).unwrap();
        let mut library = serde_json::from_str::<Library>(&kept).unwrap().of(marta.clone());
        assert!(library.pending.is_empty() && library.seen().is_empty());
        library.queue(&new_uuid(), rule("Marta's")).unwrap();

        let kept = serde_json::to_string(&library.whole()).unwrap();
        let library = serde_json::from_str::<Library>(&kept).unwrap();
        assert_eq!(texts(&library.clone().of(petr)), ["Petr's"]);
        assert_eq!(texts(&library.of(marta)), ["Marta's"]);
    }
}
