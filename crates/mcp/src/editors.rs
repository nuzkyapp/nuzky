//! The project as a timeline other editors open, to finish the cut there: OpenTimelineIO, Final Cut Pro XML for
//! Final Cut Pro and DaVinci Resolve, or Final Cut Pro 7 XML for Premiere Pro (`nuzky_interchange::Format`). The
//! clips name their files where they are on this computer; nothing is copied or rendered. From a phone, whose files no
//! computer reaches, they name copies in a folder beside the timeline (`export_to_carry`). The captions go beside
//! it as `.srt` files. What the other editor will not get is said in plain words, once per kind.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project, Stem, TrackKind, Transform};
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
    Ok(prepare(project, folder, format, path, speech, (format == Format::Xmeml, false))?.exported)
}

/// The folder beside a timeline to carry, which holds its media.
pub const MEDIA_DIR: &str = "Media";

/// A media file of a timeline to carry: where it is now, and its name in `MEDIA_DIR`.
#[derive(Clone, Debug, PartialEq)]
pub struct Carried {
    pub from: PathBuf,
    pub name: String,
}

/// The media `export_to_carry` would name, each file once.
pub fn media_to_carry(project: &Project, folder: &Path, format: Format, path: &Path) -> Result<Vec<Carried>> {
    Ok(prepare(project, folder, format, path, None, (false, true))?.media)
}

