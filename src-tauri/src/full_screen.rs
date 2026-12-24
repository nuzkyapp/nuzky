//! Keeps a window's keys working after full screen. When a window leaves it, tao gives the keyboard to its own empty
//! view instead of the page, so macOS beeped at every key until the user clicked into the window.
use std::ptr::NonNull;

use block2::RcBlock;
use objc2_app_kit::NSWindowDidExitFullScreenNotification;
use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};
use tauri::{AppHandle, Manager, Webview};

pub fn watch(app: &tauri::App) {
    let app = app.handle().clone();
    let left = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: the notification lives while its block runs.
        let window = unsafe { note.as_ref() }.object().map_or(0, |window| &raw const *window as usize);
        let app = app.clone();
        // tao hears the same notification and queues its own change, before or after the first of these.
        next(move || next(move || give_keys_back(&app, window)));
    });
    // SAFETY: the main queue runs the block on the main thread.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidExitFullScreenNotification),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &left,
        )
    };
    std::mem::forget(observer);
}

/// Runs `f` on the main thread after what is queued there now.
fn next(f: impl FnOnce() + 'static) {
    let f = std::cell::Cell::new(Some(f));
    let run = RcBlock::new(move || {
        if let Some(f) = f.take() {
            f();
        }
    });
    // SAFETY: called and run on the main thread only.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&run) };
}

fn give_keys_back(app: &AppHandle, ns_window: usize) {
    let windows = app.webview_windows();
    let Some(window) = windows.values().find(|w| w.ns_window().is_ok_and(|w| w as usize == ns_window)) else { return };
    let page: &Webview = window.as_ref();
    if let Err(error) = page.set_focus() {
        log::warn!("The window's page did not get the keyboard back after full screen: {error}");
    }
}
