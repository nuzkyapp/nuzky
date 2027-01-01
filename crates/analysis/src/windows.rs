//! Several regions of speech recognised from one pass of Whisper's encoder, which always works on 30 s however short
//! the speech is. The regions lie in one window with silence between them, and the decoder writes each on its own,
//! hearing the silence but not the speech of the others, so no word moves from one region into the next and a sentence
//! said twice is written twice. What the encoder makes of one region still depends a little on its neighbours, and the
//! decoder may loop or stop early. So each region is written more than once, with other parts of the silence heard, and
//! its text counts only when two of them agree and it leaves out no speech; a region without such a text is recognised
//! alone.

use anyhow::Result;

use crate::{
    Transcript, Word,
    speech::{Mapping, RATE, Recogniser, WINDOW, compact_audio, recognition_params, report_on, stop_on},
};

/// Samples of one encoder frame.
const FRAME: usize = RATE / 50;
/// Frames the encoder works on.
const FRAMES: usize = WINDOW / FRAME;
/// Silence between two regions of a window, in frames. With one second, and more so with half of one, more texts loop.
const BETWEEN: usize = 100;
/// The last region ends by this frame: the decoder tells the end of speech by the silence after it.
const LAST: usize = FRAMES - 100;
/// The part of its letters two texts of one region may differ in, as "Danielle" and "Daniel" do.
const ALIKE: f32 = 0.06;
/// The mean log-probability of its tokens a text needs.
const SURE: f32 = -0.7;

/// Which silence the decoder hears beside the region it writes, in the order they are tried.
#[derive(Clone, Copy, PartialEq)]
enum Heard {
    /// The silence right after the region and the one that ends the window.
    After,
    /// All of it.
    All,
    /// Only the silence around the region.
    Around,
}

/// One region of a window for `Recogniser::recognise`.
pub(crate) struct Region<'a> {
    /// The window's number: the audio of the one before is encoded already.
    pub window: usize,
    pub from: usize,
    pub len: usize,
    pub heard: &'a [bool],
}

/// How the decoder wrote a region once.
struct Text {
    said: Transcript,
    letters: Vec<char>,
    words: Vec<String>,
    sure: f32,
}

impl Text {
    fn new(said: Transcript, sure: f32) -> Self {
        let words = spelled(&said.words);
        Self { said, letters: words.concat().chars().collect(), words, sure }
    }

    fn like(&self, other: &[char]) -> bool {
        let longer = self.letters.len().max(other.len());
        !self.letters.is_empty() && !other.is_empty() && distance(&self.letters, other) as f32 <= ALIKE * longer as f32
    }

    /// Says three words in a row twice. The decoder may write a whole region again after its end, the same way whatever
    /// silence it hears; someone who did say it twice is heard right when recognised alone.
    fn repeats(&self) -> bool {
        let runs: Vec<&[String]> = self.words.windows(3).collect();
        (3..runs.len()).any(|i| runs[..i - 2].contains(&runs[i]))
    }

    /// The same text with a last word or two that `other` lacks.
    fn completes(&self, other: &Self) -> bool {
        (1..=2).contains(&self.words.len().saturating_sub(other.words.len())) && self.words.starts_with(&other.words)
    }
}

fn spelled(words: &[Word]) -> Vec<String> {
    let letters = |w: &Word| w.text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    words.iter().map(letters).filter(|word: &String| !word.is_empty()).collect()
}

/// Levenshtein distance: the fewest items to replace, add or leave out to turn `a` into `b`.
pub fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, a) in a.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, b) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(a != b));
            diagonal = above;
        }
    }
    row[b.len()]
}

/// `regions` in groups that fit one window each, in order.
fn groups(regions: &[(usize, usize)]) -> Vec<&[(usize, usize)]> {
    let mut groups = Vec::new();
    let (mut first, mut end) = (0, 0);
    for (i, &(start, stop)) in regions.iter().enumerate() {
        let len = (stop - start).div_ceil(FRAME);
        if i > first && end + BETWEEN + len > LAST {
            groups.push(&regions[first..i]);
            (first, end) = (i, 0);
        }
        end += len + if i > first { BETWEEN } else { 0 };
    }
    if first < regions.len() {
        groups.push(&regions[first..]);
    }
    groups
}

