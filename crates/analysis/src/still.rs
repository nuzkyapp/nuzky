use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use nuzky_engine::{
    media::VideoDecoder,
    model::{Asset, AssetKind},
};

use crate::Range;

/// Shorter stretches of the same picture are pauses between two changes rather than a still part.
pub const STILL_US: i64 = 2_000_000;
const LOOK_EVERY_US: i64 = 200_000;
/// Long side of the compared pictures: a line of small text on a whole screen still marks dozens of pixels.
const LOOK_SIDE: u32 = 480;
/// How far a colour channel must move to count, above what a codec changes in a picture that stays.
const CHANNEL_STEP: u8 = 24;
/// Scattered pixels a codec may change by more than that.
const NOISE_PIXELS: usize = 6;
/// The largest text cursor in the compared pictures, that of a terminal window of 80 columns recorded alone.
const CURSOR: (usize, usize) = (8, 16);

/// Where the picture of a video stays the same for at least `STILL_US`, in the video's own time. Every look is compared
/// with the first of its stretch, so slow progress ends a stretch too, and a line of text that shows for a moment
/// splits one. A blinking text cursor does not. What shows for less than 0.2 s can be missed.
pub fn still_ranges_cancellable(
    asset: &Asset,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(f32),
) -> Result<Vec<Range>> {
    ensure!(asset.kind == AssetKind::Video, "Finding still parts requires video");
    let mut decoder = VideoDecoder::open(Path::new(&asset.path)).context("Opening video to find still parts")?;
    let mut stretches = Stretches::default();
    let mut looked_us = None;
    let mut held = decoder.next_frame().context("Decoding frame")?;
    while let Some((time_us, frame)) = held {
        ensure!(!cancelled(), "CANCELLED: finding still parts cancelled");
        let next = decoder.next_frame().context("Decoding frame")?;
        let shown_until_us = next.as_ref().map_or(asset.duration_us, |(t, _)| *t).max(time_us);
        // A screen recorder writes no frames while nothing changes, so the last frame before a gap is always looked at.
        if next.is_none() || looked_us.is_none_or(|looked| shown_until_us - looked >= LOOK_EVERY_US) {
            let (w, h) = look_size(frame.width(), frame.height());
            let picture = decoder.convert(&frame, time_us, w, h).context("Downscaling frame")?.data;
            stretches.look(time_us, shown_until_us, picture, w as usize);
            looked_us = Some(time_us);
            progress(time_us as f32 / asset.duration_us.max(1) as f32);
        }
        held = next;
    }
    Ok(stretches.finish())
}

fn look_size(width: u32, height: u32) -> (u32, u32) {
    let long = width.max(height).max(1);
    let side = |v: u32| (v * LOOK_SIDE.min(long) / long).max(2);
    (side(width), side(height))
}

#[derive(Default)]
struct Stretches {
    current: Option<(Range, Arc<Vec<u8>>)>,
    still: Vec<Range>,
}

impl Stretches {
    fn look(&mut self, time_us: i64, shown_until_us: i64, picture: Arc<Vec<u8>>, width: usize) {
        match &mut self.current {
            Some((range, first)) if same_picture(first, &picture, width) => range.end_us = shown_until_us,
            _ => {
                self.close();
                self.current = Some((Range { start_us: time_us, end_us: shown_until_us }, picture));
            }
        }
    }

    fn close(&mut self) {
        if let Some((range, _)) = self.current.take()
            && range.end_us - range.start_us >= STILL_US
        {
            self.still.push(range);
        }
    }

    fn finish(mut self) -> Vec<Range> {
        self.close();
        self.still
    }
}

/// Whether two pictures `width` pixels wide differ by nothing, or only where a text cursor blinks: one small box, taller
/// than wide, which even a word of a few letters is not.
fn same_picture(a: &[u8], b: &[u8], width: usize) -> bool {
    let (mut changed, mut left, mut right, mut top, mut bottom) = (0, usize::MAX, 0, usize::MAX, 0);
    for (i, (a, b)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > CHANNEL_STEP) {
            let (x, y) = (i % width, i / width);
            changed += 1;
            (left, right, top, bottom) = (left.min(x), right.max(x), top.min(y), bottom.max(y));
        }
    }
    if changed <= NOISE_PIXELS {
        return true;
    }
    let (w, h) = (right - left + 1, bottom - top + 1);
    w <= CURSOR.0 && h <= CURSOR.1 && h > w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_shown_for_a_moment_splits_a_still_screen_and_a_text_cursor_does_not() {
        let dir = std::env::temp_dir().join(format!("nuzky-still-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("screen.mov");
        // A dark whole screen with a text cursor that blinks, five letters of small text from 6 s to 7 s, and a bar that
        // grows every second from 12 s. Like a screen recorder it writes no frames while the picture stays the same.
        let box_at = |x: i32, y: i32, w: i32, h: i32, when: String| {
            format!(",drawbox=x={x}:y={y}:w={w}:h={h}:color=0xd0d0d0:t=fill:enable='{when}'")
        };
        let mut picture = "color=0x1c2230:s=3456x2234:r=10:d=16".to_owned();
        picture += &box_at(40, 1800, 14, 34, "lt(mod(t,1),0.5)".into());
        for letter in 0..5 {
            picture += &box_at(40 + letter * 14, 1700, 8, 18, "between(t,6,7)".into());
        }
        for second in 12..16 {
            picture += &box_at(40 + (second - 12) * 300, 1400, 300, 24, format!("gte(t,{second})"));
        }
        picture += ",mpdecimate";
        let status = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", &picture, "-fps_mode", "vfr", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()
            .expect("ffmpeg is required for still tests");
        assert!(status.success());
        let asset = nuzky_engine::media::probe(&path, "screen".into()).unwrap();
        let still = still_ranges_cancellable(&asset, || false, |_| ()).unwrap();
        let near = |range: &Range, start: i64, end: i64| {
            (range.start_us - start).abs() <= 300_000 && (range.end_us - end).abs() <= 600_000
        };
        assert_eq!(still.len(), 2, "{still:?}");
        assert!(near(&still[0], 0, 6_000_000) && still[0].end_us <= 6_050_000, "{still:?}");
        assert!(near(&still[1], 7_000_000, 12_000_000) && still[1].end_us <= 12_100_000, "{still:?}");
        let error = still_ranges_cancellable(&asset, || true, |_| ()).unwrap_err();
        assert!(error.to_string().starts_with("CANCELLED"), "{error:#}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
