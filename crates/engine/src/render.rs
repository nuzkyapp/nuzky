//! Turns a project and a time into a composited frame. Preview and export both use this.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use crate::color::{self, Lut3d};
use crate::effects::{
    Pose, extremes, framing_at, loop_headroom, looped_at, max_animation_scale, pose_at, source_time, transform_at,
    transition_at, transition_window,
};
use crate::enhance::{Copies, Copy as Enhanced};
use crate::eyes::{Eyes, Found};
use crate::gpu::{
    ClipColor, Draw, EffectPass, Fill, Gpu, GpuFault, Image, Layer, LookPass, Mask, Matte, Reveal, Texels, Vector,
};
use crate::graphics::fields::{Head, Shot};
use crate::key::Key;
use crate::matte::Mattes;
use crate::media::{RgbaFrame, Transfer, VideoDecoder, decode_size, file_key, orient};
use crate::model::{
    Adjust, Asset, AssetKind, Background, Clip, ClipContent, Crop, Cutout, Effect, EffectValue, Lut, MAX_BORDER_WIDTH,
    MAX_CLIP_EFFECTS, Project, REFERENCE_SIDE, Track, TrackKind, Transform, TransitionKind, flipped_orientation,
    key_words, parse_color, spoken_word,
};
use crate::object::{Objects, Shown};
use crate::planes::Layout;
use crate::plugin_effects::{self, Loaded, Lookup};
use crate::retime::NEAR_US;
use crate::stabilize::{Cameras, Found as Camera};
use crate::text::{TextRenderer, TextStats, letter_ages, word_fade_ages};
use crate::worker::{Missed, Patience, STALL, VideoWorker};

const BACKGROUND_SIZE: f32 = 96.0;
/// Long side of the footage in the texture of colour fields, and what stands for a blur radius beside those of a
/// background in the cache of blurred copies.
const GROUND_SIZE: f32 = 240.0;
const GROUND: usize = usize::MAX;
/// Samples per block side when shrinking a frame for the background blur.
const BLOCK_SAMPLES: usize = 4;
const BACKGROUND_BLUR_PASSES: usize = 3;
pub(crate) const BACKGROUND_MAX_RADIUS: f32 = 9.0;
const BACKGROUND_BRIGHTNESS: f32 = 0.85;
/// Long side of the blurred copy behind a person, and its strongest blur radius there.
const BEHIND_SIZE: f32 = 256.0;
const BEHIND_MAX_RADIUS: f32 = 12.0;
/// Samples per block side for it: on a plate this large the blur hides that most pixels are skipped.
const BEHIND_SAMPLES: usize = 2;
/// A background image is decoded once, at most this many pixels on its longer side.
const PICTURE_MAX_SIDE: u32 = 2048;
/// The largest transparent picture converted at its full size to be shrunk by alpha, a 4096 px square logo; a larger
/// one is scaled like an opaque one, which bounds the memory it takes.
const ALPHA_SHRINK_MAX_PIXELS: u64 = 4096 * 4096;
pub(crate) const MAX_TEXT_SCALE: f32 = 8.0;
const PREFETCH_US: i64 = 1_000_000;
const IDLE_WORKER: Duration = Duration::from_secs(5);
/// Blur of a layer's shadow, as a share of the canvas's shorter side.
const SHADOW_BLUR: f32 = 0.025;
/// Blur of a cross zoom or a whip at the cut, as a share of the picture's longer side.
const TRANSITION_BLUR: f32 = 0.012;
/// The strongest blur of a blur transition in a Full HD export, in texels of the picture as that export reads it.
const DISSOLVE_BLUR: f32 = 12.0;
pub(crate) const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

pub(crate) type Quad = [[f32; 2]; 4];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wait {
    /// Use whatever frames are ready (playback).
    Ready,
    /// Wait for the exact frame of every layer as long as its decoder works on it (export, stills).
    Exact,
    /// As `Exact`, but fail with `FramePending` after this long, so the caller can do other work and ask again
    /// (the paused preview).
    Within(Duration),
}

/// A frame drawn with `Wait::Within` whose video is still decoding; asked again, it comes as soon as it is decoded.
#[derive(Debug)]
pub struct FramePending;

impl std::fmt::Display for FramePending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the picture is still decoding")
    }
}

impl std::error::Error for FramePending {}

/// A video's decoder gave nothing for `worker::STALL`, with what the person can do about it.
#[derive(Debug)]
pub struct DecodeStalled(pub String);

impl std::fmt::Display for DecodeStalled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DecodeStalled {}

/// A clip drawn without its masks, key and cut out object, while the user marks something in its whole picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Whole {
    pub clip_id: String,
    /// A stabilized clip stays steady, as while a mask is drawn; else it shows as recorded.
    pub steady: bool,
    /// While its crop is chosen, the clip shows alone and uncropped, turned by this many quarter turns clockwise.
    pub turns: Option<u8>,
}

impl Whole {
    /// The project to draw in place of `project` while the clip's crop is chosen: the clip alone, its whole picture
    /// filling a canvas of the picture's own shape, wherever its transform, keyframes and animations put it.
    pub fn stage(&self, project: &Project) -> Option<Project> {
        let turns = self.turns? % 4;
        let (track, clip) =
            project.tracks.iter().find_map(|t| Some((t, t.clips.iter().find(|c| c.id == self.clip_id)?)))?;
        let asset = project.clip_asset(clip).filter(|a| a.width > 0 && a.height > 0)?;
        let mut clip = clip.clone();
        (clip.anim_in, clip.anim_out, clip.anim_loop, clip.transition_in) = (None, None, None, None);
        clip.keyframes.clear();
        let mut stage = project.clone();
        let (w, h) = (asset.width, asset.height);
        (stage.canvas.width, stage.canvas.height) = if turns % 2 == 1 { (h, w) } else { (w, h) };
        stage.canvas.background = "#000000".into();
        stage.canvas.background_blur = 0.0;
        let ClipContent::Media { transform, shape, .. } = &mut clip.content else { return None };
        // A layer of scale 1 fits the canvas before it is turned.
        let scale = if turns % 2 == 1 { w.max(h) as f32 / w.min(h) as f32 } else { 1.0 };
        *transform = Transform { scale, rotation: 90.0 * f32::from(turns), ..Transform::default() };
        *shape = None;
        stage.tracks = vec![Track { hidden: false, clips: vec![clip], ..track.clone() }];
        Some(stage)
    }
}

/// A frame of an export the GPU is drawing.
pub(crate) struct Started {
    draws: Vec<Draw>,
    background: [f32; 4],
    size: (u32, u32),
    effects: Vec<(u64, String, String)>,
    /// `None` when the GPU failed on it at once.
    submitted: Option<crate::gpu::Submitted>,
}

pub struct Renderer {
    pub(crate) gpu: Gpu,
    pub(crate) text: TextRenderer,
    /// Keyed by clip and source path, so a clip relinked to other media gets a fresh decoder.
    workers: HashMap<(String, String), VideoWorker>,
    /// Clips shown now or prefetched for the next second, whose decoders other clips must not take.
    needed: HashSet<String>,
    blurred: HashMap<(usize, usize), (Image, Image)>,
    pub(crate) solids: [Image; 3],
    /// The cache to find preview proxies in; `None` decodes the originals, as export must.
    proxies: Option<PathBuf>,
    /// It draws a whole export, whose files are read through, and not single frames.
    exports: bool,
    /// The ids of clips whose pictures only the graphics chip looks at, which come as the hardware decoded them
    /// (`crate::coded`).
    coded: HashSet<String>,
    /// The person mattes of clips with a background (`crate::matte`), and what to draw while one is not made.
    mattes: Option<(Mattes, Pending)>,
    /// The outlines of objects cut out of clips (`crate::object`), read beside the mattes.
    objects: Option<Objects>,
    /// The person drawn now stands in a 3D scene and brings what they hold.
    holding: bool,
    /// Draws the person of a clip whose object is taken out, without that object, in front of a graphic.
    in_front: bool,
    /// The step of `THREE_PLAYING` this GPU keeps up with, and whether this frame has such a scene.
    three_level: usize,
    three_live: bool,
    /// Scenes this GPU cannot play even at their simplest: they rest while playing and are whole in a still or an export.
    three_rest: HashSet<u64>,
    /// Each frame's copy blurred behind its person, by frame, matte, radius and light, kept while the frame is drawn.
    behind: HashMap<RoomKey, (Image, Image, Image)>,
    /// The measured eyes of clips with eye contact (`crate::eyes`), read beside the mattes.
    eyes: Option<Eyes>,
    /// Each frame with its eyes moved, by the frame as decoded, which the entry keeps, and by how far they moved, which
    /// a trim elsewhere in the take can change, while the frame is drawn.
    eye_fixed: HashMap<(usize, [u32; 2]), [RgbaFrame; 2]>,
    /// The steady cameras of stabilized clips (`crate::stabilize`), read beside the mattes.
    cameras: Option<Cameras>,
    /// The enhanced copies clips show (`crate::enhance`), read beside the mattes.
    copies: Option<Copies>,
    /// Background images, upright, by the file as it is now (`media::file_key`), so an image saved again is read again.
    pictures: HashMap<String, Image>,
    pub late_layers: u64,
    /// The user's plugins, whose effects clips may name; `None` draws every clip without its effects.
    plugins: Option<PathBuf>,
    /// The LUT library clips' LUTs come from (`color::luts_dir`), and each LUT read from it with its file's size and
    /// time then; `None` for a file missing or broken.
    luts: Option<PathBuf>,
    lut_files: HashMap<String, (Option<LutStamp>, Option<Arc<Lut3d>>)>,
    gpu_timeout: Duration,
    frame_limit: Duration,
    /// How long the GPU took to draw the last frame, its textures brought to it and the picture back included.
    drawing: Duration,
    again_limit: Duration,
    waits: bool,
    /// The device still holds a frame that was stopped. A new one takes seconds to make, which a cancelled export
    /// should not wait for, so the next frame makes it.
    stale_gpu: bool,
    /// The effects drawn in this frame: key, name and file.
    frame_effects: Vec<(u64, String, String)>,
    /// Names of the effects the last frame was drawn without, and of all since the renderer started.
    skipped: Vec<String>,
    skipped_ever: Vec<String>,
    /// The share of the frame's width, from the left, drawn without the clips' adjustments; `None` for none.
    compare: Option<f32>,
    /// The clip drawn whole while the user marks something in its picture.
    unkeyed: Option<Whole>,
    /// The preview plays the timeline backwards, so each clip reads its file the other way.
    reverse: bool,
    simpler: Option<Simpler>,
    effect_work: EffectWork,
}

/// How many effects a frame draws, and the texels they draw when it is whole for each pixel their clips take, summed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectWork {
    pub passes: f32,
    pub texels: f32,
}

/// How the preview draws a frame it has no time to draw whole, which an export never does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Simpler {
    /// The texels a clip's effects draw for each output pixel it shows at, instead of as many as in an export.
    pub effects: f32,
    /// How wide the frame is drawn when whole. Video is still read for that size, as another would start its decoder
    /// over.
    pub whole_width: u32,
}

type LutStamp = (u64, Option<std::time::SystemTime>);

/// How a playing 3D scene is drawn, simplest first: the pictures averaged into one, the share of the view's sides it is
/// drawn at and the side of its shadow maps. A paused frame drawn whole and an export always take `THREE_STILL`.
const THREE_PLAYING: [(u32, f32, u32); 5] =
    [(2, 0.5, 1024), (2, 0.75, 1024), (2, 1.0, 1024), (4, 1.0, 1024), (8, 1.0, 2048)];
const THREE_STILL: (u32, f32, u32) = (32, 1.0, 2048);
/// What stands for a file among a frame's effects when it is a 3D scene.
const THREE: &str = "three";
/// A 3D frame that takes longer while playing is drawn more simply next time, and one well under it in more detail.
const THREE_SLOW: Duration = Duration::from_millis(24);
const THREE_QUICK: Duration = Duration::from_millis(9);
/// How long a frame without effects may take on the GPU before the device counts as stuck.
const FRAME_LIMIT: Duration = Duration::from_secs(60);
/// How long an export waits for a frame that took longer than that, drawn again on a new device. Without a graphics
/// card a 3D scene takes minutes at full size.
const EXPORT_LIMIT: Duration = Duration::from_secs(600);
/// The least the first frame on a new device may take, which builds its shaders and uploads every texture, maybe while
/// the device before it is still busy: up to 3 s on Windows without a graphics card, however small the frame.
const FIRST_LIMIT: Duration = Duration::from_secs(10);
/// The longest side of the grid a clip's effects draw on.
const MAX_EFFECT_SIDE: u32 = 4096;

/// What a renderer draws for a clip with a background whose person matte is not made yet.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pending {
    /// Fails with `MATTE_MISSING`, as export, a saved frame and anything an agent inspects must; a media file
    /// that is not there or does not decode fails too.
    Fail,
    /// The clip as recorded, as the preview shows it until the matte is made; a media file that is not there or
    /// does not decode draws nothing, as in playback, so the rest of the frame still shows.
    Original,
}

struct Placement {
    /// Its transform's crop is what shows, the pose's `window` included.
    pose: Pose,
    size: (f32, f32),
    text: Option<Image>,
}

#[derive(Clone, Copy)]
struct TransitionRole {
    kind: TransitionKind,
    progress: f32,
    incoming: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct VisibleClip<'a> {
    pub(crate) clip: &'a Clip,
    transition: Option<TransitionRole>,
}

/// The moment whose clips a picture at `t_us` shows: the edge of a clip up to `NEAR_US` later, so rounded times never
/// show a clip for one picture past its cut. The end of the timeline is no such edge: the last clip shows until then.
pub(crate) fn settled(project: &Project, t_us: i64) -> i64 {
    let end = project.duration_us();
    let edges = project.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| [c.start_us, c.end_us()]);
    edges.filter(|&at| t_us < at && at <= t_us + NEAR_US && at < end).max().unwrap_or(t_us)
}

pub(crate) fn visible_clips(track: &Track, t_us: i64) -> impl Iterator<Item = VisibleClip<'_>> {
    let clips = if track.hidden || track.kind == TrackKind::Audio {
        [None, None]
    } else if let Some((a, b, transition, progress)) = transition_at(track, t_us) {
        [(a, false), (b, true)].map(|(clip, incoming)| {
            Some(VisibleClip { clip, transition: Some(TransitionRole { kind: transition.kind, progress, incoming }) })
        })
    } else {
        [track.clips.iter().find(|c| c.contains(t_us)).map(|clip| VisibleClip { clip, transition: None }), None]
    };
    clips.into_iter().flatten()
}

/// Video clips that come into view within the prefetch window after `t_us`, or playing backwards, before it, each with
/// the timeline time of the frame they first show.
fn upcoming(track: &Track, t_us: i64, reverse: bool) -> impl Iterator<Item = (&Clip, i64)> {
    let video = !track.hidden && track.kind == TrackKind::Video;
    let main = track.id == crate::edit::MAIN_TRACK;
    let next = track.clips.iter().skip(1).map(Some).chain([None]);
    track.clips.iter().zip(next).filter_map(move |(clip, next)| {
        if reverse {
            let end = clip.start_us + clip.duration_us;
            let shown_until = match next {
                Some(next) if main && next.start_us == end => transition_window(next).map_or(end, |w| w.1),
                _ => end,
            };
            return (video && shown_until <= t_us && shown_until > t_us - PREFETCH_US)
                .then_some((clip, shown_until - 1));
        }
        let start = if main { transition_window(clip).map(|w| w.0).unwrap_or(clip.start_us) } else { clip.start_us };
        (video && start > t_us && start <= t_us + PREFETCH_US).then_some((clip, clip.start_us))
    })
}

/// Picture pixels per canvas pixel a graphic of `size` is drawn with to show `shown` times as large.
fn graphic_scale(shown: f32, size: (f32, f32), max_side: u32) -> f32 {
    let wanted = 2.0_f32.powf(shown.clamp(1.0 / 64.0, MAX_TEXT_SCALE).log2().ceil());
    wanted.min((max_side - 1) as f32 / size.0.max(size.1).max(1.0))
}

/// The graphics `which` picks at `t_us` with the time and the scale `render` draws their pictures at, `k` output pixels per
/// canvas pixel.
pub(crate) fn graphics_at(
    project: &Project,
    t_us: i64,
    k: f32,
    max_side: u32,
    which: fn(&Clip) -> bool,
) -> Vec<(&Clip, i64, f32)> {
    let t_us = settled(project, t_us);
    let shown = project.tracks.iter().flat_map(|track| visible_clips(track, t_us)).map(|visible| visible.clip);
    shown
        .filter(|clip| which(clip))
        .filter_map(|clip| {
            let pose = pose_at(clip, t_us);
            let size = crate::graphics::frame(project, clip).filter(|_| !pose.hidden())?.size;
            Some((clip, t_us, graphic_scale(k * pose.transform.scale, size, max_side)))
        })
        .collect()
}

/// `framing_at` with the crop and the masks where the clip's box shows them once its picture is flipped.
fn shown_at(clip: &Clip, t_us: i64) -> Transform {
    framing_at(clip, t_us).flipped(clip.flips())
}

fn placement(
    project: &Project,
    visible: VisibleClip,
    t_us: i64,
    k: f32,
    text_renderer: &mut TextRenderer,
) -> Option<Placement> {
    let clip = visible.clip;
    let mut pose = pose_at(clip, t_us);
    if pose.hidden() {
        return None;
    }
    pose.transform = pose.transform.flipped(clip.flips());
    let canvas = &project.canvas;
    let Pose { transform, reveal, .. } = &mut pose;
    let mut enlarged = 1.0;
    let (size, text) = match &clip.content {
        ClipContent::Media { asset_id, .. } => {
            let asset = project.asset(asset_id)?;
            if asset.kind == AssetKind::Audio || asset.width == 0 || asset.height == 0 {
                return None;
            }
            enlarged = headroom(project, clip, asset);
            transform.scale *= enlarged;
            let size = fitted(project, asset);
            push(project, clip, t_us, transform, size);
            (size, None)
        }
        ClipContent::Text { text, style, words, .. } => {
            let style = style.bounded(canvas);
            let count = (text.chars().count() as f32 * *reveal).ceil() as usize;
            let end = text.char_indices().nth(count).map(|(i, _)| i).unwrap_or(text.len());
            let zoom = visible.transition.map_or(1.0, |t| transition_zoom(t.kind, t.progress, t.incoming));
            // A power of two keeps the raster through a scale animation. A small preview gets a small raster too:
            // shrinking text more than twice skips pixels and leaves jagged edges.
            let scale = 2.0_f32.powf((k * transform.scale * zoom).clamp(1.0 / 64.0, MAX_TEXT_SCALE).log2().ceil());
            let mut wrap = style.max_width.unwrap_or(canvas.width as f32 * 0.9);
            if let Some((aside, room)) = crate::graphics::caption_aside(project, clip, t_us) {
                transform.x += aside / canvas.width.max(1) as f32;
                wrap = wrap.min(room * 0.9 / transform.scale.max(0.01));
            }
            // Karaoke: the word being said, by its place in the whole text, which a typewriter reveals from the start.
            let spoken = style.highlight.as_ref().and_then(|_| spoken_word(text, words, t_us - clip.start_us));
            let keys = key_words(text, words, style.keywords.as_ref().and_then(|k| k.pick));
            let fading = style.arrive_from.is_none() && style.word_fade;
            let mut ages = if style.arrive_from.is_some() {
                letter_ages(text, words, t_us - clip.start_us)
            } else if style.word_fade {
                word_fade_ages(
                    text,
                    words,
                    t_us - clip.start_us,
                    clip.duration_us - clip.anim_out.map_or(0, |out| out.duration_us),
                )
            } else {
                None
            };
            // A typewriter shows more and more of the text as it is laid out whole: key words on a line of their own
            // would change places as the words around them come.
            if end < text.len() && (style.arrive_from.is_some() || style.word_fade || style.key_line().is_some()) {
                ages.get_or_insert_with(|| vec![f32::MAX; text.len()])[end..].fill(-1.0);
            }
            let text = match ages {
                Some(ages) if fading => {
                    text_renderer.render_fading(text, &style, scale, wrap * scale, spoken, &keys, &ages)
                }
                Some(ages) => text_renderer.render_arriving(text, &style, scale, wrap * scale, spoken, &keys, &ages),
                None => text_renderer.render_spoken(&text[..end], &style, scale, wrap * scale, spoken, &keys),
            };
            ((text.image.width as f32 / text.scale, text.image.height as f32 / text.scale), Some(text.image))
        }
        ClipContent::Shape { kind, style, .. } => (style.bounded(*kind, canvas).size(*kind, transform.scale), None),
        ClipContent::Graphic { .. } => {
            let frame = crate::graphics::frame(project, clip)?;
            transform.x += frame.centre[0] / canvas.width.max(1) as f32 - 0.5;
            transform.y += frame.centre[1] / canvas.height.max(1) as f32 - 0.5;
            (frame.size, None)
        }
        ClipContent::Adjustment { .. } => return None,
    };
    if clip.anim_loop.is_some() {
        let (rest, looped) = (shown_at(clip, t_us), looped_at(clip, t_us));
        let grown = looped.transform.scale / rest.scale.max(1e-6) * enlarged;
        let turned = looped.transform.rotation - rest.rotation;
        let moved = hold_middle(&rest, size, turned, looped.stretch.map(|side| side * grown));
        pose.transform.x += moved[0] / canvas.width.max(1) as f32;
        pose.transform.y += moved[1] / canvas.height.max(1) as f32;
    }
    if pose.window != WHOLE {
        let [left, top, right, bottom] = Crop::visible(pose.transform.crop);
        let (width, height) = (right - left, bottom - top);
        pose.shift = [pose.shift[0] * width, pose.shift[1] * height];
        pose.transform.crop = Some(Crop {
            left: left + pose.window[0] * width,
            top: top + pose.window[1] * height,
            right: 1.0 - (left + pose.window[2] * width),
            bottom: 1.0 - (top + pose.window[3] * height),
        });
    }
    Some(Placement { pose, size, text })
}

