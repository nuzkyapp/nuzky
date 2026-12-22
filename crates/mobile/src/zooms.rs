//! The suggested zooms, through the desktop's (`nuzky_core::zooms`).

use anyhow::Result;
use nuzky_core::zooms;
use nuzky_mcp::zooms::WordZoom;
use nuzky_session::host::Host;
use serde_json::{Value, json};

/// The sentences said with emphasis, proposed for a punch-in, and the key that applying them sends back.
pub fn suggest_zooms(host: &Host) -> Result<Value> {
    Ok(serde_json::to_value(zooms::suggest(host)?)?)
}

/// Zooms in on the chosen sentences as one undo step. Answers whether anything changed and how many clips with
/// keyframes kept their own motion.
pub fn apply_zooms(host: &Host, key: &str, picked: &[WordZoom]) -> Result<Value> {
    let (changed, skipped) = zooms::apply(host, key, picked)?;
    Ok(json!({ "changed": changed, "skipped": skipped }))
}
