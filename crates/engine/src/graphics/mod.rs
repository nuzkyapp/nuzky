//! Motion graphics an agent writes as a scene (the guide's motion-graphics topic): text, numbers, boxes, ellipses and paths in
//! stacks, rows and plates, moved by keyframes and presets. A scene is plain data, so a project runs no code when it
//! opens; Nuzky lays it out with the bundled fonts only and draws each frame into one picture with tiny-skia, the
//! same in the preview, the export, saved frames and the CLI.
//!
//! Time: the clip shows the scene from `offset_us` for its length, and the scene is `scene_us` long, so its entrance
//! plays at its start and its exit before its end. Trimming an edge where the scene starts or ends changes its length
//! and keeps both; a split leaves two clips of one scene that carry its motion on; a ripple cut or insert inside it
//! moves the scene's later times with the footage. A cue is a moment of a media file, found on the timeline when the
//! frame is drawn.

mod anim;
pub mod check;
mod depth;
mod draw;
mod grow;
mod icons;
mod image;
mod ink;
pub mod kit;
mod layout;
mod person;
pub mod scene;
mod text;
pub mod three;

use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use serde_json::Value;

use crate::gpu::Image;
use crate::model::{Clip, ClipContent, Cue, GraphicValue, Project};
use crate::retime::Retime;

/// The scene format this Nuzky draws; a scene with a higher `api` draws nothing and says so.
pub const API: u32 = 2;
/// The largest scene, as JSON.
pub const MAX_SCENE_BYTES: usize = 192 << 10;
pub const MAX_CUES: usize = 32;
const MAX_PICTURE_BYTES: usize = 128 << 20;
const MAX_LAYOUTS: usize = 64;

struct State {
    fonts: text::Fonts,
    layouts: HashMap<u64, Arc<Result<layout::Laid, String>>>,
    threes: HashMap<u64, Arc<three::Built>>,
    texts: draw::TextCache,
    pictures: HashMap<(u64, u64, u32), Image>,
    picture_bytes: usize,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        fonts: text::Fonts::bundled(),
        layouts: HashMap::new(),
        threes: HashMap::new(),
        texts: draw::TextCache::default(),
        pictures: HashMap::new(),
        picture_bytes: 0,
    })
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A graphic's parts, borrowed from its clip.
#[derive(Clone, Copy)]
pub struct Parts<'a> {
    pub scene: &'a Value,
    pub values: &'a BTreeMap<String, GraphicValue>,
    pub cues: &'a [Cue],
    pub scene_us: i64,
    pub offset_us: i64,
}

impl<'a> Parts<'a> {
    pub fn of(clip: &'a Clip) -> Option<Self> {
        match &clip.content {
            ClipContent::Graphic { scene, values, cues, scene_us, offset_us, .. } => {
                Some(Parts { scene, values, cues, scene_us: *scene_us, offset_us: *offset_us })
            }
            _ => None,
        }
    }
}

/// Seconds into the scene at timeline time `t_us`.
fn scene_time(clip: &Clip, offset_us: i64, t_us: i64) -> f64 {
    (offset_us + t_us - clip.start_us) as f64 / 1e6
}

/// Where `cue`'s moment of its file plays on the timeline nearest `near_us`, if anywhere.
fn cue_on_timeline(project: &Project, cue: &Cue, near_us: i64) -> Option<i64> {
    if cue.asset_id.is_empty() {
        return None;
    }
    let mut best: Option<i64> = None;
    for track in &project.tracks {
        for clip in &track.clips {
            let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { continue };
            if *asset_id != cue.asset_id || !crate::speech::is_heard(project, track, clip) {
                continue;
            }
            let Some(map) = Retime::of(clip).filter(|map| !map.reverse()) else { continue };
            let source_end = *source_in_us as f64 + clip.duration_us as f64 * *speed as f64;
            if (cue.source_us as f64) < *source_in_us as f64 || cue.source_us as f64 >= source_end {
                continue;
            }
            let at = clip.start_us + map.offset_of(cue.source_us as f64).round() as i64;
            if best.is_none_or(|b| (at - near_us).abs() < (b - near_us).abs()) {
                best = Some(at);
            }
        }
    }
    best
}

