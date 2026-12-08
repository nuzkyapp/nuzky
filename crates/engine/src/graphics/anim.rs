//! Eases, keyframe tracks and the motion presets of motion graphics.

use std::collections::BTreeMap;

use crate::graphics::scene::{AnimSpec, At, PresetFull};

pub const EASES: &[&str] = &["linear", "in", "out", "inOut", "outQuint", "outExpo", "outBack", "spring", "hold"];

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
    pub trim: Vec<Track>,
    pub trim_start: Option<Track>,
    pub wipe: Vec<(Track, Dir)>,
    pub words: Option<WordsReveal>,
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

pub const ENTER_PRESETS: &[&str] =
    &["fade", "rise", "drop", "slide", "pop", "grow", "wipe", "draw", "words", "count", "none"];
pub const EXIT_PRESETS: &[&str] = &["fade", "sink", "lift", "slide", "pop", "shrink", "wipe", "none"];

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

/// Adds an entrance preset at scene time `at` to `m`. Returns the pivot the preset needs, if any.
pub fn apply_enter(m: &mut Motion, p: &PresetFull, at: f64, target: Target) -> Result<Option<[f32; 2]>, String> {
    let name = p.preset.as_str();
    if !ENTER_PRESETS.contains(&name) {
        return Err(format!("unknown enter preset \"{name}\" (presets: {})", ENTER_PRESETS.join(", ")));
    }
    let e = |d: &str| p.ease.clone().unwrap_or_else(|| d.to_string());
    let fade_in = |m: &mut Motion, dur: f64| m.opacity.push(Track::tween(at, 0.0, at + dur, 1.0, "out"));
    let mut pivot = None;
    match name {
        "fade" => {
            let dur = p.dur.unwrap_or(0.4);
            m.opacity.push(Track::tween(at, 0.0, at + dur, 1.0, &e("out")));
        }
        "rise" | "drop" => {
            let dur = p.dur.unwrap_or(0.6);
            let dist = p.distance.unwrap_or(24.0) as f64 * if name == "rise" { 1.0 } else { -1.0 };
            m.y.push(Track::tween(at, dist, at + dur, 0.0, &e("outQuint")));
            fade_in(m, dur * 0.5);
        }
        "slide" => {
            let dur = p.dur.unwrap_or(0.6);
            let d = dir(p.from.as_deref(), Dir::Left)?;
            let dist = p.distance.unwrap_or(40.0) as f64;
            let (tr, sign) = slide_track(m, d);
            tr.push(Track::tween(at, sign * dist, at + dur, 0.0, &e("outQuint")));
            fade_in(m, dur * 0.5);
        }
        "pop" => {
            let dur = p.dur.unwrap_or(0.55);
            m.scale.push(Track::tween(at, 0.6, at + dur, 1.0, &e("spring")));
            fade_in(m, 0.15);
        }
        "grow" => {
            let dur = p.dur.unwrap_or(0.7);
            let d = dir(p.from.as_deref(), Dir::Bottom)?;
            let axis = if matches!(d, Dir::Bottom | Dir::Top) { &mut m.sy } else { &mut m.sx };
            axis.push(Track::tween(at, 0.0, at + dur, 1.0, &e("outQuint")));
            pivot = Some(axis_pivot(d));
        }
        "wipe" => {
            let dur = p.dur.unwrap_or(0.6);
            let d = dir(p.from.as_deref(), Dir::Left)?;
            m.wipe.push((Track::tween(at, 0.0, at + dur, 1.0, &e("outQuint")), d));
        }
        "draw" => {
            let dur = p.dur.unwrap_or(0.7);
            match target {
                Target::Path => m.trim.push(Track::tween(at, 0.0, at + dur, 1.0, &e("inOut"))),
                _ => m.wipe.push((Track::tween(at, 0.0, at + dur, 1.0, &e("outQuint")), Dir::Left)),
            }
        }
        "words" => match target {
            Target::Text => {
                m.words = Some(WordsReveal {
                    start: at,
                    stagger: p.stagger.unwrap_or(0.09),
                    dur: p.dur.unwrap_or(0.5),
                    rise: p.distance.unwrap_or(14.0),
                })
            }
            _ => return Err("preset \"words\" works on text nodes only".into()),
        },
        "count" => match target {
            Target::Number => {
                m.count = Some(Count {
                    at,
                    dur: p.dur.unwrap_or(1.4),
                    from: p.from_value.unwrap_or(0.0),
                    ease: e("outExpo"),
                });
            }
            _ => return Err("preset \"count\" works on number nodes only".into()),
        },
        _ => {}
    }
    Ok(pivot)
}

/// Adds an exit preset. `at` is when it starts, or `None` to end it at the scene's end.
pub fn apply_exit(m: &mut Motion, p: &PresetFull, at: Option<f64>, end: f64) -> Result<Option<[f32; 2]>, String> {
    let name = p.preset.as_str();
    if !EXIT_PRESETS.contains(&name) {
        return Err(format!("unknown exit preset \"{name}\" (presets: {})", EXIT_PRESETS.join(", ")));
    }
    let dur = p.dur.unwrap_or(match name {
        "fade" => 0.3,
        "wipe" => 0.45,
        "shrink" => 0.4,
        _ => 0.35,
    });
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
        _ => {}
    }
    Ok(pivot)
}
