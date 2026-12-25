//! The face and person models and the work that reads them: getting them, finding the person behind clip
//! backgrounds before an export, Reframe, following what the user boxed and the face check.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use nuzky_analysis::models_dir;
use nuzky_engine::model::Project;
use nuzky_mcp::transcript::download_failed;
use nuzky_session::{SessionState, Stamp};
use nuzky_vision::models::{self as vision, Model};
use serde::Serialize;

use crate::jobs::{Open, Report, check_cancelled};

/// The models exporting the open project downloads before it renders: the person model of its clip backgrounds, the
/// face models of its eye contact, the model of its split sound and their size. Neither when ONNX Runtime cannot load, as the export then downloads
/// nothing and fails saying why.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportModels {
    pub background: bool,
    pub eyes: bool,
    /// The model that splits the sound of clips playing the voice or the background alone.
    pub separation: bool,
    /// The model that makes the copies of enhanced clips.
    pub enhance: bool,
    /// The model that follows the objects cut out of clips.
    pub object: bool,
    pub size_mb: u64,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VisionModels {
    /// Download size of what is missing.
    pub size_mb: u64,
    pub downloaded: bool,
    /// Why covers cannot run on this computer at all, so nothing should be downloaded.
    pub unavailable: Option<String>,
}

/// The models of a set: "background" for a clip's background, "person" for a person in a 3D scene, "eyes" for eye
/// contact, "face" for Reframe, following a face and the face check, "frames" for that and judging frames, "mask" for cutting out a cover's person, "object" for cutting an object out of a clip, "separation" for splitting sound, "enhance" for enhancing clips, otherwise every model, which covers need.
pub fn set(set: Option<&str>) -> &'static [Model] {
    match set {
        Some("background") => vision::BACKGROUND,
        Some("person") => vision::PERSON,
        Some("eyes") => vision::EYES,
        Some("face") => vision::REFRAME,
        Some("frames") => vision::FRAMES,
        Some("mask") => vision::MASK,
        Some("object") => vision::OBJECT,
        Some("separation") => vision::SEPARATION,
        Some("enhance") => vision::ENHANCE,
        _ => vision::ALL,
    }
}

/// What a download of a set is called, and the phase it reports.
pub fn set_label(set: Option<&str>) -> (&'static str, &'static str) {
    match set {
        Some("background") => ("Person model", "Downloading the person model"),
        Some("person") => ("Person models", "Downloading the person models"),
        Some("eyes" | "frames") => ("Face models", "Downloading the face models"),
        Some("face") => ("Face model", "Downloading the face model"),
        Some("object") => ("Object model", "Downloading the object model"),
        Some("separation") => ("Voice separation model", "Downloading the voice separation model"),
        Some("enhance") => ("Enhancing model", "Downloading the enhancing model"),
        _ => ("Cover models", "Downloading cover models"),
    }
}

/// The face and subject models covers need, or the person model of a clip's background: whether they can run,
/// are installed and what is left to get.
pub fn vision_models(name: Option<&str>) -> VisionModels {
    let missing = vision::missing(set(name), &models_dir());
    VisionModels {
        size_mb: missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000),
        downloaded: missing.is_empty(),
        unavailable: nuzky_vision::runtime::require().err().map(|e| format!("{e:#}")),
    }
}

/// Downloads the missing models of the set, each checked against its pinned SHA-256; `repair` also downloads again
/// the installed ones whose contents are damaged.
pub fn download(name: Option<&str>, repair: bool, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    let (label, phase) = set_label(name);
    nuzky_mcp::vision_models::download_models(set(name), repair, phase, cancel, |value, phase| {
        report(value, Some(phase))
    })
    .map_err(|error| download_failed(error, &label.to_lowercase()))
}

