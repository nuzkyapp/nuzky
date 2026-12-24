use std::sync::LazyLock;

use anyhow::{Result, bail};
use nuzky_analysis::style::doc::ForAgent;

const GUIDE: &str = include_str!("../../../skills/nuzky-edit/SKILL.md");

pub(crate) struct Topic {
    pub id: &'static str,
    pub heading: &'static str,
    pub when: &'static str,
}

const fn topic(id: &'static str, heading: &'static str, when: &'static str) -> Topic {
    Topic { id, heading, when }
}

pub(crate) const TOPICS: &[Topic] = &[
    topic("cut", "Cut slips and pauses, then caption", "a rough cut by words with captions and export, in one call"),
    topic(
        "cut-steps",
        "Cut step by step",
        "cutting by words, hearing cuts, captions and export one by one, when rough_cut does not fit",
    ),
    topic(
        "caption-looks",
        "Caption looks and key words",
        "a caption look the user asks for, key words, the spoken word highlighted, moving or restyling captions",
    ),
    topic(
        "restore",
        "Bring cuts back and choose another take",
        "bringing cuts back, another take of a sentence, cuts that feel more natural or tighter",
    ),
    topic("translate", "Captions in another language", "captions in a second language"),
    topic("capcut", "Finish a draft from CapCut", "get_state has imported, or a CapCut look to copy"),
    topic("footage", "See the footage", "finding where something happens"),
    topic("clips", "Know each clip", "what a file holds: when recorded, frames, objects"),
    topic("cut-list", "A list of the cuts", "each cut's words and what is over it, cuts as JSON or in a file"),
    topic("reframe", "Wide footage for a reel", "wide footage on a vertical canvas, crop, mask, covered faces"),
    topic("cover", "Pick a cover frame", "a cover or YouTube thumbnail"),
    topic("reels", "Reels from a long video", "several reels from one recording"),
    topic("chapters", "YouTube chapters", "chapters or a YouTube description"),
    topic(
        "timelines",
        "Several timelines in one project",
        "get_state lists timelines, or a short or another format of the video beside it in the same project",
    ),
    topic("hooks", "Hook variants", "a file per recorded hook"),
    topic("moment", "One moment as a file of its own", "a part of the video as its own file"),
    topic("editors", "Finish the cut in another editor", "the cut for Premiere Pro, Final Cut Pro or Resolve"),
    topic("zoom", "Make it dynamic, when asked or the style zooms", "zooms, punch-ins, slow camera moves"),
    topic("titles", "Titles and text styles", "a title or a named text or caption look"),
    topic(
        "transitions",
        "Transitions, effects and keyframe curves",
        "transitions, clip animations and loops, effects, easing",
    ),
    topic("broll", "B-roll and picture in picture", "B-roll, a web or generated picture, stickers"),
    topic("shapes", "Boxes, circles, arrows and lines", "a box, circle, arrow or line over the video"),
    topic("layout", "Split screen and one look over several clips", "split screen, one grade over many clips"),
    topic("brand", "A brand's logo and its colours", "a brand's logo, captions in its colours"),
    topic("music", "Music and sound effects", "music, sound effects, better sound, a livelier video, a YouTube link"),
    topic("beats", "Beat cuts", "cutting to the beat"),
    topic("headless", "Without the app", "no app open, AGENT_ACCESS_OFF, APP_NOT_RUNNING, APP_CLOSED"),
    topic(
        "voiceover",
        "A script for a voiceover, or a voice that reads it",
        "a script to read over the video, or a commentary a voice reads aloud",
    ),
    topic("edits", "Runs and low-level edits", "apply_edits, transforms, track order, undo and history, fonts"),
    topic("plugins", "Plugins", "the user's plugins and effects"),
    topic("style", "The creator's style", "reading or changing how the creator edits"),
    topic(
        "template",
        "Templates and cutting like another video",
        "a video by a saved template, empty_shots or template in get_state, a video to cut like",
    ),
    topic("ask", "A decision that is the user's", "offering the user choices"),
    topic(
        "copy",
        "Repeat, restyle and replace clips",
        "repeating clips, a copy as a layer, copying a look, other media in a clip",
    ),
    topic("sound", "How a voice and music sound", "what a recording needs: noise, echo, loudness, one ear; a WAV"),
    topic(
        "look",
        "Log footage, green screens, objects and what is behind a person",
        "log footage, LUT, a green or blue screen, a blurred or replaced background, an object to cut out",
    ),
    topic("speed", "Freeze, speed, slow motion and reverse", "a freeze frame, speed, slow motion, reverse"),
];

/// Editing judgment, one skill per file beside the guide, each a topic of its own: when an editor would do a kind of
/// work and when not, on the tools the guide's sections describe.
pub(crate) struct Skill {
    pub id: &'static str,
    pub when: &'static str,
    text: &'static str,
}

macro_rules! skill {
    ($id:literal, $when:literal) => {
        Skill { id: $id, when: $when, text: include_str!(concat!("../../../skills/nuzky-edit/", $id, ".md")) }
    };
}

