//! Clauses broken off after a few words and begun again with the same word: "Because in reality, because of the
//! spotlight effect, they…", "protože to, protože jsem…". Lists, questions and echoes repeat words the same way
//! ("because it's fun, because it's easy", "Who are we, who are they?"), so what is found here is only ever
//! listed for review, and only when the sentence would keep its sense without it: the words given up are said again and
//! the clause still opens where it did, or it stops on a word no clause ends on. In one case it holds words said once:
//! "because" with a preposition and its noun, which has no verb yet.

use nuzky_engine::speech::TimelineWord;

use crate::retakes::token;
use crate::thinking::Spoken;

/// What was given up is at most this many words, hesitation sounds left out.
const GIVEN_UP_WORDS: usize = 12;
/// An opening said again is a new start by itself with this many words; a shorter one breaks off on a word that goes on.
const OPENING_WORDS: usize = 4;
/// A new start that says something else shares at least two words of this many letters.
const OPENING_LETTERS: usize = 7;
/// Without a comma or a dash, a silence this long shows where the speaker stopped.
const BREAK_US: i64 = 200_000;
/// The speaker starts again within this long, unless a whole opening is said again.
const SPAN_US: i64 = 6_000_000;

/// Words that need another after them.
const ARTICLES: &[&str] = &["the", "an", "your", "our", "their"];
/// So do these, told from "were", "well" and "ill" by their apostrophe.
const CONTRACTIONS: &[&str] = &[
    "im", "ive", "id", "ill", "youre", "youve", "youll", "were", "weve", "well", "theyre", "theyve", "theyll", "its",
    "thats", "theres",
];
/// Words that tie what follows to what was said. They carry nothing alone.
const LINKS: &[&str] = &[
    "a", "and", "or", "but", "because", "if", "when", "that", "than", "of", "from", "into", "to", "in", "on", "for",
    "with", "at", "about", "ale", "nebo", "protoze", "ze", "aby", "kdyz", "jestli", "pokud", "nez", "v", "ve", "z",
    "s", "k", "ke", "do", "na", "pro", "pri", "od", "bez", "mezi", "pred", "nad", "pod", "pres", "o", "u", "po", "za",
    "i",
];
/// Those of them, and articles, that said twice in a row are a stutter whatever stands before them. "What I do, do it
/// well" and "So do I, I love it" are why the others are not.
const STUTTERS: &[&str] =
    &["the", "an", "and", "or", "but", "because", "if", "ale", "nebo", "protoze", "ze", "aby", "kdyz", "jestli"];
/// Words a clause may end on, though more often it goes on.
const SELDOM_LAST: &[&str] = &[
    "is", "are", "was", "be", "have", "has", "had", "does", "did", "can", "could", "will", "would", "should", "must",
    "this", "it", "i", "we", "they", "you", "he", "she", "jsem", "jsi", "je", "jsme", "jste", "jsou", "byl", "byla",
    "bylo", "byli", "bych", "bys", "by", "bychom", "byste", "ja", "ty", "on", "ona", "my", "vy", "oni", "to", "ten",
    "ta", "se", "si", "mi", "me", "co", "jak", "kde",
];
const COPULAS: &[&str] = &["is", "are", "was", "je", "jsou"];
/// A clause goes on after these as it would at the start of a sentence. After "if", "what" or "whatever" the same words
/// said twice are two clauses: "If you can, you can try it for free."
const JOINS: &[&str] = &["and", "but", "so", "a", "ale", "tak"];
/// These also end a list, which a cut would tear: "It's for my wife and I, and I love it."
const LISTS: &[&str] = &["and", "or", "a", "nebo", "i"];
/// Words that open a clause with a verb of its own, each with the prepositions of its language. A verb never follows a
/// preposition, while "protože na to nemám" and "protože on stojí" have one.
const NEEDS_VERB: &[(&[&str], &[&str])] = &[
    (&["because", "although"], &["in", "on", "at", "for", "with", "from", "after", "before", "during", "without"]),
    (
        &["protoze", "jelikoz", "ackoli"],
        &[
            "v", "ve", "na", "do", "z", "ze", "s", "k", "ke", "o", "u", "po", "pro", "pri", "za", "od", "bez", "mezi",
            "pred", "nad", "pod", "pres", "kvuli", "diky",
        ],
    ),
];
/// One of these alone after them is no clause either.
const NO_VERB: &[&str] = &[
    "it",
    "this",
    "my",
    "actually",
    "basically",
    "really",
    "maybe",
    "to",
    "ten",
    "ta",
    "ti",
    "se",
    "si",
    "mi",
    "mu",
    "vlastne",
    "proste",
    "treba",
];

