//! Written text as a voice reads it: pieces it says in one breath, their words, and the phonemes of each word from
//! eSpeak NG's rules, in the order the voice models take them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow};
use espeak_ng::translate::Translator;

/// A piece of the text said at once, and whether a new paragraph starts after it.
#[derive(Debug, PartialEq)]
pub struct Piece<'a> {
    pub text: &'a str,
    pub ends_paragraph: bool,
}

/// What a voice says one after another: the phonemes of a word, a pause mark such as a comma, or the space between
/// words.
#[derive(Debug, PartialEq)]
pub struct Sound {
    pub phonemes: String,
    /// Which word of the piece it belongs to; none for marks and spaces.
    pub word: Option<usize>,
}

/// How much of a text a voice says at once, in characters.
#[derive(Clone, Copy)]
pub struct Breath {
    /// Shorter sentences are read together with the next one of their paragraph: the voices say a few at once best.
    pub fill: usize,
    /// But not past this. Longer sentences are read in parts, broken where they pause.
    pub longest: usize,
}

/// Joins the letters of one phoneme, such as the affricate in "church", which the voices tell from two.
const TIE: char = '^';
const MARKS: [char; 6] = ['.', ',', '!', '?', ';', ':'];

fn is_mark(c: char) -> bool {
    MARKS.contains(&c) || c == '…'
}

/// Czech abbreviations a name or a number follows, so the dot after them ends no sentence.
const CZECH_SHORT: &str = "dr ing mgr bc prof doc judr mudr phdr např tj tzv mj ul nám č čp str sv tel max min cca resp popř příp vč hl obr kap čl odst r s o a";

/// The same in English, where a name follows, and those only a number does.
const ENGLISH_SHORT: &str = "mr mrs ms dr prof st mt ft gen sen rep gov lt col sgt capt rev hon vs";
const ENGLISH_BEFORE_NUMBER: &str = "no nos vol fig p pp ch sec art approx est";

/// The same in the other languages the natural voices speak; single letters are initials or parts of such as "z. B.".
const OTHER_SHORT: [(&str, &str); 10] = [
    ("de", "dr prof hr hrn fr dipl ing mag st nr abs art bd str tel ca bzw vgl evtl inkl max min mind ggf geb"),
    ("es", "sr sra srta sres dr dra dña ud uds prof núm art av avda pág vol tel aprox sto sta lic ing"),
    ("fr", "mm dr pr me st ste no art av bd vol fig env tél"),
    ("it", "sig sigg dott prof avv ing arch on art pag vol tel ca geom rag"),
    ("nl", "dhr mevr mr mw dr drs ir ing prof st nr art blz ca tel bijv"),
    ("pl", "dr prof inż mgr ks św ul al pl nr art str tel ok tzw np gen płk"),
    ("pt", "sr sra srta dr dra prof profa eng av art pág vol tel aprox sto sta exmo"),
    ("ro", "dl dna dr prof ing str bd nr art pag tel sf cca gen"),
    ("ru", "ул кв стр им проф акад рис гл др см тел"),
    ("tr", "dr prof doç av sn no cad sok mah tel alb gen"),
];

/// Whether the sentence goes on after the dot `before` ends with: after an abbreviation, in Czech in a date, such as 24.
/// 12. 2026, in German and Turkish after any such number, as in 24. Dezember, and elsewhere after an initial, as in
/// J. Smith or U.S. Army.
fn goes_on(before: &str, after: &str, language: &str) -> bool {
    let Some(word) = before.trim_end().strip_suffix('.') else { return false };
    let word = word.rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '.')).next().unwrap_or(word);
    let to_number = after.trim_start().starts_with(|c: char| c.is_ascii_digit());
    let among = |known: &str| known.split(' ').any(|s| s == word.to_lowercase());
    match language {
        "cs" => {
            let number = (1..=2).contains(&word.len()) && word.chars().all(|c| c.is_ascii_digit());
            (number && to_number) || among(CZECH_SHORT)
        }
        "en" => {
            let initial = word.len() == 1 && word != "I" && word.chars().all(|c| c.is_ascii_alphabetic());
            initial || among(ENGLISH_SHORT) || (to_number && among(ENGLISH_BEFORE_NUMBER))
        }
        _ => {
            let initial = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
            let ordinal = matches!(language, "de" | "tr")
                && (1..=2).contains(&word.len())
                && word.chars().all(|c| c.is_ascii_digit());
            initial || ordinal || OTHER_SHORT.iter().any(|(code, known)| *code == language && among(known))
        }
    }
}

