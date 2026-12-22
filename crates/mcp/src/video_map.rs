//! What the video shows and how it is said, as one short text beside the transcript: the shots with their faces, free
//! places and faults, the moments when something comes into the picture, the sentences said loudest, and the files not
//! used yet. The looks come from `nuzky_vision::looks`, taken once per file in the background; this places them on the
//! timeline as it is now, so the map holds after cuts, speed changes and reframing without looking again.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use nuzky_engine::{
    Project,
    model::{Asset, AssetKind, Canvas, Clip, ClipContent, TrackKind},
    render::layer_bounds,
    retime::Retime,
    speech::TimelineWord,
    text::TextRenderer,
};
use nuzky_session::{SessionState, host::Host};
use nuzky_vision::covered::Overlays;
use nuzky_vision::looks::{self, Eyes, GRID, Look, Looks, Said, Teller};
use serde_json::json;

use crate::transcript::{self, Derived};

/// The timeline is looked at this often, further apart when it would take more than `MAX_SAMPLES`.
const SAMPLE_US: i64 = 500_000;
const MAX_SAMPLES: i64 = 1_200;
/// Looks at a file that is not on the timeline, spread over it.
const UNUSED_LOOKS: usize = 16;
/// Moments put in words, the longest views first: each takes seconds of the whole processor.
const TOLD: usize = 8;
const TOLD_EVERY_US: i64 = 20_000_000;
/// The longest map, so it stays a fraction of the transcript it comes with.
const MAX_CHARS: usize = 5_000;
/// Cells across and down the canvas in which free places are searched.
const CELLS: usize = 24;
/// Mean difference of two looks' cells, in colour steps, under which they show the same setup.
const SAME_SETUP: f32 = 15.0;
/// Shots shorter than this, three or more in a row, share one line.
const QUICK_US: i64 = 2_000_000;
/// A cell this far from how it looked before shows something else.
const CHANGED: i16 = 20;
/// Looks before and after a moment that say what changed there.
const AROUND: usize = 4;
/// Changes named, one per this much time at most.
const CHANGE_EVERY_US: i64 = 8_000_000;
const MAX_CHANGES: usize = 24;
/// Titles, graphics and emoji named with their place.
const MAX_THINGS: usize = 16;

type Quad = [[f32; 2]; 4];
/// A line of writing with its left, top, width and height in fractions of the picture.
type Line = (String, [f32; 4]);

/// A media layer of the picture at one moment: its file's look and where on the canvas the file's picture lies.
struct Layer<'a> {
    asset: &'a Asset,
    /// On the main track.
    main: bool,
    source_us: i64,
    look: Option<&'a Look>,
    /// The file's whole picture, and the part a crop leaves, in canvas pixels.
    whole: Quad,
    shown: Quad,
}

struct Sample<'a> {
    t: i64,
    /// Bottom to top.
    layers: Vec<Layer<'a>>,
    /// What is put over the picture, such as captions, titles, graphics and emoji: left, top, width and height in canvas
    /// pixels.
    over: Vec<[f32; 4]>,
}

impl<'a> Sample<'a> {
    /// The layer a viewer takes for the picture: the topmost of those that cover at least half of what the largest does.
    fn picture(&self) -> Option<&Layer<'a>> {
        let largest = self.layers.iter().map(|l| area(&l.shown)).fold(0.0, f32::max);
        self.layers.iter().rev().find(|l| area(&l.shown) >= largest * 0.6)
    }
}

fn area(q: &Quad) -> f32 {
    let (a, b) = ([q[1][0] - q[0][0], q[1][1] - q[0][1]], [q[3][0] - q[0][0], q[3][1] - q[0][1]]);
    (a[0] * b[1] - a[1] * b[0]).abs()
}

/// The point of a parallelogram at fractions of its width and height.
fn at(q: &Quad, u: f32, v: f32) -> [f32; 2] {
    std::array::from_fn(|i| q[0][i] + u * (q[1][i] - q[0][i]) + v * (q[3][i] - q[0][i]))
}

/// Which fractions of its width and height `p` lies at.
fn within(q: &Quad, p: [f32; 2]) -> Option<[f32; 2]> {
    let (a, b) = ([q[1][0] - q[0][0], q[1][1] - q[0][1]], [q[3][0] - q[0][0], q[3][1] - q[0][1]]);
    let d = a[0] * b[1] - a[1] * b[0];
    if d.abs() < 1e-3 {
        return None;
    }
    let (x, y) = (p[0] - q[0][0], p[1] - q[0][1]);
    let (u, v) = ((x * b[1] - y * b[0]) / d, (a[0] * y - a[1] * x) / d);
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then_some([u, v])
}

fn shows_picture(asset: &Asset) -> bool {
    asset.kind != AssetKind::Audio
}

/// The moments of the timeline the map looks at: evenly, and in the middle of every clip of the main track, so a short
/// one is never missed.
fn sample_times(project: &Project, (start, end): (i64, i64)) -> Vec<i64> {
    let every = SAMPLE_US.max((end - start) / MAX_SAMPLES);
    let mut times: Vec<i64> = (0..).map(|i| start + i * every).take_while(|&t| t < end).collect();
    let main = project.tracks.iter().find(|t| t.kind == TrackKind::Video);
    let middles = main.into_iter().flat_map(|t| &t.clips).filter(|c| c.duration_us < 2 * every);
    times.extend(middles.map(|c| c.start_us + c.duration_us / 2).filter(|t| (start..end).contains(t)));
    times.sort_unstable();
    times.dedup();
    times
}

/// The look of the clip's file nearest to what it plays at `t`, inside the part it plays when a look lies there.
fn look_time(clip: &Clip, asset: &Asset, t: i64) -> i64 {
    let ClipContent::Media { source_in_us, speed, .. } = &clip.content else { return 0 };
    if asset.kind == AssetKind::Image {
        return 0;
    }
    let every = looks::every(asset);
    let source = Retime::of(clip).map_or(*source_in_us, |r| r.frame_at(t - clip.start_us));
    let source_end = source_in_us + (clip.duration_us as f64 * f64::from(*speed)) as i64;
    let last = ((asset.duration_us - 1).max(0) / every) * every;
    let nearest = ((source + every / 2) / every * every).clamp(0, last);
    let inside = |t: i64| (*source_in_us..source_end).contains(&t);
    [nearest, nearest - every, nearest + every]
        .into_iter()
        .find(|&t| (0..=last).contains(&t) && inside(t))
        .unwrap_or(nearest)
}

/// Every look the map of the whole project needs: what the timeline shows first, then the files not on it.
pub(crate) fn needed(project: &Project) -> Vec<(Asset, Vec<i64>)> {
    let duration = project.duration_us();
    let mut wanted: Vec<(Asset, BTreeSet<i64>)> = Vec::new();
    let mut add = |asset: &Asset, times: &[i64]| match wanted.iter_mut().find(|(a, _)| a.id == asset.id) {
        Some((_, all)) => all.extend(times),
        None => wanted.push((asset.clone(), times.iter().copied().collect())),
    };
    let on_timeline = project.tracks.iter().filter(|t| t.kind != TrackKind::Audio && !t.hidden).flat_map(|t| &t.clips);
    let samples = if duration > 0 { sample_times(project, (0, duration)) } else { Vec::new() };
    for clip in on_timeline {
        let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
        let Some(asset) = project.asset(asset_id).filter(|a| shows_picture(a) && !unreadable(a)) else { continue };
        let times: Vec<i64> = samples
            .iter()
            .filter(|&&t| clip.start_us <= t && t < clip.end_us())
            .map(|&t| look_time(clip, asset, t))
            .collect();
        add(asset, &times);
    }
    for asset in unused(project).filter(|a| !unreadable(a)) {
        add(asset, &unused_times(asset));
    }
    wanted
        .into_iter()
        .map(|(asset, times)| (asset, times.into_iter().collect::<Vec<_>>()))
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

/// The looks taken before anything else: every fourth, about two seconds apart, and at most about eighty of a file, so
/// faces and free places are known from end to end long before a file is known well.
fn coarse(times: &[i64]) -> Vec<i64> {
    times.iter().copied().step_by(times.len().div_ceil(80).max(4)).collect()
}

/// The user's own videos and pictures that no clip plays.
fn unused(project: &Project) -> impl Iterator<Item = &Asset> {
    let used: BTreeSet<&str> = project
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter_map(|c| match &c.content {
            ClipContent::Media { asset_id, .. } => Some(asset_id.as_str()),
            _ => None,
        })
        .collect();
    project.assets.iter().filter(move |a| shows_picture(a) && a.credit.is_none() && !used.contains(a.id.as_str()))
}

fn unused_times(asset: &Asset) -> Vec<i64> {
    let part = asset.part.map_or((0, asset.duration_us.max(1)), |p| (p.start_us, p.end_us));
    let all = looks::times(asset, part);
    let step = all.len().div_ceil(UNUSED_LOOKS).max(1);
    all.into_iter().step_by(step).collect()
}

/// How long get_transcript waits for looks that are still being taken.
const ANSWER_WITHIN: Duration = Duration::from_secs(20);
/// And this much longer for the first looks and the added pictures, still within the minute MCP clients commonly give a
/// tool.
const FIRST_WITHIN: Duration = Duration::from_secs(25);
const JOB: &str = nuzky_session::jobs::MAP;
static STARTING: Mutex<()> = Mutex::new(());

/// Files whose sound could not be prepared since this program started. Their picture is looked at all the same, and an
/// analysis that needs the sound tries again by itself.
static UNHEARD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Files the scene model failed on since this program started; what is measured on their frames stands.
static UNTOLD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn untold(asset: &Asset) -> bool {
    UNTOLD.lock().is_ok_and(|all| all.contains(&nuzky_engine::media::file_key(&asset.path)))
}

/// Files that could not be looked at since this program started, as they were then, so they are not tried at every read.
static UNREADABLE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn unreadable(asset: &Asset) -> bool {
    UNREADABLE.lock().is_ok_and(|all| all.contains(&nuzky_engine::media::file_key(&asset.path)))
}

fn give_up(asset: &Asset, error: &anyhow::Error) {
    log::warn!("The video map leaves out {}: {error:#}", asset.name);
    if let Ok(mut all) = UNREADABLE.lock() {
        all.insert(nuzky_engine::media::file_key(&asset.path));
    }
}

/// Starts looking at what the map still misses, as a job of this client that ends with its connection. The map is a
/// help: when the job cannot start, the tool that asked for it answers without.
pub(crate) fn start(host: &Arc<Host>, client: &str, project: &Project, state: &SessionState) -> Option<String> {
    // get_state and get_transcript in one step would each start it.
    let _starting = STARTING.lock().ok()?;
    if let Some(running) = host.jobs.running_id(JOB) {
        return Some(running);
    }
    let models = nuzky_analysis::models_dir();
    if ready(project, &host.cache_dir, &models) {
        return None;
    }
    let pictures = picture_keys(project.assets.iter());
    let (project, cache) = (project.clone(), host.cache_dir.clone());
    let job = host.start_job(client, None, JOB, state.stamp.clone(), move |cancel, progress| {
        prepare(&project, &cache, &models, &cancel, &mut |phase, done| progress.set(phase, Some(done)))?;
        Ok(json!({}))
    });
    let id = job.ok()?["job_id"].as_str()?.to_owned();
    if let Ok(mut all) = PICTURES_OF.lock() {
        // Jobs run one at a time in a project, so the older ones have ended.
        if all.len() >= 16 {
            all.clear();
        }
        all.insert(id.clone(), pictures);
    }
    Some(id)
}

/// The pictures of the project each job was started with, by job.
static PICTURES_OF: Mutex<BTreeMap<String, BTreeSet<String>>> = Mutex::new(BTreeMap::new());

fn picture_keys<'a>(pictures: impl Iterator<Item = &'a Asset>) -> BTreeSet<String> {
    pictures.filter(|a| a.kind == AssetKind::Image).map(|a| nuzky_engine::media::file_key(&a.path)).collect()
}

