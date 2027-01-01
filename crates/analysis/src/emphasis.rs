//! Sentences said with emphasis, as moments for a punch-in.
//!
//! A creator punches in (scales the picture up by 15–30 %) on a key claim or a punchline, never on
//! every sentence. This proposes the sentences that stand out: louder than the median sentence of
//! the timeline, an exclamation, or the opening hook. Only sentences a viewer can take in count
//! (1.2–8 s, three words or more); they lie at least 5 s apart and there is about one per 12 s of
//! timeline, so the result stays subtle. Loudness is measured in the sound of each word's own file,
//! over the word's source time. The same words and sound always give the same result.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::{
    Project,
    audio::{ensure_pcm, us_to_samples},
    model::CHANNELS,
    speech::{TimelineWord, Word},
};
use serde::Serialize;

use crate::phrasing::{Language, core, ends_sentence};

/// A pause this long ends a sentence, as in get_transcript and the retake analysis.
const SENTENCE_GAP_US: i64 = 600_000;
const MIN_SENTENCE_US: i64 = 1_200_000;
const MAX_SENTENCE_US: i64 = 8_000_000;
const MIN_WORDS: usize = 3;
/// Silence between two punch-ins.
const MIN_SPACING_US: i64 = 5_000_000;
/// About one punch-in per this much timeline.
const TIMELINE_PER_ZOOM_US: i64 = 12_000_000;
/// A sentence this much louder than the median one gets the whole loudness share of the score.
const FULL_LOUDNESS_DB: f64 = 6.0;
/// Shares of the score; a sentence below `MIN_SCORE` is not proposed.
const LOUDNESS_WEIGHT: f64 = 0.6;
const EXCLAMATION_WEIGHT: f64 = 0.25;
const HOOK_WEIGHT: f64 = 0.15;
/// In hundredths of the score.
const MIN_SCORE: i64 = 10;
/// Scale of a punch-in from the lowest score to the highest, in ten-thousandths, so the scale of
/// a score is exact.
const MIN_SCALE: i64 = 11_500;
const MAX_SCALE: i64 = 13_000;

/// A proposed punch-in. Word indices are inclusive timeline word numbers, as in get_transcript;
/// the times are those of its first and last word.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Zoom {
    pub from: usize,
    pub to: usize,
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    /// 0–1: how much the sentence stands out.
    pub score: f64,
    pub scale: f64,
}

/// Which of two key words too close to each other stays: a number, which a viewer should not miss, and of two numbers the
/// one said louder or in an exclamation.
const NUMBER_WEIGHT: f64 = 1.0;
/// Time between the starts of two key words, so a caption never has a row of them.
const MIN_KEY_SPACING_US: i64 = 2_500_000;
/// The same between two numbers, which are often compared: "I had zero, now I have three".
const MIN_NUMBER_SPACING_US: i64 = 1_200_000;
/// A capital after a pause this long may start a sentence rather than a name.
const MAX_NAME_GAP_US: i64 = 300_000;

/// The sound of one word: the sum of its squared samples and how many there are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Energy {
    pub sum: f64,
    pub samples: u64,
}

/// Punch-ins for the timeline words of `project`, whose source words per asset are `sources`.
/// Reads the sound caches in `cache`, preparing a missing one.
pub fn emphasis(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
) -> Result<Vec<Zoom>> {
    emphasis_paced(project, words, sources, cache, None)
}

/// How often and how far a style or template punches in: `per_minute` zooms a minute of timeline, each to `scale`.
/// None per minute means no punch-ins.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Punch {
    pub per_minute: f64,
    pub scale: f64,
}

/// Like `emphasis`, as often and as far as `punch` says when it is given. Asked for more punch-ins than stand out,
/// it takes the louder sentences too, still apart and as long as a viewer can take in.
pub fn emphasis_paced(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
    punch: Option<Punch>,
) -> Result<Vec<Zoom>> {
    if punch.is_some_and(|p| p.per_minute <= 0.0) {
        return Ok(Vec::new());
    }
    let energy = word_energy(project, words, sources, cache)?;
    Ok(select_paced(words, &energy, project.duration_us(), punch))
}

