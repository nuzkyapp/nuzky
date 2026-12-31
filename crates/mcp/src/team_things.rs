//! What a team shares, as agents find and use it in a project of the team: its caption styles, sounds, images and
//! templates. Each has the id `team:<item>`, which the tools take where they take a name, a path or a sound's id. A file
//! goes into a project as a copy that stays when the item changes or the account leaves the team
//! (`team_library::keep_for_project`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nuzky_engine::edit::{CaptionPreset, TemplateTimeline, new_id};
use nuzky_engine::model::{Asset, AssetKind, Credit};
use serde_json::{Value, json};

use crate::team_library::{self, Item, Kind, Team, meta_text};
use crate::team_style::Whose;

const PREFIX: &str = "team:";

fn id_of(item: &Item) -> String {
    format!("{PREFIX}{}", item.id)
}

/// Whether `id` names something a team shares.
pub fn names_one(id: &str) -> bool {
    id.starts_with(PREFIX)
}

fn item(whose: &Whose, id: &str, kinds: &[Kind]) -> Result<(Team, Item)> {
    let team = whose.team().context("NOT_IN_TEAM: this video is a personal one, so it takes nothing of a team")?;
    let bare = id.strip_prefix(PREFIX).unwrap_or(id);
    let found = team_library::items(&team.id, None)?.into_iter().find(|item| item.id == bare);
    let found = found.filter(|item| kinds.contains(&item.kind));
    Ok((team.clone(), found.with_context(|| format!("UNKNOWN_ITEM: the team {} shares no {id:?} now", team.name))?))
}

fn items(whose: &Whose, kind: Kind) -> Vec<Item> {
    let Some(team) = whose.team() else { return Vec::new() };
    let read = team_library::items(&team.id, Some(kind));
    let mut items = read.unwrap_or_else(|error| {
        log::warn!("Reading what the team shares failed: {error:#}");
        Vec::new()
    });
    items.sort_by_key(|item| item.name.to_lowercase());
    items
}

fn here(whose: &Whose, item: &Item) -> bool {
    let file = whose.team().zip(item.sha256.as_deref()).map(|(team, sha256)| team_library::file(&team.id, sha256));
    matches!(file, Some(Ok(Some(_))))
}

/// The team's caption styles, each named as the team calls it. One this Nuzky cannot draw is left out.
pub fn caption_styles(whose: &Whose) -> Vec<(String, CaptionPreset)> {
    let styles = items(whose, Kind::CaptionStyle).into_iter().filter_map(|item| {
        let mut style: CaptionPreset = serde_json::from_value(item.meta.get("preset")?.clone()).ok()?;
        crate::caption_styles::validate(&style).ok()?;
        style.name.clone_from(&item.name);
        Some((id_of(&item), style))
    });
    styles.collect()
}

/// The team's sounds of `kind` whose name or credit has `query` in it, as `search_sounds` lists them.
pub fn sounds(whose: &Whose, kind: crate::sounds::Kind, query: &str) -> Vec<Value> {
    let query = query.trim().to_lowercase();
    let music = kind == crate::sounds::Kind::Music;
    let files = items(whose, Kind::Sound).into_iter().filter(|item| (meta_text(item, "role") == "music") == music);
    let songs = items(whose, Kind::YoutubeSong).into_iter().filter(|_| music);
    files
        .chain(songs)
        .filter(|item| {
            let by = [meta_text(item, "artist"), item.meta["credit"]["author"].as_str().unwrap_or_default()];
            item.name.to_lowercase().contains(&query) || by.iter().any(|by| by.to_lowercase().contains(&query))
        })
        .map(|item| {
            let song = item.kind == Kind::YoutubeSong;
            let mut listed = json!({"id": id_of(&item), "title": item.name, "duration_us": item.meta["durationUs"]});
            if song {
                listed["from"] = json!("YouTube");
                listed["artist"] = item.meta["artist"].clone();
            } else if !here(whose, &item) {
                listed["not_here"] = json!(NOT_HERE);
            }
            listed
        })
        .collect()
}

const NOT_HERE: &str = "not downloaded to this device yet; it comes once Nuzky is online";

/// The library's id of a song a team shares as a link, which every device gets from YouTube itself; any other id as it is.
fn as_library(whose: &Whose, id: &str) -> Result<String> {
    if !names_one(id) {
        return Ok(id.to_owned());
    }
    let (_, item) = item(whose, id, &[Kind::Sound, Kind::YoutubeSong])?;
    Ok(match item.kind {
        Kind::YoutubeSong => format!("youtube:{}", meta_text(&item, "videoId")),
        _ => id.to_owned(),
    })
}

/// Whether adding the sound `id` may first need the user's word on the rights to music from YouTube.
pub fn is_from_youtube(whose: &Whose, id: &str) -> bool {
    as_library(whose, id).is_ok_and(|id| id.starts_with("youtube:"))
}

