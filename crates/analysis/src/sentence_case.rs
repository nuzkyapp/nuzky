//! Where a sentence starts on screen once a cut took its first words: "Because in reality, because of the spotlight"
//! cut to "because of the spotlight" still opens with a capital.

use crate::phrasing::{Language, closed};

/// Shortenings a full stop belongs to, so it ends no sentence.
const SHORTENED: &str = "mr mrs ms dr prof st vs etc approx jr sr inc ltd dept \
     např tzv atd apod aj tj resp popř příp př č čl str odst ing mgr bc mudr judr phdr rndr doc sv nám ul tel cca hod \
     min sek mil mld tis zvl vč pozn napr";

/// Whether `text` is the last word of a finished sentence, not a shortening or an ordinal with a full stop ("např.",
/// "Dr.", "p.m.", "3."), nor a sentence left open with an ellipsis.
pub fn finishes(text: &str, language: Language) -> bool {
    let text = closed(text);
    if text.ends_with(['!', '?']) {
        return true;
    }
    let Some(word) = text.strip_suffix('.') else { return false };
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    let letters = word.chars().count();
    if word.chars().all(|c| c.is_ascii_digit()) {
        return language == Language::English || letters > 2;
    }
    !word.ends_with('.')
        && !(word.contains('.') && !word.contains(|c: char| c.is_ascii_digit()))
        && (letters > 1 || word == "I")
        && !SHORTENED.split_whitespace().any(|short| short == word.to_lowercase())
}

/// `text` with a capital first letter; None when it has one, starts with a digit or is written its own way ("iPhone",
/// "npm.js"). `language` is the code of the speech, as Turkish has a capital of its own for "i".
pub fn capitalised(text: &str, language: Option<&str>) -> Option<String> {
    let at = text.find(char::is_alphanumeric)?;
    let first = text[at..].chars().next()?;
    let rest = &text[at + first.len_utf8()..];
    let word = rest.trim_end_matches(|c: char| !c.is_alphanumeric());
    let own_way = word.chars().any(|c| c.is_uppercase() || c.is_numeric() || matches!(c, '.' | '@' | '_' | '/'));
    // Georgian has capitals only for whole words in capitals.
    let georgian = ('\u{10d0}'..='\u{10ff}').contains(&first);
    if !first.is_lowercase() || own_way || georgian {
        return None;
    }
    let capital = match (first, language) {
        ('i', Some("tr" | "az")) => "İ".to_owned(),
        _ => first.to_uppercase().collect(),
    };
    Some(format!("{}{capital}{rest}", &text[..at]))
}
