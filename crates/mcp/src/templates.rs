//! Templates: a finished project kept as its format. Its shots become empty places for new footage, and its texts,
//! caption look, animations, transitions, music and layout stay. The rules of a video the project was cut like
//! (`Project::template`, `use_template` with a job) go along, so an agent that fills the shots cuts by them too.
//!
//! A template is one `.nuzkytemplate` file: a zip, stored without compression, of `template.json` and the media the
//! template keeps under `media/`. It carries no footage of the empty shots, nothing said in them and no path of the
//! computer it was made on. A file from elsewhere is read as data only: its media is copied out under names Nuzky
//! chooses, probed as any import is, and its project goes through the same checks as a project file.
//!
//! What only a sound's name says goes along too, as the media lose theirs: music is `media/m<n>`, anything else
//! `media/<n>`, and `songs` names the YouTube video of each song. One shared with a team (`share`) holds silence in
//! place of such songs and no video. A team's template has the id `team:<item>`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, anyhow, bail, ensure};
use nuzky_analysis::Beats;
use nuzky_engine::Project;
use nuzky_engine::edit::{EditCmd, MAIN_TRACK, TemplateTimeline, new_id, stays_in_place};
use nuzky_engine::export::frame_time_us;
use nuzky_engine::model::{
    Asset, AssetKind, Background, Clip, ClipContent, Stabilize, Stem, Track, TrackKind, same_time,
};
use nuzky_engine::speech::{OWN_ID_CHARS, speaks, youtube_song};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::songs::{self, MissingSong};
use crate::team_library::{self, Item};
use crate::team_things::PREFIX;

mod builtin;
mod share;

pub use share::{
    ShareChoices, ShareFont, ShareLut, SharePlan, ShareSound, SoundOrigin, export_shared, first_plan, share, share_plan,
};

pub const EXTENSION: &str = "nuzkytemplate";
/// The newest template file this Nuzky reads.
const FORMAT: u32 = 1;
const JSON: &str = "template.json";
const MAX_JSON: u64 = 32 << 20;
const MAX_MEDIA: u64 = 8 << 30;
const MAX_NAME: usize = 80;
/// A cut of one take: the next clip goes on in the same file at most this much later.
const SAME_TAKE_US: i64 = 10_000_000;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    format: u32,
    saved_by: String,
    name: String,
    project: Value,
    /// None in a file an older Nuzky saved, which does not know which of its sounds are songs from YouTube.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    songs: Option<Vec<FileSong>>,
    /// Sounds that came from such a file, so whether they are songs from YouTube is for the person to say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unsure: Vec<String>,
}

/// A song from YouTube among the media of a template.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileSong {
    media: String,
    /// The video's id.
    id: String,
    /// The file holds silence as long as the song in its place.
    #[serde(default)]
    silent: bool,
}

/// A template as the app, the agents and the CLI list it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateInfo {
    pub id: String,
    pub name: String,
    /// Made by Nuzky, so it cannot be renamed or removed.
    pub built_in: bool,
    /// The team that shares it, by its id.
    pub team: Option<String>,
    /// The empty shots in the order they play.
    pub shots: Vec<TemplateShot>,
    pub duration_us: i64,
    pub width: u32,
    pub height: u32,
    /// The song it plays, by name.
    pub music: Option<String>,
    /// Songs from YouTube it holds only silence in place of, which a computer downloads for a project made from it.
    pub songs: Vec<MissingSong>,
    /// What this computer lacks, one line each, and what happens without it.
    pub missing: Vec<String>,
    /// Why it cannot be used, for a file that does not open.
    pub error: Option<String>,
    pub modified_ms: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateShot {
    pub name: String,
    pub start_us: i64,
    pub duration_us: i64,
}

/// What saving a project as a template would keep, for the user to change before it is saved.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplatePlan {
    pub clips: Vec<PlannedClip>,
    /// What stays, in words: "3 texts", "Dancing".
    pub stays: Vec<String>,
    /// What does not go into the template, in words.
    pub left_out: Vec<String>,
}

/// A video or picture of the project: an empty shot of the template, or part of it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedClip {
    /// The clip, and the pieces of the same take and copies over it that go with it.
    pub clip_ids: Vec<String>,
    pub asset_id: String,
    pub name: String,
    pub start_us: i64,
    pub duration_us: i64,
    /// What belongs there, for a shot that is still empty.
    pub shot_name: Option<String>,
    /// Suggested as an empty shot: footage is, a picture laid over the video, such as a logo, stays.
    pub empty: bool,
}

/// A clip that becomes an empty shot.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmptyClip {
    pub clip_id: String,
    /// What belongs there, such as "You: the hook"; "Shot 1" and so on without one.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub name: Option<String>,
}

pub fn dir() -> PathBuf {
    crate::sounds::data_dir().join("templates")
}

fn path_of(id: &str) -> PathBuf {
    dir().join(format!("{id}.{EXTENSION}"))
}

/// Where a saved template keeps the picture of its card. It shows the video the template was made from, so it never
/// goes into the template's file.
pub fn poster_path(id: &str) -> PathBuf {
    let file = shared(id).ok().flatten().and_then(|(_, item)| item.sha256);
    // A team's is named by the file it shows, so a template the team replaced gets a new one.
    dir().join(format!("{}.png", file.unwrap_or_else(|| id.replace(':', "-"))))
}

/// The picture of a template made by Nuzky.
pub fn built_in_poster(id: &str) -> Option<&'static [u8]> {
    builtin::poster(id)
}

/// Every template: the user's own, newest first, then those made by Nuzky.
pub fn list() -> Vec<TemplateInfo> {
    let mut mine: Vec<TemplateInfo> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|path| {
            let id = path.file_stem()?.to_str()?.to_owned();
            Some(info(&id).unwrap_or_else(|error| TemplateInfo {
                name: id.clone(),
                id,
                error: Some(format!("{error:#}")),
                modified_ms: modified_ms(&path),
                ..TemplateInfo::default()
            }))
        })
        .collect();
    mine.sort_by_key(|t| std::cmp::Reverse(t.modified_ms));
    mine.extend(
        builtin::IDS.iter().filter_map(|id| {
            info(id).inspect_err(|error| log::error!("The template {id} does not open: {error:#}")).ok()
        }),
    );
    mine
}

/// The team and the item behind the id of a team's template; none for the id of any other.
fn shared(id: &str) -> Result<Option<(String, Item)>> {
    let Some(bare) = id.strip_prefix(PREFIX) else { return Ok(None) };
    for team in team_library::teams()? {
        let items = team_library::items(&team.id, Some(team_library::Kind::Template))?;
        if let Some(item) = items.into_iter().find(|item| item.id == bare) {
            return Ok(Some((team.id, item)));
        }
    }
    bail!("UNKNOWN_TEMPLATE: the team no longer has this template")
}

