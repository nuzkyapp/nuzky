//! Covers and YouTube thumbnails: the cover the editor shows, drawn by the engine's `render_thumbnail` exactly as the
//! export draws it, and the work of the jobs that pick its frame, mask the person and export it. Each shell runs that
//! work as its own job and shows a frame's small picture its own way.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::Context as _;
use nuzky_analysis::models_dir;
use nuzky_engine::gpu::Image;
use nuzky_engine::model::{ClipContent, Project, Thumbnail, ThumbnailFormat, TrackKind};
use nuzky_engine::thumbnail::{ImageKind, RenderedThumbnail, picture};
use nuzky_engine::{Pending, Renderer, Wait};
use serde::Serialize;

use crate::jobs::{Report, check_cancelled};

/// The renderer of the covers the editor shows. It decodes the original files, as the export does;
/// the preview's renderer decodes the lighter proxies, whose frames would differ from the export's.
#[derive(Default)]
pub struct Covers {
    renderer: Option<Renderer>,
    frame: Option<Frame>,
}

/// The frame of the cover shown last, kept while the picture and time stay, so moving a text does
/// not decode the video again.
struct Frame {
    /// The timeline the frame is drawn from; none for an image.
    picture: Option<Project>,
    time_us: i64,
    /// The image the cover is made from instead of a frame: its id, file and the file's version.
    still: Option<(String, String, String)>,
    image: Image,
    /// The person's mask, once it is in the cache.
    mask: Option<Vec<u8>>,
    /// How many chunks of person outlines the project's clip backgrounds still wait for; as they get made, it is drawn
    /// again.
    waiting: usize,
    /// How the plugin effects of its clips drew (`plugin_effects::stamp`), so a changed or removed plugin draws it again.
    effects: String,
}

/// What the cover canvas shows besides its pixels.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverView {
    pub width: u32,
    pub height: u32,
    pub time_us: i64,
    /// Each text's corners in thumbnail pixels (top-left, top-right, bottom-right, bottom-left); null
    /// for a text that is not drawn.
    pub bounds: Vec<Option<[[f32; 2]; 4]>>,
    /// The share of each text the person covers, 0..1.
    pub hidden: Vec<f32>,
    /// Where the frame is drawn, as for a clip: the corners of its visible part and of the whole frame.
    pub frame: [[[f32; 2]; 4]; 2],
    /// The same for each image on the cover; null for one that is not drawn.
    pub overlays: Vec<Option<[[[f32; 2]; 4]; 2]>>,
    /// The cover cuts the person out of the frame and their mask is not made yet, so it is drawn
    /// without: text behind the person in front of them and no outline.
    pub mask_missing: bool,
    /// What the picture is: the frame's time, or the image with its file's version, so the editor cuts the
    /// person out once per picture.
    pub source: String,
}

/// `project` with `draft` as its cover of `format` in place of the one it has, checked as an edit would be: the cover
/// the editor offers before there is any, or one being changed before it is saved.
pub fn with_draft(mut project: Project, format: ThumbnailFormat, draft: Thumbnail) -> anyhow::Result<Project> {
    anyhow::ensure!(draft.format == format, "The draft is a cover of another format");
    project.thumbnails.retain(|t| t.format != format);
    project.thumbnails.push(draft);
    nuzky_session::validate(&project)?;
    Ok(project)
}

