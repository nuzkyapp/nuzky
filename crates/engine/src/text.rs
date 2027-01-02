//! CPU text rasterisation with outline and background box, cached by text content, style and output size.
//! Karaoke captions also keep their layout, so the spoken word changes colour without laying out again.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use cosmic_text::{
    Align, Attrs, AttrsList, Buffer, CacheKey, Color, Fallback, Family, FeatureTag, FontFeatures, FontSystem, LineIter,
    Metrics, PlatformFallback, Shaping, SwashCache, SwashContent, Weight, Wrap,
};

use crate::gpu::Image;
use crate::model::{
    CAPTION_LANGUAGES, CaptionLanguage, CaptionWord, KEYWORD_COLOR, LETTER_SPACING, LINE_SPACING, LetterCase,
    MAX_CANVAS_SIDE, TextAlign, TextStyle, key_words, max_stroke_width, parse_color, unit_of, word_ranges,
};
use crate::writing;

// Physical raster limits also bound legacy files, zoomed text, many lines and cache retention.
const MAX_GLYPH_PX: f32 = 2048.0;
const MAX_RASTER_SIDE: usize = 8192;
const MAX_RASTER_PIXELS: usize = 16 * 1024 * 1024;
const MAX_TEXT_CACHE_BYTES: usize = 64 * 1024 * 1024;
const MAX_GLYPH_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_LAYOUT_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_RASTER_SCALE: f32 = 8.0;
const MIN_RASTER_SCALE: f32 = 0.01;
/// How close to the evenest width of its lines a text is laid out, as a share of its size.
const EVEN_WITHIN: f32 = 0.1;
/// Layout bounds in canvas pixels; tall text may also use up to MAX_TEXT_LINES lines.
const MAX_LAYOUT_SIDE: f32 = 4.0 * 7680.0;
/// Bounds layout work for pasted walls of text at any font size.
const MAX_TEXT_LINES: f32 = 1000.0;

fn finite_clamp(value: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { min }
}

/// The renderer text is measured with outside a frame, loaded once on the first text or font asked about.
pub static MEASURE: LazyLock<Mutex<TextRenderer>> = LazyLock::new(|| Mutex::new(TextRenderer::new()));
/// Heights are measured on a drawing this small, to within 4 px.
const MEASURE_SCALE: f32 = 0.25;

/// How tall `text` draws in `style` with key words as its `words` have them, wrapped at `max_width`, in canvas pixels at
/// scale 1.
pub fn text_height(text: &str, words: &[CaptionWord], style: &TextStyle, max_width: f32) -> f32 {
    let keys = key_words(text, words, style.keywords.as_ref().and_then(|k| k.pick));
    let mut renderer = MEASURE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let drawn = renderer.render_spoken(text, style, MEASURE_SCALE, max_width * MEASURE_SCALE, None, &keys);
    drawn.image.height as f32 / drawn.scale
}

/// `text` as a frame draws it when none of its words is being said, wrapped at `max_width` canvas pixels, `scale` output
/// pixels per canvas pixel large.
pub fn text_picture(
    renderer: &mut TextRenderer,
    text: &str,
    words: &[CaptionWord],
    style: &TextStyle,
    max_width: f32,
    scale: f32,
) -> TextImage {
    let keys = key_words(text, words, style.keywords.as_ref().and_then(|k| k.pick));
    renderer.render_spoken(text, style, scale, max_width * scale, None, &keys)
}

/// Rasterised text and the output pixels per canvas pixel it was drawn at. Large text is drawn at
/// a lower scale than requested, so callers size the layer with this one.
#[derive(Clone)]
pub struct TextImage {
    pub image: Image,
    pub scale: f32,
}

/// How a text is being revealed while it comes in.
#[derive(Clone, Copy)]
enum Reveal<'a> {
    /// Letters sharpen out of a colour and rise (`letter_ages`).
    Arrive(&'a [f32]),
    /// Words fade in by opacity only (`word_fade_ages`).
    WordFade(&'a [f32]),
}

#[derive(serde::Deserialize)]
pub struct FontFace {
    pub family: String,
    pub file: String,
    pub weight: String,
}

pub static FONT_MANIFEST: std::sync::LazyLock<Vec<FontFace>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../assets/fonts/manifest.json")).expect("valid bundled font manifest")
});

pub static BUNDLED_FONT_FAMILIES: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
    FONT_MANIFEST.iter().map(|face| face.family.as_str()).collect::<BTreeSet<_>>().into_iter().collect()
});

macro_rules! embed_fonts {
    ($($file:literal),* $(,)?) => {
        &[$(($file, include_bytes!(concat!("../../../assets/fonts/", $file)) as &[u8])),*]
    };
}
const FONT_DATA: &[(&str, &[u8])] = embed_fonts![
    "anton/Anton-Regular.ttf",
    "bebasneue/BebasNeue-Regular.ttf",
    "inter/Inter[opsz,wght].ttf",
    "lexend/Lexend[wght].ttf",
    "literata/Literata[wght].ttf",
    "literata/LiterataDisplay[wght].ttf",
    "montserrat/Montserrat[wght].ttf",
    "oswald/Oswald[wght].ttf",
    "poppins/Poppins-Regular.ttf",
    "poppins/Poppins-Bold.ttf",
    "roboto/Roboto[wdth,wght].ttf",
];

static BUNDLED_FONTS: std::sync::LazyLock<Vec<&'static [u8]>> = std::sync::LazyLock::new(|| {
    FONT_MANIFEST
        .iter()
        .map(|face| FONT_DATA.iter().find(|(file, _)| *file == face.file).expect("manifest font is embedded").1)
        .collect()
});

/// Bundled families of one heavy, narrow weight, without Greek and Cyrillic, and the one drawn for such a text.
const NARROW_FAMILIES: [&str; 2] = ["Anton", "Bebas Neue"];
const NARROW_STAND_IN: &str = "Oswald";

/// A Latin, Greek or Cyrillic letter, all of which a bundled font has.
fn has_bundled_letters(c: char) -> bool {
    c.is_alphabetic() && matches!(c, '\u{41}'..='\u{52f}' | '\u{1e00}'..='\u{1fff}')
}

const EMOJI_FONT: &[u8] = include_bytes!("../../../assets/fonts/notocoloremoji/NotoColorEmoji.ttf");
const EMOJI_FAMILY: &str = "Noto Color Emoji";

/// Emoji come from the bundled emoji font before any installed one, so they look the same on every machine and
/// never come from a monochrome symbol font. Installed emoji fonts also come in formats swash cannot draw.
struct EmojiFirst {
    common: Vec<&'static str>,
}

impl EmojiFirst {
    fn new() -> Self {
        Self {
            common: std::iter::once(EMOJI_FAMILY).chain(PlatformFallback.common_fallback().iter().copied()).collect(),
        }
    }
}

impl Fallback for EmojiFirst {
    fn common_fallback(&self) -> &[&'static str] {
        &self.common
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }

    fn script_fallback(&self, script: unicode_script::Script, locale: &str) -> &[&'static str] {
        PlatformFallback.script_fallback(script, locale)
    }
}

/// Text without a chosen font, or with one this computer lacks, uses this bundled family, so a project
/// looks the same on every machine.
pub const DEFAULT_FAMILY: &str = "Inter";

fn names(db: &cosmic_text::fontdb::Database) -> impl Iterator<Item = String> {
    db.faces().flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
}

/// The fonts of a phone for writing no bundled font has. fontdb looks for none there, and a phone has hundreds.
fn phone_fonts() -> Vec<PathBuf> {
    let under = |folder: PathBuf, names: &[&str]| {
        let found = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
        found
            .filter(|path| {
                path.file_name().is_some_and(|file| names.iter().any(|n| file.to_string_lossy().starts_with(n)))
            })
            .collect::<Vec<_>>()
    };
    if cfg!(target_os = "ios") {
        // The simulator sees the Mac's files, and its own under this root.
        let root = PathBuf::from(std::env::var_os("SIMULATOR_ROOT").unwrap_or_else(|| "/".into()));
        under(root.join("System/Library/Fonts/Core"), &["HiraginoKakuGothic", "AppleSDGothicNeo", "SFArabic.ttf"])
    } else if cfg!(target_os = "android") {
        under("/system/fonts".into(), &["NotoSansCJK", "NotoNaskhArabicUI", "NotoSansArabic", "NotoNaskhArabic-"])
    } else {
        Vec::new()
    }
}

/// Counts the changes to the fonts in `added_fonts_dir`.
static FONTS: AtomicU64 = AtomicU64::new(0);

/// The families a font file holds; none when it is no font the renderer can draw.
pub fn families_in(data: Vec<u8>) -> Vec<String> {
    let mut db = cosmic_text::fontdb::Database::new();
    db.load_font_data(data);
    db.faces().flat_map(|face| face.families.iter().map(|(name, _)| name.clone())).collect()
}

/// One face of a font file, as a person picks it.
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
}

/// The faces a font file holds; none when it is no font the renderer can draw.
pub fn faces_in(data: Vec<u8>) -> Vec<Face> {
    let mut db = cosmic_text::fontdb::Database::new();
    db.load_font_data(data);
    let faces = db.faces().filter_map(|face| {
        Some(Face {
            family: face.families.first()?.0.clone(),
            weight: face.weight.0,
            italic: face.style != cosmic_text::fontdb::Style::Normal,
        })
    });
    faces.collect()
}

/// Where Nuzky keeps fonts of its own, drawn as installed ones: those added on the phone, which has no way to install
/// one, and those that came with a project from another device.
pub fn added_fonts_dir() -> Option<PathBuf> {
    crate::data_dir().map(|dir| dir.join("fonts"))
}

/// A font was put into `added_fonts_dir`: every text renderer reads the fonts again before it next draws.
pub fn fonts_changed() {
    FONTS.fetch_add(1, Ordering::Release);
}

/// Differs once `fonts_changed` was called.
pub fn fonts_version() -> u64 {
    FONTS.load(Ordering::Acquire)
}

/// The fonts in `db` with the bundled ones in place of any installed copy of them, and the names of their families.
fn font_system(locale: String, mut db: cosmic_text::fontdb::Database) -> (FontSystem, HashSet<String>) {
    // An installed copy of a bundled family, often another version, would draw instead of ours.
    let bundled = |name: &str| name == EMOJI_FAMILY || BUNDLED_FONT_FAMILIES.contains(&name);
    let installed: Vec<_> =
        db.faces().filter(|face| face.families.iter().any(|(name, _)| bundled(name))).map(|face| face.id).collect();
    for id in installed {
        db.remove_face(id);
    }
    for data in BUNDLED_FONTS.iter() {
        db.load_font_data(data.to_vec());
    }
    // cosmic-text falls back only to faces of the weight it draws, and the emoji font has only a regular one, so
    // text of any other weight would take its emoji from an installed font.
    for id in db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(EMOJI_FONT))) {
        let face = db.face(id).expect("just loaded").clone();
        for weight in (100..=900).step_by(100).filter(|&w| w != face.weight.0) {
            db.push_face_info(cosmic_text::fontdb::FaceInfo { weight: Weight(weight), ..face.clone() });
        }
    }
    db.set_sans_serif_family(DEFAULT_FAMILY);
    let families = db.faces().flat_map(|face| face.families.iter().map(|(name, _)| name.clone())).collect();
    (FontSystem::new_with_locale_and_db_and_fallback(locale, db, EmojiFirst::new()), families)
}

/// Only the bundled fonts, for text that must lay out the same on every computer, as motion graphics do.
pub(crate) fn bundled_font_system() -> FontSystem {
    font_system("en-US".into(), cosmic_text::fontdb::Database::new()).0
}

/// The weights family `name` has in `db` as ranges: one weight for a static face, the `wght` axis of a variable one.
/// Upright faces count when there are any.
pub(crate) fn weight_ranges(db: &cosmic_text::fontdb::Database, name: &str) -> Vec<(u16, u16)> {
    let faces: Vec<_> = db.faces().filter(|face| face.families.iter().any(|(n, _)| n == name)).collect();
    let upright = faces.iter().any(|face| face.style == cosmic_text::fontdb::Style::Normal);
    faces
        .iter()
        .filter(|face| !upright || face.style == cosmic_text::fontdb::Style::Normal)
        .map(|face| {
            let axis = db.with_face_data(face.id, |data, index| {
                use cosmic_text::skrifa::MetadataProvider;
                let font = cosmic_text::skrifa::FontRef::from_index(data, index).ok()?;
                let axis = font.axes().get_by_tag(cosmic_text::skrifa::Tag::new(b"wght"))?;
                Some((axis.min_value().ceil() as u16, axis.max_value().floor() as u16))
            });
            axis.flatten().filter(|(min, max)| min <= max).unwrap_or((face.weight.0, face.weight.0))
        })
        .collect()
}

