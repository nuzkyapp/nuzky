//! Groups transcript words into short on-screen captions, the way reels show them.

use nuzky_engine::edit::{CaptionLayout, CaptionSegment};
use nuzky_engine::model::CaptionWord;
use serde::{Deserialize, Serialize};

use crate::Word;
use crate::phrasing::{Language, break_costs, ends_sentence};

/// How captions are cut: the limits are hard, and within them captions end where the sense does.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionGrouping {
    /// Most words on screen at once.
    pub max_words: usize,
    /// Most characters per caption, spaces included; a single longer word still gets its own caption.
    pub max_chars: usize,
    /// A pause at least this long between words starts a new caption.
    pub break_gap_us: i64,
    /// A caption stays this long after its last word when the next one is not close.
    pub hold_us: i64,
    /// The most lines a caption may wrap into in a style that sets none; None when its characters were chosen instead.
    pub max_lines: Option<u8>,
}

impl Default for CaptionGrouping {
    /// A short phrase read at a glance.
    fn default() -> Self {
        Self { max_words: 5, max_chars: 26, break_gap_us: 600_000, hold_us: 400_000, max_lines: None }
    }
}

impl CaptionGrouping {
    /// The limits given, else those of `layout`; characters left out follow the words given, up to 42, which one line
    /// of subtitles holds.
    pub fn of(max_words: Option<usize>, max_chars: Option<usize>, layout: &CaptionLayout) -> Self {
        let for_words = max_words.map(|words| words.saturating_mul(4).saturating_add(6).clamp(15, 42));
        Self {
            max_words: max_words.unwrap_or(layout.max_words),
            max_chars: max_chars.or(for_words).unwrap_or(layout.max_chars),
            max_lines: max_chars.is_none().then_some(layout.max_lines),
            ..Self::default()
        }
    }
}

/// What fits the screen: how wide each text draws, and the lines it may wrap into.
pub struct Wrap<'a> {
    /// The width of a text on one line, in the same pixels as `max_width`.
    pub width: &'a mut dyn FnMut(&str) -> f32,
    pub max_width: f32,
    pub max_lines: usize,
}

/// An empty screen shorter than this between two captions reads as a flicker.
const MIN_BLANK_US: i64 = 350_000;
/// A caption shorter than this cannot be read.
const READABLE_US: i64 = 700_000;

/// What each caption costs, so words go together unless a break between them is good.
const CAPTION: i64 = 60;
const LONE_WORD: i64 = 40;
/// Per 10 ms a caption stays short of `READABLE_US`.
const HURRY: i64 = 2;
/// Per character over four fifths of the limit.
const FULL: i64 = 4;

/// Captions in time order, each a phrase of `language` that ends where the sense does (`phrasing`). A caption comes on
/// with its first word and stays until the next one when they are close, so text does not flicker, otherwise shortly
/// after its last word, but not over a cut. `cuts` are the times the picture is cut at under the words. Each caption keeps its words and their times, for karaoke styles. `max_words` counts the words
/// shown, so a corrected word with spaces ("v pohodě.") counts as each of them.
pub fn group_words(
    words: &[Word],
    cuts: &[i64],
    grouping: CaptionGrouping,
    language: Language,
    frame_us: i64,
    wrap: Option<Wrap>,
) -> Vec<CaptionSegment> {
    let parts: Vec<Word> = words
        .iter()
        .filter(|w| !w.text.trim().is_empty())
        .flat_map(|w| parts(w, grouping.max_words.max(1), frame_us))
        .collect();
    let mut fit = Fit::of(&parts, wrap);
    let mut groups: Vec<Vec<&Word>> = Vec::new();
    for spoken in parts.chunk_by(|word, next| {
        !ends_sentence(&word.text) && next.start_us - word.end_us < grouping.break_gap_us
            || continues_number(word, next)
    }) {
        groups.extend(phrases(spoken, cuts, grouping, language, &fit));
        fit.widths.drain(..spoken.len().min(fit.widths.len()));
    }
    let starts: Vec<i64> = groups.iter().map(|g| g[0].start_us).collect();
    groups
        .iter()
        .enumerate()
        .map(|(i, group)| {
            let said = group[group.len() - 1].end_us;
            let end = match starts.get(i + 1) {
                Some(&next) if next - said < grouping.hold_us + MIN_BLANK_US => next,
                _ => cuts.iter().copied().filter(|&cut| cut >= said).fold(said + grouping.hold_us, i64::min),
            };
            let text = group.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
            let words = group
                .iter()
                .map(|w| CaptionWord {
                    text: w.text.trim().into(),
                    start_us: w.start_us,
                    end_us: w.end_us,
                    key: false,
                    marked: None,
                })
                .collect();
            CaptionSegment { start_us: group[0].start_us, end_us: end.max(group[0].start_us + 1), text, words }
        })
        .collect()
}

