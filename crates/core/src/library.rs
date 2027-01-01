//! The home screen's library: every project file with what stops it from opening, collections,
//! posters, the Trash with Undo, and search through what was said in the projects.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail, ensure};
use base64::Engine as _;
use nuzky_engine::Project;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::media::VideoDecoder;
use nuzky_engine::model::{Asset, ProjectTeam, Thumbnail, ThumbnailFormat};
use nuzky_engine::render::{Renderer, Wait};
use nuzky_engine::thumbnail::ImageKind;
use nuzky_session::Expect;
use nuzky_session::hash::{FNV_OFFSET, hash_bytes};
use nuzky_session::network;
use nuzky_session::store::{self, sidecar};
use nuzky_session::transcripts::TranscriptStore;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

pub use nuzky_engine::model::UNTITLED_PROJECT as UNTITLED;
/// What the system calls the place deleted files go to.
pub const TRASH: &str = if cfg!(windows) { "Recycle Bin" } else { "Trash" };
/// Undo in the toast brings a project back until it really goes to the Trash.
const TRASH_DELAY: Duration = Duration::from_secs(30);
/// A project closed a moment ago keeps its lock until its listener for agents and its last work end.
const CLOSING: Duration = Duration::from_secs(2);
/// Longest side of a poster in pixels: sharp on a 2× screen at the size of a card.
const POSTER_SIDE: u32 = 360;
/// A new value makes every cached poster render again.
const POSTER_VERSION: u8 = 6;
const MAX_HITS_PER_PROJECT: usize = 3;
const MAX_HITS: usize = 30;
const CONTEXT_BEFORE: usize = 5;
const CONTEXT_AFTER: usize = 6;
const MAX_COLLECTION_NAME: usize = 60;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Collection {
    pub id: String,
    pub name: String,
}

/// `library.json`: what the project files themselves do not hold.
#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    collections: Vec<Collection>,
    /// The collection of each project, by project path.
    #[serde(default)]
    members: BTreeMap<String, String>,
    /// Projects opened from outside the projects folder.
    #[serde(default)]
    external: Vec<String>,
}

/// A project on the home screen.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "LibraryProject"))]
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub modified_ms: u64,
    pub duration_us: i64,
    /// Canvas size; 0 for a project that cannot be read.
    pub width: u32,
    pub height: u32,
    /// The cover the card shows instead of a frame, in that cover's shape.
    pub cover: Option<ThumbnailFormat>,
    /// The poster cache key: a new one draws its picture again.
    pub poster: String,
    pub collection: Option<String>,
    /// `broken`: the file cannot be read. `newer`: only the newer Nuzky that saved it can read it. `busy`: another Nuzky
    /// window or an agent has it open. `missing`: some of its media files are gone. `empty`: nothing on the timeline.
    #[cfg_attr(feature = "ts", ts(type = r#""broken" | "newer" | "busy" | "missing" | "empty" | null"#))]
    pub state: Option<&'static str>,
    pub missing: usize,
    /// Why a broken or newer project cannot be read.
    pub error: Option<String>,
    /// The folder of the CapCut draft it was opened from.
    pub imported_from: Option<String>,
    /// When that draft was last saved before it was opened, in milliseconds since 1970.
    pub draft_modified_ms: Option<i64>,
    /// How many timelines it has; the length and size are those of the open one.
    pub timelines: usize,
    /// The team the video is made for; none for a personal one.
    pub team: Option<ProjectTeam>,
    /// The account signed in is not in that team, or nobody is: the project lists among the personal ones, with a note
    /// of the team it was for.
    pub team_left: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "Library"))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub projects: Vec<Entry>,
    pub collections: Vec<Collection>,
    /// Set when the collections could not be read.
    pub notice: Option<String>,
}

/// What Undo needs to bring a deleted collection back.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DeletedCollection {
    collection: Collection,
    /// Where it was in the list.
    position: usize,
    paths: Vec<String>,
}

/// Where words of a search were said: the project and its timeline time.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaidHit {
    path: String,
    start_us: i64,
    before: String,
    text: String,
    after: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    hits: Vec<SaidHit>,
    /// Projects with speech that is not transcribed, so only their names were searched.
    untranscribed: Vec<String>,
    /// How many projects have a transcript to search.
    transcribed: usize,
}

struct SpokenWord {
    folded: String,
    text: String,
    start_us: i64,
}

/// The words on a project's timeline, as of its file and the transcripts at `stamp`.
struct Spoken {
    stamp: (u128, u64, u128),
    words: Vec<SpokenWord>,
    transcribed: bool,
    untranscribed: bool,
}

enum Draw {
    /// The card's picture: this cover, when there is one that can be drawn, and otherwise the frame.
    Card(Option<ThumbnailFormat>),
    /// This cover alone, so many pixels wide.
    Cover(ThumbnailFormat, u32),
    /// The frame at this moment.
    At(i64),
}

struct PosterRequest {
    project: Project,
    draw: Draw,
    reply: Sender<Option<Poster>>,
}

struct Poster {
    png: Vec<u8>,
    /// For a cover drawn before what it needs is made; none for a finished picture.
    waits_for: Option<Waits>,
}

/// What a cover was drawn without: the chunks of person outlines the project's clip backgrounds still waited for, and
/// when the person's mask was not made, the file it will be in with that file's state then.
struct Waits {
    mattes: usize,
    mask: Option<(PathBuf, Option<u128>)>,
}

impl Waits {
    fn unchanged(&self, project: &Project, cover: &Thumbnail, cache: &Path) -> bool {
        self.mattes == crate::cover::waiting_mattes(project, cover, cache)
            && self.mask.as_ref().is_none_or(|(file, seen)| file_state(file) == *seen)
    }
}

/// A cover drawn before what it needs is made. It is shown again without drawing while the poster it stands for
/// (`file`, the poster cache key) and what it waits for are the same.
struct Draft {
    file: String,
    png: Vec<u8>,
    waits: Waits,
}

/// A project's picture on its card.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPoster {
    /// A PNG data URL.
    url: String,
    width: u32,
    height: u32,
    /// A cover drawn before the person is found in its frame or cut out of it. It is not kept on disk, and the home
    /// screen asks for it again when it lists the projects; it is the same picture until the person's outlines or mask
    /// are made.
    provisional: bool,
}

