//! Editing by words, through the desktop's Transcript panel (`nuzky_core::transcript`) and its suggested zooms
//! (`nuzky_core::zooms`): the same view, cuts at the same step of the slider and the same corrections.

use anyhow::Result;
use nuzky_core::{
    transcript::{self, Target},
    zooms,
};
use nuzky_mcp::zooms::WordZoom;
use nuzky_session::host::Host;
use serde_json::{Value, json};

/// The timeline's speech at step `level` of the slider, 1 (Natural) to 5 (Aggressive).
pub fn view(host: &Host, level: u8) -> Result<Value> {
    Ok(serde_json::to_value(transcript::view(host, level, None)?)?)
}

/// Cuts the inclusive word ranges `delete`, the pauses numbered `only` (or all), or with `retakes` what "Remove
/// retakes and pauses" cuts, at step `level`, as one undo step. Answers where the cut starts and how much it removed.
pub fn cut(host: &Host, key: &str, level: u8, target: Target) -> Result<Value> {
    let tightness = nuzky_mcp::transcript::cut_level(level)?;
    let (_, start_us, removed_us) = transcript::cut(host, key, target, tightness, None)?;
    Ok(json!({ "startUs": start_us, "removedUs": removed_us }))
}

/// Corrects how word `i` reads, in the transcript and in the captions that show it, as one undo step; `expected` is
/// the word as the panel showed it. Answers how many caption clips changed.
pub fn correct(host: &Host, key: &str, i: usize, text: String, expected: String) -> Result<Value> {
    Ok(json!({ "captions": transcript::correct(host, key, &[(i, text, Some(expected))])? }))
}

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
