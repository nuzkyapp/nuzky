use crate::model::{
    AnimationKind, Clip, ClipContent, Crop, Keyframe, LoopKind, Mask, Masks, Track, Transform, Transition,
};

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
#[derive(Clone, Debug, PartialEq)]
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
/// it. `canvas` is the canvas around the middle of what shows of the layer, as left, top, right and bottom, `half` half
/// the width and height of what shows, which covers the canvas, and `size` the canvas's.
pub fn loop_headroom(kind: LoopKind, canvas: [f32; 4], half: [f32; 2], size: [f32; 2]) -> f32 {
    let Reach { x, y, turn, squash } = reach(kind);
    let mut needed = 1.0_f32;
    for degrees in [-turn, 0.0, turn] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let (across, down) = (x * size[0] + y * size[1] * sin.abs(), y * size[1] + x * size[0] * sin.abs());
        for (cx, cy) in [(0, 1), (2, 1), (2, 3), (0, 3)].map(|(h, v)| (canvas[h], canvas[v])) {
            needed = needed.max(((cx * cos + cy * sin).abs() + across) / half[0]);
            needed = needed.max(((cy * cos - cx * sin).abs() + down) / half[1]);
        }
    }
    needed / (1.0 - squash)
}

pub use crate::retime::source_time;

pub fn transition_window(clip: &Clip) -> Option<(i64, i64)> {
    let d = clip.transition_in.as_ref()?.duration_us;
    (d > 0).then_some((clip.start_us - d / 2, clip.start_us - d / 2 + d))
}

pub fn transition_at(track: &Track, t_us: i64) -> Option<(&Clip, &Clip, &Transition, f32)> {
    if track.id != crate::edit::MAIN_TRACK {
        return None;
    }
    track.clips.windows(2).find_map(|pair| {
        let b = &pair[1];
        let (start, end) = transition_window(b)?;
        if t_us < start || t_us >= end {
            return None;
        }
        Some((&pair[0], b, b.transition_in.as_ref()?, (t_us - start) as f32 / (end - start) as f32))
    })
}

/// The clip's own transform at a timeline time: its keyframes followed, without its animations.
pub fn framing_at(clip: &Clip, t_us: i64) -> Transform {
    keyframed(clip, t_us - clip.start_us).or_else(|| clip.own_transform().cloned()).unwrap_or_default()
}

/// The clip's transform at a timeline time with its animations, and the share of its text a typewriter has written.
pub fn transform_at(clip: &Clip, t_us: i64) -> (Transform, f32) {
    let pose = pose_at(clip, t_us);
    (pose.transform, pose.reveal)
}

/// The clip's pose with its loop alone, without its entry and exit.
pub fn looped_at(clip: &Clip, t_us: i64) -> Pose {
    let mut pose = Pose::still(framing_at(clip, t_us));
    if let Some(looped) = clip.anim_loop {
        let looped = looped.bounded();
        let phase = looped.later(t_us - clip.start_us).offset_us as f32 / looped.duration_us as f32;
        repeat(&mut pose, looped.kind, phase);
    }
    pose
}

pub fn pose_at(clip: &Clip, t_us: i64) -> Pose {
    let u = t_us - clip.start_us;
    let mut pose = looped_at(clip, t_us);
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
        return Some(first.transform.clone());
    }
    for pair in clip.keyframes.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        // At a keyframe's own time it holds, mask shape and inversion included.
        if u < b.t_us {
            return Some(between(a, b, a.ease.at((u - a.t_us) as f32 / (b.t_us - a.t_us).max(1) as f32)));
        }
    }
    clip.keyframes.last().map(|k| k.transform.clone())
}

