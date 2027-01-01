//! Keeps the libraries of the person's teams (`nuzky_mcp::team_library`) the same on every member's device, beside the
//! personal sync (`crate::sync`) and apart from it. A round asks which teams the account is in, sends what changed here
//! in the order it was made and takes over what the others changed; then it downloads every file the teams share, so all
//! of it works without the internet. A round comes when Nuzky starts, when its window comes to the front, a moment after
//! a change and every few minutes; a phone rests in the background (`rest`).
//!
//! What was changed here stays in the library's `pending` until the account took it, so nothing that ends a round loses
//! it. When two people changed the same item the account decides: the later change stays and the other is in the item's
//! history. Two rules added apart are two items, so both stay.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use nuzky_account::Account;
use nuzky_account::teams::{ItemChange, Over, TeamError, explain};
use nuzky_mcp::team_library::{self, Action, Change, Item, Kind, Library, Team};
use nuzky_mcp::{team_looks, team_style};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How often the others' changes are looked for while nothing else asks.
const EVERY: Duration = Duration::from_secs(5 * 60);
/// How soon the account is tried again after it could not be reached.
const SOON: Duration = Duration::from_secs(30);
/// A change waits this long for the next one, so a burst of them is one round.
const SETTLE: Duration = Duration::from_secs(1);
const FRONT_EVERY: Duration = Duration::from_secs(30);
/// Left free on the disk beside a file that comes.
const SPARE: u64 = 200 << 20;
/// Times a file waits for its turn.
const TURNS: usize = 5;
const TELL_EVERY: Duration = Duration::from_millis(250);
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// How it stands with one team's library here, the most pressing first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TeamSyncState {
    #[default]
    UpToDate,
    /// Changes are on their way in or out.
    Syncing,
    /// `done` of `total` files are here.
    Downloading,
    /// The account cannot be reached. All that is here works; `waiting` changes and the missing files follow.
    Offline,
    /// The team's storage is full: the files among `waiting` changes stay here until there is room.
    StorageFull,
    /// The account did not take a change; `refused` says why.
    Refused,
    /// Nuzky's author blocked the team or the account.
    Blocked,
    /// Something here is in the way, which `error` says, such as a full disk.
    Failed,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSync {
    pub state: TeamSyncState,
    /// Files of the team that are here, of all it shares.
    pub done: usize,
    pub total: usize,
    /// Changes made here that the account does not have yet.
    pub waiting: usize,
    pub refused: Vec<RefusedChange>,
    pub error: Option<String>,
    /// When this device and the account last agreed, in milliseconds since 1970; none since Nuzky started.
    pub synced_ms: Option<u64>,
}

/// A change made here that the account did not take. It is kept: the person can try again or drop it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedChange {
    pub item_id: String,
    pub kind: Option<Kind>,
    pub name: String,
    pub code: String,
    /// Why, in words for the person.
    pub reason: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamView {
    pub team: Team,
    pub sync: TeamSync,
    /// Changes of its style agents propose that wait for a person.
    pub proposals: usize,
}

/// The teams of the account signed in, as this device knows them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamsView {
    /// Stands for the account signed in. Every command of teams carries it, so none lands in another account signed in
    /// meanwhile; none when signed out.
    pub account: Option<String>,
    pub teams: Vec<TeamView>,
    /// How many teams one account can make.
    pub max_teams: u32,
    /// Whether the account answered since Nuzky started; until then the teams are those of the last time. An account
    /// server that has no teams yet does not count, so New team is offered once it has them.
    pub asked: bool,
    pub offline: bool,
}

/// What this module tells the shell's window.
pub trait Window: Send + Sync + 'static {
    /// Teams, their items or how syncing them goes changed.
    fn changed(&self, view: &TeamsView);
    /// The account is no longer in these teams: they were deleted, or somebody took the person out.
    fn left(&self, teams: &[Team]);
}

