//! Turns recordings, their finished cuts and what was measured in them into EDIT.md: rules in
//! numbers, each shown on moments of the recordings. The same input always gives the same text.

use std::cmp::Ordering;
use std::fmt::Write as _;

use nuzky_engine::model::{BOX_RADIUS, KeywordPick, LetterCase, TextAlign};
use serde::{Deserialize, Serialize};

use crate::Word;

use super::{Alignment, Caption, CaptionLook, Picture, Place, token};

/// Rules need at least this many moments from the recordings to be written down, except those
/// about what a video has once (`Kind::min_examples`).
const MIN_EXAMPLES: usize = 3;
/// Examples shown for one rule.
const SHOWN: usize = 4;
/// A pause this long ends a sentence even without punctuation.
const SENTENCE_GAP_US: i64 = 700_000;
/// Calls to action are looked for in the last part of a recording, and of a cut for those it kept.
const ENDING_SHARE: f64 = 0.7;
/// Speech played at least this much faster than recorded counts as sped up.
const FASTER: f64 = 1.05;

const FILLERS_CS: &[&str] =
    &["ehm", "hmm", "hm", "eee", "ee", "em", "mmm", "no", "jako", "jakoby", "prostě", "vlastně", "teda", "takže", "jo"];
const FILLERS_EN: &[&str] =
    &["um", "uh", "erm", "er", "ah", "hmm", "like", "so", "well", "basically", "actually", "literally", "okay"];
/// Word beginnings of asking viewers to comment, follow, like or share.
const CALLS: &[&str] = &[
    "koment", "napiš", "napišt", "sleduj", "odebír", "sdílej", "lajk", "follow", "odkaz", "link", "bio", "ulož",
    "comment", "subscrib", "like", "share", "save",
];
/// Asks to viewers that mean nothing else, as whole words in a row. A call to action the cut kept
/// counts only on one of these, because a false keep overrules the guide's default; one it cut
/// counts on any word of `CALLS`, since a false cut agrees with it.
const ASKS: &[&str] = &[
    "follow me",
    "follow us",
    "follow for",
    "subscribe",
    "hit like",
    "give it a like",
    "leave a like",
    "drop a like",
    "comment below",
    "comment down",
    "leave a comment",
    "drop a comment",
    "let me know in the comments",
    "tell me in the comments",
    "share this video",
    "share it with a friend",
    "share this with a friend",
    "sleduj mě",
    "sledujte mě",
    "sleduj nás",
    "sledujte nás",
    "odebírej kanál",
    "odebírejte kanál",
    "dej lajk",
    "dejte lajk",
    "lajkni",
    "lajkněte",
    "komentuj",
    "komentujte",
    "napiš mi",
    "napište mi",
    "napiš do komentářů",
    "napište do komentářů",
    "pište do komentářů",
    "dej vědět do komentářů",
    "dejte vědět do komentářů",
    "sdílej to",
    "sdílejte to",
];

/// One recording, its finished cut and what was measured between them.
pub struct Source<'a> {
    pub recording: String,
    pub cut: String,
    pub language: String,
    pub recording_us: i64,
    /// Words recognised in the recording, in its own time, and in the cut, in the cut's time.
    pub words: &'a [Word],
    pub cut_words: &'a [Word],
    pub alignment: &'a Alignment,
    pub picture: &'a Picture,
    /// Where each recording word plays in the cut, when that is known exactly, as in a project;
    /// otherwise the alignment finds it.
    pub places: Option<&'a [Place]>,
    /// Words the creator corrected after recognition.
    pub corrections: &'a [Correction],
}

/// A recognised word the creator corrected, where it is heard in the cut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Correction {
    pub time_us: i64,
    pub heard: String,
    pub text: String,
}

/// A recording word with where it plays in the cut.
struct Spoken<'a> {
    word: &'a Word,
    token: String,
    /// Piece and cut time, when the cut kept it.
    cut: Option<(usize, i64, i64)>,
}

struct Edit<'a> {
    index: usize,
    source: &'a Source<'a>,
    words: Vec<Spoken<'a>>,
}

impl<'a> Edit<'a> {
    fn new(index: usize, source: &'a Source<'a>) -> Self {
        let places = match source.places {
            Some(places) => places.to_vec(),
            None => source.alignment.places(source.words, source.cut_words),
        };
        let words =
            source.words.iter().zip(places).map(|(word, cut)| Spoken { word, token: token(&word.text), cut }).collect();
        Self { index, source, words }
    }

    fn kept(&self, i: usize) -> bool {
        self.words[i].cut.is_some()
    }

    /// Kept words in cut order with their cut times.
    fn cut_words(&self) -> Vec<(i64, i64, &Word)> {
        let mut out: Vec<_> = self.words.iter().filter_map(|w| w.cut.map(|(_, s, e)| (s, e, w.word))).collect();
        out.sort_by_key(|(s, e, _)| (*s, *e));
        out
    }

    fn text(&self, from: usize, to: usize) -> String {
        self.words[from..=to].iter().map(|w| w.word.text.trim()).collect::<Vec<_>>().join(" ")
    }
}

/// A moment of one recording, quoted.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// Index of the recording among the sources.
    pub source: usize,
    pub time_us: i64,
    pub line: String,
}

type Example = Moment;

/// What a rule tells the agent to do, in a form two learnings can be compared by. A number may
/// move by 15% or by `floor`, whichever is more, and still be the same choice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub name: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<(f64, f64)>,
}

impl Choice {
    pub(super) fn text(name: &str, value: impl Into<String>) -> Self {
        Self { name: name.into(), value: value.into(), number: None }
    }

    pub(super) fn number(name: &str, value: impl Into<String>, number: f64, floor: f64) -> Self {
        Self { name: name.into(), value: value.into(), number: Some((number, floor)) }
    }

    pub fn same(&self, other: &Choice) -> bool {
        match (self.number, other.number) {
            (Some((a, floor)), Some((b, _))) => (a - b).abs() <= (0.15 * a.abs().max(b.abs())).max(floor),
            _ => self.value == other.value,
        }
    }
}

/// One rule of EDIT.md: its section, the settings it adds, what it decides and every moment it
/// was learned from.
#[derive(Clone, Debug)]
pub struct Rule {
    /// The heading without its hashes; it names the rule.
    pub title: &'static str,
    /// What it tells the agent, in one line.
    pub summary: String,
    /// The section from its heading to the next.
    pub text: String,
    pub settings: Vec<(String, String)>,
    pub choices: Vec<Choice>,
    pub moments: Vec<Moment>,
}

impl Rule {
    /// The same choices as `other`: a new learning that only moves counts and examples.
    pub fn same(choices: &[Choice], other: &[Choice]) -> bool {
        choices.len() == other.len() && choices.iter().zip(other).all(|(a, b)| a.name == b.name && a.same(b))
    }
}

/// Every rule EDIT.md can hold, by heading, in the order they are written.
pub const RULES: &[&str] = &[
    "### Sentences said once",
    "### Restarted sentences",
    "### Repeats of something already kept",
    "### Dropped passages",
    "### Slips and stray words",
    "### Filler sounds",
    "### Talk before the start",
    "### Talk after the end",
    "### Closing calls to action",
    "### Filler words",
    "## Pauses",
    "## Pace",
    "## Cuts",
    "## Opening",
    "## Captions",
    "## Zoom",
    "## Cutaways",
    "## Transitions between shots",
    "## Music under the voice",
    "## Format and length",
    "## Spelling",
];

/// Which rule writes each setting.
pub const SETTINGS: &[(&str, &str)] = &[
    ("Filler words to cut", "Filler words"),
    ("edit_transcript shorten_pauses_us", "Pauses"),
    ("Speech speed", "Pace"),
    ("Cuts per minute", "Cuts"),
    ("build_captions max_words", "Captions"),
    ("build_captions max_chars", "Captions"),
    ("build_captions style", "Captions"),
    ("build_captions y", "Captions"),
    ("Base framing", "Zoom"),
    ("Zoom in", "Zoom"),
    ("Slow zoom moves", "Zoom"),
    ("Punch in", "Zoom"),
];

/// What the recordings and their cuts teach, before it is written down.
#[derive(Clone, Debug)]
pub struct Learned {
    /// The title, what the file is and the table of recordings and cuts.
    pub header: String,
    /// "What gets cut" and how much the cuts kept.
    pub overview: String,
    pub rules: Vec<Rule>,
    /// What was seen too rarely for a rule.
    pub rare: Option<String>,
}

impl Learned {
    /// EDIT.md with every rule.
    pub fn document(&self) -> String {
        let mut doc = format!("{}\n", self.header);
        let settings: Vec<&(String, String)> = self.rules.iter().flat_map(|r| &r.settings).collect();
        if !settings.is_empty() {
            doc.push_str(&settings_block(settings));
        }
        doc.push_str(&self.overview);
        for rule in &self.rules {
            doc.push_str(&rule.text);
        }
        if let Some(rare) = &self.rare {
            doc.push_str(rare);
        }
        doc
    }
}

/// The Settings section with these rows, and the blank line after it.
pub fn settings_block<'a>(rows: impl IntoIterator<Item = &'a (String, String)>) -> String {
    let mut out = String::from("## Settings\n\n| Setting | Value |\n|---|---|\n");
    for (name, value) in rows {
        let _ = writeln!(out, "| {name} | {value} |");
    }
    out.push('\n');
    out
}

pub fn learn(sources: &[Source]) -> String {
    learned(sources).document()
}

