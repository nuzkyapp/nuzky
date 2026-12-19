//! Zoom on clicks: a clip of a screen recording zooms in where the user clicked while recording it, from the pointer
//! Record screen kept beside the file (`nuzky_engine::pointer`). Clicks close together stay one zoom that moves from
//! click to click, so the picture never zooms in and out in quick succession. Wherever the picture has room, as when it
//! fills a vertical frame, it follows the pointer between zooms the way Reframe follows a face. Only the pointer is read:
//! no model and no rendering. The result is plain keyframes that edit like any others.
use anyhow::{Context, Result, ensure};
use nuzky_engine::{
    Project,
    edit::EditCmd,
    layout::{self, covering, fitted},
    model::{Asset, AssetKind, Canvas, Clip, ClipContent, Crop, Ease, Keyframe, TrackKind, Transform},
    pointer::Pointer,
    retime::Retime,
};
use serde::Serialize;

use crate::reframe::{keys, smooth, update};

/// How far a picture that fits the frame zooms in at a click.
pub const ZOOM: f32 = 1.8;
/// The least a click zooms in beyond the clip's framing, as on a picture that already fills a vertical frame.
const MIN_ZOOM: f32 = 1.25;
/// The zoom in takes `IN_US` and ends `READY_US` before the click, so the click itself is seen up close.
const IN_US: i64 = 700_000;
const READY_US: i64 = 200_000;
/// The picture stays zoomed in this long after the last click of a zoom, then zooms out over `OUT_US`.
const HOLD_US: i64 = 1_600_000;
const OUT_US: i64 = 900_000;
/// A click whose zoom would start less than this after the one before ends stays in that zoom instead.
const APART_US: i64 = 1_500_000;
/// How long the zoomed picture takes to move to the next click, and at least, when the clicks come quicker.
const PAN_US: i64 = 600_000;
const MIN_PAN_US: i64 = 250_000;
/// The share of the frame across and down, around its middle, where the next click may land without the zoomed
/// picture moving to it.
const MIDDLE: f32 = 0.6;
/// The pointer is looked at every quarter second where the picture follows it.
const LOOK_US: i64 = 250_000;
/// How far the pointer may move, as a share of the canvas across and down, before the picture follows it.
const DEAD_ZONE: [f32; 2] = [0.25, 0.2];
/// A click high on the picture in a recording's last half second is the one that stopped it, on the system's own Stop
/// in the menu bar.
const LAST_US: i64 = 500_000;
const MENU_BAR: f32 = 0.05;

/// A click a clip shows, at a timeline time, in fractions of the recording's picture.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Click {
    pub at_us: i64,
    pub x: f32,
    pub y: f32,
}

/// One zoom, in timeline time from the start of zooming in to the end of zooming out, and the clicks it shows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Zoom {
    pub start_us: i64,
    pub end_us: i64,
    pub clicks: usize,
}

/// What zooming on the clicks of one clip changes.
#[derive(Debug)]
pub struct Plan {
    pub clip_id: String,
    /// Every click the clip shows, zoomed on or not.
    pub clicks: Vec<Click>,
    pub zooms: Vec<Zoom>,
    /// How far the zooms go, as a multiple of the clip's framing.
    pub scale: f32,
    /// Whether the picture follows the pointer between the zooms.
    pub follows: bool,
    pub keyframes: Vec<Keyframe>,
    /// The clip's transform under them.
    pub transform: Transform,
    /// The clip's transform and keyframes, as one edit.
    pub commands: Vec<EditCmd>,
}

/// The clips of recordings that kept their pointer: every video clip of a file recorded with Record screen in Nuzky.
pub fn recorded(project: &Project) -> Vec<String> {
    project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .filter(|c| {
            matches!(&c.content, ClipContent::Media { asset_id, .. }
            if project.asset(asset_id).is_some_and(|a| a.kind == AssetKind::Video && Pointer::of(a).is_some()))
        })
        .map(|c| c.id.clone())
        .collect()
}

