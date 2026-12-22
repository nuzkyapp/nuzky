//! Timeline edits and undo history. The main track is magnetic like in CapCut:
//! its clips always sit back to back from zero, so deleting or moving closes gaps.

use anyhow::{Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::layout::{DEFAULT_BACKGROUND_BLUR, Layout};
use crate::model::{
    Adjust, Animation, Asset, AssetKind, Background, CAPTIONS_TRACK, Canvas, CaptionWord, Chapter, ChromaKey, Clip,
    ClipContent, Crop, Cue, CutKind, Ease, Effect, GraphicValue, Keyframe, Keywords, LetterCase, LogProfile,
    LoopAnimation, Lut, MAX_CANVAS_SIDE, MAX_CLIP_EFFECTS, MAX_FPS, MAX_SCRIPT_CHARS, Mono, Project, ProjectTemplate,
    ReelCandidate, Shape, ShapeKind, ShapeStyle, SpeedPoint, TextAlign, TextShadow, TextStyle, Thumbnail,
    ThumbnailFormat, Track, TrackKind, Transform, Transition, WordCorrection, word_ranges,
};

pub const MAIN_TRACK: &str = "main";
const IMAGE_DURATION_US: i64 = 3_000_000;
pub const FREEZE_DURATION_US: i64 = 3_000_000;
const TEXT_DURATION_US: i64 = 3_000_000;
const ADJUSTMENT_DURATION_US: i64 = 3_000_000;
const SHAPE_DURATION_US: i64 = 3_000_000;
const GRAPHIC_DURATION_US: i64 = 4_000_000;
const UNDO_LIMIT: usize = 200;
pub const MIN_SPEED: f32 = 0.1;
pub const MAX_SPEED: f32 = 10.0;
pub const MAX_TRANSITION_US: i64 = 2_000_000;
pub const MAX_DUCK_DB: f32 = 40.0;
/// How captions are laid out for where a video of one shape is watched when nobody says otherwise: their place, size and
/// how much one holds. `assets/presets/caption_layouts.json` has one for vertical videos (Reels, TikTok, Shorts), one
/// for wide ones (YouTube) and one for the feed's square and 4:5.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaptionLayout {
    /// Offset of the captions' centre from the canvas centre, as a fraction of its height.
    pub y: f32,
    /// The transform's scale, on top of the style's sizes.
    pub scale: f32,
    pub max_words: usize,
    pub max_chars: usize,
    /// The most lines a caption is made to wrap into; the style's `maxLines` wins.
    pub max_lines: u8,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionLayouts {
    pub vertical: CaptionLayout,
    pub wide: CaptionLayout,
    pub other: CaptionLayout,
}

pub static CAPTION_LAYOUTS: std::sync::LazyLock<CaptionLayouts> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/presets/caption_layouts.json")).expect("valid caption layouts")
});

pub fn caption_layout(canvas: &Canvas) -> &'static CaptionLayout {
    if canvas.safe_area().is_some() {
        &CAPTION_LAYOUTS.vertical
    } else if canvas.width as f32 >= canvas.height as f32 * WIDE_MIN_RATIO {
        &CAPTION_LAYOUTS.wide
    } else {
        &CAPTION_LAYOUTS.other
    }
}

const WIDE_MIN_RATIO: f32 = 1.3;

/// The rows captions keep to when the frame gets another shape, as y offsets: its middle, the layout's place, the lowest
/// place whole captions of the layout stay in the title safe area, and its edge.
fn caption_rows(canvas: &Canvas) -> [f32; 4] {
    let (layout, height) = (caption_layout(canvas), canvas.height.max(1) as f32);
    let half = f32::from(layout.max_lines) * CAPTION_LINE / 2.0 * layout.scale * canvas.unit();
    let lowest = (canvas.title_safe().bottom - half) / height - 0.5;
    [0.0, layout.y, lowest.clamp(layout.y + 0.01, 0.49), 0.5]
}
/// The height of a line in the default caption style.
const CAPTION_LINE: f32 = 96.0;

/// Where captions drawn `scale` times as large wrap so they stay inside the safe area of a vertical video; None on any
/// other, whose texts wrap at 90 % of its width.
pub fn safe_caption_width(canvas: &Canvas, scale: f32) -> Option<f32> {
    canvas.safe_area().map(|area| area.centered_width(canvas.width as f32) / scale.max(0.01))
}

/// A caption style: its look, a font when it brings its own, the entry and exit animation of every caption
/// and how it marks key words. The built-in ones are in `assets/presets/captions.json`; the user's own live
/// beside the projects.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CaptionPreset {
    pub name: String,
    /// Without `fontFamily` the captions keep the font they have.
    pub style: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_in: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_out: Option<Animation>,
}

pub fn caption_presets() -> &'static [CaptionPreset] {
    static PRESETS: std::sync::LazyLock<Vec<CaptionPreset>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../assets/presets/captions.json")).expect("valid caption presets")
    });
    &PRESETS
}

/// The caption preset named `name`, ignoring case, with `_` or `-` for spaces: "green_box" is Green box.
pub fn caption_preset(name: &str) -> Option<&'static CaptionPreset> {
    let name = name.trim().replace(['_', '-'], " ");
    caption_presets().iter().find(|preset| preset.name.eq_ignore_ascii_case(&name))
}

/// A style for titles and other text, the Text tab's tile: its look, the entry and exit animation it brings and
/// the words its tile adds. The built-in ones are in `assets/presets/texts.json`, in the Text tab's groups.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextPreset {
    pub name: String,
    pub group: String,
    /// The words the Text tab's tile adds and draws.
    pub text: String,
    /// Sizes for a 1080 px short side; multiply by min(width, height)/1080 on another canvas.
    pub style: TextStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_in: Option<Animation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub anim_out: Option<Animation>,
}

pub fn text_presets() -> &'static [TextPreset] {
    static PRESETS: std::sync::LazyLock<Vec<TextPreset>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../assets/presets/texts.json")).expect("valid text presets")
    });
    &PRESETS
}

/// The text preset named `name`, as `caption_preset` finds one.
pub fn text_preset(name: &str) -> Option<&'static TextPreset> {
    let name = name.trim().replace(['_', '-'], " ");
    text_presets().iter().find(|preset| preset.name.eq_ignore_ascii_case(&name))
}

/// Editing limits the engine enforces, sent to the UI at start so it never copies them.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub min_speed: f32,
    pub max_speed: f32,
    pub max_transition_us: i64,
    pub caption_layouts: CaptionLayouts,
    pub max_duck_db: f32,
    pub min_motion_strength: f64,
    pub max_motion_strength: f64,
    /// The longest side of a shape, in the canvas's shorter sides.
    pub max_shape_side: f32,
}

pub static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| Limits {
    min_speed: MIN_SPEED,
    max_speed: MAX_SPEED,
    max_transition_us: MAX_TRANSITION_US,
    caption_layouts: *CAPTION_LAYOUTS,
    max_duck_db: MAX_DUCK_DB,
    min_motion_strength: *MOTION_STRENGTHS.start(),
    max_motion_strength: *MOTION_STRENGTHS.end(),
    max_shape_side: crate::model::MAX_SHAPE_SIDE,
});

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionSegment {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    /// The spoken words, with TIMELINE times, for karaoke styles; their texts joined by single spaces
    /// must be `text`. The clip stores them relative to its start.
    #[serde(default)]
    pub words: Vec<CaptionWord>,
}

/// How a split screen divides the picture.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SplitLayout {
    /// Two halves, left and right.
    SideBySide,
    /// Two halves, top and bottom.
    TopAndBottom,
    /// Three columns.
    ThreeColumns,
    /// Three rows.
    ThreeRows,
    /// The first clip over the top half, the other two side by side below it.
    OneOverTwo,
    /// Four quarters: top left, top right, bottom left, bottom right.
    Grid,
    /// The first clip in the corner window `addPictureInPicture` puts a picture in, over the second, which covers the
    /// whole picture with plain edges.
    PictureInPicture,
}

impl SplitLayout {
    /// Each cell's left, top, right and bottom edge, as shares of the canvas. Picture in picture's first clip goes in
    /// the corner window `picture_in_picture` places, inside its whole-canvas cell.
    pub fn cells(self) -> &'static [[f32; 4]] {
        const THIRD: f32 = 1.0 / 3.0;
        const TWO_THIRDS: f32 = 2.0 / 3.0;
        match self {
            SplitLayout::SideBySide => &[[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]],
            SplitLayout::TopAndBottom => &[[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 1.0, 1.0]],
            SplitLayout::ThreeColumns => {
                &[[0.0, 0.0, THIRD, 1.0], [THIRD, 0.0, TWO_THIRDS, 1.0], [TWO_THIRDS, 0.0, 1.0, 1.0]]
            }
            SplitLayout::ThreeRows => {
                &[[0.0, 0.0, 1.0, THIRD], [0.0, THIRD, 1.0, TWO_THIRDS], [0.0, TWO_THIRDS, 1.0, 1.0]]
            }
            SplitLayout::OneOverTwo => &[[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0]],
            SplitLayout::Grid => {
                &[[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 1.0, 0.5], [0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0]]
            }
            SplitLayout::PictureInPicture => &[[0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
        }
    }
}

/// How a picture of `asset`'s shape fills the cell `[left, top, right, bottom]` of the canvas: scaled until it covers
/// the cell, its centre on the cell's, and the rest cut off evenly on both sides.
pub fn cell_transform(canvas: &Canvas, asset: &Asset, [left, top, right, bottom]: [f32; 4], opacity: f32) -> Transform {
    let (cw, ch) = (canvas.width as f32, canvas.height as f32);
    let fit = (cw / asset.width as f32).min(ch / asset.height as f32);
    let (w, h) = (asset.width as f32 * fit, asset.height as f32 * fit);
    let (cell_w, cell_h) = ((right - left) * cw, (bottom - top) * ch);
    let scale = (cell_w / w).max(cell_h / h);
    // Less than a hundredth of a pixel on a 4K picture is no crop.
    let cut = |shown: f32, kept: f32| Some((1.0 - kept / shown) / 2.0).filter(|c| *c > 1e-6).unwrap_or(0.0);
    let (x, y) = (cut(w * scale, cell_w), cut(h * scale, cell_h));
    Transform {
        x: (left + right) / 2.0 - 0.5,
        y: (top + bottom) / 2.0 - 0.5,
        scale,
        rotation: 0.0,
        opacity,
        crop: (x > 0.0 || y > 0.0).then_some(Crop { left: x, top: y, right: x, bottom: y }),
        mask: None,
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EditCmd {
    AddAssets {
        assets: Vec<Asset>,
    },
    RemoveAsset {
        asset_id: String,
    },
    AddClip {
        asset_id: String,
        start_us: Option<i64>,
        track_id: Option<String>,
    },
    /// Puts a video or image in a small window with rounded corners and a soft shadow in the top right
    /// corner, inside the Reels and TikTok safe area on vertical videos, on an overlay track above the
    /// main track. `duration_us` defaults to the whole video, or 3 s of an image.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddPictureInPicture {
        asset_id: String,
        start_us: i64,
        duration_us: Option<i64>,
    },
    /// Puts a video or image over the whole picture, filling the canvas when it is at least as large as the
    /// canvas both ways and fitted to it otherwise, on an overlay track above the main track. `duration_us` defaults to the whole video, or 3 s of an image.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddOverlay {
        asset_id: String,
        start_us: i64,
        duration_us: Option<i64>,
    },
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddSticker {
        asset_id: String,
        start_us: i64,
        duration_us: Option<i64>,
        transform: Option<Transform>,
    },
    AddText {
        start_us: i64,
        text: String,
        style: TextStyle,
    },
    /// Adds a shape from `start_us` for `duration_us` (3 s by default) on the first video track above the main track
    /// that is free then, else on a new one above the others. Without `style` it is a red outline 12 px wide on a
    /// 1080p picture, without a fill, the size `ShapeStyle::new` gives; without `transform` it is centred. Change its
    /// look later with updateClip `shapeStyle`, and its place, size, turn and opacity with `transform`, as for any clip.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddShape {
        start_us: i64,
        duration_us: Option<i64>,
        kind: ShapeKind,
        style: Option<ShapeStyle>,
        transform: Option<Transform>,
    },
    /// Adds a motion graphic written as a scene (the guide's motion-graphics topic) from `start_us` for `duration_us` (4 s by
    /// default) on the first video track above the main track that is free then, else on a new one above the others.
    /// `values` sets its inputs by name, `cues` ties named times of the scene to moments of media files, where words
    /// are said. Without `transform` it sits where its scene's artboard anchors it; a transform moves it from there.
    /// In a run the answer lists its findings in `graphics`.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddGraphic {
        start_us: i64,
        duration_us: Option<i64>,
        #[cfg_attr(feature = "ts", ts(type = "unknown"))]
        scene: serde_json::Value,
        values: Option<std::collections::BTreeMap<String, GraphicValue>>,
        cues: Option<Vec<Cue>>,
        transform: Option<Transform>,
    },
    /// Changes a graphic: `set` changes parts of its scene, by path from the scene (`three.lights[1].haze`) or from the
    /// node or object with an id (`#lamp.position`, or `#lamp` for all of it); null takes a part out, `[+]` adds to a
    /// list. A new `scene` replaces it all. Both keep the user's values of the inputs it still has, `values` sets inputs
    /// by name (the others keep theirs), `cues` replaces its cues. Its place, length and transform change as for any clip.
    /// In a run the answer lists its findings in `graphics`.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    UpdateGraphic {
        clip_id: String,
        #[cfg_attr(feature = "ts", ts(optional = nullable, type = "unknown"))]
        scene: Option<serde_json::Value>,
        #[cfg_attr(feature = "ts", ts(optional = nullable, type = "{ [key in string]: unknown }"))]
        set: Option<std::collections::BTreeMap<String, serde_json::Value>>,
        values: Option<std::collections::BTreeMap<String, GraphicValue>>,
        cues: Option<Vec<Cue>>,
    },
    /// Adds an adjustment layer from `start_us` for `duration_us` (3 s by default) on the highest video track, or on
    /// a new one above it: while it lasts, its LUT, its `adjust` and its effects (`setEffects`) change the whole picture
    /// below it, every video, image and text there, but not text tracks above it such as captions. Change it later with
    /// updateClip `adjust` and `lut`, and trim or move it like any clip; it never goes on the main track.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddAdjustment {
        start_us: i64,
        duration_us: Option<i64>,
        adjust: Option<Adjust>,
        /// As `setEffects` takes them, for a hit on one moment in one edit.
        effects: Option<Vec<Effect>>,
    },
    /// Lays 2 to 4 video or image clips out side by side as a split screen: each fills its cell of `layout`, in the
    /// order given, scaled to cover it and cropped evenly to its shape, without rotation, mask or keyframes. Their clips
    /// usually play at the same time on tracks of their own; nothing about their time changes. `pictureInPicture` puts
    /// the first clip where and as `addPictureInPicture` does, keeping its border, and moves it onto a video track right
    /// above the second when it is lower; the second covers the canvas without rounded corners or shadow. A main-track
    /// clip shows under every other track, so it can only be the second. The window's corners and shadow go when it
    /// takes a cell of another layout.
    SplitScreen {
        clip_ids: Vec<String>,
        layout: SplitLayout,
    },
    /// Changes the canvas to `width`×`height` and lays the video and image clips `clip_ids` out on it, by default
    /// every one of the main track and any other that filled the canvas. `fade` fits each main-track picture whole in
    /// the middle without rotation, crop, mask or keyframes and turns on the canvas's background blur when it is off,
    /// so a blurred copy of it fills the rest; it leaves other tracks, and naming one of their clips is an error.
    /// `stack` puts each clip over the top half and a silent copy of it over the bottom half, on a shown video track
    /// right above, each covering its half as `splitScreen` `topAndBottom` does; splitting the clip splits its copy.
    /// Either first removes the Stack copies of these clips, as `reframe` does.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    SetLayout {
        width: u32,
        height: u32,
        clip_ids: Option<Vec<String>>,
        layout: Layout,
    },
    /// `track_id: None` moves the clip to a new track of the right kind. With `new_track` it always goes on a new
    /// track right above or below `track_id` as the timeline shows it, or its own track without one; on screen a
    /// higher video or text track covers a lower one, and nothing goes below the main track.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    MoveClip {
        clip_id: String,
        track_id: Option<String>,
        start_us: i64,
        #[serde(default)]
        new_track: Option<TrackSide>,
    },
    /// Moves clips by the same time, each on its own track, with the earliest stopping at zero. When one of a
    /// track's clips would overlap a clip there, they all go on a new track right above it, as when pasting.
    /// Main-track clips sit back to back, so they move only onto another track. `track_id` takes all the clips onto
    /// that track, or onto a new track right above it when one would overlap a clip there; with `new_track` onto a
    /// new track right above or below it. All the clips of one track going onto a new track keep that track's name,
    /// caption language and hidden or muted state. The main track closes up behind main-track clips that leave it.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    MoveClips {
        clip_ids: Vec<String>,
        offset_us: i64,
        #[serde(default)]
        track_id: Option<String>,
        #[serde(default)]
        new_track: Option<TrackSide>,
    },
    /// On the main track the other tracks, except audio kept in place, gain or lose the same time at the moved edge.
    TrimClip {
        clip_id: String,
        start_us: i64,
        duration_us: i64,
        source_in_us: Option<i64>,
    },
    SplitClip {
        clip_id: String,
        at_us: i64,
    },
    /// Holds the frame of a video clip shown at `at_us` for `duration_us` (3 s by default): the clip is split there
    /// and the still goes in between, on the same track, pushing what follows along; on the main track the other
    /// tracks, except audio kept in place, open the same time. Within a frame of the clip's start or end the still
    /// goes before or after it. The still is the same video at speed 0, silent; trim it to change its length.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    FreezeFrame {
        clip_id: String,
        at_us: i64,
        duration_us: Option<i64>,
    },
    DeleteClips {
        clip_ids: Vec<String>,
    },
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    UpdateClip {
        clip_id: String,
        transform: Option<Transform>,
        volume: Option<f32>,
        text: Option<String>,
        style: Option<TextStyle>,
        /// Changing speed keeps the source range, so the clip gets shorter or longer.
        speed: Option<f32>,
        /// Sound at another speed keeps its pitch. Moving a clip off 1x turns it on unless the
        /// same command sets it. Only a steady speed forwards keeps it.
        keep_pitch: Option<bool>,
        /// Video and sound clips: play the clip's part of its file from its end to its start, sound included.
        /// The clip keeps its length and its part of the file.
        reverse: Option<bool>,
        /// Video and sound clips: a speed ramp, 2 to 18 points `{at, speed}` from `at` 0 (the clip's start) to 1 (its
        /// end), speeds 0.1 to 10; the speed moves evenly from point to point. The clip keeps its part of the file,
        /// so it gets longer or shorter as `speed` does, and `speed` becomes the ramp's average. An empty list
        /// plays the clip at that average throughout. Not together with `speed`; `speed` alone on a ramped clip
        /// scales the whole ramp.
        ramp: Option<Vec<SpeedPoint>>,
        adjust: Option<Adjust>,
        fade_in_us: Option<i64>,
        fade_out_us: Option<i64>,
        /// Clean voice on clips with sound: less rumble, hum, background noise and harsh s sounds.
        clean_voice: Option<bool>,
        /// Reduce echo on clips with sound: how much of the room's reverb comes out, 0 to 1; 0 turns it
        /// off. 0.8 suits speech in a bare room. The sound is prepared once per file in the background.
        dereverb: Option<f32>,
        /// Match loudness on clips with sound: the clip plays at -16 LUFS, measured over its whole file,
        /// so takes from different rooms and distances sound as loud. Volume still applies on top.
        normalize: Option<bool>,
        /// Even out volume on clips with sound: how far quiet and loud passages come together, 0 to 1;
        /// 0 turns it off. 0.5 suits a speaker who moves away from the phone.
        leveler: Option<f32>,
        /// Video and image clips: corners, border and shadow. The default shape removes them.
        shape: Option<Shape>,
        /// Ducking: how many dB the clip goes down while speech is heard, in a video's own sound or a
        /// voice-over, up to 40; 0 turns it off. 12 suits music under speech.
        duck_db: Option<f32>,
        /// Clips with sound: play one sound in both ears, from both sides of the file (`both`) or from
        /// one (`left`, `right`) when the microphone recorded on one side only; `off` plays it as recorded.
        mono: Option<Mono>,
        /// Video and image clips: blur what is behind the person, or put a colour or an image of the
        /// project there; `{"type": "none"}` shows the picture as recorded. The person's outline is made
        /// once per file in the background.
        background: Option<Box<Background>>,
        /// Video clips, experimental: eye contact for a speaker reading a column of text centred just below the lens;
        /// the eyes slide sideways towards where they look most of the take, and glances further away, blinks and
        /// head turns stay as recorded. The eyes are measured once per file in the background.
        eye_contact: Option<bool>,
        /// Video and image clips: the log profile the camera recorded in, such as `appleLog` for an iPhone's Apple
        /// Log, turned into normal colour before the LUT and the adjustments; `none` shows the picture as recorded.
        log: Option<LogProfile>,
        /// Video, image and adjustment clips: `{"type": "file", id, name, strength}` puts a LUT from the user's LUT
        /// library over the clip at a strength from 0 to 1; `{"type": "none"}` removes it.
        lut: Option<Lut>,
        /// Video and image clips: takes a green or blue screen out, `{"type": "color", "color": "#rrggbb"}`, or
        /// `"color": "auto"` to find the screen's colour in the footage; `{"type": "none"}` shows the picture as
        /// recorded. Send the whole key to change one of its values.
        chroma_key: Option<Box<ChromaKey>>,
        /// Shape clips: their size, fill, outline and corners, all at once.
        shape_style: Option<ShapeStyle>,
    },
    SetAnimation {
        clip_id: String,
        slot: AnimationSlot,
        animation: Option<Animation>,
    },
    /// A movement that repeats for as long as a video, image, text or shape clip shows, under its entry and exit
    /// animations; `loop: null` removes it. `durationUs` is how long one round takes, 200000 to 10000000.
    SetLoop {
        clip_id: String,
        r#loop: Option<LoopAnimation>,
    },
    /// Main-track clips only, and not the first one.
    SetTransition {
        clip_id: String,
        transition: Option<Transition>,
    },
    SetKeyframes {
        clip_id: String,
        keyframes: Vec<Keyframe>,
    },
    /// Plugin effects drawn over a video or image clip, or over everything below an adjustment layer, in order, at most
    /// four; an empty list removes them.
    /// `list_plugins` names each plugin's effects and their params.
    SetEffects {
        clip_id: String,
        effects: Vec<Effect>,
    },
    /// Places a copy right after the clip.
    DuplicateClip {
        clip_id: String,
    },
    /// Copies clips of video tracks onto a new track right above each one's own, at the same time, as a layer over
    /// the original to zoom, mask or change on its own. The copies of one track share their new track and are
    /// silent, at volume 0, so nothing is heard twice. The copies are selected.
    DuplicateAsLayer {
        clip_ids: Vec<String>,
    },
    /// Pastes copied clips with new ids, keeping their offsets to each other. The clips of each track go back on
    /// it when they all fit there, else on a new track right above it, as when dragging. Clips from the main track
    /// go in back to back at its cut nearest `at_us`, where the other tracks except audio kept in place open the same
    /// time, and every other clip keeps its offset to the main-track clip it
    /// starts over; without them the earliest clip starts at `at_us`. The pasted clips are selected.
    PasteClips {
        clips: Vec<CopiedClip>,
        at_us: i64,
    },
    /// Puts these video and picture clips on the main track in place of all its clips, back to back from 0 in the
    /// order given, with new ids. Nothing else moves: the other tracks, their keyframes and cover frames keep their
    /// time, as when recutting the video to a song.
    ReplaceMainClips {
        clips: Vec<Clip>,
    },
    /// Gives clips of the source's kind its look. Text: style, font, transform, keyframes and animations, never
    /// the text; a caption keeps its wrap width. Video and images: log profile, LUT, Adjust, effects, background, crop and shape, mask, motion
    /// (keyframes, moving each clip from its own framing) and animations. Sound: volume, fades, Voice and
    /// ducking. Graphics: transform and keyframes, never the scene. Keyframes stretch to each clip's length, and what
    /// the source lacks the clips lose. Clips of
    /// another kind are left alone and listed in the outcome's `skipped`.
    PasteAttributes {
        source: CopiedClip,
        clip_ids: Vec<String>,
    },
    /// Moves a video clip's sound to an audio track and silences the video clip.
    DetachAudio {
        clip_id: String,
    },
    /// Puts other media in a clip. The clip keeps its id, place, length, speed, size, position, keyframes,
    /// animations and effects, and reads the new media from its start, or from the part the user chose.
    /// A video track takes a video or an image, an audio track a file with sound. Media shorter than the
    /// clip at its speed is refused, except a sound that lasts until the video ends: the clip then ends with it.
    /// Sound settings drop off when the new media has no sound.
    ReplaceClip {
        clip_id: String,
        asset_id: String,
    },
    /// Points media whose file was moved or renamed at the file in its new place: each asset names the media by its
    /// id and is the new file as `import_media` reads it. The media keeps its id, credit and chosen part, so every
    /// clip, cut and setting that uses it stays. A file of another kind, without the sound the old one had, or
    /// shorter than the clips or the chosen part need is refused. Agents relink with `relink_media`, which reads the file.
    #[cfg_attr(feature = "schema", schemars(skip))]
    RelinkAssets {
        assets: Vec<Asset>,
    },
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    UpdateTrack {
        track_id: String,
        muted: Option<bool>,
        hidden: Option<bool>,
        keep_in_place: Option<bool>,
    },
    /// Linked, as every project starts, the other tracks follow edits of main-track clips: trimming, deleting,
    /// inserting, freezing a frame and changing the speed open or cut the same time on them, except on audio tracks
    /// kept in place. Unlinked, those edits change only the main track, so captions and overlays can end up over
    /// other picture. `RippleDeleteRanges` cuts its ranges from the tracks it names either way.
    LinkTracks {
        linked: bool,
    },
    /// Changes every clip of a text track in place, such as all captions: the given style and transform fields
    /// replace each clip's own, and its id, text, words, timing, animations and every field left out stay. Clips
    /// with keyframes keep their transform, as their keyframes decide where they are, and are listed in the
    /// outcome's `skipped`; their style still changes.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    RestyleTrack {
        track_id: String,
        style: Option<TextStylePatch>,
        transform: Option<TransformPatch>,
    },
    /// `fps` sets the frame rate the preview plays and the export writes, and makes this resolution and frame rate
    /// the video's chosen quality, which the export dialog starts from.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    SetCanvas {
        width: u32,
        height: u32,
        background: Option<String>,
        background_blur: Option<f32>,
        fps: Option<u32>,
    },
    /// Adds a new captions track; existing tracks are left alone. Every caption gets the animations, and the
    /// transform fields given over its place a little below the middle. With `translation`, the track holds the
    /// speech captions translated into that language (`Track::translation`).
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    AddCaptions {
        segments: Vec<CaptionSegment>,
        style: TextStyle,
        #[serde(default)]
        anim_in: Option<Animation>,
        #[serde(default)]
        anim_out: Option<Animation>,
        #[serde(default)]
        transform: Option<TransformPatch>,
        #[serde(default)]
        translation: Option<String>,
    },
    /// Replaces the clips of an existing captions track. With `ranges`, only the captions starting in them go, and
    /// every new caption must start in them and leave the kept captions clear.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    ReplaceCaptions {
        track_id: String,
        segments: Vec<CaptionSegment>,
        style: TextStyle,
        #[serde(default)]
        anim_in: Option<Animation>,
        #[serde(default)]
        anim_out: Option<Animation>,
        #[serde(default)]
        transform: Option<TransformPatch>,
        #[serde(default)]
        ranges: Option<Vec<TimeRange>>,
    },
    /// Cuts the timeline ranges out of every track except `keep_track_ids` (by default the
    /// tracks kept in place) and closes the gaps, so video, overlays, audio and captions stay in sync.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    RippleDeleteRanges {
        ranges: Vec<TimeRange>,
        #[serde(default)]
        keep_track_ids: Option<Vec<String>>,
    },
    /// A cut made from the transcript: cuts the ranges as `RippleDeleteRanges` does and keeps what each took out with
    /// its kind in `speechCuts`, so the transcript shows it struck through and `restoreSpeechCuts` brings it back.
    /// The Transcript panel and edit_transcript make it.
    #[cfg_attr(feature = "schema", schemars(skip))]
    CutSpeech {
        cuts: Vec<SpeechCutRange>,
        keep_track_ids: Vec<String>,
    },
    /// Brings back cuts made from the transcript, by the ids get_transcript lists in `cuts`, as one step: each opens its
    /// time again on the tracks it cut, puts back what it took and joins it to what was left beside it, so captions and
    /// clips read as before the cut. A cut whose surroundings were cut away or moved cannot come back and is refused.
    RestoreSpeechCuts {
        ids: Vec<String>,
    },
    /// Plays the timeline ranges `speed` times faster, more than 1 and up to 10, on every track except
    /// `keep_track_ids` (by default the tracks kept in place), as a pause sped up instead of cut: video and sound are
    /// split at the range edges and play faster there, the sound keeping its pitch, while text, pictures, keyframes and
    /// graphics over a range get shorter by as much; what follows moves earlier by the time saved, so video, overlays,
    /// audio and captions stay in sync. No clip plays faster than 10x, so a range over a clip already fast is sped up
    /// less, and a range never gets shorter than a frame. Ranges must not overlap.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    SpeedUpRanges {
        ranges: Vec<TimeRange>,
        speed: f32,
        #[serde(default)]
        keep_track_ids: Option<Vec<String>>,
    },
    RenameProject {
        name: String,
    },
    /// Replaces the voiceover script, the text the creator reads while recording a voiceover; empty removes it.
    SetScript {
        text: String,
    },
    /// Cuts this project like another finished video, or no longer with none: the rules an agent follows here
    /// instead of the creator's style.
    SetTemplate {
        template: Option<ProjectTemplate>,
    },
    /// Sets how recognised words read, each found by its media file, its start in the file and
    /// its recognised text. Setting a word back to its recognised text removes the correction.
    CorrectWords {
        corrections: Vec<WordCorrection>,
    },
    /// Marks the word at index `word` of a caption's `words` by hand: `true` makes it a key word in the
    /// key word colour, also without a pick or without `keywords` (#ffd400 then), `false` keeps it plain
    /// whatever the caption's pick says, and `null` lets the pick decide again. The mark stays through restyling, splits, trims,
    /// cuts and generating the captions again over the same speech.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    MarkKeyWord {
        clip_id: String,
        word: usize,
        marked: Option<bool>,
    },
    /// Punch-ins on the main track: the picture of each range is scaled by its `scale`, which
    /// multiplies the clip's own scale and keeps its position and rotation. Clips are split at the
    /// range edges. An edge that would leave a piece shorter than 0.3 s, or shorter than a
    /// transition, animation or fade the piece carries, moves to the clip's edge. Clips with
    /// keyframes are left alone and listed in the outcome's `skipped`. Ranges must not overlap.
    ZoomRanges {
        ranges: Vec<ZoomRange>,
    },
    /// A slow camera move on video and image clips, written as two keyframes on a smooth curve
    /// from the clip's own transform, so they stay editable. The zoom centres on the middle of the
    /// Reels and TikTok safe area on vertical canvases, else on the canvas centre, so what is
    /// framed there stays put. `clip_id` moves one clip on any track, over the part of it inside
    /// `range` or its whole length; without it every main-track video and image clip under
    /// `range` moves, as one continuous motion. Clips with keyframes are left alone and listed in
    /// the outcome's `skipped`.
    #[cfg_attr(feature = "ts", ts(optional_fields = nullable))]
    ApplyMotion {
        clip_id: Option<String>,
        range: Option<TimeRange>,
        kind: MotionKind,
        /// How far it zooms, as a fraction: 0.06 is subtle, 0.15 strong.
        strength: f64,
    },
    /// Sets the thumbnail of its format, replacing the one there.
    SetThumbnail {
        thumbnail: Thumbnail,
    },
    RemoveThumbnail {
        format: ThumbnailFormat,
    },
    /// Replaces every reel candidate.
    SetReelCandidates {
        candidates: Vec<ReelCandidate>,
    },
    /// Replaces the reel candidate with the same id.
    UpdateReelCandidate {
        candidate: ReelCandidate,
    },
    /// Replaces the video's chapters for YouTube; none removes them.
    SetChapters {
        chapters: Vec<Chapter>,
    },
}

/// A clip as it was copied, with the track it was on, which may be gone by the time it is pasted.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopiedClip {
    pub clip: Clip,
    pub track_id: String,
    /// Sound detached from a video is a video asset on an audio track, so the kind comes from the track.
    pub track_kind: TrackKind,
    #[serde(default)]
    pub keep_in_place: bool,
}

/// The `TextStyle` fields to change; null clears a field that may be empty.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextStylePatch {
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<String>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<String>>"))]
    pub font_family: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Without `fontWeight`, setting `bold` clears the weight, so the text turns bold or regular.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<u16>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<u16>>"))]
    pub font_weight: Option<Option<u16>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_color: Option<String>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<String>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<String>>"))]
    pub background: Option<Option<String>>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<f32>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<f32>>"))]
    pub max_width: Option<Option<f32>>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<String>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<String>>"))]
    pub highlight: Option<Option<String>>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<Keywords>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<Keywords>>"))]
    pub keywords: Option<Option<Keywords>>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<TextShadow>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<TextShadow>>"))]
    pub shadow: Option<Option<TextShadow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_case: Option<LetterCase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_spacing: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub box_radius: Option<f32>,
    #[serde(default, with = "present", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Option<u8>>"))]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Option<u8>>"))]
    pub max_lines: Option<Option<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(skip))]
    #[cfg_attr(feature = "schema", schemars(skip))]
    pub even_lines: Option<bool>,
}

/// The `Transform` fields to change.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(optional_fields))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransformPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
}

mod caption_color;
mod speech_cuts;
mod translation_place;
pub use translation_place::translation_y;

/// Tells a field given as null (`Some(None)`) from one left out (`None`).
mod present {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, T: Serialize>(value: &Option<Option<T>>, s: S) -> Result<S::Ok, S::Error> {
        value.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
        Option::deserialize(d).map(Some)
    }
}

impl TextStylePatch {
    pub fn apply(&self, style: &mut TextStyle) {
        fn set<T: Clone>(field: &mut T, value: &Option<T>) {
            if let Some(value) = value {
                *field = value.clone();
            }
        }
        set(&mut style.font_family, &self.font_family);
        set(&mut style.font_size, &self.font_size);
        set(&mut style.color, &self.color);
        set(&mut style.bold, &self.bold);
        if self.bold.is_some() && self.font_weight.is_none() {
            style.font_weight = None;
        }
        set(&mut style.font_weight, &self.font_weight);
        set(&mut style.stroke_width, &self.stroke_width);
        set(&mut style.stroke_color, &self.stroke_color);
        set(&mut style.background, &self.background);
        set(&mut style.max_width, &self.max_width);
        set(&mut style.highlight, &self.highlight);
        set(&mut style.keywords, &self.keywords);
        set(&mut style.shadow, &self.shadow);
        set(&mut style.letter_case, &self.letter_case);
        set(&mut style.letter_spacing, &self.letter_spacing);
        set(&mut style.line_spacing, &self.line_spacing);
        set(&mut style.align, &self.align);
        set(&mut style.box_radius, &self.box_radius);
        set(&mut style.max_lines, &self.max_lines);
        set(&mut style.even_lines, &self.even_lines);
    }
}

impl TransformPatch {
    fn apply(&self, transform: &mut Transform) {
        let fields = [
            (&mut transform.x, self.x),
            (&mut transform.y, self.y),
            (&mut transform.scale, self.scale),
            (&mut transform.rotation, self.rotation),
            (&mut transform.opacity, self.opacity),
        ];
        for (field, value) in fields {
            if let Some(value) = value {
                *field = value;
            }
        }
    }
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TrackSide {
    Above,
    Below,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MotionKind {
    /// Zooms in.
    PushIn,
    /// Starts zoomed in and ends on the clip's own framing.
    PullOut,
    /// Zooms in while drifting to the right.
    KenBurns,
}

/// Motion strengths an `ApplyMotion` may have.
pub const MOTION_STRENGTHS: std::ops::RangeInclusive<f64> = 0.02..=0.5;

/// The canvas point a motion zooms about, as the transform's fractions of the canvas from its
/// centre: the middle of the safe area on vertical canvases, else the centre. Ken Burns zooms
/// about the right edge of that area, so the picture drifts right as it grows.
fn motion_centre(canvas: &Canvas, kind: MotionKind) -> (f32, f32) {
    let (w, h) = (canvas.width as f32, canvas.height as f32);
    let (left, top, right, bottom) =
        canvas.safe_area().map_or((0.0, 0.0, w, h), |area| (area.left, area.top, area.right, area.bottom));
    let x = if kind == MotionKind::KenBurns { right } else { (left + right) / 2.0 };
    (x / w - 0.5, (top + bottom) / 2.0 / h - 0.5)
}

/// A punch-in over the timeline range `[start_us, end_us)`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ZoomRange {
    pub start_us: i64,
    pub end_us: i64,
    /// Multiplies the clip's scale; 1.15–1.3 is a subtle punch-in.
    pub scale: f64,
}

/// Zoom factors a range may have.
pub const ZOOM_SCALES: std::ops::RangeInclusive<f64> = 0.25..=4.0;
/// The shortest piece a zoom leaves of a clip, so it never flashes for a few frames.
pub const MIN_ZOOM_PIECE_US: i64 = 300_000;

/// Timeline range `[start_us, end_us)`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TimeRange {
    pub start_us: i64,
    pub end_us: i64,
}

/// A timeline range a transcript cut takes out, and why.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpeechCutRange {
    pub start_us: i64,
    pub end_us: i64,
    pub kind: CutKind,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AnimationSlot {
    In,
    Out,
}

#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditOutcome {
    /// Clips the UI should select after the edit, e.g. a newly added clip.
    pub select: Vec<String>,
    /// Clip ids that exist after the edit but not before (including split halves).
    pub created: Vec<String>,
    /// Clip ids that existed before the edit but not after.
    pub removed: Vec<String>,
    /// Clips the edit left alone on purpose, such as clips with keyframes inside a zoom range.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

/// A template within what a project keeps: a name, up to 16 summaries of a line each and its text within the limit.
pub fn check_template(template: &ProjectTemplate) -> Result<()> {
    use crate::model::{MAX_TEMPLATE_CHARS, MAX_TEMPLATE_NAME_CHARS, MAX_TEMPLATE_SUMMARIES};
    let name = template.name.chars().count();
    ensure!(
        name > 0 && name <= MAX_TEMPLATE_NAME_CHARS && !template.name.contains(['\n', '\r']),
        "The template's name needs 1 to {MAX_TEMPLATE_NAME_CHARS} characters on one line"
    );
    ensure!(
        template.summaries.len() <= MAX_TEMPLATE_SUMMARIES
            && template.summaries.iter().all(|s| s.chars().count() <= 200 && !s.contains('\n')),
        "A template keeps up to {MAX_TEMPLATE_SUMMARIES} summaries of a line each"
    );
    let chars = template.text.chars().count();
    ensure!(
        !template.text.trim().is_empty() && chars <= MAX_TEMPLATE_CHARS,
        "The template has {chars} characters; it needs some and at most {MAX_TEMPLATE_CHARS}"
    );
    Ok(())
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..12].to_string()
}

fn track_kind_for(asset: &Asset) -> TrackKind {
    match asset.kind {
        AssetKind::Audio => TrackKind::Audio,
        AssetKind::Video | AssetKind::Image => TrackKind::Video,
    }
}

fn min_duration(project: &Project) -> i64 {
    project.frame_duration_us().ceil() as i64
}

/// Music and sound files keep playing across cuts of the main track; everything else follows them.
pub fn stays_in_place(track: &Track) -> bool {
    track.keep_in_place && track.kind == TrackKind::Audio
}

/// A new clip's media: the whole file, or the part the user chose, at full volume and speed.
pub fn media(asset: &Asset, transform: Transform, shape: Option<Shape>) -> ClipContent {
    ClipContent::Media {
        asset_id: asset.id.clone(),
        source_in_us: source_span(asset).0,
        volume: 1.0,
        transform,
        speed: 1.0,
        keep_pitch: false,
        adjust: Adjust::default(),
        fade_in_us: 0,
        fade_out_us: 0,
        clean_voice: false,
        dereverb: 0.0,
        normalize: false,
        leveler: 0.0,
        shape,
        duck_db: 0.0,
        mono: Mono::Off,
        background: Default::default(),
        eye_contact: false,
        chroma_key: Default::default(),
        log: Default::default(),
        lut: Default::default(),
        reverse: false,
        ramp: Vec::new(),
    }
}

/// The longer side of a picture in picture, as a share of the canvas's shorter side.
const PIP_SIZE: f32 = 0.45;
/// The longer side of a new sticker, as a share of the canvas's shorter side.
const STICKER_SIZE: f32 = 0.3;
/// Gap to the canvas edges where no safe area applies, as a share of the canvas's shorter side.
const PIP_MARGIN: f32 = 0.04;
const PIP_RADIUS: f32 = 0.15;
const PIP_SHADOW: f32 = 0.5;

/// The asset scaled down into the top right corner: inside the safe area on vertical videos, a small gap
/// from the edges on the others.
fn picture_in_picture(canvas: &Canvas, asset: &Asset) -> Transform {
    let (cw, ch) = (canvas.width as f32, canvas.height as f32);
    let fit = (cw / asset.width as f32).min(ch / asset.height as f32);
    let (w, h) = (asset.width as f32 * fit, asset.height as f32 * fit);
    let scale = PIP_SIZE * cw.min(ch) / w.max(h);
    let margin = PIP_MARGIN * cw.min(ch);
    let (right, top) = canvas.safe_area().map_or((cw - margin, margin), |area| (area.right, area.top));
    Transform {
        x: (right - w * scale / 2.0) / cw - 0.5,
        y: (top + h * scale / 2.0) / ch - 0.5,
        scale,
        ..Transform::default()
    }
}

fn is_pip_window(shape: &Option<Shape>) -> bool {
    shape.as_ref().is_some_and(|s| (s.radius, s.shadow) == (PIP_RADIUS, PIP_SHADOW))
}

/// The rounded corners and soft shadow of a picture in picture on its window, or plain edges on the clip under it;
/// a border stays as it was.
fn pip_shape(shape: Option<Shape>, window: bool) -> Option<Shape> {
    let (radius, shadow) = if window { (PIP_RADIUS, PIP_SHADOW) } else { (0.0, 0.0) };
    Some(Shape { radius, shadow, ..shape.unwrap_or_default() }).filter(|s| *s != Shape::default())
}

/// Over the video: filling the canvas when the picture is at least as large as it both ways, so filling only
/// shrinks it; a smaller picture is fitted, as filling would blow it up past its own pixels.
fn overlay_transform(canvas: &Canvas, asset: &Asset) -> Transform {
    if asset.width < canvas.width || asset.height < canvas.height {
        return Transform::default();
    }
    let (sx, sy) = (canvas.width as f32 / asset.width as f32, canvas.height as f32 / asset.height as f32);
    // Rounded as the inspector's Fill is, so the inspector shows Fill as chosen.
    Transform { scale: (sx.max(sy) / sx.min(sy) * 1000.0).round() / 1000.0, ..Transform::default() }
}

/// Where a new clip of the asset starts reading and how much it reads: the part the user chose, or
/// the whole file.
fn source_span(asset: &Asset) -> (i64, i64) {
    match asset.part {
        Some(part) if asset.kind != AssetKind::Image => (part.start_us, part.end_us - part.start_us),
        _ => (0, asset.duration_us),
    }
}

fn overlay_duration(asset: &Asset, duration_us: Option<i64>, min: i64) -> i64 {
    let (source_in, length) = source_span(asset);
    match (asset.kind, duration_us) {
        (AssetKind::Image, d) => d.unwrap_or(IMAGE_DURATION_US).max(min),
        (_, d) => d.unwrap_or(length).clamp(min, (asset.duration_us - source_in).max(min)),
    }
}

impl Project {
    fn find_clip(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(ti, t)| t.clips.iter().position(|c| c.id == id).map(|ci| (ti, ci)))
    }

    fn track_index(&self, id: &str) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }

    fn is_free(&self, track: usize, start: i64, end: i64, ignore: Option<&str>) -> bool {
        self.tracks[track]
            .clips
            .iter()
            .filter(|c| Some(c.id.as_str()) != ignore)
            .all(|c| end <= c.start_us || start >= c.end_us())
    }

    /// Audio tracks are listed top down; video and text tracks stack, the main track lowest.
    fn new_track_beside(&self, at: usize, side: TrackSide, kind: TrackKind) -> Result<usize> {
        let audio = kind == TrackKind::Audio;
        ensure!(
            (self.tracks[at].kind == TrackKind::Audio) == audio,
            "A new track for this clip goes beside {} track",
            if audio { "an audio" } else { "a video or text" }
        );
        Ok(match (side, audio) {
            (TrackSide::Above, false) | (TrackSide::Below, true) => at + 1,
            _ => {
                ensure!(at != 0, "Nothing goes below the main track");
                at
            }
        })
    }

    fn move_clips_onto(
        &mut self,
        ids: &[String],
        offset_us: i64,
        track_id: &str,
        side: Option<TrackSide>,
        out: &mut EditOutcome,
    ) -> Result<()> {
        let at = self.track_index(track_id).ok_or_else(|| anyhow!("Unknown track"))?;
        ensure!(
            side.is_some() || track_id != MAIN_TRACK,
            "The main track is magnetic; move clips onto it one at a time with moveClip"
        );
        let mut clips = Vec::new();
        let mut from = Vec::new();
        for id in ids {
            let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
            from.push((self.tracks[ti].kind, self.tracks[ti].keep_in_place, ti));
            clips.push(self.tracks[ti].clips.remove(ci));
        }
        let Some(&(kind, keep, first)) = from.first() else { return Ok(()) };
        ensure!(from.iter().all(|(k, ..)| *k == kind), "Only clips of one kind go onto one track");
        let moved_track = (first != 0 && from.iter().all(|f| f.2 == first) && self.tracks[first].clips.is_empty())
            .then(|| {
                let t = &self.tracks[first];
                (t.name.clone(), t.translation.clone(), t.muted, t.hidden)
            });
        clips.sort_by_key(|c| c.start_us);
        ensure!(
            clips.windows(2).all(|w| w[0].end_us() <= w[1].start_us),
            "These clips overlap in time, so they cannot go onto one track"
        );
        let offset = offset_us.max(-clips[0].start_us);
        for c in &mut clips {
            c.start_us += offset;
        }
        let target = match side {
            Some(side) => {
                let i = self.new_track_beside(at, side, kind)?;
                self.insert_track(i, kind, keep)
            }
            None => {
                ensure!(
                    self.tracks[at].kind == kind,
                    "These clips go onto a track of their kind, or a new track beside it with newTrack"
                );
                if clips.iter().all(|c| self.is_free(at, c.start_us, c.end_us(), None)) {
                    at
                } else {
                    self.insert_track(at + 1, kind, keep)
                }
            }
        };
        if let Some((name, translation, muted, hidden)) = moved_track.filter(|_| self.tracks[target].clips.is_empty()) {
            let t = &mut self.tracks[target];
            (t.name, t.translation, t.muted, t.hidden) = (name, translation, muted, hidden);
        }
        out.select.extend(clips.iter().map(|c| c.id.clone()));
        self.tracks[target].clips.extend(clips);
        Ok(())
    }

    fn insert_track(&mut self, at: usize, kind: TrackKind, keep_in_place: bool) -> usize {
        let name = match kind {
            TrackKind::Video => "Overlay",
            TrackKind::Audio => "Audio",
            TrackKind::Text => "Text",
        };
        let at = at.clamp(1, self.tracks.len());
        self.tracks.insert(
            at,
            Track {
                id: new_id(),
                kind,
                name: name.into(),
                muted: false,
                hidden: false,
                keep_in_place,
                clips: Vec::new(),
                translation: None,
            },
        );
        at
    }

    /// A track of `kind` free over [start, end) that is kept in place or not, creating one if needed. Pictures go
    /// under the titles shown then. Captions tracks only take generated captions, so regenerating them never removes a
    /// title.
    fn free_track(&mut self, kind: TrackKind, start: i64, end: i64, keep_in_place: bool) -> usize {
        let title = |&i: &usize| kind == TrackKind::Video && self.shows_title(i, start, end);
        let below = (1..self.tracks.len()).find(title).unwrap_or(self.tracks.len());
        let found = self.tracks[..below]
            .iter()
            .enumerate()
            .skip(1)
            .find(|(i, t)| {
                t.kind == kind
                    && !t.is_captions()
                    && t.keep_in_place == keep_in_place
                    && self.is_free(*i, start, end, None)
            })
            .map(|(i, _)| i);
        found.unwrap_or_else(|| {
            let at = match kind {
                TrackKind::Video => {
                    self.tracks[..below].iter().rposition(|t| t.kind == TrackKind::Video).unwrap_or(0) + 1
                }
                TrackKind::Audio | TrackKind::Text => self.tracks.len(),
            };
            self.insert_track(at, kind, keep_in_place)
        })
    }

    /// Whether track `i` has a title, not a caption, during [start, end).
    fn shows_title(&self, i: usize, start: i64, end: i64) -> bool {
        let track = &self.tracks[i];
        track.kind == TrackKind::Text && !track.is_captions() && !self.is_free(i, start, end, None)
    }

    /// A track for a sticker over [start, end): over the titles shown then, so what was added last is not hidden.
    fn sticker_track(&mut self, start: i64, end: i64) -> usize {
        let title = (1..self.tracks.len()).rev().find(|&i| self.shows_title(i, start, end));
        let Some(title) = title else { return self.free_track(TrackKind::Video, start, end, false) };
        let free = |&i: &usize| self.tracks[i].kind == TrackKind::Video && self.is_free(i, start, end, None);
        let found = (title + 1..self.tracks.len()).find(free);
        let top = self.tracks.iter().rposition(|t| t.kind == TrackKind::Video).unwrap_or(0).max(title);
        found.unwrap_or_else(|| self.insert_track(top + 1, TrackKind::Video, false))
    }

    /// Lays out main-track clips back to back. Existing clips keep their order; a clip
    /// that was moved or added goes before the first clip whose middle is past `start`.
    /// Returns where that clip starts and how long it is when clips follow it.
    fn pack_main(&mut self, moved: Option<(&str, i64)>) -> Option<(i64, i64)> {
        let main = self.track_index(MAIN_TRACK)?;
        let clips = &mut self.tracks[main].clips;
        let moved_clip = moved.and_then(|(id, _)| clips.iter().position(|c| c.id == id)).map(|i| clips.remove(i));
        clips.sort_by_key(|c| c.start_us);
        let mut followed = None;
        if let (Some(clip), Some((_, start))) = (moved_clip, moved) {
            let at = clips.iter().position(|c| c.start_us + c.duration_us / 2 > start).unwrap_or(clips.len());
            followed = (at < clips.len()).then_some(at);
            clips.insert(at, clip);
        }
        let mut t = 0;
        for c in clips.iter_mut() {
            c.start_us = t;
            t += c.duration_us;
        }
        followed.map(|i| (clips[i].start_us, clips[i].duration_us))
    }

    /// Splits a clip at `at_us` (strictly inside it), and its Stack copies with it, so they stay its copies, and
    /// returns the index of the second half.
    fn split_clip(&mut self, ti: usize, ci: usize, at_us: i64) -> usize {
        let clip = &self.tracks[ti].clips[ci];
        let copies: Vec<(usize, usize)> = (ti + 1..self.tracks.len())
            .filter(|&tj| self.tracks[tj].kind == TrackKind::Video)
            .flat_map(|tj| {
                let found = self.tracks[tj].clips.iter().position(|c| crate::layout::is_copy(c, clip));
                found.map(|cj| (tj, cj))
            })
            .collect();
        for (tj, cj) in copies {
            self.split_one(tj, cj, at_us);
        }
        self.split_one(ti, ci, at_us)
    }

    fn split_one(&mut self, ti: usize, ci: usize, at_us: i64) -> usize {
        let clip = &mut self.tracks[ti].clips[ci];
        let offset = at_us - clip.start_us;
        let mut second = clip.clone();
        second.id = new_id();
        second.start_us = at_us;
        second.duration_us = clip.end_us() - at_us;
        let parts = crate::retime::Retime::of(clip)
            .filter(|map| map.is_retimed())
            .map(|map| (map.part(0, offset), map.part(offset, clip.duration_us)));
        if let ClipContent::Media { source_in_us, speed, ramp, fade_in_us, .. } = &mut second.content {
            match &parts {
                Some((_, (src, sp, rp))) => (*source_in_us, *speed, *ramp) = (*src, *sp, rp.clone()),
                None => *source_in_us += (offset as f64 * *speed as f64).round() as i64,
            }
            *fade_in_us = 0;
        }
        if let (Some(((src, sp, rp), _)), ClipContent::Media { source_in_us, speed, ramp, .. }) =
            (parts, &mut clip.content)
        {
            (*source_in_us, *speed, *ramp) = (src, sp, rp);
        }
        // The first half keeps the entry animation and fade, the second the exit ones.
        if let ClipContent::Media { fade_out_us, .. } = &mut clip.content {
            *fade_out_us = 0;
        }
        clip.anim_out = None;
        second.anim_in = None;
        second.anim_loop = second.anim_loop.map(|looped| looped.later(offset));
        second.transition_in = None;
        for k in &mut second.keyframes {
            k.t_us -= offset;
        }
        shift_words(&mut second, offset);
        if let ClipContent::Graphic { offset_us, .. } = &mut second.content {
            *offset_us += offset;
        }
        clip.duration_us = offset;
        self.tracks[ti].clips.insert(ci + 1, second);
        ci + 1
    }

    /// Removes `range` from one track: clips are cut at its edges, the inside goes, later
    /// clips move left. Pieces shorter than `min` are dropped rather than kept as slivers.
    fn ripple_delete_track(&mut self, ti: usize, range: TimeRange, min: i64) {
        // Backwards, so a caption split in two leaves the clips still to visit where they were.
        for ci in (0..self.tracks[ti].clips.len()).rev() {
            let c = &self.tracks[ti].clips[ci];
            if !matches!(c.content, ClipContent::Text { .. })
                || c.end_us() <= range.start_us
                || range.end_us <= c.start_us
            {
                continue;
            }
            let (from, to) = (range.start_us - c.start_us, range.end_us - c.start_us);
            let inside = 0 < from && to < c.duration_us;
            let longer_before = from >= c.duration_us - to;
            match heard_sides(c, from, to) {
                // A generated caption shows only the words still heard; with none left, it goes.
                Some((before, after)) if before.is_empty() && after.is_empty() => {
                    self.tracks[ti].clips[ci].duration_us = 0
                }
                Some((before, after)) if inside && !before.is_empty() && !after.is_empty() => {
                    self.split_words(ti, ci, range.end_us, before);
                }
                Some((before, after)) => {
                    let keep_before = !before.is_empty();
                    set_words(&mut self.tracks[ti].clips[ci], [before, after].concat());
                    if inside {
                        keep_side(&mut self.tracks[ti].clips[ci], keep_before, range);
                    }
                }
                // Splitting other text would show its whole text twice; it keeps only the longer side.
                None if inside => keep_side(&mut self.tracks[ti].clips[ci], longer_before, range),
                None => {}
            }
        }
        for clip in &mut self.tracks[ti].clips {
            cut_graphic(clip, range);
        }
        for at in [range.start_us, range.end_us] {
            let crosses =
                |c: &Clip| c.start_us < at && at < c.end_us() && !matches!(c.content, ClipContent::Graphic { .. });
            if let Some(ci) = self.tracks[ti].clips.iter().position(crosses) {
                self.split_one(ti, ci, at);
            }
        }
        let length = range.end_us - range.start_us;
        let clips = &mut self.tracks[ti].clips;
        clips.retain(|c| !(c.start_us >= range.start_us && c.end_us() <= range.end_us) && c.duration_us >= min);
        for c in clips.iter_mut().filter(|c| c.start_us >= range.end_us) {
            c.start_us -= length;
        }
    }

    fn delete_clips(&mut self, gone: impl Fn(&Clip) -> bool, min: i64) {
        let cuts: Vec<(i64, i64)> = self
            .track_index(MAIN_TRACK)
            .map(|ti| &self.tracks[ti].clips)
            .into_iter()
            .flatten()
            .filter(|c| gone(c))
            .map(|c| (c.start_us, c.duration_us))
            .collect();
        for t in &mut self.tracks {
            t.clips.retain(|c| !gone(c));
        }
        // The main track closes the gap, so the other tracks lose that time too and captions and
        // overlays stay over the same picture, as when trimming. Later cuts first keep earlier ones valid.
        for (start, duration) in cuts.into_iter().rev() {
            self.ripple_others(start, -duration, min);
        }
    }

    fn follows_main(&self, ti: usize) -> bool {
        let track = &self.tracks[ti];
        !self.unlinked && track.id != MAIN_TRACK && !stays_in_place(track)
    }

    /// Moves the time from `at` on by `delta` on every track that follows the main track: a negative
    /// `delta` cuts `at..at - delta` out of them, a positive one opens that much time at `at`.
    fn ripple_others(&mut self, at: i64, delta: i64, min: i64) {
        if delta == 0 {
            return;
        }
        for thumbnail in self.thumbnails.iter_mut().filter(|t| t.time_us >= at) {
            thumbnail.time_us = (thumbnail.time_us + delta).max(at);
        }
        for ti in 0..self.tracks.len() {
            if !self.follows_main(ti) {
                continue;
            }
            if delta < 0 {
                self.ripple_delete_track(ti, TimeRange { start_us: at, end_us: at - delta }, min);
            } else {
                self.open_track(ti, at, delta);
            }
        }
    }

    /// Splits a generated caption at `at`: the first part says `before`, the second the words heard from there on.
    fn split_words(&mut self, ti: usize, ci: usize, at: i64, before: Vec<CaptionWord>) -> usize {
        let second = self.split_clip(ti, ci, at);
        let clips = &mut self.tracks[ti].clips;
        if let Some((_, after)) = heard_sides(&clips[second], 0, 0) {
            set_words(&mut clips[second], after);
        }
        set_words(&mut clips[ci], before);
        second
    }

    /// Opens `delta` of time at `at` on one track: later clips move along, and a clip across the edge opens there too:
    /// video, sound and a caption split, the caption between its words; other text and images grow rather than
    /// showing twice.
    fn open_track(&mut self, ti: usize, at: i64, delta: i64) {
        let across = self.tracks[ti].clips.iter().position(|c| c.start_us < at && at < c.end_us());
        for c in self.tracks[ti].clips.iter_mut().filter(|c| c.start_us >= at) {
            c.start_us += delta;
        }
        let Some(ci) = across else { return };
        let still = self.source_limit(&self.tracks[ti].clips[ci]).is_none();
        let clip = &mut self.tracks[ti].clips[ci];
        match heard_sides(clip, at - clip.start_us, at - clip.start_us) {
            Some((before, _)) if before.is_empty() => clip.start_us += delta,
            Some((_, after)) if after.is_empty() => {}
            None if still => {
                let offset = at - clip.start_us;
                for k in clip.keyframes.iter_mut().filter(|k| k.t_us >= offset) {
                    k.t_us += delta;
                }
                clip.duration_us += delta;
                if let ClipContent::Graphic { scene, cues, scene_us, offset_us, .. } = &mut clip.content {
                    crate::graphics::shift_scene(scene, cues, *offset_us + offset, delta);
                    *scene_us += delta;
                }
            }
            sides => {
                let second = match sides {
                    Some((before, _)) => self.split_words(ti, ci, at, before),
                    None => self.split_clip(ti, ci, at),
                };
                self.tracks[ti].clips[second].start_us += delta;
            }
        }
    }

    /// Keeps every track that follows the main track over the same picture after `old`, a main-track clip, played at
    /// another speed: what lies over it moves and stretches with the frames under it, what follows it moves by the
    /// change in length. What plays the same moments of its file with it, as its detached sound or a Stack copy does,
    /// plays as it now does; other video and sound over it play faster or slower by as much as their time changes, so
    /// they keep their part of their file.
    fn retime_others(&mut self, old: &Clip) -> Result<()> {
        let Some((ti, ci)) = self.find_clip(&old.id) else { return Ok(()) };
        let new = self.tracks[ti].clips[ci].clone();
        let (Some(was), Some(plays), ClipContent::Media { source_in_us, speed, ramp, reverse, keep_pitch, .. }) =
            (crate::retime::Retime::of(old), crate::retime::Retime::of(&new), &new.content)
        else {
            return Ok(());
        };
        let ClipContent::Media { source_in_us: was_in, speed: was_speed, ramp: was_ramp, reverse: was_reverse, .. } =
            &old.content
        else {
            return Ok(());
        };
        if (new.duration_us, source_in_us, speed, ramp, reverse)
            == (old.duration_us, was_in, was_speed, was_ramp, was_reverse)
        {
            return Ok(());
        }
        // Mapped in the old direction, so a clip turned backwards in the same edit keeps what is over it in order.
        let now = crate::retime::Retime::new(*source_in_us, new.duration_us, *speed, was.reverse(), ramp);
        let (start, end, delta) = (old.start_us, old.end_us(), new.duration_us - old.duration_us);
        // How long the clip now plays before UpdateClip rounded it down to whole microseconds, or held it at one frame.
        let length = (old.duration_us as f64 * *was_speed as f64 / *speed as f64).max(new.duration_us as f64);
        let place = |t: i64| match t {
            _ if t <= start => t as f64,
            _ if t >= end => (t - end + start) as f64 + length,
            _ => start as f64 + now.offset_of(was.source_at((t - start) as f64)).clamp(0.0, length),
        };
        let at = |t: i64| match t {
            _ if t >= end => t + delta,
            _ => (place(t).round() as i64).min(start + new.duration_us),
        };
        let kept = matches!(old.content, ClipContent::Media { keep_pitch, .. } if keep_pitch);
        for thumbnail in &mut self.thumbnails {
            thumbnail.time_us = at(thumbnail.time_us);
        }
        for tj in 0..self.tracks.len() {
            if !self.follows_main(tj) {
                continue;
            }
            // Cut at the clip's edges, sound detached before either was split has a piece that plays with it alone.
            for edge in [start, end] {
                let clips = &self.tracks[tj].clips;
                if let Some(cj) = clips.iter().position(|c| c.start_us < edge && edge < c.end_us() && in_step(c, old)) {
                    self.split_one(tj, cj, edge);
                }
            }
            for cj in 0..self.tracks[tj].clips.len() {
                let clip = &self.tracks[tj].clips[cj];
                if clip.end_us() <= start {
                    continue;
                }
                if clip.start_us >= end {
                    self.tracks[tj].clips[cj].start_us += delta;
                    continue;
                }
                let (from, to) = (at(clip.start_us), at(clip.end_us()));
                let duration = (to - from).max(1);
                let (follows, timed) = (in_step(clip, old), self.source_limit(clip).is_some());
                // From the times before rounding, so 1x over a clip made 10x faster plays at 10x, not 10.00001x.
                let factor = clip.duration_us as f64 / (place(clip.end_us()) - place(clip.start_us)).max(1.0);
                if !follows
                    && timed
                    && let ClipContent::Media { asset_id, speed: sp, ramp: rp, .. } = &clip.content
                    && *sp > 0.0
                {
                    let speeds = rp.iter().map(|p| p.speed).chain([*sp]).map(|x| x as f64 * factor);
                    let (slowest, fastest) = speeds.fold((f64::MAX, 0.0_f64), |(a, b), x| (a.min(x), b.max(x)));
                    // Only rounding is let through: a clamp drops at most a 100 000th of its part of the file.
                    let (min, max) = (MIN_SPEED as f64 * (1.0 - 1e-5), MAX_SPEED as f64 * (1.0 + 1e-5));
                    let how = match fastest > max {
                        true => format!("faster than {MAX_SPEED}x"),
                        false => format!("slower than {MIN_SPEED}x"),
                    };
                    ensure!(
                        slowest >= min && fastest <= max,
                        "{} over this clip would have to play {how} to stay over the same picture; trim it or change its speed first",
                        self.asset(asset_id).map_or("A clip", |a| a.name.as_str())
                    );
                }
                let clip = &mut self.tracks[tj].clips[cj];
                let (was_at, was_end) = (clip.start_us, clip.end_us());
                for k in &mut clip.keyframes {
                    k.t_us = at(was_at + k.t_us) - from;
                }
                clip.keyframes.dedup_by_key(|k| k.t_us);
                match &mut clip.content {
                    ClipContent::Text { words, .. } => {
                        for w in words {
                            (w.start_us, w.end_us) = (at(was_at + w.start_us) - from, at(was_at + w.end_us) - from);
                        }
                    }
                    // Its piece of the clip's new timing; all of it when it lies under the whole clip, so a Stack copy
                    // stays a copy.
                    ClipContent::Media {
                        source_in_us: src, speed: sp, ramp: rp, reverse: rv, keep_pitch: kp, ..
                    } if follows => {
                        (*src, *sp, *rp) = if (from, to) == (start, new.end_us()) {
                            (*source_in_us, *speed, ramp.clone())
                        } else {
                            let (s, x, r) = plays.part(from - start, to - start);
                            (s.max(0), x, r)
                        };
                        *rv = *reverse;
                        if *kp == kept {
                            *kp = *keep_pitch;
                        }
                    }
                    ClipContent::Media { speed: sp, ramp: rp, keep_pitch: kp, .. } if timed && factor != 1.0 => {
                        if *sp == 1.0 {
                            *kp = true;
                        }
                        *sp = ((*sp as f64 * factor) as f32).clamp(MIN_SPEED, MAX_SPEED);
                        for p in rp.iter_mut() {
                            p.speed = ((p.speed as f64 * factor) as f32).clamp(MIN_SPEED, MAX_SPEED);
                        }
                    }
                    ClipContent::Graphic { scene_us, offset_us, .. } => {
                        crate::graphics::retime_edges(scene_us, offset_us, (was_at, was_end), (from, from + duration));
                    }
                    ClipContent::Media { .. } | ClipContent::Adjustment { .. } | ClipContent::Shape { .. } => {}
                }
                clip.start_us = from;
                clip.duration_us = duration;
            }
        }
        Ok(())
    }

    /// Ties a graphic's cues to the words they name and checks the graphic.
    fn settle_graphic(&self, clip: &mut Clip) -> Result<()> {
        crate::graphics::settle_cues(self, clip);
        // A Nuzky from before 3D or colour fields then says it is too old instead of naming a field it does not know.
        let format = if crate::graphics::has_fields(clip) {
            Some(crate::graphics::API)
        } else {
            crate::graphics::has_three(clip).then_some(crate::graphics::THREE_API)
        };
        if let (Some(format), ClipContent::Graphic { scene, .. }) = (format, &mut clip.content) {
            scene["api"] = format.into();
        }
        let parts = crate::graphics::Parts::of(clip).expect("a graphic");
        crate::graphics::check(self, parts, clip.duration_us).map_err(|why| anyhow!("GRAPHIC_BROKEN: {why}"))
    }

    /// Source length a media clip may read, or `None` for images, freeze frames and text, which have no end.
    fn source_limit(&self, clip: &Clip) -> Option<i64> {
        match &clip.content {
            ClipContent::Media { .. } if clip.is_freeze() => None,
            ClipContent::Media { asset_id, .. } => {
                self.asset(asset_id).filter(|a| a.kind != AssetKind::Image).map(|a| a.duration_us)
            }
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => None,
        }
    }

    fn caption_track(&mut self, track_id: &str) -> Result<usize> {
        self.track_index(track_id)
            .filter(|&i| self.tracks[i].is_captions())
            .ok_or_else(|| anyhow!("Unknown captions track: replaceCaptions needs a text track named Captions"))
    }

    /// Revalidate fades and both sides of transitions after duration or adjacency changes.
    fn clamp_timing_windows(&mut self) {
        for track in &mut self.tracks {
            let mut previous_duration = None;
            for clip in &mut track.clips {
                if let ClipContent::Media { fade_in_us, fade_out_us, .. } = &mut clip.content {
                    let half = clip.duration_us.max(0) / 2;
                    *fade_in_us = (*fade_in_us).clamp(0, half);
                    *fade_out_us = (*fade_out_us).clamp(0, half);
                }
                if track.id == MAIN_TRACK
                    && let (Some(previous), Some(transition)) = (previous_duration, &mut clip.transition_in)
                {
                    transition.duration_us =
                        transition.duration_us.min(MAX_TRANSITION_US).min(previous).min(clip.duration_us);
                }
                previous_duration = Some(clip.duration_us);
            }
        }
    }

    fn tidy(&mut self) {
        self.tracks.retain(|t| t.id == MAIN_TRACK || !t.clips.is_empty());
        for t in &mut self.tracks {
            t.clips.sort_by_key(|c| c.start_us);
        }
    }

    /// Applies one edit. On error the project may be partly changed; `Editor::apply`
    /// restores it, so callers that need atomic edits go through the editor.
    pub fn apply(&mut self, cmd: EditCmd) -> Result<EditOutcome> {
        let mut out = EditOutcome::default();
        let mut moved: Option<(String, i64)> = None;
        let moving = matches!(cmd, EditCmd::MoveClip { .. });
        let colours = matches!(
            cmd,
            EditCmd::AddCaptions { .. }
                | EditCmd::ReplaceCaptions { .. }
                | EditCmd::AddGraphic { .. }
                | EditCmd::UpdateGraphic { .. }
        );
        match cmd {
            EditCmd::AddAssets { .. }
            | EditCmd::RemoveAsset { .. }
            | EditCmd::AddClip { .. }
            | EditCmd::AddPictureInPicture { .. }
            | EditCmd::AddOverlay { .. }
            | EditCmd::AddSticker { .. }
            | EditCmd::AddText { .. }
            | EditCmd::AddShape { .. }
            | EditCmd::AddGraphic { .. }
            | EditCmd::UpdateGraphic { .. }
            | EditCmd::AddAdjustment { .. }
            | EditCmd::DetachAudio { .. }
            | EditCmd::ReplaceClip { .. } => self.apply_media(cmd, &mut out, &mut moved)?,
            EditCmd::RelinkAssets { assets } => {
                for asset in assets {
                    self.relink(asset)?;
                }
            }
            EditCmd::MoveClip { .. }
            | EditCmd::MoveClips { .. }
            | EditCmd::TrimClip { .. }
            | EditCmd::SplitClip { .. }
            | EditCmd::FreezeFrame { .. }
            | EditCmd::DeleteClips { .. }
            | EditCmd::DuplicateClip { .. }
            | EditCmd::DuplicateAsLayer { .. } => self.apply_placement(cmd, &mut out, &mut moved)?,
            EditCmd::UpdateClip { .. }
            | EditCmd::SetAnimation { .. }
            | EditCmd::SetLoop { .. }
            | EditCmd::SetTransition { .. }
            | EditCmd::SetKeyframes { .. }
            | EditCmd::SetEffects { .. } => self.apply_clip(cmd)?,
            EditCmd::UpdateTrack { .. }
            | EditCmd::SetCanvas { .. }
            | EditCmd::RenameProject { .. }
            | EditCmd::SetScript { .. }
            | EditCmd::SetTemplate { .. }
            | EditCmd::LinkTracks { .. } => self.apply_tracks(cmd)?,
            EditCmd::AddCaptions { .. }
            | EditCmd::ReplaceCaptions { .. }
            | EditCmd::RippleDeleteRanges { .. }
            | EditCmd::CutSpeech { .. } => self.apply_captions(cmd, &mut out)?,
            EditCmd::RestoreSpeechCuts { ids } => self.restore_speech_cuts(&ids, &mut out)?,
            EditCmd::SpeedUpRanges { ranges, speed, keep_track_ids } => {
                let kept = self.kept_tracks(keep_track_ids.as_deref())?;
                self.speed_up_ranges(ranges, speed, &kept)?
            }
            EditCmd::PasteClips { clips, at_us } => self.paste_clips(clips, at_us, &mut out)?,
            EditCmd::SplitScreen { clip_ids, layout } => self.split_screen(&clip_ids, layout)?,
            EditCmd::SetLayout { width, height, clip_ids, layout } => {
                self.set_layout(width, height, clip_ids.as_deref(), layout)?
            }
            EditCmd::ReplaceMainClips { clips } => self.replace_main_clips(clips)?,
            EditCmd::PasteAttributes { source, clip_ids } => self.paste_attributes(source, clip_ids, &mut out)?,
            EditCmd::RestyleTrack { track_id, style, transform } => {
                self.restyle_track(&track_id, style, transform, &mut out)?
            }
            EditCmd::CorrectWords { corrections } => self.correct_words(corrections)?,
            EditCmd::MarkKeyWord { clip_id, word, marked } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let ClipContent::Text { text, words, .. } = &mut self.tracks[ti].clips[ci].content else {
                    bail!("Only a caption's words can be key words")
                };
                ensure!(word < words.len(), "The caption has {} words, so it has no word {word}", words.len());
                ensure!(
                    word_ranges(text, words).is_some(),
                    "Words were added to or removed from this caption by hand, so it shows no key words; build the captions again first"
                );
                words[word].marked = marked;
            }
            EditCmd::ZoomRanges { ranges } => self.zoom_ranges(ranges, &mut out)?,
            EditCmd::ApplyMotion { clip_id, range, kind, strength } => {
                self.apply_motion(clip_id, range, kind, strength, &mut out)?
            }
            EditCmd::SetThumbnail { thumbnail } => {
                self.thumbnails.retain(|t| t.format != thumbnail.format);
                self.thumbnails.push(thumbnail);
                self.thumbnails.sort_by_key(|t| t.format as u8);
            }
            EditCmd::RemoveThumbnail { format } => self.thumbnails.retain(|t| t.format != format),
            EditCmd::SetReelCandidates { candidates } => {
                self.reel_candidates = candidates;
                self.reel_candidates.sort_by_key(|c| c.start_us);
            }
            EditCmd::UpdateReelCandidate { candidate } => {
                let slot = self
                    .reel_candidates
                    .iter_mut()
                    .find(|c| c.id == candidate.id)
                    .ok_or_else(|| anyhow!("Unknown reel candidate"))?;
                *slot = candidate;
                self.reel_candidates.sort_by_key(|c| c.start_us);
            }
            EditCmd::SetChapters { chapters } => {
                self.chapters =
                    chapters.into_iter().map(|c| Chapter { title: c.title.trim().to_owned(), ..c }).collect()
            }
        }
        // A clip added in between main-track clips pushes the clips after it along, so the other tracks open the same
        // time there and captions and overlays stay over their picture, as when pasting. A moved clip does not: what
        // sits at its old time on the other tracks, such as its detached sound, can be its own.
        if let Some((at, duration)) = self.pack_main(moved.as_ref().map(|(id, s)| (id.as_str(), *s)))
            && !moving
        {
            self.ripple_others(at, duration, min_duration(self));
        }
        if colours {
            self.match_captions_to_graphics();
        }
        self.tidy();
        self.clamp_timing_windows();
        self.version = self.format();
        Ok(out)
    }

    fn add_overlay(
        &mut self,
        asset: &Asset,
        start_us: i64,
        duration: i64,
        transform: Transform,
        shape: Option<Shape>,
        out: &mut EditOutcome,
    ) {
        let start = start_us.max(0);
        let clip = Clip::new(new_id(), start, duration, media(asset, transform, shape));
        let track = self.free_track(TrackKind::Video, start, start + duration, false);
        out.select.push(clip.id.clone());
        self.tracks[track].clips.push(clip);
    }

    /// The media `file` names by its id, read from its new place. A name that was only the old file's name follows the
    /// file; one given at import, such as a YouTube video's title, stays.
    fn relink(&mut self, file: Asset) -> Result<()> {
        let old = self.asset(&file.id).ok_or_else(|| anyhow!("Unknown media"))?;
        let kind = |k: AssetKind| match k {
            AssetKind::Video => "a video",
            AssetKind::Audio => "a sound file",
            AssetKind::Image => "a picture",
        };
        ensure!(file.kind == old.kind, "{} is {} and {} was {}", file.name, kind(file.kind), old.name, kind(old.kind));
        ensure!(
            crate::audio::has_audio(&file) || !crate::audio::has_audio(old),
            "{} has no sound and {} had",
            file.name,
            old.name
        );
        if file.kind != AssetKind::Image {
            let frame = self.frame_duration_us().ceil();
            let kept = self.speech_cuts.iter().flat_map(|c| &c.tracks).flat_map(|t| &t.track.clips);
            let needed = self
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .chain(kept)
                .filter_map(|c| match &c.content {
                    ClipContent::Media { asset_id, source_in_us, speed, .. } if *asset_id == file.id => {
                        Some(if c.is_freeze() {
                            *source_in_us as f64 + 1.0
                        } else {
                            *source_in_us as f64 + (c.duration_us as f64 - frame) * *speed as f64
                        })
                    }
                    _ => None,
                })
                .chain(old.part.map(|p| p.end_us as f64))
                .fold(0.0, f64::max);
            ensure!(
                file.duration_us as f64 >= needed,
                "{} is {:.1} s and the clips of {} need {:.1} s of it",
                file.name,
                file.duration_us as f64 / 1e6,
                old.name,
                needed / 1e6
            );
        }
        let named_by_file =
            std::path::Path::new(&old.path).file_name().is_some_and(|n| n.to_string_lossy() == old.name);
        let asset = Asset {
            name: if named_by_file { file.name } else { old.name.clone() },
            credit: old.credit.clone(),
            part: old.part,
            ..file
        };
        if let Some(slot) = self.assets.iter_mut().find(|a| a.id == asset.id) {
            *slot = asset;
        }
        Ok(())
    }

    fn apply_media(&mut self, cmd: EditCmd, out: &mut EditOutcome, moved: &mut Option<(String, i64)>) -> Result<()> {
        let min = min_duration(self);
        match cmd {
            EditCmd::AddAssets { assets } => {
                for a in assets {
                    if self.asset(&a.id).is_none() {
                        self.assets.push(a);
                    }
                }
            }
            EditCmd::RemoveAsset { asset_id } => {
                self.assets.retain(|a| a.id != asset_id);
                self.delete_clips(
                    |c| match &c.content {
                        ClipContent::Media { asset_id: a, .. } => *a == asset_id,
                        ClipContent::Graphic { scene, .. } => crate::graphics::scene::images(scene).contains(&asset_id),
                        _ => false,
                    },
                    min,
                );
                for t in &mut self.tracks {
                    // An image behind a person goes with the image; the person stays.
                    for c in &mut t.clips {
                        if let ClipContent::Media { background, .. } = &mut c.content
                            && matches!(background, Background::Image { asset_id: a } if *a == asset_id)
                        {
                            *background = Background::None;
                        }
                    }
                }
                for t in &mut self.thumbnails {
                    if t.image.as_deref() == Some(asset_id.as_str()) {
                        t.image = None;
                    }
                    t.overlays.retain(|o| o.asset_id != asset_id);
                }
                // A cut that would bring the media back, or is found by it, cannot come back without it.
                self.speech_cuts.retain(|cut| {
                    let uses = |a: &String| *a == asset_id;
                    !cut.before.iter().chain(&cut.after).any(|e| uses(&e.asset_id))
                        && !cut.tracks.iter().flat_map(|t| &t.track.clips).any(|c| match &c.content {
                            ClipContent::Media { asset_id: a, background, .. } => {
                                uses(a) || matches!(background, Background::Image { asset_id: a } if uses(a))
                            }
                            ClipContent::Graphic { scene, .. } => {
                                crate::graphics::scene::images(scene).contains(&asset_id)
                            }
                            _ => false,
                        })
                });
            }
            EditCmd::AddClip { asset_id, start_us, track_id } => {
                let asset = self.asset(&asset_id).ok_or_else(|| anyhow!("Unknown media"))?.clone();
                let kind = track_kind_for(&asset);
                let keep = asset.kind == AssetKind::Audio;
                let duration =
                    if asset.kind == AssetKind::Image { IMAGE_DURATION_US } else { source_span(&asset).1.max(min) };
                let clip = Clip::new(new_id(), 0, duration, media(&asset, Transform::default(), None));
                out.select.push(clip.id.clone());
                let requested = track_id.and_then(|id| self.track_index(&id)).filter(|&i| self.tracks[i].kind == kind);
                let target = match (kind, requested) {
                    (_, Some(i)) => i,
                    (TrackKind::Video, None) => 0,
                    (_, None) => self.free_track(kind, start_us.unwrap_or(0), start_us.unwrap_or(0) + duration, keep),
                };
                let start = start_us.unwrap_or(if target == 0 { i64::MAX / 4 } else { 0 }).max(0);
                if target != 0 && !self.is_free(target, start, start + duration, None) {
                    let t = self.free_track(kind, start, start + duration, keep);
                    self.tracks[t].clips.push(Clip { start_us: start, ..clip });
                } else {
                    if target == 0 {
                        *moved = Some((clip.id.clone(), start));
                    }
                    self.tracks[target].clips.push(Clip { start_us: start, ..clip });
                }
            }
            EditCmd::AddPictureInPicture { asset_id, start_us, duration_us } => {
                let asset = self.asset(&asset_id).ok_or_else(|| anyhow!("Unknown media"))?.clone();
                ensure!(
                    asset.kind != AssetKind::Audio && asset.width > 0 && asset.height > 0,
                    "Only a video or an image can be a picture in picture"
                );
                let duration = overlay_duration(&asset, duration_us, min);
                let shape = Shape { radius: PIP_RADIUS, shadow: PIP_SHADOW, ..Shape::default() };
                self.add_overlay(
                    &asset,
                    start_us,
                    duration,
                    picture_in_picture(&self.canvas, &asset),
                    Some(shape),
                    out,
                );
            }
            EditCmd::AddOverlay { asset_id, start_us, duration_us } => {
                let asset = self.asset(&asset_id).ok_or_else(|| anyhow!("Unknown media"))?.clone();
                ensure!(
                    asset.kind != AssetKind::Audio && asset.width > 0 && asset.height > 0,
                    "Only a video or an image can go over the video"
                );
                let duration = overlay_duration(&asset, duration_us, min);
                self.add_overlay(&asset, start_us, duration, overlay_transform(&self.canvas, &asset), None, out);
            }
            EditCmd::AddSticker { asset_id, start_us, duration_us, transform } => {
                let asset = self.asset(&asset_id).ok_or_else(|| anyhow!("Unknown media"))?.clone();
                ensure!(
                    asset.kind != AssetKind::Audio && asset.width > 0 && asset.height > 0,
                    "Only a video or an image can be a sticker"
                );
                let duration = overlay_duration(&asset, duration_us, min);
                let transform = transform.unwrap_or_else(|| {
                    let (cw, ch) = (self.canvas.width as f32, self.canvas.height as f32);
                    let fit = (cw / asset.width as f32).min(ch / asset.height as f32);
                    Transform {
                        scale: STICKER_SIZE * cw.min(ch) / (asset.width.max(asset.height) as f32 * fit),
                        ..Transform::default()
                    }
                });
                let start = start_us.max(0);
                let track = self.sticker_track(start, start + duration);
                let clip = Clip::new(new_id(), start, duration, media(&asset, transform, None));
                out.select.push(clip.id.clone());
                self.tracks[track].clips.push(clip);
            }
            EditCmd::AddText { start_us, text, style } => {
                let start = start_us.max(0);
                let t = self.free_track(TrackKind::Text, start, start + TEXT_DURATION_US, false);
                let clip = Clip::new(
                    new_id(),
                    start,
                    TEXT_DURATION_US,
                    ClipContent::Text {
                        text,
                        style,
                        // Centred like CapCut; captions sit lower, so a hook title and captions do not collide.
                        transform: Transform::default(),
                        words: Vec::new(),
                    },
                );
                out.select.push(clip.id.clone());
                self.tracks[t].clips.push(clip);
            }
            EditCmd::AddShape { start_us, duration_us, kind, style, transform } => {
                let start = start_us.max(0);
                let duration = duration_us.unwrap_or(SHAPE_DURATION_US).max(min);
                let style =
                    style.map_or_else(|| ShapeStyle::new(kind, &self.canvas), |s| s.bounded(kind, &self.canvas));
                let content = ClipContent::Shape { kind, style, transform: transform.unwrap_or_default() };
                let clip = Clip::new(new_id(), start, duration, content);
                let track = self.free_track(TrackKind::Video, start, start + duration, false);
                out.select.push(clip.id.clone());
                self.tracks[track].clips.push(clip);
            }
            EditCmd::AddGraphic { start_us, duration_us, scene, values, cues, transform } => {
                let start = start_us.max(0);
                let duration = duration_us.unwrap_or(GRAPHIC_DURATION_US).max(min);
                let content = ClipContent::Graphic {
                    scene,
                    values: values.unwrap_or_default(),
                    cues: cues.unwrap_or_default(),
                    scene_us: duration,
                    offset_us: 0,
                    transform: transform.unwrap_or_default(),
                };
                let mut clip = Clip::new(new_id(), start, duration, content);
                self.settle_graphic(&mut clip)?;
                let track = self.free_track(TrackKind::Video, start, start + duration, false);
                out.select.push(clip.id.clone());
                self.tracks[track].clips.push(clip);
            }
            EditCmd::UpdateGraphic { clip_id, scene, set, values, cues } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let mut clip = self.tracks[ti].clips[ci].clone();
                let ClipContent::Graphic { scene: was, values: kept, cues: tied, .. } = &mut clip.content else {
                    bail!("Only a graphic has a scene");
                };
                let mut scene = scene.or_else(|| set.is_some().then(|| was.clone()));
                for (path, value) in set.into_iter().flatten() {
                    let scene = scene.as_mut().expect("the scene to change");
                    crate::graphics::scene::set(scene, &path, value)
                        .map_err(|why| anyhow!("GRAPHIC_BROKEN: set \"{path}\": {why}"))?;
                }
                if let Some(mut scene) = scene {
                    crate::graphics::keep_head(was, &mut scene);
                    crate::graphics::settle_values(was, &mut scene, kept);
                    kept.retain(|name, value| crate::graphics::scene::takes(&scene, name, value));
                    *was = scene;
                }
                kept.extend(values.unwrap_or_default());
                if let Some(cues) = cues {
                    *tied = cues;
                }
                self.settle_graphic(&mut clip)?;
                self.tracks[ti].clips[ci] = clip;
            }
            EditCmd::AddAdjustment { start_us, duration_us, adjust, effects } => {
                let effects = effects.unwrap_or_default();
                ensure!(effects.len() <= MAX_CLIP_EFFECTS, "A clip has at most {MAX_CLIP_EFFECTS} effects");
                let start = start_us.max(0);
                let duration = duration_us.unwrap_or(ADJUSTMENT_DURATION_US).max(min);
                // Above every video track, so it changes all of their pictures; text tracks stay above it.
                let top = self.tracks.iter().rposition(|t| t.kind == TrackKind::Video).unwrap_or(0);
                let track = if top > 0 && !self.tracks[top].hidden && self.is_free(top, start, start + duration, None) {
                    top
                } else {
                    let at = self.insert_track(top + 1, TrackKind::Video, false);
                    self.tracks[at].name = "Adjustment".into();
                    at
                };
                let content = ClipContent::Adjustment { adjust: adjust.unwrap_or_default(), lut: Lut::None };
                let clip = Clip { effects, ..Clip::new(new_id(), start, duration, content) };
                out.select.push(clip.id.clone());
                self.tracks[track].clips.push(clip);
            }
            EditCmd::DetachAudio { clip_id } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let clip = self.tracks[ti].clips[ci].clone();
                let ClipContent::Media { asset_id, volume, .. } = &clip.content else {
                    bail!("Only video clips have sound to detach")
                };
                if self.tracks[ti].kind != TrackKind::Video {
                    bail!("This clip is already sound on its own track");
                }
                let asset = self.asset(asset_id).ok_or_else(|| anyhow!("Unknown media"))?;
                if asset.kind != AssetKind::Video || !asset.has_audio || *volume <= 0.0 {
                    bail!("This clip has no sound to detach");
                }
                let mut sound = Clip::new(new_id(), clip.start_us, clip.duration_us, clip.content.clone());
                if let ClipContent::Media {
                    transform,
                    adjust,
                    shape,
                    background,
                    eye_contact,
                    log,
                    lut,
                    chroma_key,
                    ..
                } = &mut sound.content
                {
                    *chroma_key = ChromaKey::None;
                    *eye_contact = false;
                    *transform = Transform::default();
                    *adjust = Adjust::default();
                    *shape = None;
                    *background = Background::None;
                    *log = LogProfile::None;
                    *lut = Lut::None;
                }
                if let ClipContent::Media { volume, .. } = &mut self.tracks[ti].clips[ci].content {
                    *volume = 0.0;
                }
                // Detached sound is speech: it is cut together with the picture.
                let target = self.free_track(TrackKind::Audio, clip.start_us, clip.end_us(), false);
                out.select.push(sound.id.clone());
                self.tracks[target].clips.push(sound);
            }
            EditCmd::ReplaceClip { clip_id, asset_id } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let asset = self.asset(&asset_id).ok_or_else(|| anyhow!("Unknown media"))?.clone();
                let clip = &self.tracks[ti].clips[ci];
                let ClipContent::Media { speed, .. } = clip.content else {
                    bail!("Only video, image and sound clips take other media")
                };
                ensure!(
                    !clip.is_freeze(),
                    "A freeze frame holds a frame of its video; freeze a frame of the other media instead"
                );
                match self.tracks[ti].kind {
                    TrackKind::Video => ensure!(
                        asset.kind != AssetKind::Audio,
                        "Sound can't go in a video clip; drop it on an audio track"
                    ),
                    _ => ensure!(crate::audio::has_audio(&asset), "This media has no sound for an audio clip"),
                }
                let plays = |duration_us: i64| (duration_us as f64 * speed as f64).round() as i64;
                let available = asset.duration_us;
                let reaches = |needed: i64| needed as f64 <= available as f64 + min as f64 * speed as f64;
                let mut needed = plays(clip.duration_us);
                // Music past the end of the video is not heard, so a shorter song may end there too.
                let shorter = self.tracks[ti].kind == TrackKind::Audio && !reaches(needed);
                if shorter {
                    needed = plays((self.duration_us() - clip.start_us).clamp(min, clip.duration_us));
                }
                let source_in = if asset.kind == AssetKind::Image {
                    0
                } else {
                    ensure!(
                        reaches(needed),
                        "This media is {:.1} s and the clip needs {:.1} s{}. Pick longer media or shorten the clip first.",
                        available as f64 / 1e6,
                        needed as f64 / 1e6,
                        if speed == 1.0 { String::new() } else { format!(" at {speed}x") }
                    );
                    source_span(&asset).0.min(available - needed).max(0)
                };
                if shorter {
                    let left = ((available - source_in) as f64 / speed as f64).floor() as i64;
                    self.tracks[ti].clips[ci].duration_us = left.max(min);
                }
                let sound = crate::audio::has_audio(&asset);
                if let ClipContent::Media {
                    asset_id: a,
                    source_in_us,
                    clean_voice,
                    dereverb,
                    normalize,
                    leveler,
                    mono,
                    reverse,
                    ramp,
                    ..
                } = &mut self.tracks[ti].clips[ci].content
                {
                    *a = asset.id;
                    *source_in_us = source_in;
                    // A picture has no time to play backwards or on a ramp.
                    if asset.kind == AssetKind::Image {
                        *reverse = false;
                        ramp.clear();
                    }
                    if !sound {
                        *mono = Mono::Off;
                        *clean_voice = false;
                        *dereverb = 0.0;
                        *normalize = false;
                        *leveler = 0.0;
                    }
                }
                out.select.push(clip_id);
            }
            _ => unreachable!("command dispatched to the wrong edit group"),
        }
        Ok(())
    }

    fn apply_placement(
        &mut self,
        cmd: EditCmd,
        out: &mut EditOutcome,
        moved: &mut Option<(String, i64)>,
    ) -> Result<()> {
        let min = min_duration(self);
        match cmd {
            EditCmd::MoveClip { clip_id, track_id, start_us, new_track } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                // Clips always sit on a track of their kind; detached sound is a video asset on an audio track.
                let kind = self.tracks[ti].kind;
                let keep = self.tracks[ti].keep_in_place;
                let beside = match new_track {
                    None => None,
                    Some(side) => {
                        let at = match &track_id {
                            Some(id) => self.track_index(id).ok_or_else(|| anyhow!("Unknown track"))?,
                            None => ti,
                        };
                        Some(self.new_track_beside(at, side, kind)?)
                    }
                };
                let mut clip = self.tracks[ti].clips.remove(ci);
                let start = start_us.max(0);
                clip.start_us = start;
                let end = start + clip.duration_us;
                let target = match beside {
                    Some(at) => Some(self.insert_track(at, kind, keep)),
                    None => track_id.and_then(|id| self.track_index(&id)).filter(|&i| self.tracks[i].kind == kind),
                };
                let target = match target {
                    // The main track holds video and pictures only; an adjustment layer or a shape dropped on it goes
                    // right above it.
                    Some(0) if matches!(clip.content, ClipContent::Adjustment { .. } | ClipContent::Shape { .. }) => {
                        self.insert_track(1, kind, keep)
                    }
                    Some(0) => {
                        *moved = Some((clip.id.clone(), start));
                        0
                    }
                    Some(i) if self.is_free(i, start, end, None) => i,
                    // Dropped onto an occupied spot or no track: a new track right above.
                    Some(i) => self.insert_track(i + 1, kind, keep),
                    None => {
                        let at = match kind {
                            TrackKind::Video => ti + 1,
                            _ => self.tracks.len(),
                        };
                        self.insert_track(at, kind, keep)
                    }
                };
                out.select.push(clip.id.clone());
                self.tracks[target].clips.push(clip);
            }
            EditCmd::MoveClips { clip_ids, offset_us, track_id: Some(track_id), new_track } => {
                self.move_clips_onto(&clip_ids, offset_us, &track_id, new_track, out)?
            }
            EditCmd::MoveClips { clip_ids, offset_us, track_id: None, new_track } => {
                ensure!(new_track.is_none(), "Name the track the new one goes beside with trackId");
                let mut groups: Vec<(String, Vec<Clip>)> = Vec::new();
                for id in &clip_ids {
                    let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
                    ensure!(
                        self.tracks[ti].id != MAIN_TRACK,
                        "Main-track clips sit back to back; move them onto another track with trackId, or one along the main track with moveClip"
                    );
                    let clip = self.tracks[ti].clips.remove(ci);
                    let track = &self.tracks[ti].id;
                    match groups.iter_mut().find(|g| &g.0 == track) {
                        Some(group) => group.1.push(clip),
                        None => groups.push((track.clone(), vec![clip])),
                    }
                }
                let earliest = groups.iter().flat_map(|g| &g.1).map(|c| c.start_us).min().unwrap_or(0);
                let offset = offset_us.max(-earliest);
                for (track_id, mut clips) in groups {
                    for c in &mut clips {
                        c.start_us += offset;
                    }
                    let i = self.track_index(&track_id).ok_or_else(|| anyhow!("Unknown track"))?;
                    let target = if clips.iter().all(|c| self.is_free(i, c.start_us, c.end_us(), None)) {
                        i
                    } else {
                        let Track { kind, keep_in_place, muted, hidden, .. } = self.tracks[i];
                        let t = self.insert_track(i + 1, kind, keep_in_place);
                        // The group only steps aside, so it stays hidden or muted with its own track.
                        (self.tracks[t].muted, self.tracks[t].hidden) = (muted, hidden);
                        t
                    };
                    self.tracks[target].clips.extend(clips);
                }
            }
            EditCmd::TrimClip { clip_id, start_us, duration_us, source_in_us } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let limit = self.source_limit(&self.tracks[ti].clips[ci]);
                let freeze = self.tracks[ti].clips[ci].is_freeze();
                let (speed, old_src) = match &self.tracks[ti].clips[ci].content {
                    ClipContent::Media { speed, source_in_us, .. } => (*speed as f64, *source_in_us),
                    ClipContent::Text { .. }
                    | ClipContent::Adjustment { .. }
                    | ClipContent::Shape { .. }
                    | ClipContent::Graphic { .. } => (1.0, 0),
                };
                let main = self.tracks[ti].id == MAIN_TRACK;
                let clip = &mut self.tracks[ti].clips[ci];
                let (old_start, old_end) = (clip.start_us, clip.end_us());
                let mut start = start_us.max(0);
                let mut duration = duration_us.max(min);
                // A later source start with the source end kept trims the head even when start_us stays, as an
                // agent sends it for a packed main track; otherwise the picture would slip under the captions.
                let head_trim = source_in_us.is_some_and(|s| {
                    s != old_src
                        && (s - old_src - ((clip.duration_us - duration_us) as f64 * speed).round() as i64).abs() <= 1
                });
                let moves_left = start_us != old_start || head_trim;
                // An image or a freeze frame has no source time to move, so its left edge moves without one.
                let mut left_edge = moves_left && (source_in_us.is_some() || limit.is_none());
                if let Some(map) = crate::retime::Retime::of(clip).filter(|map| map.is_retimed()) {
                    // The edges move on the timeline and the clip keeps playing as it did between them. A clip played
                    // forwards on a ramp also takes a later source start as a head trim; backwards, its head is the
                    // end of its part of the file, so only `start_us` moves it.
                    let from = match source_in_us {
                        Some(s) if start_us == old_start && s != old_src && !map.reverse() => {
                            map.offset_of(s as f64).round() as i64
                        }
                        _ if main => start_us - old_start,
                        _ => start_us.max(0) - old_start,
                    };
                    let mut to = from + duration_us.max(min);
                    let mut from = from;
                    if let Some(limit) = limit {
                        let (a, b) = (map.offset_of(0.0), map.offset_of(limit as f64));
                        from = from.max(a.min(b).ceil() as i64);
                        to = to.min(a.max(b).floor() as i64);
                    }
                    if to - from < min {
                        if from != 0 { from = to - min } else { to = from + min }
                    }
                    let (src, sp, rp) = map.part(from, to);
                    if let ClipContent::Media { source_in_us, speed, ramp, .. } = &mut clip.content {
                        (*source_in_us, *speed, *ramp) = (src.max(0), sp, rp);
                    }
                    left_edge = from != 0;
                    start = if main { old_start + from } else { (old_start + from).max(0) };
                    duration = to - from;
                } else if let ClipContent::Media { source_in_us: src, .. } = &mut clip.content
                    && speed > 0.0
                {
                    let mut new_src = source_in_us.unwrap_or(*src).max(0);
                    if source_in_us.is_some() && moves_left {
                        // Trimming the left edge: keep the right edge in place.
                        let shift = ((new_src - *src) as f64 / speed).round() as i64;
                        // The main track packs the clip where it was, so its head can grow past the timeline's start.
                        start = if main { old_start + shift } else { (old_start + shift).max(0) };
                        new_src = *src + ((start - old_start) as f64 * speed).round() as i64;
                        duration = (old_end - start).max(min);
                    }
                    if let Some(limit) = limit {
                        // The shortest clip still covers `min * speed` of source.
                        let reserve = (min as f64 * speed).ceil() as i64;
                        new_src = new_src.min((limit - reserve).max(0));
                        duration = duration.min(((limit - new_src) as f64 / speed) as i64).max(min);
                    }
                    *src = new_src;
                }
                // Keyframes and spoken words stay attached to the content when the left edge moves.
                let shift = start - old_start;
                for k in &mut clip.keyframes {
                    k.t_us -= shift;
                }
                shift_words(clip, shift);
                clip.start_us = if main { old_start } else { start };
                clip.duration_us = duration;
                if let ClipContent::Graphic { scene_us, offset_us, .. } = &mut clip.content {
                    crate::graphics::retime_edges(scene_us, offset_us, (old_start, old_end), (start, start + duration));
                }
                if main {
                    // Packing keeps the clip's start, so the other tracks gain or lose the time at the moved edge.
                    if left_edge {
                        self.ripple_others(old_start, old_start - start, min);
                    } else {
                        let old_duration = old_end - old_start;
                        self.ripple_others(old_start + duration.min(old_duration), duration - old_duration, min);
                    }
                }
                if ti != 0 {
                    let end = start + duration;
                    // A freeze frame pushes what follows it on its track, as when it was made, so it can stretch.
                    if freeze && end > old_end {
                        for c in self.tracks[ti].clips.iter_mut().filter(|c| c.id != clip_id && c.start_us >= old_end) {
                            c.start_us += end - old_end;
                        }
                    }
                    if !self.is_free(ti, start, end, Some(&clip_id)) {
                        bail!("Clips on the same track cannot overlap");
                    }
                }
            }
            EditCmd::SplitClip { clip_id, at_us } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let clip = &self.tracks[ti].clips[ci];
                // A Stack copy whose clip this batch already split there, with it.
                let split = at_us == clip.end_us()
                    && (0..ti).any(|tj| self.tracks[tj].clips.iter().any(|o| crate::layout::is_copy(clip, o)));
                if split {
                    out.select.extend(self.tracks[ti].clips.get(ci + 1).map(|c| c.id.clone()));
                } else {
                    if at_us < clip.start_us + min || at_us > clip.end_us() - min {
                        bail!("Move the playhead inside the clip to split it");
                    }
                    let second = self.split_clip(ti, ci, at_us);
                    out.select.push(self.tracks[ti].clips[second].id.clone());
                }
            }
            EditCmd::FreezeFrame { clip_id, at_us, duration_us } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let clip = self.tracks[ti].clips[ci].clone();
                let ClipContent::Media { asset_id, .. } = &clip.content else {
                    bail!("Only video clips have a frame to freeze")
                };
                let asset = self.asset(asset_id).ok_or_else(|| anyhow!("Unknown media"))?;
                ensure!(
                    self.tracks[ti].kind == TrackKind::Video && asset.kind == AssetKind::Video,
                    "Only video clips have a frame to freeze"
                );
                ensure!(!clip.is_freeze(), "This clip is already a freeze frame");
                ensure!(
                    clip.start_us <= at_us && at_us < clip.end_us(),
                    "Move the playhead over the clip to freeze its frame"
                );
                let duration = duration_us.unwrap_or(FREEZE_DURATION_US);
                ensure!(duration >= min, "A freeze frame lasts at least one frame");
                let last = (asset.duration_us - 1).max(0);
                let mut still = clip.clone();
                still.id = new_id();
                still.duration_us = duration;
                if let ClipContent::Media { transform, .. } = &mut still.content {
                    let still = Clip { anim_loop: None, ..clip.clone() };
                    let shown = crate::effects::transform_at(&still, at_us).0;
                    let shown = crate::render::as_looped(self, &clip, asset, shown);
                    // A picture popping in from nothing is invisible there, and a scale of 0 is no transform.
                    *transform =
                        Transform { scale: if shown.scale > 0.0 { shown.scale } else { transform.scale }, ..shown };
                }
                still.anim_in = None;
                still.anim_out = None;
                still.anim_loop = None;
                still.transition_in = None;
                still.keyframes.clear();
                if let ClipContent::Media {
                    source_in_us,
                    speed,
                    volume,
                    keep_pitch,
                    fade_in_us,
                    fade_out_us,
                    clean_voice,
                    dereverb,
                    normalize,
                    leveler,
                    duck_db,
                    mono,
                    reverse,
                    ramp,
                    ..
                } = &mut still.content
                {
                    *mono = Mono::Off;
                    *source_in_us = crate::effects::source_time(&clip, at_us).min(last);
                    *reverse = false;
                    ramp.clear();
                    (*speed, *volume, *keep_pitch, *clean_voice, *normalize) = (0.0, 0.0, false, false, false);
                    (*fade_in_us, *fade_out_us, *dereverb, *leveler, *duck_db) = (0, 0, 0.0, 0.0, 0.0);
                }
                let at = if at_us - clip.start_us < min {
                    clip.start_us
                } else if clip.end_us() - at_us < min {
                    clip.end_us()
                } else if ti == 0 && self.unlinked {
                    self.split_one(ti, ci, at_us);
                    at_us
                } else {
                    self.split_clip(ti, ci, at_us);
                    at_us
                };
                still.start_us = at;
                out.select.push(still.id.clone());
                if ti == 0 {
                    *moved = Some((still.id.clone(), at));
                } else {
                    for c in self.tracks[ti].clips.iter_mut().filter(|c| c.start_us >= at) {
                        c.start_us += duration;
                    }
                }
                self.tracks[ti].clips.push(still);
            }
            EditCmd::DeleteClips { clip_ids } => self.delete_clips(|c| clip_ids.contains(&c.id), min),
            EditCmd::DuplicateClip { clip_id } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let mut copy = self.tracks[ti].clips[ci].clone();
                copy.id = new_id();
                copy.start_us = self.tracks[ti].clips[ci].end_us();
                copy.transition_in = None;
                out.select.push(copy.id.clone());
                let target = if ti == 0 || self.is_free(ti, copy.start_us, copy.end_us(), None) {
                    ti
                } else {
                    let (kind, keep) = (self.tracks[ti].kind, self.tracks[ti].keep_in_place);
                    self.free_track(kind, copy.start_us, copy.end_us(), keep)
                };
                if target == 0 {
                    *moved = Some((copy.id.clone(), copy.start_us));
                }
                self.tracks[target].clips.push(copy);
            }
            EditCmd::DuplicateAsLayer { clip_ids } => {
                let mut groups: Vec<(String, Vec<Clip>)> = Vec::new();
                for id in &clip_ids {
                    let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
                    ensure!(
                        self.tracks[ti].kind == TrackKind::Video,
                        "Only clips on video tracks duplicate as a layer"
                    );
                    let original = self.tracks[ti].clips[ci].clone();
                    let mut copy = Clip { id: new_id(), transition_in: None, layer: true, ..original };
                    if let ClipContent::Media { volume, .. } = &mut copy.content {
                        *volume = 0.0;
                    }
                    let track = &self.tracks[ti].id;
                    match groups.iter_mut().find(|g| &g.0 == track) {
                        Some(group) => group.1.push(copy),
                        None => groups.push((track.clone(), vec![copy])),
                    }
                }
                for (track_id, copies) in groups {
                    let ti = self.track_index(&track_id).ok_or_else(|| anyhow!("Unknown track"))?;
                    let layer = self.insert_track(ti + 1, TrackKind::Video, false);
                    out.select.extend(copies.iter().map(|c| c.id.clone()));
                    self.tracks[layer].clips.extend(copies);
                }
            }
            _ => unreachable!("command dispatched to the wrong edit group"),
        }
        Ok(())
    }

    fn apply_clip(&mut self, cmd: EditCmd) -> Result<()> {
        let min = min_duration(self);
        match cmd {
            EditCmd::UpdateClip {
                clip_id,
                transform,
                volume,
                text,
                style,
                speed,
                keep_pitch,
                reverse,
                ramp,
                adjust,
                fade_in_us,
                fade_out_us,
                clean_voice,
                dereverb,
                normalize,
                leveler,
                shape,
                duck_db,
                mono,
                background,
                eye_contact,
                log,
                lut,
                chroma_key,
                shape_style,
            } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                ensure!(
                    shape_style.is_none() || matches!(self.tracks[ti].clips[ci].content, ClipContent::Shape { .. }),
                    "Only shape clips have a shape style"
                );
                let changes_length = speed.is_some() || ramp.is_some();
                let retimed =
                    (changes_length && self.tracks[ti].id == MAIN_TRACK).then(|| self.tracks[ti].clips[ci].clone());
                ensure!(speed.is_none() || ramp.is_none(), "Set a speed or a speed ramp, not both at once");
                ensure!(
                    !self.tracks[ti].clips[ci].is_freeze()
                        || (speed.is_none()
                            && ramp.as_ref().is_none_or(Vec::is_empty)
                            && reverse.is_none_or(|r| !r)
                            && keep_pitch.is_none()
                            && volume.is_none_or(|v| v == 0.0)
                            && fade_in_us.is_none_or(|f| f == 0)
                            && fade_out_us.is_none_or(|f| f == 0)
                            && duck_db.is_none_or(|d| d == 0.0)
                            && mono.is_none_or(|m| m.is_off())),
                    "A freeze frame has no sound or speed; trim it to change how long it lasts"
                );
                ensure!(
                    shape.is_none() || matches!(self.tracks[ti].clips[ci].content, ClipContent::Media { .. }),
                    "Only video and image clips have a shape"
                );
                let picture = match &self.tracks[ti].clips[ci].content {
                    ClipContent::Media { asset_id, .. } => {
                        self.tracks[ti].kind == TrackKind::Video
                            && self.asset(asset_id).is_some_and(|a| a.kind != AssetKind::Audio)
                    }
                    ClipContent::Text { .. }
                    | ClipContent::Adjustment { .. }
                    | ClipContent::Shape { .. }
                    | ClipContent::Graphic { .. } => false,
                };
                let adjustment = matches!(self.tracks[ti].clips[ci].content, ClipContent::Adjustment { .. });
                ensure!(
                    picture || log.is_none_or(|l| l.is_none()),
                    "Only video and image clips have colour to convert from a log profile"
                );
                ensure!(
                    picture || adjustment || lut.as_ref().is_none_or(Lut::is_none),
                    "Only video, image and adjustment clips have colour to grade"
                );
                if let Some(Lut::File { id, strength, .. }) = &lut {
                    ensure!(crate::color::is_lut_id(id), "That LUT isn't one of Nuzky's: its id is 16 hex digits");
                    ensure!(strength.is_finite(), "A LUT's strength is a number from 0 to 1");
                }
                ensure!(
                    picture || chroma_key.as_ref().is_none_or(|k| k.is_none()),
                    "Only video and image clips have a screen to remove"
                );
                if eye_contact == Some(true) {
                    let video = match &self.tracks[ti].clips[ci].content {
                        ClipContent::Media { asset_id, .. } => {
                            self.asset(asset_id).is_some_and(|a| a.kind == AssetKind::Video)
                        }
                        _ => false,
                    };
                    ensure!(video, "Only video clips have eye contact");
                }
                if let Some(background) = background.as_ref().filter(|b| !b.is_none()) {
                    ensure!(picture, "Only video and image clips have a background");
                    if let Background::Image { asset_id } = &**background {
                        ensure!(
                            self.asset(asset_id).is_some_and(|a| a.kind == AssetKind::Image),
                            "The background must be an image of the project"
                        );
                    }
                }
                if reverse == Some(true) || ramp.as_ref().is_some_and(|r| !r.is_empty()) {
                    let timed = match &self.tracks[ti].clips[ci].content {
                        ClipContent::Media { asset_id, .. } => {
                            self.asset(asset_id).is_some_and(|a| a.kind != AssetKind::Image)
                        }
                        ClipContent::Text { .. }
                        | ClipContent::Adjustment { .. }
                        | ClipContent::Shape { .. }
                        | ClipContent::Graphic { .. } => false,
                    };
                    ensure!(timed, "Only video and sound clips play backwards or on a speed ramp");
                }
                // An empty ramp keeps the average speed.
                let ramp = ramp
                    .map(|points| match points.is_empty() {
                        true => Ok((Vec::new(), None)),
                        false => crate::retime::checked_ramp(points).map(|(ramp, mean)| (ramp, Some(mean))),
                    })
                    .transpose()?;
                if clean_voice == Some(true)
                    || dereverb.is_some_and(|x| x > 0.0)
                    || normalize == Some(true)
                    || leveler.is_some_and(|x| x > 0.0)
                    || mono.is_some_and(|m| !m.is_off())
                {
                    let clip = &self.tracks[ti].clips[ci];
                    let sound = match &clip.content {
                        ClipContent::Media { asset_id, .. } => {
                            !clip.is_freeze() && self.asset(asset_id).is_some_and(crate::audio::has_audio)
                        }
                        ClipContent::Text { .. }
                        | ClipContent::Adjustment { .. }
                        | ClipContent::Shape { .. }
                        | ClipContent::Graphic { .. } => false,
                    };
                    ensure!(sound, "This clip has no sound to change");
                }
                let limit = self.source_limit(&self.tracks[ti].clips[ci]);
                let clip = &mut self.tracks[ti].clips[ci];
                let half = clip.duration_us / 2;
                match &mut clip.content {
                    ClipContent::Media {
                        source_in_us: src,
                        transform: tr,
                        volume: v,
                        speed: sp,
                        keep_pitch: kp,
                        reverse: rv,
                        ramp: rp,
                        adjust: adj,
                        fade_in_us: fi,
                        fade_out_us: fo,
                        clean_voice: cv,
                        dereverb: dr,
                        normalize: n,
                        leveler: l,
                        shape: sh,
                        duck_db: duck,
                        mono: mo,
                        background: bg,
                        eye_contact: ec,
                        log: lg,
                        lut: lt,
                        chroma_key: ck,
                        ..
                    } => {
                        if let Some(x) = transform {
                            *tr = x;
                        }
                        if let Some(x) = log {
                            *lg = x;
                        }
                        if let Some(x) = lut {
                            *lt = bounded_lut(x);
                        }
                        if let Some(x) = chroma_key {
                            *ck = bounded_key(*x);
                        }
                        if let Some(x) = shape {
                            *sh = Some(x).filter(|x| *x != Shape::default());
                        }
                        if let Some(x) = volume {
                            *v = x.clamp(0.0, 4.0);
                        }
                        if let Some(x) = adjust {
                            *adj = x;
                        }
                        if let Some(x) = fade_in_us {
                            *fi = x.clamp(0, half);
                        }
                        if let Some(x) = fade_out_us {
                            *fo = x.clamp(0, half);
                        }
                        if let Some(x) = clean_voice {
                            *cv = x;
                        }
                        if let Some(x) = dereverb {
                            *dr = x.clamp(0.0, 1.0);
                        }
                        if let Some(x) = normalize {
                            *n = x;
                        }
                        if let Some(x) = leveler {
                            *l = x.clamp(0.0, 1.0);
                        }
                        if let Some(x) = duck_db {
                            *duck = x.clamp(0.0, MAX_DUCK_DB);
                        }
                        if let Some(x) = mono {
                            *mo = x;
                        }
                        if let Some(x) = background {
                            *bg = *x;
                        }
                        if let Some(x) = eye_contact {
                            *ec = x;
                        }
                        if let Some(x) = keep_pitch {
                            *kp = x;
                        }
                        if let Some(x) = reverse {
                            *rv = x;
                        }
                        let new_speed = match (speed, ramp) {
                            (Some(x), _) => {
                                let x = x.clamp(MIN_SPEED, MAX_SPEED);
                                if *sp == 1.0 && keep_pitch.is_none() {
                                    *kp = true;
                                }
                                if rp.is_empty() {
                                    Some(x)
                                } else {
                                    let (scaled, mean) = crate::retime::scaled_ramp(rp, x / *sp);
                                    *rp = scaled;
                                    Some(mean)
                                }
                            }
                            (None, Some((points, mean))) => {
                                *rp = points;
                                Some(mean.unwrap_or(*sp))
                            }
                            (None, None) => None,
                        };
                        if let Some(x) = new_speed {
                            let ratio = *sp as f64 / x as f64;
                            *sp = x;
                            // Rounded down, the clip never covers more source than it did before the change.
                            clip.duration_us = ((clip.duration_us as f64 * ratio).floor() as i64).max(min);
                            for k in &mut clip.keyframes {
                                k.t_us = (k.t_us as f64 * ratio).round() as i64;
                            }
                            // A one-frame clip covers more source when sped up; move its start back
                            // rather than read past the end of the file. Less than half a microsecond past it is
                            // floating-point error, not more source.
                            if let Some(limit) = limit {
                                let span = (clip.duration_us as f64 * x as f64).round() as i64;
                                if span > limit {
                                    bail!("This clip is too short for that speed");
                                }
                                *src = (*src).min(limit - span);
                            }
                        }
                    }
                    ClipContent::Text { transform: tr, text: tx, style: st, words } => {
                        if let Some(x) = transform {
                            *tr = x;
                        }
                        if let Some(x) = text {
                            retext_words(words, &x);
                            *tx = x;
                        }
                        if let Some(x) = style {
                            *st = TextStyle { even_lines: st.even_lines || x.even_lines, ..x };
                        }
                    }
                    ClipContent::Adjustment { adjust: adj, lut: lt } => {
                        if let Some(x) = adjust {
                            *adj = x;
                        }
                        if let Some(x) = lut {
                            *lt = bounded_lut(x);
                        }
                    }
                    ClipContent::Shape { kind, style: st, transform: tr } => {
                        if let Some(x) = transform {
                            *tr = x;
                        }
                        if let Some(x) = shape_style {
                            *st = x.bounded(*kind, &self.canvas);
                        }
                    }
                    ClipContent::Graphic { transform: tr, .. } => {
                        if let Some(x) = transform {
                            *tr = x;
                        }
                    }
                }
                let clip = &self.tracks[ti].clips[ci];
                if changes_length && ti != 0 && !self.is_free(ti, clip.start_us, clip.end_us(), Some(&clip_id)) {
                    bail!("There is no room on this track for the clip at the new speed");
                }
                if let Some(old) = retimed {
                    self.retime_others(&old)?;
                }
            }
            EditCmd::SetAnimation { clip_id, slot, animation } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let clip = &mut self.tracks[ti].clips[ci];
                ensure!(
                    animation.is_none() || !matches!(clip.content, ClipContent::Graphic { .. }),
                    "A graphic moves by its scene's enter and exit"
                );
                // A clip shorter than a frame, as after a lower frame rate was chosen, takes an animation as long as it.
                let fit = min.min(clip.duration_us);
                let animation =
                    animation.map(|a| Animation { duration_us: a.duration_us.clamp(fit, clip.duration_us), ..a });
                match slot {
                    AnimationSlot::In => clip.anim_in = animation,
                    AnimationSlot::Out => clip.anim_out = animation,
                }
            }
            EditCmd::SetLoop { clip_id, r#loop } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let moves = self.tracks[ti].kind != TrackKind::Audio
                    && matches!(
                        self.tracks[ti].clips[ci].content,
                        ClipContent::Media { .. } | ClipContent::Text { .. } | ClipContent::Shape { .. }
                    );
                ensure!(r#loop.is_none() || moves, "Loops go on video, image, text and shape clips");
                self.tracks[ti].clips[ci].anim_loop = r#loop.map(LoopAnimation::bounded);
            }
            EditCmd::SetTransition { clip_id, transition } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                if self.tracks[ti].id != MAIN_TRACK || ci == 0 {
                    bail!("Transitions go between two clips on the main track");
                }
                let shortest = self.tracks[ti].clips[ci - 1].duration_us.min(self.tracks[ti].clips[ci].duration_us);
                self.tracks[ti].clips[ci].transition_in = transition.map(|t| Transition {
                    duration_us: t.duration_us.clamp(min, MAX_TRANSITION_US.min(shortest).max(min)),
                    ..t
                });
            }
            EditCmd::SetKeyframes { clip_id, mut keyframes } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                keyframes.sort_by_key(|k| k.t_us);
                keyframes.dedup_by_key(|k| k.t_us);
                self.tracks[ti].clips[ci].keyframes = keyframes;
            }
            EditCmd::SetEffects { clip_id, effects } => {
                let (ti, ci) = self.find_clip(&clip_id).ok_or_else(|| anyhow!("Unknown clip"))?;
                let picture = self.tracks[ti].kind == TrackKind::Video
                    && match &self.tracks[ti].clips[ci].content {
                        ClipContent::Media { asset_id, .. } => {
                            self.asset(asset_id).is_some_and(|a| a.kind != AssetKind::Audio)
                        }
                        ClipContent::Adjustment { .. } => true,
                        ClipContent::Text { .. } | ClipContent::Shape { .. } | ClipContent::Graphic { .. } => false,
                    };
                ensure!(picture || effects.is_empty(), "Effects go on video, image and adjustment clips");
                ensure!(effects.len() <= MAX_CLIP_EFFECTS, "A clip has at most {MAX_CLIP_EFFECTS} effects");
                self.tracks[ti].clips[ci].effects = effects;
            }
            _ => unreachable!("command dispatched to the wrong edit group"),
        }
        Ok(())
    }

    fn apply_tracks(&mut self, cmd: EditCmd) -> Result<()> {
        match cmd {
            EditCmd::UpdateTrack { track_id, muted, hidden, keep_in_place } => {
                let i = self.track_index(&track_id).ok_or_else(|| anyhow!("Unknown track"))?;
                let t = &mut self.tracks[i];
                if let Some(m) = muted {
                    t.muted = m;
                }
                if let Some(h) = hidden {
                    t.hidden = h;
                }
                if let Some(k) = keep_in_place {
                    // Keeping place across cuts is for music: a kept video or text track would drift
                    // out of sync with the picture by every cut.
                    ensure!(!k || t.kind == TrackKind::Audio, "Only audio tracks can keep their place while cutting");
                    t.keep_in_place = k;
                }
            }
            EditCmd::SetCanvas { width, height, background, background_blur, fps } => {
                if width < 16 || height < 16 || width > MAX_CANVAS_SIDE || height > MAX_CANVAS_SIDE {
                    bail!("Unsupported canvas size");
                }
                ensure!(
                    fps.is_none_or(|f| (1..=MAX_FPS).contains(&f)),
                    "Frame rate must be between 1 and {MAX_FPS} fps"
                );
                if let Some(b) = background_blur {
                    self.canvas.background_blur = b.clamp(0.0, 1.0);
                }
                if let Some(fps) = fps {
                    self.canvas.fps = fps;
                    self.canvas.quality_chosen = true;
                }
                let before = self.canvas.unit();
                let shape = self.canvas.clone();
                let (width, height) = (width & !1, height & !1);
                let beside =
                    ((width, height) != (shape.width, shape.height)).then(|| self.translations_beside_speech());
                self.canvas.width = width;
                self.canvas.height = height;
                // Another resolution keeps every text, outline and border the same size on the picture.
                let k = self.canvas.unit() / before;
                if k != 1.0 {
                    let canvas = self.canvas.clone();
                    // What transcript cuts keep comes back at the new size too.
                    let kept = self.speech_cuts.iter_mut().flat_map(|c| &mut c.tracks).flat_map(|t| &mut t.track.clips);
                    for clip in self.tracks.iter_mut().flat_map(|t| &mut t.clips).chain(kept) {
                        match &mut clip.content {
                            ClipContent::Text { style, .. } => style.scale_pixels(k),
                            ClipContent::Shape { kind, style, .. } => {
                                style.scale_pixels(k);
                                *style = style.bounded(*kind, &canvas);
                            }
                            ClipContent::Media { shape: Some(shape), .. } => shape.border_width *= k,
                            ClipContent::Media { .. }
                            | ClipContent::Adjustment { .. }
                            | ClipContent::Graphic { .. } => {}
                        }
                    }
                }
                if let Some(beside) = beside {
                    self.lay_captions_out(&shape, &beside);
                }
                if let Some(b) = background {
                    self.canvas.background = b;
                }
            }
            EditCmd::RenameProject { name } => {
                let name = name.trim();
                if !name.is_empty() {
                    self.name = name.to_string();
                }
            }
            EditCmd::SetScript { text } => {
                let chars = text.chars().count();
                ensure!(
                    chars <= MAX_SCRIPT_CHARS,
                    "The script has {chars} characters; keep it to {MAX_SCRIPT_CHARS} at most, about an hour of speech"
                );
                self.script = if text.trim().is_empty() { String::new() } else { text };
            }
            EditCmd::SetTemplate { template } => {
                if let Some(template) = &template {
                    check_template(template)?;
                }
                self.template = template;
            }
            EditCmd::LinkTracks { linked } => self.unlinked = !linked,
            _ => unreachable!("command dispatched to the wrong edit group"),
        }
        Ok(())
    }

    fn apply_captions(&mut self, cmd: EditCmd, out: &mut EditOutcome) -> Result<()> {
        let min = min_duration(self);
        match cmd {
            EditCmd::AddCaptions { segments, style, anim_in, anim_out, transform, translation } => {
                let clips = caption_clips(segments, &style, [anim_in, anim_out], transform, &self.canvas, min)?;
                out.select = clips.iter().map(|c| c.id.clone()).take(1).collect();
                self.tracks.push(Track {
                    id: new_id(),
                    kind: TrackKind::Text,
                    name: CAPTIONS_TRACK.into(),
                    muted: false,
                    hidden: false,
                    keep_in_place: false,
                    clips,
                    translation,
                });
            }
            EditCmd::ReplaceCaptions { track_id, segments, style, anim_in, anim_out, transform, ranges } => {
                let ti = self.caption_track(&track_id)?;
                let mut clips = caption_clips(segments, &style, [anim_in, anim_out], transform, &self.canvas, min)?;
                keep_marks(&self.tracks[ti].clips, &mut clips);
                out.select = clips.iter().map(|c| c.id.clone()).take(1).collect();
                if let Some(ranges) = ranges {
                    let ranges = merge_ranges(ranges);
                    let inside = |t: i64| ranges.iter().any(|r| r.start_us <= t && t < r.end_us);
                    ensure!(
                        clips.iter().all(|c| inside(c.start_us)),
                        "New captions must start in the ranges they replace"
                    );
                    let kept: Vec<Clip> =
                        self.tracks[ti].clips.iter().filter(|c| !inside(c.start_us)).cloned().collect();
                    ensure!(
                        clips.iter().all(|c| kept.iter().all(|k| k.end_us() <= c.start_us || c.end_us() <= k.start_us)),
                        "New captions would overlap captions kept outside the ranges"
                    );
                    clips.extend(kept);
                    clips.sort_by_key(|c| c.start_us);
                }
                self.tracks[ti].clips = clips;
            }
            EditCmd::RippleDeleteRanges { ranges, keep_track_ids } => {
                let kept = self.kept_tracks(keep_track_ids.as_deref())?;
                let ranges = self.ripple_ranges(ranges, &kept, min);
                // Later ranges first, so earlier coordinates stay valid while cutting.
                for range in ranges.into_iter().rev() {
                    for ti in (0..self.tracks.len()).filter(|&ti| !kept[ti]) {
                        self.ripple_delete_track(ti, range, min);
                    }
                }
            }
            EditCmd::CutSpeech { cuts, keep_track_ids } => {
                let kept = self.kept_tracks(Some(&keep_track_ids))?;
                self.cut_speech(cuts, &kept, min)?;
            }
            _ => unreachable!("command dispatched to the wrong edit group"),
        }
        Ok(())
    }

    /// Which tracks a ripple cut leaves alone: `ids`, or by default the tracks kept in place.
    fn kept_tracks(&self, ids: Option<&[String]>) -> Result<Vec<bool>> {
        // A mistyped id would silently cut the track the caller meant to keep.
        if let Some(unknown) = ids.into_iter().flatten().find(|id| self.track_index(id).is_none()) {
            bail!("Unknown track in keepTrackIds: {unknown}");
        }
        Ok(match ids {
            Some(ids) => self.tracks.iter().map(|t| ids.contains(&t.id)).collect(),
            // Only audio keeps its place, also in projects written before that was checked.
            None => self.tracks.iter().map(stays_in_place).collect(),
        })
    }

    /// The ranges a ripple cut takes out, merged, with the slivers of main-track clips it would leave, which packing
    /// removes too; moves thumbnails with the picture.
    fn ripple_ranges(&mut self, ranges: Vec<TimeRange>, kept: &[bool], min: i64) -> Vec<TimeRange> {
        let mut ranges = merge_ranges(ranges);
        if let Some(main) = self.track_index(MAIN_TRACK).filter(|&ti| !kept[ti]) {
            let mut slivers = Vec::new();
            for clip in &self.tracks[main].clips {
                let mut start = clip.start_us;
                for range in &ranges {
                    let end = range.start_us.min(clip.end_us());
                    if start < end && end - start < min {
                        slivers.push(TimeRange { start_us: start, end_us: end });
                    }
                    start = start.max(range.end_us);
                    if start >= clip.end_us() {
                        break;
                    }
                }
                if start < clip.end_us() && clip.end_us() - start < min {
                    slivers.push(TimeRange { start_us: start, end_us: clip.end_us() });
                }
            }
            // Packing also removes these fragments; every moving track must lose that time.
            ranges.extend(slivers);
            ranges = merge_ranges(ranges);
            // A thumbnail's frame moves with the picture, so it keeps showing the same moment.
            for thumbnail in &mut self.thumbnails {
                let t = thumbnail.time_us;
                thumbnail.time_us -= ranges.iter().map(|r| (t.min(r.end_us) - r.start_us).max(0)).sum::<i64>();
            }
        }
        ranges
    }

    fn correct_words(&mut self, corrections: Vec<WordCorrection>) -> Result<()> {
        for correction in corrections {
            ensure!(self.asset(&correction.asset_id).is_some(), "Unknown media {}", correction.asset_id);
            let same = |c: &WordCorrection| {
                c.asset_id == correction.asset_id
                    && c.source_start_us == correction.source_start_us
                    && c.original == correction.original
            };
            self.word_corrections.retain(|c| !same(c));
            let text = correction.text.trim().to_string();
            if text != correction.original {
                self.word_corrections.push(WordCorrection { text, ..correction });
            }
        }
        Ok(())
    }

    /// Splits main-track clips at the range edges and scales the pieces inside. Each piece keeps
    /// what it carries whole: the first piece of a clip its transition, entry animation and fade
    /// in, the last its exit animation, fade out and the next clip's transition. Split halves play
    /// their sound on as one, so the sound does not change.
    fn zoom_ranges(&mut self, mut ranges: Vec<ZoomRange>, out: &mut EditOutcome) -> Result<()> {
        ensure!(!ranges.is_empty(), "Give at least one range to zoom");
        for r in &ranges {
            ensure!(
                r.start_us >= 0 && r.end_us > r.start_us,
                "A zoom range must start at 0 or later and end after it starts"
            );
            ensure!(
                r.scale.is_finite() && ZOOM_SCALES.contains(&r.scale),
                "Zoom must be between {}x and {}x",
                ZOOM_SCALES.start(),
                ZOOM_SCALES.end()
            );
        }
        ranges.sort_by_key(|r| r.start_us);
        ensure!(ranges.windows(2).all(|pair| pair[0].end_us <= pair[1].start_us), "Zoom ranges must not overlap");
        let Some(main) = self.track_index(MAIN_TRACK) else { return Ok(()) };
        // Where the previous range's zoom ended, so a piece is never zoomed twice.
        let mut zoomed_until = 0;
        for range in ranges {
            let start = range.start_us.max(zoomed_until);
            let ids: Vec<String> = self.tracks[main]
                .clips
                .iter()
                .filter(|c| c.start_us < range.end_us && c.end_us() > start)
                .map(|c| c.id.clone())
                .collect();
            for id in ids {
                let Some(ci) = self.tracks[main].clips.iter().position(|c| c.id == id) else { continue };
                let clips = &self.tracks[main].clips;
                let clip = &clips[ci];
                if !matches!(clip.content, ClipContent::Media { .. }) {
                    continue;
                }
                if !clip.keyframes.is_empty() {
                    if !out.skipped.contains(&id) {
                        out.skipped.push(id);
                    }
                    continue;
                }
                let (c0, c1) = (clip.start_us, clip.end_us());
                let (fade_in, fade_out) = match &clip.content {
                    ClipContent::Media { fade_in_us, fade_out_us, .. } => (*fade_in_us, *fade_out_us),
                    ClipContent::Text { .. }
                    | ClipContent::Adjustment { .. }
                    | ClipContent::Shape { .. }
                    | ClipContent::Graphic { .. } => (0, 0),
                };
                let length = |a: Option<Animation>| a.map_or(0, |a| a.duration_us);
                let transition = |c: Option<&Clip>| c.and_then(|c| c.transition_in).map_or(0, |t| t.duration_us);
                let head = length(clip.anim_in).max(transition(Some(clip))).max(2 * fade_in);
                let tail = length(clip.anim_out).max(transition(clips.get(ci + 1))).max(2 * fade_out);
                let (mut a, mut b) = (start.max(c0), range.end_us.min(c1));
                if a > c0 && a - c0 < MIN_ZOOM_PIECE_US.max(head) {
                    a = c0;
                }
                if b < c1 && c1 - b < MIN_ZOOM_PIECE_US.max(tail) {
                    b = c1;
                }
                // A sliver of a range at the edge of a clip is not worth a cut.
                let whole = a == c0 && b == c1;
                let needs = MIN_ZOOM_PIECE_US.max(if a == c0 { head } else { 0 }).max(if b == c1 { tail } else { 0 });
                if !whole && b - a < needs {
                    continue;
                }
                if b < c1 {
                    self.split_clip(main, ci, b);
                }
                let zi = if a > c0 { self.split_clip(main, ci, a) } else { ci };
                if let ClipContent::Media { transform, .. } = &mut self.tracks[main].clips[zi].content {
                    transform.scale = (f64::from(transform.scale) * range.scale) as f32;
                }
                zoomed_until = zoomed_until.max(b);
            }
        }
        Ok(())
    }

    /// Plays each range `speed` times faster on the tracks not `kept` (`EditCmd::SpeedUpRanges`).
    fn speed_up_ranges(&mut self, mut ranges: Vec<TimeRange>, speed: f32, kept: &[bool]) -> Result<()> {
        ensure!(!ranges.is_empty(), "Give at least one range to speed up");
        ensure!(
            speed.is_finite() && speed > 1.0 && speed <= MAX_SPEED,
            "Speed up to more than 1x and at most {MAX_SPEED}x"
        );
        for r in &ranges {
            ensure!(
                r.start_us >= 0 && r.end_us > r.start_us,
                "A range must start at 0 or later and end after it starts"
            );
        }
        ranges.sort_by_key(|r| r.start_us);
        ensure!(
            ranges.windows(2).all(|pair| pair[0].end_us <= pair[1].start_us),
            "Ranges to speed up must not overlap"
        );
        let min = min_duration(self);
        // Later ranges first, so earlier coordinates stay valid.
        for range in ranges.into_iter().rev() {
            self.speed_up_range(range, f64::from(speed), kept, min);
        }
        Ok(())
    }

    fn speed_up_range(&mut self, range: TimeRange, speed: f64, kept: &[bool], min: i64) {
        let (a, b) = (range.start_us, range.end_us);
        let tracks: Vec<usize> = (0..self.tracks.len()).filter(|&ti| !kept[ti]).collect();
        let fastest = tracks
            .iter()
            .flat_map(|&ti| &self.tracks[ti].clips)
            .filter(|c| c.start_us < b && a < c.end_us() && self.source_limit(c).is_some())
            .filter_map(|c| match &c.content {
                ClipContent::Media { speed, ramp, .. } => Some(ramp.iter().map(|p| p.speed).fold(*speed, f32::max)),
                _ => None,
            })
            .fold(1.0_f32, f32::max);
        let speed = speed.min(f64::from(MAX_SPEED / fastest));
        let length = b - a;
        // A range keeps at least a frame, playing only as fast as fills it, so it never plays more of a file than it had.
        let sped = (length as f64 / speed).round() as i64;
        let (sped, speed) = if sped < min { (min, length as f64 / min as f64) } else { (sped, speed) };
        if sped >= length {
            return;
        }
        for &ti in &tracks {
            for at in [b, a] {
                let crosses = |p: &Project, c: &Clip| c.start_us < at && at < c.end_us() && p.source_limit(c).is_some();
                if let Some(ci) = self.tracks[ti].clips.iter().position(|c| crosses(self, c)) {
                    self.split_keeping_cuts(ti, ci, at);
                }
            }
        }
        let saved = length - sped;
        let at = |t: i64| match t {
            _ if t <= a => t,
            _ if t >= b => t - saved,
            _ => a + ((t - a) as f64 * sped as f64 / length as f64).round() as i64,
        };
        for thumbnail in &mut self.thumbnails {
            thumbnail.time_us = at(thumbnail.time_us);
        }
        for &ti in &tracks {
            for ci in 0..self.tracks[ti].clips.len() {
                let timed = self.source_limit(&self.tracks[ti].clips[ci]).is_some();
                let clip = &mut self.tracks[ti].clips[ci];
                if clip.end_us() <= a {
                    continue;
                }
                if clip.start_us >= b {
                    clip.start_us -= saved;
                    continue;
                }
                let (was_at, was_length) = (clip.start_us, clip.duration_us);
                let from = at(was_at);
                let duration = (at(clip.end_us()) - from).max(1);
                for k in &mut clip.keyframes {
                    k.t_us = at(was_at + k.t_us) - from;
                }
                clip.keyframes.dedup_by_key(|k| k.t_us);
                match &mut clip.content {
                    ClipContent::Text { words, .. } => {
                        for w in words {
                            (w.start_us, w.end_us) = (at(was_at + w.start_us) - from, at(was_at + w.end_us) - from);
                        }
                    }
                    // Split at the range edges, a timed clip here lies inside the range and keeps its part of the file
                    // to within the microseconds its length rounds to.
                    ClipContent::Media { speed: sp, ramp: rp, keep_pitch: kp, .. } if timed => {
                        if *sp == 1.0 && rp.is_empty() {
                            *kp = true;
                        }
                        if rp.is_empty() {
                            *sp = ((*sp as f64 * speed) as f32).min(MAX_SPEED);
                        } else {
                            let (scaled, mean) = crate::retime::scaled_ramp(rp, speed as f32);
                            (*rp, *sp) = (scaled, mean);
                        }
                    }
                    // Over the whole range, the scene loses the time saved as a cut would take it at the range's end,
                    // so what it shows after the range stays over its picture.
                    ClipContent::Graphic { scene, cues, scene_us, offset_us, .. }
                        if was_at <= a && b <= was_at + was_length =>
                    {
                        crate::graphics::shift_scene(scene, cues, *offset_us + b - saved - was_at, -saved);
                        *scene_us -= saved;
                    }
                    ClipContent::Graphic { scene_us, offset_us, .. } => {
                        crate::graphics::retime_edges(
                            scene_us,
                            offset_us,
                            (was_at, was_at + was_length),
                            (from, from + duration),
                        );
                    }
                    ClipContent::Media { .. } | ClipContent::Adjustment { .. } | ClipContent::Shape { .. } => {}
                }
                clip.start_us = from;
                clip.duration_us = duration;
            }
        }
    }

    /// Two keyframes on each clip the motion reaches, at the ends of the range.
    fn apply_motion(
        &mut self,
        clip_id: Option<String>,
        range: Option<TimeRange>,
        kind: MotionKind,
        strength: f64,
        out: &mut EditOutcome,
    ) -> Result<()> {
        ensure!(
            strength.is_finite() && MOTION_STRENGTHS.contains(&strength),
            "Motion strength must be between {} and {}; 0.1 zooms 10 %",
            MOTION_STRENGTHS.start(),
            MOTION_STRENGTHS.end()
        );
        let picture = |p: &Project, c: &Clip| match &c.content {
            ClipContent::Media { asset_id, .. } => p.asset(asset_id).is_some_and(|a| a.kind != AssetKind::Audio),
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => false,
        };
        let targets: Vec<(usize, usize)> = match &clip_id {
            Some(id) => {
                let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
                ensure!(picture(self, &self.tracks[ti].clips[ci]), "Motion moves video and image clips only");
                vec![(ti, ci)]
            }
            None => {
                let r = range.ok_or_else(|| anyhow!("Give a clip or a range for the motion"))?;
                let ti = self.track_index(MAIN_TRACK).ok_or_else(|| anyhow!("No main track"))?;
                let under = |c: &Clip| c.start_us < r.end_us && c.end_us() > r.start_us && picture(self, c);
                (0..self.tracks[ti].clips.len())
                    .filter(|&ci| under(&self.tracks[ti].clips[ci]))
                    .map(|ci| (ti, ci))
                    .collect()
            }
        };
        ensure!(!targets.is_empty(), "No video or image clip on the main track under the range");
        let (start, end) = range.map_or_else(
            || {
                let c = &self.tracks[targets[0].0].clips[targets[0].1];
                (c.start_us, c.end_us())
            },
            |r| (r.start_us, r.end_us),
        );
        // A clip keeps the range of a motion that reached beyond it, even once the clips before it are gone.
        ensure!(
            end > start && (start >= 0 || clip_id.is_some()),
            "A motion range must start at 0 or later and end after it starts"
        );
        let min = min_duration(self);
        let (fx, fy) = motion_centre(&self.canvas, kind);
        let zoom = 1.0 + strength as f32;
        for (ti, ci) in targets {
            let clip = &mut self.tracks[ti].clips[ci];
            let (a, b) = (start.max(clip.start_us), end.min(clip.end_us()));
            if b - a < min {
                ensure!(clip_id.is_none(), "The motion range lies outside the clip");
                continue;
            }
            if !clip.keyframes.is_empty() {
                out.skipped.push(clip.id.clone());
                continue;
            }
            let base = match &clip.content {
                ClipContent::Media { transform, .. }
                | ClipContent::Text { transform, .. }
                | ClipContent::Shape { transform, .. } => *transform,
                ClipContent::Adjustment { .. } | ClipContent::Graphic { .. } => continue,
            };
            // Scaled about (fx, fy), so the picture there stays where it is.
            let (x, y) = (base.x + (zoom - 1.0) * (base.x - fx), base.y + (zoom - 1.0) * (base.y - fy));
            let zoomed = Transform { x, y, scale: base.scale * zoom, ..base };
            let (from, to) = if kind == MotionKind::PullOut { (zoomed, base) } else { (base, zoomed) };
            // At the ends of the whole range, outside the clip where it is only a part, so the clips
            // under a range follow one curve.
            let start_us = clip.start_us;
            let at = |t: i64, transform| Keyframe { t_us: t - start_us, transform, ease: Ease::Smooth };
            clip.keyframes = vec![at(start, from), at(end, to)];
        }
        Ok(())
    }

    fn split_screen(&mut self, clip_ids: &[String], layout: SplitLayout) -> Result<()> {
        let cells = layout.cells();
        ensure!(
            clip_ids.len() == cells.len(),
            "This split screen has {} parts; give {} clips, one for each",
            cells.len(),
            cells.len()
        );
        for (i, id) in clip_ids.iter().enumerate() {
            ensure!(!clip_ids[..i].contains(id), "Give each clip once");
        }
        let pip = layout == SplitLayout::PictureInPicture;
        let mut parts = Vec::with_capacity(cells.len());
        for (i, (id, cell)) in clip_ids.iter().zip(cells).enumerate() {
            let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
            let clip = &self.tracks[ti].clips[ci];
            let asset = match &clip.content {
                ClipContent::Media { asset_id, .. } if self.tracks[ti].kind == TrackKind::Video => self.asset(asset_id),
                _ => None,
            };
            let asset = asset
                .filter(|a| a.kind != AssetKind::Audio && a.width > 0 && a.height > 0)
                .ok_or_else(|| anyhow!("Only video and image clips go in a split screen"))?;
            let opacity = crate::effects::framing_at(clip, clip.start_us).opacity;
            let placed = if pip && i == 0 {
                ensure!(
                    self.tracks[ti].id != MAIN_TRACK,
                    "A main-track clip shows under every other track, so it cannot be the picture in picture; give it second"
                );
                Transform { opacity, ..picture_in_picture(&self.canvas, asset) }
            } else {
                cell_transform(&self.canvas, asset, *cell, opacity)
            };
            parts.push((ti, ci, placed));
        }
        for (i, &(ti, ci, placed)) in parts.iter().enumerate() {
            let clip = &mut self.tracks[ti].clips[ci];
            if let ClipContent::Media { transform, shape, .. } = &mut clip.content {
                *transform = placed;
                if pip || is_pip_window(shape) {
                    *shape = pip_shape(shape.take(), pip && i == 0);
                }
            }
            clip.keyframes.clear();
        }
        if let [(corner, ci, _), (full, ..)] = parts[..]
            && pip
            && corner < full
        {
            let clip = self.tracks[corner].clips.remove(ci);
            let from = &self.tracks[corner];
            let (keep, muted, hidden) = (from.keep_in_place, from.muted, from.hidden);
            let above = self.tracks.get(full + 1).is_some_and(|t| {
                t.kind == TrackKind::Video
                    && (t.keep_in_place, t.muted, t.hidden) == (keep, muted, hidden)
                    && self.is_free(full + 1, clip.start_us, clip.end_us(), None)
            });
            let track = if above {
                full + 1
            } else {
                let at = self.insert_track(full + 1, TrackKind::Video, keep);
                (self.tracks[at].muted, self.tracks[at].hidden) = (muted, hidden);
                at
            };
            self.tracks[track].clips.push(clip);
        }
        Ok(())
    }

    fn set_layout(&mut self, width: u32, height: u32, clip_ids: Option<&[String]>, layout: Layout) -> Result<()> {
        let targets = crate::layout::placed(self, clip_ids, layout)?;
        let copies = crate::layout::stack_copies(self, &targets);
        for track in &mut self.tracks {
            track.clips.retain(|c| !copies.contains(&c.id));
        }
        let blur = (layout == Layout::Fade && self.canvas.background_blur == 0.0).then_some(DEFAULT_BACKGROUND_BLUR);
        self.apply_tracks(EditCmd::SetCanvas { width, height, background: None, background_blur: blur, fps: None })?;
        for id in &targets {
            let (ti, ci) = self.find_clip(id).ok_or_else(|| anyhow!("Unknown clip"))?;
            let clip = &self.tracks[ti].clips[ci];
            let opacity = crate::effects::framing_at(clip, clip.start_us).opacity;
            let asset = match &clip.content {
                ClipContent::Media { asset_id, .. } => self.asset(asset_id).cloned(),
                _ => None,
            }
            .ok_or_else(|| anyhow!("Unknown media"))?;
            let [top, bottom] = [0, 1].map(|i| SplitLayout::TopAndBottom.cells()[i]);
            let placed = match layout {
                Layout::Fade => Transform { opacity, ..Transform::default() },
                Layout::Stack => cell_transform(&self.canvas, &asset, top, opacity),
            };
            let clip = &mut self.tracks[ti].clips[ci];
            if let ClipContent::Media { transform, .. } = &mut clip.content {
                *transform = placed;
            }
            clip.keyframes.clear();
            if layout == Layout::Stack {
                let mut copy = clip.clone();
                copy.id = new_id();
                copy.transition_in = None;
                if let ClipContent::Media { transform, volume, .. } = &mut copy.content {
                    *transform = cell_transform(&self.canvas, &asset, bottom, opacity);
                    *volume = 0.0;
                }
                // Right above its clip, on a shown track, so it covers nothing the clip did not.
                let (start, end) = (copy.start_us, copy.end_us());
                let above = self.tracks.get(ti + 1).is_some_and(|t| {
                    t.kind == TrackKind::Video
                        && !t.hidden
                        && !t.keep_in_place
                        && self.is_free(ti + 1, start, end, None)
                });
                let track = if above { ti + 1 } else { self.insert_track(ti + 1, TrackKind::Video, false) };
                self.tracks[track].clips.push(copy);
            }
        }
        Ok(())
    }

    fn paste_clips(&mut self, clips: Vec<CopiedClip>, at_us: i64, out: &mut EditOutcome) -> Result<()> {
        ensure!(!clips.is_empty(), "Copy clips first");
        for copied in &clips {
            let kind_fits = match &copied.clip.content {
                ClipContent::Text { .. } => copied.track_kind == TrackKind::Text,
                ClipContent::Media { asset_id, background, .. } => {
                    let gone = |id: &str| self.asset(id).is_none();
                    ensure!(
                        !gone(asset_id) && !matches!(background, Background::Image { asset_id } if gone(asset_id)),
                        "The copied media is no longer in the project"
                    );
                    copied.track_kind != TrackKind::Text
                }
                ClipContent::Graphic { scene, .. } => {
                    ensure!(
                        crate::graphics::scene::images(scene).iter().all(|id| self.asset(id).is_some()),
                        "The copied media is no longer in the project"
                    );
                    copied.track_kind == TrackKind::Video
                }
                ClipContent::Adjustment { .. } | ClipContent::Shape { .. } => copied.track_kind == TrackKind::Video,
            };
            ensure!(kind_fits, "A copied clip names a track of another kind");
        }
        let at = at_us.max(0);
        let (mut main, rest): (Vec<_>, Vec<_>) =
            clips.into_iter().partition(|c| c.track_id == MAIN_TRACK && c.track_kind == TrackKind::Video);
        main.sort_by_key(|c| c.clip.start_us);
        // Where each copied main-track clip was and where it goes.
        let mut anchors: Vec<(i64, i64)> = Vec::new();
        if !main.is_empty() {
            let length: i64 = main.iter().map(|c| c.clip.duration_us).sum();
            let clips = &self.tracks[0].clips;
            // The cut nearest `at`, as when dragging: before the first clip whose middle is past it.
            let cut = clips
                .iter()
                .find(|c| c.start_us + c.duration_us / 2 > at)
                .map_or_else(|| clips.iter().map(Clip::end_us).max().unwrap_or(0), |c| c.start_us);
            // The other tracks open the same time, so what follows stays over its picture, as when deleting.
            self.ripple_others(cut, length, min_duration(self));
            let track = &mut self.tracks[0];
            for c in track.clips.iter_mut().filter(|c| c.start_us >= cut) {
                c.start_us += length;
            }
            let (mut t, mut previous_end) = (cut, None);
            for copied in main {
                let mut clip = copied.clip;
                // A transition stays only between clips that were next to each other.
                if previous_end != Some(clip.start_us) {
                    clip.transition_in = None;
                }
                previous_end = Some(clip.end_us());
                anchors.push((clip.start_us, t));
                clip.id = new_id();
                clip.start_us = t;
                t += clip.duration_us;
                out.select.push(clip.id.clone());
                track.clips.push(clip);
            }
        }
        // Each other clip keeps its offset to the main-track clip it starts over, so a take's sound and titles stay
        // on it when the pasted takes close a gap between them.
        let earliest = rest.iter().map(|c| c.clip.start_us).min().unwrap_or(0);
        let offset = |start: i64| match anchors.iter().rev().find(|(from, _)| *from <= start).or(anchors.first()) {
            Some((from, to)) => to - from,
            None => at - earliest,
        };
        let mut groups: Vec<(String, TrackKind, bool, Vec<Clip>)> = Vec::new();
        for copied in rest {
            // A clip copied from before the main-track clips never lands before the start.
            let start = (copied.clip.start_us + offset(copied.clip.start_us)).max(0);
            let clip = Clip { id: new_id(), start_us: start, transition_in: None, ..copied.clip };
            match groups.iter_mut().find(|g| g.0 == copied.track_id) {
                Some(group) => group.3.push(clip),
                None => groups.push((copied.track_id, copied.track_kind, copied.keep_in_place, vec![clip])),
            }
        }
        for (track_id, kind, keep, mut clips) in groups {
            clips.sort_by_key(|c| c.start_us);
            let start = clips.iter().map(|c| c.start_us).min().unwrap_or(0);
            let end = clips.iter().map(Clip::end_us).max().unwrap_or(0);
            let mut target = match self.track_index(&track_id).filter(|&i| i != 0 && self.tracks[i].kind == kind) {
                Some(i) if clips.iter().all(|c| self.is_free(i, c.start_us, c.end_us(), None)) => i,
                Some(i) => self.insert_track(i + 1, kind, keep),
                None => self.free_track(kind, start, end, keep),
            };
            for clip in clips {
                // Clips of one track that now overlap, as their takes closed a gap, go on a new track right above.
                if !self.is_free(target, clip.start_us, clip.end_us(), None) {
                    target = self.insert_track(target + 1, kind, keep);
                }
                out.select.push(clip.id.clone());
                self.tracks[target].clips.push(clip);
            }
        }
        Ok(())
    }

    fn replace_main_clips(&mut self, clips: Vec<Clip>) -> Result<()> {
        ensure!(!clips.is_empty(), "Give the main track at least one clip");
        let min = min_duration(self);
        for clip in &clips {
            let picture = match &clip.content {
                ClipContent::Media { asset_id, .. } => self.asset(asset_id).map(|a| a.kind != AssetKind::Audio),
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => Some(false),
            };
            ensure!(picture.is_some(), "The media is no longer in the project");
            ensure!(picture == Some(true), "The main track takes video and pictures only");
            ensure!(clip.duration_us >= min, "A main-track clip must be at least one frame long");
        }
        let main = self.track_index(MAIN_TRACK).ok_or_else(|| anyhow!("No main track"))?;
        let mut t = 0;
        self.tracks[main].clips = clips
            .into_iter()
            .enumerate()
            .map(|(i, clip)| {
                let transition_in = if i == 0 { None } else { clip.transition_in };
                let clip = Clip { id: new_id(), start_us: t, transition_in, ..clip };
                t += clip.duration_us;
                clip
            })
            .collect();
        Ok(())
    }

    fn paste_attributes(&mut self, source: CopiedClip, clip_ids: Vec<String>, out: &mut EditOutcome) -> Result<()> {
        let min = min_duration(self);
        let from = source.clip;
        let mut pasted = 0;
        for id in clip_ids {
            let (ti, ci) = self.find_clip(&id).ok_or_else(|| anyhow!("Unknown clip"))?;
            let track = &self.tracks[ti];
            let (kind, caption) = (track.kind, track.is_captions());
            let sound = match &track.clips[ci].content {
                ClipContent::Media { asset_id, .. } => self.asset(asset_id).is_some_and(crate::audio::has_audio),
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => false,
            };
            let clip = &mut self.tracks[ti].clips[ci];
            let span = clip.duration_us;
            let stretch = |t_us: i64| (t_us as f64 * span as f64 / from.duration_us.max(1) as f64).round() as i64;
            match (&from.content, &mut clip.content) {
                _ if kind != source.track_kind => {
                    out.skipped.push(id);
                    continue;
                }
                (ClipContent::Text { style, transform, .. }, ClipContent::Text { style: s, transform: t, .. }) => {
                    let (max_width, even_lines) =
                        if caption { (s.max_width, s.even_lines) } else { (style.max_width, style.even_lines) };
                    *s = TextStyle { max_width, even_lines, ..style.clone() };
                    *t = *transform;
                    clip.keyframes = from.keyframes.iter().map(|k| Keyframe { t_us: stretch(k.t_us), ..*k }).collect();
                }
                (ClipContent::Graphic { transform, .. }, ClipContent::Graphic { transform: t, .. }) => {
                    *t = *transform;
                    clip.keyframes = from.keyframes.iter().map(|k| Keyframe { t_us: stretch(k.t_us), ..*k }).collect();
                }
                (
                    ClipContent::Media { adjust, background, shape, transform, log, lut, chroma_key, .. },
                    ClipContent::Media {
                        adjust: a,
                        background: b,
                        shape: sh,
                        transform: t,
                        log: lg,
                        lut: lt,
                        chroma_key: ck,
                        ..
                    },
                ) if kind == TrackKind::Video => {
                    *a = *adjust;
                    *ck = chroma_key.clone();
                    (*lg, *lt) = (*log, lut.clone());
                    *b = background.clone();
                    *sh = shape.clone();
                    (t.crop, t.mask) = (transform.crop, transform.mask);
                    clip.effects = from.effects.clone();
                    let t = &*t;
                    clip.keyframes = from
                        .keyframes
                        .iter()
                        .map(|k| Keyframe {
                            t_us: stretch(k.t_us),
                            transform: follow(transform, &k.transform, t),
                            ..*k
                        })
                        .collect();
                }
                (
                    ClipContent::Media {
                        volume,
                        fade_in_us,
                        fade_out_us,
                        clean_voice,
                        dereverb,
                        normalize,
                        leveler,
                        duck_db,
                        mono,
                        ..
                    },
                    ClipContent::Media {
                        volume: v,
                        fade_in_us: fi,
                        fade_out_us: fo,
                        clean_voice: cv,
                        dereverb: dr,
                        normalize: n,
                        leveler: l,
                        duck_db: d,
                        mono: mo,
                        ..
                    },
                ) if kind == TrackKind::Audio => {
                    *v = *volume;
                    *fi = (*fade_in_us).clamp(0, span / 2);
                    *fo = (*fade_out_us).clamp(0, span / 2);
                    *d = *duck_db;
                    if sound {
                        (*cv, *dr, *n, *l, *mo) = (*clean_voice, *dereverb, *normalize, *leveler, *mono);
                    }
                    pasted += 1;
                    continue;
                }
                (ClipContent::Adjustment { adjust, lut }, ClipContent::Adjustment { adjust: a, lut: lt }) => {
                    (*a, *lt) = (*adjust, lut.clone());
                    clip.effects = from.effects.clone();
                    pasted += 1;
                    continue;
                }
                (
                    ClipContent::Shape { style, transform, .. },
                    ClipContent::Shape { kind: k, style: s, transform: t },
                ) => {
                    let look = ShapeStyle { width: s.width, height: s.height, ..style.clone() };
                    *s = look.bounded(*k, &self.canvas);
                    *t = *transform;
                    clip.keyframes = from.keyframes.iter().map(|k| Keyframe { t_us: stretch(k.t_us), ..*k }).collect();
                }
                _ => {
                    out.skipped.push(id);
                    continue;
                }
            }
            let fit = |a: Option<Animation>| {
                a.map(|a| Animation { duration_us: a.duration_us.clamp(min.min(span), span), ..a })
            };
            clip.anim_in = fit(from.anim_in);
            clip.anim_out = fit(from.anim_out);
            clip.anim_loop = from.anim_loop;
            clip.keyframes.dedup_by_key(|k| k.t_us);
            pasted += 1;
        }
        ensure!(pasted > 0, "None of these clips is of the copied clip's kind");
        Ok(())
    }

    /// A video in another shape takes the captions the layout of the old one placed over to its own: up from under what
    /// Reels and TikTok cover when it turns vertical, and back low in the frame after. Translations `beside` the speech
    /// stay beside it, in another resolution too. One the user put elsewhere keeps its place between the rows of the
    /// frame, or goes beside the speech where another shape would put it over it.
    fn lay_captions_out(&mut self, before: &Canvas, beside: &[String]) {
        let (width, height) = (u64::from(self.canvas.width), u64::from(self.canvas.height));
        if u64::from(before.width) * height != width * u64::from(before.height) {
            self.move_captions(before, beside);
            let apart = |t: &Track| t.is_captions() && t.translation.as_ref().is_some_and(|t| !beside.contains(t));
            if self.tracks.iter().any(apart) {
                let mut crossing = self.translations_over_speech();
                crossing.retain(|language| !beside.contains(language));
                self.place_translations(&crossing);
            }
        }
        self.place_translations(beside);
    }

    /// Moves captions that lie as the layout of `before` placed them to the rows, scale and width of the present one,
    /// what transcript cuts keep of them too. Captions moved to the upper half, resized, or in a vertical video given
    /// another width stay.
    fn move_captions(&mut self, before: &Canvas, beside: &[String]) {
        let (was, now) = (caption_layout(before), caption_layout(&self.canvas));
        let (rows_before, rows) = (caption_rows(before), caption_rows(&self.canvas));
        let old_width = safe_caption_width(before, was.scale).map(|width| width * self.canvas.unit() / before.unit());
        let width = safe_caption_width(&self.canvas, now.scale);
        let usual_width = |style: &TextStyle| match (style.max_width, old_width) {
            (Some(width), Some(old)) => (width - old).abs() <= old * 0.01,
            (width, old) => width.is_none() && old.is_none(),
        };
        let laid_out = |clip: &Clip| match &clip.content {
            ClipContent::Text { style, transform, .. } => {
                clip.keyframes.is_empty()
                    && (transform.scale - was.scale).abs() < 1e-3
                    && (old_width.is_none() || usual_width(style))
            }
            _ => false,
        };
        let low = |clip: &Clip| matches!(&clip.content, ClipContent::Text { transform, .. } if transform.y > 0.0);
        let mut speech = self.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
        let speech_moves = speech.any(|c| laid_out(c) && low(c));
        let kept = self.speech_cuts.iter_mut().flat_map(|c| &mut c.tracks).map(|t| &mut t.track);
        for track in self.tracks.iter_mut().chain(kept).filter(|t| t.is_captions()) {
            let follows = track.translation.as_ref().is_some_and(|language| beside.contains(language));
            for clip in &mut track.clips {
                if !laid_out(clip) || !(if follows { speech_moves } else { low(clip) }) {
                    continue;
                }
                let ClipContent::Text { style, transform, .. } = &mut clip.content else { continue };
                if let Some(row) = (0..3).find(|&row| (rows_before[row]..=rows_before[row + 1]).contains(&transform.y))
                {
                    let share = (transform.y - rows_before[row]) / (rows_before[row + 1] - rows_before[row]);
                    transform.y = rows[row] + share * (rows[row + 1] - rows[row]);
                }
                transform.scale = now.scale;
                if usual_width(style) || width.is_some() {
                    style.max_width = width;
                }
            }
        }
    }

    fn restyle_track(
        &mut self,
        track_id: &str,
        style: Option<TextStylePatch>,
        transform: Option<TransformPatch>,
        out: &mut EditOutcome,
    ) -> Result<()> {
        ensure!(style.is_some() || transform.is_some(), "restyleTrack needs a style or a transform to change");
        let ti = self.track_index(track_id).ok_or_else(|| anyhow!("Unknown track"))?;
        ensure!(self.tracks[ti].kind == TrackKind::Text, "Only a text track can be restyled");
        for clip in &mut self.tracks[ti].clips {
            let keyed = !clip.keyframes.is_empty();
            let ClipContent::Text { style: s, transform: t, .. } = &mut clip.content else { continue };
            if let Some(patch) = &style {
                patch.apply(s);
            }
            match transform {
                Some(_) if keyed => out.skipped.push(clip.id.clone()),
                Some(patch) => patch.apply(t),
                None => {}
            }
        }
        Ok(())
    }
}

/// Where `key` takes a clip framed as `to` when it takes one framed as `base` there: zoomed as much about the same
/// canvas point, so a motion keeps zooming into what it zoomed into; shifted, turned and faded as much; with the
/// key's crop and mask.
fn follow(base: &Transform, key: &Transform, to: &Transform) -> Transform {
    let zoom = if base.scale > 0.0 { key.scale / base.scale } else { 1.0 };
    Transform {
        x: to.x + key.x - base.x + (zoom - 1.0) * (to.x - base.x),
        y: to.y + key.y - base.y + (zoom - 1.0) * (to.y - base.y),
        scale: to.scale * zoom,
        rotation: to.rotation + key.rotation - base.rotation,
        opacity: (to.opacity + key.opacity - base.opacity).clamp(0.0, 1.0),
        crop: key.crop,
        mask: key.mask,
    }
}

/// Clip ids added and removed between two versions, in timeline order.
fn clip_changes(before: &Project, after: &Project) -> (Vec<String>, Vec<String>) {
    let ids = |p: &Project| p.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.clone())).collect::<Vec<_>>();
    let (old, new) = (ids(before), ids(after));
    let created = new.iter().filter(|id| !old.contains(id)).cloned().collect();
    let removed = old.iter().filter(|id| !new.contains(id)).cloned().collect();
    (created, removed)
}

/// Sorted, non-empty, non-overlapping ranges.
pub fn merge_ranges(mut ranges: Vec<TimeRange>) -> Vec<TimeRange> {
    ranges.retain(|r| r.end_us > r.start_us.max(0));
    ranges.sort_by_key(|r| r.start_us);
    let mut out: Vec<TimeRange> = Vec::with_capacity(ranges.len());
    for r in ranges {
        let r = TimeRange { start_us: r.start_us.max(0), ..r };
        match out.last_mut() {
            Some(last) if r.start_us <= last.end_us => last.end_us = last.end_us.max(r.end_us),
            _ => out.push(r),
        }
    }
    out
}

/// One text clip per segment, sorted and never overlapping: a segment starting inside the
/// previous one ends it there, and one starting within a frame of it is merged into it.
/// On vertical videos captions wrap inside the Reels and TikTok safe area unless the style says otherwise.
fn caption_clips(
    mut segments: Vec<CaptionSegment>,
    style: &TextStyle,
    [anim_in, anim_out]: [Option<Animation>; 2],
    place: Option<TransformPatch>,
    canvas: &Canvas,
    min: i64,
) -> Result<Vec<Clip>> {
    let layout = caption_layout(canvas);
    let mut transform = Transform { y: layout.y, scale: layout.scale, ..Transform::default() };
    if let Some(place) = place {
        place.apply(&mut transform);
    }
    let mut style = style.clone();
    if style.max_width.is_none() {
        style.max_width = safe_caption_width(canvas, transform.scale);
    }
    style.even_lines = true;
    segments.retain(|s| s.end_us > s.start_us && !s.text.trim().is_empty());
    segments.sort_by_key(|s| s.start_us);
    let mut merged: Vec<CaptionSegment> = Vec::with_capacity(segments.len());
    for s in segments {
        let text = s.text.trim().to_string();
        // A highlight following other words than the ones shown would mark the wrong word.
        ensure!(
            s.words.is_empty() || s.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") == text,
            "Caption words must be the caption text split at single spaces: {text:?}"
        );
        let start_us = s.start_us.max(0);
        match merged.last_mut() {
            Some(prev) if start_us < prev.start_us + min => {
                prev.text = format!("{} {text}", prev.text);
                prev.end_us = prev.end_us.max(s.end_us);
                // Both or neither keep their words, so the merged text still matches them.
                if prev.words.is_empty() || s.words.is_empty() {
                    prev.words.clear();
                } else {
                    prev.words.extend(s.words);
                }
            }
            Some(prev) => {
                prev.end_us = prev.end_us.min(start_us);
                merged.push(CaptionSegment { start_us, end_us: s.end_us, text, words: s.words });
            }
            None => merged.push(CaptionSegment { start_us, end_us: s.end_us, text, words: s.words }),
        }
    }
    Ok(merged
        .into_iter()
        .map(|s| {
            let words = s
                .words
                .into_iter()
                .map(|w| CaptionWord {
                    start_us: w.start_us.saturating_sub(s.start_us),
                    end_us: w.end_us.saturating_sub(s.start_us),
                    ..w
                })
                .collect();
            let content = ClipContent::Text { text: s.text, style: style.clone(), transform, words };
            Clip { anim_in, anim_out, ..Clip::new(new_id(), s.start_us, (s.end_us - s.start_us).max(min), content) }
        })
        .collect())
}

/// New captions take the marks words were given by hand in `old` where the same word, ignoring case and
/// punctuation, is said at the same moment; a word the new captions mark themselves keeps its own. Only the
/// caption a word is heard in counts, as a split leaves every word in both halves.
fn keep_marks(old: &[Clip], new: &mut [Clip]) {
    let plain =
        |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let marks: Vec<(i64, String, bool)> = old
        .iter()
        .flat_map(|clip| match &clip.content {
            ClipContent::Text { words, .. } => words
                .iter()
                .filter(|w| (0..clip.duration_us).contains(&((w.start_us + w.end_us) / 2)))
                .filter_map(|w| Some((clip.start_us + (w.start_us + w.end_us) / 2, plain(&w.text), w.marked?)))
                .collect(),
            ClipContent::Media { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => Vec::new(),
        })
        .collect();
    if marks.is_empty() {
        return;
    }
    for clip in new {
        let start = clip.start_us;
        let ClipContent::Text { words, .. } = &mut clip.content else { continue };
        for word in words.iter_mut().filter(|w| w.marked.is_none()) {
            let span = start + word.start_us..start + word.end_us;
            let text = plain(&word.text);
            word.marked = marks.iter().find(|(middle, said, _)| span.contains(middle) && *said == text).map(|m| m.2);
        }
    }
}

fn bounded_key(key: ChromaKey) -> ChromaKey {
    match key {
        ChromaKey::None => ChromaKey::None,
        ChromaKey::Color { color, strength, softness, spill } => {
            let share = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.5 };
            ChromaKey::Color { color, strength: share(strength), softness: share(softness), spill: share(spill) }
        }
    }
}

fn bounded_lut(lut: Lut) -> Lut {
    match lut {
        Lut::File { id, name, strength } => Lut::File { id, name, strength: strength.clamp(0.0, 1.0) },
        Lut::None => Lut::None,
    }
}

/// A caption corrected word for word keeps its timing: when the new text has as many words as were heard in it (split
/// at single spaces and line breaks), each word takes its new text and keeps its times, whatever the text was in
/// between, as while a word is deleted and typed again. A corrected word may hold a space ("na pivo"), so each takes as
/// many as it had. Any other edit leaves the words as they were, so they no longer match and nothing is highlighted.
fn retext_words(words: &mut [CaptionWord], new: &str) {
    let apart = [' ', '\n'];
    let size = |word: &CaptionWord| word.text.split(apart).count();
    let mut left = new.trim_matches(apart);
    let typed = left.split(apart);
    if typed.clone().any(str::is_empty) || typed.count() != words.iter().map(size).sum::<usize>() {
        return;
    }
    for word in words {
        let size = size(word);
        let end = left.match_indices(apart).nth(size - 1).map_or(left.len(), |(at, _)| at);
        word.text = left[..end].into();
        left = left.get(end + 1..).unwrap_or_default();
    }
}

/// The words of a generated caption heard in it before `from` and from `to` on (clip time), each where its
/// middle is; None for other text and for a caption whose text no longer is its words. Words a split or a
/// trim left outside the clip are not heard there, so they go.
fn heard_sides(clip: &Clip, from: i64, to: i64) -> Option<(Vec<CaptionWord>, Vec<CaptionWord>)> {
    let ClipContent::Text { text, words, .. } = &clip.content else { return None };
    if words.is_empty() || word_ranges(text, words).is_none() {
        return None;
    }
    let heard: Vec<_> =
        words.iter().filter(|w| (0..clip.duration_us).contains(&((w.start_us + w.end_us) / 2))).collect();
    let side = |keep: &dyn Fn(i64) -> bool| {
        heard.iter().filter(|w| keep((w.start_us + w.end_us) / 2)).map(|&w| w.clone()).collect()
    };
    Some((side(&|middle| middle < from), side(&|middle| middle >= to)))
}

/// Whether `clip`, while it plays together with `of`, shows the same moments of the same file, as `of`'s detached sound
/// or a Stack copy does, however either was cut or ramped: within half a millisecond, well under a frame.
fn in_step(clip: &Clip, of: &Clip) -> bool {
    let (ClipContent::Media { asset_id: a, ramp: p, .. }, ClipContent::Media { asset_id: b, ramp: q, .. }) =
        (&clip.content, &of.content)
    else {
        return false;
    };
    let (Some(x), Some(y)) = (crate::retime::Retime::of(clip), crate::retime::Retime::of(of)) else { return false };
    let (from, to) = (clip.start_us.max(of.start_us) as f64, clip.end_us().min(of.end_us()) as f64);
    let mut ts = vec![from, to];
    for (c, r) in [(clip, p), (of, q)] {
        let at = r.iter().map(|k| c.start_us as f64 + k.at as f64 * c.duration_us as f64);
        ts.extend(at.filter(|t| (from..=to).contains(t)));
    }
    ts.sort_by(f64::total_cmp);
    let gap = |t: f64| (x.source_at(t - clip.start_us as f64) - y.source_at(t - of.start_us as f64)).abs();
    // Between two ramp points of either clip the gap is a quadratic, at most 5/4 of its largest at their ends and middle.
    a == b
        && from < to
        && ts.iter().all(|&t| gap(t) <= 400.0)
        && ts.windows(2).all(|w| gap((w[0] + w[1]) / 2.0) <= 400.0)
}

/// Makes a generated caption say exactly `kept`, some of its words, each still on a line of its own where one began
/// between it and the one before.
fn set_words(clip: &mut Clip, kept: Vec<CaptionWord>) {
    if let ClipContent::Text { text, words, .. } = &mut clip.content {
        if word_ranges(text, &kept).is_none() {
            let ranges = word_ranges(text, words).unwrap_or_default();
            let at = |word: &CaptionWord| {
                let same = |w: &CaptionWord| w.start_us == word.start_us && w.text == word.text;
                words.iter().position(same).and_then(|i| ranges.get(i))
            };
            let mut said = String::new();
            for (i, word) in kept.iter().enumerate() {
                if i > 0 {
                    let between = at(&kept[i - 1]).zip(at(word)).and_then(|(a, b)| text.get(a.end..b.start));
                    said.push(if between.is_some_and(|between| between.contains('\n')) { '\n' } else { ' ' });
                }
                said.push_str(&word.text);
            }
            *text = said;
        }
        *words = kept;
    }
}

/// Trims a text clip that `range` lies inside to the part before or after it.
fn keep_side(clip: &mut Clip, before: bool, range: TimeRange) {
    if before {
        clip.duration_us = range.start_us - clip.start_us;
        return;
    }
    // Keyframes and spoken words stay on the kept text, as when a split drops the first half.
    for k in &mut clip.keyframes {
        k.t_us -= range.end_us - clip.start_us;
    }
    shift_words(clip, range.end_us - clip.start_us);
    clip.duration_us = clip.end_us() - range.end_us;
    clip.start_us = range.end_us;
}

/// Keeps a text clip's spoken words on the same moments when its start moves `by` later.
/// Takes `range` out of a graphic that crosses it, keeping one clip: from inside it, the scene loses that time and its
/// later times move with the footage; at its end or its start, it is trimmed there and keeps its entrance and exit.
fn cut_graphic(clip: &mut Clip, range: TimeRange) {
    let (from, to) = (range.start_us - clip.start_us, range.end_us - clip.start_us);
    let old = (clip.start_us, clip.end_us());
    let ClipContent::Graphic { scene, cues, scene_us, offset_us, .. } = &mut clip.content else { return };
    if to <= 0 || from >= clip.duration_us || (from <= 0 && to >= clip.duration_us) {
        return;
    }
    if from > 0 && to < clip.duration_us {
        let length = to - from;
        crate::graphics::shift_scene(scene, cues, *offset_us + from, -length);
        *scene_us -= length;
        clip.duration_us -= length;
        clip.keyframes.retain(|k| k.t_us <= from || k.t_us >= to);
        for k in clip.keyframes.iter_mut().filter(|k| k.t_us >= to) {
            k.t_us -= length;
        }
        clip.keyframes.dedup_by_key(|k| k.t_us);
    } else if from > 0 {
        crate::graphics::retime_edges(scene_us, offset_us, old, (old.0, range.start_us));
        clip.duration_us = from;
    } else {
        crate::graphics::retime_edges(scene_us, offset_us, old, (range.end_us, old.1));
        for k in &mut clip.keyframes {
            k.t_us -= to;
        }
        clip.start_us = range.end_us;
        clip.duration_us = old.1 - range.end_us;
    }
}

fn shift_words(clip: &mut Clip, by: i64) {
    if let ClipContent::Text { words, .. } = &mut clip.content {
        for word in words {
            word.start_us = word.start_us.saturating_sub(by);
            word.end_us = word.end_us.saturating_sub(by);
        }
    }
}

/// One undo or redo entry: the project to return to, the coalesce key that made it and what the
/// step was called, for the UI to say what undo or redo will change.
struct Step {
    project: Project,
    key: Option<String>,
    label: String,
}

/// Where undo or redo would take the project, without going there.
pub struct Peek<'a> {
    pub project: &'a Project,
    pub key: Option<&'a str>,
    pub label: &'a str,
}

/// Owns the current project and its undo history.
pub struct Editor {
    pub project: Project,
    undo: Vec<Step>,
    redo: Vec<Step>,
    coalesce: Option<String>,
    pub revision: u64,
}

impl Editor {
    pub fn new(project: Project) -> Self {
        Self { project, undo: Vec::new(), redo: Vec::new(), coalesce: None, revision: 0 }
    }

    /// Applies `cmd`. Consecutive edits with the same `coalesce` key form one undo step, so
    /// callers scope keys to a gesture (one slider drag, one typing burst) or to an AI run.
    pub fn apply(&mut self, cmd: EditCmd, coalesce: Option<String>) -> Result<EditOutcome> {
        self.apply_batch(vec![cmd], coalesce)
    }

    /// Applies every command or none of them, as one undo step. The outcome selects
    /// everything the commands selected, e.g. every second half of a multi-clip split.
    pub fn apply_batch(&mut self, cmds: Vec<EditCmd>, coalesce: Option<String>) -> Result<EditOutcome> {
        self.apply_batch_checked(cmds, coalesce, |_| Ok(()))
    }

    /// Validates the result before committing history. Rejection or unwinding restores the
    /// project while preserving the current coalesce key and both history stacks.
    pub fn apply_batch_checked(
        &mut self,
        cmds: Vec<EditCmd>,
        coalesce: Option<String>,
        check: impl FnOnce(&Project) -> Result<()>,
    ) -> Result<EditOutcome> {
        let before = self.project.clone();
        let applied = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut outcome = EditOutcome::default();
            // Each edit names every clip it left alone, so a long batch would repeat the same ids by the million.
            let mut skipped = std::collections::HashSet::new();
            for (k, cmd) in cmds.into_iter().enumerate() {
                let step = self.project.apply(cmd).map_err(|error| match error.to_string() {
                    // Whoever wrote the scene finds the place by its path in the batch.
                    why if why.starts_with("GRAPHIC_BROKEN") => error.context(format!("edits[{k}]")),
                    _ => error,
                })?;
                outcome.select.extend(step.select);
                outcome.skipped.extend(step.skipped.into_iter().filter(|id| skipped.insert(id.clone())));
            }
            check(&self.project)?;
            Ok(outcome)
        }));
        let mut outcome = match applied {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(error)) => {
                self.project = before;
                return Err(error);
            }
            Err(panic) => {
                self.project = before;
                std::panic::resume_unwind(panic);
            }
        };
        (outcome.created, outcome.removed) = clip_changes(&before, &self.project);
        self.commit_project(before, coalesce);
        Ok(outcome)
    }

    /// Replaces a validated project as one undo step, using the same grouping as batches.
    pub fn replace_project_checked(
        &mut self,
        project: Project,
        coalesce: Option<String>,
        check: impl FnOnce(&Project) -> Result<()>,
    ) -> Result<()> {
        check(&project)?;
        let before = std::mem::replace(&mut self.project, project);
        self.commit_project(before, coalesce);
        Ok(())
    }

    fn commit_project(&mut self, before: Project, coalesce: Option<String>) {
        if self.project == before {
            return;
        }
        let merge = coalesce.is_some() && coalesce == self.coalesce;
        if !merge {
            self.undo.push(Step { project: before, key: coalesce.clone(), label: String::new() });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.coalesce = coalesce;
        self.redo.clear();
        self.revision += 1;
    }

    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else { return false };
        let current = std::mem::replace(&mut self.project, step.project);
        self.redo.push(Step { project: current, key: step.key, label: step.label });
        self.coalesce = None;
        self.revision += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else { return false };
        let current = std::mem::replace(&mut self.project, step.project);
        self.undo.push(Step { project: current, key: step.key, label: step.label });
        self.coalesce = None;
        self.revision += 1;
        true
    }

    /// Ends the current undo step, so the next edit starts a new one even with the same key.
    pub fn seal(&mut self) {
        self.coalesce = None;
    }

    /// The key an edit needs to merge into the newest undo step; none after a seal, undo or redo.
    pub fn coalescing(&self) -> Option<&str> {
        self.coalesce.as_deref()
    }

    /// The coalesce key of the newest undo step.
    pub fn last_key(&self) -> Option<&str> {
        self.undo.last().and_then(|step| step.key.as_deref())
    }

    /// Reverts the newest undo step if `key` made it, leaving nothing to redo: discarding an
    /// AI run must not offer it back, and redo steps were made on top of it. False when the
    /// newest step belongs to something else.
    pub fn drop_last(&mut self, key: &str) -> bool {
        if self.last_key() != Some(key) {
            return false;
        }
        if let Some(step) = self.undo.pop() {
            self.project = step.project;
            self.redo.clear();
            self.coalesce = None;
            self.revision += 1;
        }
        true
    }

    /// Makes the newest undo step, made with `key`, part of the one before it, made with `onto`, so one undo takes
    /// both back. Gives the project between the two; None when they are not the newest two.
    pub fn join_last(&mut self, onto: &str, key: &str) -> Option<Project> {
        let [.., before, last] = self.undo.as_slice() else { return None };
        if before.key.as_deref() != Some(onto) || last.key.as_deref() != Some(key) {
            return None;
        }
        self.coalesce = None;
        self.undo.pop().map(|step| step.project)
    }

    /// Takes apart what `join_last` joined: the changes since `between` are a step of their own again, made with `key`.
    pub fn split_last(&mut self, between: Project, key: &str, label: &str) {
        self.undo.push(Step { project: between, key: Some(key.into()), label: label.into() });
        self.coalesce = None;
    }

    /// Names the newest undo step; the label stays with it through undo and redo.
    pub fn name_step(&mut self, label: &str) {
        if let Some(step) = self.undo.last_mut() {
            step.label = label.into();
        }
    }

    /// The project undo (or with `redo`, redo) would restore, and the step's key and name.
    pub fn peek(&self, redo: bool) -> Option<Peek<'_>> {
        let step = if redo { self.redo.last() } else { self.undo.last() }?;
        Some(Peek { project: &step.project, key: step.key.as_deref(), label: &step.label })
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BOX_RADIUS;

    fn asset(id: &str, kind: AssetKind, secs: i64) -> Asset {
        Asset {
            id: id.into(),
            name: id.into(),
            path: format!("/tmp/{id}"),
            kind,
            duration_us: secs * 1_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        }
    }

    /// Relinked media keeps its id, so its clips stay as they were; its name follows the file unless it was given at
    /// import. A file of another kind, without the sound, or too short for the clips or the part changes nothing.
    #[test]
    fn relinked_media_keeps_its_clips_and_refuses_a_file_that_does_not_fit() {
        let mut p = Project::new("t");
        let song = Asset {
            name: "My song".into(),
            part: Some(crate::model::Part { start_us: 2_000_000, end_us: 8_000_000 }),
            credit: None,
            ..asset("song", AssetKind::Audio, 10)
        };
        p.apply(EditCmd::AddAssets { assets: vec![asset("v.mp4", AssetKind::Video, 10), song.clone()] }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "v.mp4".into(), start_us: None, track_id: None }).unwrap();
        let before = p.clone();
        let moved = |id: &str, name: &str, kind, secs| Asset {
            name: name.into(),
            path: format!("/new/{name}"),
            ..asset(id, kind, secs)
        };
        let refused = |p: &mut Project, file: Asset| {
            p.apply(EditCmd::RelinkAssets { assets: vec![file] }).unwrap_err().to_string()
        };
        assert_eq!(
            refused(&mut p, moved("v.mp4", "v.wav", AssetKind::Audio, 10)),
            "v.wav is a sound file and v.mp4 was a video"
        );
        let silent = Asset { has_audio: false, ..moved("v.mp4", "v.mov", AssetKind::Video, 10) };
        assert_eq!(refused(&mut p, silent), "v.mov has no sound and v.mp4 had");
        assert_eq!(
            refused(&mut p, moved("v.mp4", "v.mov", AssetKind::Video, 5)),
            "v.mov is 5.0 s and the clips of v.mp4 need 10.0 s of it"
        );
        assert_eq!(
            refused(&mut p, moved("song", "song.m4a", AssetKind::Audio, 7)),
            "song.m4a is 7.0 s and the clips of My song need 8.0 s of it"
        );
        assert_eq!(p, before);

        let files = vec![moved("v.mp4", "v.mov", AssetKind::Video, 12), moved("song", "song.m4a", AssetKind::Audio, 9)];
        p.apply(EditCmd::RelinkAssets { assets: files }).unwrap();
        assert_eq!(p.tracks, before.tracks);
        let video = p.asset("v.mp4").unwrap();
        assert_eq!((video.name.as_str(), video.path.as_str(), video.duration_us), ("v.mov", "/new/v.mov", 12_000_000));
        let relinked = p.asset("song").unwrap();
        assert_eq!(
            (relinked.name.as_str(), relinked.path.as_str(), relinked.part),
            ("My song", "/new/song.m4a", song.part)
        );
    }

    /// A project saved before parts existed, and any file imported but a YouTube video's part, has no part:
    /// its new clips read the whole file from its start, as before. With a part they read only the part.
    #[test]
    fn new_clips_read_the_whole_file_unless_the_asset_has_a_part() {
        let saved = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v", "kind": "video", "durationUs": 9_000_000,
            "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true, "rotation": 0});
        let old: Asset = serde_json::from_value(saved).unwrap();
        let mut part = old.clone();
        part.id = "p".into();
        part.part = Some(crate::model::Part { start_us: 3_000_000, end_us: 6_000_000 });
        let mut p = Project::new("t");
        p.apply(EditCmd::AddAssets { assets: vec![old, part] }).unwrap();
        for (id, from, length) in [("v", 0, 9_000_000), ("p", 3_000_000, 3_000_000)] {
            for cmd in [
                EditCmd::AddClip { asset_id: id.into(), start_us: Some(0), track_id: None },
                EditCmd::AddPictureInPicture { asset_id: id.into(), start_us: 0, duration_us: None },
                EditCmd::AddOverlay { asset_id: id.into(), start_us: 0, duration_us: None },
                EditCmd::AddSticker { asset_id: id.into(), start_us: 0, duration_us: None, transform: None },
            ] {
                let added = p.apply(cmd).unwrap().select[0].clone();
                let clip = p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == added).unwrap();
                let ClipContent::Media { source_in_us, .. } = clip.content else { unreachable!() };
                assert_eq!((source_in_us, clip.duration_us), (from, length), "{id}");
            }
        }
    }

    #[test]
    fn stack_copies_sit_on_a_shown_track_right_above_follow_a_split_and_fade_stays_on_the_main_track() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let a = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        // A picture in picture after the clip, on a track that is free over it but hidden.
        let pip = add(
            &mut p,
            EditCmd::AddPictureInPicture { asset_id: "b".into(), start_us: 5_000_000, duration_us: Some(1_000_000) },
        );
        let layout =
            |ids: Option<Vec<String>>, layout| EditCmd::SetLayout { width: 1080, height: 1920, clip_ids: ids, layout };
        let hidden = p.tracks[1].id.clone();
        p.apply(EditCmd::UpdateTrack {
            track_id: hidden.clone(),
            muted: None,
            hidden: Some(true),
            keep_in_place: None,
        })
        .unwrap();
        p.apply(layout(Some(vec![a.clone()]), Layout::Stack)).unwrap();
        let copies = |p: &Project| -> Vec<(usize, i64, i64)> {
            p.tracks
                .iter()
                .enumerate()
                .flat_map(|(ti, t)| t.clips.iter().map(move |c| (ti, c)))
                .filter(|(_, c)| matches!(c.content, ClipContent::Media { volume, .. } if volume == 0.0))
                .map(|(ti, c)| (ti, c.start_us, c.duration_us))
                .collect()
        };
        assert_eq!(copies(&p), vec![(1, 0, 5_000_000)], "a new shown track right above the main track");
        assert!(!p.tracks[1].hidden && p.tracks[2].id == hidden);

        // Splitting the clip and its copy together, as the playhead does with both selected, splits each once.
        let copy = p.tracks[1].clips[0].id.clone();
        let split = |clip_id: &String| EditCmd::SplitClip { clip_id: clip_id.clone(), at_us: 2_000_000 };
        let mut editor = Editor::new(p);
        editor.apply_batch(vec![split(&a), split(&copy)], None).unwrap();
        let p = &mut editor.project;
        assert_eq!(copies(p), vec![(1, 0, 2_000_000), (1, 2_000_000, 3_000_000)], "the copy splits with its clip");
        p.apply(layout(None, Layout::Fade)).unwrap();
        assert!(copies(p).is_empty(), "Fade takes both halves of the copy away");

        let refused = p.apply(layout(Some(vec![pip.clone()]), Layout::Fade)).unwrap_err().to_string();
        assert!(refused.contains("main track"), "{refused}");
    }

    #[test]
    fn a_split_screen_takes_one_picture_per_cell_and_an_adjustment_layer_stays_off_the_main_track() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let a = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let b = add(&mut p, EditCmd::AddOverlay { asset_id: "b".into(), start_us: 0, duration_us: None });
        let music = add(&mut p, EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None });
        let split = |ids: &[&String], layout| EditCmd::SplitScreen {
            clip_ids: ids.iter().map(|&id| id.clone()).collect(),
            layout,
        };
        let refused = |p: &mut Project, cmd| p.apply(cmd).unwrap_err().to_string();
        assert!(refused(&mut p, split(&[&a], SplitLayout::SideBySide)).contains("give 2 clips"));
        assert!(refused(&mut p, split(&[&a, &a], SplitLayout::SideBySide)).contains("once"));
        assert!(refused(&mut p, split(&[&a, &music], SplitLayout::SideBySide)).contains("Only video and image"));

        let key =
            |t_us| Keyframe { t_us, transform: Transform { scale: 2.0, ..Transform::default() }, ease: Ease::Linear };
        p.apply(EditCmd::SetKeyframes { clip_id: b.clone(), keyframes: vec![key(0), key(1_000_000)] }).unwrap();
        p.apply(split(&[&b, &a], SplitLayout::SideBySide)).unwrap();
        let framing = |p: &Project, id: &str| {
            let (ti, ci) = p.find_clip(id).unwrap();
            let clip = &p.tracks[ti].clips[ci];
            let ClipContent::Media { transform, .. } = clip.content else { unreachable!() };
            (transform, clip.keyframes.len())
        };
        // A 9:16 picture on a 9:16 canvas fills half of it at its own size, a quarter cut off each side.
        let half = Some(Crop { left: 0.25, top: 0.0, right: 0.25, bottom: 0.0 });
        let left = Transform { x: -0.25, crop: half, ..Transform::default() };
        assert_eq!(framing(&p, &b), (left, 0));
        assert_eq!(framing(&p, &a), (Transform { x: 0.25, ..left }, 0));

        let layer = add(&mut p, EditCmd::AddAdjustment { start_us: 0, duration_us: None, adjust: None, effects: None });
        let main = p.tracks[0].clips.clone();
        p.apply(EditCmd::MoveClip {
            clip_id: layer.clone(),
            track_id: Some(MAIN_TRACK.into()),
            start_us: 0,
            new_track: None,
        })
        .unwrap();
        assert_eq!(p.tracks[0].clips, main);
        assert_eq!(p.find_clip(&layer).map(|(ti, _)| (p.tracks[ti].kind, ti)), Some((TrackKind::Video, 1)));
    }

    /// Picture in picture as a split screen: the first clip where a new picture in picture sits, keeping its opacity
    /// and border, the second over the whole frame with plain edges. Swapped, the window goes above the other clip,
    /// and a main-track clip, which shows under every other track, is never the window.
    #[test]
    fn a_picture_in_picture_layout_keeps_its_window_above_the_full_frame_clip() {
        let mut p = project();
        let wide = Asset { width: 1920, height: 1080, ..asset("wide", AssetKind::Video, 3) };
        p.apply(EditCmd::AddAssets { assets: vec![wide] }).unwrap();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let main = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let screen =
            add(&mut p, EditCmd::AddPictureInPicture { asset_id: "wide".into(), start_us: 0, duration_us: None });
        let camera = add(&mut p, EditCmd::AddOverlay { asset_id: "b".into(), start_us: 0, duration_us: None });
        let border = Shape { border_width: 6.0, border_color: "#ff0000".into(), ..Shape::default() };
        let rounded = Shape { radius: PIP_RADIUS, shadow: PIP_SHADOW, ..border.clone() };
        let framed = |id: &str, transform, shape| {
            let mut cmd = update(id);
            if let EditCmd::UpdateClip { transform: t, shape: s, .. } = &mut cmd {
                (*t, *s) = (transform, Some(shape));
            }
            cmd
        };
        p.apply(framed(
            &camera,
            Some(Transform { rotation: 15.0, opacity: 0.8, ..Transform::default() }),
            border.clone(),
        ))
        .unwrap();
        p.apply(framed(&screen, None, rounded.clone())).unwrap();
        let key = |t_us| Keyframe {
            t_us,
            transform: Transform { scale: 2.0, opacity: 0.8, ..Transform::default() },
            ease: Ease::Linear,
        };
        p.apply(EditCmd::SetKeyframes { clip_id: camera.clone(), keyframes: vec![key(0), key(1_000_000)] }).unwrap();
        let media = |p: &Project, id: &str| {
            let (ti, ci) = p.find_clip(id).unwrap();
            let clip = &p.tracks[ti].clips[ci];
            let ClipContent::Media { transform, shape, .. } = &clip.content else { unreachable!() };
            (ti, *transform, shape.clone(), clip.keyframes.len())
        };
        let mut fresh = p.clone();
        let new =
            add(&mut fresh, EditCmd::AddPictureInPicture { asset_id: "b".into(), start_us: 0, duration_us: None });
        let (_, window, shape, _) = media(&fresh, &new);
        let whole =
            |p: &Project, asset: &str| cell_transform(&p.canvas, p.asset(asset).unwrap(), [0.0, 0.0, 1.0, 1.0], 1.0);
        let plain = Shape { radius: 0.0, shadow: 0.0, ..border.clone() };
        let pip = |ids: [&String; 2]| EditCmd::SplitScreen {
            clip_ids: ids.map(String::clone).to_vec(),
            layout: SplitLayout::PictureInPicture,
        };

        p.apply(pip([&camera, &screen])).unwrap();
        assert_eq!(shape.map(|s| (s.radius, s.shadow)), Some((PIP_RADIUS, PIP_SHADOW)));
        assert_eq!(media(&p, &camera), (2, Transform { opacity: 0.8, ..window }, Some(rounded.clone()), 0));
        assert_eq!(media(&p, &screen), (1, whole(&p, "wide"), Some(plain.clone()), 0));

        p.tracks[1].muted = true;
        p.apply(pip([&screen, &camera])).unwrap();
        let corner = picture_in_picture(&p.canvas, p.asset("wide").unwrap());
        assert_eq!(
            media(&p, &screen),
            (2, corner, Some(rounded.clone()), 0),
            "the window goes above the clip it sits over"
        );
        assert_eq!(media(&p, &camera), (1, Transform { opacity: 0.8, ..whole(&p, "b") }, Some(plain.clone()), 0));
        assert_eq!(p.tracks.len(), 3, "the window's old track goes once it is empty");
        assert!(
            p.tracks[2].muted && !p.tracks[1].muted,
            "the window's sound stays muted and the other clip's stays on"
        );

        let before = p.clone();
        let refused = p.apply(pip([&main, &camera])).unwrap_err().to_string();
        assert!(refused.contains("main-track"), "{refused}");
        assert_eq!(p, before);
        p.apply(pip([&camera, &main])).unwrap();
        assert_eq!(media(&p, &main), (0, whole(&p, "a"), None, 0));
        assert_eq!(media(&p, &camera).2, Some(rounded));
        let halves = EditCmd::SplitScreen { clip_ids: vec![camera.clone(), main], layout: SplitLayout::TopAndBottom };
        p.apply(halves).unwrap();
        assert_eq!(media(&p, &camera).2, Some(plain), "the window's corners and shadow stay in the corner");
    }

    #[test]
    fn a_shorter_song_replaces_one_that_runs_past_the_video() {
        let mut p = project();
        p.apply(EditCmd::AddAssets {
            assets: vec![asset("song", AssetKind::Audio, 12), asset("jingle", AssetKind::Audio, 4)],
        })
        .unwrap();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let add = EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None };
        let music = p.apply(add).unwrap().select[0].clone();
        let replace = |id: &str| EditCmd::ReplaceClip { clip_id: music.clone(), asset_id: id.into() };
        let too_short = p.clone().apply(replace("jingle")).unwrap_err().to_string();
        assert!(too_short.contains("is 4.0 s and the clip needs 5.0 s"), "{too_short}");
        p.apply(replace("song")).unwrap();
        let clip = &p.tracks[1].clips[0];
        assert_eq!((clip.start_us, clip.duration_us), (0, 12_000_000));
        // Sound alone is the whole project, so all of it is needed.
        let main = p.tracks[0].clips[0].id.clone();
        p.apply(EditCmd::DeleteClips { clip_ids: vec![main] }).unwrap();
        assert!(p.apply(replace("jingle")).is_err());
    }

    fn project() -> Project {
        let mut p = Project::new("t");
        p.apply(EditCmd::AddAssets {
            assets: vec![
                asset("a", AssetKind::Video, 5),
                asset("b", AssetKind::Video, 3),
                asset("m", AssetKind::Audio, 20),
            ],
        })
        .unwrap();
        p
    }

    #[test]
    fn a_clip_put_between_main_track_clips_opens_its_time_on_the_other_tracks() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let first = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let music = add(&mut p, EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None });
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let text = |start_us| EditCmd::AddText { start_us, text: "Hi".into(), style: style.clone() };
        let title = add(&mut p, text(6_000_000));
        let starts = |p: &Project| {
            [&title, &music].map(|id| p.find_clip(id).map(|(ti, ci)| p.tracks[ti].clips[ci].start_us).unwrap())
        };
        // 3 s of b between the two 5 s clips: the second one and the title over it move on, the music stays.
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: Some(5_000_000), track_id: None }).unwrap();
        assert_eq!((p.tracks[0].clips[2].start_us, starts(&p)), (8_000_000, [9_000_000, 0]));
        // Appended at the end or moved along the main track, nothing else moves, also text after the end.
        let end = add(&mut p, text(14_000_000));
        let end_start = |p: &Project| p.find_clip(&end).map(|(ti, ci)| p.tracks[ti].clips[ci].start_us).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let along = EditCmd::MoveClip {
            clip_id: first.clone(),
            track_id: Some(MAIN_TRACK.into()),
            start_us: 9_000_000,
            new_track: None,
        };
        p.apply(along).unwrap();
        assert_eq!((starts(&p), end_start(&p)), ([9_000_000, 0], 14_000_000));
        // A duplicate goes in right after its original, now 3 to 8 s.
        p.apply(EditCmd::DuplicateClip { clip_id: first }).unwrap();
        assert_eq!((starts(&p), end_start(&p)), ([14_000_000, 0], 19_000_000));
        // A picture in picture dragged down onto the main track keeps its detached sound under it.
        let pip = add(&mut p, EditCmd::AddPictureInPicture { asset_id: "b".into(), start_us: 0, duration_us: None });
        let sound = add(&mut p, EditCmd::DetachAudio { clip_id: pip.clone() });
        let down = EditCmd::MoveClip { clip_id: pip, track_id: Some(MAIN_TRACK.into()), start_us: 0, new_track: None };
        p.apply(down).unwrap();
        let sound_start = p.find_clip(&sound).map(|(ti, ci)| p.tracks[ti].clips[ci].start_us).unwrap();
        assert_eq!((p.tracks[0].clips[0].duration_us, sound_start), (3_000_000, 0));
        assert_eq!((starts(&p), end_start(&p)), ([14_000_000, 0], 19_000_000));
    }

    #[test]
    fn duplicate_as_layer_copies_clips_onto_a_new_track_right_above_their_own() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let first = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let second = add(&mut p, EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None });
        let pip_cmd = EditCmd::AddPictureInPicture { asset_id: "b".into(), start_us: 1_000_000, duration_us: None };
        let pip = add(&mut p, pip_cmd);
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let title = add(&mut p, EditCmd::AddText { start_us: 0, text: "Hi".into(), style });
        let before = p.clone();
        assert!(p.apply(EditCmd::DuplicateAsLayer { clip_ids: vec![first.clone(), title] }).is_err());
        assert_eq!(p, before);

        let out = p.apply(EditCmd::DuplicateAsLayer { clip_ids: vec![pip, first.clone(), second] }).unwrap();
        let silent = |clip: &Clip| {
            let mut clip = Clip { layer: true, ..clip.clone() };
            if let ClipContent::Media { volume, .. } = &mut clip.content {
                *volume = 0.0;
            }
            clip
        };
        let copies = |track: &Track, originals: &[Clip]| {
            track.clips.len() == originals.len()
                && track.clips.iter().zip(originals).all(|(copy, original)| {
                    let copy = Clip { id: original.id.clone(), ..copy.clone() };
                    copy != *original && copy == silent(original)
                })
        };
        assert_eq!(p.tracks.len(), 5);
        assert_eq!(
            [&p.tracks[0], &p.tracks[2], &p.tracks[4]],
            [&before.tracks[0], &before.tracks[1], &before.tracks[2]]
        );
        assert!(copies(&p.tracks[1], &before.tracks[0].clips) && copies(&p.tracks[3], &before.tracks[1].clips));
        assert!([1, 3].iter().all(|&i| p.tracks[i].kind == TrackKind::Video));
        let selected: Vec<&String> = [3, 1].iter().flat_map(|&i| p.tracks[i].clips.iter().map(|c| &c.id)).collect();
        assert_eq!(out.select.iter().collect::<Vec<_>>(), selected);
        // A layout replaces the clip's Stack copy, never a layer the user made of it, and leaves the layers as they are:
        // it never places them, and refuses when only layers are chosen.
        assert!(crate::layout::stack_copies(&p, std::slice::from_ref(&first)).is_empty());
        p.apply(EditCmd::SetLayout {
            width: 1080,
            height: 1920,
            clip_ids: Some(vec![first.clone()]),
            layout: Layout::Stack,
        })
        .unwrap();
        let stack = crate::layout::stack_copies(&p, std::slice::from_ref(&first));
        let layer = add(&mut p, EditCmd::DuplicateAsLayer { clip_ids: vec![first.clone()] });
        assert_eq!(crate::layout::stack_copies(&p, std::slice::from_ref(&first)), stack);
        assert!(crate::layout::targets(&p, None).unwrap().iter().all(|(c, _)| !c.layer));
        let laid = p.clone();
        let only_layer =
            EditCmd::SetLayout { width: 1080, height: 1920, clip_ids: Some(vec![layer]), layout: Layout::Stack };
        assert!(p.apply(only_layer).unwrap_err().to_string().contains("A layout leaves layer copies as they are"));
        assert_eq!(p, laid);
        let shape_cmd = EditCmd::AddShape {
            start_us: 0,
            duration_us: None,
            kind: ShapeKind::Rectangle,
            style: None,
            transform: None,
        };
        let shape = add(&mut p, shape_cmd);
        let shape_layer = add(&mut p, EditCmd::DuplicateAsLayer { clip_ids: vec![shape] });
        let fade = EditCmd::SetLayout {
            width: 1080,
            height: 1920,
            clip_ids: Some(vec![shape_layer, first.clone()]),
            layout: Layout::Fade,
        };
        p.apply(fade).unwrap();

        // Layer copies need format 3, which Nuzky 0.1.15 does not open, so it never saves them without the mark.
        let saved = serde_json::to_vec(&crate::format::Saved::new(&p)).unwrap();
        let opened = crate::format::read(&saved).unwrap();
        assert_eq!((opened.version, opened.project.version, opened.newer()), (3, 3, false));
        let layers: Vec<String> =
            p.tracks.iter().flat_map(|t| &t.clips).filter(|c| c.layer).map(|c| c.id.clone()).collect();
        p.apply(EditCmd::DeleteClips { clip_ids: layers }).unwrap();
        assert_eq!(p.version, 1);
    }

    /// A batch names each clip it left alone once, however many of its edits left it alone: 200 motions over clips
    /// that already move would otherwise list every clip 200 times, and thousands of edits over thousands of clips
    /// would fill memory with the same ids.
    #[test]
    fn a_batch_lists_each_skipped_clip_once() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        for at_us in (1..10).map(|i| i * 500_000) {
            let clip_id =
                p.tracks[0].clips.iter().find(|c| c.start_us < at_us && c.end_us() > at_us).unwrap().id.clone();
            p.apply(EditCmd::SplitClip { clip_id, at_us }).unwrap();
        }
        let range = Some(TimeRange { start_us: 0, end_us: 5_000_000 });
        let motion = || EditCmd::ApplyMotion { clip_id: None, range, kind: MotionKind::PushIn, strength: 0.1 };
        p.apply(motion()).unwrap();
        let moving = p.tracks[0].clips.iter().filter(|c| !c.keyframes.is_empty()).count();
        assert!(moving >= 10, "{moving}");
        let mut editor = Editor::new(p);
        let outcome = editor.apply_batch((0..200).map(|_| motion()).collect(), None).unwrap();
        assert_eq!(outcome.skipped.len(), moving);
    }

    #[test]
    fn thumbnails_stay_one_per_format_and_keep_their_frame_through_cuts() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let thumbnail = |format, time_us| EditCmd::SetThumbnail {
            thumbnail: Thumbnail {
                format,
                time_us,
                image: None,
                frame: Transform::default(),
                background: Default::default(),
                texts: Vec::new(),
                outline: None,
                overlays: Vec::new(),
            },
        };
        p.apply(thumbnail(ThumbnailFormat::Youtube16x9, 1_000_000)).unwrap();
        p.apply(thumbnail(ThumbnailFormat::Cover9x16, 4_500_000)).unwrap();
        p.apply(thumbnail(ThumbnailFormat::Cover9x16, 4_000_000)).unwrap();
        let times = |p: &Project| p.thumbnails.iter().map(|t| (t.format, t.time_us)).collect::<Vec<_>>();
        assert_eq!(times(&p), [(ThumbnailFormat::Cover9x16, 4_000_000), (ThumbnailFormat::Youtube16x9, 1_000_000)]);
        // A second before the cover's frame goes and half a second ends at it; the earlier frame stays.
        let ranges = vec![
            TimeRange { start_us: 2_000_000, end_us: 3_000_000 },
            TimeRange { start_us: 3_500_000, end_us: 4_200_000 },
        ];
        p.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
        assert_eq!(times(&p), [(ThumbnailFormat::Cover9x16, 2_500_000), (ThumbnailFormat::Youtube16x9, 1_000_000)]);
        p.apply(EditCmd::RemoveThumbnail { format: ThumbnailFormat::Youtube16x9 }).unwrap();
        assert_eq!(times(&p), [(ThumbnailFormat::Cover9x16, 2_500_000)]);
    }

    fn main_layout(p: &Project) -> Vec<(i64, i64)> {
        p.tracks[0].clips.iter().map(|c| (c.start_us / 1000, c.duration_us / 1000)).collect()
    }

    #[test]
    fn a_template_is_one_undo_step_and_stays_within_its_limits() {
        let mut editor = Editor::new(Project::new("talk"));
        let template = |name: &str, text: &str| ProjectTemplate {
            name: name.into(),
            summaries: vec!["A new shot every 1.6 s".into()],
            text: text.into(),
        };
        let set = |t: Option<ProjectTemplate>| EditCmd::SetTemplate { template: t };
        editor.apply(set(Some(template("reel.mp4", "# Template: reel.mp4\n"))), None).unwrap();
        assert_eq!(editor.project.template.as_ref().map(|t| t.name.as_str()), Some("reel.mp4"));
        editor.apply(set(None), None).unwrap();
        assert!(editor.project.template.is_none());
        editor.undo();
        assert_eq!(editor.project.template.as_ref().map(|t| t.name.as_str()), Some("reel.mp4"));
        let long = "a".repeat(crate::model::MAX_TEMPLATE_CHARS + 1);
        assert!(editor.apply(set(Some(template("reel.mp4", &long))), None).is_err());
        assert!(editor.apply(set(Some(template("", "# T\n"))), None).is_err());
        assert!(editor.apply(set(Some(template("a\nb", "# T\n"))), None).is_err());
        let json = serde_json::to_string(&editor.project).unwrap();
        assert!(json.contains("\"template\":{\"name\":\"reel.mp4\""), "{json}");
        let without = serde_json::to_string(&Project::new("talk")).unwrap();
        assert!(!without.contains("template"), "a project without one saves as before: {without}");
    }

    #[test]
    fn typing_a_script_is_one_undo_step_and_it_stays_within_its_limit() {
        let mut editor = Editor::new(Project::new("talk"));
        let script = |text: &str| EditCmd::SetScript { text: text.into() };
        editor.apply(script("Three tips"), Some("script:1".into())).unwrap();
        editor.apply(script("Three tips for better sound."), Some("script:1".into())).unwrap();
        assert_eq!(editor.project.script, "Three tips for better sound.");
        editor.undo();
        assert_eq!(editor.project.script, "");
        assert!(!editor.can_undo());
        editor.redo();
        let long = "a".repeat(MAX_SCRIPT_CHARS + 1);
        let error = editor.apply(script(&long), None).unwrap_err().to_string();
        assert!(error.contains("keep it to 60000 at most"), "{error}");
        assert_eq!(editor.project.script, "Three tips for better sound.");
        editor.apply(script(" \n "), None).unwrap();
        assert_eq!(editor.project.script, "", "a script of only spaces is no script");
    }

    #[test]
    fn checked_batch_rejection_preserves_project_history_and_coalescing() {
        let mut editor = Editor::new(Project::new("original"));
        let rename = |name: &str| EditCmd::RenameProject { name: name.into() };
        editor.apply(rename("first"), Some("gesture".into())).unwrap();
        let before = editor.project.clone();
        assert!(editor.apply_batch_checked(vec![rename("rejected")], None, |_| bail!("invalid")).is_err());
        assert_eq!(editor.project, before);
        assert_eq!(editor.revision, 1);
        editor.apply(rename("second"), Some("gesture".into())).unwrap();
        editor.undo();
        assert_eq!(editor.project.name, "original");
        assert!(!editor.can_undo());
        assert!(editor.apply_batch_checked(vec![rename("rejected")], None, |_| bail!("invalid")).is_err());
        assert!(editor.can_redo());
        editor.redo();
        assert_eq!(editor.project.name, "second");
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            editor.apply_batch_checked(vec![rename("panic")], None, |_| panic!("validator"))
        }));
        assert!(panic.is_err());
        assert_eq!(editor.project.name, "second");
        assert_eq!(editor.revision, 4);
    }

    #[test]
    fn checked_replacement_shares_batch_history_and_coalescing() {
        let original = Project::new("original");
        let mut editor = Editor::new(original.clone());
        editor.apply(EditCmd::RenameProject { name: "first".into() }, Some("gesture".into())).unwrap();
        let replacement = project();
        editor.replace_project_checked(replacement.clone(), Some("gesture".into()), |_| Ok(())).unwrap();
        assert_eq!(editor.project, replacement);
        assert_eq!(editor.revision, 2);
        assert_eq!(editor.last_key(), Some("gesture"));
        assert!(editor.undo());
        assert_eq!(editor.project, original);
        assert!(!editor.can_undo());
        assert!(editor.redo());
        assert_eq!(editor.project, replacement);
        assert_eq!(editor.revision, 4);
        editor.seal();
        let next = Project::new("next");
        editor.replace_project_checked(next.clone(), Some("gesture".into()), |_| Ok(())).unwrap();
        assert!(editor.undo());
        assert_eq!(editor.project, replacement);
        editor.replace_project_checked(next.clone(), None, |_| Ok(())).unwrap();
        assert!(!editor.can_redo());
        assert_eq!(editor.revision, 7);
        assert!(editor.undo());
        assert_eq!(editor.project, replacement);
        assert!(editor.redo());
        assert_eq!(editor.project, next);
    }

    #[test]
    fn checked_replacement_rejection_and_noop_preserve_history() {
        let original = Project::new("original");
        let mut editor = Editor::new(original.clone());
        editor.replace_project_checked(original.clone(), None, |_| Ok(())).unwrap();
        assert_eq!(editor.revision, 0);
        assert!(!editor.can_undo());
        editor.apply(EditCmd::RenameProject { name: "first".into() }, Some("gesture".into())).unwrap();
        let before = editor.project.clone();
        assert!(editor.replace_project_checked(project(), None, |_| bail!("invalid")).is_err());
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            editor.replace_project_checked(project(), None, |_| panic!("validator"))
        }));
        assert!(panic.is_err());
        assert_eq!(editor.project, before);
        assert_eq!(editor.revision, 1);
        editor.replace_project_checked(before, None, |_| Ok(())).unwrap();
        let replacement = project();
        editor.replace_project_checked(replacement.clone(), Some("gesture".into()), |_| Ok(())).unwrap();
        assert!(editor.undo());
        assert_eq!(editor.project, original);
        assert!(!editor.can_undo());
        assert!(editor.replace_project_checked(project(), None, |_| bail!("invalid")).is_err());
        editor.replace_project_checked(original, None, |_| Ok(())).unwrap();
        assert_eq!(editor.revision, 3);
        assert!(!editor.can_undo());
        assert!(editor.can_redo());
        assert!(editor.redo());
        assert_eq!(editor.project, replacement);
    }

    #[test]
    fn the_video_ends_with_its_last_picture_and_music_past_it_is_cut() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        // Sound alone sets the length.
        assert_eq!(p.duration_us(), 20_000_000);
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        assert_eq!(p.duration_us(), 5_000_000);
    }

    #[test]
    fn music_stays_in_place_through_ripple_cuts_and_detached_sound_does_not() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        let video = p.tracks[0].clips[0].id.clone();
        p.apply(EditCmd::DetachAudio { clip_id: video }).unwrap();
        let music = p.tracks.iter().find(|t| t.keep_in_place).map(|t| t.id.clone()).unwrap();
        let sound =
            p.tracks.iter().find(|t| t.kind == TrackKind::Audio && !t.keep_in_place).map(|t| t.id.clone()).unwrap();
        assert_eq!(
            p.tracks.iter().filter(|t| t.kind == TrackKind::Audio).count(),
            2,
            "detached sound gets its own track"
        );
        p.apply(EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us: 0, end_us: 1_000_000 }],
            keep_track_ids: None,
        })
        .unwrap();
        let end = |p: &Project, id: &str| p.tracks.iter().find(|t| t.id == id).unwrap().clips[0].end_us();
        assert_eq!((end(&p, &music), end(&p, &sound)), (20_000_000, 4_000_000));
        p.apply(EditCmd::UpdateTrack {
            track_id: music.clone(),
            muted: None,
            hidden: None,
            keep_in_place: Some(false),
        })
        .unwrap();
        p.apply(EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us: 0, end_us: 1_000_000 }],
            keep_track_ids: None,
        })
        .unwrap();
        assert_eq!(end(&p, &music), 19_000_000);
    }

    #[test]
    fn unlinked_tracks_stay_put_when_main_track_clips_are_trimmed_deleted_or_inserted() {
        let setup = |linked: bool| {
            let mut p = project();
            let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
            let first = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
            add(&mut p, EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None });
            p.apply(EditCmd::DetachAudio { clip_id: first.clone() }).unwrap();
            p.apply(EditCmd::SetLayout {
                width: 1080,
                height: 1920,
                clip_ids: Some(vec![first.clone()]),
                layout: Layout::Stack,
            })
            .unwrap();
            add(&mut p, EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None });
            let style: TextStyle =
                serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
            add(&mut p, EditCmd::AddText { start_us: 5_500_000, text: "Hi".into(), style });
            p.apply(EditCmd::LinkTracks { linked }).unwrap();
            (p, first)
        };
        let others = |p: &Project| -> Vec<(String, i64, i64)> {
            let others = p.tracks.iter().filter(|t| t.id != MAIN_TRACK);
            others.flat_map(|t| t.clips.iter().map(|c| (t.id.clone(), c.start_us, c.duration_us))).collect()
        };
        let tracks = |p: &Project| p.tracks.iter().filter(|t| t.id != MAIN_TRACK).cloned().collect::<Vec<_>>();
        let speed = |id: &str| -> EditCmd {
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": id, "speed": 2})).unwrap()
        };
        for linked in [false, true] {
            let (before, first) = setup(linked);
            let file = serde_json::to_value(&before).unwrap();
            assert_eq!((file["version"].as_u64(), file.get("unlinked").is_some()), (Some(2 - linked as u64), !linked));
            let edits = [
                (
                    EditCmd::TrimClip {
                        clip_id: first.clone(),
                        start_us: 0,
                        duration_us: 4_000_000,
                        source_in_us: None,
                    },
                    4_000_000..5_000_000,
                ),
                (
                    EditCmd::TrimClip {
                        clip_id: first.clone(),
                        start_us: 1_000_000,
                        duration_us: 4_000_000,
                        source_in_us: Some(1_000_000),
                    },
                    0..1_000_000,
                ),
                (EditCmd::DeleteClips { clip_ids: vec![first.clone()] }, 0..5_000_000),
            ];
            for (edit, cut) in edits {
                let mut p = before.clone();
                p.apply(edit.clone()).unwrap();
                let second = p.tracks[0].clips.iter().find(|c| c.id != first).unwrap();
                assert_eq!(second.start_us, 5_000_000 - (cut.end - cut.start), "{edit:?}");
                if linked {
                    let mut rippled = before.clone();
                    let ranges = vec![TimeRange { start_us: cut.start, end_us: cut.end }];
                    rippled.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
                    assert_eq!(others(&p), others(&rippled), "{edit:?}");
                } else {
                    assert_eq!(tracks(&p), tracks(&before), "{edit:?}");
                }
            }
            if !linked {
                let kept = before.tracks.iter().filter(|t| t.id != MAIN_TRACK).map(|t| t.id.clone()).collect();
                let q = TimeRange { start_us: 1_000_000, end_us: 2_000_000 };
                for edit in [
                    speed(&first),
                    EditCmd::AddClip { asset_id: "b".into(), start_us: Some(0), track_id: None },
                    EditCmd::FreezeFrame { clip_id: first.clone(), at_us: 2_000_000, duration_us: None },
                    EditCmd::RippleDeleteRanges { ranges: vec![q], keep_track_ids: Some(kept) },
                ] {
                    let mut p = before.clone();
                    p.apply(edit.clone()).unwrap();
                    assert_ne!(p.tracks[0].clips, before.tracks[0].clips, "{edit:?}");
                    assert_eq!(tracks(&p), tracks(&before), "{edit:?}");
                }
            }
        }
    }

    /// Only music keeps its place: a kept main track would leave the cut picture out of sync.
    #[test]
    fn only_audio_tracks_keep_their_place_through_ripple_cuts() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let keep = |id: &str| EditCmd::UpdateTrack {
            track_id: id.into(),
            muted: None,
            hidden: None,
            keep_in_place: Some(true),
        };
        let error = p.apply(keep(MAIN_TRACK)).unwrap_err();
        assert!(error.to_string().contains("Only audio tracks"), "{error:#}");
        // A project written before that was checked still cuts its main track.
        p.tracks[0].keep_in_place = true;
        p.apply(EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us: 0, end_us: 1_000_000 }],
            keep_track_ids: None,
        })
        .unwrap();
        assert_eq!(p.tracks[0].clips[0].duration_us, 4_000_000);
    }

    /// A freeze holds the frame shown at the playhead, pushes what follows along, stretches when trimmed from either
    /// side and never takes a speed or sound, which would make it play or divide by its speed of 0.
    #[test]
    fn a_freeze_frame_holds_the_frame_at_the_playhead_and_trims_like_a_picture() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let clip = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let change = |id: &str, field: &str, value: serde_json::Value| -> EditCmd {
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": id, field: value})).unwrap()
        };
        p.apply(change(&clip, "speed", 2.0.into())).unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let title = add(&mut p, EditCmd::AddText { start_us: 2_000_000, text: "Hi".into(), style });
        let freeze = |at_us| EditCmd::FreezeFrame { clip_id: clip.clone(), at_us, duration_us: None };
        // At 1 s of a clip at 2x the picture is 2 s into the file.
        let still = add(&mut p, freeze(1_000_000));
        assert_eq!(main_layout(&p), vec![(0, 1000), (1000, 3000), (4000, 1500)]);
        let source = |p: &Project, id: &str| match p.find_clip(id).map(|(ti, ci)| &p.tracks[ti].clips[ci].content) {
            Some(ClipContent::Media { source_in_us, speed, volume, .. }) => (*source_in_us, *speed, *volume),
            _ => panic!("no media clip {id}"),
        };
        assert_eq!(source(&p, &still), (2_000_000, 0.0, 0.0));
        assert_eq!(p.find_clip(&title).map(|(ti, ci)| p.tracks[ti].clips[ci].start_us), Some(5_000_000));
        // Within a frame of the clip's start it goes before it, holding the frame shown there.
        let before = add(&mut p, freeze(10_000));
        assert_eq!((source(&p, &before).0, main_layout(&p)[0]), (20_000, (0, 3000)));
        // Trimmed from either edge it only gets longer or shorter.
        let trim = |start_us, duration_us| EditCmd::TrimClip {
            clip_id: still.clone(),
            start_us,
            duration_us,
            source_in_us: Some(0),
        };
        p.apply(trim(4_000_000, 1_000_000)).unwrap();
        p.apply(trim(4_000_000, 10_000_000)).unwrap();
        assert_eq!((main_layout(&p)[2], source(&p, &still).0), ((4000, 10_000), 2_000_000));
        p.apply(trim(3_500_000, 10_500_000)).unwrap();
        assert_eq!((main_layout(&p)[2], source(&p, &still).0), ((4000, 10_500), 2_000_000));
        for refused in [
            change(&still, "speed", 1.0.into()),
            change(&still, "volume", 1.0.into()),
            change(&still, "cleanVoice", true.into()),
            EditCmd::DetachAudio { clip_id: still.clone() },
            EditCmd::ReplaceClip { clip_id: still.clone(), asset_id: "b".into() },
            EditCmd::FreezeFrame { clip_id: still.clone(), at_us: 5_000_000, duration_us: None },
        ] {
            assert!(p.clone().apply(refused.clone()).is_err(), "{refused:?}");
        }
        // Split, it stays the same frame.
        p.apply(EditCmd::SplitClip { clip_id: still.clone(), at_us: 6_000_000 }).unwrap();
        assert_eq!(source(&p, &p.tracks[0].clips[3].id.clone()), (2_000_000, 0.0, 0.0));
        // On an overlay track it pushes the rest of its clip along, also when stretched.
        let pip = add(&mut p, EditCmd::AddPictureInPicture { asset_id: "b".into(), start_us: 0, duration_us: None });
        let overlay = |p: &Project| {
            let ti = p.find_clip(&pip).unwrap().0;
            p.tracks[ti].clips.iter().map(|c| (c.start_us / 1000, c.duration_us / 1000)).collect::<Vec<_>>()
        };
        let held = add(&mut p, EditCmd::FreezeFrame { clip_id: pip.clone(), at_us: 1_000_000, duration_us: None });
        assert_eq!(overlay(&p), [(0, 1000), (1000, 3000), (4000, 2000)]);
        let stretch =
            EditCmd::TrimClip { clip_id: held, start_us: 1_000_000, duration_us: 4_000_000, source_in_us: None };
        p.apply(stretch).unwrap();
        assert_eq!(overlay(&p), [(0, 1000), (1000, 4000), (5000, 2000)]);
    }

    #[test]
    fn deleting_on_main_track_closes_the_gap() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        let style = TextStyle {
            font_family: None,
            font_size: 40.0,
            color: "#fff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
            stroke_color: "#000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        let seg =
            |start_us, end_us, text: &str| CaptionSegment { start_us, end_us, text: text.into(), words: Vec::new() };
        let segments = vec![seg(1_000_000, 2_000_000, "over a"), seg(6_000_000, 7_000_000, "over b")];
        p.apply(EditCmd::AddCaptions {
            segments,
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let first = p.tracks[0].clips[0].id.clone();
        let cut = copied(&p, &first);
        let mut without_file = p.clone();
        p.apply(EditCmd::DeleteClips { clip_ids: vec![first] }).unwrap();
        assert_eq!(main_layout(&p), vec![(0, 3000)]);
        without_file.apply(EditCmd::RemoveAsset { asset_id: "a".into() }).unwrap();
        assert_eq!(without_file.tracks, p.tracks, "removing its file moves the captions as deleting the clip does");
        // The caption over the deleted clip goes and the next one moves with its picture; kept music stays.
        let spans = |p: &Project| -> Vec<_> {
            let captions = p.tracks.iter().find(|t| t.is_captions()).unwrap();
            captions.clips.iter().map(|c| (c.start_us, c.end_us())).collect()
        };
        assert_eq!(spans(&p), vec![(1_000_000, 2_000_000)]);
        let music = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap();
        assert_eq!((music.clips[0].start_us, music.clips[0].duration_us), (0, 20_000_000));
        // Pasting the clip back opens its time again, so the caption returns over its picture.
        p.apply(EditCmd::PasteClips { clips: vec![cut], at_us: 0 }).unwrap();
        assert_eq!(main_layout(&p), vec![(0, 5000), (5000, 3000)]);
        assert_eq!(spans(&p), vec![(6_000_000, 7_000_000)]);
    }

    #[test]
    fn moving_on_main_track_reorders() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let b = p.tracks[0].clips[1].id.clone();
        p.apply(EditCmd::MoveClip {
            clip_id: b.clone(),
            track_id: Some(MAIN_TRACK.into()),
            start_us: 0,
            new_track: None,
        })
        .unwrap();
        assert_eq!(p.tracks[0].clips[0].id, b);
        assert_eq!(main_layout(&p), vec![(0, 3000), (3000, 5000)]);
    }

    #[test]
    fn an_overlay_fills_the_frame_only_when_filling_does_not_enlarge_it() {
        let canvas = Canvas { width: 1080, height: 1920, ..Project::new("t").canvas };
        let sized = |width, height| Asset { width, height, ..asset("p", AssetKind::Image, 0) };
        // 4K landscape over a vertical frame: cropped at the sides, still shrunk.
        assert_eq!(overlay_transform(&canvas, &sized(3840, 2160)).scale, 3.16);
        assert_eq!(overlay_transform(&canvas, &sized(1080, 1920)).scale, 1.0);
        // A side shorter than the frame's would be enlarged by filling, so it stays fitted.
        assert_eq!(overlay_transform(&canvas, &sized(1920, 1080)), Transform::default());
        assert_eq!(overlay_transform(&canvas, &sized(1079, 4000)), Transform::default());
    }

    #[test]
    fn picture_in_picture_sits_in_the_top_right_corner_above_the_main_track() {
        let mut p = project();
        let wide = Asset { width: 1920, height: 1080, ..asset("wide", AssetKind::Video, 4) };
        let photo = Asset { width: 1000, height: 1000, ..asset("photo", AssetKind::Image, 0) };
        p.apply(EditCmd::AddAssets { assets: vec![wide, photo] }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let pip = |p: &mut Project, asset: &str, start_us, duration_us| {
            let cmd = EditCmd::AddPictureInPicture { asset_id: asset.into(), start_us, duration_us };
            let id = p.apply(cmd).unwrap().select[0].clone();
            let (ti, ci) = p.find_clip(&id).unwrap();
            let clip = &p.tracks[ti].clips[ci];
            let ClipContent::Media { shape, .. } = &clip.content else { panic!() };
            assert_eq!(shape.as_ref().map(|s| (s.radius, s.shadow)), Some((PIP_RADIUS, PIP_SHADOW)));
            let bounds = crate::render::layer_bounds(p, clip.start_us, &mut crate::text::TextRenderer::new());
            let corners = bounds.iter().find(|b| b.0 == id).unwrap().1;
            (ti, clip.start_us, clip.duration_us, corners)
        };
        // Vertical: inside the Reels and TikTok safe area, against its top right corner.
        let (track, start, duration, [tl, tr, br, _]) = pip(&mut p, "wide", 1_000_000, None);
        let area = p.canvas.safe_area().unwrap();
        assert_eq!((track, start, duration), (1, 1_000_000, 4_000_000));
        assert!((tr[0] - area.right).abs() < 0.01 && (tr[1] - area.top).abs() < 0.01, "{tr:?}");
        assert!(
            ((tr[0] - tl[0]) - 0.45 * 1080.0).abs() < 0.01
                && ((br[1] - tr[1]) - 0.45 * 1080.0 * 9.0 / 16.0).abs() < 0.01
        );
        // Another one over the first goes on a new track above it; an image lasts 3 s or as asked.
        assert_eq!(pip(&mut p, "photo", 2_000_000, None).0, 2);
        assert_eq!(pip(&mut p, "photo", 6_000_000, Some(500_000)).2, 500_000);
        // A video is never longer than its file.
        assert_eq!(pip(&mut p, "wide", 9_000_000, Some(60_000_000)).2, 4_000_000);
        // 16:9: a small gap from the top and right edges of the canvas.
        p.apply(EditCmd::SetCanvas { width: 1920, height: 1080, background: None, background_blur: None, fps: None })
            .unwrap();
        let (.., [_, tr, ..]) = pip(&mut p, "photo", 20_000_000, None);
        assert!((tr[0] - (1920.0 - 0.04 * 1080.0)).abs() < 0.01 && (tr[1] - 0.04 * 1080.0).abs() < 0.01, "{tr:?}");
        let sound = EditCmd::AddPictureInPicture { asset_id: "m".into(), start_us: 0, duration_us: None };
        assert!(p.apply(sound).is_err());
    }

    #[test]
    fn stickers_use_free_overlays_and_keep_their_transform() {
        for (width, height) in [(1080, 1920), (1920, 1080)] {
            let mut p = project();
            p.canvas.width = width;
            p.canvas.height = height;
            p.assets.push(Asset { width: 1024, height: 1024, ..asset("sticker", AssetKind::Image, 0) });
            p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
            let main = p.tracks[0].clone();
            let cmd = |asset_id: &str, transform| EditCmd::AddSticker {
                asset_id: asset_id.into(),
                start_us: 1_500_000,
                duration_us: None,
                transform,
            };
            let id = p.apply(cmd("sticker", None)).unwrap().select[0].clone();
            let clip = &p.tracks[1].clips[0];
            assert_eq!(clip.id, id);
            assert_eq!(p.tracks[1].kind, TrackKind::Video);
            assert_eq!((clip.start_us, clip.duration_us), (1_500_000, 3_000_000));
            assert!(clip.anim_in.is_none() && clip.anim_out.is_none());
            let ClipContent::Media { transform, shape, .. } = &clip.content else { panic!() };
            assert_eq!(*transform, Transform { scale: 0.3, ..Transform::default() });
            assert!(shape.is_none());
            let custom =
                Transform { x: 0.2, y: -0.1, scale: 0.7, rotation: 12.0, opacity: 0.6, ..Transform::default() };
            p.apply(cmd("sticker", Some(custom))).unwrap();
            let ClipContent::Media { transform, .. } = &p.tracks[2].clips[0].content else { panic!() };
            assert_eq!(*transform, custom);
            assert_eq!(p.tracks[0], main);
            assert!(p.apply(cmd("m", None)).is_err());
            p.assets.push(Asset { width: 0, height: 0, ..asset("empty", AssetKind::Image, 0) });
            assert!(p.apply(cmd("empty", None)).is_err());
            p.apply(cmd("a", None)).unwrap();
            assert_eq!(p.tracks[3].clips[0].duration_us, 5_000_000);
        }
    }

    #[test]
    fn stickers_go_over_the_titles_shown_then_and_other_pictures_under_them() {
        let mut p = project();
        p.assets.push(Asset { width: 1024, height: 1024, ..asset("sticker", AssetKind::Image, 0) });
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let sticker = |start_us| EditCmd::AddSticker {
            asset_id: "sticker".into(),
            start_us,
            duration_us: Some(1_000_000),
            transform: None,
        };
        let track_of = |p: &Project, id: &str| p.find_clip(id).unwrap().0;
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({ "fontSize": 95.0, "color": "#ffffff" })).unwrap();
        let title = p.apply(EditCmd::AddText { start_us: 0, text: "Title".into(), style }).unwrap().select[0].clone();
        let over = p.apply(sticker(0)).unwrap().select[0].clone();
        assert!(track_of(&p, &over) > track_of(&p, &title));
        let another = p.apply(sticker(0)).unwrap().select[0].clone();
        assert!(track_of(&p, &another) > track_of(&p, &over));
        let later = p.apply(sticker(1_500_000)).unwrap().select[0].clone();
        assert_eq!(track_of(&p, &later), track_of(&p, &over));
        let picture =
            EditCmd::AddOverlay { asset_id: "sticker".into(), start_us: 2_600_000, duration_us: Some(200_000) };
        let picture = p.apply(picture).unwrap().select[0].clone();
        assert!(track_of(&p, &picture) < track_of(&p, &title));
        let clear = p.apply(sticker(4_000_000)).unwrap().select[0].clone();
        assert_eq!(track_of(&p, &clear), track_of(&p, &picture));
    }

    #[test]
    fn set_canvas_scales_text_and_shape_pixels_with_short_side() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let ClipContent::Media { shape, .. } = &mut p.tracks[0].clips[0].content else { panic!() };
        *shape = Some(Shape { border_width: 6.0, ..Shape::default() });
        let style: TextStyle = serde_json::from_value(serde_json::json!({
            "fontSize": 95.0, "strokeWidth": 7.5, "maxWidth": 800.0, "color": "#ffffff"
        }))
        .unwrap();
        p.apply(EditCmd::AddText { start_us: 0, text: "Title".into(), style }).unwrap();
        for (width, height, k) in [(2160, 3840, 2.0), (3840, 2160, 2.0), (1080, 1920, 1.0)] {
            p.apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None }).unwrap();
            let ClipContent::Text { style, .. } = &p.tracks[1].clips[0].content else { panic!() };
            assert_eq!(style.font_size, 95.0 * k);
            assert_eq!(style.stroke_width, 7.5 * k);
            assert_eq!(style.max_width, Some(800.0 * k));
            let ClipContent::Media { shape, .. } = &p.tracks[0].clips[0].content else { panic!() };
            assert_eq!(shape.as_ref().unwrap().border_width, 6.0 * k);
        }
    }

    #[test]
    fn set_canvas_with_a_frame_rate_chooses_the_quality() {
        let mut p = project();
        let set = |fps| EditCmd::SetCanvas { width: 1080, height: 1920, background: None, background_blur: None, fps };
        for fps in [0, MAX_FPS + 1] {
            assert!(p.apply(set(Some(fps))).is_err(), "{fps} fps");
        }
        assert_eq!((p.canvas.fps, p.canvas.quality_chosen), (30, false));
        p.apply(set(Some(60))).unwrap();
        assert_eq!((p.canvas.fps, p.canvas.quality_chosen), (60, true));
        // A format or background change keeps the chosen frame rate.
        p.apply(set(None)).unwrap();
        assert_eq!((p.canvas.fps, p.canvas.quality_chosen), (60, true));
    }

    #[test]
    fn animations_fit_a_clip_shorter_than_a_frame_after_a_lower_frame_rate() {
        let mut p = project();
        let canvas = |fps| EditCmd::SetCanvas {
            width: 1080,
            height: 1920,
            background: None,
            background_blur: None,
            fps: Some(fps),
        };
        p.apply(canvas(60)).unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 84.0, "color": "#ffffff"})).unwrap();
        let long = p.apply(EditCmd::AddText { start_us: 0, text: "A".into(), style: style.clone() }).unwrap().select[0]
            .clone();
        let short =
            p.apply(EditCmd::AddText { start_us: 5_000_000, text: "B".into(), style }).unwrap().select[0].clone();
        // One frame at 60 fps, shorter than a frame at 24.
        let (ti, ci) = p.find_clip(&short).unwrap();
        p.tracks[ti].clips[ci].duration_us = 20_000;
        p.apply(canvas(24)).unwrap();
        let fade = Animation { kind: crate::model::AnimationKind::Fade, duration_us: 500_000 };
        p.apply(EditCmd::SetAnimation { clip_id: short.clone(), slot: AnimationSlot::In, animation: Some(fade) })
            .unwrap();
        p.apply(EditCmd::SetAnimation { clip_id: long.clone(), slot: AnimationSlot::Out, animation: Some(fade) })
            .unwrap();
        p.apply(EditCmd::PasteAttributes { source: copied(&p, &long), clip_ids: vec![short.clone()] }).unwrap();
        let (ti, ci) = p.find_clip(&short).unwrap();
        assert_eq!(p.tracks[ti].clips[ci].anim_out.as_ref().map(|a| a.duration_us), Some(20_000));
    }

    #[test]
    fn a_default_shape_is_no_shape_and_text_has_none() {
        let mut p = project();
        let id = p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap().select[0]
            .clone();
        let shape = |p: &Project| match &p.tracks[0].clips[0].content {
            ClipContent::Media { shape, .. } => shape.clone(),
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => unreachable!(),
        };
        let set = |clip_id: &str, shape: Shape| {
            serde_json::from_value::<EditCmd>(
                serde_json::json!({"type": "updateClip", "clipId": clip_id, "shape": shape}),
            )
            .unwrap()
        };
        let round = Shape { radius: 1.0, border_width: 6.0, ..Shape::default() };
        p.apply(set(&id, round.clone())).unwrap();
        assert_eq!(shape(&p), Some(round));
        p.apply(set(&id, Shape::default())).unwrap();
        assert_eq!(shape(&p), None);
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let text = p.apply(EditCmd::AddText { start_us: 0, text: "Hi".into(), style }).unwrap().select[0].clone();
        assert!(p.apply(set(&text, Shape::default())).is_err());
    }

    #[test]
    fn moving_off_main_creates_overlay_and_removes_empty_tracks() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let b = p.tracks[0].clips[1].id.clone();
        p.apply(EditCmd::MoveClip { clip_id: b.clone(), track_id: None, start_us: 1_000_000, new_track: None })
            .unwrap();
        assert_eq!(p.tracks.len(), 2);
        assert_eq!(p.tracks[1].clips[0].start_us, 1_000_000);
        p.apply(EditCmd::MoveClip {
            clip_id: b,
            track_id: Some(MAIN_TRACK.into()),
            start_us: 9_000_000,
            new_track: None,
        })
        .unwrap();
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(main_layout(&p), vec![(0, 5000), (5000, 3000)]);
    }

    #[test]
    fn a_clip_moves_onto_a_new_track_below_or_above_another() {
        let mut p = project();
        let add = |p: &mut Project| {
            p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap().select[0]
                .clone()
        };
        add(&mut p);
        let (low, high) = (add(&mut p), add(&mut p));
        p.apply(EditCmd::MoveClip { clip_id: low.clone(), track_id: None, start_us: 0, new_track: None }).unwrap();
        let low_track = p.tracks[1].id.clone();
        // Dropped onto the overlay where it is taken, it goes on a new track above.
        p.apply(EditCmd::MoveClip {
            clip_id: high.clone(),
            track_id: Some(low_track.clone()),
            start_us: 0,
            new_track: None,
        })
        .unwrap();
        let layers = |p: &Project| p.tracks.iter().map(|t| t.clips.first().map(|c| c.id.clone())).collect::<Vec<_>>();
        assert_eq!(layers(&p)[1..], [Some(low.clone()), Some(high.clone())]);
        let move_to = |clip: &str, track: Option<String>, side| EditCmd::MoveClip {
            clip_id: clip.into(),
            track_id: track,
            start_us: 0,
            new_track: Some(side),
        };

        // Under the overlay below it, though it is free there.
        p.apply(move_to(&high, Some(low_track.clone()), TrackSide::Below)).unwrap();
        assert_eq!(layers(&p)[1..], [Some(high.clone()), Some(low.clone())]);
        p.apply(move_to(&high, Some(low_track.clone()), TrackSide::Above)).unwrap();
        assert_eq!(layers(&p)[1..], [Some(low.clone()), Some(high.clone())]);
        assert!(p.apply(move_to(&high, Some(MAIN_TRACK.into()), TrackSide::Below)).is_err());
    }

    #[test]
    fn moving_clips_keeps_the_group_together_and_rejects_main_track() {
        let mut p = project();
        let main = p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap().select
            [0]
        .clone();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let mut ids = Vec::new();
        for start_us in [4_000_000, 10_000_000, 22_000_000, 10_000_000] {
            ids.push(
                p.apply(EditCmd::AddText { start_us, text: "Hi".into(), style: style.clone() }).unwrap().select[0]
                    .clone(),
            );
        }
        let tracks = [p.tracks[1].id.clone(), p.tracks[2].id.clone()];
        let moving = vec![ids[0].clone(), ids[1].clone(), ids[3].clone()];
        for (offset_us, starts) in [(1_000_000, [5, 11, 11]), (-20_000_000, [0, 6, 6])] {
            p.apply(EditCmd::MoveClips { clip_ids: moving.clone(), offset_us, track_id: None, new_track: None })
                .unwrap();
            assert_eq!(p.tracks.len(), 3);
            for (id, track, start_s) in [(&ids[0], 0, starts[0]), (&ids[1], 0, starts[1]), (&ids[3], 1, starts[2])] {
                let (ti, ci) = p.find_clip(id).unwrap();
                let clip = &p.tracks[ti].clips[ci];
                assert_eq!((&p.tracks[ti].id, clip.start_us), (&tracks[track], start_s * 1_000_000));
            }
        }
        let hide = EditCmd::UpdateTrack {
            track_id: tracks[0].clone(),
            muted: Some(true),
            hidden: Some(true),
            keep_in_place: None,
        };
        p.apply(hide).unwrap();
        p.apply(EditCmd::MoveClips { clip_ids: moving, offset_us: 16_000_000, track_id: None, new_track: None })
            .unwrap();
        assert_eq!(p.tracks.len(), 4);
        assert_eq!((p.tracks[2].hidden, p.tracks[2].muted), (true, true), "the new track stays hidden like its own");
        assert_eq!(p.tracks[1].id, tracks[0]);
        assert_eq!(p.tracks[1].clips.len(), 1);
        assert_eq!((&p.tracks[1].clips[0].id, p.tracks[1].clips[0].start_us), (&ids[2], 22_000_000));
        assert_eq!(
            p.tracks[2].clips.iter().map(|c| (&c.id, c.start_us)).collect::<Vec<_>>(),
            vec![(&ids[0], 16_000_000), (&ids[1], 22_000_000)]
        );
        assert_eq!(p.tracks[3].id, tracks[1]);
        assert_eq!((&p.tracks[3].clips[0].id, p.tracks[3].clips[0].start_us), (&ids[3], 22_000_000));
        let before = p.clone();
        let mut editor = Editor::new(p);
        let refused = EditCmd::MoveClips {
            clip_ids: vec![ids[0].clone(), main],
            offset_us: 1_000_000,
            track_id: None,
            new_track: None,
        };
        assert!(editor.apply(refused, None).is_err());
        assert_eq!(editor.project, before);
    }

    #[test]
    fn main_track_clips_go_together_onto_one_layer_and_the_main_track_closes_up() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let main: Vec<String> = ["a", "b", "a", "b"]
            .iter()
            .map(|asset| add(&mut p, EditCmd::AddClip { asset_id: (*asset).into(), start_us: None, track_id: None }))
            .collect();
        let music = add(&mut p, EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None });
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let title = add(&mut p, EditCmd::AddText { start_us: 9_000_000, text: "Hi".into(), style });
        let at = |p: &Project, id: &str| {
            let (ti, ci) = p.find_clip(id).unwrap();
            (p.tracks[ti].id.clone(), p.tracks[ti].clips[ci].start_us)
        };
        let onto = |track_id: &str, new_track| EditCmd::MoveClips {
            clip_ids: vec![main[2].clone(), main[0].clone()],
            offset_us: 1_000_000,
            track_id: Some(track_id.into()),
            new_track,
        };
        let mut editor = Editor::new(p);
        let out = editor.apply(onto(MAIN_TRACK, Some(TrackSide::Above)), None).unwrap();
        assert_eq!(out.select, [main[0].clone(), main[2].clone()]);
        let p = &editor.project;
        let layer = p.tracks[1].id.clone();
        assert_eq!(p.tracks[1].kind, TrackKind::Video);
        assert_eq!([at(p, &main[0]), at(p, &main[2])], [(layer.clone(), 1_000_000), (layer.clone(), 9_000_000)]);
        assert_eq!([at(p, &main[1]).1, at(p, &main[3]).1], [0, 3_000_000], "the main track closes up");
        assert_eq!([at(p, &title).1, at(p, &music).1], [9_000_000, 0], "the other tracks stay");

        // Onto the layer again 1 s later: a free spot keeps them there, an occupied one takes them right above it.
        editor.apply(onto(&layer, None), None).unwrap();
        assert_eq!(
            [at(&editor.project, &main[0]), at(&editor.project, &main[2])],
            [(layer.clone(), 2_000_000), (layer.clone(), 10_000_000)]
        );
        let other = add(
            &mut editor.project,
            EditCmd::AddOverlay { asset_id: "b".into(), start_us: 7_000_000, duration_us: None },
        );
        assert_eq!(at(&editor.project, &other).0, layer);
        let tracks = editor.project.tracks.len();
        editor.apply(onto(&layer, None), None).unwrap();
        let p = &editor.project;
        assert_eq!(p.tracks.len(), tracks + 1);
        assert_eq!(p.tracks[1].id, layer);
        assert_eq!(p.tracks[1].clips.iter().map(|c| &c.id).collect::<Vec<_>>(), [&other]);
        assert_eq!(
            p.tracks[2].clips.iter().map(|c| (&c.id, c.start_us)).collect::<Vec<_>>(),
            [(&main[0], 3_000_000), (&main[2], 11_000_000)]
        );

        let before = editor.project.clone();
        let refused = [
            onto(MAIN_TRACK, None),
            onto(MAIN_TRACK, Some(TrackSide::Below)),
            EditCmd::MoveClips {
                clip_ids: vec![main[0].clone(), title.clone()],
                offset_us: 0,
                track_id: Some(layer.clone()),
                new_track: None,
            },
            EditCmd::MoveClips {
                clip_ids: vec![main[0].clone(), other.clone()],
                offset_us: 0,
                track_id: Some(layer.clone()),
                new_track: Some(TrackSide::Above),
            },
            EditCmd::MoveClips {
                clip_ids: vec![title.clone()],
                offset_us: 0,
                track_id: Some(layer.clone()),
                new_track: None,
            },
            EditCmd::MoveClips {
                clip_ids: vec![main[1].clone()],
                offset_us: 0,
                track_id: None,
                new_track: Some(TrackSide::Above),
            },
        ];
        for cmd in refused {
            assert!(editor.apply(cmd, None).is_err());
            assert_eq!(editor.project, before);
        }
    }

    #[test]
    fn clips_of_a_layer_go_together_onto_another_layer() {
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let overlay = |p: &mut Project, start_us| {
            add(p, EditCmd::AddOverlay { asset_id: "b".into(), start_us, duration_us: None })
        };
        add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let (first, second, other) = (overlay(&mut p, 0), overlay(&mut p, 4_000_000), overlay(&mut p, 1_000_000));
        let layer = p.tracks[1].id.clone();
        let upper = p.tracks[2].id.clone();
        assert_eq!(p.tracks[2].clips[0].id, other);
        let at = |p: &Project, id: &str| {
            let (ti, ci) = p.find_clip(id).unwrap();
            (p.tracks[ti].id.clone(), p.tracks[ti].clips[ci].start_us)
        };
        let onto = |track_id: &str, offset_us, new_track| EditCmd::MoveClips {
            clip_ids: vec![second.clone(), first.clone()],
            offset_us,
            track_id: Some(track_id.into()),
            new_track,
        };

        // Free there 5 s later: both go onto the upper layer, and their own empty layer goes.
        let out = p.apply(onto(&upper, 5_000_000, None)).unwrap();
        assert_eq!(out.select, [first.clone(), second.clone()]);
        assert_eq!([at(&p, &first), at(&p, &second)], [(upper.clone(), 5_000_000), (upper.clone(), 9_000_000)]);
        assert!(p.track_index(&layer).is_none());
        assert_eq!(p.tracks.len(), 2);

        // Back at their times they would cover the other overlay, so they go on a new track right above it.
        p.apply(onto(&upper, -5_000_000, None)).unwrap();
        assert_eq!(p.tracks.len(), 3);
        assert_eq!(p.tracks[1].clips.iter().map(|c| &c.id).collect::<Vec<_>>(), [&other]);
        assert_eq!(
            p.tracks[2].clips.iter().map(|c| (&c.id, c.start_us)).collect::<Vec<_>>(),
            [(&first, 0), (&second, 4_000_000)]
        );

        // Under the other overlay, on a new track between it and the main track.
        let top = p.tracks[2].id.clone();
        p.apply(onto(&upper, 0, Some(TrackSide::Below))).unwrap();
        assert!(p.track_index(&top).is_none());
        assert_eq!(p.tracks[2].id, upper);
        assert_eq!([at(&p, &first).0, at(&p, &second).0], [p.tracks[1].id.clone(), p.tracks[1].id.clone()]);
        assert_eq!([at(&p, &first).1, at(&p, &second).1], [0, 4_000_000]);

        // Every caption of a hidden English translation onto a new track moves the track: it stays hidden English
        // captions. One caption alone goes onto a plain new track and leaves the rest where they are.
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let segment = |start_us: i64| CaptionSegment {
            start_us,
            end_us: start_us + 1_000_000,
            text: "Hi".into(),
            words: Vec::new(),
        };
        p.apply(EditCmd::AddCaptions {
            segments: vec![segment(0), segment(2_000_000)],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: Some("en".into()),
        })
        .unwrap();
        let english = p.tracks.last().unwrap().id.clone();
        let captions: Vec<String> = p.tracks.last().unwrap().clips.iter().map(|c| c.id.clone()).collect();
        p.apply(EditCmd::UpdateTrack {
            track_id: english.clone(),
            muted: None,
            hidden: Some(true),
            keep_in_place: None,
        })
        .unwrap();
        let caption_track = |p: &Project, id: &str| p.tracks[p.find_clip(id).unwrap().0].clone();
        let above_upper = |clip_ids: &[String]| EditCmd::MoveClips {
            clip_ids: clip_ids.to_vec(),
            offset_us: 0,
            track_id: Some(upper.clone()),
            new_track: Some(TrackSide::Above),
        };
        p.apply(above_upper(&captions)).unwrap();
        let moved = caption_track(&p, &captions[0]);
        assert!(p.track_index(&english).is_none());
        assert_eq!(caption_track(&p, &captions[1]).id, moved.id);
        assert_eq!((moved.name.as_str(), moved.translation.as_deref(), moved.hidden), ("Captions", Some("en"), true));
        assert_eq!(p.tracks[p.track_index(&moved.id).unwrap() - 1].id, upper);
        p.apply(above_upper(&captions[1..])).unwrap();
        let alone = caption_track(&p, &captions[1]);
        assert_eq!((alone.name.as_str(), alone.translation, alone.hidden), ("Text", None, false));
        assert_eq!(
            caption_track(&p, &captions[0]),
            Track { clips: p.tracks[p.track_index(&moved.id).unwrap()].clips.clone(), ..moved }
        );
    }

    #[test]
    fn trim_is_clamped_to_source_length() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let id = p.tracks[0].clips[0].id.clone();
        p.apply(EditCmd::TrimClip { clip_id: id.clone(), start_us: 0, duration_us: 60_000_000, source_in_us: None })
            .unwrap();
        assert_eq!(p.tracks[0].clips[0].duration_us, 3_000_000);
        // Left edge trim by one second keeps the right edge, then the main track packs.
        p.apply(EditCmd::TrimClip {
            clip_id: id,
            start_us: 1_000_000,
            duration_us: 2_000_000,
            source_in_us: Some(1_000_000),
        })
        .unwrap();
        let c = &p.tracks[0].clips[0];
        assert_eq!((c.start_us, c.duration_us), (0, 2_000_000));
        let ClipContent::Media { source_in_us, .. } = &c.content else { panic!() };
        assert_eq!(*source_in_us, 1_000_000);
    }

    #[test]
    fn extending_a_main_clip_keeps_the_order() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let a = p.tracks[0].clips[0].id.clone();
        p.apply(EditCmd::TrimClip { clip_id: a.clone(), start_us: 0, duration_us: 2_000_000, source_in_us: None })
            .unwrap();
        p.apply(EditCmd::TrimClip { clip_id: a.clone(), start_us: 0, duration_us: 5_000_000, source_in_us: None })
            .unwrap();
        assert_eq!(p.tracks[0].clips[0].id, a);
        assert_eq!(main_layout(&p), vec![(0, 5000), (5000, 3000)]);
    }

    #[test]
    fn trimming_a_main_clip_moves_the_other_tracks_with_its_edge() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let (a, b) = (p.tracks[0].clips[0].id.clone(), p.tracks[0].clips[1].id.clone());
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        for (start_us, text) in [(1_000_000, "over a"), (6_000_000, "over b")] {
            p.apply(EditCmd::AddText { start_us, text: text.into(), style: style.clone() }).unwrap();
        }
        let music = 5_000_000;
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(music), track_id: None }).unwrap();
        let starts = |p: &Project| {
            let text = p.tracks.iter().find(|t| t.kind == TrackKind::Text).unwrap();
            let music = p.tracks.iter().find(|t| t.keep_in_place).unwrap();
            (text.clips.iter().map(|c| c.start_us).collect::<Vec<_>>(), music.clips[0].start_us)
        };
        let trim = |clip_id: &String, start_us, duration_us, source_in_us| EditCmd::TrimClip {
            clip_id: clip_id.clone(),
            start_us,
            duration_us,
            source_in_us,
        };
        for (cmd, texts, step) in [
            (trim(&a, 0, 4_000_000, None), vec![1_000_000, 5_000_000], "right edge in"),
            (trim(&a, 0, 5_000_000, None), vec![1_000_000, 6_000_000], "right edge out"),
            (trim(&b, 6_000_000, 2_000_000, Some(1_000_000)), vec![1_000_000, 5_000_000], "left edge in"),
            (trim(&b, 4_000_000, 3_000_000, Some(0)), vec![1_000_000, 6_000_000], "left edge out"),
            (trim(&b, 5_000_000, 2_000_000, Some(1_000_000)), vec![1_000_000, 5_000_000], "left edge in, start kept"),
            (trim(&a, 0, 4_000_000, Some(1_000_000)), vec![0, 4_000_000], "first clip's left edge in"),
            (trim(&a, 0, 5_000_000, Some(0)), vec![1_000_000, 5_000_000], "first clip's left edge out, start kept"),
        ] {
            p.apply(cmd).unwrap();
            assert_eq!(starts(&p), (texts, music), "{step}");
        }
        assert_eq!(main_layout(&p), vec![(0, 5000), (5000, 2000)]);
    }

    #[test]
    fn opening_time_at_a_main_cut_splits_what_crosses_it() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let first = p.tracks[0].clips[0].id.clone();
        p.apply(EditCmd::SplitClip { clip_id: first.clone(), at_us: 3_000_000 }).unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let word = |text: &str, start_us| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 400_000,
            key: false,
            marked: None,
        };
        p.apply(EditCmd::AddCaptions {
            segments: vec![CaptionSegment {
                start_us: 2_000_000,
                end_us: 4_000_000,
                text: "one two".into(),
                words: vec![word("one", 2_100_000), word("two", 3_200_000)],
            }],
            style: style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let title =
            p.apply(EditCmd::AddText { start_us: 2_500_000, text: "title".into(), style }).unwrap().select[0].clone();
        let key = |t_us| Keyframe { t_us, transform: Transform::default(), ease: Default::default() };
        p.apply(EditCmd::SetKeyframes { clip_id: title.clone(), keyframes: vec![key(0), key(1_000_000)] }).unwrap();
        // Sound cut with the picture, as detached sound is.
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(1_000_000), track_id: None }).unwrap();
        let sound = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id.clone();
        p.apply(EditCmd::UpdateTrack {
            track_id: sound.clone(),
            muted: None,
            hidden: None,
            keep_in_place: Some(false),
        })
        .unwrap();

        // An edge dragged and put back changes nothing.
        let before = p.clone();
        p.apply(EditCmd::TrimClip { clip_id: first.clone(), start_us: 0, duration_us: 3_000_000, source_in_us: None })
            .unwrap();
        assert_eq!(p.tracks, before.tracks);

        p.apply(EditCmd::TrimClip { clip_id: first, start_us: 0, duration_us: 4_000_000, source_in_us: None }).unwrap();
        let spoken: Vec<_> = p
            .tracks
            .iter()
            .find(|t| t.is_captions())
            .unwrap()
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Text { text, words, .. } => (text.clone(), c.start_us + words[0].start_us),
                ClipContent::Media { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => {
                    unreachable!()
                }
            })
            .collect();
        assert_eq!(spoken, vec![("one".to_string(), 2_100_000), ("two".to_string(), 4_200_000)]);
        let (ti, ci) = p.find_clip(&title).unwrap();
        let title = &p.tracks[ti].clips[ci];
        assert_eq!(
            (title.start_us, title.duration_us),
            (2_500_000, 4_000_000),
            "a title grows rather than showing twice"
        );
        let keys: Vec<_> = title.keyframes.iter().map(|k| k.t_us).collect();
        assert_eq!(keys, vec![0, 2_000_000], "its motion after the edge moves with the picture");
        let pieces: Vec<_> = p.tracks[p.track_index(&sound).unwrap()]
            .clips
            .iter()
            .map(|c| match c.content {
                ClipContent::Media { source_in_us, .. } => (c.start_us, source_in_us),
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(pieces, vec![(1_000_000, 0), (4_000_000, 2_000_000)]);
    }

    #[test]
    fn trimming_an_image_from_the_left_cuts_the_other_tracks_at_its_start() {
        let mut p = project();
        p.apply(EditCmd::AddAssets { assets: vec![asset("i", AssetKind::Image, 0)] }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "i".into(), start_us: None, track_id: None }).unwrap();
        let image = p.tracks[0].clips[1].clone();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        p.apply(EditCmd::AddText { start_us: 7_000_000, text: "over the image".into(), style }).unwrap();
        p.apply(EditCmd::TrimClip {
            clip_id: image.id,
            start_us: 6_000_000,
            duration_us: image.duration_us - 1_000_000,
            source_in_us: None,
        })
        .unwrap();
        let text = p.tracks.iter().find(|t| t.kind == TrackKind::Text).unwrap();
        assert_eq!(text.clips[0].start_us, 6_000_000);
    }

    /// Captions, titles, b-roll and detached sound stay over the frames they were over when a main-track clip plays
    /// faster, slower or on a ramp; music kept in place stays, and undo brings everything back in one step.
    #[test]
    fn changing_a_main_clips_speed_keeps_the_other_tracks_over_the_same_picture() {
        let cmd = |v: serde_json::Value| serde_json::from_value::<EditCmd>(v).unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let word = |text: &str, start_us| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 400_000,
            key: false,
            marked: None,
        };
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let a = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let b = add(&mut p, EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None });
        p.apply(EditCmd::AddCaptions {
            segments: vec![CaptionSegment {
                start_us: 1_000_000,
                end_us: 3_000_000,
                text: "one two".into(),
                words: vec![word("one", 1_100_000), word("two", 2_200_000)],
            }],
            style: style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        // A title across a's end with motion on both sides of it, b-roll over a, a's sound detached and music kept
        // in place.
        let across = add(&mut p, EditCmd::AddText { start_us: 4_000_000, text: "across".into(), style });
        let key = |t_us| Keyframe { t_us, transform: Transform::default(), ease: Default::default() };
        p.apply(EditCmd::SetKeyframes { clip_id: across.clone(), keyframes: vec![key(0), key(2_000_000)] }).unwrap();
        let broll = add(
            &mut p,
            EditCmd::AddOverlay { asset_id: "b".into(), start_us: 1_000_000, duration_us: Some(2_000_000) },
        );
        let sound = add(&mut p, EditCmd::DetachAudio { clip_id: a.clone() });
        let music = add(&mut p, EditCmd::AddClip { asset_id: "m".into(), start_us: Some(5_000_000), track_id: None });
        let start = p.clone();

        let clip = |p: &Project, id: &str| {
            let (ti, ci) = p.find_clip(id).unwrap();
            p.tracks[ti].clips[ci].clone()
        };
        let caption = |p: &Project| {
            let c = &p.tracks.iter().find(|t| t.is_captions()).unwrap().clips[0];
            let ClipContent::Text { words, .. } = &c.content else { unreachable!() };
            (c.start_us, c.end_us(), words.iter().map(|w| c.start_us + w.start_us).collect::<Vec<_>>())
        };
        let title = |p: &Project| {
            let c = clip(p, &across);
            (c.start_us, c.end_us(), c.keyframes.iter().map(|k| c.start_us + k.t_us).collect::<Vec<_>>())
        };
        let media = |p: &Project, id: &str| {
            let c = clip(p, id);
            let ClipContent::Media { source_in_us, speed, keep_pitch, .. } = c.content else { unreachable!() };
            (c.start_us, c.end_us(), source_in_us, speed, keep_pitch)
        };
        // The file and the moment of it a main-track clip shows at timeline time `t`.
        let picture = |p: &Project, t: i64| {
            let c = p.tracks[0].clips.iter().find(|c| c.contains(t)).unwrap();
            let ClipContent::Media { asset_id, .. } = &c.content else { unreachable!() };
            let source = crate::retime::Retime::of(c).unwrap().source_at((t - c.start_us) as f64);
            (asset_id.clone(), source.round() as i64)
        };
        let moments = |p: &Project| {
            let (from, to, words) = caption(p);
            let (title_from, title_to, keys) = title(p);
            [vec![from, to, title_from, title_to], words, keys].concat()
        };
        let same_picture = |before: &Project, after: &Project, step: &str| {
            for (t, u) in moments(before).into_iter().zip(moments(after)) {
                let ((file, at), (now, then)) = (picture(before, t), picture(after, u));
                assert!(
                    file == now && (at - then).abs() <= 10,
                    "{step}: {t} shows {file} at {at}, {u} {now} at {then}"
                );
            }
        };

        // Twice as fast: what is over a takes half the time, what follows moves 2.5 s earlier.
        let mut e = Editor::new(p);
        e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 2.0})), None).unwrap();
        let p = &e.project;
        assert_eq!(main_layout(p), vec![(0, 2500), (2500, 3000)]);
        assert_eq!(caption(p), (500_000, 1_500_000, vec![550_000, 1_100_000]));
        assert_eq!(title(p), (2_000_000, 4_500_000, vec![2_000_000, 3_500_000]));
        assert_eq!(media(p, &broll), (500_000, 1_500_000, 0, 2.0, true), "b-roll plays its part of the file faster");
        assert_eq!(media(p, &sound), (0, 2_500_000, 0, 2.0, true), "detached sound plays with its picture");
        assert_eq!(media(p, &music), media(&start, &music), "music kept in place stays");
        same_picture(&start, p, "2x");
        assert!(e.undo());
        assert_eq!(e.project, start, "one undo step brings everything back");

        // Half as fast: what is over a takes twice the time.
        e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 0.5})), None).unwrap();
        let p = &e.project;
        assert_eq!(main_layout(p), vec![(0, 10_000), (10_000, 3000)]);
        assert_eq!(caption(p), (2_000_000, 6_000_000, vec![2_200_000, 4_400_000]));
        assert_eq!(title(p), (8_000_000, 12_000_000, vec![8_000_000, 11_000_000]));
        assert_eq!(media(p, &broll), (2_000_000, 6_000_000, 0, 0.5, true));
        assert_eq!(media(p, &sound), (0, 10_000_000, 0, 0.5, true));
        assert_eq!(media(p, &music), media(&start, &music));
        same_picture(&start, p, "0.5x");
        // Back at 1x, as a slider dragged down and up again leaves it, everything is where it was.
        e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 1.0})), None).unwrap();
        let p = &e.project;
        assert_eq!((caption(p), title(p)), (caption(&start), title(&start)));
        assert_eq!(media(p, &broll), (1_000_000, 3_000_000, 0, 1.0, true));
        while e.undo() {}

        // On a ramp the picture moves unevenly, and so does what is over it.
        let ramp = serde_json::json!([{"at": 0.0, "speed": 0.5}, {"at": 0.5, "speed": 3.0}, {"at": 1.0, "speed": 1.0}]);
        e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "ramp": ramp})), None).unwrap();
        same_picture(&start, &e.project, "ramp");
        let ramped = clip(&e.project, &a);
        let sound_now = clip(&e.project, &sound);
        assert_eq!((sound_now.start_us, sound_now.duration_us), (ramped.start_us, ramped.duration_us));
        assert!(matches!(
            (&sound_now.content, &ramped.content),
            (ClipContent::Media { ramp: x, speed: s, .. }, ClipContent::Media { ramp: y, speed: t, .. }) if x == y && s == t
        ));
        // Faster again on the ramp, then several main-track clips at once in one undo step.
        e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 3.0})), None).unwrap();
        same_picture(&start, &e.project, "faster ramp");
        while e.undo() {}
        let both = [&a, &b].map(|id| cmd(serde_json::json!({"type": "updateClip", "clipId": id, "speed": 2.0})));
        e.apply_batch(both.into(), None).unwrap();
        assert_eq!(main_layout(&e.project), vec![(0, 2500), (2500, 1500)]);
        assert_eq!(title(&e.project), (2_000_000, 3_500_000, vec![2_000_000, 3_000_000]));
        same_picture(&start, &e.project, "both");
        assert!(e.undo());
        assert_eq!(e.project, start);
        // Set in one batch with it, main track first as the inspector sends them, its detached sound plays with it at
        // the speed asked for.
        let together =
            [&a, &sound].map(|id| cmd(serde_json::json!({"type": "updateClip", "clipId": id, "speed": 2.0})));
        e.apply_batch(together.into(), None).unwrap();
        assert_eq!(media(&e.project, &sound), (0, 2_500_000, 0, 2.0, true));
        assert!(e.undo());

        // Speed on another track changes only that clip, as before.
        e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": broll, "speed": 2.0})), None).unwrap();
        assert_eq!(media(&e.project, &broll), (1_000_000, 2_000_000, 0, 2.0, true));
        assert_eq!((caption(&e.project), title(&e.project)), (caption(&start), title(&start)));
    }

    /// Detached sound plays the same moments of the file as its picture after a speed change, whether the picture or the
    /// sound was split after detaching and however the ramp's points lie. B-roll on a ramp keeps its part of the file
    /// and the shape of its ramp; a change it could only follow past 10x is refused.
    #[test]
    fn detached_sound_stays_in_step_and_b_roll_keeps_its_ramp() {
        use crate::retime::Retime;
        let cmd = |v: serde_json::Value| serde_json::from_value::<EditCmd>(v).unwrap();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let in_step = |p: &Project| {
            let main = &p.tracks[0].clips[0];
            let sound = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap();
            (0..50).all(|i| {
                let t = main.start_us + main.duration_us * i / 50;
                let piece = sound.clips.iter().find(|c| c.contains(t)).unwrap();
                let at = |c: &Clip| Retime::of(c).unwrap().source_at((t - c.start_us) as f64);
                (at(main) - at(piece)).abs() <= 1_000.0
            })
        };

        // The picture split after detaching: the piece of the sound under the half that changes takes its speed.
        let mut p = project();
        let a = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let sound = add(&mut p, EditCmd::DetachAudio { clip_id: a.clone() });
        p.apply(EditCmd::SplitClip { clip_id: a.clone(), at_us: 2_000_000 }).unwrap();
        // The speed it has, chosen again, turns Keep pitch on and leaves the sound whole with its fade.
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": sound, "fadeOutUs": 2_000_000}))).unwrap();
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 1.0}))).unwrap();
        let track = &p.tracks[p.find_clip(&sound).unwrap().0];
        assert!(
            matches!(&track.clips[..], [c] if matches!(c.content, ClipContent::Media { fade_out_us: 2_000_000, .. }))
        );
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 3.0}))).unwrap();
        let track = &p.tracks[p.find_clip(&sound).unwrap().0];
        let pieces: Vec<_> = track
            .clips
            .iter()
            .map(|c| match c.content {
                ClipContent::Media { source_in_us, speed, .. } => (c.start_us, c.duration_us, source_in_us, speed),
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => unreachable!(),
            })
            .collect();
        assert_eq!(pieces, vec![(0, 666_666, 0, 3.0), (666_666, 3_000_000, 2_000_000, 1.0)]);
        assert!(in_step(&p));

        // The sound split after detaching, and a ramp with a point in its flat part, then another ramp.
        let mut p = project();
        let a = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let sound = add(&mut p, EditCmd::DetachAudio { clip_id: a.clone() });
        p.apply(EditCmd::SplitClip { clip_id: sound, at_us: 1_500_000 }).unwrap();
        let point = |at: f64, speed: f64| serde_json::json!({"at": at, "speed": speed});
        for ramp in [
            vec![point(0.0, 1.0), point(0.4, 0.25), point(0.5, 0.25), point(0.6, 0.25), point(1.0, 1.0)],
            vec![point(0.0, 2.0), point(1.0, 0.5)],
        ] {
            p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "ramp": ramp}))).unwrap();
            assert!(in_step(&p), "{:?}", p.tracks);
        }

        // B-roll on a ramp from 1x to 4x over a clip twice as fast and back keeps its file and its shape.
        let mut p = project();
        let a = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let broll =
            add(&mut p, EditCmd::AddOverlay { asset_id: "b".into(), start_us: 500_000, duration_us: Some(1_000_000) });
        let ramp = serde_json::json!([point(0.0, 1.0), point(1.0, 4.0)]);
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": broll, "ramp": ramp}))).unwrap();
        let played = |p: &Project| {
            let (ti, ci) = p.find_clip(&broll).unwrap();
            let c = &p.tracks[ti].clips[ci];
            let ClipContent::Media { source_in_us, speed, ramp, .. } = &c.content else { unreachable!() };
            (*source_in_us, c.duration_us as f64 * *speed as f64, ramp[1].speed / ramp[0].speed)
        };
        let file = played(&p);
        let mut e = Editor::new(p);
        for speed in [2.0, 1.0] {
            e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": speed})), None).unwrap();
            let ((src, span, shape), (was_src, was_span, was_shape)) = (played(&e.project), file);
            assert!(src == was_src && (span - was_span).abs() < 10.0, "{span} of the file, was {was_span}");
            assert!((shape - was_shape).abs() < 1e-4, "{shape}, was {was_shape}");
        }
        let before = e.project.clone();
        let error = e.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": a, "speed": 3.0})), None);
        assert!(error.unwrap_err().to_string().starts_with("b over this clip would have to play faster than 10x"));
        assert_eq!(e.project, before, "nothing changes");
    }

    /// A ramp as long as the speed it replaces still moves what is over the clip where its picture moved, and b-roll that
    /// has to play exactly 10x is kept at 10x and comes back to exactly 1x.
    #[test]
    fn a_ramp_of_the_same_length_and_a_change_to_the_limit_still_move_the_other_tracks() {
        use crate::retime::Retime;
        let cmd = |v: serde_json::Value| serde_json::from_value::<EditCmd>(v).unwrap();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let find = |p: &Project, id: &str| {
            let (ti, ci) = p.find_clip(id).unwrap();
            p.tracks[ti].clips[ci].clone()
        };
        let mut p = project();
        p.apply(EditCmd::AddAssets { assets: vec![asset("c", AssetKind::Video, 10)] }).unwrap();
        let main = add(&mut p, EditCmd::AddClip { asset_id: "c".into(), start_us: None, track_id: None });
        let sound = add(&mut p, EditCmd::DetachAudio { clip_id: main.clone() });
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let title = add(&mut p, EditCmd::AddText { start_us: 3_300_000, text: "bump".into(), style });
        // A bump between 3.1 s and 3.7 s whose average is 1x: the clip keeps its length and its frames move inside it.
        let point = |at: f64, speed: f64| serde_json::json!({"at": at / 1024.0, "speed": speed});
        let ramp = [point(0.0, 1.0), point(320.0, 1.0), point(341.0, 1.75), point(362.0, 0.25), point(383.0, 1.0)];
        let ramp = [ramp.as_slice(), &[point(1024.0, 1.0)]].concat();
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "ramp": ramp}))).unwrap();
        let ramped = find(&p, &main);
        assert_eq!(ramped.duration_us, 10_000_000);
        let moved = Retime::of(&ramped).unwrap().offset_of(3_300_000.0).round() as i64;
        assert!(moved != 3_300_000 && find(&p, &title).start_us == moved, "{moved}");
        let timing = |c: &Clip| match &c.content {
            ClipContent::Media { source_in_us, speed, ramp, .. } => {
                (c.start_us, c.duration_us, *source_in_us, *speed, ramp.clone())
            }
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => unreachable!(),
        };
        assert_eq!(timing(&find(&p, &sound)), timing(&ramped), "its detached sound plays with it");

        let mut p = project();
        p.apply(EditCmd::AddAssets { assets: vec![asset("c", AssetKind::Video, 10)] }).unwrap();
        let main = add(&mut p, EditCmd::AddClip { asset_id: "c".into(), start_us: None, track_id: None });
        let broll = add(
            &mut p,
            EditCmd::AddOverlay { asset_id: "b".into(), start_us: 1_234_567, duration_us: Some(2_098_766) },
        );
        let speed = |p: &Project| match find(p, &broll).content {
            ClipContent::Media { speed, .. } => speed,
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => unreachable!(),
        };
        // Another that ends with the clip, whose length at 10x is rounded down to whole microseconds.
        p.apply(EditCmd::TrimClip { clip_id: main.clone(), start_us: 0, duration_us: 9_999_999, source_in_us: None })
            .unwrap();
        let last = add(
            &mut p,
            EditCmd::AddOverlay { asset_id: "b".into(), start_us: 7_999_999, duration_us: Some(2_000_000) },
        );
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "speed": 10.0}))).unwrap();
        assert_eq!(speed(&p), 10.0);
        assert!(matches!(find(&p, &last).content, ClipContent::Media { speed, .. } if speed == 10.0));
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "speed": 1.0}))).unwrap();
        assert_eq!(speed(&p), 1.0);
        // A hair past 10x is refused rather than dropping the end of its part of the file.
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": broll, "speed": 1.0005}))).unwrap();
        assert!(p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "speed": 10.0}))).is_err());

        // Played backwards at an odd length, b-roll as long as it needs exactly 10x too.
        let mut p = project();
        let main = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        p.apply(EditCmd::TrimClip { clip_id: main.clone(), start_us: 0, duration_us: 499_999, source_in_us: None })
            .unwrap();
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "reverse": true}))).unwrap();
        let broll = add(&mut p, EditCmd::AddOverlay { asset_id: "b".into(), start_us: 0, duration_us: Some(499_999) });
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "speed": 10.0}))).unwrap();
        assert!(matches!(find(&p, &broll).content, ClipContent::Media { speed, .. } if speed == 10.0));

        // A one-frame clip keeps its frame at 10x, so b-roll across its cut keeps its time and its speed.
        let mut p = project();
        let main = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let frame = min_duration(&p);
        p.apply(EditCmd::TrimClip { clip_id: main.clone(), start_us: 0, duration_us: frame, source_in_us: None })
            .unwrap();
        let broll = add(&mut p, EditCmd::AddOverlay { asset_id: "b".into(), start_us: 0, duration_us: Some(300_000) });
        p.apply(cmd(serde_json::json!({"type": "updateClip", "clipId": main, "speed": 10.0}))).unwrap();
        assert_eq!(find(&p, &main).duration_us, frame);
        let c = find(&p, &broll);
        assert!(matches!(c.content, ClipContent::Media { speed, .. } if speed == 1.0) && c.duration_us == 300_000);
    }

    #[test]
    fn rejected_edit_leaves_the_project_untouched() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }, None).unwrap();
        let track = e.project.tracks[1].id.clone();
        let first = e.project.tracks[1].clips[0].id.clone();
        e.apply(
            EditCmd::TrimClip { clip_id: first.clone(), start_us: 0, duration_us: 5_000_000, source_in_us: None },
            None,
        )
        .unwrap();
        e.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(10_000_000), track_id: Some(track) }, None)
            .unwrap();
        assert_eq!(e.project.tracks[1].clips.len(), 2);
        let before = e.project.clone();
        let overlap = EditCmd::TrimClip { clip_id: first, start_us: 0, duration_us: 15_000_000, source_in_us: None };
        assert!(e.apply(overlap, None).is_err());
        assert_eq!(e.project, before);
    }

    fn update(id: &str) -> EditCmd {
        EditCmd::UpdateClip {
            clip_id: id.into(),
            transform: None,
            volume: None,
            text: None,
            style: None,
            speed: None,
            keep_pitch: None,
            reverse: None,
            ramp: None,
            adjust: None,
            fade_in_us: None,
            fade_out_us: None,
            clean_voice: None,
            dereverb: None,
            normalize: None,
            leveler: None,
            shape: None,
            duck_db: None,
            mono: None,
            background: None,
            eye_contact: None,
            chroma_key: None,
            log: None,
            lut: None,
            shape_style: None,
        }
    }

    #[test]
    fn a_shape_is_added_restyled_and_undone_step_by_step_and_never_joins_the_main_track() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, None).unwrap();
        let add =
            |kind, style| EditCmd::AddShape { start_us: 1_000_000, duration_us: None, kind, style, transform: None };
        let restyle = |id: &str, style: &ShapeStyle| {
            let mut cmd = update(id);
            if let EditCmd::UpdateClip { shape_style, .. } = &mut cmd {
                *shape_style = Some(style.clone());
            }
            cmd
        };
        let id = e.apply(add(ShapeKind::Ellipse, None), None).unwrap().select[0].clone();
        let (ti, ci) = e.project.find_clip(&id).unwrap();
        let clip = &e.project.tracks[ti].clips[ci];
        assert!(ti > 0 && e.project.tracks[ti].kind == TrackKind::Video);
        assert_eq!((clip.start_us, clip.duration_us), (1_000_000, SHAPE_DURATION_US));
        let new = ShapeStyle::new(ShapeKind::Ellipse, &e.project.canvas);
        assert_eq!(
            clip.content,
            ClipContent::Shape { kind: ShapeKind::Ellipse, style: new.clone(), transform: Transform::default() }
        );

        // A white arrow on a white background turns red; a wide oval gets a thin outline. Each is one undo step.
        let wide = ShapeStyle {
            width: 1080.0,
            height: 200.0,
            stroke_width: 3.0,
            stroke_color: "#ff0000".into(),
            ..new.clone()
        };
        e.apply(restyle(&id, &wide), None).unwrap();
        let style = |e: &Editor| match &e.project.tracks[ti].clips[ci].content {
            ClipContent::Shape { style, .. } => style.clone(),
            _ => panic!(),
        };
        assert_eq!(style(&e), wide);
        assert!(e.undo());
        assert_eq!(style(&e), new);
        assert!(e.undo());
        assert!(e.project.find_clip(&id).is_none());
        assert!(e.redo() && e.redo());
        assert_eq!(style(&e), wide);

        // Only a shape has a shape style, and a shape's own is kept within what draws.
        let main = e.project.tracks[0].clips[0].id.clone();
        assert!(e.apply(restyle(&main, &wide), None).is_err());
        let filled_line = ShapeStyle { fill: Some("#00ff00".into()), ..wide.clone() };
        e.apply(add(ShapeKind::Line, Some(filled_line)), None).unwrap();
        let line = e.project.tracks.iter().flat_map(|t| &t.clips).find_map(|c| match &c.content {
            ClipContent::Shape { kind: ShapeKind::Line, style, .. } => Some(style.clone()),
            _ => None,
        });
        assert_eq!(line.map(|s| (s.fill, s.height)), Some((None, 0.0)));

        // Dropped on the main track it goes right above it, and the main track keeps only its video.
        e.apply(
            EditCmd::MoveClip { clip_id: id.clone(), track_id: Some(MAIN_TRACK.into()), start_us: 0, new_track: None },
            None,
        )
        .unwrap();
        assert_eq!(e.project.tracks[0].clips.len(), 1);
        assert_eq!(e.project.find_clip(&id).unwrap().0, 1);

        // A canvas twice as large keeps the shape the same size on the picture.
        e.apply(
            EditCmd::SetCanvas { width: 2160, height: 3840, background: None, background_blur: None, fps: None },
            None,
        )
        .unwrap();
        let (ti, ci) = e.project.find_clip(&id).unwrap();
        let ClipContent::Shape { style, .. } = &e.project.tracks[ti].clips[ci].content else { panic!() };
        assert_eq!((style.width, style.height, style.stroke_width), (2160.0, 400.0, 6.0));
    }

    #[test]
    fn pasting_a_shapes_look_keeps_each_shapes_size() {
        let mut p = project();
        let add = |p: &mut Project, kind, style| {
            let cmd = EditCmd::AddShape { start_us: 0, duration_us: None, kind, style: Some(style), transform: None };
            p.apply(cmd).unwrap().select[0].clone()
        };
        let red = ShapeStyle {
            fill: Some("#ff0000".into()),
            radius: 0.5,
            ..ShapeStyle::new(ShapeKind::RoundedRectangle, &p.canvas)
        };
        let source = add(&mut p, ShapeKind::RoundedRectangle, red.clone());
        let small = ShapeStyle { width: 100.0, height: 50.0, ..ShapeStyle::new(ShapeKind::Ellipse, &p.canvas) };
        let target = add(&mut p, ShapeKind::Ellipse, small);
        let (ti, ci) = p.find_clip(&source).unwrap();
        let copied = CopiedClip {
            clip: p.tracks[ti].clips[ci].clone(),
            track_id: p.tracks[ti].id.clone(),
            track_kind: TrackKind::Video,
            keep_in_place: false,
        };
        p.apply(EditCmd::PasteAttributes { source: copied, clip_ids: vec![target.clone()] }).unwrap();
        let (ti, ci) = p.find_clip(&target).unwrap();
        let ClipContent::Shape { kind, style, .. } = &p.tracks[ti].clips[ci].content else { panic!() };
        assert_eq!(*kind, ShapeKind::Ellipse);
        assert_eq!(*style, ShapeStyle { width: 100.0, height: 50.0, radius: 0.0, ..red });
    }

    #[test]
    fn speed_changes_length_and_split_keeps_source() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let id = p.tracks[0].clips[0].id.clone();
        let EditCmd::UpdateClip { clip_id, transform, volume, text, style, adjust, fade_in_us, fade_out_us, .. } =
            update(&id)
        else {
            unreachable!()
        };
        p.apply(EditCmd::UpdateClip {
            clip_id,
            transform,
            volume,
            text,
            style,
            speed: Some(2.0),
            keep_pitch: None,
            reverse: None,
            ramp: None,
            adjust,
            fade_in_us,
            fade_out_us,
            clean_voice: None,
            dereverb: None,
            normalize: None,
            leveler: None,
            shape: None,
            duck_db: None,
            mono: None,
            background: None,
            eye_contact: None,
            chroma_key: None,
            log: None,
            lut: None,
            shape_style: None,
        })
        .unwrap();
        assert_eq!(main_layout(&p), vec![(0, 2500)]);
        p.apply(EditCmd::SplitClip { clip_id: id, at_us: 1_000_000 }).unwrap();
        let ClipContent::Media { source_in_us, .. } = &p.tracks[0].clips[1].content else { panic!() };
        assert_eq!(*source_in_us, 2_000_000);
    }

    #[test]
    fn a_loop_goes_on_what_shows_and_survives_a_split_a_freeze_and_a_paste() {
        use crate::model::LoopKind;
        let mut p = project();
        let add = |p: &mut Project, cmd| p.apply(cmd).unwrap().select[0].clone();
        let clip = add(&mut p, EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None });
        let float = LoopAnimation { kind: LoopKind::Float, duration_us: 3_000_000, offset_us: 0 };
        let set = |id: &str, looped| EditCmd::SetLoop { clip_id: id.into(), r#loop: looped };
        let of = |p: &Project, id: &str| p.find_clip(id).and_then(|(ti, ci)| p.tracks[ti].clips[ci].anim_loop);
        p.apply(set(&clip, Some(float))).unwrap();
        // A round outside what a project may hold is brought within it.
        p.apply(set(&clip, Some(LoopAnimation { duration_us: 1, ..float }))).unwrap();
        assert_eq!(of(&p, &clip).unwrap().duration_us, 200_000);
        p.apply(set(&clip, Some(float))).unwrap();
        let still = add(&mut p, EditCmd::FreezeFrame { clip_id: clip.clone(), at_us: 1_000_000, duration_us: None });
        assert_eq!(of(&p, &still), None);
        let rest = p.tracks[0].clips[2].id.clone();
        assert_eq!(of(&p, &rest), Some(LoopAnimation { offset_us: 1_000_000, ..float }));

        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let text = |start_us| EditCmd::AddText { start_us, text: "Hi".into(), style: style.clone() };
        let (first, second) = (add(&mut p, text(0)), add(&mut p, text(4_000_000)));
        p.apply(set(&first, Some(float))).unwrap();
        p.apply(EditCmd::PasteAttributes { source: copied(&p, &first), clip_ids: vec![second.clone()] }).unwrap();
        assert_eq!(of(&p, &second), Some(float));
        p.apply(set(&second, None)).unwrap();
        assert_eq!(of(&p, &second), None);

        let music = add(&mut p, EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None });
        let hit = Effect {
            plugin: "nuzky".into(),
            effect: "flash".into(),
            name: "Flash".into(),
            version: "1".into(),
            params: Default::default(),
        };
        let layer = add(
            &mut p,
            EditCmd::AddAdjustment {
                start_us: 500_000,
                duration_us: Some(500_000),
                adjust: None,
                effects: Some(vec![hit.clone()]),
            },
        );
        let (ti, ci) = p.find_clip(&layer).unwrap();
        assert_eq!(p.tracks[ti].clips[ci].effects, std::slice::from_ref(&hit));
        for refused in [&music, &layer] {
            assert!(p.apply(set(refused, Some(float))).is_err());
        }
        let five = Some(vec![hit; MAX_CLIP_EFFECTS + 1]);
        let tracks = p.tracks.len();
        assert!(
            p.apply(EditCmd::AddAdjustment { start_us: 0, duration_us: None, adjust: None, effects: five }).is_err()
        );
        assert_eq!(p.tracks.len(), tracks);
    }

    /// Trimming a clip played backwards or on a ramp cuts what plays at the moved edge and leaves the rest playing
    /// as it did; the file's edges stop it as they stop any clip.
    #[test]
    fn reversed_and_ramped_clips_keep_playing_what_they_did_when_trimmed_or_split() {
        use crate::retime::Retime;
        let cmd = |v: serde_json::Value| serde_json::from_value::<EditCmd>(v).unwrap();
        let mut p = project();
        let id = p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap().select[0]
            .clone();
        let part = |p: &Project| {
            let c = &p.tracks[0].clips[0];
            let ClipContent::Media { source_in_us, speed, .. } = &c.content else { unreachable!() };
            (c.duration_us, *source_in_us, *speed)
        };
        let update = |v: serde_json::Value| {
            let mut v = v;
            v["type"] = "updateClip".into();
            v["clipId"] = id.as_str().into();
            cmd(v)
        };
        let trim = |start: i64, duration: i64, source: i64| {
            cmd(
                serde_json::json!({"type": "trimClip", "clipId": id, "startUs": start, "durationUs": duration, "sourceInUs": source}),
            )
        };

        // Backwards, the head of the clip is the end of its part of the file and its tail the start, whatever source
        // start the timeline sends as it would for a clip played forwards.
        p.apply(update(serde_json::json!({"reverse": true}))).unwrap();
        assert_eq!(part(&p), (5_000_000, 0, 1.0));
        p.apply(trim(1_000_000, 4_000_000, 1_000_000)).unwrap();
        assert_eq!(part(&p), (4_000_000, 0, 1.0));
        p.apply(trim(0, 3_000_000, 1_000_000)).unwrap();
        assert_eq!(part(&p), (3_000_000, 1_000_000, 1.0));
        // Pulled out past the file's end at its head, it stops there.
        p.apply(trim(-2_000_000, 5_000_000, 0)).unwrap();
        assert_eq!(part(&p), (4_000_000, 1_000_000, 1.0));

        // A ramp from 2x to 0.5x keeps the 4 s of the file and plays them in 3.2 s; its speed is the average.
        p.apply(update(serde_json::json!({"ramp": [{"at": 0.0, "speed": 2.0}, {"at": 1.0, "speed": 0.5}]}))).unwrap();
        assert_eq!(part(&p), (3_200_000, 1_000_000, 1.25));
        let whole = p.tracks[0].clips[0].clone();
        let before = Retime::of(&whole).unwrap();
        // Trimmed at its tail, what is left plays as it did; so does each half of a split.
        p.apply(trim(0, 2_000_000, 1_000_000)).unwrap();
        let trimmed = p.tracks[0].clips[0].clone();
        let after = Retime::of(&trimmed).unwrap();
        for t in [0.0, 700_000.0, 1_999_000.0] {
            assert!((before.source_at(t) - after.source_at(t)).abs() < 2.0, "{t}");
        }
        p.apply(cmd(serde_json::json!({"type": "splitClip", "clipId": id, "atUs": 800_000}))).unwrap();
        let (a, b) = (&p.tracks[0].clips[0], &p.tracks[0].clips[1]);
        let (ma, mb) = (Retime::of(a).unwrap(), Retime::of(b).unwrap());
        for t in [0.0, 400_000.0, 799_000.0, 800_000.0, 1_500_000.0] {
            let got = if t < 800_000.0 { ma.source_at(t) } else { mb.source_at(t - 800_000.0) };
            assert!((got - before.source_at(t)).abs() < 2.0, "{t}");
        }
        assert!(matches!(&b.content, ClipContent::Media { reverse: true, ramp, .. } if ramp.len() == 2));

        // Speed scales a ramp; an empty ramp keeps the average speed and the length.
        let second = b.id.clone();
        let (duration, speed) = (b.duration_us, b.content.clone());
        let ClipContent::Media { speed: old, .. } = speed else { unreachable!() };
        let set = |v: serde_json::Value| {
            let mut v = v;
            v["type"] = "updateClip".into();
            v["clipId"] = second.as_str().into();
            cmd(v)
        };
        p.apply(set(serde_json::json!({"speed": old * 2.0}))).unwrap();
        let ClipContent::Media { ramp, speed, .. } = &p.tracks[0].clips[1].content else { unreachable!() };
        assert!((speed - old * 2.0).abs() < 1e-3 && ramp.len() == 2, "{speed} {ramp:?}");
        assert!((p.tracks[0].clips[1].duration_us - duration / 2).abs() <= 2);
        let halved = p.tracks[0].clips[1].duration_us;
        p.apply(set(serde_json::json!({"ramp": []}))).unwrap();
        assert!(matches!(&p.tracks[0].clips[1].content, ClipContent::Media { ramp, .. } if ramp.is_empty()));
        assert_eq!(p.tracks[0].clips[1].duration_us, halved);

        // What has no source time to play differently refuses, as do half-made ramps and speed with a ramp.
        let ramp = serde_json::json!([{"at": 0.0, "speed": 1.0}, {"at": 1.0, "speed": 2.0}]);
        assert!(p.apply(set(serde_json::json!({"speed": 2.0, "ramp": ramp}))).is_err());
        assert!(
            p.apply(set(serde_json::json!({"ramp": [{"at": 0.2, "speed": 1.0}, {"at": 1.0, "speed": 2.0}]}))).is_err()
        );
        let freeze = p
            .apply(cmd(serde_json::json!({"type": "freezeFrame", "clipId": second, "atUs": p.tracks[0].clips[1].start_us + 100_000})))
            .unwrap()
            .select[0]
            .clone();
        let ClipContent::Media { reverse, ramp: frozen, .. } =
            &p.tracks[0].clips.iter().find(|c| c.id == freeze).unwrap().content
        else {
            unreachable!()
        };
        assert!(!reverse && frozen.is_empty(), "a freeze frame keeps the reverse or ramp of its clip");
        let on_freeze = cmd(serde_json::json!({"type": "updateClip", "clipId": freeze, "reverse": true}));
        assert!(p.apply(on_freeze).is_err());

        // A picture put in a clip played backwards on a ramp has no time to play so; the clip takes it as a still.
        p.apply(EditCmd::AddAssets { assets: vec![asset("photo", AssetKind::Image, 1)] }).unwrap();
        let first = p.tracks[0].clips[0].id.clone();
        p.apply(cmd(serde_json::json!({"type": "replaceClip", "clipId": first, "assetId": "photo"}))).unwrap();
        let ClipContent::Media { reverse, ramp, .. } = &p.tracks[0].clips[0].content else { unreachable!() };
        assert!(!reverse && ramp.is_empty());
    }

    #[test]
    fn slowing_down_an_overlay_clip_cannot_overlap_its_neighbour() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }, None).unwrap();
        let track = e.project.tracks[1].id.clone();
        let first = e.project.tracks[1].clips[0].id.clone();
        e.apply(
            EditCmd::TrimClip { clip_id: first.clone(), start_us: 0, duration_us: 5_000_000, source_in_us: None },
            None,
        )
        .unwrap();
        e.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(5_000_000), track_id: Some(track) }, None)
            .unwrap();
        let before = e.project.clone();
        let EditCmd::UpdateClip { clip_id, transform, volume, text, style, adjust, fade_in_us, fade_out_us, .. } =
            update(&first)
        else {
            unreachable!()
        };
        let slower = EditCmd::UpdateClip {
            clip_id,
            transform,
            volume,
            text,
            style,
            speed: Some(0.5),
            keep_pitch: None,
            reverse: None,
            ramp: None,
            adjust,
            fade_in_us,
            fade_out_us,
            clean_voice: None,
            dereverb: None,
            normalize: None,
            leveler: None,
            shape: None,
            duck_db: None,
            mono: None,
            background: None,
            eye_contact: None,
            chroma_key: None,
            log: None,
            lut: None,
            shape_style: None,
        };
        assert!(e.apply(slower, None).is_err());
        assert_eq!(e.project, before);
    }

    #[test]
    fn trim_at_high_speed_stays_inside_the_source() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let id = p.tracks[0].clips[0].id.clone();
        let EditCmd::UpdateClip { clip_id, transform, volume, text, style, adjust, fade_in_us, fade_out_us, .. } =
            update(&id)
        else {
            unreachable!()
        };
        p.apply(EditCmd::UpdateClip {
            clip_id,
            transform,
            volume,
            text,
            style,
            speed: Some(10.0),
            keep_pitch: None,
            reverse: None,
            ramp: None,
            adjust,
            fade_in_us,
            fade_out_us,
            clean_voice: None,
            dereverb: None,
            normalize: None,
            leveler: None,
            shape: None,
            duck_db: None,
            mono: None,
            background: None,
            eye_contact: None,
            chroma_key: None,
            log: None,
            lut: None,
            shape_style: None,
        })
        .unwrap();
        p.apply(EditCmd::TrimClip { clip_id: id, start_us: 0, duration_us: 33_334, source_in_us: Some(4_966_666) })
            .unwrap();
        let c = &p.tracks[0].clips[0];
        let ClipContent::Media { source_in_us, speed, .. } = &c.content else { panic!() };
        let source_end = source_in_us + (c.duration_us as f64 * *speed as f64).round() as i64;
        assert!(source_end <= 5_000_000, "source ends at {source_end}");
    }

    #[test]
    fn detach_audio_silences_the_video_clip() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let a = p.tracks[0].clips[0].id.clone();
        let sound = p.apply(EditCmd::DetachAudio { clip_id: a.clone() }).unwrap().select[0].clone();
        let ClipContent::Media { volume, .. } = &p.tracks[0].clips[0].content else { panic!() };
        assert_eq!(*volume, 0.0);
        assert_eq!(p.tracks[1].kind, TrackKind::Audio);
        assert!(p.apply(EditCmd::DetachAudio { clip_id: a }).is_err());
        // The detached sound is audio: it cannot be detached again and moves along audio tracks.
        assert!(p.apply(EditCmd::DetachAudio { clip_id: sound.clone() }).is_err());
        p.apply(EditCmd::MoveClip { clip_id: sound.clone(), track_id: None, start_us: 1_000_000, new_track: None })
            .unwrap();
        let track = p.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == sound)).unwrap();
        assert_eq!(track.kind, TrackKind::Audio);
    }

    #[test]
    fn transitions_only_between_main_clips() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let (a, b) = (p.tracks[0].clips[0].id.clone(), p.tracks[0].clips[1].id.clone());
        let t = Transition { kind: crate::model::TransitionKind::Dissolve, duration_us: 9_000_000 };
        assert!(p.apply(EditCmd::SetTransition { clip_id: a, transition: Some(t) }).is_err());
        p.apply(EditCmd::SetTransition { clip_id: b, transition: Some(t) }).unwrap();
        assert_eq!(p.tracks[0].clips[1].transition_in.unwrap().duration_us, 2_000_000);
    }

    #[test]
    fn cuts_keep_the_fade_in_on_the_first_piece_and_the_fade_out_on_the_last() {
        let fades = |p: &Project, ti: usize| {
            p.tracks[ti]
                .clips
                .iter()
                .map(|c| match &c.content {
                    ClipContent::Media { fade_in_us, fade_out_us, .. } => (*fade_in_us / 1000, *fade_out_us / 1000),
                    ClipContent::Text { .. }
                    | ClipContent::Adjustment { .. }
                    | ClipContent::Shape { .. }
                    | ClipContent::Graphic { .. } => panic!(),
                })
                .collect::<Vec<_>>()
        };
        // Music with 2 s fades split in the middle keeps playing through the split.
        let mut p = project();
        let id = p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap().select
            [0]
        .clone();
        let fade: EditCmd = serde_json::from_value(serde_json::json!({
            "type":"updateClip", "clipId":id, "fadeInUs":2_000_000, "fadeOutUs":2_000_000
        }))
        .unwrap();
        p.apply(fade).unwrap();
        p.apply(EditCmd::SplitClip { clip_id: id, at_us: 10_000_000 }).unwrap();
        assert_eq!(fades(&p, 1), vec![(2000, 0), (0, 2000)]);
        // Silence cuts on a clip with short fades do not fade every piece in and out.
        let mut p = project();
        let id = p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap().select[0]
            .clone();
        let fade: EditCmd = serde_json::from_value(serde_json::json!({
            "type":"updateClip", "clipId":id, "fadeInUs":300_000, "fadeOutUs":300_000
        }))
        .unwrap();
        p.apply(fade).unwrap();
        p.apply(EditCmd::RippleDeleteRanges {
            ranges: vec![
                TimeRange { start_us: 1_000_000, end_us: 1_500_000 },
                TimeRange { start_us: 3_000_000, end_us: 3_500_000 },
            ],
            keep_track_ids: None,
        })
        .unwrap();
        assert_eq!(fades(&p, 0), vec![(300, 0), (0, 0), (0, 300)]);
    }

    #[test]
    fn duration_edits_reclamp_both_audio_fades_on_every_track() {
        for asset_id in ["a", "m"] {
            for operation in ["trim", "speed", "split", "ripple"] {
                let mut p = project();
                let id = p
                    .apply(EditCmd::AddClip { asset_id: asset_id.into(), start_us: None, track_id: None })
                    .unwrap()
                    .select[0]
                    .clone();
                let (ti, ci) = p.find_clip(&id).unwrap();
                let duration = p.tracks[ti].clips[ci].duration_us;
                let fade: EditCmd = serde_json::from_value(serde_json::json!({
                    "type":"updateClip", "clipId":id, "fadeInUs":duration / 2, "fadeOutUs":duration / 2
                }))
                .unwrap();
                p.apply(fade).unwrap();
                let cmd = match operation {
                    "trim" => {
                        EditCmd::TrimClip { clip_id: id, start_us: 0, duration_us: 1_000_000, source_in_us: None }
                    }
                    "speed" => {
                        serde_json::from_value(serde_json::json!({"type":"updateClip", "clipId":id, "speed":10.0}))
                            .unwrap()
                    }
                    "split" => EditCmd::SplitClip { clip_id: id, at_us: 1_000_000 },
                    _ => EditCmd::RippleDeleteRanges {
                        ranges: vec![TimeRange { start_us: 1_000_000, end_us: duration - 1_000_000 }],
                        keep_track_ids: Some(vec![]),
                    },
                };
                p.apply(cmd).unwrap();
                // Cut pieces lose the fade at the cut and keep the clamped fade at the outer edge.
                let clips: Vec<_> = p.tracks.iter().flat_map(|track| &track.clips).collect();
                for (index, clip) in clips.iter().enumerate() {
                    let ClipContent::Media { fade_in_us, fade_out_us, .. } = &clip.content else { panic!() };
                    let half = clip.duration_us / 2;
                    assert_eq!(
                        (*fade_in_us, *fade_out_us),
                        (if index == 0 { half } else { 0 }, if index == clips.len() - 1 { half } else { 0 }),
                        "{asset_id}: {operation}"
                    );
                }
            }
        }
    }

    #[test]
    fn duration_edits_reclamp_both_adjacent_transitions() {
        for operation in ["trim", "speed", "split_left", "split_right", "ripple"] {
            let mut p = project();
            for _ in 0..3 {
                p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
            }
            for ci in [1, 2] {
                p.apply(EditCmd::SetTransition {
                    clip_id: p.tracks[0].clips[ci].id.clone(),
                    transition: Some(Transition {
                        kind: crate::model::TransitionKind::Dissolve,
                        duration_us: 2_000_000,
                    }),
                })
                .unwrap();
            }
            let clip_id = p.tracks[0].clips[1].id.clone();
            let cmd = match operation {
                "trim" => EditCmd::TrimClip { clip_id, start_us: 5_000_000, duration_us: 500_000, source_in_us: None },
                "speed" => EditCmd::UpdateClip {
                    clip_id,
                    speed: Some(10.0),
                    keep_pitch: None,
                    reverse: None,
                    ramp: None,
                    transform: None,
                    volume: None,
                    text: None,
                    style: None,
                    adjust: None,
                    fade_in_us: None,
                    fade_out_us: None,
                    clean_voice: None,
                    dereverb: None,
                    normalize: None,
                    leveler: None,
                    shape: None,
                    duck_db: None,
                    mono: None,
                    background: None,
                    eye_contact: None,
                    chroma_key: None,
                    log: None,
                    lut: None,
                    shape_style: None,
                },
                "split_left" => EditCmd::SplitClip { clip_id, at_us: 5_500_000 },
                "split_right" => EditCmd::SplitClip { clip_id, at_us: 9_500_000 },
                _ => EditCmd::RippleDeleteRanges {
                    ranges: vec![TimeRange { start_us: 5_500_000, end_us: 9_500_000 }],
                    keep_track_ids: None,
                },
            };
            p.apply(cmd).unwrap();
            let clips = &p.tracks[0].clips;
            for pair in clips.windows(2) {
                if let Some(transition) = pair[1].transition_in {
                    assert!(transition.duration_us <= pair[0].duration_us.min(pair[1].duration_us), "{operation}");
                }
            }
            assert!(clips.iter().any(|c| c.transition_in.is_some_and(|t| t.duration_us == 500_000)), "{operation}");
        }
    }

    #[test]
    fn batches_are_atomic_and_one_undo_step() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, None).unwrap();
        let id = e.project.tracks[0].clips[0].id.clone();
        let split = |at_us| EditCmd::SplitClip { clip_id: id.clone(), at_us };
        let before = e.project.clone();
        // The second split is outside the clip, so nothing may change.
        assert!(e.apply_batch(vec![split(1_000_000), split(60_000_000)], None).is_err());
        assert_eq!(e.project, before);
        e.apply_batch(vec![split(1_000_000), split(500_000)], None).unwrap();
        assert_eq!(e.project.tracks[0].clips.len(), 3);
        assert!(e.undo());
        assert_eq!(e.project, before);
    }

    #[test]
    fn a_run_is_one_sealed_step_that_can_be_dropped_without_redo() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, Some("user".into()))
            .unwrap();
        let after_user = e.project.clone();
        e.seal();
        let run = "run:1";
        for asset in ["b", "a"] {
            e.apply(EditCmd::AddClip { asset_id: asset.into(), start_us: None, track_id: None }, Some(run.into()))
                .unwrap();
        }
        e.seal();
        assert_eq!(e.last_key(), Some(run));
        // After sealing, the same key starts a new step instead of joining the run.
        e.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }, Some(run.into())).unwrap();
        assert!(e.undo());
        assert_eq!(e.project.tracks[0].clips.len(), 3);
        assert!(!e.drop_last("run:2"));
        assert!(e.drop_last(run));
        assert_eq!(e.project, after_user);
        assert!(!e.can_redo());
        assert_eq!(e.last_key(), Some("user"));
        // A whole run comes back with one redo.
        e.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }, Some(run.into())).unwrap();
        e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, Some(run.into())).unwrap();
        assert!(e.undo());
        assert_eq!(e.project, after_user);
        assert!(e.redo());
        assert_eq!(e.project.tracks[0].clips.len(), 3);
        assert_eq!(e.last_key(), Some(run));
    }

    #[test]
    fn a_wide_video_turned_vertical_takes_its_captions_out_from_under_the_apps_buttons() {
        let captioned = |y: Option<f32>, back: bool| {
            let mut p = Project::new("ratio");
            p.canvas = Canvas { width: 1920, height: 1080, ..p.canvas };
            let segments =
                vec![CaptionSegment { start_us: 0, end_us: 1_000_000, text: "Ahoj".into(), words: Vec::new() }];
            let transform = Some(TransformPatch { y, ..Default::default() });
            let style = caption_presets()[0].style.clone();
            p.apply(EditCmd::AddCaptions {
                segments,
                style,
                anim_in: None,
                anim_out: None,
                transform,
                translation: None,
            })
            .unwrap();
            p.apply(EditCmd::SetCanvas {
                width: 1080,
                height: 1920,
                background: None,
                background_blur: None,
                fps: None,
            })
            .unwrap();
            if back {
                let (width, height, background, background_blur, fps) = (1920, 1080, None, None, None);
                p.apply(EditCmd::SetCanvas { width, height, background, background_blur, fps }).unwrap();
            }
            let clip = &p.tracks.iter().find(|t| t.is_captions()).unwrap().clips[0];
            let ClipContent::Text { transform, style, .. } = &clip.content else { unreachable!() };
            (transform.y, transform.scale, style.max_width)
        };
        let vertical = CAPTION_LAYOUTS.vertical;
        let (y, scale, width) = captioned(None, false);
        assert!((y - vertical.y).abs() < 1e-3 && scale == vertical.scale, "{y} {scale}");
        assert_eq!(width, Some(720.0));
        assert_eq!(captioned(Some(-0.3), false).0, -0.3, "captions put at the top stay there");
        for y in [0.05, 0.2, 0.37, 0.41, 0.46] {
            let (back, scale, width) = captioned(Some(y), true);
            assert!((back - y).abs() < 1e-3 && scale == CAPTION_LAYOUTS.wide.scale, "{y} comes back as {back} {scale}");
            assert_eq!(width, None);
        }
    }

    #[test]
    fn a_translation_stays_clear_of_the_speech_in_every_format_and_returns_to_its_place() {
        const SHAPES: [(u32, u32); 4] = [(1080, 1920), (1080, 1080), (1920, 1080), (1080, 1350)];
        let long = "Dneska vám ukážu jak natočit celé video";
        let texts = |p: &Project, speech: bool| -> (String, TextStyle, Transform) {
            let track = p.tracks.iter().find(|t| t.is_captions() && t.is_speech_captions() == speech).unwrap();
            let ClipContent::Text { text, style, transform, .. } = &track.clips[0].content else { unreachable!() };
            (text.clone(), style.clone(), *transform)
        };
        let reshape = |p: &mut Project, (width, height): (u32, u32)| {
            p.apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None }).unwrap();
        };
        let made = |(width, height): (u32, u32), scale: Option<f32>, translated_y: Option<f32>, size: f32| {
            let mut p = Project::new("ratio");
            p.canvas = Canvas { width, height, ..p.canvas };
            for translation in [None, Some("en".to_owned())] {
                let mut style = caption_presets()[0].style.clone();
                style.font_size *= size;
                let mut y = None;
                if translation.is_some() {
                    style.font_size *= 0.7;
                    let speech = p.tracks.iter().find(|t| t.is_speech_captions()).unwrap();
                    let scale = texts(&p, true).2.scale;
                    y = translated_y.or_else(|| Some(translation_y(speech, &[(long, &style, scale)], &p.canvas)));
                }
                let scale = if translation.is_some() { Some(texts(&p, true).2.scale) } else { scale };
                p.apply(EditCmd::AddCaptions {
                    segments: vec![CaptionSegment {
                        start_us: 0,
                        end_us: 1_000_000,
                        text: long.into(),
                        words: Vec::new(),
                    }],
                    style,
                    anim_in: None,
                    anim_out: None,
                    transform: Some(TransformPatch { y, scale, ..Default::default() }),
                    translation,
                })
                .unwrap();
            }
            p
        };
        for from in SHAPES {
            for (scale, size) in [(None, 1.0), (Some(1.0), 1.0), (None, 1.35)] {
                for to in SHAPES {
                    let mut p = made(from, scale, None, size);
                    let (speech_start, start) = (texts(&p, true), texts(&p, false));
                    reshape(&mut p, to);
                    let half = |(text, style, transform): &(String, TextStyle, Transform)| {
                        let usual = p
                            .canvas
                            .safe_area()
                            .map_or(p.canvas.width as f32 * 0.9, |area| area.centered_width(p.canvas.width as f32));
                        let bare = TextStyle { shadow: None, ..style.clone() };
                        let wrap = style.max_width.unwrap_or(usual);
                        crate::text::text_height(text, &bare, wrap) * transform.scale / 2.0
                    };
                    let (speech, translated) = (texts(&p, true), texts(&p, false));
                    let apart = (speech.2.y - translated.2.y).abs() * p.canvas.height as f32;
                    assert!(apart >= half(&speech) + half(&translated), "{from:?} to {to:?} at {scale:?}: {apart}");
                    reshape(&mut p, from);
                    for (speech, was) in [(true, speech_start), (false, start)] {
                        let (_, style, now) = texts(&p, speech);
                        let same = (now.y - was.2.y).abs() < 1e-3 && now.scale == was.2.scale;
                        assert!(same && style == was.1, "{from:?} to {to:?} and back at {scale:?}, speech {speech}");
                    }
                }
            }
        }
        for size in [1.0, 1.35] {
            let from = (1080, 1920);
            let direct = |to: (u32, u32)| {
                let mut p = made(from, None, None, size);
                reshape(&mut p, to);
                p
            };
            let mut p = made(from, None, None, size);
            for step in [2, 1, 0, 6, 4, 10, 9, 3, 8, 5, 7, 0, 11, 1, 4] {
                let ((width, height), quality) = (SHAPES[step % 4], [2, 3, 6][step / 4]);
                let to = (width * quality / 3, height * quality / 3);
                reshape(&mut p, to);
                let straight = direct(to);
                for speech in [true, false] {
                    let ((_, a, at), (_, b, there)) = (texts(&p, speech), texts(&straight, speech));
                    let width = |style: &TextStyle| style.max_width.map(|width| (width / p.canvas.unit()).round());
                    assert!(
                        (at.y - there.y).abs() < 2e-3 && at.scale == there.scale && width(&a) == width(&b),
                        "{to:?} by way of other formats, speech {speech}, size {size}: {at:?} and not {there:?}"
                    );
                }
            }
        }
        let mut p = made((1080, 1920), None, Some(-0.4), 1.0);
        reshape(&mut p, (1920, 1080));
        assert_eq!(texts(&p, false).2.y, -0.4, "a translation put at the top stays");
        for to in &SHAPES[1..] {
            let mut p = made((1080, 1920), None, Some(0.4), 1.0);
            let start = (texts(&p, true), texts(&p, false));
            reshape(&mut p, *to);
            reshape(&mut p, (1080, 1920));
            let end = (texts(&p, true), texts(&p, false));
            let near = |a: &(String, TextStyle, Transform), b: &(String, TextStyle, Transform)| {
                a.1 == b.1 && a.2.scale == b.2.scale && (a.2.y - b.2.y).abs() < 1e-3
            };
            assert!(near(&end.0, &start.0) && near(&end.1, &start.1), "dragged lower, {to:?} and back: {end:?}");
        }
    }

    #[test]
    fn captions_replace_previous_caption_track() {
        let mut p = project();
        let style = TextStyle {
            font_family: None,
            font_size: 70.0,
            color: "#fff".into(),
            bold: true,
            font_weight: None,
            stroke_width: 5.0,
            stroke_color: "#000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        let seg = |s, e, t: &str| CaptionSegment { start_us: s, end_us: e, text: t.into(), words: Vec::new() };
        p.apply(EditCmd::AddCaptions {
            segments: vec![seg(0, 1_200_000, "Ahoj"), seg(1_000_000, 2_000_000, "světe")],
            style: style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let track = p.tracks.iter().find(|t| t.name == "Captions").unwrap().id.clone();
        p.apply(EditCmd::ReplaceCaptions {
            track_id: track,
            segments: vec![seg(0, 1_000_000, "Znovu")],
            style: style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            ranges: None,
        })
        .unwrap();
        let caption_tracks: Vec<_> = p.tracks.iter().filter(|t| t.name == "Captions").collect();
        assert_eq!(caption_tracks.len(), 1);
        assert_eq!(caption_tracks[0].clips.len(), 1);
        // Adding never removes an existing captions track.
        p.apply(EditCmd::AddCaptions {
            segments: vec![seg(0, 1_000_000, "Druhá")],
            style: style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        assert_eq!(p.tracks.iter().filter(|t| t.name == "Captions").count(), 2);
        // A title added where a captions track is free still gets its own track, so replacing
        // the captions never removes it.
        p.apply(EditCmd::AddText { start_us: 5_000_000, text: "Title".into(), style: style.clone() }).unwrap();
        let titles = p.tracks.iter().find(|t| t.kind == TrackKind::Text && !t.is_captions()).unwrap().id.clone();
        let replace = EditCmd::ReplaceCaptions {
            track_id: titles.clone(),
            segments: vec![seg(0, 1_000_000, "X")],
            style: style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            ranges: None,
        };
        assert!(p.apply(replace).is_err());
        let captions = p.tracks.iter().find(|t| t.is_captions()).unwrap().id.clone();
        p.apply(EditCmd::ReplaceCaptions {
            track_id: captions,
            segments: vec![seg(0, 1_000_000, "Y")],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            ranges: None,
        })
        .unwrap();
        let title = &p.tracks.iter().find(|t| t.id == titles).unwrap().clips[0].content;
        assert!(matches!(title, ClipContent::Text { text, .. } if text == "Title"));
    }

    /// A range sped up plays its video and sound faster, keeping the pitch, and every other track over it gets shorter
    /// by as much: captions keep their words over the picture, music kept in place stays, and what follows moves.
    #[test]
    fn speeding_up_a_range_keeps_every_track_in_sync() {
        let mut p = Project::new("t");
        p.apply(EditCmd::AddAssets {
            assets: vec![asset("v", AssetKind::Video, 10), asset("song", AssetKind::Audio, 20)],
        })
        .unwrap();
        p.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "song".into(), start_us: Some(0), track_id: None }).unwrap();
        let word = |text: &str, start_us: i64| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 400_000,
            key: false,
            marked: None,
        };
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        p.apply(EditCmd::AddCaptions {
            segments: vec![CaptionSegment {
                start_us: 1_000_000,
                end_us: 5_000_000,
                text: "ahoj svete".into(),
                words: vec![word("ahoj", 1_000_000), word("svete", 4_500_000)],
            }],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let music = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().clone();
        let range = TimeRange { start_us: 2_000_000, end_us: 4_000_000 };
        p.apply(EditCmd::SpeedUpRanges { ranges: vec![range], speed: 4.0, keep_track_ids: None }).unwrap();
        let main: Vec<_> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { source_in_us, speed, keep_pitch, .. } => {
                    (c.start_us, c.end_us(), *source_in_us, *speed, *keep_pitch)
                }
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(
            main,
            [
                (0, 2_000_000, 0, 1.0, false),
                (2_000_000, 2_500_000, 2_000_000, 4.0, true),
                (2_500_000, 8_500_000, 4_000_000, 1.0, false)
            ]
        );
        assert_eq!(p.tracks.iter().find(|t| t.id == music.id).unwrap(), &music);
        let caption = &p.tracks.iter().find(|t| t.is_captions()).unwrap().clips[0];
        let ClipContent::Text { words, .. } = &caption.content else { unreachable!() };
        assert_eq!((caption.start_us, caption.end_us()), (1_000_000, 3_500_000));
        assert_eq!(words.iter().map(|w| caption.start_us + w.start_us).collect::<Vec<_>>(), [1_000_000, 3_000_000]);
        // A clip already playing fast is sped up no further than 10x: the range over it gets 2x faster.
        let fast = p.tracks[0].clips[1].id.clone();
        p.apply(serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": fast, "speed": 5})).unwrap())
            .unwrap();
        let before = p.duration_us();
        let piece = p.tracks[0].clips[1].clone();
        let range = TimeRange { start_us: piece.start_us, end_us: piece.end_us() };
        p.apply(EditCmd::SpeedUpRanges { ranges: vec![range], speed: 8.0, keep_track_ids: None }).unwrap();
        assert!(matches!(p.tracks[0].clips[1].content, ClipContent::Media { speed, .. } if speed == 10.0));
        assert_eq!(before - p.duration_us(), piece.duration_us / 2);
        // A range shorter than a frame at that speed keeps a frame and plays only as much of its file as it had.
        let short = TimeRange { start_us: 1_000_000, end_us: 1_050_000 };
        p.apply(EditCmd::SpeedUpRanges { ranges: vec![short], speed: 6.0, keep_track_ids: None }).unwrap();
        let fast = &p.tracks[0].clips[1];
        let ClipContent::Media { speed, .. } = fast.content else { unreachable!() };
        assert_eq!(fast.duration_us, p.frame_duration_us().ceil() as i64);
        assert!((fast.duration_us as f64 * f64::from(speed) - 50_000.0).abs() < 1.0, "{speed}");
        for speed in [1.0, 0.5, 11.0, f32::NAN] {
            assert!(p.apply(EditCmd::SpeedUpRanges { ranges: vec![range], speed, keep_track_ids: None }).is_err());
        }
    }

    #[test]
    fn every_caption_gets_the_animations_of_its_style() {
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 95.0, "color": "#ffffff"})).unwrap();
        let seg = |s, e, t: &str| CaptionSegment { start_us: s, end_us: e, text: t.into(), words: Vec::new() };
        let pop = Some(Animation { kind: crate::model::AnimationKind::Pop, duration_us: 200_000 });
        let clips = caption_clips(
            vec![seg(0, 1_000_000, "first"), seg(1_000_000, 2_000_000, "second")],
            &style,
            [pop, None],
            None,
            &Project::new("c").canvas,
            33_334,
        )
        .unwrap();
        assert!(clips.iter().all(|c| c.anim_in == pop && c.anim_out.is_none()));
        // An older command without animations reads as none.
        let old: EditCmd = serde_json::from_value(serde_json::json!({
            "type": "addCaptions", "segments": [], "style": style
        }))
        .unwrap();
        assert!(matches!(old, EditCmd::AddCaptions { anim_in: None, anim_out: None, transform: None, .. }));
    }

    #[test]
    fn captions_with_equal_starts_merge_instead_of_overlapping() {
        let style = TextStyle {
            font_family: None,
            font_size: 40.0,
            color: "#fff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
            stroke_color: "#000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        let seg = |s, e, t: &str| CaptionSegment { start_us: s, end_us: e, text: t.into(), words: Vec::new() };
        let clips = caption_clips(
            vec![seg(0, 1_000_000, "first"), seg(0, 2_000_000, "second"), seg(1_500_000, 3_000_000, "third")],
            &style,
            [None, None],
            None,
            &Project::new("c").canvas,
            33_334,
        )
        .unwrap();
        let spans: Vec<_> = clips.iter().map(|c| (c.start_us, c.end_us())).collect();
        assert_eq!(spans, vec![(0, 1_500_000), (1_500_000, 3_000_000)]);
        let ClipContent::Text { text, .. } = &clips[0].content else { panic!() };
        assert_eq!(text, "first second");
    }

    #[test]
    fn ripple_delete_rejects_unknown_kept_tracks() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let before = p.clone();
        let cut = EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us: 0, end_us: 500_000 }],
            keep_track_ids: Some(vec!["musci".into()]),
        };
        assert!(p.apply(cut).unwrap_err().to_string().contains("Unknown track in keepTrackIds: musci"));
        assert_eq!(p, before);
    }

    #[test]
    fn ripple_delete_keeps_all_tracks_in_sync() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        let style = TextStyle {
            font_family: None,
            font_size: 40.0,
            color: "#fff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
            stroke_color: "#000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        p.apply(EditCmd::AddText { start_us: 2_000_000, text: "hi".into(), style }).unwrap();
        let music = p.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().id.clone();
        let ranges = vec![
            TimeRange { start_us: 3_000_000, end_us: 3_500_000 },
            TimeRange { start_us: 1_000_000, end_us: 2_000_000 },
            TimeRange { start_us: 1_500_000, end_us: 2_000_000 },
        ];
        p.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: Some(vec![music.clone()]) }).unwrap();
        // Main: 5 s minus 1.5 s, cut into three pieces with continuous source.
        assert_eq!(main_layout(&p), vec![(0, 1000), (1000, 1000), (2000, 1500)]);
        let sources: Vec<i64> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { source_in_us, .. } => *source_in_us / 1000,
                _ => -1,
            })
            .collect();
        assert_eq!(sources, vec![0, 2000, 3500]);
        // The text clip [2 s, 5 s) loses [3, 3.5); its longer later part [3.5, 5) stays (one
        // copy of the text) and moves left by both cuts, staying over the same video frames.
        let text = p.tracks.iter().find(|t| t.kind == TrackKind::Text).unwrap();
        let spans: Vec<_> = text.clips.iter().map(|c| (c.start_us / 1000, c.end_us() / 1000)).collect();
        assert_eq!(spans, vec![(2000, 3500)]);
        // Kept music is untouched.
        let music = p.tracks.iter().find(|t| t.id == music).unwrap();
        assert_eq!((music.clips[0].start_us, music.clips[0].duration_us), (0, 20_000_000));
    }

    #[test]
    fn ripple_delete_inside_a_caption_keeps_one_copy_of_its_text() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let style = TextStyle {
            font_family: None,
            font_size: 40.0,
            color: "#fff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
            stroke_color: "#000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        let seg = CaptionSegment { start_us: 1_000_000, end_us: 3_000_000, text: "jsem se".into(), words: Vec::new() };
        p.apply(EditCmd::AddCaptions {
            segments: vec![seg],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let clip_id = p.tracks.iter().find(|t| t.is_captions()).unwrap().clips[0].id.clone();
        // A keyframe at 2.5 s on the timeline, inside the part that stays.
        let keyframes = vec![Keyframe { t_us: 1_500_000, transform: Transform::default(), ease: Ease::Linear }];
        p.apply(EditCmd::SetKeyframes { clip_id, keyframes }).unwrap();
        // Cutting [1.5, 2.2) leaves 0.5 s before and 0.8 s after: the later part stays.
        p.apply(EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us: 1_500_000, end_us: 2_200_000 }],
            keep_track_ids: Some(vec![]),
        })
        .unwrap();
        let captions = p.tracks.iter().find(|t| t.is_captions()).unwrap();
        let spans: Vec<_> = captions.clips.iter().map(|c| (c.start_us, c.end_us())).collect();
        assert_eq!(spans, vec![(1_500_000, 2_300_000)]);
        // The keyframe moved with the cut to 1.8 s, 0.3 s into the kept text.
        assert_eq!(captions.clips[0].keyframes.iter().map(|k| k.t_us).collect::<Vec<_>>(), vec![300_000]);
    }

    #[test]
    fn ripple_slivers_shift_captions_and_overlay_with_main() {
        for ranges in [
            vec![TimeRange { start_us: 10_000, end_us: 1_000_000 }],
            vec![TimeRange { start_us: 0, end_us: 500_000 }, TimeRange { start_us: 510_000, end_us: 1_000_000 }],
        ] {
            let mut p = project();
            p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
            let style = TextStyle {
                font_family: None,
                font_size: 40.0,
                color: "#fff".into(),
                bold: false,
                font_weight: None,
                stroke_width: 0.0,
                stroke_color: "#000".into(),
                background: None,
                max_width: None,
                highlight: None,
                keywords: None,
                shadow: None,
                letter_case: Default::default(),
                letter_spacing: 0.0,
                line_spacing: 0.0,
                align: TextAlign::Center,
                box_radius: BOX_RADIUS,
                max_lines: None,
                even_lines: false,
            };
            p.apply(EditCmd::AddCaptions {
                segments: vec![CaptionSegment {
                    start_us: 2_000_000,
                    end_us: 3_000_000,
                    text: "aligned".into(),
                    words: Vec::new(),
                }],
                style,
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap();
            let mut overlay = p.tracks[0].clone();
            overlay.id = "overlay".into();
            overlay.clips[0].id = "overlay-clip".into();
            overlay.clips[0].start_us = 2_000_000;
            overlay.clips[0].duration_us = 1_000_000;
            p.tracks.push(overlay);
            p.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: Some(vec![]) }).unwrap();
            assert_eq!(main_layout(&p), vec![(0, 4000)]);
            let ClipContent::Media { source_in_us, .. } = p.tracks[0].clips[0].content else { panic!() };
            assert_eq!(source_in_us, 1_000_000);
            for track in &p.tracks[1..] {
                assert_eq!(track.clips[0].start_us, 1_000_000, "{}", track.id);
            }
        }
    }

    /// The word a karaoke caption marks at timeline time `t_us`.
    fn spoken_at(p: &Project, t_us: i64) -> Option<String> {
        let clip = p.tracks.iter().filter(|t| t.is_captions()).flat_map(|t| &t.clips).find(|c| c.contains(t_us))?;
        let ClipContent::Text { text, words, .. } = &clip.content else { return None };
        crate::model::spoken_word(text, words, t_us - clip.start_us).map(|r| text[r].to_string())
    }

    /// Five seconds of video with one karaoke caption over [1 s, 4 s): "Dneska vám ukážu jak", the words
    /// spoken at 1.0–1.4, 1.5–1.9, 2.4–2.9 and 3.2–3.8 s.
    fn karaoke() -> (Project, String) {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        let word = |text: &str, start_ms: i64, end_ms: i64| CaptionWord {
            text: text.into(),
            start_us: start_ms * 1000,
            end_us: end_ms * 1000,
            key: false,
            marked: None,
        };
        let style: TextStyle = serde_json::from_value(serde_json::json!({
            "fontSize": 95.0, "color": "#ffffff", "strokeWidth": 7.5, "highlight": "#ffe14d"
        }))
        .unwrap();
        let segment = CaptionSegment {
            start_us: 1_000_000,
            end_us: 4_000_000,
            text: "Dneska vám ukážu jak".into(),
            words: vec![
                word("Dneska", 1000, 1400),
                word("vám", 1500, 1900),
                word("ukážu", 2400, 2900),
                word("jak", 3200, 3800),
            ],
        };
        let out = p
            .apply(EditCmd::AddCaptions {
                segments: vec![segment],
                style,
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap();
        (p, out.select[0].clone())
    }

    fn spoken(p: &Project) -> Vec<Option<String>> {
        (0..5_000_000).step_by(50_000).map(|t| spoken_at(p, t)).collect()
    }

    /// A caption broken by hand into lines is still its words: one cut out leaves it, and the lines stay.
    #[test]
    fn a_word_cut_out_leaves_a_caption_with_a_line_break() {
        let (mut p, id) = karaoke();
        let edit = |p: &mut Project, cmd: serde_json::Value| p.apply(serde_json::from_value(cmd).unwrap()).unwrap();
        let text = |p: &Project| match &p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id).unwrap().content {
            ClipContent::Text { text, .. } => text.clone(),
            _ => unreachable!(),
        };
        let cut = |from: i64, to: i64| serde_json::json!({ "type": "rippleDeleteRanges", "ranges": [{ "startUs": from, "endUs": to }] });
        edit(&mut p, serde_json::json!({ "type": "updateClip", "clipId": id, "text": "Dneska\nvám ukážu jak " }));
        edit(&mut p, cut(0, 500_000));
        assert_eq!(text(&p), "Dneska\nvám ukážu jak ");
        edit(&mut p, cut(1_900_000, 2_400_000));
        assert_eq!(text(&p), "Dneska\nvám");
    }

    #[test]
    fn karaoke_words_stay_on_their_moments_through_split_trim_duplicate_and_cuts() {
        let (p, id) = karaoke();
        let before = spoken(&p);
        assert_eq!(before[20].as_deref(), Some("Dneska"));
        assert_eq!(before[50].as_deref(), Some("ukážu"));
        assert_eq!(before[42], None, "the gap between vám and ukážu");
        // A split keeps every word where it was, in both halves.
        let mut split = p.clone();
        split.apply(EditCmd::SplitClip { clip_id: id.clone(), at_us: 2_200_000 }).unwrap();
        assert_eq!(split.tracks[1].clips.len(), 2);
        assert_eq!(spoken(&split), before, "split");
        // Trimming the left edge keeps the words over the same moments.
        let mut trimmed = p.clone();
        let trim =
            EditCmd::TrimClip { clip_id: id.clone(), start_us: 1_450_000, duration_us: 2_550_000, source_in_us: None };
        trimmed.apply(trim).unwrap();
        let expected: Vec<_> =
            before.iter().enumerate().map(|(i, w)| if i * 50_000 < 1_450_000 { None } else { w.clone() }).collect();
        assert_eq!(spoken(&trimmed), expected, "left trim");
        // A copy says the same words at the same offsets.
        let mut copied = p.clone();
        let copy = copied.apply(EditCmd::DuplicateClip { clip_id: id }).unwrap().select[0].clone();
        let copy_start = copied.tracks[1].clips.iter().find(|c| c.id == copy).unwrap().start_us;
        for offset in (0..3_000_000).step_by(50_000) {
            assert_eq!(spoken_at(&copied, copy_start + offset), spoken_at(&p, 1_000_000 + offset), "copy at {offset}");
        }
        // Ripple cuts inside the caption and across its start: every word left on the timeline moves with the
        // picture, in whichever caption keeps it.
        for (cut_start, cut_end) in [(1_300_000, 2_000_000), (3_000_000, 3_500_000), (500_000, 1_600_000)] {
            let mut cut = p.clone();
            let ranges = vec![TimeRange { start_us: cut_start, end_us: cut_end }];
            cut.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
            let length = cut_end - cut_start;
            for (i, word) in before.iter().enumerate() {
                let t = i as i64 * 50_000;
                let at = if t < cut_start {
                    t
                } else if t >= cut_end {
                    t - length
                } else {
                    continue;
                };
                if cut.tracks[1].clips.iter().any(|c| c.contains(at)) {
                    assert_eq!(spoken_at(&cut, at), *word, "cut [{cut_start}, {cut_end}) at {t}");
                }
            }
        }
    }

    #[test]
    fn a_cut_takes_its_words_out_of_the_captions() {
        let (p, id) = karaoke();
        let cut = |p: &Project, start_ms: i64, end_ms: i64| -> Vec<(i64, i64, String)> {
            let mut cut = p.clone();
            let ranges = vec![TimeRange { start_us: start_ms * 1000, end_us: end_ms * 1000 }];
            cut.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
            let captions = cut.tracks.iter().filter(|t| t.is_captions()).flat_map(|t| &t.clips);
            captions
                .map(|c| {
                    let ClipContent::Text { text, .. } = &c.content else { panic!() };
                    (c.start_us / 1000, c.end_us() / 1000, text.clone())
                })
                .collect()
        };
        // A cut inside the caption leaves a caption on each side, each saying its own words.
        assert_eq!(cut(&p, 1300, 2000), [(1000, 1300, "Dneska".into()), (1300, 3300, "ukážu jak".into())]);
        // Across its start, the words after the cut are left; a word cut in the middle goes.
        assert_eq!(cut(&p, 500, 1950), [(500, 2550, "ukážu jak".into())]);
        // With every word cut, the caption goes too, though a moment of it is left after the cut.
        assert_eq!(cut(&p, 900, 3900), []);
        // After a split each half carries every word, but a half a cut reaches says only those heard in it;
        // the other half keeps the whole text, as the split left it.
        let mut split = p.clone();
        split.apply(EditCmd::SplitClip { clip_id: id.clone(), at_us: 2_200_000 }).unwrap();
        let halves = [(1000, 1950, "Dneska vám".into()), (2000, 3800, "Dneska vám ukážu jak".into())];
        assert_eq!(cut(&split, 1950, 2150), halves);
        // Typed text is no longer the words: it keeps its longer side whole, as before.
        let mut typed = p.clone();
        typed
            .apply(
                serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": id, "text": "Ahoj"}))
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(cut(&typed, 1300, 2000), [(1300, 3300, "Ahoj".into())]);
    }

    #[test]
    fn a_caption_corrected_word_for_word_keeps_its_highlight() {
        let (mut p, id) = karaoke();
        let before = spoken(&p);
        let retext = |text: &str| -> EditCmd {
            serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": id, "text": text})).unwrap()
        };
        // A word correction replaces one word: the corrected word lights up exactly when the old one did.
        p.apply(retext("Dneska vám ukážu kam")).unwrap();
        let corrected: Vec<_> =
            before.iter().map(|w| w.as_ref().map(|w| if w == "jak" { "kam".into() } else { w.clone() })).collect();
        assert_eq!(spoken(&p), corrected);
        // Deleting the last word and typing another passes through three words, and a keyboard may leave a space after it.
        for typed in ["Dneska vám ukážu ", "Dneska vám ukážu", "Dneska vám ukážu ", "Dneska vám ukážu, jak "]
        {
            p.apply(retext(typed)).unwrap();
        }
        assert_eq!(spoken_at(&p, 2_600_000).as_deref(), Some("ukážu,"));
        assert_eq!(spoken_at(&p, 3_500_000).as_deref(), Some("jak"));
        // So does clearing the whole text.
        for typed in ["", "D", "Dnes vám ukážu, jak"] {
            p.apply(retext(typed)).unwrap();
        }
        assert_eq!(spoken_at(&p, 1_200_000).as_deref(), Some("Dnes"));
        p.apply(retext("Dneska vám ukážu, jak")).unwrap();
        // A word more or less: the words no longer match, so nothing lights up, and nothing guesses.
        p.apply(retext("Dneska vám ukážu, jak na to")).unwrap();
        assert!(spoken(&p).iter().all(Option::is_none));
        let ClipContent::Text { words, .. } = &p.tracks[1].clips[0].content else { panic!() };
        assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["Dneska", "vám", "ukážu,", "jak"]);
        // Back to the words they were: lit again.
        p.apply(retext("Dneska vám ukážu, jak")).unwrap();
        assert_eq!(spoken_at(&p, 2_600_000).as_deref(), Some("ukážu,"));
        // A word corrected into two before captions were made stays one timed word, and fixing
        // another word keeps the caption lit.
        let timed = |text: &str, start_us: i64| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 200_000,
            key: false,
            marked: None,
        };
        let mut words = vec![timed("na pivo", 0), CaptionWord { key: true, ..timed("teď", 300_000) }];
        retext_words(&mut words, "na pivo hned");
        assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["na pivo", "hned"]);
        // A corrected key word stays key.
        assert_eq!(words.iter().map(|w| w.key).collect::<Vec<_>>(), [false, true]);
        assert_eq!(crate::model::spoken_word("na pivo hned", &words, 350_000), Some(8..12));
        // A line break parts words as a space does, and a word typed after it is one more.
        retext_words(&mut words, "na pivo\nteď");
        assert_eq!(words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["na pivo", "teď"]);
        assert_eq!(crate::model::spoken_word("na pivo\nteď", &words, 350_000), Some(8..12));
        retext_words(&mut words, "na\npivo teď");
        assert_eq!(crate::model::spoken_word("na\npivo teď", &words, 350_000), Some(8..12));
        retext_words(&mut words, "na pivo teď\nhned");
        assert_eq!(crate::model::spoken_word("na pivo teď\nhned", &words, 350_000), None);
    }

    #[test]
    fn caption_words_must_spell_the_caption_and_survive_merging() {
        let word = |text: &str, start_us: i64| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 200_000,
            key: false,
            marked: None,
        };
        let segment = |start_us: i64, text: &str, words: Vec<CaptionWord>| CaptionSegment {
            start_us,
            end_us: start_us + 500_000,
            text: text.into(),
            words,
        };
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 95.0, "color": "#ffffff", "highlight": "#ffe14d"}))
                .unwrap();
        let mut p = project();
        let wrong = segment(0, "Ahoj světe", vec![word("Ahoj", 0), word("svete", 250_000)]);
        let error = p
            .apply(EditCmd::AddCaptions {
                segments: vec![wrong],
                style: style.clone(),
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap_err();
        assert!(error.to_string().contains("Caption words must be the caption text"), "{error}");
        // Segments starting within a frame merge; the words of both stay, at their times.
        let merged = vec![
            segment(0, " Ahoj ", vec![word("Ahoj", 0)]),
            segment(10_000, "světe", vec![word("světe", 250_000)]),
            segment(1_000_000, "bez", vec![word("bez", 1_000_000)]),
            segment(1_010_000, "slov", Vec::new()),
        ];
        p.apply(EditCmd::AddCaptions {
            segments: merged,
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        })
        .unwrap();
        let captions = &p.tracks.iter().find(|t| t.is_captions()).unwrap().clips;
        let ClipContent::Text { text, words, .. } = &captions[0].content else { panic!() };
        assert_eq!(
            (text.as_str(), words.iter().map(|w| w.start_us).collect::<Vec<_>>()),
            ("Ahoj světe", vec![0, 250_000])
        );
        assert_eq!(spoken_at(&p, 300_000).as_deref(), Some("světe"));
        // A merged caption with only some of its words cannot highlight the right one, so it highlights none.
        let ClipContent::Text { text, words, .. } = &captions[1].content else { panic!() };
        assert_eq!((text.as_str(), words.len()), ("bez slov", 0));
    }

    #[test]
    fn correct_words_sets_replaces_and_removes_and_undoes_in_one_step() {
        let fix = |start_us: i64, original: &str, text: &str| WordCorrection {
            asset_id: "a".into(),
            source_start_us: start_us,
            original: original.into(),
            text: text.into(),
        };
        let mut editor = Editor::new(project());
        let before = editor.project.clone();
        editor
            .apply(
                EditCmd::CorrectWords { corrections: vec![fix(500_000, "oka", " okna "), fix(900_000, "to", "tu")] },
                None,
            )
            .unwrap();
        assert_eq!(editor.project.word_corrections, [fix(500_000, "oka", "okna"), fix(900_000, "to", "tu")]);
        // The same word again replaces its correction; its recognised text removes it.
        editor.apply(EditCmd::CorrectWords { corrections: vec![fix(500_000, "oka", "okno")] }, None).unwrap();
        editor.apply(EditCmd::CorrectWords { corrections: vec![fix(900_000, "to", "to")] }, None).unwrap();
        assert_eq!(editor.project.word_corrections, [fix(500_000, "oka", "okno")]);
        // Another word with the same start is another correction.
        editor.apply(EditCmd::CorrectWords { corrections: vec![fix(500_000, "okno", "okna")] }, None).unwrap();
        assert_eq!(editor.project.word_corrections.len(), 2);
        let unknown = WordCorrection { asset_id: "gone".into(), ..fix(0, "a", "b") };
        let kept = editor.project.clone();
        assert!(editor.apply(EditCmd::CorrectWords { corrections: vec![unknown] }, None).is_err());
        assert_eq!(editor.project, kept);
        for _ in 0..4 {
            editor.undo();
        }
        assert_eq!(editor.project, before);
    }

    /// Main-track pieces as (start ms, end ms, scale).
    fn zoom_layout(p: &Project) -> Vec<(i64, i64, f32)> {
        p.tracks[0]
            .clips
            .iter()
            .map(|c| {
                let ClipContent::Media { transform, .. } = &c.content else { panic!() };
                (c.start_us / 1000, c.end_us() / 1000, (transform.scale * 1000.0).round() / 1000.0)
            })
            .collect()
    }

    fn changes(id: &str, fields: serde_json::Value) -> EditCmd {
        let mut cmd = serde_json::json!({"type": "updateClip", "clipId": id});
        cmd.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        serde_json::from_value(cmd).unwrap()
    }

    fn zoom(ranges: &[(i64, i64, f64)]) -> EditCmd {
        EditCmd::ZoomRanges {
            ranges: ranges.iter().map(|&(start_us, end_us, scale)| ZoomRange { start_us, end_us, scale }).collect(),
        }
    }

    #[test]
    fn zoom_ranges_split_at_the_edges_and_scale_only_inside() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        let style = TextStyle {
            font_family: None,
            font_size: 64.0,
            color: "#fff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
            stroke_color: "#000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        p.apply(EditCmd::AddText { start_us: 500_000, text: "Title".into(), style }).unwrap();
        let first = p.tracks[0].clips[0].id.clone();
        let framed = Transform { x: 0.1, y: -0.05, scale: 1.1, rotation: 5.0, ..Transform::default() };
        p.apply(changes(&first, serde_json::json!({"transform": framed}))).unwrap();
        let before = p.clone();
        // The second range starts 0.2 s before the cut: too little of the first clip to zoom, so
        // the punch-in starts at the cut.
        p.apply(zoom(&[(1_000_000, 2_500_000, 1.2), (4_800_000, 6_000_000, 1.25)])).unwrap();
        assert_eq!(
            zoom_layout(&p),
            [(0, 1000, 1.1), (1000, 2500, 1.32), (2500, 5000, 1.1), (5000, 6000, 1.25), (6000, 8000, 1.0)]
        );
        let ClipContent::Media { transform, .. } = &p.tracks[0].clips[1].content else { panic!() };
        assert_eq!((transform.x, transform.y, transform.rotation), (0.1, -0.05, 5.0));
        // Nothing but the main track changed, and its pieces play the same source back to back.
        assert_eq!(p.tracks[1..], before.tracks[1..]);
        let sources: Vec<i64> = p.tracks[0]
            .clips
            .iter()
            .map(|c| match &c.content {
                ClipContent::Media { source_in_us, .. } => *source_in_us,
                ClipContent::Text { .. }
                | ClipContent::Adjustment { .. }
                | ClipContent::Shape { .. }
                | ClipContent::Graphic { .. } => panic!(),
            })
            .collect();
        assert_eq!(sources, [0, 1_000_000, 2_500_000, 0, 1_000_000]);
    }

    #[test]
    fn zoom_edges_move_to_the_clip_edge_instead_of_leaving_a_sliver() {
        let mut p = project();
        for _ in 0..2 {
            p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        }
        let (first, second) = (p.tracks[0].clips[0].id.clone(), p.tracks[0].clips[1].id.clone());
        let dissolve = Transition { kind: crate::model::TransitionKind::Dissolve, duration_us: 500_000 };
        p.apply(EditCmd::SetTransition { clip_id: second, transition: Some(dissolve) }).unwrap();
        p.apply(changes(&first, serde_json::json!({"fadeInUs": 1_000_000}))).unwrap();
        let fade = |p: &Project| match p.tracks[0].clips[0].content {
            ClipContent::Media { fade_in_us, .. } => fade_in_us,
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => panic!(),
        };
        // 0.1 s after a clip starts, and 0.2 s before it ends: both edges go to the cuts.
        let mut q = p.clone();
        q.apply(zoom(&[(5_100_000, 9_800_000, 1.2)])).unwrap();
        assert_eq!(zoom_layout(&q), [(0, 5000, 1.0), (5000, 10000, 1.2)]);
        // 1.5 s into a clip that fades in over 1 s would halve the fade, and 0.4 s before a 0.5 s
        // dissolve would shorten it: the zoom takes those pieces in.
        let mut q = p.clone();
        q.apply(zoom(&[(1_500_000, 4_600_000, 1.2)])).unwrap();
        assert_eq!(zoom_layout(&q), [(0, 5000, 1.2), (5000, 10000, 1.0)]);
        assert_eq!(fade(&q), 1_000_000);
        assert_eq!(q.tracks[0].clips[1].transition_in.unwrap().duration_us, 500_000);
        // A range that barely reaches into a clip leaves that clip alone.
        let mut q = p.clone();
        q.apply(zoom(&[(2_000_000, 5_150_000, 1.2)])).unwrap();
        assert_eq!(zoom_layout(&q), [(0, 2000, 1.0), (2000, 5000, 1.2), (5000, 10000, 1.0)]);
        assert_eq!(fade(&q), 1_000_000);
    }

    #[test]
    fn zoom_leaves_clips_with_keyframes_alone_and_names_them() {
        let mut e = Editor::new(project());
        for _ in 0..2 {
            e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, None).unwrap();
        }
        let keyed = e.project.tracks[0].clips[0].id.clone();
        let keyframes = vec![
            Keyframe { t_us: 0, transform: Transform::default(), ease: Ease::Linear },
            Keyframe {
                t_us: 4_000_000,
                transform: Transform { scale: 1.5, ..Transform::default() },
                ease: Ease::Linear,
            },
        ];
        e.apply(EditCmd::SetKeyframes { clip_id: keyed.clone(), keyframes }, None).unwrap();
        let before = e.project.clone();
        let outcome = e.apply(zoom(&[(1_000_000, 2_000_000, 1.2), (6_000_000, 8_000_000, 1.2)]), None).unwrap();
        assert_eq!(outcome.skipped, std::slice::from_ref(&keyed));
        assert_eq!(e.project.tracks[0].clips[0], before.tracks[0].clips[0]);
        assert_eq!(zoom_layout(&e.project), [(0, 5000, 1.0), (5000, 6000, 1.0), (6000, 8000, 1.2), (8000, 10000, 1.0)]);
        assert_eq!(serde_json::to_value(&outcome).unwrap()["skipped"], serde_json::json!([keyed]));
        // Two ranges, three new pieces: one undo step takes all of it back.
        assert!(e.undo());
        assert_eq!(e.project, before);
    }

    #[test]
    fn zoom_rejects_overlapping_or_unusable_ranges_and_changes_nothing() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, None).unwrap();
        let before = e.project.clone();
        for bad in [
            zoom(&[]),
            zoom(&[(1_000_000, 3_000_000, 1.2), (2_000_000, 4_000_000, 1.2)]),
            zoom(&[(2_000_000, 1_000_000, 1.2)]),
            zoom(&[(-1, 1_000_000, 1.2)]),
            zoom(&[(1_000_000, 2_000_000, f64::NAN)]),
            zoom(&[(1_000_000, 2_000_000, 0.0)]),
            zoom(&[(1_000_000, 2_000_000, 9.0)]),
        ] {
            assert!(e.apply(bad.clone(), None).is_err(), "{bad:?}");
            assert_eq!(e.project, before);
        }
        assert!(!e.can_redo() && e.can_undo());
    }

    fn motion(clip_id: Option<&str>, range: Option<(i64, i64)>, kind: MotionKind, strength: f64) -> EditCmd {
        let range = range.map(|(start_us, end_us)| TimeRange { start_us, end_us });
        EditCmd::ApplyMotion { clip_id: clip_id.map(Into::into), range, kind, strength }
    }

    /// (time, zoom against the clip's own scale, x, y) of each keyframe of main-track clip `i`.
    fn motion_keys(p: &Project, i: usize) -> Vec<(i64, f32, f32, f32)> {
        let clip = &p.tracks[0].clips[i];
        assert!(clip.keyframes.iter().all(|k| k.ease == Ease::Smooth));
        let ClipContent::Media { transform: base, .. } = &clip.content else { panic!() };
        clip.keyframes.iter().map(|k| (k.t_us, k.transform.scale / base.scale, k.transform.x, k.transform.y)).collect()
    }

    fn assert_keys(found: Vec<(i64, f32, f32, f32)>, expected: [(i64, f32, f32, f32); 2]) {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        assert!(
            found.len() == 2
                && found
                    .iter()
                    .zip(&expected)
                    .all(|(f, e)| f.0 == e.0 && close(f.1, e.1) && close(f.2, e.2) && close(f.3, e.3)),
            "{found:?} != {expected:?}"
        );
    }

    #[test]
    fn motion_zooms_about_the_safe_area_centre_on_a_smooth_curve_and_skips_keyed_clips() {
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let (first, second) = (p.tracks[0].clips[0].id.clone(), p.tracks[0].clips[1].id.clone());
        let framed = Transform { x: 0.1, y: -0.05, scale: 1.2, rotation: 5.0, opacity: 0.9, ..Transform::default() };
        p.apply(changes(&first, serde_json::json!({"transform": framed}))).unwrap();

        p.apply(motion(Some(&first), None, MotionKind::PushIn, 0.1)).unwrap();
        let keys = &p.tracks[0].clips[0].keyframes;
        assert_eq!(keys.iter().map(|k| k.t_us).collect::<Vec<_>>(), [0, 5_000_000]);
        assert_eq!(keys[0].transform, framed);
        let end = keys[1].transform;
        assert!((end.scale - 1.32).abs() < 1e-6 && end.rotation == 5.0 && end.opacity == 0.9);
        // The middle of the 1080×1920 safe area (60–900 px across, 250–1420 px down) stays where
        // it is: the same point of the picture lies there before and after the zoom.
        let (fx, fy) = (480.0 / 1080.0 - 0.5, 835.0 / 1920.0 - 0.5);
        let under = |t: Transform| ((fx - t.x) / t.scale, (fy - t.y) / t.scale);
        let (before, after) = (under(framed), under(end));
        assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6, "{before:?} {after:?}");

        // A clip with keyframes keeps them and is named.
        let keyed = p.tracks[0].clips[0].keyframes.clone();
        let out = p.apply(motion(Some(&first), None, MotionKind::KenBurns, 0.15)).unwrap();
        assert_eq!((out.skipped, &p.tracks[0].clips[0].keyframes), (vec![first.clone()], &keyed));

        // Pull out over part of a clip: zoomed in at the start of the range, the clip's own framing at its end.
        p.apply(motion(Some(&second), Some((6_000_000, 7_000_000)), MotionKind::PullOut, 0.15)).unwrap();
        assert_keys(motion_keys(&p, 1), [(1_000_000, 1.15, fx * -0.15, fy * -0.15), (2_000_000, 1.0, 0.0, 0.0)]);

        // Without a clip, every main-track clip under the range moves as one motion: both get
        // keyframes at the ends of the range, so halfway through it, at the cut, the first clip
        // ends half zoomed in and the second starts there. Ken Burns zooms about the right edge
        // of the safe area.
        let mut p = project();
        p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap();
        let out = p.apply(motion(None, Some((4_000_000, 6_000_000)), MotionKind::KenBurns, 0.1)).unwrap();
        assert!(out.skipped.is_empty());
        let right = 900.0 / 1080.0 - 0.5;
        let zoomed = (1.1, right * -0.1, fy * -0.1);
        assert_keys(motion_keys(&p, 0), [(4_000_000, 1.0, 0.0, 0.0), (6_000_000, zoomed.0, zoomed.1, zoomed.2)]);
        assert_keys(motion_keys(&p, 1), [(-1_000_000, 1.0, 0.0, 0.0), (1_000_000, zoomed.0, zoomed.1, zoomed.2)]);
        let (last, first) = (&p.tracks[0].clips[0], &p.tracks[0].clips[1]);
        let at = |clip: &Clip, t: i64| crate::effects::transform_at(clip, t).0;
        let (ending, starting) = (at(last, last.end_us() - 1), at(first, first.start_us));
        assert!((ending.scale - 1.05).abs() < 1e-4 && (starting.scale - 1.05).abs() < 1e-4, "{ending:?} {starting:?}");
        assert!((at(last, 4_500_000).scale - 1.015625).abs() < 1e-6, "one smooth curve over the whole range");
        // Once the clip before is gone, the second clip's range starts before 0 and still rewrites.
        let id = first.id.clone();
        p.apply(EditCmd::DeleteClips { clip_ids: vec![last.id.clone()] }).unwrap();
        p.apply(EditCmd::SetKeyframes { clip_id: id.clone(), keyframes: vec![] }).unwrap();
        p.apply(motion(Some(&id), Some((-1_000_000, 1_000_000)), MotionKind::PushIn, 0.06)).unwrap();
        assert_eq!(p.tracks[0].clips[0].keyframes.iter().map(|k| k.t_us).collect::<Vec<_>>(), [-1_000_000, 1_000_000]);

        // Other canvases have no safe area: the canvas centre, and its right edge for Ken Burns.
        p.apply(EditCmd::SetCanvas { width: 1920, height: 1080, background: None, background_blur: None, fps: None })
            .unwrap();
        p.apply(EditCmd::SetKeyframes { clip_id: id.clone(), keyframes: vec![] }).unwrap();
        p.apply(motion(Some(&id), None, MotionKind::KenBurns, 0.1)).unwrap();
        assert_keys(motion_keys(&p, 0), [(0, 1.0, 0.0, 0.0), (3_000_000, 1.1, -0.05, 0.0)]);
    }

    #[test]
    fn motion_refuses_text_sound_and_bad_ranges_and_changes_nothing() {
        let mut e = Editor::new(project());
        e.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }, None).unwrap();
        e.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }, None).unwrap();
        let style: TextStyle = serde_json::from_value(serde_json::json!({"fontSize":64.0,"color":"#ffffff"})).unwrap();
        e.apply(EditCmd::AddText { start_us: 0, text: "Title".into(), style }, None).unwrap();
        let id =
            |e: &Editor, kind: TrackKind| e.project.tracks.iter().find(|t| t.kind == kind).unwrap().clips[0].id.clone();
        let (video, sound, text) = (id(&e, TrackKind::Video), id(&e, TrackKind::Audio), id(&e, TrackKind::Text));
        let before = e.project.clone();
        for bad in [
            motion(Some(&text), None, MotionKind::PushIn, 0.1),
            motion(Some(&sound), None, MotionKind::PushIn, 0.1),
            motion(Some("missing"), None, MotionKind::PushIn, 0.1),
            motion(Some(&video), Some((6_000_000, 7_000_000)), MotionKind::PushIn, 0.1),
            motion(Some(&video), Some((2_000_000, 1_000_000)), MotionKind::PushIn, 0.1),
            motion(None, None, MotionKind::PushIn, 0.1),
            motion(None, Some((6_000_000, 7_000_000)), MotionKind::PushIn, 0.1),
            motion(Some(&video), None, MotionKind::PushIn, 0.0),
            motion(Some(&video), None, MotionKind::PushIn, 10.0),
            motion(Some(&video), None, MotionKind::PushIn, f64::NAN),
        ] {
            assert!(e.apply(bad.clone(), None).is_err(), "{bad:?}");
            assert_eq!(e.project, before);
        }
    }

    /// Split halves play on from each other, so zooming changes no sample of the mix, fades,
    /// volume and the dissolve into the next clip included.
    #[test]
    fn zoom_keeps_the_sound_sample_for_sample() {
        use crate::audio::{Mixer, pcm_path};
        use crate::model::CHANNELS;
        let cache = std::env::temp_dir().join(format!("nuzky-zoom-sound-{}", new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let mut p = project();
        for id in ["a", "b"] {
            let asset = p.asset(id).unwrap().clone();
            let frames = (asset.duration_us * 48 / 1000) as usize;
            // A chirp, so any shift or step between pieces shows.
            let samples: Vec<f32> = (0..frames)
                .flat_map(|i| {
                    let t = i as f32 / 48_000.0;
                    [0.4 * (t * (300.0 + 200.0 * t) * std::f32::consts::TAU).sin(); CHANNELS]
                })
                .collect();
            std::fs::write(pcm_path(&cache, &asset), bytemuck::cast_slice(&samples)).unwrap();
            p.apply(EditCmd::AddClip { asset_id: id.into(), start_us: None, track_id: None }).unwrap();
        }
        let (first, second) = (p.tracks[0].clips[0].id.clone(), p.tracks[0].clips[1].id.clone());
        p.apply(changes(&first, serde_json::json!({"volume": 0.8, "fadeInUs": 300_000, "fadeOutUs": 200_000})))
            .unwrap();
        let dissolve = Transition { kind: crate::model::TransitionKind::Dissolve, duration_us: 400_000 };
        p.apply(EditCmd::SetTransition { clip_id: second, transition: Some(dissolve) }).unwrap();
        let mix = |p: &Project| {
            let mut out = vec![0.0; 8 * 48_000 * CHANNELS];
            Mixer::new(cache.clone()).mix(p, 0, &mut out);
            out
        };
        let before = mix(&p);
        p.apply(zoom(&[(1_234_567, 2_345_678, 1.2), (4_100_000, 5_900_000, 1.3), (6_500_000, 7_000_000, 1.15)]))
            .unwrap();
        assert_eq!(p.tracks[0].clips.len(), 8, "{:?}", zoom_layout(&p));
        let after = mix(&p);
        std::fs::remove_dir_all(&cache).unwrap();
        let difference = before.iter().zip(&after).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(before.iter().any(|s| s.abs() > 0.1), "the mix is silent");
        assert!(difference < 1e-6, "zooming changed the sound by {difference}");
    }

    fn copied(p: &Project, id: &str) -> CopiedClip {
        let (ti, ci) = p.find_clip(id).unwrap();
        let t = &p.tracks[ti];
        CopiedClip {
            clip: t.clips[ci].clone(),
            track_id: t.id.clone(),
            track_kind: t.kind,
            keep_in_place: t.keep_in_place,
        }
    }

    #[test]
    fn paste_keeps_offsets_and_tracks_and_puts_main_clips_in_at_the_nearest_cut() {
        let mut p = project();
        let a = p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap().select[0]
            .clone();
        let b = p.apply(EditCmd::AddClip { asset_id: "b".into(), start_us: None, track_id: None }).unwrap().select[0]
            .clone();
        let dissolve = Transition { kind: crate::model::TransitionKind::Dissolve, duration_us: 500_000 };
        p.apply(EditCmd::SetTransition { clip_id: b.clone(), transition: Some(dissolve) }).unwrap();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let title =
            p.apply(EditCmd::AddText { start_us: 1_000_000, text: "Hook".into(), style }).unwrap().select[0].clone();
        let text_track = p.tracks[1].id.clone();

        // The take and its title, pasted at 6.4 s: the take goes in at the cut at 5 s and the title keeps its 1 s from it.
        let clips = vec![copied(&p, &a), copied(&p, &title)];
        let out = p.apply(EditCmd::PasteClips { clips: clips.clone(), at_us: 6_400_000 }).unwrap();
        assert_eq!(main_layout(&p), vec![(0, 5000), (5000, 5000), (10000, 3000)]);
        assert_eq!(p.tracks[0].clips[2].id, b);
        assert!(p.tracks[0].clips[1].transition_in.is_none());
        assert_eq!(p.tracks[1].id, text_track);
        assert_eq!(p.tracks[1].clips.iter().map(|c| c.start_us).collect::<Vec<_>>(), [1_000_000, 6_000_000]);
        assert_eq!(out.select, [p.tracks[0].clips[1].id.clone(), p.tracks[1].clips[1].id.clone()]);

        // Pasted there again, the title's track is taken: it goes on a new text track right above.
        p.apply(EditCmd::PasteClips { clips: clips[1..].to_vec(), at_us: 6_000_000 }).unwrap();
        assert_eq!((p.tracks[2].kind, p.tracks[2].clips[0].start_us), (TrackKind::Text, 6_000_000));

        // Clips that were next to each other keep the transition between them; the block's first one has none.
        let ab = vec![copied(&p, &a), copied(&p, &p.tracks[0].clips[1].id.clone())];
        p.apply(EditCmd::PasteClips { clips: ab, at_us: i64::MAX / 4 }).unwrap();
        let last = &p.tracks[0].clips[3..];
        assert!(last[0].transition_in.is_none() && last[1].transition_in.is_none());
        let ab = vec![copied(&p, &p.tracks[0].clips[1].id.clone()), copied(&p, &b)];
        p.apply(EditCmd::PasteClips { clips: ab, at_us: 0 }).unwrap();
        assert_eq!(main_layout(&p)[..2], [(0, 5000), (5000, 3000)]);
        assert_eq!(p.tracks[0].clips[1].transition_in, Some(dissolve));

        // A cut emptied the title's track, so the paste makes a new one; a removed file pastes nothing.
        let only = copied(&p, &p.tracks[2].clips[0].id.clone());
        p.apply(EditCmd::DeleteClips { clip_ids: vec![only.clip.id.clone()] }).unwrap();
        let tracks = p.tracks.len();
        p.apply(EditCmd::PasteClips { clips: vec![only], at_us: 9_000_000 }).unwrap();
        assert_eq!(p.tracks.len(), tracks + 1);
        let before = p.clone();
        p.apply(EditCmd::RemoveAsset { asset_id: "b".into() }).unwrap();
        let gone = before.tracks[0].clips.iter().find(|c| c.id == b).unwrap().id.clone();
        assert!(p.apply(EditCmd::PasteClips { clips: vec![copied(&before, &gone)], at_us: 0 }).is_err());
    }

    #[test]
    fn a_pasted_title_stays_on_its_take_when_the_pasted_takes_close_a_gap() {
        let mut p = project();
        let takes: Vec<String> = ["a", "b", "a"]
            .into_iter()
            .map(|a| {
                p.apply(EditCmd::AddClip { asset_id: a.into(), start_us: None, track_id: None }).unwrap().select[0]
                    .clone()
            })
            .collect();
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        // 1 s into the third take, which starts at 8 s.
        let title =
            p.apply(EditCmd::AddText { start_us: 9_000_000, text: "Hook".into(), style }).unwrap().select[0].clone();
        let clips = vec![copied(&p, &takes[0]), copied(&p, &takes[2]), copied(&p, &title)];
        p.apply(EditCmd::PasteClips { clips, at_us: i64::MAX / 4 }).unwrap();
        // The takes go in at 13 s and 18 s, back to back; the title keeps its second into the second one.
        assert_eq!(main_layout(&p)[3..], [(13000, 5000), (18000, 5000)]);
        assert_eq!(p.tracks[1].clips.iter().map(|c| c.start_us).collect::<Vec<_>>(), [9_000_000, 19_000_000]);

        // A title from 4.5 s, over the first take, lands 0.5 s before the end of its pasted copy and over the third
        // take's title there, so it goes on a track of its own; one from before the third take, pasted at the
        // start, starts at 0 while that take's own title keeps its second.
        let style: TextStyle =
            serde_json::from_value(serde_json::json!({"fontSize": 60.0, "color": "#ffffff"})).unwrap();
        let early =
            p.apply(EditCmd::AddText { start_us: 4_500_000, text: "Early".into(), style }).unwrap().select[0].clone();
        let clips = vec![copied(&p, &takes[0]), copied(&p, &takes[2]), copied(&p, &early), copied(&p, &title)];
        let out = p.apply(EditCmd::PasteClips { clips, at_us: i64::MAX / 4 }).unwrap();
        let start =
            |p: &Project, id: &str| p.find_clip(id).map(|(ti, ci)| (ti, p.tracks[ti].clips[ci].start_us)).unwrap();
        let ((early_track, early_at), (title_track, title_at)) = (start(&p, &out.select[2]), start(&p, &out.select[3]));
        assert_eq!((early_at, title_at), (27_500_000, 29_000_000));
        assert_ne!(early_track, title_track);
        let clips = vec![copied(&p, &takes[2]), copied(&p, &early), copied(&p, &title)];
        let out = p.apply(EditCmd::PasteClips { clips, at_us: 0 }).unwrap();
        assert_eq!((start(&p, &out.select[1]).1, start(&p, &out.select[2]).1), (0, 1_000_000));
    }

    #[test]
    fn paste_attributes_carries_the_look_of_its_kind_and_moves_each_clip_from_its_own_framing() {
        let mut p = project();
        p.assets.push(asset("still", AssetKind::Image, 0));
        let source = p.apply(EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None }).unwrap().select
            [0]
        .clone();
        let target = p
            .apply(EditCmd::AddPictureInPicture { asset_id: "still".into(), start_us: 0, duration_us: Some(3_000_000) })
            .unwrap()
            .select[0]
            .clone();
        let crop = crate::model::Crop { left: 0.1, ..crate::model::Crop::default() };
        let adjust = Adjust { contrast: 0.4, ..Adjust::default() };
        let round = Shape { radius: 0.3, ..Shape::default() };
        let circle = crate::model::Mask { x: 0.2, feather: 0.1, ..Default::default() };
        let look = serde_json::json!({
            "transform": Transform { crop: Some(crop), mask: Some(circle), ..Transform::default() },
            "adjust": adjust,
            "shape": round,
            "background": Background::Blur { strength: 0.5 },
        });
        p.apply(changes(&source, look)).unwrap();
        let motion = |id: &str| EditCmd::ApplyMotion {
            clip_id: Some(id.into()),
            range: None,
            kind: MotionKind::PushIn,
            strength: 0.1,
        };
        p.apply(motion(&source)).unwrap();
        let fade = Animation { kind: crate::model::AnimationKind::Fade, duration_us: 4_000_000 };
        p.apply(EditCmd::SetAnimation { clip_id: source.clone(), slot: AnimationSlot::In, animation: Some(fade) })
            .unwrap();
        let framing = |p: &Project| match &p.tracks[1].clips[0].content {
            ClipContent::Media { transform, .. } => *transform,
            ClipContent::Text { .. }
            | ClipContent::Adjustment { .. }
            | ClipContent::Shape { .. }
            | ClipContent::Graphic { .. } => unreachable!(),
        };
        let own = framing(&p);

        let out =
            p.apply(EditCmd::PasteAttributes { source: copied(&p, &source), clip_ids: vec![target.clone()] }).unwrap();
        assert!(out.skipped.is_empty());
        let clip = &p.tracks[1].clips[0];
        let ClipContent::Media { adjust: a, background, shape, transform, .. } = &clip.content else { panic!() };
        assert_eq!((*a, background, shape), (adjust, &Background::Blur { strength: 0.5 }, &Some(round)));
        // The window keeps its place and size, takes the crop and mask, and zooms in over its own 3 s as the motion
        // would, the mask in every keyframe.
        assert_eq!(*transform, Transform { crop: Some(crop), mask: Some(circle), ..own });
        assert!(clip.keyframes.iter().all(|k| k.transform.mask == Some(circle)), "{:?}", clip.keyframes);
        let mut expected = p.clone();
        expected.tracks[1].clips[0].keyframes.clear();
        expected.apply(motion(&target)).unwrap();
        for (k, e) in clip.keyframes.iter().zip(&expected.tracks[1].clips[0].keyframes) {
            assert_eq!((k.t_us, k.ease), (e.t_us, e.ease));
            for (x, y) in
                [(k.transform.x, e.transform.x), (k.transform.y, e.transform.y), (k.transform.scale, e.transform.scale)]
            {
                assert!((x - y).abs() < 1e-5, "{k:?} is not {e:?}");
            }
        }
        assert_eq!(clip.keyframes.len(), 2);
        assert_eq!(clip.anim_in, Some(Animation { duration_us: 3_000_000, ..fade }));

        // Text takes the style and keeps its words; sound clips are another kind and stay as they were.
        let style = |size: f32| {
            serde_json::from_value::<TextStyle>(serde_json::json!({"fontSize": size, "color": "#ffcc00"})).unwrap()
        };
        let big = p.apply(EditCmd::AddText { start_us: 0, text: "Big".into(), style: style(120.0) }).unwrap().select[0]
            .clone();
        let small =
            p.apply(EditCmd::AddText { start_us: 5_000_000, text: "small".into(), style: style(40.0) }).unwrap().select
                [0]
            .clone();
        let music =
            p.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap().select[0]
                .clone();
        let out = p
            .apply(EditCmd::PasteAttributes { source: copied(&p, &big), clip_ids: vec![small.clone(), music.clone()] })
            .unwrap();
        assert_eq!(out.skipped, std::slice::from_ref(&music));
        let (ti, ci) = p.find_clip(&small).unwrap();
        let ClipContent::Text { text, style: s, .. } = &p.tracks[ti].clips[ci].content else { panic!() };
        assert_eq!((text.as_str(), s), ("small", &style(120.0)));
        assert!(p.apply(EditCmd::PasteAttributes { source: copied(&p, &big), clip_ids: vec![music] }).is_err());
    }
}
