//! Exporting the open project: what is checked before any work starts, the render itself with what it needs first,
//! the sentences the finished export shows, and what the style learns from the exported cut.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use nuzky_engine::edit::TimeRange;
use nuzky_engine::export::{
    AudioLoudness, Delivery, EncoderChoice, ExportOptions, Quality, VideoCodec, check_extension, check_options,
    export_again,
};
use nuzky_engine::model::Project;
use nuzky_mcp::style::{Moment, Store};
use nuzky_session::{host::Host, transcripts::TranscriptStore};
use serde::{Deserialize, Serialize};

use crate::jobs::Report;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ExportRequest {
    /// Short side in pixels: 720, 1080, 1440 or 2160.
    pub resolution: u32,
    pub fps: u32,
    /// "high" | "recommended" | "small"
    pub quality: Quality,
    /// Delivery format and -14 LUFS sound level. Resolution must match the preset; YouTube and
    /// Shorts accept fps up to 60, the others require 30.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub preset: Option<Delivery>,
    /// Also save the captions beside the video as `.srt` files, one per language (`subtitles::files`).
    #[serde(default)]
    pub srt: bool,
    /// Also save the YouTube chapters beside the video (`chapters::file_path`).
    #[serde(default)]
    pub chapters: bool,
    /// HDR: 10-bit HEVC in HLG, keeping the light of HDR footage (`ExportOptions::hdr`).
    #[serde(default)]
    pub hdr: bool,
    /// The format of the video; HDR is always HEVC. ProRes takes a path ending in `.mov`.
    #[serde(default)]
    pub codec: VideoCodec,
    #[serde(default)]
    pub encoder: EncoderChoice,
    /// Bits per second of the picture in place of the quality; not with ProRes.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub bitrate: Option<u32>,
    /// Only the sound, in the format the path's extension names (`ExportOptions::audio_only`); the picture settings
    /// are not used.
    #[serde(default)]
    pub audio_only: bool,
    /// How loud the sound alone goes out.
    #[serde(default)]
    pub audio_loudness: AudioLoudness,
    /// Only this part of the timeline (`ExportOptions::range`); absent is all of it. Takes no `.srt` or chapters.
    #[serde(default)]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub range: Option<TimeRange>,
}

impl ExportRequest {
    pub fn options(&self, replace_existing: bool) -> ExportOptions {
        ExportOptions {
            crf: self.quality.crf(),
            replace_existing,
            resolution: Some(self.resolution),
            fps: Some(self.fps),
            delivery: self.preset,
            hdr: self.hdr,
            codec: self.codec,
            encoder: self.encoder,
            bitrate: self.bitrate,
            audio_only: self.audio_only,
            audio_loudness: self.audio_loudness,
            range: self.range,
            ..ExportOptions::default()
        }
    }
}

/// Without confirmed replacement, an existing destination fails before any work starts.
pub fn check_destination(out: &Path, replace_existing: bool) -> Result<(), String> {
    if !replace_existing && out.symlink_metadata().is_ok() {
        let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("DESTINATION_EXISTS: {name} already exists"));
    }
    nuzky_engine::export::check_writable(out, replace_existing).map_err(|error| format!("{error:#}"))
}

/// The project's captions as `.srt` files beside `base`, named as `subtitles::files` names them.
pub fn caption_files(
    project: &Project,
    transcripts: &TranscriptStore,
    base: &Path,
) -> Result<Vec<(PathBuf, String)>, String> {
    // Unknown, as when a file was moved, only leaves the language out of the name.
    let speech = nuzky_mcp::transcript::heard_language(project, transcripts).unwrap_or_else(|e| {
        log::warn!("The language of the speech is unknown: {e:#}");
        None
    });
    Ok(nuzky_engine::subtitles::files(project, speech.as_deref(), base))
}

/// The YouTube chapters of the project as the file beside `base` holds them.
fn chapters_file(project: &Project, transcripts: &TranscriptStore, base: &Path) -> Result<(PathBuf, String), String> {
    let derived = nuzky_mcp::transcript::derive(project, transcripts).map_err(|e| format!("{e:#}"))?;
    let list = nuzky_mcp::chapters::list(project, &derived);
    if list.chapters.is_empty() {
        return Err("There are no chapters to save. Suggest them in the Transcript tab first.".into());
    }
    let text = nuzky_engine::chapters::file_text(&list).ok_or_else(|| list.problem.unwrap_or_default())?;
    Ok((nuzky_engine::chapters::file_path(base), text))
}