/// A clause given up: the inclusive words `from..=to`, hesitation sounds before the new start included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FalseStart {
    pub from: usize,
    pub to: usize,
    /// The new start says the same words again. Else it says something else.
    pub said_again: bool,
}

/// Words that open a clause whatever stands before them.
const OPENERS: &[&str] =
    &["unless", "until", "although", "because", "if", "that", "že", "aby", "protože", "když", "jestli"];
const PRONOUNS: &[&str] = &["i", "we", "he", "she", "they", "ja", "my", "on", "ona", "oni"];
/// "I think" and the like after a comma go on with the clause before it.
const ASIDES: &[&str] = &["know", "mean", "think", "guess", "suppose", "believe", "say", "would", "should"];
/// Fewest words, and letters in them, that are no phrase said twice for effect.
const TWICE_WORDS: usize = 3;
const TWICE_LETTERS: usize = 8;

/// Words a cut takes without losing any, in order and apart from each other, inclusive: said once more right after, letter
/// for letter, where the speaker broke off ("I didn't I didn't notice", "It's just… It's just"), or a bare "And so we,"
/// before "and then we do". Said twice for effect, whole clauses on both sides, they stay.
pub(crate) fn said_twice(words: &[TimelineWord], languages: Spoken) -> Vec<[usize; 2]> {
    let said = spoken(words, languages);
    let same: Vec<String> = said.iter().map(|s| exact(&s.word.text)).collect();
    let mut found: Vec<[usize; 2]> = Vec::new();
    for again in 1..said.len() {
        let free = found.last().map_or(0, |f| said.partition_point(|s| s.at <= f[1]));
        let start = (free.max(again.saturating_sub(GIVEN_UP_WORDS))..again).find(|&k| {
            let n = again - k;
            let repeated = same[k..again].iter().eq(same[again..].iter().take(n));
            let goes_on = found.last().is_some_and(|f| k > 0 && f[1] >= said[k - 1].at);
            repeated && broke_off(&said, k, again, goes_on)
                || n > TWICE_WORDS - 1
                    && same[k..again - 1].iter().eq(same[again..].iter().take(n - 1))
                    && left_open(&said, k, again)
                || only_subject(&said, k, again)
        });
        if let Some(k) = start.filter(|&k| said[k].word.asset_id == said[again].word.asset_id) {
            found.push([said[k].at, said[again].at - 1]);
        }
    }
    found
}

