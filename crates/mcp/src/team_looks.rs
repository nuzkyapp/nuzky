//! The fonts and LUTs of teams, put where every renderer looks for those of the person: `fonts` and `luts` of the data
//! folder. `team-looks.json` remembers which of them are a team's.
//!
//! Text names a font by its family alone, so a family has one version on a device. The files of one team are one
//! version, told by what they hold: cuts that come later join those here, and one the team replaced goes. A family that
//! is here from elsewhere stays as it is, and the app says so (`other_version`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nuzky_engine::text::{MEASURE, TextRenderer, added_fonts_dir, families_in, fonts_changed};
use nuzky_engine::{Project, color};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::team_library::{self, Item, Kind, Library, hash_of};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    luts: BTreeSet<String>,
    /// By the team's id.
    fonts: BTreeMap<String, Fonts>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Fonts {
    /// The hash of each item's file that is here.
    placed: BTreeMap<String, String>,
    /// Files that came with a project of the team before its library did.
    carried: BTreeSet<String>,
    /// Families of the team this device has another version of.
    kept: BTreeSet<String>,
}

fn path() -> PathBuf {
    nuzky_session::store::data_dir().join("team-looks.json")
}

fn read() -> Result<Record> {
    nuzky_session::read_settings(&path(), "The list of your teams' fonts and LUTs")
}

fn change<T>(change: impl FnOnce(&mut Record) -> Result<T>) -> Result<T> {
    fs::create_dir_all(nuzky_session::store::data_dir())?;
    let lock: File = OpenOptions::new().create(true).truncate(false).write(true).open(path().with_extension("lock"))?;
    lock.lock()?;
    let mut record = read()?;
    let before = record.clone();
    let out = change(&mut record)?;
    if record != before {
        nuzky_session::write_json_atomic(&path(), &record)?;
    }
    Ok(out)
}

/// Puts the fonts and LUTs of `team` that are downloaded where projects use them, and answers the families this device
/// has another version of. Done after the team's library changed and before a project of one of its templates.
pub fn place(team: &str) -> Result<Vec<String>> {
    let library = team_library::library(team)?;
    let items: Vec<Item> = library.seen().into_iter().filter(|item| item.deleted_at.is_none()).collect();
    let here = |kind: Kind| {
        items.iter().filter(move |item| item.kind == kind).filter_map(|item| {
            let hash = item.sha256.clone()?;
            Some((item, team_library::file(team, &hash).ok()??, hash))
        })
    };
    change(|record| {
        let luts = color::luts_dir();
        let there =
            |id: &str| luts.as_ref().and_then(|dir| color::lut_file(dir, id)).is_some_and(|file| file.is_file());
        for (item, file, hash) in here(Kind::Lut) {
            if record.luts.contains(&hash[..16]) && there(&hash[..16]) {
                continue;
            }
            if let Err(error) = keep_lut(record, &file) {
                log::warn!("The team's LUT {} cannot be used: {error:#}", item.name);
            }
        }
        let fonts = record.fonts.entry(team.to_owned()).or_default();
        if fonts.kept.is_empty() && here(Kind::Font).all(|(item, _, hash)| fonts.placed.get(&item.id) == Some(&hash)) {
            return Ok(Vec::new());
        }
        let ours = hashes(Some(&library), fonts);
        let mut read = HashMap::new();
        let (mut changed, mut kept) = (false, BTreeSet::new());
        for (item, file, hash) in here(Kind::Font) {
            match judge(&file, &hash, &ours, &mut read) {
                Ok(Verdict::Kept(families)) => {
                    kept.extend(families);
                    continue;
                }
                Ok(Verdict::Here) => {}
                Ok(Verdict::New) => {
                    add(&file, &hash)?;
                    changed = true;
                }
                Err(error) => {
                    log::warn!("The team's font {} cannot be used: {error:#}", item.name);
                    continue;
                }
            }
            let before = fonts.placed.insert(item.id.clone(), hash.clone()).filter(|before| *before != hash);
            let still_used = |old: &String| items.iter().any(|item| item.sha256.as_ref() == Some(old));
            if let Some(old) = before.filter(|old| !still_used(old)) {
                changed |= remove(&old, &families_in(fs::read(&file)?))?;
            }
        }
        if changed {
            fonts_changed();
        }
        fonts.kept = kept;
        Ok(fonts.kept.iter().cloned().collect())
    })
}

/// Keeps the font at `file`, which came with a project of `team` from the person's other device. False when this device
/// goes on with the version of the family it has.
pub fn carried_font(team: &str, file: &Path) -> Result<bool> {
    let hash = hash_of(file)?;
    let library = team_library::library(team).ok().filter(|library| library.seq > 0);
    change(|record| {
        let fonts = record.fonts.entry(team.to_owned()).or_default();
        if fonts.carried.contains(&hash) && added_fonts_dir().is_some_and(|dir| file.starts_with(dir)) {
            return Ok(true);
        }
        let ours = hashes(library.as_ref(), fonts);
        // A member's library says what the team's version is; another one is that of the device it came from.
        let another = library.is_some() && !ours.contains(&hash);
        let ours = if another { HashSet::new() } else { ours };
        match judge(file, &hash, &ours, &mut HashMap::new())? {
            Verdict::Kept(families) => {
                if !another {
                    fonts.kept.extend(families);
                }
                return Ok(false);
            }
            Verdict::Here => {}
            Verdict::New => {
                add(file, &hash)?;
                fonts_changed();
            }
        }
        fonts.carried.insert(hash);
        Ok(true)
    })
}

