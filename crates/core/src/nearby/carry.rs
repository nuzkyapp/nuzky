//! A project as it travels between devices: its file, in which every media file is named by what it holds instead of
//! by where it lies, so the same cut reads the same on every device.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::Project;
use nuzky_engine::format::{self, Saved};
use nuzky_session::store;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const FILE: &str = "nuzky-file:";
/// A media file that was gone already where the project comes from.
const LOST: &str = "nuzky-lost:";
const PROJECT: &str = "nuzky-project:";
/// The picture of an empty shot of a template, which every device draws itself.
const EMPTY_SHOT: &str = "nuzky-empty-shot:";

/// What of a file is read to tell it from others of its size: the first and last megabyte and blocks between them.
const EDGE: u64 = 1 << 20;
const BLOCK: u64 = 64 << 10;
const BLOCKS: u64 = 16;
/// A font file larger than this, as system collections are, stays where it is.
const MAX_FONT: u64 = 40 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Media,
    Lut,
    Font,
}

/// A file a project needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub key: String,
    pub name: String,
    pub bytes: u64,
    pub what: What,
}

/// What was read of a file, so it is read again only once it changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    bytes: u64,
    modified: u128,
    pub key: String,
}

pub type Notes = HashMap<PathBuf, Note>;

pub struct Carried {
    pub body: Value,
    /// Of the body, so the same cut has the same one on every device.
    pub hash: String,
    pub parts: Vec<Part>,
    pub sources: HashMap<String, PathBuf>,
}

impl Carried {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().map(|part| part.bytes).sum()
    }

    /// The parts whose file is here now; the project goes over without the others.
    pub fn at_hand(&self) -> Vec<Part> {
        let here = |part: &&Part| self.sources.get(&part.key).is_some_and(|path| path.is_file());
        self.parts.iter().filter(here).cloned().collect()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Names a file by its size and samples of what it holds.
pub fn key_of(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hash = Sha256::new();
    let mut take = |from: u64, bytes: u64| -> Result<()> {
        let mut block = vec![0; bytes as usize];
        file.seek(SeekFrom::Start(from))?;
        file.read_exact(&mut block)?;
        hash.update(&block);
        Ok(())
    };
    if size <= 2 * EDGE + BLOCKS * BLOCK {
        take(0, size)?;
    } else {
        take(0, EDGE)?;
        for block in 0..BLOCKS {
            take(EDGE + (size - 2 * EDGE - BLOCK) / (BLOCKS - 1) * block, BLOCK)?;
        }
        take(size - EDGE, EDGE)?;
    }
    Ok(format!("{size:x}-{}", &hex(&hash.finalize())[..40]))
}

/// Whether `key` has the shape `key_of` gives, so that it can name a file.
pub fn is_key(key: &str) -> bool {
    let hex = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_hexdigit());
    key.split_once('-').is_some_and(|(size, hash)| size.len() <= 16 && hash.len() == 40 && hex(size) && hex(hash))
}

/// The key of the file at `path`, from `notes` while it is as it was; one that is gone keeps the key it had.
pub fn note(notes: &mut Notes, path: &Path) -> Option<Note> {
    let Ok(meta) = std::fs::metadata(path) else { return notes.get(path).cloned() };
    let modified = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos();
    if let Some(known) = notes.get(path).filter(|n| n.bytes == meta.len() && n.modified == modified) {
        return Some(known.clone());
    }
    let key = key_of(path).inspect_err(|error| log::warn!("reading a media file to copy it: {error:#}")).ok()?;
    let note = Note { bytes: meta.len(), modified, key };
    notes.insert(path.to_owned(), note.clone());
    Some(note)
}

/// What a project of the library is called on every device: its file's name, or a name made of its path when it lies
/// outside the projects folder.
pub fn id_of(path: &Path) -> String {
    let stem = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let inside =
        path.parent().is_some_and(|dir| crate::library::key(dir) == crate::library::key(&store::projects_dir()));
    if inside && is_id(&stem) {
        return stem;
    }
    format!("x-{}", &hex(&Sha256::digest(crate::library::key(path).as_bytes()))[..32])
}

