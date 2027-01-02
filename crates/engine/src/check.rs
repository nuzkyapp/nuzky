//! The check of an exported video: black frames, a frozen picture and silence, measured on the frames and the
//! sound as they are written, then held against what the project shows and plays there. What the project explains
//! as intended is left out; what it explains otherwise is named; what nothing explains is a likely defect.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use ffmpeg_next as ff;
use serde::Serialize;

use crate::audio::{has_audio, samples_to_us, us_to_samples};
use crate::edit::MAIN_TRACK;
use crate::effects::{source_time, transform_at, transition_at, transition_window};
use crate::export::{frame_count, frame_time_us};
use crate::media::{VideoDecoder, audio_stream, open_input, origin_us};
use crate::model::{Asset, AssetKind, CHANNELS, Clip, ClipContent, Crop, LoopKind, Project, TrackKind, TransitionKind};
use crate::planes::Layout;
use crate::render::{settled, visible_clips};
use crate::retime::NEAR_US;

/// Cells of the picture grid along its long and short side, like the frames scene detection compares.
const GRID_LONG: usize = 64;
const GRID_SHORT: usize = 36;
/// Pixels read along each side of a cell: 16 of a cell's thousand at 1080p keep the cost the same at any size.
const CELL_SAMPLES: usize = 4;
/// A cell this dark or darker counts as black, in luma from 0 to 1.
const DARK_LUMA: f32 = 0.10;
/// A frame is black with this share of its cells black: a caption or a logo on black still is.
const BLACK_SHARE: f32 = 0.98;
/// Frames this close to the first of a run show the same picture (`picture_difference`). Compared with the first
/// frame, not the one before, so a slow zoom or drift does not pass for a frozen picture.
const FREEZE_DIFFERENCE: f32 = 0.002;
const FREEZE_MIN_US: i64 = 500_000;
/// Frame rate conversion repeats a frame two or three times; that is no frozen picture.
const FREEZE_MIN_FRAMES: u64 = 3;
/// Digital silence: room tone in a pause stays around -60 to -45 dBFS.
const SILENCE_DB: f64 = -70.0;
const SILENCE_MIN_US: i64 = 300_000;
/// Sample frames of each sound level measured.
const BLOCK: usize = 1024;

/// A source frame counts as black with this share of black cells. Less than the export needs, since a clip
/// can be cropped or zoomed into the dark part of its frame.
const SOURCE_BLACK_SHARE: f32 = 0.9;
/// A source still shows one picture with its frames this close to the first: a moving picture held in the export
/// differs by more, while camera noise and the encoding of a still scene stay under it.
const SOURCE_STILL_DIFFERENCE: f32 = 0.006;
/// Sound in a source this quiet or quieter, after the clip's volume, is a pause or room tone that Clean voice,
/// Reduce echo or a low volume can bring under the silence: speech and music are louder.
const QUIET_SOURCE_DB: f64 = -45.0;
/// How often a source's picture is compared while it is decoded.
const LOOK_EVERY_US: i64 = 100_000;
/// Ranges of source files decoded to explain the findings of one export, so a long video with many still shots keeps
/// the check short. Sound decodes far faster than pictures, and a recording with its pauses edited to digital silence
/// has many.
const MAX_PICTURE_LOOKUPS: usize = 8;
const MAX_SOUND_LOOKUPS: usize = 32;
/// Findings listed; the count of the rest is given.
const MAX_FINDINGS: usize = 20;
/// Frame times in each page to look at, as many as `inspect_frames` shows at once.
pub const LOOK_PAGE: usize = 16;
/// With this many cuts or fewer the frames around every one are listed.
const ALL_CUTS: usize = 16;
/// Of more cuts, the ones listed beside findings that already take many frames.
const MIN_CUTS: usize = 6;
/// Times listed of the cuts left out; the count tells of all of them.
const MAX_LEFT_OUT: usize = 200;

/// A cell of the grid this much lighter or darker than in the frame before has changed.
const CHANGED_LUMA: f32 = 0.06;
/// Cells this dark in both frames are the canvas around the picture.
const CANVAS_LUMA: f32 = 0.02;
/// With this share of the picture changed the camera or the place is another too, which reads as a new shot.
pub const OTHER_PICTURE: f32 = 0.6;
/// With this share the speaker jumps within one shot.
pub const MOVED: f32 = 0.13;
/// Under this share a cut within one shot changes no more than a talking head moves from frame to frame.
const STILL: f32 = 0.02;
/// Another picture this close to a cut is left over from the shot beside it.
const FLASH_US: i64 = 200_000;

/// Mean absolute RGB difference of two RGBA pictures of one size, 0..=1: the measure a scene cut crosses at
/// `SceneParams::threshold` and a frozen picture stays under.
pub fn picture_difference(a: &[u8], b: &[u8]) -> f32 {
    let sum: u64 = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .map(|(a, b)| (0..3).map(|ch| a[ch].abs_diff(b[ch]) as u64).sum::<u64>())
        .sum();
    sum as f32 / ((a.len().min(b.len()) / 4).max(1) as f32 * 3.0 * 255.0)
}

fn grid_size(w: u32, h: u32) -> (usize, usize) {
    if w >= h { (GRID_LONG, GRID_SHORT) } else { (GRID_SHORT, GRID_LONG) }
}

/// The average colour of each cell of a `w` × `h` picture, read at a few points of every cell, as RGBA; `colour` gives the
/// pixel at a column and row.
fn grid_of(colour: impl Fn(usize, usize) -> [u8; 3], w: u32, h: u32) -> Vec<u8> {
    let (gw, gh) = grid_size(w, h);
    let (w, h) = (w as usize, h as usize);
    let at = |cell: usize, sample: usize, size: usize, cells: usize| {
        ((cell * CELL_SAMPLES + sample) * 2 + 1) * size / (cells * CELL_SAMPLES * 2)
    };
    let mut out = Vec::with_capacity(gw * gh * 4);
    for cy in 0..gh {
        for cx in 0..gw {
            let mut sum = [0u32; 3];
            for sy in 0..CELL_SAMPLES {
                let y = at(cy, sy, h, gh);
                for sx in 0..CELL_SAMPLES {
                    let pixel = colour(at(cx, sx, w, gw), y);
                    for (sum, value) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(value);
                    }
                }
            }
            let n = (CELL_SAMPLES * CELL_SAMPLES) as u32;
            out.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, 255]);
        }
    }
    out
}

