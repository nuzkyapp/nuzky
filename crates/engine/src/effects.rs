use crate::model::{AnimationKind, Clip, ClipContent, Crop, LoopKind, Mask, Track, Transform, Transition};

const ZOOM_MAX_SCALE: f32 = 1.5;
const POP_MAX_SCALE: f32 = 1.1;
/// How far a slide and a bounce travel, as a share of the canvas.
const SLIDE: f32 = 0.3;
/// How far a swing hangs to the side when it starts, in degrees.
const SWING: f32 = 35.0;
/// The strongest blur of an entry or exit, as a share of the picture's longer side.
const ANIMATION_BLUR: f32 = 0.02;
const PULSE: f32 = 0.08;
const JELLY: f32 = 0.1;

/// How a clip is drawn at a moment: its own transform with its animations, and what they do that a transform cannot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub transform: Transform,
    /// The share of a text a typewriter has written.
    pub reveal: f32,
    /// Width and height, times the transform's scale.
    pub stretch: [f32; 2],
    /// Offset in shares of the layer's own width and height, along its own axes.
    pub shift: [f32; 2],
    /// Degrees clockwise about the middle of the layer's top edge.
    pub hinge: f32,
    /// The part of what the crop leaves that shows: left, top, right and bottom, 0..1.
    pub window: [f32; 4],
    /// A share of the picture's longer side.
    pub blur: f32,
}

impl Pose {
    fn still(transform: Transform) -> Self {
        Self {
            transform,
            reveal: 1.0,
            stretch: [1.0; 2],
            shift: [0.0; 2],
            hinge: 0.0,
            window: [0.0, 0.0, 1.0, 1.0],
            blur: 0.0,
        }
    }

    /// Nothing of the layer shows.
    pub fn hidden(&self) -> bool {
        let [left, top, right, bottom] = self.window;
        self.transform.opacity <= 0.0
            || self.transform.scale <= 0.0
            || self.reveal <= 0.0
            || self.stretch.iter().any(|s| *s < 1e-3)
            || right - left < 1e-3
            || bottom - top < 1e-3
    }
}

/// The most the clip's animations enlarge it, so its frames are decoded large enough for the largest.
pub fn max_animation_scale(clip: &Clip) -> f32 {
    let ends: f32 = [(clip.anim_in, false), (clip.anim_out, true)]
        .into_iter()
        .map(|(animation, exiting)| match animation.filter(|a| a.duration_us > 0).map(|a| a.kind) {
            Some(AnimationKind::ZoomIn) if exiting => ZOOM_MAX_SCALE,
            Some(AnimationKind::ZoomOut) if !exiting => ZOOM_MAX_SCALE,
            Some(AnimationKind::Pop) => POP_MAX_SCALE,
            _ => 1.0,
        })
        .product();
    ends * match clip.anim_loop.map(|l| l.kind) {
        Some(LoopKind::Pulse) => 1.0 + PULSE,
        Some(LoopKind::Jelly) => 1.0 + JELLY,
        _ => 1.0,
    }
}

/// How far a loop moves a layer from where it rests: across and down in shares of the canvas, in degrees either way,
/// and the share it is squashed by.
struct Reach {
    x: f32,
    y: f32,
    turn: f32,
    squash: f32,
}

fn reach(kind: LoopKind) -> Reach {
    let still = Reach { x: 0.0, y: 0.0, turn: 0.0, squash: 0.0 };
    match kind {
        LoopKind::Bounce => Reach { y: 0.05, ..still },
        LoopKind::Float => Reach { x: 0.006, y: 0.02, ..still },
        LoopKind::Sway => Reach { turn: 4.0, ..still },
        LoopKind::Shake => Reach { x: 0.02, y: 0.02, turn: 2.0, ..still },
        LoopKind::Jelly => Reach { squash: JELLY, ..still },
        LoopKind::Pulse | LoopKind::Spin | LoopKind::Blink => still,
    }
}

