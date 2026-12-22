//! Eases, keyframe tracks and the motion presets of motion graphics.

use std::collections::BTreeMap;

use crate::graphics::scene::{AnimSpec, At, PresetFull};

pub const EASES: &[&str] =
    &["linear", "in", "out", "inOut", "outQuint", "outExpo", "outBack", "spring", "hold", "swift"];

pub fn ease(name: &str, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match name {
        "linear" => t,
        "in" => t * t * t,
        "inOut" => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            }
        }
        "outQuint" => 1.0 - (1.0 - t).powi(5),
        "outExpo" => {
            if t >= 1.0 {
                1.0
            } else {
                (1.0 - 2f64.powf(-10.0 * t)) / (1.0 - 2f64.powf(-10.0))
            }
        }
        "outBack" => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
        }
        "spring" => {
            if t >= 1.0 {
                return 1.0;
            }
            let zeta: f64 = 0.65;
            let omega = 6.6 / zeta;
            let wd = omega * (1.0 - zeta * zeta).sqrt();
            1.0 - (-zeta * omega * t).exp() * ((wd * t).cos() + (zeta * omega / wd) * (wd * t).sin())
        }
        "swift" => bezier(0.7, 0.0, 0.08, 1.0, t),
        "hold" => {
            if t >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        _ => 1.0 - (1.0 - t).powi(3),
    }
}

/// The height at `t` of the curve from (0, 0) to (1, 1) with these two control points, as CSS's cubic-bezier.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    let along = |a: f64, b: f64, s: f64| {
        let r = 1.0 - s;
        3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if along(x1, x2, mid) < t { lo = mid } else { hi = mid }
    }
    along(y1, y2, (lo + hi) / 2.0)
}

#[derive(Clone, Debug)]
pub struct Track {
    pub keys: Vec<(f64, f64, String)>,
}

impl Track {
    pub fn constant(v: f64) -> Track {
        Track { keys: vec![(0.0, v, "linear".into())] }
    }

    pub fn tween(t0: f64, v0: f64, t1: f64, v1: f64, ease: &str) -> Track {
        Track { keys: vec![(t0, v0, "linear".into()), (t1.max(t0 + 1e-4), v1, ease.into())] }
    }

    pub fn at(&self, t: f64) -> f64 {
        let k = &self.keys;
        if t <= k[0].0 {
            return k[0].1;
        }
        for w in k.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if t < b.0 {
                let p = (t - a.0) / (b.0 - a.0);
                return a.1 + (b.1 - a.1) * ease(&b.2, p);
            }
        }
        k[k.len() - 1].1
    }

    pub fn last(&self) -> f64 {
        self.keys[self.keys.len() - 1].1
    }

    pub fn values(&self) -> Vec<f64> {
        self.keys.iter().map(|k| k.1).collect()
    }
}

/// Scene times: seconds from the scene's start, `end` its length, a cue where its word is said.
pub struct Clock<'a> {
    pub cues: &'a BTreeMap<String, f64>,
    pub duration: f64,
}

