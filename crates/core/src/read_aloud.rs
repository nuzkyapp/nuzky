//! A commentary read aloud from the text in the voiceover panel (`nuzky_mcp::read_aloud`): the voices to choose from,
//! listening to one, downloading one and removing it, and putting the speech on the timeline as one undo step. An
//! English voice is downloaded as it first reads; an optional one only when the person says so.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use nuzky_engine::edit::EditCmd;
use nuzky_mcp::elevenlabs;
use nuzky_mcp::read_aloud::{self, Made, Place, Reading};
use nuzky_session::Stamp;
use nuzky_vision::models::Model;
use nuzky_vision::speak::{Engine, Voice};
use serde::Serialize;

use crate::jobs::{Jobs, Open, Report, check_cancelled, kind};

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
    /// The code of the language it speaks, which the id of an ElevenLabs voice ends with.
    pub language: String,
    /// Every language it speaks, by code and English name: one but for a voice of ElevenLabs, which is listed once.
    pub languages: Vec<(String, String)>,
    /// The language and accent as people read them.
    pub speaks: String,
    /// "Woman" or "Man".
    pub sounds: String,
    /// It sounds like a person, from a model only some computers run.
    pub natural: bool,
    /// The memory it takes while it reads.
    pub memory_mb: u32,
    /// Why it cannot speak on this computer.
    pub not_here: Option<String>,
    /// It is downloaded only once the person said yes, not as it first reads.
    pub optional: bool,
    /// What to expect of a voice that is not as good as the others.
    pub caution: Option<String>,
    /// What the person agrees to before it is downloaded.
    pub terms: Option<VoiceTerms>,
    pub size_mb: u32,
    /// What is left to download; 0 once it is here.
    pub download_mb: u32,
    /// A download of it stopped partway, so it goes on without another question.
    pub started: bool,
    /// The voices with the same one share a model and are removed together, but for a person's own.
    pub model: String,
    /// The person made it from a recording of themselves.
    pub own: bool,
    /// It speaks on the user's ElevenLabs account, which gets the text and charges for it.
    pub elevenlabs: bool,
    /// The user cloned or designed it at ElevenLabs.
    pub mine: bool,
    /// The code of the language an ElevenLabs voice speaks best, when that is known.
    pub native: Option<String>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VoiceTerms {
    pub name: String,
    /// The whole licence.
    pub url: String,
    /// What the person has to do.
    pub duty: String,
    /// What the voice must not be used for.
    pub forbidden: Vec<String>,
    pub agreed: bool,
}

impl From<&Voice> for VoiceInfo {
    fn from(voice: &Voice) -> Self {
        let mb = |bytes: u64| bytes.div_ceil(1_000_000) as u32;
        let models: Vec<Model> = read_aloud::files(voice);
        let name = voice.speaks.split(" (").next().unwrap_or(&voice.speaks);
        Self {
            id: voice.id.to_string(),
            name: voice.name.to_string(),
            language: voice.language.to_string(),
            languages: vec![(voice.language.to_string(), name.into())],
            speaks: voice.speaks.to_string(),
            sounds: voice.sounds.into(),
            natural: voice.natural(),
            memory_mb: voice.memory_mb(),
            not_here: read_aloud::unavailable(voice),
            optional: voice.optional,
            caution: voice.caution.map(Into::into),
            terms: voice.terms.map(|terms| VoiceTerms {
                name: terms.name.into(),
                url: terms.url.into(),
                duty: terms.duty.into(),
                forbidden: terms.forbidden.iter().map(|&use_| use_.into()).collect(),
                agreed: read_aloud::agreed(voice),
            }),
            size_mb: mb(models.iter().map(|model| model.size).sum()),
            download_mb: mb(read_aloud::left(voice)),
            started: read_aloud::started(voice),
            model: models.first().map_or(&*voice.id, |model| model.file).into(),
            own: voice.is_own(),
            elevenlabs: matches!(voice.engine, Engine::ElevenLabs { .. }),
            mine: matches!(voice.engine, Engine::ElevenLabs { mine: true, .. }),
            native: match &voice.engine {
                Engine::ElevenLabs { native, .. } => native.clone(),
                _ => None,
            },
        }
    }
}

/// The voices there are, or why none can speak on this computer.
pub fn voices() -> Result<Vec<VoiceInfo>, String> {
    nuzky_vision::runtime::require().map_err(|error| {
        log::error!("No voice can speak: {error:#}");
        "VOICES_UNAVAILABLE: Text can't be read aloud on this computer, as the part of Nuzky that runs voices did not start. Recording works."
            .to_owned()
    })?;
    Ok(listed(&read_aloud::voices()))
}

