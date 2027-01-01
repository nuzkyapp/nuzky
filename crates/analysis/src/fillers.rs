use crate::thinking::{is_sound, may_mean};
use crate::{Range, Transcript, Word};

/// Conservative lexical proposals, not semantic judgements: the hesitation sounds of the language (`thinking`), and words
/// that may mean something, as cs jakoby/prostě and en like/you know, only with pauses (>=150 ms) or commas on BOTH
/// sides. Immediate repeated words within 250 ms propose removing earlier copies, keeping the final one. Intentional
/// repetition is indistinguishable from stuttering here: review before applying.
pub fn filler_words(transcript: &Transcript, language: &str) -> Vec<Range> {
    let language = if language == "auto" { transcript.language.as_str() } else { language };
    let words = &transcript.words;
    let normalized: Vec<String> = words.iter().map(|w| normalize(&w.text)).collect();
    let texts: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    let mut ranges = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let token = normalized[index].as_str();
        let simple = match language {
            "cs" => matches!(token, "ehm" | "hmm" | "eee"),
            "en" => matches!(token, "um" | "uh" | "erm"),
            _ => is_sound(&word.text, Some(language)),
        };
        let ambiguous = matches!((language, token), ("cs", "jakoby" | "prostě") | ("en", "like"));
        if simple || (ambiguous && isolated(words, index, index)) {
            ranges.push(Range { start_us: word.start_us, end_us: word.end_us });
        }
        if language == "en"
            && token == "you"
            && normalized.get(index + 1).is_some_and(|w| w == "know")
            && words[index + 1].start_us.saturating_sub(word.end_us) <= 250_000
            && isolated(words, index, index + 1)
        {
            ranges.push(Range { start_us: word.start_us, end_us: words[index + 1].end_us });
        }
        let count = may_mean(&texts, index, language);
        if count > 0 && index + count <= words.len() && isolated(words, index, index + count - 1) {
            ranges.push(Range { start_us: word.start_us, end_us: words[index + count - 1].end_us });
        }
        // "nous nous sommes" and "die, die die Bahn nehmen" say a word twice and mean it.
        if matches!(language, "cs" | "en")
            && !token.is_empty()
            && !word.text.ends_with(['.', '?', '!', ',', ';', ':'])
            && let Some(next) = words.get(index + 1)
        {
            let gap = next.start_us.saturating_sub(word.end_us);
            if normalized[index + 1] == token && (0..=250_000).contains(&gap) {
                ranges.push(Range { start_us: word.start_us, end_us: word.end_us });
            }
        }
    }
    ranges.retain(|r| r.start_us >= 0 && r.end_us > r.start_us);
    ranges.sort_unstable_by_key(|r| (r.start_us, r.end_us));
    let mut merged: Vec<Range> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start_us <= last.end_us => last.end_us = last.end_us.max(range.end_us),
            _ => merged.push(range),
        }
    }
    merged
}

/// Waveform peaks are 20 ms each (`nuzky_engine::audio::PEAKS_PER_SECOND`).
const PEAK_US: i64 = 20_000;
/// Voice shorter than this between two words is left alone: a click, a breath or a word recognition missed.
pub const HESITATION_US: i64 = 150_000;
/// This much of a gap next to each word belongs to the word: measured word edges are off by a frame or so.
const WORD_EDGE_US: i64 = 30_000;
/// Speech must be this much louder than the room, or voice cannot be told from it (music, a loud room).
const MIN_RANGE_DB: f32 = 20.0;

/// Voice in the gaps between words that recognition did not write, such as an "eee": for each of
/// `gaps`, source ranges between two words, the sound from the first to the last stretch of at least
/// HESITATION_US louder than halfway between the room and speech, or None. Room and speech are the
/// 10th and 90th percentile of `peaks`, the waveform peaks of the whole file from its start. A
/// stretch that runs into either word is that word's own sound, so quiet must part it from both.
pub fn hesitations(peaks: &[u8], gaps: &[Range]) -> Vec<Option<Range>> {
    let whole = |voiced: Vec<Range>| Some(Range { start_us: voiced.first()?.start_us, end_us: voiced.last()?.end_us });
    voiced(peaks, gaps).into_iter().map(whole).collect()
}

/// The stretches of `hesitations` in each of `gaps`, those with less than `quiet_us` between them as one.
pub(crate) fn voices(peaks: &[u8], gaps: &[Range], quiet_us: i64) -> Vec<Range> {
    let mut voices: Vec<Range> = Vec::new();
    for stretches in voiced(peaks, gaps) {
        let from = voices.len();
        for stretch in stretches {
            match voices[from..].last_mut() {
                Some(last) if stretch.start_us - last.end_us < quiet_us => last.end_us = stretch.end_us,
                _ => voices.push(stretch),
            }
        }
    }
    voices
}

