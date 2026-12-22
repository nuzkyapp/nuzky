//! Windows shutting down, restarting or signing out while Nuzky works: Windows then says why Nuzky still runs and lets
//! the person decide, where it would otherwise end an export without a word.

use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SHUTTINGDOWN, WM_QUERYENDSESSION};

use crate::AppState;

const SUBCLASS: usize = 1;

/// Whether Windows is ending the session Nuzky runs in.
pub fn ending() -> bool {
    // SAFETY: only reads a system setting.
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
}

pub fn watch(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    let app = Box::into_raw(Box::new(app.clone()));
    // SAFETY: the window belongs to this thread, and the handle passed along is never freed.
    let watched = window
        .hwnd()
        .is_ok_and(|hwnd| unsafe { SetWindowSubclass(hwnd.0 as HWND, Some(on_message), SUBCLASS, app as usize) } != 0);
    if !watched {
        log::warn!("Not watching for the end of the Windows session");
    }
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    app: usize,
) -> LRESULT {
    if message == WM_QUERYENDSESSION {
        // SAFETY: `watch` leaked this handle for the life of the process.
        let app = unsafe { &*(app as *const AppHandle) };
        if let Some(why) = app.state::<AppState>().running_work() {
            let why: Vec<u16> = why.encode_utf16().chain([0]).collect();
            // SAFETY: the text ends with a zero and Windows copies it.
            unsafe { ShutdownBlockReasonCreate(window, why.as_ptr()) };
            return 0;
        }
        // SAFETY: does nothing without a reason set.
        unsafe { ShutdownBlockReasonDestroy(window) };
    }
    // SAFETY: passes on what Windows sent.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