/// A project's picture on its card as a PNG.
pub struct PosterPicture {
    pub png: Vec<u8>,
    /// Drawn before what its cover needs is made; see `ProjectPoster::provisional`.
    pub provisional: bool,
}

/// What the library needs from the app it runs in.
pub struct Shell {
    /// Nuzky's cache, where posters are kept and person outlines are found.
    pub cache: PathBuf,
    /// The folder of a project's AI chats, which keep an empty project and go to the Trash with the project; `None`
    /// when the app keeps no chats.
    pub chats_dir: Option<fn(&Path) -> PathBuf>,
    /// Moves a file or folder of the project at the first path, the project itself first, to the Trash.
    pub to_trash: fn(&Path, &Path) -> Result<()>,
    /// Whether listing removes the empty untitled projects nobody has open.
    pub remove_empty: bool,
    /// Keeps a project's names out of what the app logs or sends, before a poster is drawn.
    pub forget_names: fn(&Project),
}

pub struct Library {
    shell: Shell,
    /// Serialises reading and writing `library.json`.
    index: Mutex<()>,
    /// Projects moved to the Trash and hidden from the list: path, and which move it was, so the timer
    /// of a move that was undone never takes a later one. `None` while the file is on its way to the
    /// Trash, when Undo can no longer bring it back and a list must still not show it.
    pending_trash: Mutex<HashMap<String, Option<u64>>>,
    trash_moves: AtomicU64,
    spoken: Mutex<HashMap<String, Arc<Spoken>>>,
    transcripts: OnceLock<Option<TranscriptStore>>,
    posters: Mutex<Option<Sender<PosterRequest>>>,
    /// Poster cache keys whose rendering failed this session; they are not tried again.
    failed_posters: Mutex<HashSet<String>>,
    /// The draft cover each project's card shows, by project path.
    drafts: Mutex<HashMap<String, Draft>>,
}

/// The path a project is known by: canonical where it exists, so every list and the editor agree.
pub fn key(path: &Path) -> String {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
}

fn index_path() -> PathBuf {
    store::data_dir().join("library.json")
}

/// Every project Nuzky lists: those in the projects folder and those opened from elsewhere, there or not.
pub fn known_projects() -> Result<Vec<PathBuf>> {
    let index: Index = match std::fs::read(index_path()) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("Reading library.json")?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Index::default(),
        Err(error) => return Err(error).context("Reading library.json"),
    };
    let mut projects: Vec<PathBuf> = index.external.iter().map(PathBuf::from).collect();
    for entry in std::fs::read_dir(store::projects_dir()).context("Reading the projects folder")? {
        projects.push(entry?.path());
        projects.pop_if(|path| path.extension().is_none_or(|x| x != store::EXTENSION));
    }
    Ok(projects)
}

fn modified(meta: &std::fs::Metadata) -> u128 {
    meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

/// Lowercase without accents and punctuation, so "Západ," finds "zapad".
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// Whether `path` is a project the tour of earlier versions made of its sample video, `<id>.nuzky` in the tour folder;
/// reels made of it sit beside it as `<id>-reel-<n>.nuzky` and are the person's.
pub fn is_tour_project(path: &Path) -> bool {
    let parent = path.parent().and_then(Path::file_name).is_some_and(|name| name == "tour");
    let id = path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.chars().all(|c| c.is_ascii_hexdigit()));
    parent && id && path.extension().is_some_and(|x| x == nuzky_session::store::EXTENSION)
}

/// Nothing to lose: the name it was created with, no media, no clips and no corrections.
pub fn holds_nothing(project: &Project) -> bool {
    project.name == UNTITLED
        && project.assets.is_empty()
        && !project.has_timelines()
        && project.word_corrections.is_empty()
        && project.tracks.iter().all(|t| t.clips.is_empty())
}

fn busy(path: &Path) -> bool {
    nuzky_session::lock_project(path, false).is_err_and(|e| e.to_string().starts_with("PROJECT_BUSY"))
}

impl Library {
    pub fn new(shell: Shell) -> Self {
        Self {
            shell,
            index: Mutex::default(),
            pending_trash: Mutex::default(),
            trash_moves: AtomicU64::default(),
            spoken: Mutex::default(),
            transcripts: OnceLock::new(),
            posters: Mutex::default(),
            failed_posters: Mutex::default(),
            drafts: Mutex::default(),
        }
    }

    /// The index, or an empty one with a notice when it is not valid; that file is kept aside. A file
    /// that cannot be read is an error, so that nothing writes over the collections in it.
    fn read_index(&self) -> Result<(Index, Option<String>)> {
        let path = index_path();
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok((Index::default(), None)),
            Err(error) => {
                log::error!("Cannot read {}: {error}", path.display());
                bail!("Your collections could not be read ({error}).");
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(index) => Ok((index, None)),
            Err(error) => {
                let aside = sidecar(&path, &format!(".unreadable-{}", new_id()));
                log::error!("{} is not valid ({error}); keeping it as {}", path.display(), aside.display());
                std::fs::rename(&path, &aside).context("Your collections could not be read")?;
                Ok((
                    Index::default(),
                    Some(format!(
                        "Your collections could not be read, so projects show without them. The old file was kept as {}.",
                        aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    )),
                ))
            }
        }
    }

    /// The index for showing: without collections, and saying why, when it cannot be read.
    fn shown_index(&self) -> (Index, Option<String>) {
        let _guard = self.index.lock().unwrap();
        self.read_index().unwrap_or_else(|error| (Index::default(), Some(format!("{error:#}"))))
    }

    fn update<T>(&self, change: impl FnOnce(&mut Index) -> Result<T>) -> Result<T> {
        let _guard = self.index.lock().unwrap();
        let (mut index, _) = self.read_index()?;
        let value = change(&mut index)?;
        std::fs::create_dir_all(store::data_dir()).context("Creating the Nuzky data folder")?;
        nuzky_session::write_json_atomic(&index_path(), &index).context("Saving your collections")?;
        Ok(value)
    }