#[derive(Default)]
struct Live {
    max_teams: u32,
    asked: bool,
    offline: bool,
    /// What on this device kept the last round from starting.
    error: Option<String>,
    teams: HashMap<String, TeamLive>,
}

#[derive(Clone, Default)]
struct TeamLive {
    syncing: bool,
    downloading: bool,
    blocked: bool,
    error: Option<String>,
    synced_ms: Option<u64>,
}

static WINDOW: OnceLock<Box<dyn Window>> = OnceLock::new();
static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static NUDGED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static FRONT: Mutex<Option<Instant>> = Mutex::new(None);
/// Counts what makes a round under way stop: another account, or a team left.
static ROUND: AtomicU64 = AtomicU64::new(0);
static AGAIN: AtomicBool = AtomicBool::new(false);

const MAX_TEAMS: u32 = 3;

fn live<T>(change: impl FnOnce(&mut Live) -> T) -> T {
    change(LIVE.lock().unwrap().get_or_insert_with(|| Live { max_teams: MAX_TEAMS, ..Live::default() }))
}

fn team_live(team: &str, change: impl FnOnce(&mut TeamLive)) {
    live(|live| change(live.teams.entry(team.to_owned()).or_default()));
    tell_soon();
}

/// A round soon, a moment after the last call.
pub fn nudge() {
    AGAIN.store(true, Ordering::Relaxed);
    *NUDGED.0.lock().unwrap() = true;
    NUDGED.1.notify_all();
}

/// Something changed here: the window shows it now, and it is sent soon.
fn changed_here() {
    nudge();
    tell();
}

pub fn came_to_front() {
    let mut last = FRONT.lock().unwrap();
    if last.is_none_or(|at| at.elapsed() >= FRONT_EVERY) {
        *last = Some(Instant::now());
        nudge();
    }
}

/// Stops the round under way at once, and what it was moving, and starts another one.
pub(crate) fn start_over() {
    ROUND.fetch_add(1, Ordering::Relaxed);
    nudge();
}

/// Somebody signed in or out: the teams shown are those of the account signed in now.
pub fn account_changed(account: &Account) {
    let known = account.subject().and_then(|subject| team_library::sign_in(subject.as_deref()));
    if let Err(error) = known {
        log::warn!("Showing the teams of the account failed: {error:#}");
    }
    live(|live| {
        live.teams.clear();
        live.asked = false;
    });
    start_over();
    tell();
}

/// `tell` while a round goes on, which says more than a window needs to hear and ends with `tell`.
fn tell_soon() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.is_none_or(|at| at.elapsed() >= TELL_EVERY) {
        *last = Some(Instant::now());
        drop(last);
        tell();
    }
}

/// The library or the proposals of a team changed on the disk, maybe by another Nuzky, as an agent's.
pub(crate) fn files_changed() {
    let view = view();
    if view.teams.iter().any(|team| team.sync.waiting > team.sync.refused.len()) && !view.offline {
        nudge();
    }
    if let Some(window) = WINDOW.get() {
        window.changed(&view);
    }
}

/// Says how it stands before a file that takes a while, however soon after the last time.
fn tell_before(bytes: u64) {
    if bytes > 1 << 20 {
        tell();
    }
}

pub(crate) fn tell() {
    if let Some(window) = WINDOW.get() {
        window.changed(&view());
    }
}

pub fn view() -> TeamsView {
    let teams = team_library::teams().inspect_err(|error| log::warn!("Reading the teams failed: {error:#}"));
    let account = team_library::subject().unwrap_or_default();
    let known: Vec<TeamView> = teams
        .unwrap_or_default()
        .into_iter()
        .map(|team| {
            let sync = sync_of(&team).unwrap_or_else(|error| TeamSync {
                state: TeamSyncState::Failed,
                error: Some(format!("{error:#}")),
                ..TeamSync::default()
            });
            let proposals = team_style::view(&team.id).map_or(0, |style| style.proposals.len());
            TeamView { team, sync, proposals }
        })
        .collect();
    live(|live| TeamsView {
        account,
        teams: known,
        max_teams: live.max_teams,
        asked: live.asked,
        offline: live.offline,
    })
}