/// Captions and chapters files that are already there are replaced only once someone said so, as the credits are.
fn check_captions(files: &[(PathBuf, String)]) -> Result<(), String> {
    let name = |path: &PathBuf| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let existing: Vec<String> =
        files.iter().filter(|(path, _)| path.symlink_metadata().is_ok()).map(|(p, _)| name(p)).collect();
    match existing.len() {
        0 => Ok(()),
        1 => Err(format!("CAPTIONS_EXIST: {} already exists", existing[0])),
        _ => Err(format!("CAPTIONS_EXIST: {} already exist", existing.join(" and "))),
    }
}

/// The one question for the refusals of several files of an export: every credits file that is there, or else every
/// captions and chapters file, so nobody agrees to replace a file that was not named. `prepare` refuses the credits first.
pub fn ask_together(refused: &[String]) -> Option<String> {
    ["CREDITS_EXIST", "CAPTIONS_EXIST"].into_iter().find_map(|kind| {
        let names: Vec<&str> = refused
            .iter()
            .filter_map(|why| why.strip_prefix(kind)?.strip_prefix(": ")?.split(" already exist").next())
            .collect();
        match names.as_slice() {
            [] => None,
            [_] => refused.iter().find(|why| why.starts_with(kind)).cloned(),
            _ => Some(format!("{kind}: {} already exist", names.join(", "))),
        }
    })
}

/// Saves only the captions of `project`, as `.srt` files beside `base` (`reel.srt`, or `reel.cs.srt` and
/// `reel.en.srt`), and returns where. An existing file is replaced only with `replace_existing`.
pub fn save_captions(
    project: &Project,
    transcripts: &TranscriptStore,
    base: &Path,
    replace_existing: bool,
) -> Result<Vec<String>, String> {
    let files = caption_files(project, transcripts, base)?;
    if files.is_empty() {
        return Err("There are no captions to save. Make them in the Captions tab first.".into());
    }
    if files.iter().any(|(file, _)| file != base) {
        takes_files_beside(base)?;
    }
    if !replace_existing {
        check_captions(&files)?;
    }
    nuzky_engine::subtitles::write(&files, replace_existing).map_err(|e| format!("{e:#}"))?;
    Ok(files.into_iter().map(|(path, _)| path.to_string_lossy().into_owned()).collect())
}

/// An export checked against everything that would fail it before any work starts, ready to `run`.
pub struct Export {
    pub project: Project,
    pub out: PathBuf,
    pub options: ExportOptions,
    moment: anyhow::Result<Option<Moment>>,
    transcripts: TranscriptStore,
}

/// What a video was drawn without, by name: effects that are not installed, effects only a newer Nuzky has, effects that
/// failed to draw, and LUTs that are not in the library.
#[derive(Default, Serialize)]
pub struct Without {
    pub effects: Vec<String>,
    pub newer: Vec<String>,
    pub broken: Vec<String>,
    pub luts: Vec<String>,
}

impl Without {
    /// Adds what another video of the same export was drawn without, each name once.
    pub fn add(&mut self, other: Without) {
        let kinds = [
            (&mut self.effects, other.effects),
            (&mut self.newer, other.newer),
            (&mut self.broken, other.broken),
            (&mut self.luts, other.luts),
        ];
        for (all, more) in kinds {
            for name in more {
                if !all.contains(&name) {
                    all.push(name);
                }
            }
        }
    }
}

/// How an export that ran to its end went out.
pub struct Exported {
    /// What the video was drawn without, as the finished export says it.
    pub note: Option<String>,
    pub without: Without,
    /// The options it was written with: its encoder, and H.264 where a hardware encoder failed and nothing else wrote its
    /// format, as on a phone.
    pub options: ExportOptions,
}

/// The credits file that CC BY sounds and footage of `project` bring beside `out`, if they do.
pub fn credits_file(project: &Project, out: &Path) -> Option<PathBuf> {
    nuzky_engine::credits::credits(project).map(|_| nuzky_engine::credits::credits_path(out))
}