/// Zooms the clip `clip_id` of a screen recording in on its clicks, `scale` times its framing (by default `ZOOM` on a
/// picture that fits the frame and at least `MIN_ZOOM` on one that fills it), only on the clicks at the timeline times
/// `only` when given. Its transform stays the framing between zooms; where it has room the picture follows the
/// pointer there. Its keyframes are replaced.
pub fn plan(project: &Project, clip_id: &str, scale: Option<f32>, only: Option<&[i64]>) -> Result<Plan> {
    let (clip, asset) = video_clip(project, clip_id)?;
    let pointer = Pointer::of(asset).with_context(|| {
        format!("NO_POINTER: {} was not recorded with Record screen in Nuzky, so it has no clicks", asset.name)
    })?;
    let base = framing(clip);
    ensure!(
        base.rotation.rem_euclid(360.0) == 0.0 && base.scale >= 0.999 && clip.flips() == [false; 2],
        "NOT_FRAMED: the picture is turned, flipped or smaller than the frame. Zoom on clicks needs it upright, \
         unflipped, fitting or filling the frame"
    );
    plan_for(&project.canvas, clip, asset, &pointer, &base, scale, only)
}

/// The clip's framing under its zooms: where its transform puts the picture, with the crop, mask and opacity of its
/// first keyframe, which the inspector changes once the clip has keyframes.
pub(crate) fn framing(clip: &Clip) -> Transform {
    let ClipContent::Media { transform, .. } = &clip.content else { return layout::base(clip) };
    Transform {
        x: transform.x,
        y: transform.y,
        scale: transform.scale,
        rotation: transform.rotation,
        ..layout::base(clip)
    }
}

/// How many clicks a recording kept that a clip of it can zoom on.
pub fn count(asset: &Asset, pointer: &Pointer) -> usize {
    let inside = |v: f32| (0.0..=1.0).contains(&v);
    pointer.clicks.iter().filter(|&&(t, x, y)| kept(asset, t, y) && inside(x) && inside(y)).count()
}

