//! Colour fields: the picture divided into large flat fields of which the video is one, with big drawings and words in
//! them. An agent writes what each beat changes; Nuzky lays every beat out, picks readable colours and moves everything
//! that differs along one curve, so fields and video always share their edges and nothing fades.

pub mod draw;
mod things;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;
use tiny_skia::{IntRect, Pixmap, PixmapPaint, Transform};

use super::anim::Clock;
use super::scene::At;
use super::text::{Fonts, Run, TextLayout, TextRaster, TextStyle, lay_out, raster};
use super::three::expr::{Num, NumSpec, Vars};
use crate::gpu::Image;
use crate::model::GraphicValue;
use things::{Drawing, Eye, Painter, Rgb, Tones, mix};

/// How long fields, video and things take to their next place, and how long before its word a beat starts, so that most
/// of the way is behind it on the word.
const MOVE_S: f64 = 0.85;
const LEAD_S: f64 = 0.45;
const RISE_S: f64 = 0.75;
const LINE_S: f64 = 0.06;
const LEAVE_S: f64 = 0.34;
/// How far fields and video reach past the frame, so no edge of theirs shows at its rim.
const PAST: f32 = 2.0;
const LINE_HEIGHT: f32 = 1.06;
const WEIGHT: u16 = 640;
const SMALL_WEIGHT: u16 = 620;
pub const MAX_FIELDS: usize = 32;
const MAX_BEATS: usize = 16;
const MAX_CELLS: usize = 12;
const MAX_THINGS: usize = 24;
const MAX_COPIES: usize = 60;
/// How many times larger footage with bars round it may be drawn to fill its field.
const LARGEST: f32 = 2.5;
const MOST_DECIMALS: usize = 6;
/// The least contrast between a field and its words.
const CONTRAST: f32 = 4.5;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
struct Spec {
    colors: Vec<String>,
    light: Option<String>,
    font: Option<String>,
    head: Option<Vec<f32>>,
    shots: Vec<ShotSpec>,
    side: Option<String>,
    texture: Option<f32>,
    beats: Vec<Value>,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
struct CellSpec {
    id: Option<String>,
    text: Option<String>,
    value: Option<f64>,
    of: Option<f64>,
    prefix: Option<String>,
    suffix: Option<String>,
    decimals: Option<usize>,
    color: Option<String>,
    at: Option<Value>,
    draw: Option<Value>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
struct ThingSpec {
    id: Option<String>,
    draw: Option<Value>,
    x: Option<NumSpec>,
    y: Option<NumSpec>,
    size: Option<NumSpec>,
    turn: Option<NumSpec>,
    count: Option<usize>,
    open: Option<NumSpec>,
    look: Option<Value>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields, default, rename_all = "camelCase")]
struct BeatSpec {
    at: Option<At>,
    video: Option<Value>,
    color: Option<String>,
    title: Option<String>,
    note: Option<String>,
    cells: Option<Vec<Value>>,
    things: Option<Vec<Value>>,
    clear: Option<bool>,
}

/// The four colours of a scene and the words on each.
#[derive(Clone, Debug)]
struct Palette {
    dark: Rgb,
    main: Rgb,
    accent: Rgb,
    light: Rgb,
}

fn luminance(c: Rgb) -> f32 {
    let linear = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
}

fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn hex(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#')?;
    if !matches!(digits.len(), 3 | 6) || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let [r, g, b, _] = crate::model::parse_color(text);
    Some([r, g, b])
}

impl Palette {
    fn of(colors: &[String]) -> Result<Palette, String> {
        let given: Vec<Rgb> = colors
            .iter()
            .map(|c| hex(c).ok_or_else(|| format!("fields.colors: \"{c}\" is not #RRGGBB")))
            .collect::<Result<_, _>>()?;
        let [mut dark, main, accent] = match given[..] {
            [dark, main, accent] | [dark, main, accent, _] => [dark, main, accent],
            _ => return Err("fields.colors takes 3 or 4 colours: dark, main, accent and light".into()),
        };
        while luminance(dark) > 0.035 {
            dark = dark.map(|v| v * 0.94);
        }
        let light = given.get(3).copied().unwrap_or_else(|| mix(main, [1.0; 3], 0.8));
        let mut made = Palette { dark, main, accent, light };
        // A middling colour that neither light nor dark words read on goes a little darker, not its words to black.
        for _ in 0..12 {
            let lighter = mix(made.light, [1.0; 3], 0.7);
            if [made.dark, lighter].iter().any(|c| contrast(*c, made.main) >= CONTRAST + 0.2) {
                break;
            }
            made.main = made.main.map(|v| v * 0.97);
        }
        Ok(made)
    }

    fn named(&self, name: &str) -> Option<Rgb> {
        Some(match name {
            "dark" => self.dark,
            "main" => self.main,
            "accent" => self.accent,
            "light" => self.light,
            _ => return hex(name),
        })
    }

    /// The colour of words on a field, readable whatever the field is.
    fn on(&self, field: Rgb) -> Rgb {
        let [light, dark] = [(self.light, [1.0; 3]), (self.dark, [0.0; 3])].map(|(own, end)| {
            let steps = (0..=10).map(|k| mix(own, end, k as f32 / 10.0));
            steps.into_iter().find(|c| contrast(*c, field) >= CONTRAST + 0.2).unwrap_or(end)
        });
        let reach = |c: Rgb| contrast(c, field);
        let own = |c: Rgb, was: Rgb| (0..3).map(|i| (c[i] - was[i]).abs()).sum::<f32>();
        match (reach(light) >= CONTRAST, reach(dark) >= CONTRAST) {
            (true, true) if own(dark, self.dark) + 0.05 < own(light, self.light) => dark,
            (true, true) if reach(self.dark) > 1.6 * reach(self.light) => dark,
            (true, _) => light,
            (false, true) => dark,
            _ if reach(light) > reach(dark) => light,
            _ => dark,
        }
    }

    fn tones(&self, field: Rgb) -> Tones {
        let close = |c: Rgb| (0..3).map(|i| (c[i] - field[i]).abs()).sum::<f32>() < 0.3 || contrast(c, field) < 1.35;
        let accent = [self.accent, self.light, self.main, self.dark].into_iter().find(|c| !close(*c));
        let text = self.on(field);
        Tones { field, text, accent: accent.unwrap_or(text), paper: mix(self.light, [1.0; 3], 0.75) }
    }
}

type Quad = [[f32; 2]; 4];
type Rect = [f32; 4];

fn quad([left, top, right, bottom]: Rect) -> Quad {
    [[left, top], [right, top], [right, bottom], [left, bottom]]
}

/// Words at one size, each line laid out on its own so it can rise from behind its edge.
#[derive(Clone)]
struct Words {
    lines: Vec<Arc<TextLayout>>,
    size: f32,
    cut: bool,
}

impl Words {
    fn height(&self) -> f32 {
        ((self.lines.len().max(1) - 1) as f32 * LINE_HEIGHT + 0.98) * self.size
    }

    fn baseline(&self, line: usize) -> f32 {
        (0.74 + line as f32 * LINE_HEIGHT) * self.size
    }
}

fn style(family: &str, size: f32, tight: f32) -> TextStyle {
    TextStyle {
        family: family.to_owned(),
        size,
        min_size: size,
        max_lines: 1,
        tracking: -0.014 * tight,
        line_height: LINE_HEIGHT,
        align: 0.0,
        tnum: false,
        balance: true,
        ellipsis: false,
    }
}

/// A one-letter preposition or conjunction stays with the word after it, as Czech and its neighbours want.
fn bound(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let words: Vec<&str> = text.split_whitespace().collect();
    for (k, word) in words.iter().enumerate() {
        out.push_str(word);
        if k + 1 < words.len() {
            let short = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
            // A number stays whole and keeps its unit.
            let next = words[k + 1];
            let number = word.ends_with(|c: char| c.is_ascii_digit())
                && (next.starts_with(|c: char| c.is_ascii_digit() || c == '%') || next.chars().count() <= 2);
            out.push(if short || number { '\u{a0}' } else { ' ' });
        }
    }
    out
}

struct Fit<'a> {
    family: &'a str,
    weight: u16,
    room: [f32; 2],
    largest: f32,
    smallest: f32,
    lines: usize,
}

/// The words as large as they fit the room: on the fewest lines unless one more makes them clearly larger.
fn fit(fonts: &mut Fonts, text: &str, fit: &Fit) -> Words {
    let text = bound(text);
    let run = |text: &str| vec![Run { text: text.to_owned(), color: [1.0; 4], weight: fit.weight }];
    let mut best: Option<(f32, TextLayout)> = None;
    for lines in 1..=fit.lines {
        let largest = fit.largest.min(fit.room[1] / ((lines - 1) as f32 * LINE_HEIGHT + 0.98)).max(fit.smallest);
        let style =
            TextStyle { max_lines: lines, min_size: fit.smallest, ellipsis: true, ..style(fit.family, largest, 1.0) };
        let laid = lay_out(fonts, &run(&text), &style, fit.room[0], None);
        let size = if laid.cut { 0.0 } else { laid.size };
        if best.as_ref().is_none_or(|(was, _)| size > was * 1.04) {
            best = Some((size, laid));
        }
    }
    let (_, laid) = best.expect("at least one line");
    let shown: String = laid.runs.iter().map(|r| r.text.as_str()).collect();
    let words: Vec<&str> = shown.split_whitespace().filter(|w| !w.is_empty()).collect();
    let mut lines: Vec<String> = Vec::new();
    // `word_line` counts words the way whitespace splits them, the no-break space included.
    for (k, word) in words.iter().enumerate() {
        let line = laid.word_line.get(k).copied().unwrap_or(0);
        while lines.len() <= line {
            lines.push(String::new());
        }
        if !lines[line].is_empty() {
            lines[line].push(' ');
        }
        lines[line].push_str(word);
    }
    let own = style(fit.family, laid.size, 1.0);
    let lines = lines.iter().map(|line| Arc::new(lay_out(fonts, &run(line), &own, 1e5, None))).collect();
    Words { lines, size: laid.size, cut: laid.cut }
}

#[derive(Clone)]
struct Cell {
    rect: Rect,
    color: Rgb,
    value: Option<Counted>,
    /// The part of the field its number takes, in the accent colour.
    share: Option<f32>,
    words: Option<(Words, [f32; 2])>,
    text: String,
    draw: Option<Drawing>,
    /// The middle and the side of the drawing.
    place: [f32; 3],
    /// When it opens, for a cell with a time of its own.
    at: Option<f64>,
}

#[derive(Clone)]
struct Counted {
    value: f64,
    decimals: usize,
    prefix: String,
    suffix: String,
    size: f32,
    at: [f32; 2],
}

impl Counted {
    fn text(&self, value: f64) -> String {
        let shown = format!("{value:.*}", self.decimals.min(MOST_DECIMALS));
        let (whole, rest) = shown.split_once('.').unwrap_or((&shown, ""));
        let (sign, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
        let mut grouped = String::new();
        for (k, c) in digits.chars().enumerate() {
            if k > 0 && (digits.len() - k) % 3 == 0 && digits.len() > 4 {
                grouped.push('\u{a0}');
            }
            grouped.push(c);
        }
        let comma = self.suffix.contains("Kč") || self.prefix.is_empty();
        let point = if rest.is_empty() {
            ""
        } else if comma {
            ","
        } else {
            "."
        };
        format!("{}{sign}{grouped}{point}{rest}{}", self.prefix, self.suffix)
    }
}

#[derive(Clone)]
struct Thing {
    draw: Drawing,
    x: Num,
    y: Num,
    size: Num,
    turn: Num,
    open: Num,
    count: usize,
    look: Look,
    /// Its first place among all the things Nuzky places, and how many places there are.
    slot: (usize, usize),
}

#[derive(Clone, Copy)]
enum Look {
    Speaker,
    At([f32; 2]),
}

/// The speaker's head in a picture that nothing has moved: its middle, its top and its height down to the chin as shares
/// of the frame, and how small the footage may be drawn and still be as wide as it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
    pub x: f32,
    pub top: f32,
    pub height: f32,
    pub least: f32,
    /// The same middle, top and height as shares of the footage, which stay true when the edit moves or zooms it.
    pub within: [f32; 3],
}

impl Head {
    /// The one head of several looks at a shot: its usual place and its highest top.
    pub(crate) fn of(looks: &[Option<Head>]) -> Option<Head> {
        let heads: Vec<Head> = looks.iter().flatten().copied().collect();
        let middle = |pick: fn(&Head) -> f32| {
            let mut values: Vec<f32> = heads.iter().map(pick).collect();
            values.sort_by(f32::total_cmp);
            values.get(values.len() / 2).copied()
        };
        let top = heads.iter().map(|h| h.top).reduce(f32::min)?;
        let within =
            [middle(|h| h.within[0])?, heads.iter().map(|h| h.within[1]).reduce(f32::min)?, middle(|h| h.within[2])?];
        Some(Head { x: middle(|h| h.x)?, top, height: middle(|h| h.height)?, least: middle(|h| h.least)?, within })
    }
}

/// A shot of the footage from a moment of its file on, and the speaker's head in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub asset_id: String,
    pub source_us: i64,
    pub head: Option<Head>,
    /// The middle of a head that goes through the shot, as shares of the footage at times of its file.
    pub walk: Vec<(i64, f32)>,
    pub long_us: i64,
}