/// Stops a running job that was started before a picture was added which the agent waits for now. What it saw is kept,
/// and the next job goes on from there.
fn make_way(host: &Host, project: &Project) {
    let Some(running) = host.jobs.running_id(JOB) else { return };
    let eyes = Eyes::installed(&nuzky_analysis::models_dir());
    let wanted = picture_keys(unread(project, &host.cache_dir, eyes).into_iter());
    let known = PICTURES_OF.lock().ok().and_then(|all| all.get(&running).cloned()).unwrap_or_default();
    if wanted.is_subset(&known) {
        return;
    }
    host.jobs.cancel_kind(JOB);
    let until = Instant::now() + Duration::from_secs(5);
    while host.jobs.running_id(JOB).is_some() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The map for get_transcript, with what could be looked at within a few seconds.
pub(crate) fn answer(
    host: &Arc<Host>,
    client: &str,
    project: &Project,
    state: &SessionState,
    derived: &Derived,
    range: Option<[i64; 2]>,
    closed: &AtomicBool,
) -> Option<String> {
    let deadline = Instant::now() + ANSWER_WITHIN;
    let running = |job: &String| host.jobs.get(job, false).is_ok_and(|job| job["status"] == "running");
    make_way(host, project);
    let job = start(host, client, project, state);
    let models = nuzky_analysis::models_dir();
    let lacks = || lacks_the_first(project, &host.cache_dir, &models);
    while job.as_ref().is_some_and(running) && !closed.load(Ordering::Acquire) {
        // On a busy computer it takes longer, and without the faces and the pictures' writing an agent places blind.
        let late = Instant::now().saturating_duration_since(deadline);
        if Instant::now() >= deadline && (late > FIRST_WITHIN || !lacks()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(if late.is_zero() { 50 } else { 500 }));
    }
    let working = job.as_ref().is_some_and(running);
    text(project, derived, &host.cache_dir, &models, range.map(|[a, b]| (a, b)), working)
}

/// Looks at what the map still misses, saving as it goes, so work that is stopped goes on from there. A file that
/// cannot be looked at is left out and the others go on.
pub(crate) fn prepare(
    project: &Project,
    cache: &Path,
    models: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(&'static str, f32),
) -> Result<()> {
    // First, as it takes a moment and the analyses of the speech, which an agent asks for next, would each send it to
    // wait for a job.
    for asset in unheard(project, cache) {
        progress("preparing_audio", 0.0);
        let result = nuzky_engine::audio::ensure_pcm(cache, asset, |_| nuzky_session::jobs::check_cancel(cancel));
        nuzky_session::jobs::check_cancel(cancel)?;
        if let Err(error) = result {
            log::warn!("The video map does not hear {}: {error:#}", asset.name);
            if let Ok(mut all) = UNHEARD.lock() {
                all.insert(nuzky_engine::media::file_key(&asset.path));
            }
        }
    }
    let eyes = Eyes::installed(models);
    let needed = needed(project);
    let total: usize = needed.iter().map(|(_, times)| times.len()).sum();
    let mut done = 0;
    let mut look = |asset: &Asset, times: &[i64], progress: &mut dyn FnMut(&'static str, f32)| -> Result<()> {
        let missing = looks::missing(&looks::read(cache, asset), times, eyes);
        let (before, part) = (done as f32 / total.max(1) as f32, missing.len() as f32 / total.max(1) as f32);
        let result =
            looks::look(asset, &missing, cache, models, eyes, cancel, &mut |p| progress("looking", before + p * part));
        nuzky_session::jobs::check_cancel(cancel)?;
        if let Err(error) = result {
            give_up(asset, &error);
        }
        done += missing.len();
        Ok(())
    };
    // Where the faces and free places are decides where anything goes, so that is first; then the writing of added
    // pictures, which an agent places early; then the other looks, and what the views show in words last.
    for (asset, times) in &needed {
        look(asset, &coarse(times), progress)?;
    }
    let mut teller = Teller::new();
    for asset in unread(project, cache, eyes) {
        if !Eyes::installed(models).words {
            break;
        }
        progress("reading_pictures", 0.0);
        look(asset, &[0], progress)?;
        if !unreadable(asset) {
            tell(&mut teller, asset, 0, cache, models, cancel)?;
        }
    }
    // The scene model's memory is not held while the videos are looked at.
    drop(teller);
    for (asset, times) in needed.iter().filter(|(asset, _)| !unreadable(asset)) {
        look(asset, times, progress)?;
    }
    if eyes.words {
        let mut teller = Teller::new();
        let wanted = to_describe(project, cache);
        for (i, (id, t)) in wanted.iter().enumerate() {
            progress("describing", i as f32 / wanted.len() as f32);
            // A phone that runs short of memory meanwhile lets go of the scene model.
            if !Eyes::installed(models).words {
                break;
            }
            let Some(asset) = project.asset(id).filter(|a| !untold(a)) else { continue };
            tell(&mut teller, asset, *t, cache, models, cancel)?;
        }
    }
    Ok(())
}

/// Puts one moment in words; a file the scene model fails on is not tried again.
fn tell(teller: &mut Teller, asset: &Asset, t: i64, cache: &Path, models: &Path, cancel: &AtomicBool) -> Result<()> {
    let result = teller.tell(asset, t, cache, models, cancel);
    nuzky_session::jobs::check_cancel(cancel)?;
    if let Err(error) = result {
        log::warn!("The video map does not say what {} shows: {error:#}", asset.name);
        if let Ok(mut all) = UNTOLD.lock() {
            all.insert(nuzky_engine::media::file_key(&asset.path));
        }
    }
    Ok(())
}

/// Whether the faces and free places of the timeline or the writing of the first added pictures are still not known.
fn lacks_the_first(project: &Project, cache: &Path, models: &Path) -> bool {
    let eyes = Eyes::installed(models);
    let waiting: BTreeSet<&str> = unused(project).map(|a| a.id.as_str()).collect();
    needed(project)
        .iter()
        .filter(|(asset, _)| !waiting.contains(asset.id.as_str()))
        .any(|(asset, times)| !looks::missing(&looks::read(cache, asset), &coarse(times), eyes).is_empty())
        || !unread(project, cache, eyes).is_empty()
}

/// Pictures read before a video is looked at closely, so a folder of photos does not hold it up.
const PICTURES_FIRST: usize = 6;

/// The first pictures whose writing is not read yet, those not on the timeline before the others.
fn unread<'a>(project: &'a Project, cache: &Path, eyes: Eyes) -> Vec<&'a Asset> {
    if !eyes.words {
        return Vec::new();
    }
    let waiting: BTreeSet<&str> = unused(project).map(|a| a.id.as_str()).collect();
    let mut pictures: Vec<&Asset> =
        project.assets.iter().filter(|a| a.kind == AssetKind::Image && a.credit.is_none()).collect();
    pictures.sort_by_key(|a| !waiting.contains(a.id.as_str()));
    pictures.truncate(PICTURES_FIRST);
    pictures.retain(|a| !unreadable(a) && !untold(a) && !looks::read(cache, a).said.contains_key(&0));
    pictures
}

/// The files heard on the timeline whose sound is not prepared.
fn unheard<'a>(project: &'a Project, cache: &Path) -> Vec<&'a Asset> {
    let heard = transcript::heard_assets(project);
    project
        .assets
        .iter()
        .filter(|a| heard.contains(&a.id) && nuzky_engine::audio::has_audio(a))
        .filter(|a| !UNHEARD.lock().is_ok_and(|all| all.contains(&nuzky_engine::media::file_key(&a.path))))
        .filter(|a| !nuzky_engine::audio::pcm_path(cache, a).exists())
        .collect()
}

/// Whether the map has all it can get with the models installed now.
pub(crate) fn ready(project: &Project, cache: &Path, models: &Path) -> bool {
    let eyes = Eyes::installed(models);
    unheard(project, cache).is_empty()
        && needed(project)
            .iter()
            .all(|(asset, times)| looks::missing(&looks::read(cache, asset), times, eyes).is_empty())
        && (!eyes.words || to_describe(project, cache).is_empty())
}

/// The moments the scene model should put in words, the most telling first: one of each setup, one of each unused file
/// and the ones when something changes. Of quick shots it sees a few.
fn to_describe(project: &Project, cache: &Path) -> Vec<(String, i64)> {
    let known = Known::read(project, cache);
    let mut wanted: Vec<(String, i64)> = Vec::new();
    let mut want = |asset: &str, t: i64| {
        let same = |(other, at): &(String, i64)| {
            other == asset
                && (*at == t
                    || known.look(asset, t).zip(known.look(asset, *at)).is_some_and(|(a, b)| looks_the_same(a, b)))
        };
        if project.asset(asset).is_some_and(|a| !unreadable(a) && !untold(a)) && !wanted.iter().any(same) {
            wanted.push((asset.to_owned(), t));
        }
    };
    let duration = project.duration_us();
    if duration > 0 {
        let samples = samples(project, &known, (0, duration));
        let shots = Shots::find(project, &samples);
        let mut rows = rows(&shots.spans(&samples, &[], (0, duration)));
        rows.sort_by_key(|row| std::cmp::Reverse(row.spans.iter().map(|(a, b)| b - a).sum::<i64>()));
        for setup in rows.iter().flat_map(Row::shown) {
            if let Some((asset, t)) = &shots.setups[setup].shown_at {
                want(asset, *t);
            }
        }
        for change in &shots.changes {
            want(&change.asset, change.source_us);
        }
    }
    wanted.truncate(TOLD + (duration / TOLD_EVERY_US) as usize);
    for asset in unused(project) {
        if let Some(t) = middle(&known, asset) {
            wanted.push((asset.id.clone(), t));
        }
    }
    wanted.retain(|(asset, t)| known.said(asset, *t).is_none());
    wanted.retain(|(asset, _)| project.asset(asset).is_some_and(|a| !unreadable(a) && !untold(a)));
    wanted
}

