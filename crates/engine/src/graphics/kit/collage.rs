//! The paper look's own compositions: cut-outs taped to a sheet and marked with a pen, moved by hand twelve pictures a
//! second as in stop motion, and never quite still.

use serde_json::{Value, json};

use super::actor::{Actor, chance, play};
use super::kinds::{Drawn, Room};
use super::nodes::{group, later, stack, with};
use super::poster::with_color;
use super::{Kind, Size};

/// How long one picture of the stop motion stays, in seconds.
const FRAME_S: f64 = 1.0 / 12.0;

/// `from` to `to` in `steps` held pictures as `at` comes.
fn stepped(at: &str, from: f32, to: f32, steps: usize) -> Value {
    let mut keys = vec![json!({"at": later(at, -0.02), "value": from, "ease": "hold"})];
    for k in 1..=steps {
        let p = 1.0 - (1.0 - k as f32 / steps as f32).powi(2);
        keys.push(json!({"at": later(at, k as f64 * FRAME_S), "value": from + (to - from) * p, "ease": "hold"}));
    }
    json!(keys)
}

/// About `rest` degrees, laid down again a little differently four times a second.
fn boil(rest: f32, by: f32, i: usize) -> Value {
    let keys: Vec<Value> = (0..52)
        .map(|k| json!({"at": k as f64 * 0.25 + 0.01, "value": rest + (chance(k, i + 91) - 0.5) * by, "ease": "hold"}))
        .collect();
    json!(keys)
}