    /// Every project file in the projects folder and every project opened from elsewhere, newest first.
    fn paths(&self, index: &Index) -> Vec<PathBuf> {
        let dir = store::projects_dir();
        let dir = dunce::canonicalize(&dir).unwrap_or(dir);
        let mut seen = HashSet::new();
        let pending: HashSet<String> = self.pending_trash.lock().unwrap().keys().cloned().collect();
        std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == store::EXTENSION))
            .chain(index.external.iter().map(PathBuf::from).filter(|p| p.is_file()))
            .filter(|p| seen.insert(key(p)) && !pending.contains(&key(p)))
            .collect()
    }

    /// The files of every listed project.
    pub fn files(&self) -> Vec<PathBuf> {
        self.paths(&self.shown_index().0)
    }

    pub fn list(&self, current: &str) -> Listing {
        let (index, notice) = self.shown_index();
        let projects_dir = key(&store::projects_dir());
        let mut projects = Vec::new();
        let teams = nuzky_mcp::team_library::teams().unwrap_or_default();
        for path in self.paths(&index) {
            let path_key = key(&path);
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let modified_ms = (modified(&meta) / 1_000_000) as u64;
            let collection =
                index.members.get(&path_key).filter(|c| index.collections.iter().any(|x| &x.id == *c)).cloned();
            let project = match store::read_valid(&path) {
                Ok(opened) => opened.project,
                Err(error) => {
                    let newer = store::needs_newer(&error);
                    let file_name = || path.file_name().map(|n| n.to_string_lossy().into_owned());
                    projects.push(Entry {
                        path: path_key,
                        name: newer.then(|| store::name_in(&path)).flatten().or_else(file_name).unwrap_or_default(),
                        modified_ms,
                        collection,
                        state: Some(if newer { "newer" } else { "broken" }),
                        error: Some(format!("{error:#}")),
                        timelines: 1,
                        ..Entry::default()
                    });
                    continue;
                }
            };
            // Projects left empty by New project or a first start go away once something else is open.
            if self.shell.remove_empty
                && path_key != current
                && holds_nothing(&project)
                && path_key.starts_with(&projects_dir)
                && self.remove_pristine(&path)
            {
                continue;
            }
            let asks = !network::waiting(&project).is_empty();
            let gone = |a: &&Asset| !a.empty_shot && !Path::new(&a.path).exists();
            let missing = if asks { 0 } else { project.assets.iter().filter(gone).count() };
            let duration_us = project.duration_us();
            let state = if path_key != current && busy(&path) {
                Some("busy")
            } else if missing > 0 {
                Some("missing")
            } else if duration_us == 0 && project.all_tracks().all(|t| t.clips.is_empty()) {
                Some("empty")
            } else {
                None
            };
            let shown = shown_cover(&project).filter(|c| duration_us > 0 && !asks && drawable(&project, c));
            let (cover, poster) = (shown.map(|c| c.format), poster_stamp(&meta, &project, shown));
            projects.push(Entry {
                path: path_key,
                name: project.name,
                modified_ms,
                duration_us,
                width: project.canvas.width,
                height: project.canvas.height,
                timelines: project.timelines.len().max(1),
                cover,
                poster,
                collection,
                state,
                missing,
                error: None,
                draft_modified_ms: project.imported.as_ref().map(|i| i.modified_ms),
                imported_from: project.imported.map(|i| i.path),
                team_left: project.team.as_ref().is_some_and(|named| !teams.iter().any(|team| team.id == named.id)),
                team: project.team,
            });
        }
        projects.sort_by_key(|p| std::cmp::Reverse(p.modified_ms));
        Listing { projects, collections: index.collections, notice }
    }

    /// Deletes an empty untitled project nobody has open; there is nothing in it to lose.
    fn remove_pristine(&self, path: &Path) -> bool {
        let Ok(lock) = nuzky_session::lock_project(path, true) else { return false };
        // Read again under the lock: it may have changed since it was listed.
        // Its versions may hold what it had before it was emptied, and a newer Nuzky may keep there what this one
        // does not see.
        let opened = std::fs::read(path).ok().and_then(|bytes| nuzky_engine::format::read(&bytes).ok());
        let Some(project) = opened.filter(|o| !o.newer()).map(|o| o.project).filter(holds_nothing) else {
            return false;
        };
        if sidecar(path, ".checkpoint.json").exists()
            || nuzky_session::other_versions(path, &project)
            || self.shell.chats_dir.is_some_and(|chats_dir| chats_dir(path).exists())
        {
            return false;
        }
        if let Err(error) = std::fs::remove_file(path) {
            log::warn!("Cannot remove empty project {}: {error}", path.display());
            return false;
        }
        let _ = std::fs::remove_file(sidecar(path, nuzky_session::HISTORY_SUFFIX));
        drop(lock);
        let _ = std::fs::remove_file(sidecar(path, ".lock"));
        true
    }

    /// Projects opened from elsewhere stay in the list; those of the tour earlier versions had never join it.
    pub fn remember(&self, path: &Path) {
        let path_key = key(path);
        if path_key.starts_with(&key(&store::projects_dir())) || is_tour_project(path) {
            return;
        }
        let added = self.update(|index| {
            if !index.external.contains(&path_key) {
                index.external.push(path_key.clone());
            }
            Ok(())
        });
        if let Err(error) = added {
            log::error!("Cannot remember {path_key}: {error:#}");
        }
    }

    pub fn rename(&self, path: &Path, name: &str) -> Result<()> {
        ensure!(!name.trim().is_empty(), "A project needs a name.");
        let session = store::open(path, None)?;
        session.edit(vec![EditCmd::RenameProject { name: name.into() }], None, Expect::default())?;
        session.disconnect()
    }

    /// Takes the team off a project of a team one left; nothing in the video changes.
    pub fn make_personal(&self, path: &Path) -> Result<()> {
        let session = store::open(path, None)?;
        session.set_team(None, Expect::default())?;
        session.disconnect()
    }

    /// A copy next to the other projects, in the same collection. Returns its path.
    pub fn duplicate(&self, path: &Path, open: Option<Project>) -> Result<String> {
        let mut project = match open {
            Some(project) => project,
            None => {
                let project = store::load(path)?;
                nuzky_session::validate(&project)?;
                project
            }
        };
        project.name = format!("{} copy", project.name);
        let target = store::new_project_path();
        store::create(&target, &project)?;
        let (from, to) = (key(path), key(&target));
        self.update(|index| {
            if let Some(collection) = index.members.get(&from).cloned() {
                index.members.insert(to.clone(), collection);
            }
            Ok(())
        })?;
        Ok(to)
    }

    /// Reels made of `source` join its collection and show on the home screen wherever they were written.
    pub fn remember_reels(&self, source: &Path, reels: &[nuzky_mcp::reels::MadeReel]) -> Result<()> {
        self.update(|index| {
            if let Some(collection) = index.members.get(&key(source)).cloned() {
                for reel in reels {
                    index.members.insert(key(&reel.path), collection.clone());
                }
            }
            Ok(())
        })?;
        for reel in reels {
            self.remember(&reel.path);
        }
        Ok(())
    }

    /// Hides the projects at once and moves them to the Trash after `TRASH_DELAY`, unless restored.
    /// A move that fails then, for example because an agent opened the project meanwhile, is told
    /// to `failed` in words, and the project shows again.
    pub fn trash(
        self: &Arc<Self>,
        paths: Vec<String>,
        current: &str,
        failed: impl Fn(String) + Send + 'static,
    ) -> Result<()> {
        let move_id = self.hide(&paths, current)?;
        let library = self.clone();
        std::thread::Builder::new()
            .name("nuzky-trash".into())
            .spawn(move || {
                std::thread::sleep(TRASH_DELAY);
                for message in library.commit_trash(&paths, Some(move_id)) {
                    failed(message);
                }
            })
            .context("Starting the Trash timer")?;
        Ok(())
    }

    /// Moves the projects to a Trash the app itself brings them back from, so nothing waits for Undo; returns what
    /// failed, in words.
    pub fn trash_now(&self, paths: &[String], current: &str) -> Result<Vec<String>> {
        let move_id = self.hide(paths, current)?;
        Ok(self.commit_trash(paths, Some(move_id)))
    }

    /// Takes projects nobody has open out of the list until they are in the Trash.
    fn hide(&self, paths: &[String], current: &str) -> Result<u64> {
        let closed_by = Instant::now() + CLOSING;
        for path in paths {
            ensure!(path != current, "This project is open. Open another project first, then move it to the {TRASH}.");
            while busy(Path::new(path)) {
                ensure!(Instant::now() < closed_by, store::BUSY);
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let move_id = self.trash_moves.fetch_add(1, Ordering::Relaxed);
        self.pending_trash.lock().unwrap().extend(paths.iter().map(|p| (p.clone(), Some(move_id))));
        Ok(move_id)
    }

    pub fn restore(&self, paths: &[String]) -> Result<()> {
        let mut pending = self.pending_trash.lock().unwrap();
        ensure!(
            paths.iter().all(|p| pending.get(p).is_some_and(Option::is_some)),
            "It is already in the {TRASH}. Put it back from there, then open it with Open file."
        );
        for path in paths {
            pending.remove(path);
        }
        Ok(())
    }

    /// When the app quits, nothing waits for Undo any more; returns what failed, in words.
    pub fn flush_trash(&self) -> Vec<String> {
        let pending: Vec<String> = self.pending_trash.lock().unwrap().keys().cloned().collect();
        self.commit_trash(&pending, None)
    }

    /// Moves the projects still waiting from move `move_id` (any, with `None`); returns what failed, in words.
    fn commit_trash(&self, paths: &[String], move_id: Option<u64>) -> Vec<String> {
        let mut failed = Vec::new();
        for path in paths {
            {
                let mut pending = self.pending_trash.lock().unwrap();
                match pending.get_mut(path) {
                    Some(waiting @ Some(_)) if move_id.is_none_or(|m| *waiting == Some(m)) => *waiting = None,
                    _ => continue,
                }
            }
            let moved = self.move_to_trash(Path::new(path));
            self.pending_trash.lock().unwrap().remove(path);
            if let Err(error) = moved {
                log::error!("Cannot move {path} to the Trash: {error:#}");
                let name = store::load(Path::new(path)).map(|p| p.name).unwrap_or_else(|_| "A project".into());
                failed.push(if error.to_string().starts_with("PROJECT_BUSY") {
                    format!("“{name}” was opened in another Nuzky window or by an AI agent, so it was not moved to the {TRASH}.")
                } else {
                    format!("“{name}” could not be moved to the {TRASH} ({error:#}). It is back in your projects.")
                });
            }
        }
        failed
    }

    fn move_to_trash(&self, path: &Path) -> Result<()> {
        // Nobody may be editing it: another window or an agent could have opened it meanwhile.
        let lock = nuzky_session::lock_project(path, true)?;
        if let Err(error) = nuzky_session::used::deleted(&self.shell.cache, path) {
            log::warn!("What was prepared for a deleted project stays: {error:#}");
        }
        // Named by the project's canonical path, which is gone once the project is in the Trash.
        let chats = self.shell.chats_dir.map(|chats_dir| chats_dir(path));
        let to_trash = self.shell.to_trash;
        to_trash(path, path).with_context(|| format!("Moving the project to the {TRASH}"))?;
        let checkpoint = sidecar(path, ".checkpoint.json");
        if checkpoint.exists() {
            to_trash(path, &checkpoint).with_context(|| format!("Moving the unfinished AI edit to the {TRASH}"))?;
        }
        let versions = sidecar(path, nuzky_session::HISTORY_SUFFIX);
        if versions.exists() {
            to_trash(path, &versions).with_context(|| format!("Moving the project's versions to the {TRASH}"))?;
        }
        // A project saved at this path later must not reopen these chats.
        if let Some(chats) = chats.filter(|chats| chats.exists()) {
            to_trash(path, &chats).with_context(|| format!("Moving the project's AI chats to the {TRASH}"))?;
        }
        drop(lock);
        let _ = std::fs::remove_file(sidecar(path, ".lock"));
        let path_key = key(path);
        self.update(|index| {
            index.members.remove(&path_key);
            index.external.retain(|p| p != &path_key);
            Ok(())
        })
    }

    pub fn create_collection(&self, name: &str) -> Result<Collection> {
        self.update(|index| {
            let name = collection_name(index, name, None)?;
            let collection = Collection { id: new_id(), name };
            index.collections.push(collection.clone());
            Ok(collection)
        })
    }

    pub fn rename_collection(&self, id: &str, name: &str) -> Result<()> {
        self.update(|index| {
            let name = collection_name(index, name, Some(id))?;
            index.collections.iter_mut().find(|c| c.id == id).context("That collection no longer exists.")?.name = name;
            Ok(())
        })
    }

    /// The projects stay; they are no longer in a collection. Returns what `restore_collection` needs.
    pub fn delete_collection(&self, id: &str) -> Result<DeletedCollection> {
        self.update(|index| {
            let position =
                index.collections.iter().position(|c| c.id == id).context("That collection no longer exists.")?;
            let collection = index.collections.remove(position);
            let paths: Vec<String> = index.members.iter().filter(|(_, c)| *c == id).map(|(p, _)| p.clone()).collect();
            index.members.retain(|_, c| c != id);
            Ok(DeletedCollection { collection, position, paths })
        })
    }

    pub fn restore_collection(&self, deleted: DeletedCollection) -> Result<()> {
        self.update(|index| {
            if !index.collections.iter().any(|c| c.id == deleted.collection.id) {
                let position = deleted.position.min(index.collections.len());
                index.collections.insert(position, deleted.collection.clone());
            }
            for path in &deleted.paths {
                index.members.entry(path.clone()).or_insert_with(|| deleted.collection.id.clone());
            }
            Ok(())
        })
    }

    /// `None` takes the projects out of their collection.
    pub fn set_collection(&self, paths: &[String], collection: Option<&str>) -> Result<()> {
        self.update(|index| {
            if let Some(id) = collection {
                ensure!(index.collections.iter().any(|c| c.id == id), "That collection no longer exists.");
            }
            for path in paths {
                match collection {
                    Some(id) => index.members.insert(path.clone(), id.to_owned()),
                    None => index.members.remove(path),
                };
            }
            Ok(())
        })
    }

    /// The collection of the project at `path`, if it is in one.
    pub fn collection_of(&self, path: &str) -> Option<String> {
        self.shown_index().0.members.remove(path)
    }

    /// Points the collections at projects that were moved: `moved` answers a project's new path, or none where it
    /// stays. An index that is not valid is left for `list`, which says so.
    pub fn relocate(&self, moved: impl Fn(&str) -> Option<String>) -> Result<()> {
        let index = std::fs::read(index_path()).ok().and_then(|bytes| serde_json::from_slice::<Index>(&bytes).ok());
        let Some(index) = index else { return Ok(()) };
        if !index.members.keys().chain(&index.external).any(|path| moved(path).is_some()) {
            return Ok(());
        }
        self.update(|index| {
            let members = std::mem::take(&mut index.members);
            index.members = members.into_iter().map(|(path, id)| (moved(&path).unwrap_or(path), id)).collect();
            for path in &mut index.external {
                if let Some(now) = moved(path) {
                    *path = now;
                }
            }
            Ok(())
        })
    }

    fn transcripts(&self) -> Option<&TranscriptStore> {
        self.transcripts
            .get_or_init(|| {
                TranscriptStore::open()
                    .inspect_err(|error| log::error!("Transcripts unavailable for search: {error:#}"))
                    .ok()
            })
            .as_ref()
    }

    /// The words on the timeline of the project at `path`, cached until the file or a transcript changes.
    fn spoken(&self, path: &Path, transcripts_changed: u128) -> Option<Arc<Spoken>> {
        let meta = std::fs::metadata(path).ok()?;
        let stamp = (modified(&meta), meta.len(), transcripts_changed);
        let path_key = key(path);
        if let Some(hit) = self.spoken.lock().unwrap().get(&path_key).filter(|s| s.stamp == stamp) {
            return Some(hit.clone());
        }
        let project = store::load(path).ok()?;
        nuzky_session::validate(&project).ok()?;
        network::check(&project).ok()?;
        let heard = nuzky_mcp::transcript::heard_assets(&project);
        let mut sources = HashMap::new();
        let mut untranscribed = Vec::new();
        if let Some(store) = self.transcripts() {
            for asset in project.assets.iter().filter(|a| heard.contains(&a.id)) {
                match store.get(asset) {
                    Ok(Some(record)) => {
                        sources.insert(asset.id.clone(), record.words);
                    }
                    Ok(None) => untranscribed.push(asset.id.clone()),
                    // A missing or unreadable file has nothing to search.
                    Err(_) => {}
                }
            }
        }
        let derived = nuzky_mcp::transcript::Derived::new(&project, sources, untranscribed);
        let words = derived
            .words
            .iter()
            .map(|w| SpokenWord { folded: fold(&w.text), text: w.text.trim().to_owned(), start_us: w.start_us })
            .filter(|w| !w.folded.is_empty())
            .collect();
        let spoken = Arc::new(Spoken {
            stamp,
            words,
            transcribed: !derived.sources.is_empty(),
            untranscribed: !derived.untranscribed.is_empty(),
        });
        self.spoken.lock().unwrap().insert(path_key, spoken.clone());
        Some(spoken)
    }

    /// Where the words of `query` were said, in the projects of `collection` (all with `None`), newest first.
    pub fn search(&self, query: &str, collection: Option<&str>) -> Said {
        let tokens: Vec<String> = query.split_whitespace().map(fold).filter(|t| !t.is_empty()).collect();
        let mut said = Said { hits: Vec::new(), untranscribed: Vec::new(), transcribed: 0 };
        if tokens.iter().map(|t| t.chars().count()).sum::<usize>() < 2 {
            return said;
        }
        let (index, _) = self.shown_index();
        let transcripts_changed = std::fs::metadata(store::data_dir().join("transcripts")).map_or(0, |m| modified(&m));
        let mut paths = self.paths(&index);
        if let Some(collection) = collection {
            paths.retain(|p| index.members.get(&key(p)).is_some_and(|c| c == collection));
        }
        paths.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).map_or(0, |m| modified(&m))));
        for path in paths {
            let Some(spoken) = self.spoken(&path, transcripts_changed) else { continue };
            if spoken.untranscribed {
                said.untranscribed.push(key(&path));
            }
            if spoken.transcribed {
                said.transcribed += 1;
            }
            let mut found = 0;
            for start in 0..spoken.words.len() {
                if found == MAX_HITS_PER_PROJECT || said.hits.len() == MAX_HITS {
                    break;
                }
                let Some(matched) = spoken.words.get(start..start + tokens.len()) else { break };
                let last = tokens.len() - 1;
                let hit = matched.iter().zip(&tokens).enumerate().all(|(i, (word, token))| {
                    if i == last { word.folded.starts_with(token.as_str()) } else { &word.folded == token }
                });
                if !hit {
                    continue;
                }
                let text = |words: &[SpokenWord]| words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
                let end = start + tokens.len();
                said.hits.push(SaidHit {
                    path: key(&path),
                    start_us: matched[0].start_us,
                    before: text(&spoken.words[start.saturating_sub(CONTEXT_BEFORE)..start]),
                    text: text(matched),
                    after: text(&spoken.words[end..(end + CONTEXT_AFTER).min(spoken.words.len())]),
                });
                found += 1;
            }
        }
        said
    }

    /// The project's picture, its cover or a frame, rendered like the export and cached until its poster cache key
    /// (`poster_stamp`) changes.
    pub fn poster(&self, path: &Path) -> Result<Option<ProjectPoster>> {
        Ok(self.poster_picture(path)?.map(|picture| {
            let (width, height) = png_size(&picture.png);
            ProjectPoster { url: png_url(&picture.png), width, height, provisional: picture.provisional }
        }))
    }

    /// Where the finished poster of a listed project is kept once it is drawn.
    pub fn poster_file(&self, entry: &Entry) -> PathBuf {
        self.poster_dir().join(format!("{:016x}-{}.png", path_hash(&entry.path), entry.poster))
    }

    /// Whether drawing the poster of a listed project failed this session, so it is not tried again.
    pub fn poster_failed(&self, entry: &Entry) -> bool {
        self.failed_posters.lock().unwrap().contains(self.poster_file(entry).to_string_lossy().as_ref())
    }

    fn poster_dir(&self) -> PathBuf {
        self.shell.cache.join("posters")
    }

    /// `poster` as a PNG.
    pub fn poster_picture(&self, path: &Path) -> Result<Option<PosterPicture>> {
        let meta = std::fs::metadata(path).context("The project file is gone")?;
        let project = store::load(path)?;
        nuzky_session::validate(&project)?;
        if project.duration_us() == 0 || !network::waiting(&project).is_empty() {
            return Ok(None);
        }
        let shown = shown_cover(&project).filter(|c| drawable(&project, c));
        let path_key = key(path);
        let path_hash = path_hash(&path_key);
        let dir = self.poster_dir();
        let file = dir.join(format!("{path_hash:016x}-{}.png", poster_stamp(&meta, &project, shown)));
        if let Ok(png) = std::fs::read(&file) {
            return Ok(Some(PosterPicture { png, provisional: false }));
        }
        let cache_key = file.to_string_lossy().into_owned();
        if self.failed_posters.lock().unwrap().contains(&cache_key) {
            return Ok(None);
        }
        if let Some(draft) = self.drafts.lock().unwrap().get(&path_key)
            && draft.file == cache_key
            && shown.is_some_and(|cover| draft.waits.unchanged(&project, cover, &self.shell.cache))
        {
            return Ok(Some(PosterPicture { png: draft.png.clone(), provisional: true }));
        }
        let cover = shown.map(|c| c.format);
        let Some(poster) = self.render_poster(project, Draw::Card(cover)) else {
            self.failed_posters.lock().unwrap().insert(cache_key);
            return Ok(None);
        };
        if let Some(waits) = poster.waits_for {
            let draft = Draft { file: cache_key, png: poster.png.clone(), waits };
            self.drafts.lock().unwrap().insert(path_key, draft);
            return Ok(Some(PosterPicture { png: poster.png, provisional: true }));
        }
        self.drafts.lock().unwrap().remove(&path_key);
        std::fs::create_dir_all(&dir).context("Creating the poster cache")?;
        nuzky_engine::replace::write_whole(&file, &poster.png).context("Caching the poster")?;
        // Older posters of the same project are not needed any more.
        let prefix = format!("{path_hash:016x}-");
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) && entry.path() != file {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Ok(Some(PosterPicture { png: poster.png, provisional: false }))
    }

    /// The cover the card of the project at `path` shows, `width` pixels wide, for a place larger than a card. It is not
    /// kept; `None` when there is none or it cannot be drawn.
    pub fn cover_picture(&self, path: &Path, width: u32) -> Result<Option<PosterPicture>> {
        let project = store::load(path)?;
        nuzky_session::validate(&project)?;
        if project.duration_us() == 0 || !network::waiting(&project).is_empty() {
            return Ok(None);
        }
        let Some(format) = shown_cover(&project).filter(|c| drawable(&project, c)).map(|c| c.format) else {
            return Ok(None);
        };
        let drawn = self.render_poster(project, Draw::Cover(format, width));
        Ok(drawn.map(|poster| PosterPicture { png: poster.png, provisional: poster.waits_for.is_some() }))
    }

    /// The frame a card of `project` shows, as a PNG, without keeping it; `None` when it cannot be drawn.
    pub fn picture_of(&self, project: Project) -> Option<Vec<u8>> {
        network::check(&project).ok()?;
        self.render_poster(project, Draw::Card(None)).map(|poster| poster.png)
    }

    /// `picture_of` at the moment `at_us` instead of the one a poster shows.
    pub(crate) fn picture_at(&self, project: Project, at_us: i64) -> Option<Vec<u8>> {
        network::check(&project).ok()?;
        self.render_poster(project, Draw::At(at_us)).map(|poster| poster.png)
    }

    pub(crate) fn cache(&self) -> &Path {
        &self.shell.cache
    }

    /// `picture_of` as a data URL.
    pub fn picture_url(&self, project: Project) -> Option<String> {
        self.picture_of(project).map(|png| png_url(&png))
    }

    /// One renderer draws posters one after another; it is freed after a while without requests.
    fn render_poster(&self, project: Project, draw: Draw) -> Option<Poster> {
        let (reply, answer) = mpsc::channel();
        let mut request = Some(PosterRequest { project, draw, reply });
        let mut posters = self.posters.lock().unwrap();
        for _ in 0..2 {
            let sender =
                posters.get_or_insert_with(|| spawn_poster_worker(self.shell.cache.clone(), self.shell.forget_names));
            match sender.send(request.take()?) {
                Ok(()) => break,
                // The worker is gone; start another one with the same request.
                Err(mpsc::SendError(back)) => {
                    request = Some(back);
                    *posters = None;
                }
            }
        }
        drop(posters);
        answer.recv_timeout(Duration::from_secs(60)).ok().flatten()
    }
}