/// The crispest look near the middle of a file.
fn middle(known: &Known, asset: &Asset) -> Option<i64> {
    let times = unused_times(asset);
    let from = times.len() / 3;
    let to = (times.len() * 2 / 3).max(from + 1).min(times.len());
    times[from..to]
        .iter()
        .filter_map(|&t| Some((t, known.look(&asset.id, t)?.sharp)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t)
}

struct Known(HashMap<String, Looks>);

impl Known {
    fn read(project: &Project, cache: &Path) -> Self {
        Self(
            project.assets.iter().filter(|a| shows_picture(a)).map(|a| (a.id.clone(), looks::read(cache, a))).collect(),
        )
    }

    fn look(&self, asset: &str, t: i64) -> Option<&Look> {
        self.0.get(asset)?.looks.get(&t)
    }

    /// What was said of the file at `t`, or of a moment of it that looks the same.
    fn said(&self, asset: &str, t: i64) -> Option<&Said> {
        let of = self.0.get(asset)?;
        of.said.get(&t).or_else(|| {
            let look = of.looks.get(&t)?;
            let same = of.said.iter().filter_map(|(at, said)| Some((of.looks.get(at)?, said)));
            same.filter(|(other, _)| looks_the_same(look, other))
                .min_by(|a, b| recoloured(&look.tints, &a.0.tints).total_cmp(&recoloured(&look.tints, &b.0.tints)))
                .map(|(_, said)| said)
        })
    }

    /// What was said about the picture of `layer` nearest to its time in its view: `told` are the moments of that view put in words.
    fn written(&self, layer: &Layer, told: &[(String, i64)]) -> Option<&Said> {
        told.iter()
            .filter(|(asset, _)| *asset == layer.asset.id)
            .filter_map(|(asset, t)| Some((t.abs_diff(layer.source_us), self.said(asset, *t)?)))
            .min_by_key(|(far, _)| *far)
            .map(|(_, said)| said)
    }
}

fn samples<'a>(project: &'a Project, known: &'a Known, range: (i64, i64)) -> Vec<Sample<'a>> {
    let clips: HashMap<&str, &Clip> =
        project.tracks.iter().flat_map(|t| &t.clips).map(|c| (c.id.as_str(), c)).collect();
    let main = project.tracks.iter().find(|t| t.kind == TrackKind::Video);
    let on_main: BTreeSet<&str> = main.into_iter().flat_map(|t| &t.clips).map(|c| c.id.as_str()).collect();
    let mut text = TextRenderer::new();
    let overlays = Overlays::of(project, &mut text);
    sample_times(project, range)
        .into_iter()
        .map(|t| {
            let mut layers = Vec::new();
            let bounds = layer_bounds(project, t, &mut text);
            let over = overlays.at(t, &bounds).into_iter().flat_map(|o| o.rects).collect();
            for (id, shown, whole) in bounds {
                let Some(clip) = clips.get(id.as_str()) else { continue };
                let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
                let Some(asset) = project.asset(asset_id) else { continue };
                let source_us = look_time(clip, asset, t);
                let look = known.look(asset_id, source_us);
                let main = on_main.contains(id.as_str());
                layers.push(Layer { asset, main, source_us, look, whole, shown });
            }
            Sample { t, layers, over }
        })
        .collect()
}

/// One way the picture looks: a camera's framing of a scene, which a cut video comes back to.
struct Setup {
    first: Vec<u8>,
    last: Vec<u8>,
    /// Where the picture lies on the canvas.
    place: Quad,
    samples: Vec<usize>,
    /// The file and time of the look that shows it best.
    shown_at: Option<(String, i64)>,
}

/// Something that comes into a setup, leaves it or changes in it, and stays so for a while.
struct Change {
    sample: usize,
    setup: usize,
    /// Its middle on the canvas in per cent, none when most of the picture changes.
    place: Option<[i64; 2]>,
    asset: String,
    source_us: i64,
    strength: usize,
}

struct Shots {
    setups: Vec<Setup>,
    /// The setup of each sample, none when nothing is known of its picture.
    of: Vec<Option<usize>>,
    changes: Vec<Change>,
}

fn difference(a: &[u8], b: &[u8]) -> f32 {
    a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / a.len().max(1) as f32
}

/// Share of the picture whose colours are others.
fn recoloured(a: &[u16], b: &[u16]) -> f32 {
    a.iter().zip(b).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / 2000.0
}

fn median<T: Copy>(values: &mut [T], order: impl Fn(&T, &T) -> std::cmp::Ordering) -> Option<T> {
    values.sort_by(order);
    values.get(values.len().saturating_sub(1) / 2).copied()
}

/// Whether two pictures lie at about the same place of a canvas `width` pixels wide and are about as large.
fn framed_alike(width: f32, a: &Quad, b: &Quad) -> bool {
    let (from, to) = (at(a, 0.5, 0.5), at(b, 0.5, 0.5));
    let size = (area(b) / area(a).max(1.0)).sqrt();
    (0.8..1.25).contains(&size) && (from[0] - to[0]).hypot(from[1] - to[1]) < width * 0.15
}

/// Whether one description does for both looks: a person who talks on in one framing changes the colours of the picture
/// by up to a twentieth or so, a graphic that comes over it by more.
fn looks_the_same(a: &Look, b: &Look) -> bool {
    recoloured(&a.tints, &b.tints) < 0.06 && difference(&a.cells, &b.cells) < 25.0
}

/// Whether another shot starts between looks `a` and `b`, half a second apart, the first after one that drifted by
/// `before`. Moving a camera changes the cells but hardly the colours, and a held picture changes neither unless it is
/// cut.
fn cut_between(before: u8, a: &Look, b: &Look) -> bool {
    let (cells, colours) = (difference(&a.cells, &b.cells), recoloured(&a.tints, &b.tints));
    // A look just before the cut measures its drift across it, so one after a calm look counts as calm.
    let calm = b.drift <= CALM && a.drift.min(before) <= CALM;
    colours >= 0.4 || (colours >= 0.2 && cells >= 45.0) || (cells >= 25.0 && calm)
}

/// The most a picture drifts that a hand or a tripod holds still.
const CALM: u8 = 8;

impl Shots {
    fn find(project: &Project, samples: &[Sample]) -> Self {
        let width = project.canvas.width.max(1) as f32;
        let mut setups: Vec<Setup> = Vec::new();
        let mut of = Vec::with_capacity(samples.len());
        let mut last: Option<(usize, &Layer, &Look)> = None;
        let mut drifted = u8::MAX;
        for (i, sample) in samples.iter().enumerate() {
            let Some((layer, look)) = sample.picture().and_then(|l| Some((l, l.look?))) else {
                // Not seen yet, a moment of the same clip belongs to the view before it until it is; another file's
                // faces and free places are never its own.
                last = last.filter(|(_, before, _)| {
                    sample
                        .picture()
                        .is_some_and(|l| l.asset.id == before.asset.id && framed_alike(width, &before.whole, &l.whole))
                });
                of.push(last.map(|(setup, ..)| setup));
                continue;
            };
            let framed = |place: &Quad| framed_alike(width, place, &layer.whole);
            let goes_on = last.filter(|&(_, before, seen)| {
                let near = layer.source_us.abs_diff(before.source_us) <= 4 * looks::EVERY_US as u64;
                before.asset.id == layer.asset.id && near && framed(&before.whole) && !cut_between(drifted, seen, look)
            });
            let back = || {
                let like = |s: &Setup| difference(&s.first, &look.cells).min(difference(&s.last, &look.cells));
                (0..setups.len())
                    .filter(|&s| framed(&setups[s].place))
                    .map(|s| (s, like(&setups[s])))
                    .filter(|&(_, d)| d < SAME_SETUP)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(s, _)| s)
            };
            let setup = goes_on.map(|(s, ..)| s).or_else(back).unwrap_or_else(|| {
                setups.push(Setup {
                    first: look.cells.clone(),
                    last: Vec::new(),
                    place: layer.whole,
                    samples: Vec::new(),
                    shown_at: None,
                });
                setups.len() - 1
            });
            setups[setup].last.clone_from(&look.cells);
            setups[setup].samples.push(i);
            of.push(Some(setup));
            drifted = last.map_or(u8::MAX, |(_, _, seen)| seen.drift);
            last = Some((setup, layer, look));
        }
        let mut changes = Vec::new();
        for (s, setup) in setups.iter_mut().enumerate() {
            let looks: Vec<(usize, &Layer, &Look)> = setup
                .samples
                .iter()
                .filter_map(|&i| samples[i].picture().and_then(|l| Some((i, l, l.look?))))
                .collect();
            let begin = &looks[..looks.len().min(2 * AROUND)];
            setup.shown_at = steadiest(begin).map(|(_, layer, _)| (layer.asset.id.clone(), layer.source_us));
            changes.extend(changes_in(project, s, &looks));
        }
        let length = samples.last().map_or(0, |s| s.t) - samples.first().map_or(0, |s| s.t);
        changes.sort_by_key(|c| std::cmp::Reverse(c.strength));
        changes.truncate(((length / CHANGE_EVERY_US) as usize + 1).min(MAX_CHANGES));
        changes.sort_by_key(|c| c.sample);
        Self { setups, of, changes }
    }

    /// Runs of samples of one setup, in time order.
    fn spans(&self, samples: &[Sample], clips: &[(i64, i64)], range: (i64, i64)) -> Vec<(i64, i64, Option<usize>)> {
        let mut out: Vec<(i64, i64, Option<usize>)> = Vec::new();
        for (i, setup) in self.of.iter().enumerate() {
            if out.last().is_some_and(|(_, _, s)| s == setup) {
                continue;
            }
            // A cut between the two looks is where the picture changed.
            let start = match i {
                0 => range.0,
                _ => {
                    let (a, b) = (samples[i - 1].t, samples[i].t);
                    clips.iter().map(|c| c.0).find(|c| a < *c && *c <= b).unwrap_or((a + b) / 2)
                }
            };
            if let Some(last) = out.last_mut() {
                last.1 = start;
            }
            out.push((start, range.1, *setup));
        }
        out
    }
}