impl Shot {
    /// The least points between which the middle of the head goes straight, none for one that stays about its place.
    pub(crate) fn walk(looks: &[(i64, Option<Head>)]) -> Vec<(i64, f32)> {
        const STAYS: f32 = 0.025;
        fn bend(points: &[(i64, f32)], out: &mut Vec<(i64, f32)>) {
            let [first, .., last] = points else { return };
            let long = (last.0 - first.0) as f32;
            let off = |p: &(i64, f32)| (p.1 - first.1 - (last.1 - first.1) * (p.0 - first.0) as f32 / long).abs();
            let far = (1..points.len() - 1).max_by(|a, b| off(&points[*a]).total_cmp(&off(&points[*b])));
            if let Some(k) = far.filter(|k| off(&points[*k]) > STAYS) {
                bend(&points[..=k], out);
                out.push(points[k]);
                bend(&points[k..], out);
            }
        }
        let seen: Vec<(i64, f32)> = looks.iter().filter_map(|(us, head)| Some((*us, (*head)?.within[0]))).collect();
        let (low, high) = seen.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let [first, .., last] = seen[..] else { return Vec::new() };
        if high - low <= 2.0 * STAYS || first.0 == last.0 {
            return Vec::new();
        }
        let mut out = vec![first];
        bend(&seen, &mut out);
        out.push(last);
        out.sort_by_key(|p| p.0);
        out
    }
}

/// Writes the shots into the scene's fields: the head seen longest, which the layout follows, and where it is in each.
pub fn keep_shots(fields: &mut Value, shots: &[Shot]) {
    let short = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
    let told = |h: &Head| serde_json::json!([short(h.x), short(h.top), short(h.height), short(h.least)]);
    let Some(map) = fields.as_object_mut() else { return };
    map.remove("shots");
    let main = shots.iter().filter(|s| s.head.is_some()).max_by_key(|s| s.long_us);
    if let Some(head) = main.and_then(|s| s.head.as_ref()) {
        map.insert("head".into(), told(head));
    }
    if !shots.is_empty() {
        let shots = shots.iter().map(|s| match &s.head {
            Some(head) => {
                let mut told =
                    serde_json::json!({"asset": s.asset_id, "us": s.source_us, "head": head.within.map(short)});
                if !s.walk.is_empty() {
                    let walk = s.walk.iter().map(|(us, x)| serde_json::json!([us, short(*x)]));
                    told["walk"] = walk.collect();
                }
                told
            }
            None => serde_json::json!({"asset": s.asset_id, "us": s.source_us}),
        });
        map.insert("shots".into(), Value::Array(shots.collect()));
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct ShotSpec {
    asset: String,
    us: i64,
    head: Option<[f32; 3]>,
    #[serde(default)]
    walk: Vec<(i64, f32)>,
}

/// One beat laid out, in canvas pixels.
struct Beat {
    /// When it starts to move and when it is there.
    start: f64,
    at: f64,
    video: Quad,
    /// Above this the speaker's head stands before the fields and the room behind them is gone.
    room: f32,
    /// Where the light field above the room shows, as the top of a beam does.
    beam: bool,
    base: Rgb,
    /// The field under the things.
    ground: Rgb,
    title: Option<(Words, [f32; 2])>,
    title_text: String,
    note: Option<(Words, [f32; 2])>,
    cells: Vec<Cell>,
    cell_key: String,
    things: BTreeMap<String, Thing>,
    /// Where the things' own 0 to 100 is.
    stage: Rect,
    /// Where the top of the speaker's head goes and how large the head is wanted.
    aim: Option<Aim>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Aim {
    head: [f32; 2],
    height: f32,
    /// What the footage has to cover.
    cover: Rect,
}

pub struct Built {
    canvas: [f32; 2],
    family: String,
    palette: Palette,
    texture: f32,
    head: [f32; 3],
    shots: Vec<ShotSpec>,
    beats: Vec<Beat>,
    order: Vec<String>,
    end: f64,
    texts: Vec<Told>,
}

/// Words of a beat for what checks a graphic.
#[derive(Clone, Debug)]
pub struct Told {
    pub name: String,
    pub text: String,
    pub from: f64,
    pub until: f64,
    pub rect: Rect,
    pub size: f32,
    pub cut: bool,
}

/// One field as the GPU draws it: its corners clockwise from the top left, its colour and that of the words on it.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub corners: Quad,
    pub color: Rgb,
    pub on: Rgb,
    /// Darkened with the footage while its light is off.
    pub lit: bool,
}

/// A scene at one moment.
#[derive(Clone)]
pub struct Frame {
    pub canvas: [f32; 2],
    pub seconds: f32,
    pub fields: Vec<Field>,
    pub video: Quad,
    pub room: f32,
    /// How far the room is below the top of the head, which only shows with the speaker's outline.
    pub overhang: f32,
    pub dim: f32,
    pub shade: Rgb,
    pub texture: f32,
    /// The height of the head as a share of the frame: a large face needs more blur to leave the texture.
    pub close: f32,
    /// The shot has no head to stand over the edge, or one the footage itself cuts off.
    pub faceless: bool,
    /// The things and the words, each a picture and where it is in canvas pixels.
    pub over: Option<(Image, Rect)>,
    pub ink: Option<(Image, Rect)>,
    /// The footage, small and blurred, for the texture of the fields.
    pub ground: Option<Image>,
    /// How far the video has left the frame it had to itself, 0 to 1.
    pub apart: f32,
    /// Where the footage is: the bars round it belong to the fields. `None` when something else shows round it.
    pub footage: Option<Quad>,
}

impl Frame {
    /// Raises the room over a `share` of the head, all of it when nobody was cut out to stand before the fields.
    pub fn raise_room(&mut self, share: f32) {
        self.room -= self.overhang * share;
    }
}

/// Whether the footage, `high` tall, ends in the head whose top is `below` its own: there is no more of it to show.
pub(crate) fn cut_off(below: f32, high: f32) -> bool {
    below < 0.012 * high
}

/// The edge of a picture `side` long for a place just past it.
fn from_edge(at: f32, side: f32) -> f32 {
    if (at + PAST).abs() < 0.01 {
        0.0
    } else if (at - side - PAST).abs() < 0.01 {
        side
    } else {
        at
    }
}

/// Just past the edge for a place on it, so no soft rim shows there.
fn past_edge(at: f32, side: f32) -> f32 {
    if at.abs() < 0.01 {
        -PAST
    } else if (at - side).abs() < 0.01 {
        side + PAST
    } else {
        at
    }
}

/// The one curve of edges, and the one of words and eyes that open.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let at = |a: f64, b: f64, t: f64| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * b + t * t * t;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let mid = (low + high) / 2.0;
        if at(x1, x2, mid) < x { low = mid } else { high = mid }
    }
    at(y1, y2, (low + high) / 2.0)
}

fn moving(t: f64, from: f64, dur: f64) -> f32 {
    bezier(0.72, 0.0, 0.12, 1.0, (t - from) / dur) as f32
}

fn rising(t: f64, from: f64, dur: f64) -> f32 {
    bezier(0.16, 0.9, 0.2, 1.0, (t - from) / dur) as f32
}

/// `patch` over `state`: a key replaces the one before, null takes it away, and members of a list with an id change the
/// member with that id while new ones join. `clear` keeps only what the beat names.
fn merge(state: &mut Value, patch: &Value) {
    let (Value::Object(into), Value::Object(from)) = (&mut *state, patch) else {
        *state = patch.clone();
        return;
    };
    for (key, value) in from {
        match (into.get_mut(key), value) {
            (_, Value::Null) => drop(into.remove(key)),
            (Some(Value::Array(list)), Value::Array(changes)) if named(list, changes) => {
                for change in changes {
                    let id = change.get("id");
                    let known = list.iter().position(|member| id.is_some() && member.get("id") == id);
                    match known {
                        Some(k) if gone(change) => drop(list.remove(k)),
                        Some(k) => merge(&mut list[k], change),
                        None => list.push(change.clone()),
                    }
                }
            }
            (Some(Value::Array(_)), Value::Array(changes)) if !changes.is_empty() && changes.iter().all(gone) => {}
            (Some(was @ Value::Object(_)), Value::Object(_)) => merge(was, value),
            _ => drop(into.insert(key.clone(), value.clone())),
        }
    }
}

fn gone(member: &Value) -> bool {
    member.get("gone").and_then(Value::as_bool) == Some(true)
}

/// Takes out what is told to be gone without ever having been there, wherever it is in `state`.
fn settle_gone(state: &mut Value) {
    match state {
        Value::Array(list) => {
            list.retain(|member| !gone(member));
            list.iter_mut().for_each(settle_gone);
        }
        Value::Object(map) => {
            map.remove("gone");
            map.values_mut().for_each(settle_gone);
        }
        _ => {}
    }
}

fn named(list: &[Value], changes: &[Value]) -> bool {
    changes.iter().any(|c| c.get("id").is_some_and(|id| list.iter().any(|m| m.get("id") == Some(id))))
}

/// The state of the scene at each beat, written out.
fn states(beats: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(beats.len());
    for beat in beats {
        let mut state = out.last().cloned().unwrap_or_else(|| Value::Object(Default::default()));
        let mut beat = beat.clone();
        if beat.get("clear").and_then(Value::as_bool) == Some(true)
            && let Some(state) = state.as_object_mut()
        {
            for key in ["title", "note", "cells", "color"] {
                state.remove(key);
            }
            // A thing the beat names again goes on from where it is.
            let kept: Vec<Value> =
                beat["things"].as_array().into_iter().flatten().filter_map(|t| t.get("id")).cloned().collect();
            if let Some(Value::Array(things)) = state.get_mut("things") {
                things.retain(|t| t.get("id").is_some_and(|id| kept.contains(id)));
            }
        }
        // Things join the ones there are; cells are a new set unless one of them is known.
        if let (Some(Value::Array(were)), Some(Value::Array(things))) = (state.get("things"), beat.get("things"))
            && !named(were, things)
        {
            let joined: Vec<Value> = were.iter().chain(things).cloned().collect();
            beat["things"] = Value::Array(joined);
        }
        // Cells need fields beside the video, so a beat that brings them ends the beam of the one before.
        let brings_cells = beat["cells"].as_array().is_some_and(|cells| cells.iter().any(|cell| !gone(cell)));
        let leaves_beam = brings_cells && beat.get("video").is_none() && state["video"] == "beam";
        if let Some(map) = beat.as_object_mut() {
            map.remove("clear");
        }
        if let Some(state) = state.as_object_mut() {
            state.remove("at");
            if leaves_beam {
                state.remove("video");
            }
        }
        merge(&mut state, &beat);
        settle_gone(&mut state);
        out.push(state);
    }
    out
}

/// The word or number of the beats an input names: `title 2` and `note 2` of the second beat, `text 2.1` and
/// `number 2.1` of its first cell. The interface names them the same way (`fieldInputs` in `src/lib/graphics.ts`).
fn input_mut<'a>(fields: &'a mut Value, name: &str) -> Option<(&'a mut Value, bool)> {
    let (kind, place) = name.split_once(' ')?;
    let mut place = place.split('.').map(|n| n.parse::<usize>().ok()?.checked_sub(1));
    let beat = fields.get_mut("beats")?.get_mut(place.next()??)?;
    match kind {
        "title" | "note" => Some((beat.get_mut(kind).filter(|v| v.is_string())?, false)),
        "text" => Some((beat.get_mut("cells")?.get_mut(place.next()??)?.get_mut("text")?, false)),
        "number" => Some((beat.get_mut("cells")?.get_mut(place.next()??)?.get_mut("value")?, true)),
        _ => None,
    }
}

/// Whether the beats have the word or number `name` that takes `value`.
pub fn takes(fields: &Value, name: &str, value: &GraphicValue) -> bool {
    input_mut(&mut fields.clone(), name).is_some_and(|(_, number)| number == matches!(value, GraphicValue::Number(_)))
}

/// The names of all inputs of the beats.
fn inputs(fields: &Value) -> Vec<String> {
    let beats = fields.get("beats").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let named = beats.iter().enumerate().flat_map(|(k, beat)| {
        let cells = beat.get("cells").and_then(Value::as_array).map_or(0, Vec::len);
        let own = ["title", "note"].map(|kind| format!("{kind} {}", k + 1));
        let of_cells = (1..=cells).flat_map(move |c| ["text", "number"].map(|kind| format!("{kind} {}.{c}", k + 1)));
        own.into_iter().chain(of_cells)
    });
    named.collect()
}

/// Writes the user's words and numbers into fields written anew, wherever what they replaced is still there; what was
/// rewritten since then is newer than theirs.
pub fn carry_values(was: &Value, now: &mut Value, values: &BTreeMap<String, GraphicValue>) {
    let read = |fields: &Value, name: &str| input_mut(&mut fields.clone(), name).map(|(value, _)| value.clone());
    let names = inputs(now);
    let before = now.clone();
    for (name, value) in values {
        let Some(replaced) = read(was, name) else { continue };
        let kind = name.split(' ').next();
        let same =
            |other: &&String| other.split(' ').next() == kind && read(&before, other).as_ref() == Some(&replaced);
        let moved = || {
            let mut alike = names.iter().filter(same).filter(|other| read(was, other).as_ref() != Some(&replaced));
            alike.next().filter(|_| alike.next().is_none())
        };
        if let Some(to) = names.iter().find(|other| *other == name && same(other)).or_else(moved) {
            apply_values(now, &BTreeMap::from([(to.clone(), value.clone())])).ok();
        }
    }
}

/// Puts the user's words and numbers into the beats.
pub fn apply_values(fields: &mut Value, values: &BTreeMap<String, GraphicValue>) -> Result<(), String> {
    for (name, value) in values {
        let (at, number) = input_mut(fields, name).ok_or_else(|| format!("the scene has no input \"{name}\""))?;
        *at = match value {
            GraphicValue::Text(text) if !number => text.clone().into(),
            GraphicValue::Number(n) if number => (*n).into(),
            _ => return Err(format!("input \"{name}\" needs a {}", if number { "number" } else { "text" })),
        };
    }
    Ok(())
}