/// The templates the team shares, by name. One whose file is still on its way says so in `error`.
pub fn list_team(team: &str) -> Result<Vec<TemplateInfo>> {
    crate::team_looks::place(team)?;
    let mut items = team_library::items(team, Some(team_library::Kind::Template))?;
    items.sort_by_key(|item| (item.name.to_lowercase(), item.id.clone()));
    let info = |item: &Item| {
        let id = format!("{PREFIX}{}", item.id);
        info(&id).unwrap_or_else(|error| {
            let number = |field: &str| item.meta.get(field).and_then(Value::as_i64).unwrap_or(0);
            TemplateInfo {
                id,
                name: item.name.clone(),
                team: Some(team.to_owned()),
                duration_us: number("durationUs"),
                width: number("width").try_into().unwrap_or(0),
                height: number("height").try_into().unwrap_or(0),
                error: Some(format!("{error:#}")),
                modified_ms: changed_ms(item),
                ..TemplateInfo::default()
            }
        })
    };
    Ok(items.iter().map(info).collect())
}

fn changed_ms(item: &Item) -> u64 {
    item.updated_at.parse::<jiff::Timestamp>().map_or(0, |at| at.as_millisecond().try_into().unwrap_or(0))
}

/// The template named or with the id `which`, the user's own before Nuzky's; case does not matter.
pub fn find(which: &str) -> Result<TemplateInfo> {
    if which.starts_with(PREFIX) {
        return info(which);
    }
    let all = list();
    let asked = which.trim().to_lowercase();
    let found = all.iter().find(|t| t.id == which).or_else(|| all.iter().find(|t| t.name.to_lowercase() == asked));
    let found = found.with_context(|| {
        let names: Vec<&str> = all.iter().map(|t| t.name.as_str()).collect();
        format!("UNKNOWN_TEMPLATE: no template is called {which:?}; there are: {}", names.join(", "))
    })?;
    if let Some(error) = &found.error {
        bail!("{error}");
    }
    Ok(found.clone())
}

pub fn info(id: &str) -> Result<TemplateInfo> {
    let (name, project) = read(id)?;
    let shared = shared(id)?;
    let built_in = builtin::IDS.contains(&id);
    let shots = project.empty_shots();
    let shots = shots
        .iter()
        .map(|clip| TemplateShot {
            name: project.clip_asset(clip).map(|a| a.name.clone()).unwrap_or_default(),
            start_us: clip.start_us,
            duration_us: clip.duration_us,
        })
        .collect();
    Ok(TemplateInfo {
        id: id.to_owned(),
        name: shared.as_ref().map_or(name, |(_, item)| item.name.clone()),
        built_in,
        team: shared.as_ref().map(|(team, _)| team.clone()),
        shots,
        duration_us: project.duration_us(),
        width: project.canvas.width,
        height: project.canvas.height,
        music: music(&project).map(|a| a.name.clone()),
        songs: songs::missing(&project),
        missing: missing_of(id, &project),
        error: None,
        modified_ms: match &shared {
            Some((_, item)) => changed_ms(item),
            None if built_in => 0,
            None => modified_ms(&path_of(id)),
        },
    })
}

fn modified_ms(path: &Path) -> u64 {
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    modified.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

fn music(project: &Project) -> Option<&Asset> {
    let songs = project.tracks.iter().filter(|t| t.kind == TrackKind::Audio && stays_in_place(t));
    songs.flat_map(|t| &t.clips).max_by_key(|c| c.duration_us).and_then(|c| project.clip_asset(c))
}

/// What the look of `project` needs and this computer lacks, one line each.
pub fn missing(project: &Project) -> Vec<String> {
    let mut out: Vec<String> = crate::fonts::missing(crate::fonts::families(project))
        .into_iter()
        .map(|font| format!("The font {font} is not on this computer, so its texts show in Inter."))
        .collect();
    let luts = nuzky_engine::color::missing_luts(project, nuzky_engine::color::luts_dir().as_deref());
    out.extend(luts.into_iter().map(|lut| {
        format!("The LUT {lut} is not on this computer, so clips show without it. Import its .cube file in Filters.")
    }));
    let effects: BTreeSet<String> =
        nuzky_engine::plugin_effects::issues(project).iter().map(|issue| issue.sentence()).collect();
    out.extend(effects);
    let on_computer = songs::setup().tool != songs::SongTool::OnComputer;
    out.extend(songs::missing(project).into_iter().map(|song| {
        let what = if on_computer {
            "Nuzky can download it for the project"
        } else {
            "Choose other music, or open the project in Nuzky on a computer"
        };
        format!("The song “{}” is from YouTube and not here, so silence plays in its place. {what}.", song.title)
    }));
    out
}

/// As `missing`, for a project of the template `id`.
pub fn missing_of(id: &str, project: &Project) -> Vec<String> {
    let team = shared(id).ok().flatten();
    let other = team.map(|(team, _)| other_versions(&team, project)).unwrap_or_default();
    [missing(project), other].concat()
}

/// What looks a little different here than at others of the team, one line each.
fn other_versions(team: &str, project: &Project) -> Vec<String> {
    let kept = crate::team_looks::other_version_for(team, project).into_iter();
    kept.map(|font| {
        format!("This device keeps its own version of the team's font {font}, so texts may look a little different.")
    })
    .collect()
}

// --- Making -------------------------------------------------------------------------------------

/// The project's videos and pictures in the order they play, each with what goes with it.
fn clips(project: &Project) -> Vec<PlannedClip> {
    let mut out: Vec<PlannedClip> = Vec::new();
    for track in project.tracks.iter().filter(|t| t.kind == TrackKind::Video) {
        for (i, clip) in track.clips.iter().enumerate() {
            let Some(asset) = project.clip_asset(clip) else { continue };
            let covered = |c: &Clip| {
                let over = project.tracks.iter().filter(|t| t.kind == TrackKind::Video && t.id != track.id);
                over.flat_map(|t| &t.clips)
                    .any(|o| same_time(o, c) && project.clip_asset(o).is_some_and(|a| a.id == asset.id))
            };
            // A layer or Stack copy of a clip below it takes the same footage.
            let below = out
                .iter_mut()
                .find(|p| p.asset_id == asset.id && (p.start_us, p.duration_us) == (clip.start_us, clip.duration_us));
            if let Some(below) = below {
                below.clip_ids.push(clip.id.clone());
                continue;
            }
            let before = i.checked_sub(1).map(|before| &track.clips[before]);
            let take = before.filter(|b| track.id == MAIN_TRACK && one_take(b, clip) && !covered(b) && !covered(clip));
            if let Some(last) = out.last_mut().filter(|p| take.is_some_and(|b| p.clip_ids.contains(&b.id))) {
                last.clip_ids.push(clip.id.clone());
                last.duration_us += clip.duration_us;
                continue;
            }
            out.push(PlannedClip {
                clip_ids: vec![clip.id.clone()],
                asset_id: asset.id.clone(),
                name: asset.name.clone(),
                start_us: clip.start_us,
                duration_us: clip.duration_us,
                shot_name: asset.empty_shot.then(|| asset.name.clone()),
                empty: track.id == MAIN_TRACK || asset.kind == AssetKind::Video,
            });
        }
    }
    out.sort_by_key(|p| p.start_us);
    out
}

/// Whether `next` goes on with the take of `clip` after a cut, such as a pause taken out: hard, forwards and close.
fn one_take(clip: &Clip, next: &Clip) -> bool {
    let (
        ClipContent::Media { asset_id: a, source_in_us: a_in, speed, reverse: false, .. },
        ClipContent::Media { asset_id: b, source_in_us: b_in, reverse: false, .. },
    ) = (&clip.content, &next.content)
    else {
        return false;
    };
    let gap = *b_in - (*a_in + (clip.duration_us as f64 * f64::from(*speed)) as i64);
    a == b && next.transition_in.is_none() && (-1_000..=SAME_TAKE_US).contains(&gap)
}

fn count(n: usize, one: &str) -> Option<String> {
    (n > 0).then(|| format!("{n} {one}{}", if n == 1 { "" } else { "s" }))
}

/// The clips the plan suggests as empty shots.
fn suggested(clips: &[PlannedClip]) -> Vec<EmptyClip> {
    clips.iter().filter(|c| c.empty).map(|c| EmptyClip { clip_id: c.clip_ids[0].clone(), name: None }).collect()
}

pub fn plan(project: &Project) -> Result<TemplatePlan> {
    let clips = clips(project);
    let empty = suggested(&clips);
    let (template, left_out) = match empty.is_empty() {
        true => (project.clone(), Vec::new()),
        false => make(project, &empty)?,
    };
    let of = |kind: fn(&ClipContent) -> bool| {
        template.tracks.iter().flat_map(|t| &t.clips).filter(|c| kind(&c.content)).count()
    };
    let transitions = template.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.transition_in.is_some()).count();
    let sounds = template.tracks.iter().filter(|t| t.kind == TrackKind::Audio && !stays_in_place(t));
    let moves = template.tracks.iter().flat_map(|t| &t.clips).filter(|c| !c.keyframes.is_empty()).count();
    let song = music(&template).map(|a| format!("the song “{}”", a.name));
    let stays = [
        count(of(|c| matches!(c, ClipContent::Text { .. })), "text"),
        count(of(|c| matches!(c, ClipContent::Graphic { .. } | ClipContent::Shape { .. })), "graphic"),
        count(transitions, "transition"),
        count(moves, "camera move"),
        song,
        count(sounds.map(|t| t.clips.len()).sum(), "sound"),
        template.caption_look.is_some().then(|| "the look of captions".to_owned()),
        template.template.as_ref().map(|t| format!("cutting like {}", t.name)),
    ];
    Ok(TemplatePlan { clips, stays: stays.into_iter().flatten().collect(), left_out })
}

