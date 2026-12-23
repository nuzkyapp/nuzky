//! Follows an object marked in a clip through its frames (`nuzky_engine::object`) with EdgeTAM: points on the object
//! give its outline in the marked frame, and what the model remembers of that frame and the last few gives it in the
//! next. The network's four parts are run one after another as `EdgeTamVideoModel` of Hugging Face's transformers does.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use nuzky_engine::matte::LONG_SIDE;
use nuzky_engine::model::{Asset, Clip, CutoutMark, Project};
use nuzky_engine::object::{self, Frames, From, Objects, Outline, Seen, Track, Writer};
use ort::session::Session;
use ort::value::Tensor;

use crate::frame::Frame;
use crate::matte::give_way;
use crate::models;
use crate::nets::{cancellable, check_cancel, ort_error, session};

/// The side of the square the model looks at a frame in, of the outlines it answers and of its smallest features.
const SIDE: usize = 1024;
const GRID: usize = 256;
const CELLS: usize = 64 * 64;
const FEATURES: usize = 256;
/// Values of one token of the memory, tokens that remember one frame, and tokens of one pointer to the object.
const TOKEN: usize = 64;
const FRAME_TOKENS: usize = 512;
/// How many of the last frames the model looks back at, and how many of their pointers.
const REMEMBERED: usize = 6;
const POINTERS: usize = 15;
/// Two tensors of the network that belong to none of its parts: how long ago a remembered frame was, 7 × 64, and what is
/// added to the features of a frame nothing is remembered before, 256. From `yonigozlan/EdgeTAM-hf` at c266ce5,
/// Apache-2.0, Meta.
const CONSTANTS: &[u8; 2816] = include_bytes!("edgetam-memory.f32");
/// Frames further apart than this are each followed; closer ones, as of slow motion, share the model's look.
const FOLLOWED_FPS: f64 = 32.0;
/// Below this the model does not trust its own outline.
const SURE: f32 = 0.7;
/// Outlines of fewer cells of the grid are specks.
const SPECK: usize = 12;
/// A point the model did not follow, and one that takes away, gets a dot of this many cells around it, which the edge of
/// the outline cannot close.
const DOT: f32 = 4.0;
/// The value of the grid in such a dot.
const CERTAIN: f32 = 8.0;

fn constant(range: std::ops::Range<usize>) -> Vec<f32> {
    CONSTANTS[range.start * 4..range.end * 4].as_chunks::<4>().0.iter().map(|v| f32::from_le_bytes(*v)).collect()
}

/// What the model sees in one frame.
struct Features {
    fine: Vec<f32>,
    middle: Vec<f32>,
    coarse: Vec<f32>,
    places: Vec<f32>,
}

/// Runs a part whose inputs keep their size on a Mac's graphics chip, four to six times as fast with the same answers to
/// four decimal places; on the processor elsewhere and where the chip cannot.
fn on_chip(path: &Path, threads: usize) -> Result<Session> {
    if let Some(session) = chip(path, &[]) {
        return Ok(session);
    }
    session(path, threads)
}

/// A session on the graphics chip, with the sizes the model leaves open set to these.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn chip(path: &Path, sizes: &[(&str, i64)]) -> Option<Session> {
    #[cfg(target_os = "macos")]
    {
        use ort::ep::coreml::{ComputeUnits, CoreML, ModelFormat};
        let chip = CoreML::default()
            .with_model_format(ModelFormat::MLProgram)
            .with_compute_units(ComputeUnits::CPUAndGPU)
            .with_static_input_shapes(true)
            .build()
            .error_on_failure();
        let build = || -> Result<Session> {
            crate::runtime::require()?;
            let mut builder =
                Session::builder().map_err(ort_error)?.with_execution_providers([chip]).map_err(ort_error)?;
            for (name, size) in sizes {
                builder = builder.with_dimension_override(*name, *size).map_err(ort_error)?;
            }
            builder.commit_from_file(path).map_err(ort_error)
        };
        match build() {
            Ok(session) => return Some(session),
            Err(error) => log::warn!("Following objects on the processor: {error:#}"),
        }
    }
    None
}

struct Encoder(Session);

impl Encoder {
    fn load(dir: &Path, threads: usize) -> Result<Self> {
        Ok(Self(on_chip(&models::OBJECT_ENCODER.path(dir), threads)?))
    }

    fn look(&mut self, square: &[u8], cancel: &AtomicBool) -> Result<Features> {
        const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
        const STD: [f32; 3] = [0.229, 0.224, 0.225];
        let mut input = vec![0f32; 3 * SIDE * SIDE];
        for (c, plane) in input.as_chunks_mut::<{ SIDE * SIDE }>().0.iter_mut().enumerate() {
            let table: [f32; 256] = std::array::from_fn(|v| (v as f32 / 255.0 - MEAN[c]) / STD[c]);
            plane.iter_mut().zip(square.as_chunks::<4>().0).for_each(|(out, p)| *out = table[p[c] as usize]);
        }
        let input = tensor(&[1, 3, SIDE, SIDE], input)?;
        let session = &mut self.0;
        cancellable(cancel, |options| {
            let out = session.run_with_options(ort::inputs!["pixel_values" => input], options).map_err(ort_error)?;
            let take = |name: &str| values(&out[name]);
            Ok(Features {
                fine: take("feats0")?,
                middle: take("feats1")?,
                coarse: take("feats2")?,
                places: take("pos2")?,
            })
        })
    }
}