/// The weight in `ranges` nearest `wanted`, the heavier of two as near. cosmic-text draws a weight a family lacks
/// from other fonts that have it, so Anton's bold would come from some other font, and the bundled emoji font, which
/// has every weight, would give the spaces and digits its own far wider ones.
pub(crate) fn nearest_weight(ranges: &[(u16, u16)], wanted: u16) -> Weight {
    let nearest = ranges
        .iter()
        .map(|&(min, max)| wanted.clamp(min, max))
        .min_by_key(|&weight| (weight.abs_diff(wanted), std::cmp::Reverse(weight)));
    Weight(nearest.unwrap_or(wanted))
}

pub struct TextRenderer {
    fonts: FontSystem,
    /// The `fonts_version` that `fonts` was read at.
    version: u64,
    families: HashSet<String>,
    /// Those of them that only draw writing no bundled font has, on a phone, which offers no fonts of the system.
    unlisted: HashSet<String>,
    /// The weights each family has, as ranges, by family name.
    weights: HashMap<String, Vec<(u16, u16)>>,
    swash: SwashCache,
    cache: HashMap<u64, TextImage>,
    /// Layouts of karaoke captions, by text, style, scale and wrap width.
    layouts: HashMap<u64, Arc<Layout>>,
    stats: TextStats,
}

impl Default for TextRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextRenderer {
    pub fn new() -> Self {
        let version = fonts_version();
        let (locale, mut db) = FontSystem::new().into_locale_and_db();
        let installed: HashSet<String> = names(&db).collect();
        for file in phone_fonts() {
            if let Err(error) = db.load_font_file(&file) {
                log::warn!("Captions in some languages lack a font, {} cannot be read: {error}", file.display());
            }
        }
        let unlisted = names(&db).filter(|name| !installed.contains(name)).collect();
        if let Some(dir) = added_fonts_dir() {
            db.load_fonts_dir(dir);
        }
        Self { version, unlisted, ..Self::with_fonts(locale, db) }
    }

    /// Reads the fonts again when one was added since.
    pub fn refresh(&mut self) {
        if self.version != fonts_version() {
            *self = Self { stats: self.stats, ..Self::new() };
        }
    }

    /// A renderer with the installed fonts in `db` and the bundled ones.
    fn with_fonts(locale: String, db: cosmic_text::fontdb::Database) -> Self {
        let (fonts, families) = font_system(locale, db);
        Self {
            fonts,
            version: fonts_version(),
            families,
            unlisted: HashSet::new(),
            weights: HashMap::new(),
            swash: SwashCache::new(),
            cache: HashMap::new(),
            layouts: HashMap::new(),
            stats: TextStats::default(),
        }
    }

    /// Bundled families first, then installed families, each group sorted and unique.
    pub fn font_families(&self) -> Vec<String> {
        let system: BTreeSet<&str> = self
            .families
            .iter()
            .filter(|name| !self.unlisted.contains(*name))
            .map(String::as_str)
            .filter(|name| !BUNDLED_FONT_FAMILIES.contains(name))
            .collect();
        BUNDLED_FONT_FAMILIES.iter().copied().chain(system).map(str::to_owned).collect()
    }

    /// The files `family` is drawn from, none for each of its faces that comes with Nuzky.
    pub fn files_of(&self, family: &str) -> Vec<Option<PathBuf>> {
        use cosmic_text::fontdb::Source;
        let faces = self.fonts.db().faces().filter(|face| face.families.iter().any(|(name, _)| name == family));
        let file = |source: &Source| match source {
            Source::File(path) | Source::SharedFile(path, _) => Some(path.clone()),
            Source::Binary(_) => None,
        };
        faces.map(|face| file(&face.source)).collect()
    }

    /// Whether text in `family` is drawn in it: bundled and installed families match by exact name.
    /// Text in any other family is drawn in `DEFAULT_FAMILY`.
    pub fn has_family(&self, family: &str) -> bool {
        self.families.contains(family)
    }