impl Clock<'_> {
    pub fn resolve(&self, at: &At) -> Result<f64, String> {
        match at {
            At::Secs(s) => Ok(*s),
            At::Expr(e) => {
                let e = e.replace(' ', "");
                let (name, off) = match e.find(['+', '-']) {
                    Some(i) if i > 0 => {
                        let off: f64 = e[i + 1..].parse().map_err(|_| format!("bad time \"{e}\""))?;
                        (&e[..i], if &e[i..i + 1] == "-" { -off } else { off })
                    }
                    _ => (e.as_str(), 0.0),
                };
                if name == "end" {
                    return Ok(self.duration + off);
                }
                if name == "start" {
                    return Ok(off);
                }
                if let Ok(v) = name.parse::<f64>() {
                    return Ok(v + off);
                }
                let cue = self.cues.get(name).ok_or_else(|| {
                    let names = self.cues.keys().cloned().collect::<Vec<_>>().join(", ");
                    format!("unknown cue \"{name}\" (cues: {names})")
                })?;
                Ok(cue + off)
            }
        }
    }

    pub fn track(&self, spec: &AnimSpec) -> Result<Track, String> {
        match spec {
            AnimSpec::Const(v) => Ok(Track::constant(*v)),
            AnimSpec::Keys(keys) => {
                if keys.is_empty() {
                    return Err("empty keyframe list".into());
                }
                let mut out = Vec::new();
                for k in keys {
                    let e = k.ease.clone().unwrap_or_else(|| "inOut".into());
                    if !EASES.contains(&e.as_str()) {
                        return Err(format!("unknown ease \"{e}\" (eases: {})", EASES.join(", ")));
                    }
                    out.push((self.resolve(&k.at)?, k.value, e));
                }
                out.sort_by(|a, b| a.0.total_cmp(&b.0));
                Ok(Track { keys: out })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dir {
    Left,
    Right,
    Top,
    Bottom,
}

pub fn dir(s: Option<&str>, default: Dir) -> Result<Dir, String> {
    match s {
        None => Ok(default),
        Some("left") => Ok(Dir::Left),
        Some("right") => Ok(Dir::Right),
        Some("top") => Ok(Dir::Top),
        Some("bottom") => Ok(Dir::Bottom),
        Some(o) => Err(format!("bad direction \"{o}\" (left, right, top, bottom)")),
    }
}

#[derive(Clone, Debug)]
pub struct WordsReveal {
    pub start: f64,
    pub stagger: f64,
    pub dur: f64,
    pub rise: f32,
}

impl WordsReveal {
    /// How far word `i` is below its place and how much of it shows at `t`.
    pub fn word(&self, i: usize, t: f64) -> (f32, f32) {
        let t0 = self.start + i as f64 * self.stagger;
        let p = ((t - t0) / self.dur).clamp(0.0, 1.0);
        let op = ease("out", (p / 0.6).min(1.0)) as f32;
        let dy = (1.0 - ease("outQuint", p)) as f32 * self.rise;
        (dy, op)
    }

    pub fn end(&self, n: usize) -> f64 {
        self.start + n.saturating_sub(1) as f64 * self.stagger + self.dur
    }
}

/// Lines of a text or digits of a number that come in from behind an edge of their own, one after another, and leave
/// the same way.
#[derive(Clone, Debug)]
pub struct Masked {
    pub enter: Option<Steps>,
    pub exit: Option<Steps>,
}

#[derive(Clone, Debug)]
pub struct Steps {
    pub start: f64,
    pub stagger: f64,
    pub dur: f64,
    pub ease: String,
}

impl Steps {
    fn part(&self, i: usize, t: f64) -> f64 {
        ease(&self.ease, (t - self.start - i as f64 * self.stagger) / self.dur)
    }

    /// How much of part `i`'s way is left at `t`, from 1 to 0.
    pub fn left(&self, i: usize, t: f64) -> f64 {
        1.0 - self.part(i, t)
    }

    pub fn end(&self, n: usize) -> f64 {
        self.start + n.saturating_sub(1) as f64 * self.stagger + self.dur
    }
}

impl Masked {
    /// How far line `i` is below its place at `t`, in heights of the line: 1 before it comes in, -1 once it has left.
    pub fn line(&self, i: usize, t: f64) -> f32 {
        let below = self.enter.as_ref().map_or(0.0, |s| 1.0 - s.part(i, t));
        let above = self.exit.as_ref().map_or(0.0, |s| s.part(i, t));
        (below - above) as f32
    }

    /// Whether every one of `n` lines rests in its place at `t`.
    pub fn rests(&self, n: usize, t: f64) -> bool {
        self.enter.as_ref().is_none_or(|s| t >= s.end(n)) && self.exit.as_ref().is_none_or(|s| t <= s.start)
    }
}

#[derive(Clone, Debug)]
pub struct Count {
    pub at: f64,
    pub dur: f64,
    pub from: f64,
    pub ease: String,
}

#[derive(Clone, Debug, Default)]
pub struct Motion {
    pub x: Vec<Track>,
    pub y: Vec<Track>,
    pub rotation: Vec<Track>,
    pub scale: Vec<Track>,
    pub sx: Vec<Track>,
    pub sy: Vec<Track>,
    pub opacity: Vec<Track>,
    pub tilt_x: Vec<Track>,
    pub tilt_y: Vec<Track>,
    pub blur: Vec<Track>,
    pub trim: Vec<Track>,
    pub trim_start: Option<Track>,
    pub wipe: Vec<(Track, Dir)>,
    pub words: Option<WordsReveal>,
    pub lines: Option<Masked>,
    /// A number whose digits turn like a counter's wheels until they show its value.
    pub roll: Option<Steps>,
    pub value: Option<Track>,
    pub count: Option<Count>,
}

fn sum(ts: &[Track], t: f64) -> f64 {
    ts.iter().map(|k| k.at(t)).sum()
}

fn prod(ts: &[Track], t: f64) -> f64 {
    ts.iter().map(|k| k.at(t)).product()
}

impl Motion {
    pub fn x(&self, t: f64) -> f32 {
        sum(&self.x, t) as f32
    }

    pub fn y(&self, t: f64) -> f32 {
        sum(&self.y, t) as f32
    }

    pub fn rot(&self, t: f64) -> f32 {
        sum(&self.rotation, t) as f32
    }

    pub fn sx(&self, t: f64) -> f32 {
        (prod(&self.scale, t) * prod(&self.sx, t)) as f32
    }

    pub fn sy(&self, t: f64) -> f32 {
        (prod(&self.scale, t) * prod(&self.sy, t)) as f32
    }

    pub fn opacity(&self, t: f64) -> f32 {
        prod(&self.opacity, t).clamp(0.0, 1.0) as f32
    }

    pub fn tilt_x(&self, t: f64) -> f32 {
        sum(&self.tilt_x, t) as f32
    }

    pub fn tilt_y(&self, t: f64) -> f32 {
        sum(&self.tilt_y, t) as f32
    }

    /// How much the node and what it holds are blurred, in its own u.
    pub fn blur(&self, t: f64) -> f32 {
        sum(&self.blur, t).max(0.0) as f32
    }

    pub fn trim(&self, t: f64) -> (f32, f32) {
        let end = prod(&self.trim, t).clamp(0.0, 1.0) as f32;
        let start = self.trim_start.as_ref().map_or(0.0, |k| k.at(t).clamp(0.0, 1.0) as f32);
        (start, end)
    }

    /// How much of the node a wipe shows and from which side, while it is not whole.
    pub fn wipe(&self, t: f64) -> Option<(f32, Dir)> {
        let mut out: Option<(f32, Dir)> = None;
        for (k, d) in &self.wipe {
            let p = k.at(t).clamp(0.0, 1.0) as f32;
            out = Some(match out {
                Some((q, dd)) if q < p => (q, dd),
                _ => (p, *d),
            });
        }
        out.filter(|(p, _)| *p < 0.9999)
    }

    pub fn value(&self, t: f64, base: f64) -> f64 {
        if let Some(c) = &self.count {
            if t < c.at {
                return c.from;
            }
            let p = ((t - c.at) / c.dur).clamp(0.0, 1.0);
            return c.from + (base - c.from) * ease(&c.ease, p);
        }
        self.value.as_ref().map_or(base, |v| v.at(t))
    }
}

pub enum Target {
    Text,
    Number,
    Path,
    Container,
    Leaf,
}

pub const ENTER_PRESETS: &[&str] = &[
    "fade", "rise", "drop", "slide", "pop", "grow", "wipe", "draw", "words", "count", "flip", "focus", "lines", "roll",
    "none",
];
pub const EXIT_PRESETS: &[&str] =
    &["fade", "sink", "lift", "slide", "pop", "shrink", "wipe", "flip", "focus", "lines", "none"];

/// How far `flip` turns a node out of the picture, in degrees, and how blurred `focus` starts or ends, in u.
const FLIP_DEG: f64 = 75.0;
const FOCUS_BLUR: f64 = 16.0;
/// How much larger `focus` starts, so the node settles as it sharpens.
const FOCUS_SCALE: f64 = 1.04;

/// The tilt track a flip toward or from side `d` turns and the angle that tips the opposite edge away from the viewer.
fn flip_track(m: &mut Motion, d: Dir, angle: f64) -> (&mut Vec<Track>, f64) {
    match d {
        Dir::Bottom => (&mut m.tilt_x, angle),
        Dir::Top => (&mut m.tilt_x, -angle),
        Dir::Left => (&mut m.tilt_y, angle),
        Dir::Right => (&mut m.tilt_y, -angle),
    }
}

fn axis_pivot(d: Dir) -> [f32; 2] {
    match d {
        Dir::Bottom => [0.5, 1.0],
        Dir::Top => [0.5, 0.0],
        Dir::Left => [0.0, 0.5],
        Dir::Right => [1.0, 0.5],
    }
}

fn slide_track(m: &mut Motion, d: Dir) -> (&mut Vec<Track>, f64) {
    match d {
        Dir::Left => (&mut m.x, -1.0),
        Dir::Right => (&mut m.x, 1.0),
        Dir::Top => (&mut m.y, -1.0),
        Dir::Bottom => (&mut m.y, 1.0),
    }
}

/// An entrance preset's length and ease when the scene does not set them.
fn enter_defaults(name: &str, target: &Target) -> (f64, &'static str) {
    match name {
        "fade" => (0.4, "out"),
        "rise" | "drop" | "slide" | "wipe" => (0.6, "outQuint"),
        "pop" => (0.55, "spring"),
        "grow" => (0.7, "outQuint"),
        "draw" if matches!(target, Target::Path) => (0.7, "inOut"),
        "draw" => (0.7, "outQuint"),
        "words" => (0.5, "outQuint"),
        "count" => (1.4, "outExpo"),
        "lines" => (0.7, "outQuint"),
        "roll" => (1.1, "outQuint"),
        "flip" => (0.7, "outQuint"),
        "focus" => (0.6, "outQuint"),
        _ => (0.0, "linear"),
    }
}

/// Adds an entrance preset at scene time `at` to `m`. Returns the pivot the preset needs, if any.
pub fn apply_enter(m: &mut Motion, p: &PresetFull, at: f64, target: Target) -> Result<Option<[f32; 2]>, String> {
    let name = p.preset.as_str();
    if !ENTER_PRESETS.contains(&name) {
        return Err(format!("unknown enter preset \"{name}\" (presets: {})", ENTER_PRESETS.join(", ")));
    }
    let (default_dur, default_ease) = enter_defaults(name, &target);
    let dur = p.dur.unwrap_or(default_dur);
    let ease = p.ease.as_deref().unwrap_or(default_ease);
    let fade_in = |m: &mut Motion, dur: f64| m.opacity.push(Track::tween(at, 0.0, at + dur, 1.0, "out"));
    let mut pivot = None;
    match name {
        "fade" => m.opacity.push(Track::tween(at, 0.0, at + dur, 1.0, ease)),
        "rise" | "drop" => {
            let dist = p.distance.unwrap_or(24.0) as f64 * if name == "rise" { 1.0 } else { -1.0 };
            m.y.push(Track::tween(at, dist, at + dur, 0.0, ease));
            fade_in(m, dur * 0.5);
        }
        "slide" => {
            let d = dir(p.from.as_deref(), Dir::Left)?;
            let dist = p.distance.unwrap_or(40.0) as f64;
            let (tr, sign) = slide_track(m, d);
            tr.push(Track::tween(at, sign * dist, at + dur, 0.0, ease));
            fade_in(m, dur * 0.5);
        }
        "pop" => {
            m.scale.push(Track::tween(at, 0.6, at + dur, 1.0, ease));
            fade_in(m, 0.15);
        }
        "grow" => {
            let d = dir(p.from.as_deref(), Dir::Bottom)?;
            let axis = if matches!(d, Dir::Bottom | Dir::Top) { &mut m.sy } else { &mut m.sx };
            axis.push(Track::tween(at, 0.0, at + dur, 1.0, ease));
            pivot = Some(axis_pivot(d));
        }
        "wipe" => {
            let d = dir(p.from.as_deref(), Dir::Left)?;
            m.wipe.push((Track::tween(at, 0.0, at + dur, 1.0, ease), d));
        }
        "draw" => match target {
            Target::Path => m.trim.push(Track::tween(at, 0.0, at + dur, 1.0, ease)),
            _ => m.wipe.push((Track::tween(at, 0.0, at + dur, 1.0, ease), Dir::Left)),
        },
        "words" => match target {
            Target::Text => {
                m.words = Some(WordsReveal {
                    start: at,
                    stagger: p.stagger.unwrap_or(0.09),
                    dur,
                    rise: p.distance.unwrap_or(14.0),
                })
            }
            _ => return Err("preset \"words\" works on text nodes only".into()),
        },
        "count" => match target {
            Target::Number => {
                m.count = Some(Count { at, dur, from: p.from_value.unwrap_or(0.0), ease: ease.to_owned() });
            }
            _ => return Err("preset \"count\" works on number nodes only".into()),
        },
        "lines" => match target {
            Target::Text => {
                let steps = Steps { start: at, stagger: p.stagger.unwrap_or(0.08), dur, ease: ease.to_owned() };
                m.lines.get_or_insert(Masked { enter: None, exit: None }).enter = Some(steps);
            }
            _ => return Err("preset \"lines\" works on text nodes only".into()),
        },
        "roll" => match target {
            Target::Number => {
                m.roll = Some(Steps { start: at, stagger: p.stagger.unwrap_or(0.07), dur, ease: ease.to_owned() });
            }
            _ => return Err("preset \"roll\" works on number nodes only".into()),
        },
        "flip" => {
            let d = dir(p.from.as_deref(), Dir::Bottom)?;
            let (tr, angle) = flip_track(m, d, p.from_value.unwrap_or(FLIP_DEG));
            tr.push(Track::tween(at, angle, at + dur, 0.0, ease));
            fade_in(m, dur * 0.4);
            pivot = Some(axis_pivot(d));
        }
        "focus" => {
            m.blur.push(Track::tween(at, p.from_value.unwrap_or(FOCUS_BLUR), at + dur, 0.0, ease));
            m.scale.push(Track::tween(at, FOCUS_SCALE, at + dur, 1.0, ease));
            fade_in(m, dur * 0.6);
        }
        _ => {}
    }
    Ok(pivot)
}

/// A growing container starts making room for a node this long before its entrance.
const ROOM_LEAD_S: f64 = 0.15;

/// How much room a growing container has made for a node with entrance `p` at `at`, from 0 to 1. The room opens
/// from just before the entrance to its middle, so a node that rises, slides or pops in lands inside its container
/// instead of being cut by the container's edge. `None` for a node that shows before it: one that counts up or has
/// no entrance.
pub fn entered(p: &PresetFull, at: f64, target: &Target) -> Option<Track> {
    let name = p.preset.as_str();
    if matches!(name, "count" | "none") {
        return None;
    }
    let dur = p.dur.unwrap_or(enter_defaults(name, target).0);
    Some(Track::tween(at - ROOM_LEAD_S, 0.0, at + dur / 2.0, 1.0, "outQuint"))
}

/// How much room a node with exit `p` keeps, from 1 to 0 once it has gone, over the exit's length with `inOut` or
/// the exit's own ease, so the nodes after it close the gap at rest instead of over it as it fades.
pub fn left(p: &PresetFull, at: Option<f64>, end: f64) -> Option<Track> {
    let dur = exit_dur(p);
    if p.preset == "none" || dur <= 0.0 {
        return None;
    }
    let gone = at.unwrap_or(end - dur) + dur;
    Some(Track::tween(gone, 1.0, gone + dur, 0.0, p.ease.as_deref().unwrap_or("inOut")))
}

pub fn exit_dur(p: &PresetFull) -> f64 {
    p.dur.unwrap_or(match p.preset.as_str() {
        "fade" => 0.3,
        "wipe" => 0.45,
        "shrink" | "flip" => 0.4,
        _ => 0.35,
    })
}

/// Adds an exit preset. `at` is when it starts, or `None` to end it at the scene's end.
pub fn apply_exit(
    m: &mut Motion,
    p: &PresetFull,
    at: Option<f64>,
    end: f64,
    target: Target,
) -> Result<Option<[f32; 2]>, String> {
    let name = p.preset.as_str();
    if !EXIT_PRESETS.contains(&name) {
        return Err(format!("unknown exit preset \"{name}\" (presets: {})", EXIT_PRESETS.join(", ")));
    }
    let dur = exit_dur(p);
    let t0 = at.unwrap_or(end - dur);
    let t1 = t0 + dur;
    let e = |d: &str| p.ease.clone().unwrap_or_else(|| d.to_string());
    let fade_out = |m: &mut Motion| m.opacity.push(Track::tween(t0, 1.0, t1, 0.0, "in"));
    let mut pivot = None;
    match name {
        "fade" => m.opacity.push(Track::tween(t0, 1.0, t1, 0.0, &e("in"))),
        "sink" | "lift" => {
            let dist = p.distance.unwrap_or(16.0) as f64 * if name == "sink" { 1.0 } else { -1.0 };
            m.y.push(Track::tween(t0, 0.0, t1, dist, &e("in")));
            fade_out(m);
        }
        "slide" => {
            let d = dir(p.from.as_deref(), Dir::Left)?;
            let dist = p.distance.unwrap_or(40.0) as f64;
            let (tr, sign) = slide_track(m, d);
            tr.push(Track::tween(t0, 0.0, t1, sign * dist, &e("in")));
            fade_out(m);
        }
        "pop" => {
            m.scale.push(Track::tween(t0, 1.0, t1, 0.85, &e("in")));
            fade_out(m);
        }
        "shrink" => {
            let d = dir(p.from.as_deref(), Dir::Bottom)?;
            let axis = if matches!(d, Dir::Bottom | Dir::Top) { &mut m.sy } else { &mut m.sx };
            axis.push(Track::tween(t0, 1.0, t1, 0.0, &e("in")));
            pivot = Some(axis_pivot(d));
        }
        "wipe" => {
            let d = dir(p.from.as_deref(), Dir::Right)?;
            m.wipe.push((Track::tween(t0, 1.0, t1, 0.0, &e("in")), d));
        }
        "flip" => {
            let d = dir(p.from.as_deref(), Dir::Bottom)?;
            let (tr, angle) = flip_track(m, d, p.from_value.unwrap_or(FLIP_DEG));
            tr.push(Track::tween(t0, 0.0, t1, angle, &e("in")));
            fade_out(m);
            pivot = Some(axis_pivot(d));
        }
        "lines" => match target {
            Target::Text => {
                let steps = Steps { start: t0, stagger: p.stagger.unwrap_or(0.04), dur, ease: e("in") };
                m.lines.get_or_insert(Masked { enter: None, exit: None }).exit = Some(steps);
            }
            _ => return Err("exit \"lines\" works on text nodes only".into()),
        },
        "focus" => {
            m.blur.push(Track::tween(t0, 0.0, t1, p.from_value.unwrap_or(FOCUS_BLUR), &e("in")));
            fade_out(m);
        }
        _ => {}
    }
    Ok(pivot)
}
