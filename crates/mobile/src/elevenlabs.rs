//! The user's ElevenLabs account on the phone: its key in the phone's keychain, text read aloud with its voices and
//! dubbing. The sounds and music made on it are in `sound.rs`, beside OpenRouter's.

use std::path::Path;
use std::sync::atomic::Ordering;

use anyhow::Result;
use nuzky_core::read_aloud::{self, Request};
use nuzky_mcp::dub;
use nuzky_mcp::elevenlabs;
use nuzky_mcp::read_aloud::Place;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::Open;
use crate::vision::Opened;
use crate::{account, jobs};

pub const AREA: Area = Area { free, app: |_, _, _| None, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "elevenLabsAccount" => account::job(|| Ok(json!(elevenlabs::labs().account()?))),
        "connectElevenLabs" => {
            args.text("key").and_then(|key| account::job(move || Ok(json!(elevenlabs::connect(&key)?))))
        }
        "disconnectElevenLabs" => elevenlabs::disconnect().map(|()| Value::Null),
        "elevenLabsVoices" => account::job(|| {
            let listed = elevenlabs::refresh_voices();
            let voices = read_aloud::online_voices();
            // Offline, the voices listed before stay; without any, the reason is all there is to show.
            if voices.is_empty() {
                listed?;
            }
            Ok(json!(voices))
        }),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let work = match method {
        "dubPlan" => dub_plan,
        "dub" => start_dub,
        "readAloud" => speak,
        "hearSpeech" => hear,
        _ => return None,
    };
    Some(open.check_epoch(args.epoch()).and_then(|()| work(args, open, cache)))
}

fn dub_plan(_: &Args, open: &Open, _: &Path) -> Result<Value> {
    Ok(json!(dub::plan(&open.project()?, &open.host.transcripts)?))
}

/// Dubs the open timeline as a job that ends with the name and the id of the timeline it added.
fn start_dub(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let request = dub::Request { to: args.text("to")?, same_voice: args.flag("sameVoice"), also: args.read("also")? };
    let (open, cache) = (Opened::of(open.host.clone()), cache.to_path_buf());
    jobs::spawn("dub", move |cancel, report| {
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let added = nuzky_core::dub::add(&open, &request, &cache, cancel, report)?;
        Ok(json!({ "timelineId": added.timeline_id, "name": added.name, "voiceReplaced": added.voice_replaced }))
    })
}

fn request(args: &Args) -> Result<Request> {
    let request = Request { text: args.text("text")?, voice: args.text("voice")?, captions: args.flag("captions") };
    if let Some(no) = nuzky_mcp::read_aloud::no_voice_for(&request.text, &nuzky_mcp::read_aloud::voice(&request.voice)?)
    {
        anyhow::bail!("LANGUAGE_NOT_SPOKEN: {} Pick its language above.", no.why);
    }
    Ok(request)
}

/// Reads the text with a voice of the account and puts it at `startUs`, as a job.
fn speak(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (request, place) = (request(args)?, Place::At(args.int("startUs")?));
    let (open, cache) = (Opened::of(open.host.clone()), cache.to_path_buf());
    jobs::spawn("speech", move |cancel, report| {
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let added = read_aloud::add(&open, &request, &place, &cache, cancel, report)?;
        Ok(json!({ "clipId": added.clip_id, "startUs": added.start_us }))
    })
}

/// Reads the text to listen to, as a job that ends with the file; adding it after that costs nothing more.
fn hear(args: &Args, _: &Open, cache: &Path) -> Result<Value> {
    let (request, cache) = (request(args)?, cache.to_path_buf());
    jobs::spawn("speech", move |cancel, report| {
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let path = read_aloud::listen(&request, &cache, cancel, report)?;
        anyhow::ensure!(!cancel.load(Ordering::Relaxed), "CANCELLED");
        Ok(json!(path))
    })
}
