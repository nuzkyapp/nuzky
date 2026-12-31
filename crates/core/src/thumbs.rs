//! Small PNG thumbnails for the media panel and timeline clips.

use std::path::{Path, PathBuf};

use anyhow::Result;
use base64::Engine as _;
use nuzky_engine::media::{decode_size, file_key, orient};
use nuzky_engine::model::{Asset, AssetKind};
use serde::{Deserialize, Serialize};

const THUMB_HEIGHT: f32 = 120.0;
const MAX_SPRITE_PIXELS: u64 = 4_000_000;
/// Raised when a filmstrip is drawn another way, so those kept from before are drawn again.
const STRIP_VERSION: &str = "v1";

/// The width and height of a strip's frames and how many it has.
type StripSize = (u32, u32, u32);

/// Filmstrip for timeline clips: one horizontal sprite of evenly spaced frames.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Filmstrip {
    /// PNG or JPEG data URL of `count` frames side by side.
    url: String,
    frame_width: u32,
    frame_height: u32,
    /// Source time between consecutive frames.
    interval_us: i64,
    count: u32,
}

/// The RGBA picture as a PNG data URL.
pub fn png_url(rgba: &[u8], width: u32, height: u32) -> Result<String> {
    let bytes = nuzky_engine::enhance::png(rgba, width, height)?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

/// A PNG of the asset's picture as the media panel and the timeline show it.
pub fn thumbnail(cache_dir: &Path, asset: &Asset) -> Result<Option<String>> {
    picture(cache_dir, asset, THUMB_HEIGHT)
}

/// A PNG of the asset's picture `height` pixels high, from a tenth of the way in for a video.
pub fn picture(cache_dir: &Path, asset: &Asset, height: f32) -> Result<Option<String>> {
    let Some((rgba, w, h)) = frame(cache_dir, asset, height, u32::MAX)? else { return Ok(None) };
    png_url(&rgba, w, h).map(Some)
}

/// The asset's picture as RGBA, `height` pixels high but no side over `max_side`, turned the way it is shown.
pub fn frame(cache_dir: &Path, asset: &Asset, height: f32, max_side: u32) -> Result<Option<(Vec<u8>, u32, u32)>> {
    if asset.kind == AssetKind::Audio || asset.width == 0 {
        return Ok(None);
    }
    let mut decoder = nuzky_engine::proxy::open_decoder(cache_dir, Path::new(&asset.path))?;
    // From the part the user chose, when the file has more around it.
    let (from, length) = asset.part.map_or((0, asset.duration_us), |p| (p.start_us, p.end_us - p.start_us));
    let target = if asset.kind == AssetKind::Image { 0 } else { from + (length / 10).min(1_000_000) };
    decoder.seek(target)?;
    let mut picked = None;
    while let Some((t, f)) = decoder.next_frame()? {
        let done = t >= target;
        picked = Some((t, f));
        if done {
            break;
        }
    }
    let Some((t, f)) = picked else { return Ok(None) };
    let display = (asset.width as f32 * height / asset.height as f32, height);
    let (w, h) = decode_size(decoder.source_size(), asset.rotation, display, max_side);
    let frame = decoder.convert(&f, t, w, h)?;
    Ok(Some(orient(&frame.data, frame.width, frame.height, asset)))
}

/// The video's filmstrip from its start, or `None` for a file without a picture. It is kept in the cache, so opening
/// the project again decodes nothing for it.
pub fn filmstrip(cache_dir: &Path, asset: &Asset) -> Result<Option<Filmstrip>> {
    let Some((size, interval_us)) = filmstrip_frames(asset)? else { return Ok(None) };
    let kept = strip_path(cache_dir, asset, size, interval_us);
    let read = std::fs::read(&kept).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if read.is_some() {
        return Ok(read);
    }
    let strip = strip(cache_dir, asset, 0, interval_us, size)?;
    // A file replaced while it was read would leave its old pictures under its new name.
    if kept == strip_path(cache_dir, asset, size, interval_us)
        && let Err(error) = keep_strip(&kept, &strip)
    {
        log::warn!("Cannot keep a filmstrip: {error:#}");
    }
    Ok(Some(strip))
}

/// Where the filmstrip of `asset` is kept: by the file's revision, as clearing the cache goes by it (`storage::kept`),
/// and by how the strip is drawn.
fn strip_path(cache_dir: &Path, asset: &Asset, (width, height, count): StripSize, interval_us: i64) -> PathBuf {
    let (file, turn, mirror) = (file_key(&asset.path), asset.rotation, if asset.mirror { "m" } else { "" });
    let name = format!("{file}.{STRIP_VERSION}-{width}x{height}x{count}-{interval_us}-{turn}{mirror}.json");
    cache_dir.join("strips").join(name)
}

fn keep_strip(path: &Path, strip: &Filmstrip) -> Result<()> {
    path.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    Ok(nuzky_engine::replace::write_whole(path, serde_json::to_vec(strip)?)?)
}

/// How many frames `filmstrip` has and the time between two of them, or `None` for a file without a picture.
pub fn filmstrip_shape(asset: &Asset) -> Result<Option<(u32, i64)>> {
    Ok(filmstrip_frames(asset)?.map(|((_, _, count), interval_us)| (count, interval_us)))
}

/// The frames `wanted` of `filmstrip`, in rising order, as RGBA with their width and height, for an app that draws each
/// as a picture of its own; `each` stops it with an error.
pub fn filmstrip_pictures(
    cache_dir: &Path,
    asset: &Asset,
    wanted: &[u32],
    mut each: impl FnMut(u32, &[u8], u32, u32) -> Result<()>,
) -> Result<()> {
    let Some((size, interval_us)) = filmstrip_frames(asset)? else { return Ok(()) };
    frames(cache_dir, asset, 0, interval_us, size, wanted.iter().copied(), |i, rgba| each(i, rgba, size.0, size.1))
}

/// `filmstrip_pictures` from the keyframes before them, in the order of `wanted`: a fraction of the work, as nothing
/// between the keyframes is decoded. `each` also hears whether the keyframe is as near its place as the strip can tell
/// apart. A frame without such a keyframe is left out.
pub fn filmstrip_keyframes(
    cache_dir: &Path,
    asset: &Asset,
    wanted: &[u32],
    mut each: impl FnMut(u32, &[u8], u32, u32, bool) -> Result<()>,
) -> Result<()> {
    let Some((size, interval_us)) = filmstrip_frames(asset)? else { return Ok(()) };
    let (dw, dh) = stored_size(asset, size);
    let mut decoder = nuzky_engine::proxy::open_decoder(cache_dir, Path::new(&asset.path))?;
    for &i in wanted {
        let target = strip_time(asset, 0, interval_us, i);
        let Some((t, frame)) = decoder.keyframe(target)? else { continue };
        let frame = decoder.convert(&frame, t, dw, dh)?;
        each(i, &orient(&frame.data, dw, dh, asset).0, size.0, size.1, target - t <= interval_us / 2)?;
    }
    Ok(())
}

/// The frames a filmstrip of the whole file has and the time between them.
fn filmstrip_frames(asset: &Asset) -> Result<Option<(StripSize, i64)>> {
    if asset.kind == AssetKind::Audio || asset.width == 0 || asset.height == 0 {
        return Ok(None);
    }
    let size = filmstrip_size(asset)?;
    Ok(Some((size, (asset.duration_us / size.2 as i64).max(500_000))))
}

/// `count` frames of a video `interval_us` apart from `from_us`, for a strip that shows only a stretch of it.
pub fn filmstrip_of(cache_dir: &Path, asset: &Asset, from_us: i64, interval_us: i64, count: u32) -> Result<Filmstrip> {
    let (frame_width, frame_height, most) = filmstrip_size(asset)?;
    let count = count.clamp(1, most.max(1));
    strip(cache_dir, asset, from_us.max(0), interval_us.max(1), (frame_width, frame_height, count))
}

fn strip(
    cache_dir: &Path,
    asset: &Asset,
    from_us: i64,
    interval_us: i64,
    (frame_width, frame_height, count): StripSize,
) -> Result<Filmstrip> {
    let width = frame_width * count;
    let mut sprite = vec![0; (width * frame_height * 4) as usize];
    let row = frame_width as usize * 4;
    frames(cache_dir, asset, from_us, interval_us, (frame_width, frame_height, count), 0..count, |i, rgba| {
        for y in 0..frame_height as usize {
            let offset = (y * width as usize + i as usize * frame_width as usize) * 4;
            sprite[offset..offset + row].copy_from_slice(&rgba[y * row..(y + 1) * row]);
        }
        Ok(())
    })?;
    let url = png_url(&sprite, width, frame_height)?;
    Ok(Filmstrip { url, frame_width, frame_height, interval_us, count })
}

/// The time of a strip's frame `i`.
fn strip_time(asset: &Asset, from_us: i64, interval_us: i64, i: u32) -> i64 {
    (from_us + i as i64 * interval_us).min(asset.duration_us.saturating_sub(1).max(0))
}

/// The size of a strip's frames before they are turned the way the video is shown.
fn stored_size(asset: &Asset, (width, height, _): StripSize) -> (u32, u32) {
    if asset.rotation % 180 == 90 { (height, width) } else { (width, height) }
}

/// Hands `each` the frames `wanted` of a strip, in rising order, as RGBA turned the way the video is shown.
fn frames(
    cache_dir: &Path,
    asset: &Asset,
    from_us: i64,
    interval_us: i64,
    size: StripSize,
    wanted: impl Iterator<Item = u32>,
    mut each: impl FnMut(u32, &[u8]) -> Result<()>,
) -> Result<()> {
    let (dw, dh) = stored_size(asset, size);
    let mut decoder = nuzky_engine::proxy::open_decoder(cache_dir, Path::new(&asset.path))?;
    let mut frames = [None, None];
    let mut before = None;
    for i in wanted {
        let target = strip_time(asset, from_us, interval_us, i);
        let follows = before.replace(i).is_some_and(|before| before + 1 == i);
        let landed_after = frames[0].is_none();
        if !follows || landed_after || interval_us >= 2_000_000 {
            decoder.seek(target)?;
            frames = [None, None];
        }
        frames = decoder.frame_covering(target, frames)?;
        let Some((t, frame)) = frames[0].as_ref().or(frames[1].as_ref()) else {
            anyhow::bail!("No filmstrip frame at {target} us in {}", asset.path)
        };
        let frame = decoder.convert(frame, *t, dw, dh)?;
        each(i, &orient(&frame.data, dw, dh, asset).0)?;
    }
    Ok(())
}

fn filmstrip_size(asset: &Asset) -> Result<StripSize> {
    let height = 90;
    let width = (asset.width as f64 * height as f64 / asset.height as f64).round().max(2.0) as u64;
    let pixels = width * height as u64;
    if pixels > MAX_SPRITE_PIXELS {
        anyhow::bail!("This aspect ratio is too wide for a filmstrip");
    }
    let count = if asset.kind == AssetKind::Image { 1 } else { (asset.duration_us / 500_000).clamp(1, 40) as u32 };
    Ok((width as u32, height, count.min((MAX_SPRITE_PIXELS / pixels) as u32)))
}