fn collection_name(index: &Index, name: &str, renaming: Option<&str>) -> Result<String> {
    let name = name.trim();
    ensure!(!name.is_empty(), "A collection needs a name.");
    ensure!(name.chars().count() <= MAX_COLLECTION_NAME, "Use a name of at most {MAX_COLLECTION_NAME} characters.");
    ensure!(
        !index
            .collections
            .iter()
            .any(|c| Some(c.id.as_str()) != renaming && c.name.to_lowercase() == name.to_lowercase()),
        "There is already a collection called “{name}”."
    );
    Ok(name.to_owned())
}

fn spawn_poster_worker(cache: PathBuf, forget_names: fn(&Project)) -> Sender<PosterRequest> {
    let (tx, rx) = mpsc::channel::<PosterRequest>();
    let spawned = std::thread::Builder::new().name("nuzky-posters".into()).spawn(move || {
        let mut renderer: Option<Renderer> = None;
        loop {
            let request = match rx.recv_timeout(Duration::from_secs(20)) {
                Ok(request) => request,
                Err(RecvTimeoutError::Timeout) => {
                    renderer = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            let project = &request.project;
            forget_names(project);
            let (format, width) = match request.draw {
                Draw::Card(format) => (format, None),
                Draw::Cover(format, width) => (Some(format), Some(width)),
                Draw::At(_) => (None, None),
            };
            let drawn = format.and_then(|format| project.thumbnail(format)).and_then(|cover| {
                let (full, high) = cover.format.size();
                let width = width.map_or_else(|| poster_size(full, high).0, |width| width.clamp(16, full));
                guarded(&mut renderer, &cache, |r| draw_cover(r, project, cover, width, &cache))
                    .inspect_err(|error| log::warn!("The cover of “{}” cannot be drawn: {error:#}", project.name))
                    .ok()
            });
            let poster = drawn.or_else(|| {
                let at_us = match request.draw {
                    Draw::Cover(..) => return None,
                    Draw::At(at_us) => Some(at_us),
                    Draw::Card(_) => None,
                };
                guarded(&mut renderer, &cache, |r| draw_frame(r, project, at_us))
                    .map(|png| Poster { png, waits_for: None })
                    .inspect_err(|error| log::warn!("No poster for “{}”: {error:#}", project.name))
                    .ok()
            });
            let _ = request.reply.send(poster);
        }
    });
    if let Err(error) = spawned {
        log::error!("Cannot start the poster renderer: {error}");
    }
    tx
}

/// Runs `draw` with the poster renderer, started when there is none. A project that trips the renderer gets no
/// picture from it and the others still do: the renderer, maybe left halfway through a frame, is freed.
fn guarded<T>(
    renderer: &mut Option<Renderer>,
    cache: &Path,
    draw: impl FnOnce(&mut Renderer) -> Result<T>,
) -> Result<T> {
    std::panic::catch_unwind(AssertUnwindSafe(|| {
        if renderer.is_none() {
            let mut new = Renderer::new()?;
            // A clip whose person is not found yet shows as recorded, as in the preview.
            new.use_mattes(cache.to_path_buf(), nuzky_engine::Pending::Original);
            *renderer = Some(new);
        }
        draw(renderer.as_mut().expect("renderer was just created"))
    }))
    .unwrap_or_else(|_| {
        *renderer = None;
        bail!("the renderer failed")
    })
}

/// The cover a card shows instead of a frame: on a landscape canvas the YouTube thumbnail, on any other the 9:16
/// cover, or the other one when only that exists.
fn shown_cover(project: &Project) -> Option<&Thumbnail> {
    let (first, second) = if project.canvas.width > project.canvas.height {
        (ThumbnailFormat::Youtube16x9, ThumbnailFormat::Cover9x16)
    } else {
        (ThumbnailFormat::Cover9x16, ThumbnailFormat::Youtube16x9)
    };
    project.thumbnail(first).or_else(|| project.thumbnail(second))
}

/// The files the cover is drawn from are there and its frame is in the video.
fn drawable(project: &Project, cover: &Thumbnail) -> bool {
    (cover.image.is_some() || cover.time_us < project.duration_us())
        && crate::cover::cover_missing(project, cover).is_empty()
}

/// The poster cache key of a project file whose card shows `cover`, when it can be drawn. It changes with the file, with
/// the images the cover is drawn from, so a logo that would not open, replaced by one that does, is drawn again, and
/// with how its plugin effects draw, so a plugin changed, added or removed draws it again.
fn poster_stamp(meta: &std::fs::Metadata, project: &Project, cover: Option<&Thumbnail>) -> String {
    let mut stamp = FNV_OFFSET;
    hash_bytes(&mut stamp, &modified(meta).to_le_bytes());
    hash_bytes(&mut stamp, &meta.len().to_le_bytes());
    hash_bytes(&mut stamp, &[POSTER_VERSION, u8::from(cover.is_some())]);
    let images = cover.into_iter().flat_map(|c| c.image.iter().chain(c.overlays.iter().map(|o| &o.asset_id)));
    for image in images.filter_map(|id| project.asset(id)) {
        hash_bytes(&mut stamp, nuzky_engine::thumbnail::file_version(&image.path).as_bytes());
    }
    hash_bytes(&mut stamp, nuzky_engine::plugin_effects::stamp(project).as_bytes());
    format!("{stamp:016x}")
}

fn png_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png))
}