/// How much larger a layer is drawn while it loops, so that its edges stay outside the canvas wherever the loop takes
/// it. `canvas` is the canvas around the layer's middle and `shown` the part of the layer its crop leaves, both as left,
/// top, right and bottom from that middle, `size` the canvas's; `shown` covers `canvas`.
pub fn loop_headroom(kind: LoopKind, canvas: [f32; 4], shown: [f32; 4], size: [f32; 2]) -> f32 {
    let Reach { x, y, turn, squash } = reach(kind);
    let mut needed = 1.0_f32;
    for degrees in [-turn, 0.0, turn] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        for (cx, cy) in [(0, 1), (2, 1), (2, 3), (0, 3)].map(|(h, v)| (canvas[h], canvas[v])) {
            let at = [cx * cos + cy * sin, cy * cos - cx * sin];
            for (axis, travel) in
                [x * size[0] + y * size[1] * sin.abs(), y * size[1] + x * size[0] * sin.abs()].into_iter().enumerate()
            {
                let edge = if at[axis] < 0.0 { -shown[axis] } else { shown[axis + 2] };
                needed = needed.max((at[axis].abs() + travel) / edge.max(1.0));
            }
        }
    }
    needed / (1.0 - squash)
}

pub use crate::retime::source_time;

pub fn transition_window(clip: &Clip) -> Option<(i64, i64)> {
    let d = clip.transition_in?.duration_us;
    (d > 0).then_some((clip.start_us - d / 2, clip.start_us - d / 2 + d))
}

pub fn transition_at(track: &Track, t_us: i64) -> Option<(&Clip, &Clip, Transition, f32)> {
    if track.id != crate::edit::MAIN_TRACK {
        return None;
    }
    track.clips.windows(2).find_map(|pair| {
        let b = &pair[1];
        let (start, end) = transition_window(b)?;
        if t_us < start || t_us >= end {
            return None;
        }
        Some((&pair[0], b, b.transition_in?, (t_us - start) as f32 / (end - start) as f32))
    })
}

/// The clip's own transform at a timeline time: its keyframes followed, without its animations.
pub fn framing_at(clip: &Clip, t_us: i64) -> Transform {
    let base = match clip.content {
        ClipContent::Media { transform, .. }
        | ClipContent::Text { transform, .. }
        | ClipContent::Shape { transform, .. }
        | ClipContent::Graphic { transform, .. } => transform,
        ClipContent::Adjustment { .. } => Transform::default(),
    };
    keyframed(clip, t_us - clip.start_us).unwrap_or(base)
}

/// The clip's transform at a timeline time with its animations, and the share of its text a typewriter has written.
pub fn transform_at(clip: &Clip, t_us: i64) -> (Transform, f32) {
    let pose = pose_at(clip, t_us);
    (pose.transform, pose.reveal)
}

pub fn pose_at(clip: &Clip, t_us: i64) -> Pose {
    let u = t_us - clip.start_us;
    let mut pose = Pose::still(framing_at(clip, t_us));
    if let Some(looped) = clip.anim_loop {
        let looped = looped.bounded();
        repeat(&mut pose, looped.kind, looped.later(u).offset_us as f32 / looped.duration_us as f32);
    }
    for (animation, exiting) in [(clip.anim_in, false), (clip.anim_out, true)] {
        let Some(animation) = animation.filter(|a| a.duration_us > 0) else { continue };
        let duration = animation.duration_us.min(clip.duration_us).max(1);
        let elapsed = if exiting { u - (clip.duration_us - duration) } else { u };
        let progress = (elapsed as f32 / duration as f32).clamp(0.0, 1.0);
        let eased = if exiting { progress.powi(3) } else { 1.0 - (1.0 - progress).powi(3) };
        let visible = if exiting { 1.0 - eased } else { eased };
        if animation.kind == AnimationKind::Typewriter && matches!(clip.content, ClipContent::Text { .. }) {
            pose.reveal *= visible;
        } else {
            animate(&mut pose, animation.kind, progress, eased, exiting);
        }
    }
    pose
}

