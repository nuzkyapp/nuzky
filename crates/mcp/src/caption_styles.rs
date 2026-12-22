//! The user's own caption styles (My styles), kept beside the projects for the app and agents, and the list of every
//! text and caption style an agent can apply.

use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use nuzky_engine::edit::{CaptionPreset, TextPreset, caption_preset, caption_presets, text_presets};
use nuzky_engine::model::{Canvas, TextStyle};
use serde_json::{Value, json};

/// Where My styles are kept.
pub fn path() -> Result<PathBuf> {
    Ok(nuzky_engine::data_dir()
        .context("STORE_UNAVAILABLE: no data directory for caption styles")?
        .join("caption-styles.json"))
}

/// A style's name as two names that are the same compare: "My_Style" and "my style".
pub fn normalized(name: &str) -> String {
    name.trim().replace(['_', '-'], " ").to_lowercase()
}

fn name_available(name: &str, styles: &[CaptionPreset]) -> Result<()> {
    ensure!(caption_preset(name).is_none(), "NAME_TAKEN: a caption style named {name:?} already exists");
    free_among(name, styles)
}

fn free_among(name: &str, styles: &[CaptionPreset]) -> Result<()> {
    ensure!((1..=40).contains(&name.chars().count()), "INVALID_ARGUMENTS: a style name needs 1 to 40 characters");
    ensure!(
        !styles.iter().any(|style| normalized(&style.name) == normalized(name)),
        "NAME_TAKEN: a caption style named {name:?} already exists"
    );
    Ok(())
}

fn validate(style: &CaptionPreset) -> Result<()> {
    // Packages work across canvases; edits enforce the bounds of the actual canvas when applied.
    nuzky_session::text_style(&style.style, (7680, 7680)).map_err(|error| {
        anyhow::anyhow!("INVALID_ARGUMENTS: {}", error.to_string().trim_start_matches("INVALID_PROJECT: "))
    })?;
    ensure!(
        [&style.anim_in, &style.anim_out]
            .into_iter()
            .flatten()
            .all(|animation| (0..=10_000_000).contains(&animation.duration_us)),
        "INVALID_ARGUMENTS: caption animations last from 0 to 10 seconds"
    );
    Ok(())
}

/// There while My styles have started anew since they last synced.
fn anew_path() -> Result<PathBuf> {
    Ok(path()?.with_file_name("caption-styles.anew"))
}

/// My styles. A file that is not valid is kept aside, and they start anew.
pub fn list() -> Result<Vec<CaptionPreset>> {
    match std::fs::read(path()?) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Ok(bytes) if let Ok(styles) = serde_json::from_slice(&bytes) => return Ok(styles),
        _ => {}
    }
    // Only keeping a file aside takes the lock, so no save comes between it and the note that they started anew.
    let _lock = lock()?;
    read()
}

/// As `list`, while the lock is held.
fn read() -> Result<Vec<CaptionPreset>> {
    let path = path()?;
    let existed = path.exists();
    let styles = nuzky_session::read_settings(&path, "Your caption styles")
        .context("STORE_UNREADABLE: cannot read your caption styles")?;
    if existed && !path.exists() {
        std::fs::write(anew_path()?, b"").context("STORE_WRITE_FAILED: cannot save your caption styles")?;
    }
    Ok(styles)
}

/// My styles started anew since they last synced, or were never saved here, so syncing takes none of the account's as
/// deleted here, even after a style was saved since.
pub fn started_anew() -> Result<bool> {
    Ok(anew_path()?.exists() || !path()?.exists())
}

/// Syncing merged the account's styles in.
pub fn synced() -> Result<()> {
    match std::fs::remove_file(anew_path()?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).context("STORE_WRITE_FAILED: cannot save your caption styles")
        }
        _ => Ok(()),
    }
}

/// Held while My styles are read and written again, so the app, agents and syncing never write
/// over each other's change.
fn lock() -> Result<std::fs::File> {
    let path = path()?;
    let dir = path.parent().context("STORE_WRITE_FAILED: no folder for your caption styles")?;
    std::fs::create_dir_all(dir).context("STORE_WRITE_FAILED: cannot save your caption styles")?;
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("caption-styles.lock"))
        .context("STORE_WRITE_FAILED: cannot save your caption styles")?;
    file.lock().context("STORE_WRITE_FAILED: cannot save your caption styles")?;
    Ok(file)
}