/// As `sounds::asset`, for a sound of the team too.
pub fn sound(whose: &Whose, id: &str, cache: &Path, cancelled: impl Fn() -> bool) -> Result<Asset> {
    let id = as_library(whose, id)?;
    if !names_one(&id) {
        return crate::sounds::asset(&id, cache, cancelled, |_| {});
    }
    let (mut asset, item) = copy(whose, &id, Kind::Sound, AssetKind::Audio)?;
    asset.credit = item.meta.get("credit").and_then(|credit| serde_json::from_value::<Credit>(credit.clone()).ok());
    Ok(asset)
}

/// As `sounds::existing`, for a sound of the team too.
pub fn existing_sound<'a>(whose: &Whose, assets: &'a [Asset], id: &str) -> Option<&'a Asset> {
    let id = as_library(whose, id).ok()?;
    if !names_one(&id) {
        return crate::sounds::existing(assets, &id);
    }
    let (_, item) = item(whose, &id, &[Kind::Sound]).ok()?;
    let name = format!("own-{}", item.sha256?.get(..nuzky_engine::speech::OWN_ID_CHARS)?);
    let held = |asset: &&Asset| {
        let path = Path::new(&asset.path);
        asset.kind == AssetKind::Audio && path.file_stem().is_some_and(|stem| *stem == *name) && path.is_file()
    };
    assets.iter().find(held)
}

/// The team's logos and other pictures.
pub fn images(whose: &Whose) -> Result<Vec<Value>> {
    let team = whose.team().context("NOT_IN_TEAM: this video is a personal one, so there is no team to list")?;
    let images = team_library::items(&team.id, Some(Kind::Image))?;
    let listed = images.iter().map(|item| {
        let mut listed = json!({"id": id_of(item), "name": item.name, "width": item.meta["width"],
            "height": item.meta["height"], "file_name": item.meta["fileName"]});
        if !here(whose, item) {
            listed["not_here"] = json!(NOT_HERE);
        }
        listed
    });
    Ok(listed.collect())
}

/// The picture `id` of the team as media of a project.
pub fn image(whose: &Whose, id: &str) -> Result<Asset> {
    Ok(copy(whose, id, Kind::Image, AssetKind::Image)?.0)
}

fn copy(whose: &Whose, id: &str, kind: Kind, media: AssetKind) -> Result<(Asset, Item)> {
    let (team, item) = item(whose, id, &[kind])?;
    let path = team_library::keep_for_project(&team.id, &item)?;
    let path = dunce::canonicalize(&path).context("TEAM_FILE_MISSING: the copy of the team's file is gone")?;
    let mut asset = nuzky_engine::media::probe(&path, new_id())
        .with_context(|| format!("TEAM_FILE_BROKEN: {} does not open", item.name))?;
    // A colleague's Nuzky checked it before it was shared, but a changed one may not have.
    ensure!(asset.kind == media, "TEAM_FILE_BROKEN: {} is another kind of file than it says", item.name);
    asset.name.clone_from(&item.name);
    Ok((asset, item))
}

/// The team's templates, as `list_templates` lists them.
pub fn templates(whose: &Whose) -> Vec<Value> {
    let listed = items(whose, Kind::Template).into_iter().map(|item| {
        let mut listed = json!({"id": id_of(&item), "name": item.name, "duration_us": item.meta["durationUs"],
            "canvas": [item.meta["width"], item.meta["height"]], "shots": item.meta["shots"]});
        if !here(whose, &item) {
            listed["not_here"] = json!(NOT_HERE);
        }
        listed
    });
    listed.collect()
}

/// The file of the team's template with the id or name `which`, and its name; none when the team has none so called.
pub fn template(whose: &Whose, which: &str) -> Result<Option<(String, PathBuf)>> {
    let Some(team) = whose.team() else {
        ensure!(!names_one(which), "NOT_IN_TEAM: this video is a personal one, so it takes nothing of a team");
        return Ok(None);
    };
    let asked = which.trim().to_lowercase();
    let mut all = items(whose, Kind::Template).into_iter();
    let found =
        all.find(|item| if names_one(which) { id_of(item) == which } else { item.name.to_lowercase() == asked });
    let Some(item) = found else {
        ensure!(!names_one(which), "UNKNOWN_TEMPLATE: the team {} shares no template {which:?} now", team.name);
        return Ok(None);
    };
    let file = team_library::file(&team.id, item.sha256.as_deref().unwrap_or_default())?;
    let file = file.with_context(|| format!("TEAM_FILE_MISSING: the template {} is {NOT_HERE}", item.name))?;
    Ok(Some((item.name, file)))
}

/// The timeline of the template `which`, the team's before the creator's and Nuzky's own, its name and what this device
/// lacks for it.
pub fn template_timeline(whose: &Whose, which: &str) -> Result<(String, TemplateTimeline, Vec<String>)> {
    if let Some((name, file)) = template(whose, which)? {
        let (_, timeline) = crate::templates::timeline_in(&file)?;
        let missing = crate::templates::missing(&crate::templates::project((name.clone(), timeline.clone()))?);
        return Ok((name, timeline, missing));
    }
    let info = crate::templates::find(which)?;
    let (name, timeline) = crate::templates::timeline(&info.id)?;
    Ok((name, timeline, info.missing))
}
