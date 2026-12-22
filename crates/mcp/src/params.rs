use nuzky_engine::{
    edit::{CaptionPreset, EditCmd, MotionKind, TimeRange, TransformPatch},
    export::{AudioLoudness, Delivery, Quality},
    model::{TextStyle, ThumbnailFormat, Transform, unit_of},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetGuide {
    /// Topic ids from the tool's description; left out, the list of topics.
    #[serde(default)]
    pub topics: Vec<String>,
    /// Edits of apply_edits (such as "updateClip") or types they use (such as "TextStyle") to read in full: what
    /// each field means, its bounds and its default.
    #[serde(default)]
    pub edits: Vec<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub range: Option<TimeRange>,
    pub clip_ids: Option<Vec<String>>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Begin {
    pub label: String,
    /// Filled in by the server from the MCP client's name, never by the agent.
    #[serde(default)]
    #[schemars(skip)]
    pub agent: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Apply {
    pub run_id: String,
    pub request_id: String,
    #[serde(default, deserialize_with = "deserialize_edits")]
    #[schemars(with = "Vec<EditCmd>")]
    pub edits: Vec<EditCmd>,
    /// Instead of edits, after a rejected batch: only what was wrong in it, by path (`edits[1].scene.three.fov`), and
    /// the rest is applied as sent.
    #[schemars(with = "Option<std::collections::BTreeMap<String, serde_json::Value>>")]
    pub fix: Option<serde_json::Value>,
    pub expected_revision: Option<u64>,
    pub expected_speech_layout_key: Option<String>,
}

fn deserialize_edits<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<EditCmd>, D::Error> {
    use serde::de::Error;
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(text) => serde_json::from_str(&text)
            .map_err(|e| D::Error::custom(format!("edits must be a JSON array of edits: {e}"))),
        value => serde_json::from_value(value).map_err(D::Error::custom),
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Reframe {
    pub run_id: String,
    /// Target canvas: "9:16", "4:5" or "1:1".
    pub format: String,
    pub clip_ids: Option<Vec<String>>,
    /// "fill" (default) crops each picture to the frame and follows the face; "fade" shows it whole across the
    /// middle over a blurred copy of itself; "stack" shows the clip twice, over the top and the bottom half.
    #[serde(default)]
    pub layout: ReframeLayout,
}
#[derive(Clone, Copy, Default, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReframeLayout {
    #[default]
    Fill,
    Fade,
    Stack,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FollowObject {
    pub run_id: String,
    /// A video clip of the timeline.
    pub clip_id: String,
    /// Timeline microseconds inside the clip at which `box` holds the thing.
    pub at_us: i64,
    /// [x, y, w, h]: the thing's left, top, width and height at at_us as fractions of the clip's upright picture, as
    /// track_object gives them.
    #[serde(rename = "box")]
    pub region: [f32; 4],
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EndAction {
    Keep,
    Discard,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct End {
    pub run_id: String,
    pub action: EndAction,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryAction {
    Keep,
    Restore,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Recovery {
    pub action: RecoveryAction,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Undo {
    pub run_id: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListHistory {
    /// How many versions to list, newest first: 1 to 200, default 20.
    pub limit: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetStyle {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextStyles {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetChapters {}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeStyle {
    /// The change, by its type: setOwn {text, index?}, accept {titles}, reject {title}, remove {title},
    /// revert {title}, learnAgain {title}, setText {text, baseVersion} or restore {index}.
    pub action: crate::style::StyleAction,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MeasureTemplate {
    /// Absolute path of a finished video on this computer.
    pub path: Option<String>,
    /// A video already in the project, such as one add_youtube_video added.
    pub asset_id: Option<String>,
    /// A YouTube or YouTube Music link: Nuzky downloads the video into its cache, measures it and deletes it.
    pub link: Option<String>,
    /// The user agreed, after you asked them, that they have the rights to the linked video and follow YouTube's
    /// terms. Only when RIGHTS_UNCONFIRMED asked for it.
    pub rights_confirmed: Option<bool>,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum TemplateTarget {
    /// Only this project, as one edit of your run.
    Project,
    /// The creator's style, for every video, once they agreed.
    Style,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UseTemplate {
    /// The measure_template job that measured it.
    pub job_id: String,
    /// Titles of its rules not to use, as measure_template names them.
    #[serde(default)]
    pub leave_out: Vec<String>,
    pub target: TemplateTarget,
    /// Needed for target project.
    pub run_id: Option<String>,
    pub request_id: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetCutLevel {
    /// 1 (Natural) to 5 (Aggressive); 3 is Nuzky's default.
    pub level: u8,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListPlugins {
    /// Also return the guide to writing plugins (nuzky://plugin-guide).
    pub guide: Option<bool>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SavePlugin {
    /// plugin.json: {nuzkyPlugin: 2, id, name, description, version, action? or actions?, needs?, inputs?, sections?,
    /// files?, effects?}.
    pub manifest: serde_json::Value,
    /// plugin.js, which defines function run(ctx); left out keeps the plugin's own, and a plugin that only adds
    /// effects needs none.
    pub script: Option<String>,
    /// WGSL of the manifest's effects by effect id, each defining fn effect(p: Pixel) -> vec4<f32>; one left out
    /// keeps its file.
    #[serde(default)]
    pub effects: std::collections::BTreeMap<String, String>,
    /// README.md; left out keeps the plugin's README.
    pub readme: Option<String>,
    /// Pictures and sounds to copy into the plugin's folder: a name from the manifest's files, such as "logo.png",
    /// to the absolute path of a file you have. A file the folder already has can be left out.
    #[serde(default)]
    pub files: std::collections::BTreeMap<String, std::path::PathBuf>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunPlugin {
    pub id: String,
    /// Values by input id; inputs left out take their default.
    #[serde(default)]
    pub inputs: serde_json::Map<String, serde_json::Value>,
    /// Required unless dry_run is true.
    pub run_id: Option<String>,
    /// Clip ids for ctx.selection; the app's selection by default.
    pub selection: Option<Vec<String>>,
    /// ctx.playheadUs; the app's playhead by default.
    pub playhead_us: Option<i64>,
    /// The id of the manifest's action to run, which the plugin reads as ctx.action; its first action by default.
    pub action: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoTo {
    /// The version's index from list_history. Give index or hash.
    pub index: Option<u64>,
    /// 4 or more hex digits from the start of the version's hash.
    pub hash: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Import {
    pub run_id: String,
    pub paths: Vec<String>,
    /// Reuse this id with the same paths to retry a failed save without importing twice.
    pub request_id: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Relink {
    pub run_id: String,
    /// The missing media, as get_state lists it.
    pub asset_id: String,
    /// Where its file is now.
    pub path: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchSounds {
    /// What to look for, in English: "whoosh", "upbeat", "cinematic piano". Empty lists the built-in sounds of the kind, for music also the songs already added from YouTube links.
    pub query: String,
    pub kind: crate::sounds::Kind,
    /// Only this licence: "cc0" (no credit needed) or "by" (credit needed). Both by default, with music from YouTube links (no licence) too.
    pub license: Option<nuzky_engine::model::License>,
    /// 1 to 12; online results only.
    pub page: Option<u32>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddSound {
    pub run_id: String,
    /// A sound id from search_sounds.
    pub id: String,
    /// Where the clip starts on the timeline.
    pub at_us: i64,
    /// Reuse this id with the same sound to retry a failed save without adding it twice.
    pub request_id: Option<String>,
    /// true only after the user agreed that the rights to music from YouTube links are theirs to check.
    pub rights_confirmed: Option<bool>,
}
#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum VoiceFix {
    CleanVoice,
    Dereverb,
    Normalize,
    Leveler,
    Mono,
}
#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MixSound {
    /// Your run; left out, it only listens.
    pub run_id: Option<String>,
    /// The only voice settings it may use; [] keeps the voice raw. Left out, all it needs.
    pub voice: Option<Vec<VoiceFix>>,
    /// "calm", "inspiring", "playful", "tense" or "upbeat", or a sound or asset id. Left out, only music already there is mixed.
    pub music: Option<String>,
    /// How far under the voice it plays where nobody speaks: 2 prominent, 8 usual, 15 barely heard.
    pub music_under_db: Option<f64>,
    /// How much further it goes down under speech: 0 stays, 12 usual.
    pub duck_db: Option<f32>,
    /// Where it starts and ends; left out, the whole video.
    pub music_range_us: Option<[i64; 2]>,
    #[serde(default)]
    pub effects: Vec<EffectAt>,
    /// Also at most this many a minute on what already moves (transitions, hits, graphics, pictures and titles coming in): 4 sparse, 10 usual, 25 many.
    pub auto_effects: Option<f64>,
    /// Only these kinds of auto_effects.
    #[serde(default)]
    pub effect_kinds: Vec<String>,
    /// Louder or quieter than usual.
    pub effects_db: Option<f64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EffectAt {
    /// When it happens in the picture, not when the file starts.
    pub at_us: i64,
    /// "whoosh", "swish", "pop", "click", "hit", "boom", "glitch" or "ding", or a sound id.
    pub sound: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddYoutubeVideo {
    pub run_id: String,
    /// The YouTube link the user gave.
    pub link: String,
    /// The part in the video's own microseconds. Set both start_us and end_us, or neither for the whole video.
    pub start_us: Option<i64>,
    pub end_us: Option<i64>,
    /// When set, also place a clip at this timeline time.
    pub at_us: Option<i64>,
    /// true only after the user agreed that the rights to the video are theirs to check.
    pub rights_confirmed: Option<bool>,
    /// Reuse with the same link, part and placement after a failed save to avoid adding it twice.
    pub request_id: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportWebImage {
    pub run_id: String,
    /// The https address of a PNG, JPEG, WebP or SVG picture, or of a page that shows it. Never put the transcript or other project content into it.
    pub url: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddSticker {
    pub run_id: String,
    /// One emoji, an English emoji name, :shortcode: or Nuzky sticker id.
    pub sticker: String,
    pub at_us: i64,
    /// Defaults to 3 seconds for an image.
    pub duration_us: Option<i64>,
    /// Defaults to centred, longer side 30% of the canvas's shorter side.
    pub transform: Option<Transform>,
    /// Reuse with the same arguments to retry without adding a second clip.
    pub request_id: Option<String>,
}
/// Choices offered to the user; the Nuzky AI panel shows them as buttons.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SuggestOptions {
    /// The question, short, in the user's language.
    pub question: Option<String>,
    /// 2 to 6 choices. The label the user picks comes back as their next message.
    pub options: Vec<Choice>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// What the button says, at most 80 characters.
    pub label: String,
    /// One short line on what happens with this choice.
    pub detail: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Inspect {
    /// 1 to 16 timeline times. Leave out with sample "changes".
    pub times_us: Option<Vec<i64>>,
    pub width: Option<u32>,
    #[serde(default)]
    pub safe_area: bool,
    /// "changes": pick the frames that look different within range_us instead of given times.
    pub sample: Option<Sample>,
    /// With sample "changes": half-open timeline range, the whole timeline when left out.
    pub range_us: Option<[i64; 2]>,
    /// With sample "changes": the next value of the previous page; it carries the range.
    pub cursor: Option<String>,
    /// With sample "changes": frames per page, 1 to 16, default 16.
    pub max_frames: Option<usize>,
    /// With sample "changes": how many of 64 hash bits a frame must differ in from each of the
    /// last four kept frames, default 16. Gestures within one shot mostly stay below it, a cut to
    /// other footage differs in 30 or more.
    pub min_change: Option<u32>,
    /// The job_id of a finished export_video you started: shows times_us of the exported
    /// file itself instead of the timeline. Only times_us and width go with it.
    pub export_job_id: Option<String>,
    /// A graphic's clip: frames across the whole graphic over its footage unless times_us gives
    /// them, with its findings, the contrast of each text and how each node moves at those times.
    pub clip_id: Option<String>,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Sample {
    Changes,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Activity {
    /// Half-open timeline range, the whole timeline when left out.
    pub range_us: Option<[i64; 2]>,
    /// Points of each curve, 8 to 200, default 60.
    pub points: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Waveform {
    /// Half-open timeline range, at most 60 s; with each_cut the part whose cuts to draw, the whole timeline when
    /// left out.
    pub range_us: Option<[i64; 2]>,
    /// One picture of each cut in the range, a second on each side of it, at most 16 a call.
    pub each_cut: Option<bool>,
    /// Picture width in pixels, 400 to 2400, default 1200, or 600 for each cut.
    pub width: Option<u32>,
}
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisKind {
    Silences,
    Loudness,
    Scenes,
    /// Filler words and hesitations: over the whole timeline at once, or of one asset as a job.
    Fillers,
    /// Restarted sentences and filler words over the whole timeline, returned at once.
    Retakes,
    /// Sentences said with emphasis, for a punch-in, over the whole timeline, returned at once.
    Emphasis,
    /// Frames of the whole timeline worth a cover or thumbnail, as a job.
    ThumbnailFrames,
    /// Text and stickers hiding faces over the whole timeline, with suggested edits, as a job.
    CoveredFaces,
    /// Tempo, beats, bars, drops and sections of a song, as a job.
    Beats,
    /// Where the picture of the main track stays the same, in timeline time, as a job.
    Still,
}
#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnalysisParams {
    pub threshold_db: Option<f32>,
    pub min_silence_us: Option<i64>,
    pub pad_us: Option<i64>,
    pub window_us: Option<i64>,
    pub threshold: Option<f32>,
    pub min_gap_us: Option<i64>,
    /// thumbnail_frames: "9:16" (Reels, TikTok) or "16:9" (YouTube) framing counts in the score;
    /// the canvas's own shape by default.
    pub format: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Analyze {
    pub kind: AnalysisKind,
    /// Required for silences, loudness, scenes and beats; with fillers it reads that asset only. Omit for retakes, emphasis, thumbnail_frames, covered_faces and still.
    pub asset_id: Option<String>,
    #[serde(default)]
    pub params: AnalysisParams,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SegmentSubject {
    /// Timeline time of the frame, integer microseconds.
    pub time_us: Option<i64>,
    /// Instead of time_us: the picture of this cover, its image or its frame.
    pub format: Option<ThumbnailFormat>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Transcribe {
    pub asset_ids: Option<Vec<String>>,
    pub language: Option<String>,
    /// Installed model name or absolute local .bin path. Defaults to best installed.
    pub model: Option<String>,
}
#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetTranscript {
    /// Half-open timeline interval; word indices remain global.
    pub range_us: Option<[i64; 2]>,
    /// sentences leaves out words and pauses, to read a long video cheaply.
    pub detail: Option<TranscriptDetail>,
    /// Sentences per page, 1-500 (100 with a cursor); a page also ends at about 45000 characters.
    pub limit: Option<usize>,
    /// next_cursor of the page before.
    pub cursor: Option<String>,
}
#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GetCuts {
    /// Only these clips of the main track; every one when left out.
    pub clip_ids: Option<Vec<String>>,
    /// next_cursor of the page before, with the same clip_ids.
    pub cursor: Option<String>,
    /// A NEW .json file to write every cut to at once instead of answering a page of them; relative paths resolve
    /// beside the project. Requires --allow-write.
    pub path: Option<String>,
}
#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FindBroll {
    /// INCLUSIVE word range [from,to] of get_transcript to find B-roll for; the whole transcript sentence by sentence
    /// when left out.
    pub words: Option<[usize; 2]>,
    /// get_transcript's transcript_key the word numbers belong to; required with words.
    pub transcript_key: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TranscriptDetail {
    Full,
    Sentences,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditTranscript {
    /// Required unless dry_run is true.
    pub run_id: Option<String>,
    /// Reuse this id with identical arguments to retry a failed save without cutting twice.
    pub request_id: Option<String>,
    pub transcript_key: String,
    /// Inclusive zero-based word indices [from,to].
    pub delete: Option<Vec<[usize; 2]>>,
    /// Inclusive zero-based word indices [from,to]. Mutually exclusive with delete.
    pub keep: Option<Vec<[usize; 2]>>,
    /// after_word of hesitations from analyze fillers, cut as deleted words would be.
    pub delete_hesitations: Option<Vec<usize>>,
    pub pace: Option<Pace>,
    pub shorten_pauses_us: Option<i64>,
    /// Speed pauses up this many times, more than 1 and up to 10, instead of cutting them: the silence over
    /// shorten_pauses_us between kept words, and before the first and after the last, plays faster, so the picture
    /// never jumps. 2 to 4 suits a speaker who moves or shows things with their hands. Deleted words are still cut.
    pub speed_up_pauses: Option<f32>,
    /// Maximum silence before a kept word at a cut, 0-1000000 us; overrides EDIT.md Settings.
    pub keep_before_word_us: Option<i64>,
    /// Maximum silence after a kept word at a cut, 0-1000000 us; overrides EDIT.md Settings.
    pub keep_after_word_us: Option<i64>,
    /// Set by rough_cut when it reframes the footage for Reels, TikTok or Shorts; never an argument.
    #[serde(skip)]
    pub reel: bool,
    #[serde(default)]
    pub dry_run: bool,
}
/// How pauses go, as the user asks: fast leaves no breath, natural keeps each by what it does, calm cuts only dead ones.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    Fast,
    Natural,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Jumps {
    Hide,
    Keep,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChooseTake {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without choosing twice.
    pub request_id: Option<String>,
    /// takes_key of analyze retakes: refused once the takes changed.
    pub takes_key: String,
    /// Index into analyze retakes' takes.
    pub group: usize,
    /// Index into that group's takes.
    pub take: usize,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CorrectWords {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without correcting twice.
    pub request_id: Option<String>,
    pub transcript_key: String,
    pub corrections: Vec<WordFix>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WordFix {
    /// get_transcript word index.
    pub i: usize,
    /// What the word should read, punctuation included: one line, at most 100 characters.
    pub text: String,
    /// The word's text as get_transcript shows it now. If it reads otherwise, the whole call is
    /// refused with WORD_MISMATCH and nothing changes.
    pub expected: Option<String>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyZooms {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without zooming twice.
    pub request_id: Option<String>,
    /// get_transcript's transcript_key, also returned by analyze(kind: "emphasis").
    pub transcript_key: String,
    /// Punch-ins on INCLUSIVE word ranges, such as analyze(kind: "emphasis").zooms.
    pub zooms: Vec<crate::zooms::WordZoom>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CutToBeats {
    /// Required unless dry_run is true.
    pub run_id: Option<String>,
    /// Reuse this id with identical arguments to retry a failed save without cutting twice.
    pub request_id: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
    /// The song's clip; by default the only clip on an audio track that keeps its place.
    pub music_clip_id: Option<String>,
    /// How often the picture changes from where the beat is steady; the intro before it stays one piece.
    pub every: Option<crate::beats::Every>,
    /// Later changes of rhythm, each from a beat on: {from: "drop" or a beat index, every}.
    pub changes: Option<Vec<crate::beats::Change>>,
    /// The footage, used in turn; the main track's clips in order when left out.
    pub shots: Option<Vec<crate::beats::Shot>>,
    /// Where the video ends, timeline microseconds; by default the last bar line before the song or the footage ends.
    pub end_us: Option<i64>,
    /// The footage's own sound: mute (the default) or keep.
    pub video_sound: Option<VideoSound>,
}
#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VideoSound {
    Mute,
    Keep,
}
impl CutToBeats {
    pub fn options(&self) -> crate::beats::Options {
        crate::beats::Options {
            music_clip_id: self.music_clip_id.clone(),
            every: self.every,
            changes: self.changes.clone().unwrap_or_default(),
            shots: self.shots.clone(),
            end_us: self.end_us,
            keep_video_sound: self.video_sound == Some(VideoSound::Keep),
        }
    }
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeReels {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without proposing twice.
    pub request_id: Option<String>,
    pub transcript_key: String,
    /// Replace every reel proposed before; reels already made stay.
    pub candidates: Vec<crate::reels::ReelProposal>,
    /// Longest reel once made, 60 s by default.
    pub max_duration_us: Option<i64>,
    /// Pauses longer than this are shortened to it when the reels are measured, trimmed and made, except a pause
    /// inside one clip that would lose less than 250 ms; left out, the creator's style's edit_transcript
    /// shorten_pauses_us, else 300000.
    pub shorten_pauses_us: Option<i64>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProposeChapters {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without proposing twice.
    pub request_id: Option<String>,
    pub transcript_key: String,
    /// In the order they play; [] removes the chapters.
    pub chapters: Vec<crate::chapters::ChapterProposal>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MakeReels {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without making the reels twice.
    pub request_id: Option<String>,
    /// Ids from get_state's reel_candidates.
    pub ids: Vec<String>,
    /// crop (default) fills the 9:16 frame with the middle of the picture; blur fits the whole picture with a
    /// blurred copy behind.
    pub canvas: Option<crate::reels::Framing>,
    /// What each reel also gets, like {"clean": true, "captions": true, "zooms": true}: clean cuts retakes, fillers
    /// and hesitations, captions are made as build_captions makes them without arguments, zooms punch in on the
    /// sentences said with emphasis. Left out, a reel gets none of them. A step that cannot run is left out of that
    /// reel and named in its `skipped`.
    pub finish: Option<crate::reels::Finish>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoomOnClicks {
    /// Required unless dry_run is true.
    pub run_id: Option<String>,
    /// Only plan: the clicks and zooms, without changing the clip.
    #[serde(default)]
    pub dry_run: bool,
    /// A video clip of a screen recording made with Record screen; every such clip when left out.
    pub clip_id: Option<String>,
    /// How far each zoom goes, as a multiple of the clip's framing, 1 to 4; by default 1.8 on a picture that fits the
    /// frame and at least 1.25 on one that fills it.
    pub scale: Option<f32>,
    /// Zoom only on the clicks at these timeline times, as dry_run lists them; every click when left out.
    pub at_us: Option<Vec<i64>>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApplyMotion {
    pub run_id: String,
    /// Reuse this id with identical arguments to retry a failed save without applying twice.
    pub request_id: Option<String>,
    /// A video or image clip on any track. Leave out to move every main-track clip under range_us.
    pub clip_id: Option<String>,
    /// Half-open timeline range the motion runs over, such as one sentence from get_transcript
    /// word times; with clip_id, the clip's whole length when left out.
    pub range_us: Option<[i64; 2]>,
    pub kind: MotionKind,
    /// How far it zooms, as a fraction: 0.06 subtle, 0.1, 0.15 strong; 0.02 to 0.5.
    pub strength: f64,
}
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum JobAction {
    Get,
    Wait,
    Cancel,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub job_id: String,
    pub action: JobAction,
    pub timeout_s: Option<u64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RoughCut {
    /// get_transcript's transcript_key; read the transcript and both analyses before deciding what goes.
    pub transcript_key: String,
    /// INCLUSIVE word ranges to cut: the analysis's suggested_delete you kept and your own slips. Empty shortens the
    /// pauses only.
    #[serde(default)]
    pub delete: Vec<[usize; 2]>,
    /// after_word of each hesitation from analyze fillers to cut.
    #[serde(default)]
    pub delete_hesitations: Vec<usize>,
    pub pace: Option<Pace>,
    /// hide punches in where the speaker jumps; left out, the creator's style decides, else hide.
    pub jumps: Option<Jumps>,
    /// "9:16", "4:5" or "1:1": footage of another shape is reframed to it, following the speaker's face, before the
    /// captions. Left out, the canvas stays.
    pub format: Option<String>,
    /// Captions over the speech as build_captions makes them without arguments. Default true.
    pub captions: Option<bool>,
    /// A short title of the video in its language, at most 80 characters, as build_captions takes it.
    pub project_name: Option<String>,
    /// Mixes the sound too, as mix_sound does, only when the user asked for it: "voice" for the voice alone, or the music.
    pub sound: Option<String>,
    /// A NEW file to export to once the run is kept, with preset; relative paths resolve beside the project.
    pub path: Option<String>,
    pub preset: Option<Delivery>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Captions {
    pub run_id: String,
    /// Caption only over these clips, replacing only captions that start there and keeping the rest.
    pub clip_ids: Option<Vec<String>>,
    /// A full caption style, including optional keywords {color, pick}; leave it out to use style_preset, the
    /// creator's learned look or Reel.
    pub style: Option<TextStyle>,
    /// A built-in style package: reel, outline, yellow, box, clean, karaoke, green_box, hormozi,
    /// hormozi_green, spotlight, impact, headline, punchline, neon, neon_blue, yellow_box,
    /// white_box, minimal or typewriter; or a saved style from My styles by name.
    /// A package brings its font when it has one, entry/exit animations for every caption
    /// and its key word colour. Karaoke and green_box highlight the word being spoken.
    pub style_preset: Option<String>,
    pub max_words: Option<usize>,
    pub max_chars: Option<usize>,
    /// Where the captions go, only the fields to change, e.g. {"y": 0.3}: x and y offset the centre from the
    /// canvas centre as a fraction of its width and height. Captions start at x 0, y 0.15, scale 1; rebuilt
    /// captions start where the captions they replace were.
    pub transform: Option<TransformPatch>,
    /// A short title of the video from what is said in it, in its language, at most 80 characters. Nuzky names
    /// the project so in the same step only while it is still called "Untitled project"; a name someone gave stays.
    pub project_name: Option<String>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TranslateCaptions {
    /// The language to translate into, an ISO 639-1 code: en, cs, sk, de, pl, es, fr, it or uk.
    pub language: String,
    /// The captions track of the speech to translate; leave it out when the project has one.
    pub track_id: Option<String>,
    /// Leave out to read the sentences. With it, the translation of every sentence read, in order.
    pub translations: Option<Vec<Translation>>,
    /// The key the sentences came with; required with translations.
    pub key: Option<String>,
    /// Required with translations.
    pub run_id: Option<String>,
    /// A full caption style for the translation; leave it out to keep the translation's own look.
    pub style: Option<TextStyle>,
    /// A built-in style package or a saved style from My styles by name, as for build_captions.
    pub style_preset: Option<String>,
    /// Most words of one translated caption, 5 when left out.
    pub max_words: Option<usize>,
    /// Most characters of one translated caption, 30 when left out.
    pub max_chars: Option<usize>,
    /// Where the translated captions go, only the fields to change, as for build_captions.
    pub transform: Option<TransformPatch>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Translation {
    /// The sentence's i.
    pub i: usize,
    /// What it says in the language, "" to show nothing for it.
    pub text: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub path: String,
    /// "reels": 1080x1920, 30 fps, 9:16; "shorts": 1080x1920, project fps, 9:16;
    /// "youtube_1080p": 1920x1080, project fps, 16:9; "youtube_4k": 3840x2160, project fps, 16:9;
    /// "instagram_feed": 1080x1350, 30 fps, 4:5; "square": 1080x1080, 30 fps, 1:1.
    /// Each needs the listed canvas ratio and levels sound to -14 LUFS with true peak <= -1 dBTP, or stays under it
    /// where more would bring quiet music up to loud speech.
    /// YouTube and Shorts keep project fps or the given fps, max 60; the others fix 30.
    pub preset: Option<Delivery>,
    /// Short side in pixels, e.g. 1080 for a 1080x1920 reel. Required without preset; with a
    /// preset leave it out or give the preset's own value.
    pub resolution: Option<u32>,
    /// Required without preset. YouTube and Shorts keep project fps when omitted, or accept up to
    /// 60; the other presets require 30 when given.
    pub fps: Option<u32>,
    /// Defaults to recommended.
    pub quality: Option<Quality>,
    /// true writes HDR: 10-bit HEVC in HLG BT.2020, as iPhones record HDR, keeping the brightness and colour of the
    /// HDR footage (clip_metadata hdr: true); SDR clips, text and captions sit at HDR reference white. Only for a
    /// video with HDR footage, which HDR_UNAVAILABLE says otherwise. Default false: H.264 in SDR, as the preview shows.
    #[serde(default)]
    pub hdr: bool,
    /// Timeline ranges [start_us, end_us) left out of this file only, cut as rippleDeleteRanges cuts them, such
    /// as the other hooks when exporting one variant per hook. The project does not change.
    #[serde(default)]
    pub leave_out_us: Vec<[i64; 2]>,
    /// Only this timeline range [start_us, end_us) goes into the file, as the project shows and plays it there, such
    /// as a moment to use elsewhere. A video starts on the first frame at or after start_us. Not with leave_out_us or
    /// chapters.
    pub range_us: Option<[i64; 2]>,
    /// Also write the chapters list beside the video as <name>.chapters.txt, timed on this file.
    #[serde(default)]
    pub chapters: bool,
    /// true writes only the sound, as the timeline plays it and as long as it, 48 kHz stereo, in the format the path
    /// ends in: .wav (24-bit PCM) or .flac (24-bit lossless) to edit elsewhere, .m4a (AAC) or .mp3 at 192 kbps to share.
    /// Takes no preset, resolution, fps, quality, hdr or chapters.
    #[serde(default)]
    pub audio_only: bool,
    /// With audio_only: "project" (default) keeps the project's levels, "podcast" levels to -16 LUFS and "social" to
    /// -14 LUFS, both with true peak <= -1 dBTP, or under it where more would change the balance of speech and music.
    pub loudness: Option<AudioLoudness>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InspectImage {
    pub asset_id: String,
    /// Pixels on the long side, 96 to 1536; 768 by default.
    pub size: Option<u32>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipMetadata {
    /// Files of get_state assets; every file the user brought when left out.
    pub asset_ids: Option<Vec<String>>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameSheet {
    /// A video or image clip of the timeline; its file is shown, with each frame's timeline time.
    pub clip_id: Option<String>,
    /// Instead of clip_id: a file of get_state assets, also one not on the timeline.
    pub asset_id: Option<String>,
    /// Half-open range in the file's own microseconds; the part the clip shows, or the file's chosen part or all of it.
    pub range_us: Option<[i64; 2]>,
    /// Frames spread evenly over the range, 1 to 16, default 12.
    pub count: Option<usize>,
    /// Instead of count: 1 to 16 times of the file.
    pub times_us: Option<Vec<i64>>,
    /// Pixels of each frame's width, 96 to 1280, default 240.
    pub width: Option<u32>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QuietPoint {
    /// Timeline time to cut near, integer microseconds.
    pub time_us: Option<i64>,
    /// Instead of time_us: up to 32 times, each answered as time_us would be, in `points`.
    pub times_us: Option<Vec<i64>>,
    /// How far either side to listen, 20000 to 5000000, default 300000.
    pub within_us: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DescribeClip {
    /// A video or image clip of the timeline.
    pub clip_id: Option<String>,
    /// Instead of clip_id: a file of get_state assets, also one not on the timeline.
    pub asset_id: Option<String>,
    /// Half-open range in the file's own microseconds; the part the clip shows by default.
    pub range_us: Option<[i64; 2]>,
    /// Most shots described, 1 to 16, default 6.
    pub max_shots: Option<usize>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackObject {
    /// What to follow in a few English words, such as "dog", "red car" or "the man's face".
    pub words: String,
    /// A video or image clip of the timeline.
    pub clip_id: Option<String>,
    /// Instead of clip_id: a file of get_state assets.
    pub asset_id: Option<String>,
    /// Half-open range in the file's own microseconds; the part the clip shows by default.
    pub range_us: Option<[i64; 2]>,
    /// Microseconds between looks, 100000 to 10000000; by default 500000, or wider so a range takes at most 60.
    pub every_us: Option<i64>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InspectThumbnail {
    pub format: ThumbnailFormat,
    /// Pixels, 96 to the thumbnail's own width; half of it by default.
    pub width: Option<u32>,
    /// Shades what the apps cover: outside the Reels safe area and the 3:4 profile grid on a cover, the
    /// duration badge on a YouTube thumbnail.
    #[serde(default)]
    pub safe_zones: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportTimeline {
    /// A new file; its extension picks the editor: .xml for Premiere Pro, .fcpxml for Final Cut Pro and DaVinci
    /// Resolve, .otio for OpenTimelineIO. Relative paths resolve beside the project.
    pub path: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportThumbnail {
    pub format: ThumbnailFormat,
    /// A new .png, .jpg or .jpeg file; relative paths resolve beside the project.
    pub path: String,
}

impl Captions {
    /// The style asked for: a full style or a preset with its animations; when neither is given, the
    /// creator's learned look on a canvas of this size, else Reel.
    pub fn look(&self, from: &mut crate::style::Defaults, canvas: (u32, u32)) -> anyhow::Result<CaptionPreset> {
        let plain = |style| CaptionPreset { name: String::new(), style, anim_in: None, anim_out: None };
        let scaled = |mut preset: CaptionPreset| {
            preset.style.scale_pixels(unit_of(canvas.0, canvas.1));
            preset
        };
        match (&self.style, &self.style_preset) {
            (Some(_), Some(_)) => anyhow::bail!("INVALID_ARGUMENTS: give style or style_preset, not both"),
            (Some(style), None) => Ok(plain(style.clone())),
            (None, Some(name)) => crate::caption_styles::find(name).map(scaled),
            (None, None) => Ok(from.caption_style(canvas).map_or_else(|| scaled(reel()), plain)),
        }
    }

    /// The limits given, else the creator's, else Reel's.
    pub fn grouping(&self, from: &mut crate::style::Defaults) -> nuzky_analysis::CaptionGrouping {
        let defaults = nuzky_analysis::CaptionGrouping::default();
        nuzky_analysis::CaptionGrouping {
            max_words: self.max_words.or_else(|| from.max_words()).unwrap_or(defaults.max_words),
            max_chars: self.max_chars.or_else(|| from.max_chars()).unwrap_or(defaults.max_chars),
            ..defaults
        }
    }
}

pub fn reel() -> CaptionPreset {
    nuzky_engine::edit::caption_presets()[0].clone()
}

#[cfg(test)]
pub fn reel_style() -> nuzky_engine::model::TextStyle {
    reel().style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_scale_presets_and_fallback_to_canvas_pixels() {
        for preset in [Some("reel"), None] {
            let args: Captions = serde_json::from_value(serde_json::json!({
                "run_id": "run", "style_preset": preset
            }))
            .unwrap();
            let style = args.look(&mut crate::style::Defaults::default(), (2160, 3840)).unwrap().style;
            let reference = reel_style();
            assert_eq!(style.font_size, reference.font_size * 2.0);
            assert_eq!(style.stroke_width, reference.stroke_width * 2.0);
        }
        let reference = TextStyle { max_width: Some(800.0), ..reel_style() };
        let args: Captions = serde_json::from_value(serde_json::json!({
            "run_id": "run", "style": reference
        }))
        .unwrap();
        assert_eq!(args.look(&mut crate::style::Defaults::default(), (2160, 3840)).unwrap().style, reference);
    }

    #[test]
    fn captions_pick_a_preset_by_name() {
        let captions = |value: serde_json::Value| {
            let mut args = serde_json::json!({"run_id": "run"});
            args.as_object_mut().unwrap().extend(value.as_object().unwrap().clone());
            serde_json::from_value::<Captions>(args)
                .unwrap()
                .look(&mut crate::style::Defaults::default(), (1080, 1920))
                .map(|look| look.style)
        };
        let karaoke = captions(serde_json::json!({"style_preset": "karaoke"})).unwrap();
        assert_eq!(karaoke.highlight.as_deref(), Some("#ffe14d"));
        assert_eq!(karaoke.font_size, reel_style().font_size);
        let boxed = captions(serde_json::json!({"style_preset": "Green_Box"})).unwrap();
        assert_eq!((boxed.highlight.as_deref(), boxed.background.is_some()), (Some("#4ade80"), true));
        let unknown = captions(serde_json::json!({"style_preset": "unknown_caption_package"})).unwrap_err().to_string();
        assert!(unknown.starts_with("INVALID_ARGUMENTS") && unknown.contains("karaoke, green_box"), "{unknown}");
        let both = captions(
            serde_json::json!({"style_preset": "karaoke", "style": serde_json::to_value(reel_style()).unwrap()}),
        );
        assert!(both.unwrap_err().to_string().starts_with("INVALID_ARGUMENTS"));
    }
}