/// `Wrap` measured for the words of the captions, so no phrase tried is drawn.
struct Fit {
    widths: Vec<f32>,
    space: f32,
    max_width: f32,
    max_lines: usize,
}

impl Fit {
    fn of(words: &[Word], wrap: Option<Wrap>) -> Self {
        let Some(wrap) = wrap else {
            return Self { widths: Vec::new(), space: 0.0, max_width: 0.0, max_lines: usize::MAX };
        };
        let outline_and_box = 2.0 * (wrap.width)("n") - (wrap.width)("nn");
        let space = ((wrap.width)("n n") - (wrap.width)("nn")).max(0.0);
        let widths = words.iter().map(|w| (wrap.width)(w.text.trim()) - outline_and_box).collect();
        Self { widths, space, max_width: wrap.max_width - outline_and_box, max_lines: wrap.max_lines }
    }

    /// Whether the words from `start` to `end` wrap into no more lines than allowed.
    fn holds(&self, start: usize, end: usize) -> bool {
        let Some(widths) = self.widths.get(start..end) else { return true };
        let (mut lines, mut line) = (1, 0.0);
        for width in widths {
            let longer = if line > 0.0 { line + self.space + width } else { *width };
            if line > 0.0 && longer > self.max_width {
                lines += 1;
                line = *width;
            } else {
                line = longer;
            }
        }
        lines <= self.max_lines && (widths.len() < 2 || line <= self.max_width)
    }
}

/// The words of one sentence in the captions that together cost the least.
fn phrases<'a>(
    words: &'a [Word],
    cuts: &[i64],
    grouping: CaptionGrouping,
    language: Language,
    fit: &Fit,
) -> Vec<Vec<&'a Word>> {
    let words: Vec<&Word> = words.iter().collect();
    let breaks = break_costs(&words, cuts, language);
    let count = words.len();
    let mut best: Vec<(i64, usize)> = vec![(0, 0)];
    for end in 1..=count {
        let mut least = (i64::MAX, end - 1);
        let (mut shown, mut chars) = (0, 0);
        for start in (0..end).rev() {
            shown += words[start].text.split_whitespace().count();
            chars += words[start].text.trim().chars().count() + usize::from(start + 1 < end);
            let number = (start + 1..end).all(|i| continues_number(words[i - 1], words[i]));
            let over = shown > grouping.max_words.max(1) || chars > grouping.max_chars || !fit.holds(start, end);
            if !number && over {
                break;
            }
            if start > 0 && continues_number(words[start - 1], words[start]) {
                continue;
            }
            let until = words.get(end).map_or(words[end - 1].end_us + grouping.hold_us, |next| next.start_us);
            let hurry = (READABLE_US - (until - words[start].start_us)).max(0) / 10_000 * HURRY;
            let full = chars.saturating_sub(grouping.max_chars * 4 / 5) as i64 * FULL;
            let lone = if end - start == 1 && count > 1 { LONE_WORD } else { 0 };
            let after = if end < count { i64::from(breaks[end - 1]) } else { 0 };
            let cost = best[start].0.saturating_add(CAPTION + hurry + full + lone + after);
            if cost < least.0 {
                least = (cost, start);
            }
        }
        best.push(least);
    }
    let mut groups = Vec::new();
    let mut end = count;
    while end > 0 {
        let start = best[end].1;
        groups.push(words[start..end].to_vec());
        end = start;
    }
    groups.reverse();
    groups
}