impl Covers {
    /// The cover of `format` `width` pixels wide, as the export draws it, and what the canvas shows besides its
    /// pixels: straight RGBA. `refresh_mask` looks for the mask in the cache again, once a job made it.
    pub fn view(
        &mut self,
        project: &Project,
        format: ThumbnailFormat,
        width: u32,
        refresh_mask: bool,
        cache: &Path,
    ) -> anyhow::Result<(CoverView, Vec<u8>)> {
        let thumbnail =
            project.thumbnail(format).context("THUMBNAIL_MISSING: this project has no cover in that format")?;
        let width = width.clamp(16, format.size().0);
        if let Some(name) = cover_missing(project, thumbnail).first() {
            anyhow::bail!("MEDIA_MISSING: {name}");
        }
        if self.renderer.is_none() {
            let mut renderer = Renderer::new().context("Starting the cover renderer")?;
            // A clip whose person is not found yet shows as recorded, as in the preview.
            renderer.use_mattes(cache.to_path_buf(), Pending::Original);
            self.renderer = Some(renderer);
        }
        let renderer = self.renderer.as_mut().unwrap();
        // Only what the frame is drawn from: the cover's own texts and settings do not change it.
        let shown = thumbnail.image.is_none().then(|| {
            let mut shown = picture(project);
            shown.thumbnails.clear();
            shown
        });
        let still = thumbnail.image.as_ref().and_then(|id| {
            let path = &project.asset(id)?.path;
            Some((id.clone(), path.clone(), nuzky_engine::thumbnail::file_version(path)))
        });
        let waiting = waiting_mattes(project, thumbnail, cache);
        let effects = nuzky_engine::plugin_effects::stamp(project);
        let fresh = !self.frame.as_ref().is_some_and(|f| match &still {
            Some(_) => f.still == still,
            None => {
                f.still.is_none()
                    && f.time_us == thumbnail.time_us
                    && f.picture == shown
                    && f.waiting == waiting
                    && f.effects == effects
            }
        });
        if fresh {
            self.frame = None;
            let image = renderer.thumbnail_frame(project, thumbnail)?;
            let mask = nuzky_vision::cached_alpha(&image.data, (image.width, image.height), cache);
            self.frame =
                Some(Frame { picture: shown, time_us: thumbnail.time_us, still, image, mask, waiting, effects });
        }
        let frame = self.frame.as_mut().unwrap();
        if refresh_mask && frame.mask.is_none() {
            frame.mask = nuzky_vision::cached_alpha(&frame.image.data, (frame.image.width, frame.image.height), cache);
        }
        let (rendered, mask_missing) = draw(renderer, project, thumbnail, &frame.image, frame.mask.as_deref(), width)?;
        let view = CoverView {
            width: rendered.width,
            height: rendered.height,
            time_us: thumbnail.time_us,
            bounds: rendered.bounds,
            hidden: if mask_missing { vec![0.0; thumbnail.texts.len()] } else { rendered.hidden },
            frame: rendered.frame_bounds,
            overlays: rendered.overlay_bounds,
            mask_missing,
            source: match &frame.still {
                Some((id, _, version)) => format!("{id}:{version}"),
                None => thumbnail.time_us.to_string(),
            },
        };
        Ok((view, rendered.rgba))
    }
}

/// The cover `width` pixels wide from its frame, as the export draws it with the person's `mask`. When it needs a
/// mask that is not made yet, the whole frame stands in for the person: its texts in front and no outline. True
/// when it was drawn so.
pub fn draw(
    renderer: &mut Renderer,
    project: &Project,
    thumbnail: &Thumbnail,
    frame: &Image,
    mask: Option<&[u8]>,
    width: u32,
) -> anyhow::Result<(RenderedThumbnail, bool)> {
    if thumbnail.needs_mask() && mask.is_none() {
        let draft = Thumbnail {
            texts: thumbnail
                .texts
                .iter()
                .map(|t| nuzky_engine::model::ThumbnailText { behind: false, ..t.clone() })
                .collect(),
            outline: None,
            ..thumbnail.clone()
        };
        let whole = vec![255; (frame.width * frame.height) as usize];
        return Ok((renderer.render_thumbnail(project, &draft, frame, Some(&whole), width)?, true));
    }
    // The mask only where the export uses it too, so the two never differ.
    let mask = if thumbnail.needs_mask() { mask } else { None };
    Ok((renderer.render_thumbnail(project, thumbnail, frame, mask, width)?, false))
}

/// How many chunks of person and object outlines the project's clips still wait for, which a cover's frame shows as
/// recorded until they are made; none for a cover made from an image.
pub fn waiting_mattes(project: &Project, thumbnail: &Thumbnail, cache: &Path) -> usize {
    if thumbnail.image.is_some() {
        return 0;
    }
    let missing = nuzky_engine::matte::missing(cache, project);
    let eyes = nuzky_engine::eyes::missing(cache, project);
    let motion = nuzky_engine::stabilize::missing(cache, project);
    let copies = nuzky_engine::enhance::missing(cache, project);
    let objects: usize = nuzky_engine::object::missing(cache, project)
        .iter()
        .map(|(asset, tracks)| nuzky_engine::object::chunks_left(cache, asset, tracks))
        .sum();
    missing.iter().chain(&eyes).chain(&motion).chain(&copies).map(|(_, chunks)| chunks.len()).sum::<usize>() + objects
}

