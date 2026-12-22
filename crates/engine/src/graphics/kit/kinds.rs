//! What each kind of graphic is put together from, on whichever ground its look stands on. Each is laid out twice, for a
//! wide picture and for a vertical one, with the same ids, so what the user changes reaches both.

use serde_json::{Value, json};

use super::look::{Ground, Palette, Style};
use super::nodes::{Pen, group, later, pass, row, stack, sway, with};
use super::{Kind, Layout, Side, Size, Spec, Times};

/// How long the ground takes to come in, and how far behind its edge it does.
const COME_S: f64 = 0.8;
const EDGE_S: f64 = 0.06;
/// The edge of a field that stays in view beside it, in u.
pub const EDGE: f32 = 14.0;
/// How far down who speaks stands on a vertical set, so there is room over their head, and how high the counter in
/// front of them is.
const SET_DOWN: f32 = 380.0;
const COUNTER: f32 = 170.0;
/// When the first words come in, once the ground has mostly arrived.
const TITLE_S: f64 = 0.4;

/// The room a graphic has, in u: its size, what to keep free at its top, right, bottom and left, and whether it is
/// wider than high.
#[derive(Clone, Copy)]
pub struct Room {
    pub w: f32,
    pub h: f32,
    pub pad: [f32; 4],
    pub wide: bool,
    /// Whether a strip of the ground's edge shows beside it.
    pub edged: bool,
}

impl Room {
    pub fn inner(&self) -> (f32, f32) {
        (self.w - self.pad[1] - self.pad[3], self.h - self.pad[0] - self.pad[2])
    }
}

/// Where a graphic stands on a canvas.
struct Place {
    room: Room,
    anchor: &'static str,
    /// The way it comes from: -1 from the left or the top, 1 from the right.
    from: f32,
    down: bool,
    /// How far the video moves aside, in u.
    push: f32,
    /// The canvas a set covers; the room is then a part of it.
    set: Option<(f32, f32)>,
}

fn place(spec: &Spec, style: &Style, vertical: bool, canvas: (f32, f32)) -> Place {
    let left = spec.side.unwrap_or_default() == Side::Left;
    // Lettering in the shot has nothing behind it, so it stays beside who speaks.
    // On a vertical picture a list or a figure over all of it would leave half a page empty and nobody to look at.
    let whole = !vertical || matches!(spec.kind, Kind::Title | Kind::Quote | Kind::Proof);
    let full = spec.size == Some(Size::Full) && style.ground != Ground::Shot && whole;
    let (cw, ch) = if vertical { (864.0, 1536.0) } else { canvas };
    let tall = cw < ch * 1.4;
    if spec.size == Some(Size::Set) {
        // Who speaks stands in the middle of a scene around them, else beside what the graphic says.
        let around = spec.kind == Kind::Scene && spec.layout.unwrap_or(Layout::Around) == Layout::Around;
        let set = Some((cw, ch));
        if around {
            let room = Room { w: cw, h: ch, pad: [0.0; 4], wide: !tall, edged: false };
            return Place {
                room,
                anchor: "center",
                from: -1.0,
                down: tall,
                push: if vertical { SET_DOWN } else { 0.0 },
                set,
            };
        }
        if tall {
            let (h, top, push) = if vertical { (640.0, 190.0, SET_DOWN) } else { (460.0, 54.0, 240.0) };
            let room = Room { w: cw, h, pad: [top, 56.0, 40.0, 56.0], wide: true, edged: false };
            return Place { room, anchor: "top", from: -1.0, down: true, push, set };
        }
        let pad = if left { [84.0, 30.0, 84.0, 96.0] } else { [84.0, 96.0, 84.0, 30.0] };
        let room = Room { w: 900.0, h: ch, pad, wide: false, edged: false };
        let (anchor, from) = if left { ("left", -1.0) } else { ("right", 1.0) };
        return Place { room, anchor, from, down: false, push: 400.0, set };
    }
    if full {
        // Captions keep their band at the bottom.
        let pad = match (vertical, tall) {
            (true, _) => [210.0, 96.0, 640.0, 56.0],
            (_, true) => [84.0, 72.0, 210.0, 72.0],
            _ => [84.0, 110.0, 210.0, 110.0],
        };
        return Place {
            room: Room { w: cw, h: ch, pad, wide: !tall, edged: false },
            anchor: "center",
            from: -1.0,
            down: tall,
            push: 0.0,
            set: None,
        };
    }
    if tall && style.ground == Ground::Shot && spec.kind != Kind::Proof {
        // Over the head, in the room the video leaves as it moves down: never on a chin, a neck or a hand.
        let (top, end, push) = if vertical { (130.0, 560.0, 400.0) } else { (44.0, 420.0, 330.0) };
        let room = Room { w: cw, h: ch, pad: [top, 48.0, ch - end, 48.0], wide: true, edged: false };
        return Place { room, anchor: "center", from: -1.0, down: true, push, set: None };
    }
    if tall {
        let (w, h) = (
            cw,
            if vertical {
                640.0
            } else if style.ground == Ground::Sheet {
                600.0
            } else {
                520.0
            },
        );
        let pad = [if vertical { 72.0 } else { 56.0 }, 56.0, 44.0, 56.0];
        let push = if style.ground == Ground::Shot { 0.0 } else { h * 0.84 };
        return Place {
            room: Room { w, h, pad, wide: true, edged: true },
            anchor: "top",
            from: -1.0,
            down: true,
            push,
            set: None,
        };
    }
    // A page has to be read, so it gets more of the picture.
    let w = if spec.kind == Kind::Proof { 1060.0 } else { 760.0 };
    let (near, away) = (96.0, 64.0);
    let pad = if left { [84.0, away, 84.0, near] } else { [84.0, near, 84.0, away] };
    let room = Room { w, h: ch, pad, wide: false, edged: true };
    let push = if style.ground == Ground::Shot { 120.0 } else { w * 0.5 };
    let (anchor, from) = if left { ("left", -1.0) } else { ("right", 1.0) };
    Place { room, anchor, from, down: false, push, set: None }
}

