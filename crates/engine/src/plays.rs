//! Whether this computer previews a video smoothly from its original, so it needs no preview proxy (`crate::proxy`).
//! What a file costs to decode depends on its codec, size, bit rate and distance between keyframes and on the
//! processor, so a second or two of the preview's own decoding is timed instead of guessing from the format.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::Project;
use crate::effects::transition_window;
use crate::media::VideoDecoder;
use crate::model::{AssetKind, Clip, ClipContent, TrackKind};
use crate::proxy::{PHONE, proxy_path, used};
use crate::worker::{Patience, VideoWorker};

/// The longest a jump to the last frame before a keyframe, which decodes everything since the keyframe before, may
/// take. A jump elsewhere takes about half of it on average, so dragging the playhead still shows over ten frames a
/// second.
const JUMP: Duration = Duration::from_millis(150);
/// The most of the time shown that decoding may take while playing, which leaves room for drawing, for the next clip
/// opening and for other work on the computer. Played backwards, frames are decoded in pieces ahead of their time.
const FORWARDS: f64 = 0.5;
const BACKWARDS: f64 = 0.75;
/// A try while other work holds the processor says too little about the video, so a failed one is repeated.
const TRIES: usize = 2;
/// With more videos at once than this a copy is made without trying.
const MOST_AT_ONCE: usize = 4;
/// Places in the video tried.
const SPOTS: i64 = 4;
const PLAYED_US: i64 = 1_000_000;
/// Keyframes further apart than this make jumps slow anywhere.
const KEYFRAMES_US: i64 = 10_000_000;
/// The preview is at most this long on its longer side.
const PREVIEW_SIDE: f64 = 1280.0;

/// What was found out about a file, kept beside the proxies and gone like them once unused for long.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    at_once: usize,
    /// Another Nuzky or processor may decode at another speed.
    nuzky: String,
    processors: usize,
}

fn found_path(cache_dir: &Path, source: &Path) -> PathBuf {
    proxy_path(cache_dir, source).with_extension("plays.json")
}

fn processors() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// Whether `source` was found to play smoothly with `at_once` videos decoded at once.
pub fn known(cache_dir: &Path, source: &Path, at_once: usize) -> bool {
    let path = found_path(cache_dir, source);
    let found = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Found>(&bytes).ok());
    found.is_some_and(|found| {
        found.at_once >= at_once && found.nuzky == env!("CARGO_PKG_VERSION") && found.processors == processors()
    }) && used(&path)
}

/// Why a try failed: `Slow` may pass on a quieter processor, `Always` will not.
enum Fail {
    Slow(anyhow::Error),
    Always(anyhow::Error),
}

/// Tries whether the preview plays `source` smoothly, forwards, backwards and in jumps, while `at_once` videos like it
/// are decoded at once, and keeps a yes for `known`. No when it cannot tell, and always on a phone, where a short try
/// says nothing about heat and battery.
pub fn smoothly(cache_dir: &Path, source: &Path, at_once: usize, stop: &AtomicBool) -> bool {
    if PHONE || at_once > MOST_AT_ONCE {
        return false;
    }
    let mut smooth = false;
    for _ in 0..TRIES {
        match try_out(source, at_once, stop) {
            Ok(()) => {
                smooth = true;
                break;
            }
            Err(Fail::Slow(why)) => {
                log::info!("{} needs a preview copy with {at_once} at once: {why:#}", source.display());
            }
            Err(Fail::Always(why)) => {
                log::info!("{} needs a preview copy with {at_once} at once: {why:#}", source.display());
                break;
            }
        }
    }
    smooth && keep(cache_dir, source, at_once).inspect_err(|e| log::warn!("Cannot keep how it plays: {e:#}")).is_ok()
}

fn keep(cache_dir: &Path, source: &Path, at_once: usize) -> Result<()> {
    let path = found_path(cache_dir, source);
    std::fs::create_dir_all(path.parent().context("No cache folder")?)?;
    let found = Found { at_once, nuzky: env!("CARGO_PKG_VERSION").into(), processors: processors() };
    Ok(std::fs::write(path, serde_json::to_vec(&found)?)?)
}

