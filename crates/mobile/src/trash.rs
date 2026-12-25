//! The phone's Trash, since the system has none for an app's own files. A deleted project rests in a folder of its own
//! under `trash` in Nuzky's data folder, with its versions, its unfinished AI edit and its chats, until the person puts
//! it back, deletes it for good or `KEPT_DAYS` pass. The videos Nuzky copied into its `media` folder and the voiceovers in
//! `recordings` go once no project names them any more, in the Trash or out of it.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use nuzky_core::library::{Library, key};
use nuzky_core::storage::size;
use nuzky_engine::edit::new_id;
use nuzky_session::store::{self, sidecar};
use serde::{Deserialize, Serialize};

/// How long a deleted project can be put back.
const KEPT_DAYS: u64 = 30;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const NOTE: &str = "trashed.json";
/// The folders of the data folder whose entries belong to the projects that name them: a folder of `media` for each
/// copied video, a file of `recordings` for each voiceover and of `videos` for each video from a YouTube link.
const OWNED: [&str; 3] = ["media", "recordings", "videos"];
/// Folders of the data folder whose files never name one of those.
const NAME_NO_MEDIA: [&str; 11] = [
    "media",
    "recordings",
    "videos",
    "models",
    "fonts",
    "samples",
    "transcripts",
    "sounds",
    "secrets",
    "style",
    "luts",
];

/// One change at a time: a project on its way into the Trash or out of it must not slip past the look for what projects
/// name, or its videos would be freed.
static CHANGING: Mutex<()> = Mutex::new(());

/// What the project file does not say about a deleted project.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    name: String,
    deleted_ms: u64,
    duration_us: i64,
    collection: Option<String>,
}

/// A project in the Trash.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Trashed {
    pub id: String,
    pub name: String,
    pub deleted_ms: u64,
    pub duration_us: i64,
    /// Whole days until it goes by itself.
    pub days_left: u64,
}

fn dir(data: &Path) -> PathBuf {
    data.join("trash")
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The folder of the Trash a project is moved to, named as its file without the extension.
fn folder(data: &Path, project: &Path) -> Result<PathBuf> {
    Ok(dir(data).join(project.file_stem().context("The project has no name")?))
}

/// The project in a folder of the Trash.
fn project_in(folder: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    entries.filter(|path| path.is_file()).find(|path| path.extension().is_some_and(|x| x == store::EXTENSION))
}

/// Gives a project that already rests in `folder` a folder of its own: a reel made again has the name of the one
/// deleted before it.
fn make_room(folder: &Path) -> Result<()> {
    if project_in(folder).is_some() {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        std::fs::rename(folder, folder.with_file_name(format!("{name}-{}", new_id())))?;
    }
    Ok(())
}

/// Moves a file or folder of `project` into its folder of the Trash; the library calls it for each.
pub fn take(project: &Path, path: &Path) -> Result<()> {
    let folder = folder(&store::data_dir(), project)?;
    std::fs::create_dir_all(&folder)?;
    std::fs::rename(path, folder.join(path.file_name().context("The file has no name")?))?;
    Ok(())
}

/// Moves projects to the Trash at once, but those that are gone already; answers the ids `restore` takes and what
/// failed, in words.
pub fn put(library: &Library, mut paths: Vec<String>, current: &str) -> Result<(Vec<String>, Vec<String>)> {
    let _changing = CHANGING.lock().unwrap();
    let data = store::data_dir();
    paths.retain(|path| Path::new(path).exists());
    let mut noted = Vec::new();
    for path in &paths {
        let folder = folder(&data, Path::new(path))?;
        let project = store::load(Path::new(path)).ok();
        let file = Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let note = Note {
            name: project.as_ref().map_or(file, |p| p.name.clone()),
            deleted_ms: now_ms(),
            duration_us: project.map_or(0, |p| p.duration_us()),
            collection: library.collection_of(path),
        };
        make_room(&folder)?;
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(NOTE), serde_json::to_vec(&note)?)?;
        noted.push((path, folder));
    }
    let moved = library.trash_now(&paths, current);
    let mut ids = Vec::new();
    for (path, folder) in noted {
        let path = Path::new(path);
        if path.exists() {
            std::fs::remove_dir_all(&folder).ok();
            continue;
        }
        if let Err(error) = take_rest(path) {
            log::warn!("a file beside a deleted project stays: {error:#}");
        }
        ids.extend(folder.file_name().map(|id| id.to_string_lossy().into_owned()));
    }
    Ok((ids, moved?))
}