/// The scene time of each cue in seconds: where its word plays nearest the time it had, so a repeated shot keeps the
/// occurrence it was tied to, or that time while the word plays nowhere.
pub fn cue_times(project: &Project, clip: &Clip) -> BTreeMap<String, f64> {
    let Some(parts) = Parts::of(clip) else { return BTreeMap::new() };
    let scene_start = clip.start_us - parts.offset_us;
    parts
        .cues
        .iter()
        .map(|cue| {
            let at = cue_on_timeline(project, cue, scene_start + cue.at_us).map_or(cue.at_us, |t| t - scene_start);
            (cue.name.clone(), at as f64 / 1e6)
        })
        .collect()
}

/// Whether the cue's word plays anywhere on the timeline; a cue without a file has no word.
pub fn cue_heard(project: &Project, clip: &Clip, cue: &Cue) -> bool {
    cue.asset_id.is_empty() || cue_on_timeline(project, cue, clip.start_us).is_some()
}

/// The moment of speech heard at timeline time `t_us`, the main track's first: its file and its time in it.
fn speech_at(project: &Project, t_us: i64) -> Option<(String, i64)> {
    let mut tracks: Vec<_> = project.tracks.iter().collect();
    tracks.sort_by_key(|t| t.id != crate::edit::MAIN_TRACK);
    tracks.into_iter().find_map(|track| {
        track.clips.iter().filter(|c| c.contains(t_us) && crate::speech::is_heard(project, track, c)).find_map(|clip| {
            let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
            let map = Retime::of(clip).filter(|map| !map.reverse())?;
            Some((asset_id.clone(), map.source_at((t_us - clip.start_us) as f64).round() as i64))
        })
    })
}

/// Ties each cue an edit gave by its time on the timeline to the speech heard then, and gives every cue the scene time
/// its word plays at now, which it keeps for when the word no longer plays.
pub fn settle_cues(project: &Project, clip: &mut Clip) {
    let scene_start = clip.start_us - Parts::of(clip).map_or(0, |p| p.offset_us);
    let ClipContent::Graphic { cues, .. } = &mut clip.content else { return };
    for cue in cues.iter_mut() {
        if let Some(t) = cue.time_us.take() {
            (cue.asset_id, cue.source_us) = speech_at(project, t).unwrap_or_default();
            cue.at_us = t - scene_start;
        }
        if let Some(t) = cue_on_timeline(project, cue, scene_start + cue.at_us) {
            cue.at_us = t - scene_start;
        }
    }
}

/// The scene with the user's values in it.
fn spec(parts: Parts, vertical: bool) -> Result<(scene::SceneSpec, scene::SpanMoves), String> {
    let mut spec: scene::SceneSpec = serde_json::from_value(parts.scene.clone()).map_err(|e| format!("scene: {e}"))?;
    if spec.api.unwrap_or(API) > API {
        return Err(format!("the graphic needs a newer Nuzky (scene format {})", spec.api.unwrap_or(API)));
    }
    if spec.root.is_null() {
        if spec.three.is_none() {
            return Err("scene: missing field `root`".into());
        }
        spec.root = serde_json::json!({"type": "group"});
    }
    if vertical
        && let (Some(Value::Object(three)), Some(own)) =
            (&mut spec.three, spec.portrait.as_mut().and_then(|p| p.three.take()))
    {
        three.extend(own);
    }
    let left = spec.three.as_mut().map(|three| scene::apply_to_three(three, &spec.inputs, parts.values)).transpose()?;
    let values = left.as_ref().unwrap_or(parts.values);
    let mut moves = scene::apply_values(&mut spec.root, &spec.inputs, values, true)?;
    if let Some(root) = spec.portrait.as_mut().and_then(|p| p.root.as_mut()) {
        moves.extend(scene::apply_values(root, &spec.inputs, values, false)?);
    }
    Ok((spec, moves))
}

