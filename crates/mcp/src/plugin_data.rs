//! What a plugin's `needs` asks Nuzky to find in the sound: silences, loudness and beats, found by the same
//! analysis as the `analyze` tool, from the same prepared sound, and placed on the timeline through the clips that
//! play it. Every media clip whose file has sound counts, on every track, muted or not.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Result, bail, ensure};
use nuzky_analysis::{Beats, Range, SilenceParams};
use nuzky_engine::{
    Project,
    audio::{ensure_pcm, has_audio, pcm_path, us_to_samples},
    model::{Asset, Clip, ClipContent},
};
use serde_json::{Map, Value, json};

use crate::plugins::Need;

/// Every quiet stretch of 0.1 s or more, unpadded, so a plugin chooses its own length and margin.
const SILENCES: SilenceParams = SilenceParams { threshold_db: None, min_silence_us: 100_000, pad_us: 0 };
/// Results of a few dozen files beyond the open project's; each is small next to the sound it was found in.
const KEPT: usize = 64;
/// The most levels of one file; a longer one gets wider windows than the usual 0.1 s.
const MOST_LEVELS: i64 = 360_000;

enum Found {
    Silences(Vec<Range>),
    /// `dbfs` in steps of a tenth of a window or 10 ms, so a clip that starts or ends inside a window is measured by
    /// what it plays.
    Loudness {
        window_us: i64,
        step_us: i64,
        dbfs: Vec<f32>,
    },
    Beats(Beats),
}

/// By kind and prepared sound, whose name changes with the file (path, size, time), so a preview that runs again
/// after every change of its settings finds the sound once.
type Kept = HashMap<(Need, PathBuf), Arc<Found>>;
static FOUND: Mutex<Option<Kept>> = Mutex::new(None);

fn kept(need: Need, pcm: &Path) -> Option<Arc<Found>> {
    FOUND.lock().unwrap().as_ref()?.get(&(need, pcm.to_path_buf())).cloned()
}

fn keep(need: Need, pcm: PathBuf, found: Found) -> Arc<Found> {
    let found = Arc::new(found);
    let mut all = FOUND.lock().unwrap();
    all.get_or_insert_default().insert((need, pcm), found.clone());
    found
}

/// Once there are many results, forgets those of files the project does not play, never its own, so its previews
/// find them all.
fn forget_others(project: &HashSet<PathBuf>) {
    let mut all = FOUND.lock().unwrap();
    if let Some(all) = all.as_mut().filter(|all| all.len() > KEPT) {
        all.retain(|(_, pcm), _| project.contains(pcm));
    }
}

