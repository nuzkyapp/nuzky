//! Where a designed graphic stands: a page beside who speaks, or above them on a vertical video, and a set around them.
//! Each is laid out twice, for a wide picture and for a vertical one, with the same ids, so what the user changes
//! reaches both.

use serde_json::{Map, Value, json};

use super::look::Palette;
use super::nodes::{group, with};
use super::{Kind, Side, Spec, Times};

/// How long a page takes to come in, and how far behind its edge it does.
const COME_S: f64 = 0.55;
const EDGE_S: f64 = 0.03;
/// The edge of a page that stays in view beside it, in u.
const EDGE: f32 = 14.0;
/// How far the video moves for a set: to the side of a wide picture, and down on a vertical one, for room over the head.
const SET_ASIDE: f32 = 400.0;
const SET_DOWN: f32 = 380.0;

/// The room a page has, in u: its size, what to keep free at its top, right, bottom and left, and whether it is wider
/// than high.
#[derive(Clone, Copy)]
pub struct Room {
    pub w: f32,
    pub h: f32,
    pub pad: [f32; 4],
    pub wide: bool,
}

impl Room {
    pub fn inner(&self) -> (f32, f32) {
        (self.w - self.pad[1] - self.pad[3], self.h - self.pad[0] - self.pad[2])
    }
}

/// What a graphic is drawn from.
pub struct Drawn<'a> {
    pub spec: &'a Spec,
    pub colors: &'a Palette,
    pub times: &'a Times,
}

impl Drawn<'_> {
    fn left(&self) -> bool {
        self.spec.side.unwrap_or_default() == Side::Left
    }

    /// The time `after` seconds from when the graphic starts to come in.
    pub fn soon(&self, after: f64) -> String {
        format!("{:.2}", self.times.wait + after)
    }

    /// A page on a canvas of `cw` by `ch` u: its artboard, its root and how it moves the video.
    fn page(&self, (cw, ch): (f32, f32)) -> Result<(Value, Value, Value), String> {
        let tall = cw < ch * 1.4;
        let (room, anchor, from) = if tall {
            let h = if ch > cw * 1.7 { 640.0 } else { 520.0 };
            (Room { w: cw, h, pad: [64.0, 56.0, 44.0, 56.0], wide: true }, "top", -1.0)
        } else {
            let (near, away) = (96.0, 64.0);
            let pad = if self.left() { [84.0, away, 84.0, near] } else { [84.0, near, 84.0, away] };
            let (anchor, from) = if self.left() { ("left", -1.0) } else { ("right", 1.0) };
            (Room { w: 760.0, h: ch, pad, wide: false }, anchor, from)
        };
        let Room { w, h, .. } = room;
        let axis = if tall { "y" } else { "x" };
        let wait = self.times.wait;
        // No further than its own size, so the video it moves never leaves a gap before it.
        let off = from * if tall { h } else { w };
        let travel = |rest: f32, there: f32, after: f64| {
            json!([{"at": wait + after, "value": rest}, {"at": wait + after + COME_S, "value": there, "ease": "outQuint"},
                {"at": "end-0.5", "value": there, "ease": "hold"}, {"at": "end", "value": rest, "ease": "in"}])
        };
        let mut lead = json!({"type": "box", "w": w, "h": h, "fill": self.colors.edge});
        lead[axis] = travel(off, 0.0, 0.0);
        let (fw, fh) = if tall { (w, h - EDGE) } else { (w - EDGE, h) };
        let mut field =
            with(group(fw, fh, self.ledger(room)?), json!({"fill": self.colors.ground, "clip": true, "place": anchor}));
        field[axis] = travel(off, 0.0, EDGE_S);
        let artboard = json!({"anchor": anchor, "area": "canvas", "w": w, "h": h});
        let mut push = json!({});
        push[axis] = travel(0.0, -from * if tall { h * 0.84 } else { w * 0.5 }, 0.0);
        Ok((artboard, with(group(w, h, vec![lead, field]), json!({"exit": "none"})), push))
    }
}

