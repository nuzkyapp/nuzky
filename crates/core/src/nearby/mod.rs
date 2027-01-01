//! Keeps the projects the same on a person's phone and computer. Both sign in to the same Nuzky account, which tells the
//! phone where the computer is on the network and which key it proves; everything else goes straight between them.
//!
//! The computer listens (`computer`), the phone connects and decides (`phone`, `plan`). A project goes over with its
//! media (`carry`) and becomes one undo step where it arrives, so what was there stays in Versions. Files wait in
//! `nearby` of the data folder until all of a project is there, and go on where they stopped.

pub(crate) mod carry;
mod computer;
mod phone;
mod plan;
mod wire;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use nuzky_account::{Account, Device, Kind};
use nuzky_engine::Project;
use nuzky_session::host::Host;
use nuzky_session::{Expect, store};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::library::{Library, key};
use carry::{Carried, Notes, Part, What};
use plan::Agreed;
pub use plan::Removed;

/// Room a device keeps free whatever is copied to it.
const SPARE: u64 = 2 << 30;
const CHUNK: usize = 1 << 20;
/// What the phone takes by itself, the newest projects first, unless the person chose otherwise.
const LIMIT_GB: u64 = 20;
/// Files that arrived for a project that never came whole are deleted after this long.
const STALE: Duration = Duration::from_secs(14 * 24 * 60 * 60);
/// What was deleted is remembered this long for devices that were away.
const REMEMBERED_MS: u64 = 90 * 24 * 60 * 60 * 1000;

/// What the app around it does.
pub trait Place: Send + Sync + 'static {
    fn account(&self) -> Account;
    fn library(&self) -> Arc<Library>;
    /// The project open in the app.
    fn open(&self) -> Option<Arc<Host>>;
    /// `status` says something new.
    fn changed(&self);
    /// Projects came, changed or went.
    fn projects_changed(&self);
    /// The person deleted the project on another device.
    fn trash(&self, path: &Path) -> Result<()>;
    /// Takes the project off this device, whose copy another one has.
    fn remove(&self, path: &Path) -> Result<()>;
    /// `folder` of `media` belongs to a project that is not saved yet, or no longer needs this.
    fn hold(&self, folder: &str, on: bool);
    /// Runs before any project is read.
    fn prepare(&self) {}
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NearbyDevice"))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "ts", ts(type = r#""computer" | "phone""#))]
    pub kind: Kind,
    /// Connected to this device now.
    pub here: bool,
    /// When it was last, in milliseconds since 1970.
    pub last_ms: Option<u64>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NearbyCopying"))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copying {
    pub id: String,
    pub name: String,
    pub device: String,
    /// From this device; otherwise to it.
    pub sending: bool,
    pub done: u64,
    pub total: u64,
    pub seconds_left: Option<u64>,
}

/// A project another device has and this one does not.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NearbyProject"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct There {
    pub id: String,
    pub name: String,
    pub device: String,
    pub duration_us: i64,
    pub modified_ms: u64,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// Changes with the picture `poster` gives.
    pub hash: String,
    /// It is on its way, or waits for its turn.
    pub coming: bool,
    /// Only a newer Nuzky opens it.
    pub newer: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NearbyVersion"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub modified_ms: u64,
    pub duration_us: i64,
}

/// A project changed on both devices before they met.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NearbyClash"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clash {
    pub id: String,
    pub path: String,
    pub name: String,
    pub device: String,
    pub mine: Version,
    pub theirs: Version,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "NearbyStatus"))]
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    /// The other devices of the account.
    pub devices: Vec<Seen>,
    pub copying: Option<Copying>,
    /// The person stopped copying until they start it again or Nuzky does.
    pub paused: bool,
    /// Why something does not copy, in plain words.
    pub problem: Option<String>,
    pub there: Vec<There>,
    pub clashes: Vec<Clash>,
    /// The device each project was last changed on, by path, when it was another one.
    pub changed_on: BTreeMap<String, String>,
    /// How much the phone takes by itself, in gigabytes; none for everything.
    pub limit_gb: Option<u64>,
    /// The account was made moments ago and has no other device: perhaps not the one the person uses elsewhere.
    pub new_account: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Peer {
    projects: BTreeMap<String, Agreed>,
    last_ms: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gone {
    how: Removed,
    at_ms: u64,
    /// The device the person deleted it on, when that was not this one.
    by: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Origin {
    device: String,
    hash: String,
}

/// `nearby/state.json`: what this device remembers between starts.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct State {
    /// By the other device's id.
    peers: BTreeMap<String, Peer>,
    /// The account's devices when it last said, to name them without the network.
    devices: Vec<Device>,
    notes: Notes,
    /// What the person deleted or took off this device.
    gone: BTreeMap<String, Gone>,
    /// Where a project's present version came from.
    from: BTreeMap<String, Origin>,
    /// The bytes of the projects this phone took from a computer.
    taken: BTreeMap<String, u64>,
    /// None is the usual limit, 0 no limit.
    limit_gb: Option<u64>,
}

/// A project of this device's library.
#[derive(Clone)]
struct Mine {
    id: String,
    path: PathBuf,
    name: String,
    duration_us: i64,
    modified_ms: u64,
    size: (u32, u32),
    carried: Arc<Carried>,
    /// An AI edits it, or a leftover edit waits for an answer.
    busy: bool,
    /// It is of a team, which an older Nuzky does not know.
    team: bool,
}

/// A project as one device lists it to the other.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    id: String,
    name: String,
    duration_us: i64,
    modified_ms: u64,
    width: u32,
    height: u32,
    bytes: u64,
    hash: String,
    busy: bool,
    newer: bool,
}

