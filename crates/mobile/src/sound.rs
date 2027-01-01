//! The project's sound: the beat of a song and cutting to it, voice settings, voiceovers
//! recorded on the phone, credits, lost files, sounds made by AI and where the sound library searches.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use anyhow::{Error, Result, ensure};
use nuzky_core::beats::{self, BeatCuts, Rhythm};
use nuzky_core::voiceover::Recorder;
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Asset, AssetKind};
use nuzky_mcp::sounds::{self, Kind, Maker, MakerName};
use nuzky_session::Expect;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::media::{self, Target};
use crate::open::Open;
use crate::vision::{self, Opened};
use crate::{emit, jobs, said};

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
        "soundPrices" => Ok(prices()),
        "makeSound" => make_sound(args),
        "soundSettings" => Ok(json!(nuzky_core::sounds::settings())),
        "setSoundSettings" => {
            let key = args.maybe_text("key").map(str::to_owned);
            nuzky_core::sounds::set_settings(args.flag("freesound"), key).map(|settings| json!(settings))
        }
        _ => return None,
    })
}

/// The lengths the shell offers for a made sound, in seconds.
const EFFECT_LENGTHS: [f64; 4] = [2.0, 5.0, 10.0, 30.0];
const MUSIC_LENGTHS: [f64; 3] = [30.0, 60.0, 120.0];

/// About how many dollars each length of each kind of sound costs at OpenRouter, with the company whose AI makes it there,
/// and at ElevenLabs.
fn prices() -> Value {
    let of = |kind: Kind, lengths: &[f64]| {
        let music = kind == Kind::Music;
        let costs = |dollars: &dyn Fn(f64) -> f64| {
            let price = |&seconds: &f64| json!({ "seconds": seconds, "dollars": dollars(seconds) });
            lengths.iter().map(price).collect::<Vec<_>>()
        };
        json!({
            "openrouter": {
                "company": nuzky_agent::sound_company(music),
                "lengths": costs(&|seconds| nuzky_agent::sound_dollars(music, seconds)),
            },
            "elevenlabs": {
                "company": "ElevenLabs",
                "lengths": costs(&|seconds| sounds::elevenlabs_price(kind, seconds)),
            },
        })
    };
    json!({ "effect": of(Kind::Effect, &EFFECT_LENGTHS), "music": of(Kind::Music, &MUSIC_LENGTHS) })
}

/// Makes one sound at a time into the library. It belongs to no project, so it goes on when the open one closes.
fn make_sound(args: &Args) -> Result<Value> {
    let (description, kind, seconds) = (args.text("description")?, args.read("kind")?, args.read("seconds")?);
    let maker = match args.read::<MakerName>("maker")? {
        MakerName::ElevenLabs => Maker::ElevenLabs,
        _ => crate::ai::sounds()?,
    };
    let work = move |cancel: &_, _: jobs::Report| Ok(json!(sounds::make(&description, kind, seconds, &maker, cancel)?));
    jobs::spawn_as("makeSound".into(), format!("makeSound:{}", new_id()), "makeSound", work, || {})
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
        "splitSound" => split_sound,
        "stemsMissing" => stems_missing,
        "relink" => relink,
        "voiceoverStart" => voiceover_start,
        // Another project open by now still ends the take, which then waits for its own.
        "voiceoverStop" => return Some(voiceover_stop(args, open, cache)),
        "previewMuted" => preview_muted,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| work(args, open, cache)))
}