/// Says that only the open timeline of `project` goes in.
pub(crate) fn other_timelines(project: &Project) -> String {
    let others: Vec<String> = project.closed().map(|(t, _)| format!("“{}”", t.name)).collect();
    let what = if others.len() == 1 { "The other timeline" } else { "The other timelines" };
    format!("{what}, {}. This holds “{}”.", others.join(", "), project.open_timeline().1)
}

/// `project` as a template, with the video and picture clips `empty` as its empty shots, and what it leaves out.
pub fn make(project: &Project, empty: &[EmptyClip]) -> Result<(Project, Vec<String>)> {
    let chosen = |shot: &PlannedClip| empty.iter().find(|e| shot.clip_ids.contains(&e.clip_id));
    let shots: Vec<PlannedClip> = clips(project).into_iter().filter(|c| chosen(c).is_some()).collect();
    let known: HashSet<&String> = shots.iter().flat_map(|s| &s.clip_ids).collect();
    let unknown: Vec<&str> = empty.iter().filter(|e| !known.contains(&e.clip_id)).map(|e| e.clip_id.as_str()).collect();
    ensure!(unknown.is_empty(), "UNKNOWN_CLIP: {} is no video or picture of this project", unknown.join(", "));
    ensure!(!shots.is_empty(), "NO_SHOTS: a template needs at least one empty shot, so leave one for new footage");
    let mut out = project.clone();
    out.timelines.clear();
    out.team = None;
    let mut left_out = Vec::new();
    left_out.extend(project.has_timelines().then(|| other_timelines(project)));
    out.caption_look = crate::caption_choices::look_of(project).or(out.caption_look);
    if out.tracks.iter().any(|t| t.is_captions()) {
        left_out.push("The words of the captions. New captions take their look.".to_owned());
        out.tracks.retain(|t| !t.is_captions());
    }
    let footage: HashSet<&str> = shots.iter().map(|s| s.asset_id.as_str()).collect();
    let (mut detached, mut takes, mut heard) = (false, false, Vec::new());
    for track in out.tracks.iter_mut().filter(|t| t.kind == TrackKind::Audio) {
        let muted = track.muted;
        track.clips.retain(|clip| {
            let ClipContent::Media { asset_id, .. } = &clip.content else { return true };
            let take = project
                .asset(asset_id)
                .is_some_and(|a| a.speech.is_some() || nuzky_session::is_voiceover(Path::new(&a.path)));
            let sound = footage.contains(asset_id.as_str());
            (detached, takes) = (detached || sound, takes || take);
            if sound && !muted {
                heard.push(clip.clone());
            }
            !(take || sound)
        });
    }
    left_out.extend(detached.then(|| "Sound detached from the shots.".to_owned()));
    left_out.extend(takes.then(|| "The voiceover.".to_owned()));
    for (n, shot) in shots.iter().enumerate() {
        let footage = project.asset(&shot.asset_id).expect("a planned clip's media");
        let named = chosen(shot).and_then(|e| e.name.as_deref()).map(str::trim).filter(|name| !name.is_empty());
        let name = match named {
            Some(name) => checked_name(name)?,
            None => shot.shot_name.clone().unwrap_or_else(|| format!("Shot {}", n + 1)),
        };
        let place = empty_shot(name, (footage.width, footage.height))?;
        for track in &mut out.tracks {
            let Some(at) = track.clips.iter().position(|c| shot.clip_ids.contains(&c.id)) else { continue };
            // The pieces of one take are one shot, without the zooms that followed what was said.
            let pieces = track.clips.iter().filter(|c| shot.clip_ids.contains(&c.id)).count();
            if pieces > 1 {
                let last = track.clips[at + pieces - 1].clone();
                track.clips.drain(at + 1..at + pieces);
                let first = &mut track.clips[at];
                (first.duration_us, first.anim_out) = (shot.duration_us, last.anim_out);
                first.keyframes.clear();
            }
            let clip = &mut track.clips[at];
            let over_itself = over_same_footage(project, &track.id, shot);
            if let ClipContent::Media {
                asset_id,
                source_in_us,
                speed,
                ramp,
                eye_contact,
                stabilize,
                volume,
                cutout,
                ..
            } = &mut clip.content
            {
                *cutout = Default::default();
                if !over_itself && *volume == 0.0 {
                    *volume = detached_volume(&heard, shot);
                }
                *asset_id = place.id.clone();
                // A freeze frame becomes a shot like the others.
                *speed = if *speed == 0.0 { 1.0 } else { *speed };
                (*source_in_us, *eye_contact, *stabilize) = (0, false, Stabilize::None);
                if footage.kind == AssetKind::Image {
                    *speed = 1.0;
                }
                if pieces > 1 {
                    ramp.clear();
                }
            }
        }
        out.assets.push(place);
    }
    let end = out.duration_us();
    for thumbnail in &mut out.thumbnails {
        thumbnail.image = None;
        thumbnail.time_us = thumbnail.time_us.clamp(0, end - 1);
    }
    out.word_corrections.clear();
    out.reel_candidates.clear();
    out.chapters.clear();
    out.speech_cuts.clear();
    out.script.clear();
    out.imported = None;
    out.tracks.retain(|t| t.id == MAIN_TRACK || !t.clips.is_empty());
    let used = used(&out);
    out.assets.retain(|a| used.contains(&a.id));
    for clip in out.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        if let ClipContent::Graphic { cues, .. } = &mut clip.content {
            for cue in cues.iter_mut().filter(|cue| !used.contains(&cue.asset_id)) {
                (cue.asset_id, cue.source_us) = (String::new(), 0);
            }
        }
    }
    out.version = out.format();
    nuzky_session::validate(&out)?;
    Ok((out, left_out))
}