fn keyframed(clip: &Clip, u: i64) -> Option<Transform> {
    let first = clip.keyframes.first()?;
    if u <= first.t_us {
        return Some(first.transform);
    }
    for pair in clip.keyframes.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        // At a keyframe's own time it holds, mask shape and inversion included.
        if u < b.t_us {
            let p = a.ease.at((u - a.t_us) as f32 / (b.t_us - a.t_us).max(1) as f32);
            let lerp = |a: f32, b: f32| a + (b - a) * p;
            // A keyframe without a crop shows the whole layer.
            let crop = (a.transform.crop.is_some() || b.transform.crop.is_some()).then(|| {
                let (a, b) = (a.transform.crop.unwrap_or_default(), b.transform.crop.unwrap_or_default());
                Crop {
                    left: lerp(a.left, b.left),
                    top: lerp(a.top, b.top),
                    right: lerp(a.right, b.right),
                    bottom: lerp(a.bottom, b.bottom),
                }
            });
            // The shape and its inversion hold until the next keyframe; its place, size, turn and feather move.
            let mask = match (a.transform.mask, b.transform.mask) {
                (Some(m), Some(n)) if (m.kind, m.invert) == (n.kind, n.invert) => Some(Mask {
                    x: lerp(m.x, n.x),
                    y: lerp(m.y, n.y),
                    width: lerp(m.width, n.width),
                    height: lerp(m.height, n.height),
                    rotation: lerp(m.rotation, n.rotation),
                    feather: lerp(m.feather, n.feather),
                    ..m
                }),
                (mask, _) => mask,
            };
            return Some(Transform {
                x: lerp(a.transform.x, b.transform.x),
                y: lerp(a.transform.y, b.transform.y),
                scale: lerp(a.transform.scale, b.transform.scale),
                rotation: lerp(a.transform.rotation, b.transform.rotation),
                opacity: lerp(a.transform.opacity, b.transform.opacity),
                crop,
                mask,
            });
        }
    }
    clip.keyframes.last().map(|k| k.transform)
}

/// Puts `kind` on the pose at `progress` of its time and `p` of its way, both 0..=1.
fn animate(pose: &mut Pose, kind: AnimationKind, progress: f32, p: f32, exiting: bool) {
    use AnimationKind::*;
    let visible = if exiting { 1.0 - p } else { p };
    let away = 1.0 - visible;
    // How much of the time is left before the layer rests, or has passed since it did.
    let left = if exiting { progress } else { 1.0 - progress };
    if left <= 0.0 {
        return;
    }
    let t = &mut pose.transform;
    let opaque_after = |share: f32| ((1.0 - left) / share).clamp(0.0, 1.0);
    t.opacity *= match kind {
        Wipe | Rise => 1.0,
        Flip | Swing | Bounce | Spin => opaque_after(0.3),
        _ => visible,
    };
    let side = if exiting { -1.0 } else { 1.0 };
    match kind {
        Fade | Typewriter => {}
        ZoomIn => t.scale *= if exiting { 1.0 + (ZOOM_MAX_SCALE - 1.0) * p } else { 0.5 + 0.5 * p },
        ZoomOut => t.scale *= if exiting { 1.0 - 0.5 * p } else { ZOOM_MAX_SCALE - (ZOOM_MAX_SCALE - 1.0) * p },
        Pop => {
            t.scale *= if p < 0.7 {
                let start = if exiting { 1.0 } else { 0.0 };
                start + (POP_MAX_SCALE - start) * p / 0.7
            } else {
                let end = if exiting { 0.0 } else { 1.0 };
                POP_MAX_SCALE + (end - POP_MAX_SCALE) * (p - 0.7) / 0.3
            }
        }
        SlideUp => t.y += side * SLIDE * away,
        SlideDown => t.y -= side * SLIDE * away,
        SlideLeft => t.x += side * SLIDE * away,
        SlideRight => t.x -= side * SLIDE * away,
        Blur => pose.blur += ANIMATION_BLUR * away,
        Spin => {
            t.rotation -= side * 180.0 * away;
            t.scale *= visible;
        }
        // Two and a half swings that die away.
        Swing => pose.hinge += SWING * left * left * (2.5 * std::f32::consts::TAU * (1.0 - left)).cos(),
        Bounce => t.y -= SLIDE * drop(left),
        Flip => pose.stretch[0] *= (std::f32::consts::FRAC_PI_2 * visible).sin(),
        Wipe => pose.window = if exiting { [away, 0.0, 1.0, 1.0] } else { [0.0, 0.0, visible, 1.0] },
        Rise => {
            pose.window = if exiting { [0.0, away, 1.0, 1.0] } else { [0.0, 0.0, 1.0, visible] };
            pose.shift[1] += side * away;
        }
    }
}