pub fn learned(sources: &[Source]) -> Learned {
    let edits: Vec<Edit> = sources.iter().enumerate().map(|(i, s)| Edit::new(i, s)).collect();
    let many = edits.len() > 1;
    let names: Vec<&str> = sources.iter().map(|s| s.recording.as_str()).collect();
    let say = |examples: &[Example]| -> String {
        let mut out = String::new();
        for e in spread(examples) {
            let at = if many { format!("{} {}", names[e.source], clock(e.time_us)) } else { clock(e.time_us) };
            let _ = writeln!(out, "- {at} {}", e.line);
        }
        out
    };
    let mut rules: Vec<Rule> = Vec::new();
    // Kinds seen too rarely for a rule, with what was seen.
    let mut rare: Vec<String> = Vec::new();

    // What gets cut.
    let words: usize = edits.iter().map(|e| e.words.len()).sum();
    let kept: usize = edits.iter().map(|e| (0..e.words.len()).filter(|&i| e.kept(i)).count()).sum();
    let recorded: i64 = sources.iter().map(|s| s.recording_us).sum();
    let cut_us: i64 = sources.iter().map(|s| s.alignment.cut_duration_us).sum();
    let overview = format!(
        "## What gets cut\n\nThe finished cuts kept {kept} of {words} recognised words ({}) and {} of {} recorded ({}). That share is what the rules below produced, not a goal: never cut a sentence only to get closer to it.\n\n",
        percent(kept, words),
        clock(cut_us),
        clock(recorded),
        percent(cut_us as usize, recorded as usize)
    );
    let removals = removals(&edits);
    rules.extend(said_once(&edits, &removals, &say));
    for kind in Kind::ALL {
        let found: Vec<&Removal> = removals.iter().filter(|r| r.kind == kind).collect();
        // Calls to action count both ways: what the cuts kept as well as what they removed.
        let kept = if kind == Kind::Call { kept_calls(&edits, &removals) } else { Vec::new() };
        if found.is_empty() && kept.is_empty() {
            continue;
        }
        let examples: Vec<Example> = found.iter().map(|r| r.example.clone()).chain(kept.iter().cloned()).collect();
        if examples.len() < kind.min_examples() {
            let seen: Vec<String> = spread(&examples).iter().map(|e| e.line.clone()).collect();
            rare.push(format!("{}, {} seen: {}", kind.title(), examples.len(), seen.join("; ")));
            continue;
        }
        let seconds: i64 = found.iter().map(|r| r.duration_us).sum();
        let shorter = found.iter().any(|r| r.longer_than_retake);
        // Kept as often as cut is a choice too, so it replaces an accepted "keep" or "cut".
        let call = match kept.len().cmp(&found.len()) {
            Ordering::Greater => "keep",
            Ordering::Equal => "mixed",
            Ordering::Less => "cut",
        };
        rules.push(Rule {
            title: kind.title(),
            summary: match call {
                "keep" => "Keep closing calls to action".into(),
                "mixed" => "No clear preference, so cut closing calls to action unless asked".into(),
                _ => kind.summary().into(),
            },
            text: format!(
                "### {}\n\n{}\n\n{}\n",
                kind.title(),
                kind.rule(found.len(), kept.len(), seconds, &removals),
                say(&examples)
            ),
            settings: Vec::new(),
            choices: match kind {
                Kind::Restart => vec![Choice::text(
                    "Keep the latest attempt even when an earlier one is longer",
                    if shorter { "yes" } else { "no" },
                )],
                Kind::Call => vec![Choice::text("Closing calls to action", call)],
                _ => Vec::new(),
            },
            moments: examples,
        });
    }
    rules.extend(fillers(&edits, &say));

    // Pauses, pace, cuts, captions and zoom.
    rules.extend(pauses(&edits, &say));
    rules.extend(pace(&edits, &say));
    rules.extend(cuts(&edits, &say));
    let unseen: Vec<String> =
        sources.iter().filter_map(|s| s.picture.skipped.as_ref().map(|why| format!("{} ({why})", s.cut))).collect();
    if !unseen.is_empty() {
        rare.push(format!("Captions and zoom not measured in {}", unseen.join(", ")));
    }
    let seen = unseen.len() < sources.len();
    match captions(&edits, &say) {
        Some(rule) => rules.push(rule),
        None if seen => rare.push("Burned-in captions: none found".into()),
        None => {}
    }
    match zoom(&edits, &say) {
        Some(rule) => rules.push(rule),
        None if seen => rare.push("Zoom: no framing could be measured".into()),
        None => {}
    }
    rules.extend(spelling(sources, &say));

    let mut header = String::new();
    let _ = writeln!(header, "# Editing style\n");
    let _ = writeln!(
        header,
        "Nuzky measured how these recordings became their finished cuts. An agent editing through Nuzky follows the rules and numbers here instead of the general defaults in nuzky://guide, and keeps the defaults for anything this file does not cover. Edit this file by hand to change the style; delete it to go back to the defaults.\n"
    );
    let _ = writeln!(header, "| Recording | Language | Length | Finished cut | Length |\n|---|---|---|---|---|");
    for s in sources {
        let _ = writeln!(
            header,
            "| {} | {} | {} | {} | {} |",
            s.recording,
            s.language,
            clock(s.recording_us),
            s.cut,
            clock(s.alignment.cut_duration_us)
        );
    }
    let rare = (!rare.is_empty()).then(|| {
        let mut out = format!(
            "## Seen too rarely for a rule\n\nFewer than {MIN_EXAMPLES} times, so these are not rules and the guide's defaults apply. They only show what else happened.\n\n"
        );
        for line in &rare {
            let _ = writeln!(out, "- {line}");
        }
        plain(&out)
    });
    for rule in &mut rules {
        rule.text = plain(&rule.text);
        rule.summary = plain(&rule.summary);
        for moment in &mut rule.moments {
            moment.line = plain(&moment.line);
        }
    }
    Learned { header: plain(&header), overview, rules, rare }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Restart,
    Repeat,
    Filler,
    Slip,
    Call,
    LeadIn,
    Ending,
    Dropped,
}

impl Kind {
    const ALL: [Kind; 8] =
        [Kind::Restart, Kind::Repeat, Kind::Dropped, Kind::Slip, Kind::Filler, Kind::LeadIn, Kind::Ending, Kind::Call];

    fn title(self) -> &'static str {
        match self {
            Kind::Restart => "Restarted sentences",
            Kind::Repeat => "Repeats of something already kept",
            Kind::Filler => "Filler sounds",
            Kind::Slip => "Slips and stray words",
            Kind::Call => "Closing calls to action",
            Kind::LeadIn => "Talk before the start",
            Kind::Ending => "Talk after the end",
            Kind::Dropped => "Dropped passages",
        }
    }

    fn summary(self) -> &'static str {
        match self {
            Kind::Restart => "Cut earlier attempts at a sentence, keep the latest",
            Kind::Repeat => "Cut repeats of something already kept",
            Kind::Filler => "Cut sounds without meaning",
            Kind::Slip => "Cut slips and stray words",
            Kind::Call => "Cut closing calls to action",
            Kind::LeadIn => "Start at the first real sentence",
            Kind::Ending => "End on the last point made",
            Kind::Dropped => "Leave out side remarks the video does not need",
        }
    }

    /// A video has at most one closing call to action, one lead-in and one ending, so one is
    /// enough for a rule.
    fn min_examples(self) -> usize {
        match self {
            Kind::Call | Kind::LeadIn | Kind::Ending => 1,
            _ => MIN_EXAMPLES,
        }
    }

    /// `kept` counts the calls to action the cuts kept.
    fn rule(self, count: usize, kept: usize, duration_us: i64, all: &[Removal]) -> String {
        let total = format!("{count} cut, {} in total", seconds(duration_us));
        match self {
            Kind::Restart => {
                let repeats = all.iter().filter(|r| r.kind == Kind::Repeat).count();
                let shorter = all.iter().filter(|r| r.kind == Kind::Restart && r.longer_than_retake).count();
                let mut rule = format!(
                    "An attempt at a sentence that the creator then said again: {total}. The creator kept the latest attempt {count} of {} times",
                    count + repeats
                );
                if shorter > 0 {
                    let times = if shorter == 1 { "once".to_owned() } else { format!("{shorter} times") };
                    rule.push_str(&format!(", {times} even though an earlier attempt had more words"));
                }
                rule.push_str(". Cut every earlier attempt, including half sentences that trail off");
                rule.push_str(if shorter > 0 {
                    ", and keep the latest one even when an earlier attempt is longer or more complete."
                } else {
                    ", and keep the latest one."
                });
                rule
            }
            Kind::Repeat => format!(
                "Something said again after a take of it was already kept: {total}. Here the earlier take was kept, so cut the repeat."
            ),
            Kind::Filler => format!("Sounds without meaning: {total}. Cut them."),
            Kind::Slip => {
                format!("One to three words between kept speech that are not part of the sentence: {total}. Cut them.")
            }
            Kind::Call if kept > count => format!(
                "Asking viewers to comment, follow or share near the end: the creator kept {kept} of {}. Keep them unless the user asks to cut them.",
                count + kept
            ),
            Kind::Call if kept == count => format!(
                "Asking viewers to comment, follow or share near the end: the creator cut {count} and kept {kept}, so there is no clear preference and the guide's default applies. Cut them unless the user asks for one."
            ),
            Kind::Call => format!(
                "Asking viewers to comment, follow or share near the end: the creator cut {count} of {}. Cut them unless the user asks for one.",
                count + kept
            ),
            Kind::LeadIn => {
                format!("Anything before the first kept sentence: {total}. Start the cut at the first real sentence.")
            }
            Kind::Ending => {
                format!("Anything after the last kept sentence: {total}. End the cut on the last point made.")
            }
            Kind::Dropped => format!(
                "Whole sentences said only once and still cut, such as side remarks and points the video does not need: {total}, typically {} each. Weigh every sentence against the point of the video; these examples show what this creator leaves out.",
                seconds(duration_us / count.max(1) as i64)
            ),
        }
    }
}

/// A cut-out piece of one recording, one sentence at most.
struct Removal {
    kind: Kind,
    duration_us: i64,
    /// A restart whose kept retake has fewer words than this attempt.
    longer_than_retake: bool,
    /// Recording and inclusive word range.
    words: (usize, usize, usize),
    example: Example,
}

