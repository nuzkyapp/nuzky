//! Moments of a long recording that may work as videos of their own, found from its words and sound alone, without an
//! AI: whole sentences whose opening needs nothing said before it, that start where the topic turns, are said livelier
//! than the speaker around them and end where a thought does. It does not know what the words mean.
//!
//! Czech and English have lists of words that open a sentence well or badly. Any other language is judged by what needs
//! none: question marks, digits, capitals, pauses, which words come back and how it is said. The same words and sound
//! always give the same moments.

use std::collections::{HashMap, HashSet};

use nuzky_engine::speech::TimelineWord;

use crate::{
    emphasis::Energy,
    phrasing::{Language, closed, core},
    retakes::{Retakes, Review, STOPS_SHORT, TRAILS_OFF, retakes, token},
    sentence_case::finishes,
};

/// A pause this long ends a sentence where recognition wrote no full stops.
const SENTENCE_GAP_US: i64 = 600_000;
/// Recognition that writes full stops writes one at least this often.
const WORDS_PER_STOP: usize = 60;
const MIN_US: i64 = 15_000_000;
/// The lengths that hold attention and still have room for a whole thought.
const BEST_US: [i64; 2] = [22_000_000, 50_000_000];
/// About one moment per this much of the recording.
const RECORDING_PER_MOMENT_US: i64 = 180_000_000;
const MOST: usize = 12;
const FEWEST: usize = 3;
/// A moment that scores lower is not worth a look.
const MIN_SCORE: f32 = 0.45;
/// An opening that scores lower leans on what was said before it.
const MIN_OPENING: f32 = 0.3;
const MIN_ENDING: f32 = 0.35;
/// Silence around a moment this many times as long as the speech in it means something is shown, not said.
const MOST_SILENCE: f64 = 0.45;
/// Words compared on each side of a sentence to hear the topic turn.
const TOPIC_WORDS: usize = 90;
/// The speaker's usual pace and loudness are those within this time of a sentence.
const AROUND_US: i64 = 150_000_000;
/// Two sentences this long that say nearly the same are taken for attempts at one.
const MEANT_WORDS: usize = 6;
const BREATH_US: i64 = 450_000;
/// A reaction right after a sentence, such as laughter, applause or a reply nobody wrote down, is this long and at most this far below the voice.
const REACTION_US: i64 = 800_000;
const REACTION_BELOW_DB: f64 = 12.0;
/// And this far above the pauses of the recording, so music or noise under all of it is none.
const REACTION_ABOVE_PAUSES_DB: f64 = 9.0;

/// The words of a language that open or end a moment well or badly, as `core` writes them. Languages stay apart: the
/// Czech "i" and "a" continue a sentence, the English ones open it.
struct Lists {
    /// Words that continue what was said before.
    continues: &'static str,
    /// Words that point at something said before.
    points_back: &'static str,
    /// People and things a first sentence speaks of as known already, wherever in it they stand.
    known_already: &'static str,
    /// Openings that only clear the throat.
    throat: &'static str,
    viewer: &'static str,
    /// Phrases, parted by "|", whose "you" speaks to nobody.
    to_nobody: &'static str,
    /// Last words of a question that only asks for a nod: "It costs more, right?"
    nods: &'static str,
    /// Phrases no moment needs: greetings, thanks, requests to subscribe and what recognition makes up over silence.
    housekeeping: &'static str,
}

const ENGLISH: Lists = Lists {
    continues: "and but or because which then also nor yet though although whereas while therefore thus hence however \
                otherwise plus anyway anyways besides either neither like",
    points_back: "he she it they him them her his its their that this these those it's that's he's she's they're there's \
                  such both",
    known_already: "he she him her his they them their",
    throat: "so well okay ok right yeah yes no um uh now alright",
    viewer: "you your you're you've you'll yours yourself",
    to_nobody: "you know|you see|thank you",
    nods: "right okay ok yeah huh correct no",
    housekeeping: "welcome to|welcome back|good morning|good afternoon|good evening|hello everyone|hi everyone|\
                   thank you very much|thank you so much|thank you all|thanks for watching|thank you for coming|\
                   thanks for listening|thank you for having|see you next|next question|any questions|\
                   one more question|last question|subscribe|sponsored|sponsor|patreon|newsletter|subtitles by",
};