pub fn emphasis_cancellable(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(f32),
) -> Result<Vec<Zoom>> {
    let energy = measure(project, &word_spans(words, sources), cache, Unprepared::Prepare(&cancelled), &mut progress)?;
    Ok(select_paced(words, &energy, project.duration_us(), None))
}

/// The sound of every word over its own source time, in its file.
pub fn word_energy(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
) -> Result<Vec<Energy>> {
    measure(project, &word_spans(words, sources), cache, Unprepared::Refuse, &mut |_| {})
}

/// Like `word_energy`, for caption key words: the words of a file whose sound is not prepared (missing
/// or unreadable media) are left unmeasured, so captions never wait for sound or fail without it.
pub fn prepared_word_energy(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
) -> Result<Vec<Energy>> {
    measure(project, &word_spans(words, sources), cache, Unprepared::Skip, &mut |_| {})
}

#[derive(Clone, Copy)]
enum Unprepared<'a> {
    Refuse,
    Skip,
    Prepare(&'a dyn Fn() -> bool),
}

const PREPARING_SHARE: f32 = 0.95;
const WORDS_BETWEEN_STOP_CHECKS: usize = 256;

/// A stretch of a file's sound.
struct Span<'a> {
    asset_id: &'a str,
    from_us: i64,
    to_us: i64,
}

/// The sound of every word over its own source time; a word its file no longer has is left unmeasured.
fn word_spans<'a>(words: &'a [TimelineWord], sources: &HashMap<String, Vec<Word>>) -> Vec<Span<'a>> {
    let ends: HashMap<(&str, i64, &str), i64> = sources
        .iter()
        .flat_map(|(asset, said)| said.iter().map(move |w| ((asset.as_str(), w.start_us, w.text.as_str()), w.end_us)))
        .collect();
    let end = |w: &TimelineWord| ends.get(&(w.asset_id.as_str(), w.source_start_us, w.text.as_str())).copied();
    words
        .iter()
        .map(|w| Span { asset_id: &w.asset_id, from_us: w.source_start_us, to_us: end(w).unwrap_or(w.source_start_us) })
        .collect()
}