/// Whether `id` can name a file in the projects folder and nothing else.
pub fn is_id(id: &str) -> bool {
    (1..=120).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn path_of(id: &str) -> PathBuf {
    store::projects_dir().join(format!("{id}.{}", store::EXTENSION))
}

fn assets(body: &mut Value) -> impl Iterator<Item = &mut Value> {
    body.get_mut("assets").and_then(Value::as_array_mut).into_iter().flatten()
}

fn reels(body: &mut Value) -> Vec<&mut Value> {
    let mut found = Vec::new();
    let mut look = vec![body];
    while let Some(value) = look.pop() {
        match value {
            Value::Object(map) => {
                for (name, value) in map {
                    if name == "projectPath" { found.push(value) } else { look.push(value) }
                }
            }
            Value::Array(items) => look.extend(items),
            _ => {}
        }
    }
    found
}

fn is_empty_shot(asset: &Value) -> bool {
    asset.get("emptyShot").and_then(Value::as_bool).unwrap_or_default()
}

pub fn carry(project: &Project, notes: &mut Notes) -> Result<Carried> {
    let mut body = serde_json::to_value(Saved::new(project.settled().as_ref()))?;
    let mut parts = BTreeMap::new();
    let mut sources = HashMap::new();
    for asset in assets(&mut body) {
        if is_empty_shot(asset) {
            asset["path"] = EMPTY_SHOT.into();
            continue;
        }
        let path = PathBuf::from(asset["path"].as_str().unwrap_or_default());
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        asset["path"] = match note(notes, &path) {
            Some(note) => {
                parts.insert(
                    note.key.clone(),
                    Part { key: note.key.clone(), name, bytes: note.bytes, what: What::Media },
                );
                if path.exists() || !sources.contains_key(&note.key) {
                    sources.insert(note.key.clone(), path);
                }
                format!("{FILE}{}", note.key).into()
            }
            None => format!("{LOST}{name}").into(),
        };
    }
    for reel in reels(&mut body) {
        if let Some(path) = reel.as_str() {
            *reel = format!("{PROJECT}{}", id_of(Path::new(path))).into();
        }
    }
    let saved_by = body.as_object_mut().and_then(|body| body.remove("savedBy"));
    let hash = hex(&Sha256::digest(serde_json::to_vec(&body)?));
    for (what, path, name) in looks(&body) {
        let Some(note) = note(notes, &path) else { continue };
        sources.insert(note.key.clone(), path);
        parts.insert(note.key.clone(), Part { key: note.key, name, bytes: note.bytes, what });
    }
    if let Some((by, body)) = saved_by.zip(body.as_object_mut()) {
        body.insert("savedBy".into(), by);
    }
    Ok(Carried { body, hash, parts: parts.into_values().collect(), sources })
}

/// The LUTs the project uses and the fonts the person installed for it. Without them it would look different there;
/// they are no part of the cut, so they change nothing about whether two devices have the same one.
fn looks(body: &Value) -> Vec<(What, PathBuf, String)> {
    let (mut luts, mut families) = (BTreeMap::new(), BTreeSet::new());
    let mut look = vec![body];
    while let Some(value) = look.pop() {
        match value {
            Value::Object(map) => {
                if let Some(family) = map.get("fontFamily").and_then(Value::as_str) {
                    families.insert(family.to_owned());
                }
                if let Some(lut) = map.get("lut").and_then(Value::as_object)
                    && let (Some(id), Some(name)) =
                        (lut.get("id").and_then(Value::as_str), lut.get("name").and_then(Value::as_str))
                {
                    luts.insert(id.to_owned(), name.to_owned());
                }
                look.extend(map.values());
            }
            Value::Array(items) => look.extend(items),
            _ => {}
        }
    }
    let dir = nuzky_engine::color::luts_dir();
    let mut found: Vec<_> = luts
        .into_iter()
        .filter_map(|(id, name)| {
            let file = nuzky_engine::color::lut_file(dir.as_deref()?, &id)?;
            file.is_file().then(|| (What::Lut, file, format!("{}.cube", name.trim_end_matches(".cube"))))
        })
        .collect();
    if !families.is_empty() {
        for path in installed_fonts().iter().filter(|(family, _)| families.contains(family)).map(|(_, path)| path) {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            found.push((What::Font, path.clone(), name));
        }
    }
    found
}

type Fonts = Arc<Vec<(String, PathBuf)>>;

/// The families and files of the fonts the person added themselves, not those of the system.
pub(crate) fn installed_fonts() -> Fonts {
    static FONTS: Mutex<Option<(u64, Fonts)>> = Mutex::new(None);
    let version = nuzky_engine::text::fonts_version();
    let mut known = FONTS.lock().unwrap();
    if let Some((_, fonts)) = known.as_ref().filter(|(of, _)| *of == version) {
        return fonts.clone();
    }
    let fonts = Arc::new(read_fonts());
    *known = Some((version, fonts.clone()));
    fonts
}

fn read_fonts() -> Vec<(String, PathBuf)> {
    let mut dirs = vec![store::data_dir().join("fonts")];
    if let Some(home) = std::env::home_dir() {
        for place in ["Library/Fonts", ".local/share/fonts", ".fonts", "AppData/Local/Microsoft/Windows/Fonts"] {
            dirs.push(home.join(place));
        }
    }
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let font = path.extension().is_some_and(|x| ["ttf", "otf"].iter().any(|kind| x.eq_ignore_ascii_case(kind)));
            if path.is_dir() {
                dirs.push(path);
            } else if font && entry.metadata().is_ok_and(|meta| meta.len() <= MAX_FONT) {
                let families: BTreeSet<_> =
                    std::fs::read(&path).map(nuzky_engine::text::families_in).unwrap_or_default().into_iter().collect();
                found.extend(families.into_iter().map(|family| (family, path.clone())));
            }
        }
    }
    found
}

