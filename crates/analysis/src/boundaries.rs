//! Word boundaries found in the sound. Whisper's word times are estimates: next to a pause it
//! often stretches a word over the silence and into the next one, which in Czech moved a
//! sentence's first syllable by 100–300 ms in our recordings. A cut placed from such times clips
//! that syllable. Each boundary between two words moves into the quiet stretch of the recording
//! nearest to it, so cuts and their margins land where nothing is said.

use std::path::Path;

use anyhow::Result;
use nuzky_engine::{
    audio::{samples_to_us, us_to_samples},
    model::{Asset, CHANNELS},
};

use crate::{
    Word,
    align::Aligner,
    audio::{open_pcm, speech_rate},
};

/// Level windows of 10 ms every 5 ms.
const WINDOW: usize = 480;
const HOP: usize = 240;
/// How far from Whisper's estimate a word's edge may move, never past the middle of either word.
const REACH_US: i64 = 400_000;
/// A measured word's sound goes on while it stays within this of the word's own level. Its
/// edges follow the sound only that far: the word timing model hears a held vowel end early and
/// a soft onset late, but the room's echo after a word is not the word.
const WORD_DROP_DB: f32 = 20.0;
/// A quiet run this long is a pause between words; shorter ones may be the closure of a
/// consonant inside a word, so a pause nearby wins over them.
const PAUSE_US: i64 = 100_000;
const QUIET_RUN_US: i64 = 20_000;
/// Without any quiet run, the boundary moves to the quietest moment this close to the estimate.
const NUDGE_US: i64 = 60_000;
/// Speech must stand this far above the room for its pauses to be found.
const MIN_RANGE_DB: f32 = 12.0;
/// Digital silence, such as padding before late-starting sound, says nothing about the room.
const SILENT_DB: f32 = -100.0;

/// Moves word boundaries of one recording into its quiet stretches. `samples` is its 48 kHz
/// interleaved stereo sound, `words` its words in order, in the recording's own time. Words keep
/// their order and text; a boundary with no quiet stretch near it stays where Whisper put it at
/// the edges of speech, and moves to the quietest nearby moment between two words.
pub fn align_words(words: &mut [Word], samples: &[f32]) {
    refine_words(words, samples, &vec![false; words.len()]);
}

/// [`align_words`] after the word timing model measured the words marked in `measured`. Their
/// edges stay where the model heard them and only grow into the gap while their sound goes on;
/// between two measured words with no quiet moment, the boundary is the middle of the gap the
/// model left. Boundaries between unmeasured words move as [`align_words`] moves them.
pub(crate) fn refine_words(words: &mut [Word], samples: &[f32], measured: &[bool]) {
    let levels = Levels::new(samples);
    let Some(threshold) = levels.threshold() else { return };
    for i in 0..=words.len() {
        if (i > 0 && measured[i - 1]) || measured.get(i) == Some(&true) {
            levels.follow_sound(words, measured, i, threshold);
            continue;
        }
        let left = i.checked_sub(1).map(|j| (words[j].start_us, words[j].end_us));
        let right = words.get(i).map(|w| (w.start_us, w.end_us));
        let (from, to) = match (left, right) {
            (Some(l), Some(r)) => (l.1.min(r.0), l.1.max(r.0)),
            (Some(l), None) => (l.1, l.1),
            (None, Some(r)) => (r.0, r.0),
            (None, None) => return,
        };
        let middle = |(start, end): (i64, i64)| (start + end) / 2;
        let lo = left.map_or(from - REACH_US, middle).max(from - REACH_US).max(0);
        let hi = right.map_or(to + REACH_US, middle).min(to + REACH_US).min(levels.duration_us());
        if lo >= hi {
            continue;
        }
        // A quiet run counts when it reaches into the window and is measured whole, as far as the
        // two words allow, so a pause that starts before the window still ends the word on time.
        let outer = (left.map_or(lo, |l| l.0.min(lo)), right.map_or(hi, |r| r.1.max(hi)));
        let runs: Vec<_> =
            levels.quiet_runs(outer.0, outer.1, threshold).into_iter().filter(|r| r.1 > lo && r.0 < hi).collect();
        let distance = |&(a, b): &(i64, i64)| (from - b).max(a - to).max(0);
        let pauses: Vec<_> = runs.iter().filter(|r| r.1 - r.0 >= PAUSE_US).copied().collect();
        // A pause wins; a shorter quiet run may be a consonant's closure, so only one right at
        // the estimate counts.
        let gap = if let Some(longest) = pauses.iter().max_by_key(|r| (r.1 - r.0, -distance(r), -r.0)) {
            let end = left.map_or(longest.0, |l| own_pause_edge(&pauses, l.1, |p| p.0));
            let start = right.map_or(longest.1, |r| own_pause_edge(&pauses, r.0, |p| p.1));
            if end <= start && longest_sound(&runs, end, start) < PAUSE_US { (end, start) } else { *longest }
        } else if let Some(run) = runs
            .iter()
            .filter(|r| r.1 - r.0 >= QUIET_RUN_US && distance(r) <= NUDGE_US)
            .min_by_key(|r| (distance(r), r.0))
        {
            *run
        } else if left.is_none() || right.is_none() {
            // At the edges of speech there is nothing to share; keep the estimate.
            continue;
        } else {
            let t = levels.quietest((lo.max(from - NUDGE_US), hi.min(to + NUDGE_US)), (from + to) / 2);
            (t, t)
        };
        if left.is_some() {
            words[i - 1].end_us = gap.0;
        }
        if right.is_some() {
            words[i].start_us = gap.1;
        }
    }
}