/// The look a still would be taken from: the crispest of the calmer half.
fn steadiest<'a, 'b>(looks: &[(usize, &'b Layer<'a>, &'b Look)]) -> Option<(usize, &'b Layer<'a>, &'b Look)> {
    let mut all = looks.to_vec();
    all.sort_by_key(|(_, _, look)| look.drift);
    all.truncate(all.len().div_ceil(2));
    all.into_iter().max_by(|a, b| a.2.sharp.total_cmp(&b.2.sharp))
}

/// Where a setup looks otherwise from then on: something put down, picked up or shown over it. What was still before and
/// is still after says so best, as people and cameras are never quite still.
fn changes_in(project: &Project, setup: usize, looks: &[(usize, &Layer, &Look)]) -> Vec<Change> {
    let usual = |part: &[(usize, &Layer, &Look)], k: usize| -> (i16, i16) {
        let mut all: Vec<i16> = part.iter().map(|(_, _, look)| i16::from(look.cells[k])).collect();
        let middle = median(&mut all, i16::cmp).unwrap_or(0);
        let mut off: Vec<i16> = all.iter().map(|v| (v - middle).abs()).collect();
        (middle, median(&mut off, i16::cmp).unwrap_or(0))
    };
    let person = |part: &[(usize, &Layer, &Look)], c: usize| {
        part.iter().filter(|(_, _, look)| look.person_at(c % GRID, c / GRID)).count() * 2 > part.len()
    };
    let mut found: Vec<Change> = Vec::new();
    for i in 2..looks.len().saturating_sub(1) {
        let around = &looks[i.saturating_sub(AROUND)..(i + AROUND).min(looks.len())];
        let (before, after) = around.split_at(i.min(AROUND));
        let steps: Vec<[(i16, i16); 3]> = (0..GRID * GRID)
            .map(|c| {
                std::array::from_fn(|k| {
                    let (a, b) = (usual(before, c * 3 + k), usual(after, c * 3 + k));
                    (b.0 - a.0, a.1.max(b.1))
                })
            })
            .collect();
        // The whole picture getting lighter, darker or warmer is no change of what it shows.
        let shift: [i16; 3] = std::array::from_fn(|k| {
            let mut all: Vec<i16> = steps.iter().map(|s| s[k].0).collect();
            median(&mut all, i16::cmp).unwrap_or(0)
        });
        let (mut placed, mut other) = (Vec::new(), Vec::new());
        for (c, step) in steps.iter().enumerate() {
            let steps = || (0..3).map(|k| ((step[k].0 - shift[k]).abs(), step[k].1));
            if steps().any(|(step, noise)| step > CHANGED && noise <= 1) {
                placed.push(c);
            } else if steps().any(|(step, noise)| step > CHANGED && step > 3 * noise)
                && !person(before, c)
                && !person(after, c)
            {
                other.push(c);
            }
        }
        let mut drifts: Vec<u8> = around.iter().map(|(_, _, look)| look.drift).collect();
        let calm = median(&mut drifts, u8::cmp).is_some_and(|d| d <= 1);
        if placed.len() < 3 || (!calm && placed.len() + other.len() < 5) {
            continue;
        }
        let Some((_, layer, _)) = steadiest(after) else { continue };
        // Medians change a look early or late alike; the change is where most cells step.
        let near = |i: usize, c: usize| {
            let far = |part| {
                (0..3).map(|k| (i16::from(looks[i].2.cells[c * 3 + k]) - usual(part, c * 3 + k).0).abs()).sum::<i16>()
            };
            far(before) - far(after)
        };
        let here = placed.iter().filter(|&&c| near(i - 1, c) < 0 && near(i, c) > 0).count();
        let strength = 8 * placed.len() + 2 * other.len() + here;
        let n = placed.len() as f32;
        let cell = |c: usize| [(c % GRID) as f32 + 0.5, (c / GRID) as f32 + 0.5].map(|v| v / GRID as f32);
        let middle = placed.iter().map(|&c| cell(c)).fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
        let part = (placed.len() + other.len()) * 3 < GRID * GRID;
        let change = Change {
            sample: looks[i].0,
            setup,
            place: (part && calm).then(|| percent(project, at(&looks[i].1.whole, middle[0], middle[1]))),
            asset: layer.asset.id.clone(),
            source_us: layer.source_us,
            strength,
        };
        match found.last_mut().filter(|last| looks[i].0 - last.sample < AROUND) {
            Some(last) if last.strength < change.strength => *last = change,
            Some(_) => {}
            None => found.push(change),
        }
    }
    found
}

fn percent(project: &Project, p: [f32; 2]) -> [i64; 2] {
    [
        (p[0] / project.canvas.width.max(1) as f32 * 100.0).round() as i64,
        (p[1] / project.canvas.height.max(1) as f32 * 100.0).round() as i64,
    ]
}

/// The largest places of the canvas, as left, top, width and height in per cent, that no face, person, thing held,
/// writing or other layer covers in more than a few of `samples`, inside what Reels and TikTok leave free on a vertical
/// canvas. With `over_body` a person counts only by their face.
fn free_places(
    project: &Project,
    known: &Known,
    samples: &[&Sample],
    told: &[(String, i64)],
    over_body: bool,
) -> Vec<[i64; 4]> {
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    let safe = project.canvas.title_safe();
    let mut taken = [[0usize; CELLS]; CELLS];
    for sample in samples {
        let said = sample.picture().and_then(|layer| Some((layer, known.written(layer, told)?)));
        for (row, cells) in taken.iter_mut().enumerate() {
            for (column, count) in cells.iter_mut().enumerate() {
                let p = [(column as f32 + 0.5) / CELLS as f32 * w, (row as f32 + 0.5) / CELLS as f32 * h];
                let inside = safe.left <= p[0] && p[0] <= safe.right && safe.top <= p[1] && p[1] <= safe.bottom;
                let covered = |layer: &Layer| {
                    within(&layer.shown, p).is_some()
                        && within(&layer.whole, p).zip(layer.look).is_some_and(|([u, v], look)| {
                            let cell = |v: f32| ((v * GRID as f32) as usize).min(GRID - 1);
                            (!over_body && look.person_at(cell(u), cell(v)))
                                || look.faces.iter().flatten().any(|f| {
                                    let [x, y, fw, fh] = f.rect;
                                    (x - fw * 0.15..x + fw * 1.15).contains(&u)
                                        && (y - fh * 0.3..y + fh * 1.1).contains(&v)
                                })
                        })
                };
                let on_thing = said.is_some_and(|(layer, said)| {
                    within(&layer.whole, p).is_some_and(|[u, v]| {
                        said.texts.iter().chain(&said.held).any(|(_, [x, y, tw, th])| {
                            (x - 0.02..x + tw + 0.02).contains(&u) && (y - 0.03..y + th + 0.03).contains(&v)
                        })
                    })
                });
                if !inside
                    || on_thing
                    || sample.layers.iter().any(covered)
                    || sample.over.iter().any(|[x, y, w, h]| (*x..x + w).contains(&p[0]) && (*y..y + h).contains(&p[1]))
                {
                    *count += 1;
                }
            }
        }
    }
    let few = samples.len() / 16;
    let mut free = taken.map(|row| row.map(|count| count <= few));
    let mut out = Vec::new();
    for _ in 0..2 {
        let Some([x, y, cw, ch]) = largest(&free) else { break };
        for row in &mut free[y..y + ch] {
            row[x..x + cw].fill(false);
        }
        let share = |cells: usize| (cells as f32 * 100.0 / CELLS as f32).round() as i64;
        out.push([share(x), share(y), share(cw), share(ch)]);
    }
    out
}

/// The largest free rectangle that holds a title: at least a quarter of the canvas wide and an eighth high.
fn largest(free: &[[bool; CELLS]; CELLS]) -> Option<[usize; 4]> {
    let mut best: Option<[usize; 4]> = None;
    for top in 0..CELLS {
        let mut open = [true; CELLS];
        for (bottom, row) in free.iter().enumerate().skip(top) {
            for (open, free) in open.iter_mut().zip(row) {
                *open &= free;
            }
            let mut from = 0;
            for column in 0..=CELLS {
                if open.get(column) == Some(&true) {
                    continue;
                }
                let (wide, high) = (column - from, bottom - top + 1);
                if wide >= CELLS / 4 && high >= CELLS / 8 && best.is_none_or(|b| wide * high > b[2] * b[3]) {
                    best = Some([from, top, wide, high]);
                }
                from = column + 1;
            }
        }
    }
    best
}

/// What a viewer would call wrong with the picture of these looks.
fn faults(looks: &[&Look]) -> Vec<&'static str> {
    let middle = |value: &dyn Fn(&Look) -> f32| {
        let mut all: Vec<f32> = looks.iter().map(|l| value(l)).collect();
        median(&mut all, f32::total_cmp).unwrap_or(0.0)
    };
    let (light, dark) = (middle(&|l| l.light), middle(&|l| l.dark));
    let mut out = Vec::new();
    if light < 0.02 {
        out.push("black");
    } else if light < 0.1 && dark > 0.4 {
        out.push("very dark");
    } else if middle(&|l| l.bright) > 0.35 {
        out.push("overexposed");
    }
    // Black and flat colours have nothing to be sharp.
    if light >= 0.02 && (f32::EPSILON..BLURRED).contains(&middle(&|l| l.sharp)) {
        out.push("out of focus");
    }
    if middle(&|l| f32::from(l.drift)) >= SHAKES {
        out.push("camera moves fast");
    }
    out
}

const BLURRED: f32 = 0.05;
const SHAKES: f32 = 14.0;

fn seconds(us: i64) -> String {
    let tenths = (us as f64 / 100_000.0).round() as i64;
    if tenths % 10 == 0 { (tenths / 10).to_string() } else { format!("{}.{}", tenths / 10, tenths % 10) }
}

/// The first sentences of what the scene model says that fit in `max` characters, or the start of the first.
fn gist(about: &str, max: usize) -> String {
    let mut out = String::new();
    for sentence in sentences_of(about) {
        if !out.is_empty() && out.len() + sentence.len() + 2 > max {
            break;
        }
        out += if out.is_empty() { "" } else { ". " };
        out += sentence;
    }
    if out.chars().count() <= max {
        return out;
    }
    let cut: String = out.chars().take(max).collect();
    cut.rsplit_once(' ').map_or(cut.clone(), |(start, _)| start.trim_end_matches(',').to_owned()) + "…"
}

fn sentences_of(about: &str) -> impl Iterator<Item = &str> {
    about.split(['.', '\n']).map(str::trim).filter(|s| !s.is_empty())
}

/// What `now` says that `before` does not: its sentences with the most words that are new, when any has two.
fn new_in(now: &str, before: &str, max: usize) -> Option<String> {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3).map(str::to_lowercase).collect()
    };
    let known = words(before);
    let (new, sentence) = sentences_of(now)
        .map(|s| (words(s).iter().filter(|w| !known.contains(w)).count(), s))
        .reduce(|a, b| if b.0 > a.0 { b } else { a })?;
    (new >= 2).then(|| gist(sentence, max))
}

/// The largest lines of writing, without those that stood at the same place before and those `told` already, such as a
/// logo in the corner of every view.
fn reads(texts: &[Line], before: &[Line], told: &mut BTreeSet<String>) -> Option<String> {
    let same = |a: &[f32; 4], b: &[f32; 4]| {
        let shared = |k: usize| ((a[k] + a[k + 2]).min(b[k] + b[k + 2]) - a[k].max(b[k])).max(0.0);
        shared(0) * shared(1) * 2.0 > (a[2] * a[3]).min(b[2] * b[3])
    };
    let mut new: Vec<&Line> = texts
        .iter()
        .filter(|(_, at)| !before.iter().any(|(_, was)| same(at, was)))
        .filter(|(text, _)| told.insert(text.to_lowercase()))
        .collect();
    new.sort_by(|a, b| (b.1[2] * b.1[3]).total_cmp(&(a.1[2] * a.1[3])));
    new.truncate(3);
    let lines: Vec<String> = new.iter().map(|(text, _)| format!("\"{}\"", gist(text, 40))).collect();
    (!lines.is_empty()).then(|| format!("reads {}", lines.join(", ")))
}

/// The smallest place that holds all of `places`.
fn around(places: impl Iterator<Item = [f32; 4]>) -> Option<[f32; 4]> {
    let [x0, y0, x1, y1] = places
        .map(|[x, y, w, h]| [x, y, x + w, y + h])
        .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
    Some([x0, y0, x1 - x0, y1 - y0])
}

/// The least height of a line of writing that reads on a phone, as a share of the canvas's short side: 36 px of 1080.
const READS_ON_A_PHONE: f32 = 1.0 / 30.0;

/// Lines of small writing whose places are given, for a graphic that shows them one under another.
const MAX_LINES_PLACED: usize = 4;

/// How a picture's writing shows whole and readable over the canvas, as values for the clip's transform; when all of it
/// at once is too small, the part of it that reads best by itself, such as the headline of an article. `face` is where
/// the speaker's face usually is, in canvas pixels from left and top to right and bottom.
fn writing_placed(canvas: &Canvas, asset: &Asset, texts: &[Line], face: Option<[f32; 4]>) -> Option<String> {
    let lines: Vec<&Line> = texts.iter().collect();
    let whole = open_area(canvas);
    let least = least_height(canvas);
    let all = placed(canvas, asset, &lines, whole)?;
    let said = |block: &[&Line]| block.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join(" ");
    let mut blocks: Vec<_> = blocks(&lines)
        .into_iter()
        .filter_map(|block| {
            let mut sizes: Vec<f32> = block.iter().map(|(_, at)| at[3]).collect();
            Some((placed(canvas, asset, &block, whole)?, median(&mut sizes, f32::total_cmp)?, said(&block), block))
        })
        .collect();
    // A word of a menu or a name says nothing by itself.
    if blocks.iter().any(|(.., text, _)| says_something(text)) {
        blocks.retain(|(.., text, _)| says_something(text));
    }
    if all.height >= least {
        let main =
            blocks.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(_, _, text, block)| (text.as_str(), &block[..]));
        let clear = clear_of_the_face(canvas, asset, &lines, main, &all, face);
        return Some(format!("all its writing shows {all}{clear}"));
    }
    let readable = blocks.iter().filter(|(fit, ..)| fit.height >= least).max_by(|a, b| a.1.total_cmp(&b.1));
    let Some((fit, _, text, block)) = readable else {
        let (_, _, text, block) = blocks.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let edges: Vec<String> = block
            .iter()
            .take(MAX_LINES_PLACED)
            .map(|(_, [x, y, w, h])| format!("[{x:.3},{y:.3},{:.3},{:.3}]", x + w, y + h))
            .collect();
        return Some(format!(
            "its writing is {:.0} px high at most, too small for a phone, also in parts: write the sentence that matters in a graphic and show the page only behind it; its lines \"{}\" lie at left,top,right,bottom {} of it",
            blocks.iter().map(|(fit, ..)| fit.height).fold(all.height, f32::max),
            gist(text, 140),
            edges.join(" ")
        ));
    };
    let clear = clear_of_the_face(canvas, asset, block, None, fit, face);
    Some(format!(
        "all its writing at once is {:.0} px high, too small for a phone; its part \"{}\" shows {fit}{clear}",
        all.height,
        gist(text, 140)
    ))
}

fn least_height(canvas: &Canvas) -> f32 {
    canvas.width.min(canvas.height) as f32 * READS_ON_A_PHONE
}