fn exact(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

/// Whether the words from `start`, said again whole from `again`, are a slip and not said twice for effect. `third`: the
/// words before them are one already.
fn broke_off(said: &[Said], start: usize, again: usize, third: bool) -> bool {
    let (first, last, n) = (&said[start], &said[again - 1], again - start);
    if said[start..again - 1].iter().any(|s| s.ends_sentence() && !s.trails_off()) {
        return false;
    }
    if last.trails_off() {
        return true;
    }
    let Some(goes_on) = said.get(again + n) else { return false };
    if last.ends_sentence() || goes_on.word.asset_id != first.word.asset_id {
        return false;
    }
    let before = start.checked_sub(1).map(|k| &said[k]);
    let opens = third
        || OPENERS.contains(&exact(&first.word.text).as_str())
        || before.is_none_or(|b| {
            b.has_punctuation() || b.is_one_of(JOINS) || first.word.start_us - b.word.end_us >= BREAK_US
        });
    let letters: usize = said[start..again].iter().map(|s| s.token.chars().count()).sum();
    let long = n >= TWICE_WORDS && letters >= TWICE_LETTERS;
    let unfinished = last.needs_another() || last.is_one_of(SELDOM_LAST) || last.token.ends_with("nt");
    let echo = said[again + n - 1].has_punctuation();
    opens && !echo && if last.has_punctuation() { long } else { n >= 2 && (long || unfinished) }
}

/// "It's not an" before "it's not a", "I think he's" before "I think he knows": the words from `start` are said again but
/// for the last, which is an article or half a verb and asks for more.
fn left_open(said: &[Said], start: usize, again: usize) -> bool {
    let last = &said[again - 1];
    let half =
        ["'s", "'re", "'ve", "'ll", "'d", "'m"].iter().any(|end| last.word.text.replace('’', "'").ends_with(end));
    let before = start.checked_sub(1).map(|k| &said[k]);
    let runs_on = said[start..again + (again - start - 1)].iter().all(|s| !s.has_punctuation());
    runs_on && (last.is_one_of(ARTICLES) || half) && before.is_none_or(|b| b.has_punctuation() || b.is_one_of(JOINS))
}

/// "And so we," given up for "and then we do": a subject alone, which the new start says again.
fn only_subject(said: &[Said], start: usize, again: usize) -> bool {
    let bare = |from: usize| {
        let joins =
            said[from..].iter().take(3).take_while(|s| s.is_one_of(JOINS) || s.is_one_of(&["then", "pak"])).count();
        (joins, said.get(from + joins).filter(|s| s.is_one_of(PRONOUNS)).map(|s| s.token.as_str()))
    };
    let ((joins, subject), (again_joins, next)) = (bare(start), bare(again));
    // "But he, and he said so himself, was wrong" goes on with its first subject.
    let anew = said[again..again + again_joins].iter().any(|s| s.is_one_of(&["then", "pak"]));
    joins > 0
        && anew
        && start + joins + 1 == again
        && subject.is_some()
        && subject == next
        && start.checked_sub(1).is_none_or(|k| said[k].ends_sentence())
        && !said[again - 1].ends_sentence()
        && said[again - 1].stops_before(&said[again])
}

/// A sentence that stops on a word no clause ends on, where another begins: "We lived there for, I slept there five
/// nights." Inclusive words. The words given up may hold something said nowhere else, and "the one I'm looking for, I
/// told him" stops alike.
pub(crate) fn stopped_short(words: &[TimelineWord], languages: Spoken) -> Vec<[usize; 2]> {
    let said = spoken(words, languages);
    let mut found = Vec::new();
    let mut from = 0;
    for k in 0..said.len().saturating_sub(2) {
        let (last, next, then) = (&said[k], &said[k + 1], &said[k + 2]);
        let comma = last.word.text.trim_end().ends_with(',');
        let clause = next.is_one_of(PRONOUNS) && !then.is_one_of(ASIDES)
            || next.is_one_of(JOINS) && (then.is_one_of(PRONOUNS) || then.is_one_of(&["then", "pak"]));
        let open = last.needs_another()
            || last.is_one_of(LINKS) && !last.is_one_of(LISTS) && last.token != "that"
            || last.is_one_of(PRONOUNS) && said[from..k].iter().all(|s| s.is_one_of(JOINS));
        if comma && clause && open && k + 1 - from <= GIVEN_UP_WORDS && last.word.asset_id == next.word.asset_id {
            // "We went down and we lived there for, I slept…" gives up only what follows the "and".
            let clause = |&m: &usize| said[m].is_one_of(JOINS) && said[m + 1].is_one_of(PRONOUNS);
            let start = (from + 1..k.saturating_sub(1)).rev().find(clause).unwrap_or(from);
            found.push([said[start].at, last.at]);
        }
        if last.has_punctuation() || last.word.asset_id != next.word.asset_id {
            from = k + 1;
        }
    }
    found
}

fn spoken<'a>(words: &'a [TimelineWord], languages: Spoken) -> Vec<Said<'a>> {
    words
        .iter()
        .enumerate()
        .filter(|(_, w)| !languages.sound(w))
        .map(|(at, word)| Said { at, word, token: token(&word.text) })
        .filter(|s| !s.token.is_empty())
        .collect()
}