/// The colours of straight RGBA `w` wide; when `deep` it is 16-bit little-endian, read by the high byte of each channel.
fn colour_in(pixels: &[u8], w: u32, deep: bool) -> impl Fn(usize, usize) -> [u8; 3] {
    let (texel, channel, high) = if deep { (8, 2, 1) } else { (4, 1, 0) };
    move |x, y| {
        let pixel = &pixels[(y * w as usize + x) * texel..];
        std::array::from_fn(|c| pixel[c * channel + high])
    }
}

/// The share of cells at most `DARK_LUMA` bright (BT.709 luma of the encoded values).
fn dark_share(grid: &[u8]) -> f32 {
    let cells = grid.as_chunks::<4>().0;
    let dark = cells
        .iter()
        .filter(|c| {
            (0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])) / 255.0 <= DARK_LUMA
        })
        .count();
    dark as f32 / cells.len().max(1) as f32
}

/// The share of cells whose brightness changes from grid `a` to grid `b`, without those black in both.
fn changed_share(a: &[u8], b: &[u8]) -> f32 {
    let luma = |c: &[u8; 4]| (0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])) / 255.0;
    let (mut shown, mut changed) = (0, 0);
    for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        let (a, b) = (luma(a), luma(b));
        shown += usize::from(a.max(b) > CANVAS_LUMA);
        changed += usize::from((a - b).abs() > CHANGED_LUMA);
    }
    changed as f32 / shown.max(1) as f32
}

/// What the check measured in an export: frame ranges that are black or show one picture, and ranges of 48 kHz
/// samples that are silent, counted from the start of the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured {
    pub fps: u32,
    pub frames: u64,
    pub duration_us: i64,
    /// Where on the timeline the file starts, 0 unless it holds only a part of it.
    pub start_us: i64,
    pub black: Vec<Range<u64>>,
    pub frozen: Vec<Range<u64>>,
    pub silent: Vec<Range<i64>>,
    /// How much of the picture changes from the frame before to each frame, 0 to 1 (`changed_share`).
    pub changed: Vec<f32>,
    /// Plugin effects the export drew its clips without, missing or broken, by name.
    pub drawn_without: Vec<String>,
    /// The canvas background was left out, so what no clip covers is see-through on purpose.
    pub transparent: bool,
}

/// Measures the frames and the sound of an export as the writer takes them, in order.
pub(crate) struct Watch {
    measured: Measured,
    total_samples: i64,
    black_from: Option<u64>,
    /// The first frame of the picture shown since `still_from`.
    anchor: Option<Vec<u8>>,
    still_from: u64,
    last: Option<Vec<u8>>,
    energy: f64,
    count: usize,
    block_start: i64,
    silent_from: Option<i64>,
    silence: f64,
}

impl Watch {
    /// A file of `duration_us` of the timeline from `start_us`, on a frame for a video.
    pub(crate) fn new(fps: u32, start_us: i64, duration_us: i64) -> Self {
        let silence = 10f64.powf(SILENCE_DB / 20.0);
        Self {
            measured: Measured { fps, duration_us, start_us, ..Measured::default() },
            total_samples: us_to_samples(duration_us),
            black_from: None,
            anchor: None,
            still_from: 0,
            last: None,
            energy: 0.0,
            count: 0,
            block_start: 0,
            silent_from: None,
            silence: silence * silence,
        }
    }

    /// Frame `index`, straight RGBA `w` × `h`, of 16-bit little-endian channels when `deep`.
    pub(crate) fn frame(&mut self, index: u64, pixels: &[u8], w: u32, h: u32, deep: bool) {
        self.cells(index, grid_of(colour_in(pixels, w, deep), w, h));
    }

    /// As `frame`, of a picture in an encoder's planes.
    pub(crate) fn planes(&mut self, index: u64, planes: &[u8], layout: &Layout) {
        self.cells(index, grid_of(|x, y| layout.rgb(planes, x, y), layout.size.0, layout.size.1));
    }

    fn cells(&mut self, index: u64, cells: Vec<u8>) {
        let black = dark_share(&cells) >= BLACK_SHARE;
        match (black, self.black_from) {
            (true, None) => self.black_from = Some(index),
            (false, Some(from)) => {
                self.measured.black.push(from..index);
                self.black_from = None;
            }
            _ => {}
        }
        self.measured.changed.push(self.last.as_ref().map_or(0.0, |last| changed_share(last, &cells)));
        self.last = Some(cells.clone());
        let same = self.anchor.as_ref().is_some_and(|anchor| picture_difference(anchor, &cells) <= FREEZE_DIFFERENCE);
        if !same {
            self.end_still(index);
            self.anchor = Some(cells);
            self.still_from = index;
        }
        self.measured.frames = index + 1;
    }

    fn end_still(&mut self, end: u64) {
        let (from, fps) = (self.still_from, self.measured.fps);
        if self.anchor.is_some()
            && end - from >= FREEZE_MIN_FRAMES
            && frame_time_us(end, fps) - frame_time_us(from, fps) >= FREEZE_MIN_US
        {
            self.measured.frozen.push(from..end);
        }
    }

    /// Interleaved stereo sound starting at timeline sample `pos`, each call continuing the one before.
    pub(crate) fn sound(&mut self, pos: i64, mix: &[f32]) {
        let frames = mix.as_chunks::<CHANNELS>().0;
        let heard = (self.total_samples - pos).clamp(0, frames.len() as i64) as usize;
        for frame in &frames[..heard] {
            self.energy += frame.iter().map(|s| f64::from(*s) * f64::from(*s)).sum::<f64>();
            self.count += 1;
            if self.count == BLOCK {
                self.end_block();
            }
        }
    }

    fn end_block(&mut self) {
        let end = self.block_start + self.count as i64;
        let silent = self.energy / (self.count * CHANNELS) as f64 <= self.silence;
        match (silent, self.silent_from) {
            (true, None) => self.silent_from = Some(self.block_start),
            (false, Some(from)) => {
                self.end_silence(from, self.block_start);
            }
            _ => {}
        }
        (self.block_start, self.energy, self.count) = (end, 0.0, 0);
    }

    fn end_silence(&mut self, from: i64, to: i64) {
        if to - from >= us_to_samples(SILENCE_MIN_US) {
            self.measured.silent.push(from..to);
        }
        self.silent_from = None;
    }