/// Each kind of `needs` beyond the words, by its name in `ctx`. `project` has the media's full paths. With `prepare`
/// it prepares sound that is not yet, reporting 0..1 to `progress`; without, it refuses with AUDIO_NOT_READY, as the
/// app's own job is still preparing it.
pub(crate) fn gather(
    project: &Project,
    cache: &Path,
    needs: &[Need],
    prepare: bool,
    cancel: &AtomicBool,
    progress: &dyn Fn(f32),
) -> Result<Map<String, Value>> {
    let needs: Vec<Need> = needs.iter().copied().filter(|need| *need != Need::Words).collect();
    let mut out = Map::new();
    if needs.is_empty() {
        return Ok(out);
    }
    let clips: Vec<(&str, &Clip, &Asset)> = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id.as_str(), clip)))
        .filter_map(|(track, clip)| {
            let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
            if clip.is_freeze() {
                return None;
            }
            Some((track, clip, project.asset(asset_id).filter(|asset| has_audio(asset))?))
        })
        .collect();
    let mut assets: Vec<&Asset> = Vec::new();
    for (_, _, asset) in &clips {
        if !assets.iter().any(|a| a.id == asset.id) {
            assets.push(asset);
        }
    }
    let stopped = || cancel.load(Ordering::Relaxed);
    forget_others(&assets.iter().map(|asset| pcm_path(cache, asset)).collect());
    let mut found: HashMap<(Need, &str), Arc<Found>> = HashMap::new();
    for (i, asset) in assets.iter().enumerate() {
        ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {} is missing; relink it", asset.name);
        let pcm = pcm_path(cache, asset);
        let part = |done: f32| progress((i as f32 + done) / assets.len() as f32);
        if !pcm.exists() {
            ensure!(
                prepare,
                "AUDIO_NOT_READY: Nuzky is still preparing the sound of {}. The preview follows once it is ready.",
                asset.name
            );
            ensure_pcm(cache, asset, |done| {
                ensure!(!stopped(), "CANCELLED: job cancelled");
                part(done * 0.9);
                Ok(())
            })?;
        }
        for &need in &needs {
            let result = match kept(need, &pcm) {
                Some(result) => result,
                None => {
                    let result = match need {
                        Need::Silences => {
                            Found::Silences(nuzky_analysis::silences_cancellable(asset, cache, SILENCES, stopped)?)
                        }
                        Need::Loudness => {
                            let window_us = (asset.duration_us / MOST_LEVELS + 1).max(100_000);
                            let step_us = (window_us / 10).max(10_000);
                            let dbfs = nuzky_analysis::loudness_cancellable(asset, cache, step_us, stopped)?;
                            Found::Loudness { window_us, step_us, dbfs }
                        }
                        Need::Beats => Found::Beats(nuzky_analysis::beats_cancellable(asset, cache, stopped)?),
                        Need::Words => unreachable!("words come from the transcript"),
                    };
                    ensure!(!stopped(), "CANCELLED: job cancelled");
                    keep(need, pcm.clone(), result)
                }
            };
            found.insert((need, asset.id.as_str()), result);
        }
        part(1.0);
    }
    for need in needs {
        let mut entries: Vec<Value> = Vec::new();
        for &(track, clip, asset) in &clips {
            let place = Place::of(track, clip, asset);
            match found[&(need, asset.id.as_str())].as_ref() {
                Found::Silences(ranges) => entries.extend(place.silences(ranges)),
                Found::Loudness { window_us, step_us, dbfs } => {
                    entries.push(place.loudness(*window_us, *step_us, dbfs))
                }
                Found::Beats(beats) => entries.push(place.beats(beats)),
            }
        }
        if need == Need::Silences {
            entries.sort_by_key(|range| (range["start_us"].as_i64(), range["end_us"].as_i64()));
        }
        let name = match need {
            Need::Silences => "silences",
            Need::Loudness => "loudness",
            Need::Beats => "beats",
            Need::Words => bail!("words come from the transcript"),
        };
        out.insert(name.into(), Value::Array(entries));
    }
    Ok(out)
}

/// Where a clip plays its file on the timeline.
struct Place<'a> {
    track: &'a str,
    clip: &'a Clip,
    asset: &'a str,
    source_in: i64,
    source_end: i64,
    speed: f64,
}

impl<'a> Place<'a> {
    fn of(track: &'a str, clip: &'a Clip, asset: &'a Asset) -> Self {
        let ClipContent::Media { source_in_us, speed, .. } = &clip.content else { unreachable!("a media clip") };
        let speed = *speed as f64;
        let source_end = *source_in_us + (clip.duration_us as f64 * speed).round() as i64;
        Place { track, clip, asset: &asset.id, source_in: *source_in_us, source_end, speed }
    }

    fn holds(&self, source_us: i64) -> bool {
        (self.source_in..self.source_end).contains(&source_us)
    }

    /// A time of the file on the timeline, kept within the clip, through its speed, ramp and direction.
    fn at(&self, source_us: i64) -> i64 {
        let offset = match nuzky_engine::retime::Retime::of(self.clip) {
            Some(map) => map.offset_of(source_us as f64),
            None => 0.0,
        };
        (self.clip.start_us + offset.round() as i64).clamp(self.clip.start_us, self.clip.end_us())
    }

