//! Text for the voices that read letters, as it is said: numbers, dates, amounts and abbreviations in words, with which
//! written word each spoken one belongs to, so captions show the text as it is written.

use std::ops::Range;

use zyphra_textnorm::Normalizer;

/// What the rules for Czech do not know or read wrong.
const OWN: [(&str, &str); 13] = [
    ("s.r.o.", "es er ó"),
    ("s. r. o.", "es er ó"),
    ("a.s.", "á es"),
    ("a. s.", "á es"),
    ("v ul.", "v ulici"),
    ("na ul.", "na ulici"),
    ("tel.", "telefon"),
    ("tzv.", "takzvaně"),
    ("mj.", "mimo jiné"),
    ("popř.", "popřípadě"),
    ("příp.", "případně"),
    ("resp.", "respektive"),
    ("vč.", "včetně"),
];

/// How the letters of an abbreviation are said.
const LETTERS: [(char, &str); 25] = [
    ('B', "bé"),
    ('C', "cé"),
    ('Č', "čé"),
    ('D', "dé"),
    ('Ď', "ďé"),
    ('F', "ef"),
    ('G', "gé"),
    ('H', "há"),
    ('J', "jé"),
    ('K', "ká"),
    ('L', "el"),
    ('M', "em"),
    ('N', "en"),
    ('P', "pé"),
    ('Q', "kvé"),
    ('R', "er"),
    ('Ř', "eř"),
    ('S', "es"),
    ('Š', "eš"),
    ('T', "té"),
    ('V', "vé"),
    ('W', "dvojité vé"),
    ('X', "iks"),
    ('Z', "zet"),
    ('Ž', "žet"),
];
/// Those that are also words of their own, as they start a sentence.
const PREPOSITIONS: [&str; 4] = ["V", "K", "S", "Z"];
/// What may follow the short form of seconds; before another word an s means "with".
const AFTER_SECONDS: [&str; 4] = ["a", "i", "nebo", "až"];

/// A text of fewer letters is said after a sentence that is cut off then: alone, one network babbles on after it, and
/// the other lost "Dobrou chuť!" four times of four.
const SHORT: usize = 40;
const LEAD: [(&str, &str); 12] = [
    ("cs", "Tak dobře, poslouchejte, prosím, tohle."),
    ("en", "All right, please listen to this now."),
    ("de", "Also gut, hört euch jetzt bitte das hier an."),
    ("es", "Muy bien, escuchad ahora esto, por favor."),
    ("fr", "Très bien, écoutez maintenant ceci, je vous prie."),
    ("it", "Va bene, ascoltate adesso questo, per favore."),
    ("nl", "Goed dan, luister nu alsjeblieft even hiernaar."),
    ("pl", "No dobrze, posłuchajcie teraz, proszę, tego."),
    ("pt", "Muito bem, escutem agora isto, por favor."),
    ("ro", "Bine, ascultați acum asta, vă rog."),
    ("ru", "Ну хорошо, послушайте, пожалуйста, вот это."),
    ("tr", "Peki, şimdi lütfen şunu dinleyin."),
];

/// A text as a voice says it.
#[derive(Debug, PartialEq)]
pub struct Said {
    /// The words, parted by single spaces.
    pub text: String,
    /// As they are written.
    pub written: Vec<String>,
    /// The spoken words of each written one; none for what is not said.
    pub words: Vec<Range<usize>>,
}

impl Said {
    /// The same text, after a sentence in `language` when it is too short to say alone.
    pub fn long_enough(self, language: &str) -> Self {
        let letters = self.text.chars().filter(|c| c.is_alphanumeric()).count();
        match LEAD.iter().find(|(known, _)| *known == language) {
            Some((_, lead)) if (1..SHORT).contains(&letters) => self.after(lead),
            _ => self,
        }
    }

    /// The same text said after `lead`, whose words belong to none of the written ones.
    pub fn after(self, lead: &str) -> Self {
        let first = words(lead).count();
        let words = self.words.into_iter().map(|range| range.start + first..range.end + first).collect();
        Self { text: format!("{lead} {}", self.text), written: self.written, words }
    }

    /// For each spoken word, whether it is another than the one written, such as those of 24 or km.
    pub fn rewritten(&self) -> Vec<bool> {
        let spoken: Vec<&str> = words(&self.text).collect();
        let mut rewritten = vec![true; spoken.len()];
        for (written, range) in self.written.iter().zip(&self.words) {
            if plain(written) == plain(&spoken[range.clone()].concat()) {
                rewritten[range.clone()].fill(false);
            }
        }
        rewritten
    }