/// Errs with what was too slow, or why a copy is certain.
fn try_out(source: &Path, at_once: usize, stop: &AtomicBool) -> std::result::Result<(), Fail> {
    let mut file = VideoDecoder::open(source).map_err(Fail::Always)?;
    let (w, h) = file.source_size();
    let scale = (PREVIEW_SIDE / f64::from(w.max(h).max(1))).min(1.0);
    let size = ((f64::from(w) * scale) as u32, (f64::from(h) * scale) as u32);
    let (duration, frame) = (file.duration_us(), file.frame_duration_us.max(1));
    let spots = (0..SPOTS)
        .map(|i| last_before_keyframe(&mut file, duration * (i * 2 + 1) / (SPOTS * 2), duration))
        .collect::<std::result::Result<Vec<_>, Fail>>()?;
    let ended = AtomicBool::new(false);
    let one = |shift: usize| -> std::result::Result<(), Fail> {
        let mut worker = VideoWorker::spawn_for_seeking(source.to_owned());
        let mut get =
            |t: i64, playing: bool, backward: bool, within: Duration| -> std::result::Result<Duration, Fail> {
                if stop.load(Ordering::Relaxed) {
                    return Err(Fail::Always(anyhow::anyhow!("Stopped")));
                }
                let started = Instant::now();
                let patience = Patience { stop: &ended, within: Some(within) };
                let got = worker.get(t, size, playing, Some(patience), backward);
                if stop.load(Ordering::Relaxed) {
                    return Err(Fail::Always(anyhow::anyhow!("Stopped")));
                }
                if let Some(error) = worker.error() {
                    return Err(Fail::Always(anyhow::anyhow!("{error}")));
                }
                match got {
                    Ok(Some(_)) => Ok(started.elapsed()),
                    _ => Err(Fail::Slow(anyhow::anyhow!("the frame at {t} us took over {} ms", within.as_millis()))),
                }
            };
        const OPENING: Duration = Duration::from_millis(1500);
        get(0, false, false, OPENING)?;
        for i in 0..spots.len() {
            get(spots[(i + shift) % spots.len()], false, false, JUMP)?;
        }
        let played = PLAYED_US.min(duration);
        let from = spots[shift % spots.len()].min(duration - played);
        let mut play = |backward: bool, share: f64| -> std::result::Result<(), Fail> {
            let limit = Duration::from_micros(played as u64).mul_f64(share).max(JUMP);
            let started = Instant::now();
            for i in 0..played / frame {
                let t = if backward { from + played - 1 - i * frame } else { from + i * frame };
                get(t, true, backward, limit.saturating_sub(started.elapsed()))?;
            }
            Ok(())
        };
        play(false, FORWARDS)?;
        play(true, BACKWARDS)
    };
    std::thread::scope(|scope| {
        let (one, ended) = (&one, &ended);
        let run = move |shift| one(shift).inspect_err(|_| ended.store(true, Ordering::Relaxed));
        let tries: Vec<_> = (0..at_once.max(1)).map(|shift| scope.spawn(move || run(shift))).collect();
        let results: Vec<_> = tries
            .into_iter()
            .map(|t| t.join().unwrap_or_else(|_| Err(Fail::Always(anyhow::anyhow!("Decoding panicked")))))
            .collect();
        let mut first: std::result::Result<(), Fail> = Ok(());
        for result in results {
            match result {
                Ok(()) => {}
                Err(Fail::Always(e)) => return Err(Fail::Always(e)),
                Err(Fail::Slow(e)) => {
                    if first.is_ok() {
                        first = Err(Fail::Slow(e));
                    }
                }
            }
        }
        first
    })
}

