use std::collections::HashSet;
use std::path::{Component, Path, Prefix};

use anyhow::{Context, Result, ensure};
use nuzky_engine::{
    Project,
    model::{
        Adjust, Asset, AssetKind, Background, CURVE_REACH, ChromaKey, Clip, ClipContent, Ease, EffectValue,
        LETTER_SPACING, LINE_SPACING, LOOP_ROUND_US, Lut, MASK_POINTS, MAX_BORDER_WIDTH, MAX_CANVAS_SIDE,
        MAX_CHAPTER_TITLE_CHARS, MAX_CHAPTERS, MAX_CLIP_EFFECTS, MAX_CORRECTION_CHARS, MAX_FONT_HEIGHT_RATIO,
        MAX_LEFT_OUT, MAX_LEFT_OUT_CHARS, MAX_MASK_OFFSET, MAX_MASK_SIZE, MAX_MASKS, MAX_REEL_HOOK_CHARS,
        MAX_REEL_TITLE_CHARS, MAX_REEL_WHY_CHARS, MAX_SCRIPT_CHARS, MAX_SHADOW, MAX_SHAPE_SIDE, MAX_SHAPE_STROKE,
        MAX_SPEECH_CUTS, MAX_TEXT_WIDTH_RATIO, MaskKind, ReelCandidate, ReelStatus, Stabilize, TextStyle, Thumbnail,
        TrackKind, Transform, language_name, max_stroke_width, unit_of,
    },
    timelines::{Closed, MAX_TIMELINE_NAME_CHARS, MAX_TIMELINES},
};

/// More words than any caption shows; bounds the per-frame search for the spoken word.
const MAX_CAPTION_WORDS: usize = 1000;
const MAX_TEXT_LINES: u8 = 20;
/// A LUT's name is its file's name, which file systems keep under 256 characters.
const MAX_LUT_NAME: usize = 255;

/// Structural validity of the project and all its timelines; missing media is reported by media tools, not by editing.
pub fn validate(project: &Project) -> Result<()> {
    timelines(project)?;
    for (timeline, _) in project.closed() {
        validate_open(&project.viewing(&timeline.id)?).with_context(|| in_timeline(&timeline.name))?;
    }
    validate_open(project)
}

/// As `validate`, of a project an edit made from `before`: the timelines it left alone are as sound as they were, so
/// an edit costs the same however many there are.
pub(crate) fn validate_since(project: &Project, before: &Project) -> Result<()> {
    timelines(project)?;
    let left_alone = |content: &Closed| before.closed().any(|(_, old)| old.is(content));
    for (timeline, _) in project.closed().filter(|(_, content)| !left_alone(content)) {
        validate_open(&project.viewing(&timeline.id)?).with_context(|| in_timeline(&timeline.name))?;
    }
    validate_open(project)
}

fn in_timeline(name: &str) -> String {
    format!("On the timeline “{name}”")
}

fn timelines(project: &Project) -> Result<()> {
    ensure!(project.timelines.len() <= MAX_TIMELINES, "INVALID_PROJECT: more than {MAX_TIMELINES} timelines");
    ensure!(
        project.timelines.is_empty() || project.timelines.iter().filter(|t| t.content.is_none()).count() == 1,
        "INVALID_PROJECT: one timeline is open, the others keep their content"
    );
    unique(project.timelines.iter().map(|t| t.id.as_str()), "timeline")?;
    for timeline in &project.timelines {
        ensure!(
            !timeline.id.is_empty()
                && !timeline.name.trim().is_empty()
                && timeline.name.chars().count() <= MAX_TIMELINE_NAME_CHARS,
            "INVALID_PROJECT: a timeline has an id and a name of at most {MAX_TIMELINE_NAME_CHARS} characters"
        );
    }
    Ok(())
}

fn validate_open(project: &Project) -> Result<()> {
    ensure!(project.version == project.format(), "INVALID_PROJECT: unsupported version");
    ensure!(
        (16..=MAX_CANVAS_SIDE).contains(&project.canvas.width)
            && (16..=MAX_CANVAS_SIDE).contains(&project.canvas.height),
        "INVALID_PROJECT: canvas size"
    );
    ensure!((1..=nuzky_engine::model::MAX_FPS).contains(&project.canvas.fps), "INVALID_PROJECT: frame rate");
    ensure!(project.canvas.background_blur.is_finite(), "INVALID_PROJECT: background blur");
    color(&project.canvas.background, "canvas background")?;
    unique(project.assets.iter().map(|a| a.id.as_str()), "asset")?;
    unique(project.tracks.iter().map(|t| t.id.as_str()), "track")?;
    unique(project.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str())), "clip")?;
    ensure!(
        project.tracks.first().is_some_and(|t| t.id == "main" && t.kind == TrackKind::Video),
        "INVALID_PROJECT: first track must be main video"
    );
    for asset in &project.assets {
        ensure!(
            asset.duration_us >= 0 && asset.fps.is_finite() && asset.fps >= 0.0,
            "INVALID_PROJECT: asset {} timing",
            asset.id
        );
        local_media_path(&asset.path)?;
        if let Some(part) = asset.part {
            ensure!(
                0 <= part.start_us && part.start_us < part.end_us && part.end_us <= asset.duration_us,
                "INVALID_PROJECT: the part of asset {} lies outside its file",
                asset.id
            );
        }
        if let Some(credit) = &asset.credit {
            sound_credit(credit).with_context(|| format!("INVALID_PROJECT: credit of asset {}", asset.id))?;
        }
    }
    let mut translations = HashSet::new();
    for track in project.tracks.iter().filter(|t| t.translation.is_some()) {
        let language = track.translation.as_deref().unwrap_or_default();
        ensure!(track.is_captions(), "INVALID_PROJECT: only a captions track can be a translation");
        ensure!(language_name(language).is_some(), "INVALID_PROJECT: captions cannot be translated into {language:?}");
        ensure!(translations.insert(language), "INVALID_PROJECT: two captions tracks translate into {language}");
    }
    for track in &project.tracks {
        let mut clips: Vec<_> = track.clips.iter().collect();
        clips.sort_by_key(|c| c.start_us);
        let mut end = 0;
        for clip in clips {
            ensure!(clip.start_us >= end, "INVALID_PROJECT: overlapping clips on {}", track.id);
            if track.id == "main" {
                ensure!(clip.start_us == end, "INVALID_PROJECT: main track is magnetic and must have no gaps");
                ensure!(
                    !matches!(
                        clip.content,
                        ClipContent::Adjustment { .. } | ClipContent::Shape { .. } | ClipContent::Graphic { .. }
                    ),
                    "INVALID_PROJECT: an adjustment layer, a shape or a graphic goes on a track above the main track"
                );
            }
            validate_clip(project, clip, track.kind)?;
            end = clip
                .start_us
                .checked_add(clip.duration_us)
                .ok_or_else(|| anyhow::anyhow!("INVALID_PROJECT: clip time overflow"))?;
        }
    }
    ensure!(
        project.script.chars().count() <= MAX_SCRIPT_CHARS,
        "INVALID_PROJECT: the voiceover script has more than {MAX_SCRIPT_CHARS} characters"
    );
    for asset in project.assets.iter().filter(|a| a.empty_shot) {
        ensure!(
            asset.kind == AssetKind::Image && !asset.has_audio && asset.width > 0 && asset.height > 0,
            "INVALID_PROJECT: the empty shot {} is a picture with a size",
            asset.id
        );
    }
    for asset in &project.assets {
        let Some(speech) = &asset.speech else { continue };
        ensure!(
            asset.kind == AssetKind::Audio && !speech.voice.is_empty() && speech.voice.len() <= 64,
            "INVALID_PROJECT: {} was read aloud, so it is a sound with a voice",
            asset.id
        );
        ensure!(
            speech.text.chars().count() <= MAX_SCRIPT_CHARS,
            "INVALID_PROJECT: the text of {} has more than {MAX_SCRIPT_CHARS} characters",
            asset.id
        );
    }
    if let Some(look) = &project.caption_look {
        text_style(&look.style, (project.canvas.width, project.canvas.height))
            .context("INVALID_PROJECT: caption look")?;
        transform(&look.transform)?;
        ensure!(look.max_words != Some(0), "INVALID_PROJECT: captions of no words");
    }
    if let Some(template) = &project.template {
        nuzky_engine::edit::check_template(template).context("INVALID_PROJECT: its template")?;
    }
    word_corrections(project)?;
    thumbnails(project)?;
    imported(project)?;
    reel_candidates(project)?;
    speech_cuts(project)?;
    chapters(project)
}