    /// Where each spoken word lies in the text, without the marks around it.
    pub fn places(&self) -> Vec<Range<usize>> {
        words(&self.text)
            .map(|word| {
                let start = word.as_ptr() as usize - self.text.as_ptr() as usize;
                let letters = |c: char| c.is_alphanumeric();
                let from = word.find(letters).unwrap_or(0);
                let to = word
                    .rfind(letters)
                    .map_or(word.len(), |at| at + word[at..].chars().next().map_or(0, char::len_utf8));
                start + from..start + to.max(from)
            })
            .collect()
    }
}

/// The words of a text, without what is only marks.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split_whitespace().filter(|word| word.contains(char::is_alphanumeric))
}

pub struct Letters<'a> {
    rules: Normalizer,
    language: &'a str,
}

impl<'a> Letters<'a> {
    /// Reads texts in `language`, one of those with a voice.
    pub fn new(language: &'a str) -> Self {
        Self { rules: Normalizer::new(), language }
    }

    fn spoken(&self, text: &str) -> String {
        if self.language == "cs" { self.czech(text) } else { self.plain(text) }
    }

    fn plain(&self, text: &str) -> String {
        let text = text.replace(is_picture, " ").replace("https://", "").replace("http://", "");
        let text = if self.language == "de" { german(&text) } else { text };
        let said = self.rules.normalize(&text, self.language);
        said.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn czech(&self, text: &str) -> String {
        let mut text = format!(" {} ", text.replace(is_picture, " "));
        for (short, long) in OWN {
            // Only whole words, whatever follows them.
            for before in [' ', '('] {
                text = text.replace(&format!("{before}{short}"), &format!("{before}{long}"));
                text = text.replace(&format!("{before}{}", capital(short)), &format!("{before}{}", capital(long)));
            }
        }
        let text = text.replace("https://", "").replace("http://", "");
        let text = self.rules.normalize(&self.with_units(&text), "cs");
        // A text all in capitals has no abbreviations to tell apart.
        let spells = text.contains(char::is_lowercase);
        let said = text.split_whitespace().map(|word| if spells { spelled(word) } else { word.to_owned() });
        said.collect::<Vec<_>>().join(" ")
    }

    /// 90 s in seconds, 2x as twice and min. as at least where it is not minutes, which the rules do not tell.
    fn with_units(&self, text: &str) -> String {
        let words: Vec<&str> = text.split_whitespace().collect();
        let number = |word: &str| word.trim_start_matches('(').parse::<u32>().ok();
        let digit = |word: &&str| word.trim_start_matches('(').starts_with(|c: char| c.is_ascii_digit());
        // Max. at the end of a sentence is a phone or a person, and before "min." some words count as a number does.
        let ends_or_counts = |i: usize| {
            let few = i > 0 && matches!(words[i - 1], "pár" | "několik" | "půl");
            few || words.get(i + 1).is_none_or(|next| words[i].contains('M') && !digit(next))
        };
        let said = words.iter().enumerate().map(|(i, word)| {
            let bare = word.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '×');
            let marks = &word[bare.len()..];
            let times = bare.strip_suffix(['x', '×']).and_then(number);
            let before =
                i.checked_sub(1).and_then(|before| words[before].rsplit([',', '-', '–']).next()).and_then(number);
            let ends = !marks.is_empty() || words.get(i + 1).is_none_or(|next| AFTER_SECONDS.contains(next));
            match (times, before) {
                (Some(1), _) => format!("jednou{marks}"),
                (Some(times), _) => format!("{}krát{marks}", self.rules.normalize(&times.to_string(), "cs")),
                (_, Some(before)) if bare == "s" && ends => {
                    let seconds = match before {
                        1 => "sekunda",
                        2..=4 => "sekundy",
                        _ => "sekund",
                    };
                    format!("{seconds}{marks}")
                }
                (_, None) if !ends_or_counts(i) => match word.trim_start_matches('(') {
                    "min." => word.replace("min.", "minimálně"),
                    "max." => word.replace("max.", "maximálně"),
                    "Min." => word.replace("Min.", "Minimálně"),
                    "Max." => word.replace("Max.", "Maximálně"),
                    _ => (*word).to_owned(),
                },
                _ => (*word).to_owned(),
            }
        });
        said.collect::<Vec<_>>().join(" ")
    }

