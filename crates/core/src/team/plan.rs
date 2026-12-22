//! What the first agent hands over to the others. It works in the open project as the panel's agent always does, makes
//! what all of them share, and ends its reply with a plan in a fenced block, which the panel never shows.

use nuzky_agent::Message;
use nuzky_engine::Project;
use nuzky_engine::edit::{MAIN_TRACK, TimeRange};
use serde::{Deserialize, Serialize};

const FENCE: &str = "```nuzky-plan";
pub const MOST_AGENTS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// The agents share one video.
    Split,
    /// Each agent makes its own version of it.
    Looks,
}

/// What the user chose beside the message.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Ask {
    pub agents: usize,
    pub mode: Mode,
}

/// One agent's share: a look, or a part of the work.
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub name: String,
    /// What sets a look apart, in a few words for the user to choose by.
    pub about: String,
    pub task: String,
    /// The part of the timeline that is its to change; None is all of it.
    pub range: Option<TimeRange>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// What makes the parts look like one author's work.
    pub style: String,
    pub shares: Vec<Share>,
}

#[derive(Deserialize)]
struct Written {
    #[serde(default)]
    style: String,
    #[serde(default, alias = "looks", alias = "parts")]
    shares: Vec<WrittenShare>,
}

#[derive(Deserialize)]
struct WrittenShare {
    #[serde(default)]
    name: String,
    #[serde(default)]
    about: String,
    #[serde(default, alias = "direction")]
    task: String,
    from_us: Option<i64>,
    to_us: Option<i64>,
}

/// Takes the plan out of the words an agent streams.
#[derive(Default)]
pub struct Reader {
    held: String,
    plan: Option<String>,
    inside: bool,
}

impl Reader {
    /// The part of `text` the user reads; the end of it may wait for what follows.
    pub fn read(&mut self, text: &str) -> String {
        self.held.push_str(text);
        let mut shown = String::new();
        loop {
            if self.inside {
                let Some(end) = self.held.find("\n```") else { return shown };
                self.plan = Some(self.held[..end].to_owned());
                self.held.drain(..end + 4);
                self.inside = false;
            } else if let Some(start) = self.held.find(FENCE) {
                shown.push_str(&self.held[..start]);
                self.held.drain(..start + FENCE.len());
                self.inside = true;
            } else {
                let kept = (1..FENCE.len()).rev().find(|&n| self.held.ends_with(&FENCE[..n])).unwrap_or(0);
                shown.extend(self.held.drain(..self.held.len() - kept));
                return shown;
            }
        }
    }

    /// What was held back at the end of the reply, and the plan. One cut short of its closing fence still counts.
    pub fn finish(&mut self) -> (String, Option<String>) {
        let held = std::mem::take(&mut self.held);
        if std::mem::take(&mut self.inside) { (String::new(), Some(held)) } else { (held, self.plan.take()) }
    }
}

