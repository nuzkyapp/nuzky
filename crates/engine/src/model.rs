//! Project file format. Everything the renderer needs to produce a frame lives here,
//! so the same JSON renders identically in the app and in the CLI.
//!
//! Times are integer microseconds on the timeline (`*_us`).

use serde::{Deserialize, Serialize};

use crate::graphics::scene::needs_format_5;
use crate::timelines::Timeline;

/// The newest project format this Nuzky reads and writes. A project's file says the oldest format that holds it
/// (`Project::format`), so Nuzky 0.1.15, which reads format 1 only, still opens every project that needs nothing newer.
pub const PROJECT_VERSION: u32 = 20;
pub const SAMPLE_RATE: u32 = 48_000;
pub const CHANNELS: usize = 2;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub canvas: Canvas,
    pub assets: Vec<Asset>,
    /// Compositing order: index 0 is the bottom layer (the main track).
    pub tracks: Vec<Track>,
    /// Recognised words the user corrected. Transcripts belong to the media files and are
    /// shared by every project, so the corrections live here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub word_corrections: Vec<WordCorrection>,
    /// Covers and thumbnails of the video, at most one per format.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thumbnails: Vec<Thumbnail>,
    /// Moments of a long video that could each be a reel of their own, in timeline order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reel_candidates: Vec<ReelCandidate>,
    /// The video's chapters for YouTube, in the order they play (`chapters::place`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    /// The timeline of another editor the project was opened from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub imported: Option<Imported>,
    /// What the creator reads while recording a voiceover, as they pasted or wrote it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub script: String,
    /// Edits of main-track clips leave every other track where it is, instead of cutting and moving them with the
    /// picture (`LinkTracks`). Left out while false, so a project that never unlinked saves as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unlinked: bool,
    /// What cuts made from the transcript took out, oldest first, so the transcript shows it struck through and it
    /// can come back (`EditCmd::RestoreSpeechCuts`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub speech_cuts: Vec<SpeechCut>,
    /// How another finished video is cut, which the AI follows in this project instead of the creator's style.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub template: Option<ProjectTemplate>,
    /// How captions look while the project has none, as the template it was made from had them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub caption_look: Option<CaptionLook>,
    /// Every timeline of the project in the user's order, once it has had more than one. The open one names itself
    /// here and keeps its content in the fields above; see `timelines`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub timelines: Vec<Timeline>,
    /// The team the video is made for, whose library and style apply to it; none for a personal one. The person says so
    /// beside the history: no undo, version or agent changes it (`Editor::set_team`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub team: Option<ProjectTeam>,
}

/// A team as a project names it: by its id, and by the name to show once the account is no longer in it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTeam {
    pub id: String,
    pub name: String,
}

/// The look, place and length of captions, without their words.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaptionLook {
    pub style: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_in: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_out: Option<Animation>,
    #[serde(default)]
    pub transform: Transform,
    /// The most words a caption holds, for captions kept short.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub max_words: Option<usize>,
}

/// A finished video the user chose to cut this project like, as rules an agent follows: only how it is edited,
/// measured as numbers, never its picture, sound or words.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectTemplate {
    /// The video's file name, without its folder.
    pub name: String,
    /// One line for each rule kept, as the app lists them.
    #[serde(default)]
    pub summaries: Vec<String>,
    /// The rules as Markdown, with a Settings table whose rows stand in for tool arguments, as in EDIT.md.
    pub text: String,
}

/// The longest template a project keeps, and the longest name of its video.
pub const MAX_TEMPLATE_CHARS: usize = 20_000;
pub const MAX_TEMPLATE_NAME_CHARS: usize = 255;
pub const MAX_TEMPLATE_SUMMARIES: usize = 16;

/// Why a transcript cut took its part out, so cuts of one kind can come back together.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub enum CutKind {
    /// Silence between words, shortened.
    Pause,
    /// A sound such as "eee" that recognition did not write.
    Hesitation,
    /// Filler words such as "ehm" or "jakoby".
    Filler,
    /// An earlier attempt at a sentence said again.
    Retake,
    /// Words the user, or an agent, chose to delete.
    Manual,
}

/// The moment of a media file that plays right next to a cut, which finds the cut again after later edits.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CutEdge {
    pub asset_id: String,
    pub source_us: i64,
    /// The clip that played it beside the cut, which tells copies of one take apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub clip_id: Option<String>,
}

/// What a transcript cut took out of one track.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CutTrack {
    /// The track as it was, holding what the cut took out of it as its clips, timed from the cut's start; each keeps
    /// the id of the clip it was part of.
    pub track: Track,
    /// The track's place in the stack, for a track the cut left empty.
    pub index: usize,
    /// For each clip, the piece of the same clip the cut left right after it, which it joins again.
    pub joins: Vec<Option<String>>,
    /// How far before the cut's start its clips reach, from where their times count: a clip the cut took away whole,
    /// such as a caption whose words were all cut, is kept whole, with the silence around its words.
    #[serde(default, skip_serializing_if = "is_zero_us")]
    pub lead_us: i64,
}

/// A part of the timeline a transcript cut took out (`EditCmd::CutSpeech`), kept until it is restored.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeechCut {
    pub id: String,
    pub kind: CutKind,
    /// How long it was on the timeline.
    pub duration_us: i64,
    /// What played right before it and right after it; either finds where it lies now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub before: Option<CutEdge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub after: Option<CutEdge>,
    /// Every track it cut, also the ones it took nothing from, which open again when it comes back.
    pub tracks: Vec<CutTrack>,
    /// The tracks it left in place, such as music, which stay so when it comes back; tracks made since open as
    /// tracks that follow the picture do.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// The most cuts a project keeps; past it, the oldest go.
pub const MAX_SPEECH_CUTS: usize = 2000;

/// The longest voiceover script, in characters: about an hour of speech.
pub const MAX_SCRIPT_CHARS: usize = 60_000;

/// A chapter of the video. It belongs to the word it opens with, as transcripts belong to their files, so it
/// follows every cut and speed change; the first chapter starts at 0:00 whatever its word.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub title: String,
    /// The file the chapter's first word is said in.
    pub asset_id: String,
    /// Where that word starts in the file.
    pub source_us: i64,
}

/// The longest chapter title, in characters, and the most chapters a project keeps.
pub const MAX_CHAPTER_TITLE_CHARS: usize = 100;
pub const MAX_CHAPTERS: usize = 100;

/// A timeline cut in another editor, such as a CapCut draft, as it was opened into this project.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    /// Such as "CapCut".
    pub editor: String,
    /// The timeline's folder or file, as it was opened. Opening never changes it.
    pub path: String,
    /// When the timeline was last saved before it was opened, in milliseconds since 1970; 0 when it does not say.
    #[serde(default)]
    pub modified_ms: i64,
    /// One line for each kind of thing in it that did not come over, in plain words.
    pub left_out: Vec<String>,
}

/// The most lines an imported timeline keeps of what did not come over, and the longest of them.
pub const MAX_LEFT_OUT: usize = 200;
pub const MAX_LEFT_OUT_CHARS: usize = 300;

/// A moment proposed as a reel, by an agent or found by Nuzky. It is the transcript's words `from` to `to`, inclusive, which played
/// from `start_us` to `end_us` when it was proposed; a reel is made of it only while they still do.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReelCandidate {
    pub id: String,
    pub from: usize,
    pub to: usize,
    pub start_us: i64,
    pub end_us: i64,
    pub title: String,
    /// The sentence the reel opens with.
    pub hook: String,
    /// Why it works on its own.
    pub why: String,
    /// How long the reel is once made: the words, the silence kept around them and pauses shortened as cuts do.
    pub duration_us: i64,
    /// 0 to 1, higher is better.
    pub score: f32,
    pub status: ReelStatus,
    /// The reel's own project, once made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_path: Option<String>,
    /// The reel's cover; nothing makes it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<Thumbnail>,
    /// The pause length `duration_us` was measured with, which trimming and making the reel keep. Candidates
    /// proposed before it was kept were all measured with 300 ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shorten_pauses_us: Option<i64>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ReelStatus {
    Proposed,
    Picked,
    Rejected,
    /// Its project exists at `project_path`.
    Made,
}

/// The longest title, reason and hook of a reel candidate, in characters.
pub const MAX_REEL_TITLE_CHARS: usize = 100;
pub const MAX_REEL_WHY_CHARS: usize = 300;
pub const MAX_REEL_HOOK_CHARS: usize = 1000;

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum ThumbnailFormat {
    /// Reels, TikTok and Shorts cover, 1080 × 1920.
    #[serde(rename = "cover_9x16")]
    Cover9x16,
    /// YouTube thumbnail, 1280 × 720.
    #[serde(rename = "youtube_16x9")]
    Youtube16x9,
}

impl ThumbnailFormat {
    pub fn size(self) -> (u32, u32) {
        match self {
            ThumbnailFormat::Cover9x16 => (1080, 1920),
            ThumbnailFormat::Youtube16x9 => (1280, 720),
        }
    }
}

/// A still made from one frame of the video: a background, the person cut out of the frame, an
/// outline around them and text, some of it behind them. Sizes are in thumbnail pixels.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Thumbnail {
    pub format: ThumbnailFormat,
    /// The frame, as the video shows it at this timeline time without its text tracks.
    pub time_us: i64,
    /// An image of the project drawn instead of the frame, such as one an agent generated; `time_us` is
    /// then unused. `frame` places it as it places the frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Where the frame sits, as for clips: scale 1 fits the whole frame inside the thumbnail, x and y move its
    /// centre by fractions of the thumbnail, crop cuts its edges without moving the rest.
    #[serde(default)]
    pub frame: Transform,
    #[serde(default)]
    pub background: ThumbnailBackground,
    /// Bottom to top.
    #[serde(default)]
    pub texts: Vec<ThumbnailText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline: Option<ThumbnailOutline>,
    /// Images of the project drawn over the cover, such as a logo, bottom to top: in front of the person and their
    /// outline, behind the texts in front.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlays: Vec<ThumbnailOverlay>,
}

/// An image on a thumbnail, its transparency kept.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailOverlay {
    pub asset_id: String,
    /// As for the frame: scale 1 fits the whole image inside the thumbnail, x and y move its centre by fractions of
    /// the thumbnail.
    pub transform: Transform,
}

impl Thumbnail {
    /// The person is cut out of the frame whenever something goes between them and the rest of the
    /// picture: text behind them, an outline, or a background that is not the frame as it is.
    pub fn needs_mask(&self) -> bool {
        let b = &self.background;
        self.texts.iter().any(|t| t.behind) || self.outline.is_some() || !b.picture || b.blur > 0.0 || b.dim > 0.0
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ThumbnailBackground {
    /// A copy of the frame behind the person: the frame as placed, enlarged about its centre until it covers
    /// the thumbnail. False shows only `color`.
    pub picture: bool,
    /// Blur of that copy, 0 (sharp) to 1 (strongest).
    pub blur: f32,
    /// How much darker the background gets, 0 (unchanged) to 1 (black).
    pub dim: f32,
    /// `#rrggbb` under everything.
    pub color: String,
}

impl Default for ThumbnailBackground {
    fn default() -> Self {
        Self { picture: true, blur: 0.0, dim: 0.0, color: "#000000".into() }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailText {
    pub text: String,
    /// Font size and outline in thumbnail pixels; lines wrap at 90% of the thumbnail width by default.
    pub style: TextStyle,
    #[serde(default)]
    pub transform: Transform,
    /// Drawn behind the person, so their head can cover part of it.
    #[serde(default)]
    pub behind: bool,
}

/// A solid line around the person, like a sticker's edge.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThumbnailOutline {
    /// `#rrggbb` or `#rrggbbaa`
    pub color: String,
    /// Thumbnail pixels, up to 100.
    pub width: f32,
}

/// Longest corrected word, in characters.
pub const MAX_CORRECTION_CHARS: usize = 100;

/// A word as the user corrected it. It applies only while the file's transcript has a word that
/// starts at `source_start_us` with the `original` text: recognised again differently, the
/// correction does nothing, and it never moves to another word.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WordCorrection {
    pub asset_id: String,
    /// Where the word starts in its media file.
    pub source_start_us: i64,
    /// The word as recognised.
    pub original: String,
    pub text: String,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// `#rrggbb`
    pub background: String,
    /// 0 keeps the solid background. Above 0 a blurred, canvas-filling copy of the
    /// main-track frame shows behind it (CapCut "Canvas: Blur"); 1 is the strongest blur.
    #[serde(default)]
    pub background_blur: f32,
    /// Someone chose this resolution and frame rate as the video's quality, so the export dialog starts from them
    /// instead of the resolution and preset of the last export. Set by `SetCanvas` with a frame rate. Left out while
    /// false, so a project that never chose one saves as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quality_chosen: bool,
}

/// Taller than this is a vertical video, shown in Reels and TikTok under their interface.
const VERTICAL_MIN_RATIO: f32 = 1.7;

/// Where Instagram Reels and TikTok draw nothing over a vertical video, in canvas pixels: clear of
/// the top bar, the like and comment rail on the right and the caption and buttons at the bottom.
/// Conservative values that suit both apps, from 250 / 180 / 500 / 60 px of 1080×1920.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SafeArea {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl SafeArea {
    /// The widest text centred on the canvas that stays inside.
    pub fn centered_width(&self, canvas_width: f32) -> f32 {
        let center = canvas_width / 2.0;
        2.0 * (center - self.left).min(self.right - center)
    }
}

/// The shorter side of the canvas that text, outline and border sizes in presets are made for.
pub const REFERENCE_SIDE: u32 = 1080;
pub const MAX_CANVAS_SIDE: u32 = 7680;
/// The highest canvas frame rate a project may have.
pub const MAX_FPS: u32 = 240;

impl Canvas {
    /// Canvas pixels per pixel of a preset: 1 on 1080p, 2 on 4K.
    pub fn unit(&self) -> f32 {
        unit_of(self.width, self.height)
    }

