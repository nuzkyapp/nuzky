//! What new captions look like and hold, one choice at a time: what was asked for now, else what the captions they
//! replace have, else the creator's style, else the layout for the video's shape (`caption_layouts.json`).

use anyhow::Result;
use nuzky_analysis::CaptionGrouping;
use nuzky_engine::edit::{
    CAPTION_LAYOUTS, CaptionLayouts, CaptionPreset, TransformPatch, caption_layout, safe_caption_width,
};
use nuzky_engine::model::{Animation, Canvas, Clip, ClipContent, Project, TextStyle};

use crate::params::{Captions, default_look};
use crate::style::Defaults;

/// Fewer captions than this do not tell how many words each may hold.
const TELLING: usize = 4;
/// Captions of up to this many words were asked for; longer ones are what a layout makes.
const SHORT_WORDS: usize = 3;

fn captions(project: &Project) -> impl Iterator<Item = (&Clip, &str, &TextStyle)> {
    project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips).filter_map(|clip| {
        match &clip.content {
            ClipContent::Text { text, style, .. } => Some((clip, text.as_str(), style)),
            _ => None,
        }
    })
}

/// The look most captions of the project have, wrapping where this canvas wants it when their width no longer fits.
fn kept_look(project: &Project) -> Option<CaptionPreset> {
    let mut looks: Vec<(usize, &TextStyle, Option<Animation>, Option<Animation>)> = Vec::new();
    for (clip, _, style) in captions(project) {
        match looks.iter_mut().find(|l| (l.1, l.2, l.3) == (style, clip.anim_in, clip.anim_out)) {
            Some(look) => look.0 += 1,
            None => looks.push((1, style, clip.anim_in, clip.anim_out)),
        }
    }
    let (_, style, anim_in, anim_out) = looks.into_iter().max_by_key(|look| look.0)?;
    let mut style = style.clone();
    let canvas = &project.canvas;
    let widest = usual_width(canvas, caption_layout(canvas).scale);
    style.max_width = style.max_width.filter(|width| *width < widest);
    Some(CaptionPreset { name: String::new(), style, anim_in, anim_out })
}

/// How many words the captions of the project were made to hold, when that is fewer than a layout gives. A few typed
/// longer by hand do not count, and a number written in groups counts as the one word it is kept as.
fn kept_limits(project: &Project) -> Option<(usize, usize)> {
    let most = |size: fn(&str) -> usize| {
        let mut sizes: Vec<usize> = captions(project).map(|(_, text, _)| size(text)).collect();
        sizes.sort_unstable();
        (sizes.len() >= TELLING).then(|| sizes[(sizes.len() * 9).div_ceil(10) - 1])
    };
    let (words, chars) = (most(words_in)?, most(|text| text.chars().count())?);
    (words <= SHORT_WORDS).then_some((words, chars))
}

fn words_in(text: &str) -> usize {
    let words: Vec<&str> = text.split_whitespace().collect();
    let digits = |word: &str| word.trim_end_matches(|c: char| !c.is_ascii_digit()).bytes().all(|b| b.is_ascii_digit());
    let grouped = |pair: &&[&str]| {
        let group = pair[1].trim_end_matches(|c: char| !c.is_ascii_digit());
        digits(pair[0]) && !pair[0].is_empty() && group.len() == 3 && digits(pair[1])
    };
    words.len() - words.windows(2).filter(grouped).count()
}

/// How much each new caption of `project` holds, with the limits asked for or those its captions have.
pub fn grouping(project: &Project, max_words: Option<usize>, max_chars: Option<usize>) -> CaptionGrouping {
    let layout = caption_layout(&project.canvas);
    if max_words.is_none()
        && max_chars.is_none()
        && let Some((words, chars)) = kept_limits(project)
    {
        let usual = CaptionGrouping::of(Some(words), None, layout);
        return CaptionGrouping { max_chars: usual.max_chars.max(chars), ..usual };
    }
    CaptionGrouping::of(max_words, max_chars, layout)
}

/// Whether captions sit where a layout put them, so made again they go where the layout of the canvas has them now. Those
/// at the vertical layout's place on another canvas stay: captions of every shape went there before there were layouts.
pub fn unmoved(place: &TransformPatch, canvas: &Canvas) -> bool {
    let near = |a: Option<f32>, b: f32| a.is_none_or(|a| (a - b).abs() < 1e-3);
    let CaptionLayouts { vertical, wide, other } = *CAPTION_LAYOUTS;
    let own = *caption_layout(canvas);
    let made = if own == vertical { [vertical, wide, other] } else { [own, wide, other] };
    near(place.x, 0.0)
        && near(place.rotation, 0.0)
        && made.iter().any(|layout| near(place.y, layout.y) && near(place.scale, layout.scale))
}

