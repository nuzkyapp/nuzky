use std::{ops::Range, path::Path, sync::mpsc::Receiver};

use anyhow::Result;
use nuzky_engine::model::Asset;
use unicode_normalization::UnicodeNormalization;

use crate::{
    AlignModel, Aligner, HESITATION_US, Heard, Range as Times, Transcript, Word,
    audio::{open_pcm, speech_rate},
    boundaries::refine_words,
    distance,
    fillers::voices,
    speech,
};

/// Measures a fresh transcript, retrying only VAD regions with speech missing from Whisper's text. `early` holds what
/// the model heard of it while recognition went on (`Aligner::hear_closed`).
#[allow(clippy::too_many_arguments)]
pub fn align_transcript(
    transcript: &mut Transcript,
    regions: &[(usize, usize)],
    asset: &Asset,
    cache: &Path,
    aligner: &Aligner,
    early: Option<&Heard>,
    model: &Path,
    names: &[String],
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<bool> {
    let pcm = open_pcm(asset, cache, cancelled)?;
    let audio = speech_rate(pcm.samples());
    let us = |sample: usize| sample as i64 * 1_000_000 / 16_000;
    let ranges: Vec<_> = regions
        .iter()
        .map(|&(start, end)| {
            let at = |t| transcript.words.partition_point(|w| (w.start_us + w.end_us) / 2 < t);
            at(us(start))..at(us(end))
        })
        .collect();
    let mut heard = Vec::new();
    let placed = aligner.align_heard(
        &mut transcript.words,
        &audio,
        early,
        cancelled,
        &mut |p| progress(p * 0.8),
        Some(&mut heard),
    )?;
    anyhow::ensure!(!cancelled(), "CANCELLED: transcription cancelled");
    refine_words(&mut transcript.words, pcm.samples(), &placed);
    let mut measured = placed.contains(&true);
    let mut candidates = Vec::new();
    for (&region, range) in regions.iter().zip(ranges) {
        let heard: Vec<_> = heard
            .iter()
            .filter(|w| {
                let mid = (w.start_us + w.end_us) / 2;
                us(region.0) - 200_000 <= mid && mid < us(region.1) + 200_000
            })
            .cloned()
            .collect();
        // Forced alignment can move a missing restart's words into the next region. Compare where
        // they landed, but replace the words owned by the original recognition region.
        let at = |t| transcript.words.partition_point(|w| (w.start_us + w.end_us) / 2 < t);
        let (score, missing) =
            mismatch(&transcript.words[at(us(region.0) - 200_000)..at(us(region.1) + 200_000)], &heard);
        if !missing.is_empty() {
            candidates.push((region, range, heard, score, missing));
        }
    }
    let mut recogniser = None;
    let count = candidates.len();
    for (i, (region, range, heard, score, missing)) in candidates.into_iter().rev().enumerate() {
        anyhow::ensure!(!cancelled(), "CANCELLED: transcription cancelled");
        progress(0.8 + 0.2 * i as f32 / count as f32);
        let mut cuts = vec![region.0];
        for pair in heard.windows(2) {
            let mid = (pair[0].end_us + pair[1].start_us) / 2;
            if pair[1].start_us - pair[0].end_us >= 250_000
                && missing
                    .iter()
                    .any(|r| heard[r.start].start_us - 1_500_000 <= mid && mid <= heard[r.end - 1].end_us + 1_500_000)
            {
                let sample = (mid * 16_000 / 1_000_000) as usize;
                if region.0 < sample && sample < region.1 {
                    cuts.push(sample);
                }
            }
        }
        if cuts.len() > 1 {
            cuts.push(region.1);
            let pieces: Vec<_> = cuts.windows(2).map(|p| (p[0], p[1])).collect();
            if recogniser.is_none() {
                recogniser = Some(speech::Recogniser::load(model)?);
            }
            let mut replacement = speech::recognise_again(
                recogniser.as_mut().unwrap(),
                &audio,
                &pieces,
                &transcript.language,
                names,
                cancelled,
                &mut |p| progress(0.8 + 0.2 * (i as f32 + p * 0.5) / count as f32),
            )?;
            let (new_score, _) = mismatch(&replacement.words, &heard);
            if new_score + 0.01 < score {
                let placed = aligner.align(&mut replacement.words, &audio, cancelled, &mut |p| {
                    progress(0.8 + 0.2 * (i as f32 + 0.5 + p * 0.5) / count as f32)
                })?;
                anyhow::ensure!(!cancelled(), "CANCELLED: transcription cancelled");
                refine_words(&mut replacement.words, pcm.samples(), &placed);
                measured |= placed.contains(&true);
                transcript.words.splice(range, replacement.words);
                transcript.segments.retain(|s| {
                    let mid = (s.start_us + s.end_us) / 2;
                    mid < us(region.0) || mid >= us(region.1)
                });
                transcript.segments.extend(replacement.segments);
                transcript.segments.sort_by_key(|s| s.start_us);
            }
        }
    }
    transcript.unwritten = unwritten(&transcript.words, &audio, aligner, cancelled)?;
    progress(1.0);
    Ok(measured)
}

/// The voices between `words` in which the word timing model hears more than a hesitation (`says_more`), so words that
/// recognition left out.
fn unwritten(words: &[Word], audio: &[f32], aligner: &Aligner, cancelled: &dyn Fn() -> bool) -> Result<Vec<Times>> {
    let gaps: Vec<_> = words
        .windows(2)
        .map(|pair| Times { start_us: pair[0].end_us, end_us: pair[1].start_us })
        .filter(|gap| gap.end_us - gap.start_us >= HESITATION_US)
        .collect();
    let peak = |part: &[f32]| (part.iter().fold(0.0f32, |most, s| most.max(s.abs())) * 255.0).round().min(255.0) as u8;
    let peaks: Vec<u8> = audio.chunks(16_000 / 50).map(peak).collect();
    let mut found = Vec::new();
    for voice in voices(&peaks, &gaps, APART_US) {
        if voice.end_us - voice.start_us > LONGEST_HESITATION_US
            || says_more(&aligner.letters(audio, voice, cancelled)?)
        {
            found.push(voice);
        }
    }
    Ok(found)
}

/// Sounds with this much quiet between them are not one voice: a cough and a chair, with a pause between them.
const APART_US: i64 = 1_000_000;

/// A voice this long is no hesitation, whatever is heard in it.
const LONGEST_HESITATION_US: i64 = 3_000_000;

/// Whether `heard`, words in letters, is more than somebody says who hesitates: a drawn-out vowel, perhaps with an "h"
/// before or after it and an "r" or "m" at its end, as in "ähm", "er" and "euh", an "mm" or a letter of no word.
fn says_more(heard: &str) -> bool {
    let hesitates = |word: &str| {
        let letters: Vec<char> = word.nfc().flat_map(char::to_lowercase).filter(|c| c.is_alphabetic()).collect();
        let word: String = letters.iter().collect();
        let rest = word.trim_start_matches(['h', 'х', 'г', 'ه']);
        let vowel = rest.chars().next().filter(|c| "aeuyäöéèěəãăâîåøæıаеэуиыъεαάέاأإآ".contains(*c));
        let after = vowel.map_or(rest, |vowel| rest.trim_start_matches(vowel));
        let after = if rest.starts_with('e') { after.trim_start_matches('u') } else { after };
        letters.len() < 2 || after.trim_end_matches(['m', 'м', 'م', 'μ']).trim_matches(['h', 'r', 'х', 'ه']).is_empty()
    };
    !heard.split_whitespace().all(hesitates)
}

/// Hears each transcript sent on `transcripts`, the words so far as recognition goes on, with the word timing model
/// of its language that `load` gives, so `align_transcript` finds their spans heard. Hears until the sender is
/// dropped or `stop` says so, and returns the model it heard with.
pub fn hear_while_recognising(
    transcripts: Receiver<Transcript>,
    asset: &Asset,
    cache: &Path,
    load: &dyn Fn(&'static AlignModel) -> Option<Aligner>,
    heard: &Heard,
    stop: &dyn Fn() -> bool,
) -> Option<&'static AlignModel> {
    let mut latest = transcripts.recv().ok()?;
    let model = crate::align_model(&latest.language)?;
    let aligner = load(model)?;
    let pcm = open_pcm(asset, cache, stop).ok()?;
    let audio = speech_rate(pcm.samples());
    loop {
        latest = transcripts.try_iter().last().unwrap_or(latest);
        aligner.hear_closed(&latest.words, &audio, heard, stop);
        if stop() {
            return Some(model);
        }
        match transcripts.recv() {
            Ok(next) => latest = next,
            Err(_) => return Some(model),
        }
    }
}

fn normalise(text: &str) -> String {
    if text.chars().any(|c| c.is_ascii_digit()) {
        return "#".into();
    }
    text.nfd().flat_map(char::to_lowercase).filter(|c| c.is_alphabetic()).collect()
}

fn number(word: &str) -> bool {
    [
        "nul", "jedn", "jeden", "dva", "dve", "tri", "ctyr", "pet", "sest", "sedm", "osm", "devet", "deset", "nact",
        "cet", "desat", "sto", "set", "tisic", "milion", "miliard", "procent",
    ]
    .iter()
    .any(|part| word.contains(part))
}

/// A digit can cover several spoken number words; split and joined CTC spellings are not omissions.
fn mismatch(words: &[Word], heard: &[Word]) -> (f64, Vec<Range<usize>>) {
    let words: Vec<_> = words.iter().map(|w| normalise(&w.text)).filter(|w| !w.is_empty()).collect();
    let heard: Vec<_> = heard.iter().map(|w| normalise(&w.text)).collect();
    let (n, m) = (words.len(), heard.len());
    let mut costs = vec![vec![(f64::INFINITY, b' '); m + 1]; n + 1];
    costs[0][0].0 = 0.0;
    for i in 0..=n {
        for j in 0..=m {
            let (cost, previous) = costs[i][j];
            let mut offer = |i: usize, j: usize, extra: f64, op| {
                if cost + extra < costs[i][j].0 {
                    costs[i][j] = (cost + extra, op);
                }
            };
            if i < n && j < m {
                let (w, h) = (&words[i], &heard[j]);
                let sub = if w == "#" {
                    if number(h) { 0.2 } else { 1.0 }
                } else {
                    distance(w.as_bytes(), h.as_bytes()) as f64 / w.len().max(h.len()).max(1) as f64
                };
                offer(i + 1, j + 1, sub, b'M');
            }
            if j < m {
                let absorb = i > 0 && words[i - 1] == "#" && matches!(previous, b'M' | b'A') && number(&heard[j]);
                offer(i, j + 1, if absorb { 0.1 } else { 0.6 }, if absorb { b'A' } else { b'I' });
            }
            if i < n {
                offer(i + 1, j, 0.6, b'D');
            }
            // A piece that is the word itself is that word, not half of a split spelling: otherwise "tak" + "a" of a
            // restarted "a tak a tak" would pass for one "tak".
            if i < n && j + 1 < m && words[i] != "#" && heard[j] != words[i] && heard[j + 1] != words[i] {
                let joined = distance(words[i].as_bytes(), (heard[j].clone() + &heard[j + 1]).as_bytes());
                offer(i + 1, j + 2, joined as f64 / words[i].len() as f64 + 0.05, b'S');
            }
            if i + 1 < n
                && j < m
                && words[i] != "#"
                && words[i + 1] != "#"
                && words[i] != heard[j]
                && words[i + 1] != heard[j]
            {
                let joined = distance((words[i].clone() + &words[i + 1]).as_bytes(), heard[j].as_bytes());
                offer(i + 2, j + 1, joined as f64 / heard[j].len().max(1) as f64 + 0.05, b'J');
            }
        }
    }
    let mut missing = vec![false; m];
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        match costs[i][j].1 {
            b'M' => {
                i -= 1;
                j -= 1;
            }
            b'A' => j -= 1,
            b'I' => {
                missing[j - 1] = true;
                j -= 1;
            }
            b'S' => {
                i -= 1;
                j -= 2;
            }
            b'J' => {
                i -= 2;
                j -= 1;
            }
            _ => i -= 1,
        }
    }
    let mut runs = Vec::new();
    let mut j = 0;
    while j < m {
        if !missing[j] {
            j += 1;
            continue;
        }
        let start = j;
        while j < m && missing[j] {
            j += 1;
        }
        if j - start >= 2 || heard[start..j].iter().map(|word| word.chars().count()).sum::<usize>() >= 5 {
            runs.push(start..j);
        }
    }
    (costs[n][m].0, runs)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn words(text: &str) -> Vec<Word> {
        text.split_whitespace()
            .map(|text| Word { start_us: 0, end_us: 0, text: text.into(), probability: 1.0 })
            .collect()
    }
    #[test]
    fn restarts_require_missing_words_and_a_smaller_mismatch() {
        let heard = words("hleděla s důvěřivým hleděla s důvěřivým úsměvem");
        let before = mismatch(&words("Hleděla s důvěřivým úsměvem."), &heard);
        assert!(!before.1.is_empty());
        assert!(mismatch(&heard, &heard).0 < before.0);
        assert!(mismatch(&words("Hleděla s úsměvem."), &heard).0 >= before.0);
        assert!(mismatch(&words("a krysař"), &words("a krysař a")).1.is_empty());
        assert!(!mismatch(&words("a krysař"), &words("a krysař stále")).1.is_empty());
        assert!(!mismatch(&words("A tak mám auto"), &words("a tak a tak mám auto")).1.is_empty());
        assert!(!mismatch(&words("Я маю авто"), &words("я маю нове гарне авто")).1.is_empty());
    }
    #[test]
    fn a_voice_between_words_that_says_more_is_no_hesitation() {
        for word in ["glaube", "noch", "de", "nein", "no", "ano", "on", "das nicht", "eee ano", "ГЛЯНЬ"] {
            assert!(says_more(word), "{word}");
        }
        for sound in
            ["ähm", "eee", "", "em", "EH", "ER", "ERM", "UHM", "uh", "euh", "hmm", "mmm", "a", "ähm ähm äh", "еем"]
        {
            assert!(!says_more(sound), "{sound}");
        }
    }
}