/// The sound of every word and of what follows it until the next one of the same clip, for `moments`. Prepares a missing
/// sound, tells how far it is, 0 to 1, and stops when `cancelled` says so.
pub fn speech_energy(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<crate::moments::SpeechEnergy> {
    let mut spans = word_spans(words, sources);
    let gaps: Vec<Span> = (0..words.len())
        .map(|i| {
            let from_us = spans[i].to_us;
            let next = words.get(i + 1).filter(|next| next.clip_id == words[i].clip_id);
            Span {
                asset_id: &words[i].asset_id,
                from_us,
                to_us: next.map_or(from_us, |w| w.source_start_us.max(from_us)),
            }
        })
        .collect();
    spans.extend(gaps);
    let mut energy = measure(project, &spans, cache, Unprepared::Prepare(cancelled), progress)?;
    let gaps = energy.split_off(words.len());
    Ok(crate::moments::SpeechEnergy { words: energy, gaps })
}

fn measure(
    project: &Project,
    spans: &[Span],
    cache: &Path,
    unprepared: Unprepared,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Energy>> {
    let mut out = vec![Energy::default(); spans.len()];
    let mut assets: Vec<&str> = spans.iter().map(|s| s.asset_id).collect();
    assets.sort_unstable();
    assets.dedup();
    let never = || false;
    let cancelled: &dyn Fn() -> bool = match unprepared {
        Unprepared::Prepare(cancelled) => cancelled,
        Unprepared::Refuse | Unprepared::Skip => &never,
    };
    let total = spans.len().max(1) as f32;
    let mut measured = 0;
    for asset_id in assets {
        let count = spans.iter().filter(|s| s.asset_id == asset_id).count();
        let before = measured as f32;
        measured += count;
        let mut reached = |share: f32| progress((before + count as f32 * share) / total);
        let Some(asset) = project.asset(asset_id) else { continue };
        let mut measuring_from = 0.0;
        if !nuzky_engine::audio::pcm_path(cache, asset).exists() {
            match unprepared {
                Unprepared::Skip => continue,
                Unprepared::Refuse => {
                    bail!("AUDIO_NOT_READY: the sound of {} is still being prepared; try again in a moment", asset.name)
                }
                Unprepared::Prepare(cancelled) => {
                    ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
                    ensure_pcm(cache, asset, |p| {
                        ensure!(!cancelled(), "CANCELLED: analysis cancelled");
                        reached(p * PREPARING_SHARE);
                        Ok(())
                    })
                    .with_context(|| format!("Preparing the sound of {}", asset.path))?;
                    measuring_from = PREPARING_SHARE;
                }
            }
        }
        let pcm = crate::audio::open_pcm(asset, cache, cancelled)?;
        let samples = pcm.samples();
        let frames = samples.len() / CHANNELS;
        for (i, (span, energy)) in spans.iter().zip(&mut out).filter(|(s, _)| s.asset_id == asset_id).enumerate() {
            if i % WORDS_BETWEEN_STOP_CHECKS == 0 {
                ensure!(!cancelled(), "CANCELLED: analysis cancelled");
                reached(measuring_from + (1.0 - measuring_from) * i as f32 / count as f32);
            }
            let from = (us_to_samples(span.from_us).max(0) as usize).min(frames);
            let to = (us_to_samples(span.to_us).max(0) as usize).clamp(from, frames);
            let heard = &samples[from * CHANNELS..to * CHANNELS];
            *energy =
                Energy { sum: heard.iter().map(|&s| f64::from(s) * f64::from(s)).sum(), samples: heard.len() as u64 };
        }
        reached(1.0);
    }
    Ok(out)
}

#[cfg(test)]
fn select(words: &[TimelineWord], energy: &[Energy], timeline_us: i64) -> Vec<Zoom> {
    select_paced(words, energy, timeline_us, None)
}

/// Picks the punch-ins from the words, the sound of each and the timeline's length, as often and as far as `punch`
/// says when it is given.
fn select_paced(words: &[TimelineWord], energy: &[Energy], timeline_us: i64, punch: Option<Punch>) -> Vec<Zoom> {
    let per_zoom_us = punch.map_or(TIMELINE_PER_ZOOM_US, |p| (60e6 / p.per_minute.max(0.1)) as i64);
    let spacing_us = punch.map_or(MIN_SPACING_US, |_| MIN_SPACING_US.min(per_zoom_us / 2));
    let min_score = if per_zoom_us < TIMELINE_PER_ZOOM_US { 0 } else { MIN_SCORE };
    // Asked to punch in often, a sentence longer than a punch-in's share of the time is punched in phrase by phrase,
    // as speech cut tight runs its sentences together.
    let sentences: Vec<(usize, usize)> = match punch {
        Some(_) => {
            let longest = (per_zoom_us * 3 / 5).clamp(2 * MIN_SENTENCE_US, MAX_SENTENCE_US);
            sentences(words).into_iter().flat_map(|s| phrases(words, s, longest)).collect()
        }
        None => sentences(words),
    };
    let level = |&(from, to): &(usize, usize)| {
        let (sum, samples) = energy[from..=to].iter().fold((0.0, 0), |(s, n), e| (s + e.sum, n + e.samples));
        (samples > 0).then(|| 10.0 * (sum / samples as f64).max(1e-12).log10())
    };
    let levels: Vec<Option<f64>> = sentences.iter().map(level).collect();
    let mut sorted: Vec<f64> = levels.iter().flatten().copied().collect();
    sorted.sort_by(f64::total_cmp);
    let median = sorted.get(sorted.len().saturating_sub(1) / 2).copied();
    let fits = |&(from, to): &(usize, usize)| {
        let length = words[to].end_us - words[from].start_us;
        let said = words[from..=to].iter().filter(|w| w.text.chars().any(char::is_alphanumeric)).count();
        (MIN_SENTENCE_US..=MAX_SENTENCE_US).contains(&length) && said >= MIN_WORDS
    };
    let hook = sentences.iter().position(fits);
    let mut candidates: Vec<Zoom> = sentences
        .iter()
        .zip(&levels)
        .enumerate()
        .filter(|(_, (sentence, _))| fits(sentence))
        .map(|(index, (&(from, to), level))| {
            let louder = match (level, median) {
                (Some(level), Some(median)) => ((level - median) / FULL_LOUDNESS_DB).clamp(0.0, 1.0),
                _ => 0.0,
            };
            let exclaims = words[to].text.trim_end().ends_with('!');
            let score = LOUDNESS_WEIGHT * louder
                + if exclaims { EXCLAMATION_WEIGHT } else { 0.0 }
                + if hook == Some(index) { HOOK_WEIGHT } else { 0.0 };
            // In whole hundredths, so the result does not hang on the last bits of a float.
            let score = (score * 100.0).round() as i64;
            let scale = match punch {
                Some(p) => (p.scale.clamp(1.05, 1.6) * 100.0).round() as i64,
                None => (MIN_SCALE + (MAX_SCALE - MIN_SCALE) * score / 100 + 50) / 100,
            };
            Zoom {
                from,
                to,
                start_us: words[from].start_us,
                end_us: words[to].end_us,
                text: nuzky_engine::writing::join(words[from..=to].iter().map(|w| w.text.trim())),
                score: score as f64 / 100.0,
                scale: scale as f64 / 100.0,
            }
        })
        .filter(|zoom| (zoom.score * 100.0).round() as i64 >= min_score)
        .collect();
    // The ones that stand out most first, the earlier of two equal ones.
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.start_us.cmp(&b.start_us)));
    let most = ((timeline_us + per_zoom_us / 2) / per_zoom_us.max(1)).max(1) as usize;
    let mut picked: Vec<Zoom> = Vec::new();
    for zoom in candidates {
        if picked.len() == most {
            break;
        }
        let apart =
            |other: &Zoom| zoom.start_us - other.end_us >= spacing_us || other.start_us - zoom.end_us >= spacing_us;
        if picked.iter().all(apart) {
            picked.push(zoom);
        }
    }
    picked.sort_by_key(|zoom| zoom.start_us);
    picked
}

