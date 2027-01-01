//! Text read aloud on the phone (`nuzky_core::read_aloud`): the voices there are, hearing, downloading and removing one,
//! and the speech put on the timeline or in the place of the speech it was before. A voice of the user's ElevenLabs
//! account reads there; the others read on the phone itself.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow, ensure};
use nuzky_core::read_aloud::{self as core, Request};
use nuzky_engine::edit::new_id;
use nuzky_mcp::read_aloud::{self, Place};
use nuzky_vision::speak::ELEVENLABS_VOICE;
use serde_json::{Value, json};

use crate::account::job;
use crate::args::{Area, Args};
use crate::jobs;
use crate::open::Open;
use crate::vision::Opened;
use crate::{App, media};

pub const AREA: Area = Area { free, app, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    let voice = || read_aloud::voice(&args.text("voice")?);
    Some(match method {
        "voices" => job(voices),
        "agreeToVoiceTerms" => voice().and_then(|voice| read_aloud::agree(&voice)).map(|()| Value::Null),
        "downloadVoice" => voice().and_then(|voice| {
            let key = core::download_job(&voice);
            let id = format!("{key}:{}", new_id());
            let work = move |cancel: &_, report: jobs::Report| {
                read_aloud::download(&voice, cancel, |part, phase| report(part, phase))?;
                voices()
            };
            jobs::spawn_as(key, id, "voice-model", work, || {})
        }),
        _ => return None,
    })
}

/// The voices that read on this phone; those of the ElevenLabs account are asked for apart.
fn voices() -> Result<Value> {
    let all = core::voices().map_err(|why| anyhow!(why))?;
    Ok(json!(all.into_iter().filter(|voice| !voice.elevenlabs).collect::<Vec<_>>()))
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    let id = || args.text("voice");
    Some(match method {
        "voiceSample" => id().and_then(|id| media::preview(media::Source::Voice(id), app.cache.clone())),
        "removeVoice" => id().and_then(|id| {
            let others = app.open.as_ref().map(|open| open.host.jobs.running()).unwrap_or_default();
            core::remove(&jobs::JOBS, others, &id, &app.cache)?;
            voices()
        }),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let work = match method {
        "readAloud" => speak,
        "hearSpeech" => hear,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| work(args, open, cache)))
}

fn request(args: &Args) -> Result<Request> {
    let request = Request { text: args.text("text")?, voice: args.text("voice")?, captions: args.flag("captions") };
    if let Some(no) = read_aloud::no_voice_for(&request.text, &read_aloud::voice(&request.voice)?) {
        anyhow::bail!("LANGUAGE_NOT_SPOKEN: {} Pick its language above.", no.why);
    }
    Ok(request)
}

/// Runs `work` as a job, one at a time for a voice of this phone, which takes the processor and up to 1.2 GB of memory.
fn read_one(
    voice: &str,
    work: impl FnOnce(&AtomicBool, jobs::Report) -> Result<Value> + Send + 'static,
) -> Result<Value> {
    if voice.starts_with(ELEVENLABS_VOICE) {
        return jobs::spawn("speech", work);
    }
    jobs::spawn_as("speech".into(), format!("reading:{}", new_id()), "reading", work, || {})
}

/// Reads the text and puts it at `startUs`, or in the place of the speech of the clip `instead`, as a job.
fn speak(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let request = request(args)?;
    let place = match args.maybe_text("instead") {
        Some(clip) => Place::Instead(clip.to_owned()),
        None => Place::At(args.int("startUs")?),
    };
    let (open, cache) = (Opened::of(open.host.clone()), cache.to_path_buf());
    read_one(&request.voice.clone(), move |cancel, report| {
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let added = core::add(&open, &request, &place, &cache, cancel, report)?;
        Ok(json!({ "clipId": added.clip_id, "startUs": added.start_us }))
    })
}

/// Reads the text to listen to, as a job that ends with the file; adding it after that takes this very sound.
fn hear(args: &Args, _: &Open, cache: &Path) -> Result<Value> {
    let (request, cache) = (request(args)?, cache.to_path_buf());
    read_one(&request.voice.clone(), move |cancel, report| {
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let path = core::listen(&request, &cache, cancel, report)?;
        ensure!(!cancel.load(Ordering::Relaxed), "CANCELLED");
        Ok(json!(path))
    })
}