/// How often the creator kept a sentence said only once: neither an attempt said again, nor a
/// slip or a filler. Next to the rules about what to cut, this says how much else stays.
fn said_once(edits: &[Edit], removals: &[Removal], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let mut kept = Vec::new();
    let mut total = 0;
    for edit in edits {
        let retaken = |k: usize| {
            removals.iter().any(|r| {
                let (source, from, to) = r.words;
                source == edit.index
                    && (from..=to).contains(&k)
                    && matches!(r.kind, Kind::Restart | Kind::Repeat | Kind::Filler | Kind::Slip)
            })
        };
        for (from, to) in sentences(edit, 0, edit.words.len().saturating_sub(1)) {
            let words = to - from + 1;
            if edit.words.is_empty() || (from..=to).filter(|&k| retaken(k)).count() * 2 >= words {
                continue;
            }
            total += 1;
            if (from..=to).filter(|&k| edit.kept(k)).count() * 2 > words {
                let line = format!("kept \"{}\"", edit.text(from, to));
                kept.push(Example { source: edit.index, time_us: edit.words[from].word.start_us, line });
            }
        }
    }
    if kept.len() < MIN_EXAMPLES {
        return None;
    }
    Some(Rule {
        title: "Sentences said once",
        summary: format!("Keep a sentence said once when unsure; {} were kept", percent(kept.len(), total)),
        text: format!(
            "### Sentences said once\n\nOf {total} sentences said only once, the creator kept {} ({}). When unsure whether to cut a sentence said once, keep it.\n\n{}\n",
            kept.len(),
            percent(kept.len(), total),
            say(&kept)
        ),
        settings: Vec::new(),
        choices: Vec::new(),
        moments: kept,
    })
}

/// Every cut-out run of words, split into sentences and sorted into kinds.
fn removals(edits: &[Edit]) -> Vec<Removal> {
    let mut out = Vec::new();
    for edit in edits {
        let n = edit.words.len();
        let first_kept = (0..n).find(|&i| edit.kept(i));
        let last_kept = (0..n).rev().find(|&i| edit.kept(i));
        let mut i = 0;
        while i < n {
            if edit.kept(i) {
                i += 1;
                continue;
            }
            let start = i;
            while i < n && !edit.kept(i) {
                i += 1;
            }
            let end = i - 1;
            let after: Vec<usize> = (i..n).filter(|&k| edit.kept(k)).take(25).collect();
            let mut before: Vec<usize> = (0..start).rev().filter(|&k| edit.kept(k)).take(25).collect();
            before.reverse();
            let tokens_of =
                |indices: &[usize]| indices.iter().map(|&k| edit.words[k].token.as_str()).collect::<Vec<_>>();
            let (after_tokens, before_tokens) = (tokens_of(&after), tokens_of(&before));
            for (from, to) in sentences(edit, start, end) {
                let tokens: Vec<&str> =
                    (from..=to).map(|k| edit.words[k].token.as_str()).filter(|t| !t.is_empty()).collect();
                let (first, last) = (&edit.words[from].word, &edit.words[to].word);
                let leading = first_kept.is_none_or(|f| to < f);
                let trailing = last_kept.is_none_or(|l| from > l);
                let late = first.start_us as f64 >= edit.source.recording_us as f64 * ENDING_SHARE;
                let retake = shares(&tokens, &after_tokens).map(|k| after[k]);
                let kind = if !tokens.is_empty() && tokens.iter().all(|t| is_filler(t, &edit.source.language)) {
                    Kind::Filler
                } else if retake.is_some() {
                    Kind::Restart
                } else if (late || trailing) && tokens.iter().any(|t| is_call(t)) {
                    Kind::Call
                } else if shares(&tokens, &before_tokens).is_some() {
                    Kind::Repeat
                } else if leading {
                    Kind::LeadIn
                } else if trailing {
                    Kind::Ending
                } else if tokens.len() <= 3 && last.end_us - first.start_us <= 1_500_000 {
                    Kind::Slip
                } else {
                    Kind::Dropped
                };
                let text = edit.text(from, to);
                // The retake from the start to the end of its sentence.
                let retake = retake.filter(|_| kind == Kind::Restart).map(|mut k| {
                    while k > 0
                        && edit.kept(k - 1)
                        && !ends_sentence(&edit.words[k - 1].word.text)
                        && edit.words[k].word.start_us - edit.words[k - 1].word.end_us < SENTENCE_GAP_US
                    {
                        k -= 1;
                    }
                    let mut end = k;
                    while end + 1 < n
                        && edit.kept(end + 1)
                        && !ends_sentence(&edit.words[end].word.text)
                        && edit.words[end + 1].word.start_us - edit.words[end].word.end_us < SENTENCE_GAP_US
                    {
                        end += 1;
                    }
                    (k, end)
                });
                let line = match retake {
                    Some((k, end)) => format!("cut \"{text}\", kept the retake \"{}\"", edit.text(k, end.min(k + 11))),
                    None if kind == Kind::Restart => format!("cut \"{text}\""),
                    None => format!("cut \"{text}\" ({})", seconds(last.end_us - first.start_us)),
                };
                out.push(Removal {
                    kind,
                    duration_us: last.end_us - first.start_us,
                    longer_than_retake: retake.is_some_and(|(k, end)| end - k < to - from),
                    words: (edit.index, from, to),
                    example: Example { source: edit.index, time_us: first.start_us, line },
                });
            }
        }
    }
    out
}

/// Inclusive word ranges of sentences within `start..=end`.
fn sentences(edit: &Edit, start: usize, end: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if end >= edit.words.len() || start > end {
        return out;
    }
    let mut from = start;
    for k in start..=end {
        let word = edit.words[k].word;
        let gap = edit.words.get(k + 1).map_or(0, |next| next.word.start_us - word.end_us);
        if k == end || ends_sentence(&word.text) || gap >= SENTENCE_GAP_US {
            out.push((from, k));
            from = k + 1;
        }
    }
    out
}

/// Where `b` first repeats wording of `a`: three words in a row, or two whose letters add up to
/// six or more.
fn shares(a: &[&str], b: &[&str]) -> Option<usize> {
    let long = |w: &[&str]| w.len() == 3 || w[0].chars().count() + w[1].chars().count() >= 6;
    (0..b.len()).find(|&k| {
        [2, 3].iter().any(|&n| k + n <= b.len() && long(&b[k..k + n]) && a.windows(n).any(|w| w == &b[k..k + n]))
    })
}

fn fillers_for(language: &str) -> &'static [&'static str] {
    match language {
        "cs" | "sk" => FILLERS_CS,
        _ => FILLERS_EN,
    }
}

fn is_filler(token: &str, language: &str) -> bool {
    fillers_for(language).contains(&token)
}

fn is_call(token: &str) -> bool {
    CALLS.iter().any(|stem| token.starts_with(stem))
}

/// Sentences near the end of a cut whose kept words ask viewers for something (`ASKS`). A sentence
/// with words cut as a call to action counts as cut only.
fn kept_calls(edits: &[Edit], removals: &[Removal]) -> Vec<Example> {
    let asks: Vec<Vec<&str>> = ASKS.iter().map(|ask| ask.split(' ').collect()).collect();
    let mut out = Vec::new();
    for edit in edits {
        let ending = edit.source.alignment.cut_duration_us as f64 * ENDING_SHARE;
        let cut_as_call = |k: usize| {
            removals
                .iter()
                .any(|r| r.kind == Kind::Call && r.words.0 == edit.index && (r.words.1..=r.words.2).contains(&k))
        };
        let asked = |from: usize, to: usize| {
            asks.iter().any(|ask| {
                edit.words[from..=to]
                    .windows(ask.len())
                    .any(|w| w.iter().zip(ask).all(|(spoken, word)| spoken.cut.is_some() && spoken.token == *word))
            })
        };
        for (from, to) in sentences(edit, 0, edit.words.len().saturating_sub(1)) {
            let starts = (from..=to).find_map(|k| edit.words[k].cut).map(|(_, start, _)| start);
            if starts.is_some_and(|start| start as f64 >= ending) && asked(from, to) && !(from..=to).any(cut_as_call) {
                let line = format!("kept \"{}\"", edit.text(from, to));
                out.push(Example { source: edit.index, time_us: edit.words[from].word.start_us, line });
            }
        }
    }
    out
}