/// Names of the missing files of the pictures shown at `t_us`.
pub fn missing_at(project: &Project, t_us: i64) -> Vec<String> {
    missing(project, Some(t_us))
}

/// Names of the missing files a cover is drawn from: its image, or the pictures at its frame, and the images on it.
pub fn cover_missing(project: &Project, thumbnail: &Thumbnail) -> Vec<String> {
    let mut names = match thumbnail.image.as_deref().and_then(|id| project.asset(id)) {
        Some(image) => (!Path::new(&image.path).is_file()).then(|| image.name.clone()).into_iter().collect(),
        None => missing_at(project, thumbnail.time_us),
    };
    for image in thumbnail.overlays.iter().filter_map(|o| project.asset(&o.asset_id)) {
        if !Path::new(&image.path).is_file() && !names.contains(&image.name) {
            names.push(image.name.clone());
        }
    }
    names
}

/// Names of the missing files of the pictures, at `at` or anywhere on the timeline.
pub fn missing(project: &Project, at: Option<i64>) -> Vec<String> {
    let mut names = Vec::new();
    for track in project.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden) {
        for clip in track.clips.iter().filter(|c| at.is_none_or(|t| c.start_us <= t && t < c.end_us())) {
            if let ClipContent::Media { asset_id, .. } = &clip.content
                && let Some(asset) = project.asset(asset_id)
                && !Path::new(&asset.path).is_file()
                && !names.contains(&asset.name)
            {
                names.push(asset.name.clone());
            }
        }
    }
    names
}

/// One frame worth a cover, for the filmstrip of the cover editor.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverCandidate {
    pub time_us: i64,
    pub score: f32,
    /// Each 0..1, higher is better: sharpness and exposure, and with a face eyes_open, mouth, facing,
    /// smile, framing_9x16 and framing_16x9.
    pub parts: BTreeMap<String, f32>,
    pub face: bool,
    /// A JPEG data URL of the frame, about 240 pixels on its long side.
    pub still: String,
}

/// What Pick for me found, as the `output` of its job: candidates best first.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverPick {
    pub format: ThumbnailFormat,
    pub candidates: Vec<CoverCandidate>,
}

/// Whether a job can work on `project`: something is on its timeline and the face and person models can run here.
pub fn check_project(project: &Project) -> anyhow::Result<()> {
    anyhow::ensure!(project.duration_us() > 0, "Add a video to the timeline first.");
    nuzky_vision::runtime::require()
}

/// Reports what finding the person is doing, as each cover job shows it.
pub fn mask_progress<'a>(report: Report<'a>) -> impl FnMut(nuzky_vision::mask::Phase) + 'a {
    move |phase| {
        let label = match phase {
            nuzky_vision::mask::Phase::Waiting => "Waiting for another mask",
            _ => "Finding the person",
        };
        report(0.0, Some(label))
    }
}

