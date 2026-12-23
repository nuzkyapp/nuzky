//! When a voice says each word, from what its network looks at while it speaks and from the pauses in its sound. The
//! network turns to the next word as soon as one is said, so where there is a pause, only the sound tells how long.

/// How much the network looks at each word in every frame, and after them at the end of the text.
pub type Reading = Vec<Vec<f32>>;
/// The first sample of a word and the one after its last.
pub type Span = (usize, usize);

/// The network looks at a word this long before it is done being heard, in seconds, and ZONOS3 Mini in English longer:
/// with 0.1 half of its words started 73 ms or more too early (docs/research/2026-12-23-own-voice.md).
pub const AHEAD: f64 = 0.1;
pub const AHEAD_IN_ENGLISH: f64 = 0.18;
/// Loudness is measured this often, over twice that.
const HOP: f64 = 0.01;
/// Quieter than this share of the loud parts is a pause, when it lasts for so many measures.
const QUIET: f32 = 0.1;
const PAUSE: usize = 3;
/// How far from where the reading changes words a pause may start.
const NEAR: f64 = 0.06;
/// The least time a letter takes: a pause inside the end of a word is part of it, such as before the t of "první test".
const LETTER: f64 = 0.06;

/// Where each word starts and ends in `sound`, in samples. `frame` is the time of one frame of `reading`, in seconds, and
/// `letters` how many each word has; the network looks `ahead`.
pub fn spans(reading: &Reading, (frame, ahead): (f64, f64), letters: &[usize], sound: &[f32], rate: u32) -> Vec<Span> {
    let words = letters.len();
    if words == 0 || reading.is_empty() {
        return Vec::new();
    }
    let loud = loudness(sound, rate);
    let mut sorted = loud.clone();
    sorted.sort_unstable_by(f32::total_cmp);
    let limit = sorted.get(sorted.len() * 9 / 10).map_or(0.0, |loudest| loudest * QUIET);
    let quiet: Vec<bool> = loud.iter().map(|l| *l < limit).collect();
    let measure = |seconds: f64| ((seconds / HOP).max(0.0) as usize).min(quiet.len().saturating_sub(1));
    let heard = quiet.iter().position(|q| !q).unwrap_or(0);
    let silent = quiet.iter().rposition(|q| !q).map_or(quiet.len(), |last| last + 1);
    let ends: Vec<f64> =
        ends(reading, words).into_iter().map(|end| (end * frame + ahead).min(silent as f64 * HOP)).collect();
    let mut spans = vec![(heard, silent); words];
    for word in 0..words - 1 {
        let from = measure(ends[word] - NEAR).max(spans[word].0 + 2);
        let to = measure((ends[word + 1] - LETTER * letters[word + 1] as f64).max(ends[word] + NEAR));
        let near = measure(ends[word]);
        // The longest pause between the two words, the sooner the better.
        let mut best: Option<(isize, usize, usize)> = None;
        let mut at = from;
        while at <= to && at < quiet.len() {
            if !quiet[at] {
                at += 1;
                continue;
            }
            let start = quiet[..at].iter().rposition(|q| !q).map_or(0, |last| last + 1);
            let end = quiet[at..].iter().position(|q| !q).map_or(quiet.len(), |next| at + next);
            let worth = (end - start) as isize - start.saturating_sub(near) as isize;
            // The next word is said between the pause and where the reading leaves it.
            let fits = end as f64 * HOP + 0.5 * LETTER * letters[word + 1] as f64 <= ends[word + 1] + NEAR;
            if end - start >= PAUSE && fits && end < silent && best.is_none_or(|(most, ..)| worth > most) {
                best = Some((worth, start, end));
            }
            at = end;
        }
        let (end, start) = match best {
            Some((_, start, end)) => (start, end),
            // Said without a pause: where it is quietest.
            None => {
                let window = near.saturating_sub(6).max(from.min(near))..(near + 7).min(loud.len());
                let least = window.min_by(|a, b| loud[*a].total_cmp(&loud[*b])).unwrap_or(near);
                (least, least)
            }
        };
        let start = start.min(silent);
        spans[word].1 = end.max(spans[word].0);
        spans[word + 1].0 = start.max(spans[word].1);
    }
    let sample = |measure: usize| ((measure as f64 * HOP * f64::from(rate)) as usize).min(sound.len());
    spans.into_iter().map(|(start, end)| (sample(start), sample(end.max(start)))).collect()
}

/// Where in `span` of the sound the last quiet before what follows ends: a word may start as quietly as an s, so where the
/// network starts to look at it can be too late to cut before it.
pub fn quietest(sound: &[f32], span: std::ops::Range<usize>, rate: usize) -> usize {
    let measure = rate / 50;
    let end = span.end.min(sound.len());
    let start = span.start.min(end);
    let loud = |at: usize| sound[at..(at + measure).min(sound.len())].iter().map(|s| s.abs()).fold(0.0, f32::max);
    let places: Vec<(usize, f32)> = (start..end).step_by(measure / 2).map(|at| (at, loud(at))).collect();
    let least = places.iter().map(|(_, loud)| *loud).fold(f32::INFINITY, f32::min);
    places.iter().rfind(|(_, loud)| *loud <= least * 2.0 + 1e-3).map_or(end, |(at, _)| at + measure / 2)
}

/// How long a word may take for each of its letters at the most.
const SLOW_LETTER: f64 = 0.15;

/// How long the last word may take, which no pause follows: what comes later is the network going on in no language.
pub fn longest_last(letters: usize) -> f64 {
    0.6 + SLOW_LETTER * letters as f64
}