/// How often each filler word is cut where it is heard.
fn fillers(edits: &[Edit], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let mut rows: Vec<(String, usize, usize, Vec<Example>)> = Vec::new();
    for edit in edits {
        for (i, w) in edit.words.iter().enumerate() {
            if !is_filler(&w.token, &edit.source.language) {
                continue;
            }
            let from = i.saturating_sub(3);
            let to = (i + 3).min(edit.words.len() - 1);
            let line = format!(
                "\"{}\": {}",
                edit.text(from, to),
                if edit.kept(i) {
                    format!("\"{}\" kept", w.word.text.trim())
                } else {
                    format!("\"{}\" cut", w.word.text.trim())
                }
            );
            let example = Example { source: edit.index, time_us: w.word.start_us, line };
            match rows.iter_mut().find(|r| r.0 == w.token) {
                Some(row) => {
                    row.1 += 1;
                    row.2 += usize::from(!edit.kept(i));
                    row.3.push(example);
                }
                None => rows.push((w.token.clone(), 1, usize::from(!edit.kept(i)), vec![example])),
            }
        }
    }
    rows.retain(|r| r.1 >= MIN_EXAMPLES);
    if rows.is_empty() {
        return None;
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out = String::from(
        "### Filler words\n\nHow often each word that is often filler was cut where it was said. Cut a word the creator usually cuts, keep one the creator usually keeps.\n\n| Word | Heard | Cut |\n|---|---|---|\n",
    );
    for (word, heard, cut, _) in &rows {
        let _ = writeln!(out, "| {word} | {heard} | {cut} ({}) |", percent(*cut, *heard));
    }
    out.push('\n');
    for (_, _, _, examples) in &rows {
        out.push_str(&say(examples));
    }
    out.push('\n');
    let usually: Vec<&str> = rows.iter().filter(|r| r.2 * 2 > r.1).map(|r| r.0.as_str()).collect();
    let setting = (!usually.is_empty()).then(|| ("Filler words to cut".to_owned(), usually.join(", ")));
    let mut sorted = usually.clone();
    sorted.sort_unstable();
    Some(Rule {
        title: "Filler words",
        summary: if usually.is_empty() { "Keep filler words".into() } else { format!("Cut {}", usually.join(", ")) },
        text: out,
        settings: setting.into_iter().collect(),
        choices: vec![Choice::text(
            "Filler words to cut",
            if sorted.is_empty() { "none".into() } else { sorted.join(", ") },
        )],
        moments: rows.into_iter().flat_map(|r| r.3).collect(),
    })
}

/// Silences heard between speech in the recordings and in their cuts.
fn pauses(edits: &[Edit], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let (mut recorded, mut kept, mut examples) = (Vec::new(), Vec::new(), Vec::new());
    let (mut recorded_minutes, mut cut_minutes) = (0.0, 0.0);
    for edit in edits {
        let alignment = edit.source.alignment;
        recorded_minutes += edit.source.recording_us as f64 / 60e6;
        cut_minutes += alignment.cut_duration_us as f64 / 60e6;
        recorded.extend(alignment.recording_pauses.iter().map(|p| p.end_us - p.start_us));
        let words = edit.source.cut_words;
        for pause in &alignment.cut_pauses {
            kept.push(pause.end_us - pause.start_us);
            let before: Vec<&str> = words
                .iter()
                .filter(|w| w.end_us <= pause.start_us + 100_000)
                .rev()
                .take(3)
                .map(|w| w.text.trim())
                .collect();
            let after: Vec<&str> =
                words.iter().filter(|w| w.start_us >= pause.end_us - 100_000).take(3).map(|w| w.text.trim()).collect();
            if before.is_empty() || after.is_empty() {
                continue;
            }
            let before: Vec<&str> = before.into_iter().rev().collect();
            examples.push(Example {
                source: edit.index,
                time_us: pause.start_us,
                line: format!(
                    "\"{}\" | \"{}\": {} in the cut",
                    before.join(" "),
                    after.join(" "),
                    millis(pause.end_us - pause.start_us)
                ),
            });
        }
    }
    if kept.len() < MIN_EXAMPLES || examples.len() < MIN_EXAMPLES {
        return None;
    }
    let longest = round_to(percentile(&kept, 0.9), 10_000).clamp(100_000, 1_000_000);
    let mut out = String::from("## Pauses\n\n");
    let _ = writeln!(
        out,
        "Silences heard between speech. The cut leaves {:.0} a minute with a median of {} and 90% at most {}; the longest is {}. The recording had {:.0} a minute with a median of {} and the longest {}.\n",
        kept.len() as f64 / cut_minutes.max(1e-9),
        millis(percentile(&kept, 0.5)),
        millis(percentile(&kept, 0.9)),
        millis(percentile(&kept, 1.0)),
        recorded.len() as f64 / recorded_minutes.max(1e-9),
        millis(percentile(&recorded, 0.5)),
        millis(percentile(&recorded, 1.0)),
    );
    let _ = writeln!(out, "| Silence | In the recording | In the cut |\n|---|---|---|");
    for (name, range) in [
        ("80 to 300 ms", 0..300_000),
        ("300 to 600 ms", 300_000..600_000),
        ("600 ms to 1 s", 600_000..1_000_000),
        ("1 s or more", 1_000_000..i64::MAX),
    ] {
        let count = |values: &[i64]| values.iter().filter(|v| range.contains(v)).count();
        let _ = writeln!(out, "| {name} | {} | {} |", count(&recorded), count(&kept));
    }
    let _ = writeln!(
        out,
        "\nShorten every pause longer than {} to that length. Times in the examples are in the finished cut.\n\n{}",
        millis(longest),
        say(&examples)
    );
    Some(Rule {
        title: "Pauses",
        summary: format!("Shorten pauses longer than {}", millis(longest)),
        text: out,
        settings: vec![("edit_transcript shorten_pauses_us".into(), longest.to_string())],
        choices: vec![Choice::number("Longest pause", millis(longest), longest as f64, 20_000.0)],
        moments: examples,
    })
}

/// How fast the cut plays the speech it keeps whole, by the length of its words alone, so shorter
/// pauses do not count. A rule only when the creator speeds speech up. Only a project or a timeline
/// says exactly where each word plays: matching by sound maps the recording to the cut one to one.
/// A word a piece's edge cuts into is left out, as it lost time without playing faster.
fn pace(edits: &[Edit], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let mut speeds: Vec<f64> = Vec::new();
    let mut faster: Vec<(f64, Example)> = Vec::new();
    for edit in edits {
        if edit.words.is_empty() || edit.source.places.is_none() {
            continue;
        }
        let pieces = &edit.source.alignment.pieces;
        for (from, to) in sentences(edit, 0, edit.words.len() - 1) {
            if to - from < 3 || !(from..=to).all(|k| edit.kept(k)) {
                continue;
            }
            let (recorded, played) = edit.words[from..=to]
                .iter()
                .filter_map(|w| {
                    let (piece, start, end) = w.cut?;
                    let piece = pieces.get(piece)?;
                    (piece.start_us < start && end < piece.end_us)
                        .then_some((w.word.end_us - w.word.start_us, end - start))
                })
                .fold((0i64, 0i64), |(r, p), (a, b)| (r + a, p + b));
            if recorded <= 0 || played <= 0 {
                continue;
            }
            let speed = recorded as f64 / played as f64;
            speeds.push(speed);
            if speed >= FASTER {
                let line = format!(
                    "\"{}\": its words last {} recorded and {} in the cut ({speed:.2}x)",
                    edit.text(from, to),
                    seconds(recorded),
                    seconds(played)
                );
                faster.push((speed, Example { source: edit.index, time_us: edit.words[from].word.start_us, line }));
            }
        }
    }
    speeds.sort_by(f64::total_cmp);
    let median = *speeds.get(speeds.len() / 2)?;
    if median < FASTER || faster.len() < MIN_EXAMPLES {
        return None;
    }
    let speed = (median * 20.0).round() / 20.0;
    faster.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.source.cmp(&b.1.source)).then(a.1.time_us.cmp(&b.1.time_us)));
    let moments: Vec<Example> = faster.iter().map(|(_, e)| e.clone()).collect();
    let mut best: Vec<Example> = faster.into_iter().take(SHOWN).map(|(_, e)| e).collect();
    best.sort_by_key(|e| (e.source, e.time_us));
    let mut out = String::from("## Pace\n\n");
    let _ = writeln!(
        out,
        "The creator speeds up the speech they keep: {} of {} sentences the cut kept whole play faster than recorded, at a median of {median:.2}x. Play kept speech at {speed:.2}x with updateClip speed on the clips that carry it, keeping the pitch.\n\n{}",
        moments.len(),
        speeds.len(),
        say(&best)
    );
    Some(Rule {
        title: "Pace",
        summary: format!("Play speech at {speed:.2}x"),
        text: out,
        settings: vec![("Speech speed".into(), format!("{speed:.2}"))],
        // Compared by how many percent faster, so 1.10x and 1.25x are different choices.
        choices: vec![Choice::number("Speech speed", format!("{speed:.2}"), ((speed - 1.0) * 100.0).round(), 5.0)],
        moments,
    })
}

/// Places where two pieces of the recording meet.
fn cuts(edits: &[Edit], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let mut joins = Vec::new();
    let mut lengths = Vec::new();
    let minutes: f64 = edits.iter().map(|e| e.source.alignment.cut_duration_us as f64 / 60e6).sum();
    for edit in edits {
        let pieces = &edit.source.alignment.pieces;
        lengths.extend(pieces.iter().map(|p| p.end_us - p.start_us));
        let in_cut = edit.cut_words();
        for pair in pieces.windows(2) {
            let at = pair[1].start_us;
            let before: Vec<&str> =
                in_cut.iter().filter(|w| w.1 <= at).rev().take(3).map(|w| w.2.text.trim()).collect();
            let after: Vec<&str> = in_cut.iter().filter(|w| w.0 >= at).take(3).map(|w| w.2.text.trim()).collect();
            if before.is_empty() || after.is_empty() {
                continue;
            }
            let skipped = pair[1].source().start_us - pair[0].source().end_us;
            let what = if skipped >= 0 {
                format!("{} of the recording left out", seconds(skipped))
            } else {
                "an earlier moment of the recording follows".into()
            };
            let before: Vec<&str> = before.into_iter().rev().collect();
            joins.push(Example {
                source: edit.index,
                time_us: pair[0].source().end_us,
                line: format!("\"{}\" | \"{}\": {what}", before.join(" "), after.join(" ")),
            });
        }
    }
    if joins.len() < MIN_EXAMPLES || minutes <= 0.0 {
        return None;
    }
    let per_minute = joins.len() as f64 / minutes;
    let mut out = String::from("## Cuts\n\n");
    let _ = writeln!(
        out,
        "{} cuts, {per_minute:.1} per minute of finished video. Pieces of the recording last a median of {} between cuts.\n\n{}",
        joins.len(),
        seconds(percentile(&lengths, 0.5)),
        say(&joins)
    );
    Some(Rule {
        title: "Cuts",
        summary: format!("{per_minute:.1} cuts per minute"),
        text: out,
        settings: vec![("Cuts per minute".into(), format!("{per_minute:.1}"))],
        choices: vec![Choice::number("Cuts per minute", format!("{per_minute:.1}"), per_minute, 0.5)],
        moments: joins,
    })
}