    pub(crate) fn finish(mut self) -> Measured {
        if self.count > 0 {
            self.end_block();
        }
        if let Some(from) = self.silent_from {
            self.end_silence(from, self.block_start);
        }
        let frames = self.measured.frames;
        if let Some(from) = self.black_from.take() {
            self.measured.black.push(from..frames);
        }
        self.end_still(frames);
        self.measured
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Black,
    Frozen,
    Silent,
}

/// A stretch of the export the project does not explain as intended.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub kind: Kind,
    pub start_us: i64,
    pub end_us: i64,
    /// What the project shows or plays there, or `None` when nothing in it explains the stretch.
    pub cause: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Review {
    /// In timeline order, at most `MAX_FINDINGS`.
    pub findings: Vec<Finding>,
    pub more_findings: usize,
    /// Stretches left out because the project makes them so on purpose, by reason.
    pub explained: BTreeMap<&'static str, usize>,
    /// Frames to look at in the file, at most `LOOK_PAGE` a page: the first and last frame of each finding and the last
    /// frame before and the first after the cuts of video tracks, all of them up to `ALL_CUTS`. Of more cuts, first the
    /// findings with the cuts most likely to look wrong, then some of the rest.
    pub frame_time_us: Vec<Vec<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOut>,
}

/// The cuts of a long video whose frames are not in `Review::frame_time_us`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LeftOut {
    pub cuts: usize,
    /// How many of them look like a jump or a flash.
    pub risky: usize,
    pub how: &'static str,
    /// The first frame after each, the risky ones first, at most `MAX_LEFT_OUT`.
    pub cuts_us: Vec<i64>,
}