/// Keyframes that bring the ground in from past the edge of the picture and take it back.
fn travel(off: f32, wait: f64) -> Value {
    json!([{"at": wait, "value": off}, {"at": wait + COME_S, "value": 0, "ease": "swift"},
        {"at": "end-0.6", "value": 0, "ease": "hold"}, {"at": "end", "value": off, "ease": "swift"}])
}

fn stand(place: &Place, style: &Style, colors: &Palette, wait: f64, content: Vec<Value>) -> (Value, Value, Value) {
    let Room { w, h, .. } = place.room;
    let (w, h, content) = match place.set {
        Some((cw, ch)) => (cw, ch, vec![with(group(w, h, content), json!({"place": place.anchor}))]),
        None => (w, h, content),
    };
    let axis = if place.down { "y" } else { "x" };
    let far = if place.down { h } else { w } + 60.0;
    let go = |after: f64| travel(place.from * far, wait + after);
    let root = match style.ground {
        Ground::Field | Ground::Sheet => {
            let edge = if place.push == 0.0 || place.set.is_some() { 0.0 } else { EDGE };
            let (fw, fh) = if place.down { (w, h - edge) } else { (w - edge, h) };
            let side = if place.down { "top" } else { place.anchor };
            let mut lead = json!({"type": "box", "w": "fill", "h": "fill", "fill": colors.edge});
            lead[axis] = go(0.0);
            let content =
                if style.ground == Ground::Sheet { vec![sheet(w, h, colors, wait, content)] } else { content };
            let mut field = with(group(fw, fh, content), json!({"fill": colors.field, "clip": true, "place": side}));
            if style.grain {
                field["print"] = json!("grain");
            }
            field[axis] = go(EDGE_S);
            group(w, h, vec![lead, field])
        }
        Ground::Shot => group(w, h, content),
    };
    let anchor = if place.set.is_some() { "center" } else { place.anchor };
    let artboard = json!({"anchor": anchor, "area": "canvas", "w": w, "h": h});
    let mut push = json!({});
    if place.push > 0.0 {
        push[axis] = travel_push(-place.from * place.push, 0.0, wait);
        push["fill"] = json!(style.ground == Ground::Shot);
        if style.ground == Ground::Shot && !place.down {
            // Nothing covers the edge the video leaves, so it grows by as much as it moves.
            push["scale"] = travel_push(1.0 + 2.0 * place.push / 1920.0, 1.0, wait);
        }
    }
    (artboard, with(root, json!({"exit": if style.ground == Ground::Shot { "fade" } else { "none" }})), push)
}

/// The sheet of paper what it says is printed on, laid on its field a little askew.
fn sheet(w: f32, h: f32, colors: &Palette, wait: f64, content: Vec<Value>) -> Value {
    with(
        group(w, h, content),
        json!({"fill": colors.ground, "clip": true, "print": "grain", "radius": 3, "place": "center", "rotation": -1.2,
            "scale": 0.93, "shadow": {"blur": 60, "y": 18, "color": "#00000059"},
            "y": [{"at": wait + 0.2, "value": h * 0.9}, {"at": wait + 1.0, "value": 0, "ease": "outQuint"}]}),
    )
}

/// Keyframes that take the video from `rest` to `to` as the ground comes in, and back as it leaves.
fn travel_push(to: f32, rest: f32, wait: f64) -> Value {
    json!([{"at": wait, "value": rest}, {"at": wait + COME_S, "value": to, "ease": "swift"},
        {"at": "end-0.6", "value": to, "ease": "hold"}, {"at": "end", "value": rest, "ease": "swift"}])
}

/// As `travel_push`, back in its place before the set around who speaks is gone.
fn settle(to: f32, wait: f64) -> Value {
    json!([{"at": wait, "value": 0}, {"at": wait + COME_S, "value": to, "ease": "swift"},
        {"at": "end-0.8", "value": to, "ease": "hold"}, {"at": "end-0.25", "value": 0, "ease": "swift"}])
}

/// What stands in front of who speaks on a vertical set: a counter, which also covers where their picture ends.
fn counter(colors: &Palette, wait: f64) -> Value {
    let rise = |off: f32, after: f64| {
        json!([{"at": wait + after - 0.12, "value": off}, {"at": wait + after + 0.3, "value": 0, "ease": "outQuint"},
        {"at": "end-0.6", "value": 0, "ease": "hold"}, {"at": "end", "value": off, "ease": "swift"}])
    };
    let slab = |h: f32, fill: &str, after: f64| {
        json!({"type": "box", "w": "fill", "h": h, "fill": fill, "print": "grain",
        "place": "bottom", "y": rise(h + 40.0, after)})
    };
    with(
        group(864.0, 1536.0, vec![slab(COUNTER, &colors.accent, 0.12), slab(COUNTER - 26.0, &colors.edge, 0.18)]),
        json!({"exit": "none"}),
    )
}