fn tensor(shape: &[usize], data: Vec<f32>) -> Result<Tensor<f32>> {
    Tensor::from_array((shape.to_vec(), data)).map_err(ort_error)
}

fn values(value: &ort::value::DynValue) -> Result<Vec<f32>> {
    Ok(value.try_extract_tensor::<f32>().map_err(ort_error)?.1.to_vec())
}

/// `channels` planes of the smallest features as one row for each place, and back.
fn by_place(planes: &[f32]) -> Vec<f32> {
    transposed(planes, CELLS)
}

fn by_plane(places: &[f32]) -> Vec<f32> {
    transposed(places, FEATURES)
}

/// Rows of `width` values as columns, in small squares, which keeps to memory that is at hand.
fn transposed(values: &[f32], width: usize) -> Vec<f32> {
    const SQUARE: usize = 32;
    let height = values.len() / width;
    let mut out = vec![0.0; values.len()];
    for top in (0..height).step_by(SQUARE) {
        for left in (0..width).step_by(SQUARE) {
            for y in top..(top + SQUARE).min(height) {
                for x in left..(left + SQUARE).min(width) {
                    out[x * height + y] = values[y * width + x];
                }
            }
        }
    }
    out
}

/// The object in one frame.
#[derive(Clone)]
struct Found {
    /// `GRID` × `GRID` values, positive on the object.
    grid: Arc<Vec<f32>>,
    /// How well the model thinks the outline fits, 0 to 1.
    fits: f32,
    /// Positive when the object is in the picture.
    there: f32,
    pointer: Vec<f32>,
}

impl Found {
    fn seen(&self) -> Seen {
        if self.there <= 0.0 || self.grid.iter().filter(|v| **v > 0.0).count() < SPECK {
            Seen::Gone
        } else if self.fits < SURE {
            Seen::Unsure
        } else {
            Seen::Sure
        }
    }
}

/// A frame as the model remembers it.
#[derive(Clone)]
struct Remembered {
    tokens: Arc<Vec<f32>>,
    pointer: Vec<f32>,
}

/// Everything but the encoder.
struct Follower {
    decoder: Session,
    attention: Session,
    /// The same on the graphics chip, once as much is remembered as ever is; none before, or where the chip cannot.
    full_attention: Option<Option<Session>>,
    models_dir: PathBuf,
    memory: Session,
    /// Where in the picture the tokens of a remembered frame lie; the same for all.
    token_places: Vec<f32>,
    ages: Vec<f32>,
    nothing: Vec<f32>,
}

impl Follower {
    fn load(dir: &Path, threads: usize) -> Result<Self> {
        Ok(Self {
            decoder: session(&models::OBJECT_DECODER.path(dir), threads)?,
            attention: session(&models::OBJECT_ATTENTION.path(dir), threads)?,
            full_attention: None,
            models_dir: dir.to_owned(),
            memory: on_chip(&models::OBJECT_MEMORY.path(dir), threads)?,
            token_places: Vec::new(),
            ages: constant(0..7 * TOKEN),
            nothing: constant(7 * TOKEN..7 * TOKEN + FEATURES),
        })
    }

    /// The outline the points ask for in a frame whose features were brought together with the memory in `coarse`;
    /// without points the one the memory asks for.
    fn outline(
        &mut self,
        seen: &Features,
        coarse: Vec<f32>,
        points: &[([f32; 2], bool)],
        cancel: &AtomicBool,
    ) -> Result<Found> {
        let count = points.len().max(1);
        let (mut places, mut labels) = (vec![0f32; count * 2], vec![-1i32; count]);
        for (i, (point, on)) in points.iter().enumerate() {
            places[i * 2..][..2].copy_from_slice(&point.map(|v| v * SIDE as f32));
            labels[i] = i32::from(*on);
        }
        let inputs = ort::inputs![
            "feats0" => tensor(&[1, 32, GRID, GRID], seen.fine.clone())?,
            "feats1" => tensor(&[1, 64, 128, 128], seen.middle.clone())?,
            "feats2" => tensor(&[1, FEATURES, 64, 64], coarse)?,
            "input_points" => tensor(&[1, 1, count, 2], places)?,
            "input_labels" => Tensor::from_array((vec![1, 1, count], labels)).map_err(ort_error)?,
        ];
        let session = &mut self.decoder;
        let (grids, fits, pointers, there) = cancellable(cancel, |options| {
            let out = session.run_with_options(inputs, options).map_err(ort_error)?;
            let take = |name: &str| values(&out[name]);
            Ok((take("masks")?, take("iou_scores")?, take("object_pointers")?, take("object_score_logits")?))
        })?;
        ensure!(
            grids.len() == 4 * GRID * GRID && fits.len() == 4 && pointers.len() == 4 * FEATURES && there.len() == 1,
            "Unexpected outlines of an object"
        );
        // The first answers several points; one point may mean a part or the whole, so the best of the other three.
        let best = if points.len() > 1 { 0 } else { (1..4).max_by(|&a, &b| fits[a].total_cmp(&fits[b])).unwrap_or(1) };
        Ok(Found {
            grid: Arc::new(grids[best * GRID * GRID..][..GRID * GRID].to_vec()),
            fits: fits[best],
            there: there[0],
            pointer: pointers[best * FEATURES..][..FEATURES].to_vec(),
        })
    }