/// What `build_captions` was asked for over what the project and the creator's style have.
pub(crate) struct Choices {
    pub look: CaptionPreset,
    pub grouping: CaptionGrouping,
    /// The place asked for or the creator's, only the fields they decide.
    pub place: TransformPatch,
}

pub(crate) fn choose(args: &Captions, project: &Project, from: &mut Defaults) -> Result<Choices> {
    let canvas = &project.canvas;
    let scaled = |mut preset: CaptionPreset| {
        preset.style.scale_pixels(canvas.unit());
        preset
    };
    let mut place = args.transform.unwrap_or_default();
    let kept = kept_look(project);
    let again = kept.is_some();
    let mut look = match (&args.style_preset, kept) {
        (Some(name), _) => scaled(crate::caption_styles::find(name)?),
        (None, Some(kept)) => kept,
        (None, None) => match from.caption_style((canvas.width, canvas.height)) {
            Some(style) => {
                place.scale = place.scale.or(Some(1.0));
                CaptionPreset { name: String::new(), style, anim_in: None, anim_out: None }
            }
            None => scaled(default_look()),
        },
    };
    if let Some(changes) = &args.style {
        changes.apply(&mut look.style);
        if changes.font_size.is_some() {
            place.scale = place.scale.or(Some(1.0));
        }
    }
    look.anim_in = args.anim_in.unwrap_or(look.anim_in);
    look.anim_out = args.anim_out.unwrap_or(look.anim_out);
    if !again {
        place.y = place.y.or_else(|| from.caption_y());
    }
    let asked = args.max_words.is_some() || args.max_chars.is_some();
    let mut grouping = if again && !asked && kept_limits(project).is_some() {
        grouping(project, None, None)
    } else {
        let words = args.max_words.or_else(|| from.max_words());
        CaptionGrouping::of(words, args.max_chars.or_else(|| from.max_chars()), caption_layout(canvas))
    };
    grouping.break_gap_us = args.pause_us.unwrap_or(grouping.break_gap_us);
    grouping.hold_us = args.hold_us.unwrap_or(grouping.hold_us);
    Ok(Choices { look, grouping, place })
}

/// Where `style` wraps on `canvas` with its text drawn `scale` times as large, as the renderer wraps it.
pub(crate) fn wrap_width(style: &TextStyle, canvas: &Canvas, scale: f32) -> f32 {
    style.max_width.unwrap_or_else(|| usual_width(canvas, scale))
}