/// Which of the words are key words for captions: numbers, and names where they are first said, at least
/// `MIN_KEY_SPACING_US` apart. How loud a word is says nothing of what it means, so it only decides between two numbers
/// too close together. A range such as "10 to 15 percent" stands out whole.
pub fn key_words(words: &[TimelineWord], energy: &[Energy]) -> Vec<bool> {
    let language = Language::of(words.iter().map(|w| w.text.as_str()));
    // "GPT-6" is a name.
    let number = |w: &TimelineWord| {
        w.text.chars().find(|c| c.is_alphanumeric()).is_some_and(|c| c.is_ascii_digit()) || language.is_number(&w.text)
    };
    let names = names(words, language);
    let name = |i: usize| names.iter().copied().find(|&(first, _)| first == i);
    let candidate = |i: usize| number(&words[i]) || name(i).is_some();
    let level = |e: &Energy| (e.samples > 0).then(|| 10.0 * (e.sum / e.samples as f64).max(1e-12).log10());
    let mut levels: Vec<f64> =
        words.iter().zip(energy).filter(|(w, _)| !language.is_weak(&w.text)).filter_map(|(_, e)| level(e)).collect();
    levels.sort_by(f64::total_cmp);
    let median = levels.get(levels.len().saturating_sub(1) / 2).copied();
    let mut exclaimed = vec![false; words.len()];
    for (from, to) in sentences(words) {
        let exclaims = words[to].text.trim_end().ends_with('!');
        exclaimed[from..=to].fill(exclaims);
    }
    let mut scored: Vec<(i64, usize)> = words
        .iter()
        .zip(energy)
        .enumerate()
        .filter(|&(i, _)| candidate(i))
        .map(|(i, (word, energy))| {
            let louder = match (level(energy), median) {
                (Some(level), Some(median)) => ((level - median) / FULL_LOUDNESS_DB).clamp(0.0, 1.0),
                _ => 0.0,
            };
            // A name counts alike wherever it is said, so its first mention is the one picked.
            let score = if number(word) {
                NUMBER_WEIGHT + LOUDNESS_WEIGHT * louder + if exclaimed[i] { EXCLAMATION_WEIGHT } else { 0.0 }
            } else {
                0.0
            };
            // In whole hundredths, so the result does not hang on the last bits of a float.
            ((score * 100.0).round() as i64, i)
        })
        .collect();
    // The highest first, the earlier of two equal ones.
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    let ranges = language.number_ranges(&texts);
    let mut key = vec![false; words.len()];
    let mut picked: Vec<usize> = Vec::new();
    let mut said = HashSet::new();
    for (_, i) in scored {
        let apart = |&other: &usize| {
            let numbers = number(&words[i]) && number(&words[other]);
            let spacing = if numbers { MIN_NUMBER_SPACING_US } else { MIN_KEY_SPACING_US };
            (words[i].start_us - words[other].start_us).abs() >= spacing
        };
        let range = ranges.iter().copied().find(|&(a, b)| (a..=b).contains(&i));
        let (first, last) = range.or(name(i)).unwrap_or_else(|| whole_number(&texts, i));
        let written: Vec<String> =
            texts[first..=last].iter().skip_while(|text| language.is_weak(text)).map(|text| core(text)).collect();
        if picked.iter().all(apart) && (number(&words[i]) || said.insert(written)) {
            picked.push(i);
            key[first..=last].fill(true);
        }
    }
    key
}