/// The sets of models that finding the person behind the project's clip backgrounds, measuring the eyes of its clips
/// with eye contact and enhancing clips still need, with what they are called: each set whose work is not done and that is not
/// installed.
fn models_to_get(project: &Project, cache: &Path) -> Vec<(&'static [Model], &'static str)> {
    let dir = models_dir();
    let mattes = !nuzky_engine::matte::missing(cache, project).is_empty();
    let eyes = !nuzky_engine::eyes::missing(cache, project).is_empty();
    let held = nuzky_engine::matte::held_unseen(cache, project);
    [
        (mattes, vision::BACKGROUND, "person model"),
        (held, vision::MASK, "subject model"),
        (!nuzky_engine::object::missing(cache, project).is_empty(), vision::OBJECT, "object model"),
        (eyes, vision::EYES, "face models"),
        (!nuzky_engine::enhance::missing(cache, project).is_empty(), vision::ENHANCE, "enhancing model"),
    ]
    .into_iter()
    .filter(|&(needed, set, _)| needed && !vision::missing(set, &dir).is_empty())
    .map(|(_, set, what)| (set, what))
    .collect()
}

/// Finds the person behind whom the project's clip backgrounds go and measures the eyes of its clips with eye
/// contact and the camera's motion of its stabilized ones and copies its enhanced ones, downloading the models first when
/// they need them, so an export or a cover has them as the preview shows them. A person in a 3D scene does without what they hold
/// when the subject model cannot be had.
pub fn prepare_mattes(project: &Project, cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    if nuzky_engine::matte::prepared(cache, project) && !nuzky_engine::matte::held_unseen(cache, project) {
        return Ok(());
    }
    let mut sets = models_to_get(project, cache);
    // Models that could not run are not worth downloading.
    if !sets.is_empty()
        && let Err(error) = nuzky_vision::runtime::require()
    {
        sets.retain(|(set, _)| *set != vision::MASK);
        if !sets.is_empty() {
            return Err(error);
        }
    }
    for (set, what) in sets {
        let phase = format!("Downloading the {what}");
        let got = nuzky_mcp::vision_models::download_models(set, false, &phase, cancel, |value, phase| {
            report(value, Some(phase))
        });
        match got {
            Err(error) if set == vision::MASK && !cancel.load(Ordering::Relaxed) => {
                log::warn!("Going on without the subject model: {error:#}");
            }
            got => got.map_err(|error| download_failed(error, what))?,
        }
    }
    nuzky_engine::matte::look_again();
    // The copies take far longer than the rest, so they are a phase of their own.
    let rest = nuzky_engine::enhance::off(project);
    let person = !nuzky_engine::matte::missing(cache, project).is_empty()
        || !nuzky_engine::eyes::missing(cache, project).is_empty();
    let object = !nuzky_engine::object::missing(cache, project).is_empty();
    let phase = match (person, object) {
        (_, true) => "Following the object",
        (true, false) => "Finding the person",
        (false, false) => "Measuring the camera's motion",
    };
    nuzky_vision::matte::prepare(&rest, cache, &models_dir(), cancel, &mut |p| report(p, Some(phase)))?;
    nuzky_vision::matte::prepare(project, cache, &models_dir(), cancel, &mut |p| report(p, Some("Enhancing")))
}

/// How enhancing the clips of a project is getting on.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Enhancing {
    /// Files whose copies wait to be made, whether or not a job works on them now.
    pub waiting: Vec<String>,
    /// What enhancing each clip asked for takes and came to, whether or not it is on.
    pub clips: std::collections::HashMap<String, EnhancedClip>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EnhancedClip {
    pub width: u32,
    pub height: u32,
    /// The size of the copy.
    pub to_width: u32,
    pub to_height: u32,
    /// About how long making what is not made yet takes here, in seconds; 0 once all is made.
    pub seconds: f64,
    /// How many times steeper the edges became in what is made of it.
    pub gain: Option<f32>,
    /// Whether that much reads as sharper.
    pub helps: Option<bool>,
    /// Why this clip cannot be enhanced.
    pub unfit: Option<String>,
}

