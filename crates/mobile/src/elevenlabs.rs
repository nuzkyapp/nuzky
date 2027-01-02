//! The user's ElevenLabs account on the phone: its key in the phone's keychain, its voices and dubbing. Text is read with
//! them in `read_aloud.rs`, and the sounds and music made on it are in `sound.rs`, beside OpenRouter's.

use std::path::Path;

use anyhow::Result;
use nuzky_core::{key_check, read_aloud};
use nuzky_mcp::dub;
use nuzky_mcp::elevenlabs;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::Open;
use crate::vision::Opened;
use crate::{account, jobs};

pub const AREA: Area = Area { free, app: |_, _, _| None, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "elevenLabsAccount" => account::job(|| Ok(json!(elevenlabs::labs().account()?))),
        "connectElevenLabs" => args.text("key").and_then(|key| {
            account::job(move || {
                let (account, asked) = elevenlabs::connect_unless_unknown(&key)?;
                Ok(json!({ "account": account, "check": key_check::elevenlabs(asked) }))
            })
        }),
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
