//! The `nuzky` command (crates/cli/src/command.rs): what this program needs before it works as one, and its row in
//! Settings › General.

use nuzky_cli::command::{self, State};
use serde::Serialize;

use crate::{CmdResult, err};

/// Makes this program, built for a window, work in the terminal it was started from.
pub fn enter() {
    // An AppImage's AppRun goes to its own folder first, and the paths the user typed start from theirs. Its shell
    // script leaves that one in PWD; the AppImage's own OWD is missing where it runs without FUSE.
    #[cfg(target_os = "linux")]
    if nuzky_agent::in_appimage()
        && let Some(folder) = std::env::var_os("PWD")
        && let Err(error) = std::env::set_current_dir(&folder)
    {
        eprintln!("Error: Cannot work in {}: {error}", folder.display());
        std::process::exit(1);
    }
    #[cfg(windows)]
    attach_console();
}

/// Windows gives a program made for a window no console, so its words would go nowhere. Pipes and files it was started
/// with stay.
#[cfg(windows)]
fn attach_console() {
    use std::os::windows::io::IntoRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
        SetStdHandle,
    };

    // SAFETY: plain calls on this process's own standard handles, before it starts a thread.
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        for (id, name) in [(STD_INPUT_HANDLE, "CONIN$"), (STD_OUTPUT_HANDLE, "CONOUT$"), (STD_ERROR_HANDLE, "CONOUT$")]
        {
            let handle = GetStdHandle(id);
            if (handle.is_null() || handle == INVALID_HANDLE_VALUE)
                && let Ok(console) = std::fs::OpenOptions::new().read(true).write(true).open(name)
            {
                SetStdHandle(id, console.into_raw_handle());
            }
        }
    }
}

#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandState {
    /// `nuzky` in a new terminal runs this copy.
    Ready,
    Missing,
    /// Added, in a folder terminals do not look in.
    NotOnPath,
    /// `nuzky` runs another copy of Nuzky, or one that is gone.
    AnotherNuzky,
    AnotherProgram,
    /// Flatpak: the user runs `byHand` in a terminal.
    ByHand,
    /// The app runs from its disk image.
    InDiskImage,
}

/// The `nuzky` command of the user's terminal.
#[cfg_attr(test, derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalCommand {
    pub state: CommandState,
    /// The command found, or where it would go, with `~/` for the home folder.
    path: Option<String>,
    /// Whether adding it would make `nuzky` run this copy.
    addable: bool,
    removable: bool,
    /// What the user runs in a terminal, in parts.
    by_hand: Option<Vec<String>>,
}

fn status() -> Option<TerminalCommand> {
    let status = command::status()?;
    let home = std::env::home_dir().unwrap_or_default();
    Some(TerminalCommand {
        state: match status.state {
            State::Ready => CommandState::Ready,
            State::Missing => CommandState::Missing,
            State::NotOnPath => CommandState::NotOnPath,
            State::AnotherNuzky => CommandState::AnotherNuzky,
            State::AnotherProgram => CommandState::AnotherProgram,
            State::ByHand => CommandState::ByHand,
            State::InDiskImage => CommandState::InDiskImage,
        },
        path: status.path.map(|path| crate::connect::tilde(&path.to_string_lossy(), &home)),
        addable: status.addable,
        removable: status.removable,
        by_hand: status.by_hand,
    })
}

/// None in a build from source, which has no command to add.
#[tauri::command]
pub async fn terminal_command() -> CmdResult<Option<TerminalCommand>> {
    tauri::async_runtime::spawn_blocking(status).await.map_err(err)
}

/// Whether going back to a version without the command would leave one that opens its window.
#[tauri::command]
pub async fn terminal_command_outlives() -> CmdResult<bool> {
    tauri::async_runtime::spawn_blocking(command::outlives_this_version).await.map_err(err)
}

#[tauri::command]
pub async fn set_terminal_command(on: bool) -> CmdResult<Option<TerminalCommand>> {
    tauri::async_runtime::spawn_blocking(move || {
        if on { command::add() } else { command::remove() }.map_err(err)?;
        Ok(status())
    })
    .await
    .map_err(err)?
}