/// Recognises `regions` of `audio`, mono at 16 kHz, into `transcript`. `recognised` gets the transcript so far after
/// each region, and whether more follow.
#[allow(clippy::too_many_arguments)]
pub(crate) fn recognise_regions(
    recogniser: &mut Recogniser<'_>,
    audio: &[f32],
    regions: &[(usize, usize)],
    hint: &[i32],
    transcript: &mut Transcript,
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
    recognised: &mut dyn FnMut(&Transcript, bool),
) -> Result<()> {
    let total = regions.iter().map(|(start, end)| end - start).sum::<usize>().max(1) as f32;
    let (mut done, mut left) = (0, regions.len());
    let windows = recogniser.gains_by_windows();
    for group in groups(regions) {
        let texts = match group {
            [_] => vec![None],
            _ if !windows => vec![None; group.len()],
            _ => recognise_window(recogniser, audio, group, &transcript.language, hint, cancelled, &mut |heard| {
                progress((done + heard) as f32 / total)
            })?,
        };
        // Those of the window that came out are counted already.
        let mut at =
            done + group.iter().zip(&texts).filter(|(_, t)| t.is_some()).map(|(r, _)| r.1 - r.0).sum::<usize>();
        for (&region, text) in group.iter().zip(texts) {
            let said = match text {
                Some(said) => said,
                None => {
                    let len = region.1 - region.0;
                    let within = &mut |part: f32| progress((at as f32 + len as f32 * part) / total);
                    let said =
                        recognise_alone(recogniser, audio, region, &transcript.language, hint, cancelled, within)?;
                    at += len;
                    progress(at as f32 / total);
                    said
                }
            };
            transcript.language = said.language;
            transcript.words.extend(said.words);
            transcript.segments.extend(said.segments);
            left -= 1;
            recognised(transcript, left > 0);
        }
        done += group.iter().map(|(start, end)| end - start).sum::<usize>();
    }
    Ok(())
}

fn recognise_alone(
    recogniser: &mut Recogniser<'_>,
    audio: &[f32],
    region: (usize, usize),
    language: &str,
    hint: &[i32],
    cancelled: &dyn Fn() -> bool,
    within: &mut dyn FnMut(f32),
) -> Result<Transcript> {
    let (compact, mapping) = compact_audio(audio, &[region]);
    let threads = recogniser.threads();
    // A long region without a pause would otherwise report nothing until it is done.
    let mut percent = |percent: i32| within(percent.clamp(0, 100) as f32 / 100.0);
    let mut percent: &mut dyn FnMut(i32) = &mut percent;
    recogniser.recognise(&compact, cancelled, "Recognising speech region", None, || {
        let mut params = recognition_params(language, hint, threads);
        // SAFETY: `cancelled` and `percent` outlive `recognise`, which returns once no callback runs any more.
        unsafe {
            stop_on(&mut params, &cancelled);
            report_on(&mut params, &mut percent);
        }
        params
    })?;
    recogniser.said(&mapping, false, cancelled).map(|(said, ..)| said)
}