fn short(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

/// Looks far enough apart to tell at a glance, for a first agent that wrote no plan.
const LOOKS: [(&str, &str, &str); MOST_AGENTS] = [
    (
        "Bold headline",
        "Huge capitals, hard cuts",
        "Huge condensed capitals, one strong accent colour taken from the footage, hard cuts and quick, snappy motion.",
    ),
    (
        "Quiet editorial",
        "Calm magazine page, slow moves",
        "A calm magazine page: a serif face, plenty of empty space, thin lines, two muted colours and slow, soft moves.",
    ),
    (
        "Paper cut-out",
        "Torn paper, bright colours",
        "Flat shapes with torn edges, bright contrasting colours, slightly turned labels and stepped, handmade motion.",
    ),
    (
        "Clean diagram",
        "Charts and icons on a grid",
        "Explains with simple charts, icons and labels in a rounded sans serif on solid plates, everything aligned to one grid.",
    ),
    (
        "Dark cinema",
        "Warm light in the dark",
        "Deep dark plates with warm light, large thin type behind or beside the speaker and long, smooth camera-like moves.",
    ),
];

/// The plan `written` holds, made to fit the video and the number of agents, so a sloppy or missing one still works.
pub fn plan(written: Option<&str>, ask: Ask, project: &Project) -> Plan {
    let written = written
        .and_then(|text| {
            let (start, end) = (text.find('{')?, text.rfind('}')?);
            serde_json::from_str::<Written>(text.get(start..=end)?)
                .map_err(|error| log::warn!("The first agent's plan does not read: {error}"))
                .ok()
        })
        .unwrap_or(Written { style: String::new(), shares: Vec::new() });
    let mut shares: Vec<Share> = written
        .shares
        .into_iter()
        .filter(|share| !share.task.trim().is_empty())
        .take(ask.agents)
        .map(|share| Share {
            name: short(&share.name, 40),
            about: short(&share.about, 90),
            task: short(&share.task, 1200),
            range: match (share.from_us, share.to_us) {
                (Some(start_us), Some(end_us)) if ask.mode == Mode::Split && end_us > start_us => {
                    Some(TimeRange { start_us, end_us })
                }
                _ => None,
            },
        })
        .collect();
    match ask.mode {
        Mode::Looks => {
            for (name, about, task) in LOOKS {
                if shares.len() < ask.agents && !shares.iter().any(|share| share.name == name) {
                    shares.push(Share { name: name.into(), about: about.into(), task: task.into(), range: None });
                }
            }
        }
        Mode::Split => parts(&mut shares, ask.agents, project),
    }
    for (i, share) in shares.iter_mut().enumerate() {
        if share.name.is_empty() {
            share.name = match ask.mode {
                Mode::Looks => format!("Look {}", i + 1),
                Mode::Split => format!("Part {}", i + 1),
            };
        }
    }
    Plan { style: short(&written.style, 2000), shares }
}

/// Makes the parts cover the whole video once: in order, end to end, and starting at a cut where one is near, so no
/// clip belongs to two agents.
fn parts(shares: &mut Vec<Share>, agents: usize, project: &Project) {
    let duration = project.duration_us();
    let timed = shares.iter().filter(|share| share.range.is_some()).count();
    // Only one agent can have the whole video: what two did to it at once would not fit together.
    let mut whole = false;
    shares.retain(|share| share.range.is_some() || !std::mem::replace(&mut whole, true));
    if timed == 0 || shares.len() < agents {
        let sound = shares.iter().find(|share| share.range.is_none()).cloned().unwrap_or(Share {
            name: "Captions, music".into(),
            about: String::new(),
            task: "A look for all captions that fits the style, and music under the whole video. No graphics.".into(),
            range: None,
        });
        let pictures = agents.saturating_sub(usize::from(agents > 2)).max(1) as i64;
        shares.clear();
        shares.extend((0..pictures).map(|i| {
            Share {
            name: String::new(),
            about: String::new(),
            task: "The graphics, titles and zooms of your part of the video, with the sound effects that go with them."
                .into(),
            range: Some(TimeRange { start_us: duration * i / pictures, end_us: duration * (i + 1) / pictures }),
        }
        }));
        if agents > 2 {
            shares.push(sound);
        }
    }
    let cuts: Vec<i64> =
        project.tracks.iter().filter(|t| t.id == MAIN_TRACK).flat_map(|t| &t.clips).map(|c| c.start_us).collect();
    shares.sort_by_key(|share| share.range.map_or(i64::MAX, |range| range.start_us));
    let last = shares.iter().filter(|share| share.range.is_some()).count();
    let mut from = 0;
    for (i, share) in shares.iter_mut().enumerate().take(last) {
        let Some(range) = &mut share.range else { continue };
        let wanted = range.end_us.clamp(from, duration);
        // Only as far as leaves each part about as long as planned.
        let reach = ((wanted - from) / 4).min(3_000_000);
        let near = cuts.iter().copied().filter(|cut| *cut > from).min_by_key(|cut| (cut - wanted).abs());
        let end = match near {
            _ if i + 1 == last => duration,
            Some(cut) if (cut - wanted).abs() <= reach => cut,
            _ => wanted,
        };
        *range = TimeRange { start_us: from, end_us: end };
        from = end;
        let clock = |us: i64| format!("{}:{:02}", us / 60_000_000, us / 1_000_000 % 60);
        if share.name.is_empty() {
            share.name = format!("Graphics {}–{}", clock(range.start_us), clock(range.end_us));
        }
    }
    shares.retain(|share| share.range.is_none_or(|range| range.end_us > range.start_us));
}

/// Added to the user's message for the first agent.
pub fn first_prompt(ask: Ask) -> String {
    let n = ask.agents;
    let shared = "Make now only what they all build on: the transcript, the cut, the format and plain captions, as far as the user's message asks for them, in the project as usual. Leave graphics, titles, zooms, effects, music and sound effects to them, change nothing when there is nothing to share, and do not export. Read the guide's topics they will need, such as motion-graphics, in the same step as yours, as they know what you read. When you must ask the user first, use suggest_options and write no plan.";
    match ask.mode {
        Mode::Looks => format!(
            "[Nuzky] The user wants {n} versions of this video to choose from, each with a look of its own. When you finish, {n} agents go on from this conversation at the same time, one for each version, each on its own copy. {shared} Then say in one sentence what is ready, and end your reply with the looks:\n{FENCE}\n{{\"looks\":[{{\"name\":\"one or two short words\",\"about\":\"what sets it apart, at most six words, for someone who knows no design terms\",\"direction\":\"typeface, colours as hex, what the graphics are and where they sit, how they move, the captions' look, the music's mood\"}}]}}\n```\nExactly {n} looks, all right for what the user asked and for this video, and as far apart as you can make them: no two share a typeface, a palette, a kind of motion or an idea."
        ),
        Mode::Split => format!(
            "[Nuzky] The user wants {n} agents to share the work on this one video. When you finish, {n} agents go on from this conversation at the same time, each on its own copy with one part of the work, and Nuzky puts their work together. {shared} Then say in one sentence what is ready, and end your reply with the plan:\n{FENCE}\n{{\"style\":\"one look for all: typeface, colours as hex, where graphics sit and how large, how they move and how fast\",\"parts\":[{{\"name\":\"one or two short words\",\"task\":\"what to make at which words\",\"from_us\":0,\"to_us\":0}}]}}\n```\nExactly {n} parts. Parts with pictures get a time range each, from_us and to_us on the timeline as it is now; together they cover the video, never overlap and meet at a cut between two thoughts. One part has no range: the look of all captions and the music under the whole video, as far as the user asked for them. Name in each task the exact ideas to show, so nothing comes twice."
        ),
    }
}

/// The message that sends an agent off on its copy.
pub fn share_prompt(ask: Ask, plan: &Plan, index: usize) -> String {
    let share = &plan.shares[index];
    let others: Vec<String> = plan
        .shares
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .map(|(_, other)| format!("- {}: {}", other.name, short(&other.task, 300)))
        .collect();
    let copy = "You now work alone on your own copy of the project as it is now; run ids, revisions and jobs from before are gone, so call get_state first. The user does not see your copy and cannot answer. The cut stays: never cut, move, speed up or reorder the main track, nor change the format. Do not export. The user's message above still says what the video is for. The others search for sounds at the same moment: when search_sounds says RATE_LIMITED, take one of the sounds built into Nuzky rather than ask again.";
    match ask.mode {
        Mode::Looks => format!(
            "[Nuzky] You are agent {} of {} and make the version \"{}\". {copy}\n\nYour look: {}\n\nThe other versions, which yours must not resemble:\n{}\n\nFinish the video in your look: captions, graphics, zooms, effects, music, whatever the user asked for. Check it with inspect_frames, end the run with keep and say in one sentence what makes this version different.",
            index + 1,
            plan.shares.len(),
            share.name,
            share.task,
            others.join("\n")
        ),
        Mode::Split => {
            let place = match share.range {
                Some(range) => format!(
                    "Your part is [{}, {}) µs of the timeline. Add and change things only inside it, graphics and their exit animations too; Nuzky drops the rest. Another agent sets the captions' look, so only move one that is in the way. Bring sound effects for your own graphics, with voice: [] when you use mix_sound, and no music.",
                    range.start_us, range.end_us
                ),
                None => {
                    "Your part goes over the whole video: the captions' look and the music. Set the voice and lay the music in one mix_sound, as the music's level follows the voice, and leave the effects to the others. Restyle captions in place with restyleTrack rather than build them again, as the others may move single ones, and leave the picture and the titles alone.".into()
                }
            };
            let style = if plan.style.is_empty() {
                String::new()
            } else {
                format!("\n\nThe look all agents keep to exactly, so the video reads as one author's: {}", plan.style)
            };
            format!(
                "[Nuzky] You are agent {} of {}, with the part \"{}\". {copy} {place}\n\nYour task: {}{style}\n\nWhat the others make meanwhile, which you must not do too:\n{}\n\nCheck your part with inspect_frames, end the run with keep and say in one sentence what you made.",
                index + 1,
                plan.shares.len(),
                share.name,
                share.task,
                others.join("\n")
            )
        }
    }
}

/// The message that has the first agent look over what the others made together.
pub fn last_prompt(done: &[(String, String)], left_out: &[String], told: &[Message]) -> Message {
    let work: Vec<String> = done.iter().map(|(name, what)| format!("- {name}: {}", short(what, 300))).collect();
    let mut out = format!(
        "[Nuzky] The agents are done and their work is in the open project together; revisions and run ids changed, so call get_state first. What they made:\n{}",
        work.join("\n")
    );
    if !left_out.is_empty() {
        let shown: Vec<_> = left_out.iter().take(12).map(|line| format!("- {line}")).collect();
        out.push_str(&format!("\n\nNuzky left out, as it did not fit:\n{}", shown.join("\n")));
    }
    out.push_str("\n\nLook over the whole video once, with inspect_frames where two parts meet and at each graphic. Fix only what shows it had several authors: things over each other, said twice, in another typeface or colour, a gap where something is missing. When the user wants music, effects or better sound, then call mix_sound once more in your run, which now hears everything: it brings the voice of every clip in line, leaves the music and effects that are there and says whether each word is clear. Then do what is left of the user's message, such as the export. Tell the user in two or three sentences what the video has now, as one piece of work, not as agents' parts.");
    let mut prompt = Message::from(out.as_str());
    add_told(&mut prompt, told);
    prompt
}

/// Adds what the user wrote while other agents worked, which this one has not heard.
pub fn add_told(prompt: &mut Message, told: &[Message]) {
    for message in told {
        prompt.text.push_str("\n\n[Nuzky] While the agents worked, the user also wrote to all of them:\n");
        prompt.text.push_str(&message.text);
        prompt.images.extend(message.images.iter().cloned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn video(cuts: &[i64], end: i64) -> Project {
        let mut project = Project::new("t");
        let mut starts = cuts.to_vec();
        starts.push(end);
        let clips: Vec<_> = starts
            .windows(2)
            .map(|w| {
                json!({"id": format!("c{}", w[0]), "startUs": w[0], "durationUs": w[1] - w[0],
                "content": {"type": "media", "assetId": "a", "sourceInUs": w[0]}})
            })
            .collect();
        project.tracks = serde_json::from_value(json!([{"id": "main", "kind": "video", "clips": clips}])).unwrap();
        project
    }

    #[test]
    fn the_plan_never_reaches_the_user_however_its_words_arrive() {
        let reply = "Hotovo. `kód` a ```rust\nx\n```\n```nuzky-plan\n{\"looks\":[]}\n```\nKonec";
        for size in 1..12 {
            let (mut reader, mut shown) = (Reader::default(), String::new());
            let chars: Vec<char> = reply.chars().collect();
            for piece in chars.chunks(size) {
                shown.push_str(&reader.read(&piece.iter().collect::<String>()));
            }
            let (held, plan) = reader.finish();
            shown.push_str(&held);
            assert_eq!(shown, "Hotovo. `kód` a ```rust\nx\n```\n\nKonec", "in pieces of {size}");
            assert_eq!(plan.unwrap().trim(), "{\"looks\":[]}");
        }
        let mut cut = Reader::default();
        assert_eq!(cut.read("Ok ```nuzky-plan\n{\"a\":1}"), "Ok ");
        assert_eq!(cut.finish(), (String::new(), Some("\n{\"a\":1}".into())));
    }

    #[test]
    fn looks_are_as_many_as_asked_and_all_different() {
        let ask = Ask { agents: 3, mode: Mode::Looks };
        let project = video(&[0], 10_000_000);
        let written = r#"{"looks":[{"name":"Neon","direction":"Neon signs"},{"name":"","direction":""}]}"#;
        for text in [Some(written), Some("nonsense"), None] {
            let plan = plan(text, ask, &project);
            let names: std::collections::HashSet<_> = plan.shares.iter().map(|s| s.name.clone()).collect();
            assert_eq!((plan.shares.len(), names.len()), (3, 3), "{text:?}");
        }
        assert_eq!(plan(Some(written), ask, &project).shares[0].name, "Neon");
    }

    #[test]
    fn parts_cover_the_video_once_and_meet_at_cuts() {
        let s = 1_000_000;
        let project = video(&[0, 9 * s, 21 * s, 40 * s], 60 * s);
        let written = json!({"style": "Anton", "parts": [
            {"name": "End", "task": "b", "from_us": 19 * s, "to_us": 70 * s},
            {"name": "Start", "task": "a", "from_us": 0, "to_us": 20 * s},
            {"name": "Sound", "task": "music"},
        ]})
        .to_string();
        let ranges =
            |plan: &Plan| plan.shares.iter().map(|p| p.range.map(|r| (r.start_us, r.end_us))).collect::<Vec<_>>();
        let made = plan(Some(&written), Ask { agents: 3, mode: Mode::Split }, &project);
        assert_eq!(ranges(&made), [Some((0, 21 * s)), Some((21 * s, 60 * s)), None]);
        assert_eq!((made.shares[0].name.as_str(), made.style.as_str()), ("Start", "Anton"));
        for agents in 2..=5 {
            let made = plan(None, Ask { agents, mode: Mode::Split }, &project);
            let timed: Vec<_> = ranges(&made).into_iter().flatten().collect();
            assert_eq!((timed[0].0, timed.last().unwrap().1), (0, 60 * s), "{agents}");
            assert!(timed.windows(2).all(|w| w[0].1 == w[1].0), "{agents}: {timed:?}");
            assert!(made.shares.iter().all(|share| !share.name.is_empty()));
        }
    }
}
