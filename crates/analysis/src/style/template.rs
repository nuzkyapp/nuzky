//! What a finished video teaches without the recording it was cut from: how often its picture changes and how, its
//! pauses, captions, zooms, cutaways, transitions, music, format and opening. Only what the video itself shows is
//! measured, and it is kept as numbers alone: nothing of its picture, sound or words, so a style taken from someone
//! else's video takes how it is edited and never what is in it.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Result, ensure};
use nuzky_engine::model::{Asset, AssetKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::learn::{
    Choice, Rule, caption_texts, clock, millis, percent, percentile, round_to, seconds, settings_block,
};
use super::picture::{CutFrames, Fit, Gray, MAX_CUT_US, Pair, SMALL_WIDTH, captions, decode_cut};
use super::{doc, pauses_between};
use crate::Word;

/// A frame differs from the one before by this many times the motion around it, and by at least `CUT_FLOOR` grey
/// levels on average, at a cut.
const CUT_RATIO: f32 = 3.0;
const CUT_FLOOR: f32 = 8.0;
/// Frames on either side whose changes are the motion a cut stands out from.
const MOTION_FRAMES: usize = 8;
/// Two changes of the picture closer than this are one.
const MIN_SHOT_US: i64 = 200_000;
/// Two pictures that fit each other this well, at some zoom and place, show the same thing.
const SAME: f32 = 0.75;
/// Without zooming, two frames this alike are one picture.
const ALIKE: f32 = 0.8;
/// A smaller change of size is no zoom.
const MIN_ZOOM: f32 = 1.05;
/// A dissolve's middle is compared with the frames this far before and after it.
const DISSOLVE_FRAMES: usize = 9;
/// Pictures the main one is compared with, the most seen first.
const COMPARED: usize = 12;
/// Another picture on screen in `ANGLE_SHOTS` shots or more, together at least this share of the time, is a second
/// camera rather than cutaways.
const ANGLE_SHARE: f64 = 0.25;
const ANGLE_SHOTS: usize = 3;
/// A shot this long is checked for a slow zoom from its start to its end.
const SLOW_SHOT_US: i64 = 1_500_000;
const LOUDNESS_WINDOW_US: i64 = 50_000;
/// Pauses this long carry what is under the voice.
const QUIET_PAUSE_US: i64 = 300_000;
/// Under this in the pauses, nothing plays under the voice.
const QUIET_DBFS: f64 = -50.0;
/// Under this, the beat is too irregular to name a tempo.
const BEAT_CONFIDENCE: f64 = 0.3;
const MIN_PAUSES: usize = 3;
/// Loudness windows without speech needed to hear what plays under it: a third of a second.
const MIN_QUIET: usize = 6;

/// What a finished video teaches, as rules EDIT.md can hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    /// The video's file name, without its folder.
    pub name: String,
    pub duration_us: i64,
    /// How much of it was measured: all of it, or its first five minutes.
    pub measured_us: i64,
    /// As the video shows, turned upright.
    pub width: u32,
    pub height: u32,
    pub numbers: Numbers,
    /// In the order EDIT.md holds them.
    pub rules: Vec<TemplateRule>,
    pub unmeasured: Vec<Unmeasured>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TemplateRule {
    /// Its heading without the hashes, as in `RULES`.
    pub title: String,
    pub summary: String,
    /// The section as EDIT.md holds it.
    pub text: String,
    pub settings: Vec<(String, String)>,
    pub choices: Vec<Choice>,
}

/// Something the video did not let Nuzky measure, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unmeasured {
    pub title: String,
    pub why: String,
}

/// The measurements the rules are written from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Numbers {
    pub shots: usize,
    pub cuts_per_minute: f64,
    pub median_shot_us: i64,
    pub mean_shot_us: i64,
    /// To another picture.
    pub hard_cuts: usize,
    /// Within the same picture.
    pub jump_cuts: usize,
    pub dissolves: usize,
    pub zoom_ins: usize,
    pub zoom_outs: usize,
    /// How much an instant zoom in enlarges the picture, the median.
    pub zoom_in_scale: Option<f64>,
    pub slow_zooms: usize,
    /// The share of the time away from the main picture, in short shots.
    pub cutaway_share: Option<f64>,
    pub cutaways: usize,
    pub median_cutaway_us: Option<i64>,
    /// Other pictures on screen long enough to be another camera.
    pub angles: usize,
    pub pauses: usize,
    pub median_pause_us: Option<i64>,
    pub p90_pause_us: Option<i64>,
    pub longest_pause_us: Option<i64>,
    pub speech_share: Option<f64>,
    pub words_per_minute: Option<f64>,
    pub captions: usize,
    pub caption_words: Option<usize>,
    pub caption_chars: Option<i64>,
    /// The middle of the captions, a share of the height from the top.
    pub caption_middle: Option<f64>,
    /// How much quieter than the voice the sound under it is.
    pub under_voice_db: Option<f64>,
    pub bpm: Option<f64>,
    pub first_word_us: Option<i64>,
    pub first_change_us: Option<i64>,
}

impl Template {
    /// The rules left after leaving out those named in `leave_out`.
    pub fn kept<'a>(&'a self, leave_out: &'a [String]) -> impl Iterator<Item = &'a TemplateRule> {
        self.rules.iter().filter(move |r| !leave_out.contains(&r.title))
    }

    /// The kept rules as rules of the style.
    pub fn style_rules(&self, leave_out: &[String]) -> Vec<Rule> {
        self.kept(leave_out)
            .filter_map(|r| {
                let heading = doc::rule_heading(&r.title)?;
                Some(Rule {
                    title: doc::title(heading),
                    summary: r.summary.clone(),
                    text: r.text.clone(),
                    settings: r.settings.clone(),
                    choices: r.choices.clone(),
                    moments: Vec::new(),
                })
            })
            .collect()
    }

    /// The kept rules for one project, as an agent reads them: what the template is, its Settings, then its rules.
    pub fn project_text(&self, leave_out: &[String]) -> String {
        let rules: Vec<&TemplateRule> = self.kept(leave_out).collect();
        let mut out = format!(
            "# Template: {}\n\nThis project is cut like {}, a finished video the user chose. For this project, follow these rules and numbers instead of the creator's style wherever both cover the same thing; the creator's own rules (Your rules) still win. Take only how it is edited: nothing of that video's picture, sound or words goes into this one.\n\n",
            self.name, self.name
        );
        let rows: Vec<&(String, String)> = rules.iter().flat_map(|r| &r.settings).collect();
        if !rows.is_empty() {
            out.push_str(&settings_block(rows));
        }
        for rule in rules {
            out.push_str(&rule.text);
        }
        out
    }
}

