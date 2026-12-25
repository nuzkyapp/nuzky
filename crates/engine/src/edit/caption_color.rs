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
        let locked = self.locked_ids();
        let kept = self.speech_cuts.iter_mut().flat_map(|c| &mut c.tracks).map(|t| &mut t.track);
        let captions = self.tracks.iter_mut().chain(kept).filter(|t| t.is_speech_captions() && !locked.contains(&t.id));
        for clip in captions.flat_map(|t| &mut t.clips) {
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