    /// The app interface's free area on vertical videos; other formats have nothing over them.
    pub fn safe_area(&self) -> Option<SafeArea> {
        let (w, h) = (self.width as f32, self.height as f32);
        (h >= w * VERTICAL_MIN_RATIO).then_some(SafeArea {
            left: w * 60.0 / 1080.0,
            top: h * 250.0 / 1920.0,
            right: w - w * 180.0 / 1080.0,
            bottom: h - h * 500.0 / 1920.0,
        })
    }

    /// Where a title belongs: the safe area on vertical videos, else 5% in from every edge.
    pub fn title_safe(&self) -> SafeArea {
        let (w, h) = (self.width as f32, self.height as f32);
        self.safe_area().unwrap_or(SafeArea { left: w * 0.05, top: h * 0.05, right: w * 0.95, bottom: h * 0.95 })
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum AssetKind {
    #[default]
    Video,
    Audio,
    Image,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: AssetKind,
    /// 0 for still images.
    pub duration_us: i64,
    /// Display size, after applying rotation metadata.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    /// Clockwise rotation from container metadata (0, 90, 180, 270).
    #[serde(default)]
    pub rotation: u32,
    /// Mirrored left to right after the rotation, as front-camera photos can ask in EXIF.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirror: bool,
    /// Where a sound from the sound library came from, so the video can credit it. None for the
    /// user's own files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit: Option<Credit>,
    /// The part of the file the user chose, as from a YouTube video. A new clip takes only this part;
    /// the footage around it stays hidden until a clip's edge is dragged out over it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<Part>,
    /// A place a template keeps for the user's own footage: a plain picture the size of the shot that was there, until
    /// `EditCmd::ReplaceClip` puts footage in its clip.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub empty_shot: bool,
    /// What a sound made from text says and who reads it, so the text can be changed and read again
    /// (`EditCmd::ReplaceSpeech`). None for every other file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech: Option<Speech>,
}

/// How the id of a voice made from a person's own recording starts.
pub const OWN_VOICE: &str = "own-";

/// The text a voice read aloud into a file, and the voice.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Speech {
    pub text: String,
    /// The id of the voice, such as "en-heart".
    pub voice: String,
}

/// A span of a media file, in microseconds from its start.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub start_us: i64,
    pub end_us: i64,
}

/// The licences the sound library offers: both allow monetized videos.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum License {
    /// Public domain dedication; no credit needed.
    #[serde(rename = "cc0")]
    Cc0,
    /// Creative Commons Attribution: the video must credit the author.
    #[serde(rename = "by")]
    CcBy,
}

/// A sound from the library: its source, author and licence.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Credit {
    /// "nuzky" for the sounds built into Nuzky, "openverse" or "freesound".
    pub source: String,
    /// The sound's id at its source.
    pub id: String,
    pub title: String,
    pub author: String,
    pub license: License,
    /// Such as "4.0" or "1.0".
    pub license_version: String,
    /// The licence's page at Creative Commons.
    pub license_url: String,
    /// The sound's page at its source; empty for built-in sounds.
    #[serde(default)]
    pub url: String,
}

impl Credit {
    /// "CC BY 4.0".
    pub fn license_name(&self) -> String {
        match self.license {
            License::Cc0 => format!("CC0 {}", self.license_version),
            License::CcBy => format!("CC BY {}", self.license_version),
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TrackKind {
    Video,
    Audio,
    Text,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub kind: TrackKind,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub hidden: bool,
    /// Ripple cuts leave this track alone, so music keeps playing across them. On for tracks
    /// made for audio files, off for everything else, including sound detached from a video.
    #[serde(default)]
    pub keep_in_place: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    pub clips: Vec<Clip>,
    /// A captions track holding the speech captions translated into this language, an ISO 639-1 code such as
    /// "en". Its captions have no spoken words, so nothing made from the transcript writes into it. `None` on the
    /// captions of the speech and on every other track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub translation: Option<String>,
}

/// Generated captions live on text tracks with this name; other text tracks hold titles.
pub const CAPTIONS_TRACK: &str = "Captions";

/// A language speech is recognised in and captions are translated into (`SpokenLanguage` in `src/lib/transcript.ts`).
#[derive(Debug, Deserialize)]
pub struct CaptionLanguage {
    /// As Whisper names it.
    pub code: String,
    pub name: String,
    /// Measured on recordings only: nobody has edited a real video in it yet.
    #[serde(default)]
    pub experimental: bool,
    /// What its speakers call it, in its own writing.
    pub native: String,
    /// A model's mistakes in it are counted in characters, as it is written without spaces or people put them differently.
    #[serde(default)]
    pub characters: bool,
    /// What computers call it where that is another code: "nb" and "nn" for Norwegian.
    #[serde(default)]
    pub locales: Vec<String>,
}

/// Those the most accurate model gets fewer than 15 of 100 words wrong in, or for those written without spaces about as
/// few (docs/research/2027-01-03-more-languages.md).
pub static CAPTION_LANGUAGES: std::sync::LazyLock<Vec<CaptionLanguage>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/presets/languages.json"))
        .expect("the bundled languages are valid")
});

/// Whether captions in `language` keep it in their style (`TextStyle::language`).
pub fn draws_by_language(language: &str) -> bool {
    matches!(language, "tr" | "az" | "ja" | "zh")
}

/// "English" for "en", or `None` for a language captions are not translated into.
pub fn language_name(code: &str) -> Option<&'static str> {
    CAPTION_LANGUAGES.iter().find(|language| language.code == code).map(|language| language.name.as_str())
}

impl Track {
    /// Captions of the speech or a translation of them.
    pub fn is_captions(&self) -> bool {
        self.kind == TrackKind::Text && self.name == CAPTIONS_TRACK
    }

    /// Captions made from the transcript, which recognition, word corrections and making captions again write.
    pub fn is_speech_captions(&self) -> bool {
        self.is_captions() && self.translation.is_none()
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    pub start_us: i64,
    pub duration_us: i64,
    pub content: ClipContent,
    /// Entry animation over the first `duration_us` of the clip.
    #[serde(default)]
    pub anim_in: Option<Animation>,
    /// Exit animation over the last `duration_us` of the clip.
    #[serde(default)]
    pub anim_out: Option<Animation>,
    /// A movement that repeats for as long as the clip shows, under its entry and exit animations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_loop: Option<LoopAnimation>,
    /// Transform keyframes, `t_us` relative to the clip start. When present they replace
    /// the content transform and are interpolated along each keyframe's `ease`; outside the
    /// range the nearest keyframe holds.
    #[serde(default)]
    pub keyframes: Vec<Keyframe>,
    /// Main track only: transition from the previous clip, centred on the cut.
    #[serde(default)]
    pub transition_in: Option<Transition>,
    /// Looks from plugins drawn over a video or image clip's picture, in order, at most `MAX_CLIP_EFFECTS`. The
    /// project only names them: the shader is the plugin's, so a clip whose plugin is missing draws without it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<Effect>,
    /// A copy that Duplicate as layer put over its clip, which a layout never takes for the clip's Stack copy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub layer: bool,
    /// Which reading of a text aloud (`Asset::speech`) the clip is of: the pieces of the speech and the captions made
    /// from it share it, wherever they are moved, and reading the text again replaces them all. A copy is a reading of
    /// its own, as a reading says every word of its file at most once. Speech that names none is the first of its file (`Clip::reading_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub reading: Option<String>,
}

pub const MAX_CLIP_EFFECTS: usize = 4;

/// A plugin's effect on a clip.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    /// The plugin's id, its folder in Nuzky's plugins.
    pub plugin: String,
    /// The effect's id in the plugin's manifest.
    pub effect: String,
    /// Its name when it was put on the clip, to say what is missing on a computer without the plugin.
    pub name: String,
    /// The plugin's version when it was put on the clip.
    #[serde(default)]
    pub version: String,
    /// Values by param id. The installed manifest bounds them when drawing; one left out takes its default.
    #[serde(default)]
    pub params: std::collections::BTreeMap<String, EffectValue>,
}

/// A number, a toggle, or a colour written #RRGGBB.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum EffectValue {
    Toggle(bool),
    Number(f64),
    Color(String),
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AnimationKind {
    Fade,
    ZoomIn,
    ZoomOut,
    SlideUp,
    SlideDown,
    SlideLeft,
    SlideRight,
    Pop,
    /// Text only; media clips treat it as Fade.
    Typewriter,
    /// Out of a blur, and back into one.
    Blur,
    /// Half a turn while it grows from nothing.
    Spin,
    /// Hangs from the middle of its top edge and swings to rest.
    Swing,
    /// Falls from above and bounces.
    Bounce,
    /// Turns over like a card, about its upright middle.
    Flip,
    /// Uncovered from the left edge to the right, and covered the same way.
    Wipe,
    /// Comes up from behind its own bottom edge, and leaves behind its top one.
    Rise,
}

impl AnimationKind {
    pub const ALL: [AnimationKind; 16] = [
        AnimationKind::Fade,
        AnimationKind::ZoomIn,
        AnimationKind::ZoomOut,
        AnimationKind::SlideUp,
        AnimationKind::SlideDown,
        AnimationKind::SlideLeft,
        AnimationKind::SlideRight,
        AnimationKind::Pop,
        AnimationKind::Typewriter,
        AnimationKind::Blur,
        AnimationKind::Spin,
        AnimationKind::Swing,
        AnimationKind::Bounce,
        AnimationKind::Flip,
        AnimationKind::Wipe,
        AnimationKind::Rise,
    ];
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Animation {
    pub kind: AnimationKind,
    pub duration_us: i64,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LoopKind {
    /// Grows a little and shrinks back.
    Pulse,
    /// Hops up and lands.
    Bounce,
    /// Drifts up and down.
    Float,
    /// Rocks from side to side about its middle.
    Sway,
    /// Trembles.
    Shake,
    /// Turns clockwise all the way round.
    Spin,
    /// Goes off and comes back on.
    Blink,
    /// Squashes and stretches.
    Jelly,
}

impl LoopKind {
    pub const ALL: [LoopKind; 8] = [
        LoopKind::Pulse,
        LoopKind::Bounce,
        LoopKind::Float,
        LoopKind::Sway,
        LoopKind::Shake,
        LoopKind::Spin,
        LoopKind::Blink,
        LoopKind::Jelly,
    ];
}

/// The shortest and longest round of a loop.
pub const LOOP_ROUND_US: std::ops::RangeInclusive<i64> = 200_000..=10_000_000;

/// A movement repeated through the whole clip. A video or picture that fills the frame is enlarged just enough that a
/// loop never shows what is behind its edges, apart from `spin`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LoopAnimation {
    pub kind: LoopKind,
    /// How long one round takes, 200000 to 10000000.
    pub duration_us: i64,
    /// How far into a round the clip starts. Nuzky sets it on the second half of a split clip, so the movement goes on.
    #[serde(default, skip_serializing_if = "is_zero_us")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<i64>"))]
    pub offset_us: i64,
}

impl LoopAnimation {
    /// The same movement for a piece of the clip that starts `by_us` later.
    pub fn later(self, by_us: i64) -> Self {
        Self { offset_us: (self.offset_us + by_us).rem_euclid(self.duration_us.max(1)), ..self }
    }