    fn remember(&mut self, seen: &Features, found: &Found, marked: bool, cancel: &AtomicBool) -> Result<Remembered> {
        let grid = enlarged(&found.grid);
        let inputs = ort::inputs![
            "vision_features" => tensor(&[1, FEATURES, 64, 64], seen.coarse.clone())?,
            "pred_masks_high_res" => tensor(&[1, 1, SIDE, SIDE], grid)?,
            "is_mask_from_pts" => Tensor::from_array((vec![1usize], vec![marked])).map_err(ort_error)?,
        ];
        let session = &mut self.memory;
        let (tokens, places) = cancellable(cancel, |options| {
            let out = session.run_with_options(inputs, options).map_err(ort_error)?;
            Ok((values(&out["memory_tokens"])?, values(&out["memory_pos_enc"])?))
        })?;
        ensure!(tokens.len() == FRAME_TOKENS * TOKEN && places.len() == tokens.len(), "Unexpected memory of an object");
        self.token_places = places;
        Ok(Remembered { tokens: Arc::new(tokens), pointer: found.pointer.clone() })
    }

    /// The features of a frame with what is remembered of the marked one and the last ones, the latest last.
    fn recall(
        &mut self,
        seen: &Features,
        marked: &Remembered,
        last: &[Remembered],
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>> {
        // The marked frame counts as the oldest whenever it was.
        let recent = &last[last.len().saturating_sub(REMEMBERED)..];
        let frames: Vec<(&Remembered, usize)> = std::iter::once((marked, 6))
            .chain(recent.iter().enumerate().map(|(i, r)| (r, recent.len() - 1 - i)))
            .collect();
        let (mut tokens, mut places) = (Vec::new(), Vec::new());
        for (frame, age) in &frames {
            tokens.extend_from_slice(&frame.tokens);
            let age = &self.ages[age * TOKEN..][..TOKEN];
            places.extend(
                self.token_places.as_chunks::<TOKEN>().0.iter().flat_map(|p| p.iter().zip(age).map(|(p, a)| p + a)),
            );
        }
        let pointers: Vec<f32> = std::iter::once(marked)
            .chain(last.iter().rev().take(POINTERS))
            .flat_map(|r| r.pointer.iter().copied())
            .collect();
        let (spatial, pointed) = (tokens.len() / TOKEN, pointers.len() / TOKEN);
        let inputs = ort::inputs![
            "current_vision_features" => tensor(&[CELLS, 1, FEATURES], by_place(&seen.coarse))?,
            "current_vision_position_embeddings" => tensor(&[CELLS, 1, FEATURES], by_place(&seen.places))?,
            "spatial_memory" => tensor(&[spatial, 1, TOKEN], tokens)?,
            "spatial_memory_position_embeddings" => tensor(&[spatial, 1, TOKEN], places)?,
            "pointer_memory_position_embeddings" => tensor(&[pointed, 1, TOKEN], vec![0.0; pointers.len()])?,
            "pointer_memory" => tensor(&[pointed, 1, TOKEN], pointers)?,
        ];
        let full = spatial == (1 + REMEMBERED) * FRAME_TOKENS && pointed == (1 + POINTERS) * (FEATURES / TOKEN);
        let on_chip = if full {
            let path = models::OBJECT_ATTENTION.path(&self.models_dir);
            let sizes = [("spatial_len", spatial as i64), ("pointer_len", pointed as i64)];
            self.full_attention.get_or_insert_with(|| chip(&path, &sizes)).as_mut()
        } else {
            None
        };
        let session = on_chip.unwrap_or(&mut self.attention);
        let together = cancellable(cancel, |options| {
            let out = session.run_with_options(inputs, options).map_err(ort_error)?;
            values(&out["conditioned_features"])
        })?;
        ensure!(together.len() == CELLS * FEATURES, "Unexpected features of an object");
        Ok(by_plane(&together))
    }

    /// The object as marked in a frame. What is taken away goes only where the brush was: asked again with those points
    /// too, the network may let go of a leg as well as of the car behind it.
    fn marked(&mut self, seen: &Features, mark: &CutoutMark, cancel: &AtomicBool) -> Result<Found> {
        let on = mark.add.iter().map(|p| (*p, true));
        let mut found = self.selected(seen, &on.clone().collect::<Vec<_>>(), cancel)?;
        let mut taken = vec![false; GRID * GRID];
        // The network may let go of a few cells only, too few to show.
        let erased: Vec<_> = mark.remove.iter().copied().filter(|p| value_at(&found.grid, *p) > 0.0).collect();
        if !mark.remove.is_empty() {
            let points: Vec<_> = on.chain(mark.remove.iter().map(|p| (*p, false))).collect();
            let less = self.selected(seen, &points, cancel)?;
            taken = parts_at(&mark.remove, |i| found.grid[i] > 0.0 && less.grid[i] <= 0.0);
            let grid = Arc::make_mut(&mut found.grid);
            for i in (0..grid.len()).filter(|&i| taken[i]) {
                grid[i] = less.grid[i];
            }
            found.fits = found.fits.min(less.fits);
        }
        let grid = Arc::make_mut(&mut found.grid);
        for point in mark.add.iter().filter(|p| !taken[cell(**p)] && value_at(grid, **p) <= 0.0).collect::<Vec<_>>() {
            dot(grid, *point, CERTAIN);
        }
        for point in erased {
            dot(grid, point, -CERTAIN);
        }
        // The user says that it is there.
        found.there = found.there.max(1.0);
        Ok(found)
    }

    /// What the network selects for these points. A second look, at the frame with the outline just found remembered,
    /// brings the parts the points did not touch and clears the outline up; it counts unless it follows the points less.
    fn selected(&mut self, seen: &Features, points: &[([f32; 2], bool)], cancel: &AtomicBool) -> Result<Found> {
        let nothing = &self.nothing;
        let coarse = seen.coarse.iter().enumerate().map(|(i, v)| v + nothing[i / CELLS]).collect();
        let first = self.outline(seen, coarse, points, cancel)?;
        let remembered = self.remember(seen, &first, true, cancel)?;
        let coarse = self.recall(seen, &remembered, &[], cancel)?;
        let second = self.outline(seen, coarse, &[], cancel)?;
        let kept = |found: &Found| points.iter().filter(|(p, on)| (value_at(&found.grid, *p) > 0.0) == *on).count();
        Ok(if second.there > 0.0 && kept(&second) >= kept(&first) { second } else { first })
    }
}

/// The connected cells for which `inside` holds that one of `points` lies in.
fn parts_at(points: &[[f32; 2]], inside: impl Fn(usize) -> bool) -> Vec<bool> {
    let mut found = vec![false; GRID * GRID];
    let mut next: Vec<usize> = points.iter().map(|p| cell(*p)).collect();
    while let Some(i) = next.pop() {
        if found[i] || !inside(i) {
            continue;
        }
        found[i] = true;
        let (x, y) = (i % GRID, i / GRID);
        let around = [
            (x > 0, i.wrapping_sub(1)),
            (x + 1 < GRID, i + 1),
            (y > 0, i.wrapping_sub(GRID)),
            (y + 1 < GRID, i + GRID),
        ];
        next.extend(around.into_iter().filter(|(there, _)| *there).map(|(_, to)| to));
    }
    found
}

fn cell([x, y]: [f32; 2]) -> usize {
    let at = |v: f32| ((v * GRID as f32) as usize).min(GRID - 1);
    at(y) * GRID + at(x)
}

fn value_at(grid: &[f32], point: [f32; 2]) -> f32 {
    grid[cell(point)]
}

fn dot(grid: &mut [f32], [x, y]: [f32; 2], value: f32) {
    let (cx, cy) = (x * GRID as f32, y * GRID as f32);
    for (i, v) in grid.iter_mut().enumerate() {
        let (dx, dy) = ((i % GRID) as f32 + 0.5 - cx, (i / GRID) as f32 + 0.5 - cy);
        if dx * dx + dy * dy <= DOT * DOT {
            *v = value;
        }
    }
}

/// The grid as large as the picture the model looks at.
fn enlarged(grid: &[f32]) -> Vec<f32> {
    let place = |i: usize| {
        let at = ((i as f32 + 0.5) * GRID as f32 / SIDE as f32 - 0.5).clamp(0.0, GRID as f32 - 1.0);
        (at as usize, (at as usize + 1).min(GRID - 1), at.fract())
    };
    let columns: Vec<_> = (0..SIDE).map(place).collect();
    let mut out = Vec::with_capacity(SIDE * SIDE);
    for (y0, y1, fy) in (0..SIDE).map(place) {
        let (top, bottom) = (&grid[y0 * GRID..][..GRID], &grid[y1 * GRID..][..GRID]);
        out.extend(columns.iter().map(|&(x0, x1, fx)| {
            let row = |r: &[f32]| r[x0] * (1.0 - fx) + r[x1] * fx;
            row(top) * (1.0 - fy) + row(bottom) * fy
        }));
    }
    out
}

/// What following a track goes on from: the last frame the model looked at, its outline and what it remembers.
#[derive(Clone)]
struct Trail {
    t_us: i64,
    found: Found,
    last: Vec<Remembered>,
}

const TRAIL: &[u8; 4] = b"NZT1";

impl Trail {
    fn save(&self, path: &Path) -> Result<()> {
        let mut bytes = Vec::from(&TRAIL[..]);
        bytes.extend(self.t_us.to_le_bytes());
        bytes.extend((self.last.len() as u32).to_le_bytes());
        let mut put = |values: &[f32]| values.iter().for_each(|v| bytes.extend(v.to_le_bytes()));
        put(&[self.found.fits, self.found.there]);
        put(&self.found.grid);
        put(&self.found.pointer);
        for (i, frame) in self.last.iter().enumerate() {
            put(&frame.pointer);
            // Only the last few are looked back at whole.
            if i + REMEMBERED >= self.last.len() {
                put(&frame.tokens);
            }
        }
        let part = path.with_extension(format!("{}.part", nuzky_engine::edit::new_id()));
        let written = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path));
        if written.is_err() {
            std::fs::remove_file(&part).ok();
        }
        written.context("CACHE_UNAVAILABLE: writing what the model remembers of an object")
    }

    /// `None` when there is none or it is damaged, so the track starts at its mark again.
    fn load(path: &Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        let rest = bytes.strip_prefix(TRAIL)?;
        let (t_us, rest) = rest.split_first_chunk::<8>()?;
        let (count, rest) = rest.split_first_chunk::<4>()?;
        let count = u32::from_le_bytes(*count) as usize;
        if count > POINTERS || !rest.len().is_multiple_of(4) {
            return None;
        }
        let mut values = rest.as_chunks::<4>().0.iter().map(|v| f32::from_le_bytes(*v));
        let mut take = |n: usize| Some(values.by_ref().take(n).collect::<Vec<f32>>()).filter(|v| v.len() == n);
        let head = take(2)?;
        let (grid, pointer) = (take(GRID * GRID)?, take(FEATURES)?);
        let mut last = Vec::with_capacity(count);
        for i in 0..count {
            let pointer = take(FEATURES)?;
            let tokens = if i + REMEMBERED >= count { take(FRAME_TOKENS * TOKEN)? } else { Vec::new() };
            last.push(Remembered { tokens: Arc::new(tokens), pointer });
        }
        let found = Found { grid: Arc::new(grid), fits: head[0], there: head[1], pointer };
        values.next().is_none().then_some(Trail { t_us: i64::from_le_bytes(*t_us), found, last })
    }
}