/// Whether a track under `track_id` shows the footage of `shot` meanwhile, so what is there is a silent copy of it, whole
/// or trimmed, such as the person in front of a title.
fn over_same_footage(project: &Project, track_id: &str, shot: &PlannedClip) -> bool {
    let below = project.tracks.iter().filter(|t| t.kind == TrackKind::Video).take_while(|t| t.id != track_id);
    below.flat_map(|t| &t.clips).any(|c| {
        c.start_us < shot.start_us + shot.duration_us
            && c.end_us() > shot.start_us
            && project.clip_asset(c).is_some_and(|a| a.id == shot.asset_id)
    })
}

/// How loud the sound taken off `shot` played, 0 when none was heard: new footage brings its own sound, which plays as loud.
/// Of a split sound it is the voice's.
fn detached_volume(sounds: &[Clip], shot: &PlannedClip) -> f32 {
    let of_shot = sounds.iter().filter(|c| {
        c.start_us < shot.start_us + shot.duration_us
            && c.end_us() > shot.start_us
            && matches!(&c.content, ClipContent::Media { asset_id, .. } if *asset_id == shot.asset_id)
    });
    of_shot
        .filter_map(|c| match &c.content {
            ClipContent::Media { stem, volume, .. } if *stem != Stem::Background => Some(*volume),
            _ => None,
        })
        .fold(0.0, f32::max)
}

/// The media the project shows or plays.
fn used(project: &Project) -> HashSet<String> {
    let mut used = HashSet::new();
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        match &clip.content {
            ClipContent::Media { asset_id, background, .. } => {
                used.insert(asset_id.clone());
                if let Background::Image { asset_id } = background {
                    used.insert(asset_id.clone());
                }
            }
            ClipContent::Graphic { scene, .. } => used.extend(nuzky_engine::graphics::scene::images(scene)),
            _ => {}
        }
    }
    let covers = project.thumbnails.iter();
    used.extend(covers.flat_map(|t| t.image.iter().chain(t.overlays.iter().map(|o| &o.asset_id))).cloned());
    used
}

/// The file and size of the picture that holds a shot's place: one plain colour in the shape of the footage that was
/// there.
pub fn empty_shot_picture((width, height): (u32, u32)) -> Result<(PathBuf, u32, u32)> {
    let k = (1080.0 / f64::from(width.max(height).max(1))).min(1.0);
    let side = |v: u32| ((f64::from(v) * k).round() as u32).max(2);
    let (width, height) = (side(width), side(height));
    let path = crate::sounds::data_dir().join("empty-shots").join(format!("{width}x{height}.png"));
    if !path.is_file() {
        crate::sounds::publish(&path, |file| {
            let mut encoder = png::Encoder::new(file, width, height);
            encoder.set_color(png::ColorType::Rgb);
            let picture = [0x2a, 0x2a, 0x2e].repeat(width as usize * height as usize);
            encoder.write_header()?.write_image_data(&picture)?;
            Ok(())
        })?;
    }
    Ok((path, width, height))
}

fn empty_shot(name: String, size: (u32, u32)) -> Result<Asset> {
    let (path, width, height) = empty_shot_picture(size)?;
    Ok(Asset {
        id: new_id(),
        name,
        path: path.to_string_lossy().into_owned(),
        kind: AssetKind::Image,
        duration_us: 0,
        width,
        height,
        fps: 0.0,
        has_audio: false,
        rotation: 0,
        mirror: false,
        credit: None,
        part: None,
        empty_shot: true,
        speech: None,
        added_ms: 0,
        created_ms: 0,
    })
}

// --- Keeping ------------------------------------------------------------------------------------

fn checked_name(name: &str) -> Result<String> {
    let name = name.trim();
    ensure!(
        (1..=MAX_NAME).contains(&name.chars().count()) && !name.chars().any(char::is_control),
        "INVALID_NAME: the name of a template or a shot is one line of 1 to {MAX_NAME} characters"
    );
    Ok(name.to_owned())
}

/// The user's own template called `name`, whatever its case.
fn named(name: &str) -> Option<TemplateInfo> {
    let asked = name.trim().to_lowercase();
    list().into_iter().find(|t| !t.built_in && t.name.to_lowercase() == asked)
}

/// Keeps `project` as the template `name` with the clips `empty` as its empty shots, those the plan suggests when none
/// are given. `replace` puts it in place of the user's template of that name.
pub fn save(project: &Project, name: &str, empty: Option<&[EmptyClip]>, replace: bool) -> Result<TemplateInfo> {
    let name = checked_name(name)?;
    let was = named(&name);
    ensure!(replace || was.is_none(), "TEMPLATE_EXISTS: there is already a template called “{name}”");
    let (template, _) = match empty {
        Some(empty) => make(project, empty)?,
        None => make(project, &suggested(&clips(project)))?,
    };
    let id = was.map_or_else(new_id, |t| t.id);
    crate::sounds::publish(&path_of(&id), |file| write(file, &name, &template))?;
    std::fs::remove_file(poster_path(&id)).ok();
    info(&id)
}

fn write(file: &mut std::fs::File, name: &str, template: &Project) -> Result<()> {
    let mut template = template.clone();
    // The project's own name may be a client's, and the file goes to other people.
    template.name = name.to_owned();
    let mut zip = zip::ZipWriter::new(file);
    let options =
        || zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
    let mut n = 0;
    let (mut songs, mut unsure) = (Vec::new(), Vec::new());
    for asset in &mut template.assets {
        if asset.empty_shot {
            asset.path = String::new();
            continue;
        }
        n += 1;
        let from = PathBuf::from(&asset.path);
        let mut media = std::fs::File::open(&from).with_context(|| {
            format!("MEDIA_MISSING: {} is not where it was. Relink it, or make it an empty shot.", asset.name)
        })?;
        let extension = from.extension().and_then(|x| x.to_str()).filter(|x| plain(x)).unwrap_or("bin");
        let sound = asset.kind == AssetKind::Audio;
        let song = youtube_song(asset).map(|(id, silent)| (id.to_owned(), silent));
        let song = match song {
            None if sound && asset.credit.is_none() => songs::origin(&from).map(|id| (id, false)),
            song => song,
        };
        let mark = if sound && (song.is_some() || !speaks(asset)) { "m" } else { "" };
        let asks = song.is_none() && of_unknown_origin(asset);
        asset.path = format!("media/{mark}{n}.{}", extension.to_lowercase());
        unsure.extend(asks.then(|| asset.path.clone()));
        songs.extend(song.map(|(id, silent)| FileSong { media: asset.path.clone(), id, silent }));
        zip.start_file(asset.path.as_str(), options())?;
        std::io::copy(&mut media, &mut zip)?;
    }
    let file = File {
        format: FORMAT,
        saved_by: nuzky_engine::format::NUZKY_VERSION.to_owned(),
        name: name.to_owned(),
        project: serde_json::to_value(&template)?,
        songs: Some(songs),
        unsure,
    };
    zip.start_file(JSON, options())?;
    zip.write_all(&serde_json::to_vec(&file)?)?;
    zip.finish()?;
    Ok(())
}