/// The words around `i` that write one number with it, in thousands and with its unit's sign: "41 115 Kč", "20 %".
fn whole_number(texts: &[&str], i: usize) -> (usize, usize) {
    const UNITS: [&str; 7] = ["%", "Kč", "€", "$", "£", "°C", "°F"];
    let bare = |text: &str| text.trim().trim_end_matches(['.', ',', '!', '?']).to_owned();
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let goes_on = |a: usize| digits(texts[a].trim()) && texts[a].trim().len() <= 3;
    let thousands = |b: usize| texts.get(b).is_some_and(|text| digits(&bare(text)) && bare(text).len() == 3);
    let (mut first, mut last) = (i, i);
    while first > 0 && goes_on(first - 1) && thousands(first) {
        first -= 1;
    }
    while goes_on(last) && thousands(last + 1) {
        last += 1;
    }
    let number = |text: &str| text.split([',', '.']).all(digits);
    let unit =
        number(texts[last].trim()) && texts.get(last + 1).is_some_and(|text| UNITS.contains(&bare(text).as_str()));
    (first, last + usize::from(unit))
}

/// The names in `words` as inclusive ranges, "New York" whole: runs of capitals inside a sentence, only in languages known
/// not to give one to other words there. A run right behind the first word of a sentence or a quotation may begin with that
/// word, and one with a pause in it may be two, so both are left out.
fn names(words: &[TimelineWord], language: Language) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (from, to) in sentences(words) {
        let mut unsure = true;
        for i in from + 1..=to {
            let (before, word) = (&words[i - 1], &words[i]);
            let capital = language.is_capital(&word.text);
            let goes_on = capital
                && !before.text.trim_end().ends_with(',')
                && out.last().is_some_and(|&(first, last)| last + 1 == i && first > from);
            let apart = word.clip_id != before.clip_id || word.start_us - before.end_us >= MAX_NAME_GAP_US;
            let starts = ends_sentence(&before.text)
                || before.text.trim_end().ends_with(':')
                || word.text.trim_start().starts_with(['"', '„', '“', '”', '«', '»']);
            if apart || starts {
                if goes_on {
                    out.pop();
                }
                unsure = true;
            } else if !capital {
                unsure = false;
            } else if goes_on {
                out.last_mut().expect("a name goes on").1 = i;
            } else if !unsure {
                out.push((i, i));
            }
        }
    }
    // "YouTube The" is a name and a sentence begun again.
    let small = |i: usize| language.is_weak(&words[i].text);
    out.into_iter().filter_map(|(first, last)| Some((first, (first..=last).rev().find(|&i| !small(i))?))).collect()
}

/// Inclusive word ranges of sentences. They end at . ! ? …, at a pause of `SENTENCE_GAP_US` and
/// where the timeline moves to another file.
fn sentences(words: &[TimelineWord]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, word) in words.iter().enumerate() {
        let ends = word.text.trim_end().ends_with(['.', '!', '?', '…', '。', '！', '？', '؟'])
            || words
                .get(i + 1)
                .is_none_or(|next| next.start_us - word.end_us >= SENTENCE_GAP_US || next.asset_id != word.asset_id);
        if ends {
            out.push((from, i));
            from = i + 1;
        }
    }
    out
}