/// The sentences of `text` in `language`, short ones together.
pub fn pieces<'a>(text: &'a str, language: &str, breath: Breath) -> Vec<Piece<'a>> {
    let mut pieces: Vec<Piece> = Vec::new();
    for paragraph in text.split(['\n', '\r']).map(str::trim).filter(|p| !p.is_empty()) {
        let length = |text: &str| text.trim().chars().count();
        let mut from = 0;
        let ends = sentence_ends(paragraph, language);
        for (i, &end) in ends.iter().enumerate() {
            let next = ends.get(i + 1);
            if length(&paragraph[from..end]) < breath.fill
                && next.is_some_and(|&next| length(&paragraph[from..next]) <= breath.longest)
            {
                continue;
            }
            let parts = short(&paragraph[from..end], language, breath.longest);
            pieces.extend(parts.into_iter().map(|text| Piece { text, ends_paragraph: false }));
            from = end;
        }
        if let Some(last) = pieces.last_mut() {
            last.ends_paragraph = true;
        }
    }
    pieces
}

/// Where the sentences of a paragraph end. A dot ends one only before a capital, a digit or a quote, so "approx.
/// five" stays whole.
fn sentence_ends(text: &str, language: &str) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        while chars
            .next_if(|(_, c)| is_mark(*c) || matches!(c, '"' | '”' | '“' | '’' | '\'' | ')' | '»' | '«'))
            .is_some()
        {}
        let Some(&(at, next)) = chars.peek() else { break };
        if !next.is_whitespace() {
            continue;
        }
        let starts = text[at..].trim_start().chars().next().is_some_and(|c| !c.is_lowercase());
        if c != '.' || (starts && !goes_on(&text[..at], &text[at..], language)) {
            ends.push(at);
        }
    }
    ends.push(text.len());
    ends
}

impl<'a> Piece<'a> {
    /// The same text in shorter pieces, about halves.
    pub fn halves(&self, language: &str) -> Vec<Piece<'a>> {
        let parts = short(self.text, language, self.text.chars().count().div_ceil(2) + 1);
        let last = parts.len().saturating_sub(1);
        let piece = |(i, text)| Piece { text, ends_paragraph: self.ends_paragraph && i == last };
        parts.into_iter().enumerate().map(piece).collect()
    }
}

/// `sentence` in parts of at most `longest` characters, broken after a comma or another pause where there is one, else
/// between words.
fn short<'a>(sentence: &'a str, language: &str, longest: usize) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut rest = sentence.trim();
    while rest.chars().count() > longest {
        let reach = rest.char_indices().nth(longest).map_or(rest.len(), |(at, _)| at);
        let spaces = || rest[..reach].char_indices().filter(|(at, c)| c.is_whitespace() && *at > 0).map(|(at, _)| at);
        let pause = spaces().rfind(|&at| {
            at > reach / 3 && rest[..at].ends_with(is_mark) && !goes_on(&rest[..at], &rest[at..], language)
        });
        let at = pause.or_else(|| spaces().next_back()).unwrap_or(reach);
        parts.push(rest[..at].trim());
        rest = rest[at..].trim();
    }
    parts.push(rest);
    parts.retain(|p| !p.is_empty());
    parts
}

/// Reads one language aloud as phonemes.
pub struct Reader(Translator);

impl Reader {
    pub fn new(language: &str, data: &Path) -> Result<Self> {
        let folder = pronunciations(data)?;
        let mut translator =
            Translator::new(language, Some(&folder)).map_err(|e| anyhow!("Reading {language}: {e}"))?;
        translator.options.ipa_tie = Some(TIE);
        Ok(Self(translator))
    }

    /// The words of `piece` as they are written, and what the voice says. Of words said as one, such as "of the", the
    /// first has the sound.
    pub fn read(&self, piece: &str) -> Result<(Vec<String>, Vec<Sound>)> {
        let written: Vec<(usize, &str)> =
            piece.split_whitespace().map(|word| (word.as_ptr() as usize - piece.as_ptr() as usize, word)).collect();
        let said = self.0.text_to_ipa_words(piece).map_err(|e| anyhow!("Reading “{piece}”: {e}"))?;
        let mut words: Vec<String> = Vec::new();
        let mut sounds: Vec<Sound> = Vec::new();
        let mut next = 0;
        let mut after = 0;
        for part in said {
            // A part eSpeak rewrote has no place of its own; it follows the one before it.
            let at = part.offset + piece[part.offset..].find(|c: char| !c.is_whitespace()).unwrap_or(0);
            let index = written.partition_point(|(start, _)| *start <= at).saturating_sub(1);
            mark(&mut sounds, piece.get(after..part.offset).unwrap_or_default());
            after = after.max(part.offset + part.length);
            while next <= index {
                write(&mut words, written[next].1);
                next += 1;
            }
            let phonemes = without_flags(&part.phonemes);
            if phonemes.is_empty() {
                continue;
            }
            if sounds.last().is_some_and(|s| s.phonemes != " ") {
                sounds.push(Sound { phonemes: " ".into(), word: None });
            }
            sounds.push(Sound { phonemes, word: words.len().checked_sub(1) });
        }
        mark(&mut sounds, piece.get(after..).unwrap_or_default());
        for (_, word) in &written[next..] {
            write(&mut words, word);
        }
        Ok((words, sounds))
    }
}

