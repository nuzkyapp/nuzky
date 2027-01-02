//! What the desktop app (`src-tauri`) and the phone app (`crates/mobile`) do with a project for the person editing
//! it. Each shell only turns its calls into these functions and their answers into its events, so a feature written
//! here works on both. Code that needs a window, the computer's operating system or a program only the computer has
//! stays in the shell.

pub mod account;
pub mod agent_panel;
pub mod attachments;
pub mod beats;
pub mod broll;
pub mod cover;
pub mod crash;
pub mod diagnostics;
pub mod dub;
pub mod export;
pub mod feedback;
pub mod jobs;
pub mod key_check;
pub mod library;
pub mod luts;
pub mod model_question;
pub mod nearby;
// Phones have neither the memory nor the room for the model it speaks with.
pub mod online_speech;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub mod own_voice;
pub mod pauses;
pub mod prepare;
pub mod read_aloud;
pub mod recap;
pub mod reels;
pub mod rest;
pub mod sounds;
pub mod source_preview;
pub mod speech;
pub mod split;
pub mod storage;
pub mod style;
pub mod style_form;
pub mod sync;
pub mod team;
pub mod team_sync;
pub mod teams;
pub mod telemetry;
mod template_picture;
pub mod templates;
pub mod terminal;
pub mod thumbs;
pub mod tiles;
pub mod timeline;
pub mod transcript;
pub mod vision;
pub mod voiceover;
pub mod zooms;