/// Moves a video or picture of `size` canvas pixels to where the colour fields above it leave it room.
fn push(project: &Project, clip: &Clip, t_us: i64, transform: &mut Transform, size: (f32, f32)) {
    let (w, h) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let place = Transform { rotation: 0.0, ..transform.clone() };
    let own = quad(&place, (size.0 * place.scale, size.1 * place.scale), w, h, 1.0);
    let [corner, _, far, _] = sub_quad(&own, Crop::visible(place.crop));
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
    if !main.is_some_and(|t| t.clips.iter().any(|c| c.id == clip.id)) && !stands_in(project, transform, size) {
        return;
    }
    // Footage smaller than the canvas grows into its field, unless it is blurred behind itself.
    let shown = if project.canvas.background_blur > 0.0 {
        [corner[0].min(0.0), corner[1].min(0.0), far[0].max(w), far[1].max(h)]
    } else {
        [corner[0], corner[1], far[0], far[1]]
    };
    let whole = [own[0][0], own[0][1], own[2][0], own[2][1]];
    if let Some([x, y, scale]) = crate::graphics::pushed(project, clip, t_us, whole, shown) {
        transform.scale *= scale;
        transform.x = ((0.5 + transform.x) * w * scale + x) / w - 0.5;
        transform.y = ((0.5 + transform.y) * h * scale + y) / h - 0.5;
    }
}

/// Whether a video or picture over the footage is as large as it, so it is seen in its place, unlike a logo in a corner.
fn stands_in(project: &Project, transform: &Transform, size: (f32, f32)) -> bool {
    let (w, h) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let place = Transform { rotation: 0.0, ..transform.clone() };
    let own = quad(&place, (size.0 * place.scale, size.1 * place.scale), w, h, 1.0);
    let [corner, _, far, _] = sub_quad(&own, Crop::visible(place.crop));
    let (across, down) = ((far[0] - corner[0]) / w, (far[1] - corner[1]) / h);
    across.max(down) > 0.98 && across.min(down) > 0.2
}

/// Whether another video or picture is seen in place of the main footage under the graphic `over` at `t_us`.
fn footage_hidden(project: &Project, over: &Clip, t_us: i64) -> bool {
    let below = project.tracks.iter().take_while(|t| !t.clips.iter().any(|c| c.id == over.id));
    below.filter(|t| t.id != crate::edit::MAIN_TRACK).flat_map(|t| visible_clips(t, t_us)).any(|shown| {
        let Some(asset) = project.clip_asset(shown.clip) else { return false };
        stands_in(project, &shown_at(shown.clip, t_us), fitted(project, asset))
    })
}

/// How near `t_us` is to a transition of the footage, 1 all through it: nobody is cut out of a mix of two shots, so what
/// the head stands over goes away before it and comes back after it.
fn near_transition(project: &Project, t_us: i64) -> f32 {
    const EASE_US: f32 = 300_000.0;
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
    let joins = main.map_or(&[][..], |t| t.clips.get(1..).unwrap_or_default());
    let near = joins.iter().filter_map(transition_window).map(|(from, to)| {
        let away = (from - t_us).max(t_us - to).max(0) as f32;
        let near = (1.0 - away / EASE_US).max(0.0);
        near * near * (3.0 - 2.0 * near)
    });
    near.fold(0.0, f32::max)
}

/// The size of a video or picture fitted inside the canvas, in canvas pixels.
fn fitted(project: &Project, asset: &Asset) -> (f32, f32) {
    let canvas = &project.canvas;
    let fit = (canvas.width as f32 / asset.width as f32).min(canvas.height as f32 / asset.height as f32);
    (asset.width as f32 * fit, asset.height as f32 * fit)
}

/// The part of a clip of `size` canvas pixels that the canvas shows where the clip rests, its animations apart, so a lens
/// or a frame an effect draws stays on the screen while they move the clip: left, top, width and height, 0..1. It keeps
/// its size while keyframes bring the clip in over the canvas's edge.
fn frame_on(project: &Project, clip: &Clip, size: (f32, f32), t_us: i64) -> [f32; 4] {
    let t = shown_at(clip, t_us);
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    let [origin, right, _, down] = quad(&t, (size.0 * t.scale, size.1 * t.scale), w, h, 1.0);
    let along = |to: [f32; 2], at: [f32; 2]| {
        let (axis, off) = ([to[0] - origin[0], to[1] - origin[1]], [at[0] - origin[0], at[1] - origin[1]]);
        (axis[0] * off[0] + axis[1] * off[1]) / (axis[0] * axis[0] + axis[1] * axis[1]).max(1e-6)
    };
    let corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
    let crop = Crop::visible(t.crop);
    let side = |to: [f32; 2], low: f32, high: f32| {
        let at = corners.map(|corner| along(to, corner));
        let (from, until) = (at.into_iter().fold(f32::INFINITY, f32::min), at.into_iter().fold(f32::MIN, f32::max));
        let length = (until - from).min(high - low);
        (from.min(high - length).max(low), length)
    };
    let ((left, width), (top, height)) = (side(right, crop[0], crop[2]), side(down, crop[1], crop[3]));
    [left, top, width, height]
}

/// How much larger a video or picture is drawn for its loop: 1 without one, and while the canvas shows around it
/// anyway, at rest or at any of its keyframes, so its size never jumps between two of them.
fn headroom(project: &Project, clip: &Clip, asset: &Asset) -> f32 {
    let (Some(looped), ClipContent::Media { transform, .. }) = (clip.anim_loop, &clip.content) else { return 1.0 };
    let (w, h) = (project.canvas.width as f32, project.canvas.height as f32);
    let size = fitted(project, asset);
    let needed = |t: &Transform| {
        let t = &t.clone().flipped(clip.flips());
        let corners = quad(t, (size.0 * t.scale, size.1 * t.scale), w, h, 1.0);
        let [topleft, _, bottomright, _] = sub_quad(&corners, Crop::visible(t.crop));
        let covers = t.masks.is_empty()
            && t.rotation.rem_euclid(360.0) < 0.01
            && topleft.iter().all(|v| *v <= 1.0)
            && bottomright[0] >= w - 1.0
            && bottomright[1] >= h - 1.0;
        let half = [0, 1].map(|axis| (bottomright[axis] - topleft[axis]) / 2.0);
        let (x, y) = (topleft[0] + half[0], topleft[1] + half[1]);
        covers.then(|| loop_headroom(looped.kind, [-x, -y, w - x, h - y], half, [w, h]))
    };
    if clip.keyframes.is_empty() {
        return needed(transform).unwrap_or(1.0);
    }
    extremes(clip).iter().map(needed).try_fold(1.0_f32, |most, needed| Some(most.max(needed?))).unwrap_or(1.0)
}

/// How far a layer of `size` that rests as `rest` moves, in canvas pixels, so that the middle of what its crop leaves
/// stays where it is while the layer is `grown` times as wide and high and `turned` degrees further about its own middle.
fn hold_middle(rest: &Transform, size: (f32, f32), turned: f32, grown: [f32; 2]) -> [f32; 2] {
    let [left, top, right, bottom] = Crop::visible(rest.crop);
    let middle =
        [((left + right) / 2.0 - 0.5) * size.0 * rest.scale, ((top + bottom) / 2.0 - 0.5) * size.1 * rest.scale];
    let turn = |degrees: f32, [x, y]: [f32; 2]| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [x * cos - y * sin, x * sin + y * cos]
    };
    let before = turn(rest.rotation, middle);
    let after = turn(rest.rotation + turned, [middle[0] * grown[0], middle[1] * grown[1]]);
    [before[0] - after[0], before[1] - after[1]]
}

/// `shown`, a still of the looping `clip`, as large as the loop draws the clip.
pub(crate) fn as_looped(project: &Project, clip: &Clip, asset: &Asset, shown: Transform) -> Transform {
    let grown = headroom(project, clip, asset);
    let moved = hold_middle(&shown.clone().flipped(clip.flips()), fitted(project, asset), 0.0, [grown; 2]);
    let canvas = &project.canvas;
    Transform {
        x: shown.x + moved[0] / canvas.width.max(1) as f32,
        y: shown.y + moved[1] / canvas.height.max(1) as f32,
        scale: shown.scale * grown,
        ..shown
    }
}

/// Layers visible at `t_us`, bottom to top: the clip, the corners of its visible part and of the whole
/// layer before the crop, in canvas pixels.
pub fn layer_bounds(project: &Project, t_us: i64, text: &mut TextRenderer) -> Vec<(String, Quad, Quad)> {
    let mut bounds = Vec::new();
    for visible in project.tracks.iter().flat_map(|track| visible_clips(track, t_us)) {
        // Colour fields are the frame itself: there is nothing to take hold of and move.
        if crate::graphics::has_fields(visible.clip) {
            continue;
        }
        let Some(place) = placement(project, visible, t_us, 1.0, text) else { continue };
        let mut corners = placement_quad(project, &place, 1.0);
        if let ClipContent::Graphic { .. } = visible.clip.content
            && let Some(frame) = crate::graphics::frame(project, visible.clip)
        {
            let (x, y) = (frame.margin / frame.size.0, frame.margin / frame.size.1);
            corners = sub_quad(&corners, [x, y, 1.0 - x, 1.0 - y]);
        }
        let mut opacity = place.pose.transform.opacity;
        let mut clip_rect = None;
        if let Some(role) = visible.transition {
            (corners, opacity, clip_rect, _) = transition_geometry(
                corners,
                opacity,
                role.kind,
                role.progress,
                role.incoming,
                project.canvas.width,
                project.canvas.height,
            );
        }
        let rect = clip_rect.unwrap_or([0.0, 0.0, project.canvas.width as f32, project.canvas.height as f32]);
        let shown = sub_quad(&corners, Crop::visible(place.pose.transform.crop));
        if opacity > 0.0 && intersects_rect(&shown, rect) {
            bounds.push((visible.clip.id.clone(), shown, corners));
        }
    }
    bounds
}

/// The part of a quad between the edges `rect` (left, top, right and bottom in 0..1).
pub(crate) fn sub_quad(q: &Quad, rect: [f32; 4]) -> Quad {
    if rect == WHOLE {
        return *q;
    }
    let at = |u: f32, v: f32| std::array::from_fn(|i| q[0][i] + u * (q[1][i] - q[0][i]) + v * (q[3][i] - q[0][i]));
    let [left, top, right, bottom] = rect;
    [at(left, top), at(right, top), at(right, bottom), at(left, bottom)]
}

/// Whether the layer shows nothing where its subject is not.
fn unfilled(layer: &Layer) -> bool {
    layer.matte.as_ref().is_some_and(|m| matches!(m.fill, Fill::Color([.., a]) if a <= 0.0))
}

/// The crop and edge of a layer, or `None` when it shows whole with plain edges.
fn layer_mask(project: &Project, clip: &Clip, transform: &Transform, k: f32) -> Option<Mask> {
    let shape = match &clip.content {
        ClipContent::Media { shape, .. } => shape.clone().unwrap_or_default(),
        ClipContent::Text { .. }
        | ClipContent::Adjustment { .. }
        | ClipContent::Shape { .. }
        | ClipContent::Graphic { .. } => Default::default(),
    };
    let rect = Crop::visible(transform.crop);
    // A shape always has one, so its quad reaches a pixel past its edge, which is smoothed there.
    let drawn = matches!(clip.content, ClipContent::Shape { .. });
    if rect == WHOLE && !drawn && !(shape.radius > 0.0 || shape.border_width > 0.0 || shape.shadow > 0.0) {
        return None;
    }
    let canvas = &project.canvas;
    // Older project files can bypass session validation when rendered by the CLI.
    let bounded = |v: f32, max: f32| if v.is_finite() { v.clamp(0.0, max) } else { 0.0 };
    Some(Mask {
        rect,
        radius: bounded(shape.radius, 1.0),
        border: bounded(shape.border_width, MAX_BORDER_WIDTH * canvas.unit().max(1.0)) * k,
        border_color: parse_color(&shape.border_color),
        shadow: bounded(shape.shadow, 1.0),
        shadow_blur: SHADOW_BLUR * canvas.width.min(canvas.height) as f32 * k,
    })
}

fn intersects_rect(corners: &Quad, rect: [f32; 4]) -> bool {
    let [x0, y0, x1, y1] = rect;
    if x0 >= x1 || y0 >= y1 {
        return false;
    }
    let rectangle = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let edge = |i: usize, j: usize| [corners[i][1] - corners[j][1], corners[j][0] - corners[i][0]];
    // Separating axes also reject rotated quads whose bounding box touches the wipe.
    [[1.0, 0.0], [0.0, 1.0], edge(0, 1), edge(1, 2)].into_iter().all(|axis| {
        let range = |points: &Quad| {
            points
                .iter()
                .map(|p| p[0] * axis[0] + p[1] * axis[1])
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)))
        };
        let (a, b) = (range(corners), range(&rectangle));
        a.0 < b.1 && b.0 < a.1
    })
}

fn placement_quad(project: &Project, place: &Placement, k: f32) -> Quad {
    let Pose { mut transform, stretch, shift, hinge, .. } = place.pose.clone();
    let scale = transform.scale * k;
    let size = (place.size.0 * scale * stretch[0], place.size.1 * scale * stretch[1]);
    let (cw, ch) = (project.canvas.width as f32, project.canvas.height as f32);
    // From the layer's middle to the middle of its top edge, which stays where it is while the layer turns about it.
    let arm = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        (sin * size.1 / 2.0, -cos * size.1 / 2.0)
    };
    let (before, after) = (arm(transform.rotation), arm(transform.rotation + hinge));
    let (sin, cos) = transform.rotation.to_radians().sin_cos();
    let (x, y) = (shift[0] * size.0, shift[1] * size.1);
    let moved = (x * cos - y * sin + before.0 - after.0, x * sin + y * cos + before.1 - after.1);
    transform.x += moved.0 / (cw * k);
    transform.y += moved.1 / (ch * k);
    transform.rotation += hinge;
    quad(&transform, size, cw, ch, k)
}

/// The longer side of the texture a Full HD export draws `layer`, the picture of `clip` at `k` output pixels per canvas
/// pixel, from, so a blur stays the same share of the picture in the preview and in an export of any size.
fn full_hd_side(project: &Project, clip: &Clip, layer: &Layer, k: f32, max_side: u32) -> f32 {
    let full = 1.0 / project.canvas.unit();
    if let Some(effect) = layer.effects.first() {
        let side = |axis: usize| (effect.shown[axis] as f32 * full / k).min(effect.whole_grid[axis] as f32);
        return side(0).max(side(1));
    }
    let Some(asset) = project.clip_asset(clip) else { return REFERENCE_SIDE as f32 };
    let (w, h) = decode_resolution(project, clip, asset, full, max_side, 1.0, false);
    w.max(h) as f32
}

/// `steadied`: how much stabilizing enlarges the clip's picture; `enhanced`: whether it plays from its enlarged copy.
fn decode_resolution(
    project: &Project,
    clip: &Clip,
    asset: &Asset,
    k: f32,
    max_side: u32,
    steadied: f32,
    enhanced: bool,
) -> (u32, u32) {
    let base = clip.own_transform().map_or(1.0, |t| t.scale);
    let keyed = clip.keyframes.iter().map(|key| key.transform.scale).reduce(f32::max);
    let past = extremes(clip).iter().map(|t| t.scale).reduce(f32::max);
    // An overshoot counts in steps too, so dragging a curve does not start the decoder over each time.
    let past = past.map(|s| (s * 4.0 - 1e-3).ceil() / 4.0).filter(|_| past > keyed);
    let mut scale = past.or(keyed).unwrap_or(base);
    scale *= max_animation_scale(clip) * headroom(project, clip, asset);
    // In steps, so moving the strength does not start the decoder over each time.
    scale *= (steadied * 10.0 - 1e-3).ceil() / 10.0;
    if project.tracks.iter().filter(|t| t.id == crate::edit::MAIN_TRACK).any(|t| {
        t.clips.windows(2).any(|pair| {
            let Some(t) = &pair[1].transition_in else { return false };
            (pair[0].id == clip.id && transition_zoom(t.kind, 1.0, false) > 1.0)
                || (pair[1].id == clip.id && transition_zoom(t.kind, 0.0, true) > 1.0)
        })
    }) {
        scale *= 2.0;
    }
    let fit =
        (project.canvas.width as f32 / asset.width as f32).min(project.canvas.height as f32 / asset.height as f32);
    let src = if asset.rotation % 180 == 90 { (asset.height, asset.width) } else { (asset.width, asset.height) };
    let src = if enhanced { crate::enhance::enlarged(src) } else { src };
    let display = (asset.width as f32 * fit * scale * k, asset.height as f32 * fit * scale * k);
    decode_size(src, asset.rotation, display, max_side)
}

impl Renderer {
    /// Reads the fonts again, after the user added one.
    pub fn reload_fonts(&mut self) {
        self.text = TextRenderer::new();
    }

    pub fn new() -> Result<Self> {
        Self::with_range(false)
    }

    /// `hdr` draws HLG BT.2020 frames of 16-bit RGBA for an HDR export (`Gpu::with_range`); HDR footage keeps its light
    /// and SDR sits at reference white. The preview always draws SDR.
    pub fn with_range(hdr: bool) -> Result<Self> {
        Ok(Self::on(Gpu::with_range(hdr)?))
    }

    /// A renderer for the preview alone, a little quicker than the one of an export (`Gpu::for_preview`). In a debug
    /// build `NUZKY_TEST_SLOW_GPU` names how many times slower than it is the GPU acts.
    pub fn for_preview() -> Result<Self> {
        let mut renderer = Self::on(Gpu::for_preview()?);
        if cfg!(debug_assertions)
            && let Some(times) = std::env::var("NUZKY_TEST_SLOW_GPU").ok().and_then(|times| times.parse().ok())
        {
            renderer.slow_gpu(times);
        }
        Ok(renderer)
    }

    fn on(gpu: Gpu) -> Self {
        Self {
            gpu,
            text: TextRenderer::new(),
            workers: HashMap::new(),
            needed: HashSet::new(),
            blurred: HashMap::new(),
            solids: [[0, 0, 0, 0], [0, 0, 0, 255], [255; 4]].map(|c| Image::new(1, 1, Arc::new(c.to_vec()))),
            proxies: None,
            exports: false,
            coded: HashSet::new(),
            mattes: None,
            objects: None,
            holding: false,
            in_front: false,
            three_level: 3,
            three_live: false,
            three_rest: HashSet::new(),
            behind: HashMap::new(),
            eyes: None,
            eye_fixed: HashMap::new(),
            cameras: None,
            copies: None,
            pictures: HashMap::new(),
            late_layers: 0,
            plugins: plugin_effects::plugins_dir(),
            luts: color::luts_dir(),
            lut_files: HashMap::new(),
            gpu_timeout: Duration::from_secs(10),
            frame_limit: FRAME_LIMIT,
            drawing: Duration::ZERO,
            again_limit: EXPORT_LIMIT,
            waits: false,
            stale_gpu: false,
            frame_effects: Vec::new(),
            skipped: Vec::new(),
            skipped_ever: Vec::new(),
            compare: None,
            unkeyed: None,
            reverse: false,
            simpler: None,
            effect_work: EffectWork::default(),
        }
    }

    /// Draws the next frames more simply, or whole. Only the preview sets it; an export never does.
    pub fn set_simpler(&mut self, simpler: Option<Simpler>) {
        self.simpler = simpler;
    }

    /// What the effects of the last frame cost, and whether it had a 3D scene.
    pub fn drew(&self) -> (EffectWork, bool) {
        (self.effect_work, self.frame_effects.iter().any(|(.., file)| file == THREE))
    }

    /// Whether the timeline plays backwards in the preview, so decoders read ahead towards the start.
    pub fn set_reverse(&mut self, reverse: bool) {
        self.reverse = reverse;
    }

    /// Draws the share of the frame's width `split` from the left without the clips' adjustments, so the preview
    /// shows the picture before and after them side by side. Only the preview sets it; an export never does.
    pub fn set_compare(&mut self, split: Option<f32>) {
        self.compare = split.filter(|s| s.is_finite()).map(|s| s.clamp(0.0, 1.0));
    }

    /// Draws this clip without its chroma key, cut out object, background or masks, so the user can pick the screen's
    /// colour, mark an object, draw a mask or crop the picture. Only the preview sets it; an export never does.
    pub fn set_unkeyed(&mut self, clip: Option<Whole>) {
        self.unkeyed = clip;
    }

    /// Where the plugins whose effects clips name are; Nuzky's own data folder unless set.
    pub fn use_plugins(&mut self, dir: Option<PathBuf>) {
        self.plugins = dir;
    }

