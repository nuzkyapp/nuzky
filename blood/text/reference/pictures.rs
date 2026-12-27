//! Writes the expected answers in `captions.jsonl` and `layouts.jsonl` with the Rust renderer. It is no part of the
//! workspace; from the root of the repository, after a debug build of the engine:
//!
//! ```sh
//! D=target/debug/deps
//! { sed "s#\"\.\./\.\./\.\./assets#\"$PWD/assets#" crates/engine/src/text.rs; cat <<'X'
//! impl TextRenderer { pub fn bundled() -> Self { Self::with_fonts("en-US".into(), Default::default()) } }
//! X
//! } > /tmp/text.rs
//! cp blood/text/reference/pictures.rs /tmp/pictures.rs
//! rustc --edition 2024 -O /tmp/pictures.rs -o /tmp/pictures -L dependency=$D -L native=<the lib folder of FFmpeg 8.1.3> \
//!   $(for c in cosmic_text nuzky_engine unicode_script serde serde_json; do echo --extern $c=$(ls $D/lib$c-*.rlib | tail -1); done)
//! /tmp/pictures blood/text/reference
//! ```
//!
//! Where several files are there for `serde` and `serde_json`, those the engine was built with have to be taken.

mod gpu {
    pub use nuzky_engine::gpu::Image;
}
mod model {
    pub use nuzky_engine::model::*;
}
#[allow(dead_code)]
mod text;

use cosmic_text::{Align, Attrs, Buffer, Family, FeatureTag, FontFeatures, Metrics, Shaping, Weight, Wrap};
use serde_json::Value;

const DIGEST: u64 = 0xcbf2_9ce4_8422_2325;

fn add(digest: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *digest = (*digest ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
}

fn number(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

fn range(v: &Value) -> std::ops::Range<usize> {
    v[0].as_u64().unwrap() as usize..v[1].as_u64().unwrap() as usize
}

fn caption(renderer: &mut text::TextRenderer, case: &Value) -> String {
    let style: model::TextStyle = serde_json::from_value(case["style"].clone()).unwrap();
    let shown = case["text"].as_str().unwrap();
    let spoken = case["spoken"].get(0).map(|_| range(&case["spoken"]));
    let keys: Vec<_> = case["keys"].as_array().unwrap().iter().map(range).collect();
    let drawn = renderer.render_spoken(shown, &style, number(&case["scale"]), number(&case["width"]), spoken, &keys);
    let mut digest = DIGEST;
    add(&mut digest, &drawn.image.data);
    let width = renderer.line_width(shown, &style).to_bits();
    format!("{}x{} {} {width} {digest:016x}", drawn.image.width, drawn.image.height, drawn.scale.to_bits())
}

fn layout(case: &Value) -> String {
    let mut fonts = text::bundled_font_system();
    let mut buffer = Buffer::new(&mut fonts, Metrics::new(number(&case["size"]), number(&case["lineHeight"])));
    let wrap = Some(number(&case["wrap"])).filter(|wrap| *wrap > 0.0);
    buffer.set_wrap(if wrap.is_some() { Wrap::Word } else { Wrap::None });
    buffer.set_size(wrap, None);
    let mut features = FontFeatures::new();
    if case["tnum"].as_bool().unwrap() {
        features.enable(FeatureTag::new(b"tnum"));
    }
    let base = Attrs::new()
        .family(Family::Name(case["family"].as_str().unwrap()))
        .letter_spacing(number(&case["tracking"]))
        .font_features(features);
    let span = |(i, span): (usize, &Value)| {
        let weight = Weight(span["weight"].as_u64().unwrap() as u16);
        (span["text"].as_str().unwrap().to_owned(), base.clone().weight(weight).metadata(i))
    };
    let spans: Vec<_> = case["spans"].as_array().unwrap().iter().enumerate().map(span).collect();
    let align = [Align::Left, Align::Center, Align::Right][case["align"].as_u64().unwrap() as usize];
    let spans = spans.iter().map(|(text, attrs)| (text.as_str(), attrs.clone()));
    buffer.set_rich_text(spans, &base, Shaping::Advanced, Some(align));
    buffer.shape_until_scroll(&mut fonts, false);
    let (mut digest, mut glyphs) = (DIGEST, 0);
    for run in buffer.layout_runs() {
        for v in [run.line_i as u32, run.line_y.to_bits(), run.line_top.to_bits(), run.line_w.to_bits()] {
            add(&mut digest, &v.to_le_bytes());
        }
        for g in run.glyphs {
            let at = g.physical((3.25, 7.5), 1.5);
            add(&mut digest, fonts.db().face(g.font_id).unwrap().families[0].0.as_bytes());
            let place = [g.start as u32, g.end as u32, g.font_weight.0.into(), g.glyph_id.into(), g.x.to_bits(), g.w.to_bits()];
            for v in place.into_iter().chain([g.metadata as u32, at.x as u32, at.y as u32]) {
                add(&mut digest, &v.to_le_bytes());
            }
            glyphs += 1;
        }
    }
    format!("{glyphs} {digest:016x}")
}

fn rewrite(path: &str, mut answer: impl FnMut(&Value) -> String) {
    let mut out = String::new();
    for line in std::fs::read_to_string(path).unwrap().lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let rest = line.split_once(",").unwrap().1;
        out += &format!("{{\"expected\":\"{}\",{rest}\n", answer(&case));
    }
    std::fs::write(path, out).unwrap();
}

fn main() {
    let folder = std::env::args().nth(1).expect("the folder of the cases");
    let mut renderer = text::TextRenderer::bundled();
    rewrite(&format!("{folder}/captions.jsonl"), |case| caption(&mut renderer, case));
    rewrite(&format!("{folder}/layouts.jsonl"), layout);
}