fn sync_of(team: &Team) -> Result<TeamSync> {
    let library = team_library::library(&team.id)?;
    let here = team_library::files_here(&team.id)?;
    let shared = to_have(&library);
    let done = shared.iter().filter(|item| item.sha256.as_ref().is_some_and(|hash| here.contains(hash))).count();
    let seen = library.seen();
    let refused: Vec<RefusedChange> = library
        .pending
        .iter()
        .filter(|change| !parked(&library, change))
        .filter_map(|change| {
            let code = change.refused.clone()?;
            let item = seen.iter().find(|item| item.id == change.item_id);
            let words = explain(&code);
            Some(RefusedChange {
                item_id: change.item_id.clone(),
                kind: item.map(|item| item.kind),
                name: item.map(|item| item.name.clone()).unwrap_or_default(),
                reason: words.split_once(": ").map_or(words, |(_, words)| words).to_owned(),
                code,
            })
        })
        .collect();
    let waiting = library.pending.iter().filter(|change| !parked(&library, change)).count();
    let (mut now, offline, error) =
        live(|live| (live.teams.get(&team.id).cloned().unwrap_or_default(), live.offline, live.error.clone()));
    now.error = now.error.or(error);
    let full = refused.iter().any(|change| change.code == FULL);
    let state = if now.blocked {
        TeamSyncState::Blocked
    } else if now.downloading {
        TeamSyncState::Downloading
    } else if now.syncing {
        TeamSyncState::Syncing
    } else if offline {
        TeamSyncState::Offline
    } else if full {
        TeamSyncState::StorageFull
    } else if !refused.is_empty() {
        TeamSyncState::Refused
    } else if now.error.is_some() {
        TeamSyncState::Failed
    } else if waiting > 0 || done < shared.len() || now.synced_ms.is_none() {
        TeamSyncState::Syncing
    } else {
        TeamSyncState::UpToDate
    };
    Ok(TeamSync { state, done, total: shared.len(), waiting, refused, error: now.error, synced_ms: now.synced_ms })
}

/// The items whose files belong on this device, each file once.
fn to_have(library: &Library) -> Vec<&Item> {
    let mut seen = std::collections::HashSet::new();
    let shared = library.items.iter().filter(|item| item.deleted_at.is_none());
    shared
        .filter(|item| item.sha256.as_ref().is_some_and(|hash| !library.unusable.contains(hash) && seen.insert(hash)))
        .collect()
}

/// Added here and thrown away here before the account heard of it: it stays in the trash of this device only.
pub(crate) fn parked(library: &Library, change: &Change) -> bool {
    let known = library.items.iter().any(|item| item.id == change.item_id);
    let last = library.pending.iter().rfind(|other| other.item_id == change.item_id);
    !known && last.is_some_and(|last| last.action == Action::Trash)
}

const FULL: &str = "STORAGE_FULL";

/// Syncs on its own thread from now on, first at once.
pub fn start(window: impl Window, account: impl Fn() -> Account + Send + 'static) {
    WINDOW.set(Box::new(window)).ok();
    team_library::on_change(changed_here);
    let spawned = std::thread::Builder::new().name("team-sync".into()).spawn(move || {
        nudge();
        let mut every = EVERY;
        loop {
            {
                let (nudged, woken) = &NUDGED;
                let guard = nudged.lock().unwrap();
                let (mut guard, _) = woken.wait_timeout_while(guard, every, |nudged| !*nudged).unwrap();
                *guard = false;
            }
            std::thread::sleep(SETTLE);
            crate::rest::wait();
            *NUDGED.0.lock().unwrap() = false;
            AGAIN.store(false, Ordering::Relaxed);
            let well = round(&account());
            every = if well { EVERY } else { SOON };
        }
    });
    if let Err(error) = spawned {
        log::error!("Syncing teams could not start: {error}");
    }
}

