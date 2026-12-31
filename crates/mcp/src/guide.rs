use std::sync::LazyLock;

use crate::team_style::InForce;
use anyhow::{Result, bail};

const GUIDE: &str = include_str!("../../../skills/nuzky-edit/SKILL.md");

pub(crate) struct Topic {
    pub id: &'static str,
    pub heading: &'static str,
    pub when: &'static str,
    /// What its work uses beyond the tools every request has. A tool it names only for a case that may not come stays
    /// out, as the panel's own agents carry each tool they got in every later request; they ask for that one by name.
    pub tools: &'static [&'static str],
}

const fn topic(id: &'static str, heading: &'static str, when: &'static str, tools: &'static [&'static str]) -> Topic {
    Topic { id, heading, when, tools }
}

pub(crate) const TOPICS: &[Topic] = &[
    topic(
        "cut",
        "Cut slips and pauses, then caption",
        "a rough cut by words with captions and export in one call, jump cuts",
        &["analyze", "rough_cut"],
    ),
    topic(
        "cut-steps",
        "Cut step by step",
        "the cut step by step, when rough_cut does not fit",
        &[
            "edit_transcript",
            "get_waveform",
            "apply_zooms",
            "reframe",
            "build_captions",
            "correct_words",
            "export_video",
        ],
    ),
    topic(
        "captions",
        "Captions on the speech",
        "new captions, no cut, any look, spoken word marked",
        &["build_captions"],
    ),
    topic(
        "caption-looks",
        "Caption looks and key words",
        "restyling existing captions, marking key words",
        &["build_captions", "apply_edits", "text_styles"],
    ),
    topic(
        "restore",
        "Bring cuts back and choose another take",
        "cuts brought back, another take, looser or tighter cuts",
        &["analyze", "choose_take", "set_cut_level", "apply_edits"],
    ),
    topic("translate", "Captions in another language", "captions in a second language", &["translate_captions"]),
    topic(
        "capcut",
        "Finish a draft from CapCut",
        "get_state has imported, or a CapCut look to copy",
        &["get_style", "edit_transcript", "apply_zooms", "apply_motion", "apply_edits"],
    ),
    topic("footage", "See the footage", "finding where something happens", &[]),
    topic("clips", "Know each clip", "what a file holds: when recorded, frames, objects", &["frame_sheet"]),
    topic("cut-list", "A list of the cuts", "each cut's words and what is over it, as JSON too", &["get_cuts"]),
    topic(
        "reframe",
        "Wide footage for a reel",
        "wide footage made vertical outside rough_cut, following a person or thing, covered faces",
        &["reframe", "follow_object"],
    ),
    topic("masks", "Crop a picture or show it in a shape", "a picture cropped or in a shape", &["apply_edits"]),
    topic(
        "cover",
        "Pick a cover frame",
        "a cover or YouTube thumbnail",
        &["analyze", "apply_edits", "segment_subject", "inspect_thumbnail", "export_thumbnail"],
    ),
    topic("reels", "Reels from a long video", "several reels from one recording", &["propose_reels", "make_reels"]),
    topic("chapters", "YouTube chapters", "chapters or a YouTube description", &["propose_chapters", "get_chapters"]),
    topic(
        "timelines",
        "Several timelines in one project",
        "get_state lists timelines, a short or other format in the project",
        &["apply_edits"],
    ),
    topic("hooks", "Hook variants", "a file per recorded hook", &["export_video"]),
    topic("moment", "One moment as a file of its own", "a part of the video as its own file", &["export_video"]),
    topic(
        "editors",
        "Finish the cut in another editor",
        "the cut for Premiere, Final Cut or Resolve",
        &["export_timeline"],
    ),
    topic(
        "zoom",
        "Make it dynamic, when asked or the style zooms",
        "zooms, punch-ins, slow camera moves",
        &["analyze", "apply_zooms", "apply_motion"],
    ),
    topic(
        "titles",
        "Titles and text styles",
        "a title, one behind a person, a named look",
        &["apply_edits", "text_styles"],
    ),
    topic(
        "transitions",
        "Transitions, effects and keyframe curves",
        "transitions, clip animations and loops, effects, easing",
        &["apply_edits", "get_style"],
    ),
    topic(
        "broll",
        "B-roll and picture in picture",
        "B-roll, cutaways, a web or generated picture, stickers",
        &["apply_edits", "find_broll", "import_web_image", "inspect_image", "add_sticker"],
    ),
    topic(
        "shapes",
        "Boxes, circles, arrows and lines",
        "a box, circle, arrow or line over the video",
        &["apply_edits"],
    ),
    topic(
        "layout",
        "Split screen and one look over several clips",
        "split screen, one grade over many clips",
        &["apply_edits"],
    ),
    topic(
        "brand",
        "A brand's logo and its colours",
        "a brand's logo, captions in its colours",
        &["list_team_images", "import_web_image", "inspect_image", "apply_edits"],
    ),
    topic(
        "music",
        "Music and sound effects",
        "music, sound effects, better sound, a livelier video, a YouTube link",
        &["mix_sound", "search_sounds", "generate_sound", "add_sound", "add_youtube_video"],
    ),
    topic("beats", "Beat cuts", "cutting to the beat", &["add_sound", "analyze", "cut_to_beats"]),
    topic("headless", "Without the app", "no app open, AGENT_ACCESS_OFF, APP_NOT_RUNNING, APP_CLOSED", &[]),
    topic(
        "voiceover",
        "A script for a voiceover, or a voice that reads it",
        "a script, or a voice that reads it",
        &["add_speech", "dub_video", "apply_edits"],
    ),
    topic(
        "edits",
        "Runs and low-level edits",
        "apply_edits, transforms, flips, track order, undo and history, fonts",
        &["apply_edits"],
    ),
    topic(
        "plugins",
        "Plugins",
        "the user's plugins and effects",
        &["list_plugins", "plugin_gallery", "save_plugin", "run_plugin"],
    ),
    topic(
        "style",
        "The creator's style",
        "reading or changing how the creator or their team edits",
        &["get_style", "change_style"],
    ),
    topic(
        "template",
        "Templates and cutting like another video",
        "a video by a saved template, empty_shots or template in get_state, a video to cut like",
        &[
            "list_templates",
            "use_template",
            "measure_template",
            "save_template",
            "clip_metadata",
            "frame_sheet",
            "apply_edits",
        ],
    ),
    topic("ask", "A decision that is the user's", "offering the user choices", &[]),
    topic(
        "copy",
        "Repeat, restyle and replace clips",
        "clips repeated, a copy as a layer, a look copied, other media in a clip",
        &["apply_edits"],
    ),
    topic(
        "sound",
        "How a voice and music sound",
        "what a recording needs: noise, echo, loudness, one ear; a WAV",
        &["mix_sound", "split_voice", "apply_edits"],
    ),
    topic("look", "Log footage and LUTs", "log footage, a LUT", &["apply_edits"]),
    topic(
        "background",
        "Blur or replace what is behind a person",
        "a blurred or replaced background",
        &["apply_edits"],
    ),
    topic("green-screen", "Green and blue screens", "a green or blue screen", &["apply_edits"]),
    topic("object", "Keep or take out one object", "cutting or taking out an object", &["mark_object", "apply_edits"]),
    topic("eye-contact", "Eye contact with the lens", "a speaker who reads a script", &["apply_edits"]),
    topic("stabilize", "Steady shaky footage", "shaky footage", &["apply_edits"]),
    topic("enhance", "Make soft or small footage sharper", "small or soft footage", &["enhance_clip", "apply_edits"]),
    topic(
        "speed",
        "Freeze, speed, slow motion and reverse",
        "a freeze frame, speed, a ramp, slow motion, reverse",
        &["apply_edits"],
    ),
];

/// Editing judgment, one skill per file beside the guide, each a topic of its own: when an editor would do a kind of
/// work and when not, on the tools the guide's sections describe.
pub(crate) struct Skill {
    pub id: &'static str,
    pub when: &'static str,
    pub tools: &'static [&'static str],
    text: &'static str,
}

