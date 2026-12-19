//! The project as a timeline other editors open, to finish the cut there: OpenTimelineIO, Final Cut Pro XML for
//! Final Cut Pro and DaVinci Resolve, or Final Cut Pro 7 XML for Premiere Pro (`nuzky_interchange::Format`). The
//! clips name their files where they are on this computer; nothing is copied or rendered. The captions go beside
//! it as `.srt` files. What the other editor will not get is said in plain words, once per kind.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project, TrackKind, Transform};
pub use nuzky_interchange::Format;
use nuzky_interchange::{self as timeline, ImportedTimeline, Media, MediaClip};

/// What a timeline export wrote, or would write.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    pub path: PathBuf,
    /// The captions beside it, one file per language.
    pub captions: Vec<PathBuf>,
    /// What the other editor does not get, once per kind with how often; missing media first.
    pub left_out: Vec<String>,
}

/// What exporting the project as `format` to `path` would write, without writing anything. Only for Premiere's XML
/// does it read each file, for the channels of its sound.
/// `folder` is the project's, which relative media paths start from; `speech` the language the captions'
/// speech is in, which names their file when there are several.
pub fn plan(project: &Project, folder: &Path, format: Format, path: &Path, speech: Option<&str>) -> Result<Exported> {
    // Premiere's XML leaves channels after the first two out, which only the files themselves say.
    Ok(prepare(project, folder, format, path, speech, format == Format::Xmeml)?.0)
}

/// Writes the project as `format` to `path`, which must end in its extension, and its captions beside it. The file is
/// replaced only with `replace_timeline` and the captions files only with `replace_captions`, as the user agrees to
/// each; otherwise OUTPUT_EXISTS names the files that are there.
pub fn export(
    project: &Project,
    folder: &Path,
    format: Format,
    path: &Path,
    speech: Option<&str>,
    replace_timeline: bool,
    replace_captions: bool,
) -> Result<Exported> {
    let (exported, text, captions) = prepare(project, folder, format, path, speech, true)?;
    let asked = (!replace_timeline).then_some(path).into_iter();
    let existing: Vec<String> = asked
        .chain(captions.iter().map(|(p, _)| p.as_path()).filter(|_| !replace_captions))
        .filter(|p| p.symlink_metadata().is_ok())
        .map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        .collect();
    match existing.len() {
        0 => {}
        1 => anyhow::bail!("OUTPUT_EXISTS: {} already exists", existing[0]),
        _ => anyhow::bail!("OUTPUT_EXISTS: {} already exist", existing.join(" and ")),
    }
    nuzky_engine::export::write_text(&text, path, replace_timeline)
        .with_context(|| format!("Cannot write {}", path.display()))?;
    nuzky_engine::subtitles::write(&captions, replace_captions)?;
    Ok(exported)
}

type Prepared = (Exported, String, Vec<(PathBuf, String)>);

fn prepare(
    project: &Project,
    folder: &Path,
    format: Format,
    path: &Path,
    speech: Option<&str>,
    probe: bool,
) -> Result<Prepared> {
    ensure!(
        Format::of(path) == Some(format),
        "INVALID_ARGUMENTS: a {} timeline is a .{} file",
        name(format),
        format.extension()
    );
    let mut left = Left::default();
    let neutral = neutral(project, folder, format, probe, &mut left);
    ensure!(
        neutral.tracks.iter().any(|t| !t.clips.is_empty()),
        "NOTHING_TO_EXPORT: the timeline has no video, photo or sound clips; an editor gets only those"
    );
    let written = timeline::write(&neutral, format)?;
    let captions = nuzky_engine::subtitles::files(project, speech, path);
    let mut left_out = left.missing.lines();
    let mut rest = left.kinds.lines();
    rest.extend(written.unwritten);
    rest.sort();
    left_out.extend(rest);
    let exported =
        Exported { path: path.to_path_buf(), captions: captions.iter().map(|(p, _)| p.clone()).collect(), left_out };
    Ok((exported, written.text, captions))
}