/// What transcript cuts keep is put back on the timeline as it is, so it holds what a timeline may hold.
fn speech_cuts(project: &Project) -> Result<()> {
    ensure!(
        project.speech_cuts.len() <= MAX_SPEECH_CUTS,
        "INVALID_PROJECT: more than {MAX_SPEECH_CUTS} transcript cuts"
    );
    unique(project.speech_cuts.iter().map(|c| c.id.as_str()), "transcript cut")?;
    for cut in &project.speech_cuts {
        ensure!(
            cut.duration_us > 0 && cut.before.iter().chain(&cut.after).all(|e| e.source_us >= 0),
            "INVALID_PROJECT: transcript cut {} has no length or lies before its file",
            cut.id
        );
        for taken in &cut.tracks {
            ensure!(
                taken.joins.len() == taken.track.clips.len() && taken.lead_us >= 0,
                "INVALID_PROJECT: transcript cut {} does not say what each clip it took joins",
                cut.id
            );
            for clip in &taken.track.clips {
                validate_clip(project, clip, taken.track.kind)
                    .with_context(|| format!("INVALID_PROJECT: in transcript cut {}", cut.id))?;
            }
        }
    }
    Ok(())
}

/// The app shows each title as it is and puts it on a line of the YouTube list, so it is one line.
fn chapters(project: &Project) -> Result<()> {
    ensure!(project.chapters.len() <= MAX_CHAPTERS, "INVALID_PROJECT: more than {MAX_CHAPTERS} chapters");
    for chapter in &project.chapters {
        let title = chapter.title.trim();
        ensure!(
            !title.is_empty()
                && title.chars().count() <= MAX_CHAPTER_TITLE_CHARS
                && !title.chars().any(char::is_control),
            "INVALID_PROJECT: a chapter's title is one line of 1 to {MAX_CHAPTER_TITLE_CHARS} characters"
        );
        ensure!(
            !chapter.asset_id.is_empty() && chapter.source_us >= 0,
            "INVALID_PROJECT: a chapter without the file and time of its first word"
        );
    }
    Ok(())
}

/// The app shows these lines as they are, so each is one short line, and there are not unboundedly many.
fn imported(project: &Project) -> Result<()> {
    let Some(imported) = &project.imported else { return Ok(()) };
    let line = |text: &str, max: usize| text.chars().count() <= max && !text.chars().any(char::is_control);
    ensure!(
        line(&imported.editor, 40) && line(&imported.path, 4096) && imported.modified_ms >= 0,
        "INVALID_PROJECT: the editor and the path an imported timeline came from are single lines"
    );
    ensure!(
        imported.left_out.len() <= MAX_LEFT_OUT && imported.left_out.iter().all(|l| line(l, MAX_LEFT_OUT_CHARS)),
        "INVALID_PROJECT: at most {MAX_LEFT_OUT} lines of what did not come over, each one line of up to {MAX_LEFT_OUT_CHARS} characters"
    );
    Ok(())
}

/// More than a long recording has words, so a project file cannot grow without bound.
const MAX_WORD_CORRECTIONS: usize = 50_000;

/// A corrected word is one line of text, like the recognised word it replaces. Corrections of
/// media no longer in the project stay valid: they apply to nothing.
fn word_corrections(project: &Project) -> Result<()> {
    ensure!(
        project.word_corrections.len() <= MAX_WORD_CORRECTIONS,
        "INVALID_PROJECT: more than {MAX_WORD_CORRECTIONS} corrected words"
    );
    let mut seen = HashSet::new();
    for correction in &project.word_corrections {
        for text in [&correction.text, &correction.original] {
            ensure!(
                !text.trim().is_empty()
                    && text.chars().count() <= MAX_CORRECTION_CHARS
                    && !text.chars().any(char::is_control),
                "INVALID_PROJECT: a corrected word must be one line of 1 to {MAX_CORRECTION_CHARS} characters, not {text:?}"
            );
        }
        ensure!(
            !correction.asset_id.is_empty() && correction.source_start_us >= 0,
            "INVALID_PROJECT: corrected word without its media or start"
        );
        ensure!(
            seen.insert((&correction.asset_id, correction.source_start_us, &correction.original)),
            "INVALID_PROJECT: the word {:?} is corrected twice",
            correction.original
        );
    }
    Ok(())
}

/// FFmpeg reads prefixes such as `http:`, `concat:` or `pipe:` as protocols and relative paths
/// depend on the working directory, so media paths must be absolute and local. Missing files
/// stay valid so the project can be relinked.
pub fn local_media_path(path: &str) -> Result<()> {
    let local = Path::new(path);
    let device = matches!(
        local.components().next(),
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::DeviceNS(_))
    );
    ensure!(
        !path.contains('\0') && local.is_absolute() && !device,
        "INVALID_ASSET_PATH: media must be an absolute local file path, not {path:?}"
    );
    Ok(())
}

/// The app shows these and opens their links, and export writes them beside the video: short single
/// lines, and links only to web pages.
fn sound_credit(credit: &nuzky_engine::model::Credit) -> Result<()> {
    let text = |value: &str, max: usize| value.chars().count() <= max && !value.chars().any(char::is_control);
    let link = |value: &str| text(value, 2048) && value.starts_with("https://") && !value.contains(char::is_whitespace);
    ensure!(
        text(&credit.source, 32)
            && text(&credit.id, 200)
            && text(&credit.title, 300)
            && text(&credit.author, 300)
            && text(&credit.license_version, 16),
        "text too long or with control characters"
    );
    ensure!(link(&credit.license_url), "licence link must be an https address");
    ensure!(credit.url.is_empty() || link(&credit.url), "source link must be an https address");
    Ok(())
}

