//! How much of a pause a cut keeps, by what the pause does in the sentence: a search for words goes, a breath between
//! sentences stays a breath, and the moment after a question or before the point keeps its weight.

use nuzky_engine::{Project, speech::TimelineWord};

use crate::{
    cut_level::CutLevel,
    params::Pace,
    transcript::{AFTER_WORD_US, BEFORE_WORD_US, DEFAULT_CUT_LEVEL, DEFAULT_PAUSE_US, PauseCut},
};

/// A wide video longer than this is a talk or an interview people settle into, not a short.
const LONG_US: i64 = 180_000_000;
const LONG_PAUSE_US: i64 = 500_000;

/// How pauses are cut at `pace`, and the silence kept before and after a word beside a cut.
pub fn cut_at(pace: Pace) -> (PauseCut, [i64; 2]) {
    match pace {
        Pace::Fast => (PauseCut { min_cut_us: 100_000, rings_out: true, ..PauseCut::every(110_000) }, [40_000, 60_000]),
        Pace::Natural => (by_meaning(DEFAULT_PAUSE_US), [BEFORE_WORD_US, AFTER_WORD_US]),
        Pace::Calm => (by_meaning(700_000), [150_000, 250_000]),
    }
}

/// How an agent cuts at the step of the Transcript panel's slider the user chose: its pauses and margins, each pause
/// kept by what it does up to the middle step and all alike on the tighter ones.
pub fn cut_at_level(CutLevel { level, tightness, .. }: CutLevel) -> (PauseCut, [i64; 2]) {
    let pauses = match level {
        ..=DEFAULT_CUT_LEVEL => by_meaning(tightness.pause_us),
        _ => PauseCut { min_cut_us: 100_000, rings_out: true, ..PauseCut::every(tightness.pause_us) },
    };
    (pauses, tightness.margins())
}

/// Pauses kept by what they do, around `pause_us`.
pub fn by_meaning(pause_us: i64) -> PauseCut {
    PauseCut { by_meaning: true, rings_out: true, ..PauseCut::worth_a_cut(pause_us) }
}

/// The pause length when neither the user nor the creator's style says one; `reel` when it becomes a vertical or square
/// video, whatever shape it was filmed in.
pub fn default_us(project: &Project, reel: bool) -> i64 {
    let wide = project.canvas.width > project.canvas.height;
    if wide && !reel && project.duration_us() > LONG_US { LONG_PAUSE_US } else { DEFAULT_PAUSE_US }
}

/// A pause this long before a new sentence ends the one before, also without a full stop.
const SENTENCE_GAP_US: i64 = 600_000;
/// The point of a sentence is at most this many words long, after at least `LEAD_WORDS` that lead to it.
const POINT_WORDS: usize = 3;
const LEAD_WORDS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pause {
    /// Inside a clause: the speaker looks for words.
    Search,
    /// After a comma.
    Clause,
    /// Between two sentences.
    Sentence,
    /// After a question or a colon, or right before the last few words of a sentence: the viewer waits for what comes.
    Weight,
}

/// What the pause after word `a` does.
pub fn pause_after(words: &[TimelineWord], a: usize) -> Pause {
    let ending = |i: usize| words[i].text.trim_end().trim_end_matches(['"', '“', '”', '»', ')']).chars().last();
    let ends = |i: usize| {
        matches!(ending(i), Some('.' | '!' | '?' | '…'))
            || words.get(i + 1).is_none_or(|next| {
                next.asset_id != words[i].asset_id || next.start_us - words[i].end_us >= SENTENCE_GAP_US
            })
    };
    match ending(a) {
        Some('?' | ':') => return Pause::Weight,
        Some('.' | '!' | '…') => return Pause::Sentence,
        Some(',' | ';') => return Pause::Clause,
        _ => {}
    }
    let said = (0..a).rev().take_while(|&i| !ends(i)).take(LEAD_WORDS).count() + 1;
    let left = (a + 1..words.len()).take(POINT_WORDS + 1).position(ends).map(|k| k + 1);
    let finished = left.is_some_and(|k| matches!(ending(a + k), Some('.' | '!' | '?')));
    if said >= LEAD_WORDS && finished && left.is_some_and(|k| k <= POINT_WORDS) { Pause::Weight } else { Pause::Search }
}

/// What is kept of the pause after word `a`, when pauses in general are shortened to `pause_us`.
pub fn keep_us(words: &[TimelineWord], a: usize, pause_us: i64) -> i64 {
    match pause_after(words, a) {
        Pause::Search => pause_us * 7 / 10,
        Pause::Clause => pause_us,
        Pause::Sentence => pause_us * 14 / 10,
        Pause::Weight => pause_us * 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words 50 ms apart; "|" is a pause of 700 ms.
    fn kinds(text: &str) -> Vec<Pause> {
        let (mut words, mut t, mut pauses) = (Vec::<TimelineWord>::new(), 0, Vec::new());
        for text in text.split(' ') {
            if text == "|" {
                t += 650_000;
                pauses.push(words.len() - 1);
                continue;
            }
            words.push(TimelineWord {
                start_us: t,
                end_us: t + 250_000,
                text: text.into(),
                probability: 0.9,
                clip_id: "clip".into(),
                asset_id: "asset".into(),
                source_start_us: t,
            });
            t += 300_000;
        }
        pauses.into_iter().map(|a| pause_after(&words, a)).collect()
    }

    #[test]
    fn a_pause_is_read_from_its_place_in_the_sentence() {
        use Pause::*;
        for (text, expected) in [
            ("So the spotlight effect | is this idea in psychology | that we walk around.", vec![Search, Search]),
            ("Proč to vlastně děláme? | Protože nás to baví.", vec![Weight]),
            ("Potřebuješ jednu věc: | trpělivost.", vec![Weight]),
            ("Za celý rok jsem vydělal | nula korun. | A stejně pokračuju.", vec![Weight, Sentence]),
            ("Když to dotočím, | jdu domů.", vec![Clause]),
            ("Pak | jsem odešel.", vec![Search]),
        ] {
            assert_eq!(kinds(text), expected, "{text}");
        }
    }
}