fn layout_key(project: &Project, parts: Parts, cues: &BTreeMap<String, f64>, images: &layout::Images) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    parts.scene.to_string().hash(&mut h);
    images.iter().collect::<BTreeMap<_, _>>().hash(&mut h);
    serde_json::to_string(parts.values).unwrap_or_default().hash(&mut h);
    for (name, at) in cues {
        (name, at.to_bits()).hash(&mut h);
    }
    (parts.scene_us, project.canvas.width, project.canvas.height).hash(&mut h);
    h.finish()
}

fn laid_in(
    state: &mut State,
    project: &Project,
    parts: Parts,
    cues: &BTreeMap<String, f64>,
) -> (u64, Arc<Result<layout::Laid, String>>) {
    let images = image::sizes(project, parts.scene);
    let key = layout_key(project, parts, cues, &images);
    if let Some(laid) = state.layouts.get(&key) {
        return (key, laid.clone());
    }
    let made = spec(parts, project.canvas.height > project.canvas.width).and_then(|(spec, moves)| {
        let duration = parts.scene_us as f64 / 1e6;
        let laid = layout::lay_out_scene(&mut state.fonts, &spec, &moves, &project.canvas, cues, duration, &images)?;
        let built = spec
            .three
            .as_ref()
            .map(|t| three::build(t, &spec.theme, cues, duration, canvas_size(project), &mut state.fonts));
        Ok((laid, built.transpose()?))
    });
    if state.layouts.len() >= MAX_LAYOUTS {
        state.layouts.clear();
        state.threes.clear();
    }
    let laid = made.map(|(laid, built)| {
        if let Some(built) = built {
            state.threes.insert(key, Arc::new(built));
        }
        laid
    });
    let laid = Arc::new(laid);
    state.layouts.insert(key, laid.clone());
    (key, laid)
}

/// What is wrong with each graphic of the project, by clip id: why it draws nothing, a text cut short because it does
/// not fit, a cue whose word plays nowhere.
pub fn issues(project: &Project) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        let Some(parts) = Parts::of(clip) else { continue };
        let cues = cue_times(project, clip);
        let (_, laid) = laid_in(&mut state(), project, parts, &cues);
        match laid.as_ref() {
            Err(why) => out.push((clip.id.clone(), format!("draws nothing: {why}"))),
            Ok(laid) => cut_texts(&laid.root, &mut |id| {
                let which = id.map_or("a text".to_owned(), |id| format!("text \"{id}\""));
                out.push((clip.id.clone(), format!("{which} does not fit its lines and ends in an ellipsis")));
            }),
        }
        for id in scene::images(parts.scene) {
            let Some(asset) = project.asset(&id) else { continue };
            let why = if !std::path::Path::new(&asset.path).is_file() {
                "is missing"
            } else if image::unreadable(asset) {
                "cannot be read as a picture"
            } else {
                continue;
            };
            out.push((
                clip.id.clone(),
                format!("the file of picture \"{}\" {why}, so the graphic draws without it", asset.name),
            ));
        }
        for cue in parts.cues.iter().filter(|cue| !cue_heard(project, clip, cue)) {
            out.push((
                clip.id.clone(),
                format!("the word of cue \"{}\" plays nowhere, so it keeps its old time", cue.name),
            ));
        }
    }
    out
}

fn cut_texts(n: &layout::LNode, found: &mut impl FnMut(Option<&str>)) {
    if let layout::Content::Text { tl, .. } = &n.content
        && tl.cut
    {
        found(n.id.as_deref());
    }
    for c in &n.children {
        cut_texts(c, found);
    }
}

/// The graphic's picture on the canvas, without its clip's transform: its centre and size in canvas pixels, and the
/// room around the artboard it leaves for moves and shadows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub centre: [f32; 2],
    pub size: (f32, f32),
    pub margin: f32,
}

/// Where the graphic goes; `None` when it cannot be drawn. One with a 3D part takes the whole canvas.
pub fn frame(project: &Project, clip: &Clip) -> Option<Frame> {
    let board = board(project, clip)?;
    if !has_three(clip) {
        return Some(board);
    }
    let size = (project.canvas.width as f32, project.canvas.height as f32);
    Some(Frame { centre: [size.0 / 2.0, size.1 / 2.0], size, margin: 0.0 })
}

