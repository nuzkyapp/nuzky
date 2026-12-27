//! Writes the digests in `glyphs_tests.blood` with the crates the Rust engine draws with. It is no part of the
//! workspace; from the root of the repository, after a debug build of the engine:
//!
//! ```sh
//! D=target/debug/deps
//! rustc --edition 2024 -O blood/text/reference/digests.rs -o /tmp/digests -L dependency=$D \
//!   $(for c in cosmic_text swash harfrust; do echo --extern $c=$(ls $D/lib$c-*.rlib | head -1); done)
//! /tmp/digests assets/fonts
//! ```

use cosmic_text::{CacheKey, CacheKeyFlags, FontSystem, SwashCache, Weight, fontdb};
use swash::zeno::Command;

const FONTS: [(&str, &str); 12] = [
    ("anton/Anton-Regular.ttf", "příliš AVA ffi"),
    ("bebasneue/BebasNeue-Regular.ttf", "příliš AVA ffi"),
    ("inter/Inter[opsz,wght].ttf", "příliš AVA ffi"),
    ("lexend/Lexend[wght].ttf", "příliš AVA ffi"),
    ("literata/Literata[wght].ttf", "příliš AVA ffi"),
    ("literata/LiterataDisplay[wght].ttf", "příliš AVA ffi"),
    ("montserrat/Montserrat[wght].ttf", "příliš AVA ffi"),
    ("oswald/Oswald[wght].ttf", "příliš AVA ffi"),
    ("poppins/Poppins-Regular.ttf", "příliš AVA ffi"),
    ("poppins/Poppins-Bold.ttf", "příliš AVA ffi"),
    ("roboto/Roboto[wdth,wght].ttf", "příliš AVA ffi"),
    ("notocoloremoji/NotoColorEmoji.ttf", "👍🏽🇨🇿"),
];
const WEIGHT: u16 = 637;

fn add(digest: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *digest = (*digest ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
}

fn main() {
    let folder = std::env::args().nth(1).expect("the folder of the fonts");
    for (file, words) in FONTS {
        let mut db = fontdb::Database::new();
        db.load_font_file(format!("{folder}/{file}")).unwrap();
        let id = db.faces().next().unwrap().id;
        let mut fonts = FontSystem::new_with_locale_and_db("en-US".into(), db);
        let mut cache = SwashCache::new();
        let font = fonts.get_font(id, Weight(WEIGHT)).unwrap();
        let upem = f32::from(font.metrics().units_per_em);
        let [mut pictures, mut outlines, mut shapes] = [0xcbf2_9ce4_8422_2325u64; 3];
        for size in [23.7f32, 95.0] {
            for glyph in (1..font.as_swash().glyph_metrics(&[]).glyph_count()).step_by(97) {
                let (key, ..) = CacheKey::new(id, glyph, size, (0.25, 0.0), Weight(WEIGHT), CacheKeyFlags::empty());
                if let Some(image) = cache.get_image_uncached(&mut fonts, key) {
                    let place = image.placement;
                    for v in [place.left, place.top, place.width as i32, place.height as i32] {
                        add(&mut pictures, &v.to_le_bytes());
                    }
                    add(&mut pictures, &image.data);
                }
                for command in cache.get_outline_commands_uncached(&mut fonts, key).iter().flatten() {
                    let (verb, points) = match command {
                        Command::MoveTo(a) => (0, vec![a]),
                        Command::LineTo(a) => (1, vec![a]),
                        Command::QuadTo(a, b) => (2, vec![a, b]),
                        Command::CurveTo(a, b, c) => (3, vec![a, b, c]),
                        Command::Close => (4, vec![]),
                    };
                    add(&mut outlines, &[verb]);
                    for v in points.iter().flat_map(|point| [point.x, point.y]) {
                        add(&mut outlines, &v.to_bits().to_le_bytes());
                    }
                }
            }
        }
        for word in words.split(' ') {
            let mut buffer = harfrust::UnicodeBuffer::new();
            buffer.set_direction(harfrust::Direction::LeftToRight);
            buffer.push_str(word);
            buffer.guess_segment_properties();
            let shaped = font.shaper().shape(buffer, &[]);
            for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                add(&mut shapes, &(info.glyph_id as u16).to_le_bytes());
                add(&mut shapes, &info.cluster.to_le_bytes());
                for v in [position.x_advance, position.x_offset, position.y_offset] {
                    add(&mut shapes, &(v as f32 / upem).to_bits().to_le_bytes());
                }
            }
        }
        println!("        (\"{file}\", 0x{pictures:016x}, 0x{outlines:016x}, 0x{shapes:016x}),");
    }
}