/// Cores for each of the two halves of the work, which run beside each other; more make neither faster.
fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 3).clamp(2, 4))
}

/// Every how many frames the model looks: high frame rates move little from one to the next.
fn stride(asset: &Asset) -> usize {
    ((asset.fps / FOLLOWED_FPS).ceil() as usize).max(1)
}

/// Follows the object along each of `tracks` of a file, as `nuzky_engine::object::missing` names them.
pub fn prepare_file(
    asset: &Asset,
    tracks: &[Track],
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    models::require(models::OBJECT, models_dir)?;
    let _lock = object::lock(cache_dir, asset, &mut |_| check_cancel(cancel))?;
    let all = object::chunks_left(cache_dir, asset, tracks) as f32;
    if all == 0.0 {
        return Ok(());
    }
    // A brush just put away leaves its model, which takes a second or two to load.
    let left = LOOKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take_if(|look| look.put_away);
    let (mut encoder, mut follower) = match left.filter(|look| look.models_dir == models_dir) {
        Some(look) => (look.encoder, look.follower),
        None => (Encoder::load(models_dir, threads())?, Follower::load(models_dir, threads())?),
    };
    let mut done = 0.0;
    for track in tracks {
        let left = object::chunks_left(cache_dir, asset, std::slice::from_ref(track)) as f32;
        follow(asset, track, cache_dir, (&mut encoder, &mut follower), cancel, &mut |p| {
            progress((done + p * left) / all)
        })?;
        done += left;
    }
    Ok(())
}