fn usual_width(canvas: &Canvas, scale: f32) -> f32 {
    safe_caption_width(canvas, scale).unwrap_or(canvas.width as f32 * 0.9)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::{CaptionSegment, EditCmd};
    use serde_json::{Value, json};

    fn project(width: u32, height: u32) -> Project {
        let mut project = Project::new("choices");
        project.canvas = Canvas { width, height, ..project.canvas };
        project
    }

    fn choices(project: &Project, args: Value) -> Choices {
        let mut all = json!({"run_id": "run"});
        all.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        choose(&serde_json::from_value(all).unwrap(), project, &mut Defaults::default()).unwrap()
    }

    fn captioned(mut project: Project, choices: &Choices, words: usize) -> Project {
        let segments = (0..10)
            .map(|i| CaptionSegment {
                start_us: i * 1_000_000,
                end_us: (i + 1) * 1_000_000,
                text: vec!["slovo"; words].join(" "),
                words: Vec::new(),
            })
            .collect();
        let CaptionPreset { style, anim_in, anim_out, .. } = choices.look.clone();
        let transform = Some(choices.place);
        project
            .apply(EditCmd::AddCaptions { segments, style, anim_in, anim_out, transform, translation: None })
            .unwrap();
        project
    }

    #[test]
    fn each_shape_of_video_has_its_own_amount_of_text() {
        let limits = |w, h| {
            let grouping = choices(&project(w, h), json!({})).grouping;
            (grouping.max_words, grouping.max_chars)
        };
        let (reel, wide, feed) = (limits(1080, 1920), limits(1920, 1080), limits(1080, 1350));
        assert!(reel.1 < feed.1 && feed.1 < wide.1, "{reel:?} {feed:?} {wide:?}");
    }

    #[test]
    fn every_choice_combines_with_the_others() {
        let huge = choices(
            &project(1080, 1920),
            json!({"max_words": 1, "style": {"fontSize": 300, "letterCase": "upper"}, "transform": {"y": 0.0},
                "anim_in": {"kind": "zoomIn", "durationUs": 100_000}, "hold_us": 0}),
        );
        assert_eq!((huge.look.style.font_size, huge.grouping.max_words, huge.grouping.hold_us), (300.0, 1, 0));
        assert_eq!((huge.place.y, huge.place.scale), (Some(0.0), Some(1.0)), "300 px as asked, not the layout's share");
        assert!(huge.look.anim_in.is_some() && huge.look.style.keywords.is_some(), "the rest is the default look");
        let calm = choices(
            &project(1920, 1080),
            json!({"style_preset": "hormozi", "style": {"fontSize": 36, "keywords": null, "maxLines": 1}, "anim_in": null}),
        );
        assert_eq!((calm.look.style.font_size, calm.look.style.max_lines), (36.0, Some(1)));
        assert_eq!(calm.look.style.font_family.as_deref(), Some("Montserrat"));
        assert!(calm.look.style.keywords.is_none() && calm.look.anim_in.is_none());
    }

    #[test]
    fn captions_made_again_keep_what_was_chosen() {
        let tall = project(1080, 1920);
        let chosen = choices(&tall, json!({"max_words": 2, "style": {"maxLines": 1, "color": "#00ff00"}}));
        let again = choices(&captioned(tall, &chosen, 2), json!({}));
        assert_eq!((again.look.style.max_lines, again.look.style.color.as_str()), (Some(1), "#00ff00"));
        assert_eq!(again.grouping.max_words, 2);
        let more = choices(&captioned(project(1080, 1920), &chosen, 2), json!({"max_words": 4}));
        assert_eq!((more.grouping.max_words, more.look.style.max_lines), (4, Some(1)), "only the words change");
    }

    #[test]
    fn a_number_in_groups_or_a_caption_typed_longer_does_not_change_how_many_words_are_kept() {
        assert_eq!([words_in("13 000"), words_in("2 000 000."), words_in("za 450 korun")], [1, 1, 3]);
        let tall = project(1080, 1920);
        let one = choices(&tall, json!({"max_words": 1}));
        let mut made = captioned(tall, &one, 1);
        let track = made.tracks.iter_mut().find(|t| t.is_speech_captions()).unwrap();
        if let ClipContent::Text { text, .. } = &mut track.clips[3].content {
            *text = "čtyři slova psaná ručně".into();
        }
        assert_eq!(choices(&made, json!({})).grouping.max_words, 1);
    }

    #[test]
    fn looks_are_found_by_name_and_sized_for_the_canvas() {
        let four_k = project(2160, 3840);
        let usual = default_look().style;
        for args in [json!({}), json!({"style_preset": "nuzky"})] {
            let style = choices(&four_k, args).look.style;
            assert_eq!((style.font_size, style.stroke_width), (usual.font_size * 2.0, usual.stroke_width * 2.0));
        }
        assert!(choices(&four_k, json!({"style_preset": "Green_Box"})).look.style.background.is_some());
        let unknown = serde_json::from_value(json!({"run_id": "run", "style_preset": "no such look"})).unwrap();
        let error = choose(&unknown, &four_k, &mut Defaults::default()).err().unwrap().to_string();
        assert!(error.starts_with("INVALID_ARGUMENTS") && error.contains("karaoke, green_box"), "{error}");
    }

    #[test]
    fn a_layouts_place_follows_the_canvas_and_a_chosen_one_stays() {
        let CaptionLayouts { vertical, wide, .. } = *CAPTION_LAYOUTS;
        let at = |y, scale| TransformPatch { y: Some(y), scale: Some(scale), ..Default::default() };
        let (tall, broad) = (project(1080, 1920).canvas, project(1920, 1080).canvas);
        assert!(unmoved(&at(wide.y, wide.scale), &broad) && unmoved(&at(wide.y, wide.scale), &tall));
        assert!(!unmoved(&at(-0.3, wide.scale), &broad));
        assert!(!unmoved(&at(vertical.y, vertical.scale), &broad), "where older projects have them");
    }
}
