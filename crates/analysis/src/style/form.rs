//! Sets what a learned rule tells the agent to do apart from what it was learned from. Learning measures a rule and
//! writes both in one text; `split` turns that text, also one an older Nuzky wrote into EDIT.md, into the instruction
//! that stands among the rules and the evidence that goes to the end of the file.

use super::learn::Choice;

/// A learned rule in the form EDIT.md keeps it in.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// What to do, without the heading. None when nothing the rule says holds, so it goes.
    pub does: Option<String>,
    /// What it was learned from, without a heading.
    pub evidence: String,
    pub settings: Vec<(String, String)>,
    /// The choices left, where the split drops some of what was learned.
    pub choices: Option<Vec<Choice>>,
}

/// A correction seen fewer times than this may be a slip of one sentence, so it is no rule.
pub const MIN_CORRECTIONS: usize = 2;

/// The words `text` shows, without characters that draw nothing: a word merged into its neighbour is kept as a
/// zero-width space.
pub fn visible(text: &str) -> String {
    text.chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}'))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)? + start.len()..];
    Some(rest[..rest.find(end)?].trim())
}

/// The sentence starting with `start`, to its full stop.
fn sentence<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let rest = &text[text.find(start)?..];
    let end = rest.find(". ").map(|at| at + 1).into_iter().chain(rest.find(".\n").map(|at| at + 1)).min();
    Some(rest[..end.unwrap_or(rest.trim_end().len())].trim())
}

/// The part of `text` under the subheading, and `text` without a change when there is none.
fn under<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let rest = &text[text.find(heading)? + heading.len()..];
    Some(rest.find("\n### ").map_or(rest, |end| &rest[..end]))
}

fn setting<'a>(settings: &'a [(String, String)], name: &str) -> Option<&'a str> {
    settings.iter().find(|(row, _)| row == name).map(|(_, value)| value.as_str())
}

/// Settings rows that only repeat what the rule says in words: no tool reads them.
const ONLY_SAID: &[&str] =
    &["Filler words to cut", "Speech speed", "Cuts per minute", "Base framing", "Zoom in", "Slow zoom moves"];