/// A frame on its way from the file to the model.
struct Step {
    t_us: i64,
    square: Vec<u8>,
    /// None for one between two the model looks at.
    seen: Option<Features>,
}

fn follow(
    asset: &Asset,
    track: &Track,
    cache_dir: &Path,
    (encoder, follower): (&mut Encoder, &mut Follower),
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let Some(next) = object::next_chunk(cache_dir, asset, track) else { return Ok(()) };
    let kept = object::memory_path(cache_dir, asset, track);
    let chunks = track.chunks();
    // Without what was remembered at the end of the chunks made before, they are made again.
    let trail = if next == chunks[0] { None } else { Trail::load(&kept) };
    let first = if trail.is_some() { next } else { chunks[0] };
    let mut frames = Frames::open(asset, SIDE as u32)?;
    let [size, upright] = frames.sizes();
    let mut writer = Writer::new(cache_dir, asset, track, size, first)?;

    // The marked frame, which the rest follows, comes from its points each time.
    frames.start(From::Mark(track.mark.at_us), track.backward)?;
    let Some((t_us, square)) = frames.next_frame()? else { return writer.finish(track.to) };
    let seen = encoder.look(&square, cancel)?;
    let found = follower.marked(&seen, &track.mark, cancel)?;
    let marked = follower.remember(&seen, &found, true, cancel)?;
    let shape = |found: &Found, square: &[u8]| object::outline(&found.grid, GRID, &picture(square, upright), upright);
    let mut trail = match trail {
        Some(trail) => {
            // The last frame of the chunk before still shows at the start of this one.
            if !track.backward {
                frames.start(From::Mark(trail.t_us), false)?;
                if let Some((t_us, square)) = frames.next_frame()? {
                    let alpha = frames.stored(&shape(&trail.found, &square));
                    writer.add(&Outline { t_us, alpha, seen: trail.found.seen() })?;
                }
            }
            frames.start(From::After(trail.t_us), track.backward)?;
            trail
        }
        None => {
            let outline = Outline { t_us, alpha: frames.stored(&shape(&found, &square)), seen: Seen::Sure };
            writer.marked(&outline)?;
            writer.add(&outline)?;
            Trail { t_us, found, last: Vec::new() }
        }
    };
    let (begin, end) = (first, track.to);
    let every = stride(asset);
    let turned = StoredBy::new(&frames);
    std::thread::scope(|scope| -> Result<()> {
        let (send, receive) = sync_channel::<Result<Step>>(2);
        let reader = scope.spawn(move || {
            let mut nth = 0;
            loop {
                let step = give_way(cancel).and_then(|()| frames.next_frame()).and_then(|next| {
                    let Some((t_us, square)) = next else { return Ok(None) };
                    nth += 1;
                    let looked = nth % every == 0;
                    let seen = looked.then(|| encoder.look(&square, cancel)).transpose()?;
                    Ok(Some(Step { t_us, square, seen }))
                });
                let (step, last) = match step {
                    Ok(None) => return,
                    Ok(Some(step)) => {
                        let last = step.seen.is_some() && object::past(track, step.t_us);
                        (Ok(step), last)
                    }
                    Err(error) => (Err(error), true),
                };
                if send.send(step).is_err() || last {
                    return;
                }
            }
        });
        let mut between: Vec<Step> = Vec::new();
        let mut write = |writer: &mut Writer, t_us, alpha: Vec<u8>, seen, trail: &Trail| -> Result<()> {
            if writer.add(&Outline { t_us, alpha: turned.stored(&alpha), seen })? {
                trail.save(&kept)?;
            }
            let through =
                (t_us as f32 / 2e6 - begin as f32) / (end - begin + if track.backward { -1 } else { 1 }) as f32;
            progress(if track.backward { through - 1.0 / (begin - end + 1) as f32 } else { through }.clamp(0.0, 1.0));
            Ok(())
        };
        for step in receive {
            let step = step?;
            let Some(seen) = &step.seen else {
                between.push(step);
                continue;
            };
            let coarse = follower.recall(seen, &marked, &trail.last, cancel)?;
            let found = follower.outline(seen, coarse, &[], cancel)?;
            let before = trail.clone();
            let count = between.len() as f32 + 1.0;
            for (i, step) in between.drain(..).enumerate() {
                if object::past(track, step.t_us) && !track.backward {
                    continue;
                }
                let found = blended(&before.found, &found, (i + 1) as f32 / count);
                write(&mut writer, step.t_us, shape(&found, &step.square), found.seen(), &before)?;
            }
            // Past the last chunk, the frame starts the next one whenever that is made.
            if object::past(track, step.t_us) && !track.backward {
                break;
            }
            write(&mut writer, step.t_us, shape(&found, &step.square), found.seen(), &before)?;
            trail.last.push(follower.remember(seen, &found, false, cancel)?);
            if trail.last.len() > POINTERS {
                trail.last.remove(0);
            }
            (trail.t_us, trail.found) = (step.t_us, found);
        }
        // The last frames of the file, past the last one the model looked at.
        for step in between {
            write(&mut writer, step.t_us, shape(&trail.found, &step.square), trail.found.seen(), &trail)?;
        }
        reader.join().map_err(|_| anyhow::anyhow!("Reading the frames of an object broke"))?;
        check_cancel(cancel)
    })?;
    if (writer.current() - track.to) * if track.backward { -1 } else { 1 } <= 0 {
        writer.finish(track.to)?;
        trail.save(&kept)?;
    }
    progress(1.0);
    Ok(())
}

