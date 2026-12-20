//! What the desktop app (`src-tauri`) and the phone app (`crates/mobile`) do with a project for the person editing
//! it. Each shell only turns its calls into these functions and their answers into its events, so a feature written
//! here works on both. Code that needs a window, the computer's operating system or a program only the computer has
//! stays in the shell.

pub mod export;
pub mod jobs;
pub mod prepare;
pub mod speech;
pub mod style;
pub mod transcript;
pub mod vision;
pub mod zooms;