/// The clauses of `words` given up, in order and apart from each other.
pub(crate) fn false_starts(words: &[TimelineWord], languages: Spoken) -> Vec<FalseStart> {
    let said = spoken(words, languages);
    let mut found: Vec<FalseStart> = Vec::new();
    for again in 1..said.len() {
        let free = found.last().map_or(0, |f| said.partition_point(|s| s.at <= f.to));
        // The longest stretch given up wins: "and because in, and because of".
        let start = (free.max(again.saturating_sub(GIVEN_UP_WORDS))..again)
            .find_map(|k| given_up(&said, k, again).map(|said_again| (k, said_again)));
        if let Some((k, said_again)) = start {
            found.push(FalseStart { from: said[k].at, to: said[again].at - 1, said_again });
        }
    }
    found
}

/// A word that is not a hesitation sound, and its place among all of them.
struct Said<'a> {
    at: usize,
    word: &'a TimelineWord,
    token: String,
}

impl Said<'_> {
    fn is_one_of(&self, list: &[&str]) -> bool {
        list.contains(&self.token.as_str())
    }

    /// No clause ends on it.
    fn needs_another(&self) -> bool {
        self.is_one_of(ARTICLES) || self.is_one_of(CONTRACTIONS) && self.word.text.contains(['\'', '’'])
    }

    fn ends_sentence(&self) -> bool {
        nuzky_engine::writing::ends_sentence(&self.word.text)
    }

    fn trails_off(&self) -> bool {
        self.word.text.trim_end().ends_with('…') || self.word.text.trim_end().ends_with("..")
    }

    fn has_punctuation(&self) -> bool {
        self.ends_sentence() || self.word.text.trim_end().ends_with([',', ';', ':', '-', '–', '—'])
    }

    /// The speaker stops between it and the word after it.
    fn stops_before(&self, next: &Said) -> bool {
        self.has_punctuation() || next.word.start_us - self.word.end_us >= BREAK_US
    }
}

/// Whether the words from `start` were given up for the ones from `again`, and if so, whether those say them again.
fn given_up(said: &[Said], start: usize, again: usize) -> Option<bool> {
    let (first, last, next) = (&said[start], &said[again - 1], &said[again]);
    // Given up in one go: a sentence end inside belongs to something said whole.
    if first.word.asset_id != next.word.asset_id
        || said[start..again - 1].iter().any(Said::ends_sentence)
        || last.word.text.trim_end().ends_with('?')
    {
        return None;
    }
    let same = said[start..again].iter().zip(&said[again..]).take_while(|(a, b)| a.token == b.token).count();
    let goes_on = said.get(again + same).filter(|s| s.word.asset_id == next.word.asset_id)?;
    if same == 0 || said[again + same - 1].ends_sentence() {
        return None;
    }
    let lost = &said[start + same..again];
    let before = start.checked_sub(1).map(|k| &said[k]);
    let opens = match before {
        Some(before) if first.is_one_of(LISTS) => before.ends_sentence(),
        Some(before) => before.has_punctuation() || before.is_one_of(JOINS),
        None => true,
    };
    if opens && same >= OPENING_WORDS && !last.ends_sentence() {
        let only_is = lost.len() == 1 && last.is_one_of(COPULAS) && !last.has_punctuation();
        if lost.is_empty() || only_is {
            return Some(true);
        }
    }
    let short = last.stops_before(next)
        && !said[again + same - 1].stops_before(goes_on)
        && next.word.start_us - first.word.start_us <= SPAN_US;
    if short {
        let repeated = lost.is_empty()
            && match same {
                1 => last.is_one_of(STUTTERS),
                // Said whole: "I will. I will wait here." "…anything but that. But that was enough."
                _ if last.ends_sentence() && !last.trails_off() => false,
                _ => last.needs_another() || opens && (last.is_one_of(SELDOM_LAST) || last.is_one_of(LINKS)),
            };
        let unfinished = lost.split_last().is_some_and(|(end, before)| {
            end.needs_another() && before.iter().all(|s| s.is_one_of(LINKS) || s.token == "the" || s.token == "an")
        });
        if repeated || unfinished || opens && same == 1 && no_verb_yet(first, lost, goes_on) {
            return Some(true);
        }
    }
    // A new start recognition wrote with a capital letter in the middle of a sentence: "…videos to YouTube The whole
    // reason…". "I" and "I'm" are written so anywhere.
    let capital = |s: &Said| s.word.text.trim_start().starts_with(char::is_uppercase);
    let letters: usize = said[start..start + same].iter().map(|s| s.token.chars().count()).sum();
    let new_start = same >= 2
        && letters >= OPENING_LETTERS
        && !last.has_punctuation()
        && capital(first)
        && capital(next)
        && !matches!(next.token.as_str(), "i" | "im" | "ive" | "id" | "ill")
        && (next.needs_another() || next.is_one_of(SELDOM_LAST));
    new_start.then_some(false)
}

