//! The project's sound: its preparation for playback, the beat of a song and cutting to it, voice settings, voiceovers
//! recorded on the phone, credits, lost files and where the sound library searches.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Error, Result, anyhow, ensure};
use nuzky_core::beats::{self, BeatCuts, Rhythm};
use nuzky_core::prepare::{self, Sound};
use nuzky_core::voiceover::Recorder;
use nuzky_engine::audio::Chain;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project};
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::media::{self, Target};
use crate::open::Open;
use crate::{APP, App, emit, jobs};

pub const AREA: Area = Area { free, app: |_, _, _| None, project };

/// The beats found and the last cut, until Nuzky quits.
static BEATS: LazyLock<BeatCuts> = LazyLock::new(BeatCuts::default);
static RECORDER: LazyLock<Recorder> = LazyLock::new(Recorder::default);

/// A phone's microphone that gives nothing for this long was taken by a call or another app.
const MIC_SILENCE: Duration = Duration::from_millis(1500);

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "voiceoverOpen" => RECORDER
            .open(
                |level| emit("micLevel", &json!(level), &[]),
                || emit("micLost", &Value::Null, &[]),
                Some(MIC_SILENCE),
            )
            .map(|_| json!(RECORDER.state()))
            .map_err(Error::msg),
        "voiceoverClose" => {
            RECORDER.close();
            Ok(Value::Null)
        }
        "voiceoverState" => Ok(json!(RECORDER.state())),
        "soundSettings" => Ok(json!(nuzky_core::sounds::settings())),
        "setSoundSettings" => {
            let key = args.maybe_text("key").map(str::to_owned);
            nuzky_core::sounds::set_settings(args.flag("freesound"), key).map(|settings| json!(settings))
        }
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let work = match method {
        "addSound" => add_sound,
        "credits" => credits,
        "findBeats" => find_beats,
        "beatPlans" => beat_plans,
        "cutToBeat" => cut_to_beat,
        "matchGain" => match_gain,
        "soundOnlyIn" => sound_only_in,
        "relink" => relink,
        "voiceoverStart" => voiceover_start,
        // Another project open by now still ends the take, which then waits for its own.
        "voiceoverStop" => return Some(voiceover_stop(args, open, cache)),
        "previewMuted" => preview_muted,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| work(args, open, cache)))
}

fn add_sound(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let target = match args.maybe_text("clipId") {
        Some(clip) => Target::Clip(clip.to_owned()),
        None => Target::At(args.int("startUs")?),
    };
    media::add_sound(open.host.clone(), owned_epoch(args), args.text("id")?, target, cache.to_path_buf())
}

fn owned_epoch(args: &Args) -> Option<String> {
    args.epoch().map(str::to_owned)
}

/// The credits the video's description needs, as an export writes them beside it, or null.
fn credits(_: &Args, open: &Open, _: &Path) -> Result<Value> {
    Ok(json!(nuzky_engine::credits::credits(&open.project()?)))
}

/// Points lost media at the file the user picked, and the project's other lost media at files of their names beside
/// it, as one undo step. The job ends with the project after it and the media found, the picked one first.
fn relink(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let (host, project, epoch) = (open.host.clone(), open.project()?, owned_epoch(args));
    let (asset_id, path) = (args.text("assetId")?, PathBuf::from(args.text("path")?));
    jobs::spawn("relink", move |_, _| {
        let assets = nuzky_session::relink(&project, &asset_id, &path)?;
        let relinked: Vec<String> = assets.iter().map(|a| a.id.clone()).collect();
        let snapshot = media::place(&host, epoch.as_deref(), vec![EditCmd::RelinkAssets { assets }])?;
        Ok(json!({ "snapshot": snapshot, "relinked": relinked }))
    })
}

fn said(error: Error) -> Error {
    anyhow!(beats::explain(error))
}

/// Finds the beat of the song under `clipId` as a job, or answers null when it is known. Asked again while it listens,
/// it answers the same job.
fn find_beats(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    static FINDING: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    let asset = beats::song(&open.project()?, &args.text("clipId")?).map_err(said)?;
    if BEATS.beats(cache, &asset).is_some() {
        return Ok(Value::Null);
    }
    let mut finding = FINDING.lock().unwrap();
    let running = |id: &String| jobs::JOBS.lock().unwrap().get(id).is_some_and(|stop| !stop.load(Ordering::Relaxed));
    if let Some(id) = finding.get(&asset.path).filter(|id| running(id)) {
        return Ok(json!(id));
    }
    let cache = cache.to_path_buf();
    let path = asset.path.clone();
    let id = jobs::spawn("beats", move |cancel, report| {
        let progress = |p| {
            report(p, "Finding the beat");
            jobs::check(cancel)
        };
        let found = beats::find(&cache, &asset, progress, || cancel.load(Ordering::Relaxed))?;
        jobs::check(cancel)?;
        BEATS.remember(&cache, &asset, found);
        Ok(Value::Null)
    })?;
    finding.insert(path, id.as_str().unwrap_or_default().to_owned());
    Ok(id)
}

/// What each rhythm would cut, or null while the song's beat is not known. A job, as it plans three cuts.
fn beat_plans(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let (host, clip) = (open.host.clone(), args.text("clipId")?);
    jobs::spawn("beatPlans", move |_, _| Ok(json!(beats::plans(&BEATS, &host, &clip).map_err(said)?)))
}