/// The time just before the keyframe after the one at or before `t_us`.
fn last_before_keyframe(file: &mut VideoDecoder, t_us: i64, duration: i64) -> std::result::Result<i64, Fail> {
    let unknown = || Fail::Always(anyhow::anyhow!("The file does not say where its keyframes are"));
    let keyframe = file.keyframe_at(t_us).ok_or_else(unknown)?;
    let mut at = t_us;
    while at < duration {
        at += 250_000;
        let next = file.keyframe_at(at.min(duration)).ok_or_else(unknown)?;
        if next > keyframe {
            return Ok(next - 1);
        }
        if at - keyframe > KEYFRAMES_US {
            return Err(Fail::Always(anyhow::anyhow!("its keyframes are over {} s apart", KEYFRAMES_US / 1_000_000)));
        }
    }
    Ok((duration - 1).max(0))
}

/// How many videos the preview decodes at once at most where each asset shows, by its id: those over each other or in a
/// transition, and more than are tried where one plays faster than recorded.
pub fn at_once(project: &Project) -> HashMap<&str, usize> {
    let mut shown: Vec<(i64, i64, usize, &str)> = Vec::new();
    for track in project.tracks.iter().filter(|track| track.kind == TrackKind::Video && !track.hidden) {
        let main = track.id == crate::edit::MAIN_TRACK;
        let window = |clip: &Clip| transition_window(clip).filter(|_| main);
        for (i, clip) in track.clips.iter().enumerate() {
            let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
            if project.asset(asset_id).is_none_or(|asset| asset.kind != AssetKind::Video) {
                continue;
            }
            let from = window(clip).map_or(clip.start_us, |w| w.0);
            let to = track.clips.get(i + 1).and_then(window).map_or(clip.end_us(), |w| w.1.max(clip.end_us()));
            shown.push((from, to, decoders(clip), asset_id));
        }
    }
    let mut most = HashMap::new();
    for &(at, ..) in &shown {
        let there = || shown.iter().filter(|(from, to, ..)| (*from..*to).contains(&at));
        let sum = there().map(|(.., decoders, _)| decoders).sum::<usize>();
        for (.., asset) in there() {
            let most = most.entry(*asset).or_insert(1);
            *most = sum.max(*most);
        }
    }
    most
}

/// One, or too many to try where `clip` plays faster than recorded or on a ramp: only normal speed is tried.
fn decoders(clip: &Clip) -> usize {
    let faster = matches!(&clip.content, ClipContent::Media { speed, ramp, .. } if *speed > 1.0 || !ramp.is_empty());
    if faster { MOST_AT_ONCE + 1 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counted too low, videos over each other would stutter without a copy.
    #[test]
    fn videos_shown_together_and_played_faster_count_at_once() {
        let mut project = Project::new("x");
        let project: Project = {
            let media = |id: &str, start: i64, speed: f32| {
                serde_json::json!({"id": format!("{id}{start}"), "startUs": start, "durationUs": 1_000_000, "content": {
                    "type": "media", "assetId": id, "sourceInUs": 0, "volume": 1.0, "speed": speed,
                    "transform": {"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0, "opacity": 1.0}}})
            };
            let clip = |value| serde_json::from_value::<Clip>(value).unwrap();
            for id in ["alone", "below", "over", "fast"] {
                project.assets.push(crate::model::Asset {
                    id: id.into(),
                    kind: AssetKind::Video,
                    ..Default::default()
                });
            }
            let mut over = project.tracks[0].clone();
            (over.id, over.kind, over.hidden) = ("over".into(), TrackKind::Video, false);
            let main = project.tracks.iter_mut().find(|track| track.id == crate::edit::MAIN_TRACK).unwrap();
            main.clips = vec![clip(media("alone", 0, 1.0)), clip(media("below", 1_000_000, 1.0))];
            over.clips = vec![clip(media("over", 1_500_000, 1.0)), clip(media("fast", 5_000_000, 1.5))];
            let mut hidden = over.clone();
            (hidden.id, hidden.hidden) = ("hidden".into(), true);
            project.tracks.extend([over, hidden]);
            project
        };
        let at_once = at_once(&project);
        assert_eq!(["alone", "below", "over", "fast"].map(|id| at_once[id]), [1, 2, 2, MOST_AT_ONCE + 1]);
    }
}