const CZECH: Lists = Lists {
    continues: "a ale nebo protože který která které kteří pak potom takže tudíž proto však jenže jenomže přitom navíc \
                taky také zároveň dále ani neboli čili což zatímco přestože ačkoli nicméně každopádně jinak i \
                respektive totiž aby že když",
    points_back: "on ona ono oni ony ho jeho jejich ji ní něj něm nich jim mu to ten ta ti ty toto tohle tento tahle \
                  tenhle tyhle tím tom toho tomu tam takový taková takové oba obě",
    known_already: "jeho jejich ho mu ji jí jim jemu němu něho něm nich nimi",
    throat: "no tak takže ano ne jo jasně dobře dobrý hm ehm prostě vlastně jako",
    viewer: "ty tě tobě ti tvůj tvoje vy vás vám vámi váš vaše vaši",
    to_nobody: "víte co|víš co|jak víte|jak vidíte",
    nods: "že jo ne viď viďte není",
    housekeeping: "dobrý den|dobré ráno|dobré odpoledne|dobrý večer|vítejte|vítám vás|ahoj všichni|\
                   děkuji za pozornost|děkuju za pozornost|díky za pozornost|děkuji vám|děkuju vám|moc děkuji|\
                   moc děkuju|děkuju moc|děkuji moc|moc díky|díky moc|na shledanou|nashledanou|odběr|odebírejte|\
                   sponzor|nějaké dotazy|nějaké otázky|nějaký dotaz|otázky prosím|máte někdo|další dotaz|\
                   titulky vytvořil",
};

/// Czech words ending like a verb said to the viewer ("víte", "představte") that are none.
const NOT_TO_VIEWER: &str = "kte minute";
/// Recognition this unsure of the words of a moment often wrote others than were said, unless it is no surer of the rest
/// of the recording, as in a language it knows less.
const MIN_SURE: f32 = 0.75;

/// What speaks for a moment, the strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Question,
    Viewer,
    Number,
    NewTopic,
    Lively,
    Reaction,
    Pause,
}

/// Inclusive word range of a moment and how likely it works on its own, 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub from: usize,
    pub to: usize,
    /// The last word of its first sentence.
    pub opens_to: usize,
    pub score: f32,
    pub reasons: Vec<Reason>,
}

/// The sound of each word and of the silence after it, as `speech_energy` measures them.
#[derive(Clone, Debug, Default)]
pub struct SpeechEnergy {
    pub words: Vec<Energy>,
    pub gaps: Vec<Energy>,
}

struct Sentence {
    from: usize,
    to: usize,
    opening: f32,
    asks: bool,
    number: bool,
    viewer: bool,
    /// How well a moment may end here.
    ending: f32,
    reaction: bool,
    /// Livelier than the speech around it, from -1 to 1.
    lively: f32,
    /// The mean probability of its words.
    sure: f32,
    /// How much the topic turns where it starts, 0 to 1.
    turn: f32,
    /// It may be in no moment: housekeeping or an attempt said again.
    out: bool,
}

/// The best moments of `words`, best first, none over `max_us` long with pauses shortened to `pause_us`, none sharing
/// words and none with an attempt that `found` would cut. `languages` are the recognised languages by file.
pub fn moments(
    words: &[TimelineWord],
    energy: &SpeechEnergy,
    languages: &HashMap<String, String>,
    found: &Retakes,
    (max_us, pause_us): (i64, i64),
) -> Vec<Moment> {
    let written = pick(words, energy, languages, found, (max_us, pause_us), true);
    // Sentences too long to fit, as where recognition stopped writing full stops, still have pauses in them.
    if written.is_empty() { pick(words, energy, languages, found, (max_us, pause_us), false) } else { written }
}