    /// Where the LUTs clips name are; Nuzky's own LUT library unless set.
    pub fn use_luts(&mut self, dir: Option<PathBuf>) {
        self.luts = dir;
        self.lut_files.clear();
    }

    /// How long a frame with plugin effects may take on the GPU before it is drawn without them: 10 s unless set.
    pub fn set_gpu_timeout(&mut self, timeout: Duration) {
        self.gpu_timeout = timeout;
    }

    /// For pictures the user keeps, such as an export: waits for a slow GPU, draws a frame it failed on once more, and
    /// tries the effects that were too slow for the preview.
    pub fn wait_for_effects(&mut self) {
        self.waits = true;
    }

    /// Lets a test see an export give up on a frame: how long it may take, and how long when it is drawn once more.
    #[doc(hidden)]
    pub fn set_export_limits(&mut self, first: Duration, again: Duration) {
        (self.frame_limit, self.again_limit) = (first, again);
    }

    /// The effects the last frame was drawn without, missing or broken, by name.
    pub fn skipped_effects(&self) -> &[String] {
        &self.skipped
    }

    /// Every effect a frame of this renderer was drawn without, as an export reports it.
    pub fn effects_drawn_without(&self) -> &[String] {
        &self.skipped_ever
    }

    #[doc(hidden)]
    pub fn lose_gpu(&self) {
        self.gpu.lose_device();
    }

    /// Draws every frame `times` times, so this GPU takes as long as one that many times slower.
    #[doc(hidden)]
    pub fn slow_gpu(&mut self, times: u32) {
        self.gpu.repeats = times.max(1);
    }

    /// Makes the GPU act as if it never finished the next `frames` frames, as a hung driver would.
    #[doc(hidden)]
    pub fn hang_gpu(&mut self, frames: u32) {
        self.gpu.hung_frames = frames;
    }

    fn skip(&mut self, name: String) {
        if !self.skipped.contains(&name) {
            self.skipped.push(name.clone());
        }
        if !self.skipped_ever.contains(&name) {
            self.skipped_ever.push(name);
        }
    }

    /// The clip's effects that draw on this computer; the others are skipped by name. `size` is the clip's in canvas
    /// pixels, `frame` the part of it the canvas shows, `scale` its transform's, `k` output pixels per canvas pixel
    /// and `whole_k` those of the whole frame.
    #[allow(clippy::too_many_arguments)]
    fn effect_passes(
        &mut self,
        clip: &Clip,
        transition: Option<Effect>,
        size: (f32, f32),
        frame: [f32; 4],
        scale: f32,
        [k, whole_k]: [f32; 2],
        t_us: i64,
    ) -> Vec<EffectPass> {
        // Their grid does not depend on the output, so the preview shows what the export does, only smaller. A clip
        // scaled up gets a finer one, in powers of two so a zoom does not make new textures every frame.
        let finer = 2f32.powf(scale.clamp(1.0, 4.0).log2().ceil());
        let side =
            (MAX_EFFECT_SIDE.min(self.gpu.max_texture_dimension()) as f32 / (size.0.max(size.1) * finer)).min(1.0);
        let texels = |n: f32| (n.round() as u32).max(1);
        let shown = [(size.0 * scale * k).ceil() as u32, (size.1 * scale * k).ceil() as u32].map(|n| n.max(1));
        // In steps too, for the same reason.
        let coarser = self.simpler.map_or(1.0, |simpler| {
            let wanted = shown[0] as f32 * simpler.effects / (size.0 * finer * side).max(1.0);
            2f32.powf((wanted.clamp(1.0 / 64.0, 1.0).log2() * 2.0).ceil() / 2.0)
        });
        let [whole_grid, grid] = [1.0, coarser].map(|part| [size.0, size.1].map(|n| texels(n * finer * side * part)));
        let texels_each = (finer * side / (scale * whole_k).max(1e-3)).powi(2);
        let mut passes = Vec::new();
        let own = clip.effects.iter().take(MAX_CLIP_EFFECTS).map(|effect| (effect, false));
        for (effect, transition) in own.chain(transition.iter().map(|effect| (effect, true))) {
            let Some(loaded) = self.drawable_effect(effect, false) else { continue };
            passes.push(EffectPass {
                key: loaded.key,
                size: [size.0, size.1],
                grid,
                whole_grid,
                shown,
                time: (t_us - clip.start_us).max(0) as f32 / 1e6,
                duration: clip.duration_us.max(0) as f32 / 1e6,
                seed: plugin_effects::seed(&clip.id),
                frame,
                params: loaded.def.pack(&effect.params),
                transition,
            });
            self.effect_work.passes += 1.0;
            self.effect_work.texels += texels_each;
        }
        passes
    }

    /// The effect as one of the frame's; one that does not draw on this computer is skipped.
    fn drawable_effect(&mut self, effect: &Effect, transition: bool) -> Option<Arc<Loaded>> {
        let name = plugin_effects::display_name(effect);
        let loaded = match plugin_effects::find_for(self.plugins.as_deref(), effect, transition) {
            Some(Lookup::Ready(loaded)) => loaded,
            Some(Lookup::Slow(loaded, _)) if self.waits => loaded,
            _ => {
                self.skip(name);
                return None;
            }
        };
        let file = format!("effects/{}.wgsl", effect.effect);
        if let Err(why) = self.gpu.prepare_effect(loaded.key, &loaded.shader) {
            plugin_effects::mark_broken(loaded.key, &format!("{file}: {why}"));
            self.skip(name);
            return None;
        }
        self.frame_effects.push((loaded.key, name, file));
        Some(loaded)
    }

    /// The plugin's transition over the cut at `t_us`, when it draws on this computer; without one the cut has the
    /// plain transition beside it.
    fn look_pass(&mut self, project: &Project, track: &Track, t_us: i64) -> Option<LookPass> {
        let (before, clip, transition, progress) = transition_at(track, t_us)?;
        let look = transition.look.as_ref()?;
        if [before, clip].iter().any(|c| matches!(c.content, ClipContent::Graphic { .. })) {
            return None;
        }
        let loaded = self.drawable_effect(look, true)?;
        let duration = transition.duration_us as f32 / 1e6;
        Some(LookPass {
            key: loaded.key,
            size: [project.canvas.width as f32, project.canvas.height as f32],
            progress,
            time: progress * duration,
            duration,
            seed: plugin_effects::seed(&clip.id),
            params: loaded.def.pack(&look.params),
        })
    }

    /// Draws the frame, failing within the frame's limit or soon after `stop`. When the GPU fails on it the device is
    /// replaced, and a frame with effects is drawn again without them, as every renderer then does. An export first
    /// draws the whole frame once more, and only what it gives up on is broken for the next export too.
    fn composite(
        &mut self,
        w: u32,
        h: u32,
        background: [f32; 4],
        draws: &mut [Draw],
        stop: &AtomicBool,
    ) -> Result<Vec<u8>> {
        let effects = !self.frame_effects.is_empty();
        // A whole 3D frame of an export may take a phone seconds and is no sign of a shader that never ends.
        let whole_three = !self.three_live && draws.iter().flat_map(layers_of).any(|layer| layer.three.is_some());
        let limit = match effects && !whole_three && !self.waits {
            true if self.gpu.drew => self.gpu_timeout,
            true => self.gpu_timeout.max(FIRST_LIMIT),
            false => self.frame_limit,
        };
        self.gpu.compare = self.compare.map_or(0.0, |split| split * w as f32);
        let started = Instant::now();
        let mut error = match self.gpu.render_within(w, h, background, draws, Some(limit), stop) {
            Err(error) if error.downcast_ref::<GpuFault>().is_some() => error,
            done => {
                if self.three_live {
                    let took = started.elapsed();
                    if took > THREE_SLOW {
                        self.three_level = self.three_level.saturating_sub(1);
                    } else if took < THREE_QUICK {
                        self.three_level = (self.three_level + 1).min(THREE_PLAYING.len() - 1);
                    }
                }
                return done;
            }
        };
        if matches!(error.downcast_ref(), Some(GpuFault::Stopped)) {
            self.stale_gpu = true;
            return Err(error);
        }
        self.renew_gpu()?;
        // A driver that restarted took the device from whatever was drawing.
        let lost = matches!(error.downcast_ref(), Some(GpuFault::Lost(_)));
        if self.waits || (whole_three && lost) {
            log::warn!("Drawing a frame once more: {error:#}");
            if self.waits && matches!(error.downcast_ref(), Some(GpuFault::Timeout(_))) {
                self.frame_limit = self.again_limit;
            }
            match self.gpu.render_within(w, h, background, draws, Some(self.frame_limit), stop) {
                Err(again) if matches!(again.downcast_ref(), Some(GpuFault::Stopped)) => {
                    self.stale_gpu = true;
                    return Err(again);
                }
                Err(again) if again.downcast_ref::<GpuFault>().is_some() => error = again,
                done => return done,
            }
            self.renew_gpu()?;
        }
        if !effects {
            return Err(error);
        }
        log::error!("Drawing a frame failed on the GPU: {error:#}");
        let spare = if self.waits { FRAME_LIMIT } else { self.gpu_timeout.max(FIRST_LIMIT) };
        if self.three_live {
            // Too slow to play is not broken: only this renderer plays without the scene.
            if self.three_level == 0 {
                self.three_rest.extend(self.frame_effects.iter().filter(|(.., file)| file == THREE).map(|e| e.0));
            }
            self.three_level = 0;
            self.frame_effects.retain(|(.., file)| file != THREE);
            each_layer(draws, &mut |layer| layer.three = None);
            let without = self.retry(w, h, background, draws, spare, stop);
            let failed = without.as_ref().is_err_and(|error| error.downcast_ref::<GpuFault>().is_some());
            if !failed || self.frame_effects.is_empty() {
                return without;
            }
        }
        for (key, name, file) in std::mem::take(&mut self.frame_effects) {
            let why = format!("{file}: {error}");
            if self.waits || matches!(error.downcast_ref(), Some(GpuFault::Error(_))) {
                plugin_effects::mark_broken(key, &why);
            } else {
                plugin_effects::mark_slow(key, &why);
            }
            self.skip(name);
        }
        each_layer(draws, &mut |layer| {
            layer.effects.clear();
            layer.three = None;
        });
        for draw in draws.iter_mut() {
            dissolve(draw, w, h);
        }
        self.retry(w, h, background, draws, spare, stop)
    }

    /// The frame without what failed; a GPU still stuck must not hold the preview or the export either.
    fn retry(
        &mut self,
        w: u32,
        h: u32,
        background: [f32; 4],
        draws: &[Draw],
        limit: Duration,
        stop: &AtomicBool,
    ) -> Result<Vec<u8>> {
        let retried = self.gpu.render_within(w, h, background, draws, Some(limit), stop);
        if retried.as_ref().is_err_and(|error| error.downcast_ref::<GpuFault>().is_some()) {
            self.renew_gpu()?;
        }
        retried
    }

    /// A new device for one busy with a frame it failed on.
    fn renew_gpu(&mut self) -> Result<()> {
        let mut fresh = if self.gpu.quick { Gpu::for_preview() } else { Gpu::with_range(self.gpu.is_hdr()) }?;
        fresh.hung_frames = self.gpu.hung_frames;
        fresh.repeats = self.gpu.repeats;
        fresh.compare = self.gpu.compare;
        fresh.in_planes = self.gpu.in_planes;
        fresh.effect_shaders = std::mem::take(&mut self.gpu.effect_shaders);
        let old = std::mem::replace(&mut self.gpu, fresh);
        // A device stuck on a shader may block while it is dropped; the frame does not wait for it.
        std::thread::Builder::new().name("gpu-end".into()).spawn(move || drop(old)).ok();
        Ok(())
    }

    /// Reads person mattes, measured eyes and camera motion from `cache_dir`. Without it a clip with a background fails
    /// with `MATTE_MISSING`, one with eye contact with `EYES_MISSING` and a stabilized one with `MOTION_MISSING`. An
    /// enhanced clip shows its original while its copy is not there.
    pub fn use_mattes(&mut self, cache_dir: PathBuf, pending: Pending) {
        self.eyes = Some(Eyes::new(cache_dir.clone()));
        self.cameras = Some(Cameras::new(cache_dir.clone()));
        self.copies = Some(Copies::new(cache_dir.clone()));
        self.objects = Some(Objects::new(cache_dir.clone()));
        self.mattes = Some((Mattes::new(cache_dir), pending));
    }

    /// Decodes each file's preview proxy (`crate::proxy`) from `cache_dir` once it is made. For the preview
    /// only: export keeps a renderer without, so it reads the originals.
    pub fn use_proxies(&mut self, cache_dir: PathBuf) {
        self.proxies = Some(cache_dir);
    }

    pub(crate) fn draw_an_export(&mut self) {
        self.exports = true;
    }

    /// Hands the hardware decoder's pictures of `project` to the graphics chip as they are, where nothing else reads them:
    /// a blurred canvas, colour fields, eye contact, a blurred background and a cutout do. Each clip is settled here once,
    /// as a frame may draw it in several ways from one decoder.
    pub(crate) fn take_coded(&mut self, project: &Project) {
        let clips = || project.tracks.iter().flat_map(|track| &track.clips);
        if project.canvas.background_blur > 0.0 || clips().any(crate::graphics::has_fields) {
            return;
        }
        let on_chip = |clip: &&Clip| {
            // Played backwards, many pictures are kept at once, and undecoded ones of 4K are large.
            !crate::retime::Retime::of(clip).is_some_and(|map| map.reverse())
                && matches!(&clip.content, ClipContent::Media { eye_contact: false, background, cutout, .. }
                    if cutout.is_none() && !matches!(background, Background::Blur { .. }))
        };
        self.coded = clips().filter(on_chip).map(|clip| clip.id.clone()).collect();
    }

    /// Frames come back in the planes of `layout`, which an encoder takes, instead of RGBA, where the graphics chip can
    /// make them; answers whether it can.
    pub(crate) fn give_planes(&mut self, layout: &Layout) -> bool {
        self.gpu.give_planes(layout)
    }

    pub fn drawing(&self) -> Duration {
        self.drawing
    }

    pub fn adapter_name(&self) -> &str {
        &self.gpu.adapter_name
    }

    /// Live video decoder threads, for diagnostics.
    pub fn decoders(&self) -> usize {
        self.workers.len()
    }

    /// Text layouts and paints so far, for diagnostics.
    pub fn text_stats(&self) -> TextStats {
        self.text.stats()
    }

    pub fn max_texture_dimension(&self) -> u32 {
        self.gpu.max_texture_dimension()
    }

    /// Renders the timeline at `t_us` into `out_w`×`out_h` straight RGBA.
    pub fn render(
        &mut self,
        project: &Project,
        t_us: i64,
        out_w: u32,
        out_h: u32,
        wait: Wait,
        playing: bool,
    ) -> Result<Vec<u8>> {
        self.render_until(project, t_us, out_w, out_h, wait, playing, &AtomicBool::new(false))
    }

    /// `render` that stops waiting for the GPU soon after `stop` is set, as an export's cancel does.
    #[allow(clippy::too_many_arguments)]
    pub fn render_until(
        &mut self,
        project: &Project,
        t_us: i64,
        out_w: u32,
        out_h: u32,
        wait: Wait,
        playing: bool,
        stop: &AtomicBool,
    ) -> Result<Vec<u8>> {
        let mut draws = self.draws_at(project, t_us, out_w, out_h, wait, playing, stop)?;
        let started = Instant::now();
        let frame = self.composite(out_w, out_h, parse_color(&project.canvas.background), &mut draws, stop);
        self.drawing = started.elapsed();
        frame
    }

    /// Starts drawing an export's frame, so the CPU prepares the next one while the GPU draws it. Frames are finished in
    /// the order they were started.
    pub(crate) fn start(
        &mut self,
        project: &Project,
        t_us: i64,
        (w, h): (u32, u32),
        stop: &AtomicBool,
    ) -> Result<Started> {
        let draws = self.draws_at(project, t_us, w, h, Wait::Exact, true, stop)?;
        let background = parse_color(&project.canvas.background);
        self.gpu.compare = 0.0;
        let submitted = match self.gpu.submit(w, h, background, &draws, stop) {
            Ok(submitted) => Some(submitted),
            Err(error) if matches!(error.downcast_ref(), Some(GpuFault::Stopped)) => {
                self.stale_gpu = true;
                return Err(error);
            }
            Err(error) if error.downcast_ref::<GpuFault>().is_some() => None,
            Err(error) => return Err(error),
        };
        Ok(Started { draws, background, size: (w, h), effects: std::mem::take(&mut self.frame_effects), submitted })
    }

    /// The pixels of a frame `start` started. One the GPU failed on is drawn again as `render_until` draws it.
    pub(crate) fn finish(&mut self, started: Started, stop: &AtomicBool) -> Result<Vec<u8>> {
        let Started { mut draws, background, size: (w, h), effects, submitted } = started;
        if let Some(submitted) = submitted.filter(|submitted| self.gpu.has(submitted)) {
            match self.gpu.finish(submitted, Some(self.frame_limit), stop) {
                Err(error) if matches!(error.downcast_ref(), Some(GpuFault::Stopped)) => {
                    self.stale_gpu = true;
                    return Err(error);
                }
                Err(error) if error.downcast_ref::<GpuFault>().is_some() => {
                    log::warn!("Drawing a frame once more: {error:#}");
                    if self.waits && matches!(error.downcast_ref(), Some(GpuFault::Timeout(_))) {
                        self.frame_limit = self.again_limit;
                    }
                    self.renew_gpu()?;
                }
                done => return done,
            }
        }
        let next = std::mem::replace(&mut self.frame_effects, effects);
        let frame = self.composite(w, h, background, &mut draws, stop);
        self.frame_effects = next;
        frame
    }