/// Turns upright outlines as the file stores its frames, while another thread reads those.
struct StoredBy(Vec<u32>);

impl StoredBy {
    fn new(frames: &Frames) -> Self {
        Self(frames.places().iter().map(|&i| i as u32).collect())
    }

    fn stored(&self, alpha: &[u8]) -> Vec<u8> {
        let mut stored = vec![0; alpha.len()];
        self.0.iter().zip(alpha).for_each(|(&i, &a)| stored[i as usize] = a);
        stored
    }
}

/// The object in a frame between two the model looked at, `at` of the way from the first.
fn blended(a: &Found, b: &Found, at: f32) -> Found {
    let grid = a.grid.iter().zip(b.grid.iter()).map(|(a, b)| a * (1.0 - at) + b * at).collect();
    let near = if at < 0.5 { a } else { b };
    Found { grid: Arc::new(grid), fits: a.fits.min(b.fits), there: near.there, pointer: Vec::new() }
}

/// An upright square as the picture of its outline.
fn picture(square: &[u8], (width, height): (u32, u32)) -> Vec<u8> {
    let square = Frame { width: SIDE as u32, height: SIDE as u32, rgba: square.to_vec() };
    square.resized(width, height).rgba
}

/// The model with the frame marked last, so each stroke of the brush shows at once.
struct Looking {
    frame: (String, i64),
    models_dir: PathBuf,
    encoder: Encoder,
    follower: Follower,
    seen: Features,
    square: Vec<u8>,
    upright: (u32, u32),
    used: Instant,
    /// The brush was closed: whoever follows an object next may have the model.
    put_away: bool,
}

