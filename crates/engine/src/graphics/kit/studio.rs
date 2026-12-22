//! The studio look: a built set around who speaks, with a wall of blocks, thick lettering, solid things that act and a
//! lamp that comes on with the first word. It is made as a scene's `three` (`crate::graphics::three`).
//!
//! Units are the scene's: the shorter side of the picture is 10 of them where the wall's front is.

use serde_json::{Value, json};

use super::actor::{Act, chance, usual};
use super::collage::broken;
use super::kinds::Drawn;
use super::nodes::later;
use super::{Item, Kind, Side};
use crate::graphics::icons;

/// How far the wall stands back, and the front of what is mounted on it.
const WALL: f32 = -1.7;
const PLATE: f32 = -1.0;
/// How far down a title over a head reaches on a vertical picture, and how much nearer than the wall it hangs.
const OVER_HEAD: f32 = 3.95;
const FORWARD: f32 = 1.75;

/// What the set shows at one place.
struct Prop<'a> {
    icon: &'a str,
    with: Option<&'a str>,
    act: Option<Act>,
    at: String,
    /// Its middle and size.
    x: f32,
    y: f32,
    size: f32,
    no: bool,
}

impl Drawn<'_> {
    /// The set for a picture `wide` u by `high` u, in units.
    pub fn studio(&self, vertical: bool) -> Result<Value, String> {
        let (w, h): (f32, f32) = if vertical { (10.0, 17.78) } else { (17.78, 10.0) };
        let spec = self.spec;
        // On a vertical picture the counter is up before who speaks moves down behind it.
        let begin = self.times.wait + if vertical { 0.3 } else { 0.0 };
        let c = self.colors;
        let left = spec.side.unwrap_or_default() == Side::Left;
        // Beside who speaks on a wide picture, over and around them on a vertical one.
        let (bx, by, bw) = if vertical { (0.0, 6.5, 8.9) } else { (if left { -4.25 } else { 4.25 }, 3.2, 7.9) };
        let mut objects = self.wall(w, h, begin);
        // Who speaks, lit by the lamps: lower on a vertical picture, so the words have room over their head.
        let come = format!("inOut({begin:.2}, 0.8)");
        let (down, scale) = if vertical {
            ("0".to_owned(), "1".to_owned())
        } else {
            (format!("-0.4*{come}"), format!("1-0.08*{come}"))
        };
        objects.push(json!({"type": "person", "light": 0.38, "position": [0, down, 0.2], "scale": scale}));
        let mut lit = vec![format!("{:.2}", begin + 0.55)];
        match spec.kind {
            Kind::Number => {
                let value = spec.value.ok_or("a number needs \"value\"")?;
                let digits = format!("{:.*}", spec.decimals.unwrap_or(0) as usize, value.abs()).len() as f32 + 0.3;
                let size = (bw * 0.92 / (digits * 0.8)).min(if vertical { 2.3 } else { 3.0 });
                let y = if vertical { by - 0.4 } else { -0.3 };
                if let Some(title) = &spec.title {
                    objects.extend(self.board(
                        "title",
                        title,
                        bx,
                        y + size * 0.56 + 0.62,
                        bw,
                        0.72,
                        &format!("{:.2}", begin + 0.4),
                        &c.ink,
                    ));
                }
                objects.extend(self.plank(bx, y, bw, size * 1.12, begin + 0.25));
                let at = &self.times.at;
                let unit = spec.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
                let small = size * 0.42;
                objects.push(json!({"type": "text", "id": "value", "value": value, "decimals": spec.decimals.unwrap_or(0), "separator": " ", "text": "0",
                    "font": "Archivo Expanded", "weight": 850, "size": size, "depth": size * 0.2, "position": [bx, y, PLATE + 0.35], "color": c.accent, "sideColor": c.side,
                    "roughness": 0.35, "clearcoat": 0.6, "scale": format!("outBack({at}, 0.5)")}));
                let under: Vec<String> = [Some(unit.trim().to_owned()).filter(|u| !u.is_empty()), spec.note.clone()]
                    .into_iter()
                    .flatten()
                    .collect();
                if !under.is_empty() {
                    // Beside its picture when there is one.
                    let (x, w) =
                        if spec.icon.is_some() && !vertical { (bx - bw * 0.21, bw * 0.56) } else { (bx, bw * 0.8) };
                    let lines = if w < bw * 0.6 && under.join(" ").chars().count() > 11 {
                        under
                    } else {
                        vec![under.join(" ")]
                    };
                    for (k, line) in lines.iter().enumerate() {
                        let id = if k + 1 == lines.len() && spec.note.is_some() { "note" } else { "unit" };
                        let down = y - size * 0.56 - small * (0.95 + 1.75 * k as f32);
                        objects.extend(self.board(
                            id,
                            line,
                            x,
                            down,
                            w,
                            small,
                            &later(at, 0.2 + 0.15 * k as f64),
                            &c.ink,
                        ));
                    }
                }
                if let Some(icon) = &spec.icon {
                    let (x, iy) = if vertical { (3.55, 1.5) } else { (bx + bw * 0.3, y - size * 0.56 - 1.72) };
                    let prop = Prop {
                        icon,
                        with: spec.with.as_deref(),
                        act: spec.act,
                        at: format!("{:.2}", begin + 0.7),
                        x,
                        y: iy,
                        size: 3.0,
                        no: false,
                    };
                    objects.extend(self.prop(&prop, 0));
                }
                lit.push(at.clone());
            }
            Kind::Compare => objects.extend(self.bars(bx, bw, vertical, h, begin)?),
            Kind::Share => objects.extend(self.people(bx, bw, vertical, begin)?),
            _ => {
                let title = spec.title.as_deref();
                let mut y = by;
                if let Some(title) = title {
                    let at = if matches!(spec.kind, Kind::Title | Kind::Quote) {
                        self.times.at.clone()
                    } else {
                        format!("{:.2}", begin + 0.4)
                    };
                    let room = match (vertical, spec.kind, spec.items.len()) {
                        (true, _, _) => 3.2,
                        (_, Kind::Quote, _) => 5.6,
                        (_, _, 0) => 4.4,
                        (_, _, 1..=2) => 3.0,
                        _ => 1.6,
                    };
                    let from = objects.len();
                    y = self.billboard(title, bx, if vertical { 7.7 } else { 4.5 }, bw, room, &at, &mut objects);
                    if vertical {
                        // Hung before the head, over where the footage cuts its top off.
                        let down = (y - OVER_HEAD).clamp(0.0, 1.2);
                        for part in &mut objects[from..] {
                            part["position"][1] = json!(part["position"][1].as_f64().unwrap_or(0.0) - f64::from(down));
                            part["position"][2] = match &part["position"][2] {
                                Value::String(z) => json!(format!("{z} + {FORWARD}")),
                                z => json!(z.as_f64().unwrap_or(0.0) + f64::from(FORWARD)),
                            };
                        }
                        y -= down;
                    }
                    if let Some(note) = &spec.note {
                        let come = later(&self.times.at, 0.5);
                        // On a vertical picture the head is under the title, so the note stands beside it.
                        let (x, down, w, most) =
                            if vertical { (-3.2, 2.2, 2.9, 0.5) } else { (bx, y - 0.55, bw, 0.62) };
                        let mut board = self.board("note", note, x, down, w, most, &come, &c.ink);
                        if vertical {
                            for part in &mut board {
                                part["position"][2] = json!(part["position"][2].as_f64().unwrap_or(0.0) + 1.5);
                            }
                        } else {
                            y -= 1.15;
                        }
                        objects.extend(board);
                    }
                }
                let props = self.props(bx, bw, y, vertical, title.is_some());
                for (i, prop) in props.iter().enumerate() {
                    objects.extend(self.prop(prop, i));
                    let item = spec.items.get(i);
                    if let Some(text) = item.map(|i| i.text.as_str()).filter(|t| !t.is_empty()) {
                        let id = format!("item{}", i + 1);
                        if vertical {
                            objects.extend(self.board(
                                &id,
                                text,
                                prop.x.signum() * 3.3,
                                prop.y - prop.size * 0.5 - 0.36,
                                2.5,
                                0.52,
                                &later(&prop.at, 0.12),
                                &c.ink,
                            ));
                            // In front of the hair and the shoulders, so it reads whole.
                            let last = objects.len() - 2;
                            for part in &mut objects[last..] {
                                part["position"][2] = json!(part["position"][2].as_f64().unwrap_or(0.0) + 1.75);
                            }
                        } else {
                            let wide = bw - prop.size - 0.5;
                            objects.extend(self.sign_of(
                                &id,
                                text,
                                prop.x + prop.size * 0.5 + 0.35 + wide / 2.0,
                                prop.y,
                                wide,
                                (prop.size * 0.62).min(1.1),
                                &later(&prop.at, 0.12),
                                &c.accent,
                            ));
                        }
                    }
                }
                if !matches!(spec.kind, Kind::Title | Kind::Quote) {
                    lit.extend(props.first().map(|p| p.at.clone()));
                }
            }
        }
        // The side of the picture they are on, as a print on the wall, until they are cut out of it.
        let uncut = match (vertical, left) {
            (true, _) => [0.2, 0.26, 0.8, 1.0],
            (_, true) => [0.5, 0.05, 0.97, 0.95],
            _ => [0.03, 0.05, 0.5, 0.95],
        };
        Ok(json!({
            "uncut": uncut,
            "background": c.edge,
            "opacity": format!("out({begin:.2}, 0.45) * (1 - in(end-0.45, 0.45))"),
            "camera": {"position": [format!("0.45*sin((t-{begin:.2})*0.35)*step({begin:.2}, t)"), format!("0.2*sin((t-{begin:.2})*0.27)*step({begin:.2}, t)"),
                format!("18.66 - 1.2*sin(pi*linear({begin:.2}, 0.9)) - 0.05*max(0, t-{begin:.2})")]},
            "env": {"top": c.sun, "side": c.ground, "bottom": c.floor, "footage": 0.2, "intensity": format!("0.42 + 0.2*out({}, 0.25)", lit[lit.len() - 1])},
            "lights": self.lamps(w, h, vertical, &lit[lit.len() - 1]),
            "objects": objects
        }))
    }

    /// Blocks of uneven width laid in courses, no two of quite the same shade or depth, with bolts, vents and a switch
    /// among them.
    fn wall(&self, w: f32, h: f32, begin: f64) -> Vec<Value> {
        let c = self.colors;
        let (rows, columns) = ((h / 1.45).round() as usize + 1, (w / 3.1).round() as usize + 1);
        let tiles = json!({"tiles": [w + 3.5, h + 2.5], "rows": rows, "columns": columns, "gap": 0.1, "uneven": 0.6});
        let come = format!("5*(1-out({begin:.2} + 0.5*rnd(1), 0.7))");
        let late = format!("out({:.2} + 0.3*rnd(6), 0.3)", begin + 0.85);
        let front = WALL + 0.02;
        let bolt = |sx: f32, sy: f32| {
            json!({"type": "sphere", "points": tiles, "if": "rnd(4) < 0.34", "radius": 0.06, "scale": late, "color": "#C9A45C", "metalness": 0.95, "roughness": 0.28,
                "position": [format!("px + {sx}*(pw/2-0.17)"), format!("py + {sy}*(ph/2-0.17)"), front]})
        };
        let mut out = vec![
            json!({"type": "box", "size": [w + 8.0, h + 6.0, 0.2], "position": [0, 0, WALL - 0.95], "color": c.floor, "roughness": 0.9}),
            json!({"type": "box", "points": tiles, "size": ["pw", "ph", 0.8], "radius": 0.1, "bevel": 0.08, "vary": 0.75, "color": c.ground, "roughness": 0.48, "clearcoat": 0.35, "grain": 0.2,
                "position": ["px", "py", format!("{WALL} - 0.4 + 0.12*rnd(2) - {come}")]}),
        ];
        out.extend([bolt(-1.0, -1.0), bolt(1.0, -1.0), bolt(-1.0, 1.0), bolt(1.0, 1.0)]);
        out.push(json!({"type": "group", "points": tiles, "if": "rnd(4) > 0.74", "position": ["px + pw*0.18", "py", front], "scale": late,
            "children": [{"type": "box", "count": 5, "size": [0.95, 0.06, 0.06], "position": [0, "(i-2)*0.17", 0], "color": c.floor, "roughness": 0.8}]}));
        out.push(json!({"type": "group", "points": tiles, "if": "rnd(4) > 0.5 && rnd(4) < 0.56", "position": ["px - pw*0.2", "py", front], "scale": late, "children": [
            {"type": "box", "size": [0.36, 0.54, 0.08], "radius": 0.05, "color": c.sun, "roughness": 0.4},
            {"type": "box", "size": [0.12, 0.22, 0.12], "position": [0, 0, 0.07], "rotation": [-16, 0, 0], "color": "#F4EFE6", "roughness": 0.3}]}));
        out
    }

    fn lamps(&self, w: f32, h: f32, vertical: bool, on: &str) -> Value {
        let c = self.colors;
        let top = h / 2.0;
        let x = if vertical { 0.0 } else { w * 0.1 };
        json!([
            {"type": "directional", "position": [-6, 8, 9], "color": "#FFF1DC", "intensity": format!("0.75 - 0.25*out({on}, 0.25)"), "soft": 2.2},
            {"type": "spot", "position": [x, top + 1.2, 5.0], "target": [x * 0.4, if vertical { 1.5 } else { -0.5 }, WALL], "angle": if vertical { 44 } else { 58 }, "color": "#FFE0AE",
                "intensity": format!("2.0*spring({on}, 0.4)"), "haze": 0.18, "soft": 0.5},
            {"type": "directional", "position": [9, -2, 3], "color": c.second, "intensity": 0.5, "soft": 3}
        ])
    }

    /// A thick board that comes out of the wall.
    fn plank(&self, x: f32, y: f32, w: f32, h: f32, at: f64) -> Vec<Value> {
        vec![
            json!({"type": "box", "size": [w, h, 0.55], "radius": 0.1, "bevel": 0.08, "color": self.colors.near, "roughness": 0.45, "clearcoat": 0.4, "grain": 0.25,
            "position": [x, y, format!("{} - 2.4*(1-outBack({at:.2}, 0.55))", PLATE - 0.12)]}),
        ]
    }

    /// Words on a board as wide as the room it has, so boards under each other line up.
    #[allow(clippy::too_many_arguments)]
    fn sign_of(&self, id: &str, text: &str, x: f32, y: f32, w: f32, most: f32, at: &str, color: &str) -> Vec<Value> {
        let mut out = self.board(id, text, x, y, w, most, at, color);
        out[0]["size"] = json!([w, most * 1.5, 0.4]);
        out
    }

    /// Words on a board of their own, letter by letter.
    #[allow(clippy::too_many_arguments)]
    fn board(&self, id: &str, text: &str, x: f32, y: f32, w: f32, most: f32, at: &str, color: &str) -> Vec<Value> {
        let text = text.replace('*', "");
        let set = lettered(&text, w * 0.9, most);
        let board = (set.longest * set.size * set.wide * 1.1 + set.size * 0.9).min(w);
        // A second line goes under the first, so the top edge stays where it was asked for.
        let high = set.size * (1.65 + 1.05 * (set.lines - 1) as f32);
        let y = y - (high - set.size * 1.65) / 2.0;
        vec![
            json!({"type": "box", "size": [board, high, 0.4], "radius": 0.09, "bevel": 0.07, "color": self.colors.near, "roughness": 0.5, "clearcoat": 0.3, "grain": 0.25,
                "position": [x, y, PLATE - 0.15], "scale": format!("outBack({}, 0.4)", later(at, -0.08))}),
            json!({"type": "text", "id": id, "text": text, "font": set.font, "weight": 850, "size": set.size, "depth": set.size * 0.2, "maxWidth": w * 0.95, "lineHeight": 1.05, "position": [x, y, PLATE + 0.16],
                "color": color, "sideColor": self.colors.side, "roughness": 0.35, "clearcoat": 0.5,
                "each": {"position": [0, format!("-0.5*(1-outBack({at}+i*0.02, 0.4))"), 0], "scale": format!("outBack({at}+i*0.02, 0.4)")}}),
        ]
    }

    /// The title in lines as wide as the board, each on a plank, in up to `room` under `top`; how far down the last ends.
    #[allow(clippy::too_many_arguments)]
    fn billboard(&self, title: &str, x: f32, top: f32, w: f32, room: f32, at: &str, out: &mut Vec<Value>) -> f32 {
        let title = title.replace('*', "").to_uppercase();
        let fitted = |most: usize| {
            let lines = broken(&title, most);
            let size = |line: &String| (w * 0.9 / (line.chars().count().max(3) as f32 * 0.79)).min(1.5);
            let sizes: Vec<f32> = lines.iter().map(size).collect();
            let gaps = 0.1 * lines.len() as f32;
            let k = ((room - gaps).max(0.3) / (sizes.iter().sum::<f32>() * 1.32)).min(1.0);
            (lines, sizes.into_iter().map(|s| s * k).collect::<Vec<f32>>())
        };
        let least = |(_, sizes): &(Vec<String>, Vec<f32>)| sizes.iter().copied().fold(f32::MAX, f32::min);
        let (lines, sizes) = (6..32)
            .map(fitted)
            .reduce(|a, b| if least(&b) > least(&a) + 0.02 { b } else { a })
            .expect("some widths are tried");
        let mut y = top;
        for (i, (line, size)) in lines.iter().zip(sizes).enumerate() {
            let come = later(at, i as f64 * 0.22);
            let high = size * 1.32;
            y -= high / 2.0;
            out.push(json!({"type": "box", "size": [w, high, 0.55], "radius": 0.1, "bevel": 0.08, "color": self.colors.near, "roughness": 0.45, "clearcoat": 0.4, "grain": 0.25,
                "position": [x, y, format!("{} - 2.4*(1-outBack({}, 0.5))", PLATE - 0.12, later(&come, -0.15))]}));
            out.push(json!({"type": "text", "id": if i == 0 { "title".to_owned() } else { format!("title{}", i + 1) }, "text": line, "font": "Archivo Expanded", "weight": 850, "size": size, "depth": size * 0.26,
                "position": [x, y, PLATE + 0.3], "color": if i % 2 == 0 { &self.colors.accent } else { &self.colors.second }, "sideColor": self.colors.side, "roughness": 0.35, "clearcoat": 0.6,
                "each": {"position": [0, 0, format!("-1.4*(1-outBack({come}+i*0.028, 0.45))")], "rotation": [format!("-70*(1-out({come}+i*0.028, 0.4))"), 0, 0], "scale": format!("0.001+outBack({come}+i*0.028, 0.45)")}}));
            y -= high / 2.0 + 0.1;
        }
        y
    }

    /// People on the wall, those the share is of lit up one by one, over the figure.
    fn people(&self, bx: f32, bw: f32, vertical: bool, begin: f64) -> Result<Vec<Value>, String> {
        let spec = self.spec;
        let value = spec.value.ok_or("a share needs \"value\", and \"of\" when it is not a percentage")?;
        let of = spec.of.unwrap_or(100.0);
        if !(1.0..=1e12).contains(&of) || !(0.0..=of).contains(&value) {
            return Err("a share's \"value\" is from 0 to \"of\"".into());
        }
        let (total, marked) = if of <= 12.0 && of.fract() == 0.0 {
            (of as usize, value.round() as usize)
        } else {
            (10, (value / of * 10.0).round() as usize)
        };
        let c = self.colors;
        let at = &self.times.at;
        let mut out = Vec::new();
        let mut top = if vertical { 7.7 } else { 4.5 };
        if let Some(title) = &spec.title {
            let room = if vertical { 1.3 } else { 1.9 };
            top = self.billboard(title, bx, top, bw, room, &format!("{:.2}", begin + 0.4), &mut out);
        }
        let floor = if vertical { 4.2 } else { -1.7 };
        let columns = if vertical || total > 8 { total.div_ceil(2).max(1) } else { total.min(4) };
        let rows = total.div_ceil(columns) as f32;
        let (across, down) = (bw / columns as f32, (top - floor) / rows);
        let size = across.min(down) * 0.98;
        for i in 0..total {
            let (x, y) = (
                bx + across * ((i % columns) as f32 - (columns as f32 - 1.0) / 2.0),
                top - down * ((i / columns) as f32 + 0.5),
            );
            let come = format!("{:.2}", begin + 0.6 + i as f64 * 0.05);
            let hop = later(at, i as f64 * 0.09);
            let on = i < marked;
            let name = spec.icon.as_deref().unwrap_or("person");
            let stands = |color: &str| self.solid(name, size, color, i, (x, y));
            let body = if on {
                json!([{"type": "group", "scale": format!("1-step({hop}, t)"), "children": [stands(&c.faint)]},
                    {"type": "group", "scale": format!("step({hop}, t)"), "children": [stands(&c.accent)]}])
            } else {
                json!([stands(&c.faint)])
            };
            let jump = if on { format!("{:.2}*sin(pi*linear({hop}, 0.35))", size * 0.3) } else { "0".into() };
            out.push(json!({"type": "group", "position": [x, format!("{y:.2} + {jump}"), PLATE + 0.3], "scale": format!("0.001+outBack({come}, 0.4)"), "children": body}));
            out.push(json!({"type": "box", "size": [across * 0.9, 0.16, 0.9], "radius": 0.05, "color": c.near, "roughness": 0.5, "position": [x, y - size * 0.5, PLATE + 0.1], "scale": format!("0.001+outBack({come}, 0.4)")}));
        }
        let unit = spec.unit.clone().unwrap_or(if spec.of.is_none() { "%".into() } else { format!("/ {of}") });
        let (x, y, w, size) = if vertical { (-3.2, 2.4, 2.9, 1.1) } else { (bx, -2.75, bw, 1.35) };
        let digits = format!("{:.*} {unit}", spec.decimals.unwrap_or(0) as usize, value).chars().count() as f32;
        let size = (w * 0.9 / (digits * 0.62)).min(size);
        let front = if vertical { 1.5 } else { 0.0 };
        out.push(json!({"type": "box", "size": [w, size * 1.45, 0.5], "radius": 0.1, "bevel": 0.08, "color": c.near, "roughness": 0.45, "clearcoat": 0.4, "grain": 0.25, "position": [x, y, PLATE - 0.12 + front], "scale": format!("0.001+outBack({}, 0.4)", later(at, -0.1))}));
        out.push(json!({"type": "text", "id": "value", "value": value, "decimals": spec.decimals.unwrap_or(0), "separator": " ", "suffix": format!(" {unit}"), "text": "0", "font": "Archivo", "weight": 850, "size": size, "depth": size * 0.2,
            "position": [x, y, PLATE + 0.3 + front], "color": c.accent, "sideColor": c.side, "roughness": 0.35, "clearcoat": 0.6, "scale": format!("0.001+outBack({at}, 0.5)")}));
        if let Some(note) = &spec.note {
            let (x, y, w) = if vertical { (3.2, 2.4, 2.9) } else { (bx, y - size * 0.72 - 0.6, bw) };
            let mut board = self.board("note", note, x, y, w, 0.62, &later(at, 0.3), &c.ink);
            for part in &mut board {
                part["position"][2] = json!(part["position"][2].as_f64().unwrap_or(0.0) + f64::from(front));
            }
            out.extend(board);
        }
        Ok(out)
    }

    fn props(&self, bx: f32, bw: f32, below: f32, vertical: bool, titled: bool) -> Vec<Prop<'_>> {
        let spec = self.spec;
        let marks = (spec.kind == Kind::Quote).then_some("quotes");
        let picture = spec.icon.as_deref().or(marks);
        let own = picture.map(|icon| Item { icon: Some(icon.to_owned()), ..Default::default() });
        if spec.items.is_empty() {
            return own
                .iter()
                .map(|_| Prop {
                    icon: picture.unwrap_or("star"),
                    with: spec.with.as_deref(),
                    act: spec.act,
                    at: format!("{:.2}", self.times.wait + 0.7),
                    x: if vertical { 3.55 } else { bx },
                    y: if vertical { 1.9 } else { (below - 4.7) / 2.0 - 0.05 },
                    size: if vertical { 2.6 } else { (below + 4.5).clamp(1.4, 3.6) },
                    no: false,
                })
                .collect();
        }
        let n = spec.items.len();
        let worded = spec.items.iter().any(|i| !i.text.is_empty());
        let floor = -4.6;
        spec.items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let (x, y, size) = if vertical {
                    // Down both sides of who speaks, clear of the face.
                    let row = (i / 2) as f32;
                    let side = if i % 2 == 0 { -1.0 } else { 1.0 };
                    let low = n > 2;
                    let size = match (worded, low) {
                        (true, true) => 1.65,
                        (true, false) => 2.05,
                        (false, _) => 2.2,
                    };
                    let pitch = size + if worded { 1.3 } else { 0.3 };
                    (side * 3.8, if titled { 2.9 } else { 4.8 } - row * pitch, size)
                } else if worded {
                    let high = ((below - floor) / n as f32).min(2.5);
                    let size = high * 0.92;
                    (bx - bw / 2.0 + size / 2.0, below - high * (i as f32 + 0.5), size)
                } else {
                    let columns = if n > 4 { 3 } else { 2 };
                    let cell = bw / columns as f32;
                    let rows = n.div_ceil(columns) as f32;
                    let high = ((below - floor) / rows).min(cell);
                    (
                        bx - bw / 2.0 + cell * ((i % columns) as f32 + 0.5),
                        below - high * ((i / columns) as f32 + 0.5),
                        high.min(cell) * 0.88,
                    )
                };
                Prop {
                    icon: item.icon.as_deref().unwrap_or("star"),
                    with: item.with.as_deref(),
                    act: item.act,
                    at: self.times.items[i].clone(),
                    x,
                    y,
                    size,
                    no: item.no,
                }
            })
            .collect()
    }

    /// A plate that springs out of the wall on its word, with the thing on it and what happens to it.
    fn prop(&self, p: &Prop, i: usize) -> Vec<Value> {
        let c = self.colors;
        let plate = [&c.second, &c.accent, &c.far, &c.sun][i % 4];
        let at = &p.at;
        let s = p.size;
        let mut inside = vec![
            json!({"type": "box", "size": [s, s * 0.92, 0.42], "radius": s * 0.09, "bevel": 0.08, "color": plate, "roughness": 0.4, "clearcoat": 0.5, "grain": 0.2}),
            json!({"type": "sphere", "count": 4, "radius": s * 0.026, "position": [format!("(mod(i,2)*2-1)*{:.3}", s * 0.43), format!("(floor(i/2)*2-1)*{:.3}", s * 0.39), 0.22], "color": "#E8C98B", "metalness": 0.9, "roughness": 0.25}),
        ];
        let looks = p.icon.to_lowercase().contains("eye");
        let mut thing = vec![self.solid(
            p.icon,
            s * 0.78,
            if looks {
                plate
            } else if std::ptr::eq(plate, &c.far) {
                &c.accent
            } else {
                "#FFF3DF"
            },
            i,
            (p.x, p.y),
        )];
        let mut scale = json!([1, 1, 1]);
        let mut turn = json!([0, 0, format!("3*sin(t*1.1+{i})")]);
        let t = |s: f64| later(at, s);
        let other = p.with;
        let piece = |name: &str, k: f32| self.solid(name, s * k, &c.second, i + 7, (p.x, p.y));
        match p.act {
            Some(Act::Fill | Act::Pile | Act::Rain | Act::Spill) => {
                let coin = other.map_or(usual(p.icon) == "coin-vertical", |o| o.contains("coin") || o.contains("money"));
                let (count, first, every) = (7usize, 0.6, 0.27);
                let start = format!("{}+i*{every}", t(first));
                let up = matches!(p.act, Some(Act::Spill));
                let (x, y, z) = if up {
                    (format!("(rnd(i,3)-0.5)*{:.2}*linear({start}, 1.1)", s * 3.0), format!("{:.2}*linear({start}, 1.1) - {:.2}*pow(linear({start}, 1.1), 2)", s * 2.6, s * 4.8), format!("0.6 + 1.6*linear({start}, 1.1)"))
                } else {
                    (format!("mix({:.2}, 0, linear({start}, 0.42)) + (rnd(i,3)-0.5)*{:.2}", s * 0.7, s * 0.2), format!("mix({:.2}, {:.2}, in({start}, 0.42)) + {:.2}*sin(pi*linear({start}, 0.42))", -s * 0.5, s * 0.1, s * 0.55), format!("mix(4.2, 0.5, linear({start}, 0.42))"))
                };
                let there = if up { format!("step({start}, t)*(1-step({start}+1.1, t))") } else { format!("step({start}, t)*(1-step({start}+0.42, t))") };
                let spin = [format!("90+300*linear({start}, 0.9)*rnd(i,4)"), format!("200*linear({start}, 0.9)*rnd(i,5)"), "0".to_owned()];
                let body = if coin {
                    json!({"type": "cylinder", "radius": s * 0.115, "height": s * 0.05, "color": "#FFC53D", "metalness": 0.35, "roughness": 0.25, "clearcoat": 0.8, "emissive": 0.22})
                } else {
                    let mut one = piece(other.unwrap_or(usual(p.icon)), 0.24);
                    one["position"] = json!([0, 0, 0]);
                    one
                };
                let mut pieces = json!({"type": "group", "count": count, "position": [x, y, z], "rotation": spin, "scale": there, "children": [body]});
                if !coin {
                    pieces["rotation"] = json!([0, 0, format!("160*linear({start}, 1)*(rnd(i,4)-0.5)")]);
                }
                thing.push(pieces);
                let hit = format!("max(0, 1-abs(mod(t-{}, {every})-0.07)/0.07)*step({}, t)*step(t, {})", t(first + 0.38), t(first + 0.38), t(first + 0.38 + every * count as f64));
                scale = json!([format!("1+0.07*{hit}"), format!("1-0.1*{hit}"), 1]);
            }
            Some(Act::Fly) => {
                let mut flying = piece(other.unwrap_or("airplane-tilt"), 0.5);
                flying["position"] = json!([format!("mix({:.2}, {:.2}, inOut({}, 1.6))", -s * 1.7, s * 1.7, t(0.4)), format!("{:.2}*sin(pi*linear({}, 1.6))", s * 0.55, t(0.4)), 1.5]);
                flying["rotation"] = json!([format!("30*sin(t*3)"), 0, format!("30 - 60*linear({}, 1.6)", t(0.4))]);
                flying["scale"] = json!(format!("step({}, t)*(1-step({}, t))", t(0.4), t(2.0)));
                thing.push(flying);
            }
            Some(Act::Hit) => {
                let mut flying = piece(other.unwrap_or("lightning"), 0.55);
                flying["position"] = json!([format!("mix({:.2}, 0, in({}, 0.3)) - {:.2}*out({}, 0.5)", -s * 2.0, t(0.45), s * 0.9, t(0.75)), 0, 1.0]);
                flying["scale"] = json!(format!("step({}, t)*(1-out({}, 0.3))", t(0.45), t(1.1)));
                thing.push(flying);
                turn = json!([0, format!("26*sin((t-{})*26)*exp(-(t-{})*4)*step({}, t)", t(0.74), t(0.74), t(0.74)), 0]);
            }
            Some(Act::Grow) => scale = json!(format!("0.45 + 0.55*(outBack({}, 0.3)+outBack({}, 0.3)+outBack({}, 0.3))/3", t(0.6), t(1.0), t(1.4))),
            Some(Act::Shrink) => scale = json!(format!("1 - 0.55*(outBack({}, 0.3)+outBack({}, 0.3)+outBack({}, 0.3))/3", t(0.6), t(1.0), t(1.4))),
            Some(Act::Shine) => thing.push(json!({"type": "group", "position": [0, 0, 0.3], "rotation": [0, 0, "t*22"], "scale": format!("outBack({}, 0.5)", t(0.4)),
                "children": [{"type": "box", "count": 10, "size": [s * 0.05, s * 0.2, 0.08], "position": [format!("{:.2}*cos(i*tau/10)", s * 0.47), format!("{:.2}*sin(i*tau/10)", s * 0.47), 0], "rotation": [0, 0, "i*36-90"], "color": "#FFE9B0", "emissive": 1.6}]})),
            Some(Act::Watch) => {
                for (k, x) in [-0.62f32, 0.62].into_iter().enumerate() {
                    let mut one = self.solid("eyes", s * 0.38, &c.accent, i + k, (p.x + x * s, p.y));
                    one["position"] = json!([x * s * 0.62, s * 0.62, 0.9]);
                    one["scale"] = json!(format!("outBack({}, 0.45)", t(0.4 + k as f64 * 0.15)));
                    thing.push(one);
                }
            }
            Some(Act::Cut) => {
                let mut blade = piece(other.unwrap_or("scissors"), 0.7);
                let cut = t(0.55);
                blade["position"] = json!([format!("{:.2}*linear({cut}, 0.45) - {:.2}", s * 1.5, s * 0.95), format!("{:.2} - {:.2}*linear({cut}, 0.45)", s * 0.75, s * 0.75), 1.1]);
                blade["rotation"] = json!([0, 0, -30]);
                blade["scale"] = json!(format!("step({cut}, t)*(1-step({cut}+0.5, t))"));
                thing.push(blade);
            }
            None => {}
        }
        inside.push(
            json!({"type": "group", "position": [0, 0, 0.42], "scale": scale, "rotation": turn, "children": thing}),
        );
        // Crossed out or cut loose, it drops from three of its bolts and hangs from the last.
        let falls = p.no || p.act == Some(Act::Cut);
        let swing = t(0.95);
        let hang = if falls {
            format!("-{}*spring({swing}, 0.9)", if p.x.abs() > 3.0 && s < 2.2 { 13 } else { 34 })
        } else {
            "0".into()
        };
        let corner = (s * 0.43, s * 0.39);
        let moved: Vec<Value> =
            vec![json!({"type": "group", "position": [corner.0, -corner.1, 0], "children": inside})];
        vec![
            json!({"type": "group", "position": [p.x - corner.0, p.y + corner.1, format!("{} - 2.6*(1-outBack({at}, 0.5))", PLATE)], "rotation": [format!("-60*(1-out({at}, 0.45))"), 0, hang],
            "scale": format!("0.001 + out({}, 0.12)", later(at, -0.02)), "children": moved}),
        ]
    }

    /// The thing `name` says as a solid body `size` wide, about 0.
    fn solid(&self, name: &str, size: f32, color: &str, i: usize, at: (f32, f32)) -> Value {
        let lower = name.to_lowercase();
        let has = |w: &str| lower.split(|c: char| !c.is_alphanumeric()).any(|part| part == w);
        if has("eye") || has("eyes") {
            return self.eyes(size, color, i, at);
        }
        if ["person", "man", "woman", "people", "user", "users"].into_iter().any(has) {
            return self.pawn(size, color, i, &lower, at);
        }
        let Ok(icon) = icons::find(name) else {
            return json!({"type": "sphere", "radius": size * 0.4, "color": color});
        };
        let mut parts = Vec::new();
        for (d, depth, z, color, rough) in
            [(icon.area, 0.17, 0.0, color, 0.35), (icon.outline, 0.24, 0.0, self.colors.floor.as_str(), 0.5)]
        {
            let Ok(path) = kurbo::BezPath::from_svg(d) else { continue };
            let b = kurbo::Shape::bounding_box(&path);
            let k = size / icons::SIDE;
            let across = b.width().max(b.height()) as f32 * k;
            if across <= 0.0 {
                continue;
            }
            let (x, y) = ((b.center().x as f32 - icons::SIDE / 2.0) * k, (icons::SIDE / 2.0 - b.center().y as f32) * k);
            parts.push(json!({"type": "extrude", "d": d, "size": across, "depth": size * depth, "bevel": size * 0.018, "position": [x, y, z], "color": color, "roughness": rough, "clearcoat": 0.6}));
        }
        json!({"type": "group", "children": parts})
    }

    /// A pair of eyes that open, look about and turn to who speaks; each pair blinks when it likes.
    fn eyes(&self, size: f32, color: &str, i: usize, (x, y): (f32, f32)) -> Value {
        let r = size * 0.27;
        let iris = ["#6B4BC2", "#2F8F6B", "#C2702E", "#2C6FC2"][i % 4];
        let own = chance(i, 71) * 3.0;
        // Towards the middle of the picture, with a glance aside now and then.
        let (ry, rx) = ((-x / 6.0).atan().to_degrees() * 0.9, ((y - 1.0) / 7.0).atan().to_degrees());
        let glance = format!("step(0.86, fract(t*0.21+{own:.2}))");
        let shut = format!("max(0, 1-abs(mod(t+{own:.2}, 3.3)-0.1)/0.1)");
        // One pair stares, another can hardly believe it.
        let open = [-46.0, -26.0, -52.0, -34.0][i % 4];
        let lid: Vec<[f32; 2]> = (0..=8)
            .map(|k| {
                let a = k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
                [r * 1.07 * a.sin(), r * 1.07 * a.cos()]
            })
            .collect();
        let eye = |side: f32| {
            json!({"type": "group", "position": [side * r * 1.12, 0, 0], "children": [
                {"type": "group", "rotation": [format!("{rx:.1} - 14*{glance}"), format!("{ry:.1} + {:.0}*{glance}", 40.0 * side.signum() * if i % 2 == 0 { 1.0 } else { -1.0 }), 0], "children": [
                    {"type": "sphere", "radius": r, "color": "#FBF6EC", "roughness": 0.18, "clearcoat": 1},
                    {"type": "sphere", "radius": r * 0.56, "position": [0, 0, r * 0.53], "color": iris, "roughness": 0.25, "clearcoat": 1},
                    {"type": "sphere", "radius": r * 0.3, "position": [0, 0, r * 0.86], "color": "#120D10", "roughness": 0.12, "clearcoat": 1}]},
                {"type": "lathe", "path": lid, "rotation": [format!("mix({open:.0}, 66, {shut})"), 0, 0], "color": color, "roughness": 0.45},
                {"type": "lathe", "path": lid, "rotation": [format!("mix(228, 150, {shut})"), 0, 0], "color": color, "roughness": 0.45},
                {"type": "capsule", "radius": r * 0.12, "height": r * 1.3, "position": [0, format!("{:.2} - {:.2}*{shut}", r * 1.32, r * 0.3), r * 0.5], "rotation": [0, 0, 90.0 + side * if i % 3 == 0 { 14.0 } else { -10.0 }], "color": self.colors.floor}
            ]})
        };
        json!({"type": "group", "children": [eye(-1.0), eye(1.0)]})
    }

    /// Somebody as a turned figure with eyes, brows and a mood.
    fn pawn(&self, size: f32, color: &str, i: usize, said: &str, (x, _): (f32, f32)) -> Value {
        let has = |w: &str| said.split(|c: char| !c.is_alphanumeric()).any(|part| part == w);
        let k = size;
        let turn = if has("left") {
            -38.0
        } else if has("right") {
            38.0
        } else {
            (-x / 6.0).atan().to_degrees()
        };
        let body: Vec<[f32; 2]> = [
            [0.0, 0.12],
            [0.1, 0.1],
            [0.17, 0.02],
            [0.2, -0.14],
            [0.27, -0.34],
            [0.32, -0.45],
            [0.3, -0.5],
            [0.0, -0.5],
        ]
        .map(|[r, y]: [f32; 2]| [r * k, y * k])
        .to_vec();
        let brow = if has("worried") || has("sad") {
            18.0
        } else if has("angry") {
            -20.0
        } else {
            0.0
        };
        let shut = format!("max(0, 1-abs(mod(t+{:.2}, 3.1)-0.09)/0.09)", chance(i, 81) * 3.0);
        let lids = if has("asleep") { "0.12".to_owned() } else { format!("1-0.9*{shut}") };
        let grin = if has("happy") {
            -0.05
        } else if has("sad") || has("worried") {
            0.045
        } else {
            0.0
        };
        let mouth: Vec<[f32; 3]> = [-1.0f32, -0.5, 0.0, 0.5, 1.0]
            .map(|u| [u * 0.075 * k, (0.17 + grin * (1.0 - u * u)) * k, 0.215 * k])
            .to_vec();
        let mut children = vec![
            json!({"type": "lathe", "path": body, "color": color, "roughness": 0.35, "clearcoat": 0.8}),
            json!({"type": "sphere", "radius": 0.24 * k, "position": [0, 0.26 * k, 0], "color": color, "roughness": 0.35, "clearcoat": 0.8}),
            json!({"type": "tube", "path": mouth, "radius": 0.013 * k, "color": "#1A1214"}),
        ];
        if has("woman") {
            children.push(json!({"type": "sphere", "radius": 0.27 * k, "position": [0, 0.3 * k, -0.07 * k], "color": self.colors.floor, "roughness": 0.5}));
            children.push(json!({"type": "capsule", "count": 2, "radius": 0.075 * k, "height": 0.2 * k, "position": [format!("(i*2-1)*{:.3}", 0.23 * k), 0.14 * k, -0.04 * k], "color": self.colors.floor, "roughness": 0.5}));
        }
        for side in [-1.0f32, 1.0] {
            children.push(json!({"type": "group", "position": [side * 0.088 * k, 0.3 * k, 0.195 * k], "scale": [1, lids, 1], "children": [
                {"type": "sphere", "radius": 0.066 * k, "color": "#FBF6EC", "roughness": 0.2, "clearcoat": 1},
                {"type": "sphere", "radius": 0.034 * k, "position": [0, if has("up") { 0.02 } else if has("down") { -0.02 } else { 0.0 } * k, 0.044 * k], "color": "#120D10", "roughness": 0.15, "clearcoat": 1}]}));
            children.push(json!({"type": "capsule", "radius": 0.014 * k, "height": 0.08 * k, "position": [side * 0.09 * k, 0.4 * k, 0.215 * k], "rotation": [0, 0, 90.0 + side * brow], "color": "#1A1214"}));
        }
        json!({"type": "group", "position": [0, 0.04 * k, 0], "rotation": [0, format!("{turn:.0} + 7*sin(t*0.8+{i})"), format!("2.5*sin(t*1.3+{i})")], "children": children})
    }

    /// Columns that rise from below the picture, as high as their values.
    fn bars(&self, bx: f32, bw: f32, vertical: bool, h: f32, begin: f64) -> Result<Vec<Value>, String> {
        let items = &self.spec.items;
        if items.len() < 2 || items.iter().any(|i| i.value.is_none_or(|v| v < 0.0)) {
            return Err("a comparison needs two items or more, each with a \"value\" of 0 or more".into());
        }
        if vertical && items.len() > 2 {
            return Ok(self.tracks(bx, bw, begin));
        }
        let c = self.colors;
        let best = items.iter().filter_map(|i| i.value).fold(0.0f64, f64::max).max(1e-9);
        let n = items.len() as f32;
        let foot = if vertical { -2.0 } else { -h / 2.0 };
        let mut out = Vec::new();
        let mut top = if vertical { 5.2 } else { 3.6 };
        if let Some(title) = &self.spec.title {
            let mut lines = Vec::new();
            let end = self.billboard(
                title,
                bx,
                if vertical { 7.7 } else { 4.5 },
                bw,
                if vertical { 1.6 } else { 1.3 },
                &format!("{:.2}", begin + 0.4),
                &mut lines,
            );
            out.extend(lines);
            top = end;
        }
        // On a vertical picture the two stand at the sides of the head, and what is on them hangs before the hair.
        let (each, spread) = if vertical { (2.1, 14.2) } else { (bw / n * 0.92, bw) };
        let before = if vertical { 0.75 } else { 0.0 };
        let top = if vertical { top.min(5.2) } else { top };
        let most = top - foot - if items.iter().any(|i| i.icon.is_some()) { 2.3 } else { 0.9 };
        let unit = self.spec.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let value = item.value.unwrap_or(0.0);
            let high = most * (value / best) as f32;
            let x = bx - spread / 2.0 + spread / n * (i as f32 + 0.5);
            let first = value >= best - 1e-9;
            let grow = format!("inOut({}, 0.9)", later(at, -0.1));
            let color = if first { &c.accent } else { &c.second };
            out.push(json!({"type": "group", "position": [x, foot, PLATE + 0.55], "children": [
                {"type": "group", "scale": [1, format!("0.001+{grow}"), 1], "children": [{"type": "box", "size": [each, high, 1.1], "radius": 0.08, "bevel": 0.07, "position": [0, high / 2.0, 0], "color": color, "roughness": 0.4, "clearcoat": 0.6, "grain": 0.2}]},
                {"type": "group", "position": [0, format!("{high:.2}*{grow}"), 0], "children": item.icon.as_deref().map(|icon| {
                    let mut stands = self.solid(icon, 1.7, if first { &c.second } else { &c.accent }, i, (x, 0.0));
                    let lift = if icon.contains("person") || icon.contains("man") { 0.86 } else { 0.95 };
                    stands["position"] = json!([0, format!("{lift} + 0.5*(1-outBack({}, 0.5))", later(at, 0.6)), 0]);
                    stands["scale"] = json!(format!("0.001+outBack({}, 0.5)", later(at, 0.55)));
                    vec![stands]
                }).unwrap_or_default()}]}));
            // The figure and whose it is on one dark board, so both read on a column of any colour.
            let digits = format!("{:.*}{unit}", self.spec.decimals.unwrap_or(0) as usize, value).chars().count() as f32;
            let plain = each * 0.86 / (digits * 0.66);
            let (size, cut) = if plain >= SMALLEST {
                (plain.min(1.0), "Archivo")
            } else {
                ((each * 0.88 / (digits * 0.49)).min(1.0), "Archivo Condensed")
            };
            let named = lettered(&item.text, each * 0.88, 0.72);
            let under = named.size * (1.25 + 1.05 * (named.lines - 1) as f32);
            let tall = size * 1.5 + if item.text.is_empty() { 0.0 } else { under };
            let middle = foot + high - 0.3 - tall / 2.0;
            let board = json!({"type": "box", "size": [each * 0.94, tall, 0.3], "radius": 0.09, "bevel": 0.07, "position": [x, middle, PLATE + 1.2 + before],
                "color": c.floor, "roughness": 0.5, "clearcoat": 0.4, "scale": format!("0.001+outBack({}, 0.4)", later(at, 0.4))});
            out.push(board);
            let line = middle + tall / 2.0 - size * 0.78;
            out.push(json!({"type": "text", "id": format!("value{}", i + 1), "value": value, "decimals": self.spec.decimals.unwrap_or(0), "separator": " ", "suffix": unit, "text": "0", "font": cut, "weight": 850, "size": size, "depth": size * 0.2,
                "position": [x, line, PLATE + 1.42 + before], "color": color, "scale": format!("0.001+outBack({}, 0.4)", later(at, 0.55)), "roughness": 0.4}));
            if !item.text.is_empty() {
                out.push(json!({"type": "text", "id": format!("item{}", i + 1), "text": item.text, "font": named.font, "weight": 750, "size": named.size, "depth": named.size * 0.16, "maxWidth": each * 0.94, "lineHeight": 1.05,
                    "position": [x, middle - tall / 2.0 + under / 2.0 + named.size * 0.15, PLATE + 1.4 + before], "color": "#FFF6E6", "scale": format!("0.001+outBack({}, 0.4)", later(at, 0.45)), "roughness": 0.4}));
            }
        }
        Ok(out)
    }

    /// Several values over a head: a board for each with its words and figure, and under them a strip as long as it is.
    fn tracks(&self, bx: f32, bw: f32, begin: f64) -> Vec<Value> {
        let c = self.colors;
        let items = &self.spec.items;
        let best = items.iter().filter_map(|i| i.value).fold(0.0f64, f64::max).max(1e-9);
        let unit = self.spec.unit.as_deref().map_or(String::new(), |u| format!(" {u}"));
        let decimals = self.spec.decimals.unwrap_or(0);
        let mut out = Vec::new();
        let mut top = 7.7;
        if let Some(title) = &self.spec.title {
            top = self.billboard(title, bx, top, bw, 1.15, &format!("{:.2}", begin + 0.4), &mut out);
        }
        let step = ((top - OVER_HEAD) / items.len() as f32).min(1.25);
        let high = step - 0.08;
        for (i, item) in items.iter().enumerate() {
            let at = &self.times.items[i];
            let value = item.value.unwrap_or(0.0);
            let color = if value >= best - 1e-9 { &c.accent } else { &c.second };
            let y = top - step * (i as f32 + 0.5);
            let figure = format!("{value:.*}{unit}", decimals as usize).chars().count() as f32;
            let said = item.text.chars().count() as f32;
            let wide = 0.46;
            let size = (high * 0.62).min(bw * 0.9 / ((figure + said + 2.0) * wide));
            let come = format!("0.001+outBack({}, 0.4)", later(at, -0.1));
            let line = y + high * 0.1;
            out.push(json!({"type": "box", "size": [bw, high, 0.4], "radius": 0.08, "bevel": 0.06, "position": [bx, y, PLATE + 0.05], "color": c.near, "roughness": 0.5, "clearcoat": 0.35, "grain": 0.25, "scale": come}));
            let long = bw * 0.94 * (value / best) as f32;
            let grow = format!("inOut({}, 0.9)", later(at, 0.05));
            out.push(json!({"type": "group", "position": [bx - bw * 0.47, y - high * 0.36, PLATE + 0.32], "scale": [format!("0.001+{grow}"), 1, 1], "children": [
                {"type": "box", "size": [long, high * 0.16, 0.16], "radius": 0.03, "bevel": 0.02, "position": [long / 2.0, 0, 0], "color": color, "roughness": 0.35, "clearcoat": 0.6}]}));
            let shown = format!("0.001+outBack({}, 0.4)", later(at, 0.1));
            let word = |x: f32| json!({"font": "Archivo Condensed", "weight": 800, "size": size, "depth": size * 0.16, "position": [x, line, PLATE + 0.32], "sideColor": c.side, "roughness": 0.4, "scale": shown});
            let mut number = word(bx + bw * 0.46 - figure * size * wide / 2.0);
            for (key, v) in [
                ("type", json!("text")),
                ("id", json!(format!("value{}", i + 1))),
                ("value", json!(value)),
                ("decimals", json!(decimals)),
                ("separator", json!(" ")),
                ("suffix", json!(unit)),
                ("text", json!("0")),
                ("color", json!(color)),
            ] {
                number[key] = v;
            }
            out.push(number);
            if !item.text.is_empty() {
                let mut words = word(bx - bw * 0.46 + said * size * wide / 2.0);
                for (key, v) in [
                    ("type", json!("text")),
                    ("id", json!(format!("item{}", i + 1))),
                    ("text", json!(item.text)),
                    ("color", json!("#FFF6E6")),
                ] {
                    words[key] = v;
                }
                out.push(words);
            }
        }
        // Before the head, as the title is.
        for part in &mut out {
            part["position"][2] = match &part["position"][2] {
                Value::String(z) => json!(format!("{z} + {FORWARD}")),
                z => json!(z.as_f64().unwrap_or(0.0) + f64::from(FORWARD)),
            };
        }
        out
    }
}

