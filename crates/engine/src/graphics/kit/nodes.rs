//! The pieces a page is put together from, as nodes of a scene.

use serde_json::{Value, json};

use super::look::Palette;
use crate::graphics::icons;

/// How wide a digit of the page's type is, as a share of its size.
pub const DIGIT: f32 = 0.6;
/// The page's type: its tracking, its leading and its weight when it is large.
const TRACKING: f32 = -0.03;
pub const LEADING: f32 = 1.02;

/// `more` laid over the fields of `node`.
pub fn with(mut node: Value, more: Value) -> Value {
    if let (Some(node), Value::Object(more)) = (node.as_object_mut(), more) {
        node.extend(more);
    }
    node
}

/// `text` with its numbers and their units kept on one line.
fn unbroken(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_digit);
    let keeps = |i: usize| {
        let unit = chars[i + 1..].iter().take_while(|c| !c.is_whitespace() && **c != '*').count();
        chars[i] == ' ' && digit(i.checked_sub(1)) && (digit(Some(i + 1)) || (1..=3).contains(&unit))
    };
    (0..chars.len()).map(|i| if keeps(i) { '\u{a0}' } else { chars[i] }).collect()
}

fn lettering(colors: &Palette, id: &str, weight: u16, size: f32) -> Value {
    // The role decides how small a long text may get; the size is the design's.
    let role = if size >= 104.0 {
        "display"
    } else if size >= 52.0 {
        "title"
    } else {
        "body"
    };
    json!({"id": id, "role": role, "size": size, "font": "Archivo", "weight": weight, "tracking": TRACKING, "lineHeight": LEADING,
        "color": colors.ink, "shadow": false, "case": "none"})
}

/// Words that rise in as `at` comes.
pub fn words(colors: &Palette, id: &str, text: &str, weight: u16, size: f32, lines: usize, at: &str) -> Value {
    with(
        lettering(colors, id, weight, size),
        json!({"type": "text", "text": unbroken(&text.replace('*', "")), "maxLines": lines, "enter": {"preset": "rise", "at": at, "distance": size * 0.4}}),
    )
}

/// A figure that counts up as `at` comes and is not there before, as a 0 would be read as its value.
pub fn number(colors: &Palette, id: &str, value: f64, decimals: u32, size: f32, at: &str) -> Value {
    with(
        lettering(colors, id, 600, size),
        json!({"type": "number", "value": value, "decimals": decimals, "separator": " ", "enter": {"preset": "count", "at": at},
            "opacity": [{"at": later(at, -0.02), "value": 0, "ease": "hold"}, {"at": at, "value": 1, "ease": "hold"}]}),
    )
}

/// The outline of what `name` says, `size` u wide; nothing when there is no picture of it.
pub fn picture(name: &str, size: f32, color: &str) -> Option<Value> {
    let icon = icons::find(name).ok()?;
    let side = size * 100.0 / icons::SIDE;
    Some(json!({"type": "path", "d": icon.outline, "fill": color, "w": side, "h": side}))
}

pub fn stack(gap: f32, children: Vec<Value>) -> Value {
    json!({"type": "stack", "gap": gap, "children": children})
}

pub fn group(w: f32, h: f32, children: Vec<Value>) -> Value {
    json!({"type": "group", "w": w, "h": h, "children": children})
}

/// The time `by` seconds after `at`, as a scene writes it.
pub fn later(at: &str, by: f64) -> String {
    if let Ok(at) = at.parse::<f64>() {
        return format!("{:.2}", at + by);
    }
    let (name, own) = match at.find(['+', '-']) {
        Some(i) => (&at[..i], at[i..].parse().unwrap_or(0.0)),
        None => (at, 0.0),
    };
    let by: f64 = own + by;
    format!("{name}{}{:.2}", if by < 0.0 { "-" } else { "+" }, by.abs())
}
