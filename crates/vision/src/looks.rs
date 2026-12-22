//! What each file of a project shows, looked at every half second or so and kept beside the file's other caches: the
//! faces, where a person is, how light and sharp the picture is and what moves in it, and what the scene model says
//! about a few of those moments. Everything is in the file's own time and in fractions of its upright picture, so
//! cutting, speeding up or reframing a clip never makes a look wrong; `nuzky_mcp`'s video map places them on the
//! timeline.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use anyhow::{Context, Result};
use nuzky_engine::model::{Asset, AssetKind};
use serde::{Deserialize, Serialize};

use crate::florence::Florence;
use crate::frame::{Frame, sharpness};
use crate::models::{self, BLENDSHAPES, FACE_MESH, SCENE, SELFIE, YUNET};
use crate::nets::{Blendshapes, FaceMesh, SELFIE_SIDE, Selfie, Yunet, check_cancel};
use crate::source::Source;
use crate::thumbnails::in_parallel;

/// Raised whenever a look changes what it holds, so looks taken before are taken again.
const VERSION: &str = "v1";
/// A file is looked at this often, further apart when it would take more than `MAX_LOOKS`.
pub const EVERY_US: i64 = 500_000;
const MAX_LOOKS: i64 = 1_200;
/// Long side of a look; YuNet finds faces down to about 10 px there.
const LOOK_SIDE: u32 = 640;
/// The scene model squeezes every picture to 768 × 768.
const TELL_SIDE: u32 = 768;
/// A picture's small print is read better when only the scene model makes it smaller.
const PICTURE_SIDE: u32 = 2304;
/// How long after a look the picture is compared with, to see what moves.
const MOTION_US: i64 = 120_000;
/// Cells across and down a look's grids.
pub const GRID: usize = 16;
const FACES: usize = 4;
/// Faces smaller than this many pixels of a look have no readable expression.
const EXPRESSION_PX: f32 = 40.0;
/// Looks saved at a time, so work that is stopped goes on from there.
const BATCH: usize = 48;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Face {
    /// Left, top, width and height in fractions of the picture.
    pub rect: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expression: Option<Mood>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mood {
    pub smile: f32,
    pub lips_apart: f32,
    /// Head turn, 0 towards the camera.
    pub yaw: f32,
    pub look_away: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// Largest first. None when the face detector was not there to look.
    pub faces: Option<Vec<Face>>,
    /// The cells a person covers, a row of bits each, the leftmost cell the lowest bit. None without the person model.
    pub person: Option<[u16; GRID]>,
    /// Mean red, green and blue of each cell, row by row.
    #[serde(with = "hex")]
    pub cells: Vec<u8>,
    /// Thousandths of the picture in each of `TINTS` colours. Unlike the cells it stays about the same while a camera
    /// moves over one scene.
    pub tints: Vec<u16>,
    /// How much half of the cells or more change within `MOTION_US`, in luma steps: the still parts of a held picture
    /// move only when the camera does.
    pub drift: u8,
    /// Mean luma, 0 to 1.
    pub light: f32,
    /// Share of the picture that is nearly black.
    pub dark: f32,
    /// Share of the picture that is nearly white.
    pub bright: f32,
    /// How crisp the crispest parts of the picture are, whatever they show: under 0.05 out of focus, 0.1 to 10 in focus.
    pub sharp: f32,
}

impl Look {
    pub fn person_at(&self, column: usize, row: usize) -> bool {
        self.person.is_some_and(|rows| rows[row] >> column & 1 == 1)
    }

    fn complete(&self, eyes: Eyes) -> bool {
        (self.faces.is_some() || !eyes.faces) && (self.person.is_some() || !eyes.person)
    }
}

/// Which models a look can use now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Eyes {
    pub faces: bool,
    pub mood: bool,
    pub person: bool,
    pub words: bool,
}

/// What a phone sets for work an agent never asked for: a rest after each step while it is hot, and whether it has the
/// memory to put pictures in words now.
pub struct Limits {
    pub rest: fn(Instant),
    pub words: fn() -> bool,
}

static LIMITS: OnceLock<Limits> = OnceLock::new();

pub fn limit(limits: Limits) {
    let _ = LIMITS.set(limits);
}