    /// The layers of the frame at `t_us`, from the lowest up.
    #[allow(clippy::too_many_arguments)]
    fn draws_at(
        &mut self,
        project: &Project,
        t_us: i64,
        out_w: u32,
        out_h: u32,
        wait: Wait,
        playing: bool,
        stop: &AtomicBool,
    ) -> Result<Vec<Draw>> {
        let t_us = settled(project, t_us);
        if self.stale_gpu {
            self.renew_gpu()?;
            self.stale_gpu = false;
        }
        self.drop_stale_workers(project);
        self.needed.clear();
        self.skipped.clear();
        self.frame_effects.clear();
        self.effect_work = EffectWork::default();
        self.three_live = false;
        for track in &project.tracks {
            let visible = visible_clips(track, t_us).map(|v| v.clip);
            self.needed.extend(
                visible.chain(upcoming(track, t_us, self.reverse).map(|(clip, _)| clip)).map(|clip| clip.id.clone()),
            );
        }
        let canvas = &project.canvas;
        let k = out_w as f32 / canvas.width.max(1) as f32;
        let mut draws = Vec::new();
        let mut blur_used = Vec::new();
        self.keep_pictures(project);
        for track in &project.tracks {
            let mut visible = visible_clips(track, t_us);
            let Some(first) = visible.next() else { continue };
            if let Some(transition) = first.transition {
                let p = transition.progress;
                let look = self.look_pass(project, track, t_us);
                let mut pair = [None, None];
                let mut crops = [WHOLE; 2];
                for (index, mut visible) in std::iter::once(first).chain(visible).enumerate() {
                    if let (Some(_), Some(role)) = (&look, &mut visible.transition) {
                        role.kind = TransitionKind::Dissolve;
                    }
                    let mut layer = self.layer_for(project, visible, t_us, k, wait, playing, stop)?;
                    if let (None, Some(layer), Some(role)) = (&look, &mut layer, visible.transition) {
                        apply_transition(layer, role.kind, role.progress, role.incoming, out_w, out_h);
                        if role.kind == TransitionKind::Blur {
                            let side = self.gpu.max_texture_dimension();
                            let strongest = DISSOLVE_BLUR / full_hd_side(project, visible.clip, layer, k, side);
                            layer.blur = strongest * long_side(layer) * if role.incoming { 1.0 - p } else { p };
                        }
                    }
                    pair[index] = layer;
                    crops[index] = Crop::visible(shown_at(visible.clip, t_us).crop);
                }
                if let Some(pass) = look {
                    let sides = [0, 1].map(|i| {
                        let layer = pair[i].take();
                        let below = match &layer {
                            Some(layer) if canvas.background_blur > 0.0 && layer.key.is_none() => Some(
                                self.background(layer, crops[i], canvas.background_blur, out_w, out_h, &mut blur_used),
                            ),
                            _ => None,
                        };
                        below.into_iter().chain(layer).collect()
                    });
                    draws.push(Draw::Look { sides, pass });
                    continue;
                }
                if canvas.background_blur > 0.0 {
                    let backgrounds = [0, 1].map(|i| match &pair[i] {
                        Some(layer) if layer.key.is_none() && !unfilled(layer) => {
                            self.background(layer, crops[i], canvas.background_blur, out_w, out_h, &mut blur_used)
                        }
                        _ => solid(&self.solids[0], out_w, out_h),
                    });
                    draws.push(Draw::Transition(backgrounds));
                } else if track.id == crate::edit::MAIN_TRACK {
                    let rooms = [0, 1].map(|i| pair[i].as_ref().and_then(|layer| room_around(layer, out_w, out_h)));
                    if rooms.iter().any(Option::is_some) {
                        let rooms = rooms.map(|room| room.unwrap_or_else(|| solid(&self.solids[0], out_w, out_h)));
                        draws.push(Draw::Transition(rooms));
                    }
                }
                if matches!(transition.kind, TransitionKind::FadeBlack | TransitionKind::FadeWhite) {
                    let index = if transition.kind == TransitionKind::FadeWhite { 2 } else { 1 };
                    let mut colour = solid(&self.solids[index], out_w, out_h);
                    colour.opacity = 1.0 - (2.0 * p - 1.0).abs();
                    pair[if p < 0.5 { 1 } else { 0 }] = Some(colour);
                }
                let pair = pair.map(|layer| layer.unwrap_or_else(|| solid(&self.solids[0], out_w, out_h)));
                draws.push(Draw::Transition(pair));
                let over = over_transition(transition.kind, p);
                let whole = ClipContent::Adjustment { adjust: Adjust::default(), lut: Lut::None };
                let whole = Clip::new(String::new(), t_us, 1, whole);
                if over.is_some()
                    && let Some(layer) = self.adjustment_for(project, &whole, over, t_us, k, out_w, out_h)
                {
                    draws.push(Draw::Adjustment(layer));
                }
            } else if matches!(first.clip.content, ClipContent::Adjustment { .. }) {
                if let Some(layer) = self.adjustment_for(project, first.clip, None, t_us, k, out_w, out_h) {
                    draws.push(Draw::Adjustment(layer));
                }
            } else if let Some(layer) = self.layer_for(project, first, t_us, k, wait, playing, stop)? {
                // The blurred copy would bring back the screen a key took out, or what is around an object.
                if track.id == crate::edit::MAIN_TRACK
                    && canvas.background_blur > 0.0
                    && layer.key.is_none()
                    && !unfilled(&layer)
                {
                    draws.push(Draw::Layer(self.background(
                        &layer,
                        Crop::visible(shown_at(first.clip, t_us).crop),
                        canvas.background_blur,
                        out_w,
                        out_h,
                        &mut blur_used,
                    )));
                }
                if track.id == crate::edit::MAIN_TRACK && canvas.background_blur <= 0.0 {
                    draws.extend(room_around(&layer, out_w, out_h).map(Draw::Layer));
                }
                let held = crate::graphics::holds_person(first.clip);
                let mut person = if (layer.three.is_some() || layer.fields.is_some())
                    && (held || crate::graphics::behind_person(first.clip))
                {
                    self.person_in_front(project, held, t_us, k, wait, playing, stop)?
                } else {
                    None
                };
                let mut layer = layer;
                if let Some(fields) = &mut layer.fields {
                    let fields = Arc::make_mut(fields);
                    // The texture leaves the speaker out: their head would show in the fields as a ghost.
                    let outline = person.as_ref().and_then(|p| p.matte.as_ref()?.alpha.clone());
                    if fields.overhang < 1.0 || footage_hidden(project, first.clip, t_us) {
                        person = None;
                    } else {
                        let alone = person.is_none() && !fields.faceless;
                        fields.raise_room(if alone { 1.0 } else { near_transition(project, t_us) });
                        if fields.faceless {
                            person = None;
                        }
                    }
                    let soft = if fields.close > 0.42 { 2 } else { 1 };
                    if let Some((ground, corners)) =
                        self.ground(project, soft, outline.as_ref(), t_us, k, wait, playing, stop, &mut blur_used)?
                    {
                        fields.ground = Some(ground);
                        fields.footage =
                            (canvas.background_blur <= 0.0).then(|| corners.map(|corner| corner.map(|v| v / k)));
                    }
                }
                if held || layer.fields.is_some() {
                    layer.person = person.take().map(Box::new);
                }
                draws.push(Draw::Layer(layer));
                draws.extend(person.map(Draw::Layer));
            }
        }
        // The decoders of this frame stay in use however long another of its layers took to decode.
        let drawn = Instant::now();
        for ((clip_id, _), worker) in &mut self.workers {
            if self.needed.contains(clip_id) {
                worker.last_used = drawn;
            }
        }
        if playing {
            self.prefetch(project, t_us, self.read_scale(project, k));
        }
        self.blurred.retain(|key, _| blur_used.contains(key));
        let behind_used: Vec<(usize, usize)> = draws
            .iter()
            .flat_map(layers_of)
            .filter_map(|layer| {
                let matte = layer.matte.as_ref().filter(|m| matches!(m.fill, Fill::Footage(_)))?;
                Some((Arc::as_ptr(&layer.image.data) as usize, Arc::as_ptr(&matte.alpha.as_ref()?.data) as usize))
            })
            .collect();
        self.behind.retain(|key, _| behind_used.contains(&(key.0.0, key.0.1)));
        let drawn: HashSet<usize> =
            draws.iter().flat_map(layers_of).map(|layer| Arc::as_ptr(&layer.image.data) as usize).collect();
        self.eye_fixed.retain(|_, [_, fixed]| drawn.contains(&(Arc::as_ptr(&fixed.data) as usize)));
        Ok(draws)
    }

    /// Decoders of removed or relinked clips go at once, others after idling. Runs before drawing,
    /// so a frame that fails on unreadable media still releases them.
    fn drop_stale_workers(&mut self, project: &Project) {
        if self.workers.is_empty() {
            return;
        }
        let copies = &mut self.copies;
        let current: HashSet<(&str, String)> = project
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|c| Some((c, project.clip_asset(c)?)))
            .flat_map(|(c, asset)| {
                let copy = copies.as_mut().and_then(|copies| copies.find(project, c, asset));
                [Some(asset.path.clone()), copy.map(|copy| copy.id())]
                    .into_iter()
                    .flatten()
                    .map(|path| (c.id.as_str(), path))
            })
            .collect();
        let stale: Vec<VideoWorker> = self
            .workers
            .extract_if(|(clip_id, path), w| {
                w.last_used.elapsed() >= IDLE_WORKER || !current.contains(&(clip_id.as_str(), path.clone()))
            })
            .map(|(_, worker)| worker)
            .collect();
        // One stuck reading a file that stopped answering takes seconds to let go; the frame does not wait for it.
        if !stale.is_empty() {
            std::thread::Builder::new().name("video-decode-end".into()).spawn(move || drop(stale)).ok();
        }
    }

    /// The blurred copy of `layer` behind it, of the part of it `rect` its own crop leaves. An entry or exit that uncovers
    /// the layer brings the copy in as much as it shows of it, rather than moving it along.
    fn background(
        &mut self,
        layer: &Layer,
        rect: [f32; 4],
        strength: f32,
        w: u32,
        h: u32,
        used: &mut Vec<(usize, usize)>,
    ) -> Layer {
        let radius = (1.0 + strength.clamp(0.0, 1.0) * (BACKGROUND_MAX_RADIUS - 1.0)).round() as usize;
        let key = (Arc::as_ptr(&layer.image.data) as usize, radius);
        used.push(key);
        let image = self
            .blurred
            .entry(key)
            .or_insert_with(|| (layer.image.clone(), small_image(&layer.image, radius)))
            .1
            .clone();
        let (iw, ih) =
            if layer.uv_rotation % 180 == 90 { (image.height, image.width) } else { (image.width, image.height) };
        // A cropped layer's visible part covers the canvas, so nothing cut off shows behind it.
        let area = |[left, top, right, bottom]: [f32; 4]| (right - left) * (bottom - top);
        let uncovered = layer.mask.map_or(1.0, |mask| area(mask.rect) / area(rect).max(1e-6)).min(1.0);
        let (sw, sh) = (iw as f32 * (rect[2] - rect[0]), ih as f32 * (rect[3] - rect[1]));
        let cover = (w as f32 / sw).max(h as f32 / sh);
        let size = (iw as f32 * cover, ih as f32 * cover);
        // The whole picture moves so the middle of the visible part sits in the middle of the canvas.
        let offset = Transform {
            x: (0.5 - (rect[0] + rect[2]) / 2.0) * size.0 / w as f32,
            y: (0.5 - (rect[1] + rect[3]) / 2.0) * size.1 / h as f32,
            ..Transform::default()
        };
        let mask = (rect != WHOLE).then_some(Mask::plain(rect, 0.0));
        Layer {
            image,
            corners: quad(&offset, size, w as f32, h as f32, 1.0),
            uv_rotation: layer.uv_rotation,
            mirror: layer.mirror,
            warp: layer.warp,
            opacity: layer.opacity * uncovered,
            adjust: layer.adjust,
            blur: 0.0,
            clip: layer.clip,
            reveal: layer.reveal,
            transfer: layer.transfer,
            mask,
            shape_masks: Default::default(),
            matte: None,
            key: None,
            effects: Vec::new(),
            color: layer.color.clone(),
            vector: None,
            person: None,
            fields: None,
            three: None,
        }
    }

    /// Output pixels per canvas pixel that video is read for in a frame drawn at `k` of them.
    fn read_scale(&self, project: &Project, k: f32) -> f32 {
        self.simpler.map_or(k, |simpler| simpler.whole_width as f32 / project.canvas.width.max(1) as f32)
    }

    fn prefetch(&mut self, project: &Project, t_us: i64, k: f32) {
        let reverse = self.reverse;
        for (clip, first) in project.tracks.iter().flat_map(|track| upcoming(track, t_us, reverse)) {
            let pictured = |a: &&Asset| a.kind != AssetKind::Audio && a.width > 0 && a.height > 0;
            let Some(asset) = project.clip_asset(clip).filter(pictured) else { continue };
            let steadied = self.camera(project, clip).map_or(1.0, |camera| camera.zoom());
            let copy = self.copy(project, clip, asset);
            let side = self.gpu.max_texture_dimension();
            let size = decode_resolution(project, clip, asset, k, side, steadied, copy.is_some());
            let backward = crate::retime::Retime::of(clip).is_some_and(|map| map.reverse()) != reverse;
            let coded = self.coded.contains(&clip.id);
            let worker = self.worker(&clip.id, &asset.path, copy.as_ref(), false);
            worker.give_coded(coded);
            worker.get(source_time(clip, first).min((asset.duration_us - 1).max(0)), size, false, None, backward).ok();
        }
    }

    /// The clip's decoder. A clip without one takes over the most recently used decoder of the same
    /// file that no needed clip uses, so a file cut into many pieces does not open one per piece,
    /// and the next piece usually continues where the previous one stopped.
    /// A decoder reads the file's proxy once there is one. One made before switches only when `switch`
    /// (a paused frame): a new decoder has no frame ready at once, so playback would miss the clip.
    /// One that reads the enhanced copy is a decoder of its own.
    fn worker(&mut self, clip_id: &str, path: &str, copy: Option<&Enhanced>, switch: bool) -> &mut VideoWorker {
        let copied = copy.map(Enhanced::id);
        let path = copied.as_deref().unwrap_or(path);
        let key = (clip_id.to_owned(), path.to_owned());
        let proxies = self.proxies.as_deref().filter(|_| copy.is_none());
        let proxy = proxies.and_then(|dir| crate::proxy::ready(dir, Path::new(path)));
        // Only the preview reads proxies, and it jumps around; export reads straight through.
        let preview = self.proxies.is_some();
        let (hdr, exports) = (self.gpu.is_hdr(), self.exports);
        let spawn = |proxy: Option<PathBuf>| match proxy {
            _ if copy.is_some() => VideoWorker::spawn_enhanced(copy.unwrap().clone()),
            Some(proxy) => VideoWorker::spawn_proxy(proxy),
            None if preview => VideoWorker::spawn_for_seeking(PathBuf::from(path)),
            None if exports => VideoWorker::spawn_for_export(PathBuf::from(path), hdr),
            None if hdr => VideoWorker::spawn_deep(PathBuf::from(path)),
            None => VideoWorker::spawn(PathBuf::from(path)),
        };
        if !self.workers.contains_key(&key) {
            let idle = self
                .workers
                .iter()
                .filter(|((id, p), _)| p == path && !self.needed.contains(id))
                .max_by_key(|(_, w)| w.last_used)
                .map(|(k, _)| k.clone());
            let worker = match idle {
                Some(idle) => self.workers.remove(&idle).unwrap(),
                None => spawn(proxy.clone()),
            };
            self.workers.insert(key.clone(), worker);
        }
        let worker = self.workers.get_mut(&key).unwrap();
        if switch && worker.proxy != proxy {
            let old = std::mem::replace(worker, spawn(proxy));
            // Its thread may be in the middle of a long seek in the original; the frame does not wait for it.
            std::thread::Builder::new().name("video-decode-end".into()).spawn(move || drop(old)).ok();
        }
        worker
    }

    /// What the adjustment layer `clip` does to the picture drawn below it at `t_us`, as a layer covering the output
    /// that the GPU draws from that picture; `None` while it changes nothing.
    #[allow(clippy::too_many_arguments)]
    fn adjustment_for(
        &mut self,
        project: &Project,
        clip: &Clip,
        transition: Option<Effect>,
        t_us: i64,
        k: f32,
        w: u32,
        h: u32,
    ) -> Option<Layer> {
        let ClipContent::Adjustment { adjust, lut } = &clip.content else { return None };
        let opacity = transform_at(clip, t_us).0.opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return None;
        }
        let canvas = (project.canvas.width as f32, project.canvas.height as f32);
        let effects = self.effect_passes(
            clip,
            transition,
            canvas,
            [0.0, 0.0, 1.0, 1.0],
            1.0,
            [k, self.read_scale(project, k)],
            t_us,
        );
        let color = ClipColor { log: None, lut: self.lut(lut) };
        if *adjust == Adjust::default() && color.lut.is_none() && effects.is_empty() {
            return None;
        }
        let mut layer = solid(&self.solids[0], w, h);
        (layer.opacity, layer.adjust, layer.effects, layer.color) = (opacity, *adjust, effects, color);
        Some(layer)
    }

    /// The picture of the main footage at `t_us`, small, blurred and upright, for the texture of colour fields, and the
    /// corners of the footage on the output.
    #[allow(clippy::too_many_arguments)]
    fn ground(
        &mut self,
        project: &Project,
        soft: usize,
        outline: Option<&Image>,
        t_us: i64,
        k: f32,
        wait: Wait,
        playing: bool,
        stop: &AtomicBool,
        used: &mut Vec<(usize, usize)>,
    ) -> Result<Option<(Image, Quad)>> {
        let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
        let Some(shown) = main.and_then(|main| visible_clips(main, t_us).next()) else { return Ok(None) };
        let Some(asset) = project.clip_asset(shown.clip) else { return Ok(None) };
        let mut clip = shown.clip.clone();
        if let ClipContent::Media { background, cutout, .. } = &mut clip.content {
            *background = Background::None;
            *cutout = Cutout::None;
        }
        let visible = VisibleClip { clip: &clip, transition: None };
        let Some(layer) = self.layer_for(project, visible, t_us, k, wait, playing, stop)? else { return Ok(None) };
        let key = (Arc::as_ptr(&layer.image.data) as usize, GROUND - soft - 8 * usize::from(outline.is_some()));
        used.push(key);
        let kept = self.blurred.entry(key).or_insert_with(|| {
            let small = shrink_blur(&layer.image, GROUND_SIZE, soft, 1.0, outline, 2);
            let small = match outline {
                Some(outline) => without_speaker(&small, &layer.image, outline),
                None => small,
            };
            let (data, width, height) = orient(&small.data, small.width, small.height, asset);
            (layer.image.clone(), Image::new(width, height, Arc::new(data)))
        });
        Ok(Some((kept.1.clone(), layer.corners)))
    }

    /// The person of the main footage cut out of it, to draw again over a 3D scene they stand in front of; `None`
    /// during a transition, where nobody was found, and while their outline is not made, when the renderer may.
    #[allow(clippy::too_many_arguments)]
    fn person_in_front(
        &mut self,
        project: &Project,
        held: bool,
        t_us: i64,
        k: f32,
        wait: Wait,
        playing: bool,
        stop: &AtomicBool,
    ) -> Result<Option<Layer>> {
        // What only looks at the timeline, such as the search for covered faces, reads no outlines and waits for none.
        if self.mattes.is_none() {
            return Ok(None);
        }
        let Some(main) = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK) else { return Ok(None) };
        let Some(shown) = visible_clips(main, t_us).next().filter(|v| v.transition.is_none()) else { return Ok(None) };
        let mut clip = shown.clip.clone();
        let ClipContent::Media { background, chroma_key, cutout, .. } = &mut clip.content else { return Ok(None) };
        let fall = falloff(background);
        if Key::of(chroma_key).is_none() {
            *background = Background::Color { color: "#00000000".into() };
        }
        self.in_front = matches!(cutout, Cutout::Object { remove: true, .. }) && Key::of(chroma_key).is_none();
        self.holding = held;
        let layer =
            self.layer_for(project, VisibleClip { clip: &clip, transition: None }, t_us, k, wait, playing, stop);
        (self.holding, self.in_front) = (false, false);
        Ok(layer?.filter(|layer| layer.matte.is_some() || layer.key.is_some()).map(|mut layer| {
            if let Some(matte) = layer.matte.as_mut().filter(|_| layer.key.is_none()) {
                matte.falloff = fall;
            }
            layer
        }))
    }

    #[allow(clippy::too_many_arguments)]
    fn layer_for(
        &mut self,
        project: &Project,
        visible: VisibleClip,
        t_us: i64,
        k: f32,
        wait: Wait,
        playing: bool,
        stop: &AtomicBool,
    ) -> Result<Option<Layer>> {
        let clip = visible.clip;
        let Some(place) = placement(project, visible, t_us, k, &mut self.text) else { return Ok(None) };
        let mut corners = placement_quad(project, &place, k);
        let Placement { pose: Pose { transform, blur, .. }, size, text } = place;
        let mut matte = None;
        let mut warp = None;
        let mut effects = Vec::new();
        let mut color = ClipColor::default();
        let mut vector = None;
        let mut three = None;
        let mut fields = None;
        let mut key = None;
        let (image, (rotation, mirror), adjust, transfer) = match &clip.content {
            ClipContent::Media { asset_id, adjust, background, eye_contact, log, lut, chroma_key, cutout, .. } => {
                let Some(asset) = project.asset(asset_id) else { return Ok(None) };
                // A stable conversion size avoids flushing the decoder queue on every animation frame.
                let camera = self.camera(project, clip);
                let steadied = camera.as_ref().map_or(1.0, Camera::zoom);
                let side = self.gpu.max_texture_dimension();
                let read_k = self.read_scale(project, k);
                let decoded = |enhanced| decode_resolution(project, clip, asset, read_k, side, steadied, enhanced);
                let source_t = if asset.kind == AssetKind::Image {
                    0
                } else {
                    source_time(clip, t_us).min((asset.duration_us - 1).max(0))
                };
                let backward = crate::retime::Retime::of(clip).is_some_and(|map| map.reverse()) != self.reverse;
                let patience = match wait {
                    Wait::Ready => None,
                    Wait::Exact => Some(Patience { stop, within: None }),
                    Wait::Within(within) => Some(Patience { stop, within: Some(within) }),
                };
                let mut copy = self.copy(project, clip, asset);
                if copy.is_some() && patience.is_none() {
                    let size = decoded(true);
                    let worker = self.worker(&clip.id, &asset.path, copy.as_ref(), false);
                    // Made while the clip plays, the copy takes over once its decoder has a picture.
                    if !matches!(worker.get(source_t, size, playing, None, backward), Ok(Some(_))) {
                        copy = None;
                    }
                }
                let size_read = decoded(copy.is_some());
                let coded = self.coded.contains(&clip.id);
                let worker = self.worker(&clip.id, &asset.path, copy.as_ref(), patience.is_some());
                worker.give_coded(coded);
                let got = worker.get(source_t, size_read, playing, patience, backward);
                if patience.is_some()
                    && let Some(error) = worker.error()
                {
                    if matches!(self.mattes, Some((_, Pending::Original))) {
                        return Ok(None);
                    }
                    bail!("Cannot decode {}: {error}", asset.path);
                }
                let frame = match got {
                    Ok(frame) => frame,
                    Err(Missed::Stopped) => bail!("CANCELLED: stopped while {} was decoding", asset.name),
                    Err(Missed::Pending) => return Err(FramePending.into()),
                    Err(Missed::Stalled) => {
                        return Err(DecodeStalled(format!(
                            "{} stopped decoding at {:.2} s: no picture came for {} s. If the file is on an external, \
                             network or cloud drive, copy it to this computer, then try again.",
                            asset.name,
                            source_t as f64 / 1e6,
                            STALL.as_secs()
                        ))
                        .into());
                    }
                };
                if playing && !worker.exact {
                    self.late_layers += 1;
                }
                let Some(mut frame) = frame else { return Ok(None) };
                match &camera {
                    Some(Camera::Missing) if !matches!(self.mattes, Some((_, Pending::Original))) => {
                        bail!("MOTION_MISSING: the camera motion in {} is not measured yet", asset.name)
                    }
                    Some(camera) => warp = camera.warp(frame.t_us).map(|warp| warp.flipped(clip.flips())),
                    None => {}
                }
                if *eye_contact && asset.kind == AssetKind::Video {
                    frame = self.eyes_for(asset, source_t, frame)?;
                }
                let picking = self.unkeyed.as_ref().is_some_and(|whole| whole.clip_id == clip.id);
                if !picking {
                    key = Key::of(chroma_key);
                }
                if picking {
                    // Masks lie on the steady picture; a colour or an object is looked for in the recorded one.
                    warp = warp.filter(|_| self.unkeyed.as_ref().is_some_and(|whole| whole.steady));
                } else if !cutout.is_none() && !self.in_front {
                    // A key takes out what Blur would blur.
                    let background = if key.is_some() && matches!(background, Background::Blur { .. }) {
                        &Background::None
                    } else {
                        background
                    };
                    matte = self.object_for(project, asset, source_t, &frame, (cutout, background), size)?;
                } else if key.is_some() {
                    let fill = self.fill_for(project, asset, background, size)?;
                    matte = fill.map(|fill| Box::new(Matte { alpha: None, fill, falloff: 0.0 }));
                } else if !background.is_none() && Key::of(chroma_key).is_none() {
                    matte = self.matte_for(project, asset, source_t, &frame, background, size)?;
                    if self.in_front
                        && let Some(person) = &mut matte
                    {
                        // The person comes back in front of a graphic without the object taken out of the clip.
                        let Some(kept) = self.kept_of(asset, cutout, source_t, &frame)? else { return Ok(None) };
                        person.alpha = person.alpha.as_ref().map(|person| crate::object::both(person, &kept));
                    }
                }
                let image = Image { texels: frame.texels, ..Image::new(frame.width, frame.height, frame.data) };
                let glitch = visible.transition.and_then(transition_glitch);
                let on_canvas = frame_on(project, clip, size, t_us);
                effects = self.effect_passes(clip, glitch, size, on_canvas, transform.scale, [k, read_k], t_us);
                color = ClipColor { log: color::log_conversion(*log), lut: self.lut(lut) };
                // A log profile says how the picture encodes light, whatever its file's metadata claims.
                let transfer = if log.is_none() { frame.transfer } else { Transfer::Sdr };
                (image, flipped_orientation((asset.rotation, asset.mirror), clip.flips()), *adjust, transfer)
            }
            ClipContent::Text { .. } => {
                let Some(text) = text else { return Ok(None) };
                (text, (0, false), Adjust::default(), Transfer::Sdr)
            }
            ClipContent::Graphic { .. } if crate::graphics::has_fields(clip) => {
                let Some(frame) = crate::graphics::fields_at(project, clip, t_us, k) else { return Ok(None) };
                fields = Some(Arc::new(frame));
                let (w, h) = (project.canvas.width as f32 * k, project.canvas.height as f32 * k);
                corners = [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]];
                (self.solids[0].clone(), (0, false), Adjust::default(), Transfer::Sdr)
            }
            ClipContent::Graphic { scene, .. } => {
                let scale = graphic_scale(k * transform.scale, size, self.gpu.max_texture_dimension());
                let image = if crate::graphics::has_three(clip) {
                    let name = format!("the 3D part of {}", crate::graphics::name(scene));
                    let key = plugin_effects::seed(&format!("{name}{scene}")) as u64;
                    // Paused, a scene too slow to play at all is still drawn, however long it takes.
                    let resting = self.three_rest.contains(&key);
                    let live = (playing || self.simpler.is_some() && !resting) && !matches!(wait, Wait::Exact);
                    let (samples, detail, shadow_side) =
                        if live { THREE_PLAYING[self.three_level] } else { THREE_STILL };
                    self.three_live = live;
                    let Some(mut frame) = crate::graphics::three_at(project, clip, t_us, scale, samples) else {
                        return Ok(None);
                    };
                    (frame.detail, frame.shadow_side) = (detail, shadow_side);
                    let rests = live && resting;
                    let stopped =
                        plugin_effects::broken(key).or_else(|| plugin_effects::slow(key).filter(|_| !self.waits));
                    let ready = match &stopped {
                        Some(_) => Err(String::new()),
                        None if rests => Err(String::new()),
                        None => self.gpu.prepare_three(&frame),
                    };
                    match ready {
                        Ok(()) => {
                            self.frame_effects.push((key, name, THREE.into()));
                            three = Some(Arc::new(frame));
                            self.solids[0].clone()
                        }
                        Err(why) => {
                            if !why.is_empty() {
                                plugin_effects::mark_broken(key, &why);
                            }
                            if !why.is_empty() || stopped.is_some() {
                                self.skip(name);
                            }
                            // The flat part still says what the graphic is about.
                            let Some((image, [x, y, w, h])) = frame.overlay else { return Ok(None) };
                            corners = sub_quad(&corners, [x, y, x + w, y + h]);
                            image
                        }
                    }
                } else {
                    let Some(image) = crate::graphics::picture(project, clip, t_us, scale) else { return Ok(None) };
                    image
                };
                (image, (0, false), Adjust::default(), Transfer::Sdr)
            }
            ClipContent::Shape { kind, style, .. } => {
                let style = style.bounded(*kind, &project.canvas);
                vector = Some(Vector {
                    kind: *kind,
                    fill: style.fill.as_deref().map_or([0.0; 4], parse_color),
                    stroke: parse_color(&style.stroke_color),
                    stroke_width: style.stroke_width * k,
                    radius: style.radius,
                });
                (self.solids[0].clone(), (0, false), Adjust::default(), Transfer::Sdr)
            }
            ClipContent::Adjustment { .. } => return Ok(None),
        };
        let mut layer = Layer {
            image,
            corners,
            uv_rotation: rotation,
            mirror,
            warp,
            opacity: transform.opacity,
            adjust,
            blur: 0.0,
            clip: None,
            reveal: None,
            transfer,
            mask: layer_mask(project, clip, &transform, k),
            shape_masks: if self.unkeyed.as_ref().is_some_and(|whole| whole.clip_id == clip.id) {
                Default::default()
            } else {
                transform.masks.clone()
            },
            matte,
            effects,
            color,
            vector,
            person: None,
            fields,
            three,
            key,
        };
        // Under the picture, a shadow would darken the track below wherever the key took the screen out, or around an
        // object.
        if (layer.key.is_some() && layer.matte.is_none() || unfilled(&layer))
            && let Some(mask) = &mut layer.mask
        {
            mask.shadow = 0.0;
        }
        // A shape is drawn, not sampled, so there is no picture to blur and it only fades.
        if layer.vector.is_none() {
            layer.blur = blur * long_side(&layer);
        }
        Ok(Some(layer))
    }

    /// The clip's LUT from the LUT library, read again only when its file changes; `None` draws the clip without
    /// it while the file is missing or broken, as `color::missing_luts` reports.
    fn lut(&mut self, lut: &Lut) -> Option<(Arc<Lut3d>, f32)> {
        let Lut::File { id, strength, .. } = lut else { return None };
        let file = self.luts.as_deref().and_then(|dir| color::lut_file(dir, id))?;
        let stamp = std::fs::metadata(&file).ok().map(|m| (m.len(), m.modified().ok()));
        let loaded = match self.lut_files.get(id).filter(|(was, _)| *was == stamp) {
            Some((_, loaded)) => loaded.clone(),
            None => {
                let loaded = stamp.and_then(|_| match color::read_cube(&file) {
                    Ok(lut) => Some(Arc::new(lut)),
                    Err(why) => {
                        log::warn!("Drawing without the LUT {id}: {why}");
                        None
                    }
                });
                self.lut_files.insert(id.clone(), (stamp, loaded.clone()));
                loaded
            }
        };
        loaded.map(|lut| (lut, strength.clamp(0.0, 1.0)))
    }

    /// The enhanced copy the clip shows, once it is made.
    fn copy(&mut self, project: &Project, clip: &Clip, asset: &Asset) -> Option<Enhanced> {
        self.copies.as_mut().and_then(|copies| copies.find(project, clip, asset))
    }

    /// The steady camera of a stabilized clip; `None` for one shown as recorded.
    fn camera(&mut self, project: &Project, clip: &Clip) -> Option<Camera> {
        match &mut self.cameras {
            Some(cameras) => cameras.find(project, clip),
            None => crate::stabilize::is_on(clip).then_some(Camera::Missing),
        }
    }

    /// `frame` with its eyes turned back towards the lens (`crate::eyes`); as recorded while they are not measured,
    /// when the renderer may.
    fn eyes_for(&mut self, asset: &Asset, source_t: i64, frame: RgbaFrame) -> Result<RgbaFrame> {
        let found = self.eyes.as_mut().map_or(Found::Missing, |eyes| eyes.find(&asset.path, source_t, frame.t_us));
        let eyes = match found {
            Found::Eyes(eyes) => eyes,
            Found::Nothing => return Ok(frame),
            Found::Missing if matches!(self.mattes, Some((_, Pending::Original))) => return Ok(frame),
            Found::Missing => bail!(
                "EYES_MISSING: the eyes in {} at {:.2} s are not measured yet",
                asset.name,
                frame.t_us as f64 / 1e6
            ),
        };
        let Some(moves) = eyes.moves() else { return Ok(frame) };
        let key = (Arc::as_ptr(&frame.data) as usize, moves);
        if let Some([_, fixed]) = self.eye_fixed.get(&key) {
            return Ok(fixed.clone());
        }
        let fixed = crate::eyes::correct(&frame, &eyes, asset.rotation, asset.mirror);
        self.eye_fixed.insert(key, [frame, fixed.clone()]);
        Ok(fixed)
    }

    /// The person of `frame` and what shows behind them, for a layer of upright `size`; `None` draws the frame as
    /// recorded, when no person is in the file, or while its matte is not made, when the renderer may.
    fn matte_for(
        &mut self,
        project: &Project,
        asset: &Asset,
        source_t: i64,
        frame: &RgbaFrame,
        background: &Background,
        size: (f32, f32),
    ) -> Result<Option<Box<Matte>>> {
        if self.mattes.as_ref().is_some_and(|(mattes, _)| mattes.nobody(&asset.path)) {
            return Ok(None);
        }
        let original = matches!(self.mattes, Some((_, Pending::Original)));
        let alpha = self.mattes.as_mut().and_then(|(mattes, _)| mattes.alpha(&asset.path, source_t, frame.t_us));
        let Some(alpha) = alpha else {
            if original {
                return Ok(None);
            }
            bail!(
                "MATTE_MISSING: the person's outline in {} at {:.2} s is not prepared yet",
                asset.name,
                frame.t_us as f64 / 1e6
            );
        };
        let alpha = match &mut self.mattes {
            Some((mattes, _)) if self.holding => mattes.with_held(&asset.path, frame.t_us, &alpha),
            _ => alpha,
        };
        let fill = self.fill_behind(project, asset, frame, &alpha, background, size)?;
        Ok(fill.map(|fill| Box::new(Matte { alpha: Some(alpha), fill, falloff: falloff(background) })))
    }

    /// What shows of `background` around the part of `frame` that `alpha` keeps.
    fn fill_behind(
        &mut self,
        project: &Project,
        asset: &Asset,
        frame: &RgbaFrame,
        alpha: &Image,
        background: &Background,
        size: (f32, f32),
    ) -> Result<Option<Fill>> {
        Ok(match background {
            Background::Blur { strength, dim, tint } => {
                let radius = (1.0 + strength.clamp(0.0, 1.0) * (BEHIND_MAX_RADIUS - 1.0)).round() as usize;
                let key = (Arc::as_ptr(&frame.data) as usize, Arc::as_ptr(&alpha.data) as usize, radius);
                let dim = if dim.is_finite() { dim.clamp(0.0, 1.0) } else { 0.0 };
                let light = parse_color(tint.as_deref().unwrap_or(ROOM_LIGHT));
                let key = (key, dim.to_bits(), light.map(f32::to_bits));
                let image = Image { texels: frame.texels, ..Image::new(frame.width, frame.height, frame.data.clone()) };
                let behind = self.behind.entry(key).or_insert_with(|| {
                    (image.clone(), alpha.clone(), dimmed(behind_person(&image, alpha, radius), dim, light))
                });
                Some(Fill::Footage(behind.2.clone()))
            }
            Background::None | Background::Color { .. } | Background::Image { .. } => {
                self.fill_for(project, asset, background, size)?
            }
        })
    }

    /// What of `frame` stays under the clip's cutout; `None` while its outline is not made, when the renderer may.
    fn kept_of(&mut self, asset: &Asset, cutout: &Cutout, source_t: i64, frame: &RgbaFrame) -> Result<Option<Image>> {
        let shown = self.objects.as_mut().map_or(Shown::Missing, |o| o.shown(asset, cutout, source_t, frame.t_us));
        Ok(match shown {
            Shown::Kept(alpha) => Some(alpha),
            Shown::Gone => {
                let remove = matches!(cutout, Cutout::Object { remove: true, .. });
                Some(self.solids[if remove { 2 } else { 0 }].clone())
            }
            Shown::Missing if matches!(self.mattes, Some((_, Pending::Original))) => None,
            Shown::Missing => bail!(
                "OBJECT_MISSING: the object in {} at {:.2} s is not followed yet",
                asset.name,
                frame.t_us as f64 / 1e6
            ),
        })
    }

    /// The object of `frame`, or the rest of it, and what shows in place of what is gone: the clip's background, or
    /// nothing. `None` draws the frame as recorded while the outline is not made, when the renderer may.
    fn object_for(
        &mut self,
        project: &Project,
        asset: &Asset,
        source_t: i64,
        frame: &RgbaFrame,
        (cutout, background): (&Cutout, &Background),
        size: (f32, f32),
    ) -> Result<Option<Box<Matte>>> {
        let Some(alpha) = self.kept_of(asset, cutout, source_t, frame)? else { return Ok(None) };
        let fill = self.fill_behind(project, asset, frame, &alpha, background, size)?;
        let fill = fill.unwrap_or(Fill::Color([0.0; 4]));
        Ok(Some(Box::new(Matte { alpha: Some(alpha), fill, falloff: falloff(background) })))
    }

    /// The colour or image picked to show behind the subject of a layer of upright `size`; `None` for the others.
    fn fill_for(
        &mut self,
        project: &Project,
        asset: &Asset,
        background: &Background,
        size: (f32, f32),
    ) -> Result<Option<Fill>> {
        Ok(match background {
            Background::None | Background::Blur { .. } => None,
            Background::Color { color } => Some(Fill::Color(parse_color(color))),
            Background::Image { asset_id } => {
                let picture = project.asset(asset_id).and_then(|picture| self.picture(picture));
                match picture {
                    // Covers the whole layer, so a crop or a move of the crop does not move the picture.
                    Some(image) => {
                        let (layer, picture) = (size.0 / size.1.max(1e-3), image.width as f32 / image.height as f32);
                        let scale = if picture > layer { [layer / picture, 1.0] } else { [1.0, picture / layer] };
                        Some(Fill::Picture { image, scale })
                    }
                    None if matches!(self.mattes, Some((_, Pending::Original))) => {
                        Some(Fill::Color(parse_color(&project.canvas.background)))
                    }
                    None => bail!("Cannot decode the background image of {}", asset.name),
                }
            }
        })
    }

    /// Forgets the decoded images `project` no longer shows behind a person or on a cover. The images on covers stay
    /// while a frame is drawn, so choosing another frame for a cover does not decode them again.
    pub(crate) fn keep_pictures(&mut self, project: &Project) {
        if self.pictures.is_empty() {
            return;
        }
        let backgrounds = project.tracks.iter().flat_map(|t| &t.clips).filter_map(|c| match &c.content {
            ClipContent::Media { background: Background::Image { asset_id }, .. } => Some(asset_id),
            _ => None,
        });
        let overlays = project.thumbnails.iter().flat_map(|t| &t.overlays).map(|o| &o.asset_id);
        let shown: HashSet<String> =
            backgrounds.chain(overlays).filter_map(|id| project.asset(id)).map(|a| file_key(&a.path)).collect();
        self.pictures.retain(|key, _| shown.contains(key));
    }

    /// A background image or one on a cover, upright, at most `PICTURE_MAX_SIDE` pixels on its longer side, its
    /// transparency kept; decoded once.
    pub(crate) fn picture(&mut self, asset: &Asset) -> Option<Image> {
        let key = file_key(&asset.path);
        if let Some(image) = self.pictures.get(&key) {
            return Some(image.clone());
        }
        match decode_picture(asset, PICTURE_MAX_SIDE) {
            Ok(image) => {
                self.pictures.insert(key, image.clone());
                Some(image)
            }
            Err(error) => {
                log::warn!("Cannot decode the image {}: {error:#}", asset.path);
                None
            }
        }
    }
}

