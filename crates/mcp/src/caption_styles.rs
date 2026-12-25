//! The user's own caption styles (My styles), kept beside the projects for the app and agents, and the list of every
//! text and caption style an agent can apply.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use nuzky_engine::Project;
use nuzky_engine::edit::{
    CaptionPreset, TextPreset, TextStylePatch, caption_preset, caption_presets, text_preset, text_presets,
};
use nuzky_engine::model::{Animation, Canvas, ClipContent, LetterCase, TextStyle};
use serde_json::{Value, json};

use crate::params::{StyleKind, TextStyles};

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

/// The style a title named `name` takes: the user's saved one, else the Text tab's, else a caption style.
fn find_for_text(name: &str) -> Result<CaptionPreset> {
    let saved = list().is_ok_and(|mine| mine.iter().any(|style| normalized(&style.name) == normalized(name)));
    match text_preset(name) {
        Some(TextPreset { name, style, anim_in, anim_out, .. }) if !saved => {
            Ok(CaptionPreset { name: name.clone(), style: style.clone(), anim_in: *anim_in, anim_out: *anim_out })
        }
        _ => find(name).map_err(|error| {
            let titles: Vec<_> = text_presets().iter().map(|preset| preset.name.as_str()).collect();
            anyhow::anyhow!("{error:#}, {}", titles.join(", "))
        }),
    }
}

/// Writes out the style each addText and updateClip of apply_edits' `edits` names in `stylePreset`, sized for the
/// canvas, with what its own `style` changes of it. A new text also takes the animations it does not name itself. A
/// `style` with only some fields and no name changes those of the text as it is.
pub(crate) fn write_out(edits: &mut Value, project: &Project) -> Result<()> {
    if let Some(sent) = edits.as_str().filter(|sent| sent.contains("stylePreset") || sent.contains("\"style\"")) {
        *edits = serde_json::from_str(sent).context("INVALID_ARGUMENTS: edits must be a JSON array of edits")?;
    }
    let mut looks: HashMap<String, Value> = HashMap::new();
    let mut restyled = None;
    for (i, edit) in edits.as_array_mut().into_iter().flatten().enumerate() {
        let new = edit["type"] == "addText";
        let takes_one = new || edit["type"] == "updateClip";
        restyled = restyled.or_else(|| RESTYLING.into_iter().find(|kind| edit["type"] == **kind));
        let Some(edit) = edit.as_object_mut() else { continue };
        let clip_id = edit.get("clipId").and_then(Value::as_str).map(str::to_owned);
        let Some(name) = edit.remove("stylePreset").filter(|name| !name.is_null()) else {
            if takes_one && let Some(style) = edit.get_mut("style").filter(|style| style.is_object()) {
                ensure!(
                    whole(style) || restyled.is_none(),
                    "INVALID_ARGUMENTS: edits[{i}].style changes a part of a look that {} earlier in this call may \
                     change too: send it in the next apply_edits",
                    restyled.unwrap_or_default()
                );
                complete(style, i, clip_id.as_deref(), &looks, project)?;
                looks.extend(clip_id.map(|id| (id, style.clone())));
            }
            continue;
        };
        ensure!(takes_one, "INVALID_ARGUMENTS: edits[{i}]: only addText and updateClip take a stylePreset");
        let name =
            name.as_str().with_context(|| format!("INVALID_ARGUMENTS: edits[{i}].stylePreset is a style's name"))?;
        let mut preset = find_for_text(name)?;
        preset.style.scale_pixels(project.canvas.unit());
        if let Some(changes) = edit.remove("style") {
            let changes: Option<TextStylePatch> = serde_json::from_value(changes)
                .with_context(|| format!("INVALID_ARGUMENTS: edits[{i}].style beside a stylePreset"))?;
            changes.unwrap_or_default().apply(&mut preset.style);
        }
        edit.insert("style".into(), json!(preset.style));
        looks.extend(clip_id.map(|id| (id, json!(preset.style))));
        if new {
            for (slot, animation) in [("animIn", preset.anim_in), ("animOut", preset.anim_out)] {
                edit.entry(slot).or_insert_with(|| json!(animation));
            }
        }
    }
    Ok(())
}

/// The edits besides updateClip that change how texts already there look, or which texts are there.
const RESTYLING: [&str; 5] = ["restyleTrack", "pasteAttributes", "setCanvas", "setLayout", "openTimeline"];

/// Whether a style has what the engine cannot fill in, so it stands for a whole look.
fn whole(style: &Value) -> bool {
    style.get("fontSize").is_some() && style.get("color").is_some()
}