/// The best frames of the whole timeline for a cover of `format`, best first, each with the small picture `still`
/// makes of its pixels (about 240 pixels on the long side). With `mattes` the person behind the project's clip
/// backgrounds is found first, downloading the models it needs, and the pictures show them as the export does;
/// without, a clip whose person is not found yet shows as recorded, as in the preview. The models of the frames must
/// be installed.
pub fn pick(
    project: &Project,
    format: ThumbnailFormat,
    (cache, mattes): (&Path, bool),
    cancel: &AtomicBool,
    report: Report,
    still: &mut dyn FnMut(u32, u32, Vec<u8>) -> anyhow::Result<String>,
) -> anyhow::Result<CoverPick> {
    // Which frame suits a cover does not depend on how sharp it is, and copies take minutes.
    let project = &nuzky_engine::enhance::off(project);
    if mattes {
        crate::vision::prepare_mattes(project, cache, cancel, report)?;
    }
    let vision = match format {
        ThumbnailFormat::Cover9x16 => nuzky_vision::Format::Vertical,
        ThumbnailFormat::Youtube16x9 => nuzky_vision::Format::Wide,
    };
    // Which frame suits a cover does not depend on what is behind the person.
    let plain = nuzky_engine::matte::without_backgrounds(project);
    let found = nuzky_vision::thumbnail_frames(&plain, &models_dir(), Some(vision), cancel, &mut |phase, done| {
        let label = match phase {
            nuzky_vision::thumbnails::Phase::Looking => "Looking through the video",
            nuzky_vision::thumbnails::Phase::Scoring => "Scoring frames",
        };
        report(done, Some(label))
    })?;
    let shown = picture(project);
    let mut renderer = Renderer::new().context("Starting the cover renderer")?;
    renderer.use_mattes(cache.to_path_buf(), if mattes { Pending::Fail } else { Pending::Original });
    let (w, h) = still_size(project);
    let mut candidates = Vec::with_capacity(found.len());
    for candidate in &found {
        check_cancelled(cancel)?;
        let rgba = renderer.render_until(&shown, candidate.time_us, w, h, Wait::Exact, false, cancel)?;
        candidates.push(CoverCandidate {
            time_us: candidate.time_us,
            score: candidate.score,
            parts: candidate.parts.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
            face: !candidate.faces.is_empty(),
            still: still(w, h, rgba)?,
        });
    }
    Ok(CoverPick { format, candidates })
}

/// About 240 pixels on the long side, in the canvas's shape.
pub fn still_size(project: &Project) -> (u32, u32) {
    let (w, h) = (project.canvas.width.max(1) as f32, project.canvas.height.max(1) as f32);
    let k = 240.0 / w.max(h);
    ((((w * k).round() as u32).max(16)) & !1, (((h * k).round() as u32).max(16)) & !1)
}

/// What masking the person in a cover's picture finds, as the `output` of its job.
fn masked(mask: &nuzky_vision::Mask) -> serde_json::Value {
    serde_json::json!({"person": mask.person, "found": mask.subject_box.is_some()})
}

/// What a cover's person is masked in: the timeline's frame at a time, or a project image the cover is made from.
pub enum MaskOf {
    Frame(i64),
    Image(String),
}

/// Checks that the picture `of` can be masked in `project`, with each of its files there.
pub fn check_mask(project: &Project, of: &MaskOf) -> Result<(), String> {
    match of {
        MaskOf::Image(id) => {
            let asset = project.asset(id).ok_or("The cover's image is no longer in the project.")?;
            if !Path::new(&asset.path).is_file() {
                return Err(format!("MEDIA_MISSING: {}", asset.name));
            }
        }
        MaskOf::Frame(time_us) => {
            if !(0..project.duration_us()).contains(time_us) {
                return Err("The cover's frame is past the end of the video. Choose its frame again.".into());
            }
            if let Some(name) = missing_at(project, *time_us).first() {
                return Err(format!("MEDIA_MISSING: {name}"));
            }
        }
    }
    Ok(())
}