fn png_size(png: &[u8]) -> (u32, u32) {
    png::Decoder::new(std::io::Cursor::new(png)).read_info().map_or((0, 0), |r| (r.info().width, r.info().height))
}

/// Width and height with the canvas's shape, the longer side `POSTER_SIDE`, both even.
fn poster_size(width: u32, height: u32) -> (u32, u32) {
    let scale = f64::from(POSTER_SIDE) / f64::from(width.max(height).max(1));
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).clamp(16, POSTER_SIDE) & !1;
    (side(width), side(height))
}

/// The moment a poster without a cover shows: just after the start, past a fade in, still the opening shot.
pub fn poster_time(project: &Project) -> i64 {
    (project.duration_us() / 10).min(1_500_000)
}

fn draw_frame(renderer: &mut Renderer, project: &Project, at_us: Option<i64>) -> Result<Vec<u8>> {
    let (width, height) = poster_size(project.canvas.width, project.canvas.height);
    let at = at_us.unwrap_or_else(|| poster_time(project));
    let rgba = renderer.render(project, at, width, height, Wait::Exact, false)?;
    nuzky_engine::enhance::png(&rgba, width, height)
}

/// The cover `width` pixels wide, drawn as its export draws it. A poster never makes the person's outlines or mask:
/// without them the cover is drawn as the cover editor shows it meanwhile.
fn draw_cover(
    renderer: &mut Renderer,
    project: &Project,
    cover: &Thumbnail,
    width: u32,
    cache: &Path,
) -> Result<Poster> {
    if let Some(image) = cover.image.as_deref().and_then(|id| project.asset(id)) {
        // This renderer leaves out a picture that does not decode, where the export fails.
        VideoDecoder::open(Path::new(&image.path))?.next_frame()?.context("The cover's image has no picture")?;
    }
    // Counted before the frame is drawn, so outlines made meanwhile still count as a change.
    let mattes = crate::cover::waiting_mattes(project, cover, cache);
    let frame = renderer.thumbnail_frame(project, cover)?;
    let size = (frame.width, frame.height);
    // Looked at before it is read, so a mask made meanwhile still counts as a change.
    let mask_file = cover.needs_mask().then(|| {
        let file = nuzky_vision::mask_path(&frame.data, size, cache);
        let seen = file_state(&file);
        (file, seen)
    });
    let mask = mask_file.as_ref().and_then(|_| nuzky_vision::cached_alpha(&frame.data, size, cache));
    let (rendered, draft) = crate::cover::draw(renderer, project, cover, &frame, mask.as_deref(), width)?;
    if draft {
        log::info!(
            "The card of “{}” shows its cover without the person cut out until their mask is made",
            project.name
        );
    }
    let png = nuzky_engine::thumbnail::encode(&rendered, ImageKind::Png)?;
    let waits_for = (draft || mattes > 0).then(|| Waits { mattes, mask: mask_file.filter(|_| draft) });
    Ok(Poster { png, waits_for })
}