/// Takes along what else is named after `project`, such as its copy from before a newer format, which would keep its
/// videos from being freed.
fn take_rest(project: &Path) -> Result<()> {
    let start = format!("{}.", project.file_name().unwrap_or_default().to_string_lossy());
    for entry in std::fs::read_dir(project.parent().context("The project has no folder")?)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&start) && !name.ends_with(".lock") {
            take(project, &entry.path())?;
        }
    }
    Ok(())
}

/// The files of the projects in the Trash.
pub fn projects(data: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir(data)).into_iter().flatten().flatten().filter_map(|entry| project_in(&entry.path())).collect()
}

/// The projects in the Trash, the one deleted last first.
pub fn list(data: &Path) -> Vec<Trashed> {
    let now = now_ms();
    let mut list: Vec<Trashed> = std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let file = project_in(&entry.path())?;
            let note = std::fs::read(entry.path().join(NOTE)).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let note = note.unwrap_or_else(|| {
                let project = store::load(&file).ok();
                let changed = entry.metadata().and_then(|m| m.modified()).ok();
                Note {
                    name: project.as_ref().map_or_else(|| id.clone(), |p| p.name.clone()),
                    deleted_ms: changed
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map_or(now, |d| d.as_millis() as u64),
                    duration_us: project.map_or(0, |p| p.duration_us()),
                    collection: None,
                }
            });
            let days = now.saturating_sub(note.deleted_ms) / DAY_MS;
            Some(Trashed {
                id,
                name: note.name,
                deleted_ms: note.deleted_ms,
                duration_us: note.duration_us,
                days_left: KEPT_DAYS.saturating_sub(days),
            })
        })
        .collect();
    list.sort_by_key(|t| std::cmp::Reverse(t.deleted_ms));
    list
}

/// Puts projects back among the others, each into the collection it was in while that still exists.
pub fn restore(library: &Library, ids: &[String]) -> Result<()> {
    let _changing = CHANGING.lock().unwrap();
    let data = store::data_dir();
    for id in ids {
        let folder = resting(&data, id)?;
        let resting = project_in(&folder).context("It is no longer in the Trash.")?;
        let file = resting.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let project = store::projects_dir().join(&file);
        ensure!(!project.exists(), "Another project took its place, so it stays in the Trash.");
        std::fs::create_dir_all(store::projects_dir())?;
        for entry in std::fs::read_dir(&folder)?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == NOTE || name == file {
                continue;
            }
            let target = match name.strip_prefix(&file) {
                Some(suffix) => sidecar(&project, suffix),
                None => data.join("chats").join(&name),
            };
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::rename(entry.path(), target)?;
        }
        // Last, so the list never shows a project whose versions are still in the Trash.
        std::fs::rename(folder.join(&file), &project)?;
        let note = std::fs::read(folder.join(NOTE)).ok().and_then(|b| serde_json::from_slice::<Note>(&b).ok());
        if let Some(collection) = note.and_then(|note| note.collection) {
            library.set_collection(&[key(&project)], Some(&collection)).ok();
        }
        std::fs::remove_dir_all(&folder).ok();
    }
    Ok(())
}

fn resting(data: &Path, id: &str) -> Result<PathBuf> {
    let plain = !id.is_empty() && !id.contains(['/', '\\']) && id != "." && id != "..";
    let folder = dir(data).join(id);
    ensure!(plain && folder.is_dir(), "It is no longer in the Trash.");
    Ok(folder)
}

/// Deletes projects of the Trash for good, all of them without `ids`, with the videos and voiceovers only they used;
/// answers the bytes that came free. What `kept` names stays.
pub fn delete(data: &Path, ids: Option<&[String]>, kept: &BTreeSet<String>) -> Result<u64> {
    let _changing = CHANGING.lock().unwrap();
    let ids = ids.map_or_else(|| list(data).into_iter().map(|t| t.id).collect(), <[String]>::to_vec);
    let mut media = BTreeSet::new();
    let mut freed = 0;
    for id in &ids {
        let folder = resting(data, id)?;
        media.append(&mut media_of(data, &folder)?);
        freed += size(&folder);
        std::fs::remove_dir_all(&folder).context("Deleting the project")?;
    }
    media.retain(|name| !kept.contains(name));
    Ok(freed + free_unnamed(data, media)?)
}

/// Deletes the projects whose time in the Trash is over.
pub fn expire(data: &Path) -> Result<u64> {
    let over: Vec<String> = list(data).into_iter().filter(|t| t.days_left == 0).map(|t| t.id).collect();
    if over.is_empty() { Ok(0) } else { delete(data, Some(&over), &BTreeSet::new()) }
}