/// Measures the finished video `asset`, whose recognised words are `words` (none without speech). `progress` goes
/// from 0 to 1 over the picture, the slow part.
pub fn template(
    asset: &Asset,
    words: &[Word],
    cache: &Path,
    progress: &mut dyn FnMut(f32),
    cancelled: &dyn Fn() -> bool,
) -> Result<Template> {
    ensure!(asset.kind == AssetKind::Video, "NO_PICTURE: {} has no picture: choose a finished video", asset.name);
    let measured_us = asset.duration_us.min(MAX_CUT_US);
    let frames = decode_cut(asset, measured_us, progress, cancelled)?;
    ensure!(!frames.times.is_empty(), "NO_PICTURE: no frame of {} could be read", asset.name);
    let words: Vec<Word> = words.iter().filter(|w| w.start_us < measured_us).cloned().collect();
    let sound = if nuzky_engine::audio::has_audio(asset) {
        let levels = crate::loudness_cancellable(asset, cache, LOUDNESS_WINDOW_US, cancelled)?;
        let beats = crate::beats_cancellable(asset, cache, cancelled).ok();
        Some(Sound { levels, beats: beats.map(|b| (b.bpm, b.confidence)) })
    } else {
        None
    };
    ensure!(!cancelled(), "CANCELLED: measuring the video stopped");
    let (width, height) =
        if asset.rotation % 180 == 90 { (asset.height, asset.width) } else { (asset.width, asset.height) };
    let picture = measure_picture(&frames, measured_us);
    Ok(write(Facts {
        name: asset.name.clone(),
        duration_us: asset.duration_us,
        measured_us,
        width,
        height,
        picture,
        words: &words,
        sound,
    }))
}

