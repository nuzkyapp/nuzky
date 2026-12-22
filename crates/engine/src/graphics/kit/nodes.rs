//! The pieces kits are put together from, as nodes of a scene: lettering, numbers, pictures and how they come and go.

use serde_json::{Map, Value, json};

use super::look::{Ground, Palette, Style, Type};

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

/// Drops the fields that are null, so an option left out is not in the scene.
fn tidy(node: Value) -> Value {
    match node {
        Value::Object(fields) => Value::Object(fields.into_iter().filter(|(_, v)| !v.is_null()).collect::<Map<_, _>>()),
        node => node,
    }
}

pub struct Pen<'a> {
    pub style: &'a Style,
    pub colors: &'a Palette,
}

impl Pen<'_> {
    fn lettering(&self, id: &str, cut: Type, family: Option<&str>, size: f32) -> Value {
        // The role decides how small a long text may get; the size is the design's.
        let role = if size >= 104.0 {
            "display"
        } else if size >= 52.0 {
            "title"
        } else {
            "body"
        };
        json!({"id": id, "role": role, "size": size, "font": family.unwrap_or(cut.family), "weight": cut.weight,
            "tracking": cut.tracking, "lineHeight": cut.leading, "color": self.colors.ink, "shadow": self.colors.shadow, "case": "none"})
    }

    /// Words, those between asterisks underlined as with a thick marker once the rest has come in.
    pub fn words(&self, id: &str, text: &str, cut: Type, size: f32, lines: usize, at: &str) -> Value {
        let text = &unbroken(text);
        // Each marked word has a mark of its own, so a mark follows its words onto the next line.
        let marked: Vec<(String, bool)> = text
            .split('*')
            .enumerate()
            .flat_map(|(i, part)| {
                let words: Vec<_> = if i % 2 == 1 { part.split_inclusive(' ').collect() } else { vec![part] };
                words.into_iter().map(move |word| (word.to_owned(), i % 2 == 1))
            })
            .filter(|(t, _)| !t.is_empty())
            .collect();
        let enter = json!({"preset": "lines", "at": at});
        let node = with(
            self.lettering(id, cut, None, size),
            json!({"type": "text", "maxLines": lines, "enter": enter, "exit": {"preset": "lines", "dur": 0.35}}),
        );
        if !marked.iter().any(|(_, m)| *m) {
            return with(node, json!({"text": text.replace('*', "")}));
        }
        let behind = self.colors.marks_behind;
        let spans: Vec<Value> = marked.iter().map(|(t, _)| json!({"text": t})).collect();
        let lines = marked.iter().enumerate().filter(|(_, (_, m))| *m).map(|(i, _)| {
            json!({"type": "path", "on": format!("{id}#{i}"), "d": if behind { "M-4 90 L104 84" } else { "M-2 121 L102 117" }, "cap": "butt",
                "stroke": self.colors.accent, "strokeWidth": size * if behind { 0.3 } else { 0.11 }, "enter": {"preset": "draw", "at": later(at, 0.45), "dur": 0.5}})
        });
        json!({"type": "group", "children": lines.chain([with(node, json!({"spans": spans}))]).collect::<Vec<_>>()})
    }

    pub fn number(&self, id: &str, value: f64, decimals: u32, size: f32, at: &str) -> Value {
        let depth = (size * self.style.block).round();
        tidy(with(
            self.lettering(id, self.style.display, None, size),
            json!({"type": "number", "value": value, "decimals": decimals, "separator": " ",
                "block": (depth > 0.0).then(|| json!({"depth": depth, "color": if self.style.ground == Ground::Shot { &self.colors.side } else { &self.colors.accent }})),
                "enter": {"preset": "roll", "at": at}, "exit": {"preset": "fade", "dur": 0.3}}),
        ))
    }

    /// A picture of what `name` says, `size` u wide.
    pub fn picture(&self, name: &str, size: f32, fill: &str) -> Value {
        let size = size * self.style.pictures;
        let depth = (size * self.style.block).round().min(40.0);
        let lower = name.to_lowercase();
        let people = lower
            .split([' ', '-'])
            .any(|w| matches!(w, "user" | "users" | "people" | "man" | "woman" | "human" | "male" | "female"));
        let named;
        let (name, lower) = if people {
            let woman = ["woman", "female"].iter().any(|w| lower.split([' ', '-']).any(|part| part == *w));
            let mood = lower
                .split([' ', '-'])
                .filter(|w| super::super::person::WORDS.contains(w))
                .collect::<Vec<_>>()
                .join(" ");
            named = format!("person {} {mood}", if woman { "woman" } else { "" });
            (named.as_str(), "person".to_owned())
        } else {
            (name, lower)
        };
        let person =
            lower.split([' ', '-']).next() == Some("person") && !lower.contains("simple") && !lower.contains("arms");
        tidy(
            json!({"type": if person { "person" } else { "icon" }, "name": name, "w": size, "color": self.colors.ink, "fill": fill,
            "print": self.style.dots.then_some("dots"), "rim": (self.style.ground == Ground::Sheet).then_some((size * 0.035).clamp(4.0, 14.0)),
            "block": (depth > 0.0).then(|| json!({"depth": depth, "color": self.colors.side}))}),
        )
    }

    /// A rule across what holds it, drawn as `at` comes.
    pub fn rule(&self, at: &str) -> Value {
        json!({"type": "box", "w": "fill", "h": 3, "fill": self.colors.ink,
            "enter": {"preset": "grow", "from": "left", "at": at, "dur": 0.7, "ease": "swift"}})
    }
}

pub fn stack(gap: f32, children: Vec<Value>) -> Value {
    json!({"type": "stack", "gap": gap, "children": children})
}

pub fn row(gap: f32, children: Vec<Value>) -> Value {
    json!({"type": "row", "gap": gap, "align": "end", "children": children})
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

/// Keyframes that bring a node from `off` u away to its place as `at` comes, and take it on past it when `next` does.
pub fn pass(off: f32, at: &str, next: Option<&str>) -> Value {
    let mut keys = vec![
        json!({"at": later(at, -0.12), "value": off}),
        json!({"at": later(at, 0.63), "value": 0, "ease": "swift"}),
    ];
    if let Some(next) = next {
        keys.push(json!({"at": later(next, -0.2), "value": 0, "ease": "hold"}));
        keys.push(json!({"at": later(next, 0.35), "value": -off, "ease": "swift"}));
    }
    json!(keys)
}

/// A slow sway by `degrees`, out of step with the picture before it, so a scene at rest still lives.
pub fn sway(degrees: f64, i: usize) -> Value {
    let keys: Vec<Value> = (0..24)
        .map(|k| {
            let side = if (k + i) % 2 == 0 { 1.0 } else { -1.0 };
            json!({"at": k as f64 * 1.9 + i as f64 * 0.3, "value": side * degrees, "ease": "inOut"})
        })
        .collect();
    json!(keys)
}