/// The values `p` of the way from `a` to `b`; past either of them they stop where a layer could not be drawn.
fn between(a: &Keyframe, b: &Keyframe, p: f32) -> Transform {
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
    let (from, to) = (&a.transform.masks, &b.transform.masks);
    let masks = if from.len() == to.len() {
        let moved = from.iter().zip(to.iter()).map(|(m, n)| match m.same_shape(n) {
            true => Mask {
                x: lerp(m.x, n.x),
                y: lerp(m.y, n.y),
                width: lerp(m.width, n.width),
                height: lerp(m.height, n.height),
                rotation: lerp(m.rotation, n.rotation),
                feather: lerp(m.feather, n.feather),
                ..m.clone()
            },
            false => m.clone(),
        });
        Masks(moved.collect())
    } else {
        from.clone()
    };
    let moved = Transform {
        x: lerp(a.transform.x, b.transform.x),
        y: lerp(a.transform.y, b.transform.y),
        scale: lerp(a.transform.scale, b.transform.scale),
        rotation: lerp(a.transform.rotation, b.transform.rotation),
        opacity: lerp(a.transform.opacity, b.transform.opacity),
        crop,
        masks,
    };
    if (0.0..=1.0).contains(&p) { moved } else { drawable(moved) }
}

/// The least size an overshoot leaves of a layer, its crop and its masks.
const LEAST: f32 = 0.01;

fn drawable(t: Transform) -> Transform {
    let sides = |from: f32, to: f32| {
        let (from, to) = (from.max(0.0), to.max(0.0));
        let fits = ((1.0 - LEAST) / (from + to).max(LEAST)).min(1.0);
        (from * fits, to * fits)
    };
    Transform {
        scale: t.scale.max(LEAST),
        opacity: t.opacity.clamp(0.0, 1.0),
        crop: t.crop.map(|c| {
            let ((left, right), (top, bottom)) = (sides(c.left, c.right), sides(c.top, c.bottom));
            Crop { left, top, right, bottom }
        }),
        masks: Masks(
            t.masks
                .0
                .into_iter()
                .map(|m| Mask {
                    width: m.width.max(LEAST),
                    height: m.height.max(LEAST),
                    feather: m.feather.clamp(0.0, 1.0),
                    ..m
                })
                .collect(),
        ),
        ..t
    }
}