    fn family<'a>(&self, name: Option<&'a str>) -> Family<'a> {
        match name {
            Some(name) if self.has_family(name) => Family::Name(name),
            _ => Family::SansSerif,
        }
    }

    fn weight_ranges(&mut self, family: Family) -> &[(u16, u16)] {
        let name = match family {
            Family::Name(name) => name,
            _ => DEFAULT_FAMILY,
        };
        if !self.weights.contains_key(name) {
            let ranges = weight_ranges(self.fonts.db(), name);
            self.weights.insert(name.to_owned(), ranges);
        }
        &self.weights[name]
    }

    /// The family and weight all of `text` is drawn in: those of `style`, or of a bundled font when the style's lacks some
    /// of its letters. Otherwise a Greek word in Anton would be drawn in two fonts, letter by letter, and the second
    /// one differ between computers.
    fn drawn_in(&mut self, text: &str, style: &TextStyle) -> (Option<String>, Weight) {
        let asked = style.font_family.as_deref().filter(|name| self.has_family(name)).map(str::to_owned);
        let others = text.chars().any(|c| c > '\u{17f}' && has_bundled_letters(c));
        if !others || self.covers(asked.as_deref().unwrap_or(DEFAULT_FAMILY), text) {
            let weight = self.draw_weight(self.family(asked.as_deref()), style.weight());
            return (asked, weight);
        }
        let asked = asked.unwrap_or_default();
        let narrow = NARROW_FAMILIES.contains(&asked.as_str());
        let stand_in = match narrow && self.covers(NARROW_STAND_IN, text) {
            true => NARROW_STAND_IN,
            false => DEFAULT_FAMILY,
        };
        let wanted = if narrow { 700 } else { style.weight() };
        let weight = self.draw_weight(Family::Name(stand_in), wanted);
        (Some(stand_in.to_owned()), weight)
    }

    /// The codes of the caption languages this device has no font for.
    pub fn undrawn_languages(&mut self) -> Vec<&'static str> {
        let undrawn = |language: &&CaptionLanguage| !self.can_draw(&language.native, &language.code);
        CAPTION_LANGUAGES.iter().filter(undrawn).map(|language| language.code.as_str()).collect()
    }

    /// Whether every letter of `text` is drawn, by a bundled font or by one of this device.
    fn can_draw(&mut self, text: &str, language: &str) -> bool {
        self.refresh();
        let style = TextStyle { language: Some(language.into()), ..crate::edit::caption_presets()[0].style.clone() };
        let drawn: Vec<Range<usize>> = self.script_runs(text, &style).into_iter().map(|(run, ..)| run).collect();
        text.char_indices().all(|(at, c)| Script::of(c).is_none() || drawn.iter().any(|run| run.contains(&at)))
    }

    /// The stretches of `text` in writing no bundled font has, each with the one installed family and the weight all of
    /// it is drawn in. Left to fall back letter by letter, a Chinese caption came out in three fonts.
    fn script_runs(&mut self, text: &str, style: &TextStyle) -> Vec<(Range<usize>, String, Weight)> {
        let mut runs: Vec<(Range<usize>, Script)> = Vec::new();
        for (at, c) in text.char_indices() {
            let end = at + c.len_utf8();
            match (Script::of(c), runs.last_mut()) {
                (Some(script), Some((range, same))) if *same == script && range.end == at => range.end = end,
                (Some(script), _) => runs.push((at..end, script)),
                (None, Some((range, _))) if c == JOINER && range.end == at => range.end = end,
                (None, _) => {}
            }
        }
        let kana = text.chars().any(|c| matches!(c, '\u{3041}'..='\u{30ff}'));
        let mut chosen: HashMap<Script, Option<(String, Weight)>> = HashMap::new();
        let mut drawn = Vec::new();
        for (range, script) in runs {
            let choice = chosen.entry(script).or_insert_with(|| {
                let letters: String = text.chars().filter(|&c| Script::of(c) == Some(script)).collect();
                let japanese = kana || style.language.as_deref() == Some("ja");
                let here = script.families(japanese).iter().filter(|name| self.has_family(name));
                let family = here.copied().find(|name| self.draws(name, &letters))?;
                let weight = if style.weight() == 400
                    && style.font_family.as_deref().is_some_and(|name| NARROW_FAMILIES.contains(&name))
                {
                    700
                } else {
                    style.weight()
                };
                Some((family.to_owned(), self.draw_weight(Family::Name(family), weight)))
            });
            if let Some((family, weight)) = choice {
                drawn.push((range, family.clone(), *weight));
            }
        }
        drawn
    }

    /// Whether `family` has every character of `text`, in outlines that can be drawn: the Chinese font of newer iPhones
    /// keeps them in a format of its own, which comes out empty.
    fn draws(&self, family: &str, text: &str) -> bool {
        use cosmic_text::skrifa::{FontRef, MetadataProvider};
        let db = self.fonts.db();
        let face = db.faces().find(|face| face.families.iter().any(|(name, _)| name == family));
        let all = face.and_then(|face| {
            db.with_face_data(face.id, |data, index| {
                let font = FontRef::from_index(data, index).ok()?;
                let charmap = font.charmap();
                Some(font.outline_glyphs().format().is_some() && text.chars().all(|c| charmap.map(c).is_some()))
            })
        });
        all.flatten().unwrap_or(false)
    }

    /// Whether `family` has every Latin, Greek and Cyrillic letter of `text`.
    fn covers(&self, family: &str, text: &str) -> bool {
        self.draws(family, &text.chars().filter(|&c| has_bundled_letters(c)).collect::<String>())
    }

    fn draw_weight(&mut self, family: Family, wanted: u16) -> Weight {
        nearest_weight(self.weight_ranges(family), wanted)
    }

    /// The weights from 100 to 900 a text in `family` can pick, each drawn as the family's nearest one.
    pub fn font_weights(&mut self, family: Option<&str>) -> Vec<u16> {
        self.refresh();
        let family = self.family(family);
        let mut weights: Vec<u16> = self
            .weight_ranges(family)
            .iter()
            .flat_map(|&(min, max)| {
                let round = |w: u16| ((w + 50) / 100 * 100).clamp(100, 900);
                (round(min)..=round(max)).step_by(100)
            })
            .collect();
        weights.sort_unstable();
        weights.dedup();
        weights
    }

    /// Renders `text` with `style` scaled by `scale` (output pixels per canvas pixel).
    /// `max_width` is the wrap width in output pixels at the requested scale.
    pub fn render(&mut self, text: &str, style: &TextStyle, scale: f32, max_width: f32) -> TextImage {
        self.render_spoken(text, style, scale, max_width, None, &[])
    }

    /// Like `render`, with the words at byte ranges `keys` of `text` filled in `style.keywords`' colour
    /// (`KEYWORD_COLOR` without it) and the word at `spoken` in `style.highlight`, over a key word too.
    /// Every variant uses the same layout, so the size and wrapping never change between words. The
    /// layout is kept, so a new spoken word only repaints colours; shaping, glyph rasterising and the
    /// outline happen once per text, never per frame.
    pub fn render_spoken(
        &mut self,
        text: &str,
        style: &TextStyle,
        scale: f32,
        max_width: f32,
        spoken: Option<Range<usize>>,
        keys: &[Range<usize>],
    ) -> TextImage {
        self.draw(text, style, scale, max_width, spoken, keys, None)
    }

    /// Like `render_spoken` while the letters come in: `ages` is how long ago each byte of `text` did (`letter_ages`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_arriving(
        &mut self,
        text: &str,
        style: &TextStyle,
        scale: f32,
        max_width: f32,
        spoken: Option<Range<usize>>,
        keys: &[Range<usize>],
        ages: &[f32],
    ) -> TextImage {
        self.draw(text, style, scale, max_width, spoken, keys, Some(Reveal::Arrive(ages)))
    }

    /// Like `render_spoken` while the words fade in: `ages` is how long ago each byte of `text` was said
    /// (`word_fade_ages`).
    #[allow(clippy::too_many_arguments)]
    pub fn render_fading(
        &mut self,
        text: &str,
        style: &TextStyle,
        scale: f32,
        max_width: f32,
        spoken: Option<Range<usize>>,
        keys: &[Range<usize>],
        ages: &[f32],
    ) -> TextImage {
        self.draw(text, style, scale, max_width, spoken, keys, Some(Reveal::WordFade(ages)))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        text: &str,
        style: &TextStyle,
        scale: f32,
        max_width: f32,
        spoken: Option<Range<usize>>,
        keys: &[Range<usize>],
        reveal: Option<Reveal<'_>>,
    ) -> TextImage {
        self.refresh();
        let karaoke = style.highlight.is_some()
            || style.keywords.is_some()
            || !keys.is_empty()
            || style.arrive_from.is_some()
            || style.word_fade;
        // Key words on a line of their own are laid out apart, so which words are key is part of the layout.
        let own_line = style.key_line().filter(|_| !keys.is_empty());
        let spoken = spoken.filter(|range| style.highlight.is_some() && range.start < range.end);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut h);
        format!("{style:?}").hash(&mut h);
        scale.to_bits().hash(&mut h);
        max_width.to_bits().hash(&mut h);
        if own_line.is_some() {
            keys.hash(&mut h);
        }
        let layout_key = h.finish();
        spoken.hash(&mut h);
        keys.hash(&mut h);
        let key = h.finish();
        if reveal.is_none()
            && let Some(img) = self.cache.get(&key)
        {
            return img.clone();
        }
        let img = if karaoke {
            let layout = match self.layouts.get(&layout_key) {
                Some(layout) => layout.clone(),
                None => {
                    let layout = Arc::new(match &own_line {
                        Some(big) => self.lay_out_lines(text, style, big, keys, scale, max_width),
                        None => self.lay_out(text, style, scale, max_width),
                    });
                    if self.layouts.len() >= 64
                        || self.layouts.values().map(|l| l.bytes()).sum::<usize>() + layout.bytes()
                            > MAX_LAYOUT_CACHE_BYTES
                    {
                        self.layouts.clear();
                    }
                    self.layouts.insert(layout_key, layout.clone());
                    layout
                }
            };
            let spoken = spoken.map(|range| self.word_mask(&layout, &[range]));
            let keys = (!keys.is_empty()).then(|| self.word_mask(&layout, keys));
            match reveal {
                Some(Reveal::Arrive(ages)) => {
                    return self.paint_arriving(&layout, style, keys.as_deref(), spoken.as_deref(), ages);
                }
                Some(Reveal::WordFade(ages)) => {
                    return self.paint_word_fade(&layout, style, keys.as_deref(), spoken.as_deref(), ages);
                }
                None => self.paint(&layout, style, keys.as_deref(), spoken.as_deref()),
            }
        } else {
            let layout = self.lay_out(text, style, scale, max_width);
            self.paint(&layout, style, None, None)
        };
        if self.cache.len() >= 512
            || self.cache.values().map(|text| text.image.data.len()).sum::<usize>() + img.image.data.len()
                > MAX_TEXT_CACHE_BYTES
        {
            self.cache.clear();
        }
        self.cache.insert(key, img.clone());
        img
    }

    /// How wide `text` is on one line in `style` with its outline and box, in canvas pixels before a transform's scale:
    /// it stays on one line while this is no more than the wrap width.
    pub fn line_width(&mut self, text: &str, style: &TextStyle) -> f32 {
        self.refresh();
        let size = finite_clamp(style.font_size, 1.0, MAX_GLYPH_PX / MIN_RASTER_SCALE);
        let line = TextStyle { max_lines: Some(1), ..style.clone() };
        let (buffer, ..) = self.shape(text, &line, size, MAX_LAYOUT_SIDE, Align::Left);
        buffer.layout_runs().map(|run| run.line_w).fold(0.0, f32::max) + 2.0 * text_pad(style, size)
    }

    /// How often text was laid out and painted since the renderer started, for benchmarks.
    pub fn stats(&self) -> TextStats {
        self.stats
    }

    /// Coverage of the glyphs whose characters start inside `ranges`, words of the text.
    fn word_mask(&mut self, layout: &Layout, ranges: &[Range<usize>]) -> Vec<u8> {
        let (w, h) = (layout.w, layout.h);
        let mut mask = vec![0u8; w * h];
        for glyph in layout.glyphs.iter().filter(|glyph| ranges.iter().any(|range| range.contains(&glyph.start))) {
            stamp(&mut self.swash, &mut self.fonts, glyph, &mut mask, None, w, h, 1.0);
        }
        mask
    }

    /// `text` in the glyphs of `style` at `size`, wrapped at `wrap`, the byte of the shown text each of its lines starts at,
    /// and for each byte shown the byte typed when the case changed it.
    fn shape(
        &mut self,
        text: &str,
        style: &TextStyle,
        size: f32,
        wrap: f32,
        align: Align,
    ) -> (Buffer, Vec<usize>, Option<Vec<usize>>) {
        let letter_spacing = letter_spacing(text, style);
        let line_spacing = finite_clamp(style.line_spacing, *LINE_SPACING.start(), *LINE_SPACING.end()) * size;
        let line_height = size * 1.2 + line_spacing;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line_height));
        let one_line = style.max_lines == Some(1);
        buffer.set_size(Some(wrap), Some((MAX_TEXT_LINES * line_height).max(MAX_LAYOUT_SIDE)));
        let (family, weight) = self.drawn_in(text, style);
        let family = family.as_deref().map_or(Family::SansSerif, Family::Name);
        let mut attrs = Attrs::new().family(family).weight(weight);
        if letter_spacing != 0.0 {
            // As in CSS: spaced letters do not join into ligatures, so "ffi" spreads like the letters around it.
            let mut features = FontFeatures::new();
            features.disable(FeatureTag::STANDARD_LIGATURES).disable(FeatureTag::CONTEXTUAL_LIGATURES);
            attrs = attrs.letter_spacing(letter_spacing).font_features(features);
        }
        let text = if text.trim().is_empty() { " " } else { text };
        let (text, shown_to_typed) =
            cased(text, style.letter_case, matches!(style.language.as_deref(), Some("tr" | "az")));
        let (text, shown_to_typed) =
            if one_line { (text, shown_to_typed) } else { kept_together(text, shown_to_typed) };
        buffer.set_wrap(if one_line { Wrap::None } else { Wrap::Word });
        buffer.set_text(&text, &attrs, Shaping::Advanced, Some(align));
        let requests = emoji_requests(&text);
        let joiners: Vec<_> = match letter_spacing != 0.0 {
            true => text.match_indices(JOINER).map(|(at, joiner)| at..at + joiner.len()).collect(),
            false => Vec::new(),
        };
        let scripts = self.script_runs(&text, style);
        if !requests.is_empty() || !joiners.is_empty() || !scripts.is_empty() {
            // Per line of `set_text`, which splits lines as `LineIter` does; `set_rich_text` splits them otherwise.
            let emoji = attrs.clone().family(Family::Name(EMOJI_FAMILY));
            for ((range, _), line) in LineIter::new(&text).zip(buffer.lines.iter_mut()) {
                let mut list = AttrsList::new(&attrs);
                for (run, family, weight) in
                    scripts.iter().filter(|(run, ..)| range.start <= run.start && run.end <= range.end)
                {
                    let drawn = attrs.clone().family(Family::Name(family)).weight(*weight);
                    list.add_span(run.start - range.start..run.end - range.start, &drawn);
                }
                for run in requests.iter().filter(|run| range.start <= run.start && run.end <= range.end) {
                    list.add_span(run.start - range.start..run.end - range.start, &emoji);
                }
                // What is not drawn takes no room either.
                for joiner in joiners.iter().filter(|at| range.start <= at.start && at.end <= range.end) {
                    let at = joiner.start - range.start..joiner.end - range.start;
                    let none = list.get_span(at.start).letter_spacing(0.0);
                    let none = cosmic_text::AttrsOwned::new(&none);
                    list.add_span(at, &none.as_attrs());
                }
                line.set_attrs_list(list);
            }
        }
        buffer.shape_until_scroll(&mut self.fonts, false);
        let line_starts = LineIter::new(&text).map(|(range, _)| range.start).collect();
        (buffer, line_starts, shown_to_typed)
    }

    /// The narrowest width `text` takes as many lines at as in `laid`, which wrapped at `wrap`: its lines are then as even
    /// as its words allow.
    fn even_wrap(&mut self, text: &str, style: &TextStyle, size: f32, wrap: f32, laid: &Buffer) -> f32 {
        let lines = laid.layout_runs().count();
        let total: f32 = laid.layout_runs().map(|run| run.line_w).sum();
        let (mut narrow, mut wide) = (total / lines as f32 * 0.9, wrap);
        while wide - narrow > EVEN_WITHIN * size {
            let width = (narrow + wide) / 2.0;
            let (buffer, ..) = self.shape(text, style, size, width, Align::Left);
            let fits = buffer.layout_runs().count() <= lines && buffer.layout_runs().all(|run| run.line_w <= width);
            if fits { wide = width } else { narrow = width }
        }
        wide
    }

    /// Shapes `text`, rasterises its glyphs into one coverage mask and dilates it for the outline.
    fn lay_out(&mut self, text: &str, style: &TextStyle, scale: f32, max_width: f32) -> Layout {
        self.stats.layouts += 1;
        let (typed, requested_width) = (text, max_width);
        // Layout stays in canvas pixels; only glyph rasterisation uses the output scale.
        let wanted = finite_clamp(scale, MIN_RASTER_SCALE, MAX_RASTER_SCALE);
        let size = finite_clamp(style.font_size, 1.0, MAX_GLYPH_PX / MIN_RASTER_SCALE);
        let stroke = outline(style, size);
        let max_width = finite_clamp(max_width / wanted, 1.0, MAX_LAYOUT_SIDE);
        let letter_spacing = letter_spacing(text, style);
        let line_spacing = finite_clamp(style.line_spacing, *LINE_SPACING.start(), *LINE_SPACING.end()) * size;
        let shadow = style.shadow.as_ref().map(|shadow| shadow.in_pixels(size));
        let text_pad = text_pad(style, size);
        // The image grows by the shadow's reach on every side, so the text stays at the layer's centre.
        let room = shadow.map_or(0.0, |((dx, dy), blur)| (dx.abs().max(dy.abs()) + blur).ceil());
        let pad = (text_pad + room) as i32;

        // Text wraps where it would without a shadow.
        let mut wrap = (max_width - 2.0 * text_pad).max(size);
        let align = match style.align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
        };
        let (mut buffer, mut line_starts, mut shown_to_typed) = self.shape(text, style, size, wrap, align);
        if style.even_lines && buffer.lines.len() == 1 && buffer.layout_runs().count() > 1 {
            let even = self.even_wrap(text, style, size, wrap, &buffer);
            if even < wrap {
                wrap = even;
                (buffer, line_starts, shown_to_typed) = self.shape(text, style, size, wrap, align);
            }
        }

        let mut line_w: f32 = 0.0;
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        let mut text_h: f32 = 0.0;
        for run in buffer.layout_runs() {
            line_w = line_w.max(run.line_w);
            for glyph in run.glyphs {
                left = left.min(glyph.x);
                right = right.max(glyph.x + glyph.w - letter_spacing * size);
            }
            text_h = text_h.max(run.line_top + size * 1.2);
        }
        let typed_lines = buffer.lines.len();
        let most = style.max_lines.map_or(usize::MAX, |most| usize::from(most).max(typed_lines));
        // A word never breaks inside: one wider than the wrap width shrinks the whole text until it fits.
        let fit = (wrap / line_w).min(if buffer.layout_runs().count() > most { 0.95 } else { 1.0 });
        if fit < 0.999 && size * fit >= 1.0 {
            let mut fitted = style.clone();
            fitted.font_size = size * fit;
            fitted.stroke_width = stroke * fit;
            return self.lay_out(typed, &fitted, scale, requested_width);
        }
        // Glyphs line up inside `wrap`, so crop to the widest line. Every line ends in the letter spacing
        // after its last letter, which is not drawn. Pulled closer than their own width, letters reach past the
        // line, so the crop follows the letters. Line spacing goes only between lines: cosmic-text centres each
        // line in its height, so the glyphs move up by half the spacing and the last line ends as without.
        let (x0, line_w) = if letter_spacing < 0.0 && left <= right {
            (left, right - left)
        } else {
            let start = match style.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => (wrap - line_w) / 2.0,
                TextAlign::Right => wrap - line_w,
            };
            (start, (line_w - letter_spacing * size).max(0.0))
        };
        let shift = pad as f32 - x0.floor();
        let mut glyphs = Vec::new();
        for run in buffer.layout_runs() {
            // Glyph positions name the byte of their line; lines start where cosmic-text split the text.
            let line_start = line_starts.get(run.line_i).copied().unwrap_or(usize::MAX / 2);
            for glyph in run.glyphs {
                let shown = line_start + glyph.start;
                let start = shown_to_typed.as_ref().map_or(shown, |typed| typed.get(shown).copied().unwrap_or(shown));
                let at = (shift, run.line_y - line_spacing / 2.0 + pad as f32);
                glyphs.push(Laid { glyph: glyph.clone(), start, at, size });
            }
        }
        let canvas = (line_w.ceil() + 2.0 * pad as f32, text_h.ceil() + 2.0 * pad as f32);
        self.rasterise(glyphs, canvas, wanted, (size, stroke, room, shadow), style)
    }

    /// Lays out a text whose key words stand on lines of their own in the style `big`: the words before them over the
    /// line's left part and those after under its right one, close together, so they read as one block.
    fn lay_out_lines(
        &mut self,
        text: &str,
        style: &TextStyle,
        big: &TextStyle,
        keys: &[Range<usize>],
        scale: f32,
        max_width: f32,
    ) -> Layout {
        self.stats.layouts += 1;
        let wanted = finite_clamp(scale, MIN_RASTER_SCALE, MAX_RASTER_SCALE);
        let size = finite_clamp(style.font_size, 1.0, MAX_GLYPH_PX / MIN_RASTER_SCALE);
        let stroke = outline(style, size);
        let shadow = style.shadow.as_ref().map(|shadow| shadow.in_pixels(size));
        let text_pad = text_pad(style, size);
        let room = shadow.map_or(0.0, |((dx, dy), blur)| (dx.abs().max(dy.abs()) + blur).ceil());
        let pad = text_pad + room;
        let wrap = (finite_clamp(max_width / wanted, 1.0, MAX_LAYOUT_SIDE) - 2.0 * text_pad).max(size);
        let mut lines: Vec<Line> = Vec::new();
        for (key, part) in parts(text, keys) {
            let own = if key { big } else { style };
            let mut own_size = finite_clamp(own.font_size, 1.0, MAX_GLYPH_PX / MIN_RASTER_SCALE);
            let mut laid = self.shape(&text[part.clone()], own, own_size, wrap, Align::Left);
            let widest = laid.0.layout_runs().map(|run| run.line_w).fold(0.0, f32::max);
            if widest > wrap {
                own_size = (own_size * wrap / widest * 0.995).max(1.0);
                laid = self.shape(&text[part.clone()], own, own_size, wrap, Align::Left);
            }
            if own.even_lines && laid.0.lines.len() == 1 && laid.0.layout_runs().count() > 1 {
                let even = self.even_wrap(&text[part.clone()], own, own_size, wrap, &laid.0);
                laid = self.shape(&text[part.clone()], own, own_size, even.min(wrap), Align::Left);
            }
            let (buffer, line_starts, shown_to_typed) = laid;
            for run in buffer.layout_runs() {
                let line_start = line_starts.get(run.line_i).copied().unwrap_or(usize::MAX / 2);
                let left = run.glyphs.iter().map(|g| g.x).fold(f32::MAX, f32::min);
                let right = run.glyphs.iter().map(|g| g.x + g.w).fold(f32::MIN, f32::max);
                if left >= right {
                    continue;
                }
                let glyphs = run.glyphs.iter().map(|glyph| {
                    let shown = line_start + glyph.start;
                    let typed = |typed: &Vec<usize>| typed.get(shown).copied().unwrap_or(shown);
                    let start = part.start + shown_to_typed.as_ref().map_or(shown, typed);
                    Laid { glyph: glyph.clone(), start, at: (-left, 0.0), size: own_size }
                });
                lines.push((key, right - left, own_size, glyphs.collect()));
            }
        }
        let block = lines.iter().filter(|line| line.0).map(|line| line.1).fold(0.0, f32::max);
        let first_key = lines.iter().position(|line| line.0).unwrap_or(0);
        let mut baseline = 0.0;
        let mut glyphs = Vec::new();
        let (mut low, mut high, mut bottom) = (0.0f32, 0.0f32, 0.0f32);
        for (i, (key, width, own_size, laid)) in lines.into_iter().enumerate() {
            baseline += if i == 0 { own_size } else { size * LINE_GAP + own_size * CAP_HEIGHT };
            // Beside the middle by a little, and only as far as the line stays over the key words.
            let aside = ((block - width) / 2.0).clamp(0.0, block * ASIDE);
            let x = if key { -width / 2.0 } else { -width / 2.0 + if i < first_key { -aside } else { aside } };
            (low, high) = (low.min(x), high.max(x + width));
            bottom = baseline + own_size * 0.25;
            glyphs.extend(laid.into_iter().map(|g| Laid { at: (g.at.0 + x, baseline), ..g }));
        }
        // The key words stay at the layer's middle, whichever side the others reach out on.
        let half = high.max(-low);
        for glyph in &mut glyphs {
            glyph.at = (glyph.at.0 + half + pad, glyph.at.1 + pad);
        }
        let canvas = ((2.0 * half).ceil() + 2.0 * pad, bottom.ceil() + 2.0 * pad);
        self.rasterise(glyphs, canvas, wanted, (size, stroke, room, shadow), style)
    }

    /// Draws laid out glyphs into the masks of a picture `canvas` canvas pixels large.
    fn rasterise(
        &mut self,
        laid: Vec<Laid>,
        (canvas_w, canvas_h): (f32, f32),
        wanted: f32,
        (size, stroke, room, shadow): Sizes,
        style: &TextStyle,
    ) -> Layout {
        let (canvas_w, canvas_h) = (canvas_w.max(1.0), canvas_h.max(1.0));
        let largest = laid.iter().map(|glyph| glyph.size).fold(size, f32::max);
        // Large text gets a coarser raster rather than a smaller font or a cropped bitmap.
        let mut scale = wanted
            .min(MAX_GLYPH_PX / largest)
            .min(MAX_RASTER_SIDE as f32 / canvas_w.max(canvas_h))
            .min((MAX_RASTER_PIXELS as f32 / (canvas_w * canvas_h)).sqrt())
            .max(MIN_RASTER_SCALE);
        let pixels = |scale: f32| ((canvas_w * scale).ceil() as usize, (canvas_h * scale).ceil() as usize);
        // Rounding up can overshoot a limit by a pixel.
        while scale > MIN_RASTER_SCALE
            && let (w, h) = pixels(scale)
            && (w.max(h) > MAX_RASTER_SIDE || w * h > MAX_RASTER_PIXELS)
        {
            scale = (scale * 0.999).max(MIN_RASTER_SCALE);
        }
        // Pathological text below the minimum scale is clipped before any allocation.
        let (w, h) = pixels(scale);
        let w = w.clamp(1, MAX_RASTER_SIDE);
        let h = h.clamp(1, MAX_RASTER_SIDE.min(MAX_RASTER_PIXELS / w));

        let mut fill = vec![0u8; w * h];
        let mut colour = Vec::new();
        let mut glyphs = Vec::new();
        for Laid { glyph, start, at, size } in laid {
            let physical = glyph.physical((at.0 * scale, at.1 * scale), scale);
            let placed = Placed { start, key: physical.cache_key, x: physical.x, y: physical.y, size: size * scale };
            stamp(&mut self.swash, &mut self.fonts, &placed, &mut fill, Some(&mut colour), w, h, 1.0);
            glyphs.push(placed);
        }

        let outline = if stroke > 0.0 { Some(dilate(&fill, w, h, stroke * scale)) } else { None };
        let cast = shadow.map(|((dx, dy), blur)| ((dx * scale).round(), (dy * scale).round(), blur * scale));
        let shadow = cast.map(|cast| cast_shadow(outline.as_ref().unwrap_or(&fill), w, h, cast));
        let inset = room * scale;
        let radius =
            (finite_clamp(style.box_radius, 0.0, 1.0) * size * scale).min((w.min(h) as f32 - 2.0 * inset) / 2.0);
        let colour = (!colour.is_empty()).then_some(colour);
        Layout {
            w,
            h,
            scale,
            radius: radius.max(0.0),
            inset,
            fill,
            colour,
            outline,
            shadow,
            glyphs,
            stroke: stroke * scale,
            cast,
        }
    }

    /// Paints `layout` while its letters come in: each sharpens out of a blur, rises into place and turns from
    /// `style.arrive_from` into its own colour.
    fn paint_arriving(
        &mut self,
        layout: &Layout,
        style: &TextStyle,
        keys: Option<&[u8]>,
        spoken: Option<&[u8]>,
        ages: &[f32],
    ) -> TextImage {
        let (w, h) = (layout.w, layout.h);
        let mut fill = vec![0u8; w * h];
        let mut colour = Vec::new();
        let mut new = vec![0u8; w * h];
        for glyph in &layout.glyphs {
            let age = ages.get(glyph.start).copied().unwrap_or(f32::MAX);
            if age < 0.0 {
                continue;
            }
            let left = 1.0 - (age / LETTER_SHARP_S).min(1.0);
            let blurred = left * left * left;
            let fresh = (1.0 - ((age - 0.04) / LETTER_COLOUR_S).clamp(0.0, 1.0)).powi(2);
            if blurred <= 0.0 && fresh <= 0.0 {
                stamp(&mut self.swash, &mut self.fonts, glyph, &mut fill, Some(&mut colour), w, h, 1.0);
                continue;
            }
            let reach = blurred * 0.16 * glyph.size;
            let Some((x0, y0, side_w, side_h)) = self.glyph_box(glyph, reach.ceil() as i32 + 1) else {
                stamp(&mut self.swash, &mut self.fonts, glyph, &mut fill, Some(&mut colour), w, h, 1.0);
                continue;
            };
            let mut own = vec![0u8; side_w * side_h];
            let here = Placed { x: glyph.x - x0, y: glyph.y - y0, ..*glyph };
            stamp(&mut self.swash, &mut self.fonts, &here, &mut own, None, side_w, side_h, 1.0);
            box_blur(&mut own, side_w, side_h, reach);
            let rise = reach.round() as i32;
            for y in 0..side_h {
                let to_y = y as i32 + y0 + rise;
                if to_y < 0 || to_y >= h as i32 {
                    continue;
                }
                for x in 0..side_w {
                    let to_x = x as i32 + x0;
                    if to_x < 0 || to_x >= w as i32 {
                        continue;
                    }
                    let cover = f32::from(own[y * side_w + x]) * (1.0 - blurred);
                    let i = to_y as usize * w + to_x as usize;
                    if cover > f32::from(fill[i]) {
                        (fill[i], new[i]) = (cover.round() as u8, (fresh * 255.0).round() as u8);
                    }
                }
            }
        }
        let colour = (!colour.is_empty()).then_some(colour);
        let (keys, spoken) = faded_masks(layout, &fill, keys, spoken);
        let now = revealed_layout(layout, fill, colour);
        self.paint_mixed(&now, style, keys.as_deref(), spoken.as_deref(), Some(&new))
    }

    /// Paints `layout` while its words fade in from invisible: glyph coverage scales with each byte's age, with no
    /// blur, rise or colour shift. The outline and shadow fade in with the letters.
    fn paint_word_fade(
        &mut self,
        layout: &Layout,
        style: &TextStyle,
        keys: Option<&[u8]>,
        spoken: Option<&[u8]>,
        ages: &[f32],
    ) -> TextImage {
        let (w, h) = (layout.w, layout.h);
        let mut fill = vec![0u8; w * h];
        let mut colour = Vec::new();
        for glyph in &layout.glyphs {
            let age = ages.get(glyph.start).copied().unwrap_or(f32::MAX);
            if age < 0.0 {
                continue;
            }
            let t = (age / WORD_FADE_S).clamp(0.0, 1.0);
            let alpha = 1.0 - (1.0 - t) * (1.0 - t);
            if alpha <= 0.0 {
                continue;
            }
            stamp(&mut self.swash, &mut self.fonts, glyph, &mut fill, Some(&mut colour), w, h, alpha);
        }
        let colour = (!colour.is_empty()).then_some(colour);
        let (keys, spoken) = faded_masks(layout, &fill, keys, spoken);
        let now = revealed_layout(layout, fill, colour);
        self.paint_mixed(&now, style, keys.as_deref(), spoken.as_deref(), None)
    }

    /// The pixels `glyph` covers with `room` around them, as left, top, width and height; `None` for one without any,
    /// such as a space, and for one drawn in colours of its own.
    fn glyph_box(&mut self, glyph: &Placed, room: i32) -> Option<(i32, i32, usize, usize)> {
        let image = self.swash.get_image(&mut self.fonts, glyph.key).as_ref()?;
        let place = image.placement;
        if image.content == SwashContent::Color || place.width == 0 || place.height == 0 {
            return None;
        }
        let side = |length: u32| (length as i32 + 2 * room) as usize;
        Some((glyph.x + place.left - room, glyph.y - place.top - room, side(place.width), side(place.height)))
    }

    /// Colours a layout: box, outline, then the fill, with the key words' coverage in the keyword colour and
    /// the spoken word's in the highlight.
    fn paint(&mut self, layout: &Layout, style: &TextStyle, keys: Option<&[u8]>, spoken: Option<&[u8]>) -> TextImage {
        self.paint_mixed(layout, style, keys, spoken, None)
    }

    /// `paint`, with the letters `new` says in the colour they come from by that much.
    fn paint_mixed(
        &mut self,
        layout: &Layout,
        style: &TextStyle,
        keys: Option<&[u8]>,
        spoken: Option<&[u8]>,
        new: Option<&[u8]>,
    ) -> TextImage {
        self.stats.paints += 1;
        let Layout { w, h, scale, radius, inset, ref fill, ref colour, ref outline, ref shadow, .. } = *layout;
        let fill_c = parse_color(&style.color);
        let shadow_c = style.shadow.as_ref().map(|shadow| {
            let [r, g, b, a] = parse_color(&shadow.color);
            [r, g, b, a * finite_clamp(shadow.opacity, 0.0, 1.0)]
        });
        let stroke_c = parse_color(&style.stroke_color);
        let bg_c = style.background.as_deref().map(parse_color);
        let highlight_c = style.highlight.as_deref().map(parse_color).unwrap_or(fill_c);
        let new_c = style.arrive_from.as_deref().map(parse_color).unwrap_or(fill_c);
        let key_c = parse_color(style.keywords.as_ref().map_or(KEYWORD_COLOR, |k| &k.color));
        // The share of a fill pixel a mask's glyphs cover.
        let share =
            |mask: Option<&[u8]>, i: usize| mask.map_or(0.0, |m| (m[i] as f32 / fill[i].max(1) as f32).min(1.0));

        // Premultiplied "over" compositing, converted back to straight alpha at the end.
        let mut out = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let covered = |mask: &Option<Vec<u8>>| mask.as_ref().is_some_and(|mask| mask[i] > 0);
                if bg_c.is_none() && fill[i] == 0 && colour.is_none() && !covered(shadow) && !covered(outline) {
                    continue;
                }
                let mut acc = [0f32; 4];
                let mut over = |c: [f32; 4], cov: f32| {
                    let a = c[3] * cov;
                    for k in 0..3 {
                        acc[k] = c[k] * a + acc[k] * (1.0 - a);
                    }
                    acc[3] = a + acc[3] * (1.0 - a);
                };
                if let Some(bg) = bg_c {
                    let (x, y) = (x as f32 + 0.5 - inset, y as f32 + 0.5 - inset);
                    over(bg, rounded_rect_coverage(x, y, w as f32 - 2.0 * inset, h as f32 - 2.0 * inset, radius));
                }
                if let (Some(s), Some(c)) = (shadow, shadow_c) {
                    over(c, s[i] as f32 / 255.0);
                }
                if let Some(o) = outline {
                    over(stroke_c, o[i] as f32 / 255.0);
                }
                // A word's glyphs cover the same pixels as in the fill mask; where a neighbour's edge
                // overlaps them, the colours mix by coverage.
                if fill[i] > 0 {
                    let (key, lit) = (share(keys, i), share(spoken, i));
                    let fresh = new.map_or(0.0, |new| f32::from(new[i]) / 255.0);
                    let c: [f32; 4] = std::array::from_fn(|k| {
                        let base = fill_c[k] + (key_c[k] - fill_c[k]) * key;
                        let own = base + (highlight_c[k] - base) * lit;
                        own + (new_c[k] - own) * fresh
                    });
                    over(c, fill[i] as f32 / 255.0);
                }
                if let Some(c) = colour
                    && let [r, g, b, a] = c[i * 4..i * 4 + 4]
                    && a > 0
                {
                    over([r, g, b, 255].map(|v| v as f32 / 255.0), a as f32 / 255.0);
                }
                if acc[3] > 0.0 {
                    let o = &mut out[i * 4..i * 4 + 4];
                    for k in 0..3 {
                        o[k] = ((acc[k] / acc[3]).clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                    o[3] = (acc[3] * 255.0).round() as u8;
                }
            }
        }
        TextImage { image: Image::new(w as u32, h as u32, Arc::new(out)), scale }
    }
}