    fn named(&self, mut value: Value) -> Value {
        value["clip_id"] = json!(self.clip.id);
        value["track_id"] = json!(self.track);
        value["asset_id"] = json!(self.asset);
        value
    }

    fn silences(&self, ranges: &[Range]) -> Vec<Value> {
        ranges
            .iter()
            .filter(|range| range.end_us > self.source_in && range.start_us < self.source_end)
            .map(|range| {
                let (a, b) = (self.at(range.start_us), self.at(range.end_us));
                (a.min(b), a.max(b))
            })
            .filter(|(start, end)| end > start)
            .map(|(start, end)| self.named(json!({"start_us": start, "end_us": end})))
            .collect()
    }

    /// Windows of the file from where the clip starts playing it, each the mean power of the steps it plays.
    fn loudness(&self, window_us: i64, step_us: i64, dbfs: &[f32]) -> Value {
        // The analysis measures whole samples, so a step of a long file is a little shorter than `step_us`.
        let step = us_to_samples(step_us).max(1);
        let mut windows = Vec::new();
        let mut start = self.source_in;
        while start < self.source_end {
            let end = (start + window_us).min(self.source_end);
            let (first, last) = (us_to_samples(start) / step, (us_to_samples(end) + step - 1) / step);
            let (first, last) = (first as usize, last as usize);
            let steps = &dbfs[first.min(dbfs.len())..last.min(dbfs.len())];
            if steps.is_empty() {
                break;
            }
            let power = steps.iter().map(|db| 10f64.powf(*db as f64 / 10.0)).sum::<f64>() / steps.len() as f64;
            // Played backwards, a window starts on the timeline where it ends in the file.
            windows.push((self.at(start).min(self.at(end)), (10.0 * power.log10()).max(-120.0) as f32));
            start = end;
        }
        windows.sort_by_key(|w| w.0);
        let (times, levels): (Vec<i64>, Vec<f32>) = windows.into_iter().unzip();
        self.named(json!({"start_us": self.clip.start_us, "end_us": self.clip.end_us(), "times_us": times,
            "dbfs": levels}))
    }

    fn beats(&self, beats: &Beats) -> Value {
        let heard: Vec<usize> = (0..beats.beats_us.len()).filter(|&i| self.holds(beats.beats_us[i])).collect();
        let times = |beats: &mut dyn Iterator<Item = i64>| {
            let mut times = beats.map(|t| self.at(t)).collect::<Vec<_>>();
            times.sort_unstable();
            times
        };
        let beats_us = times(&mut heard.iter().map(|&i| beats.beats_us[i]));
        let downbeats_us = times(
            &mut heard
                .iter()
                .filter(|&&i| (i as i64 - beats.first_downbeat as i64).rem_euclid(4) == 0)
                .map(|&i| beats.beats_us[i]),
        );
        let drops: Vec<Value> = beats
            .drops
            .iter()
            .filter(|drop| self.holds(drop.at_us))
            .map(|drop| json!({"at_us": self.at(drop.at_us), "rise_db": drop.rise_db}))
            .collect();
        // The section already playing where the clip starts counts from there.
        let playing = beats.sections.iter().rposition(|section| section.at_us <= self.source_in);
        let sections: Vec<Value> = beats
            .sections
            .iter()
            .enumerate()
            .filter(|(i, section)| Some(*i) == playing || self.holds(section.at_us))
            .map(|(_, section)| json!({"at_us": self.at(section.at_us), "level_db": section.level_db}))
            .collect();
        self.named(json!({
            "start_us": self.clip.start_us, "end_us": self.clip.end_us(),
            "bpm": beats.bpm * self.speed, "confidence": beats.confidence,
            "beats_us": beats_us, "downbeats_us": downbeats_us, "steady_from_us": self.at(beats.steady_from_us),
            "drops": drops, "sections": sections,
        }))
    }
}