/// What the phone asks. A file's bytes follow `Take`, and the answer to `File`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Ask {
    /// `bulk`: this connection only carries files. `teams`: the phone knows projects of teams, which an older one does
    /// not say.
    Hello {
        id: String,
        name: String,
        bulk: bool,
        #[serde(default)]
        teams: bool,
    },
    /// What is there, unless it still is what the phone saw as `seen`. `open` is the project in its editor.
    /// `busy`: an AI edits it there, so the phone cannot give it back yet.
    Look {
        seen: String,
        open: Option<String>,
        busy: bool,
    },
    Read {
        id: String,
    },
    Poster {
        id: String,
    },
    File {
        key: String,
        from: u64,
        whole: Whole,
    },
    /// The phone is about to send this project; answers how much of each file is missing.
    Offer {
        project: Listed,
        parts: Vec<Part>,
        poster: Option<String>,
    },
    Take {
        part: Part,
        from: u64,
        whole: Whole,
    },
    Write {
        id: String,
        body: Value,
        base: Option<String>,
        modified_ms: u64,
    },
    Trash {
        id: String,
        base: String,
    },
    /// The phone's editor opens the project. When it only comes back to it, `seen` says what it last saw there.
    Edit {
        id: String,
        seen: Option<String>,
    },
    /// The computer may edit it again.
    Give {
        id: String,
    },
}

/// The project a file is copied for, and how far all of it is, which both devices show.
#[derive(Clone, Serialize, Deserialize)]
struct Whole {
    id: String,
    name: String,
    /// Before this file goes on.
    done: u64,
    total: u64,
}

