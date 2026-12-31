//! Dubbing the open project into another language (`nuzky_mcp::dub`) as the editor does it: a job that goes on while
//! editing does, whose end adds the timeline in the other language as one undo step.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use nuzky_mcp::dub::{self, Request};
use nuzky_session::Stamp;

use crate::jobs::{Open, Report, check_cancelled};

const SWITCHED: &str =
    "Another project was opened, so the dub was not added. Dub it again there; it costs nothing more.";

pub struct Added {
    pub step: Stamp,
    pub timeline_id: String,
    pub name: String,
    /// ElevenLabs did not copy every voice, though that was asked for.
    pub voice_replaced: bool,
}

/// Dubs the timeline the job was started on and adds the copy that plays the dub. The timeline as it is by then is
/// copied, so what was changed meanwhile is on the copy too, unless the speech was: then the dub no longer fits.
pub fn add(
    open: &impl Open,
    request: &Request,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<Added> {
    let view = open.state(SWITCHED)?;
    let transcripts = open.read(SWITCHED, &mut |host| Ok(host.transcripts.clone()))?;
    let speech = dub::Speech::of(&view.project, &transcripts, request)?;
    crate::split::split_missing(&view.project, cache, cancel, &mut *report)?;
    let from = speech.language(&transcripts);
    let dubbed = dub::make(&speech, from.as_deref(), request, cache, cancel, &mut |p, phase| report(p, Some(phase)))?;
    let asset = dub::keep(&dubbed, request, &transcripts)?;
    let voice_replaced = request.same_voice && dubbed.replaced;
    let mut tries = 0;
    let added = loop {
        tries += 1;
        let done = (|| {
            check_cancelled(cancel)?;
            let view = open.state(SWITCHED)?;
            anyhow::ensure!(view.open_run.is_none(), "RUN_ACTIVE");
            let stores = (&transcripts, cache);
            let (commands, name) =
                dub::edits(&speech, (&view.project, &view.project), &asset, request, stores, cancel)?;
            check_cancelled(cancel)?;
            let expect = view.unchanged();
            let mut commands = Some(commands);
            open.edit(SWITCHED, &mut |host| {
                let step = host.session.edit(commands.take().unwrap_or_default(), None, expect.clone())?.stamp;
                let timeline_id = dub::timeline_called(&host.session.state()?.project, &name);
                let timeline_id = timeline_id.ok_or_else(|| anyhow::anyhow!("The dub is not on a timeline"))?;
                Ok(Added { step, timeline_id, name: name.clone(), voice_replaced })
            })
        })();
        match done {
            // What was paid for waits until the AI is done with the video.
            Err(error) if format!("{error:#}").contains("RUN_ACTIVE") => {
                tries = 0;
                report(0.0, Some("Waiting for the AI to finish its edit"));
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(error) if tries < 5 && format!("{error:#}").contains("STALE_REVISION") => {}
            done => break done,
        }
    };
    added.inspect_err(|_| drop(std::fs::remove_file(&asset.path)))
}