/// How words are set on a board: their size, how many lines they take and how wide a letter of their cut is.
struct Lettered {
    size: f32,
    lines: usize,
    longest: f32,
    wide: f32,
    font: &'static str,
}

/// Under this size, in units, words cannot be read on a phone.
const SMALLEST: f32 = 0.42;

/// `text` as large as it fits `w` units, up to `most`: on one line, else on two, else in a narrower cut.
fn lettered(text: &str, w: f32, most: f32) -> Lettered {
    let whole = text.chars().count().max(2) as f32;
    let halves = (1..=whole as usize)
        .map(|n| broken(text, n + 1))
        .filter(|lines| lines.len() == 2)
        .map(|lines| lines.iter().map(|l| l.chars().count()).max().unwrap_or(1) as f32)
        .fold(whole, f32::min);
    let set = |longest: f32, lines: usize, wide: f32, font: &'static str| Lettered {
        // A short word may be all wide letters, and one that does not fit its line would take the whole text down.
        size: (w / (longest * wide * if lines > 1 { 1.16 } else { 1.0 })).min(most),
        lines,
        longest,
        wide,
        font,
    };
    let tries = [
        set(whole, 1, 0.6, "Archivo"),
        set(halves, if halves < whole { 2 } else { 1 }, 0.6, "Archivo"),
        set(halves, if halves < whole { 2 } else { 1 }, 0.45, "Archivo Condensed"),
    ];
    let least = SMALLEST.min(most);
    let [one, two, narrow] = tries;
    if one.size >= least {
        one
    } else if two.size >= least {
        two
    } else {
        narrow
    }
}
