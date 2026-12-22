//! The clean look's own compositions: a table drawn with a fine pen, where a block of colour slides to the line that is
//! being said and each line is settled as the talk moves on. Quiet, and exact.

use serde_json::{Value, json};

use super::kinds::{Drawn, Room};
use super::nodes::{group, later, stack, with};
use super::poster::with_color;
use super::{Kind, Size};

const HAIR: f32 = 2.5;

impl Drawn<'_> {
    pub fn ledger(&self, room: Room) -> Option<Result<Vec<Value>, String>> {
        let spec = self.spec;
        match spec.kind {
            Kind::List if !spec.items.is_empty() => Some(Ok(self.lines(room))),
            Kind::Scene
                if spec.size != Some(Size::Set)
                    && spec.items.iter().all(|i| !i.text.is_empty())
                    && !spec.items.is_empty() =>
            {
                Some(Ok(self.lines(room)))
            }
            Kind::Compare if spec.items.len() >= 2 && spec.items.iter().all(|i| i.value.is_some_and(|v| v >= 0.0)) => {
                Some(Ok(self.lines(room)))
            }
            Kind::Number if spec.value.is_some() => Some(Ok(self.figure(room))),
            Kind::Title if spec.title.is_some() && spec.size != Some(Size::Set) => Some(Ok(self.headed_page(room))),
            _ => None,
        }
    }

    fn hair(&self, w: f32, at: &str) -> Value {
        json!({"type": "box", "w": w, "h": HAIR, "fill": self.colors.ink, "enter": {"preset": "grow", "from": "left", "at": at, "dur": 0.9, "ease": "swift"}})
    }

    /// A picture as a line drawing, or somebody when it says so.
    fn outlined(&self, icon: &str, size: f32, color: &str) -> Value {
        // Hair would fill its lines in.
        let icon = &icon.replace("woman", "man");
        let mut node = self.pen.picture(icon, size / self.style.pictures, "transparent");
        node["color"] = json!(color);
        node
    }

    /// Ticks at the corners and a line along the bottom that runs as long as the graphic lasts.
    fn margins(&self, room: Room) -> Vec<Value> {
        let (l, r, b) = (room.pad[3], room.w - room.pad[1], room.h - room.pad[2] * 0.42);
        let begins = self.soon(0.5);
        let mark = |x: f32, y: f32| json!({"type": "path", "d": "M10 0 V20 M0 10 H20", "stroke": self.colors.faint, "strokeWidth": HAIR, "x": x - 10.0, "y": y - 10.0, "enter": {"preset": "fade", "at": begins}});
        vec![
            mark(l, room.pad[0] * 0.45),
            mark(r, room.pad[0] * 0.45),
            json!({"type": "box", "w": r - l, "h": HAIR, "fill": self.colors.faint, "x": l, "y": b, "enter": {"preset": "fade", "at": begins}}),
            json!({"type": "box", "w": r - l, "h": HAIR * 2.0, "fill": self.colors.accent, "x": l, "y": b - HAIR / 2.0, "pivot": "left",
                "scaleX": [{"at": begins, "value": 0.001, "ease": "hold"}, {"at": "end-0.6", "value": 1, "ease": "linear"}]}),
        ]
    }

    fn lines(&self, room: Room) -> Vec<Value> {
        let spec = self.spec;
        let items = &spec.items;
        let (iw, _) = room.inner();
        let left = room.pad[3];
        let mut out = self.margins(room);
        let head = if room.wide { 58.0 } else { 72.0 };
        let mut top = room.pad[0];
        if let Some(title) = spec.title.as_deref() {
            let two = title.chars().count() as f32 * head * 0.55 > iw;
            let words = self.pen.words("title", title, self.style.display, head, 2, &self.soon(0.35));
            out.push(with(stack(0.0, vec![words]), json!({"x": left, "y": top, "w": iw})));
            top += head * if two { 2.2 } else { 1.15 } + if room.wide { 14.0 } else { 40.0 };
        }
        let bottom = room.h - room.pad[2] * if room.wide { 0.9 } else { 1.0 };
        let n = items.len() as f32;
        let high = ((bottom - top) / n).min(match (spec.kind, room.wide) {
            (Kind::Compare, true) => 200.0,
            (Kind::Compare, false) => 340.0,
            (_, true) => 150.0,
            _ => 210.0,
        });
        // Lines stand on the bottom, where the eye ends.
        let top = if room.wide { top } else { bottom - high * n };
        let best = items.iter().filter_map(|i| i.value).fold(0.0f64, f64::max).max(1e-9);
        let valued = spec.kind == Kind::Compare;
        // The block of colour behind the line that is said.
        let mut keys = vec![json!({"at": 0, "value": 0})];
        for (i, at) in self.times.items.iter().enumerate().skip(1) {
            keys.push(json!({"at": later(at, -0.3), "value": high * (i as f32 - 1.0), "ease": "hold"}));
            keys.push(json!({"at": later(at, 0.2), "value": high * i as f32, "ease": "swift"}));
        }
        if !valued {
            let first = later(&self.times.items[0], -0.25);
            let grow = json!({"preset": "grow", "from": "left", "at": first, "dur": 0.6, "ease": "swift"});
            let tint = json!({"type": "box", "w": iw + 48.0, "h": high - 10.0, "fill": format!("{}30", self.colors.accent), "enter": grow});
            let bar = json!({"type": "box", "w": 12, "h": high - 10.0, "fill": self.colors.accent, "enter": {"preset": "grow", "from": "top", "at": first, "dur": 0.4}});
            out.push(with(
                group(iw + 48.0, high - 10.0, vec![tint, bar]),
                json!({"x": left - 24.0, "y": keys_from(keys, top + 5.0)}),
            ));
        }
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let y = top + high * i as f32;
            out.push(with(
                self.hair(iw, &format!("{:.2}", self.times.wait + 0.45 + i as f64 * 0.09)),
                json!({"x": left, "y": y}),
            ));
            let next = self.times.items.get(i + 1);
            let size = if valued { (high * 0.2).clamp(40.0, 60.0) } else { (high * 0.36).clamp(42.0, 68.0) };
            let mut x = left;
            // A comparison has the words over the figure, a list has them beside the picture.
            let line = if valued { high * 0.36 } else { high };
            if let Some(icon) = &item.icon {
                let s = if valued { high * 0.28 } else { high * 0.52 };
                out.push(with(
                    self.outlined(icon, s, &self.colors.ink),
                    json!({"x": x, "y": y + (line - s) / 2.0 + if valued { high * 0.05 } else { 0.0 }, "enter": {"preset": "wipe", "at": at, "dur": 0.5}}),
                ));
                x += s + 26.0;
            }
            let ink = &self.colors.ink;
            let room_left = left + iw - x - if valued { 0.0 } else { 70.0 };
            let words = |color: &str, id: &str, lines: usize| {
                with_color(self.pen.words(id, &item.text, self.style.display, size, lines, at), color)
            };
            let id = format!("item{}", i + 1);
            if valued {
                let value = item.value.unwrap_or(0.0);
                let unit = spec.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
                out.push(with(
                    group(room_left, line, vec![with(words(ink, &id, 1), json!({"place": "left"}))]),
                    json!({"x": x, "y": y + high * 0.05}),
                ));
                let decimals = spec.decimals.unwrap_or(0);
                let long = format!("{value:.*}{unit}", decimals as usize).chars().count() as f32 + 0.4;
                let figure = (iw / (long * self.style.display.digit)).min(high * 0.36);
                let number = with(
                    self.pen.number(&format!("value{}", i + 1), value, decimals, figure, at),
                    json!({"suffix": unit, "color": if value >= best - 1e-9 { &self.colors.accent } else { ink }}),
                );
                out.push(with(stack(0.0, vec![number]), json!({"x": left, "y": y + high * 0.43, "w": iw})));
                let track = iw * (value / best) as f32;
                let foot = y + high * 0.86;
                out.push(json!({"type": "box", "w": iw, "h": HAIR, "fill": self.colors.faint, "x": left, "y": foot}));
                out.push(json!({"type": "box", "w": track, "h": 18, "fill": if value >= best - 1e-9 { &self.colors.accent } else { &self.colors.ink }, "x": left, "y": foot - 8.0,
                    "enter": {"preset": "grow", "from": "left", "at": at, "dur": 1.1, "ease": "swift"}}));
            } else {
                let said = with(words(ink, &id, 2), json!({"place": "left"}));
                out.push(with(group(room_left, high, vec![said]), json!({"x": x, "y": y})));
                let settled = later(next.map_or(at.as_str(), |n| n.as_str()), if next.is_some() { -0.05 } else { 0.8 });
                let mark = if item.no { "M4 4 L36 36 M36 4 L4 36" } else { "M2 22 L15 35 L38 6" };
                out.push(json!({"type": "path", "d": mark, "stroke": self.colors.accent, "strokeWidth": 6, "x": left + iw - 48.0, "y": y + high / 2.0 - 20.0,
                    "enter": {"preset": "draw", "at": settled, "dur": 0.4}}));
            }
        }
        out.push(with(self.hair(iw, &self.soon(0.9)), json!({"x": left, "y": top + high * n})));
        out
    }

    /// A claim at the foot of the page under a drawing of what it is about.
    fn headed_page(&self, room: Room) -> Vec<Value> {
        let spec = self.spec;
        let title = spec.title.as_deref().unwrap_or("");
        let (iw, ih) = room.inner();
        let left = room.pad[3];
        let at = &self.times.at;
        let digit = self.style.display.digit;
        let mut out = self.margins(room);
        let beside = room.wide && spec.icon.is_some();
        let column = if beside { iw * 0.7 } else { iw };
        let longest = title.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(1) as f32;
        let size = (column / (longest.max(7.0) * digit * 1.02)).min(ih * 0.18).clamp(56.0, 170.0);
        let lines = (title.chars().count() as f32 * size * digit / column * 1.12).ceil().clamp(1.0, 4.0);
        let note = if spec.note.is_some() { 96.0 } else { 0.0 };
        let y = room.h - room.pad[2] - note - lines * size * self.style.display.leading;
        if let Some(icon) = &spec.icon {
            let (s, x, iy) = if beside {
                let s = (iw * 0.28).min(ih * 0.7);
                (s, left + iw - s, room.pad[0])
            } else {
                let s = (y - room.pad[0] - 70.0).clamp(80.0, iw * 0.6);
                (s, left - s * 0.06, room.pad[0])
            };
            out.push(with(
                self.outlined(icon, s, &self.colors.accent),
                json!({"x": x, "y": iy, "enter": {"preset": "wipe", "at": self.soon(0.4), "dur": 1.0}}),
            ));
        }
        out.push(with(self.hair(column, &self.soon(0.55)), json!({"x": left, "y": y - 34.0})));
        let words = self.pen.words("title", title, self.style.display, size, lines as usize + 1, at);
        out.push(with(stack(0.0, vec![words]), json!({"x": left, "y": y, "w": column})));
        if let Some(text) = &spec.note {
            let words = self.pen.words("note", text, self.style.text, 40.0, 2, &later(at, 0.35));
            out.push(with(stack(0.0, vec![words]), json!({"x": left, "y": room.h - room.pad[2] - 58.0, "w": iw})));
        }
        out
    }

    /// The figure over a scale it is set against, with nothing else to look at.
    fn figure(&self, room: Room) -> Vec<Value> {
        let spec = self.spec;
        let (iw, ih) = room.inner();
        let left = room.pad[3];
        let value = spec.value.unwrap_or(0.0);
        let decimals = spec.decimals.unwrap_or(0);
        let digits = format!("{:.*}", decimals as usize, value.abs()).len() as f32 + 0.35;
        let size = (iw / (digits * self.style.display.digit)).min(ih * if room.wide { 0.34 } else { 0.42 });
        let at = &self.times.at;
        let mut out = self.margins(room);
        if let Some(title) = spec.title.as_deref() {
            let words = self.pen.words(
                "title",
                title,
                self.style.display,
                if room.wide { 58.0 } else { 72.0 },
                2,
                &self.soon(0.35),
            );
            out.push(with(stack(0.0, vec![words]), json!({"x": left, "y": room.pad[0], "w": iw})));
        }
        let y = if room.wide { (room.h * 0.5).min(room.h - room.pad[2] - size * 0.76 - 150.0) } else { room.h * 0.6 };
        // What it counts, one stroke for each, drawn as the digits turn.
        let (each, strokes) = tally(value.abs());
        let rows = if strokes > 25 && !room.wide { 2 } else { 1 };
        let across = strokes.div_ceil(rows);
        let step = iw / across.max(12) as f32;
        let tall = if room.wide { 46.0 } else { 78.0 };
        let top = y - rows as f32 * (tall + 16.0) - 20.0;
        for row in 0..rows {
            let n = across.min(strokes - row * across);
            let d: String = (0..n).map(|k| format!("M{:.1} 0 V{tall} ", step * (k as f32 + 0.3))).collect();
            let begins = later(at, row as f64 * 0.5);
            out.push(json!({"type": "path", "d": d, "stroke": self.colors.accent, "strokeWidth": (step * 0.42).min(14.0), "cap": "butt", "x": left, "y": top + row as f32 * (tall + 16.0),
                "enter": {"preset": "wipe", "at": begins, "dur": if rows == 2 { 0.55 } else { 0.95 }, "ease": "linear"}}));
        }
        if let Some(icon) = &spec.icon {
            let head = room.pad[0] + if spec.title.is_some() { if room.wide { 66.0 } else { 110.0 } } else { 0.0 };
            let s = (top - head - 40.0).min(if room.wide { 130.0 } else { 250.0 });
            if s >= 70.0 {
                out.push(with(
                    self.outlined(icon, s, &self.colors.ink),
                    json!({"x": left - s * 0.06, "y": top - s - 24.0, "enter": {"preset": "wipe", "at": self.soon(0.6), "dur": 0.7}}),
                ));
            }
        }
        if each > 1.0 || spec.unit.is_some() {
            let unit = spec.unit.as_deref().unwrap_or("");
            let key = format!("= {} {unit}", spaced(each));
            let words = with_color(
                self.pen.words("key", key.trim(), self.style.text, 34.0, 1, &later(at, 0.6)),
                &self.colors.ink,
            );
            let wide = key.chars().count() as f32 * 34.0 * 0.6;
            out.push(json!({"type": "path", "d": format!("M0 0 V30"), "stroke": self.colors.accent, "strokeWidth": (step * 0.42).min(14.0), "cap": "butt", "x": left + iw - wide - 24.0, "y": top - 46.0,
                "enter": {"preset": "fade", "at": later(at, 0.6)}}));
            out.push(with(stack(0.0, vec![words]), json!({"x": left + iw - wide, "y": top - 48.0, "w": wide})));
        }
        out.push(with(self.hair(iw, &self.soon(0.5)), json!({"x": left, "y": y})));
        out.push(with(
            stack(0.0, vec![self.pen.number("value", value, decimals, size, at)]),
            json!({"x": left, "y": y + 40.0}),
        ));
        let mut under = Vec::new();
        under.extend(
            spec.unit
                .as_deref()
                .map(|u| with_color(self.pen.words("unit", u, self.style.display, 60.0, 1, at), &self.colors.accent)),
        );
        under.extend(
            spec.note.as_deref().map(|n| self.pen.words("note", n, self.style.text, 42.0, 2, &later(at, 0.25))),
        );
        out.push(json!({"type": "row", "gap": 18, "align": "end", "children": under, "x": left, "y": y + 40.0 + size * 0.76 + 34.0}));
        out
    }
}

/// How much one stroke stands for so that there are some dozens of them, and how many there are.
fn tally(value: f64) -> (f64, usize) {
    if value < 1.0 {
        return (1.0, 1);
    }
    let mut each = 1.0;
    'found: for power in 0..12 {
        for step in [1.0, 2.0, 5.0] {
            each = step * 10f64.powi(power);
            if value / each <= 50.0 {
                break 'found;
            }
        }
    }
    (each, (value / each).round().clamp(1.0, 50.0) as usize)
}

fn spaced(value: f64) -> String {
    let digits = format!("{value:.0}");
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// `keys` moved by `by`.
fn keys_from(keys: Vec<Value>, by: f32) -> Value {
    json!(
        keys.into_iter()
            .map(|mut key| {
                key["value"] = json!(key["value"].as_f64().unwrap_or(0.0) as f32 + by);
                key
            })
            .collect::<Vec<_>>()
    )
}
