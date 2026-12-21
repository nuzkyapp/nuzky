//! The phone's Trash, since the system has none for an app's own files. A deleted project rests in a folder of its own
//! under `trash` in Nuzky's data folder, with its versions, its unfinished AI edit and its chats, until the person puts
//! it back, deletes it for good or `KEPT_DAYS` pass. The videos Nuzky copied into its `media` folder go once no project
//! names them any more, in the Trash or out of it.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use nuzky_core::library::{Library, key};
use nuzky_core::storage::size;
use nuzky_session::store::{self, sidecar};
use serde::{Deserialize, Serialize};

/// How long a deleted project can be put back.
const KEPT_DAYS: u64 = 30;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const NOTE: &str = "trashed.json";
/// Folders of the data folder whose files never name a video a project needs.
const NAME_NO_MEDIA: [&str; 9] =
    ["media", "models", "fonts", "samples", "transcripts", "sounds", "secrets", "style", "luts"];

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

/// The folder of the Trash a project rests in, named as its file without the extension.
fn folder(data: &Path, project: &Path) -> Result<PathBuf> {
    Ok(dir(data).join(project.file_stem().context("The project has no name")?))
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

/// The projects in the Trash, the one deleted last first.
pub fn list(data: &Path) -> Vec<Trashed> {
    let now = now_ms();
    let mut list: Vec<Trashed> = std::fs::read_dir(dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let file = entry.path().join(format!("{id}.{}", store::EXTENSION));
            if !file.is_file() {
                return None;
            }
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
        let file = format!("{id}.{}", store::EXTENSION);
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

/// Deletes projects of the Trash for good, all of them without `ids`, with the videos only they used; answers the bytes
/// that came free.
pub fn delete(data: &Path, ids: Option<&[String]>) -> Result<u64> {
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
    Ok(freed + free_unnamed(data, media)?)
}

/// Deletes the projects whose time in the Trash is over.
pub fn expire(data: &Path) -> Result<u64> {
    let over: Vec<String> = list(data).into_iter().filter(|t| t.days_left == 0).map(|t| t.id).collect();
    if over.is_empty() { Ok(0) } else { delete(data, Some(&over)) }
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
    Ok(size(&trash) + only_here.iter().map(|name| size(&data.join("media").join(name))).sum::<u64>())
}

/// The folders of `media` the files under `dir` name.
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
        let count = held.entry(folder.clone()).or_default();
        *count = if on { *count + 1 } else { count.saturating_sub(1) };
        if *count == 0 {
            held.remove(folder);
        }
    }
}

/// The folders of `media` there are now.
pub fn media_folders(data: &Path) -> BTreeSet<String> {
    let entries = std::fs::read_dir(data.join("media")).into_iter().flatten().flatten();
    entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect()
}

/// Removes those of `folders` of `media` that no project names, its versions and unfinished AI edits included, and that
/// no project being made holds; answers the bytes that came free. A file that cannot be read stops it, as it may name
/// any of them.
pub fn free(data: &Path, folders: BTreeSet<String>) -> Result<u64> {
    let _changing = CHANGING.lock().unwrap();
    free_unnamed(data, folders)
}

fn free_unnamed(data: &Path, folders: BTreeSet<String>) -> Result<u64> {
    let held = HELD.lock().unwrap();
    let mut freed = 0;
    for name in unnamed(data, folders, false)? {
        if held.as_ref().is_some_and(|held| held.contains_key(&name)) {
            continue;
        }
        let folder = data.join("media").join(&name);
        let bytes = size(&folder);
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => freed += bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("a copied video stays: {error}"),
        }
    }
    Ok(freed)
}

/// Those of `folders` that nothing in the data folder names, or nothing `outside_trash`. The projects alone name most,
/// so their versions, which are long, are read only for the rest.
fn unnamed(data: &Path, mut folders: BTreeSet<String>, outside_trash: bool) -> Result<BTreeSet<String>> {
    let mut skipped = NAME_NO_MEDIA.to_vec();
    if outside_trash {
        skipped.push("trash");
    }
    for projects in [true, false] {
        if folders.is_empty() {
            break;
        }
        visit(data, &skipped, &mut |path| {
            if path.extension().is_some_and(|x| x == store::EXTENSION) == projects {
                for name in names(data, path)? {
                    folders.remove(&name);
                }
            }
            Ok(())
        })?;
    }
    Ok(folders)
}

/// The folders of `media` the text of the file at `path` names. The app's own folder may have moved since the file was
/// written, so only the end of the data folder's path is looked for.
fn names(data: &Path, path: &Path) -> Result<BTreeSet<String>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error).context("Reading what a project uses"),
    };
    let marker = format!("/{}/media/", data.file_name().unwrap_or_default().to_string_lossy());
    let text = String::from_utf8_lossy(&bytes);
    let after = text.match_indices(&marker).map(|(at, _)| &text[at + marker.len()..]);
    Ok(after.filter_map(|rest| rest.split_once('/')).map(|(folder, _)| folder.to_owned()).collect())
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
    use nuzky_engine::edit::new_id;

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

    fn text(folder: &str) -> String {
        format!(r#"{{"assets":[{{"path":"/var/mobile/OLD/Documents/nuzky/media/{folder}/video.mp4"}}]}}"#)
    }

    /// A video goes only once nothing can bring back a project that shows it: another project, a version of one, an
    /// unfinished AI edit, the Trash, or a project being made.
    #[test]
    fn copied_videos_go_only_when_nothing_names_them() {
        let data = data();
        let all = ["shown", "version", "checkpoint", "trashed", "held", "left"];
        all.iter().for_each(|folder| drop(video(&data, folder)));
        let projects = data.join("projects");
        std::fs::write(projects.join("a.nuzky"), text("shown")).unwrap();
        // A version holds the project's text as a string of its own.
        let version = serde_json::json!({ "json": text("version") }).to_string();
        std::fs::write(projects.join("a.nuzky.history.jsonl"), version).unwrap();
        std::fs::write(projects.join("a.nuzky.checkpoint.json"), text("checkpoint")).unwrap();
        std::fs::create_dir_all(data.join("trash/b")).unwrap();
        std::fs::write(data.join("trash/b/b.nuzky"), text("trashed")).unwrap();
        hold(&["held".into()], true);
        assert_eq!(free(&data, media_folders(&data)).unwrap(), 100);
        assert_eq!(
            media_folders(&data),
            BTreeSet::from(all.map(String::from)).into_iter().filter(|f| f != "left").collect()
        );
        assert_eq!(bytes(&data).unwrap(), 100 + size(&data.join("trash")));
        delete(&data, None).unwrap();
        assert!(!data.join("media/trashed").exists() && data.join("media/version").exists());
        hold(&["held".into()], false);
        assert_eq!(free(&data, media_folders(&data)).unwrap(), 100);
        assert!(!data.join("media/held").exists());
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