/// How long the model waits for that once the brush was closed.
const KEPT: Duration = Duration::from_secs(15);

static LOOKING: Mutex<Option<Looking>> = Mutex::new(None);

/// Leaves the model kept for the brush to following what it marked, and lets go of it when nothing does.
pub fn stop_looking() {
    let looking = || LOOKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(used) = looking().as_mut().map(|look| {
        look.put_away = true;
        look.used
    }) else {
        return;
    };
    std::thread::spawn(move || {
        std::thread::sleep(KEPT);
        looking().take_if(|look| look.put_away && look.used == used);
    });
}

/// What a mark selects in its frame.
pub struct Look {
    pub width: u32,
    pub height: u32,
    /// The outline over the upright picture.
    pub alpha: Vec<u8>,
    pub sure: bool,
    /// Share of the picture the object covers.
    pub share: f32,
}

/// What `mark` selects in the picture of `asset`, as following it starts from. The first look at a frame takes longer
/// than the next ones.
pub fn look(asset: &Asset, mark: &CutoutMark, models_dir: &Path, cancel: &AtomicBool) -> Result<Look> {
    let mut looking = LOOKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let l = looked_at(&mut looking, asset, mark.at_us, models_dir, cancel)?;
    let found = l.follower.marked(&l.seen, mark, cancel)?;
    let alpha = object::outline(&found.grid, GRID, &picture(&l.square, l.upright), l.upright);
    let share = alpha.iter().filter(|a| **a > 127).count() as f32 / alpha.len().max(1) as f32;
    Ok(Look { width: l.upright.0, height: l.upright.1, alpha, sure: found.seen() == Seen::Sure, share })
}

/// Reads the frame and the model before the first stroke of the brush.
pub fn warm(asset: &Asset, at_us: i64, models_dir: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut looking = LOOKING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    looked_at(&mut looking, asset, at_us, models_dir, cancel).map(|_| ())
}

fn looked_at<'a>(
    looking: &'a mut Option<Looking>,
    asset: &Asset,
    at_us: i64,
    models_dir: &Path,
    cancel: &AtomicBool,
) -> Result<&'a mut Looking> {
    models::require(models::OBJECT, models_dir)?;
    check_cancel(cancel)?;
    let frame = (nuzky_engine::media::file_key(&asset.path), at_us);
    if looking.as_ref().is_none_or(|l| l.frame != frame) {
        let mut frames = Frames::open(asset, SIDE as u32)?;
        frames.start(From::Mark(at_us), false)?;
        let (_, square) = frames.next_frame()?.context("The clip has no picture here")?;
        let (mut encoder, follower) = match looking.take().filter(|l| l.models_dir == models_dir) {
            Some(before) => (before.encoder, before.follower),
            None => (Encoder::load(models_dir, threads())?, Follower::load(models_dir, threads())?),
        };
        let (seen, upright) = (encoder.look(&square, cancel)?, frames.sizes()[1]);
        let models_dir = models_dir.to_owned();
        let used = Instant::now();
        *looking = Some(Looking { frame, models_dir, encoder, follower, seen, square, upright, used, put_away: false });
    }
    let l = looking.as_mut().context("The model is not there")?;
    (l.used, l.put_away) = (Instant::now(), false);
    Ok(l)
}

/// The upright picture of `asset` at its time `at_us`, as RGBA of `size`.
pub fn picture_at(asset: &Asset, at_us: i64, size: (u32, u32)) -> Result<Vec<u8>> {
    let mut frames = Frames::open(asset, SIDE as u32)?;
    frames.start(From::Mark(at_us), false)?;
    let (_, square) = frames.next_frame()?.context("The clip has no picture here")?;
    Ok(picture(&square, size))
}