fn rest(worked: Instant) {
    if let Some(limits) = LIMITS.get() {
        (limits.rest)(worked);
    }
}

impl Eyes {
    /// What is installed; nothing here downloads or asks for a model.
    pub fn installed(dir: &Path) -> Self {
        if crate::runtime::require().is_err() {
            return Self::default();
        }
        let has = |list: &[models::Model]| models::missing(list, dir).is_empty();
        let faces = has(&[YUNET]);
        Self {
            faces,
            mood: faces && has(&[FACE_MESH, BLENDSHAPES]),
            person: has(&[SELFIE]),
            words: has(SCENE) && LIMITS.get().is_none_or(|limits| (limits.words)()),
        }
    }
}

/// The looks taken at one file so far.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Looks {
    pub looks: BTreeMap<i64, Look>,
    /// What the scene model says about the picture at a time of the file.
    pub said: BTreeMap<i64, Said>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub about: String,
    /// The writing in the picture, each line with its left, top, width and height in fractions of the picture.
    pub texts: Vec<(String, [f32; 4])>,
    /// What somebody holds, and where.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<(String, [f32; 4])>,
}

/// Lines of writing smaller than this in a video are print on things, which the model mostly makes up; a picture somebody
/// adds is often a page of them.
const LEAST_LINE: [f32; 2] = [0.04, 0.025];
const LEAST_LINE_OF_A_PICTURE: [f32; 2] = [0.04, 0.01];

/// How far apart the looks at a file are.
pub fn every(asset: &Asset) -> i64 {
    let every = EVERY_US.max(asset.duration_us / MAX_LOOKS);
    (every + 99_999) / 100_000 * 100_000
}

/// The times of `asset` looked at inside `start..end` of the file, at least one, on the file's own steps.
pub fn times(asset: &Asset, (start, end): (i64, i64)) -> Vec<i64> {
    if asset.kind == AssetKind::Image {
        return vec![0];
    }
    let every = every(asset);
    let first = (start.max(0) + every - 1) / every;
    let times: Vec<i64> = (first..).map(|i| i * every).take_while(|&t| t < end.min(asset.duration_us)).collect();
    if times.is_empty() { vec![(start.max(0) / every) * every] } else { times }
}

fn path(cache_dir: &Path, asset: &Asset) -> PathBuf {
    cache_dir.join("looks").join(format!("{}.{VERSION}.json", nuzky_engine::media::file_key(&asset.path)))
}