/// The `edge` of the pause a word's estimate lies in or has in reach, the nearest one, or the estimate without any: clicks
/// and breaths part a long silence into several pauses, and the longest may be seconds from the word.
fn own_pause_edge(pauses: &[(i64, i64)], estimate: i64, edge: impl Fn(&(i64, i64)) -> i64) -> i64 {
    let near = |p: &&(i64, i64)| (p.0..=p.1).contains(&estimate) || (edge(p) - estimate).abs() <= REACH_US;
    pauses.iter().filter(near).map(&edge).min_by_key(|e| (e - estimate).abs()).unwrap_or(estimate)
}

/// How long the longest sound between the quiet `runs` lasts in `from..to`. One as long as a pause may be speech that
/// recognition missed, which a gap between two words would give away to be cut.
fn longest_sound(runs: &[(i64, i64)], from: i64, to: i64) -> i64 {
    let (mut longest, mut at) = (0, from);
    for run in runs.iter().filter(|r| r.1 > from && r.0 < to) {
        longest = longest.max(run.0 - at);
        at = at.max(run.1);
    }
    longest.max(to - at)
}

/// Measures `words` in the sound of `asset`, from its PCM cache, which recognition has just used:
/// with the word timing model when there is one, then [`align_words`]. True when the model
/// measured at least one word.
pub fn align_to_sound(
    words: &mut [Word],
    asset: &Asset,
    cache: &Path,
    aligner: Option<&Aligner>,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(f32),
) -> Result<bool> {
    let pcm = open_pcm(asset, cache, &cancelled)?;
    let placed = match aligner {
        // The model hears the sound as recognition does.
        Some(aligner) => aligner.align(words, &speech_rate(pcm.samples()), &cancelled, &mut progress)?,
        None => vec![false; words.len()],
    };
    anyhow::ensure!(!cancelled(), "CANCELLED: transcription cancelled");
    refine_words(words, pcm.samples(), &placed);
    progress(1.0);
    Ok(placed.contains(&true))
}

/// Lets each word of a service that times them well itself go on while its sound does, in the sound of `asset`. Where that
/// leaves no pause to the next word, such as around an "eh" in a hall that echoes, both keep the times they came with, and
/// so do the start of the first word and the end of the last.
pub fn follow_to_pauses(words: &mut [Word], asset: &Asset, cache: &Path, cancelled: impl Fn() -> bool) -> Result<()> {
    let pcm = open_pcm(asset, cache, &cancelled)?;
    grow_to_pauses(words, pcm.samples());
    Ok(())
}