pub fn has_three(clip: &Clip) -> bool {
    Parts::of(clip).is_some_and(|parts| parts.scene.get("three").is_some_and(|t| !t.is_null()))
}

fn canvas_size(project: &Project) -> [f32; 2] {
    [project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32]
}

/// Whether the person in the main footage stands in front of the graphic, or of its 3D part.
pub fn behind_person(clip: &Clip) -> bool {
    let front = |scene: &Value| scene.pointer("/three/front").and_then(Value::as_str) == Some("person");
    behind(clip) || matches!(&clip.content, ClipContent::Graphic { scene, .. } if front(scene))
}

/// Takes the person out of the objects of a 3D part, for a look at it that waits for no outline.
pub fn without_person(objects: &mut Value) {
    for object in objects.as_array_mut().into_iter().flatten() {
        if object.get("type").and_then(Value::as_str) == Some("person") {
            *object = serde_json::json!({"type": "group"});
        } else if let Some(children) = object.get_mut("children") {
            without_person(children);
        }
    }
}

/// Whether the graphic's 3D part has the person in the main footage standing in it.
pub fn holds_person(clip: &Clip) -> bool {
    fn any(objects: Option<&Value>) -> bool {
        objects
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|o| o.get("type").and_then(Value::as_str) == Some("person") || any(o.get("children")))
    }
    matches!(&clip.content, ClipContent::Graphic { scene, .. } if any(scene.pointer("/three/objects")))
}

/// The graphic's 3D part at timeline time `t_us` with its flat picture over it; `None` for a graphic without one.
pub fn three_at(project: &Project, clip: &Clip, t_us: i64, scale: f32, samples: u32) -> Option<three::Frame> {
    let parts = Parts::of(clip).filter(|_| has_three(clip))?;
    let cues = cue_times(project, clip);
    let mut frame = {
        let mut state = state();
        let (key, _) = laid_in(&mut state, project, parts, &cues);
        let built = state.threes.get(&key)?.clone();
        built.frame(&mut state.fonts, scene_time(clip, parts.offset_us, t_us))
    };
    frame.samples = samples;
    if frame.batches.iter().any(|b| b.picture.is_some()) {
        frame.pictures = image::load_all(project, &image::versions(project, parts.scene));
    }
    if parts.scene.get("root").is_some_and(|root| !root.is_null())
        && let (Some(image), Some(board)) = (picture(project, clip, t_us, scale), board(project, clip))
    {
        let canvas = [project.canvas.width as f32, project.canvas.height as f32];
        frame.overlay = Some((
            image,
            [
                (board.centre[0] - board.size.0 / 2.0) / canvas[0],
                (board.centre[1] - board.size.1 / 2.0) / canvas[1],
                board.size.0 / canvas[0],
                board.size.1 / canvas[1],
            ],
        ));
    }
    Some(frame)
}

/// Where the graphic's flat picture goes, artboard and margin; `None` when it cannot be drawn.
pub fn board(project: &Project, clip: &Clip) -> Option<Frame> {
    let parts = Parts::of(clip)?;
    let cues = cue_times(project, clip);
    let (_, laid) = laid_in(&mut state(), project, parts, &cues);
    let laid = laid.as_ref().as_ref().ok()?;
    let a = laid.artboard;
    let u = laid.u_px;
    Some(Frame {
        centre: [(a[0] + a[2]) / 2.0 * u, (a[1] + a[3]) / 2.0 * u],
        size: ((a[2] - a[0] + 2.0 * laid.margin) * u, (a[3] - a[1] + 2.0 * laid.margin) * u),
        margin: laid.margin * u,
    })
}

/// Whether who speaks stands in front of the graphic `clip`, cut out of the main track's picture.
pub fn behind(clip: &Clip) -> bool {
    matches!(&clip.content, ClipContent::Graphic { scene, .. } if scene.get("behind").and_then(Value::as_bool) == Some(true))
}