/// What is known about `asset`; nothing when it was never looked at or its file changed since.
pub fn read(cache_dir: &Path, asset: &Asset) -> Looks {
    std::fs::read(path(cache_dir, asset)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// Adds `found` to what the file holds, so two projects looking at one file keep each other's looks.
fn save(cache_dir: &Path, asset: &Asset, found: Looks) -> Result<()> {
    let path = path(cache_dir, asset);
    let mut all = read(cache_dir, asset);
    all.looks.extend(found.looks);
    all.said.extend(found.said);
    let dir = path.parent().context("No looks directory")?;
    std::fs::create_dir_all(dir).context("CACHE_UNAVAILABLE: creating the looks cache")?;
    let tmp = dir.join(format!(".{}.part", nuzky_engine::edit::new_id()));
    let written = std::fs::write(&tmp, serde_json::to_vec(&all)?).and_then(|()| std::fs::rename(&tmp, &path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written.context("CACHE_UNAVAILABLE: saving looks")
}

/// Those of `times` not looked at yet with what `eyes` can see.
pub fn missing(looks: &Looks, times: &[i64], eyes: Eyes) -> Vec<i64> {
    times.iter().copied().filter(|t| !looks.looks.get(t).is_some_and(|look| look.complete(eyes))).collect()
}

struct Models {
    yunet: Option<Yunet>,
    mood: Option<(FaceMesh, Blendshapes)>,
    selfie: Option<Selfie>,
}

/// Looks at `asset` at each of `times`, in the order given, and saves as it goes.
pub fn look(
    asset: &Asset,
    times: &[i64],
    cache_dir: &Path,
    models_dir: &Path,
    eyes: Eyes,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    let mut done = 0;
    for batch in times.chunks(BATCH) {
        let mut ordered = batch.to_vec();
        ordered.sort_unstable();
        let share = batch.len() as f32 / times.len() as f32;
        let before = done as f32 / times.len() as f32;
        let looks = in_parallel(
            &ordered,
            cancel,
            &mut |p| progress(before + p * share),
            || {
                Ok((
                    Source::new(asset, LOOK_SIDE)?,
                    Models {
                        yunet: eyes.faces.then(|| Yunet::load(models_dir)).transpose()?,
                        mood: match eyes.mood {
                            true => Some((FaceMesh::load(models_dir)?, Blendshapes::load(models_dir)?)),
                            false => None,
                        },
                        selfie: eyes.person.then(|| Selfie::load(models_dir)).transpose()?,
                    },
                ))
            },
            |(source, models), &t, cancel| {
                let started = Instant::now();
                let frame = source.frame(t)?;
                let next = if asset.kind == AssetKind::Image { None } else { Some(source.frame(t + MOTION_US)?) };
                let look = see(&frame, next.as_ref(), models, cancel);
                rest(started);
                look
            },
        )?;
        save(cache_dir, asset, Looks { looks: ordered.into_iter().zip(looks).collect(), said: BTreeMap::new() })?;
        done += batch.len();
    }
    Ok(())
}

/// Says in words what `asset` shows, reads the writing in it and saves both.
pub struct Teller {
    florence: Option<Florence>,
    source: Option<(String, Source)>,
}

impl Teller {
    pub fn new() -> Self {
        Self { florence: None, source: None }
    }

    pub fn tell(
        &mut self,
        asset: &Asset,
        t: i64,
        cache_dir: &Path,
        models_dir: &Path,
        cancel: &AtomicBool,
    ) -> Result<()> {
        check_cancel(cancel)?;
        let started = Instant::now();
        if self.source.as_ref().is_none_or(|(id, _)| *id != asset.id) {
            let side = match asset.kind {
                AssetKind::Image => asset.width.max(asset.height).clamp(TELL_SIDE, PICTURE_SIDE),
                _ => TELL_SIDE,
            };
            self.source = Some((asset.id.clone(), Source::new(asset, side)?));
        }
        let frame = self.source.as_mut().context("No source")?.1.frame(t)?;
        let florence = match &mut self.florence {
            Some(florence) => florence,
            None => self.florence.insert(Florence::load(models_dir)?),
        };
        let look = florence.look(&frame, cancel)?;
        let about = florence.tell(&look, cancel)?;
        let mut texts = florence.texts(&look, cancel)?;
        let least = if asset.kind == AssetKind::Image { LEAST_LINE_OF_A_PICTURE } else { LEAST_LINE };
        texts.retain(|(_, [_, _, w, h])| *w >= least[0] && *h >= least[1]);
        let held = held(florence, &look, &about, cancel)?;
        let said = BTreeMap::from([(t, Said { about, texts, held })]);
        rest(started);
        save(cache_dir, asset, Looks { looks: BTreeMap::new(), said })
    }
}

/// The thing `about` says somebody holds, when the model finds it again where it points.
fn held(
    florence: &mut Florence,
    look: &crate::florence::Look,
    about: &str,
    cancel: &AtomicBool,
) -> Result<Option<(String, [f32; 4])>> {
    let Some(thing) = held_thing(about) else { return Ok(None) };
    let Some(&region) = florence.locate(look, &thing, cancel)?.first() else { return Ok(None) };
    let (_, close) = florence.name(look, region, &thing, 2.0, cancel)?;
    Ok((close && region[2] * region[3] <= 0.25).then_some((thing, region)))
}

/// "blue glove" of "The man is holding a blue glove in his hands."
fn held_thing(about: &str) -> Option<String> {
    let after = about.split("holding ").nth(1)?;
    let stop = ["in", "on", "with", "and", "to", "up", "while", "that", "near", "over", "against", "of", "out", "at"];
    let skip = ["a", "an", "the", "some", "his", "her", "their", "up", "onto", "two", "both"];
    let words: Vec<&str> = after
        .split(' ')
        .skip_while(|w| skip.contains(w))
        .scan(false, |ended, w| {
            let word = w.trim_end_matches(['.', ',', ';']);
            let last = std::mem::replace(ended, *ended || word.len() < w.len());
            (!last && !stop.contains(&word)).then_some(word)
        })
        .take(3)
        .collect();
    let named =
        words.last().is_some_and(|w| !["object", "objects", "something", "hand", "hands", "it", ""].contains(w));
    named.then(|| words.join(" "))
}

impl Default for Teller {
    fn default() -> Self {
        Self::new()
    }
}

fn see(frame: &Frame, next: Option<&Frame>, models: &mut Models, cancel: &AtomicBool) -> Result<Look> {
    let luma = frame.luma();
    let (w, h) = (frame.width as f32, frame.height as f32);
    let share = |inside: &dyn Fn(f32) -> bool| luma.iter().filter(|&&v| inside(v)).count() as f32 / luma.len() as f32;
    let faces = match &mut models.yunet {
        Some(yunet) => {
            let mut found = yunet.detect(frame, cancel)?;
            found.sort_by(|a, b| (b.rect[2] * b.rect[3]).total_cmp(&(a.rect[2] * a.rect[3])));
            found.truncate(FACES);
            let mut faces = Vec::new();
            for (i, face) in found.iter().enumerate() {
                let mut expression = None;
                if let Some((mesh, blend)) = &mut models.mood
                    && i < 2
                    && face.rect[3] >= EXPRESSION_PX
                    && let Some(landmarks) = mesh.landmarks(frame, face, cancel)?
                {
                    let e = blend.expression(&landmarks, cancel)?;
                    expression =
                        Some(Mood { smile: e.smile, lips_apart: e.lips_apart, yaw: e.yaw, look_away: e.look_away });
                }
                let [x, y, fw, fh] = face.rect;
                faces.push(Face { rect: [x / w, y / h, fw / w, fh / h], expression });
            }
            Some(faces)
        }
        None => None,
    };
    let person = match &mut models.selfie {
        Some(selfie) => {
            let small = frame.resized(SELFIE_SIDE as u32, SELFIE_SIDE as u32);
            Some(person_cells(&selfie.probabilities(&small.rgba, cancel)?))
        }
        None => None,
    };
    Ok(Look {
        faces,
        person,
        cells: cells(frame),
        tints: tints(frame),
        drift: next.map_or(0, |next| drift(frame, next)),
        light: luma.iter().sum::<f32>() / luma.len() as f32,
        dark: share(&|v| v < 0.06),
        bright: share(&|v| v > 0.97),
        sharp: crispness(&luma, frame.width, frame.height),
    })
}

fn cells(frame: &Frame) -> Vec<u8> {
    let small = frame.resized(GRID as u32, GRID as u32);
    small.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect()
}

/// Four steps of each of red, green and blue.
const TINTS: usize = 64;

fn tints(frame: &Frame) -> Vec<u16> {
    let small = frame.resized(160, 90);
    let mut counts = [0u32; TINTS];
    let pixels = small.rgba.as_chunks::<4>().0;
    for p in pixels {
        counts[usize::from(p[0] / 64) * 16 + usize::from(p[1] / 64) * 4 + usize::from(p[2] / 64)] += 1;
    }
    counts.iter().map(|&n| (n as f32 * 1000.0 / pixels.len() as f32).round() as u16).collect()
}

/// Compared on a grid finer than the cells, so what crosses one cell counts although the cell's mean stays.
fn drift(a: &Frame, b: &Frame) -> u8 {
    const FINE: usize = 4;
    let side = (GRID * FINE) as u32;
    let (a, b) = (a.resized(side, side).luma(), b.resized(side, side).luma());
    let mut moved: Vec<f32> = (0..GRID * GRID)
        .map(|i| {
            let (row, column) = (i / GRID * FINE, i % GRID * FINE);
            let sum: f32 = (0..FINE * FINE)
                .map(|k| (row + k / FINE) * side as usize + column + k % FINE)
                .map(|at| (a[at] - b[at]).abs())
                .sum();
            sum / (FINE * FINE) as f32 * 255.0
        })
        .collect();
    moved.sort_by(f32::total_cmp);
    moved[moved.len() / 2].round().min(255.0) as u8
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        let pairs = text.as_bytes().as_chunks::<2>().0;
        pairs
            .iter()
            .map(|pair| {
                u8::from_str_radix(std::str::from_utf8(pair).map_err(D::Error::custom)?, 16).map_err(D::Error::custom)
            })
            .collect()
    }
}

/// Share of a cell a person covers for the cell to count as theirs.
const COVERED: f32 = 0.25;

fn person_cells(mask: &[f32]) -> [u16; GRID] {
    let n = SELFIE_SIDE / GRID;
    std::array::from_fn(|row| {
        (0..GRID).fold(0, |bits, column| {
            let inside =
                (0..n * n).filter(|k| mask[(row * n + k / n) * SELFIE_SIDE + column * n + k % n] >= 0.5).count();
            if inside as f32 >= COVERED * (n * n) as f32 { bits | 1 << column } else { bits }
        })
    })
}

/// Tiles across and down the sharpness is measured in, and the least contrast of one that says anything.
const TILES: usize = 12;
const TILE_CONTRAST: f32 = 6.0;

/// The Laplacian's variance over the luma's own in each tile with something in it, at the crispest tenth. Dividing by
/// the contrast makes a crisp face in flat light and a crisp shelf of goods read alike, and a shallow focus counts as
/// crisp when anything in the frame is.
fn crispness(luma: &[f32], width: u32, height: u32) -> f32 {
    let (tw, th) = (width as f32 / TILES as f32, height as f32 / TILES as f32);
    let mut found: Vec<f32> = Vec::new();
    for i in 0..TILES * TILES {
        let rect = [(i % TILES) as f32 * tw, (i / TILES) as f32 * th, tw, th];
        let (mut sum, mut squares, mut n) = (0f32, 0f32, 0f32);
        for y in rect[1] as usize..(rect[1] + th) as usize {
            for x in rect[0] as usize..(rect[0] + tw) as usize {
                let v = luma[y * width as usize + x] * 255.0;
                (sum, squares, n) = (sum + v, squares + v * v, n + 1.0);
            }
        }
        let variance = (squares / n - (sum / n).powi(2)).max(0.0);
        if variance.sqrt() >= TILE_CONTRAST {
            found.push(sharpness(luma, width, height, rect) / variance);
        }
    }
    found.sort_by(f32::total_cmp);
    found.get(found.len() * 9 / 10).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(kind: AssetKind, duration_us: i64) -> Asset {
        serde_json::from_value(serde_json::json!({"id": "a", "name": "a.mp4", "path": "/none/a.mp4", "kind": kind,
            "durationUs": duration_us, "duration_us": duration_us, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": true}))
        .unwrap()
    }

    #[test]
    fn looks_lie_on_the_files_own_steps_whatever_part_is_asked_for() {
        let short = asset(AssetKind::Video, 10_000_000);
        assert_eq!(times(&short, (1_200_000, 2_600_000)), [1_500_000, 2_000_000, 2_500_000]);
        assert_eq!(times(&short, (1_600_000, 1_700_000)), [1_500_000]);
        let hour = asset(AssetKind::Video, 3_600_000_000);
        assert_eq!(every(&hour), 3_000_000);
        assert!(times(&hour, (0, hour.duration_us)).len() <= 1_200);
    }

    #[test]
    fn what_somebody_holds_is_read_from_the_description() {
        assert_eq!(
            held_thing("A man sits. He is holding a black microphone in his hand.").as_deref(),
            Some("black microphone")
        );
        assert_eq!(held_thing("The woman is holding a bottle. She smiles.").as_deref(), Some("bottle"));
        assert_eq!(held_thing("He is holding his hands up to his chest."), None);
        assert_eq!(held_thing("A man sits at a table."), None);
    }

    #[test]
    fn a_look_without_a_model_is_taken_again_once_the_model_is_there() {
        let blind = Look { cells: vec![0; 768], ..Look::default() };
        let looks = Looks { looks: BTreeMap::from([(0, blind)]), said: BTreeMap::new() };
        assert!(missing(&looks, &[0], Eyes::default()).is_empty());
        assert_eq!(missing(&looks, &[0, 500_000], Eyes { faces: true, ..Eyes::default() }), [0, 500_000]);
    }
}