impl Drawn<'_> {
    pub fn collage(&self, room: Room) -> Option<Result<Vec<Value>, String>> {
        let spec = self.spec;
        let pictured = !spec.items.is_empty() && spec.items.iter().all(|i| i.icon.is_some());
        match spec.kind {
            Kind::List | Kind::Scene if pictured && spec.size != Some(Size::Set) => Some(Ok(self.pinned(room))),
            Kind::Number if spec.value.is_some() => Some(Ok(self.ticket(room))),
            Kind::Compare if spec.items.len() >= 2 && spec.items.iter().all(|i| i.value.is_some_and(|v| v >= 0.0)) => {
                Some(Ok(self.strips(room)))
            }
            _ => None,
        }
    }

    /// A node laid down by hand at `at`: `w` by `h` u about its middle at `x`, `y`.
    #[allow(clippy::too_many_arguments)]
    fn laid(&self, node: Value, x: f32, y: f32, w: f32, h: f32, tilt: f32, at: &str, i: usize) -> Value {
        with(
            group(w, h, vec![node]),
            json!({"x": x - w / 2.0, "y": y - h / 2.0, "scale": stepped(at, 1.4, 1.0, 4), "rotation": boil(tilt, 1.5, i),
                "opacity": [{"at": later(at, -0.02), "value": 0, "ease": "hold"}, {"at": at, "value": 1, "ease": "hold"}]}),
        )
    }

    fn tape(&self, x: f32, y: f32, tilt: f32, at: &str, i: usize) -> Value {
        let strip = json!({"type": "path", "d": "M0 6 L4 0 L8 7 L12 1 H138 L142 8 L146 2 L150 9 V34 L146 40 L142 33 L138 39 H12 L8 33 L4 40 L0 34 Z", "fill": format!("{}C8", self.colors.sun)});
        self.laid(strip, x, y, 150.0, 40.0, tilt, &later(at, 0.3), i + 40)
    }

    /// Words on a torn strip of paper; its node and its width.
    fn strip(&self, id: &str, text: &str, size: f32, most: f32, fill: &str, ink: &str, at: &str) -> (Value, f32) {
        let w = (text.chars().count().max(2) as f32 * size * self.style.display.digit * 0.98 + size * 0.9).min(most);
        let h = size * 1.5;
        let teeth = |x: f32, down: bool| -> String {
            (0..6)
                .map(|k| {
                    let k = if down { k } else { 5 - k };
                    format!(" L{:.0} {:.0}", x + (chance(k, x as usize % 97) - 0.5) * 12.0, h * k as f32 / 5.0)
                })
                .collect()
        };
        let d = format!("M0 0 H{w:.0}{}{} Z", teeth(w, true), teeth(0.0, false));
        let words = with_color(self.pen.words(id, text, self.style.display, size, 1, at), ink);
        let words = with(words, json!({"place": "center", "enter": {"preset": "none"}, "exit": {"preset": "none"}}));
        (
            group(
                w,
                h,
                vec![json!({"type": "path", "d": d, "fill": fill, "print": "grain", "w": null}), words]
                    .into_iter()
                    .map(clean)
                    .collect(),
            ),
            w,
        )
    }

    fn headline(&self, room: Room) -> Option<Value> {
        let title = self.spec.title.as_deref()?;
        let (iw, _) = room.inner();
        let size = if room.wide { 60.0 } else { 74.0 };
        let words = self.pen.words("title", title, self.style.display, size, 2, &self.soon(0.45));
        Some(with(stack(0.0, vec![words]), json!({"x": room.pad[3], "y": room.pad[0], "w": iw})))
    }

    fn pinned(&self, room: Room) -> Vec<Value> {
        let items = &self.spec.items;
        let (iw, _) = room.inner();
        let titled = self.spec.title.is_some();
        let top = room.pad[0]
            + if !titled {
                0.0
            } else if room.wide {
                70.0
            } else {
                170.0
            };
        let deep = room.h - top - room.pad[2] * 0.6;
        let n = items.len();
        let mut out: Vec<Value> = self.headline(room).into_iter().collect();
        let mut pens = Vec::new();
        let columns = if room.wide { n.min(4) } else { 1 };
        let mut before: Option<(f32, f32)> = None;
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let worded = !item.text.is_empty();
            let (cell_w, cell_h) = (iw / columns as f32, deep / n.div_ceil(columns) as f32);
            let (cx, cy) =
                (room.pad[3] + cell_w * ((i % columns) as f32 + 0.5), top + cell_h * ((i / columns) as f32 + 0.5));
            let left = i % 2 == 0;
            let size = if room.wide {
                cell_w.min(deep * 0.66) * 0.92
            } else {
                (cell_h * 1.08).min(iw * if worded { 0.5 } else { 0.74 })
            };
            let (px, py) = if room.wide {
                (cx, cy - if worded { 40.0 } else { 0.0 } + if left { -8.0 } else { 14.0 })
            } else {
                (if left { room.pad[3] + size * 0.52 } else { room.pad[3] + iw - size * 0.52 }, cy)
            };
            let actor = Actor {
                icon: item.icon.as_deref().unwrap_or("star"),
                other: item.with.as_deref(),
                act: item.act,
                size: size * 0.86,
                at,
            };
            let cut = with(
                play(&self.pen, &actor, if left { &self.colors.accent } else { &self.colors.second }),
                json!({"place": "center"}),
            );
            out.push(self.laid(cut, px, py, size, size, if left { -5.0 } else { 4.0 }, at, i));
            out.push(self.tape(
                px + if left { -size * 0.2 } else { size * 0.2 },
                py - size * 0.45,
                if left { -28.0 } else { 24.0 },
                at,
                i,
            ));
            if worded {
                let letters = if room.wide {
                    (cell_w / (item.text.chars().count().max(4) as f32 * self.style.display.digit + 1.0))
                        .clamp(40.0, 64.0)
                } else {
                    72.0
                };
                let most = if room.wide { cell_w * 1.04 } else { iw * 0.66 };
                let said = later(at, 0.17);
                let (strip, w) = self.strip(
                    &format!("item{}", i + 1),
                    &item.text,
                    letters,
                    most,
                    &self.colors.ink,
                    &self.colors.ground,
                    &said,
                );
                let (sx, sy) = if room.wide {
                    (cx, py + size * 0.5 + 6.0)
                } else {
                    (if left { px + size * 0.34 + w / 2.0 } else { px - size * 0.34 - w / 2.0 }, cy + size * 0.24)
                };
                let sx = sx.clamp(room.pad[3] * 0.4 + w / 2.0, room.w - room.pad[1] * 0.4 - w / 2.0);
                out.push(self.laid(strip, sx, sy, w, letters * 1.5, if left { 2.0 } else { -2.5 }, &said, i + 20));
                if item.no {
                    let d = format!(
                        "M{:.0} {:.0} C{:.0} {:.0} {:.0} {:.0} {:.0} {:.0}",
                        sx - w * 0.54,
                        sy + 10.0,
                        sx - w * 0.2,
                        sy - 24.0,
                        sx + w * 0.1,
                        sy + 26.0,
                        sx + w * 0.55,
                        sy - 14.0
                    );
                    pens.push(self.line(&d, 15.0, &later(at, 0.95), 0.3));
                }
            }
            // The pen goes from the last thing to this one.
            if let Some((bx, by)) = before.filter(|_| n <= 5) {
                let (ex, ey) = if room.wide {
                    (px - size * 0.5, py - size * 0.2)
                } else {
                    (px + if left { size * 0.1 } else { -size * 0.1 }, py - size * 0.54)
                };
                let (mx, my) = (
                    (bx + ex) / 2.0 + if left { -60.0 } else { 60.0 },
                    (by + ey) / 2.0 - if room.wide { 70.0 } else { 0.0 },
                );
                let d = format!("M{bx:.0} {by:.0} Q{mx:.0} {my:.0} {ex:.0} {ey:.0}");
                pens.push(self.line(&d, 7.0, &later(at, -0.3), 0.35));
                let a = (ey - my).atan2(ex - mx);
                let wing = |by: f32| format!("L{:.0} {:.0}", ex - 26.0 * (a + by).cos(), ey - 26.0 * (a + by).sin());
                pens.push(self.line(
                    &format!("M{ex:.0} {ey:.0} {} M{ex:.0} {ey:.0} {}", wing(0.5), wing(-0.5)),
                    7.0,
                    &later(at, 0.03),
                    0.12,
                ));
            }
            before = Some(if room.wide {
                (px + size * 0.5, py - size * 0.24)
            } else {
                (px + if left { size * 0.36 } else { -size * 0.36 }, py + size * 0.42)
            });
        }
        out.extend(pens);
        out
    }

    /// A pen stroke over everything, drawn as `at` comes.
    fn line(&self, d: &str, width: f32, at: &str, dur: f64) -> Value {
        json!({"type": "path", "d": d, "stroke": self.colors.second, "strokeWidth": width, "enter": {"preset": "draw", "at": at, "dur": dur}})
    }

    /// The figure on a ticket torn off a roll, its thing taped beside it.
    fn ticket(&self, room: Room) -> Vec<Value> {
        let spec = self.spec;
        let (iw, ih) = room.inner();
        let at = &self.times.at;
        let value = spec.value.unwrap_or(0.0);
        let decimals = spec.decimals.unwrap_or(0);
        let digits = format!("{:.*}", decimals as usize, value.abs()).len() as f32 + 0.35;
        let beside = room.wide && spec.icon.is_some();
        let w = if beside { iw * 0.62 } else { iw * 0.96 };
        let size = (w * 0.88 / (digits * self.style.display.digit)).min(ih * if room.wide { 0.4 } else { 0.24 });
        let h = size * 1.05 + 190.0;
        let teeth: String = (0..=24)
            .map(|k| format!(" L{:.0} {:.0}", w - w * k as f32 / 24.0, h - if k % 2 == 0 { 0.0 } else { 16.0 }))
            .collect();
        let paper = json!({"type": "path", "d": format!("M0 0 H{w:.0}{teeth} Z"), "fill": self.colors.accent, "print": "grain"});
        let ink = &self.colors.accent_ink;
        let number = with(self.pen.number("value", value, decimals, size, &later(at, 0.1)), json!({"color": ink}));
        let mut line = Vec::new();
        line.extend(
            spec.unit.as_deref().map(|u| with_color(self.pen.words("unit", u, self.style.display, 64.0, 1, at), ink)),
        );
        line.extend(
            spec.note
                .as_deref()
                .map(|n| with_color(self.pen.words("note", n, self.style.text, 40.0, 2, &later(at, 0.25)), ink)),
        );
        let dashes = json!({"type": "path", "d": format!("M0 0 H{:.0}", w * 0.88), "stroke": ink, "strokeWidth": 4, "dash": [14, 12]});
        let print = with(
            stack(30.0, vec![number, dashes, json!({"type": "row", "gap": 18, "align": "end", "children": line})]),
            json!({"x": w * 0.06, "y": 44.0}),
        );
        let (cx, cy) = (room.pad[3] + w / 2.0, room.h - room.pad[2] - h / 2.0 + if room.wide { 6.0 } else { -30.0 });
        let come = self.soon(0.6);
        let mut out: Vec<Value> = self.headline(room).into_iter().collect();
        out.push(self.laid(group(w, h, vec![paper, print]), cx, cy, w, h, -2.4, &come, 3));
        out.push(self.tape(cx - w * 0.3, cy - h / 2.0, -14.0, &come, 1));
        if let Some(icon) = &spec.icon {
            let s = if beside { iw * 0.36 } else { (room.h - h - room.pad[0] - 240.0).min(iw * 0.66) };
            let (x, y) = if beside {
                (room.w - room.pad[1] - s * 0.5, cy - 10.0)
            } else {
                (room.w - room.pad[1] - s * 0.52, cy - h / 2.0 - s * 0.42)
            };
            let begins = self.soon(0.85);
            let actor = Actor { icon, other: spec.with.as_deref(), act: spec.act, size: s * 0.9, at: &begins };
            out.push(self.laid(
                with(play(&self.pen, &actor, &self.colors.second), json!({"place": "center"})),
                x,
                y,
                s,
                s,
                6.0,
                &begins,
                5,
            ));
            out.push(self.tape(x + s * 0.1, y - s * 0.46, 22.0, &begins, 2));
        }
        // Ringed by hand once it has been read out.
        let (rx, ry) = (w * 0.5, size * 0.62);
        let (x, y) = (cx - w * 0.02, cy - h / 2.0 + 44.0 + size * 0.36);
        let ring = format!(
            "M{:.0} {:.0} C{:.0} {:.0} {:.0} {:.0} {:.0} {:.0} S{:.0} {:.0} {:.0} {:.0} S{:.0} {:.0} {:.0} {:.0}",
            x - rx,
            y + 8.0,
            x - rx,
            y - ry * 1.3,
            x + rx,
            y - ry * 1.35,
            x + rx,
            y,
            x - rx * 0.1,
            y + ry * 1.25,
            x - rx * 0.5,
            y + ry * 1.05,
            x - rx * 1.06,
            y + ry * 0.4,
            x - rx * 0.92,
            y - ry * 0.55
        );
        out.push(self.line(&ring, 9.0, &later(at, 1.15), 0.5));
        out
    }

    /// Strips of paper as long as their values, with whose they are at their ends.
    fn strips(&self, room: Room) -> Vec<Value> {
        let items = &self.spec.items;
        let (iw, _) = room.inner();
        let best = items.iter().filter_map(|i| i.value).fold(0.0f64, f64::max).max(1e-9);
        let unit = self.spec.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
        let top = room.pad[0]
            + if self.spec.title.is_none() {
                0.0
            } else if room.wide {
                90.0
            } else {
                190.0
            };
        let deep = (room.h - top - room.pad[2]) / items.len() as f32;
        let mut out: Vec<Value> = self.headline(room).into_iter().collect();
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let value = item.value.unwrap_or(0.0);
            let w = (iw * (value / best) as f32).max(60.0);
            let h = (deep * 0.42).clamp(70.0, 190.0);
            let y = top + deep * (i as f32 + 0.5) + deep * 0.12;
            let first = value >= best - 1e-9;
            let (fill, ink) = if first {
                (&self.colors.accent, &self.colors.accent_ink)
            } else {
                (&self.colors.floor, &self.colors.floor_ink)
            };
            let id = format!("value{}", i + 1);
            let paper = json!({"type": "path", "d": format!("M0 0 H{w:.0} L{:.0} {:.0} L{w:.0} {:.0} L{:.0} {h:.0} H0 Z", w - 12.0, h * 0.3, h * 0.6, w - 9.0), "fill": fill, "print": "grain"});
            let longest =
                format!("{:.*}{unit}", self.spec.decimals.unwrap_or(0) as usize, value).chars().count() as f32;
            let size = (h * 0.66).min(w * 0.8 / (longest * self.style.display.digit)).clamp(40.0, 120.0);
            let number = with(
                self.pen.number(&id, value, self.spec.decimals.unwrap_or(0), size, &later(at, 0.2)),
                json!({"suffix": unit, "color": ink, "place": "left", "x": 26}),
            );
            let strip = with(
                group(w, h, vec![paper, clean(number)]),
                json!({"enter": {"preset": "wipe", "at": at, "dur": 0.55, "ease": "swift"}}),
            );
            out.push(with(group(w, h, vec![strip]), json!({"x": room.pad[3], "y": y - h / 2.0, "rotation": boil(if i % 2 == 0 { -0.9 } else { 0.8 }, 0.7, i)})));
            let words = self.pen.words(
                &format!("item{}", i + 1),
                &item.text,
                self.style.display,
                (deep * 0.16).clamp(44.0, 66.0),
                1,
                at,
            );
            out.push(with(
                stack(0.0, vec![words]),
                json!({"x": room.pad[3] + 8.0, "y": y - h / 2.0 - (deep * 0.16).clamp(44.0, 66.0) - 6.0}),
            ));
            if let Some(icon) = &item.icon {
                let s = (h * 1.5).min(deep * 0.82);
                let actor =
                    Actor { icon, other: item.with.as_deref(), act: item.act, size: s * 0.9, at: &later(at, 0.45) };
                let x = (room.pad[3] + w - s * 0.2).min(room.w - room.pad[1] * 0.5 - s * 0.5);
                out.push(self.laid(
                    with(play(&self.pen, &actor, &self.colors.second), json!({"place": "center"})),
                    x,
                    y - h * 0.32,
                    s,
                    s,
                    5.0,
                    &later(at, 0.45),
                    i + 11,
                ));
            }
        }
        out
    }
}

/// `node` without its empty fields.
fn clean(mut node: Value) -> Value {
    if let Some(fields) = node.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    node
}