/// How many words the network ran past or got stuck at, so it may have left some out or said some twice.
pub fn lost(reading: &Reading, letters: &[usize], frame: f64) -> usize {
    /// A word of four letters or more is never this short, and none takes longer than this and so much for each of its
    /// letters, a pause after it included.
    const SHORT: f64 = 0.08;
    const LONG: f64 = 1.2;
    if reading.is_empty() || letters.is_empty() {
        return letters.len();
    }
    let ends = ends(reading, letters.len());
    let starts = std::iter::once(0.0).chain(ends.iter().copied());
    let times = ends.iter().zip(starts).map(|(end, start)| (end - start) * frame);
    let wrong = |&(i, (time, letters)): &(usize, (f64, &usize))| {
        let most = if i + 1 == ends.len() { longest_last(*letters) } else { LONG + SLOW_LETTER * *letters as f64 };
        (*letters > 3 && time < SHORT) || time > most
    };
    times.zip(letters).enumerate().filter(wrong).count()
}

/// The frame each word ends in, with the part of it: the likeliest way through the words one after another.
fn ends(reading: &Reading, words: usize) -> Vec<f64> {
    let score = |frame: &[f32], word: usize| (frame[word] + 1e-4).ln();
    let mut sums = vec![f32::NEG_INFINITY; words + 1];
    (sums[0], sums[1]) = (score(&reading[0], 0), score(&reading[0], 1));
    // Whether a frame came to a word from the one before it.
    let mut moved = vec![vec![false; words + 1]; reading.len()];
    for (frame, moved) in reading.iter().zip(&mut moved).skip(1) {
        for word in (0..=words).rev() {
            if word > 0 && sums[word - 1] > sums[word] {
                (sums[word], moved[word]) = (sums[word - 1], true);
            }
            sums[word] += score(frame, word);
        }
    }
    let mut word = if sums[words] > sums[words - 1] - 8.0 { words } else { words - 1 };
    let mut ends = vec![reading.len() as f64; words];
    let before = |frame: usize, word: usize| {
        let frame = &reading[frame];
        frame[..=word].iter().sum::<f32>() / (frame.iter().sum::<f32>() + 1e-9)
    };
    for frame in (1..reading.len()).rev() {
        if !moved[frame][word] {
            continue;
        }
        word -= 1;
        // Where within the frame before it, by how fast the reading moves on.
        let (was, is) = (before(frame - 1, word), before(frame, word));
        ends[word] =
            if was > 0.5 && is < 0.5 { (frame - 1) as f64 + f64::from((was - 0.5) / (was - is)) } else { frame as f64 };
    }
    // The network may start at the second word when the first is a letter, such as "A desk".
    ends[..word].fill(0.0);
    ends
}

fn loudness(sound: &[f32], rate: u32) -> Vec<f32> {
    let hop = (f64::from(rate) * HOP) as usize;
    let level = |at: usize| {
        let window = &sound[at.saturating_sub(hop)..(at + hop).min(sound.len())];
        (window.iter().map(|s| s * s).sum::<f32>() / window.len().max(1) as f32).sqrt()
    };
    (0..sound.len() / hop.max(1)).map(|i| level(i * hop)).collect()
}

/// `reading` of the pieces of a text, which lie in it at `pieces`, by the words at `words`: a piece of two words
/// counts for both by its letters, and one of none, such as a comma, for the word before it.
pub fn by_word(reading: &Reading, pieces: &[std::ops::Range<usize>], words: &[std::ops::Range<usize>]) -> Reading {
    let shares: Vec<Vec<(usize, f32)>> = pieces
        .iter()
        .map(|piece| {
            let common =
                |word: &std::ops::Range<usize>| piece.end.min(word.end).saturating_sub(piece.start.max(word.start));
            let own: Vec<(usize, f32)> = words
                .iter()
                .enumerate()
                .map(|(i, word)| (i, common(word) as f32))
                .filter(|(_, common)| *common > 0.0)
                .collect();
            let sum: f32 = own.iter().map(|(_, common)| common).sum();
            if own.is_empty() {
                let before = words.iter().rposition(|word| word.end <= piece.start).unwrap_or(0);
                return vec![(before, 1.0)];
            }
            own.into_iter().map(|(i, common)| (i, common / sum)).collect()
        })
        .collect();
    reading
        .iter()
        .map(|frame| {
            let mut words = vec![0.0; words.len() + 1];
            for (looks, shares) in frame.iter().zip(&shares) {
                shares.iter().for_each(|(word, share)| words[*word] += looks * share);
            }
            // What a network looks at after the text.
            *words.last_mut().unwrap_or(&mut 0.0) = frame.get(pieces.len()).copied().unwrap_or(0.0);
            words
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// Captions of "A desk stood" showed A to the end of the sentence and the other words not at all.
    #[test]
    fn a_first_word_of_one_letter_does_not_take_the_time_of_the_others() {
        let looks = |word: usize| (0..4).map(|i| if i == word { 0.9 } else { 0.03 }).collect::<Vec<f32>>();
        let reading = vec![vec![0.1, 0.3, 0.1, 0.0], looks(1), looks(1), looks(1), looks(2), looks(2), looks(2)];
        let sound: Vec<f32> = (0..7 * 1600).map(|i| (i as f32 * 0.2).sin()).collect();
        let spans = super::spans(&reading, (0.1, super::AHEAD), &[1, 4, 5], &sound, 16_000);
        assert!(spans[0].1 < 3_200 && spans[1].1 > spans[1].0 + 3_200 && spans[2].1 > spans[2].0 + 3_200, "{spans:?}");
    }
}
