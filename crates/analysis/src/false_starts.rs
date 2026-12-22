//! Clauses broken off after a few words and begun again with the same word: "Because in reality, because of the
//! spotlight effect, they…", "protože to, protože jsem…". A list repeats its first word the same way ("because it's
//! fun, because it's easy"), so repeating is not enough: the words given up must also be ones no clause can be made
//! of, as they stop on a word that needs another after it or have no verb where one is due.

use nuzky_engine::speech::TimelineWord;

use crate::retakes::{sound, token};

/// What was given up is at most this many words, hesitation sounds left out, or this many when its opening is said
/// again word for word.
const GIVEN_UP_WORDS: usize = 6;
const OPENING_WORDS: usize = 12;
/// An opening said again has at least this many letters.
const OPENING_LETTERS: usize = 7;
/// Of those, at most this many are not said again.
const LOST_WORDS: usize = 3;
/// Without a comma or a dash, a silence this long shows where the speaker stopped.
const BREAK_US: i64 = 200_000;
/// The speaker starts again within this long.
const SPAN_US: i64 = 6_000_000;

/// Words that need another after them, which the word the speaker starts again with cannot be: "to the, to the shop".
const NEVER_LAST: &[&str] = &["the", "a", "an", "your", "our", "their"];
/// Words that end a clause as often as they open one ("Who are we, who are they?"), so nothing but the whole of it said
/// again gives it up, and alone only where a clause opens ("So do I, I love it" keeps both). "My" is Czech for "we".
const PRONOUNS: &[&str] = &["i", "we", "they", "you", "he", "she", "my", "ja", "ty", "vy", "on", "ona", "oni"];
/// So do these, told from "were", "well" and "ill" by their apostrophe.
const CONTRACTIONS: &[&str] = &[
    "im", "ive", "id", "ill", "youre", "youve", "youll", "were", "weve", "well", "theyre", "theyve", "theyll", "its",
    "thats", "theres",
];
/// Words that tie what follows to what was said, which so may start with the same word: "on the fritz or the station",
/// "the name of the company". Given up only when all of it is said again.
const LINKS: &[&str] = &[
    "and", "or", "but", "because", "if", "when", "that", "than", "of", "from", "into", "to", "in", "on", "for", "with",
    "at", "about", "a", "i", "ale", "nebo", "protoze", "ze", "aby", "kdyz", "jestli", "pokud", "nez", "v", "ve", "z",
    "s", "k", "ke", "do", "na", "pro", "pri", "od", "bez", "mezi", "pred", "nad", "pod", "pres", "o", "u", "po", "za",
];
/// Words a clause opens after.
const JOINS: &[&str] = &[
    "and", "or", "but", "because", "if", "when", "that", "a", "ale", "nebo", "protoze", "ze", "kdyz", "jestli", "aby",
];
/// Words a clause may end on, though more often it goes on: given up only when all of it is said again.
const SELDOM_LAST: &[&str] = &[
    "is", "are", "was", "be", "have", "has", "had", "does", "did", "can", "could", "will", "would", "should", "must",
    "this", "it", "you", "he", "she", "jsem", "jsi", "je", "jsme", "jste", "jsou", "byl", "byla", "bylo", "byli",
    "bych", "bys", "by", "bychom", "byste", "ja", "ty", "on", "ona", "my", "vy", "oni", "to", "ten", "ta", "se", "si",
    "mi", "me", "co", "jak", "kde",
];
/// Words that open a clause with a verb of its own.
const NEEDS_VERB: &[&str] = &["because", "although", "whether", "protoze", "jelikoz", "ackoli", "jestli", "aby", "ze"];
/// Besides these, only a preposition with its noun can stand in a clause that has not come to its verb yet.
const NO_VERB: &[&str] = &[
    "i",
    "you",
    "he",
    "she",
    "it",
    "we",
    "they",
    "this",
    "these",
    "those",
    "the",
    "a",
    "an",
    "my",
    "your",
    "our",
    "their",
    "actually",
    "basically",
    "really",
    "maybe",
    "also",
    "just",
    "always",
    "often",
    "ja",
    "ty",
    "on",
    "ona",
    "ono",
    "my",
    "vy",
    "oni",
    "to",
    "ten",
    "ta",
    "ti",
    "se",
    "si",
    "mi",
    "me",
    "mu",
    "vlastne",
    "proste",
    "jakoby",
    "treba",
    "taky",
    "tady",
    "ted",
    "potom",
    "vzdycky",
    "casto",
    "vetsinou",
];
const PREPOSITIONS: &[&str] = &[
    "in", "on", "at", "for", "with", "from", "after", "before", "during", "without", "v", "ve", "na", "do", "z", "ze",
    "s", "k", "ke", "o", "u", "po", "pro", "pri", "za", "od", "bez", "mezi", "pred", "nad", "pod", "pres", "kvuli",
    "diky",
];
const DETERMINERS: &[&str] =
    &["the", "a", "an", "my", "your", "our", "their", "this", "these", "those", "ten", "ta", "to", "tom", "te", "tech"];

