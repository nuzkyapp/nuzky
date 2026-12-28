//! Where captions translated into another language go: right under the captions of the speech, or right over them where
//! the frame has no room under them, measured on their texts as they wrap.

use std::cmp::Reverse;
use std::collections::HashMap;

use super::caption_layout;
use crate::model::{Canvas, CaptionWord, ClipContent, Project, TextStyle, Track};
use crate::text::{key_line_parts, text_height};

/// How far a translation may reach under the title safe area, as a share of the height, before it goes over the speech
/// captions instead: the area leaves more room than the apps' buttons take.
const MAY_REACH: f32 = 0.03;
/// How far from the place Nuzky gives it a translation still counts as put there, as a share of the height: what
/// measuring rounds away.
const BESIDE: f32 = 0.005;

/// The room two texts leave around their letters where they meet, in pixels of a picture whose shorter side has 1080.
const AROUND_LETTERS: f32 = 24.0;
/// How many of the longest captions in one place and size are measured: the tallest is among them.
const MEASURED: usize = 8;

/// The y offset that clears the lowest or the highest of the `speech` captions by the tallest of the `translated` texts,
/// each with its style and scale.
pub fn translation_y(speech: &Track, translated: &[(&str, &TextStyle, f32)], canvas: &Canvas) -> f32 {
    let height = canvas.height.max(1) as f32;
    let (top, bottom) = span(unkeyed_texts(speech), canvas).unwrap_or_else(|| {
        let middle = (0.5 + caption_layout(canvas).y) * height;
        (middle, middle)
    });
    let half = span(translated.iter().map(|&(text, style, scale)| (text, style, 0.0, scale, &[][..])), canvas)
        .map_or(0.0, |(top, bottom)| (bottom - top) / 2.0);
    let gap = translated.first().map_or(0.0, |(_, style, scale)| 0.2 * style.font_size * scale);
    let under = bottom + gap + half;
    let fits = under + half <= canvas.title_safe().bottom + MAY_REACH * height;
    (if fits { under } else { top - gap - half }) / height - 0.5
}

/// A caption as it is measured: its text, style, y offset, scale and spoken words.
type Measured<'a> = (&'a str, &'a TextStyle, f32, f32, &'a [CaptionWord]);

/// From where to where down the frame captions draw, without shadows.
fn span<'a>(captions: impl Iterator<Item = Measured<'a>>, canvas: &Canvas) -> Option<(f32, f32)> {
    let height = canvas.height.max(1) as f32;
    let usual_wrap =
        canvas.safe_area().map_or(canvas.width as f32 * 0.9, |area| area.centered_width(canvas.width as f32));
    let mut alike: HashMap<_, Vec<_>> = HashMap::new();
    for (text, style, y, scale, words) in captions {
        let look = [y, scale, style.font_size, style.max_width.unwrap_or(0.0)].map(f32::to_bits);
        alike.entry(look).or_default().push((text, style, y, scale, words));
    }
    let longest = alike.into_values().flat_map(|mut captions| {
        captions.sort_by_cached_key(|(text, style, .., words)| {
            Reverse((key_line_parts(text, words, style), text.lines().count(), text.chars().count()))
        });
        captions.truncate(MEASURED);
        captions
    });
    let spans = longest.map(|(text, style, y, scale, words)| {
        let bare = TextStyle { shadow: None, ..style.clone() };
        let half = text_height(text, words, &bare, style.max_width.unwrap_or(usual_wrap)) * scale / 2.0;
        let middle = (0.5 + y) * height;
        (middle - half, middle + half)
    });
    spans.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

impl Project {
    /// The languages whose translation sits where Nuzky puts it beside the speech captions.
    pub(super) fn translations_beside_speech(&self) -> Vec<String> {
        let beside = |track: &&Track| {
            let y = usual_y(track).zip(self.translation_place(track));
            y.is_some_and(|(y, place)| (y - place).abs() <= BESIDE)
        };
        self.tracks.iter().filter(|t| t.is_captions()).filter(beside).filter_map(|t| t.translation.clone()).collect()
    }

    /// The languages whose translation has letters over those of the speech captions.
    pub(super) fn translations_over_speech(&self) -> Vec<String> {
        let speech = self.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(unkeyed_texts);
        let Some((top, bottom)) = span(speech, &self.canvas) else { return Vec::new() };
        let clear = AROUND_LETTERS * self.canvas.unit();
        let over = |track: &&Track| {
            span(unkeyed_texts(track), &self.canvas).is_some_and(|(from, to)| from + clear < bottom && top + clear < to)
        };
        let translated = self.tracks.iter().filter(|t| t.is_captions() && t.translation.is_some());
        translated.filter(over).filter_map(|t| t.translation.clone()).collect()
    }

    /// Puts the translations into `languages` beside the speech captions as they are now, with what transcript cuts keep
    /// of them. Captions the user moved away from the others of their track stay.
    pub(super) fn place_translations(&mut self, languages: &[String]) {
        for language in languages {
            let of_language = |t: &&Track| t.is_captions() && t.translation.as_ref() == Some(language);
            let Some(track) = self.tracks.iter().find(of_language).filter(|t| !t.locked) else { continue };
            let Some((was, now)) = usual_y(track).zip(self.translation_place(track)) else { continue };
            let kept = self.speech_cuts.iter_mut().flat_map(|c| &mut c.tracks).map(|t| &mut t.track);
            let tracks = self.tracks.iter_mut().chain(kept).filter(|t| of_language(&&**t));
            for clip in tracks.flat_map(|t| &mut t.clips).filter(|c| c.keyframes.is_empty()) {
                if let ClipContent::Text { transform, .. } = &mut clip.content
                    && (transform.y - was).abs() <= BESIDE
                {
                    transform.y = now;
                }
            }
        }
    }

    fn translation_place(&self, translation: &Track) -> Option<f32> {
        let speech = self.tracks.iter().find(|t| t.is_speech_captions() && unkeyed_texts(t).next().is_some())?;
        let texts: Vec<_> = unkeyed_texts(translation).map(|(text, style, _, scale, _)| (text, style, scale)).collect();
        (translation.translation.is_some() && !texts.is_empty()).then(|| translation_y(speech, &texts, &self.canvas))
    }
}

fn unkeyed_texts(track: &Track) -> impl Iterator<Item = Measured<'_>> {
    track.clips.iter().filter(|c| c.keyframes.is_empty()).filter_map(|c| match &c.content {
        ClipContent::Text { text, style, transform, words } => {
            Some((text.as_str(), style, transform.y, transform.scale, words.as_slice()))
        }
        _ => None,
    })
}

/// The y offset most captions of `track` have.
fn usual_y(track: &Track) -> Option<f32> {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for (_, _, y, ..) in unkeyed_texts(track) {
        *counts.entry(y.to_bits()).or_default() += 1;
    }
    counts.into_iter().max_by_key(|&(y, count)| (count, y)).map(|(y, _)| f32::from_bits(y))
}