    /// Within what the renderer draws and a project may hold.
    pub fn bounded(self) -> Self {
        let duration_us = self.duration_us.clamp(*LOOP_ROUND_US.start(), *LOOP_ROUND_US.end());
        Self { duration_us, offset_us: self.offset_us.rem_euclid(duration_us), ..self }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Keyframe {
    pub t_us: i64,
    pub transform: Transform,
    /// How the values move on to the next keyframe.
    #[serde(default)]
    pub ease: Ease,
}

/// One point of a speed ramp.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeedPoint {
    /// Where along the clip, as a share of its length from 0 (its start) to 1 (its end).
    pub at: f32,
    /// The speed there, 0.1 to 10.
    pub speed: f32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Ease {
    /// At an even pace.
    #[default]
    Linear,
    /// Starts and ends gently, like a camera move (smoothstep).
    Smooth,
    /// Starts slowly and speeds up (cubic).
    EaseIn,
    /// Starts fast and slows down to the next keyframe (cubic).
    EaseOut,
    /// A curve of its own, `[x1, y1, x2, y2]` as CSS `cubic-bezier`: x is the share of the time (0 to 1), y the share of
    /// the way (-0.6 to 1.6). A y over 1 overshoots the next keyframe and comes back, one under 0 first moves away.
    Curve([f32; 4]),
}

/// How far the handles of `Ease::Curve` reach before the first keyframe's values and past the next one's.
pub const CURVE_REACH: std::ops::RangeInclusive<f32> = -0.6..=1.6;

impl Ease {
    /// The share of the way to the next keyframe at `p` of the time between them, both 0..=1.
    pub fn at(self, p: f32) -> f32 {
        match self {
            Ease::Linear => p,
            Ease::Smooth => p * p * (3.0 - 2.0 * p),
            Ease::EaseIn => p * p * p,
            Ease::EaseOut => 1.0 - (1.0 - p).powi(3),
            Ease::Curve([x1, y1, x2, y2]) => {
                let (mut from, mut to) = (0.0_f64, 1.0_f64);
                for _ in 0..32 {
                    let middle = (from + to) / 2.0;
                    if bezier(x1, x2, middle) < f64::from(p) {
                        from = middle;
                    } else {
                        to = middle;
                    }
                }
                bezier(y1, y2, (from + to) / 2.0) as f32
            }
        }
    }

    /// The least and the most of the way `at` gives over the whole time: 0 and 1 unless a curve overshoots.
    pub fn reach(self) -> (f32, f32) {
        let Ease::Curve([_, y1, _, y2]) = self else { return (0.0, 1.0) };
        let (y1, y2) = (f64::from(y1), f64::from(y2));
        // Where the curve turns: the roots of its derivative, a t² + b t + c.
        let (a, b, c) = (3.0 * (1.0 + 3.0 * y1 - 3.0 * y2), 6.0 * (y2 - 2.0 * y1), 3.0 * y1);
        let root = (b * b - 4.0 * a * c).max(0.0).sqrt();
        let turns = if a.abs() < 1e-6 { [-c / b, -c / b] } else { [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)] };
        turns.into_iter().filter(|t| (0.0..=1.0).contains(t)).fold((0.0_f32, 1.0_f32), |(low, high), t| {
            let way = bezier(y1 as f32, y2 as f32, t) as f32;
            (low.min(way), high.max(way))
        })
    }
}

/// One axis of a cubic Bézier curve from 0 to 1 with its handles at `a` and `b`, at `t`.
fn bezier(a: f32, b: f32, t: f64) -> f64 {
    let (a, b, u) = (f64::from(a), f64::from(b), 1.0 - t);
    3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TransitionKind {
    Dissolve,
    FadeBlack,
    FadeWhite,
    SlideLeft,
    SlideUp,
    ZoomIn,
    WipeLeft,
    Blur,
    SlideRight,
    SlideDown,
    WipeRight,
    WipeUp,
    WipeDown,
    ZoomOut,
    Spin,
    /// The incoming clip opens in a circle from the middle.
    Circle,
    /// The incoming clip opens from a line down the middle out to both sides.
    Split,
    /// The outgoing clip zooms in and blurs, and the incoming one zooms back out of the blur.
    CrossZoom,
    WhipLeft,
    WhipRight,
    /// Bands of the picture jump and split into colours around a hard cut.
    Glitch,
    WhipUp,
    WhipDown,
    /// The picture breaks into blocks that grow until the cut and shrink after it.
    Mosaic,
    /// Warm light floods the outgoing clip as on burnt film and clears over the incoming one.
    FilmBurn,
}

impl TransitionKind {
    pub const ALL: [TransitionKind; 25] = [
        TransitionKind::Dissolve,
        TransitionKind::FadeBlack,
        TransitionKind::FadeWhite,
        TransitionKind::SlideLeft,
        TransitionKind::SlideUp,
        TransitionKind::ZoomIn,
        TransitionKind::WipeLeft,
        TransitionKind::Blur,
        TransitionKind::SlideRight,
        TransitionKind::SlideDown,
        TransitionKind::WipeRight,
        TransitionKind::WipeUp,
        TransitionKind::WipeDown,
        TransitionKind::ZoomOut,
        TransitionKind::Spin,
        TransitionKind::Circle,
        TransitionKind::Split,
        TransitionKind::CrossZoom,
        TransitionKind::WhipLeft,
        TransitionKind::WhipRight,
        TransitionKind::Glitch,
        TransitionKind::WhipUp,
        TransitionKind::WhipDown,
        TransitionKind::Mosaic,
        TransitionKind::FilmBurn,
    ];
}

/// Plays across [cut - d/2, cut + d/2]. The outgoing clip continues past its out point
/// (holding its last frame when the source ends) and the incoming clip starts early
/// (holding its first frame), so the timeline length does not change. Audio crossfades.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    /// With `look`, what a computer without it shows, such as `dissolve`.
    pub kind: TransitionKind,
    pub duration_us: i64,
    /// A plugin's transition, drawn in place of `kind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub look: Option<Effect>,
}

impl Transition {
    pub fn new(kind: TransitionKind, duration_us: i64) -> Self {
        Self { kind, duration_us, look: None }
    }
}

/// Colour adjustments, all 0 by default (no change). Ranges are -1..=1 except fade and vignette 0..=1.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Adjust {
    /// Linear-light exposure, -2 to +2 stops.
    pub exposure: f32,
    /// Negative shifts green, positive shifts magenta.
    pub tint: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub fade: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Negative cools (blue), positive warms (orange).
    pub temperature: f32,
    pub vignette: f32,
}

impl Clip {
    /// Whether it uses what only format 18 keeps.
    fn needs_format_18(&self) -> bool {
        match &self.content {
            ClipContent::Media { background, .. } => {
                matches!(background, Background::Blur { dim, tint, .. } if *dim != 0.0 || tint.is_some())
            }
            ClipContent::Text { style, .. } => style.needs_format_18(),
            _ => false,
        }
    }

    /// Whether it uses what only format 20 keeps.
    fn needs_format_20(&self) -> bool {
        match &self.content {
            ClipContent::Text { style, .. } => style.needs_format_20(),
            _ => false,
        }
    }

    /// Its own transform and those of its keyframes.
    pub fn transforms(&self) -> impl Iterator<Item = &Transform> {
        self.own_transform().into_iter().chain(self.keyframes.iter().map(|k| &k.transform))
    }

    pub fn own_transform(&self) -> Option<&Transform> {
        match &self.content {
            ClipContent::Media { transform, .. }
            | ClipContent::Text { transform, .. }
            | ClipContent::Shape { transform, .. }
            | ClipContent::Graphic { transform, .. } => Some(transform),
            ClipContent::Adjustment { .. } => None,
        }
    }

    /// The reading aloud a clip of speech or a caption is of (`Clip::reading`).
    pub fn reading_id(&self) -> Option<&str> {
        self.reading.as_deref().or(match &self.content {
            ClipContent::Media { asset_id, .. } => Some(asset_id),
            _ => None,
        })
    }

    pub fn new(id: String, start_us: i64, duration_us: i64, content: ClipContent) -> Self {
        Self {
            id,
            start_us,
            duration_us,
            content,
            anim_in: None,
            anim_out: None,
            anim_loop: None,
            keyframes: Vec::new(),
            transition_in: None,
            effects: Vec::new(),
            layer: false,
            reading: None,
        }
    }

    pub fn end_us(&self) -> i64 {
        self.start_us + self.duration_us
    }

    /// How long the room it sounds in rings on after it.
    pub fn tail_us(&self) -> i64 {
        match &self.content {
            ClipContent::Media { room, volume, .. } if *volume > 0.0 => room.tail_us(),
            _ => 0,
        }
    }

    pub fn contains(&self, t_us: i64) -> bool {
        t_us >= self.start_us && t_us < self.end_us()
    }

    /// A freeze frame: a video clip at speed 0, showing the frame at `source_in_us` for its whole length, silent.
    pub fn is_freeze(&self) -> bool {
        matches!(self.content, ClipContent::Media { speed, .. } if speed == 0.0)
    }