struct Sound {
    /// dBFS of every `LOUDNESS_WINDOW_US`.
    levels: Vec<f32>,
    beats: Option<(f64, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Cut,
    Jump,
    /// How much larger the picture is after it.
    Zoom(f32),
    Dissolve,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    time_us: i64,
    kind: Kind,
}

/// What the picture does over the time measured.
#[derive(Debug, Default)]
struct PictureFacts {
    changes: Vec<Change>,
    /// Shot lengths, in order.
    shots: Vec<i64>,
    dissolve_us: Vec<i64>,
    slow_zooms: Vec<(i64, f32)>,
    /// Shots away from the main picture, outside other cameras: start and length.
    cutaways: Vec<(i64, i64)>,
    cutaway_share: Option<f64>,
    angles: usize,
    captions: Vec<super::Caption>,
    caption_band: Option<(f32, f32)>,
}

fn grey(frames: &CutFrames, f: usize) -> Gray {
    Gray { w: SMALL_WIDTH, h: frames.small_height, px: frames.small[f].iter().map(|&v| f32::from(v)).collect() }
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// Normalised cross-correlation of two frames over `rows`; with `c`, of `a` with the average of `b` and `c`.
fn ncc(a: &[u8], b: &[u8], c: Option<&[u8]>, rows: &[usize]) -> f32 {
    let (mut n, mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for &r in rows {
        for p in r * SMALL_WIDTH..(r + 1) * SMALL_WIDTH {
            let x = f64::from(a[p]);
            let y = match c {
                Some(c) => (f64::from(b[p]) + f64::from(c[p])) / 2.0,
                None => f64::from(b[p]),
            };
            n += 1.0;
            (sa, sb, saa, sbb, sab) = (sa + x, sb + y, saa + x * x, sbb + y * y, sab + x * y);
        }
    }
    if n == 0.0 {
        return 0.0;
    }
    let cov = sab - sa * sb / n;
    let var = ((saa - sa * sa / n) * (sbb - sb * sb / n)).max(1e-6);
    (cov / var.sqrt()) as f32
}

/// How well `after` shows `before` again, at whatever zoom and place fit best: the fit, its scale being how much
/// larger `after` shows it.
fn fit(before: &Gray, after: &Gray, keep_rows: &(dyn Fn(usize) -> bool + Sync)) -> Fit {
    // The search looks for the same or a larger picture, so a zoom out is a zoom in the other way.
    let inwards = Pair { cut: after, raw: before, fit: (1.0, 1.0), keep_rows }.search();
    let outwards = Pair { cut: before, raw: after, fit: (1.0, 1.0), keep_rows }.search();
    if outwards.score > inwards.score { Fit { scale: 1.0 / outwards.scale, ..outwards } } else { inwards }
}

fn kind_of(fit: Fit) -> Kind {
    if fit.score < SAME {
        Kind::Cut
    } else if fit.scale >= MIN_ZOOM || fit.scale <= 1.0 / MIN_ZOOM {
        Kind::Zoom(fit.scale)
    } else {
        Kind::Jump
    }
}

fn measure_picture(frames: &CutFrames, measured_us: i64) -> PictureFacts {
    let (captions, caption_band) = captions(frames);
    let keep_rows = |row: usize| {
        caption_band.is_none_or(|(top, bottom)| {
            let y = (row as f32 + 0.5) / frames.small_height as f32;
            y < top - 0.02 || y > bottom + 0.02
        })
    };
    let rows: Vec<usize> = (0..frames.small_height).filter(|&r| keep_rows(r)).collect();
    let n = frames.times.len();
    let frame_us = if n > 1 { (frames.times[n - 1] - frames.times[0]) / (n as i64 - 1) } else { 33_333 };
    let end_us = (frames.times[n - 1] + frame_us).min(measured_us.max(frames.times[n - 1] + 1));

    let d: Vec<f32> = (0..n)
        .map(|f| {
            if f == 0 {
                return 0.0;
            }
            let (a, b) = (&frames.small[f - 1], &frames.small[f]);
            let sum: u32 = rows
                .iter()
                .flat_map(|&r| r * SMALL_WIDTH..(r + 1) * SMALL_WIDTH)
                .map(|p| u32::from(a[p].abs_diff(b[p])))
                .sum();
            sum as f32 / (rows.len() * SMALL_WIDTH).max(1) as f32
        })
        .collect();

    // Cuts: a change far larger than the motion around it, the largest of a few frames.
    let mut cuts: Vec<usize> = Vec::new();
    for f in 1..n {
        let mut around: Vec<f32> = (f.saturating_sub(MOTION_FRAMES)..(f + MOTION_FRAMES + 1).min(n))
            .filter(|&k| k > 0 && (k + 1 < f || k > f + 1))
            .map(|k| d[k])
            .collect();
        let motion = median(&mut around);
        if d[f] < CUT_FLOOR || d[f] < CUT_RATIO * motion + 2.0 {
            continue;
        }
        if (f.saturating_sub(2)..(f + 3).min(n)).any(|k| k != f && d[k] > d[f]) {
            continue;
        }
        match cuts.last() {
            Some(&last) if frames.times[f] - frames.times[last] < MIN_SHOT_US => {
                if d[f] > d[last] {
                    cuts.pop();
                    cuts.push(f);
                }
            }
            _ => cuts.push(f),
        }
    }
    let keep_rows_sync = |row: usize| keep_rows(row);
    let kinds: Vec<Kind> =
        cuts.par_iter().map(|&f| kind_of(fit(&grey(frames, f - 1), &grey(frames, f), &keep_rows_sync))).collect();
    let mut changes: Vec<Change> =
        cuts.iter().zip(kinds).map(|(&f, kind)| Change { time_us: frames.times[f], kind }).collect();

    // Dissolves: a frame that is the average of the frames around it, which are two different pictures.
    let mut dissolve_frames: Vec<usize> = Vec::new();
    if n > 2 * DISSOLVE_FRAMES {
        for f in DISSOLVE_FRAMES..n - DISSOLVE_FRAMES {
            let (a, b) = (f - DISSOLVE_FRAMES, f + DISSOLVE_FRAMES);
            if cuts.iter().any(|&c| c > a && c <= b) {
                continue;
            }
            let (fa, fb, ff) = (&frames.small[a], &frames.small[b], &frames.small[f]);
            if ncc(fa, fb, None, &rows) > 0.5 {
                continue;
            }
            let blend = ncc(ff, fa, Some(fb), &rows);
            let near = ncc(ff, fa, None, &rows).max(ncc(ff, fb, None, &rows));
            if blend >= 0.93 && blend > near + 0.05 {
                dissolve_frames.push(f);
            }
        }
    }
    let mut dissolve_us = Vec::new();
    // A dissolve lasts while the picture keeps changing more than its own motion.
    let mut moving: Vec<f32> = d.iter().copied().filter(|&v| v > 0.0).collect();
    let baseline = (median(&mut moving) * 2.0).max(0.8);
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for f in dissolve_frames {
        match runs.last_mut() {
            Some(run) if f <= run.1 + 2 => run.1 = f,
            _ => runs.push((f, f)),
        }
    }
    for (first, last) in runs {
        let middle = (first + last) / 2;
        let mut from = middle;
        while from > 1 && d[from] > baseline {
            from -= 1;
        }
        let mut to = middle;
        while to + 1 < n && d[to + 1] > baseline {
            to += 1;
        }
        dissolve_us.push(frames.times[to] - frames.times[from]);
        changes.push(Change { time_us: frames.times[middle], kind: Kind::Dissolve });
    }
    changes.sort_by_key(|c| c.time_us);

    let mut bounds: Vec<i64> = vec![frames.times[0]];
    bounds.extend(changes.iter().map(|c| c.time_us));
    bounds.push(end_us);
    let shots: Vec<i64> = bounds.windows(2).map(|w| w[1] - w[0]).collect();
    let frame_at = |t: i64| frames.times.partition_point(|&x| x <= t).saturating_sub(1).min(n - 1);

    // Shots of the same picture, zoomed or not: first by how alike their middles are, then the pictures seen most
    // are compared at any zoom, so a punch-in is still the main picture.
    let middles: Vec<usize> = bounds.windows(2).map(|w| frame_at((w[0] + w[1]) / 2)).collect();
    let mut groups: Vec<(usize, i64, Vec<usize>)> = Vec::new();
    for (shot, &m) in middles.iter().enumerate() {
        let found =
            groups.iter().position(|(rep, ..)| ncc(&frames.small[m], &frames.small[*rep], None, &rows) >= ALIKE);
        match found {
            Some(g) => {
                groups[g].1 += shots[shot];
                groups[g].2.push(shot);
            }
            None => groups.push((m, shots[shot], vec![shot])),
        }
    }
    groups.sort_by(|a, b| b.1.cmp(&a.1).then(a.2[0].cmp(&b.2[0])));
    let mut merged: Vec<(usize, i64, Vec<usize>)> = Vec::new();
    for group in groups {
        let same = if merged.len() < COMPARED {
            merged
                .iter()
                .take(3)
                .position(|(rep, ..)| fit(&grey(frames, *rep), &grey(frames, group.0), &keep_rows_sync).score >= SAME)
        } else {
            None
        };
        match same {
            Some(g) => {
                merged[g].1 += group.1;
                merged[g].2.extend(group.2);
            }
            None => merged.push(group),
        }
    }
    let total: i64 = shots.iter().sum::<i64>().max(1);
    let main = merged.iter().enumerate().max_by_key(|(i, g)| (g.1, std::cmp::Reverse(*i))).map(|(i, _)| i);
    let mut cutaways = Vec::new();
    let mut angles = 0;
    let mut cutaway_share = None;
    let mut main_shots: Vec<usize> = Vec::new();
    if let Some(main) = main {
        main_shots = merged[main].2.clone();
        let mut away = 0;
        for (i, group) in merged.iter().enumerate() {
            if i == main {
                continue;
            }
            if group.2.len() >= ANGLE_SHOTS && group.1 as f64 / total as f64 >= ANGLE_SHARE {
                angles += 1;
                continue;
            }
            for &shot in &group.2 {
                cutaways.push((bounds[shot], shots[shot]));
                away += shots[shot];
            }
        }
        cutaways.sort_unstable();
        cutaway_share = Some(away as f64 / total as f64);
    }

    // Slow zooms: a shot of the main picture that ends larger or smaller than it starts, without a cut.
    let slow_zooms: Vec<(i64, f32)> = main_shots
        .par_iter()
        .filter(|&&shot| shots[shot] >= SLOW_SHOT_US)
        .filter_map(|&shot| {
            let (from, to) = (frame_at(bounds[shot] + 250_000), frame_at(bounds[shot + 1] - 250_000));
            match kind_of(fit(&grey(frames, from), &grey(frames, to), &keep_rows_sync)) {
                Kind::Zoom(scale) => Some((bounds[shot], scale)),
                _ => None,
            }
        })
        .collect();
    let mut slow_zooms = slow_zooms;
    slow_zooms.sort_by_key(|z| z.0);

    PictureFacts { changes, shots, dissolve_us, slow_zooms, cutaways, cutaway_share, angles, captions, caption_band }
}

struct Facts<'a> {
    name: String,
    duration_us: i64,
    measured_us: i64,
    width: u32,
    height: u32,
    picture: PictureFacts,
    words: &'a [Word],
    sound: Option<Sound>,
}

fn per_minute(count: usize, us: i64) -> f64 {
    count as f64 / (us.max(1) as f64 / 60e6)
}

fn rule(
    title: &str,
    summary: String,
    text: String,
    settings: Vec<(String, String)>,
    choices: Vec<Choice>,
) -> TemplateRule {
    let heading = doc::rule_heading(title).expect("a template's rules are rules of EDIT.md");
    TemplateRule { title: title.to_owned(), summary, text: format!("{heading}\n\n{text}\n\n"), settings, choices }
}

/// Up to four times of the video, spread over all of them, with what happened there.
fn moments(at: &[(i64, String)]) -> String {
    let shown: Vec<&(i64, String)> =
        if at.len() <= 4 { at.iter().collect() } else { (0..4).map(|i| &at[i * (at.len() - 1) / 3]).collect() };
    let mut out = String::new();
    for (time, what) in shown {
        let _ = write!(out, "\n- {} {what}", clock(*time));
    }
    if !out.is_empty() {
        out.insert_str(0, "\n\nTimes in the template video:");
    }
    out
}

fn ratio(width: u32, height: u32) -> String {
    let aspect = width.max(1) as f64 / height.max(1) as f64;
    [(9, 16), (16, 9), (1, 1), (4, 5), (3, 4), (4, 3), (21, 9)]
        .into_iter()
        .find(|(w, h)| (aspect / (*w as f64 / *h as f64) - 1.0).abs() < 0.02)
        .map_or_else(|| format!("{width}x{height}"), |(w, h)| format!("{w}:{h}"))
}

fn write(facts: Facts) -> Template {
    let Facts { name, duration_us, measured_us, width, height, picture, words, sound } = facts;
    let mut numbers = Numbers::default();
    let mut rules = Vec::new();
    let mut unmeasured = Vec::new();
    let mut missing = |title: &str, why: &str| unmeasured.push(Unmeasured { title: title.into(), why: why.into() });
    let measured =
        |us: i64| if measured_us < duration_us { format!(" over its first {}", clock(us)) } else { String::new() };
    let changes = &picture.changes;
    let count = |test: &dyn Fn(Kind) -> bool| changes.iter().filter(|c| test(c.kind)).count();
    numbers.shots = picture.shots.len();
    numbers.cuts_per_minute = per_minute(changes.len(), measured_us);
    numbers.median_shot_us = percentile(&picture.shots, 0.5);
    numbers.mean_shot_us = picture.shots.iter().sum::<i64>() / picture.shots.len().max(1) as i64;
    numbers.hard_cuts = count(&|k| k == Kind::Cut);
    numbers.jump_cuts = count(&|k| k == Kind::Jump);
    numbers.dissolves = count(&|k| k == Kind::Dissolve);
    numbers.zoom_ins = count(&|k| matches!(k, Kind::Zoom(s) if s > 1.0));
    numbers.zoom_outs = count(&|k| matches!(k, Kind::Zoom(s) if s < 1.0));
    numbers.slow_zooms = picture.slow_zooms.len();
    numbers.first_change_us = changes.first().map(|c| c.time_us);

    // Cuts.
    let per_min = numbers.cuts_per_minute;
    let mut kinds = Vec::new();
    for (n, one, many) in [
        (numbers.hard_cuts, "cut to another picture", "cuts to another picture"),
        (numbers.jump_cuts, "jump cut within the same picture", "jump cuts within the same picture"),
        (numbers.zoom_ins + numbers.zoom_outs, "zoom change", "zoom changes"),
        (numbers.dissolves, "dissolve", "dissolves"),
    ] {
        if n > 0 {
            kinds.push(format!("{n} {}", if n == 1 { one } else { many }));
        }
    }
    let angles = match picture.angles {
        0 => String::new(),
        1 => " It switches between its main picture and one other camera angle.".into(),
        n => format!(" It switches between its main picture and {n} other camera angles."),
    };
    let at: Vec<(i64, String)> = changes
        .iter()
        .map(|c| {
            let what = match c.kind {
                Kind::Cut => "cut to another picture".to_owned(),
                Kind::Jump => "jump cut".to_owned(),
                Kind::Zoom(s) => format!("zoom to {s:.2}x"),
                Kind::Dissolve => "dissolve".to_owned(),
            };
            (c.time_us, what)
        })
        .collect();
    let summary = if changes.is_empty() {
        "One shot, no cuts".to_owned()
    } else {
        format!("A new shot every {}", seconds(numbers.median_shot_us))
    };
    let text = if changes.is_empty() {
        format!(
            "The picture never cuts{}: one shot of {}. Keep cuts to what the speech needs.",
            measured(measured_us),
            seconds(measured_us)
        )
    } else {
        format!(
            "The picture changes {} times{}, {per_min:.1} a minute: {}. A shot lasts a median of {} and {} on average.{angles} Cut the speech so the picture changes about as often: shorten pauses, cut restarts, and change the zoom or cut away between cuts.{}",
            changes.len(),
            measured(measured_us),
            kinds.join(", "),
            seconds(numbers.median_shot_us),
            seconds(numbers.mean_shot_us),
            moments(&at)
        )
    };
    rules.push(rule(
        "Cuts",
        summary,
        text,
        vec![("Cuts per minute".into(), format!("{per_min:.1}"))],
        vec![Choice::number("Cuts per minute", format!("{per_min:.1}"), per_min, 0.5)],
    ));

    // Pauses and how much is spoken.
    let pauses: Vec<i64> = pauses_between(words).iter().map(|p| p.end_us - p.start_us).collect();
    if words.len() >= 2 {
        let talk: i64 = words.iter().map(|w| w.end_us - w.start_us).sum::<i64>()
            + words
                .windows(2)
                .map(|p| p[1].start_us - p[0].end_us)
                .filter(|&gap| (0..super::MIN_PAUSE_US).contains(&gap))
                .sum::<i64>();
        numbers.speech_share = Some(talk as f64 / measured_us.max(1) as f64);
        numbers.words_per_minute = Some(words.len() as f64 / (talk.max(1) as f64 / 60e6));
        numbers.first_word_us = words.first().map(|w| w.start_us);
    }
    if pauses.len() >= MIN_PAUSES {
        let (p50, p90, longest) = (percentile(&pauses, 0.5), percentile(&pauses, 0.9), percentile(&pauses, 1.0));
        numbers.pauses = pauses.len();
        (numbers.median_pause_us, numbers.p90_pause_us, numbers.longest_pause_us) =
            (Some(p50), Some(p90), Some(longest));
        let cap = round_to(p90, 10_000).clamp(100_000, 1_000_000);
        rules.push(rule(
            "Pauses",
            format!("Pauses at most {}", millis(cap)),
            format!(
                "Silences between words: {:.0} a minute, a median of {}, 90% at most {} and the longest {}. Speech fills {:.0}% of the video at {:.0} words a minute. Shorten every pause longer than {} to that length.",
                per_minute(pauses.len(), measured_us),
                millis(p50),
                millis(p90),
                millis(longest),
                numbers.speech_share.unwrap_or(0.0) * 100.0,
                numbers.words_per_minute.unwrap_or(0.0),
                millis(cap)
            ),
            vec![("edit_transcript shorten_pauses_us".into(), cap.to_string())],
            vec![Choice::number("Longest pause", millis(cap), cap as f64, 20_000.0)],
        ));
    } else if words.is_empty() {
        missing("Pauses", "No speech heard, so there are no pauses between words to measure.");
    } else {
        missing("Pauses", "Too few pauses between words to measure.");
    }

    // The opening.
    match (numbers.first_word_us, numbers.first_change_us) {
        (None, None) => missing("Opening", "No speech and no cut to time the opening by."),
        (word, change) => {
            let early = changes.iter().filter(|c| c.time_us < 3_000_000).count();
            let mut said = Vec::new();
            let mut summary = Vec::new();
            let mut choices = Vec::new();
            if let Some(word) = word {
                said.push(format!("Speech starts at {}", seconds(word)));
                summary.push(format!("talks from {}", seconds(word)));
                choices.push(Choice::number("Speech starts", seconds(word), word as f64 / 1e6, 0.3));
            }
            if let Some(change) = change {
                said.push(format!("the picture first changes at {}, {early} times in the first 3 s", seconds(change)));
                summary.push(format!("first cut at {}", seconds(change)));
                choices.push(Choice::number("First cut", seconds(change), change as f64 / 1e6, 0.5));
            }
            let start = match word {
                Some(word) if word <= 500_000 => " Start on the first word, with nothing before it,",
                Some(_) => " Leave the lead-in before the first word about as long,",
                None => "",
            };
            let cut = match change {
                Some(change) => format!(" and cut or zoom by {}.", seconds(change)),
                None => ".".to_owned(),
            };
            let mut summary = summary.join(", ");
            summary[..1].make_ascii_uppercase();
            rules.push(rule("Opening", summary, format!("{}.{start}{cut}", said.join("; ")), Vec::new(), choices));
        }
    }

    // Captions.
    if picture.captions.len() >= 3 {
        // Captions show what is said as it is said, so the words heard while one shows are how many it holds, more
        // surely than the gaps in its picture, which a caption on two lines blurs.
        let heard: Vec<i64> = picture
            .captions
            .iter()
            .map(|c| {
                words.iter().filter(|w| (c.start_us..c.end_us).contains(&((w.start_us + w.end_us) / 2))).count() as i64
            })
            .collect();
        let spoken = heard.iter().filter(|&&n| n > 0).count() * 10 >= heard.len() * 7;
        let counts: Vec<i64> = if spoken {
            heard.into_iter().filter(|&n| n > 0).collect()
        } else {
            picture.captions.iter().map(|c| c.words as i64).collect()
        };
        let total = counts.len();
        let largest = counts.iter().copied().max().unwrap_or(1);
        let most =
            (1..=largest).find(|&n| counts.iter().filter(|&&c| c <= n).count() * 10 >= total * 9).unwrap_or(largest);
        let share = |test: &dyn Fn(i64) -> bool| percent(counts.iter().filter(|&&c| test(c)).count(), total);
        let (top, bottom) = picture.caption_band.unwrap_or((0.0, 1.0));
        let middle = f64::from((top + bottom) / 2.0);
        let chars: Vec<i64> = caption_texts(&picture.captions, words)
            .iter()
            .filter(|w| !w.is_empty())
            .map(|w| w.iter().map(|w| w.text.trim().chars().count() as i64).sum::<i64>() + w.len() as i64 - 1)
            .collect();
        numbers.captions = total;
        numbers.caption_words = Some(most as usize);
        numbers.caption_middle = Some(middle);
        let mut settings = vec![
            ("build_captions max_words".into(), most.to_string()),
            ("build_captions y".into(), format!("{:.2}", middle - 0.5)),
        ];
        let mut choices = vec![
            Choice::number("Words per caption", most.to_string(), most as f64, 0.0),
            Choice::number("Position", format!("{:.0}% of the height", middle * 100.0), middle, 0.03),
        ];
        let mut text = format!(
            "{total} burned-in captions, {:.0} a minute. One word: {}, two: {}, three: {}, more: {}; 90% show at most {most}. Their middle sits at {:.0}% of the frame height (transform y {:.2}).",
            per_minute(total, measured_us),
            share(&|c| c == 1),
            share(&|c| c == 2),
            share(&|c| c == 3),
            share(&|c| c > 3),
            middle * 100.0,
            middle - 0.5
        );
        if chars.len() >= 3 {
            let max_chars = percentile(&chars, 0.95);
            numbers.caption_chars = Some(max_chars);
            settings.push(("build_captions max_chars".into(), max_chars.to_string()));
            choices.insert(1, Choice::number("Characters per caption", max_chars.to_string(), max_chars as f64, 2.0));
            let _ = write!(text, " 95% have at most {max_chars} characters.");
        }
        text.push_str(" Only where they sit and how much they show was measured, not their font or colour.");
        let words_said = if most == 1 { "1 word".to_owned() } else { format!("Up to {most} words") };
        rules.push(rule(
            "Captions",
            format!("{words_said} at a time, middle at {:.0}% of the height", middle * 100.0),
            text,
            settings,
            choices,
        ));
    } else {
        missing(
            "Captions",
            "None found. Nuzky sees light captions with a dark outline or box; coloured ones it cannot tell from the picture yet.",
        );
    }

    // Zoom.
    let ins: Vec<f32> = changes
        .iter()
        .filter_map(|c| match c.kind {
            Kind::Zoom(s) if s > 1.0 => Some(s),
            _ => None,
        })
        .collect();
    let zooms = numbers.zoom_ins + numbers.zoom_outs + numbers.slow_zooms;
    if zooms == 0 {
        rules.push(rule(
            "Zoom",
            "Never zooms".into(),
            format!("The picture never zooms{}. Do not zoom unless the user asks.", measured(measured_us)),
            vec![("Punch in".into(), "none".into())],
            vec![Choice::text("Zoom unasked", "no")],
        ));
    } else {
        let mut scales: Vec<i64> = ins.iter().map(|s| (s * 1000.0).round() as i64).collect();
        scales.sort_unstable();
        let scale = (!scales.is_empty()).then(|| percentile(&scales, 0.5) as f64 / 1000.0);
        numbers.zoom_in_scale = scale;
        let rate = per_minute(numbers.zoom_ins, measured_us);
        let mut text = format!(
            "The zoom changes {zooms} times{}, {:.1} a minute:",
            measured(measured_us),
            per_minute(zooms, measured_us)
        );
        let mut parts = Vec::new();
        if let Some(scale) = scale {
            parts.push(format!(
                " {} instant zoom ins, each to a median of {scale:.2}x the shot before",
                numbers.zoom_ins
            ));
        }
        if numbers.zoom_outs > 0 {
            parts.push(format!(" {} instant zoom outs", numbers.zoom_outs));
        }
        if numbers.slow_zooms > 0 {
            parts.push(format!(" {} slow zooms over a whole shot", numbers.slow_zooms));
        }
        text.push_str(&parts.join(","));
        text.push_str(". Zoom even when the user does not ask for it");
        let mut settings = Vec::new();
        let mut choices = vec![Choice::text("Zoom unasked", "yes")];
        let summary = match scale {
            Some(scale) => {
                let _ = write!(text, ": punch in to {scale:.2}x on about {rate:.1} sentences a minute.");
                settings.push(("Punch in".into(), format!("{scale:.2}x, {rate:.1} per minute")));
                choices.push(Choice::number("Punch in to", format!("{scale:.2}x"), scale, 0.03));
                choices.push(Choice::number("Punch-ins per minute", format!("{rate:.1}"), rate, 0.5));
                format!("Punches in to {scale:.2}x {rate:.1} times a minute")
            }
            None => {
                text.push('.');
                format!("Zooms {:.1} times a minute", per_minute(zooms, measured_us))
            }
        };
        let at: Vec<(i64, String)> = changes
            .iter()
            .filter_map(|c| match c.kind {
                Kind::Zoom(s) => Some((c.time_us, format!("instant zoom to {s:.2}x"))),
                _ => None,
            })
            .chain(picture.slow_zooms.iter().map(|(t, s)| (*t, format!("slow zoom to {s:.2}x over the shot"))))
            .collect();
        let mut at = at;
        at.sort_by_key(|m| m.0);
        text.push_str(&moments(&at));
        rules.push(rule("Zoom", summary, text, settings, choices));
    }

    // Cutaways.
    match picture.cutaway_share {
        Some(share) if picture.shots.len() >= 3 => {
            let lengths: Vec<i64> = picture.cutaways.iter().map(|c| c.1).collect();
            numbers.cutaways = lengths.len();
            numbers.cutaway_share = Some(share);
            numbers.angles = picture.angles;
            if lengths.is_empty() {
                rules.push(rule(
                    "Cutaways",
                    "Stays on its main picture".into(),
                    "The video never cuts away from its main picture to something else. Add B-roll or overlays only when the user asks.".into(),
                    Vec::new(),
                    vec![Choice::text("Cutaways", "none")],
                ));
            } else {
                let length = percentile(&lengths, 0.5);
                numbers.median_cutaway_us = Some(length);
                let rate = per_minute(lengths.len(), measured_us);
                let at: Vec<(i64, String)> =
                    picture.cutaways.iter().map(|(t, l)| (*t, format!("away for {}", seconds(*l)))).collect();
                rules.push(rule(
                    "Cutaways",
                    format!("Cuts away {:.0}% of the time, {} each", share * 100.0, seconds(length)),
                    format!(
                        "The video cuts away from its main picture {} times, {rate:.1} a minute, for a median of {}: {:.0}% of the time. Cover the voice that often with the user's own B-roll or overlays (find_broll suggests them), never with anything from the template.{}",
                        lengths.len(),
                        seconds(length),
                        share * 100.0,
                        moments(&at)
                    ),
                    Vec::new(),
                    vec![
                        Choice::number("Cutaways per minute", format!("{rate:.1}"), rate, 0.5),
                        Choice::number("Cutaway length", seconds(length), length as f64 / 1e6, 0.3),
                    ],
                ));
            }
        }
        _ => missing("Cutaways", "Too few shots to tell a main picture from cutaways."),
    }

    // Transitions.
    if !changes.is_empty() {
        let hard = changes.len() - numbers.dissolves;
        let (summary, text, value) = if numbers.dissolves == 0 {
            (
                "Hard cuts only".to_owned(),
                format!("All {hard} changes of the picture are hard cuts. Do not add transitions."),
                "none".to_owned(),
            )
        } else {
            let length = percentile(&picture.dissolve_us, 0.5);
            (
                format!("Dissolves of {} between shots", seconds(length)),
                format!(
                    "{} of the {} changes of the picture are dissolves of about {}; the rest are hard cuts. Join shots of different pictures with a dissolve that long.",
                    numbers.dissolves,
                    changes.len(),
                    seconds(length)
                ),
                format!("dissolve {}", seconds(length)),
            )
        };
        rules.push(rule(
            "Transitions between shots",
            summary,
            text,
            Vec::new(),
            vec![Choice::text("Transitions", value)],
        ));
    }

    // What plays under the voice.
    match &sound {
        None => missing("Music under the voice", "The video has no sound."),
        Some(Sound { levels, beats }) => {
            let at = |t: i64| levels.get((t / LOUDNESS_WINDOW_US) as usize).map(|&v| f64::from(v));
            let mut voice: Vec<i64> = words
                .iter()
                .filter_map(|w| at((w.start_us + w.end_us) / 2))
                .map(|v| (v * 10.0).round() as i64)
                .collect();
            // Between sentences, and before the first word and after the last, where only what is under the voice
            // plays.
            let mut quiet: Vec<i64> = Vec::new();
            let mut gaps: Vec<(i64, i64)> = pauses_between(words)
                .iter()
                .filter(|p| p.end_us - p.start_us >= QUIET_PAUSE_US)
                .map(|p| (p.start_us, p.end_us))
                .collect();
            if let (Some(first), Some(last)) = (words.first(), words.last()) {
                gaps.push((0, first.start_us));
                gaps.push((last.end_us, levels.len() as i64 * LOUDNESS_WINDOW_US));
            }
            for (start, end) in gaps {
                let mut t = start + 100_000;
                while t + LOUDNESS_WINDOW_US <= end - 100_000 {
                    quiet.extend(at(t).map(|v| (v * 10.0).round() as i64));
                    t += LOUDNESS_WINDOW_US;
                }
            }
            voice.sort_unstable();
            let beat = beats.filter(|(_, confidence)| *confidence >= BEAT_CONFIDENCE).map(|(bpm, _)| bpm.round());
            if words.is_empty() {
                let level =
                    percentile(&levels.iter().map(|v| (f64::from(*v) * 10.0).round() as i64).collect::<Vec<_>>(), 0.5)
                        as f64
                        / 10.0;
                if level < QUIET_DBFS {
                    missing("Music under the voice", "No speech and almost no sound.");
                } else {
                    numbers.bpm = beat;
                    let tempo = beat.map_or(String::new(), |bpm| format!(" with a steady beat at {bpm:.0} BPM"));
                    rules.push(rule(
                        "Music under the voice",
                        "Music throughout, no speech".into(),
                        format!("No speech: sound plays throughout{tempo}. Choose music the user has the rights to, never the template's."),
                        Vec::new(),
                        vec![Choice::text("Music", "throughout")],
                    ));
                }
            } else if quiet.len() < MIN_QUIET || voice.is_empty() {
                missing(
                    "Music under the voice",
                    "The speech hardly pauses, so what plays under it cannot be heard on its own.",
                );
            } else {
                let voice_db = percentile(&voice, 0.5) as f64 / 10.0;
                let quiet_db = percentile(&quiet, 0.5) as f64 / 10.0;
                if quiet_db < QUIET_DBFS {
                    rules.push(rule(
                        "Music under the voice",
                        "No music".into(),
                        format!("Nothing plays under the voice: between sentences it is quiet ({quiet_db:.0} dBFS). Do not add music unless the user asks."),
                        Vec::new(),
                        vec![Choice::text("Music", "none")],
                    ));
                } else {
                    let under = (voice_db - quiet_db).max(0.0).round();
                    numbers.under_voice_db = Some(under);
                    numbers.bpm = beat;
                    let what = if beat.is_some() { "Music" } else { "A steady sound, such as music without a beat," };
                    let tempo = beat.map_or(String::new(), |bpm| format!(", with a steady beat at {bpm:.0} BPM"));
                    rules.push(rule(
                        "Music under the voice",
                        format!("Music under the voice, {under:.0} dB quieter"),
                        format!(
                            "{what} plays under the speech about {under:.0} dB quieter than the voice{tempo}. Put music the user has the rights to under the speech at that level (add_sound, then its volume), never the template's."
                        ),
                        Vec::new(),
                        vec![Choice::text("Music", "yes"), Choice::number("Under the voice", format!("{under:.0} dB"), under, 3.0)],
                    ));
                }
            }
        }
    }

    // Format and length.
    let shape = ratio(width, height);
    rules.push(rule(
        "Format and length",
        format!("{shape}, {}", clock(duration_us)),
        format!(
            "{shape} ({width}x{height}), {} long. Make the video {shape} and cut it to about that length when the recording allows; never pad it.",
            clock(duration_us)
        ),
        Vec::new(),
        vec![
            Choice::text("Format", shape.clone()),
            Choice::number("Length", clock(duration_us), duration_us as f64 / 1e6, 5.0),
        ],
    ));
    unmeasured.push(Unmeasured {
        title: "Overlays, colour and sound effects".into(),
        why: "Stickers, titles, filters and sound effects are not told apart from the picture and sound yet.".into(),
    });

    let order = |title: &str| doc::rule_heading(title).and_then(|h| super::RULES.iter().position(|r| *r == h));
    rules.sort_by_key(|r| order(&r.title));
    Template { name, duration_us, measured_us, width, height, numbers, rules, unmeasured }
}

#[cfg(test)]
mod tests {
    use super::super::picture::WORDS;
    use super::*;

    const H: usize = 128;

    /// A textured picture: `kind` picks the pattern, `zoom` enlarges it around the middle, `shift` moves it.
    fn frame(kind: u32, zoom: f32, shift: f32, drift: f32) -> Vec<u8> {
        let mut out = vec![0u8; SMALL_WIDTH * H];
        for y in 0..H {
            for x in 0..SMALL_WIDTH {
                let u = 0.5 + ((x as f32 + 0.5) / SMALL_WIDTH as f32 - 0.5) / zoom + shift;
                let v = 0.5 + ((y as f32 + 0.5) / H as f32 - 0.5) / zoom;
                let tau = std::f32::consts::TAU;
                let value = match kind {
                    0 => {
                        128.0
                            + 60.0 * (tau * (3.0 * u + 1.7 * v + drift)).sin()
                            + 40.0 * (tau * (5.0 * v - 2.0 * u)).cos()
                            + 25.0 * (tau * 9.0 * u * v).sin()
                    }
                    1 => 120.0 + 90.0 * (tau * (7.0 * v + drift)).sin() * (tau * 2.0 * u).cos(),
                    _ => 128.0 + 100.0 * (tau * (11.0 * u - 3.0 * v + drift)).sin(),
                };
                out[y * SMALL_WIDTH + x] = value.clamp(0.0, 255.0) as u8;
            }
        }
        out
    }

    fn frames(pictures: Vec<Vec<u8>>) -> CutFrames {
        let mask_height = 480;
        CutFrames {
            times: (0..pictures.len() as i64).map(|i| i * 33_333).collect(),
            masks: vec![vec![0; WORDS * mask_height]; pictures.len()],
            mask_height,
            small: pictures,
            small_height: H,
        }
    }

    fn blend(a: &[u8], b: &[u8], t: f32) -> Vec<u8> {
        a.iter().zip(b).map(|(&a, &b)| (f32::from(a) * (1.0 - t) + f32::from(b) * t).round() as u8).collect()
    }

    #[test]
    fn tells_cuts_jumps_zooms_and_dissolves_apart() {
        let mut pictures = Vec::new();
        let drift = |i: usize| i as f32 * 0.002;
        // A main picture, a jump cut within it, a punch-in, a cutaway and a dissolve back.
        for i in 0..40 {
            pictures.push(frame(0, 1.0, 0.0, drift(i)));
        }
        for i in 40..80 {
            pictures.push(frame(0, 1.0, 0.06, drift(i)));
        }
        for i in 80..120 {
            pictures.push(frame(0, 1.25, 0.06, drift(i)));
        }
        for i in 120..150 {
            pictures.push(frame(2, 1.0, 0.0, drift(i)));
        }
        let (from, to) = (frame(2, 1.0, 0.0, drift(150)), frame(0, 1.0, 0.0, drift(168)));
        for k in 0..18 {
            pictures.push(blend(&from, &to, (k as f32 + 0.5) / 18.0));
        }
        for i in 168..220 {
            pictures.push(frame(0, 1.0, 0.0, drift(i)));
        }
        let facts = measure_picture(&frames(pictures), 220 * 33_333);
        let kinds: Vec<Kind> = facts.changes.iter().map(|c| c.kind).collect();
        assert_eq!(kinds.len(), 4, "{kinds:?}");
        assert_eq!(kinds[0], Kind::Jump, "{kinds:?}");
        assert!(matches!(kinds[1], Kind::Zoom(s) if (s - 1.25).abs() < 0.05), "{kinds:?}");
        assert_eq!(kinds[2], Kind::Cut, "{kinds:?}");
        assert_eq!(kinds[3], Kind::Dissolve, "{kinds:?}");
        assert!((facts.changes[3].time_us - 159 * 33_333).abs() <= 3 * 33_333, "{:?}", facts.changes[3]);
        assert_eq!(facts.cutaways.len(), 1, "{:?}", facts.cutaways);
        assert_eq!(facts.angles, 0);
        assert!(facts.dissolve_us[0] >= 400_000 && facts.dissolve_us[0] <= 800_000, "{:?}", facts.dissolve_us);
    }

    #[test]
    fn a_steady_shot_with_motion_has_no_cuts() {
        let pictures = (0..120).map(|i| frame(1, 1.0, 0.0, i as f32 * 0.004)).collect();
        let facts = measure_picture(&frames(pictures), 120 * 33_333);
        assert!(facts.changes.is_empty(), "{:?}", facts.changes);
        assert_eq!(facts.shots.len(), 1);
    }

    fn word(text: &str, start_s: f64, end_s: f64) -> Word {
        Word { text: text.into(), start_us: (start_s * 1e6) as i64, end_us: (end_s * 1e6) as i64, probability: 1.0 }
    }

    fn facts<'a>(picture: PictureFacts, words: &'a [Word], sound: Option<Sound>) -> Facts<'a> {
        Facts {
            name: "reel.mp4".into(),
            duration_us: 30_000_000,
            measured_us: 30_000_000,
            width: 1080,
            height: 1920,
            picture,
            words,
            sound,
        }
    }