/// A name safe on every system for a file that comes from another one.
pub fn plain_name(name: &str) -> String {
    let plain: String =
        name.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let plain = plain.trim().trim_matches('.');
    let (stem, kind) = plain.rsplit_once('.').filter(|(_, kind)| kind.len() <= 8).unwrap_or((plain, ""));
    let stem = &stem[..stem.floor_char_boundary(120)];
    match (stem, kind) {
        ("", _) => "media".into(),
        (stem, "") => stem.into(),
        (stem, kind) => format!("{stem}.{kind}"),
    }
}

/// The project in `body` on this device, whose media `find` knows by key. A file that was gone where the project comes
/// from, so it did not come along, stays where `replaced`, the project here until now, has it.
pub fn land(mut body: Value, find: impl Fn(&str) -> Option<PathBuf>, replaced: Option<&Project>) -> Result<Project> {
    for asset in assets(&mut body) {
        let path = asset["path"].as_str().unwrap_or_default();
        let gone = |name: &str| {
            let known = replaced.and_then(|old| old.assets.iter().find(|known| asset["id"] == *known.id));
            match known.filter(|known| !known.empty_shot) {
                Some(known) => PathBuf::from(&known.path),
                None => store::data_dir().join("media").join("lost").join(plain_name(name)),
            }
        };
        let here = if let Some(key) = path.strip_prefix(FILE) {
            ensure!(is_key(key), "INVALID_PROJECT: a media file has no proper name");
            find(key).unwrap_or_else(|| gone(asset["name"].as_str().unwrap_or_default()))
        } else if let Some(name) = path.strip_prefix(LOST) {
            gone(name)
        } else if is_empty_shot(asset) && path == EMPTY_SHOT {
            let side = |name: &str| asset[name].as_u64().and_then(|side| u32::try_from(side).ok()).unwrap_or(1080);
            nuzky_mcp::templates::empty_shot_picture((side("width"), side("height")))?.0
        } else {
            bail!("INVALID_PROJECT: a media file says where it lies on another device");
        };
        asset["path"] = here.to_string_lossy().into_owned().into();
    }
    for reel in reels(&mut body) {
        if let Some(text) = reel.as_str() {
            let id = text.strip_prefix(PROJECT).filter(|id| is_id(id)).context("INVALID_PROJECT: a reel's project")?;
            *reel = path_of(id).to_string_lossy().into_owned().into();
        }
    }
    let opened = format::read_value_with(body, format::MIGRATIONS)?.checked(nuzky_session::validate)?;
    ensure!(!opened.newer(), "NEWER_NUZKY: a newer Nuzky saved this project");
    Ok(opened.project)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_that_was_away_where_the_project_comes_from_stays_known_here() {
        let away = std::env::temp_dir().join("nuzky-drive-that-is-away").join("clip.mp4");
        let mut project = Project::new("Trip");
        project.assets.push(nuzky_engine::model::Asset {
            id: "a".into(),
            name: "clip.mp4".into(),
            path: away.to_string_lossy().into_owned(),
            duration_us: 1_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            ..Default::default()
        });
        let note = Note { bytes: 9, modified: 1, key: format!("9-{}", "a".repeat(40)) };
        let read_before = Notes::from([(away.clone(), note)]);
        for mut notes in [Notes::new(), read_before] {
            let carried = carry(&project, &mut notes).unwrap();
            assert!(carried.at_hand().is_empty());
            let land = |replaced: Option<&Project>| land(carried.body.clone(), |_| None, replaced).unwrap();
            assert_eq!(Path::new(&land(Some(&project)).assets[0].path), away);
            assert!(Path::new(&land(None).assets[0].path).ends_with("lost/clip.mp4"));
        }
    }
}