/// Fills a `style` that lacks what every style has with the rest of its text's look: the one an earlier edit of the
/// same call gave it (`looks`), else the one in the project.
fn complete(
    style: &mut Value,
    i: usize,
    clip_id: Option<&str>,
    looks: &HashMap<String, Value>,
    project: &Project,
) -> Result<()> {
    if whole(style) {
        return Ok(());
    }
    let clip_id = clip_id.with_context(|| {
        format!(
            "INVALID_ARGUMENTS: edits[{i}].style of a new text needs fontSize and color; or name a stylePreset of \
             text_styles and give in style only what to change of it"
        )
    })?;
    let clips = project.tracks.iter().flat_map(|track| &track.clips);
    let now = clips.filter(|clip| clip.id == clip_id).find_map(|clip| match &clip.content {
        ClipContent::Text { style, .. } => Some(style.clone()),
        _ => None,
    });
    let mut look = match looks.get(clip_id) {
        Some(given) => serde_json::from_value(given.clone())?,
        None => now.with_context(|| {
            format!("INVALID_ARGUMENTS: edits[{i}].style is the look of a text, and there is no text {clip_id}")
        })?,
    };
    let changes: TextStylePatch =
        serde_json::from_value(style.take()).with_context(|| format!("INVALID_ARGUMENTS: edits[{i}].style"))?;
    changes.apply(&mut look);
    *style = json!(look);
    Ok(())
}

/// A style in a few words, which is all it takes to choose one by name.
fn in_words(style: &TextStyle, anim_in: Option<Animation>, anim_out: Option<Animation>) -> String {
    let mut words = vec![style.font_family.as_deref().unwrap_or("Inter").to_owned()];
    match style.font_weight {
        Some(weight) => words[0].push_str(&format!(" {weight}")),
        None if style.bold => words[0].push_str(" bold"),
        None => {}
    }
    words[0].push_str(&format!(" {:.0} {}", style.font_size, style.color));
    match style.letter_case {
        LetterCase::None => {}
        LetterCase::Upper => words.push("capitals".into()),
        LetterCase::Lower => words.push("small letters".into()),
        LetterCase::Title => words.push("each word capitalised".into()),
    }
    if style.letter_spacing >= 0.1 {
        words.push("spaced out".into());
    }
    if style.stroke_width > 0.0 {
        words.push(format!("outline {}", style.stroke_color));
    }
    if let Some(shadow) = &style.shadow {
        let kind = match (shadow.distance > 0.0, shadow.blur > 0.0) {
            (false, _) => "glow",
            (true, false) => "hard shadow",
            (true, true) => "soft shadow",
        };
        words.push(format!("{kind} {}", shadow.color));
    }
    if let Some(background) = &style.background {
        words.push(format!("{} {background}", if style.box_radius >= 0.5 { "pill" } else { "box" }));
    }
    if let Some(highlight) = &style.highlight {
        words.push(format!("spoken word {highlight}"));
    }
    if let Some(keywords) = &style.keywords {
        words.push(format!("key words {}", keywords.color));
    }
    for (slot, animation) in [("in", anim_in), ("out", anim_out)] {
        if let Some(animation) = animation {
            words.push(format!("{slot} {}", json!(animation.kind).as_str().unwrap_or_default()));
        }
    }
    words.join(", ")
}

/// The looks to choose from by name, each in a few words with its sizes for `canvas`, for `text_styles`: those of one
/// kind or all, and always My styles. With `names`, those styles whole instead.
pub(crate) fn text_styles(args: &TextStyles, canvas: &Canvas) -> Result<Value> {
    let scaled = |mut preset: CaptionPreset| {
        preset.style.scale_pixels(canvas.unit());
        preset
    };
    let captions_only = args.kind == Some(StyleKind::Captions);
    if let Some(names) = &args.names {
        let named = |name: &String| if captions_only { find(name) } else { find_for_text(name) }.map(scaled);
        return Ok(json!({"styles": names.iter().map(named).collect::<Result<Vec<_>>>()?}));
    }
    let words = |presets: Vec<CaptionPreset>| -> Value {
        let line = |p: CaptionPreset| (p.name, json!(in_words(&p.style, p.anim_in, p.anim_out)));
        Value::Object(presets.into_iter().map(scaled).map(line).collect())
    };
    let mut result = json!({});
    if !captions_only {
        for preset in text_presets() {
            let mut style = preset.style.clone();
            style.scale_pixels(canvas.unit());
            result["titles"][&preset.group][&preset.name] = json!(in_words(&style, preset.anim_in, preset.anim_out));
        }
    }
    if args.kind != Some(StyleKind::Titles) {
        result["captions"] = words(caption_presets().to_vec());
    }
    // A damaged My styles file leaves the built-in styles usable and says why.
    match list() {
        Ok(mine) if mine.is_empty() => {}
        Ok(mine) => result["my_styles"] = words(mine),
        Err(error) => result["my_styles_error"] = json!(format!("{error:#}")),
    }
    Ok(result)
}
