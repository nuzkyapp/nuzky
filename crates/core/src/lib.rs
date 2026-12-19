//! What the desktop app (`src-tauri`) and the phone app (`crates/mobile`) do with a project for the person editing
//! it. Each shell only turns its calls into these functions and their answers into its events, so a feature written
//! here works on both. Code that needs a window, the computer's operating system or a program only the computer has
//! stays in the shell.

pub mod account;
pub mod crash;
pub mod diagnostics;
pub mod feedback;
pub mod sync;
pub mod telemetry;
pub mod transcript;
pub mod zooms;