pub(crate) const SKILLS: &[Skill] = &[
    skill!("fit-length", "cutting to a length the user names"),
    skill!("asides", "muttered self-talk, directions to the crew, notes to the editor"),
    skill!(
        "speed-through-waits",
        "waits in a screen recording (a build, an install, loading), and cutting one where nobody speaks"
    ),
    skill!("cold-open", "a hook or cold open from later in the video"),
    skill!("punch-in", "where and how long to punch in, where the face goes"),
    skill!("choosing-transitions", "whether a cut needs a transition"),
    skill!("color-match", "clips from different cameras that should look alike"),
    skill!("frame-screen", "a screen recording too small to read"),
    skill!("sponsor-segue", "a sponsor segment recorded apart"),
    skill!(
        "motion-graphics",
        "the steps of a how-to, calm or branded too, and small graphics: a name, a source, a list, a chart, a quote, an end card"
    ),
    skill!(
        "graphics-3d",
        "graphics for a reel, a story, a creator, an explanation, its numbers too: what the video says as one 3D scene; first choice unless it should be calm; not for a how-to done on camera, unless asked for graphics or to show how it works"
    ),
    skill!(
        "colour-fields",
        "someone calmly explains a few ideas or calmly presents or reviews a product, as for a company site; no how-to; else only when the user or their style asks for colour fields"
    ),
    skill!("visual-plan", "a richer or more dynamic edit: what the viewer sees through the whole video"),
];

fn ids() -> Vec<&'static str> {
    TOPICS.iter().map(|topic| topic.id).chain(SKILLS.iter().map(|skill| skill.id)).collect()
}

pub(crate) static DESCRIPTION: LazyLock<String> = LazyLock::new(|| {
    format!(
        "Read Nuzky's editing guide by topic: the steps, numbers and exact edits for a kind of work. Read a topic before you first work on it, several in one call (topics: [\"cut\", \"zoom\"]); each comes back whole, so do not read one twice while its text is still in the conversation. Without topics it gives the rules that hold for every request and the list of topics. Read-only, needs no run. Topics:\n{}",
        index()
    )
});

fn index() -> String {
    let topics = TOPICS.iter().map(|topic| (topic.id, topic.when));
    topics
        .chain(SKILLS.iter().map(|skill| (skill.id, skill.when)))
        .map(|(id, when)| format!("- {id}: {when}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn text() -> &'static str {
    GUIDE.splitn(3, "---").nth(2).unwrap_or(GUIDE).trim_start()
}

fn opening() -> &'static str {
    let text = text();
    text.find("\n## ").map_or(text, |end| &text[..end]).trim_end()
}

fn section(topic: &Topic) -> Option<&'static str> {
    let text = text();
    let start = text.find(&format!("\n## {}\n", topic.heading))? + 1;
    let rest = &text[start..];
    Some(rest[3..].find("\n## ").map_or(rest, |end| &rest[..end + 3]).trim_end())
}

/// The creator's own rules come first: a client may cut instructions short, as Claude Code does after 4,096 characters.
pub(crate) fn instructions(style: Option<&ForAgent>) -> String {
    let ids = ids();
    let guide = format!(
        "{}\n\nThe rest of this guide is in topics. Before you first work on one, read it with get_guide(topics), several in one call: {}.",
        opening(),
        ids.join(", ")
    );
    let Some(style) = style else { return guide };
    let mut out = String::from(
        "This creator has their own editing style, and it wins over the guide's defaults: what to cut, pause length, captions, framing and zoom, including zoom the user did not ask for. If this text ends before \"End of the creator's style\", call get_style before you cut, caption or zoom.\n\n",
    );
    if !style.own.is_empty() {
        out.push_str(&format!(
            "# The creator's own rules\n\nThey win over everything else. Check your work against each one that fits this video before you end the run. A rule that starts with what it is only for holds only there.\n\n{}\n\n",
            style.own
        ));
    }
    if !style.covers.is_empty() {
        out.push_str("The creator also has rules for covers and thumbnails: get_guide(topics: [\"cover\"]) gives them, so read it before you make or change one.\n\n");
    }
    out.push_str(&format!("# The guide\n\n{guide}\n\n"));
    if !style.learned.is_empty() {
        out.push_str(&format!("# What Nuzky learned of the creator's style\n\n{}\n\n", style.learned));
    }
    out.push_str("End of the creator's style.");
    out
}

/// The creator's own rules for covers after the topic about them, where an agent about to make one reads them.
pub(crate) fn with_covers(topics: &[String], text: String, style: Option<&ForAgent>) -> String {
    match style.filter(|style| !style.covers.is_empty() && topics.iter().any(|topic| topic == "cover")) {
        Some(style) => format!(
            "{text}\n\n## The creator's own rules for covers and thumbnails\n\nThey win over the guide. A rule that starts with what it is only for holds only there, and there it wins over one that always holds.\n\n{}",
            style.covers
        ),
        None => text,
    }
}

pub(crate) fn read(topics: &[String]) -> Result<String> {
    if topics.is_empty() {
        return Ok(format!("{}\n\nTopics of the guide, for get_guide(topics):\n{}", opening(), index()));
    }
    let ids = ids();
    if let Some(unknown) = topics.iter().find(|id| !ids.contains(&id.as_str())) {
        bail!("INVALID_ARGUMENTS: no topic {unknown:?}; the topics are {}", ids.join(", "));
    }
    let asked = |id: &str| topics.iter().any(|topic| topic == id);
    let sections = TOPICS.iter().filter(|topic| asked(topic.id)).filter_map(section);
    let skills = SKILLS.iter().filter(|skill| asked(skill.id)).map(|skill| skill.text.trim_end());
    Ok(sections.chain(skills).collect::<Vec<_>>().join("\n\n"))
}

pub(crate) fn sections(ids: &[&str]) -> String {
    let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    crate::with_edit_fields(read(&ids).unwrap_or_default())
}

pub(crate) fn whole() -> &'static str {
    GUIDE
}

/// Every topic there is to read.
pub(crate) fn everything() -> String {
    let skills = SKILLS.iter().map(|skill| skill.text);
    std::iter::once(text()).chain(skills).collect::<Vec<_>>().join("\n\n")
}