/// Masks the person in the picture `of` into the cache, where `Covers::view` finds the mask, once the mask models
/// are installed; for a frame with `mattes`, once the person behind the project's clip backgrounds is found,
/// downloading the models it needs.
pub fn mask(
    project: &Project,
    of: &MaskOf,
    (cache, mattes): (&Path, bool),
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<serde_json::Value> {
    let mask = match of {
        MaskOf::Image(id) => {
            let still = Renderer::new().context("Starting the cover renderer")?.still(project, id)?;
            let size = (still.width, still.height);
            let rgba = std::sync::Arc::unwrap_or_clone(still.data);
            nuzky_vision::segment_picture(rgba, size, &models_dir(), cache, cancel, &mut mask_progress(report))?
        }
        MaskOf::Frame(time_us) => {
            if mattes {
                let around = nuzky_engine::enhance::around(project, *time_us);
                crate::vision::prepare_mattes(&around, cache, cancel, report)?;
            }
            nuzky_vision::segment_subject(project, *time_us, &models_dir(), cache, cancel, &mut mask_progress(report))?
        }
    };
    Ok(masked(&mask))
}

/// Masks the person in the frame at `time_us` into the cache, for the best frame Pick for me found.
pub fn mask_best(
    project: &Project,
    time_us: i64,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<()> {
    nuzky_vision::segment_subject(project, time_us, &models_dir(), cache, cancel, &mut mask_progress(report))?;
    Ok(())
}

/// A cover export checked before its job starts: the project as it is, its cover and the file it goes to.
pub struct CoverExport {
    pub project: Project,
    pub thumbnail: Thumbnail,
    pub format: ThumbnailFormat,
    pub out: PathBuf,
    pub kind: ImageKind,
    pub replace_existing: bool,
}

/// A cover as it was written.
pub struct WrittenCover {
    pub rendered: RenderedThumbnail,
    pub bytes: usize,
    /// What it was drawn without, as the finished export says it.
    pub note: Option<String>,
}

impl CoverExport {
    /// Checks the export of the cover of `format` to `out`: a `.png` or `.jpg` file that does not replace an existing
    /// one without `replace_existing`, nor one of the project's files, and every file the cover is drawn from there.
    pub fn prepare(
        project: Project,
        format: ThumbnailFormat,
        out: PathBuf,
        replace_existing: bool,
    ) -> Result<Self, String> {
        let kind = ImageKind::of(&out).ok_or("Save the cover as a .png or .jpg file.")?;
        crate::export::check_destination(&out, replace_existing)?;
        Self::checked(project, format, out, kind, replace_existing)
    }

    /// The checks of `prepare` that read the project, for a shell that checked the file first.
    pub fn checked(
        project: Project,
        format: ThumbnailFormat,
        out: PathBuf,
        kind: ImageKind,
        replace_existing: bool,
    ) -> Result<Self, String> {
        let thumbnail = project.thumbnail(format).cloned().ok_or("Make the cover first.")?;
        nuzky_engine::export::check_source_path(&project, &out).map_err(|e| format!("{e:#}"))?;
        if let Some(name) = cover_missing(&project, &thumbnail).first() {
            return Err(format!("MEDIA_MISSING: {name}"));
        }
        Ok(Self { project, thumbnail, format, out, kind, replace_existing })
    }

    /// Writes the cover at its full size, downloading the mask models first when it cuts the person out.
    pub fn run(&self, cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<WrittenCover> {
        let (project, thumbnail) = (&self.project, &self.thumbnail);
        if thumbnail.image.is_none() {
            let around = nuzky_engine::enhance::around(project, thumbnail.time_us);
            crate::vision::prepare_mattes(&around, cache, cancel, report)?;
        }
        report(0.0, Some("Rendering"));
        let mut renderer = Renderer::new().context("Starting the cover renderer")?;
        renderer.use_mattes(cache.to_path_buf(), Pending::Fail);
        renderer.wait_for_effects();
        let frame = renderer.thumbnail_frame_until(project, thumbnail, cancel)?;
        let mask = if thumbnail.needs_mask() {
            nuzky_mcp::vision_models::download_models(
                nuzky_vision::models::MASK,
                false,
                "Downloading cover models",
                cancel,
                |value, phase| report(value, Some(phase)),
            )?;
            let size = (frame.width, frame.height);
            let (alpha, _) = nuzky_vision::subject_alpha(
                &frame.data,
                size,
                &models_dir(),
                cache,
                cancel,
                &mut mask_progress(report),
            )?;
            Some(alpha)
        } else {
            None
        };
        check_cancelled(cancel)?;
        report(0.9, Some("Rendering"));
        let rendered = renderer.render_thumbnail(project, thumbnail, &frame, mask.as_deref(), self.format.size().0)?;
        let bytes = nuzky_engine::thumbnail::encode(&rendered, self.kind)?;
        nuzky_engine::thumbnail::save(&self.out, &bytes, self.replace_existing, cancel)?;
        let note = nuzky_engine::thumbnail::left_out(project, thumbnail, renderer.effects_drawn_without());
        Ok(WrittenCover { rendered, bytes: bytes.len(), note })
    }
}