/// The part of the graphic `clip` that stands in front of who speaks, as a graphic of its own.
pub fn front(clip: &Clip) -> Option<Clip> {
    let mut front = clip.clone();
    let ClipContent::Graphic { scene, values, .. } = &mut front.content else { return None };
    let root = scene.get_mut("front").map(Value::take).filter(|root| !root.is_null())?;
    let scene = scene.as_object_mut()?;
    scene.retain(|key, _| matches!(key.as_str(), "api" | "theme" | "artboard" | "portrait"));
    if let Some(portrait) = scene.get_mut("portrait") {
        let own = portrait.get_mut("front").map(Value::take).unwrap_or_else(|| root.clone());
        *portrait = serde_json::json!({"artboard": portrait["artboard"].take(), "root": own});
    }
    scene.insert("root".into(), root);
    values.clear();
    front.id = format!("{}~front", clip.id);
    Some(front)
}

fn pushes(clip: &Clip) -> bool {
    matches!(&clip.content, ClipContent::Graphic { scene, .. } if scene.get("push").is_some())
}

/// How far `graphic` moves the video at `t_us`, in canvas pixels, and how large it draws it; at its most without a time.
fn push_of(project: &Project, graphic: &Clip, t_us: Option<i64>) -> Option<[f32; 3]> {
    let parts = Parts::of(graphic)?;
    let cues = cue_times(project, graphic);
    let (_, laid) = laid_in(&mut state(), project, parts, &cues);
    let laid = laid.as_ref().as_ref().ok()?;
    let push = laid.push.as_ref()?;
    let at = |i: usize| match t_us {
        Some(t) => push[i].at(scene_time(graphic, parts.offset_us, t)),
        None => push[i].values().into_iter().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0),
    } as f32;
    Some([at(0) * laid.u_px, at(1) * laid.u_px, at(2).clamp(0.05, 10.0)])
}

/// How far the graphics shown at `t_us` above `clip` move it aside, in canvas pixels, and how large they draw it: a
/// panel that takes a part of the picture pushes the video, so who speaks stays in the middle of what is left.
pub fn pushed(project: &Project, clip: &Clip, t_us: i64) -> [f32; 3] {
    let above = project.tracks.iter().skip_while(|track| !track.clips.iter().any(|c| c.id == clip.id)).skip(1);
    let graphics = above.filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(|c| c.contains(t_us) && pushes(c));
    graphics
        .filter_map(|graphic| push_of(project, graphic, Some(t_us)))
        .fold([0.0, 0.0, 1.0], |[x, y, scale], by| [x + by[0], y + by[1], scale * by[2]])
}

/// Whether a graphic that moves the video at `t_us` wants the room it leaves filled with the video itself, blurred.
pub fn filled(project: &Project, t_us: i64) -> bool {
    let fills = |clip: &Clip| {
        let ClipContent::Graphic { scene, .. } = &clip.content else { return false };
        scene.get("push").and_then(|push| push.get("fill")) == Some(&Value::Bool(true))
    };
    project.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips).any(|c| c.contains(t_us) && fills(c))
}

/// How far to the side the caption `clip` goes with the video at `t_us`, and how wide it may be then, in canvas pixels:
/// centred on the whole picture it would run under the panel. `None` for another text, and while nothing moves aside.
pub fn caption_aside(project: &Project, clip: &Clip, t_us: i64) -> Option<(f32, f32)> {
    let mut graphics = project
        .tracks
        .iter()
        .filter(|t| !t.hidden)
        .flat_map(|t| &t.clips)
        .filter(|c| pushes(c) && c.start_us < clip.end_us() && clip.start_us < c.end_us())
        .peekable();
    graphics.peek()?;
    if !project.tracks.iter().any(|t| t.is_captions() && t.clips.iter().any(|c| c.id == clip.id)) {
        return None;
    }
    let (mut shift, mut most) = (0.0, 0.0f32);
    for graphic in graphics {
        if graphic.contains(t_us) {
            shift += push_of(project, graphic, Some(t_us))?[0];
        }
        // The lines break once for the whole caption, by where it is for most of its time.
        let shared = graphic.end_us().min(clip.end_us()) - graphic.start_us.max(clip.start_us);
        if shared * 2 > clip.duration_us {
            most = most.max(push_of(project, graphic, None)?[0].abs());
        }
    }
    Some((shift, project.canvas.width as f32 - 2.0 * most))
}