/// Fails when the credits file that CC BY sounds and footage of `project` bring beside `out` is already there.
pub fn check_credits(project: &Project, out: &Path) -> Result<(), String> {
    let credits = nuzky_engine::credits::credits_path(out);
    if nuzky_engine::credits::credits(project).is_some() && credits.symlink_metadata().is_ok() {
        let name = credits.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(format!("CREDITS_EXIST: {name} already exists"));
    }
    Ok(())
}

/// Fails where Flatpak lets Nuzky write only the file the user named: a file beside it would vanish unseen.
pub fn takes_files_beside(out: &Path) -> Result<(), String> {
    if nuzky_agent::one_file_only(out) {
        return Err(
            "FLATPAK_FOLDER: Flatpak lets Nuzky save only the file you named there, not the captions, chapters or \
                    credits beside it. Save it in your Videos folder instead."
                .into(),
        );
    }
    Ok(())
}

/// Fails where Flatpak lets Nuzky write only the file the user named, before the first of several timelines is rendered.
pub fn takes_several(out: &Path) -> Result<(), String> {
    if nuzky_agent::one_file_only(out) {
        return Err("FLATPAK_FOLDER: Flatpak lets Nuzky save only the file you named there, not one for each \
                    timeline. Save them in your Videos folder instead."
            .into());
    }
    Ok(())
}

/// Checks an export of a timeline of the open project of `host`, the open one without `timeline_id`, to `out` with `options`, whose `replace_*` say which files beside
/// the video may be replaced: the timeline has something on it, the credits, `.srt` files (`srt`) and chapters
/// (`chapters`) beside it may be written, and the options suit the project and the path. The destination itself is
/// `check_destination`, before this.
pub fn prepare(
    host: &Host,
    timeline_id: Option<&str>,
    out: PathBuf,
    options: ExportOptions,
    srt: bool,
    chapters: bool,
) -> Result<Export, String> {
    let open = host.session.timeline().0;
    let session = host.session.state_on(timeline_id.unwrap_or(&open)).map_err(|e| format!("{e:#}"))?;
    let project = session.project;
    // What this cut teaches is checked against the project as exported, with the AI runs before it. A part of the
    // timeline is not the creator's cut.
    let moment = match options.range {
        None if project.open_timeline().0 == open => {
            nuzky_mcp::style::moment(&host.session, project.clone(), session.open_run.is_some(), false)
        }
        _ => Ok(None),
    };
    let transcripts = host.transcripts.clone();
    if project.duration_us() <= 0 {
        return Err(match project.has_timelines() {
            true => format!("“{}” is empty. Add something to it before exporting.", project.open_timeline().1),
            false => "Add something to the timeline before exporting.".into(),
        });
    }
    // CC BY sounds and footage bring a credits file beside the video; replacing one there is asked on its own.
    if !options.replace_credits {
        check_credits(&project, &out)?;
    }
    if srt || chapters || nuzky_engine::credits::credits(&project).is_some() {
        takes_files_beside(&out)?;
    }
    let captions = if srt { caption_files(&project, &transcripts, &out)? } else { Vec::new() };
    let chapters = if chapters { Some(chapters_file(&project, &transcripts, &out)?) } else { None };
    let unasked = captions
        .iter()
        .filter(|_| !options.replace_captions)
        .chain(chapters.iter().filter(|_| !options.replace_chapters));
    check_captions(&unasked.cloned().collect::<Vec<_>>())?;
    let options = ExportOptions { captions, chapters, ..options };
    check_options(&project, &options).map_err(|e| e.to_string())?;
    check_extension(&out, &options).map_err(|e| e.to_string())?;
    nuzky_engine::export::sound_format(&out, &options).map_err(|e| e.to_string())?;
    Ok(Export { project, out, options, moment, transcripts })
}

impl Export {
    /// The files that go beside the video once it is saved: captions, chapters and credits.
    pub fn files_beside(&self) -> Vec<PathBuf> {
        let (captions, chapters) = (self.options.captions.iter(), self.options.chapters.iter());
        captions.chain(chapters).map(|(path, _)| path.clone()).chain(credits_file(&self.project, &self.out)).collect()
    }

