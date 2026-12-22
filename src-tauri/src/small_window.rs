//! Windows' display scaling and Snap leave less room than the interface needs: a 1366 × 768 screen at 125 % has about
//! 1093 × 570, half a Full HD screen 960. There the whole page draws smaller, so its layout never gets less room than
//! the smallest it is designed for (DESIGN.md).

use std::sync::Mutex;

use tauri::utils::config::Config;
use tauri::{LogicalSize, WebviewWindow};

const DESIGNED: LogicalSize<f64> = LogicalSize::new(1024.0, 640.0);
const SMALLEST: LogicalSize<f64> = LogicalSize::new(800.0, 500.0);

pub fn allow(config: &mut Config) {
    for window in &mut config.app.windows {
        window.min_width = Some(SMALLEST.width);
        window.min_height = Some(SMALLEST.height);
    }
}

/// Call whenever the window's size or its screen's scale changes.
pub fn fit(window: &WebviewWindow) {
    static ZOOM: Mutex<f64> = Mutex::new(1.0);
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else { return };
    // Minimised, the window has no size.
    if size.width == 0 || size.height == 0 {
        return;
    }
    let wanted = zoom(size.to_logical(scale));
    let mut zoom = ZOOM.lock().unwrap();
    if *zoom != wanted {
        match window.set_zoom(wanted) {
            Ok(()) => *zoom = wanted,
            Err(error) => log::warn!("Cannot draw the page smaller: {error}"),
        }
    }
}

fn zoom(room: LogicalSize<f64>) -> f64 {
    (room.width / DESIGNED.width).min(room.height / DESIGNED.height).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_keeps_the_room_it_is_designed_for() {
        for (room, wanted) in
            [((1440.0, 900.0), 1.0), ((1024.0, 640.0), 1.0), ((960.0, 1040.0), 0.9375), ((1093.0, 560.0), 0.875)]
        {
            assert_eq!(zoom(LogicalSize::new(room.0, room.1)), wanted, "{room:?}");
        }
    }
}