macro_rules! skill {
    ($id:literal, $when:literal, $tools:expr) => {
        Skill {
            id: $id,
            when: $when,
            tools: $tools,
            text: include_str!(concat!("../../../skills/nuzky-edit/", $id, ".md")),
        }
    };
}

pub(crate) const SKILLS: &[Skill] = &[
    skill!("fit-length", "a length the user names", &["edit_transcript"]),
    skill!("asides", "self-talk, words to the crew or editor", &[]),
    skill!(
        "speed-through-waits",
        "waits in a screen recording, also where nobody speaks",
        &["frame_sheet", "analyze", "apply_edits"]
    ),
    skill!("cold-open", "a hook from later in the video", &["quiet_point", "apply_edits", "get_waveform"]),
    skill!("punch-in", "where and how long, where the face goes", &["apply_zooms"]),
    skill!("choosing-transitions", "whether a cut needs a transition", &["get_waveform"]),
    skill!(
        "cuts-between-shots",
        "several shots; J-, L-, match, smash and invisible cuts, cut on action, cross-cutting, montage, whip pan",
        &["frame_sheet", "apply_edits"]
    ),
    skill!("color-match", "clips that should match, a mood by colour", &["frame_sheet", "apply_edits"]),
    skill!(
        "frame-screen",
        "a screen recording too small to read",
        &["zoom_on_clicks", "frame_sheet", "quiet_point", "track_object", "follow_object", "reframe", "apply_edits"]
    ),
    skill!(
        "sound-design",
        "a silent beat, sounds of the place and of what moves",
        &["mix_sound", "search_sounds", "add_sound", "frame_sheet", "apply_edits"]
    ),
    skill!("sponsor-segue", "a sponsor segment recorded apart", &["quiet_point", "apply_edits", "get_waveform"]),
    skill!(
        "motion-graphics",
        "the steps of a how-to, calm or branded too, and small graphics: a name, a source, a list, a chart, a quote, an end card",
        &["apply_edits"]
    ),
    skill!(
        "graphics-3d",
        "graphics for a reel, a story, a creator, an explanation, its numbers too: what the video says as one 3D scene; first choice unless it should be calm; not for a how-to done on camera, unless asked for graphics or to show how it works",
        &["apply_edits"]
    ),
    skill!("how-to-3d", "a how-to on camera, in 3D when asked for", &["apply_edits"]),
    skill!(
        "colour-fields",
        "someone calmly explains a few ideas or calmly presents or reviews a product, as for a company site; no how-to; else only when the user or their style asks for colour fields",
        &["apply_edits"]
    ),
    skill!("noir", "the dark Noir look", &["build_captions", "apply_motion", "apply_edits"]),
    skill!("visual-plan", "a richer edit of the whole video", &["inspect_image", "frame_sheet"]),
];