/// The image file of `asset` upright, at most `max_side` pixels on its longer side, its transparency kept.
pub(crate) fn decode_picture(asset: &Asset, max_side: u32) -> Result<Image> {
    let mut decoder = VideoDecoder::open(Path::new(&asset.path))?;
    let (t, f) = decoder.next_frame()?.ok_or_else(|| anyhow::anyhow!("no picture"))?;
    let long = f.width().max(f.height());
    let alpha = f
        .format()
        .descriptor()
        .is_some_and(|d| unsafe { (*d.as_ptr()).flags } & ffmpeg_next::ffi::AV_PIX_FMT_FLAG_ALPHA as u64 != 0);
    let pixels = f.width() as u64 * f.height() as u64;
    let frame = if alpha && long > max_side && pixels <= ALPHA_SHRINK_MAX_PIXELS {
        // Scaled as straight colour, a transparent edge would turn dark; averaged by alpha, as covers shrink.
        let full = decoder.convert(&f, t, f.width(), f.height())?;
        let full = Image::new(full.width, full.height, full.data);
        crate::thumbnail::shrink(&full, long.div_ceil(max_side) as usize)
    } else {
        let k = (max_side as f32 / long as f32).min(1.0);
        let size = ((f.width() as f32 * k).round() as u32, (f.height() as f32 * k).round() as u32);
        let frame = decoder.convert(&f, t, size.0, size.1)?;
        Image::new(frame.width, frame.height, frame.data)
    };
    let (data, width, height) = orient(&frame.data, frame.width, frame.height, asset);
    Ok(Image::new(width, height, Arc::new(data)))
}

/// Words of a 3D scene that lie on the speaker's head or right against it.
#[derive(Debug, serde::Serialize)]
pub struct OnHead {
    pub clip_id: String,
    pub node: String,
    pub time_us: i64,
    pub message: String,
}

/// Words of the 3D scenes shown at `times` that touch the speaker's head, each once, as far as the outlines in
/// `cache_dir` tell where the head is.
pub fn on_heads(project: &Project, cache_dir: &Path, times: &[i64]) -> Vec<OnHead> {
    let (mut mattes, mut text) = (Mattes::new(cache_dir.to_path_buf()), TextRenderer::new());
    let mut out: Vec<OnHead> = Vec::new();
    let canvas = [project.canvas.width as f32, project.canvas.height as f32];
    for &t_us in times {
        let shown = project.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips);
        let scenes: Vec<&Clip> = shown.filter(|c| c.contains(t_us) && crate::graphics::has_three(c)).collect();
        if scenes.is_empty() {
            continue;
        }
        let Some(head) = head_at(project, &mut mattes, &mut text, t_us) else { continue };
        for clip in scenes {
            let words = |t_us: i64| words_and_person(project, clip, t_us);
            let (Some(now), Some(soon)) = (words(t_us), words(t_us + 100_000)) else { continue };
            let head = match now.person {
                Some(at) => at(head),
                None if crate::graphics::holds_person(clip) => continue,
                None if now.panel.is_some_and(|panel| hides(panel, head)) => continue,
                None => head,
            };
            for (node, r) in now.words {
                let still = soon
                    .words
                    .iter()
                    .any(|(name, s)| *name == node && r.iter().zip(s).all(|(a, b)| (a - b).abs() < 0.01));
                let near = ((r[3] - r[1]) * 0.35).clamp(0.008, 0.03);
                let across = r[2].min(head[2]) - r[0].max(head[0]);
                let into = r[3] + near - head[1];
                if !still || across < 0.1 * (head[2] - head[0]) || into <= 0.0 || r[1] > head[3] {
                    continue;
                }
                if out.iter().any(|o| o.clip_id == clip.id && o.node == node) {
                    continue;
                }
                let units = |share: f32| share * canvas[1] / canvas[0].min(canvas[1]) * 10.0;
                let message = if crate::graphics::behind_person(clip) {
                    let covered = r[3] - head[1] - (r[3] - r[1]) * BEHIND_HEAD;
                    if covered <= 0.0 {
                        continue;
                    }
                    format!(
                        "stands so far behind the speaker's head that it is hard to read: move it up by {:.1}, or the \
                         speaker down by {covered:.2} of the frame's height",
                        units(covered)
                    )
                } else {
                    format!(
                        "touches the speaker's head: move it and what it stands on up by {:.1}, or make the speaker \
                         smaller",
                        units(into)
                    )
                };
                out.push(OnHead { clip_id: clip.id.clone(), node, time_us: t_us, message });
            }
        }
    }
    out
}

type OnFrame = [f32; 4];

/// How much of the height of a word behind the speaker their head may cover: it still reads by its upper part.
const BEHIND_HEAD: f32 = 0.45;

/// Whether `panel` covers all of `head` that is on the frame.
fn hides(panel: OnFrame, head: OnFrame) -> bool {
    let head = head.map(|v| v.clamp(0.0, 1.0));
    panel[0] <= head[0] && panel[1] <= head[1] && panel[2] >= head[2] && panel[3] >= head[3]
}

/// Where a scene shows its words and the speaker, as shares of the frame.
struct OnScene<P> {
    words: Vec<(String, OnFrame)>,
    /// Where the scene shows a box of the footage's frame when the speaker stands in it.
    person: Option<P>,
    /// The part of the frame whose footage the scene's own background hides.
    panel: Option<OnFrame>,
}