pub fn enhancing(project: &Project, cache: &Path, clip_ids: &[String]) -> Enhancing {
    use nuzky_engine::enhance::{HELPS, enlarged, gain, missing, only, unfit_file};
    let about = |clip: &nuzky_engine::model::Clip| {
        let asset = project.clip_asset(clip)?;
        let unfit = unfit_file(asset).map(str::to_owned);
        let (to_width, to_height) = enlarged((asset.width, asset.height));
        let left = missing(cache, &only(project, std::slice::from_ref(&clip.id)));
        let gain = gain(cache, project, &clip.id);
        Some(EnhancedClip {
            width: asset.width,
            height: asset.height,
            to_width,
            to_height,
            seconds: nuzky_vision::enhance::seconds(cache, &left),
            gain,
            helps: gain.map(|gain| gain >= HELPS),
            unfit,
        })
    };
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| clip_ids.contains(&c.id));
    Enhancing {
        clips: clips.filter_map(|c| Some((c.id.clone(), about(c)?))).collect(),
        waiting: missing(cache, project).into_iter().map(|(asset, _)| asset.path).collect(),
    }
}

/// How following the objects cut out of the clips of a project is getting on.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Following {
    /// Files whose objects are not followed through all their clips show, whether or not a job works on them now.
    pub waiting: Vec<String>,
    /// Those of them the user stopped, or that failed.
    pub stopped: Vec<String>,
    pub clips: std::collections::HashMap<String, FollowedClip>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FollowedClip {
    /// Parts of the timeline, from and to, where the model is not sure of the outline.
    pub unsure: Vec<(i64, i64)>,
    /// Parts where it does not see the object.
    pub gone: Vec<(i64, i64)>,
}

pub fn following(
    project: &Project,
    cache: &Path,
    clip_ids: &[String],
    stopped: &std::collections::HashSet<String>,
) -> Following {
    use nuzky_engine::object::{missing, report};
    let about = |clip: &nuzky_engine::model::Clip| {
        let report = report(cache, project, clip)?;
        Some(FollowedClip { unsure: report.unsure, gone: report.gone })
    };
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| clip_ids.contains(&c.id));
    let waiting: Vec<String> = missing(cache, project).into_iter().map(|(asset, _)| asset.path).collect();
    Following {
        clips: clips.filter_map(|c| Some((c.id.clone(), about(c)?))).collect(),
        stopped: waiting.iter().filter(|path| stopped.contains(*path)).cloned().collect(),
        waiting,
    }
}

/// What a mark selects in a clip's picture, for the brush.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ObjectLook {
    /// The mark in the frame at the playhead. Before the first stroke it is the one saved there, or one that selects
    /// again what following the object gave the frame; without points when there is neither.
    pub mark: nuzky_engine::model::CutoutMark,
    pub width: u32,
    pub height: u32,
    /// Whether the model is sure of the outline.
    pub sure: bool,
}

/// What `mark`, or what the clip has at `t_us` of the timeline without one, selects in the picture there: the look and
/// the outline's alpha over the whole upright picture.
pub fn look_at_object(
    project: &Project,
    cache: &Path,
    clip_id: &str,
    t_us: i64,
    mark: Option<nuzky_engine::model::CutoutMark>,
    cancel: &AtomicBool,
) -> anyhow::Result<(ObjectLook, Vec<u8>)> {
    use nuzky_engine::model::CutoutMark;
    use nuzky_engine::object::{marks_of, shown_at};
    use nuzky_vision::object::{clip_of, followed, look, points_of};
    let (clip, asset) = clip_of(project, clip_id)?;
    anyhow::ensure!(clip.contains(t_us), "INVALID_RANGE: move the playhead over the clip");
    let at_us = shown_at(clip, asset, t_us);
    // Two playheads on one frame of the file mean one mark.
    let near = nuzky_engine::object::near_us(asset);
    let own = marks_of(clip).iter().find(|m| (m.at_us - at_us).abs() <= near);
    let empty = |at_us| {
        let mark = CutoutMark { at_us, add: Vec::new(), remove: Vec::new() };
        (ObjectLook { mark, width: 0, height: 0, sure: true }, Vec::new())
    };
    let mark = match mark.or_else(|| own.cloned()) {
        Some(mark) => mark,
        None => match followed(asset, marks_of(clip), at_us, cache)? {
            Some(there) => {
                let mark = CutoutMark { at_us, add: points_of(&there), remove: Vec::new() };
                let look = ObjectLook { mark, width: there.width, height: there.height, sure: true };
                return Ok((look, there.alpha));
            }
            None => {
                // The first stroke finds the frame read and the model loaded.
                if vision::missing(vision::OBJECT, &models_dir()).is_empty() {
                    nuzky_vision::object::warm(asset, at_us, &models_dir(), cancel)?;
                }
                return Ok(empty(at_us));
            }
        },
    };
    if mark.add.is_empty() {
        let (look, alpha) = empty(mark.at_us);
        return Ok((ObjectLook { mark, ..look }, alpha));
    }
    let there = look(asset, &mark, &models_dir(), cancel)?;
    Ok((ObjectLook { mark, width: there.width, height: there.height, sure: there.sure }, there.alpha))
}