    #[test]
    fn rules_are_numbers_without_the_videos_words() {
        let words: Vec<Word> = (0..40)
            .map(|i| {
                let start = 0.2 + i as f64 * 0.8;
                word(if i % 2 == 0 { "secretword" } else { "another" }, start, start + 0.45)
            })
            .collect();
        let changes = (1..15)
            .map(|i| Change { time_us: i * 2_000_000, kind: if i % 3 == 0 { Kind::Zoom(1.2) } else { Kind::Jump } })
            .collect();
        let picture =
            PictureFacts { changes, shots: vec![2_000_000; 15], cutaway_share: Some(0.0), ..PictureFacts::default() };
        // The voice at -20 dBFS, and music at -38 under it in the pauses.
        let levels: Vec<f32> = (0..600)
            .map(|i| {
                let t = i as i64 * LOUDNESS_WINDOW_US;
                if words.iter().any(|w| w.start_us <= t && t < w.end_us) { -20.0 } else { -38.0 }
            })
            .collect();
        let template = write(facts(picture, &words, Some(Sound { levels, beats: Some((120.0, 0.6)) })));
        let titles: Vec<&str> = template.rules.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Pauses",
                "Cuts",
                "Opening",
                "Zoom",
                "Cutaways",
                "Transitions between shots",
                "Music under the voice",
                "Format and length"
            ]
        );
        let all: String = template.rules.iter().map(|r| r.text.as_str()).collect();
        assert!(!all.contains("secretword") && !all.contains("another"), "{all}");
        assert_eq!(template.numbers.zoom_ins, 4);
        assert_eq!(template.numbers.zoom_in_scale, Some(1.2));
        assert_eq!(template.numbers.under_voice_db, Some(18.0));
        let zoom = template.rules.iter().find(|r| r.title == "Zoom").unwrap();
        assert_eq!(zoom.settings, [("Punch in".to_owned(), "1.20x, 8.0 per minute".to_owned())]);
        let pauses = template.rules.iter().find(|r| r.title == "Pauses").unwrap();
        assert_eq!(pauses.settings, [("edit_transcript shorten_pauses_us".to_owned(), "350000".to_owned())]);
        assert!(template.unmeasured.iter().any(|u| u.title == "Captions"));

        let text = template.project_text(&["Zoom".to_owned()]);
        assert!(text.starts_with("# Template: reel.mp4\n"), "{text}");
        assert!(!text.contains("## Zoom") && !text.contains("Punch in"), "{text}");
        let settings = doc::Doc::parse(&text).settings();
        assert!(
            settings.contains(&("edit_transcript shorten_pauses_us".to_owned(), "350000".to_owned())),
            "{settings:?}"
        );
        assert_eq!(template.style_rules(&[]).len(), template.rules.len());
    }

    #[test]
    fn a_calm_video_says_it_never_zooms_and_has_no_music() {
        let words: Vec<Word> = (0..20)
            .map(|i| {
                let start = 1.2 + i as f64 * 1.5;
                word("calm", start, start + 0.4)
            })
            .collect();
        let picture = PictureFacts {
            changes: vec![
                Change { time_us: 9_000_000, kind: Kind::Dissolve },
                Change { time_us: 18_000_000, kind: Kind::Dissolve },
            ],
            shots: vec![9_000_000, 9_000_000, 12_000_000],
            dissolve_us: vec![600_000, 600_000],
            cutaway_share: Some(0.0),
            ..PictureFacts::default()
        };
        let levels: Vec<f32> = (0..600)
            .map(|i| {
                let t = i as i64 * LOUDNESS_WINDOW_US;
                if words.iter().any(|w| w.start_us <= t && t < w.end_us) { -22.0 } else { -62.0 }
            })
            .collect();
        let template = write(facts(picture, &words, Some(Sound { levels, beats: None })));
        let summary = |title: &str| template.rules.iter().find(|r| r.title == title).map(|r| r.summary.as_str());
        assert_eq!(summary("Zoom"), Some("Never zooms"));
        assert_eq!(summary("Music under the voice"), Some("No music"));
        assert_eq!(summary("Transitions between shots"), Some("Dissolves of 0.6 s between shots"));
        assert_eq!(summary("Opening"), Some("Talks from 1.2 s, first cut at 9.0 s"));
        assert_eq!(summary("Cutaways"), Some("Stays on its main picture"));
        assert_eq!(summary("Pauses"), Some("Pauses at most 1000 ms"));
    }
}