/// One round, which leaves how it went for `view`. False when the account did not answer, or not all of it.
pub fn round(account: &Account) -> bool {
    let dir = nuzky_session::store::data_dir();
    // Another Nuzky with the same data folder syncs it meanwhile: this one waits.
    let lock = std::fs::create_dir_all(&dir)
        .and_then(|()| {
            std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("team-sync.lock"))
        })
        .and_then(|file| file.lock().map(|()| file));
    let _lock = match lock {
        Ok(lock) => lock,
        Err(error) => {
            log::warn!("Not syncing teams: {error}");
            return true;
        }
    };
    let round = Round { account, number: ROUND.load(Ordering::Relaxed) };
    let ended = round.run();
    live(|live| {
        live.teams.values_mut().for_each(|team| (team.syncing, team.downloading) = (false, false));
        live.offline = matches!(ended, Err(TeamError::Offline(_)));
        if ended.is_ok() || ended.as_ref().is_err_and(|error| error.refusal() == Some("BLOCKED")) {
            live.asked = true;
        }
        if ended.as_ref().is_err_and(|error| error.refusal() == Some("BLOCKED")) {
            live.teams.values_mut().for_each(|team| team.blocked = true);
        }
        live.error = ended.as_ref().err().filter(|error| matches!(error, TeamError::Here(_))).map(plain);
    });
    match &ended {
        Ok(()) | Err(TeamError::Cancelled) => {}
        // Whoever is signed in now gets a round of their own.
        Err(TeamError::SignedOut) => nudge(),
        Err(error) if error.refusal() == Some("NOT_FOUND") => log::info!("The account has no teams yet"),
        Err(error) => log::warn!("Syncing teams failed: {error}"),
    }
    tell();
    !matches!(ended, Err(TeamError::Offline(_) | TeamError::Busy(_)))
}

/// The answer to a change of an item.
#[derive(Deserialize)]
struct Written {
    /// How it is now; none once it was deleted for good.
    item: Option<Item>,
    /// The revision the change made; none when a later one of somebody else's stays.
    made: Option<u64>,
}

/// The answer to which teams the account is in.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    teams: Vec<ListedTeam>,
    #[serde(default)]
    max_teams: Option<u32>,
}

#[derive(Deserialize)]
struct ListedTeam {
    #[serde(flatten)]
    team: Team,
    #[serde(default)]
    blocked: bool,
}

/// Asks which teams the account `subject` is in and takes it over. Answers those not blocked.
pub(crate) fn look(account: &Account, subject: &str) -> Result<Vec<Team>, TeamError> {
    /// The number of the newest question whose answer was taken over.
    static TAKEN: Mutex<u64> = Mutex::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let asked = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    let listed: Listed = account.teams(subject)?;
    let mut taken = TAKEN.lock().unwrap();
    // An answer to a later question was faster: this one may not know a team made since.
    if *taken > asked {
        nudge();
        return Err(TeamError::Cancelled);
    }
    let blocked: Vec<String> = listed.teams.iter().filter(|t| t.blocked).map(|t| t.team.id.clone()).collect();
    let teams: Vec<Team> = listed.teams.into_iter().map(|listed| listed.team).collect();
    // Signed out or into another account while the answer was on its way: it is not for the one there now.
    if account.subject().map_err(here)?.as_deref() != Some(subject) {
        return Err(TeamError::SignedOut);
    }
    let left = team_library::set_teams(Some(subject), teams.clone()).map_err(here)?;
    *taken = asked;
    drop(taken);
    live(|live| {
        live.max_teams = listed.max_teams.unwrap_or(MAX_TEAMS);
        live.asked = true;
        live.offline = false;
        live.teams.retain(|id, _| teams.iter().any(|team| team.id == *id));
        for team in &teams {
            live.teams.entry(team.id.clone()).or_default().blocked = blocked.contains(&team.id);
        }
    });
    if let Some(window) = WINDOW.get().filter(|_| !left.is_empty()) {
        window.left(&left);
    }
    tell();
    Ok(teams.into_iter().filter(|team| !blocked.contains(&team.id)).collect())
}

