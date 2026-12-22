//! What happens to a picture: another falls into it, flies past it, cuts it in two. An agent names the act in a word;
//! the timing, the squash and the pieces are choreographed here.

use serde::Deserialize;
use serde_json::{Value, json};

use super::nodes::{Pen, group, later, with};

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Act {
    /// The others fall into it one by one, and it gives way under each.
    Fill,
    /// They burst out of it and fall away.
    Spill,
    /// It is cut in two and its halves part.
    Cut,
    /// One hits it from the side; it shakes, and lines burst from where it was hit.
    Hit,
    /// One flies past it in an arc, behind it and then in front.
    Fly,
    /// They pile up on it.
    Pile,
    /// It grows by steps.
    Grow,
    /// It shrinks by steps.
    Shrink,
    /// Rays turn behind it.
    Shine,
    /// They fall all around it.
    Rain,
    /// They stand around it and look at it.
    Watch,
}

const PIECES: usize = 6;

/// What falls into, out of or around `icon` when nothing is named.
pub fn usual(icon: &str) -> &'static str {
    const MONEY: [&str; 13] = [
        "wallet", "piggy", "bank", "money", "coin", "coins", "cash", "safe", "vault", "receipt", "hand", "currency",
        "credit",
    ];
    const SAD: [&str; 5] = ["heart", "sad", "cloud", "umbrella", "plant"];
    let has = |words: &[&str]| icon.to_lowercase().split([' ', '-']).any(|part| words.contains(&part));
    if has(&MONEY) {
        "coin-vertical"
    } else if has(&SAD) {
        "drop"
    } else {
        "star-four"
    }
}

/// A number from 0 to 1 that is the same for the same place, so a scattered thing stays where it was drawn.
pub fn chance(i: usize, salt: usize) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ (salt as u32).wrapping_mul(0x85EB_CA6B) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x >> 8) as f32 / (u32::MAX >> 8) as f32
}

pub struct Actor<'a> {
    pub icon: &'a str,
    pub other: Option<&'a str>,
    pub act: Option<Act>,
    pub size: f32,
    pub at: &'a str,
}

fn key(at: String, value: f32, ease: &str) -> Value {
    json!({"at": at, "value": value, "ease": ease})
}