/// Every transform a clip's keyframes lead through at its furthest: their own, and where a curve overshoots them.
pub fn extremes(clip: &Clip) -> Vec<Transform> {
    let mut out: Vec<Transform> = clip.keyframes.iter().map(|k| k.transform.clone()).collect();
    for pair in clip.keyframes.windows(2) {
        let (low, high) = pair[0].ease.reach();
        out.extend(
            [low, high].into_iter().filter(|p| !(0.0..=1.0).contains(p)).map(|p| between(&pair[0], &pair[1], p)),
        );
    }
    out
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
    use crate::model::{Ease, LoopAnimation, MaskKind};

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
            },
        )
    }

    #[test]
    fn source_speed_and_keyframe_holds() {
        use crate::retime::NEAR_US;
        let mut c = clip();
        assert_eq!(source_time(&c, 2_000_000), 2_500_000 + NEAR_US);
        assert_eq!(source_time(&c, 0), 500_000 + NEAR_US);
        let crop = Crop { left: 0.2, top: 0.0, right: 0.4, bottom: 0.1 };
        let circle = Mask { x: 0.1, width: 0.2, height: 0.4, feather: 0.2, ..Mask::default() };
        let a = Transform {
            x: -0.5,
            y: 0.2,
            scale: 0.5,
            rotation: -90.0,
            opacity: 0.2,
            crop: Some(crop),
            masks: circle.clone().into(),
        };
        let linear_at = |x: f32| Mask { kind: MaskKind::Linear, x, ..Mask::default() };
        let wide = Mask { x: 0.3, width: 0.6, rotation: 90.0, ..circle.clone() };
        let b = Transform {
            x: 0.5,
            y: 0.6,
            scale: 1.5,
            rotation: 90.0,
            opacity: 0.8,
            crop: None,
            masks: wide.clone().into(),
        };
        c.keyframes = vec![
            Keyframe { t_us: 0, transform: a.clone(), ease: Ease::Linear },
            Keyframe { t_us: 2_000_000, transform: b.clone(), ease: Ease::Linear },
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
        let m = &mid.masks[0];
        assert!((m.x - 0.2).abs() < 1e-6 && (m.width - 0.4).abs() < 1e-6 && m.rotation == 45.0 && m.height == 0.4);
        let linear = Mask { kind: MaskKind::Linear, ..wide.clone() };
        c.keyframes[1].transform.masks = linear.clone().into();
        assert_eq!(transform_at(&c, 2_000_000).0.masks, circle.clone().into());
        assert_eq!(transform_at(&c, 2_999_999).0.masks, circle.clone().into());
        assert_eq!(transform_at(&c, 3_000_000).0.masks, linear.into(), "the keyframe's own frame shows its shape");
        c.keyframes[1].transform.masks = Mask { invert: true, ..wide.clone() }.into();
        assert_eq!(transform_at(&c, 2_000_000).0.masks, circle.clone().into());
        c.keyframes[0].transform.masks = Masks(vec![linear_at(0.0), circle.clone()]);
        c.keyframes[1].transform.masks = Masks(vec![Mask { invert: true, ..linear_at(1.0) }, wide.clone()]);
        let both = transform_at(&c, 2_000_000).0.masks;
        assert_eq!((both[0].x, both[1].rotation), (0.0, 45.0));
        c.keyframes[1].transform.masks = wide.clone().into();
        assert_eq!(transform_at(&c, 2_000_000).0.masks.len(), 2);
        c.keyframes[0].transform.masks = circle.into();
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
        // The handles Smooth stands for draw Smooth, so a curve starts from the preset it is dragged out of.
        for t_us in (1_000_000..3_000_000).step_by(50_000) {
            c.keyframes[0].ease = Ease::Smooth;
            let smooth = transform_at(&c, t_us).0.scale;
            c.keyframes[0].ease = Ease::Curve([1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0]);
            assert!((transform_at(&c, t_us).0.scale - smooth).abs() < 1e-5, "{t_us}");
        }
    }

    /// An overshoot carries the layer past the next keyframe and back, and a layer that shrinks or fades out stops
    /// where it could no longer be drawn instead of turning inside out.
    #[test]
    fn a_curve_overshoots_and_stops_where_a_layer_cannot_be_drawn() {
        let (mut from, mut to) = (Transform::default(), Transform { x: 0.5, ..Transform::default() });
        (from.crop, to.crop) =
            (Some(Crop { left: 0.4, ..Crop::default() }), Some(Crop { right: 0.9, ..Crop::default() }));
        (from.scale, to.scale, from.opacity, to.opacity) = (2.0, 0.1, 0.0, 1.0);
        let mut c = clip();
        let ease = Ease::Curve([0.0, 1.6, 0.4, 1.6]);
        c.keyframes = [(0, from.clone()), (1_000_000, to.clone())]
            .map(|(t_us, transform)| Keyframe { t_us, transform, ease })
            .into();
        let shown: Vec<Transform> = (0..=100).map(|i| transform_at(&c, 1_000_000 + i * 10_000).0).collect();
        let furthest = shown.iter().map(|t| t.x).fold(0.0, f32::max);
        assert!((furthest - 0.5 * ease.reach().1).abs() < 1e-3 && furthest > 0.6, "{furthest}");
        assert!(extremes(&c).iter().any(|t| (t.x - furthest).abs() < 1e-3));
        for t in &shown {
            let crop = t.crop.unwrap();
            assert!(t.scale > 0.0 && (0.0..=1.0).contains(&t.opacity), "{t:?}");
            assert!(crop.left >= 0.0 && crop.right >= 0.0 && crop.left + crop.right < 1.0, "{t:?}");
        }
        assert_eq!((&shown[0], &shown[100]), (&from, &to));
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
            assert!([200_000, 900_000].iter().any(|u| !near(at(&c, 0), at(&c, *u))), "{kind:?} moves");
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
}