/// Where writing may go: beside the buttons of Reels, which stand lower, it may take the width of the canvas.
fn open_area(canvas: &Canvas) -> [f32; 4] {
    let safe = canvas.title_safe();
    [canvas.width as f32 * 0.04, safe.top, canvas.width as f32 * 0.96, safe.bottom]
}

/// Says when a picture placed so covers the speaker's face, and how its writing reads over or under the face, cropped to
/// it, when it does. `main` is what matters most of the writing, for when all of it does not fit there.
fn clear_of_the_face(
    canvas: &Canvas,
    asset: &Asset,
    lines: &[&Line],
    main: Option<(&str, &[&Line])>,
    fit: &Fit,
    face: Option<[f32; 4]>,
) -> String {
    let Some(face) = face else { return String::new() };
    let (cw, ch) = (canvas.width as f32, canvas.height as f32);
    let [w, h] = nuzky_engine::layout::fitted(canvas, asset).map(|side| side * fit.scale);
    let (x, y) = ((0.5 + fit.x) * cw - w / 2.0, (0.5 + fit.y) * ch - h / 2.0);
    let shared = |a: f32, b: f32, c: f32, d: f32| (b.min(d) - a.max(c)).max(0.0);
    let covered = shared(x, x + w, face[0], face[2]) * shared(y, y + h, face[1], face[3]);
    if covered < 0.1 * (face[2] - face[0]) * (face[3] - face[1]) {
        return String::new();
    }
    let [left, top, right, bottom] = open_area(canvas);
    let margin = ch * 0.04;
    let areas = [[left, top, right, face[1] - margin], [left, face[3] + margin, right, bottom]];
    let clear = |lines: &[&Line]| {
        areas
            .into_iter()
            .filter(|area| area[3] > area[1])
            .filter_map(|area| placed(canvas, asset, lines, area))
            .filter(|fit| fit.height >= least_height(canvas))
            .max_by(|a, b| a.height.total_cmp(&b.height))
            .zip(around(lines.iter().map(|(_, at)| *at)))
    };
    let found = clear(lines).map(|found| (String::new(), found));
    let found = found.or_else(|| {
        let (text, lines) = main?;
        Some((format!("its part \"{}\" ", gist(text, 100)), clear(lines)?))
    });
    let Some((part, (fit, [x, y, w, h]))) = found else {
        return ", over the speaker's face, which nothing readable is clear of".into();
    };
    let cut = |v: f32| (v - 0.02).max(0.0);
    format!(
        ", over the speaker's face; clear of it {part}{fit} with crop left {:.2}, top {:.2}, right {:.2}, bottom {:.2}",
        cut(x),
        cut(y),
        cut(1.0 - x - w),
        cut(1.0 - y - h)
    )
}

/// Where the face of who speaks on the main track usually is, a little larger, in canvas pixels.
fn speaker_face(samples: &[Sample]) -> Option<[f32; 4]> {
    let seen: Vec<(&Layer, &Look)> =
        samples.iter().filter_map(|s| s.layers.iter().find(|l| l.main)).filter_map(|l| Some((l, l.look?))).collect();
    let faces: Vec<[f32; 4]> = seen
        .iter()
        .filter_map(|(layer, look)| {
            let [x, y, w, h] = look.faces.as_ref()?.first()?.rect;
            let (a, b) = (at(&layer.whole, x - w * 0.15, y - h * 0.15), at(&layer.whole, x + w * 1.15, y + h * 1.15));
            Some([a[0], a[1], b[0], b[1]])
        })
        .collect();
    if faces.len() * 3 < seen.len() || faces.is_empty() {
        return None;
    }
    Some(std::array::from_fn(|side| {
        let mut all: Vec<f32> = faces.iter().map(|f| f[side]).collect();
        median(&mut all, f32::total_cmp).unwrap_or(0.0)
    }))
}

fn says_something(text: &str) -> bool {
    text.chars().count() >= 15 && text.split_whitespace().count() >= 3
}

/// How high lines of writing are, in canvas pixels, and the transform of the clip that shows them so.
struct Fit {
    height: f32,
    scale: f32,
    x: f32,
    y: f32,
}

impl std::fmt::Display for Fit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Rounded first, so none is written as -0.00.
        let [x, y] = [self.x, self.y].map(|v| (v * 100.0).round() / 100.0 + 0.0);
        write!(f, "{:.0} px high at scale {:.2}, x {x:.2}, y {y:.2}", self.height, self.scale)
    }
}

/// The lines as large as they show whole in `area` of the canvas, from left and top to right and bottom.
fn placed(canvas: &Canvas, asset: &Asset, lines: &[&Line], [left, top, right, bottom]: [f32; 4]) -> Option<Fit> {
    let [w, h] = nuzky_engine::layout::fitted(canvas, asset);
    let (cw, ch) = (canvas.width as f32, canvas.height as f32);
    let [x, y, tw, th] = around(lines.iter().map(|(_, at)| *at))?;
    let scale = ((right - left) / (tw * w)).min((bottom - top) / (th * h)).min(8.0);
    let mut heights: Vec<f32> = lines.iter().map(|(_, at)| at[3] * h * scale).collect();
    Some(Fit {
        height: median(&mut heights, f32::total_cmp)?,
        scale,
        x: (left + right) / 2.0 / cw - 0.5 - (x + tw / 2.0 - 0.5) * w * scale / cw,
        y: (top + bottom) / 2.0 / ch - 0.5 - (y + th / 2.0 - 0.5) * h * scale / ch,
    })
}

/// Lines of about one size close under each other: a headline, a paragraph, a caption.
fn blocks<'a>(lines: &[&'a Line]) -> Vec<Vec<&'a Line>> {
    let mut lines = lines.to_vec();
    lines.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    let mut out: Vec<Vec<&Line>> = Vec::new();
    for line in lines {
        let [x, y, w, h] = line.1;
        let goes_on = |block: &&mut Vec<&Line>| {
            let [bx, by, bw, bh] = block[block.len() - 1].1;
            let over = (x + w).min(bx + bw) - x.max(bx);
            (0.7..1.4).contains(&(h / bh.max(1e-6))) && y > by && y - (by + bh) < h && over > w.min(bw) * 0.5
        };
        match out.iter_mut().rev().find(goes_on) {
            Some(block) => block.push(line),
            None => out.push(vec![line]),
        }
    }
    out
}

/// What somebody in this view holds, and where on the canvas.
fn holds(project: &Project, samples: &[&Sample], said: &Said) -> Option<String> {
    let (thing, [x, y, w, h]) = said.held.as_ref()?;
    let layer = samples.first()?.picture()?;
    let (a, b) = (at(&layer.whole, *x, *y), at(&layer.whole, x + w, y + h));
    let (a, b) = (percent(project, a), percent(project, b));
    Some(format!("holds {thing} at {},{},{},{}", a[0], a[1], b[0] - a[0], b[1] - a[1]))
}

/// Writing in the picture that the clip's framing or the canvas cuts through.
fn cut_off(project: &Project, samples: &[&Sample], known: &Known, told: &[(String, i64)]) -> Option<String> {
    let layer = samples[samples.len() / 2].picture()?;
    let canvas = [project.canvas.width as f32, project.canvas.height as f32];
    let seen = |u: f32, v: f32| {
        let p = at(&layer.whole, u, v);
        within(&layer.shown, p).is_some() && (0..2).all(|k| (0.0..=canvas[k]).contains(&p[k]))
    };
    let through = |[x, y, w, h]: [f32; 4]| {
        let inside = (0..20).filter(|i| seen(x + w * (*i as f32 + 0.5) / 20.0, y + h / 2.0)).count();
        (2..=18).contains(&inside)
    };
    let lines = known.written(layer, told)?.texts.iter().filter(|(_, place)| through(*place));
    let mut cut: Vec<String> = lines.map(|(text, _)| format!("\"{}\"", gist(text, 40))).collect();
    cut.truncate(3);
    (!cut.is_empty()).then(|| format!("the frame cuts through {}", cut.join(", ")))
}

/// When other pictures lie over the whole picture of the main track.
fn hidden(samples: &[&Sample], range: (i64, i64)) -> Option<String> {
    let over = |s: &Sample| {
        let main = s.layers.iter().find(|l| l.main)?;
        let top = s.picture()?;
        (!top.main && area(&top.shown) >= area(&main.shown) * 0.8).then_some(())
    };
    let mut spans: Vec<(i64, i64)> = Vec::new();
    let mut before = false;
    for (i, sample) in samples.iter().enumerate() {
        let now = over(sample).is_some();
        let end = samples.get(i + 1).map_or(range.1, |s| s.t);
        match spans.last_mut() {
            Some(last) if now && before => last.1 = end,
            _ if now => spans.push((sample.t, end)),
            _ => {}
        }
        before = now;
    }
    let total: i64 = spans.iter().map(|(a, b)| b - a).sum();
    let share = total * 100 / (range.1 - range.0).max(1);
    let times: Vec<String> = spans.iter().take(12).copied().map(span).collect();
    (share > 0).then(|| format!("other pictures hide the main track {share}% of the time: {}", times.join(" ")))
}

/// The face of a setup: where it usually is, how large, and where it looks.
fn faces(project: &Project, samples: &[&Sample]) -> Option<String> {
    let mut found: Vec<(usize, [f32; 4], Option<f32>)> = Vec::new();
    let mut looked = 0;
    for layer in samples.iter().filter_map(|s| s.picture()) {
        let Some(faces) = layer.look.and_then(|l| l.faces.as_ref()) else { continue };
        looked += 1;
        // Faces a crop leaves out are not in the picture.
        let shown: Vec<_> = faces
            .iter()
            .filter(|f| {
                let [x, y, w, h] = f.rect;
                let p = at(&layer.whole, x + w / 2.0, y + h / 2.0);
                within(&layer.shown, p).is_some()
                    && (0.0..project.canvas.width as f32).contains(&p[0])
                    && (0.0..project.canvas.height as f32).contains(&p[1])
            })
            .collect();
        for (i, face) in shown.iter().enumerate() {
            let [x, y, w, h] = face.rect;
            let (a, b) = (at(&layer.whole, x, y), at(&layer.whole, x + w, y + h));
            found.push((i, [a[0], a[1], b[0], b[1]], face.expression.map(|e| e.yaw.abs())));
        }
    }
    let firsts = found.iter().filter(|(i, ..)| *i == 0).count();
    if looked == 0 {
        return None;
    }
    if firsts * 4 < looked {
        return None;
    }
    // Two people stay on their sides, whoever is larger at the moment.
    let several = found.iter().filter(|(i, ..)| *i == 1).count() * 2 >= looked;
    let place = |faces: Vec<&(usize, [f32; 4], Option<f32>)>| {
        let side = |k: usize| {
            let mut all: Vec<f32> = faces.iter().map(|(_, r, _)| r[k]).collect();
            median(&mut all, f32::total_cmp).unwrap_or(0.0)
        };
        let (a, b) = (percent(project, [side(0), side(1)]), percent(project, [side(2), side(3)]));
        format!("{},{},{},{}", a[0], a[1], b[0] - a[0], b[1] - a[1])
    };
    if several {
        let centre = |r: &[f32; 4]| (r[0] + r[2]) / 2.0;
        let mut all: Vec<f32> = found.iter().map(|(_, r, _)| centre(r)).collect();
        let lowest = all.iter().copied().fold(f32::MAX, f32::min);
        let highest = all.iter().copied().fold(f32::MIN, f32::max);
        let middle = (lowest + highest) / 2.0;
        all.clear();
        let (left, right): (Vec<_>, Vec<_>) = found.iter().partition(|(_, r, _)| centre(r) < middle);
        return Some(format!("faces {} and {}", place(left), place(right)));
    }
    let turned: Vec<bool> =
        found.iter().filter_map(|(i, _, yaw)| (*i == 0).then_some((*yaw)?)).map(|y| y > 0.35).collect();
    let away = turned.iter().filter(|t| **t).count() * 2 > turned.len() && !turned.is_empty();
    let some = if firsts * 4 < looked * 3 { " part of the time" } else { "" };
    let place = place(found.iter().filter(|(i, ..)| *i == 0).collect());
    Some(format!("face {place}{}{some}", if away { " turned away" } else { "" }))
}

