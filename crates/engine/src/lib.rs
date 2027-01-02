//! Nuzky engine: project model, editing, decoding, compositing, mixing and export.
//! The desktop app and the `nuzky` CLI are thin layers over this crate.

pub mod audio;
pub mod capture;
mod card;
pub mod chapters;
pub mod check;
mod coded;
pub mod color;
pub mod credits;
pub mod dereverb;
pub mod edit;
pub mod effects;
mod encoder;
pub mod enhance;
pub mod export;
pub mod eyes;
pub mod format;
pub mod gpu;
pub mod graphics;
mod hevc;
pub mod hold;
pub mod join;
pub mod key;
pub mod layout;
pub mod level;
pub mod loudness;
pub mod matte;
pub mod media;
pub mod model;
pub mod object;
mod planes;
pub mod plays;
pub mod plugin_effects;
pub mod pointer;
pub mod proxy;
pub mod recap;
pub mod recording;
pub mod render;
pub mod replace;
pub mod retime;
mod sound_effects;
pub mod speech;
pub mod speech_file;
pub mod stabilize;
pub mod stems;
mod stretch;
pub mod subtitles;
pub mod text;
pub mod thumbnail;
pub mod timelines;
mod vaapi;
pub mod voice;
pub mod worker;
pub mod writing;

pub use model::Project;
pub use render::{DecodeStalled, FramePending, Pending, Renderer, Wait, Whole};
pub use stretch::Tempo;

/// Nuzky's own data folder: projects, models, transcripts, styles and sounds. `NUZKY_DATA_DIR` moves it,
/// also on Windows, where no environment variable moves the system's application data.
pub fn data_dir() -> Option<std::path::PathBuf> {
    match std::env::var_os("NUZKY_DATA_DIR") {
        Some(dir) if !dir.is_empty() => Some(dir.into()),
        _ => dirs::data_dir().map(|dir| dir.join("nuzky")),
    }
}