    /// Whether the picture is mirrored left to right and top to bottom; only video and image clips can be.
    pub fn flips(&self) -> Flips {
        match self.content {
            ClipContent::Media { flip_horizontal, flip_vertical, .. } => [flip_horizontal, flip_vertical],
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => [false; 2],
        }
    }
}

/// A clip's picture mirrored left to right, then top to bottom, inside its box (`Clip::flips`).
pub type Flips = [bool; 2];

/// The clockwise quarter turns and mirroring an image is drawn with in its box (`gpu::texture_uv`) once its picture is
/// also flipped: a left-right mirror is one more mirror, a top-bottom one a mirror and a half turn.
pub fn flipped_orientation((rotation, mirror): (u32, bool), [horizontal, vertical]: Flips) -> (u32, bool) {
    (if vertical { (rotation + 180) % 360 } else { rotation }, mirror ^ horizontal ^ vertical)
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClipContent {
    #[serde(rename_all = "camelCase")]
    Media {
        asset_id: String,
        source_in_us: i64,
        #[serde(default = "one")]
        volume: f32,
        #[serde(default)]
        transform: Transform,
        /// Playback speed; the clip covers `duration_us * speed` of source. Sound follows it. 0 is a freeze
        /// frame (`Clip::is_freeze`), always at volume 0. With a `ramp` it is the ramp's average speed.
        #[serde(default = "one")]
        speed: f32,
        /// Sound at another speed keeps its pitch; off, it gets higher when faster and lower
        /// when slower. Projects from before it have it off, so they sound as they did. Only a steady speed
        /// forwards keeps it: on a ramp or played backwards the pitch follows the speed.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        keep_pitch: bool,
        /// Plays the clip's part of its file from its end to its start, sound included (`crate::retime`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        reverse: bool,
        /// A speed ramp: the speed moves evenly from point to point along the clip and holds before the first
        /// and after the last. Its average is `speed`, so the clip still covers `duration_us * speed` of source.
        /// Empty plays at `speed` throughout (`crate::retime`).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ramp: Vec<SpeedPoint>,
        #[serde(default)]
        adjust: Adjust,
        /// Audio fades at the clip edges.
        #[serde(default)]
        fade_in_us: i64,
        #[serde(default)]
        fade_out_us: i64,
        /// Clean voice: a high-pass against rumble and hum, gentle noise reduction and a de-esser,
        /// for speech recorded on a phone. Only clips with sound. Playback uses the original sound
        /// until the cleaned sound is prepared; export always has the cleaned sound.
        #[serde(default)]
        clean_voice: bool,
        /// Reduce echo: how much of the room's reverb comes out of the sound, 0 to 1; 0 turns it off.
        /// The sound without reverb is made once per file in the background, as for Clean voice, and
        /// played mixed with the original by this share.
        #[serde(default, skip_serializing_if = "is_zero")]
        dereverb: f32,
        /// Match loudness: the clip plays at -16 LUFS (`level::MATCH_LUFS`), measured over its whole file as the
        /// clip's other voice settings make it sound, so every take of a video is as loud. Volume
        /// still applies on top.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        normalize: bool,
        /// Even out volume: how far the quiet and loud passages of the file come together, 0 to 1; 0
        /// turns it off.
        #[serde(default, skip_serializing_if = "is_zero")]
        leveler: f32,
        /// Rounded corners, a border and a shadow around the picture, as for a picture in picture.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shape: Option<Shape>,
        /// Ducking, for music under speech: how many dB the clip goes down while someone speaks in
        /// a video's own sound or a voice-over, coming back in the pauses. 0 turns it off.
        #[serde(default, skip_serializing_if = "is_zero")]
        duck_db: f32,
        /// Mono: the clip plays one sound in both ears, made from both sides of its file or only from
        /// one, for a microphone recorded on one side.
        #[serde(default, skip_serializing_if = "Mono::is_off")]
        mono: Mono,
        /// Voice changer: the clip sounds higher, lower or like another voice or device (`crate::sound_effects`), as
        /// long and as loud as before.
        #[serde(default, skip_serializing_if = "VoiceEffect::is_none")]
        voice_effect: VoiceEffect,
        /// Equalizer: more or less of the low, middle and high frequencies, after the voice changer.
        #[serde(default, skip_serializing_if = "Equalizer::is_flat")]
        equalizer: Equalizer,
        /// The echo or the room the clip sounds in, after its fades; it rings on past the clip's end.
        #[serde(default, skip_serializing_if = "Room::is_none")]
        room: Room,
        /// Blur or replace what is behind the person (video and image clips).
        #[serde(default, skip_serializing_if = "Background::is_none")]
        background: Background,
        /// Eye contact (video clips): a speaker reading a script from beside the lens looks into it
        /// (`crate::eyes`). The eyes are measured once per file in the background.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        eye_contact: bool,
        /// Stabilization (video clips): the camera's shake out of the picture (`crate::stabilize`). The camera's motion
        /// is measured once per file in the background.
        #[serde(default, skip_serializing_if = "Stabilize::is_none")]
        stabilize: Stabilize,
        /// Enhance (video and image clips): the picture plays from an enlarged, sharper copy a model made of what the
        /// clip shows (`crate::enhance`), once it is made.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        enhance: bool,
        /// The log profile the camera recorded the clip in (video and image clips), turned into normal colour
        /// before the LUT and the adjustments.
        #[serde(default, skip_serializing_if = "LogProfile::is_none")]
        log: LogProfile,
        /// A LUT from Nuzky's LUT library over the clip's colour (video and image clips), after `log` and before
        /// the adjustments.
        #[serde(default, skip_serializing_if = "Lut::is_none")]
        lut: Lut,
        /// Mirrors the picture left to right (video and image clips), inside the clip's box before its rotation; the
        /// crop and the mask stay on the same part of the picture. Keyframes leave it as it is.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip_horizontal: bool,
        /// Mirrors the picture top to bottom (video and image clips), as `flip_horizontal` does left to right.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        flip_vertical: bool,
        /// Chroma key: takes a green or blue screen out of the picture (video and image clips), so the tracks below
        /// show through, or the colour or image of `background`, which then needs no person's outline.
        #[serde(default, skip_serializing_if = "ChromaKey::is_none")]
        chroma_key: ChromaKey,
        /// An object marked in the picture (video and image clips), kept without its surroundings or taken out of them
        /// (`crate::object`). `background` then fills what is gone; without one the tracks below show through.
        #[serde(default, skip_serializing_if = "Cutout::is_none")]
        cutout: Cutout,
        /// The part of its file's sound the clip plays (clips on audio tracks): all of it, or after `SplitSound` the
        /// voice or what is left without it (`crate::stems`). The two add up to the whole sound.
        #[serde(default, skip_serializing_if = "Stem::is_full")]
        stem: Stem,
    },
    #[serde(rename_all = "camelCase")]
    Text {
        text: String,
        style: TextStyle,
        #[serde(default)]
        transform: Transform,
        /// The spoken words of a generated caption, in order, so `style.highlight` can mark the one
        /// being said. They count only while `text` is exactly their texts joined by single spaces
        /// or line breaks; after a manual edit of the text nothing is highlighted.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        words: Vec<CaptionWord>,
    },
    /// An adjustment layer: while it lasts, the clip's effects, its LUT and its adjustments apply, in that order as on a
    /// video clip, to the whole picture drawn below it. Only on a video track above the main track; it has no picture or sound.
    #[serde(rename_all = "camelCase")]
    Adjustment {
        #[serde(default)]
        adjust: Adjust,
        #[serde(default, skip_serializing_if = "Lut::is_none")]
        lut: Lut,
    },
    /// A shape the renderer draws at the output's own resolution, so its edge is sharp at any size and its outline
    /// stays as wide as set however the shape is scaled. Only on a video track above the main track.
    #[serde(rename_all = "camelCase")]
    Shape {
        kind: ShapeKind,
        style: ShapeStyle,
        #[serde(default)]
        transform: Transform,
    },
    /// A motion graphic an agent wrote as a scene (`crate::graphics`, the guide's motion-graphics topic), drawn by the renderer
    /// at the output's resolution. The clip shows the scene from `offset_us` for its length; the scene is `scene_us`
    /// long, so its entrance plays at its start and its exit before its end. Only on a video track above the main
    /// track. A scene this Nuzky cannot draw is kept as it was saved and draws nothing.
    #[serde(rename_all = "camelCase")]
    Graphic {
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        scene: serde_json::Value,
        /// The user's values of the scene's inputs, by input name.
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        values: std::collections::BTreeMap<String, GraphicValue>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cues: Vec<Cue>,
        scene_us: i64,
        #[serde(default, skip_serializing_if = "is_zero_us")]
        offset_us: i64,
        #[serde(default)]
        transform: Transform,
    },
}

/// A part of a file's sound.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Stem {
    #[default]
    Full,
    Voice,
    /// Everything but the voice: music, the street, the room.
    Background,
}

impl Stem {
    pub fn is_full(&self) -> bool {
        *self == Stem::Full
    }
}

/// The value of a graphic's input: a text or a number.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum GraphicValue {
    Number(f64),
    Text(String),
}

/// A named moment of a graphic's scene tied to a spoken word: the moment `source_us` of the media file `asset_id`. The
/// renderer finds where that moment plays on the timeline nearest the graphic, so the cue follows cuts, speed changes
/// and a moved voice-over. While it plays nowhere, or without a file, the cue keeps `at_us`, its time in the scene.
/// An edit may give `time_us` instead, a time on the timeline such as a word's `start_us` from get_transcript: the cue
/// takes the moment of the speech heard there.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    pub name: String,
    #[serde(default)]
    pub asset_id: String,
    #[serde(default)]
    pub source_us: i64,
    #[serde(default)]
    pub at_us: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub time_us: Option<i64>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ShapeKind {
    Rectangle,
    /// A rectangle whose corners `style.radius` rounds.
    RoundedRectangle,
    /// An ellipse filling `width` × `height`; a circle when they are equal.
    Ellipse,
    /// A line `width` long, left to right before the rotation, ending in a head that grows with its thickness.
    Arrow,
    /// A line `width` long with round ends, left to right before the rotation.
    Line,
}

impl ShapeKind {
    /// A line or an arrow, which is drawn in `stroke_color` only and has no height of its own.
    pub fn is_line(self) -> bool {
        matches!(self, ShapeKind::Arrow | ShapeKind::Line)
    }

    /// "Rounded rectangle".
    pub fn name(self) -> &'static str {
        match self {
            ShapeKind::Rectangle => "Rectangle",
            ShapeKind::RoundedRectangle => "Rounded rectangle",
            ShapeKind::Ellipse => "Ellipse",
            ShapeKind::Arrow => "Arrow",
            ShapeKind::Line => "Line",
        }
    }
}

/// How a shape looks. Sizes are canvas pixels: `width` and `height` before the transform's scale, `stroke_width`
/// after it, so a shape scaled up keeps its outline. Multiply a 1080-short-side value by min(width, height)/1080.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ShapeStyle {
    pub width: f32,
    /// Rectangles and ellipses; a line or an arrow is as high as its thickness and head.
    #[serde(default)]
    pub height: f32,
    /// `#rrggbb` or `#rrggbbaa` inside a rectangle or an ellipse; `None` leaves it see-through.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub fill: Option<String>,
    /// `#rrggbb` or `#rrggbbaa` of the outline, or of the whole line or arrow.
    pub stroke_color: String,
    /// The outline inside a rectangle's or an ellipse's edge, 0 for none, or a line's thickness.
    pub stroke_width: f32,
    /// A rounded rectangle's corner radius as a share of half its shorter side, 0 to 1; 1 rounds the shorter sides
    /// fully.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub radius: f32,
}

/// The largest side of a shape, in the canvas's shorter sides, which a new resolution scales shapes by, and its widest
/// outline in pixels of a 1080p picture.
pub const MAX_SHAPE_SIDE: f32 = 4.0;
pub const MAX_SHAPE_STROKE: f32 = 100.0;

impl ShapeStyle {
    /// How a new shape of `kind` looks on `canvas`: red, outlined 12 px of a 1080p picture, without a fill.
    pub fn new(kind: ShapeKind, canvas: &Canvas) -> Self {
        let unit = canvas.unit();
        let (width, height) = match kind {
            ShapeKind::Rectangle | ShapeKind::RoundedRectangle => (540.0, 360.0),
            ShapeKind::Ellipse => (480.0, 360.0),
            ShapeKind::Arrow | ShapeKind::Line => (480.0, 0.0),
        };
        Self {
            width: width * unit,
            height: height * unit,
            fill: None,
            stroke_color: SHAPE_COLOR.into(),
            stroke_width: 12.0 * unit,
            radius: if kind == ShapeKind::RoundedRectangle { 0.3 } else { 0.0 },
        }
    }

    /// Values a project file may hold that no edit makes, as from a file that skipped validation, brought within
    /// what the renderer draws.
    pub fn bounded(&self, kind: ShapeKind, canvas: &Canvas) -> Self {
        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        let side = MAX_SHAPE_SIDE * canvas.width.min(canvas.height).max(1) as f32;
        let height = if kind.is_line() { 0.0 } else { finite(self.height, 1.0).clamp(1.0, side) };
        let thinnest = if kind.is_line() { 1.0 } else { 0.0 };
        Self {
            width: finite(self.width, 1.0).clamp(1.0, side),
            height,
            fill: self.fill.clone().filter(|_| !kind.is_line()),
            stroke_color: self.stroke_color.clone(),
            stroke_width: finite(self.stroke_width, 0.0).clamp(thinnest, MAX_SHAPE_STROKE * canvas.unit().max(1.0)),
            radius: if kind == ShapeKind::RoundedRectangle { finite(self.radius, 0.0).clamp(0.0, 1.0) } else { 0.0 },
        }
    }

    /// The length of an arrow's head and half its width, in the pixels its `length` and `stroke` are in.
    pub fn arrow_head(length: f32, stroke: f32) -> (f32, f32) {
        let head = (ARROW_HEAD * stroke).min(length * 0.5);
        (head, head * ARROW_HEAD_SPREAD)
    }

    /// The size the shape takes on the canvas before the transform's scale `scale`: a line or an arrow keeps its
    /// thickness and head whatever the scale.
    pub fn size(&self, kind: ShapeKind, scale: f32) -> (f32, f32) {
        if !kind.is_line() {
            return (self.width, self.height);
        }
        let mut extent = self.stroke_width;
        if kind == ShapeKind::Arrow {
            extent = extent.max(2.0 * Self::arrow_head(self.width * scale, self.stroke_width).1);
        }
        (self.width, extent / scale.max(1e-6))
    }

    /// Multiplies the sizes in canvas pixels by `k`, for a canvas `k` times bigger.
    pub fn scale_pixels(&mut self, k: f32) {
        self.width *= k;
        self.height *= k;
        self.stroke_width *= k;
    }
}

/// The colour of a new shape, the dark-mode system red the stickers use.
pub const SHAPE_COLOR: &str = "#ff453a";
/// How long an arrow's head is, in its line's thicknesses, and how far each side reaches from the line, as a share
/// of that length.
const ARROW_HEAD: f32 = 4.0;
const ARROW_HEAD_SPREAD: f32 = 0.6;

/// Which sound a clip plays in both ears.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum Mono {
    /// Stereo, as recorded.
    #[default]
    Off,
    /// Both sides mixed into one.
    Both,
    /// Only the left side.
    Left,
    /// Only the right side.
    Right,
}