fn write(styles: Vec<CaptionPreset>) -> Result<Vec<CaptionPreset>> {
    let path = path()?;
    std::fs::create_dir_all(path.parent().unwrap()).context("STORE_WRITE_FAILED: cannot save your caption styles")?;
    nuzky_session::write_json_atomic(&path, &styles).context("STORE_WRITE_FAILED: cannot save your caption styles")?;
    Ok(styles)
}

pub fn save(mut style: CaptionPreset) -> Result<Vec<CaptionPreset>> {
    let _lock = lock()?;
    let mut styles = read()?;
    style.name = style.name.trim().into();
    name_available(&style.name, &styles)?;
    validate(&style)?;
    styles.push(style);
    write(styles)
}

pub fn rename(from: &str, to: &str) -> Result<Vec<CaptionPreset>> {
    let _lock = lock()?;
    let mut styles = read()?;
    let index = styles
        .iter()
        .position(|style| normalized(&style.name) == normalized(from))
        .with_context(|| format!("UNKNOWN_STYLE: no caption style named {from:?}"))?;
    let mut style = styles.remove(index);
    style.name = to.trim().into();
    name_available(&style.name, &styles)?;
    styles.insert(index, style);
    write(styles)
}

pub fn delete(name: &str) -> Result<Vec<CaptionPreset>> {
    let _lock = lock()?;
    let mut styles = read()?;
    let index = styles
        .iter()
        .position(|style| normalized(&style.name) == normalized(name))
        .with_context(|| format!("UNKNOWN_STYLE: no caption style named {name:?}"))?;
    styles.remove(index);
    write(styles)
}

/// Whether `style`, saved here or on another computer, may join `styles` as it is: valid looks and a name of 1 to 40
/// characters none of them has. A built-in style may have it, one added since the user saved theirs.
pub fn check(style: &CaptionPreset, styles: &[CaptionPreset]) -> Result<()> {
    ensure!(style.name.trim() == style.name, "INVALID_ARGUMENTS: a style name has no spaces around it");
    free_among(&style.name, styles)?;
    validate(style)
}

/// Replaces My styles with `styles`, which `check` let in, but only while they are still `over`;
/// false when they changed meanwhile.
pub fn replace(over: &[CaptionPreset], styles: Vec<CaptionPreset>) -> Result<bool> {
    let _lock = lock()?;
    if read()? != over {
        return Ok(false);
    }
    write(styles)?;
    Ok(true)
}

/// The user's saved style named `name`, else the built-in one: a style saved before a built-in one took its name stays
/// the user's. A damaged My styles file leaves the built-in styles usable.
pub fn find(name: &str) -> Result<CaptionPreset> {
    let mine = list();
    if let Some(style) = mine.iter().flatten().find(|style| normalized(&style.name) == normalized(name)) {
        return Ok(style.clone());
    }
    if let Some(preset) = caption_preset(name) {
        return Ok(preset.clone());
    }
    let styles = mine?;
    let names: Vec<_> = caption_presets()
        .iter()
        .map(|preset| preset.name.to_lowercase().replace(' ', "_"))
        .chain(styles.into_iter().map(|style| style.name))
        .collect();
    anyhow::bail!("INVALID_ARGUMENTS: unknown style_preset {name:?}; use one of {}", names.join(", "))
}

/// Every built-in title and caption style and My styles, saved like them for 1080p, with their sizes for `canvas`, for
/// `text_styles`.
pub fn text_styles(canvas: &Canvas) -> Result<Value> {
    let scaled = |mut style: TextStyle| {
        style.scale_pixels(canvas.unit());
        style
    };
    let titles: Vec<_> =
        text_presets().iter().map(|p| TextPreset { style: scaled(p.style.clone()), ..p.clone() }).collect();
    let captions: Vec<_> =
        caption_presets().iter().map(|p| CaptionPreset { style: scaled(p.style.clone()), ..p.clone() }).collect();
    // A damaged My styles file leaves the built-in styles usable and says why.
    let (mine, error) = match list() {
        Ok(mine) => (mine.into_iter().map(|p| CaptionPreset { style: scaled(p.style.clone()), ..p }).collect(), None),
        Err(error) => (vec![], Some(format!("{error:#}"))),
    };
    let mut result = json!({"titles": titles, "captions": captions, "my_styles": mine});
    if let Some(error) = error {
        result["my_styles_error"] = json!(error);
    }
    Ok(result)
}
