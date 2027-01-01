//! Tells a text no voice speaks, so it is not read as if it were English.

use whatlang::{Lang, Script, detect};

/// Words English is full of and other languages do not have.
const ENGLISH: &str = "the and you that it he she they your with this not what can how his but would there their him from about when where why which just know its some these those has does been were i'm i'd i'll don't it's you're";
/// A text with fewer of them than one in this many words is not taken for English because of them, such as Czech with the
/// name of an English brand.
const ONE_IN: usize = 8;
/// Words Czech is full of and English does not have: first those only Czech has, then those its relatives have too.
const CZECH: &str = "jsem jsme jste jsi jsou není nebo dneska když proč tohle všichni taky ahoj dobrý";
const SLAVIC: &str = "že už jak na si je dnes tady máme mám tak";
/// Letters only Czech has.
const CZECH_LETTERS: [char; 3] = ['ě', 'ř', 'ů'];
/// A text without English words is not English when one in this many is one of those.
const SLAVIC_IN: usize = 4;
/// How sure the detector has to be of a text without enough of these words, and of one with them.
const SURE: f64 = 0.3;
const CERTAIN: f64 = 0.8;
/// Enough to name the language of a text with accents or another script; without them it is often a relative of it.
const LIKELY: f64 = 0.1;
/// A text of a few words is not English either when one in this many has an accent; an English one has a name or two.
const ACCENTED_IN: usize = 3;
/// The detector is never sure of Czech without its accents, but a text this long without enough of them is not English.
const LONG: usize = 12;
/// Names alone have fewer letters than this.
const LONGEST_NAMES: usize = 40;

/// The language of `text` when a voice that speaks `language` cannot read it, or "" when only that much is sure. Whoever
/// picked a Czech voice said that the text is Czech, so only one in other letters is refused. The other languages are
/// taken at their word too, but one of a voice on this computer has its own letters.
pub fn unspoken(text: &str, language: &str) -> Option<&'static str> {
    match language {
        "en" => not_english(text),
        "cs" | "de" | "es" | "fr" | "it" | "nl" | "pl" | "pt" | "ro" | "tr" => in_other_letters(text, Script::Latin),
        "ru" if !only_names(text) => in_other_letters(text, Script::Cyrillic),
        _ => None,
    }
}

/// Whether the Latin letters of a Russian text may be names: iPhone 17 Pro and its like are often most of a sentence, or
/// all of a short one.
fn only_names(text: &str) -> bool {
    let mut letters = text.chars().filter(|c| c.is_alphabetic());
    let latin = |c: char| c < '\u{250}';
    letters.clone().any(|c| ('Ѐ'..='ӿ').contains(&c)) || letters.clone().count() < LONGEST_NAMES && letters.all(latin)
}

fn in_other_letters(text: &str, own: Script) -> Option<&'static str> {
    let found = detect(text).filter(|found| found.script() != own)?;
    Some(if found.confidence() >= LIKELY { found.lang().eng_name() } else { "" })
}

/// A text too short to tell is let through: with these numbers, of 3,000 Tatoeba sentences a language, 0.4 % of single English ones are taken
/// for another language, and 12 % of single Czech ones, 3 % of two together and none of four pass as English.
fn not_english(text: &str) -> Option<&'static str> {
    if let Some(other) = in_other_letters(text, Script::Latin) {
        return Some(other);
    }
    let found = detect(text)?;
    let sure = found.confidence() >= SURE;
    let accent = |word: &&str| word.contains(|c: char| c.is_alphabetic() && !c.is_ascii());
    let accented = text.split_whitespace().filter(accent).count();
    let text = text.to_lowercase().replace('’', "'");
    let count = |list: &str| {
        let known = |word: &&str| list.split(' ').any(|known| known == word.strip_suffix("'d").unwrap_or(word));
        text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(known).count()
    };
    let (english, czech) = (count(ENGLISH), count(CZECH));
    let words = text.split_whitespace().filter(|w| w.contains(char::is_alphabetic)).count();
    let english = english > 0 && english * ONE_IN >= words;
    let slavic = !english && (czech + count(SLAVIC)) * SLAVIC_IN >= words;
    if found.lang() == Lang::Eng && !slavic {
        return None;
    }
    let foreign = words >= ACCENTED_IN && accented * ACCENTED_IN >= words;
    let other = slavic || found.confidence() >= CERTAIN || (!english && (sure || words >= LONG || foreign));
    let named = found.confidence() >= if accented > 0 && !slavic { LIKELY } else { CERTAIN };
    other.then(|| match found.lang() {
        _ if czech > 0 || text.contains(CZECH_LETTERS) => Lang::Ces.eng_name(),
        Lang::Eng => "",
        language => {
            if named {
                language.eng_name()
            } else {
                ""
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::unspoken;

    /// Czech read by an English voice is gibberish, and English that is refused leaves the creator without a voice.
    #[test]
    fn only_texts_a_voice_does_not_speak_are_refused() {
        for (text, language) in [
            ("Ahoj, dneska vám ukážu novou věc.", Some("Czech")),
            ("Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí z The North Face.", Some("Czech")),
            ("Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí.", Some("Czech")),
            (
                "Dnes jsme nasli uplne nove misto kousek od centra a hned jsme tam vzali celou rodinu na obed.",
                Some("Czech"),
            ),
            ("Dneska jdeme na oběd.", Some("Czech")),
            ("Dneska testujeme nový ChatGPT a Claude Code v praxi, je to fakt pecka.", Some("Czech")),
            ("Heute zeige ich euch einen Ort, den fast niemand kennt.", Some("German")),
            (super::super::voice("en-heart").unwrap().sample_text(), None),
            ("Subscribe now!", None),
            ("Pro tip: use filters.", None),
            ("Meet our co-founder.", None),
            ("Homemade ginger ale recipe.", None),
            ("Welcome to Prague, Dvořák's hometown.", None),
            ("iPhone 17 Pro Max versus Samsung Galaxy S26 Ultra", None),
        ] {
            assert_eq!(unspoken(text, "en"), language, "{text}");
        }
        for (text, language) in
            [("Subscribe now!", None), ("Dobrý den.", None), ("Сегодня мы идём на обед.", Some("Russian"))]
        {
            assert_eq!(unspoken(text, "cs"), language, "{text}");
        }
        for (text, language) in [
            ("Привет! Сегодня тестируем ChatGPT, Claude Code и GitHub Copilot.", None),
            ("iPhone 17 Pro Max", None),
            ("Heute zeige ich euch einen Ort, den fast niemand kennt.", Some("German")),
        ] {
            assert_eq!(unspoken(text, "ru"), language, "{text}");
        }
    }
}