impl Mono {
    pub fn is_off(&self) -> bool {
        *self == Mono::Off
    }
}

/// What the voice changer makes of a clip's sound, and how much of it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VoiceEffect {
    pub kind: VoiceEffectKind,
    /// 0 to 1. For `higher` and `lower` how far the pitch moves, up to 8 semitones up and 7 down; for the others 0.7 has
    /// all of the character and more drives it harder.
    #[serde(default = "voice_effect_strength")]
    pub strength: f32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VoiceEffectKind {
    /// The sound as it is.
    #[default]
    None,
    Higher,
    Lower,
    /// One pitch throughout, the words still clear.
    Robot,
    Telephone,
    Megaphone,
    /// An old radio, with a little hiss.
    Radio,
}

fn voice_effect_strength() -> f32 {
    0.7
}

impl Default for VoiceEffect {
    fn default() -> Self {
        Self { kind: VoiceEffectKind::None, strength: voice_effect_strength() }
    }
}

impl VoiceEffect {
    pub fn is_none(&self) -> bool {
        self.kind == VoiceEffectKind::None
    }

    /// With a strength in its range; without a strength it is no effect.
    pub fn bounded(self) -> Self {
        let strength = if self.strength.is_finite() { self.strength.clamp(0.0, 1.0) } else { voice_effect_strength() };
        if self.is_none() || strength == 0.0 { Self::default() } else { Self { strength, ..self } }
    }
}

/// The echo or the room a clip sounds in, and how much of it.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Room {
    pub kind: RoomKind,
    /// 0 to 1: how loud the room is beside the sound itself.
    #[serde(default = "half")]
    pub strength: f32,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RoomKind {
    /// No room beside the one it was recorded in.
    #[default]
    None,
    /// The sound repeats every third of a second, quieter each time.
    Echo,
    SmallRoom,
    LargeRoom,
    Hall,
}

impl Default for Room {
    fn default() -> Self {
        Self { kind: RoomKind::None, strength: half() }
    }
}

impl Room {
    pub fn is_none(&self) -> bool {
        self.kind == RoomKind::None
    }

    /// With a strength in its range; without a strength it is no room.
    pub fn bounded(self) -> Self {
        let strength = if self.strength.is_finite() { self.strength.clamp(0.0, 1.0) } else { half() };
        if self.is_none() || strength == 0.0 { Self::default() } else { Self { strength, ..self } }
    }

    /// How long it rings on after the clip.
    pub fn tail_us(&self) -> i64 {
        match self.kind {
            RoomKind::None => 0,
            RoomKind::Echo => 2_000_000,
            RoomKind::SmallRoom => 400_000,
            RoomKind::LargeRoom => 1_000_000,
            RoomKind::Hall => 2_300_000,
        }
    }
}

/// How much louder or quieter the low, middle and high frequencies of a clip play, in dB from -12 to 12.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Equalizer {
    /// Below about 200 Hz: the body of a voice, and its boom.
    pub bass_db: f32,
    /// Around 1 kHz.
    pub mid_db: f32,
    /// Above about 4 kHz: the clarity of words, and air.
    pub treble_db: f32,
}

impl Equalizer {
    pub const MAX_DB: f32 = 12.0;

    pub fn is_flat(&self) -> bool {
        *self == Self::default()
    }

    pub fn bands(&self) -> [f32; 3] {
        [self.bass_db, self.mid_db, self.treble_db]
    }

    pub fn bounded(self) -> Self {
        let within = |db: f32| if db.is_finite() { db.clamp(-Self::MAX_DB, Self::MAX_DB) } else { 0.0 };
        Self { bass_db: within(self.bass_db), mid_db: within(self.mid_db), treble_db: within(self.treble_db) }
    }
}

/// One spoken word of a caption. Times are relative to the clip start, like keyframes, so moving
/// the clip keeps them; a trim may leave some outside the clip, where they never show.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaptionWord {
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
    /// A key word of the speech, a number or a name, found when the caption was made.
    /// `style.keywords` with `KeywordPick::Emphasis` colours it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key: bool,
    /// Chosen by hand: `true` colours the word as a key word and `false` leaves it plain, whatever
    /// `style.keywords` picks, and also without a pick or without `keywords`; `None` follows the pick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub marked: Option<bool>,
}

/// Fill of key words marked by hand in a caption whose style has no `keywords`; `KEYWORD_COLOR` in
/// `src/lib/presets.ts` is the same.
pub const KEYWORD_COLOR: &str = "#ffd400";

/// Byte ranges in `text` of the words, or `None` when `text` is not the words joined by single spaces or line breaks,
/// which writing without spaces may leave out, with any around them.
pub fn word_ranges(text: &str, words: &[CaptionWord]) -> Option<Vec<std::ops::Range<usize>>> {
    let apart = [' ', '\n'];
    let mut at = text.len() - text.trim_start_matches(apart).len();
    let mut ranges = Vec::with_capacity(words.len());
    for (i, word) in words.iter().enumerate() {
        if i > 0 {
            at += match text.get(at..)?.starts_with(apart) {
                true => 1,
                false if !crate::writing::spaced(&words[i - 1].text, &word.text) => 0,
                false => return None,
            };
        }
        let end = at + word.text.len();
        if text.get(at..end)? != word.text {
            return None;
        }
        ranges.push(at..end);
        at = end;
    }
    text[at..].trim_start_matches(apart).is_empty().then_some(ranges)
}

/// Byte range in `text` of the word spoken at `t_us` (clip time), or `None` in a gap, outside the
/// words, for zero-length words and when `text` is not the words joined as `word_ranges` takes them.
pub fn spoken_word(text: &str, words: &[CaptionWord], t_us: i64) -> Option<std::ops::Range<usize>> {
    let ranges = word_ranges(text, words)?;
    words.iter().zip(ranges).rev().find(|(w, _)| w.start_us <= t_us && t_us < w.end_us).map(|(_, range)| range)
}

/// Byte ranges in `text` of the key words: those `pick` marks (none without a pick) and those marked by
/// hand, less those unmarked by hand. None when `text` is not the words joined as `word_ranges` takes them,
/// so a caption edited by hand colours nothing.
pub fn key_words(text: &str, words: &[CaptionWord], pick: Option<KeywordPick>) -> Vec<std::ops::Range<usize>> {
    let Some(ranges) = word_ranges(text, words) else { return Vec::new() };
    let letters = |w: &CaptionWord| w.text.chars().filter(|c| c.is_alphanumeric()).count();
    let said = || words.iter().enumerate().filter(|(_, w)| letters(w) > 0);
    let picked: Vec<usize> = match pick {
        None => Vec::new(),
        Some(KeywordPick::Emphasis) => words.iter().enumerate().filter(|(_, w)| w.key).map(|(i, _)| i).collect(),
        Some(KeywordPick::First) => said().next().map(|(i, _)| i).into_iter().collect(),
        Some(KeywordPick::Last) => said().next_back().map(|(i, _)| i).into_iter().collect(),
        // The first of the longest, so a tie always marks the same word.
        Some(KeywordPick::Longest) => {
            said().rev().max_by_key(|(_, w)| letters(w)).map(|(i, _)| i).into_iter().collect()
        }
    };
    words
        .iter()
        .zip(ranges)
        .enumerate()
        .filter(|(i, (w, _))| w.marked.unwrap_or(picked.contains(i)))
        .map(|(_, (_, range))| range)
        .collect()
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Transform {
    /// Offset of the layer centre from the canvas centre, as a fraction of canvas width.
    /// Positive moves right; 0.5 puts the centre on the right edge.
    pub x: f32,
    /// Offset of the layer centre from the canvas centre, as a fraction of canvas height.
    /// Positive moves down; 0.5 puts the centre on the bottom edge.
    pub y: f32,
    /// 1.0 fits media inside the canvas and draws text at its style's sizes, which scale with it.
    pub scale: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    /// 0 is invisible, 1 opaque.
    pub opacity: f32,
    /// Edges cut off the layer. Part of the transform, so keyframes can animate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    /// The shapes that show only part of the layer. Part of the transform, so keyframes can animate them.
    #[serde(flatten)]
    #[cfg_attr(feature = "schema", schemars(with = "KeptMasks"))]
    #[cfg_attr(feature = "ts", ts(flatten))]
    pub masks: Masks,
}

impl Default for Transform {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, scale: 1.0, rotation: 0.0, opacity: 1.0, crop: None, masks: Masks::default() }
    }
}

/// A layer's masks from the first to the last, each adding to what the ones before it show or taking away from it.
/// Without any the whole layer shows; a first mask that takes away starts from the whole layer.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(try_from = "KeptMasks", into = "KeptMasks")]
pub struct Masks(pub Vec<Mask>);

impl std::ops::Deref for Masks {
    type Target = [Mask];
    fn deref(&self) -> &[Mask] {
        &self.0
    }
}

impl From<Mask> for Masks {
    fn from(mask: Mask) -> Self {
        Self(vec![mask])
    }
}

#[cfg(feature = "ts")]
impl ts_rs::TS for Masks {
    type WithoutGenerics = Self;
    type OptionInnerType = Self;
    fn name(cfg: &ts_rs::Config) -> String {
        KeptMasks::name(cfg)
    }
    fn inline(cfg: &ts_rs::Config) -> String {
        KeptMasks::inline(cfg)
    }
    fn inline_flattened(cfg: &ts_rs::Config) -> String {
        KeptMasks::inline_flattened(cfg)
    }
    fn visit_dependencies(visitor: &mut impl ts_rs::TypeVisitor) {
        KeptMasks::visit_dependencies(visitor);
    }
}

/// Masks as a transform keeps them: a single one as Nuzky did before it took several.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KeptMasks {
    /// A single mask; several go in `masks`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    mask: Option<Mask>,
    /// Up to 8 masks in the order they apply: each adds to what the ones before it show or takes away from it. Give
    /// either `mask` or `masks`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<Mask>>"))]
    masks: Vec<Mask>,
}

impl TryFrom<KeptMasks> for Masks {
    type Error = &'static str;
    fn try_from(kept: KeptMasks) -> Result<Self, Self::Error> {
        match (kept.mask, kept.masks) {
            (Some(_), masks) if !masks.is_empty() => Err("a transform takes either `mask` or `masks`, not both"),
            (Some(mask), _) => Ok(mask.into()),
            (None, masks) => Ok(Self(masks)),
        }
    }
}

impl From<Masks> for KeptMasks {
    fn from(Masks(mut masks): Masks) -> Self {
        if masks.len() == 1 { Self { mask: masks.pop(), masks } } else { Self { mask: None, masks } }
    }
}

/// A shape over the picture as it shows after rotation and mirroring, before the crop: the layer shows inside it and
/// fades out over `feather` at its edge. It moves, scales and turns with the layer.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Mask {
    pub kind: MaskKind,
    /// Offset of the shape's centre from the layer's centre, as a fraction of the layer's width. Positive moves right.
    pub x: f32,
    /// Offset of the shape's centre from the layer's centre, as a fraction of the layer's height. Positive moves down.
    pub y: f32,
    /// The shape's width as a fraction of the layer's width; a circle with the same width and height in pixels is
    /// round. A linear or mirror mask has no width.
    pub width: f32,
    /// The shape's height as a fraction of the layer's height; how thick the band of a mirror mask is.
    pub height: f32,
    /// Degrees, clockwise, about the shape's centre.
    pub rotation: f32,
    /// How far the edge fades from shown to hidden, centred on it, as a fraction of the layer's shorter side; 0 is a
    /// sharp edge, 1 the softest.
    pub feather: f32,
    /// Shows the layer outside the shape and hides it inside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub invert: bool,
    /// Whether what the shape shows joins what the masks before it show or is taken out of it.
    #[serde(default, skip_serializing_if = "MaskMode::is_add")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<MaskMode>"))]
    pub mode: MaskMode,
    /// The corners of a path in order, 3 to 64 of them: [x, y] from [0, 0], the top left of `width` × `height`, to
    /// [1, 1]. Only a path has them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<[f32; 2]>>"))]
    pub points: Vec<[f32; 2]>,
}

impl Mask {
    /// The same shape doing the same, so only its place, size, turn and feather differ from `other`'s.
    pub fn same_shape(&self, other: &Self) -> bool {
        (self.kind, self.invert, self.mode) == (other.kind, other.invert, other.mode) && self.points == other.points
    }

