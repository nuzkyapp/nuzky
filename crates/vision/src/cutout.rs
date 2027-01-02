//! The person cut out of a stretch of video. A matting network draws their edge and hair in every frame. It takes dark
//! clothes on a dark chair for one shape, so once somebody sits on something, a recogniser that knows a person from a
//! chair looks with it and overrules it on the chair.
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;

use crate::nets::{Matting, People, Seen};

/// How sure the matting network counts as at most, in log odds, so the recogniser can overrule it.
const SUREST: f32 = 5.0;
/// What the recogniser's word against a pixel weighs on a seat.
const AGAINST_SEAT: f32 = 3.0;
/// What it weighs elsewhere, and at most: its coarse outline misses thumbs and hair.
const AGAINST: f32 = 0.5;
const AGAINST_MOST: f32 = 1.5;
/// Its word for a pixel counts in full where the matting network sees this share of person around it, and not at all
/// where it sees none: it fills holes in them, and no hand behind their dog shows alone in the air.
const BESIDE_PERSON: f32 = 0.5;
/// The share of the outline before that stays where the picture holds still.
const HELD_STILL: f32 = 0.5;
/// Until somebody sits, the recogniser looks only every so many times it is given frames, about twice a second: a phone
/// is given twice as many at once (`nuzky_engine::matte`).
const LOOKS_EVERY: usize = if cfg!(any(target_os = "ios", target_os = "android")) { 4 } else { 8 };

pub struct Cutout {
    matting: Matting,
    people: People,
    /// How often frames of the stretch were given.
    given: usize,
    /// What the recogniser saw last, once somebody sat in the stretch.
    seen: Option<Seen>,
    /// The last outline and the luma of its frame.
    last: Option<(Vec<f32>, Vec<f32>)>,
}

impl Cutout {
    pub fn load(dir: &Path) -> Result<Self> {
        let (matting, people) = (Matting::load(dir)?, People::load(dir)?);
        Ok(Self { matting, people, given: 0, seen: None, last: None })
    }

    /// The person's alpha, 0..1, in each pixel of upright RGBA frames that follow the ones given before unless
    /// `first`. The recogniser looks at the last of them; between two of its looks, what it saw changes evenly.
    pub fn alphas(
        &mut self,
        pictures: &[Vec<u8>],
        size: (u32, u32),
        first: bool,
        cancel: &AtomicBool,
    ) -> Result<Vec<Vec<f32>>> {
        if first {
            (self.given, self.seen, self.last) = (0, None, None);
        }
        let Some(newest) = pictures.last() else { return Ok(Vec::new()) };
        let looks = self.given.is_multiple_of(LOOKS_EVERY);
        self.given += 1;
        let (matting, people) = (&mut self.matting, &mut self.people);
        let mut outlines = |sat| -> Result<Vec<Vec<f32>>> {
            let each = pictures.iter().enumerate();
            each.map(|(i, picture)| matting.alpha(picture, size, first && i == 0, sat, cancel)).collect()
        };
        let (now, outlines) = if self.seen.is_some() {
            // Both networks look at once: what the recogniser sees no longer decides how the other one looks.
            let (now, outlines) = std::thread::scope(|scope| {
                let now = scope.spawn(|| people.find(newest, size, cancel));
                let outlines = outlines(true);
                (now.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)), outlines)
            });
            (Some(now?), outlines?)
        } else {
            let now = if looks { Some(people.find(newest, size, cancel)?) } else { None };
            let now = now.filter(|now| now.seated);
            let outlines = outlines(now.is_some())?;
            (now, outlines)
        };
        let mut alphas = Vec::with_capacity(pictures.len());
        for (i, (picture, mut alpha)) in pictures.iter().zip(outlines).enumerate() {
            if let Some(now) = &now {
                let before = self.seen.as_ref().unwrap_or(now);
                let share = (i + 1) as f32 / pictures.len() as f32;
                let between = |a: &[f32], b: &[f32]| -> Vec<f32> {
                    stretched(&a.iter().zip(b).map(|(a, b)| a + (b - a) * share).collect::<Vec<_>>(), size)
                };
                let (person, seat) = (between(&before.person, &now.person), between(&before.seat, &now.seat));
                let around = averaged(alpha.clone(), size, size.0.max(size.1) as usize / 32);
                for (((a, person), seat), around) in alpha.iter_mut().zip(person).zip(seat).zip(around) {
                    *a = joined(*a, person, seat, around);
                }
                self.hold_still(&mut alpha, picture, size);
            }
            alphas.push(alpha);
        }
        if now.is_some() {
            self.seen = now;
        }
        Ok(alphas)
    }

    /// Keeps some of the outline before where the picture did not move, so it does not flicker.
    fn hold_still(&mut self, alpha: &mut [f32], picture: &[u8], size: (u32, u32)) {
        let luma: Vec<f32> = picture
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32)
            .collect();
        if let Some((last, last_luma)) = &self.last {
            let moved: Vec<f32> = luma.iter().zip(last_luma).map(|(a, b)| (a - b).abs()).collect();
            for ((a, last), moved) in alpha.iter_mut().zip(last).zip(averaged(moved, size, 3)) {
                let still = 1.0 - ((moved - 2.0) / 10.0).clamp(0.0, 1.0);
                *a += HELD_STILL * still * (last - *a);
            }
        }
        self.last = Some((alpha.to_vec(), luma));
    }
}

