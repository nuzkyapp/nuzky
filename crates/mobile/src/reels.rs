//! Reels from a long video: the moments the user picked become their own projects beside it, as the desktop's
//! Make reels makes them (`nuzky_core::reels`).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::{Context, Result, ensure};
use nuzky_mcp::reels::{Finish, Framing};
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
        let count = ids.len();
        let made = nuzky_core::reels::make(
            &host,
            &view,
            &ids,
            (Framing::Crop, finish),
            &mut |i| {
                jobs::check(cancel)?;
                report(i as f32 / count as f32, &format!("Making reel {} of {count}", i + 1));
                Ok(())
            },
            &|| cancel.load(Ordering::Relaxed),
            |edits, expect| {
                jobs::check(cancel)?;
                ensure!(crate::is_open(&host), SWITCHED);
                host.session.edit(edits, None, expect).map(|_| ())
            },
        )?;
        Ok(json!({ "reels": made }))
    })
}