    /// What a project of a format before 15 can hold.
    fn is_plain(&self) -> bool {
        matches!(self.kind, MaskKind::Circle | MaskKind::Rectangle | MaskKind::Linear) && self.mode.is_add()
    }
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            kind: MaskKind::Circle,
            x: 0.0,
            y: 0.0,
            width: 0.5,
            height: 0.5,
            rotation: 0.0,
            feather: 0.0,
            invert: false,
            mode: MaskMode::Add,
            points: Vec::new(),
        }
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MaskMode {
    #[default]
    Add,
    Subtract,
}

impl MaskMode {
    pub fn is_add(&self) -> bool {
        *self == Self::Add
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum MaskKind {
    /// An ellipse filling `width` × `height`.
    #[default]
    Circle,
    /// `width` × `height`.
    Rectangle,
    /// Everything on one side of a line through the centre: above it at rotation 0, to its right at 90. With a
    /// feather it is a linear gradient.
    Linear,
    /// A band `height` thick across the whole layer, level at rotation 0, upright at 90.
    Mirror,
    /// A heart filling `width` × `height`.
    Heart,
    /// A star with five points filling `width` × `height`.
    Star,
    /// The shape through `points`, its sides straight.
    Path,
}

impl Mask {
    /// The shape's corners in `width` × `height`, from [0, 0] to [1, 1], of a heart, star or path; empty for the others,
    /// which are drawn exactly.
    pub fn outline(&self) -> Vec<[f32; 2]> {
        match self.kind {
            MaskKind::Heart => fill_box((0..HEART_POINTS).map(|i| {
                let t = i as f32 / HEART_POINTS as f32 * std::f32::consts::TAU;
                let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
                [16.0 * t.sin().powi(3), -y]
            })),
            MaskKind::Star => fill_box((0..10).map(|i| {
                let (turn, reach) = (i as f32 * std::f32::consts::PI / 5.0, if i % 2 == 0 { 1.0 } else { STAR_INNER });
                [turn.sin() * reach, -turn.cos() * reach]
            })),
            MaskKind::Path => self.points.clone(),
            MaskKind::Circle | MaskKind::Rectangle | MaskKind::Linear | MaskKind::Mirror => Vec::new(),
        }
    }
}

/// Enough that a heart as wide as a 4K picture shows no corners.
const HEART_POINTS: usize = 128;
/// How far a five-pointed star's inner corners reach, its points being 1: straight lines join every other point.
const STAR_INNER: f32 = 0.381_966;

/// The points moved and stretched so they reach every side of a box from [0, 0] to [1, 1].
fn fill_box(points: impl Iterator<Item = [f32; 2]>) -> Vec<[f32; 2]> {
    let points: Vec<_> = points.collect();
    let range = |axis: usize| {
        let values = || points.iter().map(move |p| p[axis]);
        (values().fold(f32::MAX, f32::min), values().fold(f32::MIN, f32::max))
    };
    let ((left, right), (top, bottom)) = (range(0), range(1));
    points.iter().map(|[x, y]| [(x - left) / (right - left), (y - top) / (bottom - top)]).collect()
}

/// The widest and tallest mask, as a fraction of the layer's width and height, and how far its centre may sit from
/// the layer's.
pub const MAX_MASK_SIZE: f32 = 4.0;
pub const MAX_MASK_OFFSET: f32 = 2.0;
/// The most masks a layer takes and the corners a path has.
pub const MAX_MASKS: usize = 8;
pub const MASK_POINTS: std::ops::RangeInclusive<usize> = 3..=64;

/// How much of each edge is cut off, as a fraction of the layer's width (left, right) or height (top,
/// bottom), on the picture as it shows after rotation and mirroring. The rest stays where it was.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Crop {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Crop {
    /// The part left visible as left, top, right and bottom edges in 0..1.
    pub fn visible(crop: Option<Crop>) -> [f32; 4] {
        let c = crop.unwrap_or_default();
        [c.left, c.top, 1.0 - c.right, 1.0 - c.bottom]
    }

    /// The same crop on the picture mirrored by `flips`; flipping twice gives it back.
    pub fn flipped(self, [horizontal, vertical]: Flips) -> Crop {
        let (left, right) = if horizontal { (self.right, self.left) } else { (self.left, self.right) };
        let (top, bottom) = if vertical { (self.bottom, self.top) } else { (self.top, self.bottom) };
        Crop { left, top, right, bottom }
    }
}

impl Mask {
    /// The same mask on the picture mirrored by `flips`: it stays on the same part of the picture and turns the other
    /// way. A top-bottom flip is a left-right one turned half round, and only a path has sides to swap left to right.
    /// Flipped twice, it shows as before.
    pub fn flipped(self, [horizontal, vertical]: Flips) -> Mask {
        let mirrored = horizontal != vertical;
        let rotation = if mirrored { -self.rotation } else { self.rotation };
        // The other shapes look the same half round, so their angle stays small.
        let turns = matches!(self.kind, MaskKind::Linear | MaskKind::Heart | MaskKind::Star | MaskKind::Path);
        Mask {
            x: if horizontal { -self.x } else { self.x },
            y: if vertical { -self.y } else { self.y },
            rotation: if vertical && turns { rotation + 180.0 } else { rotation },
            points: if mirrored { self.points.iter().map(|[x, y]| [1.0 - x, *y]).collect() } else { self.points },
            ..self
        }
    }
}

impl Transform {
    /// The same place with the crop and the masks on the picture mirrored by `flips`, as the clip's box shows them.
    pub fn flipped(self, flips: Flips) -> Transform {
        if flips == [false; 2] {
            return self;
        }
        Transform {
            crop: self.crop.map(|crop| crop.flipped(flips)),
            masks: Masks(self.masks.0.into_iter().map(|mask| mask.flipped(flips)).collect()),
            ..self
        }
    }
}

/// The edge of a video or image layer.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Shape {
    /// Corner radius as a share of half the shorter visible side, 0 to 1. 1 rounds the shorter sides
    /// fully: a circle when the crop leaves a square.
    pub radius: f32,
    /// Canvas pixels, drawn outside the edge; 0 draws no border. Multiply a 1080-short-side preset's
    /// width by min(width, height)/1080 (2 on 4K).
    pub border_width: f32,
    /// `#rrggbb` or `#rrggbbaa`
    pub border_color: String,
    /// A soft shadow under the layer, 0 (none) to 1.
    pub shadow: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self { radius: 0.0, border_width: 0.0, border_color: "#ffffff".into(), shadow: 0.0 }
    }
}

/// Widest border, in pixels of a 1080p picture.
pub const MAX_BORDER_WIDTH: f32 = 100.0;

/// What shows behind the person in a video or image clip. Anything but `None` cuts the person out of
/// every frame with an outline found once per file and fills the rest of the clip's picture.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Background {
    /// The picture as recorded.
    #[default]
    None,
    /// The clip's own picture blurred behind the person, 0 (lightest) to 1 (strongest).
    Blur {
        strength: f32,
        /// How far the room's light is turned down, 0 to 1.
        #[serde(default, skip_serializing_if = "is_zero")]
        dim: f32,
        /// `#rrggbb` of the light left in it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        tint: Option<String>,
    },
    /// `#rrggbb` behind the person.
    Color { color: String },
    /// An image of the project behind the person, covering the clip's picture.
    #[serde(rename_all = "camelCase")]
    Image { asset_id: String },
}

impl Background {
    pub fn is_none(&self) -> bool {
        *self == Background::None
    }

    /// How far the room's light is turned down.
    pub fn dim(&self) -> f32 {
        match self {
            Background::Blur { dim, .. } if dim.is_finite() => dim.clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

/// How a video clip's camera is steadied (`crate::stabilize`). The picture is enlarged as little as keeps its edges out
/// of sight.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Stabilize {
    /// The picture as recorded.
    #[default]
    None,
    /// The camera moves as it did, without the shake.
    Smooth {
        /// 0 takes only the jitter out, 1 leaves only slow moves and enlarges the picture the most, up to 1.25 times.
        #[serde(default = "half")]
        strength: f32,
    },
    /// The camera stands still, as on a tripod; where it moved too far for that, it moves as smoothly as at strength 1.
    Tripod,
}

impl Stabilize {
    pub fn is_none(&self) -> bool {
        *self == Stabilize::None
    }
}

/// What a chroma key takes out of a video or image clip (`crate::key`).
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ChromaKey {
    /// The picture as recorded.
    #[default]
    None,
    /// The screen's colour as recorded, `#rrggbb`, with its lighter and darker shades.
    Color {
        color: String,
        /// How far from the colour still goes, 0 to 1: more clears shadows and folds of the screen, less keeps
        /// clothes and hair close to its colour.
        #[serde(default = "half")]
        strength: f32,
        /// How gradually the edge fades, 0 (hard) to 1.
        #[serde(default = "half")]
        softness: f32,
        /// How much of the screen's light on the subject goes, 0 (as recorded) to 1 (every trace of its hue).
        #[serde(default = "half")]
        spill: f32,
    },
}

fn half() -> f32 {
    0.5
}

impl ChromaKey {
    pub fn is_none(&self) -> bool {
        *self == ChromaKey::None
    }
}

/// An object cut out of a video or image clip (`crate::object`): it is marked in one or more frames and followed through
/// the others.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Cutout {
    /// The picture as recorded.
    #[default]
    None,
    Object {
        /// The frames it is marked in, by time; every other frame follows the nearest of them.
        marks: Vec<CutoutMark>,
        /// False keeps the object and takes out everything else, true takes the object out and keeps the rest.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remove: bool,
    },
}

/// What is the object in one frame of a clip's file. A mark without `add` says that it is not in the picture there.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CutoutMark {
    /// The time in the file, not on the timeline; 0 in an image.
    pub at_us: i64,
    /// Points on the object, `[x, y]` from the left and the top of the clip's whole upright picture, 0 to 1.
    pub add: Vec<[f32; 2]>,
    /// Points that are not the object.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<[f32; 2]>,
}

/// The latest time of a mark, two days, longer than any file: following reaches from there to what the clip shows.
const MAX_CUTOUT_US: i64 = 48 * 3600 * 1_000_000;
/// Most marked frames of one clip, and most points of either kind in one.
pub const MAX_CUTOUT_MARKS: usize = 200;
pub const MAX_CUTOUT_POINTS: usize = 128;

impl Cutout {
    pub fn is_none(&self) -> bool {
        *self == Cutout::None
    }

    /// Whether every mark lies in the picture and they are in order, with the object in one at least.
    pub fn valid(&self) -> bool {
        let Cutout::Object { marks, .. } = self else { return true };
        let inside = |p: &[f32; 2]| p.iter().all(|v| (0.0..=1.0).contains(v));
        (1..=MAX_CUTOUT_MARKS).contains(&marks.len())
            && marks.iter().any(|m| !m.add.is_empty())
            && marks.windows(2).all(|m| m[0].at_us < m[1].at_us)
            && marks.iter().all(|m| {
                (0..=MAX_CUTOUT_US).contains(&m.at_us)
                    && m.add.len().max(m.remove.len()) <= MAX_CUTOUT_POINTS
                    && !(m.add.is_empty() && m.remove.is_empty())
                    && m.add.iter().chain(&m.remove).all(inside)
            })
    }
}

/// The log profile a camera recorded in. Its picture looks grey and flat until it is turned into normal colour
/// (`crate::color`), which is what the camera makers' Log to Rec.709 conversions do.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum LogProfile {
    /// The picture as recorded.
    #[default]
    None,
    /// Apple Log in BT.2020, iPhone 15 Pro and later.
    AppleLog,
    /// Apple Log 2: Apple Log in Apple Wide Gamut, iPhone 17 Pro.
    AppleLog2,
    /// Xiaomi Log in BT.2020, Xiaomi 14 Ultra and later.
    XiaomiLog,
    /// Sony S-Log3 in S-Gamut3.Cine.
    SLog3Cine,
    /// Sony S-Log3 in S-Gamut3.
    SLog3,
    /// Sony S-Log2 in S-Gamut.
    SLog2,
    /// Canon Log 3 in Cinema Gamut.
    CanonLog3,
    /// Canon Log 2 in Cinema Gamut.
    CanonLog2,
    /// Panasonic V-Log in V-Gamut.
    VLog,
    /// Fujifilm F-Log in F-Gamut.
    FLog,
    /// Fujifilm F-Log2 in F-Gamut.
    FLog2,
    /// Nikon N-Log in N-Gamut.
    NLog,
    /// Leica L-Log in BT.2020.
    LLog,
    /// DJI D-Log in D-Gamut.
    DLog,
    /// Blackmagic Film Generation 5 in Blackmagic Wide Gamut.
    BlackmagicFilm5,
    /// ARRI LogC3 at EI 800 in ARRI Wide Gamut 3.
    LogC3,
    /// ARRI LogC4 in ARRI Wide Gamut 4.
    LogC4,
}