/// One picture of a clip before and after enhancing.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EnhanceLook {
    pub width: u32,
    pub height: u32,
    pub gain: f32,
    pub helps: bool,
}

/// The picture the clip shows at `at_us` of the timeline, before and after, as straight RGBA one after the other.
pub fn look_at_enhanced(
    project: &Project,
    cache: &Path,
    clip_id: &str,
    at_us: i64,
    cancel: &AtomicBool,
) -> anyhow::Result<(EnhanceLook, Vec<u8>)> {
    let made = nuzky_mcp::enhance::look(project, cache, clip_id, at_us, cancel)?;
    let helps = made.gain >= nuzky_engine::enhance::HELPS;
    let look = EnhanceLook { width: made.size.0, height: made.size.1, gain: made.gain, helps };
    Ok((look, [made.before, made.after].concat()))
}

/// How stabilizing the clips of a project is getting on.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Stabilizing {
    /// Files whose camera motion waits to be measured, whether or not a job works on them now.
    pub waiting: Vec<String>,
    /// What came of the clips asked for that are stabilized and measured, by clip.
    pub clips: std::collections::HashMap<String, nuzky_engine::stabilize::Stabilized>,
}

pub fn stabilizing(project: &Project, cache: &Path, clip_ids: &[String]) -> Stabilizing {
    let mut cameras = nuzky_engine::stabilize::Cameras::new(cache.to_owned());
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(|c| clip_ids.contains(&c.id));
    Stabilizing {
        clips: clips.filter_map(|c| Some((c.id.clone(), cameras.result(project, c)?))).collect(),
        waiting: nuzky_engine::stabilize::missing(cache, project).into_iter().map(|(asset, _)| asset.path).collect(),
    }
}

/// What an export of `project` would download first, for the export dialog to say so.
pub fn export_models(project: &Project, cache: &Path) -> ExportModels {
    let mut sets = models_to_get(project, cache);
    if nuzky_engine::stems::available().is_ok()
        && !nuzky_engine::stems::missing(cache, project).is_empty()
        && !vision::missing(vision::SEPARATION, &models_dir()).is_empty()
    {
        sets.push((vision::SEPARATION, "voice separation model"));
    }
    if sets.is_empty() || nuzky_vision::runtime::require().is_err() {
        return ExportModels::default();
    }
    let dir = models_dir();
    let bytes: u64 = sets.iter().flat_map(|(set, _)| vision::missing(set, &dir)).map(|m| m.size).sum();
    ExportModels {
        background: sets.iter().any(|(set, _)| *set == vision::BACKGROUND || *set == vision::MASK),
        eyes: sets.iter().any(|(set, _)| *set == vision::EYES),
        separation: sets.iter().any(|(set, _)| *set == vision::SEPARATION),
        enhance: sets.iter().any(|(set, _)| *set == vision::ENHANCE),
        object: sets.iter().any(|(set, _)| *set == vision::OBJECT),
        size_mb: bytes.div_ceil(1_000_000),
    }
}

/// Gets the face model Reframe, following a face and the face check read, as one job does.
pub fn download_face_model(cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    download(Some("face"), false, cancel, report)
}

/// An edit a job made on the project it was started for.
pub struct Placed<T> {
    pub found: T,
    /// The step to undo, or none when the clips were already placed so.
    pub step: Option<Stamp>,
}

/// How often an edit made meanwhile may make a finished job look at the project again before it gives up.
const TRIES: usize = 5;