/// Why a time of a stretch looks the way it does.
#[derive(Clone, Debug, PartialEq)]
enum Why {
    /// The project makes it so on purpose.
    Intended(&'static str),
    /// The project shows or plays this there.
    Shows(&'static str),
    /// Clips play there as usual; their files tell whether they look or sound the same.
    Plays(Vec<String>),
}

/// Explains the stretches `measured` found in an export of `project`. Decodes a limited number of ranges of the
/// project's original files, never its caches, so a broken cache comes out as a finding without a cause.
/// `cancelled` is checked on every decoded frame.
pub fn review(
    project: &Project,
    measured: &Measured,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<Review> {
    // Looked up on the timeline, where the project says what it shows.
    let (fps, start) = (measured.fps, measured.start_us);
    let (first_frame, first_sample, end) =
        (frame_count(start, fps), us_to_samples(start), start + measured.duration_us);
    let frame_us = |i: u64| frame_time_us(first_frame + i, fps).min(end);
    let frames = |ranges: Vec<Range<u64>>| -> Vec<(Range<i64>, Vec<i64>)> {
        ranges
            .into_iter()
            .map(|r| (frame_us(r.start)..frame_us(r.end), r.map(|i| frame_time_us(first_frame + i, fps)).collect()))
            .collect()
    };
    let block_us = samples_to_us(BLOCK as i64);
    let silent = measured
        .silent
        .iter()
        .map(|r| {
            let range = samples_to_us(first_sample + r.start)..samples_to_us(first_sample + r.end).min(end);
            let times = (0..).map(|k| range.start + k * block_us).take_while(|t| *t < range.end).collect();
            (range, times)
        })
        .collect();
    let frozen = without(&measured.frozen, &measured.black);
    let cuts = cut_times(project);
    let mut pieces: Vec<(Kind, Range<i64>, Why)> = Vec::new();
    for (kind, stretches) in
        [(Kind::Black, frames(measured.black.clone())), (Kind::Silent, silent), (Kind::Frozen, frames(frozen))]
    {
        for (range, times) in stretches {
            for (piece, why) in split(&range, &times, &cuts, cancelled, |t| match kind {
                Kind::Black => black_at(project, settled(project, t)),
                Kind::Frozen => frozen_at(project, settled(project, t)),
                Kind::Silent => silent_at(project, t),
            })? {
                // Runs of one picture can follow each other within a clip; a file is looked at once for them.
                match pieces.last_mut() {
                    Some((k, last, w)) if *k == kind && last.end == piece.start && *w == why => last.end = piece.end,
                    _ => pieces.push((kind, piece, why)),
                }
            }
        }
    }

    // The longest stretches are looked up first: a short pause matters less than minutes without sound.
    let mut longest = Vec::new();
    for (sound, most) in [(false, MAX_PICTURE_LOOKUPS), (true, MAX_SOUND_LOOKUPS)] {
        let mut these: Vec<usize> = (0..pieces.len())
            .filter(|&i| matches!(pieces[i].2, Why::Plays(_)) && (pieces[i].0 == Kind::Silent) == sound)
            .collect();
        these.sort_by_key(|&i| (std::cmp::Reverse(pieces[i].1.end - pieces[i].1.start), i));
        longest.extend(these.into_iter().take(most));
    }
    let lookups = longest.len();
    let (mut looked, mut explained, mut found) = (0, BTreeMap::new(), Vec::new());
    let mut last_intended: Option<(Kind, &'static str, i64)> = None;
    for (index, (kind, range, why)) in pieces.into_iter().enumerate() {
        if cancelled() {
            bail!("CANCELLED: the check was stopped");
        }
        let why = match why {
            Why::Plays(clips) if longest.contains(&index) => {
                looked += 1;
                let why = look(project, kind, &range, fps, &clips, cancelled)?;
                progress(looked as f32 / lookups.max(1) as f32);
                why
            }
            Why::Plays(_) => Why::Shows("unchecked"),
            Why::Shows("uncovered" | "transparent") if measured.transparent => Why::Intended("transparent_background"),
            why => why,
        };
        match why {
            Why::Intended(reason) => {
                // A transition or animation split at a cut is still one.
                if last_intended != Some((kind, reason, range.start)) {
                    *explained.entry(reason).or_insert(0) += 1;
                }
                last_intended = Some((kind, reason, range.end));
            }
            Why::Shows(cause) => {
                found.push(Finding { kind, start_us: range.start, end_us: range.end, cause: Some(cause) })
            }
            Why::Plays(_) => found.push(Finding { kind, start_us: range.start, end_us: range.end, cause: None }),
        }
    }
    found.sort_by_key(|f| (f.start_us, f.kind));
    let more_findings = found.len().saturating_sub(MAX_FINDINGS);
    found.truncate(MAX_FINDINGS);
    let (frame_time_us, left_out) = look_times(project, measured, &found);
    for finding in &mut found {
        finding.start_us = (finding.start_us - start).max(0);
        finding.end_us -= start;
    }
    progress(1.0);
    Ok(Review { findings: found, more_findings, explained, frame_time_us, left_out })
}

/// `ranges` without the frames in `minus`, both sorted.
fn without(ranges: &[Range<u64>], minus: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut out = Vec::new();
    for range in ranges {
        let mut start = range.start;
        for cut in minus.iter().filter(|m| m.start < range.end && m.end > range.start) {
            if cut.start > start {
                out.push(start..cut.start);
            }
            start = start.max(cut.end);
        }
        if start < range.end {
            out.push(start..range.end);
        }
    }
    out
}

/// Every edge of a clip or a transition, where what the timeline shows changes.
fn cut_times(project: &Project) -> Vec<i64> {
    let mut cuts = BTreeSet::new();
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        cuts.extend([clip.start_us, clip.end_us()]);
        if let Some((a, b)) = transition_window(clip) {
            cuts.extend([a, b]);
        }
    }
    cuts.into_iter().collect()
}

/// Splits `range` where a cut passes or the reason changes; `times` are the times measured in it.
fn split(
    range: &Range<i64>,
    times: &[i64],
    cuts: &[i64],
    cancelled: &dyn Fn() -> bool,
    why: impl Fn(i64) -> Why,
) -> Result<Vec<(Range<i64>, Why)>> {
    let mut pieces: Vec<(Range<i64>, Why, usize)> = Vec::new();
    for &t in times {
        if cancelled() {
            bail!("CANCELLED: the check was stopped");
        }
        let (segment, why) = (cuts.partition_point(|c| *c <= t), why(t));
        match pieces.last_mut() {
            Some((piece, last, at)) if *at == segment && *last == why => piece.end = t,
            Some((piece, _, _)) => {
                piece.end = t;
                pieces.push((t..t, why, segment));
            }
            None => pieces.push((range.start..t, why, segment)),
        }
    }
    if let Some((piece, _, _)) = pieces.last_mut() {
        piece.end = range.end;
    }
    Ok(pieces.into_iter().filter(|(r, _, _)| r.start < r.end).map(|(r, why, _)| (r, why)).collect())
}

/// A picture of a clip visible at a time.
struct Layer<'a> {
    clip: &'a Clip,
    asset: &'a Asset,
    opacity: f32,
    animating: bool,
    covers: bool,
}

/// Below this opacity a layer over black looks black.
const SHOWN_OPACITY: f32 = 0.1;

fn layers(project: &Project, t: i64) -> Vec<Layer<'_>> {
    let mut layers = Vec::new();
    for visible in project.tracks.iter().flat_map(|track| visible_clips(track, t)) {
        let clip = visible.clip;
        let Some(asset) = project.clip_asset(clip) else { continue };
        if asset.kind == AssetKind::Audio || asset.width == 0 || asset.height == 0 {
            continue;
        }
        let (transform, _) = transform_at(clip, t);
        let u = t - clip.start_us;
        let blinking = clip.anim_loop.is_some_and(|looped| looped.kind == LoopKind::Blink);
        let animating = blinking
            || [(clip.anim_in, false), (clip.anim_out, true)].into_iter().any(|(animation, exiting)| {
                animation.is_some_and(|a| {
                    let d = a.duration_us.min(clip.duration_us);
                    d > 0 && if exiting { u >= clip.duration_us - d } else { u < d }
                })
            });
        let opacity = if transform.scale > 0.0 { transform.opacity } else { 0.0 };
        let (cw, ch) = (project.canvas.width as f32, project.canvas.height as f32);
        let fit = (cw / asset.width as f32).min(ch / asset.height as f32) * transform.scale;
        let spans = |drawn: f32, side: f32, offset: f32| {
            drawn >= side - 1.0 && offset.abs() * side <= (drawn - side) / 2.0 + 0.5
        };
        let covers = opacity >= 0.99
            && transform.rotation.rem_euclid(360.0) < 0.01
            && Crop::visible(transform.crop) == [0.0, 0.0, 1.0, 1.0]
            && transform.masks.is_empty()
            && spans(asset.width as f32 * fit, cw, transform.x)
            && spans(asset.height as f32 * fit, ch, transform.y);
        layers.push(Layer { clip, asset, opacity, animating, covers });
    }
    layers
}

fn transition(project: &Project, t: i64) -> Option<TransitionKind> {
    let main = project.tracks.iter().find(|track| track.id == MAIN_TRACK)?;
    transition_at(main, t).map(|(_, _, transition, _)| transition.kind)
}

fn black_at(project: &Project, t: i64) -> Why {
    if matches!(transition(project, t), Some(TransitionKind::FadeBlack | TransitionKind::FadeWhite)) {
        return Why::Intended("fade_transition");
    }
    let layers = layers(project, t);
    if layers.is_empty() {
        return Why::Shows("uncovered");
    }
    if layers.iter().any(|l| l.animating) {
        return Why::Intended("animation");
    }
    let shown: Vec<String> = layers.iter().filter(|l| l.opacity > SHOWN_OPACITY).map(|l| l.clip.id.clone()).collect();
    if shown.is_empty() {
        return Why::Shows("transparent");
    }
    Why::Plays(shown)
}

fn frozen_at(project: &Project, t: i64) -> Why {
    if transition(project, t).is_some() {
        return Why::Intended("transition");
    }
    let layers = layers(project, t);
    let shown: Vec<_> = layers.iter().filter(|l| l.opacity > SHOWN_OPACITY).collect();
    if shown.is_empty() {
        return Why::Shows(if layers.is_empty() { "uncovered" } else { "transparent" });
    }
    let videos: Vec<String> =
        shown.iter().filter(|l| l.asset.kind == AssetKind::Video).map(|l| l.clip.id.clone()).collect();
    if videos.is_empty() {
        return Why::Intended("image");
    }
    if shown.iter().filter(|l| l.asset.kind == AssetKind::Video).all(|l| l.clip.is_freeze()) {
        return Why::Intended("freeze_frame");
    }
    // A full-frame picture may hide the video under it, or only frame it if it is partly transparent.
    if shown.last().is_some_and(|top| top.asset.kind != AssetKind::Video && top.covers) {
        return Why::Shows("image_over_video");
    }
    Why::Plays(videos)
}

fn silent_at(project: &Project, t: i64) -> Why {
    let mut heard = Vec::new();
    for track in project.tracks.iter().filter(|track| !track.muted && track.kind != TrackKind::Text) {
        let main = track.id == MAIN_TRACK;
        for (index, clip) in track.clips.iter().enumerate() {
            let ClipContent::Media { asset_id, volume, .. } = &clip.content else { continue };
            if *volume <= 0.0 || !project.asset(asset_id).is_some_and(has_audio) {
                continue;
            }
            // A transition plays the clips on either side over the whole of it.
            let from = transition_window(clip).filter(|_| main && index > 0).map_or(clip.start_us, |w| w.0);
            let to =
                track.clips.get(index + 1).and_then(transition_window).filter(|_| main).map_or(clip.end_us(), |w| w.1);
            if t < from.min(clip.start_us) || t >= to.max(clip.end_us()) {
                continue;
            }
            heard.push(clip.id.clone());
        }
    }
    if heard.is_empty() { Why::Shows("nothing_heard") } else { Why::Plays(heard) }
}

/// Decodes the files of `clips` over the source of `range` and says whether they explain the stretch.
fn look(
    project: &Project,
    kind: Kind,
    range: &Range<i64>,
    fps: u32,
    clips: &[String],
    cancelled: &dyn Fn() -> bool,
) -> Result<Why> {
    let mut held = false;
    let mut loudest = None::<f64>;
    let (mut ended, mut faded) = (false, false);
    for id in clips {
        let clip = project.tracks.iter().flat_map(|t| &t.clips).find(|c| &c.id == id).context("The clip is gone")?;
        let ClipContent::Media { asset_id, volume, speed, fade_in_us, fade_out_us, .. } = &clip.content else {
            continue;
        };
        let asset = project.asset(asset_id).context("The clip's file is gone")?;
        let (first, after) = (source_time(clip, range.start), source_time(clip, range.end));
        let (from, to) = if after < first {
            (source_time(clip, (range.end - frame_time_us(1, fps)).max(range.start)), first)
        } else {
            // The first frame after the stretch starts there, or a little before.
            (first, after - 2 * NEAR_US)
        };
        let to = to.max(from + 1);
        let path = Path::new(&asset.path);
        match kind {
            Kind::Black => {
                if !look_at_picture(path, from, to, Need::Dark, cancelled)?.dark {
                    return Ok(Why::Plays(clips.to_vec()));
                }
            }
            Kind::Frozen => {
                // A hold shorter than a frozen picture on the timeline is the file's own end, in the file's time.
                let min_hold = (FREEZE_MIN_US as f64 * f64::from(*speed)) as i64;
                let seen = look_at_picture(path, from, to, Need::Still(min_hold), cancelled)?;
                if !seen.still {
                    return Ok(Why::Plays(clips.to_vec()));
                }
                held |= seen.ended;
            }
            Kind::Silent => {
                let heard = hear(path, from, to, cancelled)?;
                ended |= heard.ended;
                if let Some(db) = heard.loudest_db {
                    let gain = f64::from(*volume) * fade_peak(clip, *fade_in_us, *fade_out_us, range);
                    let mixed = db + 20.0 * gain.log10();
                    faded |= db > QUIET_SOURCE_DB && mixed <= QUIET_SOURCE_DB;
                    loudest = Some(loudest.map_or(mixed, |l| l.max(mixed)));
                }
            }
        }
    }
    Ok(match kind {
        Kind::Black => Why::Intended("dark_source"),
        Kind::Frozen if held => Why::Shows("held_last_frame"),
        Kind::Frozen => Why::Intended("still_source"),
        Kind::Silent if loudest.is_some_and(|db| db > QUIET_SOURCE_DB) => Why::Plays(clips.to_vec()),
        Kind::Silent if faded => Why::Intended("audio_fade"),
        Kind::Silent if ended => Why::Shows("past_source_end"),
        Kind::Silent => Why::Intended("quiet_source"),
    })
}

/// The loudest gain a clip's fades leave over `range` of the timeline; the mixer fades linearly.
fn fade_peak(clip: &Clip, fade_in_us: i64, fade_out_us: i64, range: &Range<i64>) -> f64 {
    let ramp = |n: i64, d: i64| if d > 0 { (n as f64 / d as f64).clamp(0.0, 1.0) } else { 1.0 };
    let last = (range.end - 1).max(range.start);
    (0..=8)
        .map(|k| range.start + (last - range.start) * k / 8 - clip.start_us)
        .map(|u| ramp(u, fade_in_us) * ramp(clip.duration_us - 1 - u, fade_out_us))
        .fold(0.0, f64::max)
}

#[derive(Clone, Copy, PartialEq)]
enum Need {
    Dark,
    /// Held is when the picture ends at least this long before the range does.
    Still(i64),
}

struct Seen {
    dark: bool,
    still: bool,
    /// The video ends before `to`, so a clip holds its last frame.
    ended: bool,
}

/// How the picture of the file at `path` looks from `from` to `to` in its own time.
fn look_at_picture(path: &Path, from: i64, to: i64, need: Need, cancelled: &dyn Fn() -> bool) -> Result<Seen> {
    let mut decoder = VideoDecoder::open_for_seeking(path)?;
    decoder.seek(from)?;
    let mut seen = Seen { dark: true, still: true, ended: false };
    let mut anchor: Option<Vec<u8>> = None;
    let mut see = |decoder: &mut VideoDecoder, t: i64, frame: &ff::util::frame::Video| -> Result<bool> {
        let (gw, gh) = grid_size(frame.width(), frame.height());
        let (w, h) = ((gw * CELL_SAMPLES) as u32, (gh * CELL_SAMPLES) as u32);
        let rgba = decoder.convert(frame, t, w, h)?;
        let cells = grid_of(colour_in(&rgba.data, rgba.width, false), rgba.width, rgba.height);
        Ok(match need {
            Need::Dark => {
                seen.dark &= dark_share(&cells) >= SOURCE_BLACK_SHARE;
                seen.dark
            }
            Need::Still(_) => {
                match &anchor {
                    Some(anchor) => seen.still &= picture_difference(anchor, &cells) <= SOURCE_STILL_DIFFERENCE,
                    None => anchor = Some(cells),
                }
                seen.still
            }
        })
    };
    let (mut covering, mut seen_at, mut last) = (None, None::<i64>, None::<i64>);
    loop {
        if cancelled() {
            bail!("CANCELLED: the check was stopped");
        }
        let Some((t, frame)) = decoder.next_frame()? else { break };
        if decoder.is_image() {
            see(&mut decoder, t, &frame)?;
            return Ok(seen);
        }
        if t <= from {
            covering = Some((t, frame));
            continue;
        }
        if let Some((ct, cf)) = covering.take() {
            seen_at = Some(ct);
            if !see(&mut decoder, ct, &cf)? {
                return Ok(seen);
            }
        }
        if t >= to {
            return Ok(seen);
        }
        last = Some(t);
        // Every frame is decoded, a few a second are compared: a moving picture keeps moving between them.
        if seen_at.is_some_and(|at| t - at < LOOK_EVERY_US) {
            continue;
        }
        seen_at = Some(t);
        if !see(&mut decoder, t, &frame)? {
            return Ok(seen);
        }
    }
    if let Some((ct, cf)) = covering.take() {
        last = Some(ct);
        see(&mut decoder, ct, &cf)?;
    }
    // The last frame shows until the next would start. A clip runs a little past its picture when its sound is
    // longer; held that briefly, the frozen picture is the file's own.
    let min_hold = if let Need::Still(min_hold) = need { min_hold } else { FREEZE_MIN_US };
    seen.ended = last.is_none_or(|t| to - (t + decoder.frame_duration_us) >= min_hold);
    Ok(seen)
}

struct Heard {
    /// The loudest block of about 21 ms in dBFS, `None` without any sound in the range.
    loudest_db: Option<f64>,
    /// The sound ends at least `SILENCE_MIN_US` before the range does.
    ended: bool,
}

/// The sound of the file at `path` from `from` to `to` in its own time.
fn hear(path: &Path, from: i64, to: i64, cancelled: &dyn Fn() -> bool) -> Result<Heard> {
    use ff::util::mathematics::{Rescale, Rounding};
    let mut input = open_input(path)?;
    let Some(stream) = audio_stream(&input) else {
        return Ok(Heard { loudest_db: None, ended: true });
    };
    let (index, time_base) = (stream.index(), stream.time_base());
    let mut decoder = ff::codec::context::Context::from_parameters(stream.parameters())?.decoder().audio()?;
    let origin = origin_us(&input);
    // A little early, since a seek in sound can land on the packet after.
    let ts = (from - 100_000).max(0).saturating_add(origin).rescale_with((1, 1_000_000), time_base, Rounding::Down);
    if unsafe { ff::ffi::avformat_seek_file(input.as_mut_ptr(), index as i32, i64::MIN, ts, ts, 0) } < 0 {
        input.seek(0, ..).ok();
    }
    let tb = f64::from(time_base);
    let mut loudest: Option<f64> = None;
    let (mut energy, mut count, mut channels, mut last) = (0.0f64, 0usize, 1usize, None::<i64>);
    let mut frame = ff::util::frame::Audio::empty();
    let mut done = false;
    let mut take = |frame: &ff::util::frame::Audio, loudest: &mut Option<f64>| -> bool {
        let rate = frame.rate().max(1) as i64;
        let Some(pts) = frame.timestamp().or(frame.pts()) else { return false };
        let start = (pts as f64 * tb * 1e6).round() as i64 - origin;
        let block = (rate as usize * BLOCK / 48_000).max(1);
        channels = frame.channels().max(1) as usize;
        for (k, power) in powers(frame).into_iter().enumerate() {
            let t = start + k as i64 * 1_000_000 / rate;
            if t < from {
                continue;
            }
            if t >= to {
                return true;
            }
            last = Some(t);
            energy += power;
            count += 1;
            if count == block {
                let db = 10.0 * (energy / (count * channels) as f64).max(1e-20).log10();
                *loudest = Some(loudest.map_or(db, |l| l.max(db)));
                (energy, count) = (0.0, 0);
            }
        }
        false
    };
    for (s, packet) in input.packets() {
        if cancelled() {
            bail!("CANCELLED: the check was stopped");
        }
        if s.index() != index || decoder.send_packet(&packet).is_err() {
            continue;
        }
        while decoder.receive_frame(&mut frame).is_ok() {
            done |= take(&frame, &mut loudest);
        }
        if done {
            break;
        }
    }
    if !done {
        decoder.send_eof().ok();
        while decoder.receive_frame(&mut frame).is_ok() {
            take(&frame, &mut loudest);
        }
    }
    if count > 0 {
        let db = 10.0 * (energy / (count * channels) as f64).max(1e-20).log10();
        loudest = Some(loudest.map_or(db, |l| l.max(db)));
    }
    Ok(Heard { loudest_db: loudest, ended: last.is_none_or(|t| to - t >= SILENCE_MIN_US) })
}

/// The sum over channels of each sample's square, for every sample of `frame`, in -1..1 full scale.
fn powers(frame: &ff::util::frame::Audio) -> Vec<f64> {
    use ff::format::Sample;
    let (n, channels) = (frame.samples(), frame.channels().max(1) as usize);
    let format = frame.format();
    let width = format.bytes();
    let value = |bytes: &[u8]| -> f64 {
        match format {
            Sample::U8(_) => (f64::from(bytes[0]) - 128.0) / 128.0,
            Sample::I16(_) => f64::from(i16::from_ne_bytes([bytes[0], bytes[1]])) / 32_768.0,
            Sample::I32(_) => f64::from(i32::from_ne_bytes(bytes[..4].try_into().unwrap())) / 2_147_483_648.0,
            Sample::I64(_) => i64::from_ne_bytes(bytes[..8].try_into().unwrap()) as f64 / 9_223_372_036_854_775_808.0,
            Sample::F32(_) => f64::from(f32::from_ne_bytes(bytes[..4].try_into().unwrap())),
            Sample::F64(_) => f64::from_ne_bytes(bytes[..8].try_into().unwrap()),
            _ => 0.0,
        }
    };
    let mut powers = vec![0.0; n];
    let planar = frame.is_planar();
    for (k, power) in powers.iter_mut().enumerate() {
        for ch in 0..channels {
            let (plane, at) = if planar { (ch, k * width) } else { (0, (k * channels + ch) * width) };
            let Some(bytes) = frame.data(plane).get(at..at + width) else { continue };
            let v = value(bytes);
            *power += v * v;
        }
    }
    powers
}

/// Frame times worth a look in the file, in pages, and the cuts they leave out; none in a file of sound alone.
fn look_times(project: &Project, measured: &Measured, found: &[Finding]) -> (Vec<Vec<i64>>, Option<LeftOut>) {
    // Timeline frames `first..last` are in the file; `found` is in timeline time.
    let (fps, start) = (measured.fps, measured.start_us);
    let first = frame_count(start, fps);
    let last = first + measured.frames;
    let time = |frame: u64| frame_time_us(frame - first, fps);
    let pages = |frames: Vec<u64>| -> Vec<Vec<i64>> {
        frames.chunks(LOOK_PAGE).map(|page| page.iter().map(|&frame| time(frame)).collect()).collect()
    };
    let mut at_findings = BTreeSet::new();
    for finding in found {
        for t in [finding.start_us, finding.end_us - 1] {
            let at = frame_count(t + 1 + NEAR_US, fps);
            if at > first && at <= last {
                at_findings.insert(at - 1);
            }
        }
    }
    // Each cut is the first frame after it, which a file that ends there does not have.
    let clips = project.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden).flat_map(|t| &t.clips);
    let cuts: BTreeSet<u64> = clips
        .filter(|clip| matches!(clip.content, ClipContent::Media { .. }))
        .flat_map(|clip| [clip.start_us, clip.end_us()])
        .filter(|&edge| edge > start && edge < start + measured.duration_us)
        .map(|edge| frame_count(edge, fps))
        .filter(|&at| at >= first && at <= last)
        .collect();
    let around = |at: u64| [at.checked_sub(1).filter(|&f| f >= first), Some(at).filter(|&f| f < last)];
    let frames = |cuts: &BTreeSet<u64>| cuts.iter().flat_map(|&at| around(at)).flatten().collect::<BTreeSet<u64>>();
    if cuts.len() <= ALL_CUTS {
        return (pages(at_findings.union(&frames(&cuts)).copied().collect()), None);
    }

