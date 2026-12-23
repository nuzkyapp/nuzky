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

/// Longer sentences are read in parts, broken where they pause.
const LONGEST: usize = 280;
const MARKS: [char; 6] = ['.', ',', '!', '?', ';', ':'];

fn is_mark(c: char) -> bool {
    MARKS.contains(&c) || c == '…'
}

/// The sentences of `text`, those shorter than `fill` characters read together with the next one of their paragraph.
pub fn pieces(text: &str, fill: usize) -> Vec<Piece<'_>> {
    let mut pieces: Vec<Piece> = Vec::new();
    for paragraph in text.split(['\n', '\r']).map(str::trim).filter(|p| !p.is_empty()) {
        let mut from = 0;
        for end in sentence_ends(paragraph) {
            let sentence = &paragraph[from..end];
            if sentence.trim().chars().count() < fill && end < paragraph.len() {
                continue;
            }
            pieces.extend(short(sentence).into_iter().map(|text| Piece { text, ends_paragraph: false }));
            from = end;
        }
        if let Some(last) = pieces.last_mut() {
            last.ends_paragraph = true;
        }
    }
    pieces
}

/// Where the sentences of a paragraph end. A dot ends one only before a capital, a digit or a quote, so "12. května"
/// and "např. dnes" stay whole.
fn sentence_ends(text: &str) -> Vec<usize> {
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
        if c != '.' || starts {
            ends.push(at);
        }
    }
    ends.push(text.len());
    ends
}

/// `sentence` in parts of at most `LONGEST` characters, broken after a comma or another pause where there is one, else
/// between words.
fn short(sentence: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = sentence.trim();
    while rest.chars().count() > LONGEST {
        let reach = rest.char_indices().nth(LONGEST).map_or(rest.len(), |(at, _)| at);
        let spaces = || rest[..reach].char_indices().filter(|(at, c)| c.is_whitespace() && *at > 0).map(|(at, _)| at);
        let pause = spaces().rfind(|&at| at > reach / 3 && rest[..at].ends_with(is_mark));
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
    /// `tie` joins the letters of one phoneme, such as the affricate in "church", where a model tells them apart.
    pub fn new(language: &str, data: &Path, tie: Option<char>) -> Result<Self> {
        let folder = pronunciations(data)?;
        let mut translator =
            Translator::new(language, Some(&folder)).map_err(|e| anyhow!("Reading {language}: {e}"))?;
        translator.options.ipa_tie = tie;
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

/// eSpeak names the language of a foreign word in brackets around it: "(en)" and "(cs)".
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
    let dictionaries = super::ESPEAK_LANGUAGES.iter().map(|language| format!("{language}_dict"));
    let files = ["phontab", "phonindex", "phondata"].map(String::from).into_iter().chain(dictionaries);
    if files.into_iter().all(|file| folder.join(file).is_file()) {
        return Ok(folder);
    }
    let _ = std::fs::remove_dir_all(&folder);
    let part = data.join(format!("espeak-ng.{}.part", std::process::id()));
    let _ = std::fs::remove_dir_all(&part);
    std::fs::create_dir_all(&part).with_context(|| format!("Creating {}", part.display()))?;
    espeak_ng::install_bundled_languages(&part, super::ESPEAK_LANGUAGES).context("Writing the pronunciation rules")?;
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
        let reader = Reader::new("cs", &data, None).unwrap();
        let (words, sounds) = reader.read("Zasmál se, a za 25 minut – prý – bylo hotovo.").unwrap();
        assert_eq!(words, ["Zasmál", "se,", "a", "za", "25", "minut –", "prý –", "bylo", "hotovo."]);
        let of = |word: &str| {
            let index = words.iter().position(|w| w == word);
            sounds.iter().filter(|s| s.word == index).map(|s| s.phonemes.as_str()).collect::<String>()
        };
        assert!(of("25").contains("pjˈet"), "a number is said as words: {}", of("25"));
        assert!(!of("minut –").is_empty() && !of("hotovo.").is_empty());
        let marks: Vec<&str> = sounds.iter().filter(|s| s.word.is_none()).map(|s| s.phonemes.trim()).collect();
        assert_eq!(marks.iter().filter(|m| **m == ",").count(), 1, "{sounds:?}");
        assert_eq!(sounds.last().map(|s| s.phonemes.as_str()), Some("."));
        let text = "Dnes je 12. května. Přijedeme v pět!\n\nTak ahoj";
        let read: Vec<(&str, bool)> = pieces(text, 0).iter().map(|p| (p.text, p.ends_paragraph)).collect();
        assert_eq!(read, [("Dnes je 12. května.", false), ("Přijedeme v pět!", true), ("Tak ahoj", true)]);
        std::fs::remove_dir_all(data).ok();
    }
}
