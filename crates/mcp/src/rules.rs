//! Access rules of every tool, in one table.
use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) enum Reads {
    Always,
    Never,
    /// Only with these arguments, such as job(get) or a dry run; the words say which in docs/MCP.md.
    When(&'static str, fn(&Value) -> bool),
}

pub(crate) struct Rules {
    pub name: &'static str,
    /// Reads take no run lock and are open to read-only clients.
    pub reads: Reads,
    pub destructive: bool,
    pub idempotent: bool,
    /// The job joins the caller's open run, so stopping that run cancels it.
    pub run_job: bool,
}

const fn rules(name: &'static str, reads: Reads, destructive: bool, idempotent: bool, run_job: bool) -> Rules {
    Rules { name, reads, destructive, idempotent, run_job }
}

use Reads::{Always, Never, When};

pub(crate) const TOOLS: &[Rules] = &[
    // Only reads the guide built into Nuzky.
    rules("get_guide", Always, false, true, false),
    rules("get_state", Always, false, true, false),
    rules("begin_run", Never, false, false, false),
    rules("resolve_recovery", Never, true, false, false),
    rules("apply_edits", Never, true, true, false),
    rules("end_run", Never, true, false, false),
    rules("undo_run", Never, true, false, false),
    // Keeps the user's last step as a version; the project is not touched.
    rules("list_history", Always, false, true, false),
    // Restoring the same version again changes nothing more.
    rules("undo_to", Never, true, true, false),
    rules("import_media", Never, false, false, false),
    // Pointing media at the same file again changes nothing.
    rules("relink_media", Never, false, true, false),
    // Searching reads catalogues only; adding downloads the one sound, then edits like import_media.
    rules("search_sounds", Always, false, true, false),
    rules("add_sound", Never, false, false, false),
    // Without a run it only listens; mixing takes the place of the music it laid before.
    rules("mix_sound", When("without `run_id`", |args| args["run_id"].is_null()), true, false, false),
    rules("add_youtube_video", Never, false, false, false),
    rules("import_web_image", Never, false, false, false),
    rules("add_sticker", Never, false, false, false),
    // Only renders, or decodes a finished export of this client; a missing person outline behind a clip's background
    // is made as a job into the cache.
    rules("inspect_frames", Always, false, true, true),
    // Only renders and mixes the timeline; preparing missing sound runs as a job.
    rules("activity", Always, false, true, true),
    // Only draws the sound of the timeline and its files; preparing missing sound runs as a job.
    rules("get_waveform", Always, false, true, true),
    // Retakes, emphasis and fillers of the whole timeline only read stored words and sound and
    // answer at once; thumbnail frames only render the timeline and still only decodes its videos.
    rules(
        "analyze",
        When(
            "with `kind` retakes, emphasis, thumbnail_frames, covered_faces or still, or fillers without `asset_id`",
            |args| {
                matches!(
                    args["kind"].as_str(),
                    Some("retakes" | "emphasis" | "thumbnail_frames" | "covered_faces" | "still")
                ) || args["kind"] == "fillers" && args["asset_id"].is_null()
            },
        ),
        false,
        false,
        true,
    ),
    // Only renders a frame and writes its mask to the cache.
    rules("segment_subject", Always, false, true, true),
    // Replaces the keyframes of the clips it moves.
    rules("reframe", Never, true, false, true),
    // Replaces the keyframes of the clip it moves.
    rules("follow_object", Never, true, false, true),
    rules("split_voice", Never, false, false, true),
    // Comparing only draws one picture into the cache.
    rules("enhance_clip", When("with `compare_at_us`", |args| !args["compare_at_us"].is_null()), false, false, true),
    // A dry run only draws one picture into the cache; marking a frame again replaces its mark, the same one again.
    rules("mark_object", When("with `dry_run: true`", |args| args["dry_run"] == true), false, true, true),
    // With clip_id it replaces what a clip says.
    rules("add_speech", Never, true, false, true),
    // Only the user picks, downloads and removes models.
    rules("list_speech_models", Always, false, true, false),
    rules("transcribe", Never, false, false, true),
    rules("get_transcript", Always, false, true, false),
    // Only reads the timeline and the stored words; with a path it writes them to a new file.
    rules("get_cuts", When("without `path`", |args| args["path"].is_null()), false, true, false),
    // Only reads the stored words and the names of the project's silent videos.
    rules("find_broll", Always, false, true, false),
    rules("edit_transcript", When("with `dry_run: true`", |args| args["dry_run"] == true), true, false, false),
    // Brings back the cuts holding the take and cuts the other takes.
    rules("choose_take", Never, true, false, false),
    // Changes how words read, never what is heard; the recognised text stays in the project.
    rules("correct_words", Never, false, false, false),
    // Cancelling touches only the caller's own job, so a read-only client can stop what it started.
    rules(
        "job",
        When("with every `action`", |args| {
            args["action"] == "get" || args["action"] == "wait" || args["action"] == "cancel"
        }),
        false,
        false,
        false,
    ),
    rules("build_captions", Never, true, false, false),
    // Cuts, reframes, captions and exports in a run of its own.
    rules("rough_cut", Never, true, false, false),
    // Reading the sentences changes nothing; writing replaces the captions of that language made before.
    rules(
        "translate_captions",
        When("without `translations`", |args| args["translations"].is_null()),
        true,
        false,
        false,
    ),
    rules("apply_zooms", Never, true, false, false),
    // A dry run only reads the song and plans; preparing its sound runs as a job.
    rules("cut_to_beats", When("with `dry_run: true`", |args| args["dry_run"] == true), true, false, true),
    // Leaves clips that already move alone, so the same call again changes nothing.
    rules("apply_motion", Never, false, true, false),
    // A dry run only reads the recording's pointer; applying replaces the clip's keyframes, the same ones again.
    rules("zoom_on_clicks", When("with `dry_run: true`", |args| args["dry_run"] == true), true, true, false),
    // Only reads the stored words and times the chapters on the timeline.
    rules("get_chapters", Always, false, true, false),
    // Replaces the chapters of the project.
    rules("propose_chapters", Never, true, false, false),
    // Proposing replaces the reels proposed before; making only adds new projects beside the source.
    rules("propose_reels", Never, true, false, false),
    rules("make_reels", Never, false, false, false),
    rules("export_video", Never, false, false, true),
    // Only draws the thumbnail; a missing mask of its frame is made as a job into the cache.
    rules("inspect_thumbnail", Always, false, true, true),
    rules("inspect_image", Always, false, true, false),
    // Only reads the files' own tags.
    rules("clip_metadata", Always, false, true, false),
    // Only draws frames of one file.
    rules("frame_sheet", Always, false, true, false),
    // Only mixes the timeline's speech; preparing missing sound runs as a job.
    rules("quiet_point", Always, false, true, true),
    // Only looks at one file's picture, as a job.
    rules("describe_clip", Always, false, true, true),
    rules("track_object", Always, false, true, true),
    rules("export_thumbnail", Never, false, false, true),
    // Writes a new timeline file and its captions beside the project's media; the project is not touched.
    rules("export_timeline", Never, false, false, false),
    // Only shows choices to the user; the project is not touched.
    rules("suggest_options", Always, false, true, false),
    // The creator's style, not the project: every change is a version they can restore.
    rules("get_style", Always, false, true, false),
    // Lists the built-in text and caption styles and My styles; nothing is changed.
    rules("text_styles", Always, false, true, false),
    rules("change_style", Never, false, false, false),
    // Reads a finished video and keeps only numbers; with a link it downloads the video into the cache first.
    rules("measure_template", When("without `link`", |args| args["link"].is_null()), false, true, false),
    // Puts a saved template in place of the timeline, sets the rules measured from a video, or puts them into the style
    // as a version.
    rules("use_template", Never, true, false, false),
    rules("list_templates", Always, false, true, false),
    // Writes a file in Nuzky's data; the project is not touched.
    rules("save_template", Never, true, false, false),
    // A setting of Nuzky's Transcript panel, not the project; setting the same level again changes nothing.
    rules("set_cut_level", Never, false, true, false),
    // Plugins live in Nuzky's data, not the project; saving keeps the files it replaces.
    rules("list_plugins", Always, false, true, false),
    // Installing writes a plugin that is not there yet into Nuzky's data and replaces nothing.
    rules("plugin_gallery", When("without `install`", |args| args["install"].is_null()), false, true, false),
    rules("save_plugin", Never, false, false, false),
    // A dry run of any of its actions applies the edits to a copy; the script runs as a job of the caller's run.
    rules("run_plugin", When("with `dry_run: true`", |args| args["dry_run"] == true), true, false, true),
];

/// Tools that reach the internet.
pub(crate) const ONLINE: &[&str] = &[
    "search_sounds",
    "add_sound",
    "mix_sound",
    "add_youtube_video",
    "import_web_image",
    "measure_template",
    "plugin_gallery",
];

/// What an agent on a copy of the project may not do: what it would leave outside the copy, or with the project the
/// user has open. The copies' work comes together in that project, and exporting it comes after.
pub(crate) const NOT_ON_A_COPY: &[&str] = &[
    "rough_cut",
    "export_video",
    "export_timeline",
    "export_thumbnail",
    "make_reels",
    "change_style",
    "set_cut_level",
    "plugin_gallery",
    "save_plugin",
    "suggest_options",
    "save_template",
    "use_template",
];

/// Tools that render or decode themselves while the agent waits, which on copies take turns. Most jobs take theirs too, so
/// a tool whose work is a job, such as activity, describe_clip or track_object, takes none beside it.
pub(crate) const HEAVY: &[&str] =
    &["inspect_frames", "inspect_thumbnail", "get_waveform", "frame_sheet", "zoom_on_clicks"];

pub(crate) fn find(name: &str) -> Option<&'static Rules> {
    TOOLS.iter().find(|rules| rules.name == name)
}