/// `keys` and `spoken` masks scaled to the faded `fill` of `layout`, keeping each word's share of the settled letters.
fn faded_masks(
    layout: &Layout,
    fill: &[u8],
    keys: Option<&[u8]>,
    spoken: Option<&[u8]>,
) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let settled = |mask: Option<&[u8]>| {
        mask.map(|mask| {
            let share = |i: usize| f32::from(mask[i]) / f32::from(layout.fill[i].max(1));
            (0..fill.len()).map(|i| (share(i).min(1.0) * f32::from(fill[i])).round() as u8).collect::<Vec<u8>>()
        })
    };
    (settled(keys), settled(spoken))
}

/// `layout` with `fill` and `colour` faded, its outline and shadow rebuilt from the faded letters.
fn revealed_layout(layout: &Layout, fill: Vec<u8>, colour: Option<Vec<u8>>) -> Layout {
    let (w, h) = (layout.w, layout.h);
    let outline = layout.outline.as_ref().map(|_| dilate(&fill, w, h, layout.stroke));
    let shadow = layout.cast.map(|cast| moving_shadow(outline.as_ref().unwrap_or(&fill), w, h, cast));
    Layout { fill, colour, outline, shadow, glyphs: Vec::new(), ..*layout }
}

/// Text laid out at one output scale: what every colour variant of it shares.
/// The outline's width. Callers bound the style to their picture; this only keeps it finite on the largest one.
fn outline(style: &TextStyle, size: f32) -> f32 {
    finite_clamp(style.stroke_width, 0.0, max_stroke_width(size, unit_of(MAX_CANVAS_SIDE, MAX_CANVAS_SIDE)))
}