impl LogProfile {
    pub fn is_none(&self) -> bool {
        *self == LogProfile::None
    }
}

/// A 3D LUT over a video or image clip.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Lut {
    /// No LUT.
    #[default]
    None,
    /// A `.cube` file the user imported into Nuzky's LUT library (`crate::color::luts_dir`). `id` is the first 16
    /// hex digits of the file's SHA-256 and `name` the name it was imported under. `strength`, 0 to 1, mixes the
    /// LUT's colour over the colour it starts from.
    File { id: String, name: String, strength: f32 },
}

impl Lut {
    pub fn is_none(&self) -> bool {
        *self == Lut::None
    }
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextStyle {
    /// Font family name; `None` uses the bundled default, Inter.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub font_family: Option<String>,
    /// Canvas pixels before the transform's scale. Multiply a 1080-short-side preset's size by
    /// min(width, height)/1080 (2 on 4K).
    pub font_size: f32,
    /// `#rrggbb`
    pub color: String,
    #[serde(default)]
    pub bold: bool,
    /// 100 (thin) to 900 (black) in steps of 100; `None` draws 700 when `bold`, otherwise 400. A family without
    /// that weight draws its nearest one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub font_weight: Option<u16>,
    /// Outline width in canvas pixels before the transform's scale; 0 disables it. Multiply a
    /// 1080-short-side preset's width by min(width, height)/1080 (2 on 4K).
    #[serde(default)]
    pub stroke_width: f32,
    #[serde(default = "black")]
    pub stroke_color: String,
    /// `#rrggbbaa` box behind the text.
    #[serde(default)]
    pub background: Option<String>,
    /// Lines wrap at this width in canvas pixels before the transform's scale; `None` wraps at 90% of the
    /// canvas width. Generated captions on vertical videos keep to the Reels and TikTok safe area.
    /// Multiply a 1080-short-side preset's width by min(width, height)/1080 (2 on 4K).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<f32>,
    /// `#rrggbb` fill of the word being spoken (karaoke captions); `None` draws every word in `color`.
    /// Needs the clip's `words`; outline, box, size and wrapping stay the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
    /// Key words of a generated caption in their own colour; the word being spoken still takes `highlight`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub keywords: Option<Keywords>,
    /// A soft copy of the letters and their outline under them; `None` draws no shadow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub shadow: Option<TextShadow>,
    /// Draws the text in capitals, small letters or with each word capitalised; the stored text and its
    /// words stay as typed.
    #[serde(default, skip_serializing_if = "LetterCase::is_none")]
    pub letter_case: LetterCase,
    /// Extra space after every letter, as a share of the font size; negative pulls letters together.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub letter_spacing: f32,
    /// Extra space between lines, as a share of the font size, on top of the usual 1.2 line height.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub line_spacing: f32,
    /// Where the lines of a text with several lines line up; the layer stays where it is.
    #[serde(default, skip_serializing_if = "TextAlign::is_center")]
    pub align: TextAlign,
    /// Corner radius of the background box, as a share of the font size; 1 rounds a box of one line fully.
    #[serde(default = "box_radius", skip_serializing_if = "is_box_radius")]
    pub box_radius: f32,
    /// The most lines the text wraps into; one that needs more is drawn smaller until it fits, and captions made in the
    /// style hold as many words as fit at full size. 1 keeps everything on one line; `None` wraps freely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub max_lines: Option<u8>,
    /// Lines of about the same length instead of full ones and a rest, so no word stays alone on the last. Captions are
    /// made with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    #[cfg_attr(feature = "schema", schemars(skip))]
    pub even_lines: bool,
    /// The language of captions whose letters it changes (`draws_by_language`): the capital of i is İ in Turkish, and
    /// Chinese and Japanese draw the same characters a little differently.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    #[cfg_attr(feature = "schema", schemars(skip))]
    pub language: Option<String>,
    /// `#rrggbb` the letters sharpen out of one by one, each word as it is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub arrive_from: Option<String>,
    /// Words fade in one by one from invisible as each is spoken.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub word_fade: bool,
}

/// Where the lines of a text line up.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

impl TextAlign {
    pub fn is_center(&self) -> bool {
        *self == TextAlign::Center
    }
}

/// The background box's corner radius every text had before it could be changed.
pub const BOX_RADIUS: f32 = 0.25;

fn box_radius() -> f32 {
    BOX_RADIUS
}

fn is_box_radius(value: &f32) -> bool {
    *value == BOX_RADIUS
}

/// A drop shadow under text, in CapCut's numbers. Blur and distance follow the font size, so the shadow grows
/// and shrinks with the text.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextShadow {
    /// `#rrggbb`
    pub color: String,
    /// 0 (invisible) to 1.
    pub opacity: f32,
    /// CapCut's Blur, 0 to 100 %: 0 is a sharp copy, 100 softens its edge over half the font size.
    pub blur: f32,
    /// CapCut's Distance, 0 to 100: how far it falls from the text, 100 being the font size.
    pub distance: f32,
    /// The direction it falls, -180 to 180 degrees counterclockwise from the right as in CapCut: -45 falls
    /// down and to the right, 90 straight up.
    pub angle: f32,
}

impl TextShadow {
    /// How far right and down it falls and how far its edge softens, in the pixels of text `font_size` high.
    pub fn in_pixels(&self, font_size: f32) -> ((f32, f32), f32) {
        let share = |value: f32| if value.is_finite() { value.clamp(0.0, MAX_SHADOW) / 100.0 } else { 0.0 };
        let (distance, blur) = (share(self.distance) * font_size, share(self.blur) * font_size / 2.0);
        let angle = if self.angle.is_finite() { self.angle.to_radians() } else { 0.0 };
        ((angle.cos() * distance, -angle.sin() * distance), blur)
    }
}

/// `degrees` as the same direction from -180 to 180.
pub fn wrap_degrees(degrees: f32) -> f32 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

/// How the letters of a text are drawn, whatever case they were typed in.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum LetterCase {
    /// As typed.
    #[default]
    None,
    /// ALL CAPITALS.
    Upper,
    /// all small letters.
    Lower,
    /// The First Letter Of Every Word In Capitals, the rest as typed.
    Title,
}

impl LetterCase {
    pub fn is_none(&self) -> bool {
        *self == LetterCase::None
    }
}

/// How a caption marks its key words. Needs the clip's `words`, like `highlight`.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Keywords {
    /// `#rrggbb` fill of the key words.
    pub color: String,
    /// Which words are key besides those marked by hand; `null` only those (Manual). Left out, Emphasis, as
    /// projects saved before there was a choice have it.
    #[serde(default = "emphasis")]
    pub pick: Option<KeywordPick>,
    /// Key words on a line of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub line: Option<KeyLine>,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeyLine {
    /// Times the font size, 1 to 4.
    pub size: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub weight: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub upper: bool,
}

/// How much larger than the text a key word's own line may be.
pub const KEY_LINE_SIZE: std::ops::RangeInclusive<f32> = 1.0..=4.0;

fn emphasis() -> Option<KeywordPick> {
    Some(KeywordPick::Emphasis)
}

/// Which words of a caption are key.
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum KeywordPick {
    /// Numbers, and names where they are first said; some captions have none.
    #[default]
    Emphasis,
    /// The first word of every caption.
    First,
    /// The last word of every caption.
    Last,
    /// The longest word of every caption.
    Longest,
}

/// Oversized titles may extend beyond the canvas; these bounds still reject unbounded allocations.
pub const MAX_FONT_HEIGHT_RATIO: f32 = 2.0;
pub const MAX_TEXT_WIDTH_RATIO: f32 = 4.0;

/// Canvas pixels per pixel of a preset on a picture this big.
pub fn unit_of(width: u32, height: u32) -> f32 {
    width.min(height) as f32 / REFERENCE_SIDE as f32
}

/// Outlines may be as wide as the text is tall, and up to the inspector's 20 px of a 1080p picture on any size;
/// `unit` is the picture's `unit_of`, never below 1 so a smaller picture keeps the 20 px.
pub fn max_stroke_width(font_size: f32, unit: f32) -> f32 {
    font_size.max(20.0 * unit.max(1.0))
}

/// The most of a text shadow's Blur and Distance, as in CapCut.
pub const MAX_SHADOW: f32 = 100.0;

/// Letter and line spacing, as shares of the font size.
pub const LETTER_SPACING: std::ops::RangeInclusive<f32> = -0.5..=2.0;
pub const LINE_SPACING: std::ops::RangeInclusive<f32> = -0.6..=3.0;

impl TextStyle {
    fn needs_format_18(&self) -> bool {
        self.arrive_from.is_some() || self.keywords.as_ref().is_some_and(|k| k.line.is_some())
    }

    pub(crate) fn needs_format_20(&self) -> bool {
        self.word_fade
    }

    /// The style of a key word on a line of its own.
    pub(crate) fn key_line(&self) -> Option<TextStyle> {
        let line = self.keywords.as_ref()?.line.as_ref()?;
        let size =
            if line.size.is_finite() { line.size.clamp(*KEY_LINE_SIZE.start(), *KEY_LINE_SIZE.end()) } else { 1.0 };
        Some(TextStyle {
            font_size: self.font_size * size,
            font_weight: line.weight.or(self.font_weight),
            letter_case: if line.upper { LetterCase::Upper } else { self.letter_case },
            max_lines: Some(1),
            ..self.clone()
        })
    }

    pub fn weight(&self) -> u16 {
        self.font_weight.unwrap_or(if self.bold { 700 } else { 400 })
    }

    /// Multiplies the sizes in canvas pixels by `k`, for a canvas `k` times bigger.
    pub fn scale_pixels(&mut self, k: f32) {
        self.font_size *= k;
        self.stroke_width *= k;
        self.max_width = self.max_width.map(|width| width * k);
    }

    /// Older project files can bypass session validation when rendered by the CLI.
    pub fn bounded(&self, canvas: &Canvas) -> Self {
        let mut style = self.clone();
        let finite = |value: f32, fallback: f32| if value.is_finite() { value } else { fallback };
        style.font_size = finite(style.font_size, 1.0).clamp(1.0, MAX_FONT_HEIGHT_RATIO * canvas.height.max(1) as f32);
        style.stroke_width =
            finite(style.stroke_width, 0.0).clamp(0.0, max_stroke_width(style.font_size, canvas.unit()));
        style.max_width = style.max_width.map(|width| {
            finite(width, canvas.width as f32 * 0.9).clamp(1.0, MAX_TEXT_WIDTH_RATIO * canvas.width.max(1) as f32)
        });
        style.letter_spacing = finite(style.letter_spacing, 0.0).clamp(*LETTER_SPACING.start(), *LETTER_SPACING.end());
        style.line_spacing = finite(style.line_spacing, 0.0).clamp(*LINE_SPACING.start(), *LINE_SPACING.end());
        style.box_radius = finite(style.box_radius, BOX_RADIUS).clamp(0.0, 1.0);
        if let Some(shadow) = &mut style.shadow {
            shadow.opacity = finite(shadow.opacity, 0.0).clamp(0.0, 1.0);
            shadow.blur = finite(shadow.blur, 0.0).clamp(0.0, MAX_SHADOW);
            shadow.distance = finite(shadow.distance, 0.0).clamp(0.0, MAX_SHADOW);
            shadow.angle = wrap_degrees(finite(shadow.angle, 0.0));
        }
        style
    }
}

