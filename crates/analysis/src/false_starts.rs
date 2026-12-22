//! Clauses broken off after a few words and begun again with the same word: "Because in reality, because of the
//! spotlight effect, they…", "protože to, protože jsem…". Lists, questions and echoes repeat words the same way
//! ("because it's fun, because it's easy", "Who are we, who are they?"), so what counts is what a cut would lose. One is
//! sure only when every word given up is said again but a last article, link or "is", and in one case more: a clause
//! that has no verb though its first word asks for one. Whatever else reads like a new start is for a person or an agent.

use nuzky_engine::speech::TimelineWord;

use crate::retakes::{sound, token};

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
const PRONOUNS: &[&str] = &["i", "we", "they", "you", "he", "she", "my", "ja", "ty", "vy", "on", "ona", "oni"];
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

/// A clause given up: the inclusive words `from..=to`, hesitation sounds before the new start included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FalseStart {
    pub from: usize,
    pub to: usize,
    /// Nothing is lost with it. Else the new start says something else, so a person or an agent decides.
    pub sure: bool,
}

/// The clauses of `words` given up, in order and apart from each other.
pub(crate) fn false_starts(words: &[TimelineWord]) -> Vec<FalseStart> {
    let said: Vec<Said> = words
        .iter()
        .enumerate()
        .filter(|(_, w)| !sound(w))
        .map(|(at, word)| Said { at, word, token: token(&word.text) })
        .filter(|s| !s.token.is_empty())
        .collect();
    let mut found: Vec<FalseStart> = Vec::new();
    for again in 1..said.len() {
        let free = found.last().map_or(0, |f| said.partition_point(|s| s.at <= f.to));
        // The longest stretch given up wins: "and because in, and because of".
        let start = (free.max(again.saturating_sub(GIVEN_UP_WORDS))..again)
            .find_map(|k| given_up(&said, k, again).map(|sure| (k, sure)));
        if let Some((k, sure)) = start {
            found.push(FalseStart { from: said[k].at, to: said[again].at - 1, sure });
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
        self.word.text.trim_end().ends_with(['.', '!', '?', '…'])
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

/// Whether the words from `start` were given up for the ones from `again`, and if so, whether nothing is lost with them.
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
    if same >= OPENING_WORDS && !last.ends_sentence() {
        let only_is = lost.len() == 1 && last.is_one_of(COPULAS) && !last.has_punctuation();
        if lost.is_empty() || only_is {
            return Some(true);
        }
    }
    let short = last.stops_before(next)
        && !said[again + same - 1].stops_before(goes_on)
        && next.word.start_us - first.word.start_us <= SPAN_US;
    if short {
        let opens = start == 0 || said[start - 1].stops_before(first) || said[start - 1].is_one_of(LINKS);
        let repeated = lost.is_empty()
            && match same {
                1 => last.is_one_of(STUTTERS),
                // Said whole: "I will. I will wait here." "…anything but that. But that was enough."
                _ if last.ends_sentence() && !last.trails_off() => false,
                // "What you did, you did out of love" keeps both.
                _ if last.is_one_of(SELDOM_LAST) => opens,
                _ => last.needs_another() || last.is_one_of(LINKS),
            };
        let unfinished = lost.split_last().is_some_and(|(end, before)| {
            end.needs_another() && before.iter().all(|s| s.is_one_of(LINKS) || s.token == "the" || s.token == "an")
        });
        if repeated || unfinished || opens && same == 1 && no_verb_yet(said, start, again) {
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

/// The clause from `start` opens with a word that asks for a verb and breaks off for the one from `again` before it has
/// any, and is no item of a list such as "protože v Praze, protože na Moravě a protože…".
fn no_verb_yet(said: &[Said], start: usize, again: usize) -> bool {
    let tokens = |range: &[Said]| -> Vec<String> { range.iter().map(|s| s.token.clone()).collect() };
    if !said[start].is_one_of(NEEDS_VERB)
        || again - start < 2
        || said[again - 1].is_one_of(PRONOUNS)
        || !verbless(&tokens(&said[start + 1..again]))
    {
        return false;
    }
    let goes_on = |next: &Said| next.is_one_of(&["and", "or", "a", "nebo", "i"]) || next.token == said[start].token;
    let end = (again + 1..said.len()).find(|&k| said[k - 1].stops_before(&said[k]) || goes_on(&said[k]));
    let end = end.unwrap_or(said.len());
    let listed = said[end - 1].ends_sentence() || said.get(end).is_none_or(goes_on);
    !(listed && verbless(&tokens(&said[again + 1..end])))
}

/// No word of a clause so far can be its verb: every one is a pronoun or an adverb, or a noun with its preposition.
fn verbless(tokens: &[String]) -> bool {
    let is = |k: usize, list: &[&str]| tokens.get(k).is_some_and(|t| list.contains(&t.as_str()));
    let mut k = 0;
    while k < tokens.len() {
        if is(k, PREPOSITIONS) {
            k += 1;
            while is(k, DETERMINERS) {
                k += 1;
            }
            // Its noun, after a Czech adjective or without one.
            if k + 1 < tokens.len() && ["em", "ych", "ym", "eho"].iter().any(|e| tokens[k].ends_with(e)) {
                k += 1;
            }
            k += 1;
        } else if is(k, NO_VERB) {
            k += 1;
        } else {
            return false;
        }
    }
    true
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
            "The best camera for beginners | The best camera for professionals costs more.",
        ] {
            assert_eq!(cut(text), Vec::<String>::new(), "{text}");
        }
    }
}