impl Whole {
    fn copying(&self, device: &str, sending: bool) -> Copying {
        Copying {
            id: self.id.clone(),
            name: self.name.clone(),
            device: device.to_owned(),
            sending,
            done: self.done,
            total: self.total,
            seconds_left: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum Answer {
    Done,
    /// To the hello of a phone that knows teams, from a computer that does too; an older one says `Done`.
    Hello {
        teams: bool,
    },
    /// As the phone saw it.
    Same {
        wanted: Option<String>,
    },
    There {
        version: String,
        projects: Vec<Listed>,
        deleted: Vec<String>,
        wanted: Option<String>,
    },
    Project {
        project: Listed,
        body: Value,
        parts: Vec<Part>,
    },
    Poster {
        png: Option<String>,
    },
    Bytes {
        count: u64,
    },
    /// The files still missing, with how much of each is there.
    Need {
        files: Vec<(String, u64)>,
    },
    Written {
        hash: String,
    },
    /// It changed there meanwhile.
    Changed,
    /// Whether the phone may edit it, and as what the computer has it.
    Edit {
        granted: bool,
        hash: Option<String>,
    },
    No {
        why: String,
    },
}

/// The project the phone's editor has open.
#[derive(Clone)]
struct Editing {
    id: String,
    /// The person asked for it just now, so the computer gives it up.
    asked: bool,
    /// None until the computer answered.
    granted: Option<bool>,
}

struct Holder {
    device: String,
    name: String,
    lost: Option<Instant>,
    /// An AI works on it there.
    busy: bool,
}

#[derive(Default)]
struct Live {
    signed_in: bool,
    new_account: bool,
    devices: Vec<Device>,
    /// Connections of each device, by its id.
    here: HashMap<String, usize>,
    copying: Option<Copying>,
    paused: bool,
    problem: Option<String>,
    /// By the device that has them.
    there: BTreeMap<String, Vec<There>>,
    clashes: Vec<Clash>,
    /// Pictures of projects only another device has.
    posters: HashMap<String, (String, Vec<u8>)>,
    /// The version the person chose, with the hashes it was chosen between.
    chosen: HashMap<String, (bool, String, String)>,
    /// The phone's: projects the person wants here whatever the limit.
    asked_for: HashSet<String>,
    editing: Option<Editing>,
    /// The computer's: who edits a project.
    holders: HashMap<String, Holder>,
    /// The computer's: the project the person wants back from the phone, and since when.
    wanted: Option<(String, Instant)>,
    /// The computer's: the files of each project a phone is sending, by phone and project.
    offers: HashMap<(String, String), Vec<Part>>,
    /// The phone's: the project a computer keeps for itself now, and its name.
    refused: Option<(String, String)>,
    carried: HashMap<PathBuf, (String, Arc<Carried>, Head)>,
}

#[derive(Clone)]
struct Head {
    name: String,
    duration_us: i64,
    size: (u32, u32),
    team: bool,
}

pub struct Nearby {
    place: Box<dyn Place>,
    kind: Kind,
    me: wire::Identity,
    state: Mutex<State>,
    live: Mutex<Live>,
    /// Counts what may change what there is to do.
    news: (Mutex<u64>, Condvar),
    told: Mutex<Option<Instant>>,
    stop_copying: AtomicBool,
    /// The person asked for something, so what failed a moment ago is tried again at once.
    at_once: AtomicBool,
    /// This device is signing out, so the account is told nothing more of it.
    leaving: AtomicBool,
    /// One project arrives at a time.
    arriving: Mutex<()>,
    /// `Place::prepare` is done.
    ready: OnceLock<()>,
}

static NEARBY: OnceLock<Arc<Nearby>> = OnceLock::new();

/// The running one, once `start` ran.
pub fn nearby() -> Option<&'static Arc<Nearby>> {
    NEARBY.get()
}

/// Starts looking for the person's other devices whenever somebody is signed in.
pub fn start(place: impl Place) {
    let me = match wire::Identity::new() {
        Ok(me) => me,
        Err(error) => return log::error!("Projects do not copy between devices: {error:#}"),
    };
    let kind = if crate::account::phone().is_some() { Kind::Phone } else { Kind::Computer };
    let state = nuzky_session::read_settings::<State>(&state_path(), "What was copied between your devices");
    let state = state.unwrap_or_default();
    let nearby = Arc::new(Nearby {
        place: Box::new(place),
        kind,
        me,
        state: Mutex::new(state.clone()),
        live: Mutex::new(Live { devices: state.devices.clone(), ..Live::default() }),
        news: (Mutex::new(0), Condvar::new()),
        told: Mutex::new(None),
        stop_copying: AtomicBool::new(false),
        at_once: AtomicBool::new(false),
        leaving: AtomicBool::new(false),
        arriving: Mutex::new(()),
        ready: OnceLock::new(),
    });
    if NEARBY.set(nearby.clone()).is_err() {
        return;
    }
    let started = std::thread::Builder::new().name("nearby".into()).spawn(move || {
        nearby.place.prepare();
        nearby.ready.set(()).ok();
        nearby.tidy();
        match nearby.kind {
            Kind::Computer => computer::run(&nearby),
            Kind::Phone => phone::run(&nearby),
        }
    });
    if let Err(error) = started {
        log::error!("Projects do not copy between devices: {error}");
    }
}

/// Held while the app opens a project, so none arrives for it at the same moment. Taken before anything `Place::open`
/// needs.
pub fn still() -> Option<std::sync::MutexGuard<'static, ()>> {
    nearby().map(|nearby| nearby.arriving.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

/// Something changed that may need copying: a sign-in, an edit, the app coming to the front.
pub fn nudge() {
    if let Some(nearby) = nearby() {
        nearby.nudge();
    }
}

fn dir() -> PathBuf {
    store::data_dir().join("nearby")
}

fn state_path() -> PathBuf {
    dir().join("state.json")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

fn staged(key: &str) -> PathBuf {
    dir().join(key)
}

fn part_of(key: &str) -> PathBuf {
    dir().join(format!("{key}.part"))
}

/// What a person reads about why something does not copy.
fn words(error: &anyhow::Error) -> String {
    let text = format!("{error:#}").replace(store::BUSY, "PROJECT_BUSY");
    let code =
        text.split(": ").find(|part| part.len() > 3 && part.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'));
    match code {
        Some("FULL_HERE") => "There isn't enough free space on this device for the next project.".into(),
        Some("FULL_THERE") => "There isn't enough free space on your other device for the next project.".into(),
        Some("NEWER_NUZKY" | "NEWER_FORMAT" | "NEWER_PROJECT") => {
            "One of your devices has a newer Nuzky. Update both to copy every project.".into()
        }
        Some("PROJECT_BUSY") => {
            "A project is open in another Nuzky window, so it doesn't copy until that closes.".into()
        }
        _ => "A project could not be copied. Nuzky tries again by itself.".into(),
    }
}

impl Nearby {
    pub fn nudge(&self) {
        *self.news.0.lock().unwrap() += 1;
        self.news.1.notify_all();
    }

    /// Waits for news after `seen`, at most `long`; answers the count to wait from next.
    fn wait(&self, seen: u64, long: Duration) -> u64 {
        let guard = self.news.0.lock().unwrap();
        *self.news.1.wait_timeout_while(guard, long, |count| *count == seen).unwrap().0
    }

    fn news(&self) -> u64 {
        *self.news.0.lock().unwrap()
    }

    /// Tells the app that `status` changed.
    fn tell(&self) {
        *self.told.lock().unwrap() = Some(Instant::now());
        self.place.changed();
    }

    /// `tell` at most four times a second, for progress.
    fn tell_progress(&self) {
        if self.told.lock().unwrap().is_none_or(|at| at.elapsed() >= Duration::from_millis(250)) {
            self.tell();
        }
    }

    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.state.lock().unwrap();
        let value = change(&mut state);
        let saved = std::fs::create_dir_all(dir())
            .map_err(anyhow::Error::from)
            .and_then(|()| nuzky_session::write_json_atomic(&state_path(), &*state));
        if let Err(error) = saved {
            log::warn!("Cannot save what was copied between devices: {error:#}");
        }
        value
    }

    fn say(&self, problem: Option<String>) {
        let mut live = self.live.lock().unwrap();
        if live.problem != problem {
            live.problem = problem;
            drop(live);
            self.tell();
        }
    }

    /// `status` after reading the projects again, for a screen that lists them.
    pub fn fresh_status(&self) -> Status {
        self.mine();
        self.status()
    }

    pub fn status(&self) -> Status {
        let state = self.state.lock().unwrap();
        let live = self.live.lock().unwrap();
        let id = self.place.account().device_id();
        let devices = live.devices.iter().filter(|device| Some(&device.id) != id.as_ref());
        let devices = devices.map(|device| Seen {
            id: device.id.clone(),
            name: device.name.clone(),
            kind: device.kind,
            here: live.here.contains_key(&device.id),
            last_ms: state.peers.get(&device.id).map(|peer| peer.last_ms).filter(|at| *at > 0),
        });
        let mut there: Vec<There> = Vec::new();
        for project in live.there.values().flatten() {
            if !there.iter().any(|known| known.id == project.id) {
                there.push(project.clone());
            }
        }
        there.sort_by_key(|project| std::cmp::Reverse(project.modified_ms));
        let mut changed_on = BTreeMap::new();
        for (path, (_, carried, _)) in &live.carried {
            if let Some(from) = state.from.get(&carry::id_of(path)).filter(|from| from.hash == carried.hash) {
                changed_on.insert(key(path), from.device.clone());
            }
        }
        Status {
            signed_in: live.signed_in,
            devices: devices.collect(),
            copying: live.copying.clone(),
            paused: live.paused,
            problem: live.problem.clone(),
            there,
            clashes: live.clashes.clone(),
            changed_on,
            limit_gb: match state.limit_gb {
                None => Some(LIMIT_GB),
                Some(0) => None,
                Some(limit) => Some(limit),
            },
            new_account: live.new_account,
        }
    }

    /// The picture of a project only another device has, as a PNG.
    pub fn poster(&self, id: &str) -> Option<Vec<u8>> {
        self.live.lock().unwrap().posters.get(id).map(|(_, png)| png.clone())
    }

    /// Stops copying until `on` starts it again.
    pub fn copy(&self, on: bool) {
        self.live.lock().unwrap().paused = !on;
        self.stop_copying.store(!on, Ordering::Relaxed);
        self.at_once.store(on, Ordering::Release);
        self.tell();
        self.nudge();
    }

    /// How much the phone takes by itself, in gigabytes; none for everything.
    pub fn set_limit(&self, gigabytes: Option<u64>) {
        self.change(|state| state.limit_gb = Some(gigabytes.unwrap_or(0)));
        self.tell();
        self.nudge();
    }

    /// The new account is the one the person means.
    pub fn keep_account(&self) {
        self.live.lock().unwrap().new_account = false;
        self.tell();
    }

    /// Brings a project over whatever the limit.
    pub fn bring(&self, id: &str) {
        self.change(|state| state.gone.remove(id));
        self.live.lock().unwrap().asked_for.insert(id.to_owned());
        self.at_once.store(true, Ordering::Release);
        self.nudge();
    }

    /// Goes on with this device's version of a project changed on both, or with the other one's.
    pub fn choose(&self, id: &str, mine: bool) -> Result<()> {
        let mut live = self.live.lock().unwrap();
        let chosen = live.chosen.get_mut(id).context("CHANGED: the project is no longer changed on both")?;
        chosen.0 = mine;
        live.clashes.retain(|clash| clash.id != id);
        drop(live);
        self.tell();
        self.nudge();
        Ok(())
    }

    /// Whether another device has this project as it is here, so it can go from this one alone.
    pub fn is_elsewhere(&self, path: &Path) -> bool {
        let id = carry::id_of(path);
        let Some(mine) = self.mine().into_iter().find(|mine| mine.id == id) else { return false };
        let state = self.state.lock().unwrap();
        state.peers.values().any(|peer| peer.projects.get(&id).is_some_and(|a| a.mine == mine.carried.hash))
    }

    /// The person deletes the projects at `paths`: from this device alone, or from all of them.
    pub fn removed(&self, paths: &[PathBuf], how: Removed) {
        self.change(|state| {
            for path in paths {
                let id = carry::id_of(path);
                state.taken.remove(&id);
                if !state.peers.is_empty() {
                    state.gone.insert(id, Gone { how, at_ms: now_ms(), by: None });
                }
            }
        });
        self.nudge();
    }

    /// Takes a project another device has off this one.
    pub fn take_off(&self, path: &Path) -> Result<()> {
        self.place.remove(path)?;
        self.place.projects_changed();
        Ok(())
    }

    /// The person deleted a project on `device`: it goes to the Trash here too, and from every other device that has it
    /// as it is.
    fn trash_for(&self, device: &str, id: &str, path: &Path) -> Result<()> {
        let gone = Gone { how: Removed::Everywhere, at_ms: now_ms(), by: Some(device.to_owned()) };
        self.change(|state| state.gone.insert(id.to_owned(), gone));
        if let Err(error) = self.place.trash(path) {
            self.change(|state| state.gone.remove(id));
            return Err(error);
        }
        self.place.projects_changed();
        Ok(())
    }

    /// The person put deleted projects back.
    pub fn restored(&self, paths: &[PathBuf]) {
        self.change(|state| {
            for path in paths {
                let id = carry::id_of(path);
                state.gone.remove(&id);
                for peer in state.peers.values_mut() {
                    peer.projects.remove(&id);
                }
            }
        });
        self.nudge();
    }

    /// Somebody signed in, or signing out did not work.
    pub fn signed_in(&self) {
        self.leaving.store(false, Ordering::Release);
        self.nudge();
    }

    /// Ends what this device does for the account, before it signs out.
    pub fn sign_out(&self) {
        self.leaving.store(true, Ordering::Release);
        if let Err(error) = self.place.account().leave() {
            log::warn!("Taking this device off the Nuzky account failed: {error:#}");
        }
        self.signed_out();
    }

    fn signed_out(&self) {
        let paused = {
            let mut live = self.live.lock().unwrap();
            if !live.signed_in && live.devices.is_empty() {
                return;
            }
            std::mem::take(&mut *live).paused
        };
        self.live.lock().unwrap().paused = paused;
        self.change(|state| state.devices.clear());
        if let Some(host) = self.place.open() {
            host.session.lend(None).ok();
        }
        self.tell();
        self.nudge();
    }

    /// The projects of this device, as they are now.
    fn mine(&self) -> Vec<Mine> {
        self.ready.wait();
        let open = self.place.open().map(|host| (key(&host.session.path()), host));
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for path in self.place.library().files() {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let modified = meta.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok()).unwrap_or_default();
            let host = open.as_ref().filter(|(open, _)| *open == key(&path)).map(|(_, host)| host);
            let stamp = match host {
                Some(host) => {
                    let stamp = host.session.stamp();
                    format!("{}:{}", stamp.session_epoch, stamp.revision)
                }
                None => format!("{}:{}", modified.as_nanos(), meta.len()),
            };
            seen.insert(path.clone());
            let known = self.live.lock().unwrap().carried.get(&path).filter(|known| known.0 == stamp).cloned();
            let (busy, known) = match host.map(|host| host.session.state()).transpose() {
                Ok(state) => {
                    let busy = state.as_ref().is_some_and(|s| s.open_run.is_some() || s.recovery_checkpoint.is_some());
                    match known {
                        Some(known) => (busy, known),
                        None => match self.carry(&path, stamp, state.map(|state| state.project)) {
                            Some(known) => (busy, known),
                            None => continue,
                        },
                    }
                }
                Err(_) => continue,
            };
            let (_, carried, head) = known;
            found.push(Mine {
                id: carry::id_of(&path),
                path,
                name: head.name,
                duration_us: head.duration_us,
                modified_ms: modified.as_millis() as u64,
                size: head.size,
                carried,
                busy,
                team: head.team,
            });
        }
        self.live.lock().unwrap().carried.retain(|path, _| seen.contains(path));
        found.sort_by_key(|mine| std::cmp::Reverse(mine.modified_ms));
        found
    }

    fn carry(&self, path: &Path, stamp: String, open: Option<Project>) -> Option<(String, Arc<Carried>, Head)> {
        let project = match open {
            Some(project) => project,
            None => store::read_valid(path).ok().filter(|opened| !opened.newer())?.project,
        };
        if crate::library::holds_nothing(&project) || crate::library::is_tour_project(path) {
            return None;
        }
        let head = Head {
            name: project.name.clone(),
            duration_us: project.duration_us(),
            size: (project.canvas.width, project.canvas.height),
            team: project.team.is_some(),
        };
        let carried = carry::carry(&project, &mut self.state.lock().unwrap().notes);
        let carried = carried.inspect_err(|error| log::warn!("reading a project to copy it: {error:#}")).ok()?;
        let known = (stamp, Arc::new(carried), head);
        self.live.lock().unwrap().carried.insert(path.to_owned(), known.clone());
        Some(known)
    }

    fn listed(mine: &Mine) -> Listed {
        Listed {
            id: mine.id.clone(),
            name: mine.name.clone(),
            duration_us: mine.duration_us,
            modified_ms: mine.modified_ms,
            width: mine.size.0,
            height: mine.size.1,
            bytes: mine.carried.bytes(),
            hash: mine.carried.hash.clone(),
            busy: mine.busy,
            newer: false,
        }
    }

    /// As `listed` for a phone that knows teams or not. To one that does not, a team's project is one only a newer Nuzky
    /// opens: it leaves the project alone, sends nothing back, and keeps no room for it.
    fn listed_for(mine: &Mine, teams: bool) -> Listed {
        let listed = Self::listed(mine);
        if mine.team && !teams { Listed { bytes: 0, newer: true, ..listed } } else { listed }
    }

    /// A media file of a project here that holds what `key` names and may be used as `fits` says.
    fn own_media(&self, key: &str, fits: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        let mut state = self.state.lock().unwrap();
        let known: Vec<PathBuf> = state.notes.iter().filter(|(_, n)| n.key == key).map(|(p, _)| p.clone()).collect();
        known
            .into_iter()
            .filter(|path| fits(path))
            .find(|path| path.is_file() && carry::note(&mut state.notes, path).is_some_and(|note| note.key == key))
    }

    /// The file here that holds what `part` does: a project's own, or one that arrived for it. One that is music under
    /// its name here and speech under the other, or another song, comes last, to be copied under the right name.
    fn have(&self, part: &Part) -> Option<PathBuf> {
        let media = |fits: &dyn Fn(&Path) -> bool| match part.what {
            What::Lut | What::Font => None,
            What::Media => self.own_media(&part.key, fits),
        };
        media(&|path| carry::sounds_like(path, &part.name))
            .or_else(|| Some(staged(&part.key)).filter(|path| path.is_file()))
            .or_else(|| self.look_here(part))
            .or_else(|| media(&|_| true))
    }

    /// A LUT or a font this device has already.
    fn look_here(&self, part: &Part) -> Option<PathBuf> {
        let same = |file: &PathBuf| {
            let mut state = self.state.lock().unwrap();
            carry::note(&mut state.notes, file).is_some_and(|note| note.key == part.key)
        };
        let among = |dir: PathBuf| {
            let files = std::fs::read_dir(dir).ok()?.flatten().map(|entry| entry.path());
            files.filter(|file| file.metadata().is_ok_and(|m| m.is_file() && m.len() == part.bytes)).find(same)
        };
        match part.what {
            What::Media => None,
            What::Lut => among(nuzky_engine::color::luts_dir()?),
            What::Font => among(store::data_dir().join("fonts")),
        }
    }

    /// The files of `parts` that are not here, with how much of each is.
    fn missing(&self, parts: &[Part]) -> Vec<(Part, u64)> {
        let missing = parts.iter().filter(|part| self.have(part).is_none());
        missing.map(|part| (part.clone(), part_of(&part.key).metadata().map_or(0, |meta| meta.len()))).collect()
    }

    /// Reads what of `part` comes next from `wire`, `from` where the last time ended; `came` hears every piece.
    fn store_file(
        &self,
        wire: &mut wire::Wire,
        part: &Part,
        from: u64,
        gone: &dyn Fn() -> bool,
        came: &mut dyn FnMut(u64),
    ) -> Result<()> {
        ensure!(carry::is_key(&part.key), "INVALID_PROJECT: a file has no proper name");
        std::fs::create_dir_all(dir())?;
        let path = part_of(&part.key);
        let mut file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path)?;
        ensure!(file.metadata()?.len() >= from && from <= part.bytes, "the file goes on where it never was");
        file.set_len(from)?;
        std::io::Seek::seek(&mut file, std::io::SeekFrom::End(0))?;
        let mut left = part.bytes - from;
        let mut block = vec![0; CHUNK];
        while left > 0 {
            ensure!(!gone(), "GONE: stopped");
            let size = left.min(CHUNK as u64) as usize;
            wire.fill(&mut block[..size], gone)?;
            file.write_all(&block[..size])?;
            left -= size as u64;
            came(size as u64);
        }
        file.sync_all()?;
        drop(file);
        if carry::key_of(&path)? != part.key {
            std::fs::remove_file(&path).ok();
            bail!("the file changed while it was copied");
        }
        std::fs::rename(&path, staged(&part.key))?;
        Ok(())
    }

    fn send_file(
        wire: &mut wire::Wire,
        path: &Path,
        from: u64,
        count: u64,
        gone: &dyn Fn() -> bool,
        went: &mut dyn FnMut(u64),
    ) -> Result<()> {
        let mut file = std::fs::File::open(path)?;
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(from))?;
        let mut left = count;
        let mut block = vec![0; CHUNK];
        while left > 0 {
            ensure!(!gone(), "GONE: stopped");
            let size = left.min(CHUNK as u64) as usize;
            file.read_exact(&mut block[..size])?;
            wire.write_all(&block[..size])?;
            left -= size as u64;
            went(size as u64);
        }
        Ok(wire.flush()?)
    }

    fn room_for(&self, bytes: u64) -> bool {
        std::fs::create_dir_all(dir()).ok();
        crate::speech::free_bytes(&dir()).is_none_or(|free| free >= bytes.saturating_add(SPARE))
    }

    /// Puts the files that arrived where this device keeps its own, and answers where the media is now. `team` is the one
    /// the project is of, whose fonts and LUTs stay apart from the person's.
    fn settle(&self, parts: &[Part], team: Option<&str>) -> Result<(HashMap<String, PathBuf>, Vec<String>)> {
        let mut places = HashMap::new();
        let mut held = Vec::new();
        for part in parts {
            let here = self.have(part).with_context(|| format!("MEDIA_NOT_HERE: {}", part.key))?;
            let arrived = here == staged(&part.key);
            if part.what != What::Media
                && let Some(team) = team
            {
                let kept = match part.what {
                    What::Font => nuzky_mcp::team_looks::carried_font(team, &here),
                    _ => nuzky_mcp::team_looks::carried_lut(&here).map(|()| true),
                };
                // One this device goes without stays where it arrived, so it does not come again with every edit.
                let kept = kept.unwrap_or_else(|error| {
                    log::warn!("{} of a team's project is not used here: {error:#}", part.name);
                    false
                });
                if kept && arrived {
                    std::fs::remove_file(&here).ok();
                }
                continue;
            }
            if !arrived && (part.what != What::Media || carry::sounds_like(&here, &part.name)) {
                places.insert(part.key.clone(), here);
                continue;
            }
            let name = carry::plain_name(&part.name);
            match part.what {
                What::Media => {
                    let folder = nuzky_engine::edit::new_id();
                    self.place.hold(&folder, true);
                    held.push(folder.clone());
                    let into = store::data_dir().join("media").join(folder);
                    std::fs::create_dir_all(&into)?;
                    let file = into.join(name);
                    if arrived {
                        std::fs::rename(&here, &file)?;
                    } else {
                        std::fs::copy(&here, &file)?;
                    }
                    carry::note(&mut self.state.lock().unwrap().notes, &file);
                    places.insert(part.key.clone(), file);
                }
                What::Lut => {
                    let dir = crate::luts::dir().map_err(anyhow::Error::msg)?;
                    crate::luts::import_named(&dir, &here, Path::new(&name)).map_err(anyhow::Error::msg)?;
                    std::fs::remove_file(&here).ok();
                }
                What::Font => {
                    let fonts = store::data_dir().join("fonts");
                    std::fs::create_dir_all(&fonts)?;
                    std::fs::rename(&here, fonts.join(format!("{}-{name}", part.key)))?;
                    nuzky_engine::text::fonts_changed();
                }
            }
        }
        Ok((places, held))
    }

    /// Takes a project from `device` in place of the one here, which must still be `base`; none for one that is not
    /// here. Answers its hash here, or none when it changed meanwhile.
    fn receive(
        &self,
        id: &str,
        body: Value,
        parts: &[Part],
        base: Option<&str>,
        modified_ms: u64,
        device: &str,
    ) -> Result<Option<String>> {
        ensure!(carry::is_id(id), "INVALID_PROJECT: the project has no proper name");
        let _one = self.arriving.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let team = body.pointer("/team/id").and_then(Value::as_str).map(str::to_owned);
        let (places, held) = self.settle(parts, team.as_deref())?;
        let result = self.put_in_place(id, body, &places, base, modified_ms, device);
        for folder in held {
            self.place.hold(&folder, false);
        }
        let hash = result?;
        if let Some(hash) = &hash {
            let from = Origin { device: device.to_owned(), hash: hash.clone() };
            self.change(|state| {
                state.gone.remove(id);
                state.from.insert(id.to_owned(), from);
            });
            // Read once more, so `status` knows where this version came from.
            self.mine();
            self.tell();
            self.place.projects_changed();
        }
        Ok(hash)
    }

    fn put_in_place(
        &self,
        id: &str,
        body: Value,
        places: &HashMap<String, PathBuf>,
        base: Option<&str>,
        modified_ms: u64,
        device: &str,
    ) -> Result<Option<String>> {
        let land = |replaced: Option<&Project>| {
            carry::land(body, |key| places.get(key).cloned().or_else(|| self.own_media(key, |_| true)), replaced)
        };
        let hash_of = |project: &Project| -> Result<String> {
            Ok(carry::carry(project, &mut self.state.lock().unwrap().notes)?.hash)
        };
        let label = format!("From {device}");
        let known = self.place.library().files().into_iter().find(|path| carry::id_of(path) == id);
        let Some(path) = known else {
            if base.is_some() {
                return Ok(None);
            }
            let path = carry::path_of(id);
            let project = land(None)?;
            store::create(&path, &project)?;
            set_modified(&path, modified_ms);
            return Ok(Some(hash_of(&project)?));
        };
        let open = self.place.open().filter(|host| key(&host.session.path()) == key(&path));
        let own = match &open {
            Some(_) => None,
            None => Some(store::open(&path, None)?),
        };
        let session = open.as_ref().map(|host| &host.session).or(own.as_ref()).context("no session")?;
        let state = session.state()?;
        if Some(hash_of(&state.project)?.as_str()) != base {
            return Ok(None);
        }
        let project = land(Some(&state.project))?;
        let expect = Expect { revision: Some(state.stamp.revision), ..Expect::default() };
        session.follow(project, &label, expect)?;
        let hash = hash_of(&session.state()?.project)?;
        if let Some(own) = own {
            own.disconnect()?;
        }
        set_modified(&path, modified_ms);
        Ok(Some(hash))
    }

    /// Both have the project as these hashes say.
    fn agree(&self, device: &str, id: &str, mine: &str, theirs: &str) {
        self.change(|state| {
            let peer = state.peers.entry(device.to_owned()).or_default();
            peer.projects.insert(id.to_owned(), Agreed { mine: mine.to_owned(), theirs: theirs.to_owned() });
        });
    }

    /// Reads the account's devices; false when nobody is signed in.
    fn meet(&self) -> Result<bool> {
        if self.leaving.load(Ordering::Acquire) {
            return Ok(false);
        }
        let account = self.place.account();
        let Some(devices) = account.devices()? else {
            self.signed_out();
            return Ok(false);
        };
        let me = account.device_id();
        let mut live = self.live.lock().unwrap();
        let first = !live.signed_in;
        live.signed_in = true;
        if first {
            let alone = !devices.devices.iter().any(|device| Some(&device.id) != me.as_ref());
            live.new_account = alone && now_ms().saturating_sub(devices.created_ms) < 5 * 60 * 1000;
        }
        let changed = first || live.devices != devices.devices;
        live.devices = devices.devices.clone();
        drop(live);
        if changed {
            self.change(|state| state.devices = devices.devices);
            self.tell();
        }
        Ok(true)
    }

    fn arrived(&self, device: &str) {
        *self.live.lock().unwrap().here.entry(device.to_owned()).or_default() += 1;
        self.change(|state| state.peers.entry(device.to_owned()).or_default().last_ms = now_ms());
        self.tell();
    }

    fn left(&self, device: &str) {
        {
            let mut live = self.live.lock().unwrap();
            let count = live.here.get(device).copied().unwrap_or_default();
            if count > 1 {
                live.here.insert(device.to_owned(), count - 1);
            } else {
                live.here.remove(device);
                live.there.remove(device);
                live.offers.retain(|(from, _), _| from != device);
            }
        }
        self.change(|state| state.peers.entry(device.to_owned()).or_default().last_ms = now_ms());
        self.tell();
    }

    /// Deletes what arrived for projects that never came whole, and forgets what nobody will ask about.
    fn tidy(&self) {
        for entry in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
            let old = entry.metadata().and_then(|meta| meta.modified()).ok().and_then(|at| at.elapsed().ok());
            if entry.path() != state_path() && old.is_some_and(|age| age > STALE) {
                std::fs::remove_file(entry.path()).ok();
            }
        }
        let now = now_ms();
        // A file that is away now, as on a drive that is not plugged in, stays known while a project names it: without
        // its key the project would read as one without the file.
        let mut named = HashSet::new();
        let mut all_read = true;
        for path in self.place.library().files() {
            match store::read_valid(&path) {
                Ok(opened) => named.extend(opened.project.assets.into_iter().map(|asset| PathBuf::from(asset.path))),
                Err(_) => all_read = false,
            }
        }
        self.change(|state| {
            state.notes.retain(|path, _| !all_read || named.contains(path) || path.exists());
            state.gone.retain(|_, gone| gone.how == Removed::Here || now.saturating_sub(gone.at_ms) < REMEMBERED_MS);
        });
    }
}