fn here(error: anyhow::Error) -> TeamError {
    error.downcast::<TeamError>().unwrap_or_else(|error| match error.to_string() {
        text if text.starts_with("ACCOUNT_CHANGED") || text.starts_with("NOT_IN_TEAM") => TeamError::SignedOut,
        _ => TeamError::Here(format!("{error:#}")),
    })
}

struct Round<'a> {
    account: &'a Account,
    number: u64,
}

impl Round<'_> {
    fn cancelled(&self) -> bool {
        ROUND.load(Ordering::Relaxed) != self.number || crate::rest::resting()
    }

    fn go_on(&self) -> Result<(), TeamError> {
        if self.cancelled() { Err(TeamError::Cancelled) } else { Ok(()) }
    }

    fn run(&self) -> Result<(), TeamError> {
        let subject = self.account.subject().map_err(here)?;
        team_library::sign_in(subject.as_deref()).map_err(here)?;
        let Some(subject) = subject else {
            live(|live| *live = Live { max_teams: live.max_teams, ..Live::default() });
            return Ok(());
        };
        // What a round writes is for its account, also when somebody else signs in while it runs.
        let ended = team_library::as_account(&subject, || Ok(self.of_account(&subject)));
        ended.map_err(here)?
    }

    fn of_account(&self, subject: &str) -> Result<(), TeamError> {
        let teams = look(self.account, subject)?;
        let mut well = Vec::new();
        for team in &teams {
            self.go_on()?;
            team_live(&team.id, |live| (live.syncing, live.error) = (true, None));
            let ended = self.exchange(subject, team);
            let ended = self.of_team(team, ended)?;
            team_live(&team.id, |live| live.syncing = false);
            if ended {
                well.push(team);
            }
        }
        for team in well {
            self.go_on()?;
            let ended = self.fetch(subject, team);
            if self.of_team(team, ended)? {
                team_live(&team.id, |live| live.synced_ms = Some(now_ms()));
            }
            team_live(&team.id, |live| live.downloading = false);
        }
        Ok(())
    }

    /// Whether it went well. What is wrong with one team alone does not stop the others.
    fn of_team(&self, team: &Team, ended: Result<(), TeamError>) -> Result<bool, TeamError> {
        let error = match ended {
            Ok(()) => None,
            Err(error) => match (&error, error.refusal()) {
                (TeamError::Offline(_) | TeamError::Busy(_) | TeamError::Cancelled | TeamError::SignedOut, _) => {
                    return Err(error);
                }
                // Out of the team since it was listed: the next round hears so.
                (_, Some("NOT_FOUND")) => {
                    nudge();
                    return Ok(false);
                }
                (_, Some("BLOCKED")) => {
                    team_live(&team.id, |live| live.blocked = true);
                    return Ok(false);
                }
                _ => Some(plain(&error)),
            },
        };
        if let Some(error) = &error {
            log::warn!("Syncing a team failed: {error}");
        }
        let well = error.is_none();
        // What was wrong with one change of the round stays said.
        if !well {
            team_live(&team.id, |live| live.error = error);
        }
        Ok(well)
    }

    /// Takes the others' changes and sends those made here.
    fn exchange(&self, subject: &str, team: &Team) -> Result<(), TeamError> {
        let library = team_library::library(&team.id).map_err(here)?;
        if library.seq != team.seq || library.incomplete_in.as_deref().is_some_and(|version| version != VERSION) {
            self.pull(subject, team)?;
        }
        if self.send(subject, team)? {
            self.pull(subject, team)?;
        }
        place_looks(&team.id);
        Ok(())
    }

    fn pull(&self, subject: &str, team: &Team) -> Result<(), TeamError> {
        #[derive(Deserialize)]
        struct Changed {
            seq: u64,
            #[serde(default)]
            reset: bool,
            items: Vec<Value>,
            #[serde(default)]
            gone: Vec<String>,
        }
        let library = team_library::library(&team.id).map_err(here)?;
        let anew = library.incomplete_in.as_deref().is_some_and(|version| version != VERSION);
        let since = if anew { 0 } else { library.seq };
        let changed: Changed = self.account.team_items(subject, &team.id, since)?;
        let count = changed.items.len();
        let items: Vec<Item> = changed.items.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect();
        if items.len() < count {
            log::warn!("{} items of a team are for a newer Nuzky", count - items.len());
        }
        team_library::update(&team.id, |library| {
            if changed.reset {
                library.items.clear();
            }
            if items.len() < count {
                library.incomplete_in = Some(VERSION.into());
            } else if anew {
                library.incomplete_in = None;
            }
            library.seq = changed.seq;
            for item in items {
                take(library, item);
            }
            library.items.retain(|item| !changed.gone.contains(&item.id));
            Ok(())
        })
        .map_err(here)?;
        tell_soon();
        Ok(())
    }

    /// Sends the changes that wait, in their order. One the account refuses stays with its reason, holds back only later
    /// changes of the same item, and the others go on. Answers whether anything was sent.
    fn send(&self, subject: &str, team: &Team) -> Result<bool, TeamError> {
        let mut used = team.used_bytes;
        let mut held: Vec<String> = Vec::new();
        let mut any = false;
        let ids: Vec<String> = {
            let library = team_library::library(&team.id).map_err(here)?;
            library.pending.iter().map(|change| change.id.clone()).collect()
        };
        for id in ids {
            self.go_on()?;
            let library = team_library::library(&team.id).map_err(here)?;
            // Taken back or replaced by a newer one since.
            let Some(change) = library.pending.iter().find(|change| change.id == id) else { continue };
            // Room may have come since; nothing else the account refused changes by itself.
            let refused = change.refused.as_deref().is_some_and(|code| code != FULL);
            if held.contains(&change.item_id) || refused || parked(&library, change) {
                held.push(change.item_id.clone());
                continue;
            }
            match self.send_one(subject, team, &library, change, &mut used) {
                Ok(written) => {
                    any = true;
                    let settled = |library: &mut Library| {
                        settle(library, change, written);
                        Ok(())
                    };
                    team_library::update(&team.id, settled).map_err(here)?;
                }
                Err(error) => match error.refusal() {
                    // Not of this change, but of the team or its storage: it waits as it is.
                    None | Some("NOT_FOUND" | "BLOCKED") => return Err(error),
                    Some("FILES_UNAVAILABLE") => {
                        held.push(change.item_id.clone());
                        team_live(&team.id, |live| live.error = Some(plain(&error)));
                    }
                    Some(code) => {
                        log::info!("The account refused a change of a team: {code}");
                        held.push(change.item_id.clone());
                        let refuse = |library: &mut Library| {
                            if let Some(waiting) = library.pending.iter_mut().find(|change| change.id == id) {
                                waiting.refused = Some(code.to_owned());
                            }
                            Ok(())
                        };
                        team_library::update(&team.id, refuse).map_err(here)?;
                    }
                },
            }
            tell_soon();
        }
        Ok(any)
    }

    /// What the account says of `change`, when it does.
    fn send_one(
        &self,
        subject: &str,
        team: &Team,
        library: &Library,
        change: &Change,
        used: &mut u64,
    ) -> Result<Option<Written>, TeamError> {
        let known = library.items.iter().any(|item| item.id == change.item_id);
        let over = over(change);
        match &change.action {
            Action::Put { kind, name, meta, sha256 } => {
                let written = ItemChange { over, kind: *kind, name, meta, sha256: sha256.as_deref() };
                // Its file goes once the account asks for it: it may have the change already, whose answer got lost.
                let mut put = |item: &str, written: &ItemChange<Kind>| {
                    let answer = self.account.put_team_item::<Written>(subject, &team.id, item, written);
                    match (&answer, sha256.as_deref()) {
                        (Err(error), Some(hash)) if error.refusal() == Some("NO_FILE") => {
                            self.upload(subject, team, hash, used)?;
                            self.account.put_team_item(subject, &team.id, item, written)
                        }
                        _ => answer,
                    }
                };
                let answer = put(&change.item_id, &written);
                if answer.as_ref().is_err_and(|error| error.refusal() == Some("GONE")) {
                    // Deleted for good there while somebody worked on it here, whose work stays as a new item.
                    let again = ItemChange { over: Over { revision: 0, ..over }, ..written };
                    return put(&change.id, &again).map(|_| None);
                }
                Ok(Some(answer?))
            }
            Action::Trash | Action::Restore if !known => Ok(None),
            Action::Trash => gone_is_fine(self.account.trash_team_item(subject, &team.id, &change.item_id, over)),
            Action::Restore => gone_is_fine(self.account.restore_team_item(subject, &team.id, &change.item_id, over)),
        }
    }

    fn upload(&self, subject: &str, team: &Team, hash: &str, used: &mut u64) -> Result<(), TeamError> {
        let gone = || TeamError::Refused { code: "NO_FILE".into(), used_bytes: None, limit_bytes: None };
        let path = team_library::file(&team.id, hash).map_err(here)?.ok_or_else(gone)?;
        let size = std::fs::metadata(&path).map_err(|_| gone())?.len();
        // One in the trash there, or sent before without its item, counts already.
        if self.account.has_team_file(subject, &team.id, hash)? {
            return Ok(());
        }
        if *used + size > team.limit_bytes {
            let (used_bytes, limit_bytes) = (Some(*used), Some(team.limit_bytes));
            return Err(TeamError::Refused { code: FULL.into(), used_bytes, limit_bytes });
        }
        tell_before(size);
        self.in_turn(&|| self.account.upload_team_file(subject, &team.id, hash, &path, &|| self.cancelled()))?;
        *used += size;
        Ok(())
    }

    /// Moves a file, waiting while the account has as many under way as it may, as from the person's other devices.
    fn in_turn(&self, transfer: &dyn Fn() -> Result<(), TeamError>) -> Result<(), TeamError> {
        for _ in 0..TURNS {
            let ended = transfer();
            let Err(TeamError::Busy(seconds)) = ended else { return ended };
            let until = Instant::now() + Duration::from_secs(seconds.clamp(1, 60));
            while Instant::now() < until {
                self.go_on()?;
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        transfer()
    }

    /// Downloads the files that are not here, so the team's library works without the internet.
    fn fetch(&self, subject: &str, team: &Team) -> Result<(), TeamError> {
        let library = team_library::library(&team.id).map_err(here)?;
        let there = team_library::files_here(&team.id).map_err(here)?;
        let missing: Vec<&Item> = to_have(&library)
            .into_iter()
            .filter(|item| item.sha256.as_ref().is_some_and(|hash| !there.contains(hash)))
            .collect();
        for item in &missing {
            self.go_on()?;
            // A change made here goes first; the round after it brings the rest.
            if AGAIN.load(Ordering::Relaxed) {
                return Ok(());
            }
            team_live(&team.id, |live| live.downloading = true);
            tell_before(item.size.unwrap_or(0));
            self.fetch_one(subject, team, item)?;
        }
        team_library::tidy_files(&team.id).map_err(here)
    }

    fn fetch_one(&self, subject: &str, team: &Team, item: &Item) -> Result<(), TeamError> {
        let hash = item.sha256.as_deref().unwrap_or_default();
        let part = team_library::part_of(&team.id, item).map_err(here)?;
        let room = part.parent().and_then(crate::speech::free_bytes);
        let have = std::fs::metadata(&part).map_or(0, |meta| meta.len());
        if room.is_some_and(|free| free < item.size.unwrap_or(0).saturating_sub(have).saturating_add(SPARE)) {
            return Err(TeamError::Here("NO_SPACE: This device is out of space for the team's files.".into()));
        }
        let mut arrived = Err(TeamError::Damaged);
        for _ in 0..2 {
            arrived =
                self.in_turn(&|| self.account.download_team_file(subject, &team.id, hash, &part, &|| self.cancelled()));
            if arrived != Err(TeamError::Damaged) {
                break;
            }
        }
        match arrived {
            Ok(()) => {}
            // Purged since the list was read, or of a history the file is gone from.
            Err(error) if error.refusal() == Some("NOT_FOUND") => {
                AGAIN.store(true, Ordering::Relaxed);
                return Ok(());
            }
            Err(error) => return Err(error),
        }
        if let Err(why) = check(item.kind, &part) {
            log::warn!("A file of a team is not what it says: {why:#}");
            std::fs::remove_file(&part).ok();
            let refuse = |library: &mut Library| {
                library.unusable.insert(hash.to_owned());
                Ok(())
            };
            return team_library::update(&team.id, refuse).map_err(here);
        }
        team_library::finish(&team.id, item).map_err(here)?;
        if matches!(item.kind, Kind::Font | Kind::Lut) {
            place_looks(&team.id);
        }
        tell_soon();
        Ok(())
    }
}

/// The device that shares a file checks what it is, and so does every one that takes it.
fn check(kind: Kind, path: &Path) -> Result<()> {
    crate::teams::check_file(kind, path).map(drop)
}

/// What a change is over, as the account hears it.
pub(crate) fn over(change: &Change) -> Over<'_> {
    Over { id: &change.id, revision: change.revision, changed_at: &change.changed_at }
}