/// `sentence` in phrases no longer than `longest`, each ending at the widest gap between words in its second half.
fn phrases(words: &[TimelineWord], (first, last): (usize, usize), longest: i64) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = first;
    while from <= last {
        let mut to = from;
        while to < last && words[to + 1].end_us - words[from].start_us <= longest {
            to += 1;
        }
        if to < last {
            let gap = |k: &usize| words[k + 1].start_us - words[*k].end_us;
            to = (from + (to - from) / 2..=to).max_by_key(|k| (gap(k), *k)).unwrap_or(to);
        }
        out.push((from, to));
        from = to + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sentences back to back in one file: (text, loudness of its words in dBFS, pause after it in
    /// microseconds). Words are 300 ms long with 100 ms between them.
    fn timeline(sentences: &[(&str, f64, i64)]) -> (Vec<TimelineWord>, Vec<Energy>) {
        let (mut words, mut energy) = (Vec::new(), Vec::new());
        let mut t = 500_000;
        for &(text, db, pause) in sentences {
            for word in text.split(' ') {
                words.push(TimelineWord {
                    start_us: t,
                    end_us: t + 300_000,
                    text: format!(" {word}"),
                    probability: 0.9,
                    clip_id: "clip".into(),
                    asset_id: "take".into(),
                    source_start_us: t,
                });
                // 0.3 s of samples at this RMS level.
                let samples = 14_400 * CHANNELS as u64;
                energy.push(Energy { sum: 10f64.powf(db / 10.0) * samples as f64, samples });
                t += 400_000;
            }
            t += pause - 100_000;
        }
        (words, energy)
    }

    fn texts(zooms: &[Zoom]) -> Vec<&str> {
        zooms.iter().map(|z| z.text.as_str()).collect()
    }

    const CALM: f64 = -30.0;

    #[test]
    fn louder_sentences_exclamations_and_the_hook_stand_out() {
        let (words, energy) = timeline(&[
            ("Dneska vám ukážu jak natočit video.", CALM, 900_000),
            ("Mikrofon dejte co nejblíž k puse.", CALM, 900_000),
            ("Potom řešíte světlo z okna.", CALM - 1.0, 900_000),
            ("Kamera musí stát pevně na stativu.", CALM, 900_000),
            ("Tohle je ta nejdůležitější věc vůbec.", CALM + 6.0, 900_000),
            ("Hotové video nahrajte na Instagram.", CALM, 900_000),
            ("Napište mi co chcete vidět příště.", CALM, 900_000),
            ("Celé to zabere jen deset minut!", CALM, 900_000),
            ("Hodně štěstí s prvním videem.", CALM, 900_000),
            ("Ahoj u dalšího dílu.", CALM, 900_000),
        ]);
        let duration = words.last().unwrap().end_us + 500_000;
        let zooms = select(&words, &energy, duration);
        // 31 s: up to three, at least 5 s apart. The hook opens, the loud claim scores highest.
        assert_eq!(
            texts(&zooms),
            [
                "Dneska vám ukážu jak natočit video.",
                "Tohle je ta nejdůležitější věc vůbec.",
                "Celé to zabere jen deset minut!"
            ]
        );
        assert_eq!(
            zooms.iter().map(|z| (z.score, z.scale)).collect::<Vec<_>>(),
            [(0.15, 1.17), (0.6, 1.24), (0.25, 1.19)]
        );
        let loud = &zooms[1];
        assert_eq!((loud.from, loud.to), (23, 28));
        assert_eq!((loud.start_us, loud.end_us), (words[23].start_us, words[28].end_us));
    }

    #[test]
    fn zooms_stay_apart_and_few() {
        // Every sentence loud and exclaimed, 2.7 s apart: only every other one is 5 s away from the last.
        let loud: Vec<(&str, f64, i64)> = (0..12)
            .map(|i| ("Tohle je opravdu důležité!", if i % 2 == 0 { CALM } else { CALM + 3.0 }, 1_100_000))
            .collect();
        let (words, energy) = timeline(&loud);
        let duration = words.last().unwrap().end_us;
        let zooms = select(&words, &energy, duration);
        assert!(zooms.windows(2).all(|p| p[1].start_us - p[0].end_us >= MIN_SPACING_US), "{zooms:#?}");
        // 30 s of timeline allows three.
        assert_eq!(duration / 1_000_000, 30);
        assert_eq!(zooms.len(), 3, "{zooms:#?}");
        // A short video still gets its one punch-in.
        let (words, energy) = timeline(&loud[..2]);
        assert_eq!(select(&words, &energy, 4_000_000).len(), 1);
    }

    /// Without the file's sound cache there is nothing to measure, and nothing starts decoding the
    /// whole file behind the caller's back: it says to try again once the sound is ready.
    #[test]
    fn words_of_a_file_whose_sound_is_not_ready_ask_to_wait() {
        let (words, _) = timeline(&[("Tohle je důležité!", -20.0, 900_000)]);
        let mut project = Project::new("emphasis");
        project
            .apply(nuzky_engine::edit::EditCmd::AddAssets {
                assets: vec![nuzky_engine::model::Asset {
                    id: words[0].asset_id.clone(),
                    name: "take.mov".into(),
                    path: "/nonexistent/take.mov".into(),
                    duration_us: 5_000_000,
                    width: 2,
                    height: 2,
                    fps: 30.0,
                    has_audio: true,
                    ..nuzky_engine::model::Asset::default()
                }],
            })
            .unwrap();
        let cache = std::env::temp_dir().join(format!("nuzky-emphasis-{}", nuzky_engine::edit::new_id()));
        let error = word_energy(&project, &words, &HashMap::new(), &cache).unwrap_err().to_string();
        assert!(error.starts_with("AUDIO_NOT_READY") && error.contains("take.mov"), "{error}");
        assert!(!cache.exists(), "nothing was decoded");
    }

    #[test]
    fn suggesting_as_a_job_measures_the_same_reports_how_far_and_stops() {
        let (words, _) = timeline(&[
            ("Dneska vám ukážu jak natočit video.", CALM, 900_000),
            ("Tohle je ta nejdůležitější věc vůbec.", CALM, 900_000),
            ("Hotové video nahrajte na Instagram.", CALM, 900_000),
        ]);
        let dir = std::env::temp_dir().join(format!("nuzky-emphasis-job-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let media = dir.join("take.mov");
        std::fs::write(&media, "take").unwrap();
        let asset = nuzky_engine::model::Asset {
            id: words[0].asset_id.clone(),
            name: "take.mov".into(),
            path: media.to_string_lossy().into(),
            kind: nuzky_engine::model::AssetKind::Video,
            duration_us: 12_000_000,
            width: 2,
            height: 2,
            fps: 30.0,
            has_audio: true,
            ..Default::default()
        };
        let mut samples = vec![0.01f32; 12 * 48_000 * CHANNELS];
        let loud = &words[6..12];
        let from = us_to_samples(loud[0].source_start_us) as usize * CHANNELS;
        let to = us_to_samples(loud[5].source_start_us + 300_000) as usize * CHANNELS;
        samples[from..to].fill(0.05);
        let cache = dir.join("cache");
        let pcm = nuzky_engine::audio::pcm_path(&cache, &asset);
        std::fs::create_dir_all(pcm.parent().unwrap()).unwrap();
        std::fs::write(&pcm, samples.iter().flat_map(|s| s.to_ne_bytes()).collect::<Vec<u8>>()).unwrap();
        let mut project = Project::new("emphasis");
        project.apply(nuzky_engine::edit::EditCmd::AddAssets { assets: vec![asset.clone()] }).unwrap();
        let sources = HashMap::from([(
            asset.id.clone(),
            words
                .iter()
                .map(|w| Word {
                    start_us: w.source_start_us,
                    end_us: w.source_start_us + 300_000,
                    text: w.text.clone(),
                    probability: w.probability,
                })
                .collect::<Vec<_>>(),
        )]);

        let mut reached = Vec::new();
        let found = emphasis_cancellable(&project, &words, &sources, &cache, || false, |p| reached.push(p)).unwrap();
        assert_eq!(found, emphasis(&project, &words, &sources, &cache).unwrap());
        assert_eq!(texts(&found), ["Tohle je ta nejdůležitější věc vůbec."]);
        assert!(reached.windows(2).all(|pair| pair[0] <= pair[1]) && reached.last() == Some(&1.0), "{reached:?}");

        let stopped = emphasis_cancellable(&project, &words, &sources, &cache, || true, |_| {}).unwrap_err();
        assert!(stopped.to_string().starts_with("CANCELLED"), "{stopped}");

        std::fs::remove_file(&pcm).unwrap();
        std::fs::remove_file(&media).unwrap();
        let missing = emphasis_cancellable(&project, &words, &sources, &cache, || false, |_| {}).unwrap_err();
        assert_eq!(missing.to_string(), format!("MEDIA_MISSING: {}", media.display()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn keys<'a>(words: &'a [TimelineWord], key: &[bool]) -> Vec<&'a str> {
        words.iter().zip(key).filter(|(_, k)| **k).map(|(w, _)| w.text.trim()).collect()
    }

    #[test]
    fn key_words_are_numbers_and_new_names_however_loud_the_others_are() {
        let (mut words, mut energy) = timeline(&[
            ("Tohle stojí 450 korun a vydrží roky.", CALM, 900_000),
            ("Potom řešíte světlo z okna.", CALM, 900_000),
            ("Kamera musí stát pevně.", CALM, 900_000),
            ("Celé to zabere jen deset minut.", CALM, 900_000),
        ]);
        let at = |words: &[TimelineWord], text: &str| words.iter().position(|w| w.text.trim() == text).unwrap();
        // A word shouted 12 dB louder and one in an exclamation mean no more for it.
        energy[at(&words, "světlo")].sum *= 16.0;
        let last = at(&words, "pevně.");
        words[last].text = " pevně!".into();
        assert_eq!(keys(&words, &key_words(&words, &energy)), ["450", "deset"]);
        assert_eq!(keys(&words, &key_words(&words, &vec![Energy::default(); words.len()])), ["450", "deset"]);

        let (words, energy) = timeline(&[
            ("Včera mi volala Jana z Ostravy a pak nic.", CALM, 900_000),
            ("Dneska jsem za Janou jel já a Jana nebyla doma.", CALM, 900_000),
        ]);
        assert_eq!(keys(&words, &key_words(&words, &energy)), ["Jana", "Janou"], "once each, never the first word");
        let (words, energy) = timeline(&[
            ("Včera to řekl Elon Musk a pak zase Elon Musk.", CALM, 900_000),
            ("Potom řekl: Pojď sem na 21,5 °C nebo na 3,5 % z toho.", CALM, 900_000),
        ]);
        assert_eq!(keys(&words, &key_words(&words, &energy)), ["Elon", "Musk", "21,5", "°C", "3,5", "%"]);
        let (words, energy) = timeline(&[
            ("People say that I moved to New York, just last year.", CALM, 900_000),
            ("New York is loud and they tell me that New York never sleeps.", CALM, 900_000),
        ]);
        assert_eq!(keys(&words, &key_words(&words, &energy)), ["New", "York,"], "whole, once, whatever ends it");
        let (words, energy) = timeline(&[
            ("The point of my YouTube The whole point of it is that GPT-6 came.", CALM, 900_000),
            ("Then they said that with GPT-6 it is all over.", CALM, 900_000),
        ]);
        assert_eq!(keys(&words, &key_words(&words, &energy)), ["YouTube", "GPT-6"]);
        let (words, energy) = timeline(&[("Und dann kam der Hund mit dem Ball nach Hause", CALM, 900_000)]);
        assert!(key_words(&words, &energy).iter().all(|key| !key), "nouns of another language are no names");
    }

    #[test]
    fn a_range_of_numbers_stands_out_whole() {
        let (words, energy) = timeline(&[
            ("Tím ušetříte 10 až 15 procent nákladů.", CALM, 900_000),
            ("Pak to zabere dva nebo tři dny práce.", CALM, 900_000),
        ]);
        let key = key_words(&words, &energy);
        assert_eq!(keys(&words, &key), ["10", "až", "15", "procent", "dva", "nebo", "tři", "dny"]);

        let (words, energy) = timeline(&[
            ("Medián byl 41 115 Kč hrubého a vyrostl.", CALM, 900_000),
            ("Zbylo mu z toho asi 1 250 000, tedy 20 % navíc.", CALM, 900_000),
        ]);
        let key = key_words(&words, &energy);
        assert_eq!(keys(&words, &key), ["41", "115", "Kč", "1", "250", "000,", "20", "%"]);
    }
}