fn set_modified(path: &Path, modified_ms: u64) {
    let at = UNIX_EPOCH + Duration::from_millis(modified_ms);
    let file = std::fs::File::options().write(true).open(path);
    if let Err(error) = file.and_then(|file| file.set_modified(at.min(SystemTime::now()))) {
        log::warn!("Keeping when a project was changed: {error}");
    }
}

/// How long a copy still takes, from what went over since `started`.
fn left(started: Instant, went: u64, remaining: u64) -> Option<u64> {
    let spent = started.elapsed().as_secs_f64();
    (spent > 2.0 && went > 0).then(|| (remaining as f64 * spent / went as f64).ceil() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_nuzky_leaves_a_teams_project_alone() {
        let part = Part { key: String::new(), name: String::new(), bytes: 7, what: What::Media };
        let carried = Carried { body: Value::Null, hash: "a".into(), parts: vec![part], sources: HashMap::new() };
        let personal = Mine {
            id: "p".into(),
            path: PathBuf::new(),
            name: "Reel".into(),
            duration_us: 1,
            modified_ms: 1,
            size: (1080, 1920),
            carried: Arc::new(carried),
            busy: false,
            team: false,
        };
        let teams = Mine { team: true, ..personal.clone() };
        let hello = |json: &str| match serde_json::from_str(json).unwrap() {
            Ask::Hello { teams, .. } => teams,
            _ => unreachable!(),
        };
        let old = hello(r#"{"ask":"hello","id":"p","name":"iPhone","bulk":false}"#);
        let new = Ask::Hello { id: "p".into(), name: "iPhone".into(), bulk: false, teams: true };
        let new = hello(&serde_json::to_string(&new).unwrap());
        let told = |mine: &Mine, phone| {
            let listed = Nearby::listed_for(mine, phone);
            (listed.newer, listed.bytes)
        };
        assert_eq!([told(&teams, old), told(&personal, old), told(&teams, new)], [(true, 0), (false, 7), (false, 7)]);
    }
}