/// Room around the text for its outline and box.
fn text_pad(style: &TextStyle, size: f32) -> f32 {
    let pad_box = if style.background.is_some() { size * 0.3 } else { 0.0 };
    outline(style, size).ceil() + pad_box.ceil() + 2.0
}

struct Layout {
    w: usize,
    h: usize,
    scale: f32,
    /// Corner radius of the background box in output pixels.
    radius: f32,
    /// Room for the shadow around the background box, in output pixels.
    inset: f32,
    /// Glyph coverage.
    fill: Vec<u8>,
    /// Colour glyphs such as emoji in their own colours, straight-alpha RGBA, when the text has any.
    colour: Option<Vec<u8>>,
    /// Glyph coverage dilated by the outline width.
    outline: Option<Vec<u8>>,
    /// The outline's coverage, or the glyphs' without one, moved and blurred.
    shadow: Option<Vec<u8>>,
    glyphs: Vec<Placed>,
    /// The outline's width, and how far the shadow falls and softens, in output pixels.
    stroke: f32,
    cast: Option<(f32, f32, f32)>,
}

impl Layout {
    fn bytes(&self) -> usize {
        let masks = 1 + usize::from(self.outline.is_some()) + usize::from(self.shadow.is_some());
        self.fill.len() * masks + self.colour.as_ref().map_or(0, Vec::len) + self.glyphs.len() * size_of::<Placed>()
    }
}

/// Byte ranges of the emoji in `text` that ask for their colour picture with U+FE0F, such as ❤️, with the rest of
/// their sequence. A font with a plain glyph for the character, as Inter has for ❤, would otherwise draw it.
fn emoji_requests(text: &str) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars.get(i + 1).is_none_or(|&(_, c)| c != '\u{FE0F}') {
            i += 1;
            continue;
        }
        let start = chars[i].0;
        i += 2;
        while let Some(&(_, c)) = chars.get(i) {
            i += match c {
                '\u{200D}' => 2,
                '\u{FE0F}' | '\u{20E3}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}' => 1,
                _ => break,
            };
        }
        runs.push(start..chars.get(i).map_or(text.len(), |&(at, _)| at));
    }
    runs
}

/// `text` as `case` draws it and, when that changed it, the byte of `text` each of its bytes comes from, so
/// karaoke and key words still find their words. `dotted_i` takes the capitals of i and ı as Turkish does.
fn cased(text: &str, case: LetterCase, dotted_i: bool) -> (std::borrow::Cow<'_, str>, Option<Vec<usize>>) {
    if case == LetterCase::None {
        return (text.into(), None);
    }
    let mut shown = String::with_capacity(text.len());
    let mut typed = Vec::with_capacity(text.len() + 1);
    let mut word_start = true;
    for (at, c) in text.char_indices() {
        let before = shown.len();
        match (case, c) {
            (LetterCase::Upper, _) if greek_capital(c).is_some() => shown.extend(greek_capital(c)),
            (LetterCase::Lower, 'I') if dotted_i => shown.push('ı'),
            (LetterCase::Lower, 'İ') => shown.push('i'),
            (LetterCase::Lower, _) => shown.extend(c.to_lowercase()),
            _ if case != LetterCase::Upper && !(word_start && c.is_alphabetic()) => shown.push(c),
            (_, 'i') if dotted_i => shown.push('İ'),
            _ => shown.extend(c.to_uppercase()),
        }
        word_start = c.is_whitespace() || (word_start && !c.is_alphanumeric());
        typed.resize(typed.len() + shown.len() - before, at);
    }
    typed.push(text.len());
    (shown.into(), Some(typed))
}

/// The capital of an accented Greek letter in a text all in capitals, which leaves the accent out.
fn greek_capital(c: char) -> Option<char> {
    Some(match c {
        'ά' | 'Ά' => 'Α',
        'έ' | 'Έ' => 'Ε',
        'ή' | 'Ή' => 'Η',
        'ί' | 'Ί' => 'Ι',
        'ό' | 'Ό' => 'Ο',
        'ύ' | 'Ύ' => 'Υ',
        'ώ' | 'Ώ' => 'Ω',
        'ΐ' => 'Ϊ',
        'ΰ' => 'Ϋ',
        _ => return None,
    })
}

/// Whether this device has the letters of caption language `code`. Only writing no bundled font has is looked for.
pub fn draws_language(code: &str) -> bool {
    let Some(language) = CAPTION_LANGUAGES.iter().find(|language| language.code == code) else { return true };
    !language.native.chars().any(|c| Script::of(c).is_some()) || TextRenderer::new().can_draw(&language.native, code)
}

/// Writing that no bundled font has, drawn in a font of the computer.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Script {
    /// Chinese characters and kana, with their punctuation.
    Cjk,
    Hangul,
    Arabic,
}

impl Script {
    fn of(c: char) -> Option<Self> {
        match c {
            _ if is_hangul(c) => Some(Self::Hangul),
            _ if is_joined(c) => Some(Self::Arabic),
            _ if writing::is_cjk(c) => Some(Self::Cjk),
            _ => None,
        }
    }

    /// The sans serif families macOS and iOS, Windows, Android and Linux have for it, the first choice first.
    fn families(self, japanese: bool) -> &'static [&'static str] {
        match (self, japanese) {
            (Self::Cjk, true) => &[
                "Hiragino Sans",
                "Yu Gothic",
                "Meiryo",
                "Noto Sans CJK JP",
                "Noto Sans JP",
                "IPAexGothic",
                "Hiragino Sans GB",
                "MS Gothic",
            ],
            (Self::Cjk, false) => &[
                "PingFang SC",
                "Hiragino Sans GB",
                "Microsoft YaHei",
                "Noto Sans CJK SC",
                "Noto Sans SC",
                "Source Han Sans SC",
                "WenQuanYi Micro Hei",
                "Heiti SC",
                "SimHei",
            ],
            (Self::Hangul, _) => {
                &["Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans CJK KR", "Noto Sans KR", "NanumGothic"]
            }
            (Self::Arabic, _) => &[
                "SF Arabic",
                ".SF Arabic",
                "Geeza Pro",
                "Segoe UI",
                "Noto Sans Arabic",
                "Noto Naskh Arabic",
                "Tahoma",
                "DejaVu Sans",
            ],
        }
    }
}