/// Adds a word as it is written; a dash or another mark alone stays with the word before it.
fn write(words: &mut Vec<String>, word: &str) {
    match words.last_mut() {
        Some(last) if !word.contains(char::is_alphanumeric) => *last = format!("{last} {word}"),
        _ => words.push(word.to_owned()),
    }
}

/// Adds the pause mark `between` two words holds; they come after a word only.
fn mark(sounds: &mut Vec<Sound>, between: &str) {
    let Some(found) = between.chars().find(|c| is_mark(*c)) else { return };
    if sounds.last().is_some_and(|s| s.word.is_some()) {
        let phonemes = if found == '…' { '.' } else { found }.to_string();
        sounds.push(Sound { phonemes, word: None });
    }
}

/// eSpeak names the language of a foreign word in brackets around it: "(fr)" and "(en)".
fn without_flags(phonemes: &str) -> String {
    let mut said = String::new();
    let mut inside = false;
    for c in phonemes.chars() {
        match c {
            '(' => inside = true,
            ')' => inside = false,
            _ if !inside => said.push(c),
            _ => {}
        }
    }
    said.trim().to_owned()
}

/// The folder with eSpeak NG's pronunciation rules, written there the first time: its reader opens them as files.
fn pronunciations(data: &Path) -> Result<PathBuf> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _turn = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let folder = data.join(concat!("espeak-ng-0.3.0-", env!("CARGO_PKG_VERSION")));
    if ["phontab", "phonindex", "phondata", "en_dict"].into_iter().all(|file| folder.join(file).is_file()) {
        return Ok(folder);
    }
    let _ = std::fs::remove_dir_all(&folder);
    let part = data.join(format!("espeak-ng.{}.part", std::process::id()));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).with_context(|| format!("Creating {}", part.display()))?;
    espeak_ng::install_bundled_languages(&part, &["en"]).context("Writing the pronunciation rules")?;
    // Another Nuzky may have written it meanwhile.
    if let Err(error) = std::fs::rename(&part, &folder)
        && !folder.is_dir()
    {
        return Err(error).context("Writing the pronunciation rules");
    }
    let _ = std::fs::remove_dir_all(&part);
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captions show the words as they were written, so each has to keep its place whatever eSpeak makes of it: a number
    /// said as words, two words said as one, a dash that is not said.
    #[test]
    fn every_written_word_keeps_its_sound() {
        let data = std::env::temp_dir().join(format!("nuzky-words-{}", std::process::id()));
        let reader = Reader::new("en-us", &data).unwrap();
        let (words, sounds) = reader.read("One of the shops, open since 1925 – finally – was ready.").unwrap();
        assert_eq!(words, ["One", "of", "the", "shops,", "open", "since", "1925 –", "finally –", "was", "ready."]);
        let of = |word: &str| {
            let index = words.iter().position(|w| w == word);
            sounds.iter().filter(|s| s.word == index).map(|s| s.phonemes.as_str()).collect::<String>()
        };
        assert!(of("1925 –").contains("nˈa^ɪnti"), "a number is said as words: {}", of("1925 –"));
        assert!(!of("finally –").is_empty() && !of("ready.").is_empty());
        let marks: Vec<&str> = sounds.iter().filter(|s| s.word.is_none()).map(|s| s.phonemes.trim()).collect();
        assert_eq!(marks.iter().filter(|m| **m == ",").count(), 1, "{sounds:?}");
        assert_eq!(sounds.last().map(|s| s.phonemes.as_str()), Some("."));
        let long = "It costs approx. five crowns at every one of the shops we went to in the old town that whole day.";
        let text = format!("{long} We came at five!\n\nBye");
        let read: Vec<(&str, bool)> =
            pieces(&text, "en", Breath { fill: 90, longest: 280 }).iter().map(|p| (p.text, p.ends_paragraph)).collect();
        assert_eq!(read, [(long, false), ("We came at five!", true), ("Bye", true)]);
        // A person's own voice gets a sentence at a time, and none is torn at a name or a number.
        let sentences =
            ["Yes. I met Dr. J. Smith of the U.S. Army.", "It was tip No. 5.", "He said no.", "So do I.", "We left."];
        let text = sentences.join(" ");
        let alone: Vec<&str> =
            pieces(&text, "en", Breath { fill: 6, longest: 160 }).iter().map(|piece| piece.text.trim()).collect();
        assert_eq!(alone, sentences);
        for (language, sentences) in [
            ("de", ["Am 24. Dezember kam Dr. Weber.", "Er blieb z. B. bei uns."]),
            ("fr", ["Hier, M. Dupont est venu.", "Il est resté."]),
            ("es", ["El Sr. García vino ayer.", "Se quedó."]),
        ] {
            let text = sentences.join(" ");
            let alone: Vec<&str> =
                pieces(&text, language, Breath { fill: 6, longest: 160 }).iter().map(|p| p.text.trim()).collect();
            assert_eq!(alone, sentences);
        }
        std::fs::remove_dir_all(data).ok();
    }
}