/// The renderer parses colours by byte offset; anything but ASCII hex must not reach it.
fn color(value: &str, field: &str) -> Result<()> {
    let hex = value.strip_prefix('#').unwrap_or_default();
    ensure!(
        matches!(hex.len(), 3 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "INVALID_COLOR: {field} must be #rgb, #rrggbb or #rrggbbaa, not {value:?}"
    );
    Ok(())
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>, kind: &str) -> Result<()> {
    let mut seen = HashSet::new();
    for id in ids {
        ensure!(!id.is_empty() && seen.insert(id), "INVALID_PROJECT: empty or duplicate {kind} id {id}");
    }
    Ok(())
}

fn transform(value: &Transform) -> Result<()> {
    ensure!(
        [value.x, value.y, value.scale, value.rotation, value.opacity].iter().all(|v| v.is_finite()),
        "INVALID_PROJECT: non-finite transform"
    );
    ensure!(value.scale > 0.0 && (0.0..=1.0).contains(&value.opacity), "INVALID_PROJECT: transform scale or opacity");
    if let Some(c) = value.crop {
        ensure!(
            [c.left, c.top, c.right, c.bottom].iter().all(|v| v.is_finite() && *v >= 0.0)
                && c.left + c.right < 1.0
                && c.top + c.bottom < 1.0,
            "INVALID_PROJECT: a crop must leave part of the layer visible"
        );
    }
    ensure!(value.masks.len() <= MAX_MASKS, "INVALID_PROJECT: a clip takes up to {MAX_MASKS} masks");
    for m in value.masks.iter() {
        ensure!(
            [m.x, m.y].iter().all(|v| v.is_finite() && v.abs() <= MAX_MASK_OFFSET)
                && [m.width, m.height].iter().all(|v| v.is_finite() && *v > 0.0 && *v <= MAX_MASK_SIZE)
                && m.rotation.is_finite()
                && (0.0..=1.0).contains(&m.feather),
            "INVALID_PROJECT: a mask's centre goes from -{MAX_MASK_OFFSET} to {MAX_MASK_OFFSET} of the layer, its width \
             and height above 0 up to {MAX_MASK_SIZE} times the layer's and its feather from 0 to 1"
        );
        if m.kind == MaskKind::Path {
            ensure!(
                MASK_POINTS.contains(&m.points.len()) && m.points.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
                "INVALID_PROJECT: a path mask takes {} to {} points, each [x, y] from 0 to 1 of its width and height",
                MASK_POINTS.start(),
                MASK_POINTS.end()
            );
        } else {
            ensure!(m.points.is_empty(), "INVALID_PROJECT: only a path mask has points");
        }
    }
    Ok(())
}

/// Sizes are bounded by the picture the text is drawn on: the canvas, or a thumbnail.
pub fn text_style(style: &TextStyle, (width, height): (u32, u32)) -> Result<()> {
    ensure!(
        style.font_size.is_finite()
            && style.font_size > 0.0
            && style.font_size <= MAX_FONT_HEIGHT_RATIO * height as f32
            && style.stroke_width.is_finite()
            && style.stroke_width >= 0.0
            && style.stroke_width <= max_stroke_width(style.font_size, unit_of(width, height))
            && style
                .max_width
                .is_none_or(|max| max.is_finite() && max > 0.0 && max <= MAX_TEXT_WIDTH_RATIO * width as f32),
        "INVALID_PROJECT: text style"
    );
    ensure!(
        style.max_lines.is_none_or(|lines| (1..=MAX_TEXT_LINES).contains(&lines)),
        "INVALID_PROJECT: a text keeps to 1 to {MAX_TEXT_LINES} lines"
    );
    ensure!(
        style.font_weight.is_none_or(|weight| (100..=900).contains(&weight) && weight % 100 == 0),
        "INVALID_PROJECT: a font weight goes from 100 to 900 in steps of 100"
    );
    color(&style.color, "text color")?;
    color(&style.stroke_color, "outline color")?;
    if let Some(background) = &style.background {
        color(background, "text background")?;
    }
    if let Some(highlight) = &style.highlight {
        color(highlight, "highlight color")?;
    }
    if let Some(keywords) = &style.keywords {
        color(&keywords.color, "key word color")?;
    }
    ensure!(
        LETTER_SPACING.contains(&style.letter_spacing) && LINE_SPACING.contains(&style.line_spacing),
        "INVALID_PROJECT: letter spacing goes from {} to {} and line spacing from {} to {} of the font size",
        LETTER_SPACING.start(),
        LETTER_SPACING.end(),
        LINE_SPACING.start(),
        LINE_SPACING.end()
    );
    ensure!(
        (0.0..=1.0).contains(&style.box_radius),
        "INVALID_PROJECT: a text box's corner radius goes from 0 to 1 of the font size"
    );
    if let Some(shadow) = &style.shadow {
        let most = MAX_SHADOW;
        ensure!(
            (0.0..=1.0).contains(&shadow.opacity)
                && (0.0..=most).contains(&shadow.blur)
                && (0.0..=most).contains(&shadow.distance)
                && (-180.0..=180.0).contains(&shadow.angle),
            "INVALID_PROJECT: a text shadow's opacity goes from 0 to 1, its blur and distance from 0 to {most} as in \
             CapCut and its angle from -180 to 180 degrees"
        );
        color(&shadow.color, "shadow color")?;
    }
    Ok(())
}

/// More text layers than any thumbnail needs, and more characters than one shows.
const MAX_THUMBNAIL_TEXTS: usize = 20;
const MAX_THUMBNAIL_CHARS: usize = 500;
/// More images than a cover needs; each is decoded up to 2048 px for every cover drawn.
const MAX_THUMBNAIL_OVERLAYS: usize = 10;

/// A thumbnail's frame may lie past the end of the video after later edits; the renderer says so then.
fn thumbnails(project: &Project) -> Result<()> {
    let mut formats = HashSet::new();
    for thumbnail in &project.thumbnails {
        ensure!(formats.insert(thumbnail.format), "INVALID_PROJECT: two thumbnails of one format");
        if let Some(id) = &thumbnail.image {
            ensure!(
                project.asset(id).is_some_and(|a| a.kind == AssetKind::Image),
                "INVALID_PROJECT: a thumbnail's image must be an image of the project"
            );
        }
        for overlay in &thumbnail.overlays {
            ensure!(
                project.asset(&overlay.asset_id).is_some_and(|a| a.kind == AssetKind::Image),
                "INVALID_PROJECT: an image on a thumbnail must be an image of the project"
            );
        }
        self::thumbnail(thumbnail)?;
    }
    Ok(())
}

fn thumbnail(thumbnail: &Thumbnail) -> Result<()> {
    ensure!(thumbnail.time_us >= 0, "INVALID_PROJECT: a thumbnail's frame time must not be negative");
    transform(&thumbnail.frame)?;
    let background = &thumbnail.background;
    ensure!(
        (0.0..=1.0).contains(&background.blur) && (0.0..=1.0).contains(&background.dim),
        "INVALID_PROJECT: a thumbnail's background blur and dim go from 0 to 1"
    );
    color(&background.color, "thumbnail background")?;
    ensure!(
        thumbnail.texts.len() <= MAX_THUMBNAIL_TEXTS,
        "INVALID_PROJECT: a thumbnail has at most {MAX_THUMBNAIL_TEXTS} texts"
    );
    for text in &thumbnail.texts {
        ensure!(
            text.text.chars().count() <= MAX_THUMBNAIL_CHARS,
            "INVALID_PROJECT: a thumbnail text has at most {MAX_THUMBNAIL_CHARS} characters"
        );
        text_style(&text.style, thumbnail.format.size())?;
        transform(&text.transform)?;
    }
    ensure!(
        thumbnail.overlays.len() <= MAX_THUMBNAIL_OVERLAYS,
        "INVALID_PROJECT: a thumbnail has at most {MAX_THUMBNAIL_OVERLAYS} images"
    );
    for overlay in &thumbnail.overlays {
        transform(&overlay.transform)?;
    }
    if let Some(outline) = &thumbnail.outline {
        ensure!(
            outline.width > 0.0 && outline.width <= MAX_BORDER_WIDTH,
            "INVALID_PROJECT: a thumbnail's outline is wider than 0 and at most {MAX_BORDER_WIDTH} px"
        );
        color(&outline.color, "thumbnail outline")?;
    }
    Ok(())
}

/// More reel candidates than a long video has moments, so a project file cannot grow without bound.
const MAX_REEL_CANDIDATES: usize = 200;

/// Candidates that can still be made never share words or time: a made one's words may have moved since, and a rejected
/// one gives its words up. A made one names its project, which the app may open, so that is an absolute path; texts are single lines the app shows as they are.
fn reel_candidates(project: &Project) -> Result<()> {
    let candidates = &project.reel_candidates;
    ensure!(
        candidates.len() <= MAX_REEL_CANDIDATES,
        "INVALID_PROJECT: more than {MAX_REEL_CANDIDATES} reel candidates"
    );
    unique(candidates.iter().map(|c| c.id.as_str()), "reel candidate")?;
    let line = |text: &str, max: usize| text.chars().count() <= max && !text.chars().any(char::is_control);
    for c in candidates {
        ensure!(line(&c.id, 64), "INVALID_PROJECT: a reel candidate's id is one line of up to 64 characters");
        ensure!(
            !c.title.trim().is_empty() && line(&c.title, MAX_REEL_TITLE_CHARS),
            "INVALID_PROJECT: a reel's title is one line of 1 to {MAX_REEL_TITLE_CHARS} characters"
        );
        ensure!(
            line(&c.why, MAX_REEL_WHY_CHARS) && line(&c.hook, MAX_REEL_HOOK_CHARS),
            "INVALID_PROJECT: a reel's reason is one line of up to {MAX_REEL_WHY_CHARS} characters, its hook of up to {MAX_REEL_HOOK_CHARS}"
        );
        ensure!(
            c.from <= c.to && c.start_us >= 0 && c.start_us < c.end_us && c.duration_us > 0,
            "INVALID_PROJECT: reel candidate {} has no words or time",
            c.id
        );
        ensure!(
            c.score.is_finite() && (0.0..=1.0).contains(&c.score),
            "INVALID_PROJECT: a reel's score goes from 0 to 1"
        );
        ensure!(c.shorten_pauses_us.is_none_or(|us| us >= 0), "INVALID_PROJECT: a reel's pause length is not negative");
        ensure!(
            (c.status == ReelStatus::Made) == c.project_path.is_some(),
            "INVALID_PROJECT: a made reel names its project, and only a made one"
        );
        if let Some(path) = &c.project_path {
            ensure!(
                line(path, 4096) && Path::new(path).is_absolute(),
                "INVALID_PROJECT: a reel's project must be an absolute path"
            );
        }
        if let Some(cover) = &c.thumbnail {
            thumbnail(cover)?;
        }
    }
    let mut open: Vec<&ReelCandidate> =
        candidates.iter().filter(|c| matches!(c.status, ReelStatus::Proposed | ReelStatus::Picked)).collect();
    open.sort_by_key(|c| c.start_us);
    for pair in open.windows(2) {
        ensure!(
            pair[0].to < pair[1].from && pair[0].end_us <= pair[1].start_us,
            "INVALID_PROJECT: reel candidates {} and {} overlap",
            pair[0].id,
            pair[1].id
        );
    }
    Ok(())
}

/// Only a drawn video or image clip has something behind its person; an image to show must be an image.
fn background_of(
    project: &Project,
    clip: &Clip,
    kind: TrackKind,
    asset: &Asset,
    background: &Background,
) -> Result<()> {
    if background.is_none() {
        return Ok(());
    }
    ensure!(
        kind == TrackKind::Video && asset.kind != AssetKind::Audio,
        "INVALID_PROJECT: only video and image clips have a background, not {}",
        clip.id
    );
    match background {
        Background::None => {}
        Background::Blur { strength } => ensure!(
            strength.is_finite() && *strength > 0.0 && *strength <= 1.0,
            "INVALID_PROJECT: the background blur of {} needs a strength above 0 and at most 1",
            clip.id
        ),
        Background::Color { color: value } => color(value, "background color")?,
        Background::Image { asset_id } => ensure!(
            project.asset(asset_id).is_some_and(|a| a.kind == AssetKind::Image),
            "INVALID_PROJECT: the background of {} must be an image of the project",
            clip.id
        ),
    }
    Ok(())
}

fn validate_clip(project: &Project, clip: &Clip, kind: TrackKind) -> Result<()> {
    ensure!(clip.start_us >= 0 && clip.duration_us > 0, "INVALID_PROJECT: clip {} timing", clip.id);
    match &clip.content {
        ClipContent::Media {
            asset_id,
            source_in_us,
            speed,
            keep_pitch: _,
            reverse,
            ramp,
            volume,
            transform: t,
            fade_in_us,
            fade_out_us,
            adjust,
            clean_voice,
            dereverb,
            normalize,
            leveler,
            voice_effect,
            equalizer,
            room,
            shape,
            duck_db,
            mono,
            background,
            eye_contact,
            stabilize,
            enhance,
            log,
            lut,
            chroma_key,
            cutout,
            stem,
        } => {
            let asset =
                project.asset(asset_id).ok_or_else(|| anyhow::anyhow!("INVALID_PROJECT: missing asset {asset_id}"))?;
            ensure!(
                kind != TrackKind::Text && (kind != TrackKind::Video || asset.kind != AssetKind::Audio),
                "INVALID_PROJECT: media on incompatible track"
            );
            // A freeze frame holds a frame its video has, silent.
            let freeze = clip.is_freeze()
                && kind == TrackKind::Video
                && asset.kind == AssetKind::Video
                && *source_in_us < asset.duration_us
                && *volume == 0.0;
            ensure!(
                speed.is_finite() && (freeze || (0.1..=10.0).contains(speed)) && volume.is_finite() && *volume >= 0.0,
                "INVALID_PROJECT: clip {} speed/volume",
                clip.id
            );
            ensure!(*source_in_us >= 0, "INVALID_PROJECT: negative source range");
            ensure!(
                nuzky_engine::retime::valid_ramp(ramp),
                "INVALID_PROJECT: the speed ramp of {} needs 2 to {} points from 0 to 1 in order, at speeds from 0.1 to 10",
                clip.id,
                nuzky_engine::retime::MAX_RAMP_POINTS
            );
            ensure!(
                !(*reverse || !ramp.is_empty()) || (!freeze && (asset.kind != AssetKind::Image || asset.empty_shot)),
                "INVALID_PROJECT: clip {} plays backwards or on a ramp without a source time",
                clip.id
            );
            // AddClip extends short sources to one whole canvas frame.
            let source_end = *source_in_us as f64 + clip.duration_us as f64 * *speed as f64;
            let minimum_clip_duration_us = project.frame_duration_us().ceil();
            let tolerance = minimum_clip_duration_us * *speed as f64;
            ensure!(
                asset.kind == AssetKind::Image || source_end <= asset.duration_us as f64 + tolerance,
                "INVALID_PROJECT: clip {} exceeds source duration",
                clip.id
            );
            ensure!(*fade_in_us >= 0 && *fade_out_us >= 0, "INVALID_PROJECT: negative fade");
            ensure!(
                (0.0..=nuzky_engine::edit::MAX_DUCK_DB).contains(duck_db),
                "INVALID_PROJECT: clip {} ducking",
                clip.id
            );
            ensure!(
                dereverb.is_finite() && (0.0..=1.0).contains(dereverb),
                "INVALID_PROJECT: clip {} echo reduction",
                clip.id
            );
            ensure!(
                leveler.is_finite() && (0.0..=1.0).contains(leveler),
                "INVALID_PROJECT: clip {} volume levelling",
                clip.id
            );
            ensure!(
                (0.0..=1.0).contains(&voice_effect.strength)
                    && (0.0..=1.0).contains(&room.strength)
                    && *equalizer == equalizer.bounded(),
                "INVALID_PROJECT: clip {} sound effects",
                clip.id
            );
            let effects = !voice_effect.is_none() || !equalizer.is_flat() || !room.is_none();
            ensure!(
                !(*clean_voice || *dereverb > 0.0 || *normalize || *leveler > 0.0 || !mono.is_off() || effects)
                    || nuzky_engine::audio::has_audio(asset)
                    || asset.empty_shot,
                "INVALID_PROJECT: clip {} changes media without sound",
                clip.id
            );
            ensure!(
                stem.is_full() || (kind == TrackKind::Audio && nuzky_engine::audio::has_audio(asset)),
                "INVALID_PROJECT: clip {} plays a part of a sound it has not",
                clip.id
            );
            transform(t)?;
            if let Some(shape) = shape {
                let border = MAX_BORDER_WIDTH * project.canvas.unit().max(1.0);
                ensure!(
                    (0.0..=1.0).contains(&shape.radius)
                        && (0.0..=border).contains(&shape.border_width)
                        && (0.0..=1.0).contains(&shape.shadow),
                    "INVALID_PROJECT: shape of {} needs a radius and shadow from 0 to 1 and a border up to {border} px",
                    clip.id
                );
                color(&shape.border_color, "border color")?;
            }
            background_of(project, clip, kind, asset, background)?;
            ensure!(
                !eye_contact || (kind == TrackKind::Video && asset.kind == AssetKind::Video),
                "INVALID_PROJECT: only video clips have eye contact, not {}",
                clip.id
            );
            ensure!(
                stabilize.is_none() || (kind == TrackKind::Video && asset.kind == AssetKind::Video),
                "INVALID_PROJECT: only video clips can be stabilized, not {}",
                clip.id
            );
            if let Stabilize::Smooth { strength } = stabilize {
                ensure!(
                    (0.0..=1.0).contains(strength),
                    "INVALID_PROJECT: stabilizing {} needs a strength from 0 to 1",
                    clip.id
                );
            }
            let picture = kind == TrackKind::Video && asset.kind != AssetKind::Audio;
            ensure!(
                !enhance || picture,
                "INVALID_PROJECT: only video and image clips can be enhanced, not {}",
                clip.id
            );
            ensure!(
                picture || (log.is_none() && lut.is_none()),
                "INVALID_PROJECT: clip {} converts the colour of media without a picture",
                clip.id
            );
            lut_of(clip, lut)?;
            if let ChromaKey::Color { color: screen, strength, softness, spill } = chroma_key {
                ensure!(picture, "INVALID_PROJECT: clip {} keys media without a picture", clip.id);
                color(screen, "screen color")?;
                ensure!(
                    [strength, softness, spill].iter().all(|v| (0.0..=1.0).contains(*v)),
                    "INVALID_PROJECT: the chroma key of {} needs a strength, softness and spill from 0 to 1",
                    clip.id
                );
            }
            ensure!(
                cutout.is_none() || picture,
                "INVALID_PROJECT: clip {} cuts an object out of media without a picture",
                clip.id
            );
            ensure!(
                cutout.valid(),
                "INVALID_PROJECT: the cutout of {} needs its marks in order of time, the object in at least one of them, and points from 0 to 1",
                clip.id
            );
            adjustments(adjust)?;
        }
        ClipContent::Adjustment { adjust, lut } => {
            ensure!(kind == TrackKind::Video, "INVALID_PROJECT: adjustment layer {} must be on a video track", clip.id);
            lut_of(clip, lut)?;
            adjustments(adjust)?;
        }
        ClipContent::Shape { kind: shape_kind, style, transform: t } => {
            ensure!(kind == TrackKind::Video, "INVALID_PROJECT: shape {} must be on a video track", clip.id);
            ensure!(
                *style == style.bounded(*shape_kind, &project.canvas),
                "INVALID_PROJECT: shape {} needs a size from 1 px up to {MAX_SHAPE_SIDE} times the canvas's shorter side, an outline up \
                 to {MAX_SHAPE_STROKE} px of a 1080p picture, at least 1 px on a line or an arrow, no fill on them, and \
                 corners from 0 to 1 on a rounded rectangle only",
                clip.id
            );
            if let Some(fill) = &style.fill {
                color(fill, "shape fill")?;
            }
            color(&style.stroke_color, "shape outline color")?;
            transform(t)?;
        }
        ClipContent::Graphic { scene, cues, scene_us, offset_us, transform: t, .. } => {
            ensure!(kind == TrackKind::Video, "INVALID_PROJECT: graphic {} must be on a video track", clip.id);
            ensure!(
                *offset_us >= 0 && offset_us.saturating_add(clip.duration_us) <= *scene_us,
                "INVALID_PROJECT: graphic {} must show a part of its scene",
                clip.id
            );
            ensure!(
                scene.to_string().len() <= nuzky_engine::graphics::MAX_SCENE_BYTES
                    && cues.len() <= nuzky_engine::graphics::MAX_CUES,
                "INVALID_PROJECT: graphic {} has a scene over {} KB or more than {} cues",
                clip.id,
                nuzky_engine::graphics::MAX_SCENE_BYTES >> 10,
                nuzky_engine::graphics::MAX_CUES
            );
            transform(t)?;
        }
        ClipContent::Text { style, transform: t, words, .. } => {
            text_style(style, (project.canvas.width, project.canvas.height))?;
            // Words that no longer spell the text are kept but ignored, so only their times are checked.
            ensure!(
                words.len() <= MAX_CAPTION_WORDS && words.iter().all(|w| w.start_us <= w.end_us),
                "INVALID_PROJECT: caption words of {} must be at most {MAX_CAPTION_WORDS}, each ending after it starts",
                clip.id
            );
            transform(t)?;
        }
    }
    effects(clip)?;
    // Trimming deliberately preserves out-of-clip keys to preserve interpolation.
    let mut last_key = None;
    for key in &clip.keyframes {
        ensure!(
            last_key.is_none_or(|last| key.t_us.checked_sub(last).is_some_and(|span| span > 0)),
            "INVALID_PROJECT: keyframe order or time overflow"
        );
        transform(&key.transform)?;
        if let Ease::Curve([x1, y1, x2, y2]) = key.ease {
            ensure!(
                [x1, x2].iter().all(|x| (0.0..=1.0).contains(x)) && [y1, y2].iter().all(|y| CURVE_REACH.contains(y)),
                "INVALID_PROJECT: a keyframe's curve is [x1, y1, x2, y2] with x from 0 to 1 and y from {} to {}",
                CURVE_REACH.start(),
                CURVE_REACH.end()
            );
        }
        last_key = Some(key.t_us);
    }
    for animation in [clip.anim_in, clip.anim_out].into_iter().flatten() {
        ensure!(animation.duration_us >= 0, "INVALID_PROJECT: negative animation duration");
    }
    if let Some(looped) = clip.anim_loop {
        ensure!(
            LOOP_ROUND_US.contains(&looped.duration_us) && (0..looped.duration_us).contains(&looped.offset_us),
            "INVALID_PROJECT: the loop of {} needs a round of {} to {} microseconds and an offset inside it",
            clip.id,
            LOOP_ROUND_US.start(),
            LOOP_ROUND_US.end()
        );
    }
    if let Some(transition) = &clip.transition_in {
        ensure!(transition.duration_us >= 0, "INVALID_PROJECT: negative transition duration");
    }
    Ok(())
}

fn adjustments(adjust: &Adjust) -> Result<()> {
    let a = adjust;
    ensure!(
        [
            a.exposure,
            a.tint,
            a.highlights,
            a.shadows,
            a.fade,
            a.brightness,
            a.contrast,
            a.saturation,
            a.temperature,
            a.vignette
        ]
        .iter()
        .all(|v| v.is_finite()),
        "INVALID_PROJECT: non-finite adjustment"
    );
    Ok(())
}

fn lut_of(clip: &Clip, lut: &Lut) -> Result<()> {
    if let Lut::File { id, name, strength } = lut {
        ensure!(
            nuzky_engine::color::is_lut_id(id)
                && name.chars().count() <= MAX_LUT_NAME
                && strength.is_finite()
                && (0.0..=1.0).contains(strength),
            "INVALID_PROJECT: the LUT of {} needs an id of 16 hex digits, a name of at most {MAX_LUT_NAME} characters and a strength from 0 to 1",
            clip.id
        );
    }
    Ok(())
}

/// The shape of a clip's effects only: a project whose plugin is not installed still opens, and draws without it.
/// Effects on a clip that is not drawn, such as one moved to an audio track, wait there unused.
fn effects(clip: &Clip) -> Result<()> {
    ensure!(
        clip.effects.len() <= MAX_CLIP_EFFECTS,
        "INVALID_PROJECT: clip {} has more than {MAX_CLIP_EFFECTS} effects",
        clip.id
    );
    let short = |text: &str, max: usize| text.chars().count() <= max && !text.contains(['\n', '\r']);
    let look = clip.transition_in.as_ref().and_then(|t| t.look.as_ref());
    for effect in clip.effects.iter().chain(look) {
        ensure!(
            nuzky_engine::plugin_effects::is_id(&effect.plugin)
                && nuzky_engine::plugin_effects::is_id(&effect.effect)
                && !effect.name.trim().is_empty()
                && short(&effect.name, 40)
                && short(&effect.version, 20),
            "INVALID_PROJECT: an effect of {} needs a plugin and effect id of 1 to 40 lowercase letters, digits and dashes, a name of 1 to 40 characters and a version of at most 20",
            clip.id
        );
        ensure!(
            effect.params.len() <= 32,
            "INVALID_PROJECT: effect {} of {} has more than 32 params",
            effect.name,
            clip.id
        );
        for (id, value) in &effect.params {
            let fits = match value {
                EffectValue::Toggle(_) => true,
                EffectValue::Number(n) => n.is_finite(),
                EffectValue::Color(text) => {
                    text.len() == 7 && text.starts_with('#') && text[1..].bytes().all(|b| b.is_ascii_hexdigit())
                }
            };
            ensure!(
                (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') && fits,
                "INVALID_PROJECT: param {id:?} of effect {} on {} must be a finite number, true or false, or a colour written #RRGGBB",
                effect.name,
                clip.id
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::{
        edit::EditCmd,
        model::{Adjust, Asset},
    };

    #[test]
    fn the_largest_shape_stays_valid_on_every_canvas_and_a_wrong_one_is_refused() {
        use nuzky_engine::model::{ShapeKind, ShapeStyle};
        let mut project = Project::new("shapes");
        let set =
            |width, height| EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None };
        project.apply(set(1920, 1080)).unwrap();
        let huge = ShapeStyle { width: 1e6, height: 1e6, ..ShapeStyle::new(ShapeKind::Ellipse, &project.canvas) };
        let add = |style| EditCmd::AddShape {
            start_us: 0,
            duration_us: None,
            kind: ShapeKind::Ellipse,
            style,
            transform: None,
        };
        project.apply(add(Some(huge))).unwrap();
        validate(&project).unwrap();
        // A square or vertical format keeps the shorter side, which the largest shape is measured in.
        for (width, height) in [(1080, 1080), (1080, 1920), (3840, 2160), (640, 360), (1920, 1080)] {
            project.apply(set(width, height)).unwrap();
            validate(&project).unwrap_or_else(|e| panic!("{width}×{height}: {e}"));
        }
        let wrong = |change: &dyn Fn(&mut ShapeStyle)| {
            let mut p = project.clone();
            let ClipContent::Shape { style, .. } = &mut p.tracks[1].clips[0].content else { panic!() };
            change(style);
            validate(&p).unwrap_err().to_string()
        };
        assert!(wrong(&|s| s.fill = Some("red".into())).contains("INVALID_COLOR"));
        assert!(wrong(&|s| s.radius = 0.5).contains("corners from 0 to 1 on a rounded rectangle only"));
    }

    #[test]
    fn text_styles_require_finite_canvas_relative_bounds() {
        let style: nuzky_engine::model::TextStyle = serde_json::from_value(serde_json::json!({
            "fontSize":95.0,"color":"#ffffff","strokeWidth":7.5
        }))
        .unwrap();
        let mut project = Project::new("text bounds");
        project
            .apply(EditCmd::AddText {
                start_us: 0,
                text: "Title".into(),
                style: style.clone(),
                duration_us: None,
                transform: None,
                anim_in: None,
                anim_out: None,
            })
            .unwrap();
        for field in ["font", "stroke", "width"] {
            for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0, f32::MAX] {
                let mut bad = style.clone();
                match field {
                    "font" => bad.font_size = value,
                    "stroke" => bad.stroke_width = value,
                    _ => bad.max_width = Some(value),
                }
                let ClipContent::Text { style, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
                *style = bad;
                assert!(validate(&project).is_err(), "{field}: {value}");
            }
        }
        for (font, stroke, width, valid) in [
            (3840.0, 3840.0, Some(4320.0), true),
            (3841.0, 0.0, None, false),
            (95.0, 96.0, None, false),
            (12.0, 20.0, None, true),
            (12.0, 20.5, None, false),
            (95.0, 0.0, Some(4321.0), false),
            (95.0, 0.0, Some(0.0), false),
            (0.0, 0.0, None, false),
        ] {
            let ClipContent::Text { style, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
            style.font_size = font;
            style.stroke_width = stroke;
            style.max_width = width;
            assert_eq!(validate(&project).is_ok(), valid, "font {font}, stroke {stroke}, width {width:?}");
        }
    }

    #[test]
    fn shape_border_bounds_follow_canvas_short_side() {
        let mut project = Project::new("border bounds");
        let asset = Asset {
            id: "image".into(),
            name: "Image".into(),
            path: std::env::temp_dir().join("border.png").to_string_lossy().into(),
            kind: AssetKind::Image,
            duration_us: 0,
            width: 1080,
            height: 1920,
            fps: 0.0,
            has_audio: false,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        };
        project.apply(EditCmd::AddAssets { assets: vec![asset] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "image".into(), start_us: None, track_id: None }).unwrap();
        for (width, height, border, valid) in
            [(2160, 3840, 200.0, true), (2160, 3840, 201.0, false), (1080, 1920, 101.0, false)]
        {
            project
                .apply(EditCmd::SetCanvas { width, height, background: None, background_blur: None, fps: None })
                .unwrap();
            let ClipContent::Media { shape, .. } = &mut project.tracks[0].clips[0].content else { panic!() };
            *shape = Some(nuzky_engine::model::Shape { border_width: border, ..Default::default() });
            assert_eq!(validate(&project).is_ok(), valid, "{width}x{height}, border {border}");
        }
    }

    #[test]
    fn caption_words_need_ordered_times_but_may_differ_from_the_text() {
        let style: nuzky_engine::model::TextStyle = serde_json::from_value(serde_json::json!({
            "fontSize":95.0,"color":"#ffffff","highlight":"#ffe14d"
        }))
        .unwrap();
        let mut project = Project::new("words");
        project
            .apply(EditCmd::AddText {
                start_us: 0,
                text: "Ahoj".into(),
                style,
                duration_us: None,
                transform: None,
                anim_in: None,
                anim_out: None,
            })
            .unwrap();
        let word = |start_us, end_us| nuzky_engine::model::CaptionWord {
            text: "Jinak".into(),
            start_us,
            end_us,
            key: false,
            marked: None,
        };
        for (words, valid) in [
            (vec![word(0, 0), word(-500, 100)], true),
            (vec![word(i64::MIN, i64::MAX)], true),
            (vec![word(100, 99)], false),
            (vec![word(0, 1); MAX_CAPTION_WORDS + 1], false),
        ] {
            let ClipContent::Text { words: stored, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
            *stored = words;
            assert_eq!(validate(&project).is_ok(), valid, "{:?}", validate(&project));
        }
    }

    #[test]
    fn asset_paths_must_be_absolute_and_local_but_may_be_missing() {
        let mut project = Project::new("paths");
        project.assets.push(Asset {
            id: "clip".into(),
            name: "Clip".into(),
            path: std::env::temp_dir().join("missing/clip.mp4").to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 1_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        });
        validate(&project).unwrap();
        for path in [
            "http://host/x.mp4",
            "https://host/x.mp4",
            "concat:/a.mp4|/b.mp4",
            "pipe:0",
            "file:/tmp/x.mp4",
            "clip.mp4",
            "./clip.mp4",
            "",
            "/tmp/a\0http://host/x.mp4",
        ] {
            project.assets[0].path = path.into();
            let error = validate(&project).unwrap_err().to_string();
            assert!(error.starts_with("INVALID_ASSET_PATH:"), "{path:?}: {error}");
        }
        let before = Project::new("edit");
        let mut editor = nuzky_engine::edit::Editor::new(before.clone());
        let assets = project.assets.clone();
        assert!(editor.apply_batch_checked(vec![EditCmd::AddAssets { assets }], None, validate).is_err());
        assert_eq!(editor.project, before);
    }

    /// A shared project could carry links the app would open; only web pages pass.
    #[test]
    fn sound_credits_link_only_to_web_pages() {
        let mut project = Project::new("credits");
        project.assets.push(Asset {
            id: "song".into(),
            name: "Song".into(),
            path: std::env::temp_dir().join("song.mp3").to_string_lossy().into(),
            kind: AssetKind::Audio,
            duration_us: 1_000_000,
            width: 0,
            height: 0,
            fps: 0.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: Some(nuzky_engine::model::Credit {
                source: "openverse".into(),
                id: "b386828e".into(),
                title: "Lofy".into(),
                author: "macouno".into(),
                license: nuzky_engine::model::License::CcBy,
                license_version: "3.0".into(),
                license_url: "https://creativecommons.org/licenses/by/3.0/".into(),
                url: "https://www.jamendo.com/track/317391".into(),
            }),
            part: None,
            empty_shot: false,
            speech: None,
        });
        validate(&project).unwrap();
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "http://example.org", "https://a b"] {
            project.assets[0].credit.as_mut().unwrap().url = bad.into();
            let error = format!("{:#}", validate(&project).unwrap_err());
            assert!(error.starts_with("INVALID_PROJECT: credit of asset song"), "{bad}: {error}");
        }
        project.assets[0].credit.as_mut().unwrap().url = String::new();
        project.assets[0].credit.as_mut().unwrap().title = "line\nbreak".into();
        assert!(validate(&project).is_err());
    }

    #[test]
    fn every_color_field_requires_ascii_hex() {
        let style: nuzky_engine::model::TextStyle = serde_json::from_value(serde_json::json!({
            "fontSize":95.0,"color":"#ffffff","strokeWidth":7.5,"background":"#00000080"
        }))
        .unwrap();
        let mut project = Project::new("colors");
        project
            .apply(EditCmd::AddText {
                start_us: 0,
                text: "Title".into(),
                style,
                duration_us: None,
                transform: None,
                anim_in: None,
                anim_out: None,
            })
            .unwrap();
        validate(&project).unwrap();
        for field in 0..6 {
            for (value, valid) in [
                ("#fff", true),
                ("#FFAA00", true),
                ("#00000080", true),
                ("#€", false),
                ("#ab€", false),
                ("white", false),
                ("#ggg", false),
                ("#12345", false),
                ("fff", false),
                ("#fff ", false),
                ("", false),
            ] {
                let mut candidate = project.clone();
                let ClipContent::Text { style, .. } = &mut candidate.tracks[1].clips[0].content else { panic!() };
                match field {
                    0 => candidate.canvas.background = value.into(),
                    1 => style.color = value.into(),
                    2 => style.stroke_color = value.into(),
                    3 => style.background = Some(value.into()),
                    4 => style.highlight = Some(value.into()),
                    _ => {
                        style.keywords =
                            Some(nuzky_engine::model::Keywords { color: value.into(), pick: Default::default() })
                    }
                }
                let result = validate(&candidate);
                assert_eq!(result.is_ok(), valid, "field {field}: {value:?}");
                if let Err(error) = result {
                    assert!(error.to_string().starts_with("INVALID_COLOR:"), "{error}");
                }
            }
        }
        let mut editor = nuzky_engine::edit::Editor::new(project.clone());
        let set = EditCmd::SetCanvas {
            width: 1080,
            height: 1920,
            background: Some("#€".into()),
            background_blur: None,
            fps: None,
        };
        let error = editor.apply_batch_checked(vec![set], None, validate).unwrap_err();
        assert!(format!("{error:#}").contains("INVALID_COLOR"), "{error:#}");
        assert_eq!(editor.project, project);
    }

    #[test]
    fn word_corrections_are_one_line_of_bounded_text_once_per_word() {
        use nuzky_engine::model::WordCorrection;
        let fix = |original: &str, text: &str| WordCorrection {
            asset_id: "clip".into(),
            source_start_us: 500_000,
            original: original.into(),
            text: text.into(),
        };
        let mut project = Project::new("corrections");
        project.word_corrections = vec![fix("oka", "okna"), fix("to", "tu")];
        // Media removed later leaves its corrections valid: they apply to nothing.
        validate(&project).unwrap();
        let long = "ž".repeat(MAX_CORRECTION_CHARS + 1);
        for bad in [
            fix("oka", ""),
            fix("oka", "  "),
            fix("oka", "two\nlines"),
            fix("oka", "a\u{7}"),
            fix("oka", &long),
            fix("", "okna"),
            WordCorrection { source_start_us: -1, ..fix("x", "y") },
            WordCorrection { asset_id: String::new(), ..fix("x", "y") },
            fix("oka", "okno"),
        ] {
            let mut candidate = project.clone();
            candidate.word_corrections.push(bad.clone());
            let error = validate(&candidate).unwrap_err().to_string();
            assert!(error.starts_with("INVALID_PROJECT:"), "{bad:?}: {error}");
        }
        project.assets.push(Asset {
            id: "clip".into(),
            name: "Clip".into(),
            path: std::env::temp_dir().join("clip.mp4").to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 1_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        });
        let mut editor = nuzky_engine::edit::Editor::new(project.clone());
        let correct = |text: &str| vec![EditCmd::CorrectWords { corrections: vec![fix("word", text)] }];
        let error = editor.apply_batch_checked(correct("two\nlines"), None, validate).unwrap_err().to_string();
        assert!(error.contains("one line"), "{error}");
        assert_eq!(editor.project, project);
        editor.apply_batch_checked(correct("words"), None, validate).unwrap();
        assert_eq!(editor.project.word_corrections.len(), 3);
    }

    #[test]
    fn new_color_adjustments_reject_non_finite_values() {
        let mut project = Project::new("color validation");
        project.assets.push(Asset {
            id: "ramp".into(),
            name: "Ramp".into(),
            path: std::env::temp_dir().join("ramp.ppm").to_string_lossy().into(),
            kind: AssetKind::Image,
            duration_us: 0,
            width: 256,
            height: 16,
            fps: 0.0,
            has_audio: false,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        });
        project.apply(EditCmd::AddClip { asset_id: "ramp".into(), start_us: None, track_id: None }).unwrap();
        validate(&project).unwrap();
        for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, 0.5, 1.0] {
            for candidate in [
                Adjust { exposure: value, ..Adjust::default() },
                Adjust { tint: value, ..Adjust::default() },
                Adjust { highlights: value, ..Adjust::default() },
                Adjust { shadows: value, ..Adjust::default() },
                Adjust { fade: value, ..Adjust::default() },
            ] {
                let ClipContent::Media { adjust, .. } = &mut project.tracks[0].clips[0].content else { panic!() };
                *adjust = candidate;
                let result = validate(&project);
                assert_eq!(result.is_ok(), value.is_finite(), "{candidate:?}: {result:?}");
                if let Err(error) = result {
                    assert!(error.to_string().contains("non-finite adjustment"));
                }
            }
        }
    }

    #[test]
    fn thumbnails_are_one_per_format_with_bounded_text_background_and_outline() {
        use nuzky_engine::model::{Thumbnail, ThumbnailFormat};
        let mut project = Project::new("covers");
        let presets: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../../assets/presets/thumbnails.json")).unwrap();
        let texts: Vec<_> = presets
            .iter()
            .map(|p| serde_json::json!({"text": "HOOK", "style": p["style"], "behind": p["behind"]}))
            .collect();
        let cover = serde_json::json!({"format": "cover_9x16", "timeUs": 0, "texts": texts,
            "outline": {"color": "#ffffff", "width": 10}});
        project.thumbnails = vec![serde_json::from_value(cover).unwrap()];
        // Every preset is a valid style on a cover.
        validate(&project).unwrap();
        let youtube = |change: fn(&mut Thumbnail)| {
            let mut candidate = project.clone();
            let mut thumbnail = candidate.thumbnails[0].clone();
            thumbnail.format = ThumbnailFormat::Youtube16x9;
            change(&mut thumbnail);
            candidate.thumbnails.push(thumbnail);
            validate(&candidate)
        };
        youtube(|_| {}).unwrap();
        // Font sizes are bounded by the thumbnail, here twice the 720 px of a YouTube thumbnail.
        youtube(|t| t.texts[0].style.font_size = 1440.0).unwrap();
        type Break = fn(&mut Thumbnail);
        let broken: [(&str, Break); 12] = [
            ("format", |t| t.format = ThumbnailFormat::Cover9x16),
            ("time", |t| t.time_us = -1),
            ("blur", |t| t.background.blur = 1.5),
            ("dim", |t| t.background.dim = f32::NAN),
            ("colour", |t| t.background.color = "black".into()),
            ("font", |t| t.texts[0].style.font_size = 1441.0),
            ("text colour", |t| t.texts[1].style.background = Some("#€".into())),
            ("frame", |t| t.frame.scale = 0.0),
            ("outline", |t| t.outline.as_mut().unwrap().width = 101.0),
            ("outline colour", |t| t.outline.as_mut().unwrap().color = String::new()),
            ("texts", |t| t.texts = vec![t.texts[0].clone(); 21]),
            ("characters", |t| t.texts[0].text = "x".repeat(501)),
        ];
        for (what, change) in broken {
            let error = youtube(change).unwrap_err().to_string();
            assert!(error.starts_with("INVALID_PROJECT") || error.starts_with("INVALID_COLOR"), "{what}: {error}");
        }
    }

    #[test]
    fn a_shared_project_cannot_bring_chapters_the_list_cannot_show() {
        use nuzky_engine::model::Chapter;
        let chapter = |title: &str, source_us: i64| Chapter { title: title.into(), asset_id: "a".into(), source_us };
        let mut project = Project::new("chapters");
        project.chapters = vec![chapter("Intro", 0), chapter("Úvod a proč", 12_000_000)];
        validate(&project).unwrap();
        for bad in [chapter(" ", 0), chapter("two\nlines", 0), chapter(&"ž".repeat(101), 0), chapter("Late", -1)] {
            project.chapters = vec![bad];
            assert!(validate(&project).is_err(), "{:?}", project.chapters);
        }
        project.chapters = vec![chapter("A", 0); MAX_CHAPTERS + 1];
        assert!(validate(&project).is_err(), "a project file cannot grow without bound");
    }

    /// A shared project can carry anything here, and the app shows these texts and may open the path.
    #[test]
    fn reel_candidates_stay_apart_with_single_line_texts_and_a_path_only_once_made() {
        use nuzky_engine::model::ReelCandidate;
        let candidate = |id: &str, from: usize, to: usize| -> ReelCandidate {
            serde_json::from_value(
                serde_json::json!({"id": id, "from": from, "to": to, "startUs": from as i64 * 1_000_000,
                "endUs": to as i64 * 1_000_000 + 500_000, "title": "Why sleep wins", "hook": "Sleep is a cheat code.",
                "why": "One claim and its proof.", "durationUs": 20_000_000, "score": 0.8, "status": "proposed"}),
            )
            .unwrap()
        };
        let mut project = Project::new("reels");
        project.reel_candidates = vec![candidate("b", 40, 60), candidate("a", 0, 39)];
        validate(&project).unwrap();
        let with = |change: fn(&mut Vec<ReelCandidate>)| {
            let mut changed = project.clone();
            change(&mut changed.reel_candidates);
            validate(&changed)
        };
        // A made one may overlap, since cuts may have moved its words.
        with(|c| {
            c[0].status = nuzky_engine::model::ReelStatus::Made;
            c[0].project_path = Some(std::env::temp_dir().join("talk-reel-1.nuzky").to_string_lossy().into());
            c[0].from = 30;
        })
        .unwrap();
        // So may a rejected one, which gives up its words.
        with(|c| {
            c[0].status = nuzky_engine::model::ReelStatus::Rejected;
            c[0].from = 30;
        })
        .unwrap();
        type Break = fn(&mut Vec<ReelCandidate>);
        let broken: [(&str, Break); 11] = [
            ("shared words", |c| c[0].from = 39),
            ("shared time", |c| c[0].start_us = 39_000_000),
            ("same id", |c| c[0].id = "a".into()),
            ("title", |c| c[0].title = " ".into()),
            ("two lines", |c| c[0].why = "One\nTwo".into()),
            ("score", |c| c[0].score = f32::NAN),
            ("negative pause", |c| c[0].shorten_pauses_us = Some(-1)),
            ("no time", |c| c[0].end_us = c[0].start_us),
            ("path before made", |c| {
                c[0].project_path = Some(std::env::temp_dir().join("x.nuzky").to_string_lossy().into())
            }),
            ("made without path", |c| c[0].status = nuzky_engine::model::ReelStatus::Made),
            ("relative path", |c| {
                c[0].status = nuzky_engine::model::ReelStatus::Made;
                c[0].project_path = Some("x.nuzky".into());
            }),
        ];
        for (what, change) in broken {
            let error = with(change).unwrap_err().to_string();
            assert!(error.starts_with("INVALID_PROJECT"), "{what}: {error}");
        }
    }

    #[test]
    fn clean_voice_needs_a_clip_with_sound() {
        let mut project = Project::new("clean voice");
        for (id, kind, sound) in [("photo", AssetKind::Image, false), ("take", AssetKind::Video, true)] {
            project.assets.push(Asset {
                id: id.into(),
                name: id.into(),
                path: std::env::temp_dir().join(id).to_string_lossy().into(),
                kind,
                duration_us: if sound { 2_000_000 } else { 0 },
                width: 16,
                height: 16,
                fps: 30.0,
                has_audio: sound,
                rotation: 0,
                mirror: false,
                credit: None,
                part: None,
                empty_shot: false,
                speech: None,
            });
            project.apply(EditCmd::AddClip { asset_id: id.into(), start_us: None, track_id: None }).unwrap();
        }
        validate(&project).unwrap();
        for field in ["cleanVoice", "dereverb", "normalize", "leveler", "mono", "voiceEffect", "equalizer", "room"] {
            for index in [0, 1] {
                let mut changed = serde_json::to_value(&project).unwrap();
                changed["tracks"][0]["clips"][index]["content"][field] = match field {
                    "cleanVoice" | "normalize" => true.into(),
                    "mono" => "left".into(),
                    "voiceEffect" => serde_json::json!({"kind": "robot"}),
                    "equalizer" => serde_json::json!({"trebleDb": 6.0}),
                    "room" => serde_json::json!({"kind": "hall"}),
                    _ => 0.5.into(),
                };
                let mut changed: Project = serde_json::from_value(changed).unwrap();
                changed.version = changed.format();
                if index == 1 {
                    validate(&changed).unwrap();
                } else {
                    let error = validate(&changed).unwrap_err().to_string();
                    assert!(
                        error.starts_with("INVALID_PROJECT:") && error.contains("without sound"),
                        "{field}: {error}"
                    );
                }
            }
        }
        for value in [f32::NAN, f32::INFINITY, -0.1, 1.1] {
            for echo in [true, false] {
                let mut changed = project.clone();
                let ClipContent::Media { dereverb, leveler, .. } = &mut changed.tracks[0].clips[1].content else {
                    panic!()
                };
                if echo {
                    *dereverb = value;
                } else {
                    *leveler = value;
                }
                let error = validate(&changed).unwrap_err().to_string();
                assert!(error.starts_with("INVALID_PROJECT: clip "), "{error}");
            }
        }
    }

    /// The renderer divides by a loop's round, and a project file can hold any number.
    #[test]
    fn a_loop_takes_a_round_the_renderer_draws() {
        use nuzky_engine::model::{LoopAnimation, LoopKind};
        let mut project = Project::new("loops");
        let text = serde_json::json!({"type": "addText", "startUs": 0, "text": "Hi",
            "style": {"fontSize": 80, "color": "#ffffff"}});
        project.apply(serde_json::from_value(text).unwrap()).unwrap();
        let ti = project.tracks.iter().position(|t| !t.clips.is_empty()).unwrap();
        let mut with = |duration_us, offset_us| {
            project.tracks[ti].clips[0].anim_loop =
                Some(LoopAnimation { kind: LoopKind::Pulse, duration_us, offset_us });
            project.version = project.format();
            validate(&project)
        };
        with(200_000, 0).unwrap();
        with(10_000_000, 9_999_999).unwrap();
        for (duration_us, offset_us) in [(0, 0), (199_999, 0), (10_000_001, 0), (1_000_000, 1_000_000), (1_000_000, -1)]
        {
            assert!(with(duration_us, offset_us).is_err(), "{duration_us} µs from {offset_us}");
        }
    }

    /// Whether the plugin is installed never decides whether a project opens.
    #[test]
    fn effects_are_checked_for_shape_only() {
        let mut project = Project::new("effects");
        project.assets.push(Asset {
            id: "take".into(),
            name: "take".into(),
            path: std::env::temp_dir().join("take.mp4").to_string_lossy().into(),
            kind: AssetKind::Video,
            duration_us: 2_000_000,
            width: 16,
            height: 16,
            fps: 30.0,
            has_audio: false,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        });
        project.apply(EditCmd::AddClip { asset_id: "take".into(), start_us: None, track_id: None }).unwrap();
        let effect = serde_json::json!({"plugin": "not-installed", "effect": "vhs", "name": "VHS", "version": "1.0.0",
            "params": {"amount": 0.5, "lines": true, "tint": "#FF8800"}});
        let with = |change: &dyn Fn(&mut serde_json::Value)| {
            let mut value = serde_json::to_value(&project).unwrap();
            value["tracks"][0]["clips"][0]["effects"] = serde_json::json!([effect]);
            change(&mut value["tracks"][0]["clips"][0]["effects"]);
            validate(&serde_json::from_value(value).unwrap())
        };
        with(&|_| {}).unwrap();
        type Break<'a> = &'a dyn Fn(&mut serde_json::Value);
        let broken: [(&str, Break); 5] = [
            ("five effects", &|e| *e = serde_json::json!([e[0], e[0], e[0], e[0], e[0]])),
            ("a path as plugin", &|e| e[0]["plugin"] = "../x".into()),
            ("an empty name", &|e| e[0]["name"] = " ".into()),
            ("a colour that is not hex", &|e| e[0]["params"]["tint"] = "orange".into()),
            ("a param id with a space", &|e| e[0]["params"]["a b"] = 1.into()),
        ];
        for (what, change) in broken {
            let error = with(change).unwrap_err().to_string();
            assert!(error.starts_with("INVALID_PROJECT"), "{what}: {error}");
        }
    }
}