/// `plan` for the clip framed by `base` on `canvas`, as Reframe places it.
pub(crate) fn plan_for(
    canvas: &Canvas,
    clip: &Clip,
    asset: &Asset,
    pointer: &Pointer,
    base: &Transform,
    scale: Option<f32>,
    only: Option<&[i64]>,
) -> Result<Plan> {
    let scale = scale.unwrap_or((ZOOM / base.scale).clamp(MIN_ZOOM, ZOOM));
    ensure!((1.0..=4.0).contains(&scale), "INVALID_ARGUMENTS: scale is 1 to 4");
    let frame = Frame::new(canvas, asset, base);
    let zoomed = base.scale * scale;

    let clicks = clicks(clip, asset, pointer, frame.visible);
    let chosen: Vec<Click> = match only {
        Some(times) => clicks.iter().filter(|c| times.iter().any(|t| (t - c.at_us).abs() <= 50_000)).copied().collect(),
        None => clicks.clone(),
    };
    let follows = frame.has_room(base.scale);
    let (start, follow) = match follows.then(|| looks(clip, pointer, frame.visible)).flatten() {
        Some((times, at)) => {
            let positions: Vec<[f32; 2]> = at.iter().map(|&p| frame.position(base.scale, p)).collect();
            (positions[0], keys(&times, &positions, DEAD_ZONE))
        }
        None => ([base.x, base.y], Vec::new()),
    };
    let rest = |u: i64| along(start, &follow, u);

    let mut zooms = Vec::new();
    let mut zoom_keys: Vec<(i64, [f32; 2], f32)> = Vec::new();
    for group in groups(&chosen) {
        let (first, last) = (group[0].at_us - clip.start_us, group[group.len() - 1].at_us - clip.start_us);
        let begin = (first - READY_US - IN_US).max(0);
        // A click right at the clip's start: it starts zoomed in, as after a cut.
        let full = if first - READY_US - begin < IN_US / 2 { begin } else { first - READY_US };
        let mut keys: Vec<(i64, [f32; 2], f32)> = Vec::new();
        if full > begin {
            keys.push((begin, rest(begin), base.scale));
        }
        let mut centre = frame.position(zoomed, [group[0].x, group[0].y]);
        keys.push((full, centre, zoomed));
        // The picture leaves a click only once it was made.
        let mut made = first;
        for click in &group[1..] {
            let at = click.at_us - clip.start_us;
            let lands = frame.lands(centre, zoomed, [click.x, click.y]);
            if lands.iter().all(|v| (v - 0.5).abs() <= MIDDLE / 2.0) {
                made = at;
                continue;
            }
            let previous = keys.last().map_or(0, |k| k.0);
            let from = (at - READY_US - PAN_US).max(previous).max(made);
            let to = (at - READY_US).max(from + MIN_PAN_US);
            if from > previous {
                keys.push((from, centre, zoomed));
            }
            centre = frame.position(zoomed, [click.x, click.y]);
            keys.push((to, centre, zoomed));
            made = at;
        }
        let leave = (last + HOLD_US).max(keys.last().map_or(0, |k| k.0));
        let end = if leave + OUT_US <= clip.duration_us {
            keys.push((leave, centre, zoomed));
            keys.push((leave + OUT_US, rest(leave + OUT_US), base.scale));
            leave + OUT_US
        } else {
            clip.duration_us
        };
        zooms.push(Zoom { start_us: clip.start_us + begin, end_us: clip.start_us + end, clicks: group.len() });
        zoom_keys.extend(keys);
    }

    // The pointer is followed between the zooms.
    let inside = |t: i64| zooms.iter().any(|z| z.start_us - clip.start_us <= t && t <= z.end_us - clip.start_us);
    let mut all: Vec<(i64, [f32; 2], f32)> =
        follow.iter().filter(|(t, _)| !inside(*t)).map(|&(t, at)| (t, at, base.scale)).collect();
    all.extend(zoom_keys);
    all.sort_by_key(|k| k.0);
    all.dedup_by_key(|k| k.0);
    let transform = |[x, y]: [f32; 2], scale: f32| Transform { x, y, scale, rotation: 0.0, ..*base };
    let keyframes: Vec<Keyframe> = all
        .into_iter()
        .map(|(t_us, at, scale)| Keyframe { t_us, transform: transform(at, scale), ease: Ease::Smooth })
        .collect();
    Ok(Plan {
        clip_id: clip.id.clone(),
        clicks,
        zooms,
        scale,
        follows,
        commands: vec![
            update(&clip.id, transform(start, base.scale)),
            EditCmd::SetKeyframes { clip_id: clip.id.clone(), keyframes: keyframes.clone() },
        ],
        keyframes,
        transform: transform(start, base.scale),
    })
}

fn video_clip<'a>(project: &'a Project, clip_id: &str) -> Result<(&'a Clip, &'a Asset)> {
    let clip = project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video)
        .flat_map(|t| &t.clips)
        .find(|c| c.id == clip_id)
        .with_context(|| format!("CLIP_NOT_FOUND: {clip_id}"))?;
    let asset = match &clip.content {
        ClipContent::Media { asset_id, .. } => project.asset(asset_id).filter(|a| a.kind == AssetKind::Video),
        ClipContent::Text { .. }
        | ClipContent::Adjustment { .. }
        | ClipContent::Shape { .. }
        | ClipContent::Graphic { .. } => None,
    }
    .with_context(|| format!("INVALID_ARGUMENTS: {clip_id} is not a video clip"))?;
    Ok((clip, asset))
}