fn words_and_person(project: &Project, clip: &Clip, t_us: i64) -> Option<OnScene<impl Fn(OnFrame) -> OnFrame + use<>>> {
    let frame = crate::graphics::three_at(project, clip, t_us, 0.05, 1)?;
    let [left, top, wide, high] = frame.view;
    let aspect = project.canvas.width as f32 * wide / (project.canvas.height as f32 * high);
    let place = crate::graphics::three::draw::projection(&frame, aspect);
    let on_frame = move |p: [f32; 3]| place(p).map(|[x, y]| [left + x * wide, top + y * high]);
    let around = |points: &[[f32; 3]]| {
        points.iter().map(|&p| on_frame(p)).try_fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, p| {
            let [x, y] = p?;
            Some([r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)])
        })
    };
    let words = frame.marks.iter().filter(|m| !m.person && m.opacity > 0.5 && !m.corners.is_empty());
    let words = words.filter_map(|m| Some((m.name.clone(), around(&m.corners)?)));
    let words = words.collect();
    let person = frame.marks.iter().find(|m| m.person).and_then(|m| {
        let c: Vec<[f32; 2]> = m.corners.iter().map(|&c| on_frame(c)).collect::<Option<_>>()?;
        let [low, right, _, up]: [[f32; 2]; 4] = c.try_into().ok()?;
        Some(move |r: OnFrame| {
            let at = |x: f32, y: f32| [0, 1].map(|k| low[k] + (right[k] - low[k]) * x + (up[k] - low[k]) * (1.0 - y));
            let ([l, t], [r, b]) = (at(r[0], r[1]), at(r[2], r[3]));
            [l.min(r), t.min(b), l.max(r), t.max(b)]
        })
    });
    let soft = |at_edge: bool, side: f32| if at_edge { 0.0 } else { frame.feather * side };
    let covers = frame.background[3] * frame.opacity > 0.95 && !crate::graphics::behind_person(clip);
    let panel = covers.then(|| {
        let (right, bottom) = (left + wide, top + high);
        [
            left + soft(left <= 0.001, wide),
            top + soft(top <= 0.001, high),
            right - soft(right >= 0.999, wide),
            bottom - soft(bottom >= 0.999, high),
        ]
    });
    Some(OnScene { words, person, panel })
}

/// The top of the head of the person in the main footage at `t_us`, as shares of the frame.
fn head_at(project: &Project, mattes: &mut Mattes, text: &mut TextRenderer, t_us: i64) -> Option<OnFrame> {
    person_top(project, mattes, text, t_us, 0.11)
}

/// The box of the uppermost `share` of the footage's height that shows the person.
fn person_top(
    project: &Project,
    mattes: &mut Mattes,
    text: &mut TextRenderer,
    t_us: i64,
    share: f32,
) -> Option<OnFrame> {
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK)?;
    let visible = visible_clips(main, t_us).next().filter(|v| v.transition.is_none())?;
    let clip = visible.clip;
    let asset = project.clip_asset(clip)?;
    let source_t = if asset.kind == AssetKind::Image { 0 } else { source_time(clip, t_us).min(asset.duration_us - 1) };
    let matte = mattes.alpha(&asset.path, source_t, source_t)?;
    let (rotation, mirror) = flipped_orientation((asset.rotation, asset.mirror), clip.flips());
    let shown = Asset { rotation, mirror, ..asset.clone() };
    let ((w, h), pixels) = crate::matte::upright_pixels((matte.width, matte.height), &shown);
    let place = placement(project, visible, t_us, 1.0, text)?;
    let [cl, ct, cr, cb] = Crop::visible(place.pose.transform.crop);
    let row = |y: u32| {
        let of = &pixels[(y * w) as usize..((y + 1) * w) as usize];
        let is = |&i: &usize| matte.data[i * 4 + 3] > 127;
        Some((of.iter().position(is)?, of.iter().rposition(is)?))
    };
    let top = ((ct * h as f32) as u32..h).find(|&y| row(y).is_some_and(|(a, b)| b - a >= (w / 100).max(2) as usize))?;
    let deep = (top + (h as f32 * share) as u32).min(h - 1);
    let (a, b) = (top..=deep).filter_map(row).reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))?;
    let quad = placement_quad(project, &place, 1.0);
    let at = |x: f32, y: f32| {
        // The quad holds the whole picture; the crop only hides what is beyond it.
        let (u, v) = ((x / w as f32).clamp(cl, cr), (y / h as f32).clamp(ct, cb));
        let k = |c: usize| quad[0][c] + (quad[1][c] - quad[0][c]) * u + (quad[3][c] - quad[0][c]) * v;
        [k(0) / project.canvas.width as f32, k(1) / project.canvas.height as f32]
    };
    let ([l, t], [r, b]) = (at(a as f32, top as f32), at(b as f32 + 1.0, deep as f32 + 1.0));
    Some([l.min(r), t.min(b), l.max(r), t.max(b)])
}

/// How close two looks at a head are to be of one shot: its place as shares of the frame, and its size.
const SHOT_MOVE: f32 = 0.06;
const SHOT_GROWTH: f32 = 1.35;
/// How often a shot is looked for.
const SHOT_LOOK_US: i64 = 500_000;

/// The shots of the main footage in the parts of the timeline `ranges`, each with the speaker's head in it before colour
/// fields move it, as far as the outlines in `cache_dir` tell.
pub fn shots_over(project: &Project, cache_dir: &Path, ranges: &[(i64, i64)]) -> Vec<Shot> {
    let mut project = project.clone();
    for track in &mut project.tracks {
        track.clips.retain(|clip| !crate::graphics::has_fields(clip));
    }
    let (mut mattes, mut text) = (Mattes::new(cache_dir.to_path_buf()), TextRenderer::new());
    let alike = |a: &Option<Head>, b: &Option<Head>| match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            (a.x - b.x).abs() < SHOT_MOVE
                && (a.top - b.top).abs() < SHOT_MOVE
                && (a.height / b.height).max(b.height / a.height) < SHOT_GROWTH
        }
        _ => false,
    };
    let Some(main) = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK) else { return Vec::new() };
    let frame = (project.frame_duration_us().ceil() as i64).max(1);
    let mut shots = Vec::new();
    for clip in &main.clips {
        let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
        for (from, to) in ranges.iter().map(|r| (r.0.max(clip.start_us), r.1.min(clip.end_us()))) {
            let mut look = |t_us: i64| head_in(&project, &mut mattes, &mut text, t_us);
            // The start of the shot, its looks and the time of the last of them.
            type Looks = Vec<(i64, Option<Head>)>;
            let mut now: Option<(i64, Looks, i64)> = None;
            let mut close = |(start, looks, end): (i64, Looks, i64)| {
                let source_us = crate::retime::source_time(clip, start);
                let heads: Vec<Option<Head>> = looks.iter().map(|(_, head)| *head).collect();
                let mut walk: Vec<_> =
                    looks.iter().map(|(t, head)| (crate::retime::source_time(clip, *t), *head)).collect();
                walk.sort_by_key(|(us, _)| *us);
                shots.push(Shot {
                    asset_id: asset_id.clone(),
                    source_us,
                    head: Head::of(&heads),
                    walk: Shot::walk(&walk),
                    long_us: end - start,
                });
            };
            for t in (from..to).step_by(SHOT_LOOK_US as usize) {
                let Some(seen) = look(t) else { continue };
                match &mut now {
                    None => now = Some((from, vec![(t, seen)], t)),
                    Some((_, looks, last)) => {
                        let known = looks.last().expect("a shot has a look").1;
                        let cut = (!alike(&known, &seen)).then(|| {
                            // The cut is at the first frame unlike the shot before it.
                            let (mut low, mut high) = (*last, t);
                            while high - low > frame {
                                let middle = (low + high) / 2;
                                if look(middle).is_none_or(|seen| alike(&known, &seen)) {
                                    low = middle;
                                } else {
                                    high = middle;
                                }
                            }
                            // Where one frame is much like the next, it was the head that moved.
                            let sides = look(low).zip(look(high));
                            sides.is_some_and(|(a, b)| !alike(&a, &b)).then_some(high)
                        });
                        match cut.flatten() {
                            None => {
                                looks.push((t, seen));
                                *last = t;
                            }
                            Some(start) => {
                                if let Some(done) = now.replace((start, vec![(t, seen)], t)) {
                                    close(done);
                                }
                            }
                        }
                    }
                }
            }
            if let Some(done) = now {
                close(done);
            }
        }
    }
    shots
}

/// The speaker's head at `t_us`, `Some(None)` in a shot without one and `None` while the outline is not made.
fn head_in(project: &Project, mattes: &mut Mattes, text: &mut TextRenderer, t_us: i64) -> Option<Option<Head>> {
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK)?;
    let visible = visible_clips(main, t_us).next()?;
    let asset = project.clip_asset(visible.clip)?;
    let source_t =
        if asset.kind == AssetKind::Image { 0 } else { source_time(visible.clip, t_us).min(asset.duration_us - 1) };
    if mattes.nobody(&asset.path) {
        return Some(None);
    }
    mattes.alpha(&asset.path, source_t, source_t)?;
    let wide = project.canvas.width as f32 / project.canvas.height.max(1) as f32;
    let crown = person_top(project, mattes, text, t_us, 0.01);
    // A head is about three quarters as wide as high; its shoulders below make the outline wider than that.
    let found = (4..=60).find_map(|step| {
        let deep = step as f32 * 0.01;
        let [left, top, right, bottom] = person_top(project, mattes, text, t_us, deep)?;
        // A body cut off by the frame's edge is as wide at its top as below, a head is round.
        let round = crown.is_some_and(|c| c[2] - c[0] < 0.8 * (right - left));
        ((right - left) * wide <= 1.25 * (bottom - top) && round).then_some([left, top, right, bottom])
    });
    // Someone the frame leaves out, or a scrap of an outline, is no speaker.
    let place = placement(project, visible, t_us, 1.0, text)?;
    let scale = place.pose.transform.scale;
    let own = place.size.1 * scale / project.canvas.height.max(1) as f32;
    let found = found.filter(|[left, top, right, bottom]| {
        (0.0..=1.0).contains(&((left + right) / 2.0)) && (bottom - top) / 0.6 > 0.12 * own.min(1.0)
    });
    let least = (project.canvas.width as f32 / (place.size.0 * scale)).min(1.0);
    let wide_own = place.size.0 * scale / project.canvas.width.max(1) as f32;
    let (from_x, from_y) = (0.5 + place.pose.transform.x - wide_own / 2.0, 0.5 + place.pose.transform.y - own / 2.0);
    Some(found.map(|[left, top, right, bottom]| Head {
        x: (left + right) / 2.0,
        top,
        height: (bottom - top) / 0.6,
        least,
        within: [((left + right) / 2.0 - from_x) / wide_own, (top - from_y) / own, (bottom - top) / 0.6 / own],
    }))
}

fn each_layer(draws: &mut [Draw], change: &mut dyn FnMut(&mut Layer)) {
    for draw in draws {
        match draw {
            Draw::Layer(layer) | Draw::Adjustment(layer) => change(layer),
            Draw::Transition(pair) => pair.iter_mut().for_each(&mut *change),
            Draw::Look { sides, .. } => sides.iter_mut().flatten().for_each(&mut *change),
        }
    }
}

fn layers_of(draw: &Draw) -> Vec<&Layer> {
    match draw {
        Draw::Layer(layer) | Draw::Adjustment(layer) => vec![layer],
        Draw::Transition(pair) => pair.iter().collect(),
        Draw::Look { sides, .. } => sides.iter().flatten().collect(),
    }
}

/// A plugin's transition that failed as a dissolve of what its two sides show.
fn dissolve(draw: &mut Draw, w: u32, h: u32) {
    let Draw::Look { sides, pass } = draw else { return };
    let progress = pass.progress;
    let [from, to] = std::mem::take(sides);
    let empty = Image::new(1, 1, Arc::new(vec![0; 4]));
    let mut faded = [(from, false), (to, true)].map(|(side, incoming)| {
        let mut layer = side.into_iter().next_back().unwrap_or_else(|| solid(&empty, w, h));
        apply_transition(&mut layer, TransitionKind::Dissolve, progress, incoming, w, h);
        layer
    });
    faded.iter_mut().for_each(|layer| layer.effects.clear());
    *draw = Draw::Transition(faded);
}

/// How much a zoom transition enlarges the clip, at most twice; 1 for the other kinds.
fn transition_zoom(kind: TransitionKind, p: f32, incoming: bool) -> f32 {
    use TransitionKind::*;
    match (kind, incoming) {
        (ZoomIn | CrossZoom, false) => 1.0 + p,
        (ZoomOut | CrossZoom, true) => 2.0 - p,
        _ => 1.0,
    }
}

fn transition_geometry(
    mut corners: Quad,
    opacity: f32,
    kind: TransitionKind,
    p: f32,
    incoming: bool,
    w: u32,
    h: u32,
) -> (Quad, f32, Option<[f32; 4]>, Option<Reveal>) {
    use TransitionKind::*;
    // A whip moves as a slide does, slowly at both ends and fast through the cut.
    let p = match kind {
        WhipLeft | WhipRight | WhipUp | WhipDown if p < 0.5 => 4.0 * p.powi(3),
        WhipLeft | WhipRight | WhipUp | WhipDown => 1.0 - 4.0 * (1.0 - p).powi(3),
        _ => p,
    };
    let weight = if incoming { p } else { 1.0 - p };
    let (w, h) = (w as f32, h as f32);
    let (mut x, mut y, mut turn, mut alpha) = (0.0, 0.0, 0.0, 1.0);
    let mut scale = transition_zoom(kind, p, incoming);
    match kind {
        Dissolve | Blur | ZoomIn | ZoomOut => alpha = weight,
        FadeBlack | FadeWhite => alpha = (weight * 2.0 - 1.0).max(0.0),
        SlideLeft | WhipLeft => x = if incoming { 1.0 - p } else { -p },
        SlideRight | WhipRight => x = if incoming { p - 1.0 } else { p },
        SlideUp | WhipUp => y = if incoming { 1.0 - p } else { -p },
        SlideDown | WhipDown => y = if incoming { p - 1.0 } else { p },
        // Both turn half a circle together, the incoming one finishing upright, and cross over in the middle.
        Spin => {
            alpha = ((weight - 0.5) * 4.0 + 0.5).clamp(0.0, 1.0);
            turn = std::f32::consts::PI * if incoming { p - 1.0 } else { p };
            scale = 1.0 - 0.3 * (std::f32::consts::PI * p).sin();
        }
        CrossZoom => alpha = ((weight - 0.5) * 4.0 + 0.5).clamp(0.0, 1.0),
        Glitch => alpha = if incoming == (p >= 0.5) { 1.0 } else { 0.0 },
        // The clips blend while the blocks over them are largest and the light covers most of them (`over_transition`).
        Mosaic | FilmBurn => alpha = ((weight - 0.5) * 5.0 + 0.5).clamp(0.0, 1.0),
        // The outgoing clip shows around the incoming one until it covers the frame.
        Circle | Split => alpha = if incoming || p < 1.0 { 1.0 } else { 0.0 },
        WipeLeft | WipeRight | WipeUp | WipeDown => {}
    }
    let cx = (corners[0][0] + corners[2][0]) / 2.0;
    let cy = (corners[0][1] + corners[2][1]) / 2.0;
    let (sin, cos) = turn.sin_cos();
    for point in &mut corners {
        let (dx, dy) = ((point[0] - cx) * scale, (point[1] - cy) * scale);
        point[0] = dx * cos - dy * sin + cx + x * w;
        point[1] = dx * sin + dy * cos + cy + y * h;
    }
    // The part of the frame each clip shows: the incoming one takes the side it enters from.
    let split = |edge: f32, along_x: bool, incoming_first: bool| {
        let (lo, hi) =
            if along_x { ([0.0, 0.0, edge, h], [edge, 0.0, w, h]) } else { ([0.0, 0.0, w, edge], [0.0, edge, w, h]) };
        Some(if incoming == incoming_first { lo } else { hi })
    };
    let mut reveal = None;
    let clip = match kind {
        WipeLeft | SlideLeft | WhipLeft => split(w * (1.0 - p), true, false),
        WipeRight | SlideRight | WhipRight => split(w * p, true, true),
        WipeUp | SlideUp | WhipUp => split(h * (1.0 - p), false, false),
        WipeDown | SlideDown | WhipDown => split(h * p, false, true),
        Circle | Split => {
            let band = kind == Split;
            let centre = [w / 2.0, h / 2.0];
            // Half a pixel short of the centre at the start and past the farthest corner at the end, so the edge's
            // smoothed pixel shows neither clip there.
            let reach = if band { w / 2.0 } else { w.hypot(h) / 2.0 };
            let radius = p * (reach + 1.0) - 0.5;
            reveal = Some(Reveal { centre, radius, band, outside: !incoming });
            // The rectangle keeps the half pixel the edge is smoothed over, so the two clips still add up there.
            let edge = radius + 0.5;
            let (top, bottom) = if band { (0.0, h) } else { (centre[1] - edge, centre[1] + edge) };
            incoming.then_some([centre[0] - edge, top, centre[0] + edge, bottom])
        }
        _ => None,
    };
    (corners, opacity * alpha, clip, reveal)
}

fn apply_transition(layer: &mut Layer, kind: TransitionKind, p: f32, incoming: bool, w: u32, h: u32) {
    (layer.corners, layer.opacity, layer.clip, layer.reveal) =
        transition_geometry(layer.corners, layer.opacity, kind, p, incoming, w, h);
    match kind {
        TransitionKind::CrossZoom | TransitionKind::WhipLeft | TransitionKind::WhipRight => {
            layer.blur = (std::f32::consts::PI * p).sin().powi(2) * TRANSITION_BLUR * long_side(layer);
        }
        _ => {}
    }
}

/// The longer side of the layer's picture as it is blurred, in its texels.
fn long_side(layer: &Layer) -> f32 {
    let (width, height) = layer.texture_size();
    width.max(height) as f32
}

/// Nuzky's own Glitch effect, which a Glitch transition draws over both clips, strongest at the cut.
fn transition_glitch(role: TransitionRole) -> Option<Effect> {
    let amount = 1.0 - (2.0 * role.progress - 1.0).abs();
    (role.kind == TransitionKind::Glitch && amount > 0.0)
        .then(|| own_effect("glitch-cut", "Glitch", "progress", amount))
}

/// What a transition that changes the picture as one draws over the whole frame, whatever the size and place of its
/// clips.
fn over_transition(kind: TransitionKind, progress: f32) -> Option<Effect> {
    Some(match kind {
        TransitionKind::Mosaic => own_effect("mosaic", "Mosaic", "progress", progress),
        TransitionKind::FilmBurn => own_effect("film-burn", "Film burn", "progress", progress),
        TransitionKind::WhipUp | TransitionKind::WhipDown => own_effect("whip", "Whip", "progress", progress),
        _ => return None,
    })
}

fn own_effect(id: &str, name: &str, param: &str, value: f32) -> Effect {
    Effect {
        plugin: plugin_effects::BUILT_IN.into(),
        effect: id.into(),
        name: name.into(),
        version: String::new(),
        params: [(param.to_owned(), EffectValue::Number(value.into()))].into(),
    }
}

pub(crate) fn solid(image: &Image, w: u32, h: u32) -> Layer {
    Layer {
        image: image.clone(),
        corners: [[0.0, 0.0], [w as f32, 0.0], [w as f32, h as f32], [0.0, h as f32]],
        uv_rotation: 0,
        mirror: false,
        warp: None,
        opacity: 1.0,
        adjust: Adjust::default(),
        blur: 0.0,
        clip: None,
        reveal: None,
        transfer: Transfer::Sdr,
        mask: None,
        shape_masks: Default::default(),
        matte: None,
        key: None,
        effects: Vec::new(),
        color: Default::default(),
        vector: None,
        person: None,
        fields: None,
        three: None,
    }
}

pub(crate) fn small_image(image: &Image, radius: usize) -> Image {
    shrink_blur(image, BACKGROUND_SIZE, radius, BACKGROUND_BRIGHTNESS, None, BLOCK_SAMPLES)
}

/// The frame blurred with its person left out: each part of the blur averages only what is around the person,
/// so the room fills in behind them instead of a halo of their colours. `matte` is RGBA over the whole frame with
/// the person in alpha.
fn behind_person(image: &Image, matte: &Image, radius: usize) -> Image {
    shrink_blur(image, BEHIND_SIZE, radius, 1.0, Some(matte), BEHIND_SAMPLES)
}

/// A frame, its matte, how far it is blurred, how far it is dimmed and the light left in it.
type RoomKey = ((usize, usize, usize), u32, [u32; 4]);

/// The light left in a dimmed room without a colour of its own.
const ROOM_LIGHT: &str = "#99b8eb";

/// How far the light on the person falls off in a room dimmed as `background` says.
fn falloff(background: &Background) -> f32 {
    background.dim() * 0.85
}