fn grow_to_pauses(words: &mut [Word], samples: &[f32]) {
    let given = words.to_vec();
    let (Some(first), Some(last)) = (given.first(), given.last()) else { return };
    refine_words(words, samples, &vec![true; words.len()]);
    words[0].start_us = first.start_us;
    words[given.len() - 1].end_us = last.end_us;
    for i in 1..words.len() {
        let (end, start) = (words[i - 1].end_us, words[i].start_us);
        let grown = (end - given[i - 1].end_us).max(given[i].start_us - start);
        if start - end < PAUSE_US || grown > REACH_US {
            words[i - 1].end_us = given[i - 1].end_us;
            words[i].start_us = given[i].start_us;
        }
    }
}

struct Levels {
    /// dBFS of each 10 ms window, starting every 5 ms.
    db: Vec<f32>,
    frames: usize,
}

impl Levels {
    fn new(samples: &[f32]) -> Self {
        let frames = samples.len() / CHANNELS;
        let db = (0..frames.div_ceil(HOP))
            .map(|k| {
                let window = &samples[k * HOP * CHANNELS..((k * HOP + WINDOW).min(frames)) * CHANNELS];
                let power =
                    window.iter().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>() / window.len().max(1) as f64;
                (10.0 * power.max(1e-12).log10()) as f32
            })
            .collect();
        Self { db, frames }
    }

    fn duration_us(&self) -> i64 {
        samples_to_us(self.frames as i64)
    }

    /// A quarter of the way, at least 6 dB, from the room's level (10th percentile) to speech
    /// (90th percentile). None for a recording without sound, and for one whose quiet moments are
    /// not clearly quieter than its speech: there silence cannot be told from words.
    fn threshold(&self) -> Option<f32> {
        let mut heard: Vec<f32> = self.db.iter().copied().filter(|db| *db > SILENT_DB).collect();
        if heard.is_empty() {
            return None;
        }
        heard.sort_unstable_by(f32::total_cmp);
        let (room, speech) = (heard[(heard.len() - 1) / 10], heard[(heard.len() - 1) * 9 / 10]);
        (speech - room >= MIN_RANGE_DB).then(|| room + (0.25 * (speech - room)).max(6.0))
    }

    fn hop(us: i64) -> usize {
        (us_to_samples(us).max(0) as usize / HOP).min(usize::MAX / 2)
    }

    /// Stretches inside `lo..hi` where every window is below `threshold`, as time ranges.
    fn quiet_runs(&self, lo: i64, hi: i64, threshold: f32) -> Vec<(i64, i64)> {
        let (first, last) = (Self::hop(lo), Self::hop(hi).min(self.db.len()));
        let time = |hop: usize| samples_to_us((hop * HOP).min(self.frames) as i64);
        let mut runs: Vec<(i64, i64)> = Vec::new();
        let mut start = None;
        for k in first..=last {
            let quiet = self.db[..last].get(k).is_some_and(|&db| db < threshold);
            match (quiet, start) {
                (true, None) => start = Some(k),
                (false, Some(s)) => {
                    // The last quiet window ends 10 ms after it starts.
                    runs.push((time(s).max(lo), (time(k - 1) + samples_to_us(WINDOW as i64)).min(hi)));
                    start = None;
                }
                _ => {}
            }
        }
        runs
    }

