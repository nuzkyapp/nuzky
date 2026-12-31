//! Fonts of text that this computer lacks, so the renderer draws that text in Inter, and those the person installed.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use nuzky_engine::{
    Project,
    edit::EditCmd,
    model::{Clip, ClipContent, TextStyle},
    text::{DEFAULT_FAMILY, MEASURE},
};

/// How wide `text` is on one line in `style`, in canvas pixels at scale 1.
pub fn line_width(text: &str, style: &TextStyle) -> f32 {
    MEASURE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).line_width(text, style)
}

fn text_style(clip: &Clip) -> Option<&TextStyle> {
    match &clip.content {
        ClipContent::Text { style, .. } => Some(style),
        _ => None,
    }
}

/// Font families of the project's text clips, cover texts and the look its new captions take.
pub fn families(project: &Project) -> impl Iterator<Item = &str> {
    let clips = project.tracks.iter().flat_map(|track| &track.clips).filter_map(text_style);
    let covers = project.thumbnails.iter().flat_map(|thumb| thumb.texts.iter().map(|text| &text.style));
    let captions = project.caption_look.iter().map(|look| &look.style);
    clips.chain(covers).chain(captions).filter_map(|style| style.font_family.as_deref())
}

/// Font families the edit gives text, so a retry of the same edits names the same ones.
pub fn edit_families(edit: &EditCmd) -> Vec<&str> {
    if let EditCmd::RestyleTrack { style: Some(patch), .. } = edit {
        return patch.font_family.iter().flatten().map(String::as_str).collect();
    }
    let styles: Vec<&TextStyle> = match edit {
        EditCmd::AddText { style, .. }
        | EditCmd::AddCaptions { style, .. }
        | EditCmd::ReplaceCaptions { style, .. } => {
            vec![style]
        }
        EditCmd::UpdateClip { style, .. } => style.iter().collect(),
        EditCmd::PasteClips { clips, .. } => clips.iter().filter_map(|copied| text_style(&copied.clip)).collect(),
        EditCmd::PasteAttributes { source, .. } => text_style(&source.clip).into_iter().collect(),
        EditCmd::SetThumbnail { thumbnail } => thumbnail.texts.iter().map(|text| &text.style).collect(),
        _ => Vec::new(),
    };
    styles.into_iter().filter_map(|style| style.font_family.as_deref()).collect()
}

/// The families this computer does not have, each once, so their text is drawn in Inter.
pub fn missing<'a>(families: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let families: BTreeSet<&str> = families.into_iter().collect();
    if families.is_empty() {
        return Vec::new();
    }
    let mut renderer = MEASURE.lock().unwrap();
    renderer.refresh();
    families.into_iter().filter(|family| !renderer.has_family(family)).map(str::to_owned).collect()
}

/// One warning per family this computer does not have.
pub fn warnings<'a>(families: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    missing(families)
        .into_iter()
        .map(|family| {
            format!(
                "Font \"{family}\" is not installed on this computer; its text is drawn in {DEFAULT_FAMILY}. Install it or pick an installed font."
            )
        })
        .collect()
}

/// A font file larger than this, as system collections are, stays where it is.
pub(crate) const MAX_FONT: u64 = 40 << 20;

pub type Fonts = Arc<Vec<(String, PathBuf)>>;

/// The families and files of the fonts the person added themselves, not those of the system.
pub fn installed() -> Fonts {
    static FONTS: Mutex<Option<(u64, Fonts)>> = Mutex::new(None);
    let version = nuzky_engine::text::fonts_version();
    let mut known = FONTS.lock().unwrap();
    if let Some((_, fonts)) = known.as_ref().filter(|(of, _)| *of == version) {
        return fonts.clone();
    }
    let fonts = Arc::new(read_fonts());
    *known = Some((version, fonts.clone()));
    fonts
}

fn read_fonts() -> Vec<(String, PathBuf)> {
    let mut dirs = vec![nuzky_session::store::data_dir().join("fonts")];
    if let Some(home) = std::env::home_dir() {
        for place in ["Library/Fonts", ".local/share/fonts", ".fonts", "AppData/Local/Microsoft/Windows/Fonts"] {
            dirs.push(home.join(place));
        }
    }
    let mut found = Vec::new();
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let font = path.extension().is_some_and(|x| ["ttf", "otf"].iter().any(|kind| x.eq_ignore_ascii_case(kind)));
            if path.is_dir() {
                dirs.push(path);
            } else if font && entry.metadata().is_ok_and(|meta| meta.len() <= MAX_FONT) {
                let families: BTreeSet<_> =
                    std::fs::read(&path).map(nuzky_engine::text::families_in).unwrap_or_default().into_iter().collect();
                found.extend(families.into_iter().map(|family| (family, path.clone())));
            }
        }
    }
    found
}