/// How the format is named to the person choosing it.
pub fn name(format: Format) -> &'static str {
    match format {
        Format::Otio => "OpenTimelineIO",
        Format::Fcpxml => "Final Cut Pro XML",
        Format::Xmeml => "Premiere Pro XML",
    }
}

#[derive(Default)]
struct Tally(BTreeMap<String, usize>);

impl Tally {
    fn add(&mut self, what: impl Into<String>) {
        *self.0.entry(what.into()).or_default() += 1;
    }

    fn lines(self) -> Vec<String> {
        self.0.into_iter().map(|(what, n)| if n == 1 { what } else { format!("{what} ({n} times)") }).collect()
    }
}

/// What does not come over: media missing from this computer, which the editor shows offline, apart.
#[derive(Default)]
struct Left {
    missing: Tally,
    kinds: Tally,
}

fn resolve(folder: &Path, path: &str) -> PathBuf {
    let path = PathBuf::from(path);
    if path.is_absolute() { path } else { folder.join(path) }
}

/// The project as the neutral timeline the formats are written from. `probe` reads each file's sound channels and
/// timecode, which only writing needs.
fn neutral(project: &Project, folder: &Path, format: Format, probe: bool, left: &mut Left) -> ImportedTimeline {
    let mut out = ImportedTimeline {
        name: project.name.clone(),
        fps: Some(f64::from(project.canvas.fps.max(1))),
        size: Some((project.canvas.width, project.canvas.height)),
        ..ImportedTimeline::default()
    };
    let asset = |id: &str| project.assets.iter().find(|a| a.id == id);
    let mut used: Vec<&Asset> = Vec::new();
    for (index, track) in project.tracks.iter().enumerate() {
        if track.kind == TrackKind::Text {
            // Captions go beside the timeline as .srt files.
            if !track.is_captions() {
                track.clips.iter().for_each(|_| left.kinds.add("Titles and texts"));
            }
            continue;
        }
        let mut clips = Vec::new();
        for clip in &track.clips {
            if !clip.effects.is_empty() {
                left.kinds.add("Effects");
            }
            if clip.anim_in.is_some() || clip.anim_out.is_some() {
                left.kinds.add("Animations");
            }
            let ClipContent::Media {
                asset_id,
                source_in_us,
                volume,
                transform,
                speed,
                reverse,
                ramp,
                adjust,
                fade_in_us,
                fade_out_us,
                clean_voice,
                dereverb,
                normalize,
                leveler,
                shape,
                duck_db,
                mono,
                background,
                eye_contact,
                log,
                lut,
                flip_horizontal,
                flip_vertical,
                ..
            } = &clip.content
            else {
                left.kinds.add(match clip.content {
                    ClipContent::Text { .. } => "Titles and texts",
                    ClipContent::Adjustment { .. } => "Adjustment layers",
                    ClipContent::Shape { .. } => "Shapes",
                    _ => "Motion graphics",
                });
                continue;
            };
            let Some(asset) = asset(asset_id) else { continue };
            let freeze = clip.is_freeze();
            for (on, what) in [
                (*reverse, "Clips played backwards, played forwards there"),
                (!ramp.is_empty(), "Speed ramps, at their average speed"),
                (*adjust != Default::default() || !lut.is_none() || !log.is_none(), "Colour adjustments and LUTs"),
                (*clean_voice, "Clean voice"),
                (*dereverb > 0.0, "Reduce echo"),
                (*normalize, "Match loudness"),
                (*leveler > 0.0, "Even out volume"),
                (*duck_db > 0.0, "Ducking under speech"),
                (!mono.is_off(), "Mono sound"),
                (!background.is_none(), "Backgrounds behind the person"),
                (*eye_contact, "Eye contact"),
                (shape.is_some(), "Rounded corners, borders and shadows"),
                (*flip_horizontal || *flip_vertical, "Flips"),
            ] {
                if on {
                    left.kinds.add(what);
                }
            }
            let shown = std::iter::once(transform).chain(clip.keyframes.iter().map(|k| &k.transform));
            for t in shown {
                if t.mask.is_some() {
                    left.kinds.add("Masks");
                }
                if t.crop.is_some() {
                    left.kinds.add("Cropping");
                }
                if t.opacity < 1.0 {
                    left.kinds.add("Opacity");
                }
            }
            let framed = framing(transform).is_some() || !clip.keyframes.is_empty();
            if framed && asset.kind != AssetKind::Audio && track.kind == TrackKind::Video {
                left.kinds.add("Framing, zooms and moves");
            }
            let sound = !freeze && (*volume != 1.0 || *fade_in_us > 0 || *fade_out_us > 0);
            if format == Format::Otio && sound && asset.has_audio {
                left.kinds.add("Volume and sound fades");
            }
            let path = resolve(folder, &asset.path);
            let speed = if freeze { 0.0 } else { f64::from(*speed) };
            let transition_in = (index == 0).then_some(clip.transition_in).flatten().map(|t| {
                let name =
                    serde_json::to_value(t.kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
                let kind = match t.kind {
                    nuzky_engine::model::TransitionKind::Dissolve => timeline::TransitionKind::Dissolve,
                    nuzky_engine::model::TransitionKind::FadeBlack => timeline::TransitionKind::FadeBlack,
                    _ => timeline::TransitionKind::Other,
                };
                timeline::Transition {
                    name,
                    kind,
                    before_us: t.duration_us / 2,
                    after_us: t.duration_us - t.duration_us / 2,
                }
            });
            clips.push(MediaClip {
                name: asset.name.clone(),
                media: path.to_string_lossy().into_owned(),
                path: Some(path),
                source_in_us: *source_in_us,
                source_out_us: source_in_us + (clip.duration_us as f64 * speed).round() as i64,
                start_us: clip.start_us,
                duration_us: clip.duration_us,
                speed,
                volume: Some(if freeze { 0.0 } else { *volume }),
                transform: framing(transform),
                keyframes: clip
                    .keyframes
                    .iter()
                    .map(|k| timeline::Keyframe { at_us: k.t_us, transform: neutral_transform(&k.transform) })
                    .collect(),
                transition_in,
                still: asset.kind == AssetKind::Image,
                media_size: (asset.kind != AssetKind::Audio).then_some((asset.width, asset.height)),
                fade_in_us: if freeze { 0 } else { *fade_in_us },
                fade_out_us: if freeze { 0 } else { *fade_out_us },
            });
            if !used.iter().any(|a| a.id == asset.id) {
                used.push(asset);
            }
        }
        out.tracks.push(timeline::Track {
            name: track.name.clone(),
            kind: if track.kind == TrackKind::Audio { timeline::TrackKind::Audio } else { timeline::TrackKind::Video },
            hidden: track.hidden,
            muted: track.muted,
            clips,
            texts: Vec::new(),
        });
    }
    for asset in used {
        let path = resolve(folder, &asset.path);
        let here = path.is_file();
        if !here {
            left.missing.add(format!("Missing media: {}", asset.name));
        }
        let guessed = (if asset.has_audio && asset.kind != AssetKind::Image { 2 } else { 0 }, 0);
        let (channels, timecode_us) = match probe && here {
            true => nuzky_engine::media::editor_facts(&path).unwrap_or_else(|e| {
                log::warn!("Reading {} for another editor: {e:#}", path.display());
                guessed
            }),
            false => guessed,
        };
        out.media.push(Media {
            path,
            name: asset.name.clone(),
            duration_us: asset.duration_us,
            fps: (asset.kind == AssetKind::Video && asset.fps > 0.0).then_some(asset.fps),
            size: (asset.kind != AssetKind::Audio).then_some((asset.width, asset.height)),
            still: asset.kind == AssetKind::Image,
            channels: if asset.has_audio { channels } else { 0 },
            timecode_us,
        });
    }
    out
}

fn neutral_transform(t: &Transform) -> timeline::Transform {
    timeline::Transform { scale: t.scale, x: t.x, y: t.y, rotation: t.rotation }
}

/// Where the picture sits, unless it fills the frame as it does by default.
fn framing(t: &Transform) -> Option<timeline::Transform> {
    let moved = t.scale != 1.0 || t.x != 0.0 || t.y != 0.0 || t.rotation != 0.0;
    moved.then(|| neutral_transform(t))
}