/// A clause given up: the inclusive words `from..=to`, hesitation sounds before the new start included, and the first
/// word of the new start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FalseStart {
    pub from: usize,
    pub to: usize,
    /// Nothing is lost with it. Else the new start says something else, so a person or an agent decides.
    pub sure: bool,
}

/// The clauses of `words` given up, in order and apart from each other.
pub(crate) fn false_starts(words: &[TimelineWord]) -> Vec<FalseStart> {
    let said: Vec<(usize, String)> = words
        .iter()
        .enumerate()
        .filter(|(_, w)| !sound(w))
        .map(|(i, w)| (i, token(&w.text)))
        .filter(|(_, t)| !t.is_empty())
        .collect();
    let mut found: Vec<FalseStart> = Vec::new();
    for again in 1..said.len() {
        let free = found.last().map_or(0, |f| said.partition_point(|(i, _)| *i <= f.to));
        // The longest stretch given up wins: "and because in, and because of".
        let start = (free.max(again.saturating_sub(OPENING_WORDS))..again).find_map(|k| {
            let short = again - k <= GIVEN_UP_WORDS && given_up(words, &said, k, again);
            if short { Some((k, true)) } else { begun_again(words, &said, k, again).map(|sure| (k, sure)) }
        });
        if let Some((k, sure)) = start {
            found.push(FalseStart { from: said[k].0, to: said[again].0 - 1, sure });
        }
    }
    found
}

/// Whether the words from `start` run without a full stop into the same opening at `again`: all of them said again but
/// a last "is", or a new start that recognition wrote with a capital letter in the middle of a sentence ("…videos to
/// YouTube The whole reason…").
fn begun_again(words: &[TimelineWord], said: &[(usize, String)], start: usize, again: usize) -> Option<bool> {
    let word = |k: usize| &words[said[k].0];
    let (first, last, next) = (word(start), word(again - 1), word(again));
    if first.asset_id != next.asset_id || (start..again).any(|k| ends_sentence(word(k))) {
        return None;
    }
    let same = said[start..again].iter().zip(&said[again..]).take_while(|(a, b)| a.1 == b.1).count();
    let letters: usize = said[start..start + same].iter().map(|(_, t)| t.chars().count()).sum();
    let length = again - start;
    if same < 2 || letters < OPENING_LETTERS || again + same >= said.len() || ends_sentence(word(again + same - 1)) {
        return None;
    }
    let weak = |k: usize| {
        let t = said[k].1.as_str();
        PRONOUNS.contains(&t) || (never_last(words, &said[k]) || SELDOM_LAST.contains(&t)) && !LINKS.contains(&t)
    };
    if same >= 4 && (same == length || same + 1 == length && weak(again - 1)) {
        return Some(true);
    }
    let capital = |w: &TimelineWord| w.text.trim_start().starts_with(char::is_uppercase);
    // "I" and "I'm" are written so anywhere.
    let always = matches!(said[again].1.as_str(), "i" | "im" | "ive" | "id" | "ill");
    let opens = !always && capital(first) && capital(next) && weak(again);
    (opens && !last.text.trim_end().ends_with([',', ';', ':'])).then_some(false)
}