fn pick(
    words: &[TimelineWord],
    energy: &SpeechEnergy,
    languages: &HashMap<String, String>,
    found: &Retakes,
    (max_us, pause_us): (i64, i64),
    by_stops: bool,
) -> Vec<Moment> {
    if words.is_empty() {
        return Vec::new();
    }
    let language = spoken(words, languages);
    let stops = words.iter().filter(|w| stops(&w.text, language)).count();
    let by_stops = by_stops && stops * WORDS_PER_STOP >= words.len();
    let sentences = judge(words, energy, found, language, by_stops);
    // How long the words up to each one play once pauses are shortened, and how long the pauses were.
    let mut played = vec![0; words.len() + 1];
    let mut silent = vec![0; words.len() + 1];
    for i in 0..words.len() {
        let gap = words.get(i + 1).map_or(0, |next| (next.start_us - words[i].end_us).max(0));
        played[i + 1] = played[i] + (words[i].end_us - words[i].start_us).max(0) + gap.min(pause_us);
        silent[i + 1] = silent[i] + gap;
    }
    let usual = median(sentences.iter().map(|s| f64::from(s.sure)).collect()).unwrap_or(0.0) as f32;
    let least_sure = MIN_SURE.min(usual);
    let mut all = Vec::new();
    for (i, first) in sentences.iter().enumerate() {
        if first.out || first.opening < MIN_OPENING {
            continue;
        }
        let mut lively = 0.0;
        let mut turns = 0.0f32;
        let mut sure = 0.0;
        let mut scraps = 0;
        for (n, last) in sentences[i..].iter().enumerate() {
            let length = played[last.to + 1] - played[first.from];
            if last.out || length > max_us || words[last.to].asset_id != words[first.from].asset_id {
                break;
            }
            let weight = (words[last.to].end_us - words[last.from].start_us).max(1) as f32;
            lively += last.lively * weight;
            scraps += usize::from(last.to - last.from < 2);
            sure += last.sure * (last.to - last.from + 1) as f32;
            if n > 0 {
                turns = turns.max(last.turn);
            }
            let raw = (words[last.to].end_us - words[first.from].start_us).max(1);
            let silence = (silent[last.to] - silent[first.from]) as f64 / raw as f64;
            if length < MIN_US || last.ending < MIN_ENDING || silence > MOST_SILENCE {
                continue;
            }
            let sure = sure / (last.to - first.from + 1) as f32;
            if sure < least_sure {
                continue;
            }
            let lively = (lively / raw as f32).clamp(-1.0, 1.0);
            let next_turn = sentences.get(i + n + 1).map_or(1.0, |next| next.turn);
            let fits = fit(length, max_us);
            let score = 0.32 * first.opening
                + 0.15 * first.turn
                + 0.22 * last.ending
                + 0.08 * next_turn
                + 0.13 * (0.5 + 0.5 * lively)
                + 0.10 * fits
                - 0.10 * (turns - 0.5).max(0.0)
                // Talk in scraps is people cutting in on each other, or recognition that lost its way.
                - 0.25 * scraps as f32 / (n + 1) as f32
                - 0.4 * (0.85 - sure).max(0.0);
            let mut reasons = Vec::new();
            let mut say = |is: bool, reason| is.then(|| reasons.push(reason));
            say(first.asks, Reason::Question);
            say(first.viewer, Reason::Viewer);
            say(first.number, Reason::Number);
            say(first.turn >= 0.6, Reason::NewTopic);
            say(lively >= 0.25, Reason::Lively);
            say(last.reaction, Reason::Reaction);
            say(!last.reaction && gap_after(words, last.to) >= BREATH_US, Reason::Pause);
            all.push(Moment {
                from: first.from,
                to: last.to,
                opens_to: first.to,
                score: score.clamp(0.0, 1.0),
                reasons,
            });
        }
    }
    all.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.from.cmp(&b.from)).then(a.to.cmp(&b.to)));
    let length = words[words.len() - 1].end_us - words[0].start_us;
    let most = ((length / RECORDING_PER_MOMENT_US) as usize).clamp(FEWEST, MOST);
    let mut picked: Vec<Moment> = Vec::new();
    for moment in all {
        if picked.len() == most || moment.score < MIN_SCORE {
            break;
        }
        // Two people talking over each other share a moment of time without sharing a word.
        let before = |a: &Moment, b: &Moment| a.to < b.from && words[a.to].end_us <= words[b.from].start_us;
        if picked.iter().all(|other| before(&moment, other) || before(other, &moment))
            && says_once(&words[moment.from..=moment.to], languages)
        {
            picked.push(moment);
        }
    }
    picked
}