/// How loud each sentence is said against the median one, in dB, and the ones that stand out.
fn voice(project: &Project, derived: &Derived, cache: &Path) -> Vec<(usize, usize, f64)> {
    let Ok(energy) = nuzky_analysis::prepared_word_energy(project, &derived.words, &derived.sources, cache) else {
        return Vec::new();
    };
    let mut levels: Vec<(usize, usize, f64)> = sentences(&derived.words)
        .into_iter()
        .filter(|(from, to)| to - from >= 2)
        .filter_map(|(from, to)| {
            let (sum, n) = energy[from..=to].iter().fold((0.0, 0), |(s, n), e| (s + e.sum, n + e.samples));
            (n > 0).then(|| (from, to, 10.0 * (sum / n as f64).max(1e-12).log10()))
        })
        .collect();
    let mut all: Vec<f64> = levels.iter().map(|l| l.2).collect();
    let usual = median(&mut all, f64::total_cmp).unwrap_or(0.0);
    for level in &mut levels {
        level.2 -= usual;
    }
    levels
}

/// Whole sentences, by . ! ? and long pauses, unlike get_transcript's, which end at commas too.
fn sentences(words: &[TimelineWord]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut from = None;
    for [a, b] in transcript::sentences(words) {
        let from_word = *from.get_or_insert(a);
        let gap = words.get(b + 1).is_none_or(|next| next.start_us - words[b].end_us >= 600_000);
        if gap || words[b].text.trim_end().ends_with(['.', '!', '?', '…']) {
            out.push((from_word, b));
            from = None;
        }
    }
    out
}

/// The longest smiles and laughs named.
const MAX_SMILES: usize = 6;

/// Smiles and laughs: a mouth's corners well above how the faces of its view usually hold them, for a second or more.
fn smiles(samples: &[Sample], setups: &[Option<usize>]) -> Vec<(i64, i64)> {
    let smile = |i: usize| {
        let look = samples[i].picture()?.look?;
        // A camera passing over pictures of people makes them smile.
        let calm = look.drift <= 4;
        look.faces.as_ref()?.iter().filter_map(|f| f.expression).map(|e| e.smile).reduce(f32::max).filter(|_| calm)
    };
    let all: Vec<Option<f32>> = (0..samples.len()).map(smile).collect();
    let mut usual: HashMap<usize, Vec<f32>> = HashMap::new();
    for (setup, smile) in setups.iter().zip(&all) {
        if let (Some(setup), Some(smile)) = (setup, smile) {
            usual.entry(*setup).or_default().push(*smile);
        }
    }
    let usual: HashMap<usize, f32> = usual
        .into_iter()
        .filter(|(_, smiles)| smiles.len() >= 6)
        .filter_map(|(setup, mut smiles)| Some((setup, median(&mut smiles, f32::total_cmp)?)))
        .collect();
    let smiling = |i: usize| {
        let setup = setups.get(i).copied().flatten();
        setup.and_then(|s| usual.get(&s)).zip(all[i]).is_some_and(|(usual, smile)| smile >= usual + 0.3)
    };
    let mut out: Vec<(i64, i64)> = Vec::new();
    let mut from = None;
    for i in 0..=samples.len() {
        if i < samples.len() && smiling(i) {
            from.get_or_insert(i);
        } else if let Some(from) = from.take()
            && i - from >= 2
        {
            out.push((samples[from].t, samples[i - 1].t));
        }
    }
    out.sort_by_key(|(a, b)| a - b);
    out.truncate(MAX_SMILES);
    out
}

/// Cells of a person that a view seldom has before a hand counts as reaching there, and the most: more is someone moving.
const REACHED: std::ops::RangeInclusive<usize> = 3..=24;
const MAX_REACHES: usize = 6;

/// When and where a hand reaches out of where the people of a held view usually are: from, to and the place in per cent.
fn reaches(project: &Project, samples: &[Sample], setup: &Setup) -> Vec<(i64, i64, [i64; 2])> {
    let looks: Vec<(usize, &Layer, &Look)> = setup
        .samples
        .iter()
        .filter_map(|&i| samples[i].picture().and_then(|l| Some((i, l, l.look?))))
        .filter(|(_, _, look)| look.person.is_some() && look.drift <= 2)
        .collect();
    if looks.len() < 8 {
        return Vec::new();
    }
    let mut often = [0usize; GRID * GRID];
    for (c, count) in often.iter_mut().enumerate() {
        *count = looks.iter().filter(|(_, _, look)| look.person_at(c % GRID, c / GRID)).count();
    }
    let middle = |c: usize| [(c % GRID) as f32 + 0.5, (c / GRID) as f32 + 0.5].map(|v| v / GRID as f32);
    let mut out: Vec<(usize, usize, [f32; 2], usize)> = Vec::new();
    for (i, layer, look) in looks.iter().copied() {
        let head = |[x, y]: [f32; 2]| {
            look.faces.iter().flatten().any(|f| {
                let [fx, fy, fw, fh] = f.rect;
                (fx - fw..fx + fw * 2.0).contains(&x) && (fy - fh..fy + fh * 1.5).contains(&y)
            })
        };
        let reached: Vec<[f32; 2]> = (0..GRID * GRID)
            .filter(|&c| look.person_at(c % GRID, c / GRID) && often[c] * 5 < looks.len())
            .map(middle)
            .filter(|&p| !head(p))
            .collect();
        if !REACHED.contains(&reached.len()) {
            continue;
        }
        let n = reached.len() as f32;
        let place = reached.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
        let place = at(&layer.whole, place[0], place[1]);
        let near = project.canvas.width as f32 * 0.2;
        match out.last_mut().filter(|(_, to, p, _)| i - *to <= 2 && (p[0] - place[0]).hypot(p[1] - place[1]) < near) {
            Some(last) => (last.1, last.3) = (i, last.3 + reached.len()),
            None => out.push((i, i, place, reached.len())),
        }
    }
    out.sort_by_key(|(.., cells)| std::cmp::Reverse(*cells));
    out.truncate(MAX_REACHES);
    out.into_iter().map(|(a, b, place, _)| (samples[a].t, samples[b].t, percent(project, place))).collect()
}

/// A line of the map: a setup with the times it shows, or quick shots after each other.
struct Row {
    spans: Vec<(i64, i64)>,
    setups: Vec<usize>,
    quick: bool,
}

impl Row {
    /// The setups put in words: of quick shots, up to four spread over them.
    fn shown(&self) -> Vec<usize> {
        let step = self.setups.len().div_ceil(4).max(1);
        self.setups.iter().copied().step_by(step).collect()
    }
}

/// The lines for `spans`, in the order they first show.
fn rows(spans: &[(i64, i64, Option<usize>)]) -> Vec<Row> {
    let times = |s: usize| spans.iter().filter(move |x| x.2 == Some(s)).map(|x| (x.0, x.1));
    let quick = |s: usize| times(s).all(|(a, b)| b - a < QUICK_US);
    let mut out: Vec<Row> = Vec::new();
    let mut i = 0;
    while i < spans.len() {
        let Some(setup) = spans[i].2 else {
            i += 1;
            continue;
        };
        let end = i + spans[i..].iter().take_while(|x| x.2.is_some_and(quick)).count();
        if end - i >= 3 {
            let mut setups: Vec<usize> = spans[i..end].iter().filter_map(|x| x.2).collect();
            setups.dedup();
            out.push(Row { spans: vec![(spans[i].0, spans[end - 1].1)], setups, quick: true });
            i = end;
            continue;
        }
        if !out.iter().any(|row| !row.quick && row.setups == [setup]) {
            out.push(Row { spans: times(setup).collect(), setups: vec![setup], quick: false });
        }
        i += 1;
    }
    out
}

const LEGEND: &str = "Seconds of the timeline; places are left,top,width,height in % of the frame. free: nothing but background \
there and inside the Reels safe area. A letter is one view, with every time it shows. Times, places and faults are measured, words on what is shown are a small model's guess, and writing may be misread: check a quote on the picture.";

/// The map of `range` of the timeline as text, or none when the project has no picture.
pub(crate) fn text(
    project: &Project,
    derived: &Derived,
    cache: &Path,
    models: &Path,
    range: Option<(i64, i64)>,
    working: bool,
) -> Option<String> {
    if !project.assets.iter().any(shows_picture) {
        return None;
    }
    let project = &nuzky_engine::matte::without_backgrounds(project);
    let known = Known::read(project, cache);
    let eyes = Eyes::installed(models);
    let duration = project.duration_us();
    let mut lines: Vec<String> = Vec::new();
    let part = range.unwrap_or((0, duration));
    let part = (part.0.max(0), part.1.min(duration));
    let mut looked = (0, 0);
    let mut face = None;
    if part.0 < part.1 {
        // A part is told from the same looks as the whole, which are the ones taken and put in words.
        let samples = samples(project, &known, (0, duration));
        let shown = samples.iter().filter(|s| (part.0..part.1).contains(&s.t)).filter_map(|s| s.picture());
        looked = shown.fold((0, 0), |(seen, all), l| (seen + usize::from(l.look.is_some()), all + 1));
        face = speaker_face(&samples);
        lines.extend(timeline_lines(project, derived, cache, &known, &samples, part));
    }
    if range.is_none() {
        lines.extend(unused(project).map(|asset| unused_line(&project.canvas, asset, &known, face)));
    }
    let mut length = 0;
    let all = lines.len();
    for line in &mut lines {
        line.truncate(line.trim_end_matches([':', ' ']).len());
    }
    lines.retain(|line| {
        length += line.chars().count() + 1;
        length <= MAX_CHARS
    });
    if lines.len() < all {
        lines.push(format!("{} more lines: ask with range_us", all - lines.len()));
    }
    let mut missing = Vec::new();
    if looked.0 < looked.1 {
        missing.push(format!("{} of {} moments not seen", looked.1 - looked.0, looked.1));
    }
    let unreadable: Vec<&str> =
        project.assets.iter().filter(|a| shows_picture(a) && unreadable(a)).map(|a| a.name.as_str()).take(3).collect();
    if !unreadable.is_empty() {
        missing.push(format!("cannot read {}", unreadable.join(", ")));
    }
    if working {
        missing.push("Nuzky is still looking, so a later get_transcript says more".into());
    }
    if !eyes.faces || !eyes.person {
        missing.push("no face and person models, so faces and free places are not known".into());
    }
    if !eyes.words {
        missing.push("no scene model or memory for it, so what is shown is not in words".into());
    }
    if !missing.is_empty() {
        lines.push(format!("missing: {}", missing.join("; ")));
    }
    (!lines.is_empty()).then(|| format!("{LEGEND}\n{}", lines.join("\n")))
}

fn letter(n: usize) -> String {
    let c = char::from(b'A' + (n % 26) as u8);
    if n < 26 { c.to_string() } else { format!("{c}{}", n / 26) }
}

fn span((a, b): (i64, i64)) -> String {
    format!("{}-{}", seconds(a), seconds(b))
}