/// The whole scene of `spec`, laid out for `canvas`, a wide or square one, and for a vertical one; `shot` is how wide its picture of the project is for its height.
pub fn scene(
    spec: &Spec,
    style: &Style,
    colors: &Palette,
    times: &Times,
    (canvas, shot): ((f32, f32), Option<f32>),
) -> Result<Value, String> {
    let kind = Drawn { spec, shot, style, pen: Pen { style, colors }, colors, times };
    let mut built = Vec::new();
    for vertical in [false, true] {
        let place = place(spec, style, vertical, canvas);
        built.push(stand(&place, style, colors, times.wait, kind.content(place.room)?));
    }
    let (portrait_board, portrait_root, portrait_push) = built.pop().expect("two were built");
    let (artboard, root, push) = built.pop().expect("two were built");
    let named = [
        ("title", "title"),
        ("title2", "title2"),
        ("title3", "title3"),
        ("title4", "title4"),
        ("value", "value"),
        ("unit", "unit"),
        ("note", "note"),
    ]
    .into_iter()
    .map(|(name, id)| (name.to_owned(), id.to_owned()))
    .chain((1..=spec.items.len()).flat_map(|i| [format!("item{i}"), format!("value{i}")].map(|n| (n.clone(), n))));
    let has = |id: &str| holds(&root, id);
    let inputs: serde_json::Map<String, Value> =
        named.filter(|(_, id)| has(id)).map(|(name, id)| (name, json!(id))).collect();
    let name = spec.title.as_deref().or(spec.items.first().map(|i| i.text.as_str())).unwrap_or("Graphic");
    let name: String = name.replace('*', "").chars().take(48).collect();
    let mut scene = json!({"name": name, "api": 2, "inputs": inputs, "artboard": artboard, "root": root,
        "theme": {"accent": colors.accent, "ink": colors.ink, "text": colors.ink, "separator": " "},
        "portrait": {"artboard": portrait_board, "root": portrait_root}});
    if spec.size == Some(Size::Set) {
        scene["behind"] = json!(true);
        if style.ground != Ground::Shot {
            scene["front"] = json!({"type": "box", "w": 1, "h": 1, "fill": "transparent"});
            scene["portrait"]["front"] = counter(colors, times.wait);
        }
    }
    let moves = |push: &Value| push.as_object().is_some_and(|p| !p.is_empty());
    if moves(&push) || moves(&portrait_push) {
        scene["push"] = push;
        scene["portrait"]["push"] = portrait_push;
    }
    Ok(scene)
}

/// The scene of a set in three dimensions, for a wide picture and for a vertical one.
pub fn set(spec: &Spec, style: &Style, colors: &Palette, times: &Times) -> Result<Value, String> {
    let kind = Drawn { spec, shot: None, style, pen: Pen { style, colors }, colors, times };
    let (wide, tall) = (kind.studio(false)?, kind.studio(true)?);
    let name = spec.title.as_deref().or(spec.items.first().map(|i| i.text.as_str())).unwrap_or("Graphic");
    let name: String = name.replace('*', "").chars().take(48).collect();
    let left = spec.side.unwrap_or_default() == Side::Left;
    let texts = ["title", "title2", "title3", "value", "unit", "note"].map(str::to_owned).into_iter();
    let texts = texts.chain((1..=spec.items.len()).flat_map(|i| [format!("item{i}"), format!("value{i}")]));
    let inputs: serde_json::Map<String, Value> =
        texts.filter(|id| holds(&json!({"children": wide["objects"]}), id)).map(|id| (id.clone(), json!(id))).collect();
    let nothing = json!({"type": "box", "w": 1, "h": 1, "fill": "transparent"});
    Ok(json!({"name": name, "api": 2, "inputs": inputs,
        "theme": {"accent": colors.accent, "ink": colors.ink, "text": colors.ink, "separator": " "},
        "artboard": {"anchor": "center", "area": "canvas"}, "three": wide, "front": nothing,
        "push": {"x": travel_push(if left { 400.0 } else { -400.0 }, 0.0, times.wait)},
        "portrait": {"artboard": {"anchor": "center", "area": "canvas"}, "three": tall, "front": counter(colors, times.wait),
            // The video itself moves down, so a head cut off by a zoom is whole again under the words.
            "push": {"y": settle(SET_DOWN, times.wait + 0.3)}}}))
}

fn holds(node: &Value, id: &str) -> bool {
    node.get("id").and_then(Value::as_str) == Some(id)
        || node.get("children").and_then(Value::as_array).is_some_and(|c| c.iter().any(|n| holds(n, id)))
}

pub struct Drawn<'a> {
    pub spec: &'a Spec,
    shot: Option<f32>,
    pub style: &'a Style,
    pub pen: Pen<'a>,
    pub colors: &'a Palette,
    pub times: &'a Times,
}