impl Rules {
    pub fn reads(&self, arguments: &Value) -> bool {
        match self.reads {
            Always => true,
            Never => false,
            When(_, reads) => reads(arguments),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn every_tool_is_classified_once_and_rules_are_unchanged() {
        let catalog: BTreeSet<_> = crate::catalog().unwrap().into_iter().map(|tool| tool.name.to_string()).collect();
        let table: BTreeSet<_> = TOOLS.iter().map(|rules| rules.name.to_string()).collect();
        assert_eq!(catalog, table);
        assert_eq!(table.len(), TOOLS.len(), "a tool is listed twice");
        let names =
            |keep: fn(&Rules) -> bool| TOOLS.iter().filter(|r| keep(r)).map(|r| r.name).collect::<BTreeSet<_>>();
        let set = |names: &[&'static str]| names.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(
            names(|r| matches!(r.reads, Always)),
            set(&[
                "get_guide",
                "get_state",
                "get_transcript",
                "get_chapters",
                "find_broll",
                "inspect_frames",
                "activity",
                "get_waveform",
                "segment_subject",
                "inspect_thumbnail",
                "inspect_image",
                "suggest_options",
                "list_history",
                "get_style",
                "list_templates",
                "text_styles",
                "search_sounds",
                "list_plugins",
                "list_speech_models",
                "clip_metadata",
                "frame_sheet",
                "quiet_point",
                "describe_clip",
                "track_object"
            ])
        );
        assert_eq!(
            names(|r| r.destructive),
            set(&[
                "add_speech",
                "apply_edits",
                "use_template",
                "save_template",
                "edit_transcript",
                "choose_take",
                "rough_cut",
                "mix_sound",
                "end_run",
                "undo_run",
                "undo_to",
                "build_captions",
                "translate_captions",
                "apply_zooms",
                "cut_to_beats",
                "propose_chapters",
                "propose_reels",
                "reframe",
                "follow_object",
                "resolve_recovery",
                "run_plugin",
                "zoom_on_clicks"
            ])
        );
        assert_eq!(
            names(|r| r.idempotent),
            set(&[
                "get_guide",
                "get_state",
                "get_transcript",
                "get_cuts",
                "get_chapters",
                "find_broll",
                "inspect_frames",
                "activity",
                "get_waveform",
                "segment_subject",
                "inspect_thumbnail",
                "inspect_image",
                "apply_edits",
                "apply_motion",
                "suggest_options",
                "list_history",
                "undo_to",
                "relink_media",
                "get_style",
                "set_cut_level",
                "measure_template",
                "list_templates",
                "text_styles",
                "search_sounds",
                "list_plugins",
                "plugin_gallery",
                "list_speech_models",
                "clip_metadata",
                "frame_sheet",
                "quiet_point",
                "describe_clip",
                "track_object",
                "mark_object",
                "zoom_on_clicks"
            ])
        );
        assert_eq!(
            names(|r| r.run_job),
            set(&[
                "analyze",
                "activity",
                "get_waveform",
                "inspect_frames",
                "segment_subject",
                "inspect_thumbnail",
                "transcribe",
                "reframe",
                "follow_object",
                "split_voice",
                "enhance_clip",
                "mark_object",
                "add_speech",
                "cut_to_beats",
                "export_video",
                "export_thumbnail",
                "run_plugin",
                "quiet_point",
                "describe_clip",
                "track_object"
            ])
        );
        let job = find("job").unwrap();
        assert!(
            job.reads(&json!({"action":"get"}))
                && job.reads(&json!({"action":"cancel"}))
                && job.reads(&json!({"action":"wait"}))
        );
        let edit = find("edit_transcript").unwrap();
        assert!(edit.reads(&json!({"dry_run":true})) && !edit.reads(&json!({})));
        let cuts = find("get_cuts").unwrap();
        assert!(cuts.reads(&json!({"cursor":"1.a"})) && !cuts.reads(&json!({"path":"cuts.json"})));
        let plugin = find("run_plugin").unwrap();
        // Pressing another of its buttons changes what it does, never what it may touch.
        assert!(
            plugin.reads(&json!({"dry_run":true,"action":"remove"}))
                && !plugin.reads(&json!({"run_id":"r"}))
                && !plugin.reads(&json!({"run_id":"r","action":"remove"}))
        );
        let beats = find("cut_to_beats").unwrap();
        assert!(
            beats.reads(&json!({"dry_run":true}))
                && !beats.reads(&json!({"dry_run":false}))
                && !beats.reads(&json!({}))
        );
        let analyze = find("analyze").unwrap();
        assert!(!analyze.reads(&json!({"kind":"beats","asset_id":"a"})));
        assert!(analyze.reads(&json!({"kind":"retakes"})) && !analyze.reads(&json!({"kind":"silences"})));
        assert!(analyze.reads(&json!({"kind":"emphasis"})) && analyze.reads(&json!({"kind":"thumbnail_frames"})));
        assert!(analyze.reads(&json!({"kind":"still"})));
        assert!(analyze.reads(&json!({"kind":"fillers"})) && !analyze.reads(&json!({"kind":"fillers","asset_id":"a"})));
        assert!(find("unknown").is_none());
    }
}
