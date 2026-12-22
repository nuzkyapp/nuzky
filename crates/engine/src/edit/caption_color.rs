//! One accent for the whole video: captions in Nuzky's own key word colour take the accent of the video's graphics.

use crate::model::{ClipContent, Project, parse_color};

/// How light a colour must be to read as a word with a black outline over any picture.
const LEGIBLE: f32 = 0.45;
/// How far apart its strongest and weakest channel are for a word in it to differ from the white ones around it.
const COLOURFUL: f32 = 0.2;

impl Project {
    /// Gives the key words of speech captions nobody chose a colour for that of the first graphic with an accent. It
    /// is then a colour like any other, so what the user or an agent set, before or after, stays.
    pub(super) fn match_captions_to_graphics(&mut self) {
        let Some(usual) = super::caption_presets()[0].style.keywords.as_ref().map(|k| k.color.as_str()) else { return };
        let mut graphics: Vec<_> = self
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|c| match &c.content {
                ClipContent::Graphic { scene, .. } => {
                    Some((c.start_us, readable(scene.pointer("/theme/accent")?.as_str()?)?))
                }
                _ => None,
            })
            .collect();
        graphics.sort_by_key(|(start, _)| *start);
        let Some((_, accent)) = graphics.into_iter().next() else { return };
        let kept = self.speech_cuts.iter_mut().flat_map(|c| &mut c.tracks).map(|t| &mut t.track);
        for clip in self.tracks.iter_mut().chain(kept).filter(|t| t.is_speech_captions()).flat_map(|t| &mut t.clips) {
            if let ClipContent::Text { style, .. } = &mut clip.content
                && let Some(keywords) = style.keywords.as_mut().filter(|k| k.color == usual)
            {
                keywords.color.clone_from(&accent);
            }
        }
    }
}

/// `accent` as it reads in a caption: a dark one lighter, and none for a grey, black or white one.
fn readable(accent: &str) -> Option<String> {
    let digits = accent.strip_prefix('#')?;
    if ![3, 6, 8].contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [r, g, b, _] = parse_color(accent);
    let light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let white = ((LEGIBLE - light) / (1.0 - light)).max(0.0);
    let rgb = [r, g, b].map(|v| v + (1.0 - v) * white);
    let (low, high) = (rgb.into_iter().fold(1.0, f32::min), rgb.into_iter().fold(0.0, f32::max));
    let [r, g, b] = rgb.map(|v| (v * 255.0).round() as u8);
    (high - low >= COLOURFUL).then(|| format!("#{r:02x}{g:02x}{b:02x}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{CaptionSegment, EditCmd, caption_presets};
    use serde_json::json;

    fn captions(color: Option<&str>) -> EditCmd {
        let mut style = caption_presets()[0].style.clone();
        if let (Some(color), Some(keywords)) = (color, &mut style.keywords) {
            keywords.color = color.into();
        }
        let segments =
            vec![CaptionSegment { start_us: 0, end_us: 1_000_000, text: "100 videos".into(), words: vec![] }];
        EditCmd::AddCaptions { segments, style, anim_in: None, anim_out: None, transform: None, translation: None }
    }

    fn graphic(accent: &str) -> EditCmd {
        serde_json::from_value(json!({"type": "addGraphic", "startUs": 0, "durationUs": 2_000_000,
            "scene": {"artboard": {"anchor": "center"}, "theme": {"accent": accent}, "root": {"type": "text", "text": "hi"}}}))
        .unwrap()
    }

    fn key_color(edits: Vec<EditCmd>) -> String {
        let mut project = Project::new("colours");
        for edit in edits {
            project.apply(edit).unwrap();
        }
        let clip = &project.tracks.iter().find(|t| t.is_speech_captions()).unwrap().clips[0];
        let ClipContent::Text { style, .. } = &clip.content else { unreachable!() };
        style.keywords.as_ref().unwrap().color.clone()
    }

    #[test]
    fn key_words_take_the_accent_of_the_graphics_in_either_order() {
        let usual = caption_presets()[0].style.keywords.as_ref().unwrap().color.clone();
        assert_eq!(key_color(vec![captions(None)]), usual);
        assert_eq!(key_color(vec![captions(None), graphic("#3CE35A")]), "#3ce35a");
        assert_eq!(key_color(vec![graphic("#3CE35A"), captions(None)]), "#3ce35a");
        assert_eq!(key_color(vec![captions(None), graphic("#FFFFFF")]), usual, "white would not stand out");
        assert_eq!(key_color(vec![captions(Some("#ff4d4d")), graphic("#3CE35A")]), "#ff4d4d", "a chosen colour stays");
    }

    #[test]
    fn a_dark_accent_is_lighter_in_captions() {
        let [r, g, b, _] = parse_color(&readable("#1A2B8C").unwrap());
        assert!((0.2126 * r + 0.7152 * g + 0.0722 * b - LEGIBLE).abs() < 0.01 && b > r, "{r} {g} {b}");
    }
}