fn voiced(peaks: &[u8], gaps: &[Range]) -> Vec<Vec<Range>> {
    let db = |peak: u8| 20.0 * (f32::from(peak).max(0.5) / 255.0).log10();
    let mut counts = [0usize; 256];
    for &p in peaks {
        counts[usize::from(p)] += 1;
    }
    let percentile = |share: usize| {
        let mut seen = 0;
        (0..=255u8).find(|&p| {
            seen += counts[usize::from(p)];
            seen * 100 >= peaks.len() * share
        })
    };
    let (Some(room), Some(speech)) = (percentile(10), percentile(90)) else { return vec![Vec::new(); gaps.len()] };
    if db(speech) - db(room) < MIN_RANGE_DB {
        return vec![Vec::new(); gaps.len()];
    }
    let gate = (db(room) + db(speech)) / 2.0;
    let loud = |block: i64| peaks.get(block as usize).is_some_and(|&p| db(p) > gate);
    gaps.iter()
        .map(|gap| {
            // Whole peaks inside the gap, past the word edges.
            let first = (gap.start_us + WORD_EDGE_US + PEAK_US - 1).div_euclid(PEAK_US);
            let end = (gap.end_us - WORD_EDGE_US).div_euclid(PEAK_US);
            let mut runs: Vec<(i64, i64)> = Vec::new();
            for block in (first..end).filter(|&b| loud(b)) {
                match runs.last_mut() {
                    // One quiet peak inside voice does not split it.
                    Some(run) if block <= run.1 + 1 => run.1 = block + 1,
                    _ => runs.push((block, block + 1)),
                }
            }
            runs.into_iter()
                .filter(|&(a, b)| a > first && b < end && (b - a) * PEAK_US >= HESITATION_US)
                .map(|(a, b)| Range { start_us: a * PEAK_US, end_us: b * PEAK_US })
                .collect()
        })
        .collect()
}

fn normalize(text: &str) -> String {
    text.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

fn isolated(words: &[Word], first: usize, last: usize) -> bool {
    let before = first == 0
        || words[first].start_us.saturating_sub(words[first - 1].end_us) >= 150_000
        || words[first - 1].text.ends_with(',');
    let after = last + 1 == words.len()
        || words[last + 1].start_us.saturating_sub(words[last].end_us) >= 150_000
        || words[last].text.ends_with(',');
    before && after
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(text: &str) -> Transcript {
        Transcript {
            language: "cs".into(),
            segments: vec![],
            heard: None,
            unwritten: Vec::new(),
            words: text
                .split_whitespace()
                .enumerate()
                .map(|(i, text)| Word {
                    start_us: i as i64 * 200_000,
                    end_us: i as i64 * 200_000 + 180_000,
                    text: text.into(),
                    probability: 1.0,
                })
                .collect(),
        }
    }

    #[test]
    fn conservative_cs_and_stutter_keep_last_copy() {
        let t = transcript("Ehm je je je to prostě jednoduché jakoby nic hmm");
        let ranges = filler_words(&t, "cs");
        assert_eq!(ranges.iter().map(|r| r.start_us).collect::<Vec<_>>(), vec![0, 200_000, 400_000, 1_800_000]);
        assert_eq!(
            filler_words(&transcript("To, prostě, funguje"), "cs"),
            vec![Range { start_us: 200_000, end_us: 380_000 }]
        );
        assert!(filler_words(&transcript("Je. Je to tak"), "cs").is_empty());
    }

    /// Peaks of a file whose room is at 2 and speech at 120, with voice loud at the 20 ms peaks `from..to`.
    fn peaks(voice: &[(usize, usize)]) -> Vec<u8> {
        let mut peaks = vec![2u8; 200];
        peaks[..30].fill(120);
        for &(from, to) in voice {
            peaks[from..to].fill(110);
        }
        peaks
    }

    fn gap(start_us: i64, end_us: i64) -> Range {
        Range { start_us, end_us }
    }

    #[test]
    fn a_hesitation_parted_from_both_words_by_quiet_is_found_whole() {
        // An "eee" at 1.0-1.3 s in a gap at 0.8-1.5 s.
        let found = hesitations(&peaks(&[(50, 65)]), &[gap(800_000, 1_500_000)]);
        assert_eq!(found, [Some(gap(1_000_000, 1_300_000))]);
        // One quiet peak inside it does not split it; two stretches in one gap are one hesitation.
        let found = hesitations(&peaks(&[(50, 57), (58, 65), (68, 76)]), &[gap(800_000, 1_700_000)]);
        assert_eq!(found, [Some(gap(1_000_000, 1_520_000))]);
    }

    #[test]
    fn sound_running_into_a_word_is_the_word() {
        // The previous word's tail goes on past its measured end into the gap.
        let (apart, pause) = (peaks(&[(50, 65), (68, 76), (140, 150)]), [gap(800_000, 3_500_000)]);
        let apart = voices(&apart, &pause, 1_000_000);
        assert_eq!(
            apart.iter().map(|v| (v.start_us, v.end_us)).collect::<Vec<_>>(),
            [(1_000_000, 1_520_000), (2_800_000, 3_000_000)],
            "the quiet between two sounds belongs to neither"
        );
        assert_eq!(hesitations(&peaks(&[(40, 60)]), &[gap(800_000, 1_500_000)]), [None]);
        // Its tail, quiet, then an "eee": only the "eee".
        let found = hesitations(&peaks(&[(40, 45), (50, 60)]), &[gap(800_000, 1_500_000)]);
        assert_eq!(found, [Some(gap(1_000_000, 1_200_000))]);
        // Voice up to the next word.
        assert_eq!(hesitations(&peaks(&[(60, 75)]), &[gap(800_000, 1_500_000)]), [None]);
    }
}