/// Words on screen per caption, from when the burned-in captions change.
fn captions(edits: &[Edit], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let mut counts = Vec::new();
    let mut chars = Vec::new();
    let mut examples = Vec::new();
    let mut centres = Vec::new();
    let mut minutes = 0.0;
    for edit in edits {
        let picture = edit.source.picture;
        let Some((top, bottom)) = picture.caption_band else { continue };
        centres.push(((top + bottom) / 2.0 * 1000.0) as i64);
        minutes += edit.source.alignment.cut_duration_us as f64 / 60e6;
        let texts = caption_texts(&picture.captions, edit.source.cut_words);
        for (caption, words) in picture.captions.iter().zip(texts) {
            counts.push(caption.words as i64);
            if words.is_empty() {
                continue;
            }
            let text = words.iter().map(|w| w.text.trim()).collect::<Vec<_>>().join(" ");
            chars.push(text.chars().count() as i64);
            examples.push(Example {
                source: edit.index,
                time_us: caption.start_us,
                line: format!("\"{text}\" in the cut"),
            });
        }
    }
    if examples.len() < MIN_EXAMPLES {
        return None;
    }
    let total = counts.len();
    let share = |n: i64| percent(counts.iter().filter(|&&c| c == n).count(), total);
    let largest = counts.iter().copied().max().unwrap_or(1);
    let most = (1..=largest).find(|&n| counts.iter().filter(|&&c| c <= n).count() * 10 >= total * 9).unwrap_or(largest);
    let max_chars = percentile(&chars, 0.95);
    let centre = percentile(&centres, 0.5) as f32 / 1000.0;
    let mut out = String::from("## Captions\n\n");
    let _ = writeln!(
        out,
        "{total} captions, {:.0} per minute. One word: {}, two: {}, three: {}, more: {}. 95% of captions have at most {max_chars} characters. They sit with their middle at {:.0}% of the frame height (transform y {:.2}). Times in the examples are in the finished cut.\n\n{}",
        total as f64 / minutes.max(1e-9),
        share(1),
        share(2),
        share(3),
        percent(counts.iter().filter(|&&c| c > 3).count(), total),
        centre * 100.0,
        centre - 0.5,
        say(&examples)
    );
    let height = format!("{:.0}% of the height", centre * 100.0);
    let mut settings = vec![
        ("build_captions max_words".into(), most.to_string()),
        ("build_captions max_chars".into(), max_chars.to_string()),
    ];
    let mut choices = vec![
        Choice::number("Words per caption", most.to_string(), most as f64, 0.0),
        Choice::number("Characters per caption", max_chars.to_string(), max_chars as f64, 2.0),
        Choice::number("Position", height.clone(), centre as f64, 0.03),
    ];
    if let Some(look) = look(edits) {
        // Read as written: 0.41, not the 0.4099999964 a single-precision number turns into.
        let hundredths = |v: f32| (f64::from(v) * 100.0).round() / 100.0;
        let font = look.font.as_deref().unwrap_or("the editor's default font");
        let weight = look.weight.map_or_else(
            || if look.bold { " bold".into() } else { String::new() },
            |weight| {
                let names =
                    ["thin", "extra light", "light", "regular", "medium", "semibold", "bold", "extra bold", "black"];
                format!(" {}", names[usize::from(weight / 100).clamp(1, 9) - 1])
            },
        );
        let outline = look.outline.as_ref().map_or(String::new(), |(c, _)| format!(" with a {c} outline"));
        let width = look.outline.as_ref().map(|(_, w)| *w);
        let shadow = look.shadow.as_ref().map_or(String::new(), |s| {
            format!(
                ", a {} shadow at {:.0} %, blur {:.0} %, distance {:.0}, at {:.0}°",
                s.color,
                s.opacity * 100.0,
                s.blur,
                s.distance,
                s.angle
            )
        });
        let case = match look.letter_case {
            LetterCase::None => "",
            LetterCase::Upper => " in capitals",
            LetterCase::Lower => " in small letters",
            LetterCase::Title => " with each word capitalised",
        };
        let aligned = match look.align {
            TextAlign::Left => " lined up left",
            TextAlign::Center => "",
            TextAlign::Right => " lined up right",
        };
        let background = look.background.as_ref().map_or(String::new(), |b| {
            let corners = hundredths(look.box_radius);
            let round = if look.box_radius == BOX_RADIUS {
                String::new()
            } else {
                format!(" with corners {:.0} % of the size", corners * 100.0)
            };
            format!(", on a {b} box{round}")
        });
        let highlight = look.highlight.as_ref().map_or(String::new(), |h| format!(", the word being said in {h}"));
        let keywords = look.keywords.as_ref().map_or(String::new(), |k| {
            let which = match k.pick {
                Some(KeywordPick::Emphasis) => "numbers and words said louder",
                Some(KeywordPick::First) => "first word",
                Some(KeywordPick::Last) => "last word",
                Some(KeywordPick::Longest) => "longest word",
                None => "words marked by hand",
            };
            format!(", the {which} in {}", k.color)
        });
        let spacing: String = [("letter", look.letter_spacing), ("line", look.line_spacing)]
            .into_iter()
            .filter(|&(_, v)| hundredths(v) != 0.0)
            .map(|(what, v)| format!(", {what} spacing {:.0} % of the size", hundredths(v) * 100.0))
            .collect();
        let wide = width.map_or(String::new(), |w| format!(" {w} pixels wide"));
        let said = format!(
            "{font}{weight}{case}{aligned}, {} pixels, {}{outline}{wide}{shadow}{background}{highlight}{keywords}{spacing}",
            look.size, look.color
        );
        let at = out.find("Times in the examples").unwrap_or(out.len());
        out.insert_str(at, &format!("They are drawn in {said}, on a frame 1080 pixels across its shorter side. "));
        let mut style = serde_json::json!({"fontSize": look.size, "color": look.color, "bold": look.bold});
        if let Some(weight) = look.weight {
            style["fontWeight"] = weight.into();
        }
        if let Some(font) = &look.font {
            style["fontFamily"] = font.clone().into();
        }
        if let Some((color, width)) = &look.outline {
            style["strokeWidth"] = (*width).into();
            style["strokeColor"] = color.clone().into();
        } else {
            style["strokeWidth"] = 0.into();
        }
        if let Some(s) = &look.shadow {
            style["shadow"] = serde_json::json!({"color": s.color, "opacity": hundredths(s.opacity),
                "blur": hundredths(s.blur), "distance": hundredths(s.distance), "angle": hundredths(s.angle)});
        }
        for (key, value) in [("letterSpacing", look.letter_spacing), ("lineSpacing", look.line_spacing)] {
            if value != 0.0 {
                style[key] = hundredths(value).into();
            }
        }
        for (key, value) in [("background", &look.background), ("highlight", &look.highlight)] {
            if let Some(value) = value {
                style[key] = value.clone().into();
            }
        }
        if let Some(keywords) = &look.keywords {
            style["keywords"] = serde_json::json!(keywords);
        }
        if !look.letter_case.is_none() {
            style["letterCase"] = serde_json::json!(look.letter_case);
        }
        if !look.align.is_center() {
            style["align"] = serde_json::json!(look.align);
        }
        if look.background.is_some() && look.box_radius != BOX_RADIUS {
            style["boxRadius"] = hundredths(look.box_radius).into();
        }
        settings.push(("build_captions style".into(), style.to_string()));
        // Sizes move a little from video to video; only a real change of size or outline is a new choice.
        choices.push(Choice::number("Caption size", format!("{} pixels", look.size), look.size.into(), 2.0));
        let drawn = width.map_or("none".into(), |w| format!("{w} pixels"));
        choices.push(Choice::number("Outline", drawn, width.unwrap_or(0.0).into(), 1.0));
        choices.push(Choice::text(
            "Look",
            format!(
                "{font}{weight}{case}{aligned}, {}{outline}{shadow}{background}{highlight}{keywords}{spacing}",
                look.color
            ),
        ));
    }
    Some(Rule {
        title: "Captions",
        summary: format!("{most} words at most, {max_chars} characters at most, middle at {height}"),
        text: out,
        settings,
        choices,
        moments: examples,
    })
}

/// How most captions are drawn over every cut whose timeline says, by how many captions each has.
fn look(edits: &[Edit]) -> Option<CaptionLook> {
    let mut looks: Vec<(&CaptionLook, usize)> = Vec::new();
    for picture in edits.iter().map(|e| e.source.picture).filter(|p| p.caption_band.is_some()) {
        let Some(look) = &picture.look else { continue };
        match looks.iter_mut().find(|(l, _)| *l == look) {
            Some((_, n)) => *n += picture.captions.len(),
            None => looks.push((look, picture.captions.len())),
        }
    }
    let most = looks.iter().map(|(_, n)| *n).max()?;
    looks.into_iter().find(|(_, n)| *n == most).map(|(look, _)| look.clone())
}

/// The cut's recognised words of each caption, in order. Each caption takes about as many words
/// as it shows, as close as possible to when it is on screen: recognition times are a little off,
/// so placing every word on its own would split captions wrongly.
pub(super) fn caption_texts<'w>(captions: &[Caption], words: &'w [Word]) -> Vec<Vec<&'w Word>> {
    const SKIP: f64 = 0.4;
    const WRONG_COUNT: f64 = 0.5;
    let away = |w: &Word, c: &Caption| {
        let middle = (w.start_us + w.end_us) / 2;
        (c.start_us - middle).max(middle - c.end_us).max(0) as f64 / 1e6
    };
    let (m, n) = (captions.len(), words.len());
    let mut cost = vec![vec![f64::INFINITY; n + 1]; m + 1];
    let mut from = vec![vec![(0usize, 0usize); n + 1]; m + 1];
    cost[0][0] = 0.0;
    for j in 0..=m {
        for i in 0..=n {
            if i > 0 && cost[j][i - 1] + SKIP < cost[j][i] {
                cost[j][i] = cost[j][i - 1] + SKIP;
                from[j][i] = (j, i - 1);
            }
            if j == 0 {
                continue;
            }
            let shown = captions[j - 1].words;
            // A caption may also get none of the words, when recognition missed them.
            let near = shown.saturating_sub(1)..=(shown + 1).min(i);
            for take in std::iter::once(0).chain(near.filter(|&t| t > 0)) {
                let k = i - take;
                let c = cost[j - 1][k]
                    + words[k..i].iter().map(|w| away(w, &captions[j - 1])).sum::<f64>()
                    + WRONG_COUNT * take.abs_diff(shown) as f64;
                if c < cost[j][i] {
                    cost[j][i] = c;
                    from[j][i] = (j - 1, k);
                }
            }
        }
    }
    let mut out = vec![Vec::new(); m];
    let (mut j, mut i) = (m, n);
    while j > 0 || i > 0 {
        let (pj, pi) = from[j][i];
        if pj < j {
            out[pj] = words[pi..i].iter().collect();
        }
        (j, i) = (pj, pi);
    }
    out
}