/// A cell; words given as its value, such as "XL", are its words.
fn read_cell(value: &Value) -> Result<CellSpec, String> {
    let mut value = value.clone();
    if let Some(said) = value.get("value").and_then(Value::as_str).map(str::to_owned)
        && let Some(cell) = value.as_object_mut()
    {
        match said.replace(',', ".").trim().parse::<f64>() {
            Ok(number) => drop(cell.insert("value".into(), number.into())),
            Err(_) => {
                cell.remove("value");
                let text = cell.get("text").and_then(Value::as_str).map(|text| format!("{said}, {text}"));
                cell.insert("text".into(), text.unwrap_or(said).into());
            }
        }
    }
    CellSpec::deserialize(&value).map_err(|e| e.to_string())
}

/// What all beats share, so the fields stand still while what is in them changes.
#[derive(Clone, Copy, Debug)]
struct Steady {
    /// The size of the titles, the least any of them needs.
    size: f32,
    /// Where the words above end, the lowest any of them needs.
    foot: f32,
    /// Where the video begins in a tall picture and how much of the head stands above that.
    edge: f32,
    over: f32,
}

impl Steady {
    const OPEN: Steady = Steady { size: f32::MAX, foot: 0.0, edge: 0.0, over: f32::MAX };

    fn with(self, size: f32, foot: f32) -> Steady {
        Steady { size: self.size.min(size), foot: self.foot.max(foot), ..self }
    }
}

struct Maker<'a> {
    /// What the beats were found to need, and what they are given once it is known.
    need: Steady,
    given: Steady,
    fonts: &'a mut Fonts,
    family: String,
    palette: Palette,
    clock: Clock<'a>,
    canvas: [f32; 2],
    /// The speaker's head: its middle, its top and its height in canvas pixels.
    head: [f32; 3],
    /// How high the head is once the footage is as small as it may be.
    smallest: f32,
    left: bool,
    order: Vec<String>,
}

pub fn build(
    value: &Value,
    cues: &BTreeMap<String, f64>,
    duration: f64,
    canvas: [f32; 2],
    fonts: &mut Fonts,
) -> Result<Built, String> {
    let spec = Spec::deserialize(value).map_err(|e| {
        // Where the speaker is comes from Nuzky, so it is not named as something to set.
        let why = e.to_string();
        let why = why.split_once(", expected one of").map_or(why.as_str(), |(why, _)| why);
        format!("fields: {why} (they take colors, font, side and beats)")
    })?;
    if spec.beats.is_empty() || spec.beats.len() > MAX_BEATS {
        return Err(format!("fields.beats takes 1 to {MAX_BEATS} beats"));
    }
    let family = spec.font.clone().unwrap_or_else(|| "Inter".into());
    if !fonts.families.contains(&family) {
        return Err(format!("fields.font: unknown font \"{family}\" (fonts: {})", fonts.families.join(", ")));
    }
    let tall = canvas[1] >= canvas[0];
    let (head, least) = match spec.head.as_deref() {
        Some(&[x, top, high]) => ([x, top, high], 1.0),
        Some(&[x, top, high, least]) => ([x, top, high], least.clamp(0.2, 1.0)),
        None => (if tall { [0.5, 0.2, 0.26] } else { [0.5, 0.14, 0.42] }, 1.0),
        Some(_) => return Err("fields.head is the head's middle, its top and its height as shares of the frame".into()),
    };
    let head = [head[0] * canvas[0], head[1] * canvas[1], head[2].clamp(0.05, 0.9) * canvas[1]];
    let left = match spec.side.as_deref() {
        None => head[0] >= canvas[0] * 0.42,
        Some("left") => true,
        Some("right") => false,
        Some(other) => return Err(format!("fields.side is left or right, not \"{other}\"")),
    };
    // The light colour as a key of its own means the fourth of the list.
    let palette = Palette::of(&spec.colors.iter().chain(&spec.light).take(4).cloned().collect::<Vec<_>>())?;
    // Under the fields the footage has to reach from the head to the foot of the frame.
    let smallest = (head[2] * least.max(0.62)).max(head[2].min(0.2 * canvas[1]));
    let mut maker = Maker {
        need: Steady::OPEN,
        given: Steady::OPEN,
        fonts,
        family,
        palette,
        clock: Clock { cues, duration },
        canvas,
        head,
        smallest,
        left,
        order: Vec::new(),
    };
    maker.lay_all(&spec.beats)?;
    maker.given.size = maker.need.size;
    maker.need = Steady::OPEN;
    maker.lay_all(&spec.beats)?;
    maker.given = maker.need;
    let mut beats = maker.lay_all(&spec.beats)?;
    let close = (duration - MOVE_S).max(beats.last().map_or(0.0, |b| b.start) + 0.1);
    beats.push(maker.open(close));
    // The picture the video has to itself has no colour of its own: the first and last fields come in as they are.
    let last = beats.len() - 1;
    (beats[0].base, beats[0].ground) = (beats[1].base, beats[1].ground);
    (beats[last].base, beats[last].ground) = (beats[last - 1].base, beats[last - 1].ground);
    let texts = told(&beats, duration);
    Ok(Built {
        canvas,
        family: maker.cut(WEIGHT),
        palette: maker.palette.clone(),
        shots: spec.shots,
        texture: spec.texture.unwrap_or(1.0).clamp(0.0, 1.5),
        head,
        order: std::mem::take(&mut maker.order),
        beats,
        end: duration,
        texts,
    })
}

fn told(beats: &[Beat], end: f64) -> Vec<Told> {
    let mut out: Vec<Told> = Vec::new();
    for (k, beat) in beats.iter().enumerate() {
        let until = |same: &dyn Fn(&Beat) -> bool| beats[k + 1..].iter().find(|b| !same(b)).map_or(end, |b| b.start);
        let fresh = |same: &dyn Fn(&Beat) -> bool| k == 0 || !same(&beats[k - 1]);
        let mut tell = |name: String, text: &str, from: f64, until: f64, words: &Words, at: [f32; 2]| {
            let wide = words.lines.iter().map(|l| l.w).fold(0.0, f32::max);
            let rect = [at[0], at[1], at[0] + wide, at[1] + words.height()];
            out.push(Told { name, text: text.to_owned(), from, until, rect, size: words.size, cut: words.cut });
        };
        if let Some((words, at)) = &beat.title {
            let same = |b: &Beat| b.title_text == beat.title_text && b.title.is_some();
            if fresh(&same) {
                tell(format!("title of beat {k}"), &beat.title_text, beat.at, until(&same), words, *at);
            }
        }
        let same = |b: &Beat| b.cell_key == beat.cell_key;
        if fresh(&same) {
            for (n, cell) in beat.cells.iter().enumerate() {
                if let Some((words, at)) = &cell.words {
                    let from = cell.at.unwrap_or(beat.at) + 0.1 * n as f64;
                    tell(format!("cell {} of beat {k}", n + 1), &cell.text, from, until(&same), words, *at);
                }
            }
        }
    }
    out
}