/// The clicks the clip shows, in timeline time: on the part of the picture its crop leaves, and not the one that
/// stopped the recording.
fn clicks(clip: &Clip, asset: &Asset, pointer: &Pointer, visible: [f32; 4]) -> Vec<Click> {
    let Some(retime) = Retime::of(clip) else { return Vec::new() };
    let [left, top, right, bottom] = visible;
    let mut clicks: Vec<Click> = pointer
        .clicks
        .iter()
        .filter(|&&(t, x, y)| kept(asset, t, y) && (left..=right).contains(&x) && (top..=bottom).contains(&y))
        .filter_map(|&(t, x, y)| {
            let offset = retime.offset_of(t as f64).round() as i64;
            (0..clip.duration_us).contains(&offset).then_some(Click { at_us: clip.start_us + offset, x, y })
        })
        .collect();
    clicks.sort_by_key(|c| c.at_us);
    clicks
}

/// Whether a click at `t` and `y` down the picture is one to zoom on: in the recording, and not the system's Stop in
/// the menu bar at its very end.
fn kept(asset: &Asset, t: i64, y: f32) -> bool {
    t < asset.duration_us && !(t >= asset.duration_us - LAST_US && y < MENU_BAR)
}

/// Clicks that share one zoom: the next joins when its zoom would start less than `APART_US` after this one ends.
fn groups(clicks: &[Click]) -> Vec<Vec<Click>> {
    let mut groups: Vec<Vec<Click>> = Vec::new();
    for &click in clicks {
        match groups.last_mut() {
            Some(group)
                if click.at_us - READY_US - IN_US < group[group.len() - 1].at_us + HOLD_US + OUT_US + APART_US =>
            {
                group.push(click)
            }
            _ => groups.push(vec![click]),
        }
    }
    groups
}

/// Where the pointer was every quarter second of the clip, in clip time and fractions of the picture, held at the edge
/// of the part the crop leaves and steadied as Reframe steadies a face. None without any pointer in the clip.
fn looks(clip: &Clip, pointer: &Pointer, visible: [f32; 4]) -> Option<(Vec<i64>, Vec<[f32; 2]>)> {
    let retime = Retime::of(clip)?;
    let [left, top, right, bottom] = visible;
    let times: Vec<i64> = (0..).map(|i| LOOK_US / 2 + i * LOOK_US).take_while(|&u| u < clip.duration_us).collect();
    let times = if times.is_empty() { vec![0] } else { times };
    let track: Vec<Option<[f32; 2]>> = times
        .iter()
        .map(|&u| {
            pointer.at(retime.source_at(u as f64) as i64).map(|[x, y]| [x.clamp(left, right), y.clamp(top, bottom)])
        })
        .collect();
    Some((times, smooth(&track)?))
}

/// Where the pointer goes on the canvas, in fractions of it: the middle of what Reels and TikTok leave free on a
/// vertical canvas, else the middle.
fn aim(canvas: &Canvas) -> [f32; 2] {
    let (w, h) = (canvas.width as f32, canvas.height as f32);
    canvas.safe_area().map_or([0.5, 0.5], |a| [(a.left + a.right) / 2.0 / w, (a.top + a.bottom) / 2.0 / h])
}

/// The position on the path of `keys` at `t`, moving between them as smooth keyframes do; `start` before the first.
fn along(start: [f32; 2], keys: &[(i64, [f32; 2])], t: i64) -> [f32; 2] {
    let i = keys.partition_point(|k| k.0 <= t);
    match (i.checked_sub(1).map(|i| keys[i]), keys.get(i).copied()) {
        (Some(a), Some(b)) => {
            let p = Ease::Smooth.at((t - a.0) as f32 / (b.0 - a.0).max(1) as f32);
            [a.1[0] + (b.1[0] - a.1[0]) * p, a.1[1] + (b.1[1] - a.1[1]) * p]
        }
        (Some(a), None) => a.1,
        (None, _) => start,
    }
}