/// Whether no sentence of `words` is an attempt at another, also where only the meaning could tell for sure. Short ones,
/// "Get to the core. Get to the lowest level.", are mostly said again on purpose.
fn says_once(words: &[TimelineWord], languages: &HashMap<String, String>) -> bool {
    let found = retakes(words, languages);
    let long = |review: &Review| {
        ![TRAILS_OFF, STOPS_SHORT].contains(&review.reason.as_str())
            && review.sentences.iter().all(|said| said.to - said.from + 1 >= MEANT_WORDS)
    };
    found.groups.is_empty() && !found.review.iter().any(long)
}

/// The language whose lists of words fit all of `words`: the one recognised, else the one they look like. Slovak shares
/// enough of them with Czech.
fn spoken(words: &[TimelineWord], languages: &HashMap<String, String>) -> Language {
    let mut heard = words.iter().map(|w| languages.get(&w.asset_id).map(String::as_str));
    let first = heard.next().flatten();
    if first.is_none() || !heard.all(|l| l == first) {
        return Language::of(words.iter().map(|w| w.text.as_str()));
    }
    match first {
        Some("en") => Language::English,
        Some("cs" | "sk") => Language::Czech,
        _ => Language::Other,
    }
}

/// 1 for the best lengths, less towards the shortest and the longest.
fn fit(length: i64, max_us: i64) -> f32 {
    let [low, high] = BEST_US;
    let part = |of: i64, whole: i64| (of as f32 / whole.max(1) as f32).clamp(0.0, 1.0);
    if length < low {
        0.4 + 0.6 * part(length - MIN_US, low - MIN_US)
    } else if length > high {
        1.0 - 0.4 * part(length - high, max_us - high)
    } else {
        1.0
    }
}

fn gap_after(words: &[TimelineWord], i: usize) -> i64 {
    words.get(i + 1).map_or(i64::MAX, |next| next.start_us - words[i].end_us)
}

/// Whether `text` ends a sentence, in scripts with their own full stops too.
fn stops(text: &str, language: Language) -> bool {
    finishes(text, language) || closed(text).ends_with(['。', '！', '？', '।', '؟', '…'])
}

fn is_in(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|w| w == word)
}

fn level(energy: &[Energy]) -> Option<f64> {
    let (sum, samples) = energy.iter().fold((0.0, 0), |(s, n), e| (s + e.sum, n + e.samples));
    (samples > 0).then(|| 10.0 * (sum / samples as f64).max(1e-12).log10())
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len().saturating_sub(1) / 2).copied()
}