/// The room of `image` with its light turned down by `dim`: darker, the shadows most, and nearly without colours of its
/// own under the light `tint`.
fn dimmed(image: Image, dim: f32, tint: [f32; 4]) -> Image {
    if dim <= 0.0 {
        return image;
    }
    let gamma = 1.0 + 1.1 * dim;
    let curve: [f32; 256] = std::array::from_fn(|v| (v as f32 / 255.0).powf(gamma) * (1.0 - 0.55 * dim));
    let mut data = image.data.to_vec();
    for texel in data.as_chunks_mut::<4>().0 {
        let rgb = [0, 1, 2].map(|c| curve[texel[c] as usize]);
        let grey = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        for c in 0..3 {
            let muted = rgb[c] + (grey - rgb[c]) * 0.95 * dim.sqrt();
            texel[c] = (muted * (1.0 + (tint[c] - 1.0) * dim) * 255.0).round() as u8;
        }
    }
    Image { data: Arc::new(data), ..image }
}

/// Whether `point` lies in `quad` or within half a pixel of it.
fn holds(quad: &Quad, point: [f32; 2]) -> bool {
    let sides = (0..4).map(|i| {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        let along = [b[0] - a[0], b[1] - a[1]];
        let long = along[0].hypot(along[1]).max(1e-3);
        (along[0] * (point[1] - a[1]) - along[1] * (point[0] - a[0])) / long
    });
    let (low, high) = sides.fold((f32::MAX, f32::MIN), |(low, high), side| (low.min(side), high.max(side)));
    low >= -0.5 || high <= 0.5
}

/// How far a room is carried on past an edge of its picture at most, in shares of the picture.
const MAX_ROOM: f32 = 2.5;

/// The dimmed room of `layer` carried on past the edges of its picture, mirrored there, where the picture leaves some of
/// the `w` by `h` frame empty: the person may stand lower or smaller without a bare edge around their room.
fn room_around(layer: &Layer, w: u32, h: u32) -> Option<Layer> {
    let matte = layer.matte.as_ref().filter(|matte| matte.falloff > 0.0)?;
    let Fill::Footage(room) = &matte.fill else { return None };
    let shown = sub_quad(&layer.corners, layer.mask.map_or(WHOLE, |mask| mask.rect));
    let frame = [[0.0, 0.0], [w as f32, 0.0], [w as f32, h as f32], [0.0, h as f32]];
    if frame.iter().all(|&corner| holds(&shown, corner)) {
        return None;
    }
    // How far past each edge of the picture the frame reaches, in shares of the picture, along both of its sides.
    let [origin, across, _, down] = layer.corners;
    let (u, v) = ([across[0] - origin[0], across[1] - origin[1]], [down[0] - origin[0], down[1] - origin[1]]);
    let share = |p: [f32; 2], side: [f32; 2]| {
        let long = side[0] * side[0] + side[1] * side[1];
        ((p[0] - origin[0]) * side[0] + (p[1] - origin[1]) * side[1]) / long.max(1.0)
    };
    let past = |side: [f32; 2]| {
        let reach = frame.iter().map(|&p| share(p, side)).map(|s| (-s).max(s - 1.0)).fold(0.0, f32::max);
        (reach + 0.02).min(MAX_ROOM)
    };
    let (mut dx, mut dy) = (past(u), past(v));
    let sideways = layer.uv_rotation % 180 == 90;
    if sideways {
        (dx, dy) = (dy, dx);
    }
    let (rw, rh) = (room.width as usize, room.height as usize);
    let (left, top) = ((dx * rw as f32).ceil() as usize, (dy * rh as f32).ceil() as usize);
    let mirrored = |at: usize, before: usize, side: usize| {
        let at = (at as isize - before as isize).rem_euclid(2 * side as isize) as usize;
        if at < side { at } else { 2 * side - 1 - at }
    };
    let mut data = Vec::with_capacity((rw + 2 * left) * (rh + 2 * top) * 4);
    for y in 0..rh + 2 * top {
        let row = mirrored(y, top, rh) * rw;
        for x in 0..rw + 2 * left {
            let at = (row + mirrored(x, left, rw)) * 4;
            data.extend_from_slice(&room.data[at..at + 4]);
        }
    }
    let image = Image::new((rw + 2 * left) as u32, (rh + 2 * top) as u32, Arc::new(data));
    (dx, dy) = (left as f32 / rw as f32, top as f32 / rh as f32);
    if sideways {
        (dx, dy) = (dy, dx);
    }
    Some(Layer {
        image,
        corners: sub_quad(&layer.corners, [-dx, -dy, 1.0 + dx, 1.0 + dy]),
        mask: None,
        shape_masks: Default::default(),
        matte: None,
        warp: None,
        effects: Vec::new(),
        ..layer.clone()
    })
}

/// `small`, a small copy of `image`, with the room carried on over the person of `matte`: from close by the inside of
/// their outline is all their own colour, and their shape would show.
fn without_speaker(small: &Image, image: &Image, matte: &Image) -> Image {
    const ROOM_SIZE: f32 = 40.0;
    const ROOM_RADIUS: usize = 6;
    const PAST_SOFT_RIM: f32 = 4.0;
    let room = shrink_blur(image, ROOM_SIZE, ROOM_RADIUS, 1.0, Some(matte), 4);
    let solid: Vec<u8> = matte.data.as_chunks::<4>().0.iter().flat_map(|p| [p[3], p[3], p[3], 255]).collect();
    let solid = Image::new(matte.width, matte.height, Arc::new(solid));
    let outline = shrink_blur(&solid, small.width.max(small.height) as f32, 3, 1.0, None, 2);
    let (w, h) = (small.width as usize, small.height as usize);
    let at = |image: &Image, x: usize, y: usize, c: usize| {
        let (iw, ih) = (image.width as usize, image.height as usize);
        let place = |v: usize, from: usize, to: usize| {
            ((v as f32 + 0.5) * to as f32 / from as f32 - 0.5).clamp(0.0, to as f32 - 1.0)
        };
        let (fx, fy) = (place(x, w, iw), place(y, h, ih));
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(iw - 1), (y0 + 1).min(ih - 1));
        let value = |x: usize, y: usize| image.data[(y * iw + x) * 4 + c] as f32;
        let row = |y: usize| value(x0, y) + (value(x1, y) - value(x0, y)) * fx.fract();
        row(y0) + (row(y1) - row(y0)) * fy.fract()
    };
    let mut data = small.data.to_vec();
    for y in 0..h {
        for x in 0..w {
            let theirs = (at(&outline, x, y, 0) / 255.0 * PAST_SOFT_RIM).min(1.0);
            for c in 0..3 {
                let own = &mut data[(y * w + x) * 4 + c];
                *own = (*own as f32 + (at(&room, x, y, c) - *own as f32) * theirs).round() as u8;
            }
        }
    }
    Image::new(small.width, small.height, Arc::new(data))
}

/// Shrinks the image to `size` pixels on its longer side, from up to `samples` × `samples` pixels of each block, and
/// blurs it, weighting every pixel by how little of the person covers it when there is a `matte`. The result has 8-bit
/// texels in the image's own colour: it is blurred too much to show bands.
fn shrink_blur(
    image: &Image,
    size: f32,
    radius: usize,
    brightness: f32,
    matte: Option<&Image>,
    samples: usize,
) -> Image {
    let scale = (size / image.width.max(image.height) as f32).min(1.0);
    let w = (image.width as f32 * scale).round().max(1.0) as usize;
    let h = (image.height as f32 * scale).round().max(1.0) as usize;
    let (sw, sh) = (image.width as usize, image.height as usize);
    // The matte pixel over each source column and row, and the weight of each matte value: the person still counts
    // a little, so a part of the blur they cover whole is not left empty.
    let (mw, mh) = matte.map_or((1, 1), |m| (m.width as usize, m.height as usize));
    let (cols, rows): (Vec<usize>, Vec<usize>) =
        ((0..sw).map(|x| x * mw / sw).collect(), (0..sh).map(|y| y * mh / sh).collect());
    let weights: [f32; 256] = std::array::from_fn(|a| 1.0 - a as f32 / 255.0 * (1.0 - 1.0 / 64.0));
    // Each channel of a texel, 0 to 255.
    let texel = |i: usize| -> [f32; 4] {
        match image.texels {
            Texels::Rgba8 => std::array::from_fn(|c| f32::from(image.data[i * 4 + c])),
            Texels::Rgba16Float => std::array::from_fn(|c| {
                let at = i * 8 + c * 2;
                half::f16::from_le_bytes([image.data[at], image.data[at + 1]]).to_f32() * 255.0
            }),
            Texels::Coded(_) => [0.0; 4],
        }
    };
    let mut pixels = vec![[0.0; 5]; w * h];
    for y in 0..h {
        for x in 0..w {
            let (x0, x1) = (x * sw / w, (x + 1) * sw / w);
            let (y0, y1) = (y * sh / h, (y + 1) * sh / h);
            // A grid of samples per block is enough: the result is blurred heavily anyway, and
            // reading every source pixel would cost milliseconds on each new playback frame.
            let (step_x, step_y) = (((x1 - x0) / samples).max(1), ((y1 - y0) / samples).max(1));
            // Premultiplied colour weighted away from the person, the weight, and the plain alpha.
            let mut sum = [0.0f32; 5];
            let mut count = 0u64;
            for sy in (y0..y1.max(y0 + 1)).step_by(step_y) {
                for sx in (x0..x1.max(x0 + 1)).step_by(step_x) {
                    let src = texel(sy * sw + sx);
                    let alpha = src[3];
                    let weight = matte.map_or(1.0, |m| weights[m.data[(rows[sy] * mw + cols[sx]) * 4 + 3] as usize]);
                    for c in 0..3 {
                        sum[c] += src[c] * alpha * weight;
                    }
                    sum[3] += alpha * weight;
                    sum[4] += alpha;
                    count += 1;
                }
            }
            let count = count as f32;
            // Filter premultiplied colours so transparent pixels cannot bleed into the blur.
            pixels[y * w + x] = std::array::from_fn(|c| sum[c] / count / if c >= 3 { 1.0 } else { 255.0 });
        }
    }
    let mut scratch = vec![[0.0; 5]; w * h];
    for _ in 0..BACKGROUND_BLUR_PASSES {
        box_blur(&pixels, &mut scratch, w, h, radius, true);
        box_blur(&scratch, &mut pixels, w, h, radius, false);
    }
    let mut data = Vec::with_capacity(w * h * 4);
    for pixel in pixels {
        let weight = pixel[3];
        for channel in &pixel[..3] {
            let value = if weight > 0.0 { channel * 255.0 / weight * brightness } else { 0.0 };
            data.push(value.clamp(0.0, 255.0).round() as u8);
        }
        data.push(pixel[4].clamp(0.0, 255.0).round() as u8);
    }
    Image::new(w as u32, h as u32, Arc::new(data))
}

fn box_blur<const N: usize>(
    src: &[[f32; N]],
    dst: &mut [[f32; N]],
    w: usize,
    h: usize,
    radius: usize,
    horizontal: bool,
) {
    let (lines, length, stride) = if horizontal { (h, w, 1) } else { (w, h, w) };
    let divisor = (2 * radius + 1) as f32;
    for line in 0..lines {
        let base = if horizontal { line * w } else { line };
        let mut sum = src[base].map(|v| v * (radius + 1) as f32);
        for offset in 1..=radius {
            for c in 0..N {
                sum[c] += src[base + offset.min(length - 1) * stride][c];
            }
        }
        for pos in 0..length {
            dst[base + pos * stride] = sum.map(|v| v / divisor);
            let remove = base + pos.saturating_sub(radius) * stride;
            let add = base + (pos + radius + 1).min(length - 1) * stride;
            for c in 0..N {
                sum[c] += src[add][c] - src[remove][c];
            }
        }
    }
}