    let most = ALL_CUTS.saturating_sub(at_findings.len() / 2).max(MIN_CUTS);
    let risky = risky_cuts(project, measured, &cuts, first);
    let mut chosen: BTreeSet<u64> = risky.iter().take(most / 2).map(|&(_, at)| at).collect();
    // A title is looked at once: it can run off the picture or hide what is under it.
    let titles = project.tracks.iter().filter(|t| !t.hidden && !t.is_captions()).flat_map(|t| &t.clips);
    let mut titled = 0;
    for clip in titles.filter(|c| matches!(c.content, ClipContent::Text { .. } | ClipContent::Graphic { .. })) {
        let shown = frame_count(clip.start_us, fps)..frame_count(clip.end_us(), fps);
        let over: Vec<u64> = cuts.range(shown).copied().collect();
        if titled < most / 4 && !over.is_empty() && !over.iter().any(|at| chosen.contains(at)) {
            chosen.insert(over[over.len() / 2]);
            titled += 1;
        }
    }
    let foremost: BTreeSet<u64> = at_findings.union(&frames(&chosen)).copied().collect();
    let rest: Vec<u64> = cuts.difference(&chosen).copied().collect();
    let more = most - chosen.len();
    let sample: BTreeSet<u64> = (0..more).map(|k| rest[(2 * k + 1) * rest.len() / (2 * more)]).collect();
    let others = frames(&sample);
    let listed = foremost.iter().chain(others.difference(&foremost)).copied().collect();
    let out: Vec<u64> = rest.into_iter().filter(|at| !sample.contains(at)).collect();
    let (mut listed_first, others): (Vec<u64>, Vec<u64>) =
        out.iter().partition(|&at| risky.iter().any(|&(changed, cut)| cut == *at && changed >= MOVED));
    let (cuts, risky) = (out.len(), listed_first.len());
    listed_first.extend(others);
    let left_out = LeftOut {
        cuts,
        risky,
        how: "frame_time_us leaves these cuts out; the first risky of cuts_us may jump or flash. When the frames you saw show something wrong, or the user asks, look at more with inspect_frames(export_job_id, times_us): a time of cuts_us is the frame after the cut, 1000 less the one before it",
        cuts_us: listed_first.into_iter().filter(|&at| at < last).take(MAX_LEFT_OUT).map(time).collect(),
    };
    (pages(listed), Some(left_out))
}