fn cut_to_beat(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let (host, clip) = (open.host.clone(), args.text("clipId")?);
    let (rhythm, keep): (Rhythm, bool) = (args.read("rhythm")?, args.flag("keepVideoSound"));
    jobs::spawn("cutToBeat", move |_, _| {
        ensure!(crate::is_open(&host), "EPOCH_CHANGED: another project is open now");
        let cut = beats::cut(&BEATS, &host, &clip, rhythm, keep).map_err(said)?;
        Ok(json!({
            "snapshot": host.session.snapshot(vec![clip], None)?,
            "clips": cut.clips, "repeated": cut.repeated, "captionsRemoved": cut.captions_removed,
        }))
    })
}

/// The gain Match loudness gives a clip in dB, or null until its file is measured.
fn match_gain(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (project, clip_id, cache) = (open.project()?, args.text("clipId")?, cache.to_path_buf());
    jobs::spawn("matchGain", move |_, _| {
        let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == clip_id);
        Ok(json!(clip.and_then(|clip| nuzky_engine::audio::match_gain_db(&cache, &project, clip))))
    })
}

/// The side that has all of a file's sound, when a microphone recorded on one side only, or null.
fn sound_only_in(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (project, asset_id, cache) = (open.project()?, args.text("assetId")?, cache.to_path_buf());
    jobs::spawn("soundOnlyIn", move |_, _| {
        Ok(json!(project.asset(&asset_id).and_then(|asset| nuzky_engine::audio::sound_only_in(&cache, asset))))
    })
}

fn preview_muted(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    open.mute(args.flag("on"));
    Ok(Value::Null)
}

/// Starts writing what the microphone hears, to go on the timeline at `startUs`.
fn voiceover_start(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    RECORDER.start(args.int("startUs")?, open.path.clone()).map_err(Error::msg)?;
    Ok(Value::Null)
}

/// Stops the take at once. The job ends with the project after it, or null when the take was deleted, which `keep`
/// off does. A take the project refuses waits for another stop.
fn voiceover_stop(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let take = RECORDER.end();
    let (host, path, epoch, keep) = (open.host.clone(), open.path.clone(), owned_epoch(args), args.flag("keep"));
    jobs::spawn("voiceover", move |_, _| {
        let failed = |error: Error| format!("{error:#}");
        let assets = || Ok(host.session.state().map_err(failed)?.project.assets);
        let add = |edits| media::place(&host, epoch.as_deref(), edits).map_err(failed);
        Ok(json!(RECORDER.settle(take, keep, &path, assets, add).map_err(Error::msg)?))
    })
}

/// The sound caches that could not be made, not tried again until Nuzky starts again.
static FAILED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

/// Prepares the sound of the project's files for playback, export and waveforms, and what its clips' voice settings
/// play (`nuzky_core::prepare`), as a job per file and kind, `voice:<asset>:…`. Playback uses the plain sound until
/// they are made. Videos that are not on the timeline wait until they are, as their sound takes room on the phone.
pub fn prepare(project: &Project, cache: &Path) {
    let failed = FAILED.lock().unwrap().clone();
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let placed: HashSet<&str> = clips
        .filter_map(|clip| match &clip.content {
            ClipContent::Media { asset_id, .. } => Some(asset_id.as_str()),
            _ => None,
        })
        .collect();
    for (asset, path) in prepare::sound_to_decode(project, cache, &failed) {
        if asset.kind == AssetKind::Audio || placed.contains(asset.id.as_str()) {
            let plain = Chain { dereverb: false, clean_voice: false };
            make(None, asset, vec![(plain, path)], cache);
        }
    }
    for sound in Sound::ALL {
        for (asset, work) in sound.to_prepare(project, cache, &jobs::JOBS, &failed) {
            make(Some(sound), asset, work, cache);
        }
    }
}

/// Makes the caches `work` of one file, those of `sound` or its plain sound, then looks at the open project again, as
/// measuring follows the sound it measures. A step no clip needs any more is left out or stops.
fn make(sound: Option<Sound>, asset: Asset, work: Vec<(Chain, PathBuf)>, cache: &Path) {
    let (kind, phase) = sound.map_or(("audio", "Preparing sound"), |s| (s.kind(), s.label()));
    let (key, id) = (format!("{kind}:{}", asset.id), format!("{kind}:{}:{}", asset.id, new_id()));
    let cache = cache.to_path_buf();
    let steps = move |cancel: &AtomicBool, report: jobs::Report| {
        let needed = |chain: &Chain| {
            let Some(sound) = sound else { return true };
            open_project().is_some_and(|(project, _)| {
                sound.wanted(&project).get(&asset.id).is_some_and(|chains| chains.contains(chain))
            })
        };
        for (index, (chain, output)) in work.iter().enumerate() {
            if !needed(chain) {
                continue;
            }
            let mut asked = Instant::now();
            let progress = |part: f32| {
                if asked.elapsed() > Duration::from_millis(500) {
                    asked = Instant::now();
                    if !needed(chain) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                report((index as f32 + part) / work.len() as f32, phase);
                jobs::check(cancel)
            };
            let made = match sound {
                Some(sound) => sound.step(chain, &cache, &asset, progress),
                None => chain.ensure(&cache, &asset, progress).map(|_| ()),
            };
            if made.is_err() && !cancel.load(Ordering::Relaxed) {
                FAILED.lock().unwrap().insert(output.clone());
            }
            made?;
        }
        Ok(Value::Null)
    };
    let again = || {
        if let Some((project, cache)) = open_project() {
            prepare(&project, &cache);
        }
    };
    jobs::spawn_as(key, id, kind, steps, again).ok();
}

fn open_project() -> Option<(Project, PathBuf)> {
    let guard = APP.lock().unwrap();
    let app: &App = guard.as_ref()?;
    Some((app.open.as_ref()?.project().ok()?, app.cache.clone()))
}