/// Writes the project as `export` does, to open on another computer: the clips name their files in `MEDIA_DIR` beside
/// the timeline, where the caller copies the media this answers. Missing media is named there too and not answered.
pub fn export_to_carry(
    project: &Project,
    folder: &Path,
    format: Format,
    path: &Path,
    speech: Option<&str>,
) -> Result<(Exported, Vec<Carried>)> {
    let prepared = prepare(project, folder, format, path, speech, (true, true))?;
    nuzky_engine::export::write_text(&prepared.text, path, false)
        .with_context(|| format!("Cannot write {}", path.display()))?;
    nuzky_engine::subtitles::write(&prepared.captions, false)?;
    Ok((prepared.exported, prepared.media))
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
    let Prepared { exported, text, captions, .. } = prepare(project, folder, format, path, speech, (true, false))?;
    ensure!(
        captions.is_empty() || !nuzky_agent::one_file_only(path),
        "FLATPAK_FOLDER: Flatpak lets Nuzky save only the file you named there, not the captions beside it. Save it in \
         your Videos folder instead."
    );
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

struct Prepared {
    exported: Exported,
    text: String,
    captions: Vec<(PathBuf, String)>,
    /// The files to copy into `MEDIA_DIR`, when the clips name them there.
    media: Vec<Carried>,
}

/// `probe` reads each file's sound channels and timecode, which only writing needs; `carry` names the media in
/// `MEDIA_DIR` beside the timeline.
fn prepare(
    project: &Project,
    folder: &Path,
    format: Format,
    path: &Path,
    speech: Option<&str>,
    (probe, carry): (bool, bool),
) -> Result<Prepared> {
    ensure!(
        Format::of(path) == Some(format),
        "INVALID_ARGUMENTS: a {} timeline is a .{} file",
        name(format),
        format.extension()
    );
    let mut left = Left::default();
    let mut neutral = neutral(project, folder, format, probe, &mut left);
    let media = if carry { put_beside(&mut neutral) } else { Vec::new() };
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
    left_out.extend(project.has_timelines().then(|| crate::templates::other_timelines(project)));
    let exported =
        Exported { path: path.to_path_buf(), captions: captions.iter().map(|(p, _)| p.clone()).collect(), left_out };
    Ok(Prepared { exported, text: written.text, captions, media })
}

/// Has the clips of `timeline` name their files in `MEDIA_DIR`, each under a name of its own that is the same as an
/// address and as a path, and answers the files that are there to copy.
fn put_beside(timeline: &mut ImportedTimeline) -> Vec<Carried> {
    let mut names = std::collections::HashMap::<PathBuf, PathBuf>::new();
    let mut taken = std::collections::HashSet::new();
    let mut carried = Vec::new();
    for media in &mut timeline.media {
        let plain = |text: &str| -> String {
            text.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect()
        };
        let stem = plain(&media.path.file_stem().unwrap_or_default().to_string_lossy());
        let ext = media.path.extension().map(|e| format!(".{}", plain(&e.to_string_lossy()))).unwrap_or_default();
        let name = (1..)
            .map(|n| if n == 1 { format!("{stem}{ext}") } else { format!("{stem}-{n}{ext}") })
            .find(|name| taken.insert(name.to_lowercase()))
            .unwrap_or_default();
        let beside = Path::new(MEDIA_DIR).join(&name);
        let from = std::mem::replace(&mut media.path, beside.clone());
        if from.is_file() {
            carried.push(Carried { from: from.clone(), name });
        }
        names.insert(from, beside);
    }
    for clip in timeline.tracks.iter_mut().flat_map(|track| &mut track.clips) {
        if let Some(beside) = clip.path.as_ref().and_then(|path| names.get(path)) {
            clip.media = beside.to_string_lossy().into_owned();
            clip.path = Some(beside.clone());
        }
    }
    carried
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

/// The project as the neutral timeline the formats are written from; `probe` as in `prepare`.
fn neutral(project: &Project, folder: &Path, format: Format, probe: bool, left: &mut Left) -> ImportedTimeline {
    let mut out = ImportedTimeline {
        name: project.name.clone(),
        fps: Some(f64::from(project.canvas.fps.max(1))),
        size: Some((project.canvas.width, project.canvas.height)),
        ..ImportedTimeline::default()
    };
    let asset = |id: &str| project.assets.iter().find(|a| a.id == id);
    let mut used: Vec<&Asset> = Vec::new();
    // The voices heard, by file and time: each is written as the whole sound of its file, so the background under it is not.
    let heard = project.tracks.iter().filter(|t| !t.muted).flat_map(|t| &t.clips);
    let voices: Vec<(&str, i64, i64)> = heard
        .filter_map(|c| match &c.content {
            ClipContent::Media { asset_id, stem: Stem::Voice, volume, .. } if *volume > 0.0 => {
                Some((asset_id.as_str(), c.start_us, c.end_us()))
            }
            _ => None,
        })
        .collect();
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
            if clip.anim_in.is_some() || clip.anim_out.is_some() || clip.anim_loop.is_some() {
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
            if !stem.is_full() {
                left.kinds.add("The split of sound into voice and background, whole there");
                let under = |&(id, start, end): &(&str, i64, i64)| {
                    id == asset_id && clip.start_us < end && start < clip.end_us()
                };
                if *stem == Stem::Background && voices.iter().any(under) {
                    continue;
                }
            }
            let freeze = clip.is_freeze();
            for (on, what) in [
                (*reverse, "Clips played backwards, played forwards there"),
                (!ramp.is_empty(), "Speed ramps, at their average speed"),
                (*adjust != Default::default() || !lut.is_none() || !log.is_none(), "Colour adjustments and LUTs"),
                (*clean_voice, "Clean voice"),
                (*dereverb > 0.0, "Reduce echo"),
                (*normalize, "Match loudness"),
                (*leveler > 0.0, "Even out volume"),
                (!voice_effect.is_none(), "Voice changer"),
                (!equalizer.is_flat(), "Equalizer"),
                (!room.is_none(), "Echo and rooms"),
                (*duck_db > 0.0, "Ducking under speech"),
                (!mono.is_off(), "Mono sound"),
                (!background.is_none(), "Backgrounds behind the person"),
                (*eye_contact, "Eye contact"),
                (!stabilize.is_none(), "Stabilization"),
                (*enhance, "Enhance"),
                (!chroma_key.is_none(), "Chroma key"),
                (!cutout.is_none(), "Cut out objects"),
                (shape.is_some(), "Rounded corners, borders and shadows"),
            ] {
                if on {
                    left.kinds.add(what);
                }
            }
            let shown = std::iter::once(transform).chain(clip.keyframes.iter().map(|k| &k.transform));
            for t in shown {
                if !t.masks.is_empty() {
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
            let path = nuzky_engine::export::outside_path(resolve(folder, &asset.path));
            let speed = if freeze { 0.0 } else { f64::from(*speed) };
            let transition_in = (index == 0).then_some(clip.transition_in.as_ref()).flatten().map(|t| {
                let own = serde_json::to_value(t.kind).ok().and_then(|v| v.as_str().map(str::to_owned));
                let name = t.look.as_ref().map(|look| look.name.clone()).or(own).unwrap_or_default();
                let kind = match t.kind {
                    _ if t.look.is_some() => timeline::TransitionKind::Other,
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
            path: nuzky_engine::export::outside_path(path),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeline_to_carry_names_its_media_beside_it_and_opens_there() {
        let dir = std::env::temp_dir().join(format!("nuzky-carry-{}", nuzky_engine::edit::new_id()));
        let files = ["a/Můj talk #1.mov", "a/clip.mov", "b/clip.MOV"].map(|name| dir.join(name));
        for file in &files {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, b"").unwrap();
        }
        let asset = |path: &PathBuf| -> Asset {
            let name = path.file_name().unwrap().to_string_lossy();
            serde_json::from_value(serde_json::json!({
                "id": nuzky_engine::edit::new_id(), "kind": "video", "path": path, "name": name,
                "durationUs": 2_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": true,
            }))
            .unwrap()
        };
        let assets = files.iter().chain([&dir.join("gone.mov")]).map(asset).collect();
        let project = nuzky_session::store::project_from_media("Talk", assets).unwrap();
        for format in [Format::Otio, Format::Fcpxml, Format::Xmeml] {
            let out = dir.join("out").join(format.extension());
            std::fs::create_dir_all(out.join(MEDIA_DIR)).unwrap();
            let path = out.join(format!("Talk.{}", format.extension()));
            let (exported, media) = export_to_carry(&project, &dir, format, &path, None).unwrap();
            assert_eq!(exported.left_out[0], "Missing media: gone.mov");
            let names: Vec<_> = media.iter().map(|file| file.name.as_str()).collect();
            assert_eq!(names, ["Můj_talk__1.mov", "clip.mov", "clip-2.MOV"], "one name each, also where case is one");
            assert_eq!(media.iter().map(|file| &file.from).collect::<Vec<_>>(), files.iter().collect::<Vec<_>>());
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(!text.contains("file:") && text.contains("Media/clip-2.MOV"), "{text}");
        }
        let out = dir.join("out/otio");
        std::fs::write(out.join("Media/Můj_talk__1.mov"), b"").unwrap();
        let opened = timeline::read(&out.join("Talk.otio")).unwrap().timeline;
        let first = opened.tracks.iter().flat_map(|t| &t.clips).next().unwrap();
        assert_eq!(first.path.as_deref(), Some(out.join("Media/Můj_talk__1.mov").as_path()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