/// The folders that hold a project's AI chats, in the Trash too.
pub fn chats(data: &Path) -> Vec<PathBuf> {
    let inside = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    let trashed = inside(dir(data)).flat_map(inside);
    inside(data.join("chats")).chain(trashed).filter(|path| path.is_dir()).collect()
}

/// The bytes that emptying the Trash gives back.
pub fn bytes(data: &Path) -> Result<u64> {
    let trash = dir(data);
    let only_here = unnamed(data, media_of(data, &trash)?, true)?;
    Ok(size(&trash) + only_here.iter().map(|name| taken(&data.join(name))).sum::<u64>())
}

/// The bytes of a file, or of a folder with all it holds.
fn taken(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| if meta.is_dir() { size(path) } else { meta.len() })
}

/// The entries of `OWNED` the files under `dir` name.
fn media_of(data: &Path, dir: &Path) -> Result<BTreeSet<String>> {
    let mut media = BTreeSet::new();
    visit(dir, &[], &mut |path| {
        media.extend(names(data, path)?);
        Ok(())
    })?;
    Ok(media)
}

/// Folders of `media` a new project is being made of, each by how many are, which `free` leaves alone.
static HELD: Mutex<Option<HashMap<String, usize>>> = Mutex::new(None);

/// Keeps `folders` of `media` from being freed while a new project that will name them is not saved yet, or lets go of
/// them. Waits while videos are being freed, so a folder that is still there after this stays.
pub fn hold(folders: &[String], on: bool) {
    let mut held = HELD.lock().unwrap();
    let held = held.get_or_insert_default();
    for folder in folders {
        let name = in_media(folder);
        let count = held.entry(name.clone()).or_default();
        *count = if on { *count + 1 } else { count.saturating_sub(1) };
        if *count == 0 {
            held.remove(&name);
        }
    }
}

/// What `free` and `owned` call a folder of `media`.
pub fn in_media(folder: &str) -> String {
    format!("media/{folder}")
}

/// The entries of `OWNED` there are now, each as its path in the data folder.
pub fn owned(data: &Path) -> BTreeSet<String> {
    let entries =
        |dir: &'static str| std::fs::read_dir(data.join(dir)).into_iter().flatten().flatten().map(move |e| (dir, e));
    OWNED.into_iter().flat_map(entries).map(|(dir, e)| format!("{dir}/{}", e.file_name().to_string_lossy())).collect()
}

/// Removes those of `entries` of `OWNED` that no project names, its versions and unfinished AI edits included, and that
/// no project being made holds; answers the bytes that came free. A file that cannot be read stops it, as it may name
/// any of them.
pub fn free(data: &Path, entries: BTreeSet<String>) -> Result<u64> {
    let _changing = CHANGING.lock().unwrap();
    free_unnamed(data, entries)
}

fn free_unnamed(data: &Path, entries: BTreeSet<String>) -> Result<u64> {
    let held = HELD.lock().unwrap();
    let mut freed = 0;
    for name in unnamed(data, entries, false)? {
        if held.as_ref().is_some_and(|held| held.contains_key(&name)) {
            continue;
        }
        let path = data.join(&name);
        let bytes = taken(&path);
        match if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) } {
            Ok(()) => freed += bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("a file no project uses stays: {error}"),
        }
    }
    Ok(freed)
}

/// Those of `entries` that nothing in the data folder names, or nothing `outside_trash`. The projects alone name most,
/// so their versions, which are long, are read only for the rest.
fn unnamed(data: &Path, mut entries: BTreeSet<String>, outside_trash: bool) -> Result<BTreeSet<String>> {
    let mut skipped = NAME_NO_MEDIA.to_vec();
    if outside_trash {
        skipped.push("trash");
    }
    for projects in [true, false] {
        if entries.is_empty() {
            break;
        }
        visit(data, &skipped, &mut |path| {
            if path.extension().is_some_and(|x| x == store::EXTENSION) == projects {
                for name in names(data, path)? {
                    entries.remove(&name);
                }
            }
            Ok(())
        })?;
    }
    Ok(entries)
}

/// The entries of `OWNED` the text of the file at `path` names. The app's own folder may have moved since the file was
/// written, so only the end of the data folder's path is looked for.
fn names(data: &Path, path: &Path) -> Result<BTreeSet<String>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error).context("Reading what a project uses"),
    };
    Ok(named(data, &String::from_utf8_lossy(&bytes)))
}

/// The entries of `OWNED` the text of a project names.
pub fn named(data: &Path, text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for dir in OWNED {
        let marker = format!("/{}/{dir}/", data.file_name().unwrap_or_default().to_string_lossy());
        for (at, _) in text.match_indices(&marker) {
            let rest = &text[at + marker.len()..];
            // The name of a file ends with the text it stands in, whose quote a version escapes.
            names.extend(rest.split_once(['/', '"', '\\']).map(|(name, _)| format!("{dir}/{name}")));
        }
    }
    names
}