fn gone_is_fine(ended: Result<Written, TeamError>) -> Result<Option<Written>, TeamError> {
    match ended {
        Err(error) if error.refusal() == Some("NOT_FOUND") => Ok(None),
        ended => ended.map(Some),
    }
}

/// Puts what the account says of an item in the library, unless a newer answer was faster.
pub(crate) fn take(library: &mut Library, item: Item) {
    match library.items.iter_mut().find(|known| known.id == item.id) {
        Some(known) if known.seq > item.seq => {}
        Some(known) => *known = item,
        None => library.items.push(item),
    }
}

/// Lets go of a change the account took. What was changed here while it was on its way is over the item it made, and a
/// trash or restore taken back meanwhile is undone there too.
fn settle(library: &mut Library, sent: &Change, written: Option<Written>) {
    let waited = library.pending.iter().any(|change| change.id == sent.id);
    library.pending.retain(|change| change.id != sent.id);
    let more = library.pending.iter().any(|change| change.item_id == sent.item_id);
    let away = match sent.action {
        Action::Trash => Some(true),
        Action::Restore => Some(false),
        Action::Put { .. } => None,
    };
    if let Some(away) = away
        && let Some(known) = library.items.iter_mut().find(|known| known.id == sent.item_id)
    {
        known.deleted_at = away.then(|| sent.changed_at.clone());
        if !waited && !more {
            let action = if away { Action::Restore } else { Action::Trash };
            library.pending.push(Change { id: uuid::Uuid::new_v4().to_string(), action, ..sent.clone() });
        }
    }
    let Some(Written { item, made }) = written else { return };
    for change in library.pending.iter_mut().filter(|change| change.item_id == sent.item_id) {
        // Only over the revision of its own: over a later one of somebody else's it would undo that one.
        if let Some(made) = made.filter(|_| change.revision == sent.revision) {
            change.revision = made;
        }
    }
    match item {
        Some(item) => take(library, item),
        None => library.items.retain(|known| known.id != sent.item_id),
    }
}

/// Puts the team's fonts and LUTs where every renderer looks for them.
pub(crate) fn place_looks(team: &str) {
    if let Err(error) = team_looks::place(team) {
        log::warn!("Putting a team's fonts and LUTs in place failed: {error:#}");
    }
}

fn plain(error: &TeamError) -> String {
    let text = error.to_string();
    match text.split_once(": ") {
        Some((code, words)) if code.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') => words.to_owned(),
        _ => text,
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}