/// The outline a clip's object was given at the file's time `at_us` by following it, over the upright picture, when it is
/// made.
pub fn followed(asset: &Asset, marks: &[CutoutMark], at_us: i64, cache_dir: &Path) -> Result<Option<Look>> {
    let Some(stored) = Objects::new(cache_dir.to_owned()).outline(asset, marks, at_us) else { return Ok(None) };
    let frames = Frames::open(asset, SIDE as u32)?;
    let Some(alpha) = frames.upright(&stored) else { return Ok(None) };
    let (width, height) = frames.sizes()[1];
    let share = alpha.iter().filter(|a| **a > 127).count() as f32 / alpha.len().max(1) as f32;
    Ok((share > 0.0).then_some(Look { width, height, alpha, sure: true, share }))
}

/// Points deep inside an outline and away from each other, which select it again: a correction in another frame starts
/// from them, so it says what is wrong and not again what the object is.
pub fn points_of(look: &Look) -> Vec<[f32; 2]> {
    const MOST: usize = 6;
    let (w, h) = (look.width as usize, look.height as usize);
    // How far each pixel is from the outside, in two passes; the picture's edge does not count as outside.
    let mut deep: Vec<f32> = look.alpha.iter().map(|a| if *a > 127 { f32::MAX } else { 0.0 }).collect();
    for y in 0..h {
        for x in 0..w {
            let mut d = deep[y * w + x];
            if x > 0 {
                d = d.min(deep[y * w + x - 1] + 1.0);
            }
            if y > 0 {
                d = d.min(deep[(y - 1) * w + x] + 1.0);
            }
            deep[y * w + x] = d;
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let mut d = deep[y * w + x];
            if x + 1 < w {
                d = d.min(deep[y * w + x + 1] + 1.0);
            }
            if y + 1 < h {
                d = d.min(deep[(y + 1) * w + x] + 1.0);
            }
            deep[y * w + x] = d;
        }
    }
    let mut points: Vec<[f32; 2]> = Vec::new();
    let mut deepest = 0.0;
    while points.len() < MOST {
        // Each next point is the one deepest inside and farthest from those before.
        let worth = |i: usize| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            let apart =
                points.iter().map(|p| (p[0] * w as f32 - x).hypot(p[1] * h as f32 - y)).fold(f32::MAX, f32::min);
            deep[i].min(LONG_SIDE as f32).min(apart / 3.0)
        };
        let Some((i, value)) =
            (0..w * h).filter(|&i| deep[i] > 0.0).map(|i| (i, worth(i))).max_by(|a, b| a.1.total_cmp(&b.1))
        else {
            break;
        };
        if points.is_empty() {
            deepest = value;
        } else if value < (deepest * 0.35).max(2.0) {
            break;
        }
        points.push([((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32]);
    }
    points
}

/// A mark of a clip's frame at `t_us` of the timeline, as agents and the command line give one: points on the object and
/// points that are not it, over the clip's whole upright picture. With only the latter it corrects what following the
/// object gave the frame; with neither the object is not in the picture there.
pub fn mark_at(
    (clip, asset): (&Clip, &Asset),
    t_us: i64,
    (add, not): (&[[f32; 2]], &[[f32; 2]]),
    cache_dir: &Path,
) -> Result<CutoutMark> {
    ensure!(clip.contains(t_us), "INVALID_RANGE: the clip shows from {} to {} us", clip.start_us, clip.end_us());
    let inside = |p: &[f32; 2]| p.iter().all(|v| (0.0..=1.0).contains(v));
    ensure!(
        add.iter().chain(not).all(inside),
        "INVALID_ARGUMENTS: points are [x, y] from 0 to 1 of the clip's picture"
    );
    let (at_us, marks) = (object::shown_at(clip, asset, t_us), object::marks_of(clip));
    let near = object::near_us(asset);
    let own = marks.iter().find(|m| (m.at_us - at_us).abs() <= near);
    let gone = add.is_empty() && not.is_empty();
    let mut on = add.to_vec();
    if add.is_empty() && !gone {
        on = match own {
            Some(own) => own.add.clone(),
            None => followed(asset, marks, at_us, cache_dir)?.map(|look| points_of(&look)).unwrap_or_default(),
        };
        // A point the user takes away was part of the object only by mistake.
        on.retain(|p| not.iter().all(|n| (p[0] - n[0]).hypot(p[1] - n[1]) > 0.02));
        ensure!(!on.is_empty(), "NO_OBJECT: nothing is cut out in this frame yet; give points on the object too");
    }
    let remove = if gone { vec![[0.5, 0.5]] } else { not.to_vec() };
    Ok(CutoutMark { at_us, add: on, remove })
}

/// The clip with its file, for the tools and windows that mark an object in it.
pub fn clip_of<'a>(project: &'a Project, clip_id: &str) -> Result<(&'a Clip, &'a Asset)> {
    use nuzky_engine::model::{AssetKind, ClipContent, TrackKind};
    let mut clips = project.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips);
    let clip = clips.find(|c| c.id == clip_id).context("Unknown clip")?;
    let asset = match &clip.content {
        ClipContent::Media { asset_id, .. } => project.asset(asset_id).filter(|a| a.kind != AssetKind::Audio),
        _ => None,
    };
    Ok((clip, asset.context("Only video and image clips have an object to cut out")?))
}
