//! What a phone does otherwise for the agent in its app: exports go where the app hands them over from, through the one
//! hardware encoder phones have, speech is recognised as the phone's settings say, and sounds are made on the user's
//! OpenRouter key, as no Codex runs there.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use nuzky_engine::Project;
use nuzky_engine::export::{EncoderChoice, ExportOptions, VideoCodec, export_fps, export_size, hardware_hevc};

use crate::sounds::Maker;
use crate::transcript::Timing;

pub struct Phone {
    /// The app's folder for what the agent exports, as the user cannot open the project's.
    pub exports: PathBuf,
    /// Held by an export while it encodes, the user's own exports too.
    pub encoder: Arc<Mutex<()>>,
    pub speech: fn() -> Speech,
    /// Who makes the sounds the agent asks for, or why nobody can.
    pub sounds: fn() -> Result<Vec<Maker>>,
}

/// How the phone's settings recognise speech, when the agent does not say otherwise.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Speech {
    pub model: String,
    pub language: String,
    pub timing: Timing,
    /// The user picked the model; else Nuzky chose it for the language.
    #[serde(default)]
    pub picked: bool,
}

impl Phone {
    /// The file `path` names, in the folder of exports.
    pub(crate) fn export_path(&self, path: &str) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.exports).context("CACHE_UNAVAILABLE: making the folder of exports")?;
        let name = Path::new(path).file_name().context("INVALID_ARGUMENTS: path needs a file name")?;
        // The app hands the file on by its address, where these would end the path or start a code.
        Ok(self.exports.join(name.to_string_lossy().replace(['#', '?', '%', '\\', ':'], " ")))
    }
}

/// `options` as the phone's encoder writes them: HEVC where it opens, unless another format was asked for, H.264 by
/// naming its encoder too. That encoder is then taken without a try, as `Target::encoder` takes a phone's only one.
pub fn in_hardware(project: &Project, options: ExportOptions) -> Result<ExportOptions> {
    let (width, height) = export_size(project, &options)?;
    let h264 = !options.audio_only && !options.hdr && options.codec == VideoCodec::H264;
    let asked = h264 && options.encoder == EncoderChoice::Hardware;
    let hevc = h264 && !asked && hardware_hevc((width, height, export_fps(project, &options)));
    let codec = if hevc { VideoCodec::Hevc } else { options.codec };
    let encoder = if asked { EncoderChoice::Auto } else { options.encoder };
    Ok(ExportOptions { codec, encoder, ..options })
}

/// What the finished file is, when the tool's description, written for a computer, says otherwise.
pub(crate) fn codec(options: &ExportOptions) -> &'static str {
    if options.hdr {
        "HEVC HDR, from the phone's hardware encoder"
    } else if options.codec == VideoCodec::Hevc {
        "HEVC, from the phone's hardware encoder"
    } else {
        "H.264, from the phone's hardware encoder"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_stays_in_the_folder_the_app_shows() {
        let dir = std::env::temp_dir().join(format!("nuzky-phone-{}", nuzky_engine::edit::new_id()));
        let speech = || Speech { model: "small".into(), language: "auto".into(), timing: Timing::Off, picked: false };
        let phone = Phone {
            exports: dir.join("exports"),
            encoder: Arc::default(),
            speech,
            sounds: || Ok(vec![Maker::ChatGpt]),
        };
        for path in ["reel.mp4", "/tmp/reel.mp4", "../../reel.mp4"] {
            assert_eq!(phone.export_path(path).unwrap(), dir.join("exports/reel.mp4"), "{path}");
        }
        assert_eq!(phone.export_path("50% off #1.mp4").unwrap(), dir.join("exports/50  off  1.mp4"));
        assert!(phone.export_path("..").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