/// The lines on the part `range` of the timeline, whose `samples` are the whole of it.
fn timeline_lines(
    project: &Project,
    derived: &Derived,
    cache: &Path,
    known: &Known,
    samples: &[Sample],
    range: (i64, i64),
) -> Vec<String> {
    let shots = Shots::find(project, samples);
    let face = speaker_face(samples);
    let mut clips: Vec<(i64, i64)> = project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && !t.hidden)
        .flat_map(|t| &t.clips)
        .flat_map(|c| [(c.start_us, c.end_us()), (c.end_us(), c.end_us())])
        .collect();
    clips.sort_unstable();
    let rows = rows(&shots.spans(samples, &clips, (0, project.duration_us())));
    let inside = |t: i64| (range.0..range.1).contains(&t);
    let said = |s: usize| shots.setups[s].shown_at.as_ref().and_then(|(asset, t)| known.said(asset, *t));
    let told = |s: usize| -> Vec<(String, i64)> {
        let changes = shots.changes.iter().filter(|c| c.setup == s).map(|c| (c.asset.clone(), c.source_us));
        shots.setups[s].shown_at.iter().cloned().chain(changes).collect()
    };
    let mut out = Vec::new();
    let mut names: HashMap<usize, String> = HashMap::new();
    let mut read = BTreeSet::new();
    for row in &rows {
        let name = letter(names.len());
        if !row.quick {
            names.insert(row.setups[0], name.clone());
        }
        let times: Vec<String> = row
            .spans
            .iter()
            .map(|(a, b)| (*a.max(&range.0), *b.min(&range.1)))
            .filter(|(a, b)| a < b)
            .map(span)
            .collect();
        if times.is_empty() {
            continue;
        }
        let all: Vec<&Sample> =
            row.setups.iter().flat_map(|&s| &shots.setups[s].samples).map(|&i| &samples[i]).collect();
        let here: Vec<&Sample> = all.iter().copied().filter(|s| inside(s.t)).collect();
        // A part shorter than the time between two looks.
        let of = if here.is_empty() { all } else { here };
        let told: Vec<(String, i64)> = row.setups.iter().flat_map(|&s| told(s)).collect();
        let mut parts: Vec<String> = Vec::new();
        parts.extend(faces(project, &of));
        let looks: Vec<&Look> = of.iter().filter_map(|s| s.picture()?.look).collect();
        if !of.iter().any(|s| s.picture().is_some_and(|l| l.asset.kind == AssetKind::Image)) {
            parts.extend(faults(&looks).into_iter().map(str::to_owned));
        }
        if looks.iter().any(|l| l.faces.is_some() && l.person.is_some()) {
            let places = |over_body| {
                let places = free_places(project, known, &of, &told, over_body);
                let places: Vec<String> = places.iter().map(|r| r.map(|v| v.to_string()).join(",")).collect();
                (!places.is_empty()).then(|| places.join(" or "))
            };
            parts.push(match places(false) {
                Some(places) => format!("free {places}"),
                None => places(true).map_or("nothing free".into(), |p| format!("free only over the body {p}")),
            });
        }
        if row.quick {
            let texts: Vec<_> = row.shown().into_iter().filter_map(said).flat_map(|s| s.texts.clone()).collect();
            parts.extend(reads(&texts, &[], &mut read));
            let mut shown: Vec<String> = row.shown().into_iter().filter_map(said).map(|w| gist(&w.about, 45)).collect();
            shown.dedup();
            parts.extend((!shown.is_empty()).then(|| shown.join(" / ")));
            out.push(format!("{} {} quick shots: {}", times[0], row.setups.len(), parts.join("; ")));
            continue;
        }
        let times = match times.len() {
            0..=8 => times.join(" "),
            n => format!("{} and {} more", times[..7].join(" "), n - 7),
        };
        if let Some(said) = said(row.setups[0]) {
            parts.extend(reads(&said.texts, &[], &mut read));
            parts.extend(cut_off(project, &of, known, &told));
            let picture = of.first().and_then(|s| s.picture()).filter(|l| l.asset.kind == AssetKind::Image);
            parts.extend(picture.and_then(|l| writing_placed(&project.canvas, l.asset, &said.texts, face)));
            parts.extend(holds(project, &of, said));
            parts.push(gist(&said.about, 80));
        }
        out.push(format!("{name} {times}: {}", parts.join("; ")));
    }
    let here: Vec<&Sample> = samples.iter().filter(|s| inside(s.t)).collect();
    out.extend(hidden(&here, range));
    let mut moments: Vec<(i64, String)> = Vec::new();
    for change in &shots.changes {
        let Some(name) = names.get(&change.setup) else { continue };
        let t = samples[change.sample].t;
        let place =
            change.place.map_or_else(|| "whole view changes".into(), |[x, y]| format!("changes around {x},{y}"));
        let mut parts = Vec::new();
        if let Some(now) = known.said(&change.asset, change.source_us) {
            let before = said(change.setup).map_or((&[][..], ""), |s| (&s.texts[..], &s.about[..]));
            parts.extend(reads(&now.texts, before.0, &mut read));
            parts.extend(new_in(&now.about, before.1, 90));
        }
        // A view that changes as a whole says nothing until it is in words.
        if parts.is_empty() && change.place.is_none() {
            continue;
        }
        parts.insert(0, format!("{} {name} {place}", seconds(t)));
        moments.push((t, parts.join("; ")));
    }
    for (&setup, name) in &names {
        for (a, b, [x, y]) in reaches(project, samples, &shots.setups[setup]) {
            let when = if a == b { seconds(a) } else { span((a, b)) };
            moments.push((a, format!("{when} {name} a hand reaches to {x},{y}")));
        }
    }
    moments
        .extend(smiles(samples, &shots.of).into_iter().map(|(a, b)| (a, format!("{} smiles or laughs", span((a, b))))));
    let mut text = TextRenderer::new();
    let overlays = Overlays::of(project, &mut text);
    let shows = |thing: &Clip| thing.start_us < range.1 && range.0 < thing.end_us();
    let placed = overlays.placed(&mut text).into_iter().filter(|(thing, _)| shows(thing.clip));
    for (thing, [x, y, w, h]) in placed.take(MAX_THINGS) {
        let ([left, top], [wide, high]) = (percent(project, [x, y]), percent(project, [w, h]));
        let when = span((thing.clip.start_us, thing.clip.end_us()));
        let what = format!("{} \"{}\"", thing.kind, gist(thing.label, 30));
        moments.push((thing.clip.start_us.max(range.0), format!("{when} {what} lies at {left},{top},{wide},{high}")));
    }
    moments.retain(|(t, _)| inside(*t));
    let mut voice = voice(project, derived, cache);
    voice.retain(|(from, to, _)| derived.words[*to].end_us > range.0 && derived.words[*from].start_us < range.1);
    voice.sort_by(|a, b| b.2.total_cmp(&a.2));
    let loudest = voice.first().map_or(0.0, |v| v.2);
    let level = |(from, to, db): &(usize, usize, f64)| {
        let (a, b) = (derived.words[*from].start_us, derived.words[*to].end_us);
        let how = match db {
            db if *db == loudest => "the loudest sentence",
            db if *db > 0.0 => "louder",
            _ => "quieter",
        };
        (a, format!("{} words {from}-{to} {how}, {db:+.0} dB", span((a, b))))
    };
    // The loudest one is named even when it stands out little, as an agent would measure it otherwise.
    moments.extend(
        voice.iter().take(3).enumerate().filter(|(i, v)| *i == 0 && v.2 > 0.0 || v.2 >= 2.5).map(|(_, v)| level(v)),
    );
    moments.extend(voice.iter().rev().take(2).filter(|v| v.2 <= -5.0).map(level));
    moments.sort_by_key(|m| m.0);
    out.extend(moments.into_iter().map(|(_, line)| line));
    out
}