impl Maker<'_> {
    fn tall(&self) -> bool {
        self.canvas[1] >= self.canvas[0]
    }

    /// Pixels in the unit sizes are written in: 1/1080 of the shorter side.
    fn u(&self) -> f32 {
        self.canvas[0].min(self.canvas[1]) / 1080.0
    }

    /// The cut of the font for large words, where it has one of its own.
    fn cut(&self, weight: u16) -> String {
        let large = format!("{} Display", self.family);
        if weight == WEIGHT && self.fonts.families.contains(&large) { large } else { self.family.clone() }
    }

    /// The whole picture given to the video, before the first beat and after the last.
    fn open(&self, start: f64) -> Beat {
        let [w, h] = self.canvas;
        Beat {
            start,
            at: start,
            video: quad([-PAST, -PAST, w + PAST, h + PAST]),
            room: -PAST,
            beam: false,
            base: self.palette.dark,
            ground: self.palette.dark,
            title: None,
            title_text: String::new(),
            note: None,
            cells: Vec::new(),
            cell_key: String::new(),
            things: BTreeMap::new(),
            stage: [0.0, 0.0, w, h],
            aim: None,
        }
    }

    fn words(&mut self, text: &str, weight: u16, room: [f32; 2], sizes: [f32; 2], lines: usize) -> Words {
        let family = self.cut(weight);
        let wanted = Fit { family: &family, weight, room, largest: sizes[1], smallest: sizes[0], lines };
        fit(self.fonts, text, &wanted)
    }

    /// Lays out all beats after the picture the video has to itself.
    fn lay_all(&mut self, all: &[Value]) -> Result<Vec<Beat>, String> {
        self.order.clear();
        let mut beats: Vec<Beat> = vec![self.open(0.0)];
        for (k, state) in states(all).iter().enumerate() {
            let path = format!("fields.beats[{k}]");
            let beat = BeatSpec::deserialize(state).map_err(|e| format!("{path}: {e}"))?;
            let at = match &beat.at {
                Some(at) => self.clock.resolve(at).map_err(|e| format!("{path}.at: {e}"))?,
                None if k == 0 => 0.0,
                None => return Err(format!("{path}: needs at, the word it lands on")),
            };
            let before = beats.last().expect("the open picture");
            if k > 0 && at < before.at - MOVE_S {
                return Err(format!(
                    "{path}: comes at {at:.2} s, before the beat above it; give the beats in their order"
                ));
            }
            // Two on nearly the same word follow each other closely.
            let at = if k > 0 { at.max(before.start + LEAD_S + 0.25) } else { at };
            self.beats(&beat, state, at, &path, &mut beats)?;
        }
        Ok(beats)
    }

    /// Lays the beat out.
    fn beats(
        &mut self,
        spec: &BeatSpec,
        state: &Value,
        at: f64,
        path: &str,
        out: &mut Vec<Beat>,
    ) -> Result<(), String> {
        let cells: Vec<CellSpec> = spec
            .cells
            .iter()
            .flatten()
            .enumerate()
            .map(|(k, c)| read_cell(c).map_err(|e| format!("{path}.cells[{k}]: {e}")))
            .collect::<Result<_, _>>()?;
        if cells.len() > MAX_CELLS {
            return Err(format!("{path}: at most {MAX_CELLS} cells"));
        }
        let mut times = Vec::with_capacity(cells.len());
        for (k, cell) in cells.iter().enumerate() {
            let own = cell.at.as_ref().map(|at| {
                let at = At::deserialize(at).map_err(|e| format!("{path}.cells[{k}].at: {e}"))?;
                self.clock.resolve(&at).map_err(|e| format!("{path}.cells[{k}].at: {e}"))
            });
            times.push(own.transpose()?);
        }
        let start = (at - LEAD_S).max(0.0);
        let mut beat = self.lay_out(spec, &cells, &times, path)?;
        (beat.start, beat.at) = (start, start + MOVE_S.min(at.max(MOVE_S) - start));
        beat.cell_key = match state.get("cells") {
            Some(cells) if !cells.is_null() => cells.to_string(),
            _ => beat.cells.first().map(|c| format!("{:?} {:?}", c.rect, c.color)).unwrap_or_default(),
        };
        beat.things = self.things(spec, path)?;
        out.push(beat);
        Ok(())
    }

    /// Where the head goes under the fields of a tall picture that end at `edge`, `over` of it above them.
    fn beside(&self, edge: f32, over: f32) -> Option<Aim> {
        let [w, h] = self.canvas;
        let lift = if over > 0.0 { -over } else { 10.0 * self.u() };
        Some(Aim { head: [w / 2.0, edge + lift], height: 0.46 * (h - edge), cover: [0.0, edge, w, h] })
    }

    fn lay_out(
        &mut self,
        spec: &BeatSpec,
        cells: &[CellSpec],
        times: &[Option<f64>],
        path: &str,
    ) -> Result<Beat, String> {
        let ([w, h], u) = (self.canvas, self.u());
        let base = match &spec.color {
            None => self.palette.dark,
            Some(name) => self
                .palette
                .named(name)
                .ok_or_else(|| format!("{path}.color: dark, main, accent, light or #RRGGBB, not \"{name}\""))?,
        };
        let mut beat = Beat { base, ground: base, ..self.open(0.0) };
        let title = spec.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
        let note = spec.note.as_deref().map(str::trim).filter(|t| !t.is_empty());
        beat.title_text = title.unwrap_or_default().to_owned();
        let has_things = spec.things.as_ref().is_some_and(|t| !t.is_empty());
        let shape = spec.video.as_ref();
        if shape.and_then(Value::as_str) == Some("beam") {
            if !cells.is_empty() {
                return Err(format!(
                    "{path}: cells need fields beside the video; leave video out or give it as a share"
                ));
            }
            self.beam(&mut beat, title, note);
            return Ok(beat);
        }
        // Straight halves given by their corners get the layout made for halves.
        let straight = shape.and_then(|v| <[[f32; 2]; 4]>::deserialize(v).ok()).and_then(|[a, b, c, d]| {
            let near = |p: [f32; 2], q: [f32; 2]| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() < 0.02;
            let whole = near(c, [1.0, 1.0]) && near(d, [a[0], 1.0]) && near(b, [1.0, a[1]]);
            if self.tall() {
                (whole && a[0] < 0.01 && a[1] > 0.05).then_some(1.0 - a[1])
            } else {
                (whole && self.left && a[1] < 0.01 && a[0] > 0.05).then_some(1.0 - a[0])
            }
        });
        let straight = straight.map(|share| serde_json::json!(share));
        let shape = straight.as_ref().or(shape);
        let share = match shape {
            None => None,
            Some(Value::Number(n)) => Some((n.as_f64().unwrap_or(0.5) as f32).clamp(0.0, 1.0)),
            Some(Value::Array(points)) if points.len() == 4 => {
                let mut corners: Quad = <[[f32; 2]; 4]>::deserialize(shape.unwrap_or(&Value::Null))
                    .map_err(|e| format!("{path}.video: {e}"))?
                    .map(|[x, y]| [x.clamp(-1.0, 2.0) * w, y.clamp(-1.0, 2.0) * h]);
                for corner in &mut corners {
                    for (v, side) in corner.iter_mut().zip([w, h]) {
                        *v = if *v <= 1.0 {
                            v.min(-PAST)
                        } else if *v >= side - 1.0 {
                            v.max(side + PAST)
                        } else {
                            *v
                        };
                    }
                }
                let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
                    (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
                };
                if (0..4).any(|k| cross(corners[k], corners[(k + 1) % 4], corners[(k + 2) % 4]) < 0.0) {
                    return Err(format!("{path}.video: 4 corners clockwise from the top left, without a dent"));
                }
                beat.video = corners;
                None
            }
            Some(other) => {
                return Err(format!(
                    "{path}.video: \"beam\", the share of the picture it keeps, or 4 corners, not {other}"
                ));
            }
        };
        if shape.is_some_and(Value::is_array) {
            let xs = beat.video.map(|p| p[0].clamp(0.0, w));
            let ys = beat.video.map(|p| p[1].clamp(0.0, h));
            let low = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
            let high = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
            let cover = [low(xs), low(ys), high(xs), high(ys)];
            // The fields get the largest band the video leaves.
            let bands = [
                [0.0, 0.0, w, beat.video[0][1].min(beat.video[1][1])],
                [0.0, 0.0, beat.video[0][0].min(beat.video[3][0]), h],
                [beat.video[1][0].max(beat.video[2][0]), 0.0, w, h],
                [0.0, beat.video[2][1].max(beat.video[3][1]), w, h],
            ];
            let area = |r: &Rect| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
            let band = bands.into_iter().max_by(|a, b| area(a).total_cmp(&area(b))).expect("four bands");
            // Under the lowest the slanted edge gets over the head.
            let slope = (beat.video[1][1] - beat.video[0][1]) / (beat.video[1][0] - beat.video[0][0]).max(1.0);
            let middle = (cover[0] + cover[2]) / 2.0;
            let edge = [-0.5, 0.5].map(|k| beat.video[0][1] + slope * (middle + k * self.smallest - beat.video[0][0]));
            let top = edge[0].max(edge[1]).max(cover[1]);
            let head = (top + 0.04 * (cover[3] - top)).max(self.head[1].min(top + 0.1 * h));
            beat.aim =
                Some(Aim { head: [(cover[0] + cover[2]) / 2.0, head], height: 0.42 * (cover[3] - cover[1]), cover });
            self.fill(&mut beat, band, title, note, cells, times, has_things, path)?;
            return Ok(beat);
        }
        if self.tall() {
            let head = self.smallest;
            // Room for the top of the head under the words; less of it before things and cells.
            let above = match (cells.is_empty(), has_things) {
                (false, _) => 0.12,
                (true, true) => 0.14,
                (true, false) => 0.28,
            };
            let over = (above * head).min(self.given.over);
            let most = (0.69 * h - head + over).clamp(0.36 * h, 0.5 * h);
            let edge = match share {
                Some(share) => ((1.0 - share) * h).clamp(0.0, h),
                None => {
                    // As much as its words and cells take, and no more.
                    let mut trial = Beat { base, ..self.open(0.0) };
                    let band = [0.0, 0.0, w, most - over];
                    let used = self.fill(&mut trial, band, title, note, cells, times, has_things, path)?;
                    (used + over).clamp(0.3 * h, most).max(self.given.edge)
                }
            };
            self.need.over = self.need.over.min(over);
            if share.is_none() {
                self.need.edge = self.need.edge.max(edge);
            }
            self.fill(&mut beat, [0.0, 0.0, w, edge - over], title, note, cells, times, has_things, path)?;
            // The lowest fields go on behind the head.
            let low = beat.cells.iter().map(|c| c.rect[3]).fold(0.0, f32::max);
            for cell in beat.cells.iter_mut().filter(|c| c.rect[3] > low - 1.0) {
                cell.rect[3] = edge;
            }
            // The room's edge alone cuts the video off, so a beam opens to the sides before the fields come down.
            beat.video = quad([-PAST, -PAST, w + PAST, h + PAST]);
            (beat.room, beat.aim) = (edge, self.beside(edge, over));
            if share == Some(1.0) {
                (beat.video, beat.room, beat.aim) = (quad([-PAST, -PAST, w + PAST, h + PAST]), -PAST, None);
            }
        } else {
            let wide = ((1.0 - share.unwrap_or(0.568)) * w).round();
            let (stage, video) = if self.left {
                ([0.0, 0.0, wide, h], [wide, -PAST, w + PAST, h + PAST])
            } else {
                ([w - wide, 0.0, w, h], [-PAST, -PAST, w - wide, h + PAST])
            };
            self.fill(&mut beat, stage, title, note, cells, times, has_things, path)?;
            beat.video = quad(video);
            let cover = [video[0].max(0.0), 0.0, video[2].min(w), h];
            beat.aim = (wide > 1.0).then_some(Aim {
                head: [(cover[0] + cover[2]) / 2.0, self.head[1]],
                height: 0.44 * h,
                cover,
            });
        }
        let _ = u;
        Ok(beat)
    }

    fn beam(&mut self, beat: &mut Beat, title: Option<&str>, note: Option<&str>) {
        let ([w, h], u) = (self.canvas, self.u());
        beat.beam = true;
        let margin = 60.0 * u;
        let (middle, near, slope, room) = if self.tall() {
            let tall = (0.3 * h).min(self.head[2]);
            let top = (0.347 * h).min(0.69 * h - tall);
            beat.room = top + 0.32 * tall;
            beat.aim = Some(Aim { head: [w / 2.0, top], height: 0.2 * h, cover: [0.0, beat.room, w, h] });
            (w / 2.0, 0.065 * w, 0.335, [margin, 0.1 * h, w - margin, 0.255 * h])
        } else {
            let middle = if self.left { 0.714 * w } else { 0.286 * w };
            let (near, slope) = (0.102 * w, 0.23);
            let cover = [(middle - near - slope * h).max(0.0), 0.0, (middle + near + slope * h).min(w), h];
            beat.aim = Some(Aim { head: [middle, self.head[1]], height: 0.42 * h, cover });
            let room = if self.left {
                [margin, 0.083 * h, 0.52 * w, 0.42 * h]
            } else {
                [0.48 * w, 0.083 * h, w - margin, 0.42 * h]
            };
            (middle, near, slope, room)
        };
        let (top, foot) = (middle, near + slope * (h + PAST));
        beat.video = [[top - near, -PAST], [top + near, -PAST], [top + foot, h + PAST], [top - foot, h + PAST]];
        if let Some(title) = title {
            let size = [64.0 * u, if self.tall() { 150.0 } else { 160.0 } * u];
            let words = self.words(title, WEIGHT, [room[2] - room[0], room[3] - room[1]], size, 3);
            let below = room[1] + words.height() + 16.0 * u;
            beat.title = Some((words, [room[0], room[1]]));
            if let Some(note) = note {
                let words =
                    self.words(note, SMALL_WEIGHT, [(room[2] - room[0]) * 0.4, 100.0 * u], [38.0 * u, 46.0 * u], 2);
                beat.note = Some((words, [room[0], below]));
            }
        }
    }

    /// Puts title, note, cells and things into the band of the picture the video leaves, and says how far down they go.
    #[allow(clippy::too_many_arguments)]
    fn fill(
        &mut self,
        beat: &mut Beat,
        band: Rect,
        title: Option<&str>,
        note: Option<&str>,
        cells: &[CellSpec],
        times: &[Option<f64>],
        has_things: bool,
        path: &str,
    ) -> Result<f32, String> {
        let (u, tall) = (self.u(), self.tall());
        let margin = (if tall { 60.0 } else { 64.0 }) * u;
        let [left, top, right, bottom] = band;
        let (wide, high) = (right - left, bottom - top);
        beat.stage = band;
        if wide < 160.0 * u || high < 160.0 * u {
            if title.is_some() || !cells.is_empty() {
                return Err(format!("{path}: the video leaves too little room for words; give it a smaller share"));
            }
            return Ok(bottom);
        }
        // Apps cover the top of a tall picture.
        let first = top + if tall && top < 1.0 { 0.088 * self.canvas[1] } else { 60.0 * u };
        let (columns, rows) = grid(cells, wide > high);
        let numbers = cells.iter().any(|c| c.value.is_some());
        let drawn = cells.iter().any(|c| c.draw.is_some());
        let each = u * if drawn {
            [150.0, 240.0]
        } else if numbers {
            [120.0, 190.0]
        } else {
            [84.0, 132.0]
        }[1];
        let each = if cells.len() == 1 { each * 1.7 } else { each };
        let least = u * if drawn {
            150.0
        } else if numbers {
            120.0
        } else {
            84.0
        };
        let inner = bottom - first;
        let wanted = match (cells.is_empty(), title.is_some()) {
            (true, _) => 0.0,
            (_, false) => inner,
            _ if tall => (rows as f32 * each).min(inner * 0.66).max((rows as f32 * least).min(inner * 0.75)),
            _ => (0.63 * high).min(rows as f32 * 0.32 * high),
        };
        let things = if has_things && cells.is_empty() { 0.58 * inner } else { 0.0 };
        let mut y = first;
        if let Some(title) = title {
            let note_room = if note.is_some() { 64.0 * u } else { 0.0 };
            let foot = 30.0 * u;
            let room = [wide - 2.0 * margin, (inner - wanted - things - note_room - foot).max(70.0 * u)];
            let largest = ((if tall { 150.0 } else { 170.0 }) * u).min(self.given.size);
            let words = self.words(title, WEIGHT, room, [52.0 * u, largest], 5);
            // A title alone in a wide picture's column stands in the middle of it.
            if !tall && cells.is_empty() && !has_things {
                y = (top + (high - words.height() - note_room) / 2.0).max(first);
            }
            let height = words.height();
            let size = words.size;
            beat.title = Some((words, [left + margin, y]));
            y += height;
            if let Some(note) = note {
                let words = self.words(
                    note,
                    SMALL_WEIGHT,
                    [room[0], 100.0 * u],
                    [38.0 * u, 46.0 * u],
                    if tall { 1 } else { 2 },
                );
                y += 14.0 * u;
                let height = words.height();
                beat.note = Some((words, [left + margin, y]));
                y += height;
            }
            y += foot;
            if !cells.is_empty() || has_things {
                self.need = self.need.with(size, y);
                y = y.max(self.given.foot.min(bottom - wanted.max(things)));
            } else {
                self.need = self.need.with(size, 0.0);
            }
        }
        if !cells.is_empty() {
            let from = if title.is_some() {
                y
            } else if tall {
                first
            } else {
                top
            };
            let until = if tall { bottom.min(from + (rows as f32 * each * 1.25).max(wanted)) } else { bottom };
            self.cells(beat, [left, from, right, until], cells, times, (columns, rows), path)?;
            return Ok(until);
        }
        if has_things {
            beat.stage = [left, if title.is_some() { y } else { top }, right, bottom];
            if title.is_some() {
                // The things get a field of their own under the words.
                let p = &self.palette;
                beat.ground = if beat.base == p.main || beat.base == p.accent { p.dark } else { p.main };
                beat.cells = vec![Cell {
                    rect: beat.stage,
                    color: beat.ground,
                    value: None,
                    share: None,
                    words: None,
                    text: String::new(),
                    draw: None,
                    place: [0.0; 3],
                    at: None,
                }];
            }
            return Ok(bottom);
        }
        Ok(y + 10.0 * u)
    }

    fn cells(
        &mut self,
        beat: &mut Beat,
        [left, top, right, bottom]: Rect,
        cells: &[CellSpec],
        times: &[Option<f64>],
        (columns, rows): (usize, usize),
        path: &str,
    ) -> Result<(), String> {
        let u = self.u();
        let measured = cells.len() > 1
            && cells.iter().all(|c| c.value.is_some_and(|v| v > 0.0) && c.of.is_none())
            && cells.iter().all(|c| c.suffix == cells[0].suffix && c.prefix == cells[0].prefix);
        let most = cells.iter().filter_map(|c| c.value).fold(0.0, f64::max);
        let high = (bottom - top) / rows as f32;
        const TURNS: [&str; 9] = ["main", "dark", "accent", "light", "main", "dark", "accent", "light", "main"];
        for (k, spec) in cells.iter().enumerate() {
            let (row, column) = (k / columns, k % columns);
            // The last row shares the width its cells have.
            let across = (cells.len() - row * columns).min(columns) as f32;
            let wide = (right - left) / across;
            let rect = [
                left + column as f32 * wide,
                top + row as f32 * high,
                left + (column + 1) as f32 * wide,
                top + (row + 1) as f32 * high,
            ];
            let name = spec.color.as_deref().unwrap_or(if columns == 1 {
                if measured { ["main", "light"][k % 2] } else { ["main", "light", "main", "light"][k % 4] }
            } else {
                TURNS[(k + if columns % 4 == 0 { row } else { 0 }) % 9]
            });
            let color = self.palette.named(name).ok_or_else(|| {
                format!("{path}.cells[{k}].color: dark, main, accent, light or #RRGGBB, not \"{name}\"")
            })?;
            let at = format!("{path}.cells[{k}].draw");
            let palette = self.palette.clone();
            let draw =
                spec.draw.as_ref().map(|d| things::read(d, &at, &self.clock, &|n| palette.named(n))).transpose()?;
            let share = match (spec.value, spec.of) {
                (Some(value), Some(of)) if of > 0.0 => Some((value / of).clamp(0.0, 1.0) as f32),
                (Some(value), None) if measured => Some((value / most) as f32),
                _ => None,
            };
            let pad = [if columns == 1 { if self.tall() { 60.0 } else { 64.0 } } else { 26.0 } * u, 22.0 * u];
            let inside = [rect[2] - rect[0] - 2.0 * pad[0], rect[3] - rect[1] - 2.0 * pad[1]];
            let text = spec.text.clone().unwrap_or_default();
            let mut cell = Cell {
                rect,
                color,
                value: None,
                share,
                words: None,
                text: text.clone(),
                draw,
                place: [0.0; 3],
                at: times[k],
            };
            let mut room = inside;
            let mut from = [rect[0] + pad[0], rect[1] + pad[1]];
            if let Some(value) = spec.value {
                let mut counted = Counted {
                    value,
                    decimals: spec
                        .decimals
                        .unwrap_or_else(|| if value.fract().abs() < 1e-9 { 0 } else { decimals(value) }),
                    prefix: spec.prefix.clone().unwrap_or_default(),
                    suffix: spec.suffix.clone().unwrap_or_default(),
                    size: 0.0,
                    at: from,
                };
                let shown = counted.text(value);
                // Beside its words in a low field, above them in a high one.
                let low = inside[0] > 2.6 * inside[1];
                let size = if low { [inside[0] * 0.5, inside[1]] } else { [inside[0], inside[1] * 0.62] };
                let words = self.words(&shown, WEIGHT, size, [30.0 * u, 320.0 * u], 1);
                // Counting digits are all as wide as the widest, so the number is measured with them.
                let run = Run { text: shown.clone(), color: [1.0; 4], weight: WEIGHT };
                let figures = TextStyle { tnum: true, ..style(&self.cut(WEIGHT), words.size, 1.0) };
                let wide = lay_out(self.fonts, &[run], &figures, 1e5, None).w;
                let fits = (size[0] / wide.max(1.0)).min(1.0);
                counted.size = words.size * fits;
                let wide = wide * fits;
                if low {
                    counted.at[1] = rect[1] + (rect[3] - rect[1] - words.height()) / 2.0;
                    room = [inside[0] - wide - 36.0 * u, inside[1]];
                    from[0] += wide + 36.0 * u;
                } else {
                    room[1] = inside[1] - words.height() - 8.0 * u;
                    from[1] += words.height() + 8.0 * u;
                }
                cell.value = Some(counted);
            }
            if !text.is_empty() {
                let drawn = cell.draw.is_some();
                let row = drawn && columns == 1;
                let sizes = if row {
                    [36.0 * u, 84.0 * u]
                } else if drawn {
                    [38.0 * u, 48.0 * u]
                } else if spec.value.is_some() {
                    [30.0 * u, 72.0 * u]
                } else {
                    [34.0 * u, 112.0 * u]
                };
                let weight = if drawn && !row { SMALL_WEIGHT } else { WEIGHT };
                let room = if row {
                    [room[0] - 0.8 * inside[1], room[1]]
                } else if drawn {
                    [room[0], (room[1] * 0.45).max(48.0 * u)]
                } else {
                    room
                };
                let words = self.words(&text, weight, room, sizes, if drawn { 2 } else { 3 });
                let centred = row || !drawn && (spec.value.is_none() || inside[0] > 2.6 * inside[1]);
                if centred {
                    from[1] = rect[1] + (rect[3] - rect[1] - words.height()) / 2.0;
                }
                cell.words = Some((words, from));
            }
            if cell.draw.is_some() {
                // Beside its words or under them, wherever it gets larger; the edge of its field may cut it.
                let said = cell.words.as_ref().map_or([rect[0], rect[1]], |(words, at)| {
                    let wide = words.lines.iter().map(|l| l.w).fold(0.0, f32::max);
                    [at[0] + wide + 14.0 * u, at[1] + words.height() + 4.0 * u]
                });
                let beside = ((rect[2] - said[0]) * 1.1).min((rect[3] - rect[1]) * 0.96);
                let under = ((rect[3] - said[1]) * 1.22).min((rect[2] - rect[0]) * 0.86);
                cell.place = if beside >= under {
                    [(rect[2] - 0.5 * beside).max(said[0] + 0.5 * beside), rect[3] - 0.46 * beside, beside]
                } else {
                    [rect[2] - 0.56 * under, said[1] + 0.5 * under, under]
                };
            }
            beat.cells.push(cell);
        }
        // Words of one row of cells read as one list, so they share the smallest size.
        let sizes: Vec<f32> =
            beat.cells.iter().filter(|c| c.value.is_none()).filter_map(|c| Some(c.words.as_ref()?.0.size)).collect();
        if let Some(least) = sizes.iter().copied().reduce(f32::min).filter(|least| sizes.iter().any(|s| s > least)) {
            for cell in beat.cells.iter_mut().filter(|c| c.value.is_none()) {
                let drawn = cell.draw.is_some() && columns > 1;
                let Some((words, from)) = &mut cell.words else { continue };
                let room = [cell.rect[2] - 2.0 * from[0] + cell.rect[0], cell.rect[3] - cell.rect[1]];
                let weight = if drawn { SMALL_WEIGHT } else { WEIGHT };
                let family = self.cut(weight);
                let wanted = Fit { family: &family, weight, room, largest: least, smallest: least * 0.98, lines: 3 };
                let smaller = fit(self.fonts, &cell.text, &wanted);
                if !smaller.cut {
                    if !drawn {
                        from[1] = cell.rect[1] + (cell.rect[3] - cell.rect[1] - smaller.height()) / 2.0;
                    }
                    *words = smaller;
                }
            }
        }
        Ok(())
    }

    fn things(&mut self, spec: &BeatSpec, path: &str) -> Result<BTreeMap<String, Thing>, String> {
        let mut out = BTreeMap::new();
        let (mut ours, mut taken) = (Vec::new(), 0);
        let list = spec.things.as_deref().unwrap_or_default();
        if list.len() > MAX_THINGS {
            return Err(format!("{path}: at most {MAX_THINGS} things; use count for copies"));
        }
        for (k, value) in list.iter().enumerate() {
            let path = format!("{path}.things[{k}]");
            let thing = ThingSpec::deserialize(value).map_err(|e| format!("{path}: {e}"))?;
            let draw = thing.draw.as_ref().ok_or_else(|| format!("{path}: needs draw ({})", things::names()))?;
            let palette = self.palette.clone();
            let draw = things::read(draw, &format!("{path}.draw"), &self.clock, &|n| palette.named(n))?;
            let num = |spec: &Option<NumSpec>, or: f64| match spec {
                Some(spec) => Num::of(spec, &self.clock).map_err(|e| format!("{path}: {e}")),
                None => Ok(Num::Const(or)),
            };
            // Where Nuzky puts it, unless it says otherwise.
            let own = |spec: &Option<NumSpec>, place: &str| {
                let spec = spec.clone().unwrap_or_else(|| NumSpec::Text(place.into()));
                Num::of(&spec, &self.clock).map_err(|e| format!("{path}: {e}"))
            };
            let look = match &thing.look {
                None => Look::Speaker,
                Some(Value::String(s)) if s == "speaker" => Look::Speaker,
                Some(at) => {
                    Look::At(<[f32; 2]>::deserialize(at).map_err(|_| format!("{path}.look: \"speaker\" or [x, y]"))?)
                }
            };
            let made = Thing {
                draw,
                x: own(&thing.x, "px")?,
                y: own(&thing.y, "py")?,
                size: own(&thing.size, "pw")?,
                turn: num(&thing.turn, 0.0)?,
                open: num(&thing.open, 1.0)?,
                count: thing.count.unwrap_or(1).clamp(1, MAX_COPIES),
                look,
                slot: (0, 1),
            };
            let id = thing.id.unwrap_or_else(|| format!("{}#{k}", value));
            if !self.order.contains(&id) {
                self.order.push(id.clone());
            }
            // Things without a place of their own stand next to each other.
            let placed = thing.x.is_none() && thing.y.is_none();
            let first = taken;
            if placed {
                taken += made.count;
            }
            ours.push((id.clone(), placed.then_some(first)));
            out.insert(id, made);
        }
        for (id, first) in ours {
            let made: &mut Thing = out.get_mut(&id).expect("just read");
            made.slot = first.map_or((0, made.count), |first| (first, taken));
        }
        Ok(out)
    }
}