fn judge(
    words: &[TimelineWord],
    energy: &SpeechEnergy,
    found: &Retakes,
    language: Language,
    by_stops: bool,
) -> Vec<Sentence> {
    let mut spans = Vec::new();
    let mut from = 0;
    for i in 0..words.len() {
        let moves_on = words.get(i + 1).is_none_or(|next| next.asset_id != words[i].asset_id);
        let ends = if by_stops { stops(&words[i].text, language) } else { gap_after(words, i) >= SENTENCE_GAP_US };
        if moves_on || ends {
            spans.push((from, i));
            from = i + 1;
        }
    }
    let mut again = vec![false; words.len()];
    let given_up = found.unfinished.iter().map(|words| [words.from, words.to]);
    for [a, b] in found.groups.iter().flat_map(|group| group.delete.iter().copied()).chain(given_up) {
        again[a..=b].fill(true);
    }
    let turns = topic_turns(words, &spans, language);
    let lively = liveliness(words, &energy.words, &spans);
    let voice = level(&energy.words);
    let pauses = median(energy.gaps.iter().filter_map(|e| level(std::slice::from_ref(e))).collect());
    let reacts = |i: usize| {
        let Some(gap) = energy.gaps.get(i) else { return false };
        gap_after(words, i) >= REACTION_US
            && matches!((level(std::slice::from_ref(gap)), voice, pauses), (Some(gap), Some(voice), Some(pauses))
                if gap >= voice - REACTION_BELOW_DB && gap >= pauses + REACTION_ABOVE_PAUSES_DB)
    };
    let said: Vec<Vec<String>> =
        spans.iter().map(|&(a, b)| words[a..=b].iter().map(|w| core(&w.text)).collect()).collect();
    let starts_small = |s: usize| {
        let text = &words[spans[s].0].text;
        by_stops && text.chars().find(|c| c.is_alphanumeric()).is_some_and(char::is_lowercase)
    };
    let lists = match language {
        Language::English => Some(&ENGLISH),
        Language::Czech => Some(&CZECH),
        Language::Other => None,
    };
    let has = |of: fn(&Lists) -> &'static str, word: &str| lists.is_some_and(|l| is_in(of(l), word));
    let continues =
        |s: usize| starts_small(s) || said[s].iter().find(|w| !w.is_empty()).is_some_and(|w| has(|l| l.continues, w));
    spans
        .iter()
        .enumerate()
        .map(|(s, &(from, to))| {
            let heard: Vec<&str> = said[s].iter().map(String::as_str).filter(|w| !w.is_empty()).collect();
            let text = format!(" {} ", heard.join(" "));
            let says = |of: fn(&Lists) -> &'static str| {
                lists.is_some_and(|l| of(l).split('|').any(|p| text.contains(&format!(" {} ", p.trim()))))
            };
            let nods = heard.last().is_some_and(|w| has(|l| l.nods, w))
                && (from + 1..=to).any(|i| i + 2 >= to && words[i - 1].text.trim_end().ends_with(','));
            let asks = closed(&words[to].text).ends_with(['?', '？', '؟']) && !nods;
            let digits = |w: &str| w.contains(|c: char| c.is_numeric());
            let number = heard.iter().take(12).any(|w| digits(w) || language.is_number(w));
            let czech = |w: &str| {
                language == Language::Czech && w.chars().count() >= 4 && w.ends_with("te") && !is_in(NOT_TO_VIEWER, w)
            };
            let to_viewer = heard.iter().take(12).any(|w| has(|l| l.viewer, w) || czech(w));
            let viewer = to_viewer && !says(|l| l.to_nobody);
            let known = heard.iter().any(|w| has(|l| l.known_already, w));
            let points_back = |n: usize| heard.iter().take(n).any(|w| has(|l| l.points_back, w));
            let points_at_end = heard.last().is_some_and(|w| has(|l| l.points_back, w));
            let throat = heard.first().is_some_and(|w| has(|l| l.throat, w));
            let length = words[to].end_us - words[from].start_us;
            let after_question = s > 0 && closed(&words[spans[s - 1].1].text).ends_with(['?', '？', '؟']);

            let mut opening: f32 = 0.5;
            opening += if asks { 0.3 } else { 0.0 };
            opening += if number { 0.15 } else { 0.0 };
            opening += if viewer { 0.12 } else { 0.0 };
            opening += if s == 0 || gap_after(words, from - 1) >= BREATH_US { 0.05 } else { 0.0 };
            opening -= if points_back(1) {
                0.35
            } else if points_back(3) {
                0.2
            } else {
                0.0
            };
            opening -= if known { 0.2 } else { 0.0 };
            // "Would you change your mind on it?"
            opening -= if points_at_end { 0.2 } else { 0.0 };
            opening -= if throat { 0.15 } else { 0.0 };
            // An answer without its question.
            opening -= if after_question { 0.25 } else { 0.0 };
            opening -= if length < 1_200_000 || heard.len() < 3 { 0.3 } else { 0.0 };
            opening -= if length > 14_000_000 { 0.15 } else { 0.0 };

            // Whatever else speaks for it, a sentence that goes on from the one before opens nothing.
            if continues(s) {
                opening = 0.0;
            }

            let gap = gap_after(words, to);
            let reaction = reacts(to);
            let mut ending: f32 = 0.55;
            ending += if gap >= 1_000_000 {
                0.25
            } else if gap >= BREATH_US {
                0.15
            } else {
                0.0
            };
            ending += if reaction { 0.1 } else { 0.0 };
            ending -= if asks { 0.3 } else { 0.0 };
            ending -= if s + 1 < spans.len() && continues(s + 1) { 0.25 } else { 0.0 };
            ending -= if heard.len() < 3 { 0.1 } else { 0.0 };
            if by_stops && !stops(&words[to].text, language) || closed(&words[to].text).ends_with('…') {
                ending = 0.0;
            }

            Sentence {
                from,
                to,
                opening: opening.clamp(0.0, 1.0),
                asks,
                number,
                viewer,
                ending: ending.clamp(0.0, 1.0),
                reaction,
                lively: lively[s],
                sure: words[from..=to].iter().map(|w| w.probability).sum::<f32>() / (to - from + 1) as f32,
                turn: turns[s],
                out: says(|l| l.housekeeping) || again[from..=to].contains(&true),
            }
        })
        .collect()
}