    /// Renders the export: clips with a background need the person found in every frame they show first, and the
    /// model that finds them (`mattes` runs after that, also when it stopped partway). A hardware encoder that fails
    /// partway does not end it (`export_again`), and the note says so. Once it is out and not stopped, the style learns
    /// from the cut.
    pub fn run(
        self,
        cache: &Path,
        cancel: &AtomicBool,
        report: Report,
        mattes: impl FnOnce(),
    ) -> anyhow::Result<Exported> {
        let Export { project, out, options, moment, transcripts } = self;
        let held = |project: &Project| !options.audio_only && nuzky_engine::matte::held_unseen(cache, project);
        let shown = nuzky_engine::export::waited_for(&project, &options)?;
        if (!options.audio_only && !nuzky_engine::matte::prepared(cache, &shown)) || held(&project) {
            let prepared = crate::vision::prepare_mattes(&shown, cache, cancel, &mut *report);
            mattes();
            prepared?;
        }
        crate::split::split_missing(&project, cache, cancel, &mut *report)?;
        let empty_handed = held(&project);
        let nuzky_engine::export::Exported { measured, options, note } =
            export_again(&project, cache, &out, options, cancel, |p| report(p.fraction, Some(p.phase.label())))?;
        let mut notes: Vec<String> = note.into_iter().collect();
        let mut without = Without::default();
        if !measured.drawn_without.is_empty() {
            let issues = nuzky_engine::plugin_effects::issues(&project);
            notes.push(nuzky_engine::plugin_effects::exported_without(&measured.drawn_without, &issues));
            for name in measured.drawn_without {
                let kind = match issues.iter().find(|i| i.name == name && i.broken.is_none() && i.slow.is_none()) {
                    Some(issue) if issue.newer => &mut without.newer,
                    Some(_) => &mut without.effects,
                    None => &mut without.broken,
                };
                kind.push(name);
            }
        }
        if !options.audio_only {
            without.luts = nuzky_engine::color::missing_luts(&project, nuzky_engine::color::luts_dir().as_deref());
        }
        if !without.luts.is_empty() {
            notes.push(nuzky_engine::color::exported_without_luts(&without.luts));
        }
        if empty_handed {
            notes.push(
                "The person in the 3D scene is drawn without what they hold: the subject model is not installed, or there was too little free memory for it."
                    .into(),
            );
        }
        // Learned on its own thread, so it never holds the export up.
        if !cancel.load(Ordering::Relaxed) {
            learn(moment, transcripts);
        }
        Ok(Exported { note: (!notes.is_empty()).then(|| notes.join(" ")), without, options })
    }
}

/// Works out and keeps what a moment taught, on its own thread. Learning never changes the style
/// itself, so a failure only loses a lesson; the page shows new suggestions through `watch`.
pub fn learn(moment: anyhow::Result<Option<Moment>>, transcripts: TranscriptStore) {
    let learned = move || -> anyhow::Result<()> {
        let Some(moment) = moment? else { return Ok(()) };
        if let Some(evidence) = moment.lesson(&transcripts)? {
            Store::personal().keep_evidence(evidence)?;
        }
        Ok(())
    };
    let spawned = std::thread::Builder::new().name("style-learn".into()).spawn(move || {
        if let Err(error) = learned() {
            log::error!("Learning the style failed: {error:#}");
        }
    });
    if let Err(error) = spawned {
        log::error!("Learning the style could not start: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfirmed_existing_destination_fails_before_export() {
        let dir = std::env::temp_dir().join(format!("nuzky-destination-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("clip.mp4");
        check_destination(&out, false).unwrap();
        std::fs::write(&out, b"earlier export").unwrap();
        assert_eq!(check_destination(&out, false).unwrap_err(), "DESTINATION_EXISTS: clip.mp4 already exists");
        check_destination(&out, true).unwrap();
        #[cfg(unix)]
        {
            let link = dir.join("dangling.mp4");
            std::os::unix::fs::symlink(dir.join("missing.mp4"), &link).unwrap();
            assert!(check_destination(&link, false).unwrap_err().starts_with("DESTINATION_EXISTS"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