fn decimals(value: f64) -> usize {
    (1..4)
        .find(|d| {
            let k = 10f64.powi(*d);
            ((value * k).round() / k - value).abs() < 1e-9
        })
        .unwrap_or(2) as usize
}

fn grid(cells: &[CellSpec], wide: bool) -> (usize, usize) {
    let n = cells.len().max(1);
    let drawn = cells.iter().any(|c| c.draw.is_some());
    let columns = match (drawn, wide) {
        (false, _) if n <= 5 => 1,
        (false, _) => 2,
        (true, true) => [1, 1, 2, 3, 2, 3, 3, 4, 4, 3, 4, 4, 4][n.min(12)],
        (true, false) => [1, 1, 1, 1, 2, 2, 2, 3, 3, 3, 3, 3, 3][n.min(12)],
    };
    (columns, n.div_ceil(columns))
}

/// The pictures of words drawn so far, by what they say and how large.
#[derive(Default)]
pub struct Cache {
    rasters: HashMap<(usize, u32), Arc<TextRaster>>,
    /// Keeps the layouts the pictures are keyed by alive.
    held: Vec<Arc<TextLayout>>,
    numbers: HashMap<(String, u32, String), Arc<TextLayout>>,
}

const MAX_RASTERS: usize = 256;

impl Cache {
    fn raster(&mut self, fonts: &mut Fonts, line: &Arc<TextLayout>, px: f32) -> Arc<TextRaster> {
        let key = (Arc::as_ptr(line) as usize, px.to_bits());
        if let Some(found) = self.rasters.get(&key) {
            return found.clone();
        }
        if self.rasters.len() >= MAX_RASTERS {
            self.rasters.clear();
            self.held.clear();
        }
        let made = Arc::new(raster(fonts, line, px, None, false));
        self.held.push(line.clone());
        self.rasters.insert(key, made.clone());
        made
    }

    fn number(&mut self, fonts: &mut Fonts, family: &str, text: &str, size: f32) -> Arc<TextLayout> {
        let key = (text.to_owned(), size.to_bits(), family.to_owned());
        if self.numbers.len() >= MAX_RASTERS {
            self.numbers.clear();
        }
        let made = self.numbers.entry(key).or_insert_with(|| {
            let run = Run { text: text.to_owned(), color: [1.0; 4], weight: WEIGHT };
            Arc::new(lay_out(fonts, &[run], &TextStyle { tnum: true, ..style(family, size, 1.0) }, 1e5, None))
        });
        made.clone()
    }
}

/// The words of a frame as coverage; their colour is that of the field each pixel lies in.
struct Ink {
    w: usize,
    h: usize,
    px: f32,
    cover: Vec<u8>,
    /// What was drawn: left, top, right and bottom.
    used: [usize; 4],
}

impl Ink {
    fn new(canvas: [f32; 2], px: f32) -> Ink {
        let (w, h) = ((canvas[0] * px).ceil() as usize, (canvas[1] * px).ceil() as usize);
        Ink { w, h, px, cover: vec![0; w * h], used: [w, h, 0, 0] }
    }

    /// Draws the line with its left edge and baseline at `at` in canvas pixels, only inside `clip`, `shown` of it covering.
    fn line(&mut self, drawn: &TextRaster, baseline: f32, at: [f32; 2], clip: Rect, shown: f32) {
        let px = self.px;
        let x0 = (at[0] * px - drawn.ox).round() as i64;
        let top = at[1] * px - drawn.oy - baseline * px;
        let (whole, part) = (top.floor(), top - top.floor());
        let y0 = whole as i64;
        let (pw, ph) = (drawn.pix.width() as i64, drawn.pix.height() as i64);
        let side = |v: f32, most: usize| (v * px).round().clamp(0.0, most as f32) as i64;
        let [cl, cr] = [clip[0], clip[2]].map(|v| side(v, self.w));
        let [ct, cb] = [clip[1], clip[3]].map(|v| side(v, self.h));
        let data = drawn.pix.data();
        let alpha =
            |x: i64, y: i64| if (0..ph).contains(&y) { data[((y * pw + x) * 4 + 3) as usize] as f32 } else { 0.0 };
        for y in y0.max(ct)..(y0 + ph + 1).min(cb) {
            for x in x0.max(cl)..(x0 + pw).min(cr) {
                let (sx, sy) = (x - x0, y - y0);
                let a = (alpha(sx, sy) * (1.0 - part) + alpha(sx, sy - 1) * part) * shown;
                if a > 0.5 {
                    let i = y as usize * self.w + x as usize;
                    self.cover[i] = self.cover[i].max(a.round() as u8);
                    let (x, y) = (x as usize, y as usize);
                    let u = &mut self.used;
                    *u = [u[0].min(x), u[1].min(y), u[2].max(x + 1), u[3].max(y + 1)];
                }
            }
        }
    }

