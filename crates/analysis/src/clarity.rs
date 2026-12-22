//! Whether speech stays understandable over what plays with it: the speech intelligibility index of ANSI S3.5-1997
//! in one-third octave bands, against the music and effects of each moment as Rhebergen and Versfeld (2005) extend it
//! to sounds that change. 1 is speech with nothing over it; the standard calls 0.75 and more good and under 0.45 poor.
use std::sync::Arc;

use nuzky_engine::model::{CHANNELS, SAMPLE_RATE};
use realfft::{RealFftPlanner, RealToComplex};

/// Centre and importance for understanding of each band (ANSI S3.5-1997, Table 3).
const BANDS: [(f64, f64); 18] = [
    (160.0, 0.0083),
    (200.0, 0.0095),
    (250.0, 0.0150),
    (315.0, 0.0289),
    (400.0, 0.0440),
    (500.0, 0.0578),
    (630.0, 0.0653),
    (800.0, 0.0711),
    (1000.0, 0.0818),
    (1250.0, 0.0844),
    (1600.0, 0.0882),
    (2000.0, 0.0898),
    (2500.0, 0.0868),
    (3150.0, 0.0844),
    (4000.0, 0.0771),
    (5000.0, 0.0527),
    (6300.0, 0.0364),
    (8000.0, 0.0185),
];
const HOP: usize = SAMPLE_RATE as usize / 50;
const SIZE: usize = 2048;
/// Frames 20 ms apart whose speech counts as the voice at a word: a second either side.
const NEAR: usize = 50;
/// Speech this far under the loudest of its surroundings is a gap between words.
const GAP_DB: f64 = 25.0;
/// How much of a band's masking reaches the next band up, in dB per band.
const SPREAD_DB: f64 = 13.0;

type Levels = [f64; BANDS.len()];

/// How much of a sound is in each band every 20 ms, pushed in chunks of interleaved stereo at 48 kHz.
pub struct BandLevels {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    held: Vec<f32>,
    levels: Vec<Levels>,
}

impl Default for BandLevels {
    fn default() -> Self {
        let turn = std::f64::consts::TAU / SIZE as f64;
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(SIZE),
            window: (0..SIZE).map(|n| (0.5 - 0.5 * (turn * n as f64).cos()) as f32).collect(),
            held: vec![0.0; SIZE / 2],
            levels: Vec::new(),
        }
    }
}

impl BandLevels {
    pub fn push(&mut self, samples: &[f32]) {
        let mono = samples.as_chunks::<CHANNELS>().0.iter().map(|f| f.iter().sum::<f32>() / CHANNELS as f32);
        self.held.extend(mono);
        let mut from = 0;
        while from + SIZE <= self.held.len() {
            let frame = self.bands(&self.held[from..from + SIZE]);
            self.levels.push(frame);
            from += HOP;
        }
        self.held.drain(..from);
    }

    fn bands(&self, samples: &[f32]) -> Levels {
        let mut input: Vec<f32> = samples.iter().zip(&self.window).map(|(s, w)| s * w).collect();
        let mut output = self.fft.make_output_vec();
        let mut levels = [0.0; BANDS.len()];
        if self.fft.process(&mut input, &mut output).is_ok() {
            let bin = |hz: f64| (hz * SIZE as f64 / SAMPLE_RATE as f64).round() as usize;
            let edge = 2f64.powf(1.0 / 6.0);
            for (level, (hz, _)) in levels.iter_mut().zip(BANDS) {
                let (from, to) = (bin(hz / edge), bin(hz * edge).max(bin(hz / edge) + 1));
                *level = output[from..to].iter().map(|c| c.norm_sqr() as f64).sum();
            }
        }
        levels
    }
}

