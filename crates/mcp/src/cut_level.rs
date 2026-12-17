//! How tight the Transcript panel cuts: the step of its slider from Natural to Aggressive. The step the creator
//! chooses stays in Nuzky's data folder for every project; until they choose, the step closest to the pauses and
//! margins in the Settings of their style (EDIT.md) applies, else the middle one.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use nuzky_analysis::style::doc::Doc;
use serde::{Deserialize, Serialize};

use crate::transcript::{CUT_LEVELS, DEFAULT_CUT_LEVEL, Tightness, cut_level};

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    level: Option<u8>,
}

/// Where the step in use comes from.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CutLevelSource {
    /// The creator moved the slider, or an agent set it for them.
    Chosen,
    /// Closest to the pauses and margins of the creator's style.
    Style,
    Default,
}

/// The step in use, 1 (Natural) to 5 (Aggressive), and what it cuts.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutLevel {
    pub level: u8,
    pub source: CutLevelSource,
    pub tightness: Tightness,
}

pub fn path() -> Result<PathBuf> {
    Ok(nuzky_engine::data_dir()
        .context("CUT_LEVEL_UNWRITABLE: this computer has no folder for Nuzky's data")?
        .join("cut-level.json"))
}

pub fn current() -> Result<CutLevel> {
    let style = std::fs::read_to_string(nuzky_analysis::style::style_path()).ok();
    current_at(&path()?, style.as_deref())
}

/// Keeps `level` as the creator's choice for every project.
pub fn set(level: u8) -> Result<CutLevel> {
    let style = std::fs::read_to_string(nuzky_analysis::style::style_path()).ok();
    set_at(&path()?, level, style.as_deref())
}

fn current_at(path: &Path, style: Option<&str>) -> Result<CutLevel> {
    let saved: Saved = nuzky_session::read_settings(path, "How tight transcript cuts are").unwrap_or_default();
    let (level, source) = match saved.level.filter(|&l| cut_level(l).is_ok()) {
        Some(level) => (level, CutLevelSource::Chosen),
        None => match style.and_then(from_style) {
            Some(level) => (level, CutLevelSource::Style),
            None => (DEFAULT_CUT_LEVEL, CutLevelSource::Default),
        },
    };
    Ok(CutLevel { level, source, tightness: cut_level(level)? })
}

fn set_at(path: &Path, level: u8, style: Option<&str>) -> Result<CutLevel> {
    cut_level(level)?;
    std::fs::create_dir_all(path.parent().context("CUT_LEVEL_UNWRITABLE: no folder for Nuzky's settings")?)
        .context("CUT_LEVEL_UNWRITABLE: how tight cuts are could not be saved")?;
    nuzky_session::write_json_atomic(path, &Saved { level: Some(level) })
        .context("CUT_LEVEL_UNWRITABLE: how tight cuts are could not be saved")?;
    current_at(path, style)
}

/// The step closest to the style's pause length and margins, counting each by how far apart the slider's ends set it;
/// None when the style sets none of them.
fn from_style(text: &str) -> Option<u8> {
    let rows = Doc::parse(text).settings();
    let row = |name: &str, max: i64| {
        rows.iter()
            .find(|(row, _)| row == name)
            .and_then(|(_, value)| value.trim().parse::<i64>().ok())
            .filter(|value| (0..=max).contains(value))
    };
    let pause = row("edit_transcript shorten_pauses_us", 10_000_000);
    let before = row("edit_transcript keep_before_word_us", 1_000_000);
    let after = row("edit_transcript keep_after_word_us", 1_000_000);
    if pause.is_none() && before.is_none() && after.is_none() {
        return None;
    }
    let [natural, .., aggressive] = CUT_LEVELS;
    let off = |wanted: Option<i64>, at: i64, from: i64, to: i64| {
        wanted.map_or(0.0, |value| (value - at).abs() as f64 / (from - to) as f64)
    };
    let distance = |step: &Tightness| {
        off(pause, step.pause_us, natural.pause_us, aggressive.pause_us)
            + off(before, step.before_word_us, natural.before_word_us, aggressive.before_word_us)
            + off(after, step.after_word_us, natural.after_word_us, aggressive.after_word_us)
    };
    (1..=CUT_LEVELS.len() as u8).min_by(|&a, &b| {
        distance(&CUT_LEVELS[usize::from(a - 1)]).total_cmp(&distance(&CUT_LEVELS[usize::from(b - 1)]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (PathBuf, impl Drop) {
        struct Gone(PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let dir = std::env::temp_dir().join(format!("nuzky-cut-level-{}", nuzky_engine::edit::new_id()));
        (dir.join("cut-level.json"), Gone(dir))
    }

    fn style(rows: &str) -> String {
        format!("# Editing style\n\n## Settings\n\n| Setting | Value |\n|---|---|\n{rows}\n## Pauses\n\nShorten.\n")
    }

    /// Until the creator moves the slider it follows their style's pauses and margins, else the middle; once they
    /// choose, their step stays whatever the style says.
    #[test]
    fn the_slider_starts_from_the_style_and_keeps_the_creators_choice() {
        let (path, _gone) = store();
        let at = |style: Option<&str>| {
            let level = current_at(&path, style).unwrap();
            (level.level, level.source)
        };
        assert_eq!(at(None), (DEFAULT_CUT_LEVEL, CutLevelSource::Default));
        assert_eq!(at(Some("# Editing style\n\n## Your rules\n\nCut fast.\n")), (3, CutLevelSource::Default));
        let tight = style("| edit_transcript shorten_pauses_us | 120000 |\n");
        assert_eq!(at(Some(&tight)), (5, CutLevelSource::Style));
        assert_eq!(at(Some(&style("| edit_transcript shorten_pauses_us | 300000 |\n"))), (4, CutLevelSource::Style));
        let breathing =
            "| edit_transcript keep_before_word_us | 150000 |\n| edit_transcript keep_after_word_us | 260000 |\n";
        assert_eq!(at(Some(&style(breathing))), (1, CutLevelSource::Style));
        assert_eq!(at(Some(&style("| edit_transcript shorten_pauses_us | soon |\n"))), (3, CutLevelSource::Default));

        let chosen = set_at(&path, 2, Some(&tight)).unwrap();
        assert_eq!((chosen.level, chosen.source, chosen.tightness), (2, CutLevelSource::Chosen, CUT_LEVELS[1]));
        assert_eq!(at(Some(&tight)), (2, CutLevelSource::Chosen));
        assert!(set_at(&path, 6, None).unwrap_err().to_string().starts_with("INVALID_CUT_LEVEL"));
        assert!(set_at(&path, 0, None).is_err());
        assert_eq!(at(None), (2, CutLevelSource::Chosen));
    }
}