/// How far apart the letters of `text` are drawn, in sizes of its font: no further where its writing joins them.
fn letter_spacing(text: &str, style: &TextStyle) -> f32 {
    match text.chars().any(is_joined) {
        true => 0.0,
        false => finite_clamp(style.letter_spacing, *LETTER_SPACING.start(), *LETTER_SPACING.end()),
    }
}

/// Whether the letters of `c`'s writing join each other, so nothing may stand between them.
fn is_joined(c: char) -> bool {
    matches!(c, '\u{600}'..='\u{8ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}')
}

/// Keeps what stands around it on one line.
const JOINER: char = '\u{2060}';

/// `text` with its lines breaking only where a reader expects it: between Korean words and between the phrases of Chinese
/// and Japanese, where a line could otherwise end after any character. `typed` is the byte typed of each byte.
fn kept_together(
    text: std::borrow::Cow<'_, str>,
    typed: Option<Vec<usize>>,
) -> (std::borrow::Cow<'_, str>, Option<Vec<usize>>) {
    if !text.chars().any(|c| is_hangul(c) || writing::is_cjk(c)) {
        return (text, typed);
    }
    let mut shown = String::with_capacity(text.len() * 2);
    let mut from = Vec::with_capacity(text.len() * 2);
    let of = |at: usize| typed.as_ref().map_or(at, |typed| typed[at]);
    for word in text.split_inclusive(char::is_whitespace) {
        let start = word.as_ptr() as usize - text.as_ptr() as usize;
        let ends = writing::phrase_ends(word.trim_end());
        let mut before: Option<char> = None;
        for (at, c) in word.char_indices() {
            let apart = before.is_none() || c.is_whitespace() || ends.contains(&at);
            let wide = |c: char| is_hangul(c) || writing::is_cjk(c);
            // Korean letters typed one by one, as in the name of a file of a Mac, are drawn as one.
            let part = writing::continues(c) || matches!(c, '\u{1160}'..='\u{11ff}');
            if !apart && !part && (wide(c) || before.is_some_and(wide)) {
                shown.push(JOINER);
                from.resize(shown.len(), of(start + at));
            }
            shown.push(c);
            from.resize(shown.len(), of(start + at));
            before = Some(c);
        }
    }
    from.push(of(text.len()));
    (shown.into(), Some(from))
}

/// `mask` moved by whole pixels, dropping what moves past an edge.
fn shifted(mask: &[u8], w: usize, h: usize, dx: f32, dy: f32) -> Vec<u8> {
    let (dx, dy) = (dx as isize, dy as isize);
    let mut out = vec![0u8; w * h];
    let (from, to) = (dx.min(0).unsigned_abs(), dx.max(0) as usize);
    let len = w.saturating_sub(dx.unsigned_abs());
    for y in 0..h {
        let sy = y as isize - dy;
        if len == 0 || sy < 0 || sy >= h as isize {
            continue;
        }
        let src = sy as usize * w + from;
        out[y * w + to..y * w + to + len].copy_from_slice(&mask[src..src + len]);
    }
    out
}

/// Softens `mask` by three box blurs in each direction, close to a Gaussian, reaching `radius` pixels in
/// all. A pass costs the same for any radius.
fn box_blur(mask: &mut [u8], w: usize, h: usize, radius: f32) {
    let k = (radius / 3.0).round() as usize;
    if k == 0 {
        return;
    }
    let mut line = Vec::new();
    for _ in 0..3 {
        for y in 0..h {
            blur_line(mask, y * w, 1, w, k, &mut line);
        }
        for x in 0..w {
            blur_line(mask, x, w, h, k, &mut line);
        }
    }
}

/// Averages each of `n` values `step` apart from `start` with the `k` on either side, counting those past
/// the ends as empty.
fn blur_line(mask: &mut [u8], start: usize, step: usize, n: usize, k: usize, line: &mut Vec<u8>) {
    line.clear();
    line.extend((0..n).map(|i| mask[start + i * step]));
    let window = (2 * k + 1) as u32;
    let mut sum: u32 = line[..k.min(n)].iter().map(|&v| u32::from(v)).sum();
    for i in 0..n {
        if i + k < n {
            sum += u32::from(line[i + k]);
        }
        mask[start + i * step] = ((sum + window / 2) / window) as u8;
        if i >= k {
            sum -= u32::from(line[i - k]);
        }
    }
}

/// A glyph in the raster, with the byte in the text where its characters start.
struct Placed {
    start: usize,
    key: CacheKey,
    x: i32,
    y: i32,
    /// Its font size in output pixels.
    size: f32,
}

/// A glyph laid out in canvas pixels: the byte in the text where its characters start, its line's left end and
/// baseline, and its font size.
struct Laid {
    glyph: cosmic_text::LayoutGlyph,
    start: usize,
    at: (f32, f32),
    size: f32,
}

/// A text's font size, outline, room for its shadow, and how far that falls and softens, in canvas pixels.
type Sizes = (f32, f32, f32, Option<((f32, f32), f32)>);

/// A line of a block with key words of their own line: whether it holds them, its width, its font size and its glyphs.
type Line = (bool, f32, f32, Vec<Laid>);

/// Between the baseline of a line and the capitals of the next one in a block with key words of their own line, as a
/// share of the smaller text's size.
const LINE_GAP: f32 = 0.34;
/// How tall capitals are, as a share of the font size.
const CAP_HEIGHT: f32 = 0.73;
/// How far beside the middle the lines around the key words stand, at most, as a share of the key words' width.
const ASIDE: f32 = 0.12;

/// How long a letter takes to sharpen and to take its own colour, and how long after the one before it comes.
const LETTER_SHARP_S: f32 = 0.3;
const LETTER_COLOUR_S: f32 = 0.32;
const LETTER_APART_S: f32 = 0.016;

/// How long a word takes to fade in, and how long after the one before it comes in a text without word times.
const WORD_FADE_S: f32 = 0.22;
const WORD_APART_S: f32 = 0.14;

/// How many seconds ago each byte of `text` came in, `t_us` into its clip, negative for one still to come: the letters of
/// a word one after another from when it is said, those of a text without word times from its start. `None` once all
/// have settled.
pub fn letter_ages(text: &str, words: &[CaptionWord], t_us: i64) -> Option<Vec<f32>> {
    let now = t_us as f32 / 1e6;
    let mut ages = vec![f32::MAX; text.len()];
    let mut from = |range: Range<usize>, start: f32| {
        for (n, (at, _)) in text[range.clone()].char_indices().enumerate() {
            ages[range.start + at] = now - start - n as f32 * LETTER_APART_S;
        }
    };
    match word_ranges(text, words).filter(|ranges| !ranges.is_empty()) {
        Some(ranges) => words.iter().zip(ranges).for_each(|(w, range)| from(range, w.start_us as f32 / 1e6)),
        None => from(0..text.len(), 0.0),
    }
    ages.iter().any(|age| *age < LETTER_COLOUR_S + 0.04).then_some(ages)
}

/// How many seconds ago each byte of `text` was said, `t_us` into its clip, negative for a word still to come: each
/// word from when it is spoken, those of a text without word times one after another from its start, closer together
/// in a short clip so that they are all in by the middle. None comes too late to be whole at `until_us`, when the clip
/// starts to go. `None` once every word has faded in.
pub fn word_fade_ages(text: &str, words: &[CaptionWord], t_us: i64, until_us: i64) -> Option<Vec<f32>> {
    let (now, until) = (t_us as f32 / 1e6, until_us as f32 / 1e6);
    let latest = (until - WORD_FADE_S).max(0.0);
    let starts: Vec<(Range<usize>, f32)> = match word_ranges(text, words).filter(|ranges| !ranges.is_empty()) {
        Some(ranges) => {
            ranges.into_iter().zip(words).map(|(range, word)| (range, word.start_us as f32 / 1e6)).collect()
        }
        None => {
            let parts: Vec<&str> = crate::writing::words(text).collect();
            let gaps = parts.len().saturating_sub(1).max(1) as f32;
            let apart = WORD_APART_S.min((until / 2.0 - WORD_FADE_S).max(0.0) / gaps);
            let place = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
            parts
                .iter()
                .enumerate()
                .map(|(i, part)| (place(part)..place(part) + part.len(), i as f32 * apart))
                .collect()
        }
    };
    let mut ages = vec![f32::MAX; text.len()];
    for (range, start) in starts {
        ages[range].fill(now - start.min(latest));
    }
    ages.iter().any(|age| *age < WORD_FADE_S).then_some(ages)
}

/// How many lines at least `text` takes when its key words stand on lines of their own.
pub(crate) fn key_line_parts(text: &str, words: &[CaptionWord], style: &TextStyle) -> usize {
    if style.key_line().is_none() {
        return 1;
    }
    parts(text, &key_words(text, words, style.keywords.as_ref().and_then(|k| k.pick))).len()
}

/// `text` in runs of key words and of the words between them, without the spaces around each; key words with only spaces
/// between them are one run.
fn parts(text: &str, keys: &[Range<usize>]) -> Vec<(bool, Range<usize>)> {
    let trimmed = |range: Range<usize>| {
        let part = &text[range.clone()];
        let start = range.start + part.len() - part.trim_start().len();
        start..start + part.trim().len()
    };
    let mut out: Vec<(bool, Range<usize>)> = Vec::new();
    let mut at = 0;
    for key in keys {
        let between = trimmed(at..key.start.max(at));
        if !between.is_empty() {
            out.push((false, between));
        }
        match out.last_mut() {
            Some((true, last)) => last.end = key.end,
            _ => out.push((true, key.clone())),
        }
        at = key.end;
    }
    let rest = trimmed(at..text.len());
    if !rest.is_empty() {
        out.push((false, rest));
    }
    out
}

/// `cast_shadow` for a frame of letters that come in: a wide one is softened at half the size, which nobody sees and
/// which takes a quarter of the time.
fn moving_shadow(mask: &[u8], w: usize, h: usize, (dx, dy, blur): (f32, f32, f32)) -> Vec<u8> {
    let (sw, sh) = (w.div_ceil(2), h.div_ceil(2));
    if blur < 8.0 || w < 4 || h < 4 {
        return cast_shadow(mask, w, h, (dx, dy, blur));
    }
    let mut small = vec![0u8; sw * sh];
    for y in 0..sh {
        let rows = [2 * y, (2 * y + 1).min(h - 1)];
        for x in 0..sw {
            let columns = [2 * x, (2 * x + 1).min(w - 1)];
            let sum: u32 = rows.iter().flat_map(|y| columns.iter().map(move |x| u32::from(mask[y * w + x]))).sum();
            small[y * sw + x] = (sum / 4) as u8;
        }
    }
    let small = cast_shadow(&small, sw, sh, ((dx / 2.0).round(), (dy / 2.0).round(), blur / 2.0));
    let mut out = vec![0u8; w * h];
    for (y, line) in out.chunks_exact_mut(w).enumerate() {
        // Between the middles of the small pixels, which lie half a pixel past the even ones.
        let (near, far) = (y / 2, if y % 2 == 0 { (y / 2).saturating_sub(1) } else { (y / 2 + 1).min(sh - 1) });
        for (x, pixel) in line.iter_mut().enumerate() {
            let (left, right) = (x / 2, if x % 2 == 0 { (x / 2).saturating_sub(1) } else { (x / 2 + 1).min(sw - 1) });
            let at = |x: usize, y: usize| u32::from(small[y * sw + x]);
            *pixel = ((9 * at(left, near) + 3 * (at(right, near) + at(left, far)) + at(right, far) + 8) / 16) as u8;
        }
    }
    out
}

/// The shadow of `mask`: moved and softened.
fn cast_shadow(mask: &[u8], w: usize, h: usize, (dx, dy, blur): (f32, f32, f32)) -> Vec<u8> {
    let mut mask = shifted(mask, w, h, dx, dy);
    box_blur(&mut mask, w, h, blur);
    mask
}