/// The regions of one window, each written twice or more; `None` for one whose texts do not agree. `heard` counts the
/// samples of those that do.
fn recognise_window(
    recogniser: &mut Recogniser<'_>,
    audio: &[f32],
    regions: &[(usize, usize)],
    language: &str,
    hint: &[i32],
    cancelled: &dyn Fn() -> bool,
    heard: &mut dyn FnMut(usize),
) -> Result<Vec<Option<Transcript>>> {
    let mut window = Vec::with_capacity(WINDOW);
    let mut mapping = Vec::new();
    for &(start, end) in regions {
        if !window.is_empty() {
            window.resize(window.len().next_multiple_of(FRAME) + BETWEEN * FRAME, 0.0);
        }
        mapping.push(Mapping { compact_start: window.len(), source_start: start, len: end - start });
        window.extend_from_slice(&audio[start..end]);
    }
    let places: Vec<(usize, usize)> =
        mapping.iter().map(|m| (m.compact_start / FRAME, (m.compact_start + m.len).div_ceil(FRAME))).collect();
    let number = recogniser.next_window();
    let threads = recogniser.threads();
    let mut write = |(from, end): (usize, usize), heard: &[bool], mapping: &[Mapping]| -> Result<Option<Text>> {
        let len = end - from;
        // Czech in noise takes up to 11 tokens a second; a text that needs more goes round in a loop.
        let most = 20 + 15 * len * FRAME / RATE;
        let region = Region { window: number, from, len, heard };
        recogniser.recognise(&window, cancelled, "Recognising speech region", Some(&region), || {
            let mut params = recognition_params(language, hint, threads);
            params.set_max_tokens(most as i32);
            // SAFETY: `cancelled` outlives `recognise`, which returns once no callback runs any more.
            unsafe { stop_on(&mut params, &cancelled) };
            params
        })?;
        let (said, tokens, sure) = recogniser.said(mapping, mapping.len() == 1, cancelled)?;
        let text = Text::new(said, sure);
        let one = mapping.len() == 1;
        let whole = !one || !recogniser.leaves_out(from * FRAME, mapping[0].compact_start + mapping[0].len);
        Ok(Some(text).filter(|text| tokens < most && sure >= SURE && whole && !(one && text.repeats())))
    };
    let mut together: Option<Option<Text>> = None;
    let mut came_out = 0;
    let mut texts = Vec::with_capacity(regions.len());
    for (k, &(from, end)) in places.iter().enumerate() {
        let mut written: Vec<Text> = Vec::new();
        let mut agreed = None;
        for silence in [Heard::After, Heard::All, Heard::Around] {
            let hears = hears(&places, k, silence);
            // As when recognised alone, where audio shorter than a second is padded to one.
            let whole = (from, end.max(from + 50));
            let Some(text) = write(whole, &hears, &mapping[k..=k])? else { continue };
            agreed = written.iter().position(|other| other.like(&text.letters));
            written.push(text);
            if agreed.is_some() {
                break;
            }
        }
        let mut agree: Vec<usize> = agreed.into_iter().chain(agreed.map(|_| written.len() - 1)).collect();
        if agree.is_empty() && !written.is_empty() {
            // The regions written as one text: words may change regions and repeated ones get lost, so it only confirms.
            let together = match &together {
                Some(text) => text,
                None => together.insert(write((0, places[places.len() - 1].1), &[], &mapping)?),
            };
            let (start, stop) = regions[k];
            let us = |sample: usize| (sample * 1_000_000 / RATE) as i64;
            let inside = |w: &&Word| (us(start)..us(stop)).contains(&((w.start_us + w.end_us) / 2));
            let words: Vec<Word> =
                together.iter().flat_map(|text| text.said.words.iter().filter(inside).cloned()).collect();
            let letters: Vec<char> = spelled(&words).concat().chars().collect();
            agree = (0..written.len()).filter(|&i| written[i].like(&letters)).collect();
        }
        let best = agree.into_iter().max_by(|&a, &b| written[a].sure.total_cmp(&written[b].sure));
        let best = best.map(|best| (0..written.len()).find(|&i| written[i].completes(&written[best])).unwrap_or(best));
        if best.is_some() {
            came_out += regions[k].1 - regions[k].0;
            heard(came_out);
        }
        texts.push(best.map(|best| written.swap_remove(best).said));
    }
    Ok(texts)
}

/// Which frames the decoder hears while it writes region `k` of a window; it hears all after the last of them.
fn hears(places: &[(usize, usize)], k: usize, silence: Heard) -> Vec<bool> {
    let (from, end) = places[k];
    let spoken = places[places.len() - 1].1;
    let frames = if silence == Heard::Around { FRAMES } else { spoken };
    let near = from.saturating_sub(BETWEEN)..end + BETWEEN;
    (0..frames)
        .map(|frame| match places.iter().position(|&(from, end)| (from..end).contains(&frame)) {
            Some(region) => region == k,
            None => match silence {
                Heard::After => frame >= from && near.contains(&frame),
                Heard::All => true,
                Heard::Around => near.contains(&frame),
            },
        })
        .collect()
}