fn one() -> f32 {
    1.0
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_zero_us(value: &i64) -> bool {
    *value == 0
}

fn black() -> String {
    "#000000".into()
}

/// The name New project, the first start and new projects from media give, until someone names it.
pub const UNTITLED_PROJECT: &str = "Untitled project";

impl Project {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            version: 1,
            name: name.into(),
            canvas: Canvas {
                width: 1080,
                height: 1920,
                fps: 30,
                background: "#000000".into(),
                background_blur: 0.0,
                quality_chosen: false,
            },
            assets: Vec::new(),
            tracks: vec![Track {
                id: "main".into(),
                kind: TrackKind::Video,
                name: "Main".into(),
                muted: false,
                hidden: false,
                keep_in_place: false,
                locked: false,
                clips: Vec::new(),
                translation: None,
            }],
            word_corrections: Vec::new(),
            thumbnails: Vec::new(),
            reel_candidates: Vec::new(),
            chapters: Vec::new(),
            imported: None,
            script: String::new(),
            unlinked: false,
            speech_cuts: Vec::new(),
            template: None,
            caption_look: None,
            timelines: Vec::new(),
            team: None,
        }
    }

    /// The oldest format that holds the project: 20 while a clip or its caption look has words that fade in one by one
    /// (`Clip::needs_format_20`), else 19 while it belongs to a team, else 18 while a clip uses what only that
    /// keeps (`Clip::needs_format_18`), else 17 while a track is locked or a clip's picture is flipped on any
    /// timeline, else 16 while it keeps a list of timelines, else 15 while a clip has masks older Nuzky cannot draw, else
    /// 14 while an object is cut out of a clip, else 13 while a clip has a voice effect, an equalizer or a room, else 12
    /// while a keyframe has a curve of its own, else 11 while a file or a caption of it was read aloud from text, else 10
    /// while a clip is enhanced, else 9 while a shot of its template is empty or it keeps a caption look, else 8 while a
    /// clip is stabilized, else 7 while one plays the voice or the background alone, else 6 while one has a chroma key,
    /// else 5 while one loops an animation or is a graphic older Nuzky cannot draw (`graphics::scene::needs_format_5`),
    /// else 4 while it keeps transcript cuts, else 3 while a clip is a layer copy, else 2 once its tracks are unlinked,
    /// else 1.
    pub fn format(&self) -> u32 {
        let kept = self.speech_cuts.iter().flat_map(|c| &c.tracks).map(|t| &t.track);
        let clips = || self.tracks.iter().chain(kept.clone()).flat_map(|t| &t.clips);
        let keyed = |c: &Clip| matches!(&c.content, ClipContent::Media { chroma_key, .. } if !chroma_key.is_none());
        let split = |c: &Clip| matches!(&c.content, ClipContent::Media { stem, .. } if !stem.is_full());
        let steadied = |c: &Clip| matches!(&c.content, ClipContent::Media { stabilize, .. } if !stabilize.is_none());
        let new_graphic = |c: &Clip| matches!(&c.content, ClipContent::Graphic { scene, .. } if needs_format_5(scene));
        let curved = |c: &Clip| c.keyframes.iter().any(|k| matches!(k.ease, Ease::Curve(_)));
        let changed = |c: &Clip| crate::sound_effects::Effects::of(c).is_some();
        let flipped = |c: &Clip| c.flips() != [false; 2];
        let closed = || self.closed().map(|(_, content)| content);
        let looks = || self.caption_look.iter().chain(closed().filter_map(|c| c.caption_look.as_ref()));
        let everything = || clips().chain(closed().flat_map(|c| c.clips()));
        if everything().any(Clip::needs_format_20) || looks().any(|look| look.style.needs_format_20()) {
            20
        } else if self.team.is_some() {
            19
        } else if everything().any(Clip::needs_format_18) || looks().any(|look| look.style.needs_format_18()) {
            18
        } else if self.all_tracks().any(|t| t.locked) || clips().chain(closed().flat_map(|c| c.clips())).any(flipped) {
            17
        } else if !self.timelines.is_empty() {
            16
        } else if clips().any(|c| c.transforms().any(|t| t.masks.len() > 1 || !t.masks.iter().all(Mask::is_plain))) {
            15
        } else if clips().any(|c| !crate::object::cutout_of(c).is_none()) {
            14
        } else if clips().any(changed) {
            13
        } else if clips().any(curved) {
            12
        } else if self.assets.iter().any(|a| a.speech.is_some()) || clips().any(|c| c.reading.is_some()) {
            11
        } else if clips().any(crate::enhance::is_on) {
            10
        } else if self.caption_look.is_some() || self.assets.iter().any(|a| a.empty_shot) {
            9
        } else if clips().any(steadied) {
            8
        } else if clips().any(split) {
            7
        } else if clips().any(keyed) {
            6
        } else if clips().any(|c| c.anim_loop.is_some() || new_graphic(c)) {
            5
        } else if !self.speech_cuts.is_empty() {
            4
        } else if self.tracks.iter().any(|t| t.clips.iter().any(|c| c.layer)) {
            3
        } else if self.unlinked {
            2
        } else {
            1
        }
    }

    pub fn thumbnail(&self, format: ThumbnailFormat) -> Option<&Thumbnail> {
        self.thumbnails.iter().find(|t| t.format == format)
    }

    pub fn asset(&self, id: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.id == id)
    }

    /// The file a media clip plays; `None` for the other kinds of clips.
    pub fn clip_asset(&self, clip: &Clip) -> Option<&Asset> {
        let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
        self.asset(asset_id)
    }

    pub fn clip(&self, id: &str) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id)
    }

    /// The clips that wait for footage, one for each shot, in the order they play: the lowest of those on top of each
    /// other that share it.
    pub fn empty_shots(&self) -> Vec<&Clip> {
        let mut shots: Vec<(&Clip, &str)> = Vec::new();
        for clip in self.tracks.iter().flat_map(|t| &t.clips) {
            if let ClipContent::Media { asset_id, .. } = &clip.content
                && self.asset(asset_id).is_some_and(|a| a.empty_shot)
                && !shots.iter().any(|(c, id)| id == asset_id && same_time(c, clip))
            {
                shots.push((clip, asset_id));
            }
        }
        shots.sort_by_key(|(c, _)| c.start_us);
        shots.into_iter().map(|(c, _)| c).collect()
    }

    /// End of the last clip on any track.
    /// Where the video ends: at the last picture or text, or when there is no picture at the last sound with what its
    /// room rings on. Music running past the picture is cut, as in CapCut, so an export never ends
    /// on black.
    pub fn duration_us(&self) -> i64 {
        duration_of(&self.tracks)
    }

    pub fn frame_duration_us(&self) -> f64 {
        1_000_000.0 / self.canvas.fps.max(1) as f64
    }
}

/// `Project::duration_us` of a timeline with these tracks.
pub fn duration_of(tracks: &[Track]) -> i64 {
    let end = |audio: bool| {
        tracks
            .iter()
            .filter(|t| (t.kind == TrackKind::Audio) == audio)
            .flat_map(|t| t.clips.iter().map(|c| c.end_us() + if audio { c.tail_us() } else { 0 }))
            .max()
    };
    end(false).or(end(true)).unwrap_or(0)
}

/// Whether two clips play over exactly the same time, as a layer copy does over its original.
pub fn same_time(a: &Clip, b: &Clip) -> bool {
    a.start_us == b.start_us && a.duration_us == b.duration_us
}

/// Parses `#rgb`, `#rrggbb` or `#rrggbbaa` into straight RGBA in 0..1. Anything else,
/// including text with non-hex characters, is opaque white.
pub fn parse_color(s: &str) -> [f32; 4] {
    let hex = s.trim().trim_start_matches('#');
    let digits: Option<Vec<u8>> = hex.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect();
    let digits = digits.unwrap_or_default();
    let byte = |i: usize| digits[i] * 16 + digits[i + 1];
    let (r, g, b, a) = match digits.len() {
        3 => (digits[0] * 17, digits[1] * 17, digits[2] * 17, 255),
        6 => (byte(0), byte(2), byte(4), 255),
        8 => (byte(0), byte(2), byte(4), byte(6)),
        _ => (255, 255, 255, 255),
    };
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a loop needs format 5: a project without one saves as it did, and an older file has none.
    #[test]
    fn a_loop_is_saved_in_format_5_and_nothing_else_is() {
        let mut project = Project::new("loops");
        project.tracks[0].clips.push(Clip::new(
            "text".into(),
            0,
            1_000_000,
            ClipContent::Shape {
                kind: ShapeKind::Arrow,
                style: ShapeStyle::new(ShapeKind::Arrow, &project.canvas),
                transform: Transform::default(),
            },
        ));
        project.tracks[0].clips[0].anim_in = Some(Animation { kind: AnimationKind::Rise, duration_us: 300_000 });
        assert_eq!(project.format(), 1);
        assert!(!serde_json::to_string(&project).unwrap().contains("animLoop"));
        let looped = LoopAnimation { kind: LoopKind::Bounce, duration_us: 800_000, offset_us: 0 };
        project.tracks[0].clips[0].anim_loop = Some(looped);
        assert_eq!(project.format(), 5);
        let saved = serde_json::to_value(&project).unwrap();
        assert_eq!(
            saved["tracks"][0]["clips"][0]["animLoop"],
            serde_json::json!({"kind": "bounce", "durationUs": 800_000})
        );
        assert_eq!(serde_json::from_value::<Project>(saved).unwrap(), project);
        assert_eq!(looped.later(2_000_000).offset_us, 400_000);
        assert_eq!(LoopAnimation { duration_us: 0, offset_us: -1, ..looped }.bounded().offset_us, 199_999);
    }

    #[test]
    fn a_project_saved_before_voiceover_scripts_opens_and_saves_unchanged() {
        let old = r##"{"version":1,"name":"Old","canvas":{"width":1080,"height":1920,"fps":30,"background":"#000000"},"assets":[],"tracks":[{"id":"main","kind":"video","name":"Main","muted":false,"hidden":false,"clips":[]}]}"##;
        let project: Project = serde_json::from_str(old).unwrap();
        assert_eq!(project.script, "");
        assert!(project.chapters.is_empty());
        let saved = serde_json::to_value(&project).unwrap();
        assert!(saved.get("script").is_none(), "an empty script adds nothing to the file");
        assert!(saved.get("chapters").is_none(), "a project without chapters saves as before");
        assert_eq!(serde_json::to_value(serde_json::from_value::<Project>(saved.clone()).unwrap()).unwrap(), saved);
    }

    #[test]
    fn media_without_crop_or_shape_saves_as_before() {
        let old = r#"{"type":"media","assetId":"a","sourceInUs":0,"volume":1.0,"transform":{"x":0.0,"y":0.0,"scale":1.0,"rotation":0.0,"opacity":1.0},"speed":1.0,"adjust":{"exposure":0.0,"tint":0.0,"highlights":0.0,"shadows":0.0,"fade":0.0,"brightness":0.0,"contrast":0.0,"saturation":0.0,"temperature":0.0,"vignette":0.0},"fadeInUs":0,"fadeOutUs":0,"cleanVoice":false}"#;
        let content: ClipContent = serde_json::from_str(old).unwrap();
        assert_eq!(serde_json::to_string(&content).unwrap(), old);
        let ClipContent::Media { mut transform, .. } = content else { panic!() };
        transform.crop = Some(Crop { left: 0.25, ..Crop::default() });
        let shape = Some(Shape { radius: 1.0, border_width: 8.0, border_color: "#ff0000".into(), shadow: 0.5 });
        let json = serde_json::json!({"transform": transform, "shape": shape});
        assert_eq!(
            json["transform"]["crop"],
            serde_json::json!({"left": 0.25, "top": 0.0, "right": 0.0, "bottom": 0.0})
        );
        assert_eq!(serde_json::from_value::<Option<Shape>>(json["shape"].clone()).unwrap(), shape);
        // A mask given by its shape alone takes the rest from the default.
        let linear: Mask = serde_json::from_str(r#"{"kind":"linear","feather":0.3}"#).unwrap();
        assert_eq!(linear, Mask { kind: MaskKind::Linear, feather: 0.3, ..Mask::default() });
        assert!(serde_json::to_value(linear).unwrap().get("invert").is_none());
    }

    #[test]
    fn malformed_colors_fall_back_to_white_without_panicking() {
        for color in ["#€", "€", "#é1", "#ffé", "#ff00zz", "#+f+f+f", "#ff00€0", "", "#", "#ff00", "red"] {
            assert_eq!(parse_color(color), [1.0; 4], "{color:?}");
        }
    }

    /// The transitions of a project saved before the newer ones read and save as they were.
    #[test]
    fn older_transitions_save_as_they_were() {
        for kind in ["dissolve", "fadeBlack", "fadeWhite", "slideLeft", "slideUp", "zoomIn", "wipeLeft", "blur"] {
            let transition = serde_json::json!({"kind": kind, "durationUs": 500_000});
            let read: Transition = serde_json::from_value(transition.clone()).unwrap();
            assert_eq!(serde_json::to_value(read).unwrap(), transition);
        }
    }
}