/// The clip's picture on the canvas at its framing.
struct Frame {
    canvas: [f32; 2],
    /// The picture's size on the canvas at scale 1, which fits it inside.
    fitted: [f32; 2],
    /// Left, top, right and bottom edge of the part the crop leaves, in fractions of the picture.
    visible: [f32; 4],
    /// The clip's position, kept along a side the picture does not cover.
    base: [f32; 2],
    aim: [f32; 2],
}

impl Frame {
    fn new(canvas: &Canvas, asset: &Asset, base: &Transform) -> Frame {
        Frame {
            canvas: [canvas.width as f32, canvas.height as f32],
            fitted: fitted(canvas, asset),
            visible: Crop::visible(base.crop),
            base: [base.x, base.y],
            aim: aim(canvas),
        }
    }

    fn range(&self, scale: f32, i: usize) -> (f32, f32) {
        covering(self.canvas[i], self.fitted[i] * scale, self.visible[i], self.visible[i + 2])
    }

    /// The position at `scale` that puts the point `at` of the picture where the pointer goes, or as near as it can
    /// while the picture covers the canvas. Along a side the picture does not cover, it stays as the clip has it.
    fn position(&self, scale: f32, at: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| {
            let (low, high) = self.range(scale, i);
            if low > high + 1.0 / self.canvas[i] {
                return self.base[i];
            }
            (self.aim[i] - 0.5 - (at[i] - 0.5) * self.fitted[i] * scale / self.canvas[i]).max(low).min(high)
        })
    }

    /// Where the point `at` of the picture lands at `position` and `scale`, in fractions of the canvas.
    fn lands(&self, position: [f32; 2], scale: f32, at: [f32; 2]) -> [f32; 2] {
        [0, 1].map(|i| 0.5 + position[i] + (at[i] - 0.5) * self.fitted[i] * scale / self.canvas[i])
    }

    /// Whether the picture at `scale` covers the canvas with more than a pixel to move across or down.
    fn has_room(&self, scale: f32) -> bool {
        [0, 1].into_iter().any(|i| {
            let (low, high) = self.range(scale, i);
            (high - low) * self.canvas[i] > 1.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::{edit::new_id, pointer::VERSION};
    use std::path::PathBuf;

    /// A 30 s recording of a 1920x1080 screen with `pointer`, as one clip on a canvas `width`x`height`.
    fn recording(pointer: &Pointer, (width, height): (u32, u32)) -> (PathBuf, Project) {
        let dir = std::env::temp_dir().join(format!("clicks-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("screen.mov");
        std::fs::write(&path, "screen").unwrap();
        pointer.save(&path).unwrap();
        let mut project = Project::new("clicks");
        project.canvas.width = width;
        project.canvas.height = height;
        let asset = Asset {
            id: "screen".into(),
            name: "Safari · Docs".into(),
            path: path.to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 30_000_000,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_audio: false,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        };
        project.apply(EditCmd::AddAssets { assets: vec![asset] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "screen".into(), start_us: None, track_id: None }).unwrap();
        (dir, project)
    }

    fn pointer(clicks: &[(i64, f32, f32)]) -> Pointer {
        let mut moves = vec![(0, 0.5, 0.5)];
        moves.extend(clicks.iter().copied());
        Pointer { version: VERSION, moves, clicks: clicks.to_vec() }
    }

    fn scale_at(keys: &[Keyframe], u: i64) -> f32 {
        let i = keys.partition_point(|k| k.t_us <= u);
        match (i.checked_sub(1).map(|i| &keys[i]), keys.get(i)) {
            (Some(a), Some(b)) => {
                let p = a.ease.at((u - a.t_us) as f32 / (b.t_us - a.t_us) as f32);
                a.transform.scale + (b.transform.scale - a.transform.scale) * p
            }
            (Some(k), None) | (None, Some(k)) => k.transform.scale,
            (None, None) => 1.0,
        }
    }

    #[test]
    fn clicks_close_together_share_one_zoom_and_the_picture_never_shows_an_edge() {
        // Two clicks a second apart on the right, one far off 3 s later, then one alone after a long pause, and the
        // click that stopped the recording in its last half second.
        let clicks = [
            (4_000_000, 0.9, 0.2),
            (5_000_000, 0.92, 0.25),
            (8_000_000, 0.1, 0.9),
            (20_000_000, 0.5, 0.5),
            (29_800_000, 0.95, 0.01),
        ];
        let (dir, project) = recording(&pointer(&clicks), (1920, 1080));
        let clip = &project.tracks[0].clips[0];
        let start = clip.start_us;
        let plan = plan(&project, &clip.id, None, None).unwrap();
        assert_eq!(plan.clicks.len(), 4, "the stopping click does not count");
        assert_eq!(plan.scale, ZOOM);
        assert!(!plan.follows, "a picture that just fills the frame has no room to follow the pointer");
        let counts: Vec<usize> = plan.zooms.iter().map(|z| z.clicks).collect();
        assert_eq!(counts, [3, 1]);
        // Zoomed in before the first click, out over a little less than a second after the last one.
        let first = &plan.zooms[0];
        assert_eq!(first.start_us, start + 4_000_000 - READY_US - IN_US);
        assert_eq!(first.end_us, start + 8_000_000 + HOLD_US + OUT_US);
        let keys = &plan.keyframes;
        assert!((scale_at(keys, 4_000_000 - READY_US) - ZOOM).abs() < 1e-4);
        assert!((scale_at(keys, 7_000_000) - ZOOM).abs() < 1e-4, "it stays in between clicks close together");
        assert!((scale_at(keys, 15_000_000) - 1.0).abs() < 1e-4);
        // Everywhere, the zoomed picture covers the frame: no edge shows.
        for k in keys {
            let half = k.transform.scale / 2.0;
            assert!(k.transform.x.abs() <= half - 0.5 + 1e-4 && k.transform.y.abs() <= half - 0.5 + 1e-4, "{k:?}");
        }
        // The click on the right lands right of the middle, as far as the picture reaches.
        let on_right = keys.iter().find(|k| k.t_us == 4_000_000 - READY_US).unwrap();
        assert!(on_right.transform.x < 0.0 && on_right.transform.y > 0.0, "{on_right:?}");
        // A change only of the clips' transform and keyframes; doing it again writes the same.
        assert!(matches!(&plan.commands[..], [EditCmd::UpdateClip { .. }, EditCmd::SetKeyframes { .. }]));
        let mut applied = project.clone();
        for cmd in plan.commands {
            applied.apply(cmd).unwrap();
        }
        let again = super::plan(&applied, &clip.id, None, None).unwrap();
        assert_eq!(again.keyframes, *keys);
        // Only the chosen click, and less far.
        let one = super::plan(&project, &clip.id, Some(1.4), Some(&[start + 20_000_000])).unwrap();
        assert_eq!((one.zooms.len(), one.zooms[0].clicks, one.clicks.len()), (1, 1, 4));
        assert!(one.keyframes.iter().all(|k| k.transform.scale <= 1.4 + 1e-4));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn quick_clicks_far_apart_each_show_where_they_were_made_and_a_last_click_counts() {
        // Left, then right 350 ms later, then a click on Save in the last half second, which is no Stop.
        let clicks = [(4_000_000, 0.15, 0.5), (4_350_000, 0.85, 0.5), (29_700_000, 0.5, 0.5)];
        let (dir, project) = recording(&pointer(&clicks), (1920, 1080));
        let clip = &project.tracks[0].clips[0];
        let plan = plan(&project, &clip.id, None, None).unwrap();
        assert_eq!(plan.clicks.len(), 3);
        let frame = Frame::new(&project.canvas, project.asset("screen").unwrap(), &Transform::default());
        let at = |u: i64| {
            let i = plan.keyframes.partition_point(|k| k.t_us <= u);
            let (a, b) = (&plan.keyframes[i - 1], &plan.keyframes[i.min(plan.keyframes.len() - 1)]);
            let p = if b.t_us > a.t_us { a.ease.at((u - a.t_us) as f32 / (b.t_us - a.t_us) as f32) } else { 0.0 };
            let lerp = |f: fn(&Transform) -> f32| f(&a.transform) + (f(&b.transform) - f(&a.transform)) * p;
            ([lerp(|t| t.x), lerp(|t| t.y)], lerp(|t| t.scale))
        };
        for &(t, x, y) in &clicks[..2] {
            let (position, scale) = at(clip.start_us + t);
            let [lx, _] = frame.lands(position, scale, [x, y]);
            assert!((0.05..0.95).contains(&lx), "the click at {t} lands at {lx}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_vertical_frame_follows_the_pointer_and_zooms_a_little_further_at_clicks() {
        let mut pointer = pointer(&[(12_000_000, 0.85, 0.5)]);
        // The pointer rests on the left, then moves to the right at 6 s.
        pointer.moves = vec![(0, 0.15, 0.5), (5_000_000, 0.15, 0.5), (6_000_000, 0.85, 0.5)];
        let (dir, mut project) = recording(&pointer, (1080, 1920));
        let clip_id = project.tracks[0].clips[0].id.clone();
        // A wide picture filling the vertical frame, as Fill or Reframe leaves it.
        let fill = 1920.0 / 607.5;
        project.apply(update(&clip_id, Transform { scale: fill, ..Transform::default() })).unwrap();
        let plan = plan(&project, &clip_id, None, None).unwrap();
        assert!(plan.follows);
        assert_eq!(plan.scale, MIN_ZOOM);
        let aim = aim(&project.canvas);
        let frame = Frame::new(
            &project.canvas,
            project.asset("screen").unwrap(),
            &Transform { scale: fill, ..Transform::default() },
        );
        // Where the pointer lands on the canvas at a clip time, as the keyframes move the picture.
        let lands = |u: i64, at: [f32; 2]| {
            let k = plan.keyframes.iter().rev().find(|k| k.t_us <= u).unwrap_or(&plan.keyframes[0]);
            frame.lands([k.transform.x, k.transform.y], k.transform.scale, at)[0]
        };
        assert!((lands(1_000_000, [0.15, 0.5]) - aim[0]).abs() < 0.02, "it starts on the pointer");
        // Then follows it to the right, as far as the picture reaches.
        let right = lands(8_000_000, [0.85, 0.5]);
        assert!(right > aim[0] && right < 0.8, "{right}");
        assert!(lands(8_000_000, [0.15, 0.5]) < 0.0, "the left of the screen is out of the frame");
        let zoomed = plan.keyframes.iter().map(|k| k.transform.scale).fold(0.0, f32::max);
        assert!((zoomed - fill * MIN_ZOOM).abs() < 1e-3, "{zoomed}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_without_a_pointer_or_a_picture_in_picture_says_why() {
        let (dir, mut project) = recording(&pointer(&[(4_000_000, 0.5, 0.5)]), (1920, 1080));
        let clip_id = project.tracks[0].clips[0].id.clone();
        project.apply(update(&clip_id, Transform { scale: 0.4, x: 0.25, ..Transform::default() })).unwrap();
        let error = plan(&project, &clip_id, None, None).unwrap_err().to_string();
        assert!(error.starts_with("NOT_FRAMED"), "{error}");
        std::fs::remove_file(nuzky_engine::pointer::sidecar(&dir.join("screen.mov"))).unwrap();
        let error = plan(&project, &clip_id, None, None).unwrap_err().to_string();
        assert!(error.starts_with("NO_POINTER"), "{error}");
        assert!(recorded(&project).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