/// Calls `file` for every file under `dir` but in its folders `skipped`; a folder that is not there has none.
fn visit(dir: &Path, skipped: &[&str], file: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("Reading what the projects use"),
    };
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if skipped.iter().any(|name| entry.file_name() == *name) {
            continue;
        } else if kind.is_dir() {
            visit(&entry.path(), &[], file)?;
        } else if kind.is_file() {
            file(&entry.path())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> PathBuf {
        let data = std::env::temp_dir().join(format!("nuzky-trash-{}", new_id())).join("nuzky");
        std::fs::create_dir_all(data.join("projects")).unwrap();
        data
    }

    fn video(data: &Path, folder: &str) -> PathBuf {
        let path = data.join("media").join(folder).join("video.mp4");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, [0; 100]).unwrap();
        path
    }

    fn text(name: &str) -> String {
        let old = "/var/mobile/OLD/Documents/nuzky";
        format!(r#"{{"assets":[{{"path":"{old}/media/{name}/video.mp4"}},{{"path":"{old}/recordings/{name}.wav"}}]}}"#)
    }

    /// A copied video or a voiceover goes only once nothing can bring back a project that uses it: another project, a
    /// version of one, an unfinished AI edit, the Trash, or a project being made.
    #[test]
    fn copies_go_only_when_nothing_names_them() {
        let data = data();
        let media = ["shown", "version", "checkpoint", "trashed", "held", "left"];
        media.iter().for_each(|folder| drop(video(&data, folder)));
        let takes = ["shown", "version", "trashed", "left"];
        std::fs::create_dir_all(data.join("recordings")).unwrap();
        takes
            .iter()
            .for_each(|take| std::fs::write(data.join("recordings").join(format!("{take}.wav")), [0; 10]).unwrap());
        let projects = data.join("projects");
        std::fs::write(projects.join("a.nuzky"), text("shown")).unwrap();
        // A version holds the project's text as a string of its own.
        let version = serde_json::json!({ "json": text("version") }).to_string();
        std::fs::write(projects.join("a.nuzky.history.jsonl"), version).unwrap();
        std::fs::write(projects.join("a.nuzky.checkpoint.json"), text("checkpoint")).unwrap();
        std::fs::create_dir_all(data.join("trash/b")).unwrap();
        std::fs::write(data.join("trash/b/b.nuzky"), text("trashed")).unwrap();
        let all = owned(&data);
        assert_eq!(all.len(), media.len() + takes.len());
        hold(&["held".into()], true);
        assert_eq!(free(&data, all.clone()).unwrap(), 110);
        assert_eq!(owned(&data), all.into_iter().filter(|name| !name.contains("left")).collect());
        assert_eq!(bytes(&data).unwrap(), 110 + size(&data.join("trash")));
        delete(&data, None, &BTreeSet::from(["recordings/trashed.wav".into()])).unwrap();
        assert!(data.join("recordings/trashed.wav").exists());
        assert_eq!(free(&data, owned(&data)).unwrap(), 10);
        assert!(!data.join("media/trashed").exists() && data.join("media/version").exists());
        assert!(!data.join("recordings/trashed.wav").exists() && data.join("recordings/version.wav").exists());
        hold(&["held".into()], false);
        assert_eq!(free(&data, owned(&data)).unwrap(), 100);
        assert!(!data.join("media/held").exists());
        std::fs::remove_dir_all(data.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_project_deleted_after_one_of_the_same_name_leaves_it_in_the_trash() {
        let data = data();
        let folder = folder(&data, Path::new("a-reel-1.nuzky")).unwrap();
        for name in ["first", "second"] {
            make_room(&folder).unwrap();
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("a-reel-1.nuzky"), "{}").unwrap();
            let note = Note { name: name.into(), deleted_ms: now_ms(), duration_us: 0, collection: None };
            std::fs::write(folder.join(NOTE), serde_json::to_vec(&note).unwrap()).unwrap();
        }
        let mut names: Vec<String> = list(&data).into_iter().map(|t| t.name).collect();
        names.sort();
        assert_eq!(names, ["first", "second"]);
        std::fs::remove_dir_all(data.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_trash_takes_no_id_that_leads_out_of_it() {
        let data = data();
        std::fs::create_dir_all(dir(&data)).unwrap();
        for id in ["", ".", "..", "../projects", "gone"] {
            assert!(resting(&data, id).is_err(), "{id}");
        }
        std::fs::remove_dir_all(data.parent().unwrap()).unwrap();
    }
}