impl Drawn<'_> {
    fn content(&self, room: Room) -> Result<Vec<Value>, String> {
        if self.style.world
            && let Some(own) = self.poster(room)
        {
            return own;
        }
        let own = match self.style.ground {
            Ground::Sheet => self.collage(room),
            Ground::Shot => self.stickers(room),
            Ground::Field if !self.style.world => self.ledger(room),
            _ => None,
        };
        if let Some(own) = own {
            return own;
        }
        match self.spec.kind {
            Kind::Number => self.number(room),
            Kind::Compare => self.compare(room),
            Kind::Share => self.share(room),
            Kind::List => self.list(room),
            Kind::Scene => self.scene(room),
            Kind::Quote => self.quote(room),
            Kind::Title => self.title(room),
            Kind::Proof => self.proof(room),
        }
    }

    /// `node` over the whole room but its paddings, its children spread over the height.
    fn filled(&self, room: Room, justify: &str, gap: f32, children: Vec<Value>) -> Value {
        with(
            stack(gap, children),
            json!({"w": room.w - if self.style.ground == Ground::Field { EDGE } else { 0.0 }, "h": room.h, "padding": room.pad, "justify": justify}),
        )
    }

    /// The time `after` seconds from when the ground starts to come in.
    pub fn soon(&self, after: f64) -> String {
        format!("{:.2}", self.times.wait + after)
    }

    fn heading(&self, size: f32, lines: usize) -> Option<Value> {
        let title = self.spec.title.as_deref()?;
        Some(self.pen.words("title", title, self.style.text, size, lines, &self.soon(TITLE_S)))
    }

    /// A picture that rises in at `at`, leaves when `next` comes and sways while it shows.
    fn shown(&self, name: &str, size: f32, fill: &str, at: &str, next: Option<&str>, i: usize) -> Value {
        let mut node = self.pen.picture(name, size, fill);
        node["y"] = pass(size * 1.7 + 200.0, at, next);
        if self.style.alive {
            node["rotation"] = sway(2.0, i);
        }
        node
    }

    fn number(&self, room: Room) -> Result<Vec<Value>, String> {
        let value = self.spec.value.ok_or("a number needs \"value\"")?;
        let (iw, ih) = room.inner();
        let decimals = self.spec.decimals.unwrap_or(0);
        let digits = format!("{:.*}", decimals as usize, value.abs()).len() as f32;
        let digit = self.style.display.digit;
        let size = (iw / (digits * digit + 0.3)).min(ih * 0.46).clamp(96.0, 330.0);
        let at = &self.times.at;
        let mut under = Vec::new();
        if let Some(unit) = &self.spec.unit {
            under.push(self.pen.words("unit", unit, self.style.display, (size * 0.3).clamp(48.0, 96.0), 1, at));
        }
        if let Some(note) = &self.spec.note {
            under.push(self.pen.words("note", note, self.style.text, 44.0, 2, &later(at, 0.25)));
        }
        let figure = stack(28.0, vec![self.pen.number("value", value, decimals, size, at), row(18.0, under)]);
        let mut out = Vec::new();
        if let Some(icon) = &self.spec.icon {
            let size = if room.wide { ih * 0.72 } else { iw * 0.86 };
            let picture = self.shown(icon, size, &self.colors.accent, &self.soon(0.3), None, 0);
            out.push(with(picture, json!({"place": "topRight", "x": size * 0.1 - room.pad[1] * 0.3})));
            let last = out.len() - 1;
            out[last]["y"] = pass_to(size * 2.0, if room.wide { 30.0 } else { room.pad[0] + 130.0 }, self.times.wait);
        }
        let justify = if room.wide && self.spec.size != Some(Size::Full) { "end" } else { "between" };
        out.push(self.filled(room, justify, 30.0, self.heading(54.0, 3).into_iter().chain([figure]).collect()));
        Ok(out)
    }

    /// Pictures on a set around who speaks: at their sides and over their head, turned to them.
    fn around_speaker(&self, room: Room) -> Vec<Value> {
        const WIDE: [(f32, f32); 6] =
            [(0.16, 0.34), (0.84, 0.34), (0.14, 0.72), (0.86, 0.72), (0.31, 0.15), (0.69, 0.15)];
        const TALL: [(f32, f32); 6] =
            [(0.15, 0.4), (0.85, 0.4), (0.27, 0.27), (0.73, 0.27), (0.13, 0.54), (0.87, 0.54)];
        let (spots, size) = if room.wide { (WIDE, 250.0) } else { (TALL, 200.0) };
        let mut out: Vec<Value> = self
            .spec
            .items
            .iter()
            .zip(spots)
            .enumerate()
            .map(|(i, (item, (x, y)))| {
                let at = &self.times.items[i];
                let mut picture = self.pen.picture(item.icon.as_deref().unwrap_or("eye"), size, &self.colors.accent);
                if self.style.alive {
                    picture["rotation"] = sway(3.0, i);
                }
                let mut whole = vec![picture];
                if !item.text.is_empty() {
                    let words = self.pen.words(&format!("item{}", i + 1), &item.text, self.style.display, 58.0, 2, &later(at, 0.2));
                    whole.push(with(words, json!({"textAlign": "center"})));
                }
                with(
                    stack(8.0, whole),
                    json!({"align": "center", "w": size * 1.3, "x": room.w * x - size * 0.65, "y": room.h * y - size / 2.0,
                        "enter": {"preset": "pop", "at": at, "dur": 0.6}}),
                )
            })
            .collect();
        let pad = if room.wide { [70.0, 420.0, 0.0, 420.0] } else { [212.0, 60.0, 0.0, 60.0] };
        if let Some(title) = self.spec.title.as_deref() {
            let size = if room.wide { 104.0 } else { 92.0 };
            let words = with(
                self.pen.words("title", title, self.style.display, size, 2, &self.soon(TITLE_S)),
                json!({"textAlign": "center"}),
            );
            out.push(with(stack(0.0, vec![words]), json!({"w": room.w, "padding": pad, "align": "center"})));
        }
        out
    }

    fn compare(&self, room: Room) -> Result<Vec<Value>, String> {
        let items = &self.spec.items;
        if items.len() < 2 || items.iter().any(|i| i.value.is_none_or(|v| v < 0.0)) {
            return Err("a comparison needs two items or more, each with a \"value\" of 0 or more".into());
        }
        let ids: Vec<String> = (1..=items.len()).map(|i| format!("value{i}")).collect();
        let decimals = self.spec.decimals.unwrap_or(0);
        let best =
            items.iter().enumerate().max_by(|a, b| a.1.value.partial_cmp(&b.1.value).expect("finite")).map(|(i, _)| i);
        let tone = |i: usize| if Some(i) == best { &self.colors.accent } else { &self.colors.ink };
        let unit = self.spec.unit.as_deref().unwrap_or("");
        let (iw, ih) = room.inner();
        let n = items.len() as f32;
        let numbers = |i: usize, size: f32| {
            let node = self.pen.number(&ids[i], items[i].value.unwrap_or(0.0), decimals, size, &self.times.items[i]);
            let suffix = if unit.is_empty() { String::new() } else { format!(" {unit}") };
            with(node, json!({"suffix": suffix, "block": null}))
        };
        let decimal = |v: f64| format!("{v:.*}", decimals as usize).len();
        let longest = items.iter().map(|i| decimal(i.value.unwrap_or(0.0))).max().unwrap_or(1)
            + if unit.is_empty() { 0 } else { unit.chars().count() + 1 };
        let fits = |room: f32| (room / (longest as f32 * self.style.display.digit + 0.3)).clamp(40.0, 104.0);
        let label = |i: usize, size: f32, lines: usize| {
            self.pen.words(
                &format!("item{}", i + 1),
                &items[i].text,
                self.style.text,
                size,
                lines,
                &self.times.items[i],
            )
        };
        if !room.wide && items.len() <= 3 {
            // Columns that stand on the bottom edge of the picture, each as high as its value.
            let ground = room.w - if self.style.ground == Ground::Field { EDGE } else { 0.0 };
            let wide = (ground - 12.0 * (n - 1.0)) / n;
            let columns = (0..items.len())
                .map(|i| {
                    let at = &self.times.items[i];
                    let mut above = Vec::new();
                    if let Some(icon) = &items[i].icon {
                        above.push(with(self.pen.picture(icon, (wide * 0.6).min(230.0), tone(i)), json!({"enter": {"preset": "pop", "at": at}})));
                    }
                    above.push(label(i, 46.0, 2));
                    let inset = if i == 0 { room.pad[3] } else { 28.0 };
                    above.push(strip_null(numbers(i, fits(wide - inset - 14.0))));
                    let head = with(stack(16.0, above), json!({"padding": [0, 8, 0, inset], "w": wide}));
                    let bar = json!({"type": "box", "w": wide, "h": {"value": ids[i], "of": ids, "max": ih * 0.46}, "fill": tone(i),
                        "print": self.style.dots.then_some("dots"), "enter": {"preset": "grow", "at": later(at, -0.1), "dur": 0.9, "ease": "swift"}});
                    stack(22.0, vec![head, strip_null(bar)])
                })
                .collect();
            let mut out = vec![with(row(12.0, columns), json!({"place": "bottomLeft"}))];
            out.extend(self.heading(54.0, 3).map(|h| self.filled(room, "start", 0.0, vec![h])));
            return Ok(out);
        }
        let rows = (0..items.len()).map(|i| {
            let at = &self.times.items[i];
            let size = (ih / n * 0.42).min(fits(iw * 0.55)).clamp(44.0, 92.0);
            let head = with(row(24.0, vec![label(i, (size * 0.5).max(32.0), 1), strip_null(numbers(i, size))]), json!({"w": iw, "justify": "between"}));
            let bar = json!({"type": "box", "w": {"value": ids[i], "of": ids, "max": iw}, "h": (ih / n * 0.2).clamp(18.0, 54.0), "fill": tone(i),
                "print": self.style.dots.then_some("dots"),
                "enter": {"preset": "grow", "from": "left", "at": at, "dur": 0.9, "ease": "swift"}});
            stack(14.0, vec![head, strip_null(bar)])
        });
        Ok(vec![self.filled(room, "between", 24.0, self.heading(50.0, 2).into_iter().chain(rows).collect())])
    }

    /// So many of so many: people when there are few, squares when there are many.
    fn share(&self, room: Room) -> Result<Vec<Value>, String> {
        let value = self.spec.value.ok_or("a share needs \"value\", and \"of\" when it is not a percentage")?;
        let of = self.spec.of.unwrap_or(100.0);
        if !(1.0..=1e12).contains(&of) || !(0.0..=of).contains(&value) {
            return Err("a share's \"value\" is from 0 to \"of\"".into());
        }
        let people = of <= 12.0 && of.fract() == 0.0;
        let (total, marked) =
            if people { (of as usize, value.round() as usize) } else { (10, (value / of * 10.0).round() as usize) };
        let (iw, ih) = room.inner();
        let at = &self.times.at;
        let columns = if room.wide {
            total.min(if total > 6 { total.div_ceil(2) } else { 6 })
        } else {
            match total {
                0..=4 => total.min(2),
                5 | 10 => 5,
                6 | 9 => 3,
                _ => 4,
            }
        };
        let lines = total.div_ceil(columns);
        let side = (iw / columns as f32).min(ih * if room.wide { 0.5 } else { 0.58 } / lines as f32);
        let mood = self.spec.icon.as_deref().unwrap_or("person");
        let figures = (0..total)
            .map(|i| {
                let (x, y) = ((i % columns) as f32 * side, (i / columns) as f32 * side);
                let on = i < marked;
                let figure = |fill: &str| with(self.pen.picture(mood, side * 0.88, fill), json!({"x": x, "y": y}));
                let rest = with(
                    figure(&self.colors.faint),
                    json!({"enter": {"preset": "pop", "at": self.times.wait + 0.45 + i as f64 * 0.05}}),
                );
                if !on {
                    return group(iw, side * lines as f32, vec![rest]);
                }
                let mark = with(
                    figure(&self.colors.accent),
                    json!({"enter": {"preset": "pop", "at": later(at, i as f64 * 0.07)}}),
                );
                group(iw, side * lines as f32, vec![rest, mark])
            })
            .collect();
        let decimals = self.spec.decimals.unwrap_or(0);
        let size = if room.wide { 130.0 } else { 210.0 };
        let unit =
            self.spec.unit.clone().unwrap_or(if self.spec.of.is_none() { "%".into() } else { format!("/ {of}") });
        let figure = row(
            20.0,
            vec![
                self.pen.number("value", value, decimals, size, at),
                self.pen.words("unit", &unit, self.style.display, size * 0.5, 1, at),
            ],
        );
        let mut text: Vec<Value> = vec![figure];
        text.extend(
            self.spec.note.as_deref().map(|n| self.pen.words("note", n, self.style.text, 40.0, 3, &later(at, 0.25))),
        );
        let crowd = group(iw, side * lines as f32, figures);
        Ok(vec![self.filled(
            room,
            "between",
            24.0,
            self.heading(50.0, 3).into_iter().chain([crowd, stack(24.0, text)]).collect(),
        )])
    }

    fn list(&self, room: Room) -> Result<Vec<Value>, String> {
        let items = &self.spec.items;
        if items.is_empty() {
            return Err("a list needs \"items\"".into());
        }
        let (iw, ih) = room.inner();
        let pictured = items.iter().any(|i| i.icon.is_some());
        let next = |i: usize| self.times.items.get(i + 1).map(String::as_str);
        let word = |i: usize, size: f32, lines: usize| {
            let id = format!("item{}", i + 1);
            let text = self.pen.words(&id, &items[i].text, self.style.display, size, lines, &self.times.items[i]);
            if !items[i].no {
                return text;
            }
            let strike = json!({"type": "path", "on": id, "d": "M-3 56 C30 44 60 58 103 46", "stroke": self.colors.accent, "strokeWidth": size * 0.16,
                "enter": {"preset": "draw", "at": later(&self.times.items[i], 0.95), "dur": 0.35}});
            json!({"type": "group", "children": [text, strike]})
        };
        if room.wide
            && pictured
            && self.times.pace < 1.0 + items.iter().map(|i| i.text.chars().count()).max().unwrap_or(0) as f64 / 17.0
        {
            // Said too quickly to read one at a time, so each stays beside the next.
            let n = items.len() as f32;
            let each = (iw - 24.0 * (n - 1.0)) / n;
            let side = each.min(ih * 0.5);
            let columns = (0..items.len())
                .map(|i| {
                    let icon = items[i].icon.as_deref().unwrap_or("circle");
                    let picture = with(
                        self.pen.picture(icon, side, &self.colors.accent),
                        json!({"enter": {"preset": "pop", "at": self.times.items[i], "dur": 0.6}}),
                    );
                    let size = (each / 4.0).clamp(46.0, 80.0);
                    let words = with(word(i, size, 2), json!({"textAlign": "center"}));
                    with(stack(14.0, vec![picture, words]), json!({"w": each, "align": "center"}))
                })
                .collect();
            let stage = with(row(24.0, columns), json!({"align": "start"}));
            return Ok(vec![self.filled(
                room,
                "between",
                12.0,
                self.heading(46.0, 2).into_iter().chain([stage]).collect(),
            )]);
        }
        if room.wide && pictured {
            // One at a time: its picture and its words, large.
            let side = ih * 0.56;
            let stage = (0..items.len()).filter_map(|i| {
                let icon = items[i].icon.as_deref()?;
                Some(with(
                    self.shown(icon, side, &self.colors.accent, &self.times.items[i], next(i), i),
                    json!({"place": "center"}),
                ))
            });
            let words = (0..items.len()).map(|i| {
                let mut node = with(word(i, 88.0, 2), json!({"place": "bottom"}));
                if let Some(next) = next(i) {
                    node["exit"] = json!({"preset": "fade", "at": later(next, -0.25), "dur": 0.2});
                }
                node
            });
            let children = self.heading(46.0, 2).into_iter().chain([
                with(group(iw, side, stage.collect()), json!({"clip": false})),
                group(iw, 96.0, words.collect()),
            ]);
            return Ok(vec![with(self.filled(room, "between", 12.0, children.collect()), json!({"align": "center"}))]);
        }
        let n = items.len() as f32;
        let size =
            if pictured { (ih * 0.42 / n / 1.2).clamp(52.0, 104.0) } else { (ih * 0.72 / n / 1.6).clamp(48.0, 116.0) };
        let words: Vec<Value> = (0..items.len())
            .map(|i| {
                let text = word(i, size, if pictured { 1 } else { 2 });
                if pictured {
                    text
                } else {
                    with(
                        stack(size * 0.24, vec![self.pen.rule(&later(&self.times.items[i], -0.15)), text]),
                        json!({"w": iw}),
                    )
                }
            })
            .collect();
        let mut children: Vec<Value> = self.heading(54.0, 3).into_iter().collect();
        if pictured {
            let side = (ih * 0.42).min(iw * 0.8);
            let stage = (0..items.len()).filter_map(|i| {
                let icon = items[i].icon.as_deref()?;
                Some(with(
                    self.shown(icon, side, &self.colors.accent, &self.times.items[i], next(i), i),
                    json!({"place": "center"}),
                ))
            });
            // The stage is as wide as the field and hides a picture on its way in or out.
            children.push(group(iw, side, stage.collect()));
        }
        children.push(stack(size * 0.32, words));
        Ok(vec![self.filled(room, "between", 28.0, children)])
    }

    fn title(&self, room: Room) -> Result<Vec<Value>, String> {
        let title = self.spec.title.as_deref().ok_or("a title needs \"title\"")?;
        let (iw, ih) = room.inner();
        let longest = title.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1) as f32;
        let room_w = if room.wide && self.spec.icon.is_some() { iw * 0.62 } else { iw };
        let fit = room_w / (longest.max(6.0) * (self.style.display.digit + 0.03));
        let size = fit.min(ih * 0.34).clamp(72.0, 240.0);
        let mut out = Vec::new();
        if let Some(icon) = &self.spec.icon {
            let side = if room.wide { ih * 0.8 } else { iw * 0.95 };
            let mut picture = with(
                self.shown(icon, side, &self.colors.accent, &self.soon(0.3), None, 0),
                json!({"place": "topRight", "x": side * 0.08 - room.pad[1] * 0.4}),
            );
            picture["y"] = pass_to(side * 2.0, if room.wide { 24.0 } else { room.pad[0] }, self.times.wait);
            out.push(picture);
        }
        let mut words = vec![self.pen.words("title", title, self.style.display, size, 4, &self.times.at)];
        words.extend(
            self.spec
                .note
                .as_deref()
                .map(|n| self.pen.words("note", n, self.style.text, 42.0, 2, &later(&self.times.at, 0.35))),
        );
        let words = with(stack(30.0 + size * 0.22, words), json!({"w": room_w}));
        out.push(self.filled(room, "end", 0.0, vec![words]));
        Ok(out)
    }

    fn quote(&self, room: Room) -> Result<Vec<Value>, String> {
        let title = self.spec.title.as_deref().ok_or("a quote needs its words in \"title\"")?;
        let (iw, ih) = room.inner();
        let chars = title.chars().count() as f32;
        let digit = self.style.display.digit;
        let size = (iw * (ih - 190.0) * 0.72 / chars.max(12.0) / digit).sqrt().clamp(40.0, 130.0);
        let mark = json!({"type": "icon", "name": "quotes", "w": if room.wide { 130 } else { 200 }, "color": self.colors.accent, "fill": self.colors.accent,
            "enter": {"preset": "pop", "at": 0.35}});
        let mut under = Vec::new();
        under.extend(self.spec.icon.as_deref().map(|i| {
            with(self.pen.picture(i, 96.0, &self.colors.accent), json!({"enter": {"preset": "pop", "at": 0.7}}))
        }));
        under.extend(self.spec.note.as_deref().map(|n| self.pen.words("note", n, self.style.text, 38.0, 2, "0.8")));
        let words = self.pen.words("title", title, self.style.display, size, 8, &self.times.at);
        Ok(vec![self.filled(
            room,
            "between",
            24.0,
            vec![mark, words, with(row(20.0, under), json!({"align": "center"}))],
        )])
    }

    /// A picture of the project as a print laid on the ground, moving in on the part that matters.
    fn proof(&self, room: Room) -> Result<Vec<Value>, String> {
        let id = self.spec.asset_id.as_deref().ok_or("proof needs \"assetId\", a picture of the project")?;
        let (iw, ih) = room.inner();
        let taken =
            if self.spec.title.is_some() { 90.0 } else { 0.0 } + if self.spec.note.is_some() { 60.0 } else { 0.0 };
        let iw = self.shot.map_or(iw, |ratio| iw.min((ih - taken) * ratio));
        let crop = self.spec.crop.unwrap_or([0.0; 4]);
        let image = json!({"type": "image", "id": "shot", "assetId": id, "w": iw, "crop": crop});
        let mut children = vec![image];
        if let Some([l, t, r, b]) = self.spec.mark {
            let share =
                |v: f32, from: f32, to: f32| ((v - from) / (1.0 - from - to).max(0.05) * 100.0).clamp(0.0, 100.0);
            let (x0, x1) = (share(l, crop[0], crop[2]), share(r, crop[0], crop[2]));
            let (y0, y1) = (share(t, crop[1], crop[3]), share(b, crop[1], crop[3]));
            let sweep = |x: f32| format!("M{x0} {y0} L{x} {y0} L{x} {y1} L{x0} {y1} Z");
            children.push(json!({"type": "path", "on": "shot", "d": sweep(x1), "fill": "#FFE14D", "blend": "multiply",
                "pivot": "left", "enter": {"preset": "wipe", "at": self.times.at, "dur": 0.6}}));
        }
        let card = json!({"type": "group", "clip": true, "fill": "#FFFFFF", "w": iw, "radius": 4, "rotation": -1.4,
            "shadow": {"blur": 44, "y": 18, "x": 10, "color": "#00000066"}, "y": pass(room.h, "0.25", None), "children": children,
            // It comes nearer as a whole, so no word of it is cut at an edge.
            "scale": [{"at": 0.3, "value": 0.96}, {"at": "end", "value": 1.0, "ease": "inOut"}]});
        let mut out: Vec<Value> = self.heading(54.0, 2).into_iter().collect();
        out.push(card);
        out.extend(self.spec.note.as_deref().map(|n| self.pen.words("note", n, self.style.text, 34.0, 2, "0.8")));
        Ok(vec![self.filled(room, "between", 26.0, out)])
    }

    /// How high the words under a picture `size` u wide are in `width` u.
    fn label_height(&self, text: &str, size: f32, width: f32) -> f32 {
        let letters = (size * 0.24).clamp(46.0, 84.0);
        let long = text.chars().count() as f32 * letters * self.style.display.digit > width;
        letters * if long { 2.1 } else { 1.0 } + 10.0
    }

    /// Pictures under each other in a high room, each with its words beside it and a line to the next.
    fn steps(&self, w: f32, h: f32) -> Value {
        let items = &self.spec.items;
        let n = items.len() as f32;
        let along = h / n;
        let size = (along * 0.86).min(w * 0.46);
        let mut nodes = Vec::new();
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let y = along * i as f32 + (along - size) / 2.0;
            let mut picture = self.pen.picture(item.icon.as_deref().unwrap_or("person"), size, &self.colors.accent);
            if self.style.alive {
                picture["rotation"] = sway(2.0, i);
            }
            nodes.push(with(picture, json!({"y": y, "enter": {"preset": "pop", "at": at, "dur": 0.6}})));
            if !item.text.is_empty() {
                let words = self.pen.words(
                    &format!("item{}", i + 1),
                    &item.text,
                    self.style.display,
                    (size * 0.36).clamp(56.0, 96.0),
                    2,
                    &later(at, 0.15),
                );
                nodes.push(with(
                    group(w - size - 34.0, along, vec![with(words, json!({"place": "left"}))]),
                    json!({"x": size + 34.0, "y": along * i as f32}),
                ));
            }
        }
        group(w, h, nodes)
    }

    /// Pictures that together say one thing, put where `layout` says.
    fn scene(&self, room: Room) -> Result<Vec<Value>, String> {
        let items = &self.spec.items;
        if items.is_empty() || items.iter().any(|i| i.icon.is_none()) {
            return Err("a scene needs \"items\", each with an \"icon\", what it shows in English".into());
        }
        if self.spec.size == Some(Size::Set) && self.spec.layout.unwrap_or(Layout::Around) == Layout::Around {
            return Ok(self.around_speaker(room));
        }
        let (iw, _) = room.inner();
        let head = self.heading(54.0, if room.wide { 2 } else { 3 });
        let one_line = self.spec.title.as_deref().is_none_or(|t| (t.chars().count() as f32) * 28.0 < iw);
        let taken = match (&head, room.wide, one_line) {
            (None, ..) => 0.0,
            (_, true, true) => 64.0,
            (_, true, false) => 124.0,
            _ => 150.0,
        };
        let (w, h) = (iw, room.inner().1 - taken);
        let n = items.len();
        let layout = self.spec.layout.unwrap_or(if n == 1 { Layout::Around } else { Layout::Row });
        let mut nodes = Vec::new();
        let mut put = |i: usize, cx: f32, cy: f32, size: f32| {
            let item = &items[i];
            let icon = item.icon.as_deref().unwrap_or("person");
            let at = &self.times.items[i];
            let labelled = !item.text.is_empty() && (i == 0 || layout != Layout::Crowd);
            let mut picture = self.pen.picture(
                icon,
                size,
                if i == 0 || layout != Layout::Crowd { &self.colors.accent } else { &self.colors.ground_light },
            );
            if self.style.alive {
                picture["rotation"] = sway(if size > 260.0 { 1.4 } else { 2.6 }, i);
            }
            let mut whole = vec![picture];
            if labelled {
                let text = self.pen.words(
                    &format!("item{}", i + 1),
                    &item.text,
                    self.style.display,
                    (size * 0.24).clamp(46.0, 84.0),
                    2,
                    &later(at, 0.2),
                );
                whole.push(with(text, json!({"textAlign": "center"})));
            }
            let node = with(stack(10.0, whole), json!({"align": "center", "w": size.max(iw / 3.4)}));
            let label = if labelled { self.label_height(&item.text, size, size.max(iw / 3.4)) } else { 0.0 };
            nodes.push(with(
                node,
                json!({"x": cx - size.max(iw / 3.4) / 2.0, "y": cy - (size + label) / 2.0,
                "enter": {"preset": "pop", "at": at, "dur": 0.6}}),
            ));
        };
        if layout == Layout::Row && !room.wide {
            return Ok(vec![self.filled(room, "between", 20.0, head.into_iter().chain([self.steps(w, h)]).collect())]);
        }
        match layout {
            Layout::Around => {
                let hero = w.min(h)
                    * if n == 1 {
                        0.86
                    } else if room.wide {
                        0.62
                    } else {
                        0.5
                    };
                let small = if room.wide { h * 0.36 } else { w * 0.34 };
                let words = if items.iter().all(|i| i.text.is_empty()) { 0.0 } else { iw / 3.4 };
                let (rx, ry) = ((w - small.max(words)) / 2.0, (h - small) / 2.0 * 0.92);
                // In a wide room they stand at both sides, so nothing is over or under the one in the middle.
                const SIDES: [[(f32, f32); 5]; 5] = [
                    [(1.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)],
                    [(-1.0, 0.0), (1.0, 0.0), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)],
                    [(-1.0, -0.6), (1.0, -0.6), (-1.0, 0.8), (0.0, 0.0), (0.0, 0.0)],
                    [(-1.0, -0.8), (1.0, -0.8), (-1.0, 0.8), (1.0, 0.8), (0.0, 0.0)],
                    [(-1.0, -0.9), (1.0, -0.9), (-1.0, 0.9), (1.0, 0.9), (-0.55, 0.0)],
                ];
                for i in 1..n {
                    let (x, y) = if room.wide {
                        SIDES[n - 2][i - 1]
                    } else {
                        let a = (i - 1) as f32 * std::f32::consts::TAU / (n - 1) as f32 - std::f32::consts::FRAC_PI_2;
                        (a.cos(), a.sin())
                    };
                    put(i, w / 2.0 + x * rx, h / 2.0 + y * ry, small);
                }
                put(0, w / 2.0, h / 2.0, hero);
            }
            Layout::Row => {
                let along = if room.wide { w } else { h } / n as f32;
                let size = (along * if room.wide { 0.8 } else { 0.62 }).min(if room.wide { h * 0.72 } else { w * 0.5 });
                for i in 0..n {
                    let middle = (i as f32 + 0.5) * along;
                    let (x, y) = if room.wide {
                        (middle, h / 2.0)
                    } else {
                        (w / 2.0 + if i % 2 == 0 { -w * 0.17 } else { w * 0.17 }, middle)
                    };
                    put(i, x, y, size);
                }
            }
            Layout::Crowd => {
                // The first is the one it is about; the others stand behind on both sides, smaller the farther they are.
                let hero = (h * if room.wide { 0.62 } else { 0.42 }).min(w * 0.56);
                for i in (1..n).rev() {
                    let step = i.div_ceil(2) as f32;
                    let side = if i % 2 == 1 { -1.0 } else { 1.0 };
                    let size = hero * (0.72 - 0.1 * step);
                    let x = w / 2.0 + side * step * (w / 2.0 - size * 0.35) / (n / 2) as f32;
                    let label = if items[0].text.is_empty() {
                        0.0
                    } else {
                        self.label_height(&items[0].text, hero, hero.max(iw / 3.4))
                    };
                    put(i, x, h / 2.0 + (hero - label) / 2.0 - size / 2.0 - step * 14.0, size);
                }
                put(0, w / 2.0, h / 2.0, hero);
            }
        }
        let stage = group(iw, h, nodes);
        Ok(vec![self.filled(
            room,
            if head.is_some() { "between" } else { "center" },
            0.0,
            head.into_iter().chain([stage]).collect(),
        )])
    }
}

fn strip_null(mut node: Value) -> Value {
    if let Some(fields) = node.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    node
}

/// Brings a node up from `off` u below to `to` u below its place.
fn pass_to(off: f32, to: f32, wait: f64) -> Value {
    json!([{"at": wait + 0.25, "value": off + to}, {"at": wait + 1.05, "value": to, "ease": "swift"}])
}