/// `first` asks for a verb and `lost`, all that was said after it, holds none, while the new start does not go on as an
/// item of a list would: "protože v Praze, protože na Moravě a protože…".
fn no_verb_yet(first: &Said, lost: &[Said], goes_on: &Said) -> bool {
    NEEDS_VERB.iter().filter(|(openers, _)| first.is_one_of(openers)).any(|(_, prepositions)| match lost {
        [only] => only.is_one_of(NO_VERB),
        [preposition, _] => preposition.is_one_of(prepositions) && !goes_on.is_one_of(prepositions),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Words 100 ms apart; "|" is a pause of 500 ms.
    fn said(text: &str) -> Vec<TimelineWord> {
        let (mut words, mut t) = (Vec::new(), 0);
        for text in text.split(' ') {
            if text == "|" {
                t += 400_000;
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
            t += 350_000;
        }
        words
    }

    fn cut(text: &str) -> Vec<String> {
        let words = said(text);
        let given_up = |f: &FalseStart| words[f.from..=f.to].iter().map(|w| w.text.as_str()).collect::<Vec<_>>();
        false_starts(&words, Spoken(&HashMap::new()))
            .iter()
            .filter(|f| f.said_again)
            .map(|f| given_up(f).join(" "))
            .collect()
    }

    #[test]
    fn a_clause_broken_off_and_begun_again_is_found() {
        for (text, given_up) in [
            ("as empowered. Because in reality, | because of the spotlight effect, they aren't", "Because in reality,"),
            ("Nejde to, protože to, protože jsem to nezkusil.", "protože to,"),
            ("Protože ve skutečnosti, protože si toho nikdo nevšimne, je to jedno.", "Protože ve skutečnosti,"),
            ("We walked to the, to the shop.", "to the,"),
            ("And I, uh, and I think it works.", "And I, uh,"),
            ("Když jsem, když jsem přišel domů, spal.", "Když jsem,"),
            ("It was | it was a good day.", "It was"),
            ("Říkal, že na, že na to nemá.", "že na,"),
            (
                "And the whole point of | uploading these videos is the whole point of uploading these videos to you.",
                "the whole point of uploading these videos is",
            ),
            ("I think we're, I think we're done here.", "I think we're,"),
        ] {
            assert_eq!(cut(text), [given_up], "{text}");
        }
    }

    /// Taken from real talk (docs/research/2026-12-28-retakes.md): what is cut is said again right after.
    #[test]
    fn words_said_twice_by_a_slip_go_and_those_said_twice_on_purpose_stay() {
        let cut = |text: &str| {
            let words = said(text);
            let texts =
                |[from, to]: [usize; 2]| words[from..=to].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            said_twice(&words, Spoken(&HashMap::new())).into_iter().map(texts).collect::<Vec<_>>()
        };
        for (text, gone) in [
            ("We fly jets. And so we, and then we do other things.", vec!["And so we,"]),
            ("Contact. I didn't I didn't I didn't notice it.", vec!["I didn't", "I didn't"]),
            ("I think he's I think he knows about it.", vec!["I think he's"]),
            ("So it's just... It's just they're crazy.", vec!["it's just..."]),
            ("Prohráli to, to už... To už nezachráníte.", vec!["to už..."]),
        ] {
            assert_eq!(cut(text), gone, "{text}");
        }
        for text in [
            "And so we, as a team, decided to go.",
            "But he, and he said this himself, was wrong.",
            "Dvacet pět a dvacet pět je padesát.",
            "Take the pictures, take the pictures.",
            "I know what I want to do, what I want to do is help.",
            "More and more and more people do it.",
            "If you can you can try it for free.",
            "KDE's window manager is going to have... Wayland support.",
            "We'll see. We'll see.",
        ] {
            assert_eq!(cut(text), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn a_list_an_echo_and_a_repeated_phrase_stay() {
        for text in [
            "I do it because it's fun, because it's easy and because I can.",
            "Because of money, because of fame, people do it.",
            "They're not wondering if you left. They're not wondering if you came.",
            "Dělám to, protože mě to baví, protože to umím a protože chci.",
            "Vím, že ano, že to půjde.",
            "Here it is, here it is.",
            "It's okay, it's okay to fail.",
            "Je to hodně, hodně dobré.",
            "If not now, if not here, then where?",
            "Do Prahy, do Brna a do Plzně.",
            "Log in, log out and log in again.",
            "No, no, no, that is wrong.",
            "V Praze, v Brně a v Plzni.",
            "Kde jsem, kde budu a kam jdu?",
            "I love this city and this city loves me.",
            "The more you know, the more you see.",
            "The best phone is The Best Phone by far.",
            "Notice how I'm going to change locations and | I'm going to just speak.",
            "today Notice how I'm going to change locations and I'm going to just speak in short segments.",
            "Maybe their radio is on the fritz or, the station has gone offline.",
            "That is the name of | the company I work for.",
            "I left because | I was tired of it.",
            "Já vím, že | já to zvládnu.",
            "Šel do obchodu a | do kina.",
            "You can do it now and you can do it now for free.",
            "It works well, it works fast and it is cheap.",
            "Be proud of who you were, who you are and who you will be.",
            "He was ill, he was tired and he went home.",
            "Who are we, who are they and what do they want?",
            "Where were they, where did they go after that?",
            "How are they, how are the kids doing today?",
            "Neither do we, neither do they want this.",
            "So do I, I love it.",
            "To jsme my, my jsme tady doma.",
            "Protože já, protože ty a protože všichni.",
            "Dělám to, protože v Praze, protože na Moravě a protože všude.",
            "It is up to you, it is up to them as well.",
            "He is as old as I, he is as old as they are.",
            "If it is all on, if it is all off, or if it is broken.",
            "To je na nás my, to je na nás vy ostatní.",
            "It is as it was, it is as it will be.",
            "This one is for Tom and you, you know that already.",
            "Přišel Petr a já, já jsem byl rád.",
            "Rozhodni to buď Petr nebo ty, ty to víš nejlíp.",
            "I bought cheese and the, I bought wine.",
            "What I do, do it well.",
            "I know that what you did, you did out of love for me.",
            "Yes, of course I will. I will wait here until he comes.",
            "He came without saying anything but that. But that was enough.",
            "When you log in, in the app you see it.",
            "Víme, kdo jsme byli my, kdo jsme dneska my všichni.",
            "Kupte si ji, protože to za to stojí, protože kvalita je úplně jinde.",
            "Točím to sám, protože mi na tom záleží, protože chci mít jistotu.",
            "Nedělám to, protože na to nemám, protože ten stativ stojí hodně.",
            "Říkám to, protože o to jde, protože jinak vás nikdo neuvidí.",
            "Mám ho rád, protože on stojí, protože se nebojí.",
            "Beru ho s sebou, protože s Petrem točím, protože to umí.",
            "I need two cameras, because I do weddings, because you can't repeat a wedding.",
            "If you can, you can try it for free.",
            "If it is, it is a problem with your camera.",
            "Film in daylight if you can, you can always add a lamp later.",
            "Whatever you do, you do it for yourself.",
            "I love what I do, what I do helps people.",
            "I know what I want to do, what I want to do is help.",
            "If you want to do this, you want to do this properly.",
            "It's for my wife and I, and I love it.",
            "The best camera for beginners | The best camera for professionals costs more.",
        ] {
            assert_eq!(cut(text), Vec::<String>::new(), "{text}");
            assert_eq!(said_twice(&said(text), Spoken(&HashMap::new())), Vec::<[usize; 2]>::new(), "{text}");
        }
    }
}