    fn image(self) -> Option<(Image, Rect)> {
        let [l, t, r, b] = self.used;
        if l >= r || t >= b {
            return None;
        }
        let mut data = Vec::with_capacity((r - l) * (b - t) * 4);
        for y in t..b {
            data.extend(self.cover[y * self.w + l..y * self.w + r].iter().flat_map(|a| [255, 255, 255, *a]));
        }
        let place = [l, t, r, b].map(|v| v as f32 / self.px);
        Some((Image::new((r - l) as u32, (b - t) as u32, Arc::new(data)), place))
    }
}

fn cropped(pix: Pixmap, px: f32) -> Option<(Image, Rect)> {
    let (w, h) = (pix.width() as usize, pix.height() as usize);
    let data = pix.data();
    let filled = |y: usize| data[y * w * 4..(y + 1) * w * 4].iter().any(|v| *v != 0);
    let top = (0..h).find(|y| filled(*y))?;
    let bottom = (0..h).rfind(|y| filled(*y))? + 1;
    let part = pix.clone_rect(IntRect::from_ltrb(0, top as i32, w as i32, bottom as i32)?)?;
    let place = [0.0, top as f32 / px, w as f32 / px, bottom as f32 / px];
    let (w, h) = (part.width(), part.height());
    let mut rgba = part.take();
    super::straight_alpha(&mut rgba);
    Some((Image::new(w, h, Arc::new(rgba)), place))
}

impl Built {
    pub fn told(&self) -> &[Told] {
        &self.texts
    }

    pub fn times(&self) -> Vec<f64> {
        self.beats.iter().skip(1).map(|b| b.at).collect()
    }

    /// How much of each beat the moment `t` is; the shares add up to 1.
    fn shares(&self, t: f64) -> Vec<f32> {
        let mut shares = vec![0.0; self.beats.len()];
        shares[0] = 1.0;
        for (k, beat) in self.beats.iter().enumerate().skip(1) {
            let on = moving(t, beat.start, MOVE_S);
            for share in &mut shares[..k] {
                *share *= 1.0 - on;
            }
            shares[k] = on;
        }
        shares
    }

    fn mixed<const N: usize>(&self, shares: &[f32], pick: impl Fn(&Beat) -> [f32; N]) -> [f32; N] {
        let mut out = [0.0; N];
        for (beat, share) in self.beats.iter().zip(shares).filter(|(_, s)| **s > 0.0) {
            for (sum, v) in out.iter_mut().zip(pick(beat)) {
                *sum += v * share;
            }
        }
        out
    }

    /// The corners of the video at `shares`. One that leaves the edge of the picture sets out from the edge itself, as the
    /// footage does, not from past it.
    fn video(&self, shares: &[f32]) -> Quad {
        let corners = self.mixed::<8>(shares, |b| {
            let corners: Quad = b.video.map(|corner| std::array::from_fn(|i| from_edge(corner[i], self.canvas[i])));
            corners.as_flattened().try_into().expect("four corners")
        });
        std::array::from_fn(|k| std::array::from_fn(|i| past_edge(corners[k * 2 + i], self.canvas[i])))
    }

    /// Where the room for the video begins at `shares`, as `video` tells its corners.
    fn room(&self, shares: &[f32]) -> f32 {
        let [room] = self.mixed(shares, |b| [from_edge(b.room, self.canvas[1])]);
        past_edge(room, self.canvas[1])
    }

    /// How far the video moves, in canvas pixels, and how large it is drawn, for footage that covers `shown` of the
    /// canvas on its own.
    pub fn push(&self, t: f64, whole: Rect, shown: Rect, shot: Option<Option<[f32; 3]>>) -> [f32; 3] {
        // A shot without a head shows its middle.
        let faceless = shot == Some(None);
        let cut_off = matches!(shot, Some(Some([_, top, _])) if cut_off(top - whole[1], whole[3] - whole[1]));
        // Where no head asks for room, what the edit cropped away stays away.
        let [w, h] = self.canvas;
        let shown =
            if faceless { [shown[0].max(0.0), shown[1].max(0.0), shown[2].min(w), shown[3].min(h)] } else { shown };
        let [cx, top, height] = match shot {
            Some(Some(head)) => head,
            None => self.head,
            Some(None) => [(shown[0] + shown[2]) / 2.0, shown[1], 0.0],
        };
        let shares = self.shares(t);
        self.mixed(&shares, |beat| {
            let Some(mut aim) = beat.aim else { return [0.0, 0.0, 1.0] };
            if cut_off {
                aim.head[1] = aim.head[1].max(aim.cover[1]);
            }
            let (w, h) = (shown[2] - shown[0], shown[3] - shown[1]);
            let need = [aim.cover[2] - aim.cover[0], aim.cover[3] - aim.cover[1]];
            // Large enough to reach the foot of the frame from where the head goes.
            let reach = (aim.cover[3] - aim.head[1]) / (shown[3] - top).max(1.0);
            let filled = (need[0] / w).max(need[1] / h).min(LARGEST);
            let least = filled.max(reach.min(1.0));
            let scale = if faceless { filled } else { (aim.height / height).clamp(least, least.max(1.0)) };
            // Across, the head goes no further than into the middle third: each step to the side shows footage the edit
            // cropped away.
            let middle = (aim.cover[0] + aim.cover[2]) / 2.0;
            let natural = middle + (cx - self.canvas[0] / 2.0) * scale;
            let across = natural.clamp(aim.head[0] - 0.12 * need[0], aim.head[0] + 0.12 * need[0]);
            let aim = if beat.beam { aim } else { Aim { head: [across, aim.head[1]], ..aim } };
            let slide = |head: f32, to: f32, from: [f32; 2], cover: [f32; 2]| {
                let (low, high) = (cover[1] - from[1] * scale, cover[0] - from[0] * scale);
                (to - head * scale).clamp(low.min(high), high.max(low))
            };
            let aim = if faceless {
                let middle = [(aim.cover[0] + aim.cover[2]) / 2.0, (aim.cover[1] + aim.cover[3] - h * scale) / 2.0];
                Aim { head: middle, ..aim }
            } else {
                aim
            };
            [
                slide(cx, aim.head[0], [shown[0], shown[2]], [aim.cover[0], aim.cover[2]]),
                slide(top, aim.head[1], [shown[1], shown[3]], [aim.cover[1], aim.cover[3]]),
                scale,
            ]
        })
    }