/// Whether the sound came from a template an older Nuzky saved, which kept neither its name nor where it is from.
fn of_unknown_origin(asset: &Asset) -> bool {
    let path = Path::new(&asset.path);
    let number = path.file_stem().and_then(|stem| stem.to_str()).is_some_and(is_number);
    // Asset paths are canonical, as probe stores them.
    let kept = || dunce::canonicalize(dir().join("media")).is_ok_and(|kept| path.starts_with(kept));
    asset.kind == AssetKind::Audio && asset.credit.is_none() && number && kept()
}

fn plain(text: &str) -> bool {
    (1..=8).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The template's name and project, its media where `timeline` copies it to.
fn read(id: &str) -> Result<(String, Project)> {
    if builtin::IDS.contains(&id) {
        return builtin::template(id);
    }
    let opened = read_file(&file_of(id)?)?;
    Ok((opened.name, opened.project))
}

/// The file of a template that is not Nuzky's.
fn file_of(id: &str) -> Result<PathBuf> {
    let Some((team, item)) = shared(id)? else { return Ok(path_of(id)) };
    let file = team_library::file(&team, item.sha256.as_deref().unwrap_or_default())?;
    file.context("TEAM_FILE_MISSING: it is not downloaded yet. It comes once Nuzky is online.")
}

const BROKEN: &str = "This is not a Nuzky template, or the file is damaged";

type Archive = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

/// A template file as it reads, before its media are copied out.
struct Opened {
    name: String,
    project: Project,
    zip: Archive,
    /// The name in the file of each media, by the asset's id.
    entries: HashMap<String, String>,
}

fn read_file(path: &Path) -> Result<Opened> {
    let file = std::fs::File::open(path).with_context(|| format!("Opening {}", path.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).context(BROKEN)?;
    let mut bytes = Vec::new();
    let mut stamp = Sha256::new();
    {
        let json = zip.by_name(JSON).context(BROKEN)?;
        ensure!(json.size() <= MAX_JSON, "{BROKEN}");
        json.take(MAX_JSON).read_to_end(&mut bytes).context(BROKEN)?;
    }
    let head: Value = serde_json::from_slice(&bytes).context(BROKEN)?;
    let format = head["format"].as_u64().context(BROKEN)?;
    let by = head["savedBy"].as_str().unwrap_or("a newer version").to_owned();
    let newer = || anyhow!("NEWER_FORMAT: this template was saved by Nuzky {by}. Update Nuzky to use it.");
    if format > u64::from(FORMAT) {
        return Err(newer());
    }
    let file: File = serde_json::from_value(head).context(BROKEN)?;
    // Not the name: a template renamed keeps its media where it is.
    let mut unnamed = file.project.clone();
    if let Some(fields) = unnamed.as_object_mut() {
        fields.remove("name");
    }
    stamp.update(serde_json::to_vec(&unnamed)?);
    let opened = nuzky_engine::format::read_value_with(file.project, nuzky_engine::format::MIGRATIONS)?;
    if opened.newer() {
        return Err(newer());
    }
    let mut project = opened.project;
    let mut total = 0;
    for asset in project.assets.iter().filter(|a| !a.empty_shot) {
        let entry = zip.by_name(&asset.path).with_context(|| format!("{BROKEN}: {} is not in it", asset.name))?;
        let name = asset.path.strip_prefix("media/").and_then(|name| name.split_once('.'));
        ensure!(name.is_some_and(|(n, x)| plain(n) && plain(x)), "{BROKEN}");
        total += entry.size();
        stamp.update(entry.crc32().to_le_bytes());
        stamp.update(entry.size().to_le_bytes());
    }
    let known = file.songs.is_some();
    let songs: HashMap<String, FileSong> =
        file.songs.into_iter().flatten().map(|song| (song.media.clone(), song)).collect();
    ensure!(songs.values().all(|song| crate::youtube::valid_id(&song.id)), "{BROKEN}");
    ensure!(total <= MAX_MEDIA, "The media of this template is larger than {} GB", MAX_MEDIA >> 30);
    let hash: String = stamp.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect();
    let folder = dir().join("media").join(hash);
    let file_unsure: HashSet<String> = file.unsure.into_iter().collect();
    let mut entries = HashMap::new();
    for asset in &mut project.assets {
        if asset.empty_shot {
            asset.path = empty_shot(String::new(), (asset.width, asset.height))?.path;
            asset.kind = AssetKind::Image;
            continue;
        }
        let entry = std::mem::take(&mut asset.path);
        let file = entry.trim_start_matches("media/");
        let (stem, kind) = file.split_once('.').context(BROKEN)?;
        let sound = asset.kind == AssetKind::Audio;
        let path = match songs.get(&entry).filter(|_| sound) {
            // In a folder of its own, as two sounds of one video may differ.
            Some(song) if song.silent => folder.join(stem).join(songs::silent_name(&song.id)),
            Some(song) => folder.join(stem).join(format!("youtube-{}.{kind}", song.id)),
            None if sound && known && !is_music(file) && !file_unsure.contains(&entry) => {
                folder.join(format!("sound-{file}"))
            }
            None => folder.join(file),
        };
        asset.path = path.to_string_lossy().into_owned();
        entries.insert(asset.id.clone(), entry);
    }
    // Only what a template is made of: a file made by hand may hold more.
    let project = Project {
        reel_candidates: Vec::new(),
        chapters: Vec::new(),
        speech_cuts: Vec::new(),
        word_corrections: Vec::new(),
        script: String::new(),
        imported: None,
        timelines: Vec::new(),
        team: None,
        ..project
    };
    let mut project = project;
    project.version = project.format();
    nuzky_session::validate(&project).context(BROKEN)?;
    ensure!(!project.empty_shots().is_empty(), "This template has no empty shots");
    Ok(Opened { name: checked_name(&file.name)?, project, zip, entries })
}

/// Whether the media of a template with this name is music.
fn is_music(entry: &str) -> bool {
    let number = entry.strip_prefix('m').and_then(|rest| rest.split('.').next());
    number.is_some_and(is_number)
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// Copies the template's media out of its file, where projects made from it keep reading it, and takes from each what
/// it really is.
fn unpack(Opened { project, zip, entries, .. }: &mut Opened) -> Result<()> {
    for asset in project.assets.iter_mut().filter(|a| !a.empty_shot) {
        let mut to = PathBuf::from(&asset.path);
        let entry = entries.get(&asset.id).context(BROKEN)?;
        if let Some((id, true)) = youtube_song(asset) {
            // Made here, not taken from the file, so it is silence whoever made the template.
            let silence = songs::silence(id, asset.duration_us).context(BROKEN)?;
            if std::fs::read(&to).ok().as_ref() != Some(&silence) {
                crate::sounds::publish(&to, |file| Ok(file.write_all(&silence)?))?;
            }
        } else {
            let music = youtube_song(asset).is_none() && is_music(entry.trim_start_matches("media/"));
            if asset.kind == AssetKind::Audio && music {
                let mut hash = Sha256::new();
                std::io::copy(&mut zip.by_name(entry).context(BROKEN)?, &mut Hashing(&mut hash))?;
                let hash: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
                let kind = to.extension().unwrap_or_default().to_string_lossy().into_owned();
                to.set_file_name(format!("own-{}.{kind}", &hash[..OWN_ID_CHARS]));
            }
            let mut entry = zip.by_name(entry).context(BROKEN)?;
            let size = entry.size();
            if std::fs::metadata(&to).map(|m| m.len()).ok() != Some(size) {
                crate::sounds::publish(&to, |file| {
                    let copied = std::io::copy(&mut (&mut entry).take(size + 1), file)?;
                    ensure!(copied == size, "{BROKEN}");
                    file.rewind()?;
                    Ok(())
                })?;
            }
        }
        let real = nuzky_engine::media::probe(&to, asset.id.clone())
            .with_context(|| format!("{} in this template does not open", asset.name))?;
        ensure!(real.kind == asset.kind, "{BROKEN}: {} is not what the template says", asset.name);
        *asset = Asset {
            name: std::mem::take(&mut asset.name),
            credit: asset.credit.take(),
            part: asset.part.take(),
            ..real
        };
    }
    project.version = project.format();
    nuzky_session::validate(project).context(BROKEN)
}

struct Hashing<'a>(&'a mut Sha256);

impl Write for Hashing<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Adds the template in `file`, which someone else may have made. A name taken gets a number.
pub fn import(file: &Path) -> Result<TemplateInfo> {
    let mut opened = read_file(file)?;
    // Read whole before it joins the others, so a damaged file says so now.
    unpack(&mut opened)?;
    let Opened { name, project, .. } = opened;
    let taken: Vec<String> = list().into_iter().filter(|t| !t.built_in).map(|t| t.name.to_lowercase()).collect();
    let free = (1..)
        .map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") })
        .find(|name| !taken.contains(&name.to_lowercase()))
        .expect("numbers do not run out");
    let id = new_id();
    if free == name {
        crate::sounds::publish(&path_of(&id), |to| Ok(std::io::copy(&mut std::fs::File::open(file)?, to).map(drop)?))?;
    } else {
        crate::sounds::publish(&path_of(&id), |to| write(to, &free, &project))?;
    }
    info(&id)
}

/// Writes the template to `to` for another computer, over a file there, as the user chose the place.
pub fn export(id: &str, to: &Path) -> Result<()> {
    if builtin::IDS.contains(&id) {
        let (name, template) = builtin::template(id)?;
        return crate::sounds::publish(to, |file| write(file, &name, &template));
    }
    let from = file_of(id)?;
    crate::sounds::publish(to, |file| Ok(std::io::copy(&mut std::fs::File::open(&from)?, file).map(drop)?))
}

pub fn rename(id: &str, name: &str) -> Result<TemplateInfo> {
    let name = checked_name(name)?;
    ensure!(!builtin::IDS.contains(&id), "A template made by Nuzky keeps its name");
    ensure!(named(&name).is_none_or(|t| t.id == id), "TEMPLATE_EXISTS: there is already a template called “{name}”");
    let mut opened = read_file(&path_of(id))?;
    unpack(&mut opened)?;
    let Opened { project, zip, .. } = opened;
    drop(zip);
    crate::sounds::publish(&path_of(id), |file| write(file, &name, &project))?;
    info(id)
}

/// The template's files, for the app to move to the Trash. Projects made from it keep their media.
pub fn files(id: &str) -> Result<Vec<PathBuf>> {
    ensure!(!builtin::IDS.contains(&id), "A template made by Nuzky stays");
    let file = path_of(id);
    ensure!(file.is_file(), "UNKNOWN_TEMPLATE: this template is not there any more");
    Ok([file, poster_path(id)].into_iter().filter(|p| p.is_file()).collect())
}

// --- Using --------------------------------------------------------------------------------------

/// The template's name and what it puts in place of a timeline, its media ready to play.
pub fn timeline(id: &str) -> Result<(String, TemplateTimeline)> {
    let (name, project) = ready(id)?;
    Ok((name, timeline_of(project)))
}

/// As `timeline`, with the songs from YouTube it holds only silence for downloaded, when the person agreed to that and
/// this device can. One that does not come stays silence, which `missing` tells.
pub fn timeline_with_songs(
    id: &str,
    cache_dir: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<(String, TemplateTimeline)> {
    let (name, mut project) = ready(id)?;
    download_songs(&mut project, cache_dir, cancelled)?;
    Ok((name, timeline_of(project)))
}

fn ready(id: &str) -> Result<(String, Project)> {
    if builtin::IDS.contains(&id) {
        return builtin::template(id);
    }
    let Some((team, item)) = shared(id)? else { return ready_in(&path_of(id)) };
    let file = file_of(id)?;
    ensure!(
        Some(team_library::hash_of(&file)?) == item.sha256,
        "TEAM_FILE_DAMAGED: this template did not arrive whole"
    );
    let mut opened = read_file(&file)?;
    unpack(&mut opened)?;
    share::check(&opened.project)?;
    crate::team_looks::place(&team)?;
    Ok((item.name, with_songs_here(opened.project)))
}

fn ready_in(file: &Path) -> Result<(String, Project)> {
    let mut opened = read_file(file)?;
    unpack(&mut opened)?;
    Ok((opened.name, with_songs_here(opened.project)))
}

/// Puts the songs from YouTube in place of the silence in `project`, those that come.
pub fn download_songs(project: &mut Project, cache_dir: &Path, cancelled: impl Fn() -> bool) -> Result<()> {
    let ready = songs::setup().ready();
    for song in songs::missing(project).into_iter().filter(|song| song.here || ready) {
        match songs::bring_back(project, &song.asset_id, cache_dir, &cancelled, |_| {}) {
            Ok(edit) => drop(project.apply(edit)?),
            Err(_) if cancelled() => bail!("CANCELLED: the download stopped"),
            Err(error) => log::warn!("The song {} stays silence: {error:#}", song.video_id),
        }
    }
    Ok(())
}

/// The project with the songs this device has already in place of their silence.
fn with_songs_here(mut project: Project) -> Project {
    for song in songs::missing(&project).into_iter().filter(|song| song.here) {
        let edit = songs::bring_back(&project, &song.asset_id, Path::new(""), || false, |_| {});
        if let Err(error) = edit.and_then(|edit| project.apply(edit)) {
            log::warn!("The song {} stays silence: {error:#}", song.video_id);
        }
    }
    project
}

/// As `timeline`, of a template file anywhere.
pub fn timeline_in(file: &Path) -> Result<(String, TemplateTimeline)> {
    let (name, project) = ready_in(file)?;
    Ok((name, timeline_of(project)))
}

fn timeline_of(project: Project) -> TemplateTimeline {
    let Project { canvas, assets, tracks, thumbnails, template, caption_look, unlinked, .. } = project;
    TemplateTimeline { canvas, assets, tracks, thumbnails, template, caption_look, unlinked }
}

/// A new project of the template `timeline` gave, named after it, its shots empty.
pub fn project((name, timeline): (String, TemplateTimeline)) -> Result<Project> {
    let mut project = Project::new(name);
    project.apply(EditCmd::UseTemplate { timeline: Box::new(timeline) })?;
    nuzky_session::validate(&project)?;
    Ok(project)
}

/// The song the cuts of a project go to.
#[derive(Debug, Serialize)]
pub struct Song {
    pub name: String,
    pub bpm: f64,
    pub cuts_moved_to_beat: usize,
}

/// Moves the cuts of `project` to the beat of its song and answers the edits that do. Without music, with several songs
/// or without a steady beat it changes nothing.
pub fn to_beat(
    project: &mut Project,
    cache: &Path,
    cancelled: impl Fn() -> bool,
) -> Result<(Vec<EditCmd>, Option<Song>)> {
    let song = crate::beats::music_clip(project, None).ok().and_then(|(_, clip)| project.clip_asset(clip)).cloned();
    let Some(song) = song else { return Ok((Vec::new(), None)) };
    let beats = nuzky_analysis::beats_cancellable(&song, cache, cancelled)?;
    let edits = on_beat(project, &beats)?;
    for edit in &edits {
        project.apply(edit.clone())?;
    }
    let moved = edits.iter().filter(|e| matches!(e, EditCmd::TrimClip { .. })).count();
    Ok((edits, Some(Song { name: song.name, bpm: beats.bpm, cuts_moved_to_beat: moved })))
}

/// The edits that put the cuts of the main track on the nearest beat of the song, each moved by less than half a beat,
/// so the template's rhythm stays. Clips over the video move with it.
fn on_beat(project: &Project, beats: &Beats) -> Result<Vec<EditCmd>> {
    if beats.confidence < crate::beats::MIN_CONFIDENCE {
        return Ok(Vec::new());
    }
    let (track, song) = crate::beats::music_clip(project, None)?;
    let ClipContent::Media { source_in_us, speed, .. } = &song.content else { return Ok(Vec::new()) };
    if nuzky_engine::retime::is_retimed(song) {
        return Ok(Vec::new());
    }
    let speed = f64::from(*speed);
    let fps = project.canvas.fps.max(1);
    let frame = |t: i64| ((t.max(0) as f64 * f64::from(fps)) / 1e6).round() as u64;
    let times: Vec<i64> = beats
        .beats_us
        .iter()
        .filter(|&&s| s >= *source_in_us)
        .map(|s| song.start_us + ((s - source_in_us) as f64 / speed).round() as i64)
        .filter(|&t| t < song.end_us())
        .map(|t| frame_time_us(frame(t), fps))
        .collect();
    let half = (30e6 / beats.bpm.max(1.0) / speed) as i64;
    let one_frame = project.frame_duration_us().ceil() as i64;
    let mut out = Vec::new();
    let mut now = project.clone();
    if !track.keep_in_place {
        let keep = EditCmd::UpdateTrack {
            track_id: track.id.clone(),
            muted: None,
            hidden: None,
            keep_in_place: Some(true),
            locked: None,
        };
        now.apply(keep.clone())?;
        out.push(keep);
    }
    let kept = out.len();
    let main =
        |p: &Project| p.tracks.iter().find(|t| t.id == MAIN_TRACK).map(|t: &Track| t.clips.clone()).unwrap_or_default();
    for i in 0..main(&now).len().saturating_sub(1) {
        let clip = main(&now)[i].clone();
        let end = clip.end_us();
        let Some(&beat) =
            times.iter().filter(|&&t| t > clip.start_us + 2 * one_frame).min_by_key(|&&t| (t - end).abs())
        else {
            continue;
        };
        if (beat - end).abs() <= one_frame || (beat - end).abs() > half {
            continue;
        }
        let trim = EditCmd::TrimClip {
            clip_id: clip.id.clone(),
            start_us: clip.start_us,
            duration_us: beat - clip.start_us,
            source_in_us: None,
        };
        let mut next = now.clone();
        // A clip the template keeps may have no more footage to reach the beat.
        if next.apply(trim.clone()).is_ok() && main(&next)[i].end_us() == beat {
            now = next;
            out.push(trim);
        }
    }
    if out.len() == kept {
        out.clear();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::new_id;

    fn tone(dir: &Path, name: &str, seconds: usize) -> Asset {
        let path = dir.join(name);
        let samples = 8_000 * seconds as u32;
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + samples).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        for value in [1u16, 1] {
            wav.extend(value.to_le_bytes());
        }
        wav.extend(8_000u32.to_le_bytes());
        wav.extend(8_000u32.to_le_bytes());
        for value in [1u16, 8] {
            wav.extend(value.to_le_bytes());
        }
        wav.extend(b"data");
        wav.extend(samples.to_le_bytes());
        wav.extend((0..samples).map(|i| if i % 20 < 10 { 100u8 } else { 156 }));
        std::fs::write(&path, wav).unwrap();
        nuzky_engine::media::probe(&path, new_id()).unwrap()
    }

    /// Two pieces of one take, then other footage, under a logo, over a song, with the take's own sound detached.
    fn video(dir: &Path) -> Project {
        let footage = |name: &str| Asset {
            kind: AssetKind::Video,
            duration_us: 20_000_000,
            width: 1920,
            height: 1080,
            has_audio: true,
            empty_shot: false,
            speech: None,
            path: dir.join(name).to_string_lossy().into_owned(),
            ..Asset { id: new_id(), name: name.into(), ..empty_shot(String::new(), (1920, 1080)).unwrap() }
        };
        let (talk, sea) = (footage("Holiday with Jana.mp4"), footage("sea.mp4"));
        let logo = Asset {
            id: new_id(),
            name: "logo.png".into(),
            empty_shot: false,
            speech: None,
            ..empty_shot(String::new(), (400, 400)).unwrap()
        };
        let song = Asset { name: "song.wav".into(), ..tone(dir, "youtube-dQw4w9WgXcQ.wav", 8) };
        let clip = |asset: &Asset, start: i64, duration: i64, from: i64| {
            let mut content = nuzky_engine::edit::media(asset, Default::default(), None);
            if let ClipContent::Media { source_in_us, .. } = &mut content {
                *source_in_us = from;
            }
            Clip::new(new_id(), start, duration, content)
        };
        let mut project = Project::new("Novak s.r.o.");
        project.script = "What Jana says".into();
        project.tracks[0].clips = vec![
            clip(&talk, 0, 2_000_000, 1_000_000),
            clip(&talk, 2_000_000, 1_000_000, 3_500_000),
            clip(&sea, 3_000_000, 2_000_000, 0),
        ];
        let loud = |clip: &mut Clip, to: f32| {
            if let ClipContent::Media { volume, .. } = &mut clip.content {
                *volume = to;
            }
        };
        project.tracks[0].clips[..2].iter_mut().for_each(|c| loud(c, 0.0));
        let mut voice = clip(&talk, 0, 2_000_000, 1_000_000);
        loud(&mut voice, 0.8);
        let track = |kind, name: &str, keep_in_place, clips| Track {
            id: new_id(),
            kind,
            name: name.into(),
            muted: false,
            hidden: false,
            keep_in_place,
            locked: false,
            clips,
            translation: None,
        };
        project.tracks.extend([
            track(TrackKind::Video, "Overlay", false, vec![clip(&logo, 0, 5_000_000, 0)]),
            track(TrackKind::Audio, "Audio", false, vec![voice]),
            track(TrackKind::Audio, "Music", true, vec![clip(&song, 0, 5_000_000, 0)]),
        ]);
        project.assets = vec![talk, sea, logo, song];
        project.version = project.format();
        nuzky_session::validate(&project).unwrap();
        project
    }

    #[test]
    fn a_template_file_keeps_the_format_and_nothing_of_the_footage() {
        let dir = std::env::temp_dir().join(format!("nuzky-template-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut original = video(&dir);
        let intro = tone(&dir, "intro.wav", 2);
        let said = Clip::new(new_id(), 0, 2_000_000, nuzky_engine::edit::media(&intro, Default::default(), None));
        original.tracks[2].clips.push(Clip { start_us: 2_000_000, ..said });
        original.assets.push(intro);
        let plan = plan(&original).unwrap();
        assert_eq!(
            plan.clips.iter().map(|c| (c.duration_us, c.empty)).collect::<Vec<_>>(),
            [(3_000_000, true), (5_000_000, false), (2_000_000, true)]
        );
        let mut empty = suggested(&plan.clips);
        empty[1].name = Some("The sea".into());
        let (template, left_out) = make(&original, &empty).unwrap();
        let names: Vec<&str> = template.assets.iter().filter(|a| a.empty_shot).map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Shot 1", "The sea"]);
        assert_eq!(left_out, ["Sound detached from the shots."]);
        let volumes = template.empty_shots().into_iter().map(|c| match &c.content {
            ClipContent::Media { volume, .. } => *volume,
            _ => unreachable!(),
        });
        assert_eq!(volumes.collect::<Vec<_>>(), [0.8, 1.0], "new footage plays its sound where the old was detached");
        let shots: Vec<i64> = template.empty_shots().iter().map(|c| c.duration_us).collect();
        assert_eq!((shots, template.duration_us()), (vec![3_000_000, 2_000_000], 5_000_000), "one take is one shot");

        let file = dir.join("Trip.nuzkytemplate");
        crate::sounds::publish(&file, |to| write(to, "Trip", &template)).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        let holds = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
        assert!(
            holds("logo.png") && !holds("Jana") && !holds("Novak s.r.o.") && !holds(&dir.to_string_lossy()),
            "footage or a path got in"
        );

        // Another computer: the song plays from Nuzky's own folder.
        let (name, timeline) = timeline_in(&file).unwrap();
        let made = project((name, timeline)).unwrap();
        let song = made.assets.iter().find(|a| a.name == "song.wav").unwrap();
        assert!(Path::new(&song.path).is_file() && !song.path.starts_with(&*dir.to_string_lossy()));
        assert_eq!((made.name.as_str(), made.empty_shots().len(), made.format()), ("Trip", 2, 20));
        let of = |project: &Project, name: &str| project.assets.iter().find(|a| a.name == name).unwrap().clone();
        assert!(!speaks(song) && speaks(&of(&made, "intro.wav")), "the lyrics would be captions");
        assert_eq!(youtube_song(song), Some(("dQw4w9WgXcQ", false)));

        // A team gets the link of a song from YouTube, never its sound.
        let id = new_id();
        crate::sounds::publish(&path_of(&id), |to| write(to, "Trip", &template)).unwrap();
        let shared = dir.join("Shared.nuzkytemplate");
        export_shared(&id, &ShareChoices::default(), &shared).unwrap();
        std::fs::remove_file(path_of(&id)).unwrap();
        let bytes = std::fs::read(&shared).unwrap();
        assert_eq!(bytes.windows(8).filter(|w| w == b"WAVEfmt ").count(), 1, "the sound of the song went along");
        let theirs = project(timeline_in(&shared).unwrap()).unwrap();
        let silence = of(&theirs, "song.wav");
        assert_eq!(songs::missing(&theirs).iter().map(|s| s.video_id.as_str()).collect::<Vec<_>>(), ["dQw4w9WgXcQ"]);
        assert_eq!(silence.duration_us, song.duration_us);
        assert!(!speaks(&silence) && speaks(&of(&theirs, "intro.wav")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_over_a_shot_and_a_muted_sound_stay_silent_in_a_template() {
        let dir = std::env::temp_dir().join(format!("nuzky-template-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut original = video(&dir);
        let mut copy = original.tracks[0].clips[2].clone();
        copy.id = new_id();
        for clip in [&mut original.tracks[0].clips[2], &mut copy] {
            let ClipContent::Media { volume, .. } = &mut clip.content else { unreachable!() };
            *volume = 0.0;
        }
        let mut sound = copy.clone();
        sound.id = new_id();
        let ClipContent::Media { volume, .. } = &mut sound.content else { unreachable!() };
        *volume = 0.6;
        let mut trimmed = copy.clone();
        (trimmed.id, trimmed.start_us, trimmed.duration_us) = (new_id(), copy.start_us + 500_000, 1_000_000);
        original.tracks[1].clips = vec![copy];
        original.tracks.insert(2, Track { id: new_id(), clips: vec![trimmed], ..original.tracks[1].clone() });
        original.tracks[3].clips.push(sound);
        let volumes = |project: &Project| -> Vec<f32> {
            let (template, _) = make(project, &suggested(&clips(project))).unwrap();
            let shots = template.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips);
            shots.map(|c| if let ClipContent::Media { volume, .. } = &c.content { *volume } else { -1.0 }).collect()
        };
        assert_eq!(volumes(&original), [0.8, 0.6, 0.0, 0.0]);
        original.tracks[3].muted = true;
        assert_eq!(volumes(&original), [0.0; 4]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file made by hand cannot name media outside itself or pass a playlist off as a song.
    #[test]
    fn a_template_from_elsewhere_reaches_no_other_file() {
        let dir = std::env::temp_dir().join(format!("nuzky-template-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let original = video(&dir);
        let (template, _) = make(&original, &suggested(&clips(&original))).unwrap();
        let forged = |media: &str, path: &str| {
            let file = dir.join(format!("{}.nuzkytemplate", new_id()));
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
            let mut project = template.clone();
            for (n, asset) in project.assets.iter_mut().enumerate() {
                asset.path = if asset.kind == AssetKind::Audio { path.into() } else { format!("media/p{n}.png") };
                if asset.empty_shot {
                    asset.path.clear();
                } else {
                    zip.start_file(asset.path.as_str(), options).unwrap();
                    zip.write_all(media.as_bytes()).unwrap();
                }
            }
            let json = serde_json::json!({"format": 1, "savedBy": "0", "name": "x", "project": project});
            zip.start_file(JSON, options).unwrap();
            zip.write_all(json.to_string().as_bytes()).unwrap();
            zip.finish().unwrap();
            timeline_in(&file).map(drop).unwrap_err().to_string()
        };
        let playlist = "#EXTM3U\n#EXTINF:1,\nhttp://127.0.0.1:9/a.ts\n";
        for path in ["/etc/hosts", "media/../../x.wav", "../song.wav"] {
            assert!(forged(playlist, path).starts_with(BROKEN), "{path}");
        }
        let refused = forged(playlist, "media/9.mp3");
        assert!(refused.contains("does not open"), "{refused}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