/// The topics whose work uses the tool `name`.
pub(crate) fn topics_of(name: &str) -> Vec<&'static str> {
    let topics = TOPICS.iter().map(|topic| (topic.id, topic.tools));
    let skills = SKILLS.iter().map(|skill| (skill.id, skill.tools));
    topics.chain(skills).filter(|(_, tools)| tools.contains(&name)).map(|(id, _)| id).collect()
}

pub(crate) fn ids() -> Vec<&'static str> {
    TOPICS.iter().map(|topic| topic.id).chain(SKILLS.iter().map(|skill| skill.id)).collect()
}

pub(crate) static DESCRIPTION: LazyLock<String> = LazyLock::new(|| {
    format!(
        "Read Nuzky's editing guide by topic: the steps, numbers and exact edits. Read a topic before you first work on it, several in one call (topics: [\"cut\", \"zoom\"]), none twice in a conversation. Without topics: every request's rules and this list. Topics:\n{}",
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

/// The rules that win come first, the team's in a project of one: a client may cut instructions short, as Claude Code does
/// after 4,096 characters.
pub(crate) fn instructions(style: &InForce) -> String {
    let guide = format!(
        "{}\n\nThe rest of this guide is in topics, which get_guide lists. Before you first work on one, read it with get_guide(topics), several in one call.",
        opening()
    );
    let team = style.team.as_ref();
    let mut out = match (team, &style.own) {
        (None, None) => return guide,
        (None, Some(_)) => String::from(
            "This creator has their own editing style, and it wins over the guide's defaults: what to cut, pause length, captions, framing and zoom, including zoom the user did not ask for. If this text ends before \"End of the creator's style\", call get_style before you cut, caption or zoom.\n\n",
        ),
        (Some(team), _) => format!(
            "{} If this text ends before \"End of the style\", call get_style before you cut, caption or zoom.\n\n{}",
            for_the_team(&team.team),
            team_rules(team.text.as_deref(), &team.team)
        ),
    };
    let own = style.own.as_ref();
    if let Some(style) = own.filter(|_| team.is_none()) {
        if !style.own.is_empty() {
            out.push_str(&format!(
                "# The creator's own rules\n\nThey win over everything else. Check your work against each one that fits this video before you end the run. A rule that starts with what it is only for holds only there.\n\n{}\n\n",
                style.own
            ));
        }
        if !style.covers.is_empty() {
            out.push_str("The creator also has rules for covers and thumbnails: get_guide(topics: [\"cover\"]) gives them, so read it before you make or change one.\n\n");
        }
    }
    out.push_str(&format!("# The guide\n\n{guide}\n\n"));
    if let Some(style) = own {
        if team.is_some() {
            out.push_str(&format!("{OWN_AFTER_TEAM}{}\n\n", whole_own(style)));
        } else if !style.learned.is_empty() {
            out.push_str(&format!("# What Nuzky learned of the creator's style\n\n{}\n\n", style.learned));
        }
    }
    out.push_str(if team.is_some() { "End of the style." } else { "End of the creator's style." });
    out
}

/// What wins in a video of the team named `team`.
pub(crate) fn for_the_team(team: &str) -> String {
    format!(
        "This video is made for the team {team}, which has its own editing style. What the user asks for in this video wins; then the team's rules and settings; then a template in get_state; then the creator's own style, only where neither says anything; then the guide's defaults. Nuzky's tools fill in the settings in that order. A value a tool says it took from_style is the creator's own: when a rule of the team covers the same thing, do it again as the rule says."
    )
}

pub(crate) const OWN_AFTER_TEAM: &str =
    "# The creator's own style, only where the team and the template say nothing\n\n";

pub(crate) fn team_rules(text: Option<&str>, team: &str) -> String {
    match text {
        Some(text) => format!(
            "# The style of the team {team}\n\nCheck your work against each rule that fits this video before you end the run. A rule that starts with what it is only for holds only there.\n\n{text}\n\n"
        ),
        None => format!("The team {team} has no rules yet.\n\n"),
    }
}

/// The creator's own style in one piece.
pub(crate) fn whole_own(style: &nuzky_analysis::style::doc::ForAgent) -> String {
    let parts = [&style.own, &style.covers, &style.learned].into_iter().filter(|part| !part.is_empty());
    parts.map(String::as_str).collect::<Vec<_>>().join("\n\n")
}

/// The creator's own rules for covers after the topic about them, where an agent about to make one reads them.
pub(crate) fn with_covers(topics: &[String], text: String, style: &InForce) -> String {
    let covers = style.own.as_ref().map(|own| &own.covers).filter(|covers| !covers.is_empty());
    let Some(covers) = covers.filter(|_| topics.iter().any(|topic| topic == "cover")) else { return text };
    let wins = match &style.team {
        Some(_) => "They win over the guide, and the team's rules win over them.",
        None => "They win over the guide.",
    };
    format!(
        "{text}\n\n## The creator's own rules for covers and thumbnails\n\n{wins} A rule that starts with what it is only for holds only there, and there it wins over one that always holds.\n\n{covers}"
    )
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
    read(&ids).unwrap_or_default()
}

pub(crate) fn whole() -> &'static str {
    GUIDE
}
