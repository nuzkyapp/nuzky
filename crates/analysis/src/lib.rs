//! Deterministic local editing analysis. Times are half-open microsecond ranges
//! relative to the media/container origin, or to the supplied timeline audio.
mod align;
mod audio;
mod beats;
mod boundaries;
mod captions;
mod card;
mod clarity;
mod emphasis;
mod false_starts;
mod fillers;
mod ggml;
mod moment_words;
mod moments;
mod phrasing;
mod restarts;
mod retakes;
mod scenes;
mod sentence_case;
mod spectrum;
mod speech;
mod still;
pub mod style;
mod thinking;
mod voice_check;
mod wav2vec2;
mod windows;

pub use align::{ALIGN_MODELS, AlignModel, Aligner, Followed, Heard, align_model};
pub use audio::{
    ProgramLoudness, SilenceParams, loudness_cancellable, program_loudness_cancellable, silences_cancellable,
};
pub use beats::{BeatDrop, Beats, Section, beats_cancellable};
pub use boundaries::{align_to_sound, align_words, follow_to_pauses};
pub use captions::{CaptionGrouping, Wrap, group_words};
pub use card::{card_failed, small_card, tell_card_failed, use_card_again};
pub use clarity::{BandLevels, clarity};
pub use emphasis::{
    Energy, Punch, Zoom, emphasis, emphasis_cancellable, emphasis_paced, key_words, prepared_word_energy,
    speech_energy, word_energy,
};
pub use fillers::{HESITATION_US, filler_words, hesitations};
pub use ggml::{check_language, on_abort};
pub use moments::{Moment, Reason, SpeechEnergy, moments};
pub use phrasing::Language;
pub use restarts::{align_transcript, hear_while_recognising};
pub use retakes::{Attempt, Filler, RetakeGroup, Retakes, Review, retakes, token as word_token};
pub use scenes::{SceneCut, SceneParams, picture_difference, scene_cuts, scene_cuts_cancellable, scene_cuts_in};
pub use sentence_case::{capitalised, finishes};
pub use spectrum::{Hum, Spectrum, Tone, spectrum};
pub use speech::{
    AudioSource, Segment, Spoken, Transcript, Word, hold_recognition, keep_vulkan_fp32, transcribe_by_region, use_gpu,
};
pub use still::{STILL_US, still_ranges_cancellable};
pub use voice_check::{VoiceCheck, voice_check};
pub use windows::distance;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Range {
    pub start_us: i64,
    pub end_us: i64,
}

pub fn models_dir() -> std::path::PathBuf {
    nuzky_engine::data_dir().unwrap_or_else(|| std::env::temp_dir().join("nuzky")).join("models")
}

/// Silero voice detector shared by desktop, MCP and the analysis CLI.
pub const VAD_MODEL: &str = "ggml-silero-v5.1.2.bin";