/// Splits the sound of the clips `clipIds` into clips of the voice and the background, as one undo step once their files
/// are split, getting the model first when it is not there.
fn split_sound(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    const KIND: &str = "split-sound";
    nuzky_engine::stems::available()?;
    nuzky_vision::runtime::require()?;
    let clip_ids: Vec<String> = args.read("clipIds")?;
    let (view, cache) = (open.host.session.state()?, cache.to_path_buf());
    let opened = Opened::of(open.host.clone());
    let work = move |cancel: &AtomicBool, report: jobs::Report| {
        let called = nuzky_core::vision::set_label(Some("separation"));
        vision::get(nuzky_vision::models::SEPARATION, called, cancel, report)?;
        let report = &mut |part, phase: Option<&str>| report(part, phase.unwrap_or_default());
        let (step, clips) = nuzky_core::split::split_sound(&opened, &view, &clip_ids, &cache, cancel, report)?;
        Ok(json!({ "revision": step.revision, "clips": clips }))
    };
    jobs::spawn_as(KIND.into(), format!("{KIND}:{}", new_id()), KIND, work, || {})
}

/// The files whose clips play the voice or the background alone and that are not split on this phone yet.
fn stems_missing(_: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let project = open.project()?;
    Ok(json!(nuzky_engine::stems::missing(cache, &project).iter().map(|asset| &asset.id).collect::<Vec<_>>()))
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
/// it, as one undo step. The job ends with the project after it and the media found, the picked one first. A file that
/// is another recording changes nothing until `sure`: the job then ends with that file as `other`.
fn relink(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let (host, project, epoch) = (open.host.clone(), open.project()?, owned_epoch(args));
    let (asset_id, path, sure) = (args.text("assetId")?, PathBuf::from(args.text("path")?), args.flag("sure"));
    jobs::spawn("relink", move |_, _| {
        let assets = nuzky_session::relink(&project, &asset_id, &path)?;
        if let (false, Some(lost), Some(picked)) = (sure, project.asset(&asset_id), assets.first())
            && another(lost, picked)
        {
            return Ok(json!({ "other": picked }));
        }
        let relinked: Vec<String> = assets.iter().map(|a| a.id.clone()).collect();
        let snapshot =
            media::place(&host, epoch.as_deref(), vec![EditCmd::RelinkAssets { assets }], Expect::default())?;
        Ok(json!({ "snapshot": snapshot, "relinked": relinked }))
    })
}

/// Whether a picked file has another length or shape than the lost one, as a copy Photos made smaller has not.
fn another(lost: &Asset, picked: &Asset) -> bool {
    let shape = |a: &Asset| a.width as f64 / a.height.max(1) as f64;
    let timed = lost.kind != AssetKind::Image && (lost.duration_us - picked.duration_us).abs() > 500_000;
    timed || (lost.kind != AssetKind::Audio && (shape(lost) - shape(picked)).abs() > 0.02 * shape(lost))
}

/// Finds the beat of the song under `clipId` as a job, or answers null when it is known. Asked again while it listens,
/// it answers the same job.
fn find_beats(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    static FINDING: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    let asset = beats::song(&open.project()?, &args.text("clipId")?).map_err(said(beats::explain))?;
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
    jobs::spawn("beatPlans", move |_, _| Ok(json!(beats::plans(&BEATS, &host, &clip).map_err(said(beats::explain))?)))
}

fn cut_to_beat(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let (host, clip) = (open.host.clone(), args.text("clipId")?);
    let (rhythm, keep): (Rhythm, bool) = (args.read("rhythm")?, args.flag("keepVideoSound"));
    jobs::spawn("cutToBeat", move |_, _| {
        ensure!(crate::is_open(&host), "EPOCH_CHANGED: another project is open now");
        let cut = beats::cut(&BEATS, &host, &clip, rhythm, keep).map_err(said(beats::explain))?;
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
        Ok(json!(project.clip(&clip_id).and_then(|clip| nuzky_engine::audio::match_gain_db(&cache, &project, clip))))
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
    RECORDER.start(args.int("startUs")?, open.path.clone(), open.host.session.timeline().0).map_err(Error::msg)?;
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
        let add = |edits, there| media::place(&host, epoch.as_deref(), edits, there).map_err(failed);
        Ok(json!(RECORDER.settle(take, keep, &path, assets, add).map_err(Error::msg)?))
    })
}