/// The matting network's alpha with the recogniser's log odds that the pixel is a person and that it is a seat, where
/// the network sees the share `around` of person round it.
fn joined(fine: f32, person: f32, seat: f32, around: f32) -> f32 {
    let share = |odds: f32| 1.0 / (1.0 + (-odds).exp());
    let sure = (fine.max(1e-6) / (1.0 - fine).max(1e-6)).ln().clamp(-SUREST, SUREST);
    let word = if person > 0.0 {
        person * (around / BESIDE_PERSON).min(1.0)
    } else {
        let mild = (AGAINST * person).max(-AGAINST_MOST);
        mild + (AGAINST_SEAT * person - mild) * share(2.0 * seat)
    };
    let least = share(-SUREST);
    ((share(sure + word) - least) / (1.0 - 2.0 * least)).clamp(0.0, 1.0)
}

/// The recogniser's square grid over the whole picture, bilinear.
fn stretched(grid: &[f32], (width, height): (u32, u32)) -> Vec<f32> {
    let n = grid.len().isqrt();
    let places = |len: u32| -> Vec<(usize, usize, f32)> {
        (0..len)
            .map(|i| {
                let at = ((i as f32 + 0.5) * n as f32 / len as f32 - 0.5).clamp(0.0, (n - 1) as f32);
                (at as usize, (at as usize + 1).min(n - 1), at.fract())
            })
            .collect()
    };
    let columns = places(width);
    let mut out = Vec::with_capacity(width as usize * height as usize);
    for (top, bottom, down) in places(height) {
        let row: Vec<f32> = (0..n).map(|x| grid[top * n + x] * (1.0 - down) + grid[bottom * n + x] * down).collect();
        out.extend(columns.iter().map(|&(left, right, along)| row[left] * (1.0 - along) + row[right] * along));
    }
    out
}

/// Each value averaged with those up to `by` pixels around it.
fn averaged(mut values: Vec<f32>, (width, height): (u32, u32), by: usize) -> Vec<f32> {
    let (w, h) = (width as usize, height as usize);
    let mut line = Vec::with_capacity(w.max(h));
    for (len, lines, step, next) in [(w, h, 1, w), (h, w, w, 1)] {
        for start in (0..lines).map(|l| l * next) {
            line.clear();
            line.extend((0..len).map(|k| values[start + k * step]));
            let mut sum: f32 = line[..by.min(len)].iter().sum();
            for k in 0..len {
                sum += line.get(k + by).unwrap_or(&0.0);
                sum -= if k > by { line[k - by - 1] } else { 0.0 };
                let count = (k + by).min(len - 1) - k.saturating_sub(by) + 1;
                values[start + k * step] = sum.max(0.0) / count as f32;
            }
        }
    }
    values
}