fn path_hash(path_key: &str) -> u64 {
    let mut hash = FNV_OFFSET;
    hash_bytes(&mut hash, path_key.as_bytes());
    hash
}

fn file_state(path: &Path) -> Option<u128> {
    std::fs::metadata(path).ok().map(|meta| modified(&meta))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_when_free(path: &Path) -> nuzky_session::ProjectSession {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match store::open(path, None) {
                Ok(session) => return session,
                Err(_) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(20))
                }
                Err(error) => panic!("{error:#}"),
            }
        }
    }

    /// An untitled project emptied after it had clips still has them in its versions, so it stays.
    #[test]
    fn an_emptied_project_with_earlier_versions_is_not_cleared_away() {
        let dir = std::env::temp_dir().join(format!("library-pristine-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (fresh, emptied) = (dir.join("fresh.nuzky"), dir.join("emptied.nuzky"));
        for path in [&fresh, &emptied] {
            store::create(path, &Project::new(UNTITLED)).unwrap();
            drop(open_when_free(path));
        }
        let session = open_when_free(&emptied);
        session.edit(vec![EditCmd::RenameProject { name: "Holiday".into() }], None, Default::default()).unwrap();
        session.edit(vec![EditCmd::RenameProject { name: UNTITLED.into() }], None, Default::default()).unwrap();
        drop(session);
        // An older project with only one version, as it opened with its clips, emptied without a
        // version: a write of the versions failed, for example.
        let older = dir.join("older.nuzky");
        store::create(&older, &Project::new("Holiday")).unwrap();
        drop(open_when_free(&older));
        store::save(&older, &Project::new(UNTITLED)).unwrap();
        let library = Library::new(Shell {
            cache: dir.join("cache"),
            chats_dir: None,
            to_trash: |_, _| bail!("no Trash in tests"),
            remove_empty: true,
            forget_names: |_| {},
        });
        assert!(library.remove_pristine(&fresh), "a project that never had anything goes");
        assert!(!fresh.exists() && !sidecar(&fresh, nuzky_session::HISTORY_SUFFIX).exists());
        assert!(!library.remove_pristine(&emptied));
        assert!(!library.remove_pristine(&older));
        assert!(emptied.exists() && older.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_project_still_closing_goes_to_the_trash_and_one_open_elsewhere_stays() {
        let dir = std::env::temp_dir().join(format!("library-closing-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("talk.nuzky");
        store::create(&path, &Project::new("Talk")).unwrap();
        let library = Library::new(Shell {
            cache: dir.join("cache"),
            chats_dir: None,
            to_trash: |_, _| bail!("no Trash in tests"),
            remove_empty: false,
            forget_names: |_| {},
        });
        let paths = [path.to_string_lossy().into_owned()];
        let open = nuzky_session::lock_project(&path, true).unwrap();
        assert_eq!(library.hide(&paths, "").unwrap_err().to_string(), store::BUSY);
        assert!(library.pending_trash.lock().unwrap().is_empty());
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(open);
        });
        library.hide(&paths, "").unwrap();
        assert!(library.pending_trash.lock().unwrap().contains_key(&paths[0]));
        closing.join().unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