/// The picture with what happens to it, in a box `size` u wide and high that its pieces may leave.
pub fn play(pen: &Pen, actor: &Actor, fill: &str) -> Value {
    let Actor { icon, act, size, at, .. } = *actor;
    let other = actor.other.unwrap_or(match act {
        Some(Act::Fill | Act::Pile | Act::Spill | Act::Rain) => usual(icon),
        Some(Act::Watch) => "person",
        Some(Act::Cut) => "scissors",
        Some(Act::Fly) => "airplane-tilt",
        _ => "lightning",
    });
    let t = |s: f64| later(at, s);
    let second = &pen.colors.second;
    let small = |k: f32, x: f32, y: f32| with(pen.picture(other, size * k, second), json!({"x": x, "y": y}));
    let hero = pen.picture(icon, size, fill);
    let mut back: Vec<Value> = Vec::new();
    let mut front: Vec<Value> = Vec::new();
    // It lands with some weight and settles.
    let mut squash = vec![
        key(t(-0.05), 0.0, "hold"),
        key(t(0.3), 1.12, "outQuint"),
        key(t(0.42), 0.93, "inOut"),
        key(t(0.58), 1.0, "out"),
    ];
    let mut widen = vec![
        key(t(-0.05), 0.0, "hold"),
        key(t(0.3), 0.92, "outQuint"),
        key(t(0.42), 1.06, "inOut"),
        key(t(0.58), 1.0, "out"),
    ];
    let mut turn: Vec<Value> = Vec::new();
    let mut heroes = vec![hero.clone()];
    let bump = |squash: &mut Vec<Value>, widen: &mut Vec<Value>, s: f64, by: f32| {
        squash.extend([
            key(t(s), 1.0, "hold"),
            key(t(s + 0.07), 1.0 - by, "out"),
            key(t(s + 0.2), 1.0 + by * 0.4, "inOut"),
            key(t(s + 0.32), 1.0, "out"),
        ]);
        widen.extend([
            key(t(s), 1.0, "hold"),
            key(t(s + 0.07), 1.0 + by * 0.8, "out"),
            key(t(s + 0.2), 1.0 - by * 0.3, "inOut"),
            key(t(s + 0.32), 1.0, "out"),
        ]);
    };
    match act {
        Some(Act::Fill) => {
            for i in 0..PIECES {
                let s = 0.7 + i as f64 * 0.34;
                let x = size * (0.38 + (chance(i, 1) - 0.5) * 0.12);
                let mut piece = small(0.24, x, 0.0);
                piece["y"] = json!([key(t(s - 0.42), -size * 0.5, "hold"), key(t(s), size * 0.12, "in")]);
                piece["opacity"] = json!([
                    key(t(s - 0.43), 0.0, "hold"),
                    key(t(s - 0.3), 1.0, "linear"),
                    key(t(s + 0.02), 0.0, "hold")
                ]);
                piece["rotation"] =
                    json!([key(t(s - 0.42), -40.0 + 80.0 * chance(i, 2), "hold"), key(t(s), 0.0, "in")]);
                back.push(piece);
                bump(&mut squash, &mut widen, s, 0.07);
            }
        }
        Some(Act::Spill) => {
            for i in 0..PIECES {
                let s = 0.62 + i as f64 * 0.16;
                let away = (chance(i, 3) - 0.5) * 2.0;
                let mut piece = small(0.24, 0.0, 0.0);
                piece["x"] =
                    json!([key(t(s), size * 0.38, "hold"), key(t(s + 1.0), size * (0.38 + away * 1.15), "linear")]);
                piece["y"] = json!([
                    key(t(s), size * 0.2, "hold"),
                    key(t(s + 0.34), -size * (0.3 + 0.3 * chance(i, 4)), "out"),
                    key(t(s + 1.0), size * 1.3, "in")
                ]);
                piece["rotation"] = json!([key(t(s), 0.0, "hold"), key(t(s + 1.0), away * 320.0, "linear")]);
                piece["opacity"] = json!([
                    key(t(s), 0.0, "hold"),
                    key(t(s + 0.03), 1.0, "linear"),
                    key(t(s + 0.92), 1.0, "hold"),
                    key(t(s + 1.0), 0.0, "linear")
                ]);
                front.push(piece);
            }
            bump(&mut squash, &mut widen, 0.6, 0.12);
        }
        Some(Act::Cut) => {
            let half = |right: bool| {
                let dx = if right { -size / 2.0 } else { 0.0 };
                let side = if right { 1.0 } else { -1.0 };
                let part = with(hero.clone(), json!({"x": dx, "block": null}));
                let part = drop_null(part);
                with(
                    group(size / 2.0, size, vec![part]),
                    json!({"clip": true, "pivot": if right { "bottomLeft" } else { "bottomRight" },
                    "x": [key(t(1.0), if right { size / 2.0 } else { 0.0 }, "hold"), key(t(1.5), if right { size / 2.0 } else { 0.0 } + side * size * 0.13, "outBack")],
                    "rotation": [key(t(1.0), 0.0, "hold"), key(t(1.5), side * 11.0, "outBack")]}),
                )
            };
            heroes = vec![half(false), half(true)];
            let mut blade = small(0.42, size * 0.29, 0.0);
            blade["rotation"] = json!([key(t(0.6), 90.0, "hold")]);
            blade["y"] = json!([key(t(0.55), -size * 0.75, "hold"), key(t(1.08), size * 0.95, "swift")]);
            blade["opacity"] = json!([
                key(t(0.5), 0.0, "hold"),
                key(t(0.6), 1.0, "linear"),
                key(t(1.08), 1.0, "hold"),
                key(t(1.3), 0.0, "out")
            ]);
            front.push(blade);
        }
        Some(Act::Hit) => {
            let mut flying = small(0.46, 0.0, size * 0.18);
            flying["x"] = json!([
                key(t(0.45), -size * 1.5, "hold"),
                key(t(0.75), -size * 0.1, "in"),
                key(t(1.2), -size * 0.45, "out")
            ]);
            flying["rotation"] =
                json!([key(t(0.45), -30.0, "hold"), key(t(0.75), 0.0, "in"), key(t(1.2), -24.0, "out")]);
            flying["opacity"] = shows(&t(0.45), &t(1.2));
            front.push(flying);
            turn.extend([
                key(t(0.74), 0.0, "hold"),
                key(t(0.82), 11.0, "out"),
                key(t(0.94), -6.0, "inOut"),
                key(t(1.06), 3.0, "inOut"),
                key(t(1.2), 0.0, "out"),
            ]);
            front.extend(burst(pen, size * 0.12, size * 0.45, size * 0.3, &t(0.74)));
        }
        Some(Act::Fly) => {
            let path = [(0.5, -1.15, 0.15, -14.0), (1.2, -0.05, -0.55, 6.0), (1.9, 1.35, -0.25, 22.0)];
            let along = |f: fn(&(f64, f32, f32, f32)) -> f32, k: f32| {
                json!(path.iter().map(|p| key(t(p.0), f(p) * k, "inOut")).collect::<Vec<_>>())
            };
            let mut flying = small(0.44, 0.0, 0.0);
            flying["x"] = along(|p| p.1, size);
            flying["y"] = along(|p| p.2, size);
            flying["rotation"] = along(|p| p.3, 1.0);
            flying["opacity"] = shows(&t(0.5), &t(1.9));
            let trail = json!({"type": "path", "d": format!("M{} {} C{} {} {} {} {} {}", -size * 0.95, size * 0.4, -size * 0.4, -size * 0.5, size * 0.6, -size * 0.6, size * 1.5, 0.0),
                "stroke": pen.colors.ink, "strokeWidth": size * 0.018, "dash": [size * 0.04, size * 0.05], "enter": {"preset": "draw", "at": t(0.6), "dur": 1.3}});
            back.push(trail);
            front.push(flying);
        }
        Some(Act::Pile) => {
            for i in 0..PIECES {
                let s = 0.65 + i as f64 * 0.26;
                let (column, level) = (i % 2, i / 2);
                let x = size * (0.2 + 0.34 * column as f32 + 0.05 * (chance(i, 5) - 0.5));
                let rest = -size * (0.16 + 0.15 * level as f32);
                let mut piece = small(0.28, x, 0.0);
                piece["y"] = json!([
                    key(t(s - 0.36), -size * 1.5, "hold"),
                    key(t(s), rest, "in"),
                    key(t(s + 0.08), rest - size * 0.03, "out"),
                    key(t(s + 0.16), rest, "in")
                ]);
                piece["opacity"] = json!([key(t(s - 0.37), 0.0, "hold"), key(t(s - 0.36), 1.0, "linear")]);
                front.push(piece);
                bump(&mut squash, &mut widen, s, 0.05);
            }
        }
        Some(Act::Grow | Act::Shrink) => {
            let steps: [f32; 4] = if act == Some(Act::Grow) { [0.45, 0.62, 0.8, 1.0] } else { [1.0, 0.8, 0.62, 0.45] };
            let mut keys = vec![key(t(-0.05), steps[0], "hold")];
            for (i, step) in steps.into_iter().enumerate().skip(1) {
                let s = 0.55 + i as f64 * 0.34;
                keys.extend([key(t(s), steps[i - 1], "hold"), key(t(s + 0.24), step, "outBack")]);
            }
            heroes = vec![with(hero.clone(), json!({"scale": keys, "pivot": "bottom"}))];
        }
        Some(Act::Shine) => {
            let rays: Vec<String> = (0..12)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / 12.0;
                    let point = |r: f32, a: f32| format!("{:.1} {:.1}", 50.0 + r * a.cos(), 50.0 + r * a.sin());
                    format!("M{} L{} L{} Z", point(30.0, a), point(50.0, a - 0.09), point(50.0, a + 0.09))
                })
                .collect();
            let wide = size * 1.9;
            back.push(json!({"type": "path", "d": rays.join(" "), "w": wide, "h": wide, "fill": second, "x": (size - wide) / 2.0, "y": (size - wide) / 2.0,
                "scale": [key(t(0.3), 0.0, "hold"), key(t(0.8), 1.0, "outBack")], "rotation": [key(t(0.3), 0.0, "hold"), key(t(12.3), 120.0, "linear")]}));
        }
        Some(Act::Rain) => {
            for i in 0..PIECES + 2 {
                let s = 0.4 + 0.22 * i as f64;
                let mut piece = small(0.2 + 0.08 * chance(i, 6), size * (chance(i, 7) * 1.7 - 0.45), 0.0);
                piece["y"] = json!([key(t(s), -size * 0.35, "hold"), key(t(s + 1.1), size * 1.05, "linear")]);
                piece["opacity"] = json!([
                    key(t(s), 0.0, "hold"),
                    key(t(s + 0.15), 1.0, "linear"),
                    key(t(s + 0.9), 1.0, "hold"),
                    key(t(s + 1.1), 0.0, "linear")
                ]);
                piece["rotation"] =
                    json!([key(t(s), 0.0, "hold"), key(t(s + 1.5), 260.0 * (chance(i, 8) - 0.5), "linear")]);
                if i % 2 == 0 { back.push(piece) } else { front.push(piece) }
            }
        }
        Some(Act::Watch) => {
            for (i, (x, y, k)) in
                [(-0.75, 0.42, 0.52), (1.22, 0.42, 0.52), (-0.42, 0.16, 0.4), (1.02, 0.16, 0.4)].into_iter().enumerate()
            {
                let looks = if x < 0.4 { "right" } else { "left" };
                let name = if other.starts_with("person") || other == "man" || other == "woman" {
                    format!("{other} {looks}")
                } else {
                    other.to_owned()
                };
                let mut piece = with(pen.picture(&name, size * k, &pen.colors.ground_light), json!({"x": size * x}));
                piece["y"] = json!(size * y);
                piece["enter"] = json!({"preset": "pop", "at": t(0.45 + i as f64 * 0.13), "dur": 0.55});
                back.push(piece);
            }
        }
        None if actor.other.is_some() => {
            let mut beside = small(0.42, size * 0.78, size * 0.55);
            beside["enter"] = json!({"preset": "pop", "at": t(0.45)});
            front.push(beside);
        }
        None => {}
    }
    let mut body = with(group(size, size, heroes), json!({"pivot": "bottom", "scaleY": squash, "scaleX": widen}));
    if !turn.is_empty() {
        body["rotation"] = json!(turn);
    }
    let children = back.into_iter().chain([body]).chain(front).collect();
    group(size, size, children)
}

