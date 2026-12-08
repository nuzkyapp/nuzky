//! Reels from a long video: the moments the user picked become their own projects beside it, as the desktop's
//! Make reels makes them (`src-tauri/src/reels.rs`).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result, ensure};
use nuzky_mcp::reels::{self, Finish, Framing};
use nuzky_mcp::transcript;
use nuzky_session::Expect;
use nuzky_session::host::Host;
use serde_json::{Value, json};

use crate::jobs;

const SWITCHED: &str = "Another project was opened, so the reels were not made.";

/// Writes a project for each moment in `ids`, then marks them made in the long video as one undo step; when that is
/// refused, the reels written go again.
pub fn make(host: &Arc<Host>, ids: Vec<String>, finish: Finish) -> Result<Value> {
    let view = host.session.state()?;
    ensure!(view.open_run.is_none(), "RUN_ACTIVE: The AI is editing this video. Try again when it's done.");
    let source = Arc::downgrade(host);
    jobs::spawn("reels", move |cancel, report| {
        let host = source.upgrade().context(SWITCHED)?;
        let derived = transcript::derive(&view.project, &host.transcripts)?;
        let count = ids.len();
        let (made, edits) = reels::make(
            &host.session.path(),
            &view.project,
            &derived,
            &ids,
            Framing::Crop,
            finish,
            (&host.transcripts, host.cache_dir.as_path()),
            &mut |i| {
                jobs::check(cancel)?;
                report(i as f32 / count as f32, &format!("Making reel {} of {count}", i + 1));
                Ok(())
            },
            &|| cancel.load(Ordering::Relaxed),
        )?;
        let applied = jobs::check(cancel).and_then(|_| {
            ensure!(crate::is_open(&host), SWITCHED);
            let expect = Expect { revision: Some(view.stamp.revision), speech_layout_key: None };
            host.session.edit(edits, None, expect).map(|_| ())
        });
        if let Err(error) = applied {
            reels::forget(&made, &host.session.state()?.project);
            return Err(error);
        }
        Ok(json!({ "reels": made }))
    })
}