/// Counts of the expensive steps, so a benchmark can show they do not happen per frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextStats {
    /// Shaping, glyph rasterising and outline dilation of one text at one size.
    pub layouts: u64,
    /// Colouring a layout into an image: once per text, and once per spoken word of a karaoke caption.
    pub paints: u64,
}

/// Draws one glyph's coverage into `mask`, keeping the higher value where glyphs overlap. A colour glyph such as an
/// emoji goes over `colour` instead, RGBA of `w` × `h` made on the first one, so the text's fill, outline, shadow and
/// highlight never paint over it; without `colour` it is left out.
#[allow(clippy::too_many_arguments)]
fn stamp(
    swash: &mut SwashCache,
    fonts: &mut FontSystem,
    glyph: &Placed,
    mask: &mut [u8],
    colour: Option<&mut Vec<u8>>,
    w: usize,
    h: usize,
    alpha: f32,
) {
    if swash.image_cache.values().flatten().map(|image| image.data.len()).sum::<usize>() > MAX_GLYPH_CACHE_BYTES {
        swash.image_cache.clear();
    }
    let is_colour =
        swash.get_image(fonts, glyph.key).as_ref().is_some_and(|image| image.content == SwashContent::Color);
    let mut layer = match colour {
        Some(layer) if is_colour => {
            if layer.is_empty() {
                layer.resize(w * h * 4, 0);
            }
            Some(layer)
        }
        _ if is_colour => return,
        _ => None,
    };
    swash.with_pixels(fonts, glyph.key, Color::rgb(255, 255, 255), |x, y, color| {
        let (px, py) = (x + glyph.x, y + glyph.y);
        if px < 0 || py < 0 || px as usize >= w || py as usize >= h {
            return;
        }
        let i = py as usize * w + px as usize;
        let Some(layer) = layer.as_deref_mut() else {
            mask[i] = mask[i].max((f32::from(color.a()) * alpha).round() as u8);
            return;
        };
        // Straight-alpha "over", so overlapping emoji blend at their edges.
        let src = color.as_rgba().map(f32::from);
        let sa = (src[3] / 255.0) * alpha;
        let dst = &mut layer[i * 4..i * 4 + 4];
        let da = f32::from(dst[3]) / 255.0 * (1.0 - sa);
        let a = sa + da;
        if a > 0.0 {
            for k in 0..3 {
                dst[k] = ((src[k] * sa + f32::from(dst[k]) * da) / a).round() as u8;
            }
            dst[3] = (a * 255.0).round() as u8;
        }
    });
}

/// Approximates a round brush outline by stamping the glyph mask on three rings. An outline under half a pixel,
/// such as a thin one in a small preview, is the half-pixel ring at its share of coverage, so it fades instead of
/// vanishing.
fn dilate(mask: &[u8], w: usize, h: usize, radius: f32) -> Vec<u8> {
    let share = (radius * 512.0).min(256.0) as u32;
    let radius = radius.max(0.5);
    let mut out = mask.to_vec();
    let mut offsets = Vec::new();
    for ring in [1.0, 0.66, 0.33] {
        let r = radius * ring;
        let steps = ((r * 2.0) as usize).clamp(8, 32);
        for k in 0..steps {
            let a = k as f32 / steps as f32 * std::f32::consts::TAU;
            offsets.push(((a.cos() * r).round() as i32, (a.sin() * r).round() as i32));
        }
    }
    offsets.sort_unstable();
    offsets.dedup();
    let stamp: Vec<u8> = mask.iter().map(|v| ((u32::from(*v) * share) >> 8) as u8).collect();
    for (dx, dy) in offsets {
        let (across, down) = (dx.unsigned_abs() as usize, dy.unsigned_abs() as usize);
        if across >= w || down >= h {
            continue;
        }
        let (to_x, from_x) = if dx >= 0 { (across, 0) } else { (0, across) };
        let (to_y, from_y) = if dy >= 0 { (down, 0) } else { (0, down) };
        for y in 0..h - down {
            let to = &mut out[(y + to_y) * w + to_x..][..w - across];
            let from = &stamp[(y + from_y) * w + from_x..][..w - across];
            for (o, v) in to.iter_mut().zip(from) {
                *o = (*o).max(*v);
            }
        }
    }
    out
}

