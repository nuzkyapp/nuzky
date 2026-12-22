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

use anyhow::Result;
use nuzky_engine::{
    Project,
    audio::us_to_samples,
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

/// The sound of every word over its own source time, in its file.
pub fn word_energy(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
) -> Result<Vec<Energy>> {
    measure(project, words, sources, cache, true)
}

/// Like `word_energy`, for caption key words: the words of a file whose sound is not prepared (missing
/// or unreadable media) are left unmeasured, so captions never wait for sound or fail without it.
pub fn prepared_word_energy(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
) -> Result<Vec<Energy>> {
    measure(project, words, sources, cache, false)
}

fn measure(
    project: &Project,
    words: &[TimelineWord],
    sources: &HashMap<String, Vec<Word>>,
    cache: &Path,
    wait_for_sound: bool,
) -> Result<Vec<Energy>> {
    let mut out = vec![Energy::default(); words.len()];
    let mut assets: Vec<&str> = words.iter().map(|w| w.asset_id.as_str()).collect();
    assets.sort_unstable();
    assets.dedup();
    for asset_id in assets {
        let Some(asset) = project.asset(asset_id) else { continue };
        let ends: HashMap<(i64, &str), i64> =
            sources.get(asset_id).into_iter().flatten().map(|w| ((w.start_us, w.text.as_str()), w.end_us)).collect();
        // Reading a word's level must never start decoding a whole file nobody can stop: the app
        // prepares sound in the background and recognition leaves it ready.
        let prepared = nuzky_engine::audio::pcm_path(cache, asset).exists();
        if !prepared && !wait_for_sound {
            continue;
        }
        anyhow::ensure!(
            prepared,
            "AUDIO_NOT_READY: the sound of {} is still being prepared; try again in a moment",
            asset.name
        );
        let pcm = crate::audio::open_pcm(asset, cache, &|| false)?;
        let samples = pcm.samples();
        let frames = samples.len() / CHANNELS;
        for (word, energy) in words.iter().zip(&mut out).filter(|(w, _)| w.asset_id == asset_id) {
            let Some(&end) = ends.get(&(word.source_start_us, word.text.as_str())) else { continue };
            let from = (us_to_samples(word.source_start_us).max(0) as usize).min(frames);
            let to = (us_to_samples(end).max(0) as usize).clamp(from, frames);
            let span = &samples[from * CHANNELS..to * CHANNELS];
            *energy =
                Energy { sum: span.iter().map(|&s| f64::from(s) * f64::from(s)).sum(), samples: span.len() as u64 };
        }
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
                text: words[from..=to].iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" "),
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
        let ends = word.text.trim_end().ends_with(['.', '!', '?', '…'])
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
        // The same input gives byte-identical output.
        let json = serde_json::to_string(&zooms).unwrap();
        assert_eq!(json, serde_json::to_string(&select(&words, &energy, duration)).unwrap());
    }

    #[test]
    fn a_template_sets_how_often_and_how_far_to_punch_in() {
        let calm: Vec<(&str, f64, i64)> = (0..12).map(|_| ("Tohle je klidná věta o světle.", CALM, 900_000)).collect();
        let (words, energy) = timeline(&calm);
        let duration = words.last().unwrap().end_us;
        // Nothing stands out, so the defaults punch in on the opening alone.
        assert_eq!(select(&words, &energy, duration).len(), 1);
        let fast = select_paced(&words, &energy, duration, Some(Punch { per_minute: 8.0, scale: 1.25 }));
        let minutes = duration as f64 / 60e6;
        assert!(fast.len() as f64 >= 6.0 * minutes, "{} punch-ins in {minutes:.2} min: {fast:#?}", fast.len());
        assert!(fast.iter().all(|z| z.scale == 1.25), "{fast:#?}");
        let gap = (60e6 / 8.0) as i64 / 2;
        assert!(fast.windows(2).all(|p| p[1].start_us - p[0].end_us >= gap.min(MIN_SPACING_US)), "{fast:#?}");

        // Speech cut tight, recognised without full stops: one long run of words still gets its punch-ins.
        let run = vec!["slovo"; 120].join(" ");
        let (words, energy) = timeline(&[(&run, CALM, 0)]);
        let duration = words.last().unwrap().end_us;
        let fast = select_paced(&words, &energy, duration, Some(Punch { per_minute: 8.0, scale: 1.2 }));
        assert!(fast.len() >= 5, "{} punch-ins in {} s: {fast:#?}", fast.len(), duration / 1_000_000);
        assert!(fast.iter().all(|z| z.end_us - z.start_us <= MAX_SENTENCE_US));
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

    #[test]
    fn only_sentences_of_a_readable_length_qualify() {
        let (words, energy) = timeline(&[
            ("Ano!", CALM + 10.0, 900_000),
            ("Tak jo!", CALM + 10.0, 900_000),
            (
                "Tohle je ta nejdůležitější a taky nejdelší věta celého videa kterou snad nikdo neudrží v hlavě ani když ji uslyší třikrát za sebou!",
                CALM + 10.0,
                900_000,
            ),
            ("Potom řešíte světlo z okna.", CALM, 900_000),
            ("Kamera musí stát.", CALM, 900_000),
        ]);
        // One word, two words, 9.1 s and 1.1 s are out; the hook is the first sentence that fits.
        let zooms = select(&words, &energy, 30_000_000);
        assert_eq!(texts(&zooms), ["Potom řešíte světlo z okna."]);
        assert_eq!(zooms[0].score, 0.15);
    }

    #[test]
    fn a_calm_monotone_talk_gets_only_its_hook() {
        let calm: Vec<(&str, f64, i64)> = (0..6).map(|_| ("Potom řešíte světlo z okna.", CALM, 900_000)).collect();
        let (words, energy) = timeline(&calm);
        let zooms = select(&words, &energy, 30_000_000);
        assert_eq!((zooms.len(), zooms[0].from), (1, 0), "{zooms:#?}");
        // No words, no zooms.
        assert!(select(&[], &[], 30_000_000).is_empty());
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
                    kind: nuzky_engine::model::AssetKind::Video,
                    duration_us: 5_000_000,
                    width: 2,
                    height: 2,
                    fps: 30.0,
                    has_audio: true,
                    rotation: 0,
                    mirror: false,
                    credit: None,
                    part: None,
                }],
            })
            .unwrap();
        let cache = std::env::temp_dir().join(format!("nuzky-emphasis-{}", nuzky_engine::edit::new_id()));
        let error = word_energy(&project, &words, &HashMap::new(), &cache).unwrap_err().to_string();
        assert!(error.starts_with("AUDIO_NOT_READY") && error.contains("take.mov"), "{error}");
        assert!(!cache.exists(), "nothing was decoded");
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

    #[test]
    fn key_words_keep_apart() {
        // Five numbers 0.4 s apart: only one per 1.2 s, the earliest of equal scores.
        let (words, energy) = timeline(&[("1 2 3 4 5 6 7 8", CALM, 900_000)]);
        let key = key_words(&words, &energy);
        assert_eq!(keys(&words, &key), ["1", "4", "7"]);
        assert!(key_words(&[], &[]).is_empty());
    }

    #[test]
    fn sentences_end_at_punctuation_long_pauses_and_another_file() {
        let (mut words, _) = timeline(&[("Jedna dvě tři", CALM, 700_000), ("čtyři pět šest. sedm osm", CALM, 300_000)]);
        words[7].asset_id = "other".into();
        assert_eq!(sentences(&words), [(0, 2), (3, 5), (6, 6), (7, 7)]);
    }
}
