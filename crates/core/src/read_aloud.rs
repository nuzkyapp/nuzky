//! A commentary read aloud from the text in the voiceover panel (`nuzky_mcp::read_aloud`): the voices to choose from,
//! listening to one, and putting the speech on the timeline as one undo step, the voice's model downloaded first.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use nuzky_analysis::models_dir;
use nuzky_engine::edit::EditCmd;
use nuzky_mcp::read_aloud::{self, Made, Place};
use nuzky_mcp::transcript::download_failed;
use nuzky_mcp::vision_models::download_models;
use nuzky_session::{Expect, Stamp};
use nuzky_vision::models;
use nuzky_vision::speak::{VOICES, Voice};
use serde::Serialize;

use crate::jobs::{Open, Report, check_cancelled};

const SWITCHED: &str = "Another project was opened, so the speech was not added.";
/// Of a job that downloads a voice first, the part the download takes.
const DOWNLOAD: f32 = 0.7;

/// A voice as the panel lists it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
    /// ISO code of the language it speaks.
    pub language: String,
    /// The language and accent as people read them.
    pub speaks: String,
    /// What it says to be heard before there is a text.
    pub sample: String,
    /// What its first use downloads; 0 once it is here.
    pub download_mb: u32,
}

/// The voices there are, or why none can speak on this computer.
pub fn voices() -> Result<Vec<VoiceInfo>, String> {
    nuzky_vision::runtime::require().map_err(|error| {
        log::error!("No voice can speak: {error:#}");
        "VOICES_UNAVAILABLE: Text can't be read aloud on this computer, as the part of Nuzky that runs voices did not start. Recording works."
            .to_owned()
    })?;
    let dir = models_dir();
    let info = |voice: &Voice| VoiceInfo {
        id: voice.id.into(),
        name: voice.name.into(),
        language: voice.language.into(),
        speaks: voice.speaks.into(),
        sample: voice.sample.into(),
        download_mb: models::missing(&voice.models(), &dir).iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000)
            as u32,
    };
    Ok(VOICES.iter().map(info).collect())
}

/// What the panel asks for.
pub struct Request {
    pub text: String,
    pub voice: String,
    pub captions: bool,
}

/// Reads the text aloud, downloading the voice first when it is not here, and answers the sound without adding it.
pub fn listen(request: &Request, cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<PathBuf> {
    Ok(read(request, cache, cancel, report)?.1.path)
}

fn read(
    request: &Request,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<(&'static Voice, Made)> {
    let voice = read_aloud::voice(&request.voice)?;
    read_aloud::check_text(&request.text)?;
    nuzky_vision::runtime::require()?;
    let needed = voice.models();
    let downloads = !models::missing(&needed, &models_dir()).is_empty();
    if downloads {
        let phase = format!("Downloading the voice {}", voice.name);
        download_models(&needed, false, &phase, cancel, |value, phase| report(value * DOWNLOAD, Some(phase)))
            .map_err(|error| download_failed(error, "the voice"))?;
    }
    let from = if downloads { DOWNLOAD } else { 0.0 };
    report(from, Some("Reading aloud"));
    let made = read_aloud::make(&request.text, voice, cache, cancel, &mut |part| {
        report(from + part * (1.0 - from), Some("Reading aloud"));
    })?;
    check_cancelled(cancel)?;
    Ok((voice, made))
}

/// Where the speech went.
pub struct Added {
    pub step: Stamp,
    pub clip_id: String,
    pub start_us: i64,
}

/// Reads the text aloud and puts it at `place` in the project `open` reaches, as one undo step. Editing goes on
/// meanwhile. New speech read from the project's script takes the text out of it, as the clip holds it from then on.
pub fn add(
    open: &impl Open,
    request: &Request,
    place: &Place,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Added> {
    let (voice, made) = read(request, cache, cancel, report)?;
    let transcripts = open.read(SWITCHED, &mut |host| Ok(host.transcripts.clone()))?;
    let asset = read_aloud::keep(&made, &request.text, voice, &transcripts)?;
    let mut tries = 0;
    let added = loop {
        tries += 1;
        let done = (|| {
            let view = open.read(SWITCHED, &mut |host| host.session.state())?;
            let stores = (&transcripts, cache);
            let project = &view.project;
            let mut commands = read_aloud::plan(project, project, &asset, place, request.captions, stores, cancel)?;
            if matches!(place, Place::At(_)) && project.script.trim() == request.text.trim() {
                commands.push(EditCmd::SetScript { text: String::new() });
            }
            check_cancelled(cancel)?;
            let expect = Expect { revision: Some(view.stamp.revision), speech_layout_key: None };
            let mut commands = Some(commands);
            open.edit(SWITCHED, &mut |host| {
                let edited = host.session.edit(commands.take().unwrap_or_default(), None, expect.clone())?;
                let project = host.session.state()?.project;
                let clip = read_aloud::clip_of(&project, &asset);
                let clip = clip.ok_or_else(|| anyhow::anyhow!("The speech is not on the timeline"))?;
                Ok(Added { step: edited.stamp, clip_id: clip.id.clone(), start_us: clip.start_us })
            })
        })();
        match done {
            Err(error) if tries < 5 && format!("{error:#}").contains("STALE_REVISION") => {}
            done => break done,
        }
    };
    added.inspect_err(|_| drop(std::fs::remove_file(&asset.path)))
}