fn rounded_rect_coverage(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
    (0.5 - outside).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BOX_RADIUS, TextShadow};
    use cosmic_text::skrifa::{FontRef, MetadataProvider};

    const CZECH: &str = "Příliš žluťoučký kůň ěščřžýáíéúůťďň ĚŠČŘŽÝÁÍÉÚŮŤĎŇ";

    fn style(family: &str) -> TextStyle {
        TextStyle {
            font_family: Some(family.into()),
            font_size: 95.0,
            color: "#ffffff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 7.5,
            stroke_color: "#000000".into(),
            background: None,
            max_width: None,
            highlight: None,
            keywords: None,
            shadow: None,
            letter_case: Default::default(),
            letter_spacing: 0.0,
            line_spacing: 0.0,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
            language: None,
            arrive_from: None,
            word_fade: false,
        }
    }

    #[test]
    fn large_text_gets_a_coarser_raster_instead_of_a_crop() {
        let mut renderer = bundled_renderer();
        let canvas_size =
            |text: &TextImage| (text.image.width as f32 / text.scale, text.image.height as f32 / text.scale);
        // Captions at 2160p: the pixel limit lowers the scale, rounding must not cut the last row.
        let mut title = style("Inter");
        title.font_size = 300.0;
        title.stroke_width = 0.0;
        title.background = Some("#ffffffff".into());
        let exact = canvas_size(&renderer.render("BIG\nTITLE", &title, 1.0, 972.0));
        let export = renderer.render("BIG\nTITLE", &title, 8.0, 972.0 * 8.0);
        assert!(export.scale < 8.0);
        let coarse = canvas_size(&export);
        assert!(coarse.0 >= exact.0 && coarse.1 >= exact.1, "{coarse:?} vs {exact:?}");
        assert!(coarse.0 - exact.0 < 1.0 && coarse.1 - exact.1 < 1.0, "{coarse:?} vs {exact:?}");
        // A valid 8K title keeps all three lines.
        title.font_size = 15360.0;
        title.background = None;
        let lines = renderer.render("A\nA\nA", &title, 1.0, 6912.0);
        assert!(canvas_size(&lines).1 > 3.0 * 15360.0 * 1.2, "{:?}", canvas_size(&lines));
        // So do 1100 lines of tiny text that fit the same canvas.
        title.font_size = 5.0;
        let lines = renderer.render(&"A\n".repeat(1100), &title, 1.0, 6912.0);
        assert!(canvas_size(&lines).1 > 1100.0 * 5.0 * 1.2, "{:?}", canvas_size(&lines));
    }

    #[test]
    fn legacy_text_styles_render_with_bounded_allocations() {
        let mut renderer = bundled_renderer();
        // Spacing moves no joined letters apart, so it must not take its width off the line either.
        let wide = |renderer: &mut TextRenderer, letter_spacing| {
            renderer.render("مرحبا", &TextStyle { letter_spacing, ..style("Inter") }, 1.0, 900.0).image.width
        };
        assert_eq!(wide(&mut renderer, 0.0), wide(&mut renderer, 0.3));
        let mut canvas = crate::Project::new("old project").canvas;
        canvas.width = 64;
        canvas.height = 64;
        for value in [f32::MAX, f32::INFINITY, f32::NAN, -1.0] {
            let mut old = style("Inter");
            old.font_size = value;
            old.stroke_width = value;
            old.max_width = Some(value);
            old.letter_spacing = value;
            old.line_spacing = value;
            old.shadow =
                Some(TextShadow { color: "#€".into(), opacity: value, blur: value, distance: value, angle: value });
            let bounded = old.bounded(&canvas);
            let image = renderer.render("Old title", &bounded, 1.0, bounded.max_width.unwrap()).image;
            assert!(image.width > 0 && image.height > 0);
            assert_eq!(image.data.len(), image.width as usize * image.height as usize * 4);
            assert!(image.data.len() <= MAX_RASTER_PIXELS * 4);
        }
        // Direct renderer callers are protected too, including malformed scales and many lines.
        let mut old = style("Inter");
        old.font_size = f32::MAX;
        old.stroke_width = f32::MAX;
        let image = renderer.render("A", &old, 1.0, f32::MAX).image;
        assert!(image.data.len() <= MAX_RASTER_PIXELS * 4);
        let image = renderer.render(&"line\n".repeat(1000), &style("Inter"), f32::NAN, f32::INFINITY).image;
        assert!(image.data.len() <= MAX_RASTER_PIXELS * 4);
        old.shadow =
            Some(TextShadow { color: "#000".into(), opacity: 1.0, blur: f32::MAX, distance: f32::MAX, angle: 1e30 });
        old.letter_spacing = f32::MAX;
        old.line_spacing = f32::MIN;
        let image = renderer.render(&"line\n".repeat(1000), &old, 8.0, f32::MAX).image;
        assert!(image.data.len() <= MAX_RASTER_PIXELS * 4);
    }

    /// The leftmost and rightmost drawn column of each band of rows that has ink, top to bottom.
    fn line_edges(text: &TextImage) -> Vec<(usize, usize)> {
        let (w, h) = (text.image.width as usize, text.image.height as usize);
        let ink = |x: usize, y: usize| text.image.data[(y * w + x) * 4 + 3] > 128;
        let mut lines = Vec::new();
        let mut current: Option<(usize, usize)> = None;
        for y in 0..h {
            let row = (0..w).filter(|&x| ink(x, y));
            match (row.clone().min().zip(row.max()), &mut current) {
                (Some((l, r)), Some((cl, cr))) => (*cl, *cr) = ((*cl).min(l), (*cr).max(r)),
                (Some(edges), None) => current = Some(edges),
                (None, Some(_)) => lines.extend(current.take()),
                (None, None) => {}
            }
        }
        lines.extend(current);
        lines
    }

    #[test]
    fn text_keeps_to_its_lines_and_its_width_says_whether_it_fits_one() {
        let mut renderer = bundled_renderer();
        let look = |max_lines| TextStyle { bold: true, stroke_width: 5.0, max_lines, ..style("Inter") };
        let text = "one two three four five six";
        let lines = |renderer: &mut TextRenderer, max_lines, width| {
            line_edges(&renderer.render(text, &look(max_lines), 1.0, width)).len()
        };
        let width = renderer.line_width(text, &look(None));
        assert_eq!(lines(&mut renderer, None, width + 8.0), 1);
        assert_eq!(lines(&mut renderer, None, width - 8.0), 2);
        assert_eq!(lines(&mut renderer, Some(1), width / 2.0), 1, "drawn smaller instead");
        assert!(lines(&mut renderer, None, width / 3.0) > 2);
        assert_eq!(lines(&mut renderer, Some(2), width / 3.0), 2);
    }

    #[test]
    fn even_lines_leave_no_short_rest_and_take_no_more_lines() {
        let mut renderer = bundled_renderer();
        for (text, width) in [
            ("I have nothing to lose.", 720.0),
            ("to upload 100 videos", 720.0),
            ("So I don't have anything to lose at all", 900.0),
        ] {
            let look = |even_lines| TextStyle { bold: true, stroke_width: 5.0, even_lines, ..style("Inter") };
            let widths = |lines: Vec<(usize, usize)>| lines.iter().map(|(l, r)| (r - l) as f32).collect::<Vec<_>>();
            let full = widths(line_edges(&renderer.render(text, &look(false), 1.0, width)));
            let even = widths(line_edges(&renderer.render(text, &look(true), 1.0, width)));
            assert_eq!(full.len(), even.len(), "{text}");
            let shortest = |lines: &[f32]| {
                lines.iter().copied().fold(f32::MAX, f32::min) / lines.iter().copied().fold(0.0, f32::max)
            };
            assert!(shortest(&even) >= shortest(&full) && shortest(&even) > 0.5, "{text}: {full:?} -> {even:?}");
        }
        let one = TextStyle { even_lines: true, ..style("Inter") };
        let plain = style("Inter");
        assert_eq!(
            renderer.render("Ahoj", &one, 1.0, 900.0).image.width,
            renderer.render("Ahoj", &plain, 1.0, 900.0).image.width
        );
    }

    #[test]
    fn letter_case_changes_what_is_drawn_and_karaoke_still_finds_its_words() {
        let mut renderer = bundled_renderer();
        let mut look = style("Inter");
        let drawn = |renderer: &mut TextRenderer, text: &str, look: &TextStyle| {
            renderer.render(text, look, 1.0, 4000.0).image.data
        };
        let typed = drawn(&mut renderer, "Ahoj světe, (ahoj)", &look);
        for (case, shown) in [
            (LetterCase::Upper, "AHOJ SVĚTE, (AHOJ)"),
            (LetterCase::Lower, "ahoj světe, (ahoj)"),
            (LetterCase::Title, "Ahoj Světe, (Ahoj)"),
        ] {
            look.letter_case = case;
            let cased = drawn(&mut renderer, "Ahoj světe, (ahoj)", &look);
            look.letter_case = LetterCase::None;
            assert_eq!(cased, drawn(&mut renderer, shown, &look), "{case:?}");
            assert_ne!(cased, typed, "{case:?}");
        }
        // "ﬁ" is one character of three bytes and "FI" two of one: the spoken word "it" sits at other bytes
        // once drawn, and still lights up.
        look.highlight = Some("#00ff00".into());
        look.letter_case = LetterCase::Upper;
        let lit = renderer.render_spoken("ﬁx it", &look, 1.0, 4000.0, Some(5..7), &[]).image.data;
        look.letter_case = LetterCase::None;
        let wanted = renderer.render_spoken("FIX IT", &look, 1.0, 4000.0, Some(4..6), &[]).image.data;
        assert_eq!(lit, wanted);
        look.letter_case = LetterCase::Upper;
        let lit = renderer.render_spoken("ﬁx\nit", &look, 1.0, 4000.0, Some(5..7), &[]).image.data;
        look.letter_case = LetterCase::None;
        let wanted = renderer.render_spoken("FIX\nIT", &look, 1.0, 4000.0, Some(4..6), &[]).image.data;
        assert_eq!(lit, wanted);
    }

    #[test]
    fn letters_come_in_with_their_word_and_end_as_the_settled_caption() {
        let mut renderer = bundled_renderer();
        let mut look = style("Inter");
        look.max_width = None;
        look.arrive_from = Some("#e8152e".into());
        look.keywords = Some(crate::model::Keywords {
            color: "#ffffff".into(),
            pick: None,
            line: Some(crate::model::KeyLine { size: 2.0, weight: Some(900), upper: true }),
        });
        let word = |text: &str, start_us: i64| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 400_000,
            key: false,
            marked: None,
        };
        let keys = vec![4..7; 1];
        let (text, words) = ("the big one", [word("the", 0), word("big", 1_000_000), word("one", 2_000_000)]);
        let mut at = |t_us: i64| match letter_ages(text, &words, t_us) {
            Some(ages) => renderer.render_arriving(text, &look, 1.0, 900.0, None, &keys, &ages).image,
            None => renderer.render_spoken(text, &look, 1.0, 900.0, None, &keys).image,
        };
        let ink = |image: &Image| image.data.iter().skip(3).step_by(4).map(|&a| u64::from(a)).sum::<u64>();
        let (first, second, whole) = (at(900_000), at(1_900_000), at(3_000_000));
        assert_eq!((first.width, first.height), (whole.width, whole.height), "nothing moves as words come in");
        assert!(ink(&first) * 3 < ink(&second), "the key word is far larger than the one before it");
        assert!(ink(&second) < ink(&whole), "the last word is not there before it is said");
        assert!(letter_ages(text, &words, 3_000_000).is_none());
        let settled = renderer.render_arriving(text, &look, 1.0, 900.0, None, &keys, &[10.0; 11]).image;
        assert_eq!(settled.data, whole.data, "the last frame of the entry is the caption that stays");
    }

    #[test]
    fn words_fade_in_one_by_one_without_moving_to_the_settled_caption() {
        let mut renderer = bundled_renderer();
        let mut look = style("Inter");
        look.word_fade = true;
        look.max_width = None;
        let word = |text: &str, start_us: i64| CaptionWord {
            text: text.into(),
            start_us,
            end_us: start_us + 400_000,
            key: false,
            marked: None,
        };
        let (text, words) = ("First second", [word("First", 0), word("second", 500_000)]);
        let mut at = |t_us: i64| match word_fade_ages(text, &words, t_us, 2_000_000) {
            Some(ages) => renderer.render_fading(text, &look, 1.0, 900.0, None, &[], &ages).image,
            None => renderer.render_spoken(text, &look, 1.0, 900.0, None, &[]).image,
        };
        let ink = |image: &Image| image.data.iter().skip(3).step_by(4).map(|&a| u64::from(a)).sum::<u64>();
        let (early, mid, whole) = (at(80_000), at(580_000), at(1_000_000));
        for t_us in [0, 80_000, 300_000, 580_000, 720_000, 1_000_000] {
            let frame = at(t_us);
            assert_eq!((frame.width, frame.height), (whole.width, whole.height), "canvas at {t_us} µs");
        }
        assert!(word_fade_ages(text, &words, 1_000_000, 2_000_000).is_none(), "settled after the last word fades in");
        // Word 1 is partway visible at 0.08 s and word 2 is not drawn yet.
        let first_only = renderer.render_spoken("First", &look, 1.0, 900.0, None, &[]).image;
        assert!(ink(&early) > 0 && ink(&early) < ink(&first_only), "word 1 is partly faded in");
        let (w, h) = (whole.width as usize, whole.height as usize);
        let columns: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| whole.data[(y * w + x) * 4 + 3] > 0)).collect();
        let (left, right) = (*columns.first().unwrap(), *columns.last().unwrap());
        let span = right - left + 1;
        let right_band = (left + span * 3 / 4)..=right;
        let band_ink = |image: &Image, band: std::ops::RangeInclusive<usize>| {
            band.map(|x| (0..h).map(|y| u64::from(image.data[(y * w + x) * 4 + 3])).sum::<u64>()).sum::<u64>()
        };
        assert_eq!(band_ink(&early, right_band.clone()), 0, "word 2 is hidden before it is spoken");
        // At 0.58 s word 1 is full and word 2 is partway visible.
        let left_band = left..=(left + span / 4);
        let right_full = right_band.clone();
        let same = |image: &Image, xs: &std::ops::RangeInclusive<usize>| {
            xs.clone().all(|x| {
                (0..h).all(|y| {
                    let i = (y * w + x) * 4;
                    image.data[i..i + 4] == whole.data[i..i + 4]
                })
            })
        };
        assert!(same(&mid, &left_band), "word 1 is fully drawn at 0.58 s");
        assert!(band_ink(&mid, right_band.clone()) > 0, "word 2 has started to show at 0.58 s");
        assert!(band_ink(&mid, right_full) < band_ink(&whole, right_band), "word 2 is still fading in at 0.58 s");
        assert!(ink(&mid) < ink(&whole), "the caption is not all there yet");
        // Without word times they come one after another, all of them whole well before a short clip goes, and so does
        // a word said as it goes.
        let typed = "seven words typed over a short caption";
        let early = word_fade_ages(typed, &[], 100_000, 600_000).unwrap();
        assert!(early[0] > *early.last().unwrap() && word_fade_ages(typed, &[], 320_000, 600_000).is_none());
        assert!(word_fade_ages(text, &words, 590_000, 600_000).is_some_and(|ages| ages[0] >= WORD_FADE_S));
        assert!(word_fade_ages(text, &words, 600_001, 600_000).is_none());
        let japanese = word_fade_ages("今日は新しいカメラで撮影します", &[], 100_000, 2_000_000).unwrap();
        assert!(japanese[0] > *japanese.last().unwrap(), "writing without spaces comes by phrases");
        // The last frame of the fade, and the settled caption, are the normal caption exactly.
        let last = renderer.render_fading(text, &look, 1.0, 900.0, None, &[], &[10.0; 12]).image;
        assert_eq!(last.data, whole.data, "the last frame of the fade is the caption that stays");
        let mut plain = look.clone();
        plain.word_fade = false;
        let normal = renderer.render_spoken(text, &plain, 1.0, 900.0, None, &[]).image;
        assert_eq!(whole.data, normal.data, "settled caption matches the normal look");
    }

    fn bundled_renderer() -> TextRenderer {
        TextRenderer::with_fonts("cs-CZ".into(), cosmic_text::fontdb::Database::new())
    }

    #[test]
    fn bundled_fonts_cover_and_render_czech_without_fallback() {
        let mut renderer = bundled_renderer();
        for face in
            renderer.fonts.db().faces().filter(|face| face.families.iter().all(|(name, _)| name != EMOJI_FAMILY))
        {
            let covered = renderer.fonts.db().with_face_data(face.id, |data, index| {
                let font = FontRef::from_index(data, index).unwrap();
                let cmap = font.charmap();
                CZECH.chars().all(|c| cmap.map(c).is_some_and(|id| id.to_u32() != 0))
            });
            assert_eq!(covered, Some(true), "Missing Czech glyphs in {:?}", face.families);
        }
        for family in BUNDLED_FONT_FAMILIES.iter().copied() {
            let image = renderer.render("Příliš žluťoučký kůň", &style(family), 1.0, 1080.0).image;
            assert!(image.data.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0), "Empty {family}");
            let mut buffer = Buffer::new(&mut renderer.fonts, Metrics::new(95.0, 114.0));
            buffer.set_size(Some(4000.0), None);
            buffer.set_text(CZECH, &Attrs::new().family(Family::Name(family)), Shaping::Advanced, None);
            buffer.shape_until_scroll(&mut renderer.fonts, false);
            for run in buffer.layout_runs() {
                for glyph in run.glyphs {
                    assert_ne!(glyph.glyph_id, 0, "Missing glyph in {family}");
                    let face = renderer.fonts.db().face(glyph.font_id).unwrap();
                    assert!(face.families.iter().any(|(name, _)| name == family), "Fallback in {family}");
                }
            }
        }
    }

    #[test]
    fn emoji_keep_their_own_colours_on_every_machine() {
        let look = style("Inter");
        let mut other = look.clone();
        other.color = "#00ff00".into();
        other.stroke_color = "#ff0000".into();
        other.highlight = Some("#0000ff".into());
        other.bold = true;
        other.shadow =
            Some(TextShadow { color: "#ff00ff".into(), opacity: 1.0, distance: 10.0, angle: 45.0, blur: 0.0 });
        let mut bundled = bundled_renderer();
        let mut installed = TextRenderer::new();
        // The skull is grey; the others have a colour the white text with a black outline does not. Inter has a plain
        // heart of its own, which ❤️ asks not to be.
        for (emoji, coloured) in [("😀", true), ("💀", false), ("👍🏽", true), ("🇨🇿", true), ("❤️", true)]
        {
            let image = bundled.render(emoji, &look, 1.0, 2000.0).image;
            let colour = |p: &&[u8; 4]| p[3] == 255 && p[0].abs_diff(p[2]) > 80;
            assert_eq!(image.data.as_chunks::<4>().0.iter().any(|p| colour(&p)), coloured, "{emoji}");
            // No outline or shadow around it either: the same pixels, only the room kept for them differs.
            let restyled = bundled.render_spoken(emoji, &other, 1.0, 2000.0, Some(0..emoji.len()), &[]).image;
            assert!(opaque(&restyled) == opaque(&image), "{emoji} takes no colour, outline or shadow from the style");
            for style in [&look, &other] {
                let drawn = installed.render_spoken(emoji, style, 1.0, 2000.0, Some(0..emoji.len()), &[]).image;
                assert!(opaque(&drawn) == opaque(&image), "{emoji} ignores installed fonts, bold {}", style.bold);
            }
        }
        // Lines split as in text without emoji, also at Windows line ends.
        let mut lines = |text| bundled.render(text, &look, 1.0, 2000.0).image.height;
        assert_eq!(lines("Ahoj\r\nsvěte ❤️"), lines("Ahoj\nsvěte ❤️"));
    }

    /// The pixels of `image`, cropped to what is visible.
    fn opaque(image: &Image) -> Vec<Vec<[u8; 4]>> {
        let px = image.data.as_chunks::<4>().0;
        let rows: Vec<&[[u8; 4]]> =
            px.chunks(image.width as usize).filter(|row| row.iter().any(|p| p[3] > 0)).collect();
        let first = rows.iter().filter_map(|row| row.iter().position(|p| p[3] > 0)).min().unwrap_or(0);
        let last = rows.iter().filter_map(|row| row.iter().rposition(|p| p[3] > 0)).max().unwrap_or(0);
        rows.iter().map(|row| row[first..=last].to_vec()).collect()
    }
}
