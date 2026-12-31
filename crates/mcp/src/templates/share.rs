//! Sharing a template with a team: what has to be settled first, what goes along and the file itself. Videos and the
//! sound of songs from YouTube never go; a team's template is checked for both again where it is used.

use std::path::PathBuf;

use nuzky_engine::color;
use nuzky_engine::model::Lut;
use nuzky_engine::text::{MEASURE, faces_in};
use serde_json::json;

use super::*;
use crate::team_library::Kind;

/// What stands for the file name of the video a template is cut like.
const REFERENCE: &str = "a reference video";

/// What sharing a template takes. It goes once `videos`, `stuck` and `unsure` are empty or answered (`ShareChoices`).
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharePlan {
    pub name: String,
    /// Videos in it, which a team does not store: each has to become an empty shot.
    pub videos: Vec<PlannedClip>,
    /// Videos of which it plays only the sound, by name. No empty shot takes their place, so they have to go from the
    /// project the template is made of.
    pub stuck: Vec<String>,
    /// Sounds from a template an older Nuzky saved: the person says whether they are songs from YouTube.
    pub unsure: Vec<ShareSound>,
    /// Songs from YouTube, by name, which go as a link with silence in their place.
    pub songs: Vec<String>,
    /// Sound files that go along, by name, to which the team needs the rights.
    pub sounds: Vec<String>,
    /// Fonts the person installed that go along, to which the team needs the rights, but those the team has.
    pub fonts: Vec<ShareFont>,
    /// Fonts of the system, which do not go; others may lack them.
    pub system_fonts: Vec<String>,
    pub luts: Vec<ShareLut>,
    /// Effects from plugins, which do not go, so it looks different for whoever lacks them.
    pub effects: Vec<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareSound {
    pub asset_id: String,
    pub name: String,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareFont {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub file_name: String,
    #[serde(skip)]
    file: PathBuf,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareLut {
    pub id: String,
    pub name: String,
}

/// What the person decided about what `SharePlan` found.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShareChoices {
    /// Videos to make empty shots, by a clip of each.
    pub empty: Vec<EmptyClip>,
    pub origins: Vec<SoundOrigin>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundOrigin {
    pub asset_id: String,
    /// The link of the video a song is from; none for a sound that is not from YouTube.
    pub youtube: Option<String>,
}

/// What sharing the person's own template `id` takes before anything is chosen, for one no team has yet.
pub fn first_plan(id: &str) -> Result<SharePlan> {
    plan_of(&prepared(id, &ShareChoices::default())?)
}

/// A template with what the person chose, its media copied out.
struct Prepared {
    name: String,
    project: Project,
    /// The YouTube video of each song in it, by the asset's id.
    songs: HashMap<String, String>,
    unsure: Vec<ShareSound>,
}

fn prepared(id: &str, choices: &ShareChoices) -> Result<Prepared> {
    ensure!(!builtin::IDS.contains(&id), "Everybody has the templates made by Nuzky");
    let mut opened = read_file(&file_of(id)?)?;
    unpack(&mut opened)?;
    let Opened { name, mut project, .. } = opened;
    if !choices.empty.is_empty() {
        project = make(&project, &named(&project, &choices.empty))?.0;
    }
    if let Some(template) = &mut project.template {
        let known = std::mem::replace(&mut template.name, REFERENCE.to_owned());
        template.text = without_name(&template.text, &known);
        template.summaries.iter_mut().for_each(|line| *line = line.replace(&known, REFERENCE));
    }
    let (mut songs, mut unsure) = (HashMap::new(), Vec::new());
    for asset in project.assets.iter().filter(|a| a.kind == AssetKind::Audio && a.credit.is_none()) {
        let said = choices.origins.iter().find(|origin| origin.asset_id == asset.id);
        let link = said.and_then(|origin| origin.youtube.as_deref()).map(crate::youtube::video_id).transpose()?;
        if let Some(video) = songs::origin(Path::new(&asset.path)).or(link) {
            songs.insert(asset.id.clone(), video);
        } else if said.is_none() && of_unknown_origin(asset) {
            unsure.push(ShareSound { asset_id: asset.id.clone(), name: asset.name.clone() });
        }
    }
    Ok(Prepared { name, project, songs, unsure })
}

/// `empty` with a name for each shot that has none, which no other shot has.
fn named(project: &Project, empty: &[EmptyClip]) -> Vec<EmptyClip> {
    let mut taken: HashSet<String> = project.assets.iter().filter(|a| a.empty_shot).map(|a| a.name.clone()).collect();
    let mut named = empty.to_vec();
    for clip in named.iter_mut().filter(|clip| clip.name.as_ref().is_none_or(|name| name.trim().is_empty())) {
        let free =
            (1..).map(|n| format!("Shot {n}")).find(|name| !taken.contains(name)).expect("numbers do not run out");
        taken.insert(free.clone());
        clip.name = Some(free);
    }
    named
}

/// The rules of a reference video without its name, which stands in their first two paragraphs. A short name may be a
/// word of the rules themselves, so only one like a file's is looked for further on.
fn without_name(text: &str, name: &str) -> String {
    if name.is_empty() {
        return text.to_owned();
    }
    let head = text.match_indices("\n\n").nth(1).map_or(text.len(), |(at, _)| at);
    let (head, rest) = text.split_at(head);
    let rest = if name.contains('.') { rest.replace(name, REFERENCE) } else { rest.to_owned() };
    head.replace(name, REFERENCE) + &rest
}

/// What sharing the template `id` with `team` takes, once the person chose as `choices` say.
pub fn share_plan(team: &str, id: &str, choices: &ShareChoices) -> Result<SharePlan> {
    let mut plan = plan_of(&prepared(id, choices)?)?;
    let has = |kind: Kind| -> Result<HashSet<String>> {
        Ok(team_library::items(team, Some(kind))?.into_iter().filter_map(|item| item.sha256).collect())
    };
    let (fonts, luts) = (has(Kind::Font)?, has(Kind::Lut)?);
    plan.fonts.retain(|font| team_library::hash_of(&font.file).is_ok_and(|hash| !fonts.contains(&hash)));
    plan.luts.retain(|lut| !luts.iter().any(|hash| hash.starts_with(&lut.id)));
    Ok(plan)
}

fn plan_of(Prepared { name, project, songs, unsure }: &Prepared) -> Result<SharePlan> {
    let is_video = |id: &str| project.asset(id).is_some_and(|a| a.kind == AssetKind::Video);
    let videos: Vec<PlannedClip> = clips(project).into_iter().filter(|clip| is_video(&clip.asset_id)).collect();
    let shown = |asset: &Asset| videos.iter().any(|clip| clip.asset_id == asset.id);
    let stuck = project.assets.iter().filter(|a| a.kind == AssetKind::Video && !shown(a)).map(|a| a.name.clone());
    let sounds = project.assets.iter().filter(|a| a.kind == AssetKind::Audio);
    let (from_youtube, files): (Vec<&Asset>, Vec<&Asset>) = sounds.partition(|a| songs.contains_key(&a.id));
    let families: BTreeSet<&str> = crate::fonts::families(project).collect();
    let (mut fonts, mut system_fonts) = (Vec::new(), Vec::new());
    for family in families {
        let bundled = {
            let mut renderer = MEASURE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            renderer.refresh();
            renderer.files_of(family).contains(&None)
        };
        let installed = crate::fonts::installed();
        let files: Vec<&PathBuf> = installed.iter().filter(|(name, _)| name == family).map(|(_, file)| file).collect();
        if files.is_empty() && !bundled {
            system_fonts.push(family.to_owned());
        }
        for file in files.into_iter().filter(|_| !bundled) {
            let faces = faces_in(std::fs::read(file)?);
            let face = faces.first().context("FONT_INVALID: a font could not be read")?;
            fonts.push(ShareFont {
                family: family.to_owned(),
                weight: face.weight,
                italic: face.italic,
                file_name: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                file: file.clone(),
            });
        }
    }
    Ok(SharePlan {
        name: name.clone(),
        stuck: stuck.collect(),
        unsure: unsure.clone(),
        songs: from_youtube.into_iter().map(|a| a.name.clone()).collect(),
        sounds: files.into_iter().filter(|a| a.credit.is_none()).map(|a| a.name.clone()).collect(),
        fonts,
        system_fonts,
        luts: luts(project),
        effects: nuzky_engine::plugin_effects::from_plugins(project),
        videos,
    })
}

/// The LUTs the project uses and this computer has.
fn luts(project: &Project) -> Vec<ShareLut> {
    let dir = color::luts_dir();
    let mut luts: Vec<ShareLut> = Vec::new();
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        if let ClipContent::Media { lut: Lut::File { id, name, .. }, .. }
        | ClipContent::Adjustment { lut: Lut::File { id, name, .. }, .. } = &clip.content
            && !luts.iter().any(|lut| lut.id == *id)
            && dir.as_ref().and_then(|dir| color::lut_file(dir, id)).is_some_and(|file| file.is_file())
        {
            luts.push(ShareLut { id: id.clone(), name: name.clone() });
        }
    }
    luts
}

/// Writes the template to `to` as a team gets it, and answers what goes with it.
pub fn export_shared(id: &str, choices: &ShareChoices, to: &Path) -> Result<SharePlan> {
    let prepared = prepared(id, choices)?;
    let plan = plan_of(&prepared)?;
    let Prepared { name, mut project, songs, .. } = prepared;
    let listed = |names: Vec<&str>| names.join(", ");
    ensure!(
        plan.videos.is_empty(),
        "TEMPLATE_HAS_VIDEO: a team does not store videos. Make these empty shots: {}",
        listed(plan.videos.iter().map(|clip| clip.name.as_str()).collect())
    );
    ensure!(
        plan.stuck.is_empty(),
        "TEMPLATE_HAS_VIDEO: a team does not store videos, and the template plays the sound of {}. Take it out of the project and save the template again.",
        plan.stuck.join(", ")
    );
    ensure!(
        plan.unsure.is_empty(),
        "SOUND_ORIGIN: say whether these sounds are songs from YouTube: {}",
        listed(plan.unsure.iter().map(|sound| sound.name.as_str()).collect())
    );
    let silences = std::env::temp_dir().join(format!("nuzky-share-{}", new_id()));
    let written = (|| {
        for asset in &mut project.assets {
            let Some(video) = songs.get(&asset.id) else { continue };
            let file = silences.join(&asset.id).join(songs::silent_name(video));
            std::fs::create_dir_all(file.parent().context("a folder")?)?;
            std::fs::write(&file, songs::silence(video, asset.duration_us)?)?;
            *asset = Asset {
                name: std::mem::take(&mut asset.name),
                part: asset.part.take(),
                ..nuzky_engine::media::probe(&file, asset.id.clone())?
            };
        }
        nuzky_session::validate(&project)?;
        check(&project)?;
        crate::sounds::publish(to, |file| write(file, &name, &project))
    })();
    std::fs::remove_dir_all(&silences).ok();
    written.map(|()| plan)
}

/// Shares the template `id` with `team`, with the fonts and LUTs it needs, and answers the id the team's has.
/// `replace` puts it in place of the team's template of that name. It goes to the account with the next exchange.
pub fn share(team: &str, id: &str, choices: &ShareChoices, replace: bool) -> Result<String> {
    let known = team_library::items(team, None)?;
    let file = std::env::temp_dir().join(format!("nuzky-share-{}.{EXTENSION}", new_id()));
    let shared = (|| {
        let plan = export_shared(id, choices, &file)?;
        let same = known.iter().find(|i| i.kind == Kind::Template && i.name.to_lowercase() == plan.name.to_lowercase());
        ensure!(replace || same.is_none(), "TEMPLATE_EXISTS: the team already has a template called “{}”", plan.name);
        let has = |hash: &str| known.iter().any(|item| item.sha256.as_deref() == Some(hash));
        for font in &plan.fonts {
            let kind = font.file.extension().map(|x| x.to_string_lossy().to_lowercase());
            let hash = team_library::add_file(team, &font.file, kind.as_deref(), None)?;
            if !has(&hash) {
                let meta = json!({"fileName": font.file_name, "family": font.family, "weight": font.weight, "italic": font.italic});
                team_library::put(team, None, Kind::Font, &short(&font.file_name), meta, Some(hash))?;
            }
        }
        for lut in &plan.luts {
            let from = color::luts_dir().and_then(|dir| color::lut_file(&dir, &lut.id)).context("the LUT is gone")?;
            let hash = team_library::add_file(team, &from, Some("cube"), None)?;
            if !has(&hash) {
                let meta = json!({"fileName": format!("{}.cube", lut.name.trim_end_matches(".cube")), "lutId": lut.id});
                team_library::put(team, None, Kind::Lut, &short(&lut.name), meta, Some(hash))?;
            }
        }
        let hash = team_library::add_file(team, &file, Some(EXTENSION), None)?;
        let project = read_file(&file)?.project;
        let videos: BTreeSet<String> = songs::missing(&project).into_iter().map(|song| song.video_id).collect();
        let meta = json!({
            "fileName": format!("{}.{EXTENSION}", plan.name),
            "shots": project.empty_shots().len(),
            "durationUs": project.duration_us(),
            "width": project.canvas.width,
            "height": project.canvas.height,
            "songs": videos,
        });
        let item = team_library::put(team, same.map(|i| i.id.as_str()), Kind::Template, &plan.name, meta, Some(hash))?;
        crate::team_looks::place(team)?;
        Ok(format!("{PREFIX}{item}"))
    })();
    std::fs::remove_file(&file).ok();
    shared
}

/// The name of a file as the name of an item.
fn short(name: &str) -> String {
    let short: String = name.trim().chars().take(120).collect();
    if short.is_empty() { "Untitled".into() } else { short }
}

/// Refuses what a team's template never holds: a video, and the sound of a song from YouTube.
pub(super) fn check(project: &Project) -> Result<()> {
    let video = project.assets.iter().find(|asset| asset.kind == AssetKind::Video);
    ensure!(video.is_none(), "TEMPLATE_HAS_VIDEO: this template holds a video, which a team does not share");
    let song = project.assets.iter().filter_map(youtube_song).find(|(_, silent)| !silent);
    ensure!(
        song.is_none(),
        "TEMPLATE_HAS_SONG: this template holds the sound of a song from YouTube, which a team does not share"
    );
    Ok(())
}