/// Corner positions (tl, tr, br, bl) in output pixels for a layer of `size` output pixels.
pub(crate) fn quad(t: &Transform, size: (f32, f32), cw: f32, ch: f32, k: f32) -> Quad {
    let cx = (cw / 2.0 + t.x * cw) * k;
    let cy = (ch / 2.0 + t.y * ch) * k;
    let (hw, hh) = (size.0 / 2.0, size.1 / 2.0);
    let (s, c) = t.rotation.to_radians().sin_cos();
    [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| [cx + x * c - y * s, cy + x * s + y * c])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{CaptionSegment, EditCmd};
    use crate::model::{BOX_RADIUS, TextAlign, TextStyle, Track};

    /// Every transition starts on the outgoing clip alone, as it was, and ends on the incoming one alone, as it is; the
    /// incoming clip comes from the side its name says.
    #[test]
    fn every_transition_starts_on_the_outgoing_clip_and_ends_on_the_incoming_one() {
        use TransitionKind::*;
        let (w, h) = (100, 200);
        let frame: Quad = [[0.0, 0.0], [100.0, 0.0], [100.0, 200.0], [0.0, 200.0]];
        let near =
            |a: &Quad, b: &Quad| a.iter().zip(b).all(|(p, q)| (p[0] - q[0]).abs() < 1e-3 && (p[1] - q[1]).abs() < 1e-3);
        let shows = |(corners, opacity, clip, _): (Quad, f32, Option<[f32; 4]>, Option<Reveal>)| {
            let rect = clip.unwrap_or([0.0, 0.0, w as f32, h as f32]);
            opacity > 0.0 && rect[2] > rect[0] && rect[3] > rect[1] && intersects_rect(&corners, rect)
        };
        for kind in TransitionKind::ALL {
            for (p, shown) in [(0.0, false), (1.0, true)] {
                let whole = transition_geometry(frame, 1.0, kind, p, shown, w, h);
                assert!(near(&whole.0, &frame) && whole.1 == 1.0, "{kind:?} at {p}: {whole:?}");
                let gone = transition_geometry(frame, 1.0, kind, p, !shown, w, h);
                assert!(!shows(gone), "{kind:?} at {p} still shows the other clip: {gone:?}");
            }
            assert!(
                shows(transition_geometry(frame, 1.0, kind, 0.6, true, w, h)),
                "{kind:?} shows the incoming clip past midway"
            );
        }
        // A quarter of the way, where the incoming clip shows.
        let at = |kind, incoming| transition_geometry(frame, 1.0, kind, 0.25, incoming, w, h);
        assert_eq!(at(SlideRight, true).2, Some([0.0, 0.0, 25.0, 200.0]));
        assert_eq!(at(SlideRight, true).0[0][0], -75.0, "from the left");
        assert_eq!(at(SlideDown, true).0[0][1], -150.0, "from the top");
        assert_eq!(at(WipeRight, true).2, Some([0.0, 0.0, 25.0, 200.0]));
        assert_eq!(at(WipeUp, true).2, Some([0.0, 150.0, 100.0, 200.0]));
        assert_eq!(at(WipeDown, true).2, Some([0.0, 0.0, 100.0, 50.0]));
        assert_eq!(at(ZoomOut, true).0[0], [-37.5, -75.0], "the incoming clip starts larger");
        assert!(at(Spin, false).0[0][0] > 0.0, "the outgoing clip turns");
        let r = 0.25 * (100f32.hypot(200.0) / 2.0 + 1.0) - 0.5;
        let e = r + 0.5;
        assert_eq!(at(Circle, true).2, Some([50.0 - e, 100.0 - e, 50.0 + e, 100.0 + e]), "a circle from the middle");
        assert_eq!(at(Circle, false).3, Some(Reveal { centre: [50.0, 100.0], radius: r, band: false, outside: true }));
        assert_eq!(at(Split, true).2, Some([37.25, 0.0, 62.75, 200.0]), "a band down the middle");
        assert!(at(WhipRight, true).0[0][0] < -90.0, "a whip starts slower than a slide");
        assert_eq!(at(CrossZoom, true).0, at(ZoomOut, true).0, "the incoming clip of a cross zoom starts larger");
        let glitch = |p, incoming| transition_geometry(frame, 1.0, Glitch, p, incoming, w, h).1;
        assert_eq!(
            [glitch(0.49, false), glitch(0.49, true), glitch(0.5, false), glitch(0.5, true)],
            [1.0, 0.0, 0.0, 1.0]
        );
    }

    /// Whatever part of a video fills the canvas, a loop keeps the canvas filled with it, enlarges it only a little and
    /// ends each round where it began.
    #[test]
    fn a_loop_never_shows_the_edges_of_a_video_that_fills_the_canvas() {
        use crate::model::{LoopAnimation, LoopKind};
        let crop = |left, top, right, bottom| Some(Crop { left, top, right, bottom });
        // A 16:9 video in a 9:16 canvas: filling it, panned to its edge, and with what each crop leaves filling it.
        let fill = 256.0 / 81.0;
        let layouts = [
            (fill, [0.0, 0.0], None),
            (fill, [1.07, 0.0], None),
            (fill, [-0.79, 0.0], crop(0.5, 0.0, 0.0, 0.0)),
            (fill * 2.0, [-1.58, -0.5], crop(0.5, 0.5, 0.0, 0.0)),
            (fill * 1.5, [0.0, -0.25], crop(0.1, 0.333, 0.2, 0.0)),
        ];
        let mut text = TextRenderer::new();
        for (scale, [x, y], crop) in layouts {
            for kind in LoopKind::ALL.into_iter().filter(|kind| *kind != LoopKind::Spin) {
                let mut project = Project::new("loops");
                (project.canvas.width, project.canvas.height) = (1080, 1920);
                let asset = serde_json::json!({"id": "v", "name": "v", "path": "/v.mp4", "kind": "video",
                    "durationUs": 4_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": false});
                project.assets.push(serde_json::from_value(asset).unwrap());
                project.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
                let clip = &mut project.tracks[0].clips[0];
                clip.anim_loop = Some(LoopAnimation { kind, duration_us: 1_000_000, offset_us: 0 });
                let ClipContent::Media { transform, .. } = &mut clip.content else { unreachable!() };
                *transform = Transform { x, y, scale, crop, ..Transform::default() };
                let mut shown = |t_us: i64| {
                    let clip = &project.tracks[0].clips[0];
                    let place = placement(&project, VisibleClip { clip, transition: None }, t_us, 1.0, &mut text);
                    place.map(|place| {
                        let whole = placement_quad(&project, &place, 1.0);
                        (sub_quad(&whole, Crop::visible(place.pose.transform.crop)), place.pose.transform.scale / scale)
                    })
                };
                for step in 0..100 {
                    let Some((quad, grown)) = shown(step * 10_000) else {
                        assert_eq!(kind, LoopKind::Blink);
                        continue;
                    };
                    assert!((0.99..1.35).contains(&grown), "{kind:?} at {scale} {x} draws it {grown} times as large");
                    let [origin, right, _, down] = quad;
                    for corner in [[0.0, 0.0], [1080.0, 0.0], [1080.0, 1920.0], [0.0, 1920.0]] {
                        for side in [right, down] {
                            let axis = [side[0] - origin[0], side[1] - origin[1]];
                            let long = axis[0].hypot(axis[1]);
                            let at = ((corner[0] - origin[0]) * axis[0] + (corner[1] - origin[1]) * axis[1]) / long;
                            assert!(
                                (-1.5..long + 1.5).contains(&at),
                                "{kind:?} at {scale} {x} shows an edge at {step}"
                            );
                        }
                    }
                }
                let (first, round) = (shown(0).unwrap().0, shown(1_000_000).unwrap().0);
                assert!(first.iter().flatten().zip(round.iter().flatten()).all(|(a, b)| (a - b).abs() < 0.1));
            }
        }
    }

    /// Effects are placed on every video and picture, whatever its crop: `high - (high - low)` can round to just under
    /// `low`, which an ordinary crop of a few percent met.
    #[test]
    fn the_part_a_frame_shows_lies_in_the_crop_whatever_the_crop() {
        let mut project = Project::new("crops");
        (project.canvas.width, project.canvas.height) = (1920, 1080);
        let content = serde_json::json!({"type": "media", "assetId": "v", "sourceInUs": 0});
        let mut clip = Clip::new("c".into(), 0, 1_000_000, serde_json::from_value(content).unwrap());
        for (near, far) in (0..=45).flat_map(|near| (0..=45).map(move |far| (near as f32 / 100.0, far as f32 / 100.0)))
        {
            for (x, scale) in [(0.0, 1.0), (-0.9, 1.0), (0.3, 0.35), (1.5, 2.0)] {
                let ClipContent::Media { transform, .. } = &mut clip.content else { unreachable!() };
                let crop = Some(Crop { left: near, top: far, right: far, bottom: near });
                *transform = Transform { x, scale, crop, ..Transform::default() };
                let [left, top, width, height] = frame_on(&project, &clip, (1920.0, 1080.0), 0);
                for (from, length, low, high) in [(left, width, near, 1.0 - far), (top, height, far, 1.0 - near)] {
                    assert!(
                        length > 0.0 && from >= low && from + length <= high + 1e-5,
                        "{near} {far}: {from} {length}"
                    );
                }
            }
        }
    }

    #[test]
    fn text_scale_keeps_wrapping_bounds_and_animation_cache() {
        use crate::model::{Animation, AnimationKind, Transition};
        let mut project = Project::new("scaled text");
        let style = TextStyle {
            font_family: None,
            font_size: 60.0,
            stroke_width: 2.5,
            background: Some("#222222".into()),
            color: "#ffffff".into(),
            bold: true,
            font_weight: None,
            stroke_color: "#000000".into(),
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
            language: None,
            arrive_from: None,
            word_fade: false,
        };
        for (id, start) in [("out", 0), ("in", 1_000_000)] {
            let mut clip = Clip::new(
                id.into(),
                start,
                1_000_000,
                ClipContent::Text {
                    text: "A long wrapped title with accents: Příliš žluťoučký kůň".into(),
                    style: style.clone(),
                    transform: Transform { scale: 1.5, rotation: 12.0, ..Transform::default() },
                    words: Vec::new(),
                },
            );
            clip.anim_in = Some(Animation { kind: AnimationKind::Pop, duration_us: 400_000 });
            project.tracks[0].clips.push(clip);
        }
        project.tracks[0].clips[1].transition_in = Some(Transition::new(TransitionKind::ZoomIn, 400_000));
        let mut text = TextRenderer::new();
        for t in [200_000, 201_000, 800_000, 900_000, 1_100_000] {
            let bounds = layer_bounds(&project, t, &mut text);
            for visible in visible_clips(&project.tracks[0], t) {
                let Some(base) = placement(&project, visible, t, 1.0, &mut text) else { continue };
                for k in [0.25, 0.5, 1.0, 2.0, 4.0] {
                    // A raster below full size rounds up to whole pixels of its own: less than one on screen.
                    let near = |a: f32, b: f32| (a - b).abs() * k < 1.0;
                    let place = placement(&project, visible, t, k, &mut text).unwrap();
                    assert!(
                        near(place.size.0, base.size.0) && near(place.size.1, base.size.1),
                        "{:?} at {k}",
                        place.size
                    );
                    let mut corners = placement_quad(&project, &place, k);
                    if let Some(role) = visible.transition {
                        corners = transition_geometry(
                            corners,
                            place.pose.transform.opacity,
                            role.kind,
                            role.progress,
                            role.incoming,
                            (project.canvas.width as f32 * k) as u32,
                            (project.canvas.height as f32 * k) as u32,
                        )
                        .0;
                    }
                    if let Some((_, expected, _)) = bounds.iter().find(|(id, ..)| *id == visible.clip.id) {
                        let close =
                            corners.iter().zip(expected).all(|(p, e)| near(p[0] / k, e[0]) && near(p[1] / k, e[1]));
                        assert!(close, "{corners:?} at {k}, expected {expected:?}");
                    }
                }
            }
        }
        let visible = visible_clips(&project.tracks[0], 200_000).next().unwrap();
        let a = placement(&project, visible, 200_000, 1.0, &mut text).unwrap().text.unwrap();
        let b = placement(&project, visible, 201_000, 1.0, &mut text).unwrap().text.unwrap();
        assert!(Arc::ptr_eq(&a.data, &b.data));
    }

    #[test]
    fn wipe_bounds_exclude_layers_outside_visible_rect() {
        use crate::model::Transition;
        let mut project = Project::new("wipe");
        project.assets.push(Asset {
            id: "a".into(),
            duration_us: 2_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            ..Asset::default()
        });
        for (id, start, x) in [("a", 0, 0.3), ("b", 1_000_000, -0.3)] {
            project.tracks[0].clips.push(Clip::new(
                id.into(),
                start,
                1_000_000,
                ClipContent::Media {
                    asset_id: "a".into(),
                    source_in_us: 0,
                    speed: 1.0,
                    keep_pitch: false,
                    volume: 1.0,
                    transform: Transform { x, scale: 0.2, rotation: 25.0, ..Transform::default() },
                    adjust: Default::default(),
                    fade_in_us: 0,
                    fade_out_us: 0,
                    clean_voice: false,
                    dereverb: 0.0,
                    normalize: false,
                    leveler: 0.0,
                    voice_effect: Default::default(),
                    equalizer: Default::default(),
                    room: Default::default(),
                    shape: None,
                    duck_db: 0.0,
                    mono: Default::default(),
                    background: Default::default(),
                    eye_contact: false,
                    flip_horizontal: false,
                    flip_vertical: false,
                    stabilize: Default::default(),
                    enhance: false,
                    chroma_key: Default::default(),
                    cutout: Default::default(),
                    stem: Default::default(),
                    log: Default::default(),
                    lut: Default::default(),
                    reverse: false,
                    ramp: Vec::new(),
                },
            ));
        }
        project.tracks[0].clips[1].transition_in = Some(Transition::new(TransitionKind::WipeLeft, 400_000));
        let mut text = TextRenderer::new();
        assert!(layer_bounds(&project, 1_000_000, &mut text).is_empty());
        assert_eq!(layer_bounds(&project, 800_000, &mut text).len(), 1);
        assert_eq!(layer_bounds(&project, 1_199_999, &mut text).len(), 1);
    }

    /// Drawn through the image's orientation, a flip shows at each point of the clip's box what the mirrored picture has
    /// there, whatever the file's own turn and mirroring.
    #[test]
    fn a_flip_shows_the_mirrored_picture_whatever_the_file_turns() {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        for file in [0, 90, 180, 270].into_iter().flat_map(|r| [(r, false), (r, true)]) {
            for flips in [[false, false], [true, false], [false, true], [true, true]] {
                let (rotation, mirror) = flipped_orientation(file, flips);
                for [u, v] in [[0.1, 0.2], [0.7, 0.4], [0.0, 1.0], [0.5, 0.5]] {
                    let pictured = [if flips[0] { 1.0 - u } else { u }, if flips[1] { 1.0 - v } else { v }];
                    let (drawn, wanted) = (
                        crate::gpu::texture_uv(u, v, rotation, mirror),
                        crate::gpu::texture_uv(pictured[0], pictured[1], file.0, file.1),
                    );
                    assert!(near(drawn, wanted), "{file:?} flipped {flips:?} at ({u}, {v}): {drawn:?}, not {wanted:?}");
                }
            }
        }
    }

    /// The crop stays on the same part of a flipped picture, so the box around what shows moves to the other side.
    #[test]
    fn the_box_of_a_flipped_cropped_clip_is_around_what_shows() {
        let mut project = Project::new("flip");
        let asset = Asset { id: "a".into(), kind: AssetKind::Image, width: 1080, height: 1920, ..Asset::default() };
        let crop = Crop { left: 0.25, top: 0.1, ..Crop::default() };
        let mut content = crate::edit::media(&asset, Transform { crop: Some(crop), ..Transform::default() }, None);
        project.assets.push(asset);
        project.tracks[0].clips.push(Clip::new("c".into(), 0, 1_000_000, content.clone()));
        let shown = |project: &Project| layer_bounds(project, 0, &mut TextRenderer::new())[0].1;
        let near = |[a, b]: [[f32; 2]; 2], [c, d]: [[f32; 2]; 2]| {
            [a[0] - c[0], a[1] - c[1], b[0] - d[0], b[1] - d[1]].iter().all(|e| e.abs() < 1e-3)
        };
        let [tl, _, br, _] = shown(&project);
        assert!(near([tl, br], [[270.0, 192.0], [1080.0, 1920.0]]), "{tl:?} {br:?}");
        if let ClipContent::Media { flip_horizontal, flip_vertical, .. } = &mut content {
            (*flip_horizontal, *flip_vertical) = (true, true);
        }
        project.tracks[0].clips[0].content = content;
        let [tl, _, br, _] = shown(&project);
        assert!(near([tl, br], [[0.0, 0.0], [810.0, 1728.0]]), "{tl:?} {br:?}");
        let mask = crate::model::Mask {
            kind: crate::model::MaskKind::Linear,
            x: 0.2,
            rotation: 30.0,
            ..crate::model::Mask::default()
        };
        let turned = mask.clone().flipped([true, true]);
        assert_eq!((turned.x, turned.y, turned.rotation), (-0.2, 0.0, 210.0));
        assert_eq!((turned.flipped([true, true]).x, crop.flipped([true, false]).flipped([true, false])), (0.2, crop));
        // Upside down a heart is one turned half round, and a drawn shape has its sides swapped as well.
        let drawn = crate::model::Mask {
            kind: crate::model::MaskKind::Path,
            points: vec![[0.0, 0.0], [1.0, 0.2], [0.3, 1.0]],
            ..mask
        };
        let over = drawn.flipped([false, true]);
        assert_eq!((over.x, over.rotation, over.points), (0.2, 150.0, vec![[1.0, 0.0], [0.0, 0.2], [0.7, 1.0]]));
    }

    #[test]
    fn captions_on_vertical_videos_stay_inside_the_reels_and_tiktok_safe_area() {
        let mut project = Project::new("safe");
        let area = project.canvas.safe_area().unwrap();
        assert_eq!((area.left, area.top, area.right, area.bottom), (60.0, 250.0, 900.0, 1420.0));
        let style = TextStyle {
            font_family: None,
            font_size: 95.0,
            color: "#ffffff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 7.5,
            stroke_color: "#000000".into(),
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
            language: None,
            arrive_from: None,
            word_fade: false,
        };
        // The longest reel caption, 15 characters, is wider than the safe area at 95 px and wraps.
        let segment = CaptionSegment {
            start_us: 0,
            end_us: 1_000_000,
            text: "Největší rozdíl".into(),
            words: Vec::new(),
            reading: None,
        };
        project
            .apply(EditCmd::AddCaptions {
                segments: vec![segment],
                style,
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap();
        let ClipContent::Text { style, .. } = &project.tracks[1].clips[0].content else { panic!() };
        assert_eq!(style.max_width, Some(720.0));
        let quad = layer_bounds(&project, 500_000, &mut TextRenderer::new())[0].1;
        let (xs, ys): (Vec<f32>, Vec<f32>) = quad.iter().map(|p| (p[0], p[1])).unzip();
        // The outline and padding may reach a few pixels past the wrap width.
        let slack = 20.0;
        assert!(xs.iter().all(|&x| x >= area.left - slack && x <= area.right + slack), "{xs:?}");
        assert!(ys.iter().all(|&y| y >= area.top && y <= area.bottom), "{ys:?}");
        let mut wide = project.canvas.clone();
        (wide.width, wide.height) = (1920, 1080);
        assert!(wide.safe_area().is_none());
    }

    #[test]
    fn text_bounds_match_canvas_raster_and_hidden_tracks_are_excluded() {
        let mut project = Project::new("bounds");
        let mut text = TextRenderer::new();
        let style = TextStyle {
            font_family: None,
            font_size: 60.0,
            color: "#ffffff".into(),
            bold: true,
            font_weight: None,
            stroke_width: 3.0,
            stroke_color: "#000000".into(),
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
            language: None,
            arrive_from: None,
            word_fade: false,
        };
        let image = text.render("Ahoj světe", &style, 1.0, 972.0).image;
        let clip = Clip::new(
            "text".into(),
            0,
            1_000_000,
            ClipContent::Text {
                text: "Ahoj světe".into(),
                style,
                transform: Transform { scale: 1.5, x: 0.1, ..Transform::default() },
                words: Vec::new(),
            },
        );
        project.tracks.push(Track {
            id: "text".into(),
            kind: TrackKind::Text,
            name: String::new(),
            muted: false,
            hidden: false,
            keep_in_place: false,
            locked: false,
            clips: vec![clip],
            translation: None,
        });
        let bounds = layer_bounds(&project, 500_000, &mut text);
        let quad = bounds[0].1;
        assert_eq!(quad[1][0] - quad[0][0], image.width as f32 * 1.5);
        assert_eq!(quad[3][1] - quad[0][1], image.height as f32 * 1.5);
        assert!(((quad[0][0] + quad[2][0]) / 2.0 - 648.0).abs() < 1e-4);
        let mut renderer = Renderer::new().unwrap();
        let layer = renderer
            .layer_for(
                &project,
                VisibleClip { clip: &project.tracks[1].clips[0], transition: None },
                500_000,
                0.5,
                Wait::Exact,
                false,
                &AtomicBool::new(false),
            )
            .unwrap()
            .unwrap();
        assert_eq!(layer.corners, quad.map(|p| [p[0] * 0.5, p[1] * 0.5]));
        project.tracks[1].hidden = true;
        assert!(layer_bounds(&project, 500_000, &mut text).is_empty());
    }

    const KARAOKE_START: i64 = 1_000_000;
    const KARAOKE_SIZE: (u32, u32) = (540, 960);

    /// A Reel caption of three Czech words: "Kůň" 0.1–0.3 s, "úpěl" 0.4–0.7 s, "ódy" 0.7–1 s of the clip,
    /// which starts at 1 s and holds until 1.5 s.
    fn karaoke_project(highlight: Option<&str>) -> Project {
        use crate::model::CaptionWord;
        let mut project = Project::new("karaoke");
        let style = TextStyle {
            font_family: None,
            font_size: 95.0,
            color: "#ffffff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 7.5,
            stroke_color: "#000000".into(),
            background: None,
            max_width: None,
            highlight: highlight.map(Into::into),
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
            language: None,
            arrive_from: None,
            word_fade: false,
        };
        let word = |text: &str, start: i64, end: i64| CaptionWord {
            text: text.into(),
            start_us: KARAOKE_START + start,
            end_us: KARAOKE_START + end,
            key: false,
            marked: None,
        };
        let segment = CaptionSegment {
            start_us: KARAOKE_START,
            end_us: KARAOKE_START + 1_500_000,
            text: "Kůň úpěl ódy".into(),
            words: vec![word("Kůň", 100_000, 300_000), word("úpěl", 400_000, 700_000), word("ódy", 700_000, 1_000_000)],
            reading: None,
        };
        project
            .apply(EditCmd::AddCaptions {
                segments: vec![segment],
                style,
                anim_in: None,
                anim_out: None,
                transform: None,
                translation: None,
            })
            .unwrap();
        project
    }

    #[test]
    fn frames_an_export_draws_ahead_come_out_whole_when_the_graphics_card_fails() {
        let project = karaoke_project(Some("#ffe14d"));
        let (size, stop) = ((270, 480), AtomicBool::new(false));
        let times = [200_000, 500_000, 800_000, 1_100_000].map(|t| KARAOKE_START + t);
        let mut renderer = Renderer::new().unwrap();
        renderer.wait_for_effects();
        let alone = times.map(|t| renderer.render(&project, t, size.0, size.1, Wait::Exact, true).unwrap());
        assert!(alone.windows(2).all(|pair| pair[0] != pair[1]));
        let failures: [fn(&mut Renderer); 3] = [
            |_| {},
            |renderer| renderer.lose_gpu(),
            |renderer| {
                renderer.set_export_limits(Duration::from_millis(200), Duration::from_secs(60));
                renderer.hang_gpu(1);
            },
        ];
        for (which, fail) in failures.into_iter().enumerate() {
            let mut started = renderer.start(&project, times[0], size, &stop).unwrap();
            fail(&mut renderer);
            for (i, alone) in alone.iter().enumerate() {
                let next = times.get(i + 1).map(|t| renderer.start(&project, *t, size, &stop).unwrap());
                assert!(renderer.finish(started, &stop).unwrap() == *alone, "frame {i} after failure {which}");
                let Some(next) = next else { break };
                started = next;
            }
        }
    }

    /// Highlight yellow (#ffe14d, also where it fades into the black outline) and white text, by pixel index.
    fn karaoke_pixels(frame: &[u8]) -> (Vec<usize>, Vec<usize>) {
        let (mut yellow, mut white) = (Vec::new(), Vec::new());
        for (i, p) in frame.as_chunks::<4>().0.iter().enumerate() {
            let [r, g, b] = [p[0], p[1], p[2]].map(f32::from);
            if r > 120.0 && g > 0.75 * r && b < 0.5 * r {
                yellow.push(i);
            } else if r > 120.0 && b > 0.9 * r {
                white.push(i);
            }
        }
        (yellow, white)
    }

    /// Smallest box around the pixels: left, top, right, bottom, inclusive.
    fn pixel_box(pixels: &[usize]) -> Option<[usize; 4]> {
        let w = KARAOKE_SIZE.0 as usize;
        pixels.iter().fold(None, |acc, &i| {
            let (x, y) = (i % w, i / w);
            Some(match acc {
                None => [x, y, x, y],
                Some([l, t, r, b]) => [l.min(x), t.min(y), r.max(x), b.max(y)],
            })
        })
    }

    fn inside(i: usize, [l, t, r, b]: [usize; 4]) -> bool {
        let w = KARAOKE_SIZE.0 as usize;
        (l..=r).contains(&(i % w)) && (t..=b).contains(&(i / w))
    }

    #[test]
    fn karaoke_highlights_only_the_word_being_said() {
        let project = karaoke_project(Some("#ffe14d"));
        let mut renderer = Renderer::new().unwrap();
        let (w, h) = KARAOKE_SIZE;
        let mut frame = |t: i64| renderer.render(&project, KARAOKE_START + t, w, h, Wait::Exact, false).unwrap();
        // The middle of each word: only that word is yellow, all of it, accents included.
        let (gap_yellow, gap_white) = karaoke_pixels(&frame(350_000));
        assert!(gap_yellow.is_empty() && gap_white.len() > 500, "{} {}", gap_yellow.len(), gap_white.len());
        let mut boxes = Vec::new();
        for (word, t) in ["Kůň", "úpěl", "ódy"].into_iter().zip([200_000, 550_000, 850_000]) {
            let (yellow, white) = karaoke_pixels(&frame(t));
            let Some(area) = pixel_box(&yellow) else { panic!("{word}: nothing highlighted") };
            // Every white pixel of the word in the gap frame is yellow now, the diacritics too.
            let unlit = white.iter().filter(|&&i| inside(i, area)).count();
            assert_eq!(unlit, 0, "{word}: white left inside its box {area:?}");
            let lit_text = gap_white.iter().filter(|&&i| inside(i, area)).count();
            assert!(lit_text > 50, "{word}: box {area:?} holds {lit_text} text pixels");
            boxes.push((word, area, yellow));
        }
        // Each word's yellow lies in its own box and in no other word's; the words read left to right.
        for (word, area, yellow) in &boxes {
            for (other, other_area, _) in boxes.iter().filter(|(other, ..)| other != word) {
                let stray = yellow.iter().filter(|&&i| inside(i, *other_area)).count();
                assert_eq!(stray, 0, "{word} lit {stray} pixels in the box of {other} {other_area:?} (own {area:?})");
            }
        }
        assert!(
            boxes.windows(2).all(|pair| pair[0].1[2] < pair[1].1[0]),
            "{:?}",
            boxes.iter().map(|b| b.1).collect::<Vec<_>>()
        );
        // Exactly at a word's end nothing is lit; exactly at the next word's start only that word is.
        assert!(karaoke_pixels(&frame(300_000)).0.is_empty(), "end of Kůň");
        let (at_start, _) = karaoke_pixels(&frame(700_000));
        assert!(!at_start.is_empty() && at_start.iter().all(|&i| inside(i, boxes[2].1)), "start of ódy");
        // Before the first word and while the caption holds after the last one, nothing is.
        for t in [0, 99_999, 1_000_000, 1_200_000, 1_499_999] {
            assert!(karaoke_pixels(&frame(t)).0.is_empty(), "{t}");
        }
    }

    #[test]
    fn karaoke_turns_off_when_the_text_gains_or_loses_words() {
        let (w, h) = KARAOKE_SIZE;
        let mut renderer = Renderer::new().unwrap();
        // A line break between the words and spaces around them are no words of their own.
        let same = ["Kůň\núpěl ódy", " Kůň úpěl ódy"];
        for text in ["Kůň úpěl", "Kůň úpěl ódy navíc", "Kůň úpěl  ódy", ""].into_iter().chain(same) {
            let mut project = karaoke_project(Some("#ffe14d"));
            let id = project.tracks[1].clips[0].id.clone();
            let edit = serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": id, "text": text}));
            project.apply(edit.unwrap()).unwrap();
            for t in [200_000, 550_000, 850_000] {
                let frame = renderer.render(&project, KARAOKE_START + t, w, h, Wait::Exact, false).unwrap();
                assert_eq!(karaoke_pixels(&frame).0.is_empty(), !same.contains(&text), "{text:?} at {t}");
            }
        }
    }

    /// A panel with its own background hides the head of the footage under it; a clear scene does not.
    #[test]
    fn a_scene_hides_the_head_only_where_its_own_background_covers_it() {
        let panel = |three: serde_json::Value| {
            let mut project = Project::new("Panel");
            let scene = serde_json::json!({"three": three});
            let add = EditCmd::AddGraphic {
                start_us: 0,
                duration_us: Some(2_000_000),
                scene,
                values: None,
                cues: None,
                transform: None,
            };
            project.apply(add).unwrap();
            let clip = project.tracks.iter().flat_map(|t| &t.clips).next().unwrap();
            words_and_person(&project, clip, 1_000_000).unwrap().panel
        };
        let view = [0.0, 0.0, 1.0, 0.5];
        let word = serde_json::json!([{"type": "text", "text": "Word"}]);
        let top = panel(serde_json::json!({"view": view, "background": "#101418", "objects": word})).unwrap();
        assert!(hides(top, [0.4, 0.2, 0.6, 0.3]) && hides(top, [0.4, -0.1, 0.6, 0.1]), "{top:?}");
        assert!(!hides(top, [0.4, 0.45, 0.6, 0.55]), "{top:?}");
        let clear = serde_json::json!({"view": view, "objects": word});
        assert!(panel(clear).is_none());
        let thin =
            serde_json::json!({"view": view, "background": "#101418", "backgroundOpacity": 0.5, "objects": word});
        assert!(panel(thin).is_none());
        let behind = serde_json::json!({"view": view, "background": "#101418", "front": "person", "objects": word});
        assert!(panel(behind).is_none(), "the speaker stands in front of it");
    }
}
