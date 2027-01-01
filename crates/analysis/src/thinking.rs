//! What people say while they think of the next word, by language: sounds that mean nothing in it, which a cut takes, and
//! words that may mean something, which are only pointed at. A language has its own list, as a sound in one is a word in
//! another: "um" is "around" in German and "a" in Portuguese, "em" is "in" there, and "eh" opens "eh bien" in French.
//! Checked against the texts of FLEURS and the speech of VoxPopuli (docs/research/2027-01-02-word-timing.md).

use std::collections::HashMap;

use nuzky_engine::speech::TimelineWord;
use unicode_normalization::UnicodeNormalization;

struct Thinking {
    language: &'static str,
    sounds: &'static [&'static str],
    /// Words and pairs of words that fill a sentence when commas or pauses set them apart.
    may_mean: &'static [&'static str],
}

const THINKING: &[Thinking] = &[
    Thinking {
        language: "sk",
        sounds: &["ehm", "ehmm", "hm", "hmm", "hmmm", "ee", "eee", "eeee", "emm", "mmm", "éé", "ééé", "uhm", "erm"],
        may_mean: &["akože", "proste", "vlastne", "jakoby", "takže", "vieš", "viete", "povedzme"],
    },
    Thinking {
        language: "de",
        sounds: &["äh", "ähh", "ähm", "ähmm", "ähem", "öh", "öhm", "ehm", "hm", "hmm", "hmmm", "mmm", "uhm", "eee"],
        may_mean: &["also", "halt", "sozusagen", "quasi", "irgendwie", "naja", "na ja", "weißt du", "genau"],
    },
    Thinking {
        language: "pl",
        sounds: &["yy", "yyy", "yyyy", "ymm", "eee", "eeee", "ehm", "eem", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["znaczy", "no", "wiesz", "wiecie", "właśnie", "jakby", "po prostu", "powiedzmy", "tak jakby"],
    },
    Thinking {
        language: "es",
        sounds: &["eh", "ehh", "eeh", "eee", "ehm", "emm", "eem", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["este", "pues", "bueno", "o sea", "digamos", "en plan", "sabes", "vale", "entonces"],
    },
    Thinking {
        language: "fr",
        sounds: &["euh", "euhh", "euuh", "heu", "euhm", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["ben", "bah", "du coup", "en fait", "genre", "voilà", "quoi", "tu vois", "enfin", "disons"],
    },
    Thinking {
        language: "it",
        sounds: &["ehm", "ehmm", "eee", "mmm", "hm", "hmm", "hmmm", "uhm", "emm"],
        may_mean: &["cioè", "allora", "tipo", "praticamente", "insomma", "diciamo", "ecco", "beh", "niente"],
    },
    Thinking {
        language: "uk",
        sounds: &["ем", "емм", "ее", "еее", "гм", "гмм", "хм", "хмм", "ммм", "ехм", "умм"],
        may_mean: &["ну", "типу", "коротше", "значить", "так би мовити", "скажімо", "власне"],
    },
    Thinking {
        language: "pt",
        sounds: &[
            "hum", "hmm", "hmmm", "hm", "ahn", "ãhn", "ãh", "ããh", "hã", "ééé", "éééé", "eee", "ehm", "uhm", "mmm",
        ],
        may_mean: &["tipo", "né", "então", "assim", "bom", "quer dizer", "sabe", "olha", "digamos", "enfim", "pronto"],
    },
    Thinking {
        language: "nl",
        sounds: &[
            "eh", "ehh", "ehm", "ehmm", "uh", "uhh", "uhm", "uhmm", "euh", "euhm", "eeh", "hm", "hmm", "hmmm", "mmm",
        ],
        may_mean: &["zeg maar", "gewoon", "eigenlijk", "dus", "nou", "weet je", "als het ware", "kijk"],
    },
    Thinking {
        language: "ru",
        sounds: &["эм", "эмм", "ээ", "эээ", "ээээ", "ммм", "хм", "хмм", "гм", "гмм", "ааа"],
        may_mean: &[
            "ну",
            "типа",
            "как бы",
            "короче",
            "значит",
            "в общем",
            "в принципе",
            "так сказать",
            "это самое",
            "собственно",
            "скажем",
        ],
    },
    Thinking {
        language: "tr",
        sounds: &["ıı", "iı", "ııı", "iıı", "ıııı", "ıım", "ıımm", "ıhm", "eee", "hm", "hmm", "hmmm", "mmm", "ehm"],
        may_mean: &["yani", "şey", "işte", "hani", "aslında", "nasıl desem"],
    },
    Thinking {
        language: "sv",
        sounds: &["eh", "ehm", "öh", "öhm", "äh", "ähm", "ööö", "hm", "hmm", "hmmm", "mmm", "eee"],
        may_mean: &["liksom", "typ", "alltså", "asså", "du vet", "så att säga"],
    },
    Thinking {
        language: "no",
        sounds: &["eh", "ehm", "øh", "øhm", "øøø", "hm", "hmm", "hmmm", "mmm", "eee"],
        may_mean: &["liksom", "altså", "ikke sant", "på en måte", "holdt jeg på å si"],
    },
    Thinking {
        language: "fi",
        sounds: &["öö", "ööö", "öh", "öhm", "äää", "hm", "hmm", "hmmm", "mmm", "ehm", "eee"],
        may_mean: &["niinku", "tota", "tuota", "siis", "tavallaan", "tiedätkö"],
    },
    Thinking {
        language: "ro",
        sounds: &["ăă", "ăăă", "ăăăă", "ăm", "ăăm", "ăhm", "îîî", "hm", "hmm", "hmmm", "mmm", "ehm", "eee"],
        may_mean: &["deci", "adică", "gen", "practic", "știi", "știți", "să zicem", "păi"],
    },
    Thinking {
        language: "hr",
        sounds: &["eee", "eeee", "ehm", "əəə", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["ovaj", "znači", "znaš", "mislim", "dakle", "zapravo", "u principu", "ono"],
    },
    Thinking {
        language: "bs",
        sounds: &["eee", "eeee", "ehm", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["ovaj", "znači", "znaš", "mislim", "dakle", "zapravo", "u principu", "ono"],
    },
    Thinking {
        language: "sr",
        sounds: &["eee", "eeee", "ehm", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["ovaj", "znači", "znaš", "mislim", "dakle", "zapravo", "u principu", "ono"],
    },
    Thinking {
        language: "bg",
        sounds: &["ъъ", "ъъъ", "ъъъъ", "ъм", "ъмм", "еее", "хм", "хмм", "ммм"],
        may_mean: &["значи", "нали", "така да се каже", "всъщност", "просто", "тоест"],
    },
    Thinking {
        language: "el",
        sounds: &["εεε", "εεεε", "εμμ", "εμμμ", "χμμ", "μμμ"],
        may_mean: &["εμ", "λοιπόν", "δηλαδή", "ξέρεις", "ας πούμε", "βασικά", "τέλος πάντων", "ουσιαστικά"],
    },
    Thinking {
        language: "ca",
        sounds: &["ehm", "emm", "eee", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["doncs", "bé", "o sigui", "diguem", "vull dir", "saps", "bueno"],
    },
    Thinking {
        language: "gl",
        sounds: &["ehm", "emm", "eee", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["pois", "bueno", "ou sexa", "digamos", "sabes", "entón"],
    },
    Thinking {
        language: "id",
        sounds: &["ehm", "emm", "eee", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["eh", "anu", "gitu", "apa namanya", "maksudnya", "ya kan", "jadi"],
    },
    Thinking {
        language: "ms",
        sounds: &["ehm", "emm", "eee", "hm", "hmm", "hmmm", "mmm", "uhm"],
        may_mean: &["macam", "apa nama", "maksudnya", "kan", "jadi"],
    },
    Thinking {
        language: "ko",
        sounds: &["으음", "어음", "음음"],
        may_mean: &["음", "흠", "어", "그", "저", "뭐", "이제", "막", "약간"],
    },
    Thinking {
        language: "ar",
        sounds: &["ممم", "مممم", "اممم", "إمم", "إممم", "هممم", "آآآ"],
        may_mean: &["يعني", "طيب", "بصراحة", "مثلا", "امم", "همم"],
    },
];

fn of(language: &str) -> Option<&'static Thinking> {
    THINKING.iter().find(|thinking| thinking.language == language)
}

/// Hesitation sounds of Czech and English, without diacritics: also those of a file whose language is not known.
const CZECH_AND_ENGLISH: &[&str] =
    &["ehm", "hm", "hmm", "hmmm", "eh", "ee", "eee", "em", "mmm", "um", "umm", "uh", "uhm", "erm"];

/// A word as the lists above write it: in lower case, with its accents and without what stands around and inside it, as
/// in "Е-е,".
fn plain(text: &str) -> String {
    text.nfc().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

/// Whether `text`, a word of `language`, is a hesitation sound. Not a question or a call, as "¿eh?" and "¡Eh!", nor a
/// contraction that reads like one: "get 'em", nor a name such as "H&M".
pub(crate) fn is_sound(text: &str, language: Option<&str>) -> bool {
    let composed: String = text.nfc().collect();
    let letters = composed.trim_matches(|c: char| !c.is_alphanumeric());
    if letters.contains(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '\u{2011}' | '–' | '.' | '…')) {
        return false;
    }
    match language.filter(|language| !matches!(*language, "cs" | "en")) {
        None => CZECH_AND_ENGLISH.contains(&crate::retakes::token(text).as_str()) && !text.contains(['\'', '’']),
        Some(language) => {
            !text.contains(['?', '!', '¿', '¡', '\'', '’'])
                && of(language).is_some_and(|thinking| thinking.sounds.contains(&plain(text).as_str()))
        }
    }
}

/// How many words from `at` on are one that may only fill the sentence, 0 for none; where commas or pauses have to set it
/// apart is the caller's to check.
pub(crate) fn may_mean(texts: &[&str], at: usize, language: &str) -> usize {
    let Some(thinking) = of(language) else { return 0 };
    let says = |phrase: &str| {
        let words: Vec<&str> = phrase.split(' ').collect();
        let same = words.iter().enumerate().all(|(k, word)| texts.get(at + k).is_some_and(|text| plain(text) == *word));
        if same { words.len() } else { 0 }
    };
    thinking.may_mean.iter().map(|phrase| says(phrase)).max().unwrap_or(0)
}

/// The languages of the files the words of a timeline were recognised in, by the file's id.
#[derive(Clone, Copy)]
pub(crate) struct Spoken<'a>(pub &'a HashMap<String, String>);

impl Spoken<'_> {
    pub fn language(&self, word: &TimelineWord) -> Option<&str> {
        self.0.get(&word.asset_id).map(String::as_str)
    }

    pub fn sound(&self, word: &TimelineWord) -> bool {
        is_sound(&word.text, self.language(word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_in_one_language_is_a_word_in_another() {
        for (text, language) in [
            ("Ähm,", "de"),
            ("euh", "fr"),
            ("Yyy...", "pl"),
            ("Ehm,", "it"),
            ("Е-ее,", "uk"),
            ("Hum,", "pt"),
            ("э-э,", "ru"),
            ("Iıı,", "tr"),
        ] {
            assert!(is_sound(text, Some(language)), "{text} in {language}");
        }
        assert!(is_sound("um", Some("en")) && is_sound("ehm", None));
        for (text, language) in [
            ("Um", "de"),
            ("um", "pt"),
            ("em", "pt"),
            ("¿eh?", "es"),
            ("eh", "fr"),
            ("ah", "de"),
            ("H&M,", "sv"),
            ("음", "ko"),
        ] {
            assert!(!is_sound(text, Some(language)), "{text} in {language}");
        }
        assert!(!is_sound("H&M", Some("cs")) && !is_sound("H&M", None));
    }
}
