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

pub(crate) mod ahead;
mod anim;
pub mod check;
mod depth;
mod draw;
pub mod fields;
mod grow;
mod image;
mod layout;
pub mod scene;
mod text;
pub mod three;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};

use serde_json::Value;

use crate::gpu::Image;
use crate::model::{Clip, ClipContent, Cue, GraphicValue, Project};
use crate::retime::Retime;

/// The scene format this Nuzky draws; a scene with a higher `api` draws nothing and says so.
pub const API: u32 = 3;
/// The first format with a 3D part.
pub(crate) const THREE_API: u32 = 2;
/// The largest scene, as JSON.
pub const MAX_SCENE_BYTES: usize = 64 << 10;
pub const MAX_CUES: usize = 32;
const MAX_PICTURE_BYTES: usize = 128 << 20;
const MAX_LAYOUTS: usize = 64;

struct State {
    fonts: text::Fonts,
    layouts: HashMap<u64, Arc<Result<layout::Laid, String>>>,
    threes: HashMap<u64, Arc<three::Built>>,
    fields: HashMap<u64, Arc<fields::Built>>,
    words: fields::Cache,
    texts: draw::TextCache,
    pictures: HashMap<PictureKey, Image>,
    /// The keys of `pictures`, the one drawn longest ago first.
    picture_order: VecDeque<PictureKey>,
    picture_bytes: usize,
    /// The pictures being drawn ahead (`ahead`), which are not drawn a second time meanwhile.
    drawing: HashSet<PictureKey>,
}

/// The graphic as it is laid out with its files, what of it shows, and the scale.
type PictureKey = (u64, u64, u32);

impl State {
    fn new() -> Self {
        State {
            fonts: text::Fonts::bundled(),
            layouts: HashMap::new(),
            threes: HashMap::new(),
            fields: HashMap::new(),
            words: fields::Cache::default(),
            texts: draw::TextCache::default(),
            pictures: HashMap::new(),
            picture_order: VecDeque::new(),
            picture_bytes: 0,
            drawing: HashSet::new(),
        }
    }