/// The `cuts`, each the first timeline frame after it, that look like a mistake, worst first: a flash of another
/// picture beside the cut or between it and the next, then jumps within one shot, where the same file plays on at the
/// same size, by how much of the picture they change. `first` is the file's first frame.
fn risky_cuts(project: &Project, measured: &Measured, cuts: &BTreeSet<u64>, first: u64) -> Vec<(f32, u64)> {
    let fps = measured.fps;
    let changed = |frame: u64| {
        frame.checked_sub(first).and_then(|i| measured.changed.get(i as usize)).copied().unwrap_or_default()
    };
    let framed = |clip: &Clip| match &clip.content {
        ClipContent::Media { asset_id, transform, .. } => Some((asset_id.clone(), transform.scale)),
        _ => None,
    };
    let main = project.tracks.iter().find(|track| track.id == MAIN_TRACK);
    let one_shot: BTreeSet<u64> = main
        .into_iter()
        .flat_map(|track| track.clips.windows(2))
        .filter(|pair| pair[0].end_us() == pair[1].start_us && pair[1].transition_in.is_none())
        .filter(|pair| {
            framed(&pair[0])
                .zip(framed(&pair[1]))
                .is_some_and(|((a, before), (b, after))| a == b && (before / after.max(1e-3) - 1.0).abs() <= 0.01)
        })
        .map(|pair| frame_count(pair[1].start_us, fps))
        .collect();
    // A transition changes the whole picture beside its cut on purpose.
    let blended: BTreeSet<u64> = main
        .into_iter()
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.transition_in.is_some())
        .map(|clip| frame_count(clip.start_us, fps))
        .collect();
    let near = frame_count(FLASH_US, fps);
    let mut risky: Vec<(f32, u64)> = cuts
        .iter()
        .filter_map(|&at| {
            let within = (at.saturating_sub(near)..=at + near)
                .any(|frame| !cuts.contains(&frame) && changed(frame) >= OTHER_PICTURE);
            let between = changed(at) >= MOVED && cuts.range(at + 1..=at + near).any(|&next| changed(next) >= MOVED);
            let flash = !blended.contains(&at) && (within || between);
            let jump = one_shot.contains(&at) && (STILL..OTHER_PICTURE).contains(&changed(at));
            (flash || jump).then(|| (if flash { 1.0 } else { changed(at) }, at))
        })
        .collect();
    risky.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    risky
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        (0..w * h).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect()
    }

    #[test]
    fn a_frame_with_a_caption_on_black_is_black_and_a_dim_one_is_not() {
        let (w, h) = (1080, 1920);
        let mut frame = solid(w, h, [0; 3]);
        // A white caption over 1 % of the picture.
        for y in 1500..1540 {
            for x in 300..780 {
                frame[(y * w as usize + x) * 4..][..3].fill(255);
            }
        }
        let mut watch = Watch::new(30, 0, 1_000_000);
        watch.frame(0, &frame, w, h, false);
        watch.frame(1, &solid(w, h, [40; 3]), w, h, false);
        assert_eq!(watch.finish().black, [0..1]);
    }

    #[test]
    fn a_frozen_picture_needs_half_a_second_and_three_frames() {
        let (w, h) = (64, 36);
        let measure = |fps: u32, frames: &[u8]| {
            let mut watch = Watch::new(fps, 0, frame_time_us(frames.len() as u64, fps));
            for (i, value) in frames.iter().enumerate() {
                watch.frame(i as u64, &solid(w, h, [*value, 100, 100]), w, h, false);
            }
            watch.finish().frozen
        };
        // 15 frames at 30 fps hold 0.5 s; 14 do not.
        let mut held: Vec<u8> = (0..10).map(|i| i * 20).collect();
        held.extend([200; 14]);
        held.push(10);
        assert_eq!(measure(30, &held), []);
        held.insert(10, 200);
        assert_eq!(measure(30, &held), [10..25]);
        // At 4 fps two frames last half a second and are still not a frozen picture; three are.
        assert_eq!(measure(4, &[0, 50, 50, 100]), []);
        assert_eq!(measure(4, &[0, 50, 50, 50]), [1..4]);
    }

    /// A project of `count` clips of a second of one file, cut into each other.
    fn clips_of_one_file(count: i64) -> Project {
        let mut project = Project::new("t");
        let asset: Asset = serde_json::from_value(serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v",
            "kind": "video", "durationUs": 1_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": false,
            "rotation": 0}))
        .unwrap();
        project.apply(crate::edit::EditCmd::AddAssets { assets: vec![asset] }).unwrap();
        project.apply(crate::edit::EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let one = project.tracks[0].clips[0].clone();
        project.tracks[0].clips =
            (0..count).map(|i| Clip { id: format!("c{i}"), start_us: i * 1_000_000, ..one.clone() }).collect();
        project
    }

    #[test]
    fn a_long_video_lists_what_may_be_wrong_first_and_counts_the_cuts_left_out() {
        let look = |clips: i64, changes: &[(usize, f32)], found: &[Finding]| {
            let mut project = clips_of_one_file(clips);
            let title = crate::edit::EditCmd::AddText {
                start_us: 90_500_000,
                text: "Title".into(),
                style: serde_json::from_str(r##"{"fontSize":60,"color":"#ffffff"}"##).unwrap(),
                duration_us: None,
                transform: None,
                anim_in: None,
                anim_out: None,
            };
            project.apply(title).unwrap();
            let frames = clips as u64 * 30;
            let mut changed = vec![0.01; frames as usize];
            for &(frame, share) in changes {
                changed[frame] = share;
            }
            let measured = Measured { fps: 30, frames, duration_us: clips * 1_000_000, changed, ..Measured::default() };
            look_times(&project, &measured, found)
        };
        let (all, none) = look(17, &[], &[]);
        assert_eq!((all.concat().len(), none), (32, None), "both sides of 16 cuts");

        // A jump at 40 s, a flash of another shot ending at 70 s and a black stretch from 20.2 s.
        let black = Finding { kind: Kind::Black, start_us: 20_200_000, end_us: 20_800_000, cause: None };
        let (pages, left_out) = look(111, &[(1200, 0.3), (2097, 0.9)], &[black]);
        let left_out = left_out.unwrap();
        let frames: Vec<i64> = pages.concat();
        assert_eq!((pages.len(), left_out.cuts, left_out.risky), (2, 95, 0));
        // The title from 90.5 s to 93.5 s is seen at its middle cut.
        let first = [20_200_000, 20_766_667, 39_966_667, 40_000_000, 69_966_667, 70_000_000, 91_966_667, 92_000_000];
        assert_eq!(frames[..8], first);
        assert!(left_out.cuts_us.iter().all(|t| !frames.contains(t)), "{left_out:?}");

        // Three frames of the speaker between two pictures over them, at 55.5 s.
        let mut covered = clips_of_one_file(111);
        let mut overlay = covered.tracks[0].clone();
        overlay.id = "overlay".into();
        overlay.clips.truncate(2);
        (overlay.clips[0].start_us, overlay.clips[0].duration_us) = (54_500_000, 1_000_000);
        overlay.clips[1].start_us = 55_600_000;
        covered.tracks.push(overlay);
        let mut changed = vec![0.01; 111 * 30];
        (changed[1665], changed[1668]) = (0.4, 0.4);
        let measured = Measured { fps: 30, frames: 3330, duration_us: 111_000_000, changed, ..Measured::default() };
        let (pages, _) = look_times(&covered, &measured, &[]);
        assert_eq!(pages[0][..2], [55_466_667, 55_500_000], "the frame before the flash and the flash");

        let jumps: Vec<(usize, f32)> = (1..111).map(|cut| (cut * 30, 0.2 + cut as f32 / 1000.0)).collect();
        let (pages, left_out) = look(111, &jumps, &[]);
        assert!(pages[0].contains(&109_000_000), "the largest jumps first: {pages:?}");
        let left_out = left_out.unwrap();
        assert_eq!((pages.concat().len(), left_out.cuts, left_out.risky, left_out.cuts_us.len()), (32, 94, 94, 94));
    }

    #[test]
    fn stopping_stops_the_check_of_a_long_silent_video_of_many_clips() {
        let project = clips_of_one_file(7200);
        let duration_us = 7_200_000_000;
        let measured = Measured {
            fps: 30,
            frames: 216_000,
            duration_us,
            silent: vec![0..duration_us * 48_000 / 1_000_000],
            ..Measured::default()
        };
        let started = std::time::Instant::now();
        let stopped = review(&project, &measured, &|| true, &mut |_| {});
        assert!(format!("{:#}", stopped.unwrap_err()).starts_with("CANCELLED"));
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "took {:?}", started.elapsed());
    }
}