/// Splits `body`, the text learning writes for the rule `title` without its heading. None for a text it did not
/// write, such as one split before or one the creator changed, which stays as it is.
pub fn split(title: &str, body: &str, settings: &[(String, String)]) -> Option<Split> {
    let body = body.trim();
    let mut rows: Vec<(String, String)> =
        settings.iter().filter(|(name, _)| !ONLY_SAID.contains(&name.as_str())).cloned().collect();
    let mut choices = None;
    let mut evidence = body.to_owned();
    let does = match title {
        "Sentences said once" if body.contains("sentences said only once, the creator kept") => {
            "When unsure whether to cut a sentence said only once, keep it.".to_owned()
        }
        "Restarted sentences" if body.contains("The creator kept the latest attempt") => {
            let longer = if body.contains("even when an earlier attempt is longer") {
                ", even when an earlier one is longer or more complete"
            } else {
                ""
            };
            format!(
                "When a sentence is said again, cut every earlier attempt, also half sentences that trail off, and keep the latest{longer}."
            )
        }
        "Repeats of something already kept" if body.contains("Here the earlier take was kept") => {
            "Cut something said again after a take of it was already kept.".to_owned()
        }
        "Dropped passages" if body.contains("said only once and still cut") => {
            "Leave out side remarks and points the video does not need: weigh every sentence against the point of the video."
                .to_owned()
        }
        "Slips and stray words" if body.contains("that are not part of the sentence:") => {
            "Cut one to three stray words between kept speech that are not part of the sentence.".to_owned()
        }
        "Filler sounds" if body.contains("Sounds without meaning:") => "Cut sounds without meaning.".to_owned(),
        "Talk before the start" if body.contains("Anything before the first kept sentence:") => {
            "Start at the first real sentence.".to_owned()
        }
        "Talk after the end" if body.contains("Anything after the last kept sentence:") => {
            "End on the last point made.".to_owned()
        }
        "Closing calls to action" if body.contains("near the end: the creator") => {
            if body.contains("Keep them unless") {
                "Keep a closing call to comment, follow or share unless the user asks to cut it."
            } else if body.contains("no clear preference") {
                "The creator has no clear preference: cut a closing call to comment, follow or share unless the user asks for one."
            } else {
                "Cut a closing call to comment, follow or share unless the user asks for one."
            }
            .to_owned()
        }
        "Filler words" if body.contains("| Word | Heard | Cut |") => {
            let (mut cut, mut keep) = (Vec::new(), Vec::new());
            for [word, _, share] in table(body) {
                let share: f64 = between(&share, "(", "%")?.parse().ok()?;
                if share > 50.0 { &mut cut } else { &mut keep }.push(word);
            }
            let said = |verb: &str, words: &[String]| {
                (!words.is_empty()).then(|| format!("{verb} these filler words: {}.", words.join(", ")))
            };
            [said("Cut", &cut), said("Keep", &keep)].into_iter().flatten().collect::<Vec<_>>().join(" ")
        }
        "Pauses" if body.contains("The recording had") => {
            let longest = between(body, "Shorten every pause longer than ", " to that length")?;
            format!(
                "Shorten pauses longer than about {longest}. Nuzky does it by the length in Settings when shorten_pauses_us is left out, and leaves a little more after a sentence than inside one."
            )
        }
        "Pace" if body.contains("sentences the cut kept whole") => sentence(body, "Play kept speech at")?.to_owned(),
        // A pace of older versions, which only compared how fast sentences are.
        "Pace" if body.contains("Sentences the cut kept whole got faster like this") => return Some(gone(body)),
        "Cuts" if body.contains("per minute of finished video. Pieces of the recording last") => {
            let rate = between(body, " cuts, ", " per minute")?;
            format!("About {rate} cuts per minute come out of the rules here. It is no goal: never cut only to reach it.")
        }
        "Captions" if body.contains(" captions, ") && body.contains("One word: ") => {
            let place = between(body, "They sit with their middle at ", ". ")?;
            if let Some(y) = between(place, "(transform y ", ")")
                && y.parse::<f32>().is_ok_and(|y| (-0.45..=0.45).contains(&y))
                && setting(&rows, "build_captions y").is_none()
            {
                rows.push(("build_captions y".to_owned(), y.to_owned()));
            }
            let look = sentence(body, "They are drawn in ").map_or(String::new(), |look| format!(" {look}"));
            format!(
                "Nuzky takes how many words a caption has, its look and its place from Settings when you leave them out. Captions sit with their middle at {place}.{look}"
            )
        }
        "Zoom" if body.contains("transform: scale 1 fits the recording") => {
            let mut does = String::from("Scale 1 fits the recording, x and y move it by fractions of the frame.");
            let framed = "Every clip of the recording is framed at ";
            let base = between(body, framed, " unless zoomed.");
            if let Some(base) = base {
                does.push_str(&format!(" Frame every clip of the recording at {base} unless zoomed."));
            }
            if body.contains("Zoom even when the user does not ask for it.") {
                does.push_str(" Zoom even when the user does not ask for it.");
            }
            let mut moves = Vec::new();
            if let Some(ins) = under(body, "### Zoom ins") {
                let to = between(ins, "to a median scale of ", ",")?;
                let hold = between(ins, "A zoom in lasts a median of ", " before").filter(|hold| *hold != "0.0 s");
                let back = hold.map_or(String::new(), |hold| format!(", and back out after about {hold}"));
                let rate = setting(settings, "Zoom in").and_then(|row| between(row, ", ", " per minute"));
                let often = rate.map_or(String::new(), |rate| format!(", about {rate} times a minute"));
                moves.push(format!(
                    "- Zoom in at a cut to scale {to}{often}{back}. Split the clip where the sentence starts and set its scale."
                ));
                let scale = base.and_then(|base| between(base, "scale ", ",")).and_then(|scale| scale.parse::<f64>().ok());
                if let (Some(rate), Some(scale), Ok(to)) = (rate, scale, to.parse::<f64>())
                    && setting(&rows, "Punch in").is_none()
                    && to / scale >= 1.03
                {
                    // Punching in multiplies the scale the clip has.
                    rows.push(("Punch in".to_owned(), format!("{:.2}x, {rate} per minute", to / scale)));
                }
            }
            if let Some(slow) = under(body, "### Slow moves") {
                let length = between(slow, "lasting a median of ", ". ")?;
                let rate = setting(settings, "Slow zoom moves").and_then(|row| row.strip_suffix(" per minute"));
                let often = rate.map_or(String::new(), |rate| format!(" about {rate} times a minute"));
                moves.push(format!(
                    "- Zoom slowly{often}, over about {length}, with keyframes on the scale at the start and the end of the move."
                ));
            }
            if !moves.is_empty() {
                does.push_str("\n\n");
                does.push_str(&moves.join("\n"));
            }
            for heading in ["Zoom ins", "Zoom outs", "Slow moves"] {
                evidence = evidence.replace(&format!("### {heading}\n"), &format!("{heading}:\n"));
            }
            does
        }
        "Spelling" if body.contains("as the creator corrected them") => {
            let all: Vec<[String; 3]> = table(body).collect();
            let kept: Vec<&[String; 3]> = all
                .iter()
                .filter(|[heard, text, times]| {
                    times.parse::<usize>().is_ok_and(|n| n >= MIN_CORRECTIONS)
                        && !visible(text).is_empty()
                        && text.to_lowercase() != heard.to_lowercase()
                        && all.iter().filter(|other| other[0] == *heard).count() == 1
                })
                .collect();
            if kept.is_empty() {
                return Some(Split { choices: Some(Vec::new()), ..gone(body) });
            }
            choices = Some(spelled(kept.iter().map(|[heard, text, _]| (heard.as_str(), text.as_str()))));
            let examples = body.lines().filter(|line| {
                between(line, "\"", "\" corrected to").is_some_and(|heard| {
                    let heard = heard.trim_end_matches(['.', ',', '!', '?', ';', ':', '…']).to_lowercase();
                    kept.iter().any(|row| row[0] == heard)
                })
            });
            evidence = format!(
                "Corrected at least {MIN_CORRECTIONS} times, always the same way. Times in the examples are in the finished cut.\n\n{}",
                examples.collect::<Vec<_>>().join("\n")
            );
            let rows: Vec<String> =
                kept.iter().map(|[heard, text, times]| format!("| {heard} | {text} | {times} |")).collect();
            format!(
                "Speech recognition mishears these words. Correct one with correct_words where the sentence means it, and leave it where it makes sense as heard.\n\n| Recognised | Should read | Times |\n|---|---|---|\n{}",
                rows.join("\n")
            )
        }
        _ => return None,
    };
    Some(Split { does: Some(does), evidence: evidence.trim().to_owned(), settings: rows, choices })
}

fn gone(body: &str) -> Split {
    Split { does: None, evidence: body.to_owned(), settings: Vec::new(), choices: None }
}

/// A choice for each corrected word, so a change shows only the words it adds or drops.
pub(super) fn spelled<'a>(rows: impl Iterator<Item = (&'a str, &'a str)>) -> Vec<Choice> {
    let mut choices: Vec<Choice> =
        rows.map(|(heard, text)| Choice::text(&format!("\"{heard}\""), format!("\"{text}\""))).collect();
    choices.sort_by(|a, b| a.name.cmp(&b.name).then(a.value.cmp(&b.value)));
    choices
}

/// The rows of the first table with three columns.
fn table(body: &str) -> impl Iterator<Item = [String; 3]> {
    body.lines().filter(|line| line.starts_with('|')).skip(2).filter_map(|line| {
        let cells: Vec<String> =
            line.trim().trim_start_matches('|').trim_end_matches('|').split('|').map(|c| c.trim().to_owned()).collect();
        cells.try_into().ok()
    })
}