/// How high above the ground something dropped from 1 is with `left` of its time to go: it lands three times, each
/// bounce lower.
fn drop(left: f32) -> f32 {
    const FALL: f32 = 7.5625;
    let t = 1.0 - left;
    let bounce = |middle: f32, top: f32| top - FALL * (t - middle).powi(2);
    if t < 1.0 / 2.75 {
        1.0 - FALL * t * t
    } else if t < 2.0 / 2.75 {
        bounce(1.5 / 2.75, 0.25)
    } else if t < 2.5 / 2.75 {
        bounce(2.25 / 2.75, 0.0625)
    } else {
        bounce(2.625 / 2.75, 0.015625)
    }
}

/// Puts a loop on the pose at `phase` of its round, 0..1. Every loop is at rest at 0, so a clip starts as it is.
fn repeat(pose: &mut Pose, kind: LoopKind, phase: f32) {
    let wave = (std::f32::consts::TAU * phase).sin();
    let swell = (1.0 - (std::f32::consts::TAU * phase).cos()) / 2.0;
    let Reach { x, y, turn, squash } = reach(kind);
    let t = &mut pose.transform;
    match kind {
        LoopKind::Pulse => t.scale *= 1.0 + PULSE * swell,
        LoopKind::Bounce => t.y -= y * 4.0 * phase * (1.0 - phase),
        LoopKind::Float => {
            t.y -= y * wave;
            t.x += x * (2.0 * std::f32::consts::TAU * phase).sin();
        }
        LoopKind::Sway => t.rotation += turn * wave,
        // Waves of whole numbers a round, so the end of one meets the start of the next.
        LoopKind::Shake => {
            let wave = |n: f32| (n * std::f32::consts::TAU * phase).sin();
            t.x += x * (wave(3.0) + wave(5.0)) / 2.0;
            t.y += y * (wave(4.0) - wave(7.0)) / 2.0;
            t.rotation += turn * wave(2.0);
        }
        LoopKind::Spin => t.rotation += 360.0 * phase,
        // On for three fifths of a round, with a short fade so it does not flicker between two frames.
        LoopKind::Blink => t.opacity *= 1.0 - ((phase - 0.55) / 0.05).min((1.0 - phase) / 0.05).clamp(0.0, 1.0),
        LoopKind::Jelly => {
            pose.stretch[0] *= 1.0 + squash * wave;
            pose.stretch[1] *= 1.0 - squash * wave;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Animation, Ease, Keyframe, LoopAnimation, MaskKind, TransitionKind};

    fn clip() -> Clip {
        Clip::new(
            "test".into(),
            1_000_000,
            4_000_000,
            ClipContent::Media {
                asset_id: "a".into(),
                source_in_us: 500_000,
                speed: 2.0,
                keep_pitch: false,
                reverse: false,
                ramp: Vec::new(),
                volume: 1.0,
                transform: Transform::default(),
                adjust: Default::default(),
                fade_in_us: 0,
                fade_out_us: 0,
                clean_voice: false,
                dereverb: 0.0,
                normalize: false,
                leveler: 0.0,
                shape: None,
                duck_db: 0.0,
                mono: Default::default(),
                background: Default::default(),
                eye_contact: false,
                log: Default::default(),
                lut: Default::default(),
            },
        )
    }

    #[test]
    fn decode_scale_ignores_zero_length_animations() {
        let mut c = clip();
        c.anim_in = Some(Animation { kind: AnimationKind::ZoomOut, duration_us: 0 });
        c.anim_out = Some(Animation { kind: AnimationKind::Pop, duration_us: 0 });
        assert_eq!(max_animation_scale(&c), 1.0);
        c.anim_in.as_mut().unwrap().duration_us = 1_000_000;
        assert_eq!(max_animation_scale(&c), ZOOM_MAX_SCALE);
        c.anim_out.as_mut().unwrap().duration_us = 1_000_000;
        assert_eq!(max_animation_scale(&c), ZOOM_MAX_SCALE * POP_MAX_SCALE);
    }

    #[test]
    fn source_speed_and_keyframe_holds() {
        let mut c = clip();
        assert_eq!(source_time(&c, 2_000_000), 2_500_000);
        assert_eq!(source_time(&c, 0), 500_000);
        let crop = Crop { left: 0.2, top: 0.0, right: 0.4, bottom: 0.1 };
        let circle = Mask { x: 0.1, width: 0.2, height: 0.4, feather: 0.2, ..Mask::default() };
        let a = Transform {
            x: -0.5,
            y: 0.2,
            scale: 0.5,
            rotation: -90.0,
            opacity: 0.2,
            crop: Some(crop),
            mask: Some(circle),
        };
        let wide = Mask { x: 0.3, width: 0.6, rotation: 90.0, ..circle };
        let b = Transform { x: 0.5, y: 0.6, scale: 1.5, rotation: 90.0, opacity: 0.8, crop: None, mask: Some(wide) };
        c.keyframes = vec![
            Keyframe { t_us: 0, transform: a, ease: Ease::Linear },
            Keyframe { t_us: 2_000_000, transform: b, ease: Ease::Linear },
        ];
        assert_eq!(transform_at(&c, 0).0, a);
        assert_eq!(transform_at(&c, 5_000_000).0, b);
        let mid = transform_at(&c, 2_000_000).0;
        assert_eq!((mid.x, mid.scale, mid.rotation, mid.opacity), (0.0, 1.0, 0.0, 0.5));
        assert!((mid.y - 0.4).abs() < 1e-6);
        // The crop eases towards the keyframe that shows the whole layer.
        assert_eq!(mid.crop, Some(Crop { left: 0.1, top: 0.0, right: 0.2, bottom: 0.05 }));
        c.keyframes[0].transform.crop = None;
        assert_eq!(transform_at(&c, 2_000_000).0.crop, None);
        // The mask moves, grows and turns; another shape or an inverted one holds until its keyframe.
        let m = mid.mask.unwrap();
        assert!((m.x - 0.2).abs() < 1e-6 && (m.width - 0.4).abs() < 1e-6 && m.rotation == 45.0 && m.height == 0.4);
        let linear = Mask { kind: MaskKind::Linear, ..wide };
        c.keyframes[1].transform.mask = Some(linear);
        assert_eq!(transform_at(&c, 2_000_000).0.mask, Some(circle));
        assert_eq!(transform_at(&c, 2_999_999).0.mask, Some(circle));
        assert_eq!(transform_at(&c, 3_000_000).0.mask, Some(linear), "the keyframe's own frame shows its shape");
        c.keyframes[1].transform.mask = Some(Mask { invert: true, ..wide });
        assert_eq!(transform_at(&c, 2_000_000).0.mask, Some(circle));
        c.keyframes[1].transform.mask = Some(wide);
        // A smooth keyframe starts and ends its way to the next one gently: a quarter of the time
        // covers 15.6 % of the way, half the time half of it.
        c.keyframes[0].ease = Ease::Smooth;
        assert!((transform_at(&c, 1_500_000).0.scale - 0.65625).abs() < 1e-6);
        assert!((transform_at(&c, 2_000_000).0.scale - 1.0).abs() < 1e-6);
        // Ease in covers 1.6 % of the way in the first quarter of the time and speeds up; ease out covers 57.8 % and
        // slows down into the next keyframe. Both reach it on time.
        for (ease, quarter, half) in [(Ease::EaseIn, 0.515625, 0.625), (Ease::EaseOut, 1.078125, 1.375)] {
            c.keyframes[0].ease = ease;
            assert!((transform_at(&c, 1_500_000).0.scale - quarter).abs() < 1e-6, "{ease:?}");
            assert!((transform_at(&c, 2_000_000).0.scale - half).abs() < 1e-6, "{ease:?}");
            assert_eq!(transform_at(&c, 3_000_000).0, b, "{ease:?}");
        }
    }

    #[test]
    fn animation_curves_and_directions() {
        use AnimationKind::*;
        for kind in [Fade, ZoomIn, ZoomOut, SlideUp, SlideDown, SlideLeft, SlideRight, Pop, Typewriter] {
            for exiting in [false, true] {
                let mut c = clip();
                let a = Some(Animation { kind, duration_us: 1_000_000 });
                if exiting {
                    c.anim_out = a;
                } else {
                    c.anim_in = a;
                }
                let start = if exiting { c.end_us() - 1_000_000 } else { c.start_us };
                for (offset, expected) in [
                    (0, if exiting { 1.0 } else { 0.0 }),
                    (500_000, 0.875),
                    (1_000_000, if exiting { 0.0 } else { 1.0 }),
                ] {
                    assert!((transform_at(&c, start + offset).0.opacity - expected).abs() < 1e-6);
                }
                let mid = transform_at(&c, start + 500_000).0;
                if kind == SlideUp {
                    assert!((mid.y - if exiting { -0.0375 } else { 0.0375 }).abs() < 1e-6);
                }
                if kind == ZoomIn {
                    assert!((mid.scale - if exiting { 1.0625 } else { 0.9375 }).abs() < 1e-6);
                }
                if kind == ZoomOut {
                    assert!((mid.scale - if exiting { 0.9375 } else { 1.0625 }).abs() < 1e-6);
                }
            }
        }
        let mut pose = Pose::still(Transform::default());
        animate(&mut pose, Pop, 0.7, 0.7, false);
        assert!((pose.transform.scale - 1.1).abs() < 1e-6);
    }

    /// Every entry ends and every exit starts on the clip as it is, every entry starts and every exit ends with nothing
    /// of it showing, and past them the clip is still.
    #[test]
    fn every_animation_starts_from_nothing_and_rests_on_the_clip() {
        for kind in AnimationKind::ALL {
            for exiting in [false, true] {
                let mut c = clip();
                let animation = Some(Animation { kind, duration_us: 1_000_000 });
                let (gone, rest) = if exiting {
                    c.anim_out = animation;
                    (c.end_us(), c.end_us() - 1_000_000)
                } else {
                    c.anim_in = animation;
                    (c.start_us, c.start_us + 1_000_000)
                };
                let still = Pose::still(Transform::default());
                let pose = pose_at(&c, rest);
                assert!((pose.transform.y - still.transform.y).abs() < 1e-5, "{kind:?} exiting {exiting}: {pose:?}");
                let settled = Pose { transform: still.transform, ..pose };
                assert!(settled == still && (pose.transform.scale - 1.0).abs() < 1e-5, "{kind:?} {exiting}: {pose:?}");
                assert_eq!(pose_at(&c, c.start_us + c.duration_us / 2), still, "{kind:?} is still in the middle");
                assert!(pose_at(&c, gone).hidden(), "{kind:?} exiting {exiting} still shows at its far end");
                let mid = if exiting { c.end_us() - 500_000 } else { c.start_us + 500_000 };
                assert!(!pose_at(&c, mid).hidden() && pose_at(&c, mid) != still, "{kind:?} moves half way");
            }
        }
    }

    #[test]
    fn a_loop_starts_at_rest_repeats_and_goes_on_across_a_split() {
        let near = |a: Pose, b: Pose| {
            let values = |p: Pose| {
                [p.transform.x, p.transform.y, p.transform.scale, p.transform.opacity, p.stretch[0], p.stretch[1]]
            };
            let turn = (a.transform.rotation - b.transform.rotation).rem_euclid(360.0);
            turn.min(360.0 - turn) < 0.05 && values(a).iter().zip(values(b)).all(|(x, y)| (x - y).abs() < 1e-3)
        };
        for kind in LoopKind::ALL {
            let mut c = clip();
            let looped = LoopAnimation { kind, duration_us: 1_200_000, offset_us: 0 };
            c.anim_loop = Some(looped);
            let at = |c: &Clip, u: i64| pose_at(c, c.start_us + u);
            assert!(near(at(&c, 0), Pose::still(Transform::default())), "{kind:?} starts at rest");
            assert!(!near(at(&c, 0), at(&c, 400_000)), "{kind:?} moves");
            assert!(near(at(&c, 400_000), at(&c, 1_600_000)), "{kind:?} repeats");
            assert!(near(at(&c, 1_199_999), at(&c, 1_200_001)), "{kind:?} joins its rounds");
            let mut second = c.clone();
            second.start_us += 1_700_000;
            second.anim_loop = Some(looped.later(1_700_000));
            for u in [0, 333_333, 900_000] {
                assert!(near(at(&second, u), at(&c, 1_700_000 + u)), "{kind:?} jumps at a split");
            }
        }
        // A file edited by hand to a round of nothing still draws.
        let mut c = clip();
        c.anim_loop = Some(LoopAnimation { kind: LoopKind::Spin, duration_us: 0, offset_us: -5 });
        assert!(pose_at(&c, 1_300_000).transform.rotation.is_finite());
    }

    /// The corners of the canvas stay inside a layer that covered it, wherever its loop takes it and wherever in it the
    /// canvas lies, and a layer with room to spare is enlarged less.
    #[test]
    fn a_loop_never_shows_the_edges_of_a_layer_that_covers_the_canvas() {
        let whole = [-0.5, -0.5, 0.5, 0.5];
        // The layer's sides from its middle, in canvases, and how far its middle lies from the canvas's.
        let layers =
            [(whole, [0.0, 0.0]), ([-1.58, -0.5, 1.58, 0.5], [0.0, 0.0]), ([-2.12, -0.5, 2.12, 0.5], [1.62, 0.0])];
        for [w, h] in [[1080.0_f32, 1920.0_f32], [1920.0, 1080.0], [1080.0, 1080.0]] {
            for kind in LoopKind::ALL.into_iter().filter(|k| *k != LoopKind::Spin) {
                for (sides, [ox, oy]) in layers {
                    let scaled = |r: [f32; 4]| [r[0] * w, r[1] * h, r[2] * w, r[3] * h];
                    let canvas = [-0.5 - ox, -0.5 - oy, 0.5 - ox, 0.5 - oy];
                    let room = loop_headroom(kind, scaled(canvas), scaled(sides), [w, h]);
                    assert!((1.0..1.6).contains(&room), "{kind:?} on {w} × {h} enlarges {room} times");
                    let mut c = clip();
                    c.anim_loop = Some(LoopAnimation { kind, duration_us: 1_000_000, offset_us: 0 });
                    for step in 0..200 {
                        let pose = pose_at(&c, c.start_us + step * 5_000);
                        let t = pose.transform;
                        let (sin, cos) = t.rotation.to_radians().sin_cos();
                        for (x, y) in [(0, 1), (2, 1), (2, 3), (0, 3)].map(|(a, b)| (canvas[a], canvas[b])) {
                            let (dx, dy) = ((x - t.x) * w, (y - t.y) * h);
                            for (axis, at) in [dx * cos + dy * sin, dy * cos - dx * sin].into_iter().enumerate() {
                                let grown = room * t.scale * pose.stretch[axis];
                                let (low, high) = (scaled(sides)[axis] * grown, scaled(sides)[axis + 2] * grown);
                                assert!(
                                    low - 0.5 <= at && at <= high + 0.5,
                                    "{kind:?} on {w} × {h} shows an edge at {step}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn centred_transition_progress() {
        let mut b = clip();
        b.transition_in = Some(Transition { kind: TransitionKind::Dissolve, duration_us: 1_000_000 });
        let track = Track {
            id: "main".into(),
            kind: crate::model::TrackKind::Video,
            name: String::new(),
            muted: false,
            hidden: false,
            keep_in_place: false,
            clips: vec![clip(), b],
            translation: None,
        };
        assert!(transition_at(&track, 499_999).is_none());
        for (t, p) in [(500_000, 0.0), (1_000_000, 0.5), (1_499_999, 0.999999)] {
            assert!((transition_at(&track, t).unwrap().3 - p).abs() < 1e-6);
        }
        assert!(transition_at(&track, 1_500_000).is_none());
    }
}