/// How much livelier each sentence is than those around it: said faster, louder and with more swing between its words.
fn liveliness(words: &[TimelineWord], energy: &[Energy], spans: &[(usize, usize)]) -> Vec<f32> {
    struct Said {
        at: i64,
        pace: Option<f64>,
        level: Option<f64>,
        swing: Option<f64>,
    }
    let said: Vec<Said> = spans
        .iter()
        .map(|&(a, b)| {
            let time: i64 = words[a..=b].iter().map(|w| (w.end_us - w.start_us).max(0)).sum();
            let letters: usize = words[a..=b].iter().map(|w| core(&w.text).chars().count()).sum();
            let long = time >= 1_200_000;
            let sound = energy.get(a..=b).unwrap_or_default();
            let levels: Vec<f64> = sound.iter().filter_map(|e| level(std::slice::from_ref(e))).collect();
            let mean = levels.iter().sum::<f64>() / levels.len().max(1) as f64;
            let spread = (levels.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / levels.len().max(1) as f64).sqrt();
            Said {
                at: words[a].start_us,
                pace: long.then_some(letters as f64 / (time as f64 / 1e6)),
                level: long.then(|| level(sound)).flatten(),
                swing: (long && levels.len() >= 4).then_some(spread),
            }
        })
        .collect();
    let mut first = 0;
    let mut end = 0;
    said.iter()
        .map(|s| {
            while said[first].at < s.at - AROUND_US {
                first += 1;
            }
            while end < said.len() && said[end].at <= s.at + AROUND_US {
                end += 1;
            }
            let near = &said[first.min(end)..end];
            let above = |of: fn(&Said) -> Option<f64>| Some(of(s)? - median(near.iter().filter_map(of).collect())?);
            let pace = above(|s| s.pace).map_or(0.0, |d| (d / 3.0).clamp(-1.0, 1.0));
            let loud = above(|s| s.level).map_or(0.0, |d| (d / 3.0).clamp(-1.0, 1.0));
            let swing = above(|s| s.swing).map_or(0.0, |d| (d / 2.0).clamp(-1.0, 1.0));
            (0.4 * pace + 0.4 * loud + 0.2 * swing) as f32
        })
        .collect()
}