/// Whether the words from `start` were given up for the ones from `again` (places in `said`).
fn given_up(words: &[TimelineWord], said: &[(usize, String)], start: usize, again: usize) -> bool {
    let word = |k: usize| &words[said[k].0];
    let (first, last, next) = (word(start), word(again - 1), word(again));
    if first.asset_id != next.asset_id || next.start_us - first.start_us > SPAN_US || !stops(last, next) {
        return false;
    }
    // Given up in one go: a sentence end inside belongs to something said whole.
    if (start..again - 1).any(|k| ends_sentence(word(k))) || last.text.trim_end().ends_with('?') {
        return false;
    }
    let same = said[start..again].iter().zip(&said[again..]).take_while(|(a, b)| a.1 == b.1).count();
    let length = again - start;
    // The new start goes on past what it repeats, in one breath.
    let goes_on = said.get(again + same).is_some_and(|&(i, _)| {
        words[i].asset_id == next.asset_id && !stops(word(again + same - 1), &words[i]) && same > 0
    });
    if !goes_on || length - same > LOST_WORDS {
        return false;
    }
    let tokens: Vec<&str> = said[start..again].iter().map(|(_, t)| t.as_str()).collect();
    let end = tokens[length - 1];
    // The Czech "a" is a link, the English one an article, told apart by nothing but language.
    let (link, never) = (LINKS.contains(&end), never_last(words, &said[again - 1]));
    let pronoun = PRONOUNS.contains(&end);
    let opens = start == 0 || stops(word(start - 1), first) || JOINS.contains(&said[start - 1].1.as_str());
    if same == length {
        let unfinished = link || never || pronoun || SELDOM_LAST.contains(&end);
        return if length == 1 { never || (if pronoun { opens } else { link }) } else { unfinished };
    }
    if never && !link {
        return true;
    }
    opens && !pronoun && NEEDS_VERB.contains(&tokens[0]) && length >= 2 && verbless(&tokens[1..])
}

/// No word of a clause so far can be its verb: every one is a pronoun or an adverb, or a noun with its preposition.
fn verbless(tokens: &[&str]) -> bool {
    let mut k = 0;
    while k < tokens.len() {
        if PREPOSITIONS.contains(&tokens[k]) {
            k += 1;
            while k < tokens.len() && DETERMINERS.contains(&tokens[k]) {
                k += 1;
            }
            // Its noun, after a Czech adjective or without one.
            if k + 1 < tokens.len() && ["em", "ych", "ym", "eho"].iter().any(|e| tokens[k].ends_with(e)) {
                k += 1;
            }
            k += 1;
        } else if NO_VERB.contains(&tokens[k]) {
            k += 1;
        } else {
            return false;
        }
    }
    true
}

/// Whether no clause ends on the word `at`, which reads `said`.
fn never_last(words: &[TimelineWord], (at, said): &(usize, String)) -> bool {
    NEVER_LAST.contains(&said.as_str())
        || CONTRACTIONS.contains(&said.as_str()) && words[*at].text.contains(['\'', '’'])
}

fn ends_sentence(word: &TimelineWord) -> bool {
    word.text.trim_end().ends_with(['.', '!', '?', '…'])
}

/// The speaker stops between two words that follow each other: punctuation or a silence.
fn stops(word: &TimelineWord, next: &TimelineWord) -> bool {
    word.text.trim_end().ends_with([',', '.', '!', '?', '…', ';', ':', '-', '–', '—'])
        || next.start_us - word.end_us >= BREAK_US
}

#[cfg(test)]
mod tests {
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
        false_starts(&words).iter().filter(|f| f.sure).map(|f| given_up(f).join(" ")).collect()
    }

    #[test]
    fn a_clause_broken_off_and_begun_again_goes() {
        for (text, given_up) in [
            ("as empowered. Because in reality, | because of the spotlight effect, they aren't", "Because in reality,"),
            ("Nejde to, protože to, protože jsem to nezkusil.", "protože to,"),
            ("Protože v běžném životě, protože kvůli tomu efektu si nikdo nevšimne.", "Protože v běžném životě,"),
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

    #[test]
    fn a_new_start_that_says_something_else_is_only_for_review() {
        let words = said("The whole point of uploading to YouTube The whole reason why I decided to upload is fun.");
        assert_eq!(false_starts(&words), [FalseStart { from: 0, to: 6, sure: false }]);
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
            "Víme, kdo jsme byli my, kdo jsme dneska my všichni.",
            "The best camera for beginners | The best camera for professionals costs more.",
        ] {
            assert_eq!(cut(text), Vec::<String>::new(), "{text}");
        }
    }
}