    pub fn read(&self, text: &str) -> Said {
        let mut said = self.spoken(text);
        // The rules may take the last dot with an abbreviation, and the voices need it to end the sentence.
        if !said.ends_with(['.', '!', '?', '…', ':', ';', ',']) {
            said.push(
                text.trim_end().chars().next_back().filter(|c| matches!(c, '.' | '!' | '?' | '…')).unwrap_or('.'),
            );
        }
        let written: Vec<&str> = text.split_whitespace().collect();
        let spoken: Vec<String> = words(&said).map(plain).collect();
        let same = in_common(&written.iter().map(|word| plain(word)).collect::<Vec<_>>(), &spoken);
        let mut ranges: Vec<Range<usize>> = Vec::with_capacity(written.len());
        let (mut from, mut heard) = (0, 0);
        for (at, other) in same.into_iter().chain([(written.len(), spoken.len())]) {
            self.share(&written[from..at], &spoken[heard..other], heard, &mut ranges);
            if at < written.len() {
                ranges.push(other..other + 1);
            }
            (from, heard) = (at + 1, other + 1);
        }
        Said { text: said, written: written.into_iter().map(str::to_owned).collect(), words: ranges }
    }

    /// Gives the words of `spoken`, the first of which is number `first`, to those of `written` they are said for, by
    /// how much each takes when it is read alone: 24. 12. as four words and two.
    fn share(&self, written: &[&str], spoken: &[String], first: usize, ranges: &mut Vec<Range<usize>>) {
        let length = |word: &str| self.spoken(word).chars().filter(|c| c.is_alphanumeric()).count();
        let sizes: Vec<usize> = written.iter().map(|word| length(word)).collect();
        let total: usize = sizes.iter().sum();
        let letters: usize = spoken.iter().map(|word| word.chars().count()).sum();
        let (mut at, mut said, mut wanted) = (0, 0, 0);
        for (i, size) in sizes.iter().enumerate() {
            wanted += size;
            let from = at;
            // Every word that is said gets at least one, and the last of them what is left.
            let after = sizes[i + 1..].iter().filter(|size| **size > 0).count();
            while *size > 0 && at < spoken.len() {
                let next = spoken[at].chars().count();
                let enough = (said + next / 2) * total > wanted * letters || spoken.len() - at <= after;
                if after > 0 && at > from && enough {
                    break;
                }
                said += next;
                at += 1;
            }
            ranges.push(first + from..first + at);
        }
    }
}

/// Times such as 18:30, 18:30 Uhr and 18.30 Uhr and short words the rules for German do not know, as they are said.
fn german(text: &str) -> String {
    let number = |part: &str| part.len() <= 2 && !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let mut said: Vec<String> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let (time, mut marks) = word.split_at(word.trim_end_matches(|c: char| !c.is_alphanumeric()).len());
        let uhr = words
            .peek()
            .and_then(|next| next.strip_prefix("Uhr"))
            .filter(|rest| !rest.starts_with(char::is_alphanumeric));
        let parts = time.split_once(':').or_else(|| time.split_once('.').filter(|_| uhr.is_some()));
        if let Some((hour, minute)) = parts.filter(|(hour, minute)| number(hour) && number(minute)) {
            if let Some(rest) = uhr {
                marks = rest;
                words.next();
            }
            let minute = minute.trim_start_matches('0');
            let space = if minute.is_empty() { "" } else { " " };
            said.push(format!("{hour} Uhr{space}{minute}{marks}"));
            continue;
        }
        let known = [("Min.", "Minuten"), ("Std.", "Stunden"), ("Sek.", "Sekunden")];
        let long = known.iter().find_map(|(short, long)| Some(format!("{long}{}", word.strip_prefix(short)?)));
        said.push(long.unwrap_or_else(|| word.to_owned()));
    }
    said.join(" ")
}

/// Emoji and what joins them, which are seen and not said.
fn is_picture(c: char) -> bool {
    matches!(c, '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}' | '\u{fe0f}' | '\u{200d}' | '\u{20e3}')
}

/// The word as it starts a sentence.
fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// An abbreviation that cannot be read as a word, such as ČR or DPH, by its letters.
fn spelled(word: &str) -> String {
    let start = word.find(char::is_alphanumeric).unwrap_or(0);
    let end = word.trim_end_matches(|c: char| !c.is_alphanumeric()).len().max(start);
    let name = |letter: char| LETTERS.iter().find(|(known, _)| *known == letter).map(|(_, name)| *name);
    match word[start..end].chars().map(name).collect::<Option<Vec<_>>>() {
        Some(names) if !names.is_empty() && !PREPOSITIONS.contains(&&word[start..end]) => {
            format!("{}{}{}", &word[..start], names.join(" "), &word[end..])
        }
        _ => word.to_owned(),
    }
}

fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The places of the longest run of words two texts have in common, in order.
fn in_common(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let mut most = vec![vec![0u16; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            most[i][j] = if a[i] == b[j] && !a[i].is_empty() {
                most[i + 1][j + 1] + 1
            } else {
                most[i + 1][j].max(most[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut common = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] && !a[i].is_empty() {
            common.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if most[i + 1][j] >= most[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    common
}

#[cfg(test)]
mod tests {
    use super::super::words::Breath;
    use super::Letters;

    /// A long sentence is said in parts, and one that parted a date would say its day and month as two numbers.
    #[test]
    fn a_date_and_an_abbreviation_stay_in_their_sentence() {
        let start =
            "Zveme vás na velké setkání všech, kdo s námi letos natáčeli krátká videa, které se koná ve čtvrtek";
        for rest in ["24. 12. 2026 v Praze.", "s panem Ing. Dvořákem.", "ve firmě s. r. o. Alfa."] {
            let text = format!("{start} {rest}");
            assert_eq!(super::super::words::pieces(&text, "cs", Breath { fill: 90, longest: 280 }).len(), 1, "{text}");
        }
    }

    /// The rules read a time without "Uhr" and leave "Min." as it is.
    #[test]
    fn german_times_are_said_as_times() {
        let said = |text: &str| Letters::new("de").read(text).text;
        assert_eq!(said("Um 18:30 und 9:00 Uhr, 90 Min."), "Um achtzehn uhr dreißig und neun uhr, neunzig Minuten.");
        assert_eq!(said("Um 18:30 Uhr, 18.05 Uhr."), "Um achtzehn uhr dreißig, achtzehn uhr fünf.");
    }

    /// Captions show 24. 12. 2026 while the voice says it, so each written word must know which spoken ones are its own.
    #[test]
    fn numbers_dates_and_abbreviations_are_said_in_words_and_shown_as_written() {
        let czech = Letters::new("cs");
        let said = |text: &str| -> Vec<(String, String)> {
            let read = czech.read(text);
            let spoken: Vec<&str> = super::words(&read.text).collect();
            assert_eq!(read.places().len(), spoken.len());
            read.written.into_iter().zip(read.words).map(|(word, range)| (word, spoken[range].join(" "))).collect()
        };
        let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
            list.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
        };
        assert_eq!(
            said("Sraz je 24. 12. 2026 v 18:30 za 199 Kč – atd."),
            pairs(&[
                ("Sraz", "Sraz"),
                ("je", "je"),
                ("24.", "dvacátého čtvrtého"),
                ("12.", "prosince"),
                ("2026", "dva tisíce dvacet šest"),
                ("v", "v"),
                ("18:30", "osmnáct třicet"),
                ("za", "za"),
                ("199", "sto devadesát devět"),
                ("Kč", "korun"),
                ("–", ""),
                ("atd.", "a tak dále."),
            ])
        );
        assert_eq!(
            said("V ČR to stojí 1 299 Kč, tj. 90 s 2x denně."),
            pairs(&[
                ("V", "V"),
                ("ČR", "čé er"),
                ("to", "to"),
                ("stojí", "stojí"),
                ("1", "tisíc"),
                ("299", "dvě stě devadesát devět"),
                ("Kč,", "korun,"),
                ("tj.", "to jest"),
                ("90", "devadesát"),
                ("s", "s"),
                ("2x", "dvakrát"),
                ("denně.", "denně."),
            ])
        );
        assert_eq!(
            said("Stojí to 1 299 Kč, ale se slevou jen 899 Kč."),
            pairs(&[
                ("Stojí", "Stojí"),
                ("to", "to"),
                ("1", "tisíc"),
                ("299", "dvě stě devadesát devět"),
                ("Kč,", "korun,"),
                ("ale", "ale"),
                ("se", "se"),
                ("slevou", "slevou"),
                ("jen", "jen"),
                ("899", "osm set devadesát devět"),
                ("Kč.", "korun."),
            ])
        );
        for (text, spoken) in [
            ("Firma s.r.o. v ul. Dlouhá", "Firma es er ó v ulici Dlouhá."),
            ("Počkejte 5 min. a vemte min. 3 lidi.", "Počkejte pět minut a vemte minimálně tři lidi."),
            ("Tel. najdete na https://nuzky.cz 🎉", "Telefon najdete na nuzky tečka cz."),
            ("Mám iPhone 17 Pro Max. Má skvělý displej.", "Mám iPhone sedmnáct Pro Max. Má skvělý displej."),
            ("Max. 5 lidí (5 min. od metra), za pár min.", "Maximálně pět lidí (pět minut od metra), za pár minut."),
            ("Trvá to 90 s.", "Trvá to devadesát sekund."),
            ("Přišel ve 3 s kamarádem.", "Přišel ve tři s kamarádem."),
        ] {
            assert_eq!(czech.read(text).text, spoken);
        }
    }
}