/// Takes out of `scene` everything it draws and leaves how it moves the video; false when it does not move it.
pub fn only_push(scene: &mut Value) -> bool {
    let nothing = || serde_json::json!({"type": "box", "w": 1, "h": 1, "fill": "transparent"});
    let moves = scene.get("push").is_some();
    scene["root"] = nothing();
    // Its 3D part and what it puts before or behind who speaks would need them cut out.
    let drawn = ["three", "front", "behind"];
    if let Some(fields) = scene.as_object_mut() {
        fields.retain(|key, _| !drawn.contains(&key.as_str()));
    }
    if let Some(portrait) = scene.get_mut("portrait").and_then(Value::as_object_mut) {
        portrait.retain(|key, _| !drawn.contains(&key.as_str()));
        if portrait.contains_key("root") {
            portrait.insert("root".into(), nothing());
        }
    }
    moves
}

/// The graphic's picture at timeline time `t_us`, `scale` picture pixels per canvas pixel, in straight alpha; frames
/// where nothing moves share one picture.
pub fn picture(project: &Project, clip: &Clip, t_us: i64, scale: f32) -> Option<Image> {
    let parts = Parts::of(clip)?;
    let cues = cue_times(project, clip);
    let t = scene_time(clip, parts.offset_us, t_us);
    let versions = image::versions(project, parts.scene);
    let mut shown = std::hash::DefaultHasher::new();
    versions.hash(&mut shown);
    let shown = shown.finish();
    let drawn = {
        let mut state = state();
        let (key, laid) = laid_in(&mut state, project, parts, &cues);
        let laid = laid.as_ref().as_ref().ok()?;
        state.pictures.get(&(key ^ shown, draw::signature(laid, t), scale.to_bits())).cloned()
    };
    if drawn.is_some() {
        return drawn;
    }
    // Decoded only for a frame not drawn yet, and outside the lock, so a large photo holds up no other graphic.
    let images = image::load_all(project, &versions);
    let mut state = state();
    let (key, laid) = laid_in(&mut state, project, parts, &cues);
    let laid = laid.as_ref().as_ref().ok()?;
    let picture_key = (key ^ shown, draw::signature(laid, t), scale.to_bits());
    if let Some(image) = state.pictures.get(&picture_key) {
        return Some(image.clone());
    }
    let State { fonts, texts, .. } = &mut *state;
    let px = laid.u_px * scale;
    let mut painter = draw::Painter { laid, key, fonts, cache: texts, px, images: &images };
    let pixmap = painter.draw(t)?;
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut rgba = pixmap.take();
    straight_alpha(&mut rgba);
    let image = Image::new(width, height, Arc::new(rgba));
    if state.picture_bytes + image.data.len() > MAX_PICTURE_BYTES {
        state.pictures.clear();
        state.picture_bytes = 0;
    }
    state.picture_bytes += image.data.len();
    state.pictures.insert(picture_key, image.clone());
    Some(image)
}

/// Turns tiny-skia's premultiplied pixels into the straight alpha layers hold, in place; most are clear or opaque.
fn straight_alpha(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u16 * 255 + a as u16 / 2) / a as u16).min(255) as u8;
            }
        }
    }
}

