//! Tells a text no voice speaks, so it is not read as if it were English.

use whatlang::{Lang, detect};

/// Words English is full of and other languages do not have.
const ENGLISH: &str = "the and you that it he she they your with this not what can how his but would there their him from about when where why which just know its some these those has does been were i'm i'd i'll don't it's you're";
/// A text with fewer of them than one in this many words is not taken for English because of them, such as Czech with the
/// name of an English brand.
const ONE_IN: usize = 8;
/// How sure the detector has to be of a text without enough of these words, and of one with them.
const SURE: f64 = 0.3;
const CERTAIN: f64 = 0.8;
/// Enough to name the language of a text with accents or another script; without them it is often a relative of it.
const LIKELY: f64 = 0.1;
/// A text of a few words is not English either when one in this many has an accent; an English one has a name or two.
const ACCENTED_IN: usize = 3;
/// The detector is never sure of Czech without its accents, but a text this long without enough of them is not English.
const LONG: usize = 12;

/// The language of `text` when it is one no voice speaks, or "" when only that much is sure. A text too short to tell
/// is let through: with these numbers, of 3,000 Tatoeba sentences a language, 0.7 % of single English ones are taken
/// for another language, and 16 % of single Czech ones, 4 % of two together and none of four pass as English.
pub fn unspoken(text: &str) -> Option<&'static str> {
    let found = detect(text)?;
    if found.lang() == Lang::Eng {
        return None;
    }
    let sure = found.confidence() >= SURE;
    let accent = |word: &&str| word.contains(|c: char| c.is_alphabetic() && !c.is_ascii());
    let accented = text.split_whitespace().filter(accent).count();
    let named = found.confidence() >= if accented > 0 { LIKELY } else { CERTAIN };
    let text = text.to_lowercase().replace('’', "'");
    let known = |word: &&str| ENGLISH.split(' ').any(|known| known == word.strip_suffix("'d").unwrap_or(word));
    let english = text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(known).count();
    let words = text.split_whitespace().filter(|w| w.contains(char::is_alphabetic)).count();
    let english = english > 0 && english * ONE_IN >= words;
    let foreign = words >= ACCENTED_IN && accented * ACCENTED_IN >= words;
    let other = found.confidence() >= CERTAIN || (!english && (sure || words >= LONG || foreign));
    other.then(|| if named { found.lang().eng_name() } else { "" })
}

#[cfg(test)]
mod tests {
    use super::unspoken;

    /// Czech read by an English voice is gibberish, and English that is refused leaves the creator without a voice.
    #[test]
    fn only_texts_no_voice_speaks_are_refused() {
        for (text, language) in [
            ("Ahoj, dneska vám ukážu novou věc.", Some("Czech")),
            ("Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí z The North Face.", Some("Czech")),
            ("Tohle místo jsme hledali celý týden. Nakonec nám ho ukázal pan domácí.", Some("Czech")),
            ("Dnes jsme nasli uplne nove misto kousek od centra a hned jsme tam vzali celou rodinu na obed.", Some("")),
            ("Heute zeige ich euch einen Ort, den fast niemand kennt.", Some("German")),
            (super::super::SAMPLE, None),
            ("Subscribe now!", None),
            ("Welcome to Prague, Dvořák's hometown.", None),
            ("iPhone 17 Pro Max versus Samsung Galaxy S26 Ultra", None),
        ] {
            assert_eq!(unspoken(text), language, "{text}");
        }
    }
}
