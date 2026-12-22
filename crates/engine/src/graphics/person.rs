//! People in a scene: a head and shoulders with a face, which looks somewhere, feels something and blinks.

use serde_json::{Value, json};

use super::scene::NodeSpec;

/// Where in the 256 box the face is and how far its eyes turn.
const HEAD: (f64, f64, f64) = (128.0, 92.0, 62.0);
const LOOK: f64 = 13.0;

/// What a person's name may say about them.
pub const WORDS: [&str; 10] =
    ["happy", "sad", "worried", "angry", "surprised", "asleep", "left", "right", "up", "down"];

/// The nodes a person is drawn with: `name` is "person", with "woman" for long hair, and any of happy, sad, worried, angry, surprised, asleep, left,
/// right, up and down, in any order.
pub fn nodes(spec: &NodeSpec, w: f32, seed: usize) -> Value {
    let name = spec.name.as_deref().unwrap_or("person").to_lowercase();
    let is = |word: &str| name.split(|c: char| !c.is_alphanumeric()).any(|part| part == word);
    let k = w as f64 / 256.0;
    let line = spec.color.clone().unwrap_or_else(|| "ink".into());
    let fill = spec.fill.clone().unwrap_or_else(|| "accent".into());
    let width = 20.0 * k;
    let side = |a: &str, b: &str| f64::from(i8::from(is(b)) - i8::from(is(a)));
    let (dx, dy) = (side("left", "right") * LOOK, side("up", "down") * LOOK * 0.8);
    let path = |d: String| json!({"type": "path", "d": d, "w": w, "h": w});
    let pct = |v: f64| v / 2.56;
    let body = format!(
        "M{} {} C{} {} {} {} {} {} C{} {} {} {} {} {} Z",
        pct(24.0),
        pct(236.0),
        pct(24.0),
        pct(186.0),
        pct(72.0),
        pct(162.0),
        pct(128.0),
        pct(162.0),
        pct(184.0),
        pct(162.0),
        pct(232.0),
        pct(186.0),
        pct(232.0),
        pct(236.0),
    );
    let (hx, hy, r) = HEAD;
    let c = r * 0.5523;
    let head = format!(
        "M{} {} C{} {} {} {} {} {} C{} {} {} {} {} {} C{} {} {} {} {} {} C{} {} {} {} {} {} Z",
        pct(hx),
        pct(hy - r),
        pct(hx + c),
        pct(hy - r),
        pct(hx + r),
        pct(hy - c),
        pct(hx + r),
        pct(hy),
        pct(hx + r),
        pct(hy + c),
        pct(hx + c),
        pct(hy + r),
        pct(hx),
        pct(hy + r),
        pct(hx - c),
        pct(hy + r),
        pct(hx - r),
        pct(hy + c),
        pct(hx - r),
        pct(hy),
        pct(hx - r),
        pct(hy - c),
        pct(hx - c),
        pct(hy - r),
        pct(hx),
        pct(hy - r),
    );
    let part = |d: String, fill: &str| {
        let mut node = path(d);
        node["fill"] = json!(fill);
        node["stroke"] = json!(line);
        node["strokeWidth"] = json!(width);
        if let Some(block) = &spec.block {
            node["block"] = block.clone();
        }
        if let Some(rim) = spec.rim {
            node["rim"] = json!(rim);
        }
        if let Some(print) = &spec.print {
            node["print"] = print.clone();
        }
        node
    };
    let mut children = Vec::new();
    if is("woman") {
        // Long hair behind the head, in the colour of the lines.
        let hair = format!(
            "M{} {} C{} {} {} {} {} {} C{} {} {} {} {} {} L{} {} C{} {} {} {} {} {} Z",
            pct(46.0),
            pct(176.0),
            pct(38.0),
            pct(120.0),
            pct(40.0),
            pct(14.0),
            pct(128.0),
            pct(14.0),
            pct(216.0),
            pct(14.0),
            pct(218.0),
            pct(120.0),
            pct(210.0),
            pct(176.0),
            pct(196.0),
            pct(190.0),
            pct(160.0),
            pct(178.0),
            pct(96.0),
            pct(178.0),
            pct(60.0),
            pct(190.0),
        );
        children.push(part(hair, &line));
    }
    children.extend([part(body, &fill), part(head, &fill)]);
    let eye = |x: f64, i: usize| {
        let (ew, eh) = if is("surprised") { (17.0, 21.0) } else { (14.0, 18.0) };
        let mut eye = json!({"type": "ellipse", "w": ew * k, "h": eh * k, "fill": line,
            "x": (x + dx - ew / 2.0) * k, "y": (hy - 6.0 + dy - eh / 2.0) * k});
        if is("asleep") {
            eye["scaleY"] = json!(0.22);
        } else {
            // Every few seconds, each person at a time of their own.
            let mut keys = vec![json!({"at": 0, "value": 1})];
            for b in 0..8 {
                let t =
                    1.1 + (seed % 7) as f64 * 0.37 + b as f64 * (2.6 + (seed % 3) as f64 * 0.5) + (b % 3) as f64 * 0.4;
                keys.extend(
                    [(0.0, 1.0), (0.08, 0.1), (0.2, 1.0)].map(|(d, v)| json!({"at": t + d, "value": v, "ease": "out"})),
                );
            }
            eye["scaleY"] = json!(keys);
        }
        eye["note"] = json!(if i == 0 { "left eye" } else { "right eye" });
        eye
    };
    children.extend([eye(hx - 22.0, 0), eye(hx + 22.0, 1)]);
    let (mx, my) = (hx + dx * 0.8, hy + 26.0 + dy * 0.6);
    let mouth = if is("happy") {
        Some((-17.0, -4.0, 13.0))
    } else if is("sad") {
        Some((-15.0, 6.0, -11.0))
    } else if is("angry") || is("worried") {
        Some((-14.0, 2.0, -4.0))
    } else if is("surprised") {
        children.push(json!({"type": "ellipse", "w": 15.0 * k, "h": 18.0 * k, "fill": line,
            "x": (mx - 7.5) * k, "y": (my - 7.0) * k}));
        None
    } else {
        Some((-11.0, 0.0, 3.0))
    };
    let stroke = |d: String| {
        let mut node = path(d);
        node["stroke"] = json!(line);
        node["strokeWidth"] = json!(9.0 * k);
        node
    };
    if let Some((half, y, bend)) = mouth {
        children.push(stroke(format!(
            "M{} {} Q{} {} {} {}",
            pct(mx + half),
            pct(my + y),
            pct(mx),
            pct(my + y + bend),
            pct(mx - half),
            pct(my + y)
        )));
    }
    if is("worried") || is("angry") {
        let tip = if is("angry") { 8.0 } else { -8.0 };
        for s in [-1.0, 1.0] {
            let (inner, outer) = (hx + dx + s * 11.0, hx + dx + s * 33.0);
            let y = hy - 28.0 + dy;
            children.push(stroke(format!(
                "M{} {} L{} {}",
                pct(outer),
                pct(y - tip / 2.0),
                pct(inner),
                pct(y + tip / 2.0)
            )));
        }
    }
    json!(children)
}
