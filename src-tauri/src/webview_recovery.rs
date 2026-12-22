//! The window after a WebView2 process ended: a page that ended loads again, and when the browser behind it is gone,
//! which nothing but a restart brings back, a system dialog says so. The project lives in Rust, so neither loses it.

use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::AppState;

/// A page that ends again this soon would end after every reload.
const RELOAD_AGAIN: Duration = Duration::from_secs(30);

pub fn page_ended(app: &AppHandle) {
    static RELOADED: Mutex<Option<Instant>> = Mutex::new(None);
    let again = RELOADED.lock().unwrap().replace(Instant::now()).is_some_and(|last| last.elapsed() < RELOAD_AGAIN);
    if again {
        return browser_ended(app);
    }
    without_page(app);
    let app = app.clone();
    // On a thread of its own, since WebView2 takes no calls while it reports the end.
    std::thread::spawn(move || {
        let Some(window) = app.get_webview_window("main") else { return };
        match window.reload() {
            Ok(()) => log::info!("The window's page ended and loads again"),
            Err(error) => {
                log::error!("The window's page ended and did not load again: {error}");
                browser_ended(&app);
            }
        }
    });
}

/// The person may cancel the shutdown that ended the browser, as when an export runs, and Nuzky then goes on.
pub fn browser_ended_with_the_session(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            if !crate::session_end::ending() {
                return browser_ended(&app);
            }
        }
    });
}

pub fn browser_ended(app: &AppHandle) {
    without_page(app);
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let host = state.session.lock().unwrap().host.clone();
        let saved = match host.session.flush() {
            Ok(()) => "Your project is saved.",
            Err(error) => {
                log::error!("Saving after the window stopped working failed: {error:#}");
                "Your last changes could not be saved."
            }
        };
        let work = state.running_work().map(|work| format!("\n\n{work}")).unwrap_or_default();
        let mut dialog = app
            .dialog()
            .message(format!("{saved} Restart Nuzky to go on.{work}"))
            .title("Nuzky's window stopped working")
            .kind(MessageDialogKind::Error)
            .buttons(MessageDialogButtons::OkCancelCustom("Restart Nuzky".into(), "Not now".into()));
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.parent(&window);
        }
        let restarted = app.clone();
        dialog.show(move |restart| {
            if restart {
                restarted.request_restart();
            }
        });
    });
}

/// Closing the window asks the page to go home first, which no page is there to do.
fn without_page(app: &AppHandle) {
    app.state::<AppState>().editor_shown.store(false, Ordering::Release);
}