fn unused_line(canvas: &Canvas, asset: &Asset, known: &Known, face: Option<[f32; 4]>) -> String {
    let mut read = BTreeSet::new();
    let looks: Vec<&Look> = unused_times(asset).iter().filter_map(|&t| known.look(&asset.id, t)).collect();
    let length = match asset.kind {
        AssetKind::Image => format!("picture {}x{}", asset.width, asset.height),
        _ => format!("{} s", seconds(asset.duration_us)),
    };
    let mut parts = vec![length];
    if looks.is_empty() {
        parts.push("not seen".into());
    }
    let with_face = looks.iter().filter(|l| l.faces.as_ref().is_some_and(|f| !f.is_empty())).count();
    if with_face * 2 > looks.len() {
        parts.push("face".into());
    }
    if asset.kind != AssetKind::Image {
        parts.extend(faults(&looks).into_iter().map(str::to_owned));
    }
    if let Some(said) = middle(known, asset).and_then(|t| known.said(&asset.id, t)) {
        if let Some([x, y, w, h]) = around(said.texts.iter().map(|(_, at)| *at)) {
            let share = |v: f32| (v * 100.0).round() as i64;
            parts.push(format!("writing over {},{},{},{} of it", share(x), share(y), share(w), share(h)));
        }
        parts.extend(reads(&said.texts, &[], &mut read));
        if asset.kind == AssetKind::Image {
            parts.extend(writing_placed(canvas, asset, &said.texts, face));
        }
        parts.push(gist(&said.about, 80));
    }
    format!("unused {} ({}): {}", asset.name, asset.id, parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::model::Transform;
    use nuzky_vision::looks::Face;

    fn footage(id: &str, seconds: i64) -> Asset {
        serde_json::from_value(json!({"id": id, "name": format!("{id}.mp4"), "path": format!("/none/{id}.mp4"),
            "kind": "video", "durationUs": seconds * 1_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": false}))
        .unwrap()
    }

    /// A person in the middle of a flat picture of `colour`, their face at the top.
    fn look(colour: u8) -> Look {
        Look {
            faces: Some(vec![Face { rect: [0.45, 0.2, 0.1, 0.2], expression: None }]),
            person: Some(std::array::from_fn(|row| if row >= 3 { 0b0000_0001_1000_0000 } else { 0 })),
            cells: vec![colour; GRID * GRID * 3],
            tints: (0..64).map(|i| if i == usize::from(colour / 64) { 1000 } else { 0 }).collect(),
            light: 0.4,
            sharp: 1.0,
            ..Look::default()
        }
    }

    fn known(asset: &Asset, colour: impl Fn(i64) -> u8) -> Known {
        let looks = looks::times(asset, (0, asset.duration_us)).into_iter().map(|t| (t, look(colour(t)))).collect();
        Known(HashMap::from([(asset.id.clone(), Looks { looks, said: Default::default() })]))
    }

    fn project(asset: &Asset, clips: Vec<Clip>) -> Project {
        let mut project = Project::new("map");
        (project.canvas.width, project.canvas.height) = (1080, 1920);
        project.assets = vec![asset.clone()];
        project.tracks[0].clips = clips;
        project
    }

    fn clip(id: &str, asset: &Asset, start: i64, duration: i64, source: i64, played: f32, scale: f32) -> Clip {
        let mut content = nuzky_engine::edit::media(asset, Transform { scale, ..Transform::default() }, None);
        if let ClipContent::Media { source_in_us, speed, .. } = &mut content {
            (*source_in_us, *speed) = (source, played);
        }
        Clip::new(id.into(), start, duration, content)
    }

    fn lines(project: &Project, known: &Known) -> Vec<String> {
        let range = (0, project.duration_us());
        let samples = samples(project, known, range);
        timeline_lines(project, &Derived::default(), Path::new("/none"), known, &samples, range)
    }

    #[test]
    fn views_follow_cuts_speed_and_framing() {
        // The file shows one view for 10 s, then another.
        let asset = footage("talk", 20);
        let known = known(&asset, |t| if t < 10_000_000 { 40 } else { 200 });
        let whole = lines(&project(&asset, vec![clip("a", &asset, 0, 20_000_000, 0, 1.0, 1.0)]), &known);
        assert!(whole[0].starts_with("A 0-9.8: face 45,41,10,6;"), "{whole:?}");
        assert!(whole[1].starts_with("B 9.8-20: "), "{whole:?}");
        // From 6 s at double speed the views meet at 2 s; a later clip goes back to the first; filling 9:16 makes the
        // face three times as large and leaves no room beside the person, only over and under them.
        let fill = 1920.0 / (1080.0 * 1080.0 / 1920.0);
        let cut = vec![
            clip("a", &asset, 0, 5_000_000, 6_000_000, 2.0, fill),
            clip("b", &asset, 5_000_000, 3_000_000, 1_000_000, 1.0, fill),
        ];
        let cut = lines(&project(&asset, cut), &known);
        assert_eq!(cut.len(), 2, "{cut:?}");
        assert!(cut[0].contains("free 4,"), "{cut:?}");
        assert!(cut[0].starts_with("A 0-1.8 5-8: face 34,20,32,20;"), "{cut:?}");
        assert!(cut[1].starts_with("B "), "{cut:?}");
    }

    #[test]
    fn a_hand_that_reaches_out_is_told_from_a_body_that_stays() {
        let asset = footage("talk", 20);
        let mut known = known(&asset, |_| 40);
        for (t, look) in &mut known.0.get_mut("talk").unwrap().looks {
            if (8_000_000..9_000_000).contains(t) {
                let person = look.person.as_mut().unwrap();
                (person[12], person[13]) = (person[12] | 0b11, person[13] | 0b11);
            }
        }
        let found = lines(&project(&asset, vec![clip("a", &asset, 0, 20_000_000, 0, 1.0, 1.0)]), &known);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(found[1], "8-8.5 A a hand reaches to 6,60");
    }

    #[test]
    fn a_body_that_fills_the_picture_leaves_places_only_over_it() {
        let asset = footage("talk", 4);
        let mut known = known(&asset, |_| 40);
        let seen = known.0.get_mut("talk").unwrap();
        for look in seen.looks.values_mut() {
            look.person = Some([u16::MAX; GRID]);
            look.faces.as_mut().unwrap()[0].rect = [0.4, 0.1, 0.2, 0.3];
        }
        seen.looks.get_mut(&0).unwrap().sharp = 2.0;
        let lower_third = ("ACME".to_owned(), [0.3, 0.63, 0.4, 0.1]);
        seen.said.insert(0, Said { about: "A man talks".into(), texts: vec![lower_third], held: None });
        let fill = 1920.0 / (1080.0 * 1080.0 / 1920.0);
        let found = lines(&project(&asset, vec![clip("a", &asset, 0, 4_000_000, 0, 1.0, fill)]), &known);
        assert!(found[0].contains("free only over the body 4,42,79,17;"), "{found:?}");
        assert!(found[0].contains("reads \"ACME\""), "{found:?}");
    }

    #[test]
    fn moments_that_look_the_same_share_their_words() {
        let asset = footage("talk", 20);
        let mut known = known(&asset, |t| if t < 10_000_000 { 40 } else { 200 });
        let seen = known.0.get_mut("talk").unwrap();
        seen.said.insert(1_000_000, Said { about: "A man talks".into(), texts: Vec::new(), held: None });
        assert_eq!(known.said("talk", 9_000_000).map(|s| s.about.as_str()), Some("A man talks"));
        assert!(known.said("talk", 12_000_000).is_none());
        // Until every moment was seen, one not seen belongs to the view before it.
        known.0.get_mut("talk").unwrap().looks.retain(|t, _| t % 2_000_000 == 0);
        let whole = lines(&project(&asset, vec![clip("a", &asset, 0, 20_000_000, 0, 1.0, 1.0)]), &known);
        assert_eq!(whole.len(), 2, "{whole:?}");
    }

    #[test]
    fn a_file_not_seen_yet_gets_no_view_of_the_one_before_it() {
        let (seen, unseen) = (footage("talk", 10), footage("other", 10));
        let known = known(&seen, |_| 40);
        let clips =
            vec![clip("a", &seen, 0, 10_000_000, 0, 1.0, 1.0), clip("b", &unseen, 10_000_000, 10_000_000, 0, 1.0, 1.0)];
        let mut project = project(&seen, clips);
        project.assets.push(unseen);
        let found = lines(&project, &known);
        assert!(found.len() == 1 && found[0].starts_with("A 0-10: "), "{found:?}");
    }

    #[test]
    fn a_part_is_told_as_in_the_whole() {
        let asset = footage("talk", 20);
        let mut known = known(&asset, |t| if t < 10_000_000 { 40 } else { 200 });
        let seen = known.0.get_mut("talk").unwrap();
        seen.looks.get_mut(&11_000_000).unwrap().sharp = 2.0;
        let title = ("ACME".to_owned(), [0.1, 0.1, 0.3, 0.1]);
        seen.said.insert(11_000_000, Said { about: "A man talks".into(), texts: vec![title], held: None });
        let project = project(&asset, vec![clip("a", &asset, 0, 20_000_000, 0, 1.0, 1.0)]);
        let samples = samples(&project, &known, (0, 20_000_000));
        let part = |range| timeline_lines(&project, &Derived::default(), Path::new("/none"), &known, &samples, range);
        let late = part((15_000_000, 18_000_000));
        assert!(late.len() == 1 && late[0].starts_with("B 15-18: "), "{late:?}");
        assert!(late[0].contains("reads \"ACME\"") && late[0].ends_with("A man talks"), "{late:?}");
        assert!(part((9_000_000, 9_100_000))[0].starts_with("A 9-9.1: "));
    }

    #[test]
    fn a_moving_camera_is_one_view_and_a_cut_is_two() {
        let still = look(40);
        let moving = Look { cells: vec![70; GRID * GRID * 3], drift: 20, ..still.clone() };
        assert!(!cut_between(0, &still, &moving), "the same colours elsewhere, while the camera moves");
        let calm = Look { drift: 0, ..moving };
        assert!(cut_between(0, &still, &calm), "another framing of the same room");
        let into_the_cut = Look { drift: 60, ..still.clone() };
        assert!(cut_between(0, &into_the_cut, &calm), "the look before the cut reaches over it");
        assert!(!cut_between(30, &into_the_cut, &calm), "a camera that comes to rest");
        assert!(cut_between(0, &still, &look(200)));
    }

    #[test]
    fn a_thing_put_down_is_a_change_and_a_moving_person_is_not() {
        let asset = footage("talk", 20);
        let mut known = known(&asset, |_| 40);
        for (t, look) in &mut known.0.get_mut("talk").unwrap().looks {
            // Four cells of the table from 10 s on, and a person whose cells never rest.
            for cell in [226, 227, 242, 243].into_iter().filter(|_| *t >= 10_000_000) {
                look.cells[cell * 3..cell * 3 + 3].fill(120);
            }
            for row in 3..GRID {
                look.cells[(row * GRID + 7) * 3] = 40 + ((t / 500_000 * 37 + row as i64 * 11) % 90) as u8;
            }
        }
        let found = lines(&project(&asset, vec![clip("a", &asset, 0, 20_000_000, 0, 1.0, 1.0)]), &known);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[1].starts_with("10 A changes around 19,64"), "{found:?}");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_tried_once_and_the_map_says_what_is_missing() {
        let asset = footage("gone", 5);
        let project = project(&asset, vec![clip("a", &asset, 0, 5_000_000, 0, 1.0, 1.0)]);
        let (cache, models) = (std::env::temp_dir().join(nuzky_engine::edit::new_id()), Path::new("/none"));
        assert!(!ready(&project, &cache, models));
        prepare(&project, &cache, models, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        assert!(ready(&project, &cache, models));
        let map = text(&project, &Derived::default(), &cache, models, None, false).unwrap();
        assert!(
            map.contains("missing: 10 of 10 moments not seen; cannot read gone.mp4; no face and person models"),
            "{map}"
        );
    }

    #[test]
    fn descriptions_are_cut_at_sentences_and_only_new_things_are_said_again() {
        assert_eq!(gist("A man sits. He wears a hat. A dog lies there.", 28), "A man sits. He wears a hat");
        assert_eq!(gist("A man is sitting behind a table", 14), "A man is…");
        let before = "A man is sitting behind a table. The man is wearing a black shirt.";
        assert_eq!(new_in("A man is sitting behind a black table.", before, 90), None);
        let now = "A man is sitting behind a table. There are blue gloves on his hands.";
        assert_eq!(new_in(now, before, 90).as_deref(), Some("There are blue gloves on his hands"));
    }

    #[test]
    fn a_pictures_writing_is_placed_whole_or_its_largest_part() {
        let canvas = Canvas { width: 1080, height: 1920, ..Project::new("map").canvas };
        let mut tweet = footage("tweet", 0);
        (tweet.width, tweet.height) = (1200, 675);
        let line = |text: &str, at| (text.to_owned(), at);
        // Whole, 80 % of the picture's width fills 92 % of the canvas's.
        let large =
            [line("Gloves saved my hands", [0.1, 0.3, 0.8, 0.09]), line("Best purchase", [0.1, 0.5, 0.5, 0.09])];
        assert_eq!(
            writing_placed(&canvas, &tweet, &large, None).as_deref(),
            Some("all its writing shows 63 px high at scale 1.15, x 0.00, y -0.05")
        );
        // Under a face in the upper middle there is room for all of it, cropped to its writing.
        let covering = writing_placed(&canvas, &tweet, &large, Some([300.0, 500.0, 780.0, 1000.0])).unwrap();
        assert!(
            covering.contains("y -0.05, over the speaker's face; clear of it 63 px high at scale 1.15"),
            "{covering}"
        );
        assert!(covering.ends_with("crop left 0.08, top 0.28, right 0.08, bottom 0.39"), "{covering}");
        let print = [line("a page of nothing but small print from edge to edge", [0.01, 0.1, 0.98, 0.01]); 1];
        let small = writing_placed(&canvas, &tweet, &print, None).unwrap();
        assert!(small.contains("too small for a phone, also in parts"), "{small}");
        assert!(small.ends_with("lie at left,top,right,bottom [0.010,0.100,0.990,0.110] of it"), "{small}");
        let mut article = footage("article", 0);
        (article.width, article.height) = (1000, 1400);
        let mut page = vec![line("Gloves reviewed today", [0.05, 0.1, 0.6, 0.06])];
        page.extend((0..20).map(|i| line("small print", [0.05, 0.3 + 0.03 * i as f32, 0.9, 0.012])));
        let placed = writing_placed(&canvas, &article, &page, None).unwrap();
        assert!(placed.contains("; its part \"Gloves reviewed today\" shows"), "{placed}");
        // A desktop page: the headline's three lines go together, the menu and the byline stay out.
        let mut desk = footage("desk", 0);
        (desk.width, desk.height) = (2880, 1800);
        let page = [
            line("VentureWire", [0.015, 0.02, 0.1, 0.027]),
            line("Newsletters", [0.363, 0.018, 0.06, 0.017]),
            line("Small open models now match last", [0.214, 0.149, 0.512, 0.047]),
            line("year's giants on coding tasks, new", [0.213, 0.207, 0.506, 0.05]),
            line("benchmark finds", [0.214, 0.262, 0.246, 0.045]),
            line("Jane Miller, December 12, 2026", [0.215, 0.327, 0.198, 0.02]),
            line("A new benchmark published on Friday shows that open", [0.214, 0.797, 0.559, 0.026]),
        ];
        let placed = writing_placed(&canvas, &desk, &page, None).unwrap();
        let headline =
            "\"Small open models now match last year's giants on coding tasks, new benchmark finds\" shows 57 px high";
        assert!(placed.contains(headline), "{placed}");
    }

    #[test]
    fn only_new_writing_is_read_out() {
        let logo = ("ACME".to_owned(), [0.8, 0.0, 0.2, 0.1]);
        let title = ("Visit us".to_owned(), [0.1, 0.8, 0.6, 0.1]);
        let mut told = BTreeSet::new();
        assert_eq!(reads(std::slice::from_ref(&logo), &[], &mut told).as_deref(), Some("reads \"ACME\""));
        assert_eq!(reads(&[logo.clone(), title], &[logo], &mut told).as_deref(), Some("reads \"Visit us\""));
    }
}