    /// The boundary between words `i - 1` and `i`, one of them measured by the word timing model.
    /// A measured edge grows into the gap while its word's sound goes on: up to the other word's
    /// edge when that one is measured too, up to the middle of an unmeasured one, which then gives
    /// way. An unmeasured word only holds a share of the gap, not a measured time.
    fn follow_sound(&self, words: &mut [Word], measured: &[bool], i: usize, room: f32) {
        let floor = |word: &Word| self.loudness(word.start_us, word.end_us).map(|db| (db - WORD_DROP_DB).max(room));
        let time = |hop: usize| samples_to_us((hop * HOP).min(self.frames) as i64);
        let middle = |word: &Word| (word.start_us + word.end_us) / 2;
        let (left, right) = (i.checked_sub(1), (i < words.len()).then_some(i));
        let (left_measured, right_measured) = (left.is_some_and(|j| measured[j]), right.is_some_and(|j| measured[j]));
        let mut end = left.map(|j| words[j].end_us);
        let mut start = right.map(|j| words[j].start_us);
        let mut quiet = true;
        if let Some(j) = left.filter(|_| left_measured)
            && let Some(floor) = floor(&words[j])
        {
            let from = words[j].end_us;
            let limit = match right {
                Some(r) if measured[r] => words[r].start_us,
                Some(r) => middle(&words[r]),
                None => (from + REACH_US).min(self.duration_us()),
            }
            .max(from);
            let (k, last) = (Self::hop(from), Self::hop(limit).min(self.db.len()));
            let past_dips = right.is_none_or(|r| measured[r]);
            let k = k + Self::sound_reach(self.db.get(k..last).unwrap_or_default(), floor, past_dips);
            quiet = k < last;
            end = Some(time(k).clamp(from, limit));
        }
        if let Some(r) = right.filter(|_| right_measured)
            && let Some(floor) = floor(&words[r])
        {
            let from = words[r].start_us;
            let limit = match left {
                Some(_) if left_measured => end.unwrap_or(from),
                Some(j) => middle(&words[j]),
                None => (from - REACH_US).max(0),
            }
            .min(from);
            let (first, k) = (Self::hop(limit), Self::hop(from).min(self.db.len()));
            let before: Vec<f32> = self.db.get(first..k).unwrap_or_default().iter().rev().copied().collect();
            let k = k - Self::sound_reach(&before, floor, left.is_none_or(|j| measured[j]));
            start = Some(time(k).clamp(limit, from));
        }
        if let (Some(j), Some(r)) = (left, right)
            && left_measured
            && right_measured
            && !quiet
        {
            // Connected speech: the model's gap is the boundary.
            let at = (words[j].end_us + words[r].start_us) / 2;
            (end, start) = (Some(at), Some(at));
        }
        if let Some(j) = left {
            let edge = if left_measured { end } else { start.map(|s| s.min(words[j].end_us)) };
            words[j].end_us = edge.unwrap_or(words[j].end_us).max(words[j].start_us);
        }
        if let Some(r) = right {
            let edge = if right_measured { start } else { end.map(|e| e.max(words[r].start_us)) };
            words[r].start_us = edge.unwrap_or(words[r].start_us).min(words[r].end_us);
        }
    }

    /// How many of `levels`, windows in the order a measured edge grows through them, the word's sound
    /// goes on above `floor`. The first dip ends it, unless `past_dips` and every dip before a pause
    /// is shorter than a quiet run: recognition can mishear a word's last syllable, so the model ends
    /// the word at the dip before it, and only a pause after it tells that it is not the next word's
    /// first. An unmeasured neighbour holds the whole gap the model left, so its sound is never
    /// crossed into.
    fn sound_reach(levels: &[f32], floor: f32, past_dips: bool) -> usize {
        let first = levels.iter().position(|&db| db < floor).unwrap_or(levels.len());
        if !past_dips {
            return first;
        }
        let mut k = first;
        while k < levels.len() {
            let quiet = levels[k..].iter().take_while(|&&db| db < floor).count();
            // A run that reaches the limit counts only up to it, not to the end of its last window.
            let samples = if k + quiet == levels.len() { quiet * HOP } else { (quiet - 1) * HOP + WINDOW };
            let lasts = samples_to_us(samples as i64);
            if lasts >= QUIET_RUN_US {
                return if lasts >= PAUSE_US { k } else { first };
            }
            k += quiet;
            k += levels[k..].iter().take_while(|&&db| db >= floor).count();
        }
        first
    }