    fn keep(&mut self, key: PictureKey, image: &Image) {
        self.picture_bytes += image.data.len();
        if let Some(before) = self.pictures.insert(key, image.clone()) {
            self.picture_bytes -= before.data.len();
        } else {
            self.picture_order.push_back(key);
        }
        while self.picture_bytes > MAX_PICTURE_BYTES && self.picture_order.len() > 1 {
            let oldest = self.picture_order.pop_front().and_then(|oldest| self.pictures.remove(&oldest));
            self.picture_bytes -= oldest.map_or(0, |image| image.data.len());
        }
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::new()));
/// A picture drawn ahead is there, or will not come.
static DRAWN_AHEAD: Condvar = Condvar::new();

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
        if spec.three.is_none() && spec.fields.is_none() {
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
    if let Some(fields) = &mut spec.fields {
        fields::apply_values(fields, parts.values)?;
        return Ok((spec, scene::SpanMoves::new()));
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
        let fields =
            spec.fields.as_ref().map(|f| fields::build(f, cues, duration, canvas_size(project), &mut state.fonts));
        Ok((laid, built.transpose()?, fields.transpose()?))
    });
    if state.layouts.len() >= MAX_LAYOUTS {
        state.layouts.clear();
        state.threes.clear();
        state.fields.clear();
    }
    let laid = made.map(|(laid, built, fields)| {
        if let Some(fields) = fields {
            state.fields.insert(key, Arc::new(fields));
        }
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
    if !has_three(clip) && !has_fields(clip) {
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

pub fn has_fields(clip: &Clip) -> bool {
    Parts::of(clip).is_some_and(|parts| parts.scene.get("fields").is_some_and(|f| !f.is_null()))
}

/// Whether the scene has colour fields, which are laid out by where the speaker's head is.
pub fn wants_head(scene: &Value) -> bool {
    scene.get("fields").is_some_and(Value::is_object)
}

/// Gives colour fields written anew the speaker's head that was measured for the ones before.
pub(crate) fn keep_head(was: &Value, scene: &mut Value) {
    if wants_head(scene)
        && let Some(were) = was.get("fields")
    {
        for key in ["head", "shots"] {
            if let Some(kept) = were.get(key) {
                scene["fields"][key] = kept.clone();
            }
        }
    }
}

/// Settles what the user typed into colour fields before `scene` takes their place: their words belong to a beat by its
/// number, which would put them over newer words or into another beat.
pub(crate) fn settle_values(was: &Value, scene: &mut Value, values: &mut BTreeMap<String, GraphicValue>) {
    let (Some(were), Some(now)) = (was.get("fields"), scene.get_mut("fields")) else { return };
    fields::carry_values(were, now, values);
    values.clear();
}

fn fields_of(project: &Project, clip: &Clip) -> Option<Arc<fields::Built>> {
    let parts = Parts::of(clip).filter(|_| has_fields(clip))?;
    let cues = cue_times(project, clip);
    let mut state = state();
    let (key, _) = laid_in(&mut state, project, parts, &cues);
    state.fields.get(&key).cloned()
}

/// The graphic's colour fields at timeline time `t_us`, their pictures at `px` pixels per canvas pixel; `None` while the
/// video has the whole frame.
pub fn fields_at(project: &Project, clip: &Clip, t_us: i64, px: f32) -> Option<fields::Frame> {
    let built = fields_of(project, clip)?;
    let t = scene_time(clip, Parts::of(clip)?.offset_us, t_us);
    let mut state = state();
    let State { fonts, words, .. } = &mut *state;
    let mut frame = built.frame(fonts, words, t, px)?;
    let main = project.tracks.iter().find(|t| t.id == crate::edit::MAIN_TRACK);
    let shown = main.and_then(|t| t.clips.iter().find(|c| c.contains(t_us)));
    frame.faceless = shown.is_some_and(|clip| match shot_of(&built, clip, t_us) {
        Some(Some([_, top, _])) => fields::cut_off(top, 1.0),
        head => head == Some(None),
    });
    Some(frame)
}

/// The speaker's head in the shot `clip` shows at `t_us`, as shares of the footage (`fields::Built::shot`).
fn shot_of(built: &fields::Built, clip: &Clip, t_us: i64) -> Option<Option<[f32; 3]>> {
    let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
    built.shot(asset_id, crate::retime::source_time(clip, t_us))
}

/// The graphics with colour fields shown at `t_us` on the tracks above the one of `clip`.
fn fields_above<'a>(project: &'a Project, clip: &'a Clip, t_us: i64) -> impl Iterator<Item = &'a Clip> {
    let above = project.tracks.iter().skip_while(|track| !track.clips.iter().any(|c| c.id == clip.id)).skip(1);
    above.filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(move |c| c.contains(t_us) && has_fields(c))
}

/// How the colour fields above `clip` move it at `t_us`: by how many canvas pixels, after drawing the whole canvas that
/// many times as large. `whole` is where all of its picture is on its own, `shown` the part of that left by its crop.
pub fn pushed(project: &Project, clip: &Clip, t_us: i64, whole: [f32; 4], shown: [f32; 4]) -> Option<[f32; 3]> {
    fields_above(project, clip, t_us).next().and_then(|graphic| {
        let built = fields_of(project, graphic)?;
        let t = scene_time(graphic, Parts::of(graphic)?.offset_us, t_us);
        let [left, top, right, bottom] = whole;
        let (w, h) = (right - left, bottom - top);
        let on_canvas = |[x, y, high]: [f32; 3]| [left + x * w, top + y * h, high * h];
        let shot = shot_of(&built, clip, t_us).map(|head| head.map(on_canvas));
        Some(built.push(t, whole, shown, shot))
    })
}

/// How far to the side the caption `clip` goes at `t_us` to stay under the video, and how wide the video is there, in
/// canvas pixels; `None` for another text and without colour fields.
pub fn caption_aside(project: &Project, clip: &Clip, t_us: i64) -> Option<(f32, f32)> {
    let mut graphics = project.tracks.iter().filter(|t| !t.hidden).flat_map(|t| &t.clips).filter(|c| has_fields(c));
    let graphic = graphics.find(|c| c.contains(t_us))?;
    if !project.tracks.iter().any(|t| t.is_captions() && t.clips.iter().any(|c| c.id == clip.id)) {
        return None;
    }
    let built = fields_of(project, graphic)?;
    Some(built.aside(scene_time(graphic, Parts::of(graphic)?.offset_us, t_us)))
}

/// Whether the person in the main footage stands in front of the graphic's fields or 3D part.
pub fn behind_person(clip: &Clip) -> bool {
    let front = |scene: &Value| scene.pointer("/three/front").and_then(Value::as_str) == Some("person");
    has_fields(clip) || matches!(&clip.content, ClipContent::Graphic { scene, .. } if front(scene))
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

/// The graphic's picture at timeline time `t_us`, `scale` picture pixels per canvas pixel, in straight alpha; frames
/// where nothing moves share one picture.
pub fn picture(project: &Project, clip: &Clip, t_us: i64, scale: f32) -> Option<Image> {
    let parts = Parts::of(clip)?;
    let cues = cue_times(project, clip);
    let t = scene_time(clip, parts.offset_us, t_us);
    let versions = image::versions(project, parts.scene);
    {
        let mut state = state();
        let key = picture_key(&mut state, project, parts, &cues, &versions, t, scale)?;
        while state.drawing.contains(&key) {
            state = DRAWN_AHEAD.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        if let Some(image) = state.pictures.get(&key) {
            return Some(image.clone());
        }
    }
    // Decoded only for a frame not drawn yet, and outside the lock, so a large photo holds up no other graphic.
    let images = image::load_all(project, &versions);
    let mut state = state();
    let key = picture_key(&mut state, project, parts, &cues, &versions, t, scale)?;
    if let Some(image) = state.pictures.get(&key) {
        return Some(image.clone());
    }
    let image = draw_picture(&mut state, project, parts, &cues, t, scale, &images)?;
    state.keep(key, &image);
    Some(image)
}

fn picture_key(
    state: &mut State,
    project: &Project,
    parts: Parts,
    cues: &BTreeMap<String, f64>,
    versions: &BTreeMap<String, String>,
    t: f64,
    scale: f32,
) -> Option<PictureKey> {
    let mut shown = std::hash::DefaultHasher::new();
    versions.hash(&mut shown);
    let (key, laid) = laid_in(state, project, parts, cues);
    let laid = laid.as_ref().as_ref().ok()?;
    Some((key ^ shown.finish(), draw::signature(laid, t), scale.to_bits()))
}

fn draw_picture(
    state: &mut State,
    project: &Project,
    parts: Parts,
    cues: &BTreeMap<String, f64>,
    t: f64,
    scale: f32,
    images: &HashMap<String, Arc<image::Picture>>,
) -> Option<Image> {
    let (key, laid) = laid_in(state, project, parts, cues);
    let laid = laid.as_ref().as_ref().ok()?;
    let State { fonts, texts, .. } = state;
    let mut painter = draw::Painter { laid, key, fonts, cache: texts, px: laid.u_px * scale, images };
    let pixmap = painter.draw(t)?;
    let (width, height) = (pixmap.width(), pixmap.height());
    let mut rgba = pixmap.take();
    straight_alpha(&mut rgba);
    Some(Image::new(width, height, Arc::new(rgba)))
}

/// Draws what `picture` will be asked for with the fonts and texts of `own`, so other graphics are drawn meanwhile. `room`
/// gets the bytes it takes and answers whether to go on.
fn drawn_ahead(
    own: &mut State,
    project: &Project,
    clip: &Clip,
    t_us: i64,
    scale: f32,
    room: impl FnOnce(usize) -> bool,
) -> Option<()> {
    struct Claim(PictureKey);
    impl Drop for Claim {
        fn drop(&mut self) {
            state().drawing.remove(&self.0);
            DRAWN_AHEAD.notify_all();
        }
    }
    let parts = Parts::of(clip)?;
    let cues = cue_times(project, clip);
    let t = scene_time(clip, parts.offset_us, t_us);
    let versions = image::versions(project, parts.scene);
    let board = board(project, clip)?;
    if !room((board.size.0 * scale) as usize * (board.size.1 * scale) as usize * 4) {
        return None;
    }
    let claim = {
        let mut state = state();
        let key = picture_key(&mut state, project, parts, &cues, &versions, t, scale)?;
        if state.pictures.contains_key(&key) || !state.drawing.insert(key) {
            return None;
        }
        Claim(key)
    };
    let images = image::load_all(project, &versions);
    let image = draw_picture(own, project, parts, &cues, t, scale, &images)?;
    state().keep(claim.0, &image);
    Some(())
}

/// Turns premultiplied pixels into the straight alpha layers and ProRes files hold, in place; most are clear or opaque.
pub(crate) fn straight_alpha(rgba: &mut [u8]) {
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
    if let Some(fields) = &spec.fields {
        if spec.three.is_some() || parts.scene.get("root").is_some_and(|root| !root.is_null()) {
            return Err("fields take the whole picture: put root and three in another graphic".into());
        }
        fields::build(fields, &cues, duration, canvas_size(project), &mut state.fonts)?;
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