fn drop_null(mut node: Value) -> Value {
    if let Some(fields) = node.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    node
}

/// There from `from` to `to`, and not before or after.
fn shows(from: &str, to: &str) -> Value {
    json!([{"at": later(from, -0.02), "value": 0, "ease": "hold"}, {"at": from, "value": 1, "ease": "hold"},
        {"at": later(to, -0.08), "value": 1, "ease": "hold"}, {"at": to, "value": 0, "ease": "linear"}])
}

/// Short strokes out from a point, as something is struck there.
fn burst(pen: &Pen, x: f32, y: f32, reach: f32, at: &str) -> Vec<Value> {
    (0..7)
        .map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 7.0 + 0.3;
            let point = |r: f32| format!("{:.1} {:.1}", x + r * a.cos(), y + r * a.sin());
            json!({"type": "path", "d": format!("M{} L{}", point(reach * 0.45), point(reach)), "stroke": pen.colors.second, "strokeWidth": reach * 0.09,
                "opacity": [{"at": later(at, -0.01), "value": 0, "ease": "hold"}, {"at": at, "value": 1, "ease": "hold"}, {"at": later(at, 0.3), "value": 1, "ease": "hold"}, {"at": later(at, 0.55), "value": 0, "ease": "out"}],
                "enter": {"preset": "draw", "at": at, "dur": 0.22}})
        })
        .collect()
}