/// What every scene of a kit says about itself; `ids` are the nodes the user can change.
fn named(spec: &Spec, colors: &Palette, ids: impl Fn(&str) -> bool) -> Map<String, Value> {
    let texts = ["title", "title2", "title3", "title4", "value", "unit", "note"].map(str::to_owned).into_iter();
    let texts = texts.chain((1..=spec.items.len()).flat_map(|i| [format!("item{i}"), format!("value{i}")]));
    let inputs: Map<String, Value> = texts.filter(|id| ids(id)).map(|id| (id.clone(), json!(id))).collect();
    let name = spec.title.as_deref().or(spec.items.first().map(|i| i.text.as_str())).unwrap_or("Graphic");
    let name: String = name.replace('*', "").chars().take(48).collect();
    let theme = json!({"accent": colors.accent, "ink": colors.ink, "text": colors.ink, "separator": " "});
    let fields = json!({"name": name, "api": 2, "inputs": inputs, "theme": theme});
    let Value::Object(fields) = fields else { unreachable!("an object was written") };
    fields
}

/// A page, laid out for `canvas`, a wide or square one, and for a vertical one.
pub fn page(spec: &Spec, colors: &Palette, times: &Times, canvas: (f32, f32)) -> Result<Value, String> {
    let drawn = Drawn { spec, colors, times };
    let (artboard, root, push) = drawn.page(canvas)?;
    let (tall_board, tall_root, tall_push) = drawn.page((864.0, 1536.0))?;
    let mut scene = named(spec, colors, |id| holds(&root, id));
    scene.insert("artboard".into(), artboard);
    scene.insert("root".into(), root);
    scene.insert("push".into(), push);
    scene.insert("portrait".into(), json!({"artboard": tall_board, "root": tall_root, "push": tall_push}));
    Ok(Value::Object(scene))
}

/// A set in three dimensions, for a wide picture and for a vertical one.
pub fn set(spec: &Spec, colors: &Palette, times: &Times) -> Result<Value, String> {
    let drawn = Drawn { spec, colors, times };
    let (wide, tall) = (drawn.studio(false)?, drawn.studio(true)?);
    let wait = times.wait;
    // The video itself moves, so a head cut off by a zoom is whole again under the words. It is back in its place
    // before the set around who speaks is gone.
    let moves = |to: f32| {
        json!([{"at": wait, "value": 0}, {"at": wait + 0.8, "value": to, "ease": "inOut"},
            {"at": "end-0.8", "value": to, "ease": "hold"}, {"at": "end-0.25", "value": 0, "ease": "inOut"}])
    };
    let mut scene = named(spec, colors, |id| holds(&json!({"children": wide["objects"]}), id));
    scene.insert("artboard".into(), json!({"anchor": "center", "area": "canvas"}));
    scene.insert("three".into(), wide);
    scene.insert("push".into(), json!({"x": moves(if drawn.left() { SET_ASIDE } else { -SET_ASIDE })}));
    scene.insert("portrait".into(), json!({"three": tall, "push": {"y": moves(SET_DOWN)}}));
    Ok(Value::Object(scene))
}

fn holds(node: &Value, id: &str) -> bool {
    node.get("id").and_then(Value::as_str) == Some(id)
        || node.get("children").and_then(Value::as_array).is_some_and(|c| c.iter().any(|n| holds(n, id)))
}

/// Whether `spec` has what its kind shows.
pub fn check(spec: &Spec) -> Result<(), String> {
    let missing = match spec.kind {
        Kind::Number if spec.value.is_none() => "a number needs \"value\"",
        Kind::Compare if spec.items.len() < 2 || spec.items.iter().any(|i| i.value.is_none_or(|v| v < 0.0)) => {
            "a comparison needs two items or more, each with a \"value\" of 0 or more"
        }
        Kind::List if spec.items.is_empty() || spec.items.iter().any(|i| i.text.trim().is_empty()) => {
            "a list needs \"items\", each with \"text\""
        }
        Kind::Quote if spec.title.as_deref().is_none_or(|t| t.trim().is_empty()) => {
            "a quote needs its words in \"title\""
        }
        _ => return Ok(()),
    };
    Err(missing.into())
}