/// Applies `commands` worked out from `view` as one undo step. After an edit made meanwhile they still go in while
/// `same` holds for the project as it is now, and are refused with `changed` otherwise.
fn place(
    open: &impl Open,
    view: &SessionState,
    commands: Vec<nuzky_engine::edit::EditCmd>,
    switched: &str,
    changed: &str,
    same: impl Fn(&Project) -> bool,
) -> anyhow::Result<Option<Stamp>> {
    let mut now = view.clone();
    for _ in 0..TRIES {
        let edited =
            open.edit(switched, &mut |host| match host.session.edit(commands.clone(), None, now.unchanged()) {
                Err(error) if error.to_string().starts_with("STALE_REVISION") => Ok(None),
                edited => edited.map(Some),
            })?;
        if let Some(edited) = edited {
            return Ok((edited.stamp.revision != now.stamp.revision).then_some(edited.stamp));
        }
        now = open.state(switched)?;
        if !same(&now.project) {
            break;
        }
    }
    anyhow::bail!("{changed}")
}

/// Whether what Reframe reads of the project is in `now` as it was in `then`: the canvas, the clips it places with
/// their files, and the Stack copies it removes.
fn reframes_the_same(then: &Project, now: &Project, clip_ids: Option<&[String]>) -> bool {
    use nuzky_engine::layout::{stack_copies, targets};
    let (Ok(before), Ok(after)) = (targets(then, clip_ids), targets(now, clip_ids)) else { return false };
    let ids: Vec<String> = before.iter().map(|(clip, _)| clip.id.clone()).collect();
    then.canvas == now.canvas && before == after && stack_copies(then, &ids) == stack_copies(now, &ids)
}

/// Places the clips `clip_ids`, or every clip, to keep the speaker's face in a `width`×`height` canvas, as one undo
/// step on the project of `view`. The face model is there already (`download_face_model`).
pub fn reframe(
    open: &impl Open,
    view: &SessionState,
    (width, height): (u32, u32),
    clip_ids: Option<&[String]>,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Placed<nuzky_vision::reframe::Reframe>> {
    let switched = "Another project was opened, so the reframe result was not applied.";
    let cache = open.read(switched, &mut |host| Ok(host.cache_dir.clone()))?;
    let models = models_dir();
    let mut result =
        nuzky_vision::reframe::reframe(&view.project, &models, (width, height), clip_ids, &cache, cancel, &mut |p| {
            report(p, Some("Following the face"))
        })?;
    check_cancelled(cancel)?;
    let changed = "The clips changed while following the face. Reframe again.";
    let same = |now: &Project| reframes_the_same(&view.project, now, clip_ids);
    let step = place(open, view, std::mem::take(&mut result.commands), switched, changed, same)?;
    Ok(Placed { found: result, step })
}

/// Follows what the user boxed in a video clip's picture at `at_us` (`region` in fractions of the upright picture)
/// and places the clip to keep it in the frame, as one undo step on the project of `view`.
pub fn follow(
    open: &impl Open,
    view: &SessionState,
    clip_id: &str,
    at_us: i64,
    region: [f32; 4],
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Placed<nuzky_vision::follow::Followed>> {
    let switched = "Another project was opened, so the clip was not moved.";
    let cache = open.read(switched, &mut |host| Ok(host.cache_dir.clone()))?;
    let mut followed = nuzky_vision::follow::follow(&view.project, clip_id, at_us, region, &cache, cancel, &mut |p| {
        report(p, Some("Following"))
    })?;
    check_cancelled(cancel)?;
    let changed = "The clip changed while following. Follow it again.";
    let clip_of =
        |project: &Project| nuzky_vision::object::clip_of(project, clip_id).ok().map(|(c, a)| (c.clone(), a.clone()));
    let same = |now: &Project| view.project.canvas == now.canvas && clip_of(&view.project) == clip_of(now);
    let step = place(open, view, std::mem::take(&mut followed.commands), switched, changed, same)?;
    Ok(Placed { found: followed, step })
}

/// The faces covered by something drawn over them in `project`, as the face check reports them. The face model is
/// there already (`download_face_model`).
pub fn face_check(
    project: &Project,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Vec<nuzky_vision::covered::Covered>> {
    let covered = nuzky_vision::covered::covered_faces(project, &models_dir(), cancel, &mut |p| {
        report(p, Some("Looking for faces"))
    })?;
    check_cancelled(cancel)?;
    Ok(covered)
}