/// A word showing more than `max_words` words, such as the correction "Vzal bys ji?", goes on screen
/// in parts of up to `max_words`, which share its time by their length. A word too short to give each
/// part a frame stays whole, since captions starting within a frame of each other merge into one.
fn parts(word: &Word, max_words: usize, frame_us: i64) -> Vec<Word> {
    let shown: Vec<&str> = word.text.split_whitespace().collect();
    if shown.len() <= max_words {
        return vec![word.clone()];
    }
    let texts: Vec<String> = shown.chunks(max_words).map(|chunk| chunk.join(" ")).collect();
    let total = texts.iter().map(|t| t.chars().count() as i64).sum::<i64>();
    let span = word.end_us - word.start_us;
    let mut said = 0;
    let mut parts = Vec::with_capacity(texts.len());
    for text in texts {
        let start_us = word.start_us + span * said / total;
        said += text.chars().count() as i64;
        let end_us = word.start_us + span * said / total;
        if end_us - start_us < frame_us {
            return vec![word.clone()];
        }
        parts.push(Word { start_us, end_us, text, probability: word.probability });
    }
    parts
}

fn continues_number(previous: &Word, next: &Word) -> bool {
    previous.text.trim_end().ends_with(|c: char| c.is_ascii_digit())
        && next.text.split_whitespace().all(|part| {
            let digits = part.trim_end_matches(|c: char| c.is_ascii_punctuation() || c == '…');
            digits.len() == 3 && digits.bytes().all(|c| c.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(start_ms: i64, end_ms: i64, text: &str) -> Word {
        Word { start_us: start_ms * 1000, end_us: end_ms * 1000, text: text.into(), probability: 1.0 }
    }

    /// `text` said at an ordinary pace, a word every 60 ms a letter, with a breath after a comma and a sentence.
    fn said(text: &str) -> Vec<Word> {
        let mut at = 0;
        text.split_whitespace()
            .map(|w| {
                let start = at;
                let end = start + 60 + 60 * w.chars().count() as i64;
                at = end
                    + if w.ends_with(',') {
                        150
                    } else if w.ends_with('.') {
                        400
                    } else {
                        20
                    };
                word(start, end, w)
            })
            .collect()
    }

    /// One frame at 30 fps.
    const FRAME_US: i64 = 33_334;
    const TWO: CaptionGrouping =
        CaptionGrouping { max_words: 2, max_chars: 15, break_gap_us: 600_000, hold_us: 400_000, max_lines: None };

    fn made(words: &[Word], grouping: CaptionGrouping) -> Vec<CaptionSegment> {
        let language = Language::of(words.iter().map(|w| w.text.as_str()));
        group_words(words, &[], grouping, language, FRAME_US, None)
    }

    fn texts(words: &[Word], grouping: CaptionGrouping) -> Vec<String> {
        made(words, grouping).into_iter().map(|c| c.text).collect()
    }

    #[test]
    fn english_captions_keep_words_of_one_sense_together() {
        let speech = "A few days ago I had zero subscribers and now I have three, like my best friend, my brother and \
                      my girlfriend. And I think they will probably stay my subscribers no matter what.";
        assert_eq!(
            texts(&said(speech), CaptionGrouping::default()),
            [
                "A few days ago",
                "I had zero subscribers",
                "and now I have three,",
                "like my best friend,",
                "my brother",
                "and my girlfriend.",
                "And I think",
                "they will probably",
                "stay my subscribers",
                "no matter what."
            ]
        );
    }

    #[test]
    fn czech_captions_keep_words_of_one_sense_together() {
        let speech = "Nejdřív potřebujete světlo z okna, protože bez světla to nikdy nebude vypadat dobře. V Praze \
                      jsem potkal Karla Nováka, který si koupil appku za 450 korun. Stáhlo si ji přes 13 000 lidí.";
        let captions = texts(&said(speech), CaptionGrouping::default());
        for whole in ["z okna,", "bez světla", "Karla Nováka,", "za 450 korun.", "13 000 lidí."] {
            assert!(captions.iter().any(|c| c.contains(whole)), "{whole}: {captions:?}");
        }
        for caption in &captions {
            let last = caption.rsplit(' ').next().unwrap();
            assert!(!["z", "bez", "V", "protože", "který", "za", "přes"].contains(&last), "{captions:?}");
            assert!(!["si", "jsem", "ji"].contains(&caption.split(' ').next().unwrap()), "{captions:?}");
        }
    }

    #[test]
    fn a_sentence_never_shares_a_caption_with_the_next_even_unmarked() {
        let words = said("to YouTube The whole reason why. Basically yes.");
        let captions = texts(&words, CaptionGrouping::default());
        assert_eq!(captions, ["to YouTube", "The whole reason why.", "Basically yes."]);
    }

    #[test]
    fn the_limits_given_are_never_passed() {
        let words = said("Dneska vám ukážu, jak si doma natočit video, které vypadá jako od profíka za 13 000 korun.");
        for (max_words, max_chars) in [(1, 15), (2, 15), (3, 18), (5, 26), (12, 42)] {
            for caption in texts(&words, CaptionGrouping { max_words, max_chars, ..TWO }) {
                let shown = caption.split(' ').count();
                assert!(shown == 1 || caption == "13 000" || shown <= max_words, "{max_words}: {caption}");
                assert!(shown == 1 || caption.chars().count() <= max_chars, "{max_chars}: {caption}");
            }
        }
        let of = |words, chars| {
            let wide = CaptionLayout { y: 0.3, scale: 1.0, max_words: 9, max_chars: 42, max_lines: 1 };
            let grouping = CaptionGrouping::of(words, chars, &wide);
            (grouping.max_words, grouping.max_chars)
        };
        assert_eq!(
            [of(None, None), of(Some(2), None), of(Some(3), Some(30)), of(None, Some(20))],
            [(9, 42), (2, 15), (3, 30), (9, 20)]
        );
    }

    #[test]
    fn captions_split_until_each_fits_its_lines() {
        let words = said("I had zero subscribers and now I have three, like my best friend.");
        let fitting = |max_lines| {
            let width = &mut |text: &str| 20.0 + 40.0 * text.chars().count() as f32;
            let wrap = Wrap { width, max_width: 620.0, max_lines };
            let grouping = CaptionGrouping::default();
            group_words(&words, &[], grouping, Language::English, FRAME_US, Some(wrap))
                .into_iter()
                .map(|c| c.text)
                .collect::<Vec<_>>()
        };
        let one = fitting(1);
        assert!(one.iter().all(|c| c.chars().count() <= 15), "{one:?}");
        assert_eq!(one.join(" "), words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        assert_eq!(fitting(2)[0], "I had zero subscribers");
    }

    #[test]
    fn a_range_of_numbers_stays_in_one_caption() {
        for (speech, whole) in [
            ("Podle mě tím ušetříte zhruba 10 až 15 procent všech nákladů.", "10 až 15 procent"),
            ("Celé to trvá většinou od 5 do 10 minut denně.", "5 do 10 minut"),
            ("It usually takes me something like 10 to 15 minutes every day.", "10 to 15 minutes"),
        ] {
            let captions = texts(&said(speech), CaptionGrouping::default());
            assert!(captions.iter().any(|c| c.contains(whole)), "{captions:?}");
        }
        let short = CaptionGrouping { max_words: 3, max_chars: 18, ..TWO };
        for (speech, unit) in [
            ("I came back two or three days later", "three days"),
            ("We got between 5 and 10 people a week", "10 people"),
        ] {
            let captions = texts(&said(speech), short);
            assert!(captions.iter().any(|c| c.contains(unit)), "{captions:?}");
        }
    }

    #[test]
    fn numbers_stay_whole_and_with_their_word() {
        let grouping = CaptionGrouping { max_words: 2, max_chars: 13, ..TWO };
        assert_eq!(texts(&said("mám 300 lidí"), grouping), ["mám", "300 lidí"]);
        assert_eq!(texts(&said("přišel iPhone 17 včera"), grouping), ["přišel", "iPhone 17", "včera"]);
        assert_eq!(texts(&said("2 000 000."), grouping), ["2 000 000."]);
        let combined = [word(0, 300, "2"), word(300, 900, "000 000.")];
        assert_eq!(texts(&combined, grouping), ["2 000 000."]);
    }

    #[test]
    fn a_caption_comes_on_with_its_word_and_the_screen_never_flickers() {
        let words =
            [word(0, 400, "Ahoj"), word(420, 800, "světe."), word(1400, 1800, "Jdeme."), word(4000, 4400, "Konec")];
        let captions = made(&words, CaptionGrouping::default());
        let times: Vec<_> = captions.iter().map(|c| (c.start_us / 1000, c.end_us / 1000)).collect();
        assert_eq!(times, [(0, 1400), (1400, 2200), (4000, 4800)]);
    }

    #[test]
    fn a_cut_is_a_place_to_end_a_caption_but_not_inside_a_phrase() {
        let words = said("ta appka vypadá fakt dobře v telefonu");
        let language = Language::Czech;
        let at = |i: usize| [words[i].start_us - 5_000];
        let cut = |i| {
            let grouping = CaptionGrouping::default();
            group_words(&words, &at(i), grouping, language, FRAME_US, None)
                .into_iter()
                .map(|c| c.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(cut(3)[0], "ta appka vypadá");
        assert!(cut(6).iter().any(|c| c.ends_with("v telefonu")), "{:?}", cut(6));
    }

    #[test]
    fn captions_keep_each_word_with_its_time_for_karaoke() {
        let words = [word(0, 400, " Ahoj"), word(420, 800, "světe. "), word(2000, 2400, "Konec")];
        let captions = made(&words, CaptionGrouping::default());
        let spoken: Vec<Vec<(&str, i64, i64)>> = captions
            .iter()
            .map(|c| c.words.iter().map(|w| (w.text.as_str(), w.start_us / 1000, w.end_us / 1000)).collect())
            .collect();
        assert_eq!(spoken, [vec![("Ahoj", 0, 400), ("světe.", 420, 800)], vec![("Konec", 2000, 2400)]]);
        for caption in &captions {
            assert_eq!(caption.text, caption.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
        }
    }

    #[test]
    fn a_correction_with_spaces_counts_every_word_it_shows() {
        let words = [word(0, 300, "fakt"), word(300, 900, "v pohodě"), word(900, 1200, "dneska")];
        assert_eq!(texts(&words, TWO), ["fakt", "v pohodě", "dneska"]);
    }

    #[test]
    fn a_correction_longer_than_a_caption_splits_over_consecutive_captions() {
        let words = [word(0, 900, "Vzal bys ji?"), word(1000, 1300, "Jo.")];
        let captions = made(&words, TWO);
        let texts: Vec<_> = captions.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, ["Vzal bys", "ji?", "Jo."]);
        for pair in captions.windows(2) {
            assert!(pair[0].start_us < pair[1].start_us && pair[0].end_us <= pair[1].start_us, "{captions:?}");
        }
        // Each part highlights over its share of the word, by length: 8 of 11 characters, then 3.
        assert_eq!((captions[0].words[0].start_us, captions[0].words[0].end_us), (0, 654_545));
        assert_eq!((captions[1].words[0].start_us, captions[1].words[0].end_us), (654_545, 900_000));
        let one = CaptionGrouping { max_words: 1, ..TWO };
        let texts: Vec<_> = made(&words, one).into_iter().map(|c| c.text).collect();
        assert_eq!(texts, ["Vzal", "bys", "ji?", "Jo."]);
    }

    #[test]
    fn a_correction_too_short_for_a_frame_per_part_stays_whole() {
        let captions = made(&[word(0, 50, "Vzal bys ji?")], TWO);
        assert_eq!(captions.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Vzal bys ji?"]);
    }

    #[test]
    fn a_long_word_still_gets_its_own_caption() {
        let words = [word(0, 900, "nejneobhospodařovávatelnějšími"), word(900, 1200, "lidmi")];
        assert_eq!(texts(&words, CaptionGrouping::default()), ["nejneobhospodařovávatelnějšími", "lidmi"]);
    }
}
