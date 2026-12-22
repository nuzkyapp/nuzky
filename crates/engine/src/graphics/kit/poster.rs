//! The poster look's own compositions: things stand in a place, something happens to each, and the camera goes from one
//! to the next as they are said.

use serde_json::{Value, json};

use super::actor::{Actor, play};
use super::kinds::{Drawn, EDGE, Room};
use super::look::Ground;
use super::nodes::{group, later, stack, with};
use super::world::World;
use super::{Item, Kind, Size};

/// How far apart things stand, as a share of what the camera sees, so the next one shows at the edge.
const APART: f32 = 0.88;

/// What the camera stops at: a thing, what happens to it and its words.
struct Station<'a> {
    icon: &'a str,
    with: Option<&'a str>,
    item: Option<&'a Item>,
    at: String,
}

impl Drawn<'_> {
    fn view(&self, room: Room) -> f32 {
        room.w - if self.style.ground == Ground::Field && room.edged { EDGE } else { 0.0 }
    }

    /// The scene of a kind in the poster look, or `None` for one that is laid out as in the others.
    pub fn poster(&self, room: Room) -> Option<Result<Vec<Value>, String>> {
        let spec = self.spec;
        let pictured = !spec.items.is_empty() && spec.items.iter().all(|i| i.icon.is_some());
        match spec.kind {
            Kind::List if pictured && self.times.unhurried(&spec.items) => Some(Ok(self.journey(room))),
            Kind::Scene
                if pictured
                    && self.times.unhurried(&spec.items)
                    && spec.size != Some(Size::Set)
                    && spec.layout == Some(super::Layout::Row) =>
            {
                Some(Ok(self.journey(room)))
            }
            Kind::Number => Some(self.monument(room)),
            Kind::Compare if spec.items.len() <= 3 => Some(self.towers(room)),
            Kind::Title if spec.icon.is_some() => Some(self.monument(room)),
            _ => None,
        }
    }

    fn world<'a>(&'a self, room: Room, floor: f32, stops: &'a [(f32, String)]) -> World<'a> {
        let words = self.spec.items.iter().map(|i| i.text.as_str()).chain(self.spec.title.as_deref());
        let seed = words.flat_map(str::bytes).fold(7usize, |h, b| (h * 31 + b as usize) % 9973);
        let spread = if self.spec.size == Some(Size::Set) { 1100.0 } else { 0.0 };
        World { w: self.view(room), h: room.h, floor, colors: self.colors, stops, seed, spread }
    }

    fn journey(&self, room: Room) -> Vec<Value> {
        let w = self.view(room);
        let floor = room.h * if room.wide { 0.7 } else { 0.72 };
        let stations: Vec<Station> = self
            .spec
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| Station {
                icon: item.icon.as_deref().unwrap_or("circle"),
                with: item.with.as_deref(),
                item: Some(item),
                at: self.times.items[i].clone(),
            })
            .collect();
        let apart = w * APART;
        let stops: Vec<(f32, String)> =
            stations.iter().enumerate().map(|(i, s)| (i as f32 * apart, s.at.clone())).collect();
        let world = self.world(room, floor, &stops);
        let title = self.spec.title.is_some();
        let top = if title { room.pad[0] + if room.wide { 56.0 } else { 150.0 } } else { room.pad[0] };
        let size = (floor + room.h * 0.05 - top).min(w * 0.6);
        let foot = floor + room.h * 0.055;
        let mut things = Vec::new();
        let mut said = Vec::new();
        for (i, s) in stations.iter().enumerate() {
            let middle = w / 2.0 + i as f32 * apart;
            things.push(self.shadow(middle, foot, size, &s.at));
            let actor = Actor { icon: s.icon, other: s.with, act: s.item.and_then(|i| i.act), size, at: &s.at };
            things.push(with(
                play(&self.pen, &actor, &self.colors.accent),
                json!({"x": middle - size / 2.0, "y": foot - size * 0.93}),
            ));
            if let Some(item) = s.item.filter(|i| !i.text.is_empty()) {
                let letters = self.fitted(&item.text, w * 0.84, room.h * if room.wide { 0.17 } else { 0.115 });
                let words = self.pen.words(
                    &format!("item{}", i + 1),
                    &item.text,
                    self.style.display,
                    letters,
                    2,
                    &later(&s.at, 0.08),
                );
                let words = with(
                    words,
                    json!({"textAlign": "center", "color": self.colors.floor_ink, "place": "center", "exit": {"preset": "none"}}),
                );
                let mut told = vec![words];
                if item.no {
                    told.push(json!({"type": "path", "on": format!("item{}", i + 1), "d": "M-4 56 C30 40 60 62 104 44", "stroke": self.colors.second, "strokeWidth": letters * 0.17,
                        "enter": {"preset": "draw", "at": later(&s.at, 0.9), "dur": 0.35}}));
                }
                let band = room.h - foot - 14.0;
                said.push(with(group(w * 0.88, band, told), json!({"x": middle - w * 0.44, "y": foot + 14.0})));
            }
        }
        let mut out = world.back();
        out.push(with(group(w, room.h, things), json!({"x": self.along(&stops)})));
        out.extend(world.front());
        out.push(with(group(w, room.h, said), json!({"x": self.along(&stops)})));
        out.extend(self.sign(room, w));
        out
    }

    /// The camera's way for what stands on the floor.
    fn along(&self, stops: &[(f32, String)]) -> Value {
        let mut keys = vec![json!({"at": 0, "value": 0})];
        for pair in stops.windows(2) {
            keys.push(json!({"at": later(&pair[1].1, -0.42), "value": -pair[0].0, "ease": "hold"}));
            keys.push(json!({"at": later(&pair[1].1, 0.36), "value": -pair[1].0, "ease": "swift"}));
        }
        json!(keys)
    }

    /// The title over the sky.
    fn sign(&self, room: Room, w: f32) -> Option<Value> {
        let title = self.spec.title.as_deref()?;
        let left = room.pad[3];
        let width = w - left - room.pad[1];
        let size = self.fitted(title, width * 1.7, if room.wide { 62.0 } else { 84.0 });
        let words = self.pen.words("title", title, self.style.display, size, 2, &self.soon(0.35));
        Some(with(stack(0.0, vec![words]), json!({"x": left, "y": room.pad[0], "w": width})))
    }

    /// The largest size up to `most` the text fits `width` u in, on one line.
    fn fitted(&self, text: &str, width: f32, most: f32) -> f32 {
        (width / (text.chars().count().max(4) as f32 * self.style.display.digit * 0.98)).clamp(56.0, most.max(57.0))
    }

    fn shadow(&self, middle: f32, foot: f32, size: f32, at: &str) -> Value {
        let (sw, sh) = (size * 0.92, size * 0.13);
        json!({"type": "ellipse", "w": sw, "h": sh, "fill": self.colors.edge, "x": middle - sw / 2.0 + size * 0.05, "y": foot - sh * 0.62,
            "enter": {"preset": "pop", "at": later(at, 0.05)}})
    }

    /// One thing in its place over a figure or a claim as large as the floor holds.
    fn monument(&self, room: Room) -> Result<Vec<Value>, String> {
        let spec = self.spec;
        let w = self.view(room);
        let value = spec.kind == Kind::Number;
        if value && spec.value.is_none() {
            return Err("a number needs \"value\"".into());
        }
        let figure = spec.value.map(|v| format!("{:.*}", spec.decimals.unwrap_or(0) as usize, v.abs()).len());
        let (pl, pr) = (room.pad[3], room.pad[1]);
        let width = w - pl - pr;
        let at = &self.times.at;
        let title = spec.title.as_deref().unwrap_or("");
        let beside = room.wide && spec.icon.is_some();
        let column = if beside { width * 0.6 } else { width };
        let digit = self.style.display.digit;
        // The words first, as they decide how high the floor is.
        let (letters, lines) = match figure {
            Some(digits) => ((column / (digits as f32 * digit + 0.3)).clamp(110.0, room.h * 0.3), 1),
            None => {
                let longest = title.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1) as f32;
                let letters = (column / (longest.max(5.0) * digit * 1.02)).clamp(72.0, room.h * 0.16);
                let lines = (title.chars().count() as f32 * letters * digit / column).ceil().clamp(1.0, 4.0);
                (letters, lines as usize)
            }
        };
        let small = if room.wide { 46.0 } else { 48.0 };
        let under = spec.note.is_some() || (value && spec.unit.is_some());
        let told = |letters: f32| {
            letters * 0.76 * lines as f32
                + if lines > 1 { (lines - 1) as f32 * letters * 0.2 } else { 0.0 }
                + if under { small * 2.0 } else { 0.0 }
        };
        // Its picture keeps a third of the height, however long the words are.
        let mut letters = letters;
        while !beside && letters > 60.0 && told(letters) > (room.h - room.pad[2]) * 0.5 {
            letters *= 0.94;
        }
        let told = told(letters);
        let floor = if beside { room.h * 0.74 } else { (room.h - room.pad[2] - told - 60.0).min(room.h * 0.72) };
        let stops = vec![(0.0, at.clone())];
        let world = self.world(room, floor, &stops);
        let mut out = world.back();
        if let Some(icon) = &spec.icon {
            let top = room.pad[0] + if value && spec.title.is_some() && !beside { 170.0 } else { 0.0 };
            let foot = floor + room.h * 0.05;
            let size = (foot - top).min(if beside { width * 0.4 } else { width * 0.92 }) * 0.98;
            let middle = if beside { w - pr - size / 2.0 } else { w / 2.0 };
            let begins = self.soon(0.45);
            out.push(self.shadow(middle, foot, size, &begins));
            let actor = Actor { icon, other: spec.with.as_deref(), act: spec.act, size, at: &begins };
            out.push(with(
                play(&self.pen, &actor, &self.colors.accent),
                json!({"x": middle - size / 2.0, "y": foot - size * 0.93}),
            ));
        }
        out.extend(world.front());
        // Beside its picture the figure stands in the sky, under it on the floor.
        let on_floor = !beside;
        let ink = if on_floor { &self.colors.floor_ink } else { &self.colors.ink };
        let mut words = Vec::new();
        if let (Some(v), true) = (spec.value, value) {
            let number = self.pen.number("value", v, spec.decimals.unwrap_or(0), letters, at);
            words.push(with(number, json!({"color": ink, "block": {"depth": (letters * 0.07).round(), "color": if on_floor { &self.colors.second } else { &self.colors.accent }}})));
        } else {
            words.push(with_color(
                self.pen.words("title", title, self.style.display, letters, lines.max(2) + 1, at),
                ink,
            ));
        }
        let mut line = Vec::new();
        if let Some(unit) = spec.unit.as_deref().filter(|_| value) {
            line.push(with_color(self.pen.words("unit", unit, self.style.display, small * 1.7, 1, at), ink));
        }
        if let Some(note) = &spec.note {
            line.push(with_color(self.pen.words("note", note, self.style.text, small, 2, &later(at, 0.25)), ink));
        }
        if !line.is_empty() {
            words.push(json!({"type": "row", "gap": 18, "align": "end", "children": line}));
        }
        let mut block = with(stack(letters * if value { 0.2 } else { 0.42 }, words), json!({"x": pl, "w": column}));
        let y =
            if on_floor { floor + room.h * 0.05 + 40.0 } else { (floor - told) / 2.0 + if value { 60.0 } else { 0.0 } };
        block["y"] = json!(y.min(room.h - room.pad[2] * 0.6 - told).max(room.pad[0]));
        out.push(block);
        if value {
            out.extend(self.sign(room, w));
        }
        Ok(out)
    }

    /// Towers as high as their values, with who or what each stands for on its roof.
    fn towers(&self, room: Room) -> Result<Vec<Value>, String> {
        let items = &self.spec.items;
        if items.len() < 2 || items.iter().any(|i| i.value.is_none_or(|v| v < 0.0)) {
            return Err("a comparison needs two items or more, each with a \"value\" of 0 or more".into());
        }
        let w = self.view(room);
        let n = items.len() as f32;
        let floor = room.h * 0.8;
        let stops = vec![(0.0, "0".to_owned())];
        let world = self.world(room, floor, &stops);
        let ids: Vec<String> = (1..=items.len()).map(|i| format!("value{i}")).collect();
        let decimals = self.spec.decimals.unwrap_or(0);
        let unit = self.spec.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
        let title = self.spec.title.is_some();
        // On the whole picture the title has the left of it to itself.
        let (from, wide) = if room.wide && title && !room.edged {
            (w * 0.42, w * 0.58 - room.pad[1] * 0.6)
        } else {
            (room.pad[3] * 0.5, w - room.pad[3] * 0.5 - room.pad[1] * 0.5)
        };
        let gap = wide * 0.06;
        let each = (wide - gap * (n - 1.0)) / n;
        let crown = items.iter().any(|i| i.icon.is_some());
        let head = if crown { (each * 0.62).min(room.h * 0.24) } else { 0.0 };
        let sky = floor - room.pad[0] - if from > w * 0.3 || !title { 0.0 } else { 150.0 };
        let most = (sky - head).max(room.h * 0.25);
        let longest = items
            .iter()
            .map(|i| format!("{:.*}{unit}", decimals as usize, i.value.unwrap_or(0.0)).chars().count())
            .max()
            .unwrap_or(1);
        let size = ((each - 28.0) / (longest as f32 * self.style.display.digit + 0.35)).clamp(40.0, 120.0);
        let best = items.iter().filter_map(|i| i.value).fold(0.0f64, f64::max);
        let mut names = Vec::new();
        let mut out = world.back();
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let top = item.value == Some(best);
            let (fill, on) = if top {
                (&self.colors.accent, &self.colors.accent_ink)
            } else {
                (&self.colors.floor, &self.colors.floor_ink)
            };
            let share = item.value.unwrap_or(0.0) / best.max(1e-9);
            let high = most * share as f32;
            let x = from + i as f32 * (each + gap);
            let base = floor + room.h * 0.045;
            let grow = json!({"preset": "grow", "at": later(at, -0.1), "dur": 0.95, "ease": "swift"});
            let tower = json!({"type": "box", "w": each, "h": {"value": ids[i], "of": ids, "max": most}, "fill": fill, "print": "dots", "place": "bottom",
                "block": {"depth": 22, "color": self.colors.edge}, "enter": grow});
            let suffix = unit.clone();
            let number = with(
                self.pen.number(&ids[i], item.value.unwrap_or(0.0), decimals, size, &later(at, 0.35)),
                json!({"suffix": suffix, "color": on}),
            );
            let number = without_block(number);
            out.push(with(group(each, most, vec![tower]), json!({"x": x, "y": base - most})));
            out.push(with(
                stack(0.0, vec![number]),
                json!({"x": x, "w": each, "align": "center", "y": base - high + size * 0.42}),
            ));
            if let Some(icon) = &item.icon {
                let actor =
                    Actor { icon, other: item.with.as_deref(), act: item.act, size: head, at: &later(at, 0.55) };
                let stands = play(&self.pen, &actor, if top { &self.colors.second } else { &self.colors.ground_light });
                out.push(with(stands, json!({"x": x + (each - head) / 2.0, "y": base - high - head * 0.93})));
            }
            let letters = self.fitted(&item.text, each * 1.05, room.h * 0.1).min(84.0);
            let words = with_color(
                self.pen.words(&format!("item{}", i + 1), &item.text, self.style.display, letters, 1, at),
                &self.colors.floor_ink,
            );
            names.push(with(
                stack(0.0, vec![with(words, json!({"textAlign": "center"}))]),
                json!({"x": x, "w": each, "align": "center", "y": base + room.h * 0.045}),
            ));
        }
        out.extend(world.front());
        out.extend(names);
        if from > w * 0.3 {
            let width = from - room.pad[3] - 40.0;
            let text = self.spec.title.as_deref().unwrap_or("");
            let long = text.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1) as f32;
            let size = (width / (long * self.style.display.digit * 1.02)).clamp(72.0, 170.0);
            let words = self.pen.words("title", text, self.style.display, size, 4, &self.soon(0.35));
            out.push(with(stack(0.0, vec![words]), json!({"x": room.pad[3], "y": room.pad[0] + 30.0, "w": width})));
        } else {
            out.extend(self.sign(room, w));
        }
        Ok(out)
    }
}

/// `node` lettered in `color`, also inside the group its marks make of it.
pub fn with_color(mut node: Value, color: &str) -> Value {
    if node["type"] == "text" {
        node["color"] = json!(color);
    }
    for child in node.get_mut("children").and_then(Value::as_array_mut).into_iter().flatten() {
        if child["type"] == "text" {
            child["color"] = json!(color);
        }
    }
    node
}

fn without_block(mut node: Value) -> Value {
    node.as_object_mut().map(|fields| fields.remove("block"));
    node
}