/// How much the words change where each sentence starts, 0 to 1 against the rest of the recording: the words of about
/// the last minute against those of the next, both with their endings left out, as Czech and others inflect them.
fn topic_turns(words: &[TimelineWord], spans: &[(usize, usize)], language: Language) -> Vec<f32> {
    let stem = |w: &TimelineWord| {
        let token = token(&w.text);
        let long = token.chars().count() >= 4 && !language.is_weak(&w.text);
        // Scripts written without spaces come as short pieces that each say something.
        let dense = token.chars().any(|c| ('\u{3040}'..='\u{9fff}').contains(&c));
        (long || dense).then(|| token.chars().take(5).collect::<String>())
    };
    let stems: Vec<Vec<String>> = spans.iter().map(|&(a, b)| words[a..=b].iter().filter_map(stem).collect()).collect();
    let mut held: HashMap<&str, usize> = HashMap::new();
    for sentence in &stems {
        for stem in sentence.iter().map(String::as_str).collect::<HashSet<_>>() {
            *held.entry(stem).or_default() += 1;
        }
    }
    let rare = |stem: &str| ((spans.len() + 1) as f64 / held[stem] as f64).ln();
    let gather = |of: &mut dyn Iterator<Item = &Vec<String>>| {
        let mut counted = 0;
        let mut bag: HashMap<String, f64> = HashMap::new();
        for sentence in of {
            for stem in sentence {
                *bag.entry(stem.clone()).or_default() += rare(stem);
            }
            counted += sentence.len();
            if counted * 2 >= TOPIC_WORDS {
                break;
            }
        }
        bag
    };
    let alike: Vec<f64> = (0..spans.len())
        .map(|s| {
            let before = gather(&mut stems[..s].iter().rev());
            let after = gather(&mut stems[s..].iter());
            let mut shared: Vec<f64> = before.iter().filter_map(|(k, a)| Some(a * after.get(k)?)).collect();
            // Added in one order whatever the maps hold them in, so the last bits stay the same.
            shared.sort_by(f64::total_cmp);
            let size = |bag: &HashMap<String, f64>| {
                let mut squares: Vec<f64> = bag.values().map(|v| v * v).collect();
                squares.sort_by(f64::total_cmp);
                squares.iter().sum::<f64>().sqrt()
            };
            let sizes = size(&before) * size(&after);
            if sizes > 0.0 { shared.iter().sum::<f64>() / sizes } else { 0.0 }
        })
        .collect();
    // A turn is a dip between two peaks.
    let peak = |towards: &mut dyn Iterator<Item = f64>, from: f64| {
        let mut top = from;
        for value in towards {
            if value < top {
                break;
            }
            top = value;
        }
        top
    };
    let depth: Vec<f64> = (0..alike.len())
        .map(|s| {
            let at = alike[s];
            let left = peak(&mut alike[..s].iter().rev().copied(), at);
            let right = peak(&mut alike[s + 1..].iter().copied(), at);
            left - at + right - at
        })
        .collect();
    let mean = depth.iter().sum::<f64>() / depth.len().max(1) as f64;
    let spread = (depth.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / depth.len().max(1) as f64).sqrt();
    depth
        .iter()
        .enumerate()
        .map(|(s, d)| {
            if s == 0 {
                return 1.0;
            }
            if spread < 1e-9 { 0.0 } else { (0.3 + (d - mean) / (3.0 * spread)).clamp(0.0, 1.0) as f32 }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words of `sentences`, 300 ms each, a second of silence after a sentence, as one file.
    fn say(sentences: &[&str]) -> Vec<TimelineWord> {
        let mut at = 0;
        let mut words = Vec::new();
        for sentence in sentences {
            for text in sentence.split_whitespace() {
                words.push(TimelineWord {
                    start_us: at,
                    end_us: at + 300_000,
                    text: text.into(),
                    probability: 0.9,
                    clip_id: "clip".into(),
                    asset_id: "talk".into(),
                    source_start_us: at,
                });
                at += 320_000;
            }
            at += 1_000_000;
        }
        words
    }

    /// A reel without an AI never opens halfway through a thought, stops halfway through a sentence or says a sentence
    /// twice, and a language without word rules gets reels too.
    #[test]
    fn moments_are_whole_sentences_that_need_nothing_before_them_and_say_nothing_twice() {
        let english = [
            "And that was the reason for all of it back in those days.",
            "Do you know why most people quit running after three weeks?",
            "They start far too fast and their knees hurt within days of the first run.",
            "A coach in Boston timed beginners for a year and found the slow ones stayed.",
            "Run so slowly that talking feels easy, and the habit holds.",
            "But nobody wants to hear it when the new shoes arrive.",
            "The kitchen needs a sharp knife before it needs anything else in it.",
            "The kitchen needs a sharp knife before it needs any other tool in it.",
            "Cheap steel cuts onions badly and slips on every tomato you buy.",
        ];
        let german = [
            "Wissen Sie, warum die meisten Menschen nach drei Wochen aufhören zu laufen?",
            "Sie beginnen viel zu schnell und dann schmerzen die Knie schon nach wenigen Tagen.",
            "Ein Trainer in Hamburg hat Anfänger ein Jahr lang gemessen und die Langsamen blieben dabei.",
            "Laufen Sie so langsam, dass Reden leicht fällt, dann hält die Gewohnheit lange an.",
        ];
        for (code, sentences) in [("en", &english[..]), ("de", &german[..])] {
            let words = say(sentences);
            let languages = HashMap::from([("talk".to_owned(), code.to_owned())]);
            let found = retakes(&words, &languages);
            let picked = moments(&words, &SpeechEnergy::default(), &languages, &found, (60_000_000, 300_000));
            assert!(!picked.is_empty(), "{code}");
            for moment in &picked {
                let text = |i: usize| words[i].text.as_str();
                assert!(moment.from == 0 || text(moment.from - 1).ends_with(['.', '?']), "{code} {moment:?}");
                assert!(text(moment.to).ends_with('.'), "{code} {moment:?}");
                assert!(!["And", "But", "They"].contains(&text(moment.from)), "{code} {moment:?}");
                let knives = (moment.from..=moment.to).filter(|&i| text(i) == "knife").count();
                assert!(knives < 2, "{code} {moment:?}");
            }
            assert_eq!(words[picked[0].from].text, if code == "en" { "Do" } else { "Wissen" });
        }
        // "I" and "A" continue a sentence in Czech and open one in English.
        let words = say(&[
            "I quit my job three years ago and opened a bakery.",
            "A neighbour lent me the first oven for nothing at all.",
            "I baked forty loaves a night and sold every single one before noon.",
            "A second shop followed within the year and paid for the van.",
            "I still wake up at three and would not trade it for an office.",
        ]);
        let languages = HashMap::from([("talk".to_owned(), "en".to_owned())]);
        let energy = SpeechEnergy::default();
        assert!(!moments(&words, &energy, &languages, &Retakes::default(), (60_000_000, 300_000)).is_empty());
        // A second speaker, in a file of their own, cuts into the last word of the first: the project takes no reels that
        // share time.
        let mut both = words.clone();
        let late = both[both.len() - 1].end_us - 150_000;
        both.extend(words.iter().cloned().map(|w| TimelineWord {
            start_us: w.start_us + late,
            end_us: w.end_us + late,
            asset_id: "second".into(),
            clip_id: "second".into(),
            ..w
        }));
        let mut picked = moments(&both, &energy, &languages, &Retakes::default(), (60_000_000, 300_000));
        picked.sort_by_key(|m| m.from);
        assert!(!picked.is_empty() && picked.windows(2).all(|m| both[m[0].to].end_us <= both[m[1].from].start_us));
    }
}