/// Base framing and zoom changes, measured against the recording.
fn zoom(edits: &[Edit], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    let (mut scales, mut xs, mut ys) = (Vec::new(), Vec::new(), Vec::new());
    let mut minutes = 0.0;
    let (mut ins, mut outs, mut moves) = (Vec::new(), Vec::new(), Vec::new());
    let (mut in_scales, mut move_lengths, mut holds) = (Vec::new(), Vec::new(), Vec::new());
    let mut samples = Vec::new();
    let mut at_cut = 0;
    for edit in edits {
        let picture = edit.source.picture;
        if picture.framing.is_empty() {
            continue;
        }
        minutes += edit.source.alignment.cut_duration_us as f64 / 60e6;
        scales.extend(picture.framing.iter().map(|f| (f.scale * 1000.0).round() as i64));
        xs.extend(picture.framing.iter().map(|f| (f.x * 1000.0).round() as i64));
        ys.extend(picture.framing.iter().map(|f| (f.y * 1000.0).round() as i64));
        let in_cut = edit.cut_words();
        let said = |t: i64| {
            let words: Vec<&str> =
                in_cut.iter().filter(|w| w.0 >= t - 100_000).take(5).map(|w| w.2.text.trim()).collect();
            words.join(" ")
        };
        let pieces = &edit.source.alignment.pieces;
        samples.extend(picture.framing.iter().map(|f| {
            let piece = pieces.iter().position(|p| p.start_us <= f.time_us && f.time_us < p.end_us);
            (edit.index, piece, *f, said(f.time_us))
        }));
        for (k, z) in picture.zooms.iter().enumerate() {
            let line = |what: String| Example {
                source: edit.index,
                time_us: z.start_us,
                line: format!("{what} on \"{}\"", said(z.start_us)),
            };
            if z.start_us != z.end_us {
                move_lengths.push(z.end_us - z.start_us);
                let way = if z.to > z.from { "push in" } else { "pull out" };
                moves.push(line(format!(
                    "{way} from {:.2} to {:.2} over {}",
                    z.from,
                    z.to,
                    seconds(z.end_us - z.start_us)
                )));
            } else if z.to > z.from {
                in_scales.push((z.to * 1000.0).round() as i64);
                at_cut += usize::from(z.at_cut);
                if let Some(next) = picture.zooms.get(k + 1).filter(|n| n.to < n.from) {
                    holds.push(next.start_us - z.start_us);
                }
                let place = if z.at_cut { "at a cut" } else { "mid sentence" };
                ins.push(line(format!("zoom in {place} from {:.2} to {:.2}", z.from, z.to)));
            } else {
                let place = if z.at_cut { "at a cut" } else { "mid sentence" };
                outs.push(line(format!("zoom out {place} from {:.2} to {:.2}", z.from, z.to)));
            }
        }
    }
    if scales.len() < MIN_EXAMPLES || minutes <= 0.0 {
        return None;
    }
    let (scale, x, y) = (
        percentile(&scales, 0.5) as f32 / 1000.0,
        percentile(&xs, 0.5) as f32 / 1000.0,
        percentile(&ys, 0.5) as f32 / 1000.0,
    );
    let changes = ins.len() + outs.len() + moves.len();
    let (mut base, mut framed) = (Vec::new(), Vec::new());
    let mut held = std::collections::BTreeSet::new();
    for (source, piece, f, said) in &samples {
        if (f.scale - scale).abs() > 0.02 || said.is_empty() {
            continue;
        }
        let example = Example {
            source: *source,
            time_us: f.time_us,
            line: format!("scale {:.2}, x {:.3}, y {:.3} on \"{said}\"", f.scale, f.x, f.y),
        };
        // The framing is sampled every half second, so a piece of the cut held at the base
        // framing is one moment however long it plays.
        if piece.is_some_and(|p| held.insert((*source, p))) {
            framed.push(example.clone());
        }
        base.push(example);
    }
    let mut out = String::from(
        "## Zoom\n\nNuzky transform: scale 1 fits the recording, x and y move it by fractions of the frame. Times in the examples are in the finished cut.",
    );
    let mut settings = Vec::new();
    let mut choices = Vec::new();
    let mut summary = Vec::new();
    if base.len() >= MIN_EXAMPLES {
        let _ = write!(
            out,
            " Every clip of the recording is framed at scale {scale:.2}, x {x:.3}, y {y:.3} unless zoomed."
        );
        settings.push(("Base framing".into(), format!("scale {scale:.2}, x {x:.3}, y {y:.3}")));
        choices.push(Choice::number("Base scale", format!("{scale:.2}"), scale as f64, 0.02));
        choices.push(Choice::number("Base x", format!("{x:.3}"), x as f64, 0.01));
        choices.push(Choice::number("Base y", format!("{y:.3}"), y as f64, 0.01));
        summary.push(format!("framed at {scale:.2}"));
    }
    let _ =
        write!(out, " The zoom changes {changes} times, {:.1} per minute of finished video.", changes as f64 / minutes);
    if changes >= MIN_EXAMPLES {
        out.push_str(" Zoom even when the user does not ask for it.");
    }
    choices.push(Choice::text("Zoom unasked", if changes >= MIN_EXAMPLES { "yes" } else { "no" }));
    out.push_str("\n\n");
    if base.len() >= MIN_EXAMPLES {
        let _ = writeln!(out, "{}", say(&base));
    }
    if ins.len() >= MIN_EXAMPLES {
        let target = percentile(&in_scales, 0.5) as f32 / 1000.0;
        let _ = writeln!(
            out,
            "### Zoom ins\n\n{} instant zoom ins to a median scale of {target:.2}, {} of them at a cut. A zoom in lasts a median of {} before zooming back out. Split the clip where the sentence starts and set its scale.\n\n{}",
            ins.len(),
            percent(at_cut, ins.len()),
            seconds(percentile(&holds, 0.5)),
            say(&ins)
        );
        let rate = ins.len() as f64 / minutes;
        settings.push(("Zoom in".into(), format!("to scale {target:.2}, {rate:.1} per minute")));
        choices.push(Choice::number("Zoom in to", format!("{target:.2}"), target as f64, 0.02));
        choices.push(Choice::number("Zoom ins per minute", format!("{rate:.1}"), rate, 0.5));
        summary.push(format!("zooms in to {target:.2} {rate:.1} times a minute"));
    } else if !ins.is_empty() {
        out.push_str(&format!("Instant zoom ins: {} seen, too few for a rule.\n\n", ins.len()));
    }
    if outs.len() >= MIN_EXAMPLES {
        let _ = writeln!(
            out,
            "### Zoom outs\n\n{} instant zoom outs, back to the base framing.\n\n{}",
            outs.len(),
            say(&outs)
        );
    }
    if moves.len() >= MIN_EXAMPLES {
        let _ = writeln!(
            out,
            "### Slow moves\n\n{} gradual zooms lasting a median of {}. Use keyframes on the scale from the start to the end of the move.\n\n{}",
            moves.len(),
            seconds(percentile(&move_lengths, 0.5)),
            say(&moves)
        );
        let rate = moves.len() as f64 / minutes;
        settings.push(("Slow zoom moves".into(), format!("{rate:.1} per minute")));
        choices.push(Choice::number("Slow moves per minute", format!("{rate:.1}"), rate, 0.5));
        summary.push(format!("{rate:.1} slow moves a minute"));
    } else if !moves.is_empty() {
        out.push_str(&format!("Slow zoom moves: {} seen, too few for a rule.\n\n", moves.len()));
    }
    if summary.is_empty() {
        summary.push(format!("zoom changes {:.1} times a minute", changes as f64 / minutes));
    }
    let mut summary = summary.join(", ");
    summary[..1].make_ascii_uppercase();
    let moments = framed.into_iter().chain(ins).chain(outs).chain(moves).collect();
    Some(Rule { title: "Zoom", summary, text: out, settings, choices, moments })
}

/// Words recognition gets wrong, as the creator corrected them.
fn spelling(sources: &[Source], say: &dyn Fn(&[Example]) -> String) -> Option<Rule> {
    // The word itself: the punctuation around it goes with the sentence, and a word heard at the
    // start of a sentence is the same word.
    let bare = |w: &str| w.trim().trim_end_matches(['.', ',', '!', '?', ';', ':', '…']).to_owned();
    let mut found = Vec::new();
    for (index, source) in sources.iter().enumerate() {
        for c in source.corrections {
            let line = format!("\"{}\" corrected to \"{}\"", c.heard.trim(), c.text.trim());
            found.push((
                bare(&c.heard).to_lowercase(),
                bare(&c.text),
                Example { source: index, time_us: c.time_us, line },
            ));
        }
    }
    let mut left = std::collections::HashMap::new();
    for word in sources.iter().flat_map(|s| s.cut_words) {
        *left.entry(bare(&word.text).to_lowercase()).or_insert(0_usize) += 1;
    }
    // A corrected word reads its correction in the cut, which is not the word left as heard.
    for (_, text, _) in &found {
        if let Some(n) = left.get_mut(&text.to_lowercase()) {
            *n = n.saturating_sub(1);
        }
    }
    // The rule corrects a word wherever it is heard, so it takes only words misheard: corrected to
    // the same word every time and more often than left as heard. A word corrected for its
    // sentence, deleted or only capitalised would spoil every other sentence it is in.
    let misheard = |heard: &str, text: &str| {
        let fixes = found.iter().filter(|f| f.0 == heard);
        !text.is_empty()
            && text.to_lowercase() != heard
            && fixes.clone().all(|f| f.1.to_lowercase() == text.to_lowercase())
            && fixes.count() > left.get(heard).copied().unwrap_or(0)
    };
    let found: Vec<_> = found.iter().filter(|f| misheard(&f.0, &f.1)).collect();
    if found.len() < MIN_EXAMPLES {
        return None;
    }
    let mut rows: Vec<(String, String, usize)> = Vec::new();
    for (heard, text, _) in &found {
        match rows.iter_mut().find(|r| &r.0 == heard) {
            Some(row) => row.2 += 1,
            None => rows.push((heard.clone(), text.clone(), 1)),
        }
    }
    let examples: Vec<Example> = found.into_iter().map(|f| f.2.clone()).collect();
    rows.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)).then(a.1.cmp(&b.1)));
    let mut out = String::from(
        "## Spelling\n\nWords speech recognition gets wrong, as the creator corrected them. After transcribing, correct them with correct_words wherever they are heard. Times in the examples are in the finished cut.\n\n| Recognised | Should read | Times |\n|---|---|---|\n",
    );
    for (heard, text, times) in &rows {
        let _ = writeln!(out, "| {heard} | {text} | {times} |");
    }
    let _ = writeln!(out, "\n{}", say(&examples));
    let pairs: Vec<String> = rows.iter().map(|(heard, text, _)| format!("\"{heard}\" as \"{text}\"")).collect();
    let mut summary = format!("Write {}", pairs.iter().take(3).cloned().collect::<Vec<_>>().join(", "));
    if pairs.len() > 3 {
        let _ = write!(summary, " and {} more", pairs.len() - 3);
    }
    // A word each, so a change shows only the words it adds or drops.
    let mut choices: Vec<Choice> =
        rows.iter().map(|(heard, text, _)| Choice::text(&format!("\"{heard}\""), format!("\"{text}\""))).collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name).then(a.value.cmp(&b.value)));
    Some(Rule { title: "Spelling", summary, text: out, settings: Vec::new(), choices, moments: examples })
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end().ends_with(['.', '!', '?', '…'])
}