/// The families of the project's text that this device has in another version than the project's team, so it may look a
/// little different here.
pub fn other_version(project: &Project) -> Vec<String> {
    let Some(team) = &project.team else { return Vec::new() };
    other_version_for(&team.id, project)
}

pub(crate) fn other_version_for(team: &str, project: &Project) -> Vec<String> {
    let record = read().inspect_err(|error| log::warn!("{error:#}")).unwrap_or_default();
    let Some(fonts) = record.fonts.get(team) else { return Vec::new() };
    let used: BTreeSet<&str> = crate::fonts::families(project).collect();
    fonts.kept.iter().filter(|family| used.contains(family.as_str())).cloned().collect()
}

/// Whether the font file at `path` is one a team gave this device.
pub fn is_of_team(path: &Path) -> bool {
    let named = path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("team-"));
    named && added_fonts_dir().is_some_and(|dir| path.starts_with(dir))
}

/// Those of `families` this device draws only from files a team gave it, which the person's own videos do not offer.
pub fn only_of_teams(renderer: &TextRenderer, families: &[String]) -> Vec<String> {
    let of_team = |file: &Option<PathBuf>| file.as_deref().is_some_and(is_of_team);
    families.iter().filter(|family| renderer.files_of(family).iter().all(of_team)).cloned().collect()
}

/// The hashes of the files that are the team's.
fn hashes(library: Option<&Library>, fonts: &Fonts) -> HashSet<String> {
    let mut hashes: HashSet<String> = fonts.placed.values().cloned().collect();
    let library = library.filter(|library| library.seq > 0 || !library.pending.is_empty());
    match library {
        Some(library) => {
            let items = library.seen().into_iter().filter(|item| item.kind == Kind::Font);
            hashes.extend(items.filter_map(|item| item.sha256));
        }
        None => hashes.extend(fonts.carried.iter().cloned()),
    }
    hashes
}

enum Verdict {
    New,
    /// The very same file is here.
    Here,
    /// These families are here from elsewhere.
    Kept(Vec<String>),
}

fn judge(file: &Path, hash: &str, ours: &HashSet<String>, read: &mut HashMap<PathBuf, String>) -> Result<Verdict> {
    ensure!(file.metadata()?.len() <= crate::fonts::MAX_FONT, "FONT_INVALID: the font is larger than any Nuzky takes");
    let families: BTreeSet<String> = families_in(fs::read(file)?).into_iter().collect();
    ensure!(!families.is_empty(), "FONT_INVALID: that file isn't a font Nuzky can draw");
    let mut renderer = MEASURE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    renderer.refresh();
    let mut kept = BTreeSet::new();
    for family in families {
        for source in renderer.files_of(&family) {
            let Some(path) = source else {
                kept.insert(family.clone());
                continue;
            };
            if !read.contains_key(&path) {
                read.insert(path.clone(), hash_of(&path).unwrap_or_default());
            }
            if read[&path] == hash {
                return Ok(Verdict::Here);
            } else if !ours.contains(&read[&path]) {
                kept.insert(family.clone());
            }
        }
    }
    Ok(if kept.is_empty() { Verdict::New } else { Verdict::Kept(kept.into_iter().collect()) })
}

fn add(file: &Path, hash: &str) -> Result<()> {
    let data = fs::read(file)?;
    let kind = if data.starts_with(b"OTTO") { "otf" } else { "ttf" };
    let dir = added_fonts_dir().context("Nuzky can't find its data folder to keep fonts in")?;
    crate::sounds::publish(&dir.join(format!("team-{}.{kind}", &hash[..32])), |to| {
        Ok(std::io::Write::write_all(to, &data)?)
    })
}

/// Deletes the team's font with this hash once `newer` families take its place. A family the team no longer has stays
/// for the projects made with it, as does the same file the person added themselves.
fn remove(hash: &str, newer: &[String]) -> Result<bool> {
    let Some(dir) = added_fonts_dir() else { return Ok(false) };
    let mut removed = false;
    for path in ["ttf", "otf"].map(|kind| dir.join(format!("team-{}.{kind}", &hash[..32]))) {
        if path.is_file() && families_in(fs::read(&path)?).iter().all(|family| newer.contains(family)) {
            fs::remove_file(&path)?;
            removed = true;
        }
    }
    Ok(removed)
}

/// Copies the `.cube` file at `file` into `dir` once its LUT reads, and answers its id, by which projects name it.
pub fn store_lut(dir: &Path, file: &Path) -> Result<String, String> {
    let text = color::read_cube_text(file)?;
    color::parse_cube(&text)?;
    let id: String = Sha256::digest(text.as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
    let kept = color::lut_file(dir, &id).expect("a hash is an id");
    if !kept.is_file() {
        fs::create_dir_all(dir).map_err(|e| format!("Couldn't make Nuzky's LUT folder: {e}."))?;
        nuzky_engine::replace::write_whole(&kept, &text)
            .map_err(|e| format!("Couldn't copy the LUT into Nuzky's folder: {e}."))?;
    }
    Ok(id)
}

fn keep_lut(record: &mut Record, file: &Path) -> Result<()> {
    let dir = color::luts_dir().context("Nuzky can't find its data folder to keep LUTs in")?;
    record.luts.insert(store_lut(&dir, file).map_err(anyhow::Error::msg)?);
    Ok(())
}

/// Keeps the LUT at `file`, which came with a project of a team, for its projects: no entry of the person's own list.
pub fn carried_lut(file: &Path) -> Result<()> {
    change(|record| keep_lut(record, file))
}

/// Whether projects of a team use the LUT, so its file stays when the person takes it off their list. One that cannot
/// be known stays too.
pub fn needs_lut(id: &str) -> bool {
    read().map_or(true, |record| record.luts.contains(id))
}