/// Checks a graphic an edit adds or changes: the scene, its values and cues within bounds, laid out on `project`'s
/// canvas without an error. Opening a project does not run this; a graphic that fails it there draws nothing.
pub fn check(project: &Project, parts: Parts, duration_us: i64) -> Result<(), String> {
    if parts.scene.to_string().len() > MAX_SCENE_BYTES {
        return Err(format!("a scene is at most {} KB of JSON", MAX_SCENE_BYTES >> 10));
    }
    if parts.cues.len() > MAX_CUES {
        return Err(format!("a graphic has at most {MAX_CUES} cues"));
    }
    for (i, cue) in parts.cues.iter().enumerate() {
        if cue.name.is_empty() || parts.cues[..i].iter().any(|c| c.name == cue.name) {
            return Err(format!("cue names are unique and not empty: \"{}\"", cue.name));
        }
        if !cue.asset_id.is_empty() && project.asset(&cue.asset_id).is_none() {
            return Err(format!("cue \"{}\" names no media {}", cue.name, cue.asset_id));
        }
    }
    if duration_us <= 0 || parts.offset_us < 0 || parts.offset_us + duration_us > parts.scene_us {
        return Err("the clip shows a part of its scene".into());
    }
    let cues = parts.cues.iter().map(|c| (c.name.clone(), c.at_us as f64 / 1e6)).collect();
    let (spec, moves) = spec(parts, project.canvas.height > project.canvas.width)?;
    let images = image::sizes(project, parts.scene);
    let mut state = state();
    let duration = parts.scene_us as f64 / 1e6;
    layout::lay_out_scene(&mut state.fonts, &spec, &moves, &project.canvas, &cues, duration, &images)?;
    if let Some(three) = &spec.three {
        three::build(three, &spec.theme, &cues, duration, canvas_size(project), &mut state.fonts)?;
    }
    if images.len() > image::MAX_PICTURES {
        return Err(format!("a scene shows at most {} pictures", image::MAX_PICTURES));
    }
    // The layout for the other orientation is not laid out here; its pictures have to be the project's all the same.
    match images.values().find_map(|size| size.as_ref().err()) {
        Some(why) => Err(format!("in the layout for the other orientation, {why}")),
        None => Ok(()),
    }
}

/// The name a scene gives itself, for the timeline and history.
pub fn name(scene: &Value) -> &str {
    scene.get("name").and_then(Value::as_str).filter(|n| !n.trim().is_empty()).unwrap_or("Graphic")
}

/// After a trim of a graphic from `old` to `new` (start and end on the timeline): an edge where the scene starts or
/// ends takes the scene's start or end with it, so its entrance and exit stay whole; an edge a split made shows more
/// or less of the scene.
pub fn retime_edges(scene_us: &mut i64, offset_us: &mut i64, old: (i64, i64), new: (i64, i64)) {
    let (left, right) = (new.0 - old.0, new.1 - old.1);
    let starts_scene = *offset_us == 0;
    let ends_scene = *offset_us + (old.1 - old.0) >= *scene_us;
    if left != 0 {
        if starts_scene {
            *scene_us -= left;
        } else {
            let offset = *offset_us + left;
            *scene_us -= offset.min(0);
            *offset_us = offset.max(0);
        }
    }
    if right != 0 && ends_scene {
        *scene_us += right;
    }
    *scene_us = (*scene_us).max(*offset_us + new.1 - new.0).max(1);
}

/// Moves every time of a graphic's scene and cues from `from_us` on by `by_us`, as a ripple cut (`by_us` below 0,
/// clamping the times it removes to `from_us`) or insert does to the footage under it. Times measured from the scene's
/// end follow by themselves.
pub fn shift_scene(scene: &mut Value, cues: &mut [Cue], from_us: i64, by_us: i64) {
    shift_times(scene, from_us as f64 / 1e6, by_us as f64 / 1e6);
    for cue in cues.iter_mut().filter(|cue| cue.at_us >= from_us) {
        cue.at_us = (cue.at_us + by_us).max(from_us);
    }
}

fn shift_times(scene: &mut Value, from: f64, by: f64) {
    let shift = |t: f64| if t < from { t } else { (t + by).max(from) };
    match scene {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if key == "three" {
                    three::shift_expressions(value, &shift);
                }
                if key == "at" {
                    match value {
                        Value::Number(n) => {
                            if let Some(t) = n.as_f64() {
                                *value = serde_json::Number::from_f64(shift(t)).map_or(Value::Null, Value::Number);
                            }
                        }
                        Value::String(s) => {
                            let e = s.replace(' ', "");
                            let start = e
                                .strip_prefix("start")
                                .map(|rest| if rest.is_empty() { Some(0.0) } else { rest.parse::<f64>().ok() });
                            let t = start.unwrap_or_else(|| e.parse::<f64>().ok());
                            if let Some(t) = t {
                                *s = format!("{}", shift(t));
                            }
                        }
                        _ => {}
                    }
                } else {
                    shift_times(value, from, by);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                shift_times(item, from, by);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