/// Up to SHOWN examples spread evenly over all of them.
fn spread(examples: &[Example]) -> Vec<&Example> {
    let mut sorted: Vec<&Example> = examples.iter().collect();
    sorted.sort_by_key(|e| (e.source, e.time_us));
    if sorted.len() <= SHOWN {
        return sorted;
    }
    (0..SHOWN).map(|i| sorted[i * (sorted.len() - 1) / (SHOWN - 1)]).collect()
}

/// The value below which `share` of the values lie, by the nearest rank.
pub(super) fn percentile(values: &[i64], share: f64) -> i64 {
    if values.is_empty() {
        return 0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    sorted[((sorted.len() - 1) as f64 * share).round() as usize]
}

pub(super) fn round_to(value: i64, step: i64) -> i64 {
    (value + step / 2) / step * step
}

pub(super) fn percent(part: usize, whole: usize) -> String {
    if whole == 0 { "0%".into() } else { format!("{:.0}%", part as f64 * 100.0 / whole as f64) }
}

pub(super) fn clock(us: i64) -> String {
    let tenths = us.max(0) / 100_000;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

pub(super) fn seconds(us: i64) -> String {
    format!("{:.1} s", us as f64 / 1e6)
}

pub(super) fn millis(us: i64) -> String {
    format!("{} ms", (us + 500) / 1000)
}

/// EDIT.md uses plain hyphens: dashes from recognised speech become hyphens too.
fn plain(text: &str) -> String {
    text.chars().map(|c| if matches!(c, '\u{2010}'..='\u{2015}' | '\u{2212}') { '-' } else { c }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Range;
    use crate::style::{Framing, Piece, ZoomChange};

    /// Sentences of a recording and whether the cut keeps them.
    const SENTENCES: &[(&str, bool)] = &[
        ("So today I want to", false),
        ("So today I want to show you my edit.", true),
        ("First I record it all", false),
        ("First I record it all in one take.", true),
        ("Um", false),
        ("Then I remove the", false),
        ("Then I remove the slips \u{2013} and pauses.", true),
        ("This is a side remark nobody needs.", false),
        ("Um so captions go on top.", true),
        ("Um", false),
        ("That is all for today.", true),
        ("Um", false),
        ("Follow me and leave a comment.", false),
    ];

    fn fixture() -> (Vec<Word>, Vec<Word>, Alignment, Picture) {
        recorded(SENTENCES)
    }

    /// A recording of `sentences`, the cut of those it keeps, and what the cut shows. The words after
    /// " | " in a kept sentence are cut.
    fn recorded(sentences: &[(&str, bool)]) -> (Vec<Word>, Vec<Word>, Alignment, Picture) {
        let (mut words, mut cut_words, mut pieces) = (Vec::new(), Vec::new(), Vec::new());
        let (mut t, mut c) = (500_000i64, 0i64);
        for &(text, kept) in sentences {
            let (played, cut) = text.split_once(" | ").unwrap_or((text, ""));
            let first = words.len();
            for w in played.split(' ') {
                words.push(Word { start_us: t, end_us: t + 300_000, text: w.into(), probability: 1.0 });
                t += 350_000;
            }
            let last = words.len();
            let (start, end) = (words[first].start_us - 50_000, words[last - 1].end_us + 50_000);
            for w in cut.split_whitespace() {
                words.push(Word { start_us: t, end_us: t + 300_000, text: w.into(), probability: 1.0 });
                t += 350_000;
            }
            if kept {
                let offset = start - c;
                cut_words.extend(words[first..last].iter().map(|w| Word {
                    start_us: w.start_us - offset,
                    end_us: w.end_us - offset,
                    ..w.clone()
                }));
                pieces.push(Piece { start_us: c, end_us: c + end - start, offset_us: offset });
                c += end - start;
            }
            t += 800_000;
        }
        let alignment = Alignment {
            pieces: pieces.clone(),
            matched: 1.0,
            cut_duration_us: c,
            cut_pauses: pieces
                .windows(2)
                .map(|p| Range { start_us: p[1].start_us - 60_000, end_us: p[1].start_us + 60_000 })
                .collect(),
            recording_pauses: vec![
                Range { start_us: 0, end_us: 500_000 },
                Range { start_us: 2_000_000, end_us: 2_800_000 },
            ],
        };
        let captions =
            (0..c / 500_000).map(|i| Caption { start_us: i * 500_000, end_us: (i + 1) * 500_000, words: 2 }).collect();
        // Every other piece is zoomed in to 1.3 at its cut.
        let scale = |p: usize| if p % 2 == 1 { 1.3 } else { 1.1 };
        let framing = pieces
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                [p.start_us + 200_000, p.end_us - 200_000].map(|t| Framing {
                    time_us: t,
                    scale: scale(i),
                    x: 0.0,
                    y: -0.03,
                })
            })
            .collect();
        let zooms = pieces
            .windows(2)
            .enumerate()
            .map(|(i, p)| ZoomChange {
                start_us: p[1].start_us,
                end_us: p[1].start_us,
                from: scale(i),
                to: scale(i + 1),
                at_cut: true,
            })
            .collect();
        (
            words,
            cut_words,
            alignment,
            Picture { skipped: None, captions, caption_band: Some((0.6, 0.66)), framing, zooms, look: None },
        )
    }

    fn learned() -> String {
        let (words, cut_words, alignment, picture) = fixture();
        let source = Source {
            recording: "talk.mov".into(),
            cut: "reel.mp4".into(),
            language: "en".into(),
            recording_us: 30_000_000,
            words: &words,
            cut_words: &cut_words,
            alignment: &alignment,
            picture: &picture,
            places: None,
            corrections: &[],
        };
        learn(&[source])
    }

    #[test]
    fn sorts_what_the_creator_cut_and_shows_every_rule_on_its_moments() {
        let doc = learned();
        assert!(
            doc.contains("### Restarted sentences\n\nAn attempt at a sentence that the creator then said again: 3 cut"),
            "{doc}"
        );
        assert!(doc.contains("The creator kept the latest attempt 3 of 3 times. Cut every earlier attempt"), "{doc}");
        assert!(doc.contains("Of 7 sentences said only once, the creator kept 5 (71%)."), "{doc}");
        assert!(
            doc.contains("cut \"First I record it all\", kept the retake \"First I record it all in one take.\""),
            "{doc}"
        );
        assert!(doc.contains("| um | 4 | 3 (75%) |"), "{doc}");
        assert!(doc.contains("### Filler sounds"), "{doc}");
        assert!(doc.contains("- Dropped passages, 1 seen: cut \"This is a side remark nobody needs.\""), "{doc}");
        assert!(
            doc.contains("### Closing calls to action\n\nAsking viewers to comment, follow or share near the end: the creator cut 1 of 1. Cut them unless the user asks for one.\n\n- 0:31.1 cut \"Follow me and leave a comment.\" (2.0 s)\n"),
            "{doc}"
        );
        assert!(doc.contains("| build_captions max_words | 2 |"), "{doc}");
        assert!(doc.contains("| Base framing | scale 1.10, x 0.000, y -0.030 |"), "{doc}");
        assert!(doc.contains("4 cuts"), "{doc}");
        // Every rule shows at least three moments, or one for what a video has once; only the
        // overview sections show none.
        let overview = ["# Settings", "# What gets cut", "# Seen too rarely for a rule"];
        let once = ["## Closing calls to action", "## Talk before the start", "## Talk after the end"];
        for section in doc.split("\n#").skip(1).filter(|s| !overview.iter().any(|o| s.starts_with(o))) {
            let examples = section.lines().filter(|l| l.starts_with("- ")).count();
            let least = if once.iter().any(|o| section.starts_with(o)) { 1 } else { MIN_EXAMPLES };
            assert!(examples >= least, "too few examples in {section}");
        }
    }

    /// What videos teach that end on these sentences instead of the call to action, each with
    /// whether the cut keeps it.
    fn ending_on(endings: &[(&str, bool)]) -> Learned {
        let videos: Vec<_> = endings
            .iter()
            .map(|&ending| {
                let mut sentences = SENTENCES.to_vec();
                *sentences.last_mut().unwrap() = ending;
                recorded(&sentences)
            })
            .collect();
        let sources: Vec<Source> = videos
            .iter()
            .enumerate()
            .map(|(i, (words, cut_words, alignment, picture))| Source {
                recording: format!("talk{i}.mov"),
                cut: format!("reel{i}.mp4"),
                language: "en".into(),
                recording_us: 30_000_000,
                words,
                cut_words,
                alignment,
                picture,
                places: None,
                corrections: &[],
            })
            .collect();
        super::learned(&sources)
    }

    /// What videos ending on a call to action teach: `cut` of them cut it, `kept` kept it.
    fn calls_to_action(cut: usize, kept: usize) -> Learned {
        let call = "Follow me and leave a comment.";
        let endings: Vec<_> = (0..cut + kept).map(|i| (call, i >= cut)).collect();
        ending_on(&endings)
    }

    fn call_rule(learned: &Learned) -> Option<Rule> {
        learned.rules.iter().find(|r| r.title == "Closing calls to action").cloned()
    }

    #[test]
    fn a_call_to_action_is_learned_from_one_video_and_the_creator_mostly_cutting_or_keeping_decides() {
        let cut = call_rule(&calls_to_action(1, 0)).expect("cut once is a rule");
        assert!(cut.text.contains("the creator cut 1 of 1. Cut them unless the user asks for one."), "{}", cut.text);
        assert_eq!(cut.summary, "Cut closing calls to action");

        let kept = call_rule(&calls_to_action(0, 1)).expect("kept once is a rule");
        assert!(
            kept.text.contains("the creator kept 1 of 1. Keep them unless the user asks to cut them.\n\n- 0:31.1 kept \"Follow me and leave a comment.\"\n"),
            "{}",
            kept.text
        );
        assert_eq!(kept.summary, "Keep closing calls to action");
        assert_eq!(kept.moments.len(), 1);

        // A minority of cuts never says to cut them.
        let mostly_kept = call_rule(&calls_to_action(3, 9)).expect("kept 9 of 12 is a rule");
        assert!(mostly_kept.text.contains("the creator kept 9 of 12. Keep them"), "{}", mostly_kept.text);
        assert!(!mostly_kept.text.contains("Cut them"), "{}", mostly_kept.text);
        assert_eq!(mostly_kept.moments.len(), 12);

        // Learning that flips the choice suggests a change; more of the same does not.
        assert!(!Rule::same(&cut.choices, &kept.choices));
        assert!(Rule::same(&kept.choices, &mostly_kept.choices));

        // Kept as often as cut withdraws an accepted keep or cut: the guide's default applies.
        let even = call_rule(&calls_to_action(1, 1)).expect("kept as often as cut is a rule");
        assert!(
            even.text.contains("the creator cut 1 and kept 1, so there is no clear preference and the guide's default applies. Cut them unless the user asks for one."),
            "{}",
            even.text
        );
        assert_eq!(even.choices, vec![Choice::text("Closing calls to action", "mixed")]);
        assert!(!Rule::same(&cut.choices, &even.choices));
        assert!(!Rule::same(&kept.choices, &even.choices));
    }

    #[test]
    fn an_ordinary_closing_sentence_kept_is_no_call_to_action() {
        for ending in [
            "I like how it turned out.",
            "This will save you hours.",
            "Teď už máš všechno uložené.",
            "A právě na to odkazuje tahle studie.",
        ] {
            let learned = ending_on(&[(ending, true)]);
            assert!(call_rule(&learned).is_none(), "{ending}: {}", learned.document());
            assert!(!learned.document().contains("Closing calls to action"), "{ending}: {}", learned.document());
        }
    }

    #[test]
    fn a_sentence_whose_call_was_cut_counts_as_cut_only() {
        let learned =
            ending_on(&[("That's everything you need to make the perfect pasta, | so follow me for more.", true)]);
        let rule = call_rule(&learned).expect("a cut call is a rule");
        assert!(rule.text.contains("the creator cut 1 of 1. Cut them unless the user asks for one."), "{}", rule.text);
        assert_eq!(rule.moments.len(), 1);
        assert!(rule.moments[0].line.starts_with("cut \"so follow me for more.\""), "{:?}", rule.moments);
    }

    #[test]
    fn spelling_takes_only_misheard_words() {
        let (words, mut cut_words, alignment, picture) = fixture();
        for text in ["there", "their"] {
            cut_words.push(Word { start_us: 29_000_000, end_us: 29_200_000, text: text.into(), probability: 1.0 });
        }
        let fix = |heard: &str, text: &str| Correction { time_us: 1_000_000, heard: heard.into(), text: text.into() };
        let corrections = [
            fix("grogbot", "Grokbot."),
            fix("Grogbot", "Grokbot"),
            fix("grogbot", "grokbot"),
            // Their only "their" in the cut is the correction of "they're".
            fix("their", "there"),
            fix("they're", "their"),
            fix("nahrane", "na hraně"),
            fix("A", "a"),
            fix("bota", ""),
            fix("se", "sám"),
            fix("se", "jsem"),
            fix("se", "sám"),
            // Heard and kept in the cut elsewhere.
            fix("I", "we"),
        ];
        let source = Source {
            recording: "talk.mov".into(),
            cut: "reel.mp4".into(),
            language: "cs".into(),
            recording_us: 30_000_000,
            words: &words,
            cut_words: &cut_words,
            alignment: &alignment,
            picture: &picture,
            places: None,
            corrections: &corrections,
        };
        let rule = spelling(&[source], &|_| String::new()).expect("three misheard words are a rule");
        assert_eq!(
            rule.summary,
            r#"Write "grogbot" as "Grokbot", "nahrane" as "na hraně", "their" as "there" and 1 more"#
        );
        let choices: Vec<_> = rule.choices.iter().map(|c| (c.name.as_str(), c.value.as_str())).collect();
        assert_eq!(
            choices,
            [
                (r#""grogbot""#, r#""Grokbot""#),
                (r#""nahrane""#, r#""na hraně""#),
                (r#""their""#, r#""there""#),
                (r#""they're""#, r#""their""#)
            ]
        );
        assert_eq!(rule.moments.len(), 6);
    }

    #[test]
    fn a_recording_without_recognised_speech_still_gives_a_file() {
        let (_, _, alignment, picture) = fixture();
        let source = Source {
            recording: "room.mov".into(),
            cut: "reel.mp4".into(),
            language: "en".into(),
            recording_us: 30_000_000,
            words: &[],
            cut_words: &[],
            alignment: &alignment,
            picture: &picture,
            places: None,
            corrections: &[],
        };
        assert!(learn(&[source]).starts_with("# Editing style"));
    }

    #[test]
    fn long_captions_set_their_own_limit_and_an_unseen_picture_is_named() {
        let (words, cut_words, alignment, mut picture) = fixture();
        picture.captions.iter_mut().for_each(|c| c.words = 5);
        let source = |picture| Source {
            recording: "talk.mov".into(),
            cut: "reel.mp4".into(),
            language: "en".into(),
            recording_us: 30_000_000,
            words: &words,
            cut_words: &cut_words,
            alignment: &alignment,
            picture,
            places: None,
            corrections: &[],
        };
        let doc = learn(&[source(&picture)]);
        assert!(doc.contains("| build_captions max_words | 5 |"), "{doc}");
        let unseen = Picture { skipped: Some("too long".into()), ..Picture::default() };
        let doc = learn(&[source(&unseen)]);
        assert!(doc.contains("- Captions and zoom not measured in reel.mp4 (too long)"), "{doc}");
        assert!(!doc.contains("none found") && !doc.contains("## Captions"), "{doc}");
    }

    #[test]
    fn a_caption_size_a_little_off_is_the_same_look_and_spacing_is_part_of_it() {
        let (words, cut_words, alignment, picture) = fixture();
        let captions = |look: CaptionLook| {
            let picture = Picture { look: Some(look), ..picture.clone() };
            let source = Source {
                recording: "talk.mov".into(),
                cut: "reel.mp4".into(),
                language: "en".into(),
                recording_us: 30_000_000,
                words: &words,
                cut_words: &cut_words,
                alignment: &alignment,
                picture: &picture,
                places: None,
                corrections: &[],
            };
            super::learned(&[source]).rules.into_iter().find(|r| r.title == "Captions").unwrap()
        };
        let reel = CaptionLook {
            font: None,
            size: 90.0,
            color: "#ffffff".into(),
            bold: true,
            weight: None,
            outline: Some(("#000000".into(), 7.5)),
            shadow: None,
            letter_spacing: 0.0,
            line_spacing: 0.0,
            background: None,
            highlight: None,
            keywords: None,
            letter_case: LetterCase::None,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
        };
        let accepted = captions(reel.clone()).choices;
        let same = |look: CaptionLook| Rule::same(&accepted, &captions(look).choices);
        assert!(same(CaptionLook { size: 90.5, outline: Some(("#000000".into(), 8.0)), ..reel.clone() }));
        assert!(!same(CaptionLook { size: 120.0, ..reel.clone() }), "a larger size is a change");
        assert!(!same(CaptionLook { outline: Some(("#000000".into(), 12.0)), ..reel.clone() }));
        assert!(!same(CaptionLook { outline: None, ..reel.clone() }), "no outline is a change");
        assert!(!same(CaptionLook { color: "#ffe14d".into(), ..reel.clone() }));
        let spaced = captions(CaptionLook { letter_spacing: 0.05, line_spacing: 0.2, ..reel.clone() });
        assert!(!Rule::same(&accepted, &spaced.choices), "spacing alone is a change");
        assert!(
            spaced.text.contains("letter spacing 5 % of the size, line spacing 20 % of the size"),
            "{}",
            spaced.text
        );
        let boxed = CaptionLook {
            background: Some("#000000b3".into()),
            align: TextAlign::Left,
            box_radius: 0.0,
            ..reel.clone()
        };
        let boxed = captions(boxed);
        assert!(!Rule::same(&accepted, &boxed.choices), "a box lined up left is a change");
        assert!(
            boxed.text.contains("lined up left") && boxed.text.contains("box with corners 0 % of the size"),
            "{}",
            boxed.text
        );
        let (_, style) = boxed.settings.iter().find(|(key, _)| key == "build_captions style").unwrap();
        let style: serde_json::Value = serde_json::from_str(style).unwrap();
        assert_eq!(
            (&style["align"], &style["boxRadius"]),
            (&serde_json::json!("left"), &serde_json::json!(0.0)),
            "{style}"
        );
    }

    #[test]
    fn the_same_input_gives_the_same_file_without_dashes() {
        let doc = learned();
        assert_eq!(doc, learned());
        assert!(doc.contains("the slips - and pauses."), "{doc}");
        assert!(!doc.chars().any(|c| matches!(c, '\u{2010}'..='\u{2015}' | '\u{2212}')), "{doc}");
    }
}