    /// The head in the shot of the file `asset_id` at `source_us`, as shares of the footage: `Some(None)` in one without a
    /// head, and `None` where nobody looked.
    pub fn shot(&self, asset_id: &str, source_us: i64) -> Option<Option<[f32; 3]>> {
        let of = || self.shots.iter().filter(|s| s.asset == asset_id);
        let now = of().filter(|s| s.us <= source_us + 1).max_by_key(|s| s.us);
        now.or_else(|| of().min_by_key(|s| s.us)).map(|s| {
            let [x, top, high] = s.head?;
            let next = s.walk.partition_point(|p| p.0 <= source_us);
            let x = match (next.checked_sub(1).and_then(|k| s.walk.get(k)), s.walk.get(next)) {
                (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (source_us - a.0) as f32 / (b.0 - a.0).max(1) as f32,
                (Some(p), None) | (None, Some(p)) => p.1,
                (None, None) => x,
            };
            Some([x, top, high])
        })
    }

    /// How far to the side the middle of the video is from the middle of the picture, and how wide the video is.
    pub fn aside(&self, t: f64) -> (f32, f32) {
        let shares = self.shares(t);
        let [left, right] = self.mixed(&shares, |b| match b.aim {
            Some(aim) if !b.beam => [aim.cover[0], aim.cover[2]],
            Some(aim) => [aim.head[0] - self.canvas[0] * 0.27, aim.head[0] + self.canvas[0] * 0.27],
            None => [0.0, self.canvas[0]],
        });
        if self.canvas[1] >= self.canvas[0] {
            return (0.0, self.canvas[0]);
        }
        ((left + right - self.canvas[0]) / 2.0, right - left)
    }

    pub fn frame(&self, fonts: &mut Fonts, cache: &mut Cache, t: f64, px: f32) -> Option<Frame> {
        if t < 0.0 || t >= self.end {
            return None;
        }
        let shares = self.shares(t);
        if shares.iter().zip(&self.beats).all(|(s, b)| *s < 1e-4 || b.aim.is_none()) {
            return None;
        }
        let (video, room) = (self.video(&shares), self.room(&shares));
        let [overhang] = self.mixed(&shares, |b| [b.aim.map_or(0.0, |aim| (b.room - aim.head[1]).max(0.0))]);
        let base = self.mixed(&shares, |b| b.base);
        let [w, h] = self.canvas;
        let mut fields = vec![Field {
            corners: quad([-PAST, -PAST, w + PAST, h + PAST]),
            color: base,
            // Between two fields the words change colour with them, not at once.
            on: self.mixed(&shares, |b| self.palette.on(b.base)),
            lit: false,
        }];
        let mut ink = Ink::new(self.canvas, px);
        let mut over = Pixmap::new(ink.w as u32, ink.h as u32)?;
        let ground = self.mixed(&shares, |b| b.ground);
        self.things(fonts, &shares, t, px, ground, &mut over);
        // The words above keep their field to themselves.
        if self.beats.iter().zip(&shares).all(|(b, s)| *s < 1e-3 || !b.beam) {
            let [top] = self.mixed(&shares, |b| [if b.aim.is_some() { b.stage[1] } else { 0.0 }]);
            let rows = ((top * px).round().max(0.0) as usize).min(ink.h);
            over.data_mut()[..rows * ink.w * 4].fill(0);
            // What comes from behind the video shows only once it is over its edge, bars under the video or not.
            if h >= w {
                let from = ((room * px).round().max(0.0) as usize).min(ink.h);
                over.data_mut()[from * ink.w * 4..].fill(0);
            }
        }
        // The light above the room, between the edges of the beam.
        let now = self.beats.iter().rposition(|b| b.start <= t).unwrap_or(0);
        let (beat, before) = (&self.beats[now], &self.beats[now.saturating_sub(1)]);
        let light = |corners: Quad| {
            let color = self.palette.light;
            Field { corners, color, on: self.palette.on(color), lit: true }
        };
        if before.beam && !beat.beam && room > 0.0 && t < beat.start + MOVE_S + 0.1 {
            // It opens to the sides, then the fields come down over it.
            fields.push(light(video));
            let foot = beat.cells.iter().map(|c| c.rect[1]).fold(beat.room, f32::min).max(0.0);
            let down = moving(t, beat.start + 0.08, MOVE_S);
            if foot * down > 0.5 {
                let corners = quad([-PAST, -PAST, w + PAST, foot * down]);
                fields.push(Field { corners, color: beat.base, on: self.palette.on(beat.base), lit: false });
            }
        }
        self.cells(fonts, cache, t, px, &mut fields, &mut ink, &mut over);
        self.words(fonts, cache, t, px, &mut ink);
        if beat.beam && room > 0.0 {
            // Out of fields it opens from a line; out of the whole picture its edges are the video's.
            let open = if before.beam || before.aim.is_none() { 1.0 } else { moving(t, beat.start, MOVE_S) };
            let corners: Quad = std::array::from_fn(|k| {
                let (at, middle) = (beat.video[k], (beat.video[0][0] + beat.video[1][0]) / 2.0);
                if open < 1.0 { [middle + (at[0] - middle) * open, at[1]] } else { video[k] }
            });
            fields.push(light(corners));
        }
        fields.truncate(MAX_FIELDS);
        Some(Frame {
            canvas: self.canvas,
            seconds: t as f32,
            fields,
            video,
            room,
            overhang,
            dim: self.dim(t),
            shade: mix(self.palette.dark, [1.0; 3], 0.12),
            texture: self.texture,
            close: self.head[2] / h,
            faceless: false,
            over: cropped(over, px),
            ink: ink.image(),
            ground: None,
            apart: self.beats.iter().zip(&shares).filter(|(b, _)| b.aim.is_some()).map(|(_, s)| s).sum(),
            footage: None,
        })
    }

    /// How dark the footage is while a beam waits for its word, on which its light flickers on.
    fn dim(&self, t: f64) -> f32 {
        let mut dim: f32 = 0.0;
        for (before, beat) in self.beats.iter().zip(&self.beats[1..]).filter(|(a, b)| b.beam && !a.beam) {
            let on = beat.start + LEAD_S;
            if before.at > on || beat.start <= 0.0 {
                continue;
            }
            let lit = [(0.0, 0.0), (0.07, 0.72), (0.14, 0.16)].into_iter().find(|(until, _)| t < on + until);
            let lit = lit.map_or(1.0, |(_, lit)| lit);
            dim = dim.max(0.8 * moving(t, on - 0.42, 0.36) * (1.0 - lit));
        }
        dim
    }

    fn words(&self, fonts: &mut Fonts, cache: &mut Cache, t: f64, px: f32, ink: &mut Ink) {
        for (k, beat) in self.beats.iter().enumerate() {
            let parts = [(&beat.title, 0.0, true), (&beat.note, 0.22, false)];
            for (part, late, title) in parts {
                let Some((words, at)) = part else { continue };
                let pick = |b: &Beat| {
                    if title {
                        b.title.as_ref().map(|t| (t.1, t.0.size))
                    } else {
                        b.note.as_ref().map(|t| (t.1, t.0.size))
                    }
                };
                let same = |b: &Beat| {
                    b.title_text == beat.title_text
                        && pick(b).is_some_and(|(p, s)| {
                            (p[0] - at[0]).abs() + (p[1] - at[1]).abs() + (s - words.size).abs() < 3.0
                        })
                };
                if k > 0 && same(&self.beats[k - 1]) {
                    continue;
                }
                let leaves = self.beats[k + 1..].iter().find(|b| !same(b)).map_or(self.end, |b| b.start);
                let from = beat.start + (LEAD_S - 0.1).min(beat.start + LEAD_S) + late;
                if t < from || t > leaves + LEAVE_S + 0.3 {
                    continue;
                }
                for (n, line) in words.lines.iter().enumerate() {
                    let on = rising(t, from + n as f64 * LINE_S, RISE_S);
                    let off = moving(t, leaves - 0.06 + n as f64 * 0.05, LEAVE_S);
                    self.line(
                        fonts,
                        cache,
                        line,
                        words,
                        n,
                        *at,
                        on,
                        off,
                        [0.0, 0.0, self.canvas[0], self.canvas[1]],
                        px,
                        ink,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn line(
        &self,
        fonts: &mut Fonts,
        cache: &mut Cache,
        line: &Arc<TextLayout>,
        words: &Words,
        n: usize,
        at: [f32; 2],
        on: f32,
        off: f32,
        clip: Rect,
        px: f32,
        ink: &mut Ink,
    ) {
        if on <= 0.0 || off >= 1.0 {
            return;
        }
        let y = at[1] + words.baseline(n) + ((1.0 - on) * 0.4 - off * 0.25) * words.size;
        let drawn = cache.raster(fonts, line, px);
        ink.line(&drawn, line.baselines.first().copied().unwrap_or(line.h), [at[0], y], clip, on * (1.0 - off));
    }

    #[allow(clippy::too_many_arguments)]
    fn cells(
        &self,
        fonts: &mut Fonts,
        cache: &mut Cache,
        t: f64,
        px: f32,
        fields: &mut Vec<Field>,
        ink: &mut Ink,
        over: &mut Pixmap,
    ) {
        for (k, beat) in self.beats.iter().enumerate() {
            if beat.cells.is_empty() || (k > 0 && self.beats[k - 1].cell_key == beat.cell_key) {
                continue;
            }
            let leaves = self.beats[k + 1..].iter().find(|b| b.cell_key != beat.cell_key).map(|b| b.start);
            // The same cells with other numbers go on from the ones before.
            let before = (k > 0).then(|| &self.beats[k - 1].cells).filter(|were| {
                were.len() == beat.cells.len()
                    && were.iter().zip(&beat.cells).all(|(a, b)| a.text == b.text && a.color == b.color)
            });
            let columns = beat.cells.iter().filter(|c| (c.rect[1] - beat.cells[0].rect[1]).abs() < 1.0).count();
            for (n, cell) in beat.cells.iter().enumerate() {
                let late = (n / columns.max(1)) as f64 * 0.12 + (n % columns.max(1)) as f64 * 0.07;
                let from =
                    cell.at.filter(|at| at - LEAD_S > beat.start).map_or(beat.start + 0.12 + late, |at| at - LEAD_S);
                let continued = before.map(|were| &were[n]);
                let open = if continued.is_some() { moving(t, beat.start, MOVE_S) } else { moving(t, from, MOVE_S) };
                // The last hundredths of the way take long, and a gap at the edge reads as a mistake.
                let open = (open * 1.03).min(1.0);
                let gone = leaves.map_or(0.0, |leaves| moving(t, leaves + late, MOVE_S));
                // Handed over to the next beat's cell of the same words.
                let handed = leaves.is_some_and(|leaves| {
                    t >= leaves
                        && self.beats[k + 1..].iter().find(|b| b.cell_key != beat.cell_key).is_some_and(|next| {
                            next.cells.len() == beat.cells.len()
                                && next
                                    .cells
                                    .iter()
                                    .zip(&beat.cells)
                                    .all(|(a, b)| a.text == b.text && a.color == b.color)
                        })
                });
                if handed || (continued.is_some() && t < beat.start) || open <= 0.0 || gone >= 1.0 {
                    continue;
                }
                let rect = match continued {
                    Some(was) => std::array::from_fn(|i| was.rect[i] + (cell.rect[i] - was.rect[i]) * open),
                    None => cell.rect,
                };
                let open = if continued.is_some() { 1.0 } else { open };
                let wide = rect[2] - rect[0];
                let shown = [rect[0] + wide * gone, rect[1], rect[0] + wide * open, rect[3]];
                // A sliver of a field about to open reads as a mistake.
                if shown[2] - shown[0] < (0.02 * wide).max(0.5) {
                    continue;
                }
                let tones = self.palette.tones(cell.color);
                // A pixel over its neighbour, which is drawn after it, so nothing shows between them.
                let seam = 1.0;
                let full = [shown[0], shown[1], shown[2] + seam, shown[3] + seam];
                fields.push(Field { corners: quad(full), color: cell.color, on: tones.text, lit: false });
                let said = from + LEAD_S;
                let off = leaves.map_or(0.0, |leaves| moving(t, leaves - 0.2, 0.32));
                let counted = rising(t, if continued.is_some() { beat.start } else { said - 0.1 }, 1.1);
                if let Some(share) = cell.share {
                    let was = continued.and_then(|c| c.share).unwrap_or(0.0);
                    let filled = rect[0] + wide * (was + (share - was) * counted);
                    let part = [shown[0], shown[1], filled.min(shown[2]), shown[3] + seam];
                    if part[2] - part[0] > 0.5 {
                        let accent = if contrast(self.palette.accent, cell.color) < 1.2 {
                            self.palette.dark
                        } else {
                            self.palette.accent
                        };
                        fields.push(Field {
                            corners: quad(part),
                            color: accent,
                            on: self.palette.on(accent),
                            lit: false,
                        });
                    }
                }
                if let Some(Drawing::Parts(_) | Drawing::Eye) = &cell.draw {
                    let up = if continued.is_some() { 1.0 } else { rising(t, said - 0.08, 0.9) };
                    self.in_cell(fonts, cell, shown, tones, t, up, px, over);
                }
                if let Some(counted_to) = &cell.value {
                    let was = continued.and_then(|c| c.value.as_ref()).map_or(0.0, |v| v.value);
                    let value = was + (counted_to.value - was) * counted as f64;
                    let text = counted_to.text(value);
                    let line = cache.number(fonts, &self.family, &text, counted_to.size);
                    let words = Words { lines: Vec::new(), size: counted_to.size, cut: false };
                    let on = if continued.is_some() { 1.0 } else { rising(t, said - 0.1, RISE_S) };
                    self.line(fonts, cache, &line, &words, 0, counted_to.at, on, off, rect, px, ink);
                }
                if let Some((words, at)) = &cell.words {
                    for (n, line) in words.lines.iter().enumerate() {
                        let on =
                            if continued.is_some() { 1.0 } else { rising(t, said - 0.05 + n as f64 * LINE_S, RISE_S) };
                        self.line(fonts, cache, line, words, n, *at, on, off, rect, px, ink);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn in_cell(
        &self,
        fonts: &mut Fonts,
        cell: &Cell,
        shown: Rect,
        tones: Tones,
        t: f64,
        up: f32,
        px: f32,
        over: &mut Pixmap,
    ) {
        let [left, top, right, bottom] = shown.map(|v| (v * px).round() as i32);
        let (w, h) = (right - left, bottom - top);
        if up <= 0.0 || w <= 0 || h <= 0 {
            return;
        }
        let Some(mut part) = Pixmap::new(w as u32, h as u32) else { return };
        let [x, y, side] = cell.place;
        let y = y + (1.0 - up) * side * 1.3;
        let world = Transform::from_translate(-(left as f32), -(top as f32)).pre_scale(px, px);
        let vars = Vars { t, end: self.end, n: 1.0, ..Default::default() };
        match &cell.draw {
            Some(Drawing::Eye) => {
                let eye = self.eye([x, y], side, 1.0, [0.0, 0.0], t, 0.0, tones);
                things::eye(&eye, world, &mut part);
            }
            Some(Drawing::Parts(parts)) => {
                let world = world.pre_translate(x - side / 2.0, y - side / 2.0).pre_scale(side / 100.0, side / 100.0);
                Painter { fonts, family: &self.family, tones }.draw(&[(parts, 1.0)], &vars, world, &mut part);
            }
            None => return,
        }
        over.draw_pixmap(left, top, part.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    fn eye(&self, at: [f32; 2], w: f32, open: f32, look: [f32; 2], t: f64, i: f32, tones: Tones) -> Eye {
        let rnd = |n: f32| ((n * 127.1 + 311.7).sin() * 43758.547).rem_euclid(1.0);
        let blink = (t as f32 + rnd(i) * 3.0) % 2.3;
        let open = open * if blink < 0.16 { (blink - 0.08).abs() / 0.08 } else { 1.0 };
        let jitter = (t as f32 * 1.7 + i * 0.37).floor();
        let off = 0.1 * (rnd(jitter + i * 7.0) - 0.5) * 2.0;
        let p = &self.palette;
        let deep = p.dark.map(|v| (v * 1.95).min(1.0));
        let (pale, white) = (p.light, tones.paper);
        // No two next to or under each other are alike.
        let kinds = [
            (pale, p.main, deep),
            (white, p.accent, p.main),
            (pale, deep, p.accent),
            (white, p.main, p.light),
            (white, p.accent, deep),
            (pale, p.main, p.accent),
        ];
        let (white, iris, lid) = kinds[i as usize % kinds.len()];
        Eye {
            x: at[0],
            y: at[1],
            w,
            open,
            look: [look[0] + off, look[1] + off * 0.5],
            white,
            iris,
            lid,
            pupil: mix(p.dark, [0.0; 3], 0.55),
        }
    }

    /// Where copy `i` of `count` goes and how large it is: in rows over its stage, or down both sides of a beam, smaller
    /// the closer to the speaker's feet it gets.
    fn spread(&self, beat: &Beat, i: usize, count: usize) -> [f32; 3] {
        let [w, h] = self.canvas;
        let [left, mut top, right, bottom] = beat.stage;
        let rows = |[left, top, right, bottom]: Rect, i: usize, count: usize| {
            let (wide, high) = ((right - left).max(1.0), (bottom - top).max(1.0));
            let columns = ((count as f32 * wide / high / 1.3).sqrt().round() as usize).clamp(1, count);
            let lines = count.div_ceil(columns);
            let own = if i / columns + 1 == lines { count - (lines - 1) * columns } else { columns };
            let (across, down) = (wide / own as f32, high / lines as f32);
            let size = (wide / columns as f32 * 0.9).min(down * if lines == 1 { 1.0 } else { 1.05 });
            [left + ((i % columns) as f32 + 0.5) * across, top + ((i / columns) as f32 + 0.5) * down, size]
        };
        if !beat.beam {
            return rows([left, top, right, bottom], i, count);
        }
        if let Some((words, at)) = beat.title.as_ref() {
            top = at[1] + words.height() + 0.03 * h;
        }
        let edge = |y: f32, k: usize| {
            let (a, b) = (beat.video[k], beat.video[3 - k]);
            a[0] + (b[0] - a[0]) * ((y - a[1]) / (b[1] - a[1]))
        };
        if w > h {
            // Beside the speaker, on the side of the title.
            let low = bottom - 0.06 * h;
            let margin = 0.033 * w;
            let near = if beat.video[0][0] > w / 2.0 {
                [margin, edge(low, 0) - margin]
            } else {
                [edge(low, 1) + margin, w - margin]
            };
            return rows([near[0], top.max(0.3 * h), near[1], low], i, count);
        }
        let lines = count.div_ceil(2);
        let line = i / 2;
        top = top.max(0.27 * h);
        let step = (0.088 * h).min((0.62 * h - top) / lines as f32);
        let y = top + (line as f32 + 0.5) * step;
        let size = (0.19 * w - line as f32 * 0.03 * w).max(0.09 * w).min(step * 1.35);
        // Over the light by a tip at most; the frame's own edge may cut it.
        let aside = |room: f32| (room * 0.5).min(room + 0.014 * w - size * 0.5);
        if i.is_multiple_of(2) { [aside(edge(y, 0)), y, size] } else { [w - aside(w - edge(y, 1)), y, size] }
    }

    fn things(&self, fonts: &mut Fonts, shares: &[f32], t: f64, px: f32, base: Rgb, over: &mut Pixmap) {
        let tones = self.palette.tones(base);
        let world = Transform::from_scale(px, px);
        for (rank, id) in self.order.iter().enumerate() {
            let most = self.beats.iter().filter_map(|b| b.things.get(id)).map(|a| a.count).max().unwrap_or(0);
            for i in 0..most {
                // A beat with fewer copies sends the others away.
                let copy = |b: &Beat| b.things.get(id).is_some_and(|a| a.count > i);
                let Some(first) = self.beats.iter().position(copy) else { continue };
                let last = self.beats.iter().rposition(copy).expect("it is in one");
                let there: Vec<(&Thing, &Beat, f32)> = self
                    .beats
                    .iter()
                    .zip(shares)
                    .filter(|(b, _)| copy(b))
                    .filter_map(|(b, s)| Some((b.things.get(id)?, b, *s)))
                    .collect();
                let whole: f32 = there.iter().map(|x| x.2).sum();
                let leaves = self.beats.get(last + 1).map_or(self.end, |b| b.start);
                // Before its beat it is where that beat puts it; after its last beat, where it was.
                let mixed: Vec<(&Thing, &Beat, f32)> = if whole < 1e-4 {
                    let (thing, beat) = if t < leaves { (0, first) } else { (there.len() - 1, last) };
                    vec![(there[thing].0, &self.beats[beat], 1.0)]
                } else {
                    there.into_iter().filter(|x| x.2 > 0.0).map(|(a, b, s)| (a, b, s / whole)).collect()
                };
                let count = most;
                let lands = self.beats[first].start + (LEAD_S - 0.3).max(0.0) + rank as f64 * 0.05;
                let vars =
                    Vars { t, end: self.end, i: i as f64, n: count as f64, copy: i as f64, ..Default::default() };
                let gap = (0.09f64).min(0.6 / count as f64);
                let on = rising(t, lands + i as f64 * gap, 0.9);
                let off = moving(t, leaves + i as f64 * gap * 0.3, 0.45);
                if on <= 0.0 || off >= 1.0 {
                    continue;
                }
                let sum =
                    |pick: &dyn Fn(&Thing, &Beat) -> f32| mixed.iter().map(|(a, b, s)| pick(a, b) * s).sum::<f32>();
                let place = |a: &Thing, b: &Beat| -> [f32; 3] {
                    let s = b.stage;
                    let (wide, high) = ((s[2] - s[0]).max(1.0), (s[3] - s[1]).max(1.0));
                    let side = wide.min(high);
                    let [x, y, size] = self.spread(b, a.slot.0 + i, a.slot.1);
                    let point = [(x - s[0]) / wide * 100.0, (y - s[1]) / high * 100.0, 0.0].map(f64::from);
                    let vars = Vars { point, tile: [f64::from(size / side * 100.0); 2], n: a.count as f64, ..vars };
                    let [x, y, size] = [&a.x, &a.y, &a.size].map(|n| n.at(&vars) / 100.0);
                    [s[0] + x * wide, s[1] + y * high, size * side]
                };
                let [x, y, size] = [0, 1, 2].map(|k| sum(&|a, b| place(a, b)[k]));
                if size < 1.0 {
                    continue;
                }
                let turn = sum(&|a, _| a.turn.at(&vars));
                let strongest = mixed.iter().max_by(|a, b| a.2.total_cmp(&b.2)).expect("it is in a beat");
                match &strongest.0.draw {
                    Drawing::Eye => {
                        let open = sum(&|a, _| a.open.at(&vars)).clamp(0.0, 1.0) * on * (1.0 - off);
                        let look = match strongest.0.look {
                            Look::Speaker => {
                                let aim = strongest.1.aim.map_or([self.canvas[0] / 2.0, self.canvas[1]], |aim| {
                                    [aim.head[0], aim.head[1] + 0.4 * self.head[2]]
                                });
                                [aim[0] - x, aim[1] - y]
                            }
                            Look::At([lx, ly]) => {
                                let s = strongest.1.stage;
                                [s[0] + lx / 100.0 * (s[2] - s[0]) - x, s[1] + ly / 100.0 * (s[3] - s[1]) - y]
                            }
                        };
                        let far = look[0].hypot(look[1]).max(1.0);
                        let turned = moving(t, lands + 0.25 + i as f64 * 0.05, 0.35);
                        let idle = [(i as f32 * 2.2).sin() * 0.8, -0.6];
                        let look = [0, 1].map(|c| idle[c] + (look[c] / far - idle[c]) * turned);
                        let eye = self.eye([x, y], size, open, look, t, i as f32, tones);
                        let flat = rising(t, lands + i as f64 * gap, 0.3) * (1.0 - moving(t, leaves + 0.22, 0.2));
                        if flat < 0.04 {
                            continue;
                        }
                        let world = world.pre_translate(0.0, y).pre_scale(1.0, flat.max(0.001)).pre_translate(0.0, -y);
                        things::eye(&eye, world, over);
                    }
                    Drawing::Parts(_) => {
                        // It comes from behind the nearest edge of the fields and leaves behind it.
                        let s = strongest.1.stage;
                        let away = size * 0.75;
                        let edges = [
                            ([s[0] - away - x, 0.0], x - s[0]),
                            ([s[2] + away - x, 0.0], s[2] - x),
                            ([0.0, s[1] - away - y], (y - s[1]) + 0.2 * size),
                            ([0.0, s[3] + away - y], s[3] - y),
                        ];
                        let ([dx, dy], _) = edges.into_iter().min_by(|a, b| a.1.total_cmp(&b.1)).expect("four edges");
                        let out = (1.0 - on).max(off);
                        let world = world
                            .pre_translate(x + dx * out, y + dy * out)
                            .pre_rotate(turn)
                            .pre_scale(size / 100.0, size / 100.0)
                            .pre_translate(-50.0, -50.0);
                        let parts: Vec<(&things::Parts, f32)> = mixed
                            .iter()
                            .filter_map(|(a, _, k)| if let Drawing::Parts(p) = &a.draw { Some((p, *k)) } else { None })
                            .collect();
                        let all: f32 = parts.iter().map(|p| p.1).sum();
                        let parts: Vec<_> = parts.into_iter().map(|(p, k)| (p, k / all)).collect();
                        Painter { fonts, family: &self.family, tones }.draw(&parts, &vars, world, over);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn made(fields: Value, canvas: [f32; 2]) -> Built {
        let cues = BTreeMap::from([("two".to_owned(), 3.0), ("then".to_owned(), 6.0)]);
        build(&fields, &cues, 10.0, canvas, &mut Fonts::bundled()).unwrap()
    }

    fn story(beats: Value) -> Value {
        json!({"colors": ["#14213A", "#8E6BA8", "#C9783F"], "font": "Literata", "head": [0.5, 0.1, 0.3], "beats": beats})
    }

    const SHAPES: [[f32; 2]; 3] = [[1080.0, 1920.0], [1920.0, 1080.0], [1080.0, 1080.0]];

    #[test]
    fn what_was_never_there_can_be_gone() {
        let beats = [
            json!({"cells": [{"text": "a"}], "things": [{"id": "new", "gone": true}, {"id": "head", "draw": "head"}]}),
            json!({"at": 1, "cells": [{"id": "x", "gone": true}], "things": [{"id": "old", "gone": true}]}),
        ];
        for state in states(&beats) {
            assert_eq!(state["cells"], json!([{"text": "a"}]));
            assert_eq!(state["things"], json!([{"id": "head", "draw": "head"}]));
        }
    }

    #[test]
    fn a_beat_changes_only_what_it_names() {
        let states = states(&[
            json!({"title": "Nine", "things": [{"id": "form", "count": 9, "draw": "document"}]}),
            json!({"at": 1, "title": "Two", "things": [{"id": "form", "count": 2}]}),
            json!({"at": 2, "things": [{"id": "pen", "draw": "key"}]}),
            json!({"at": 3, "clear": true, "things": [{"id": "pen", "count": 3}]}),
        ]);
        assert_eq!(states[1]["things"], json!([{"id": "form", "count": 2, "draw": "document"}]));
        assert_eq!(states[2]["things"].as_array().unwrap().len(), 2);
        assert_eq!(states[2]["title"], "Two");
        assert_eq!(states[3]["things"], json!([{"id": "pen", "draw": "key", "count": 3}]));
        assert!(states[3].get("title").is_none());
    }

    #[test]
    fn words_twice_as_long_stay_whole_inside_their_fields_and_off_the_head() {
        let long = "Každý zaměstnanec stráví vyplňováním formulářů průměrně devět pracovních dní v roce";
        let scenes = [
            json!([{"title": long}]),
            json!([{"title": long, "note": "Průzkum mezi 1 200 firmami", "things": [{"draw": "document", "count": 9}]}]),
            json!([{"title": long, "cells": [{"text": "Delší otevírací doba ve všech pobočkách"},
                {"text": "Reklamace vyřídíme nejpozději do tří dnů"}, {"text": "Jedna faktura za celý měsíc"}]}]),
            json!([{"title": "Cena", "cells": [{"value": 26540, "suffix": " Kč", "text": "dosavadní cena jedné objednávky"},
                {"value": 6130, "suffix": " Kč", "text": "nová cena"}]}]),
            json!([{"video": "beam", "title": "Rozhoduje jenom jeden člověk z celé firmy"}]),
        ];
        for canvas in SHAPES {
            for scene in &scenes {
                let built = made(story(scene.clone()), canvas);
                for told in built.told() {
                    assert!(!told.cut, "{canvas:?} {told:?}");
                    let [left, top, right, bottom] = told.rect;
                    assert!(
                        left >= 0.0 && top >= 0.0 && right <= canvas[0] && bottom <= canvas[1],
                        "{canvas:?} {told:?}"
                    );
                    let beat = &built.beats[1];
                    let head = beat.aim.map_or(canvas[1], |aim| aim.head[1]);
                    assert!(
                        canvas[1] < canvas[0] || bottom <= head + 1.0,
                        "{canvas:?} {told:?} over the head at {head}"
                    );
                    let cells = beat.cells.iter().filter(|c| c.text == told.text && !c.text.is_empty());
                    for cell in cells {
                        assert!(right <= cell.rect[2] && bottom <= cell.rect[3], "{canvas:?} {told:?} {:?}", cell.rect);
                    }
                }
            }
        }
    }

    #[test]
    fn words_read_on_every_field_of_any_brand() {
        for colors in [
            ["#2A1B3D", "#8E6BA8", "#C9783F"],
            ["#000000", "#FFFFFF", "#FF0000"],
            ["#777777", "#808080", "#7F7F7F"],
            ["#FFD400", "#00C2A8", "#F2A93B"],
        ] {
            let palette = Palette::of(&colors.map(str::to_owned)).unwrap();
            for field in [palette.dark, palette.main, palette.accent, palette.light] {
                let ratio = contrast(palette.on(field), field);
                assert!(ratio >= CONTRAST, "{colors:?}: {ratio}");
            }
        }
    }

    #[test]
    fn cells_end_a_beam_unless_their_beat_asks_for_it() {
        let after_beam = |beat: Value| states(&[json!({"video": "beam", "title": "a"}), beat]).pop().unwrap();
        assert!(after_beam(json!({"at": 1, "cells": [{"text": "b"}]})).get("video").is_none());
        assert_eq!(after_beam(json!({"at": 1, "title": "b"}))["video"], "beam");
        assert_eq!(after_beam(json!({"at": 1, "video": 0.6, "cells": [{"text": "b"}]}))["video"], 0.6);
        let asked = after_beam(json!({"at": 1, "video": "beam", "cells": [{"text": "b"}]}));
        let refused = build(&story(json!([asked])), &BTreeMap::new(), 10.0, SHAPES[0], &mut Fonts::bundled());
        assert!(refused.is_err_and(|why| why.contains("cells need fields beside the video")));
    }

    /// The footage has to reach every edge of the video at each moment, or the frame under it shows.
    #[test]
    fn the_video_fills_its_field_while_it_moves() {
        let beats = json!([{"title": "Teď"}, {"at": "two", "video": "beam", "title": "Světlo"},
            {"at": "then", "clear": true, "title": "A dál", "cells": [{"text": "a", "draw": "clock"}, {"text": "b", "draw": "cup"}]}]);
        for canvas in SHAPES {
            let built = made(story(beats.clone()), canvas);
            for frame in 0..300 {
                let t = frame as f64 / 30.0;
                let [x, y, scale] =
                    built.push(t, [0.0, 0.0, canvas[0], canvas[1]], [0.0, 0.0, canvas[0], canvas[1]], None);
                let own = [x, y, x + canvas[0] * scale, y + canvas[1] * scale];
                let shares = built.shares(t);
                let ([top_left, top_right, foot_right, foot_left], room) = (built.video(&shares), built.room(&shares));
                let left = top_left[0].min(foot_left[0]).max(0.0);
                let right = top_right[0].max(foot_right[0]).min(canvas[0]);
                assert!(own[0] <= left + 1.0 && own[2] >= right - 1.0, "{canvas:?} {t}: {own:?} {left} {right}");
                assert!(own[1] <= room.max(0.0) + 1.0 && own[3] >= canvas[1] - 1.0, "{canvas:?} {t}: {own:?} {room}");
            }
        }
    }

    #[test]
    fn a_wrong_scene_says_what_is_wrong_where() {
        let cues = BTreeMap::from([("two".to_owned(), 3.0)]);
        let refused = |beats: Value| {
            build(&story(beats), &cues, 10.0, SHAPES[0], &mut Fonts::bundled()).err().expect("it is refused")
        };
        for (beats, why) in [
            (json!([]), "takes 1 to"),
            (json!([{"titel": "x"}]), "fields.beats[0]: unknown field `titel`"),
            (json!([{"title": "x"}, {"title": "y"}]), "fields.beats[1]: needs at"),
            (json!([{"at": "two"}, {"at": 1, "title": "y"}]), "before the beat above it"),
            (json!([{"things": [{"draw": "unicorn"}]}]), "no drawing \"unicorn\""),
            (json!([{"things": [{"draw": [{"rect": [1, 2]}]}]}]), "fields.beats[0].things[0].draw[0]: rect is"),
            (json!([{"video": "beam", "cells": [{"text": "x"}]}]), "cells need fields beside the video"),
        ] {
            let error = refused(beats);
            assert!(error.contains(why), "{error}");
        }
    }

    #[test]
    fn the_users_words_and_numbers_go_into_their_beat() {
        let mut fields = story(json!([{"title": "Old"}, {"at": "two", "cells": [{"value": 5, "text": "a"}]}]));
        let values = BTreeMap::from([
            ("title 1".to_owned(), GraphicValue::Text("New".into())),
            ("number 2.1".to_owned(), GraphicValue::Number(7.0)),
        ]);
        assert!(values.iter().all(|(name, value)| takes(&fields, name, value)));
        assert!(!takes(&fields, "title 2", &values["title 1"]) && !takes(&fields, "title 1", &values["number 2.1"]));
        apply_values(&mut fields, &values).unwrap();
        assert_eq!(
            (&fields["beats"][0]["title"], &fields["beats"][1]["cells"][0]["value"]),
            (&json!("New"), &json!(7.0))
        );
    }
}