fn listed(voices: &[Voice]) -> Vec<VoiceInfo> {
    let languages = elevenlabs::languages();
    let info = |voice| {
        let info = VoiceInfo::from(voice);
        if info.elevenlabs { VoiceInfo { languages: languages.clone(), ..info } } else { info }
    };
    voices.iter().map(info).collect()
}

/// The voices of the user's ElevenLabs account, which speak without anything on this device.
pub fn online_voices() -> Vec<VoiceInfo> {
    listed(&elevenlabs::voices())
}

/// The id of the job that downloads a voice, also when an agent asked for it, so it never downloads twice.
pub fn download_job(voice: &Voice) -> String {
    format!("voice-model:{}", voice.id)
}

/// Removes the voice and those that share its model, to free their space. Refused while a text is read aloud, by a job of
/// `jobs` or one of `others` (the agents' jobs), or while a voice downloads.
pub fn remove(jobs: &Jobs, others: Vec<&str>, id: &str, cache: &Path) -> anyhow::Result<()> {
    let voice = read_aloud::voice(id)?;
    while_idle(jobs, others, || read_aloud::remove(&voice, cache))
}

/// Removes the model of people's own voices, refused as in `remove`.
pub fn remove_own_model(jobs: &Jobs, others: Vec<&str>) -> anyhow::Result<()> {
    while_idle(jobs, others, read_aloud::remove_own_model)
}

fn while_idle(jobs: &Jobs, others: Vec<&str>, remove: impl FnOnce() -> anyhow::Result<()>) -> anyhow::Result<()> {
    // Held while the files go, so nothing starts to read with them in between.
    let running = jobs.lock().unwrap();
    for busy in running.keys().map(|id| kind(id)).chain(others) {
        anyhow::ensure!(busy != "voice-model", "MODEL_IN_USE: Wait for the voice to download, then remove it.");
        anyhow::ensure!(busy != "own-voice", "MODEL_IN_USE: Wait until your voice is made, then try again.");
        anyhow::ensure!(busy != "speech", "MODEL_IN_USE: Wait until the text is read aloud, then remove the voice.");
    }
    remove()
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

fn read(request: &Request, cache: &Path, cancel: &AtomicBool, report: Report) -> anyhow::Result<(Voice, Made)> {
    let voice = read_aloud::voice(&request.voice)?;
    read_aloud::check_text(&request.text, &voice)?;
    if !matches!(voice.engine, Engine::ElevenLabs { .. }) {
        nuzky_vision::runtime::require()?;
    }
    read_aloud::require_here(&voice)?;
    let downloads = read_aloud::left(&voice) > 0;
    anyhow::ensure!(
        !downloads || !voice.optional,
        "VOICE_NOT_DOWNLOADED: The voice {} is not on this computer. Download it first.",
        voice.name
    );
    if downloads {
        read_aloud::download(&voice, cancel, |value, phase| report(value * DOWNLOAD, Some(phase)))?;
    }
    let from = if downloads { DOWNLOAD } else { 0.0 };
    report(from, Some("Reading aloud"));
    let made = read_aloud::make(&request.text, &voice, cache, cancel, &mut |now| match now {
        Reading::Waiting if voice.apart() => report(from, Some("Waiting for another natural voice to finish")),
        Reading::Waiting => report(from, Some("Waiting for another voice to finish")),
        Reading::At(part) => report(from + part * (1.0 - from), Some("Reading aloud")),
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
    let project = open.state(SWITCHED)?.project;
    read_aloud::check_captions(&project, place, request.captions, &read_aloud::voice(&request.voice)?)?;
    let (voice, made) = read(request, cache, cancel, report)?;
    let transcripts = open.read(SWITCHED, &mut |host| Ok(host.transcripts.clone()))?;
    let asset = read_aloud::keep(&made, &request.text, &voice, &transcripts)?;
    let mut tries = 0;
    let added = loop {
        tries += 1;
        let done = (|| {
            let view = open.state(SWITCHED)?;
            let stores = (&transcripts, cache);
            let project = &view.project;
            let mut commands = read_aloud::plan(project, project, &asset, place, request.captions, stores, cancel)?;
            if matches!(place, Place::At(_)) && project.script.trim() == request.text.trim() {
                commands.push(EditCmd::SetScript { text: String::new() });
            }
            check_cancelled(cancel)?;
            let expect = view.unchanged();
            let mut commands = Some(commands);
            open.edit(SWITCHED, &mut |host| {
                let edited = host.session.edit(commands.take().unwrap_or_default(), None, expect.clone())?;
                let project = host.session.state_on(open.timeline())?.project;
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
