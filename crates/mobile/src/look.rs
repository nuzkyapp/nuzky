//! What the editor's text, caption and sticker tools show: presets, fonts, stickers and samples of text, all
//! drawn by the engine's own renderers, so a tile looks as the export will.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use nuzky_engine::edit::{caption_presets, text_presets};
use nuzky_engine::model::{Project, TextStyle};
use nuzky_engine::text::TextRenderer;
use nuzky_mcp::stickers;
use serde_json::{Value, json};

use crate::App;
use crate::args::{Area, Args};
use crate::open::Open;
use crate::work::write_png;

fn presets() -> Value {
    json!({ "texts": text_presets(), "captions": caption_presets() })
}

pub const AREA: Area = Area { free, app, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "stickerThumbs" => args
            .read::<Vec<String>>("keys")
            .and_then(|keys| Ok(json!(stickers::thumbnails(&keys, args.int("px")? as u32)))),
        "presets" => Ok(presets()),
        "fonts" => Ok(fonts(false)),
        "teamsFonts" => Ok(fonts(true)),
        "undrawnLanguages" => Ok(json!(TEXT.lock().unwrap().get_or_insert_with(TextRenderer::new).undrawn_languages())),
        "stickers" => Ok(json!(stickers::catalog())),
        _ => return None,
    })
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "addFont" => args.text("path").and_then(|path| {
            let families = add_font(Path::new(&path), args.maybe_text("name"))?;
            if let Some(open) = &app.open {
                open.preview(nuzky_preview::Msg::Fonts)?;
            }
            Ok(families)
        }),
        "textSamples" => text_samples(args, &app.cache),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, _: &Path) -> Option<Result<Value>> {
    Some(match method {
        "addSticker" => add_sticker(args, open),
        _ => return None,
    })
}

fn text_samples(args: &Args, cache: &Path) -> Result<Value> {
    samples(args.read("items")?, args.read("spoken")?, args.read("px")?, cache)
}

fn add_sticker(args: &Args, open: &Open) -> Result<Value> {
    let cmds = sticker_edits(&open.project()?, &args.text("key")?, args.int("startUs")?)?;
    open.edit(cmds, None, args.epoch())
}

/// Measures and draws text for the editor, made again when a font is added.
pub static TEXT: Mutex<Option<TextRenderer>> = Mutex::new(None);

/// Gives back what drawing text samples keeps in memory, unless it draws right now; the next use makes it again.
pub fn forget_renderer() {
    if let Ok(mut text) = TEXT.try_lock() {
        *text = None;
    }
}

/// The families there are, also those added since, or only those that a team alone gave this phone.
fn fonts(of_teams: bool) -> Value {
    let mut text = TEXT.lock().unwrap();
    let text = text.get_or_insert_with(TextRenderer::new);
    text.refresh();
    let families = text.font_families();
    json!(if of_teams { nuzky_mcp::team_looks::only_of_teams(text, &families) } else { families })
}

/// Keeps a font file the user chose beside Nuzky's data, where every renderer made from now on finds it, and gives
/// the families it holds. The system has no fonts to install on the phone, so a project from the computer in a
/// font the phone lacks would otherwise draw in Inter.
fn add_font(path: &Path, name: Option<&str>) -> Result<Value> {
    let data = std::fs::read(path).context("Reading the font")?;
    let families = nuzky_engine::text::families_in(data.clone());
    anyhow::ensure!(!families.is_empty(), "That file isn't a font Nuzky can draw. Choose an OTF or TTF file.");
    let dir = nuzky_session::store::data_dir().join("fonts");
    std::fs::create_dir_all(&dir)?;
    let name =
        Path::new(name.map(Path::new).and_then(Path::file_name).or(path.file_name()).context("The font has no name")?);
    let (stem, ext) = (
        name.file_stem().unwrap_or_default().to_string_lossy(),
        name.extension().unwrap_or_default().to_string_lossy(),
    );
    // Another font kept under the same name, as fonts named Regular.ttf are, stays: this one takes a free name.
    let target = (1..)
        .map(|n| if n == 1 { dir.join(name) } else { dir.join(format!("{stem}-{n}.{ext}")) })
        .find(|p| std::fs::read(p).map_or(true, |kept| kept == data))
        .context("No free name for the font")?;
    std::fs::write(target, data)?;
    nuzky_engine::text::fonts_changed();
    Ok(json!(families))
}

/// Each `[text, style]` drawn by the engine with its letters about `px` pixels tall, as a PNG in the cache; the
/// word at `spoken` of a style with a highlight in its colour.
fn samples(items: Vec<(String, TextStyle)>, spoken: Option<usize>, px: f32, cache: &Path) -> Result<Value> {
    let dir = cache.join("samples");
    std::fs::create_dir_all(&dir)?;
    let mut text = TEXT.lock().unwrap();
    let renderer = text.get_or_insert_with(TextRenderer::new);
    let mut paths = Vec::new();
    for (words, style) in items {
        let mut hash = DefaultHasher::new();
        (&words, format!("{style:?}"), spoken, px.to_bits()).hash(&mut hash);
        let path = dir.join(format!("{:x}.png", hash.finish()));
        if !path.exists() {
            let range = spoken.and_then(|n| word_range(&words, n));
            let scale = px / style.font_size;
            let image = renderer.render_spoken(&words, &style, scale, 1080.0 * scale, range, &[]).image;
            write_png(&path, image.width, image.height, &image.data)?;
        }
        paths.push(path);
    }
    Ok(json!(paths))
}

fn word_range(text: &str, n: usize) -> Option<std::ops::Range<usize>> {
    let word = text.split_whitespace().nth(n)?;
    let start = word.as_ptr() as usize - text.as_ptr() as usize;
    Some(start..start + word.len())
}

/// The edits that add the sticker `key` at `start_us`, with its picture as a new file of the project when it has none.
fn sticker_edits(project: &Project, key: &str, start_us: i64) -> Result<Vec<nuzky_engine::edit::EditCmd>> {
    Ok(stickers::prepare(stickers::find(key)?, &project.assets, start_us.max(0), None, None)?.edits)
}