/// How well the speech in `start_us..end_us` is understood over `rest`, 0 to 1; None where nobody speaks.
pub fn clarity(speech: &BandLevels, rest: &BandLevels, start_us: i64, end_us: i64) -> Option<f64> {
    let (speech, rest) = (&speech.levels, &rest.levels);
    let frames = speech.len().min(rest.len());
    let at = |us: i64| ((us.max(0) as usize * 50) / 1_000_000).min(frames);
    let (from, to) = (at(start_us), at(end_us).max(at(start_us) + 1).min(frames));
    let near = &speech[from.saturating_sub(NEAR)..(to + NEAR).min(frames)];
    let total = |levels: &Levels| levels.iter().sum::<f64>();
    let loudest = near.iter().map(total).fold(0.0, f64::max);
    let spoken = |levels: &Levels| total(levels) > loudest * 10f64.powf(-GAP_DB / 10.0);
    let voiced: Vec<&Levels> = near.iter().filter(|levels| spoken(levels)).collect();
    if loudest <= 1e-6 || from >= to {
        return None;
    }
    let voice: Levels = std::array::from_fn(|band| voiced.iter().map(|l| l[band]).sum::<f64>() / voiced.len() as f64);
    let index = |rest: &Levels| {
        let mut spread = 0.0;
        BANDS.iter().enumerate().fold(0.0, |sum, (band, (_, importance))| {
            let masker: f64 = rest[band].max(spread);
            spread = masker * 10f64.powf(-SPREAD_DB / 10.0);
            let over = 10.0 * (voice[band].max(1e-12) / masker.max(1e-12)).log10();
            sum + importance * ((over + 15.0) / 30.0).clamp(0.0, 1.0)
        })
    };
    let heard: Vec<f64> = (from..to).filter(|&i| spoken(&speech[i])).map(|i| index(&rest[i])).collect();
    (!heard.is_empty()).then(|| heard.iter().sum::<f64>() / heard.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hiss with the bands of a voice that comes in words, or a steady one.
    fn sound(seed: u32, gain: f32, words: bool) -> Vec<f32> {
        let mut state = seed;
        let mut low = 0.0f32;
        (0..SAMPLE_RATE as usize * 4)
            .flat_map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                low += 0.2 * ((state >> 8) as f32 / 8_388_608.0 - 1.0 - low);
                let on = !words || i / 14_400 % 2 == 0;
                [if on { low * gain } else { 0.0 }; CHANNELS]
            })
            .collect()
    }

    fn levels(samples: &[f32]) -> BandLevels {
        let mut levels = BandLevels::default();
        samples.chunks(9_600).for_each(|chunk| levels.push(chunk));
        levels
    }

    #[test]
    fn the_index_falls_as_the_music_rises_and_only_where_it_plays() {
        let speech = sound(1, 0.3, true);
        let voice = levels(&speech);
        let whole = |rest: &[f32]| clarity(&voice, &levels(rest), 0, 4_000_000);
        let over = |gain: f32| whole(&sound(2, 0.3 * gain, false)).unwrap();
        assert!(whole(&vec![0.0; speech.len()]).unwrap() > 0.99);
        let steps: Vec<f64> = [-20.0, -10.0, 0.0, 10.0].map(|db| over(10f32.powf(db / 20.0))).into();
        assert!(steps[0] > 0.95 && steps.is_sorted_by(|a, b| a > b) && steps[3] < 0.3, "{steps:?}");
        // As loud as the speech, a sound leaves half of it.
        assert!((steps[2] - 0.5).abs() < 0.06, "{steps:?}");
        let mut late = sound(2, 0.3, false);
        late[..SAMPLE_RATE as usize * 2 * CHANNELS].fill(0.0);
        let late = levels(&late);
        assert!(clarity(&voice, &late, 0, 280_000).unwrap() > 0.99);
        assert!(clarity(&voice, &late, 2_400_000, 2_680_000).unwrap() < 0.6);
        assert_eq!(clarity(&voice, &late, 20_000_000, 21_000_000), None);
    }

    #[test]
    fn nobody_speaking_has_no_index() {
        assert_eq!(clarity(&levels(&vec![0.0; 384_000]), &levels(&sound(2, 0.3, false)), 0, 4_000_000), None);
    }
}