    /// The level a word is spoken at: the 90th percentile of its windows.
    fn loudness(&self, start: i64, end: i64) -> Option<f32> {
        let (first, last) = (Self::hop(start), Self::hop(end).max(Self::hop(start) + 1).min(self.db.len()));
        let mut heard: Vec<f32> = self.db.get(first..last)?.to_vec();
        if heard.is_empty() {
            return None;
        }
        heard.sort_unstable_by(f32::total_cmp);
        Some(heard[(heard.len() - 1) * 9 / 10])
    }

    /// The middle of the quietest window in `range`, the one nearest `near` on a tie.
    fn quietest(&self, (lo, hi): (i64, i64), near: i64) -> i64 {
        let half = samples_to_us(WINDOW as i64 / 2);
        let (first, last) =
            (Self::hop((lo - half).max(0)), Self::hop((hi - half).max(0)).min(self.db.len().saturating_sub(1)));
        (first..=last)
            .map(|k| (k, samples_to_us((k * HOP) as i64) + half))
            .filter(|&(_, t)| (lo..=hi).contains(&t))
            .min_by(|a, b| self.db[a.0].total_cmp(&self.db[b.0]).then(((a.1 - near).abs()).cmp(&(b.1 - near).abs())))
            .map_or(near, |(_, t)| t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 48_000;

    /// Room tone at about -60 dBFS with "speech" bursts at -20 dBFS in the given second ranges;
    /// each burst has a 40 ms closure in its middle, as a stop consonant has.
    fn recording(seconds: f64, speech: &[(f64, f64)]) -> Vec<f32> {
        let frames = (seconds * RATE as f64) as usize;
        let mut noise = 0x2545_f491_u32;
        let mut samples = Vec::with_capacity(frames * CHANNELS);
        for n in 0..frames {
            let t = n as f64 / RATE as f64;
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let room = (noise as f32 / u32::MAX as f32 - 0.5) * 0.003;
            let voiced = speech.iter().any(|&(a, b)| {
                let closure = (a + b) / 2.0;
                t >= a && t < b && !(t >= closure - 0.02 && t < closure + 0.02)
            });
            let value = room + if voiced { 0.14 * (t * 2.0 * std::f64::consts::PI * 180.0).sin() as f32 } else { 0.0 };
            samples.extend([value; CHANNELS]);
        }
        samples
    }

    fn word(start: f64, end: f64, text: &str) -> Word {
        Word { start_us: (start * 1e6) as i64, end_us: (end * 1e6) as i64, text: text.into(), probability: 0.9 }
    }

    fn near(us: i64, seconds: f64) -> bool {
        (us - (seconds * 1e6) as i64).abs() <= 12_000
    }

    #[test]
    fn a_word_stretched_over_a_pause_ends_where_its_sound_ends() {
        // "Jakoby, potom": the filler really ends at 0.52 s and the next word starts at 0.76 s, but
        // Whisper stretches the filler to 0.86 s and starts the next word there.
        let samples = recording(2.0, &[(0.1, 0.52), (0.76, 1.3), (1.3, 1.8)]);
        let mut words = vec![word(0.1, 0.86, "Jakoby,"), word(0.86, 1.3, "potom"), word(1.3, 1.8, "řešíte")];
        align_words(&mut words, &samples);
        assert!(near(words[0].end_us, 0.52), "{words:?}");
        assert!(near(words[1].start_us, 0.76), "{words:?}");
        // Connected words share one boundary at the quietest moment near Whisper's estimate.
        assert_eq!(words[1].end_us, words[2].start_us);
        assert!((words[1].end_us - 1_300_000).abs() <= NUDGE_US, "{words:?}");
    }

    #[test]
    fn a_click_in_a_long_silence_is_not_the_next_word() {
        let samples = recording(6.0, &[(0.1, 0.6), (3.5, 3.51), (4.5, 5.0)]);
        let mut words = vec![word(0.1, 0.62, "pádem."), word(4.55, 5.0, "Vědci")];
        align_words(&mut words, &samples);
        assert!(near(words[0].end_us, 0.6) && near(words[1].start_us, 4.5), "{words:?}");
    }

    #[test]
    fn speech_no_one_recognised_never_becomes_a_pause() {
        let samples = recording(4.0, &[(0.1, 0.6), (1.0, 2.0), (2.3, 3.0)]);
        let mut words = vec![word(0.1, 0.62, "teplotu."), word(2.28, 3.0, "ale")];
        align_words(&mut words, &samples);
        assert!(near(words[0].end_us, 0.6) && near(words[1].start_us, 1.0), "{words:?}");
    }

    #[test]
    fn edges_of_speech_follow_the_sound_and_stay_put_without_a_pause() {
        let samples = recording(3.0, &[(0.4, 1.0), (2.0, 3.0)]);
        let mut words = vec![word(0.25, 1.15, "a"), word(2.1, 3.0, "b")];
        align_words(&mut words, &samples);
        assert!(near(words[0].start_us, 0.4) && near(words[0].end_us, 1.0), "{words:?}");
        assert!(near(words[1].start_us, 2.0), "{words:?}");
        // Sound runs to the end of the file: the last word keeps Whisper's end.
        assert_eq!(words[1].end_us, 3_000_000);
    }

    #[test]
    fn order_and_lengths_survive() {
        let samples = recording(4.0, &[(0.2, 0.9), (1.0, 1.6), (2.4, 3.9)]);
        let mut words = vec![
            word(0.0, 1.2, "a"),
            word(1.2, 1.2, "b"),
            word(1.1, 2.6, "c"),
            word(2.6, 2.7, "d"),
            word(3.0, 4.0, "e"),
        ];
        align_words(&mut words, &samples);
        assert!(words.iter().all(|w| w.end_us >= w.start_us), "{words:?}");
        assert!(words.windows(2).all(|p| p[0].end_us <= p[1].start_us), "{words:?}");
        assert_eq!(words.iter().map(|w| &w.text).collect::<Vec<_>>(), ["a", "b", "c", "d", "e"]);
    }

    #[test]
    fn a_measured_word_that_ends_early_before_a_pause_ends_with_its_sound() {
        // The model hears a held vowel end at 0.6 s; it sounds until 0.9 s. The next word, heard
        // 50 ms late, starts at 1.4 s.
        let samples = recording(2.5, &[(0.1, 0.9), (1.4, 2.0)]);
        let mut words = vec![word(0.1, 0.6, "dnů."), word(1.45, 2.0, "Byla")];
        refine_words(&mut words, &samples, &[true, true]);
        assert!(near(words[0].end_us, 0.9) && near(words[1].start_us, 1.4), "{words:?}");
        assert!(near(words[0].start_us, 0.1) && near(words[1].end_us, 2.0), "{words:?}");
    }

    #[test]
    fn the_rooms_echo_after_a_word_is_not_the_word() {
        // Speech near -20 dBFS to 0.6 s, then an echo 25 dB lower to 0.8 s, then the room.
        let samples: Vec<f32> = (0..RATE * 2)
            .flat_map(|n| {
                let t = n as f64 / RATE as f64;
                let tone = (t * 2.0 * std::f64::consts::PI * 180.0).sin() as f32;
                let level = if (0.1..0.6).contains(&t) {
                    0.14
                } else if (0.6..0.8).contains(&t) {
                    0.008
                } else {
                    0.0003
                };
                [tone * level; CHANNELS]
            })
            .collect();
        let mut words = vec![word(0.1, 0.5, "krysy."), word(1.5, 1.9, "Byla")];
        refine_words(&mut words, &samples, &[true, false]);
        assert!(near(words[0].end_us, 0.6), "{words:?}");
    }

    #[test]
    fn a_well_timed_word_grows_only_where_a_pause_stays() {
        let samples = recording(4.0, &[(0.2, 0.8), (1.4, 3.2)]);
        let given = [word(0.2, 0.7, "má,"), word(1.5, 1.9, "eh,"), word(2.2, 3.2, "jiný")];
        let mut words = given.to_vec();
        grow_to_pauses(&mut words, &samples);
        assert!(near(words[0].end_us, 0.8) && near(words[1].start_us, 1.4), "{words:?}");
        assert_eq!((words[1].end_us, words[2].start_us), (given[1].end_us, given[2].start_us));
    }
}
