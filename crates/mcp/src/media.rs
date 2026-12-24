use std::{collections::HashMap, path::Path, sync::Arc};

use anyhow::{Context, Result, ensure};
use nuzky_engine::{
    Pending, Project, Renderer, Wait,
    media::{DecodedFrame, VideoDecoder},
    model::{Background, ClipContent, ThumbnailFormat},
    stabilize::Cameras,
};
use serde_json::{Value, json};

const DEFAULT_WIDTH: u32 = 320;
pub const MAX_FRAMES: usize = 16;
const LABEL_HEIGHT: u32 = 24;
const COLUMNS: usize = 4;
use crate::limits::MAX_SHEET_PIXELS;

pub fn check_media(project: &Project) -> Result<()> {
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        if let ClipContent::Media { asset_id, background, .. } = &clip.content {
            let asset = project.asset(asset_id).context("UNKNOWN_ASSET: clip references absent asset")?;
            ensure!(Path::new(&asset.path).is_file(), "MEDIA_MISSING: {}", asset.path);
            if let Background::Image { asset_id } = background {
                let image =
                    project.asset(asset_id).context("UNKNOWN_ASSET: a background references an absent image")?;
                ensure!(Path::new(&image.path).is_file(), "MEDIA_MISSING: {}", image.path);
            }
        }
    }
    Ok(())
}

/// The enhanced clips of `project` that still show their original, as their copies are not made yet.
pub fn not_enhanced_yet(project: &Project, cache_dir: &Path) -> Vec<String> {
    let waiting = nuzky_engine::enhance::missing(cache_dir, project);
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let waits = |clip: &&nuzky_engine::model::Clip| match &clip.content {
        ClipContent::Media { enhance: true, asset_id, .. } => waiting.iter().any(|(asset, _)| asset.id == *asset_id),
        _ => false,
    };
    clips.filter(waits).map(|clip| clip.id.clone()).collect()
}

/// One picture before and after enhancing side by side, as a PNG in the cache.
pub fn before_after(made: &nuzky_vision::enhance::Compared, cache_dir: &Path) -> Result<std::path::PathBuf> {
    let (w, h) = (made.size.0 as usize, made.size.1 as usize);
    let rows = made.before.chunks(w * 4).zip(made.after.chunks(w * 4));
    let both: Vec<u8> = rows.flat_map(|(before, after)| before.iter().chain(after).copied()).collect();
    let dir = cache_dir.join("masks");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("enhanced-{}.png", nuzky_engine::edit::new_id()));
    std::fs::write(&path, nuzky_engine::enhance::png(&both, 2 * w as u32, h as u32)?)?;
    Ok(path)
}

/// The picture an object was marked in with what is selected in green, as a PNG in the cache.
pub fn selection(
    asset: &nuzky_engine::model::Asset,
    look: &nuzky_vision::object::Look,
    at_us: i64,
    cache_dir: &Path,
) -> Result<std::path::PathBuf> {
    let mut picture = nuzky_vision::object::picture_at(asset, at_us, (look.width, look.height))?;
    for (px, alpha) in picture.as_chunks_mut::<4>().0.iter_mut().zip(&look.alpha) {
        let share = *alpha as f32 / 255.0 * 0.55;
        for (value, green) in px.iter_mut().zip([40.0, 220.0, 90.0]) {
            *value = (*value as f32 * (1.0 - share) + green * share) as u8;
        }
    }
    let dir = cache_dir.join("masks");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("selection-{}.png", nuzky_engine::edit::new_id()));
    std::fs::write(&path, nuzky_engine::enhance::png(&picture, look.width, look.height)?)?;
    Ok(path)
}

/// What stabilizing came to for the clips of `project` whose camera motion is measured.
pub fn stabilized(project: &Project, cache_dir: &Path) -> Vec<Value> {
    let mut cameras = Cameras::new(cache_dir.to_owned());
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let results = clips.filter_map(|clip| Some((clip, cameras.result(project, clip)?)));
    results
        .map(|(clip, result)| {
            let round = |v: f32| (v as f64 * 1000.0).round() / 1000.0;
            json!({"clip_id": clip.id, "zoom": round(result.zoom), "still": result.still,
                "shake_before": round(result.shake_before), "shake_after": round(result.shake_after)})
        })
        .collect()
}

pub fn contact_sheet(
    project: &Project,
    times: &[i64],
    width: Option<u32>,
    safe_area: bool,
    cache_dir: &Path,
) -> Result<Vec<Vec<u8>>> {
    ensure!(!times.is_empty() && times.len() <= MAX_FRAMES, "Provide 1..={MAX_FRAMES} frame times");
    ensure!(
        times.iter().all(|t| *t >= 0 && *t < project.duration_us()),
        "Frame times must be inside the timeline in integer microseconds"
    );
    check_media(project)?;
    let width = width.unwrap_or(DEFAULT_WIDTH);
    ensure!((96..=1280).contains(&width), "Frame width must be 96..=1280 pixels");
    let height = (width as u64 * project.canvas.height as u64 / project.canvas.width as u64) as u32;
    let mut renderer = None;
    sheets(times, width, height, |time| {
        let renderer = match &mut renderer {
            Some(renderer) => renderer,
            None => {
                let mut made = Renderer::new().context("Starting frame renderer")?;
                made.use_mattes(cache_dir.to_path_buf(), Pending::Fail);
                renderer.insert(made)
            }
        };
        let mut rgba = renderer
            .render(project, time, width, height, Wait::Exact, false)
            .context("Rendering contact sheet frame")?;
        if safe_area {
            shade_unsafe(&mut rgba, width, height, &project.canvas);
        }
        Ok(rgba)
    })
}

/// The timeline as exported at `times`, each frame `width` pixels wide, in straight RGBA.
pub fn frames(project: &Project, times: &[i64], width: u32, cache_dir: &Path) -> Result<Vec<Vec<u8>>> {
    if times.is_empty() {
        return Ok(Vec::new());
    }
    check_media(project)?;
    let height = ((width as u64 * project.canvas.height as u64 / project.canvas.width.max(1) as u64) as u32).max(2);
    let mut renderer = Renderer::new().context("Starting frame renderer")?;
    renderer.use_mattes(cache_dir.to_path_buf(), Pending::Fail);
    times
        .iter()
        .map(|t| renderer.render(project, *t, width, height, Wait::Exact, false).context("Rendering a frame"))
        .collect()
}

/// A frame up to this much after a time asked for still counts as at it: frame times are rounded to microseconds.
const FRAME_SLACK_US: i64 = 500;
/// The next time asked for is decoded on from the last frame shown, without seeking, up to this far ahead.
const DECODE_ON_US: i64 = 2_000_000;

/// The frames of the video file at `path` shown at `times`, decoded from the file itself, laid out as `contact_sheet`
/// lays out the timeline. `cancelled` is checked on every decoded frame.
pub fn file_sheet(
    path: &Path,
    times: &[i64],
    width: Option<u32>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Vec<u8>>> {
    ensure!(!times.is_empty() && times.len() <= MAX_FRAMES, "Provide 1..={MAX_FRAMES} frame times");
    let width = width.unwrap_or(DEFAULT_WIDTH);
    ensure!((96..=1280).contains(&width), "Frame width must be 96..=1280 pixels");
    let mut decoder = VideoDecoder::open_for_seeking(path)
        .with_context(|| format!("MEDIA_MISSING: cannot read the exported video {}", path.display()))?;
    let duration = decoder.duration_us();
    ensure!(
        times.iter().all(|t| *t >= 0 && *t < duration),
        "Frame times must be inside the exported video, 0 to {duration} microseconds"
    );
    let (w, h) = decoder.source_size();
    let height = ((width as u64 * h as u64 / w.max(1) as u64) as u32).max(2);
    let (mut covering, mut next) = (None::<DecodedFrame>, None::<DecodedFrame>);
    sheets(times, width, height, |time| {
        let want = time + FRAME_SLACK_US;
        if !covering.as_ref().is_some_and(|(t, _)| *t <= want && want - *t <= DECODE_ON_US) {
            decoder.seek(want)?;
            (covering, next) = (None, None);
        }
        loop {
            ensure!(!cancelled(), "CANCELLED: the connection closed");
            match next.take() {
                Some(frame) if frame.0 <= want => covering = Some(frame),
                Some(frame) => {
                    next = Some(frame);
                    break;
                }
                None => match decoder.next_frame()? {
                    Some(frame) => next = Some(frame),
                    None => break,
                },
            }
        }
        let (t, frame) = covering.as_ref().or(next.as_ref()).context("The exported video has no frame there")?;
        Ok(Arc::unwrap_or_clone(decoder.convert(frame, *t, width, height)?.data))
    })
}

/// Lays out frames of `width` × `height`, four in a row, each labelled with its time, as a PNG. A last row that is not
/// full is a PNG of its own, as an agent pays for empty places as for frames. `frame` gives the straight RGBA of the
/// frame at a time.
pub(crate) fn sheets(
    times: &[i64],
    width: u32,
    height: u32,
    mut frame: impl FnMut(i64) -> Result<Vec<u8>>,
) -> Result<Vec<Vec<u8>>> {
    ensure!(
        times.len() as u64 * width as u64 * (height + LABEL_HEIGHT) as u64 <= MAX_SHEET_PIXELS,
        "RESULT_TOO_LARGE: contact sheet exceeds transport budget; use a smaller width or fewer times"
    );
    let (full, rest) = times.split_at(times.len() / COLUMNS * COLUMNS);
    [full, rest]
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(|part| sheet(part, width, height, &mut frame))
        .collect()
}

fn sheet(times: &[i64], width: u32, height: u32, frame: &mut impl FnMut(i64) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let columns = times.len().min(COLUMNS) as u32;
    let rows = (times.len() as u32).div_ceil(columns);
    let (sheet_w, sheet_h) = (columns * width, rows * (height + LABEL_HEIGHT));
    let mut pixels = vec![0u8; sheet_w as usize * sheet_h as usize * 4];
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    for (index, &time) in times.iter().enumerate() {
        let rgba = frame(time)?;
        let (x, y) = (index as u32 % columns * width, index as u32 / columns * (height + LABEL_HEIGHT));
        for row in 0..height as usize {
            let dest = ((y as usize + row) * sheet_w as usize + x as usize) * 4;
            let src = row * width as usize * 4;
            pixels[dest..dest + width as usize * 4].copy_from_slice(&rgba[src..src + width as usize * 4]);
        }
        label(
            &mut pixels,
            sheet_w,
            x + 6,
            y + height + 5,
            &format!("{}.{:06}", time / 1_000_000, time % 1_000_000),
            width - 12,
        );
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, sheet_w, sheet_h);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .context("Writing PNG header")?
        .write_image_data(&pixels)
        .context("Encoding contact sheet")?;
    Ok(png)
}

// A tiny fixed numeric font keeps timestamp labels independent of system fonts.
pub(crate) fn label(pixels: &mut [u8], stride: u32, x: u32, y: u32, text: &str, available: u32) {
    const DIGITS: [[u8; 5]; 11] = [
        [7, 5, 5, 5, 7],
        [2, 6, 2, 2, 7],
        [7, 1, 7, 4, 7],
        [7, 1, 7, 1, 7],
        [5, 5, 7, 1, 1],
        [7, 4, 7, 1, 7],
        [7, 4, 7, 5, 7],
        [7, 1, 1, 1, 1],
        [7, 5, 7, 5, 7],
        [7, 5, 7, 1, 7],
        [0, 0, 0, 0, 2],
    ];
    for (index, byte) in text.bytes().take((available / 8) as usize).enumerate() {
        let glyph = if byte == b'.' { 10 } else { (byte - b'0') as usize };
        for (row, bits) in DIGITS[glyph].iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) == 0 {
                    continue;
                }
                for dy in 0..2 {
                    for dx in 0..2 {
                        let offset =
                            (((y + row as u32 * 2 + dy) * stride + x + index as u32 * 8 + col * 2 + dx) * 4) as usize;
                        pixels[offset..offset + 4].fill(255);
                    }
                }
            }
        }
    }
}

fn shade_unsafe(pixels: &mut [u8], width: u32, height: u32, canvas: &nuzky_engine::model::Canvas) {
    let Some(area) = canvas.safe_area() else { return };
    for y in 0..height {
        for x in 0..width {
            let cx = (x as f32 + 0.5) * canvas.width as f32 / width as f32;
            let cy = (y as f32 + 0.5) * canvas.height as f32 / height as f32;
            if cx < area.left || cx >= area.right || cy < area.top || cy >= area.bottom {
                let offset = ((y * width + x) * 4) as usize;
                for (channel, overlay) in [240u16, 80, 60].into_iter().enumerate() {
                    pixels[offset + channel] = ((u16::from(pixels[offset + channel]) * 3 + overlay) / 4) as u8;
                }
            }
        }
    }
}

/// What the apps draw over a thumbnail, tinted: on a cover red where Reels puts its interface and blue
/// outside the 3:4 middle the profile grid shows; on a YouTube thumbnail red under the duration badge in
/// the bottom right corner.
pub fn shade_thumbnail_zones(pixels: &mut [u8], width: u32, height: u32, format: ThumbnailFormat) {
    let (tw, th) = format.size();
    let canvas = nuzky_engine::model::Canvas {
        width: tw,
        height: th,
        fps: 30,
        background: String::new(),
        background_blur: 0.0,
        quality_chosen: false,
    };
    let area = canvas.safe_area();
    let grid = (th as f32 - tw as f32 * 4.0 / 3.0) / 2.0;
    for y in 0..height {
        for x in 0..width {
            let (cx, cy) = ((x as f32 + 0.5) * tw as f32 / width as f32, (y as f32 + 0.5) * th as f32 / height as f32);
            let covered = match format {
                ThumbnailFormat::Cover9x16 => {
                    area.is_some_and(|a| cx < a.left || cx >= a.right || cy < a.top || cy >= a.bottom)
                }
                ThumbnailFormat::Youtube16x9 => cx >= 0.8 * tw as f32 && cy >= 0.8 * th as f32,
            };
            let cut = format == ThumbnailFormat::Cover9x16 && (cy < grid || cy >= th as f32 - grid);
            let offset = ((y * width + x) * 4) as usize;
            for (tint, on) in [([240u16, 80, 60], covered), ([60, 120, 240], cut)] {
                if on {
                    for (channel, overlay) in tint.into_iter().enumerate() {
                        pixels[offset + channel] = ((u16::from(pixels[offset + channel]) * 3 + overlay) / 4) as u8;
                    }
                }
            }
        }
    }
}

/// The colours of the image file itself with its transparency, every few pixels of it: see `colors`. It is
/// converted at its own size, since scaling blends edges with the transparent black around them and moves the
/// colours of a palette PNG by one.
pub fn image_colors(path: &Path) -> Result<(f64, Vec<Value>)> {
    let mut decoder = VideoDecoder::open(path)?;
    let (t, frame) = decoder.next_frame()?.context("The image has no picture")?;
    let rgba = decoder.convert(&frame, t, frame.width(), frame.height())?;
    let (w, h) = (rgba.width as usize, rgba.height as usize);
    let step = (w.max(h) / 256).max(1);
    let (sw, sh) = (w.div_ceil(step), h.div_ceil(step));
    let sample: Vec<u8> = (0..sw * sh)
        .flat_map(|i| {
            let at = ((i / sw) * step * w + (i % sw) * step) * 4;
            rgba.data[at..at + 4].to_vec()
        })
        .collect();
    Ok(colors(&sample, sw as u32, sh as u32))
}

/// The share of pixels that show (at least half as opaque as the image's most opaque one, so a faint watermark
/// still has colours) and up to six groups of alike colours among them, largest first. Each group is named by its
/// most common exact colour, so a flat colour comes out exactly even with JPEG noise or blended edges around it.
/// The group most of a mostly opaque border falls in is the backdrop.
pub fn colors(rgba: &[u8], width: u32, height: u32) -> (f64, Vec<Value>) {
    const NEAR: u32 = 24 * 24;
    let round = |share: f64| (share * 100.0).round() / 100.0;
    let pixels = rgba.as_chunks::<4>().0;
    let half = pixels.iter().map(|p| p[3]).max().unwrap_or(0).div_ceil(2).max(1);
    let mut counts = HashMap::<[u8; 3], u32>::new();
    for p in pixels.iter().filter(|p| p[3] >= half) {
        *counts.entry([p[0], p[1], p[2]]).or_default() += 1;
    }
    let visible: u32 = counts.values().sum();
    let mut exact: Vec<_> = counts.into_iter().collect();
    exact.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let distance = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).map(|(&a, b)| u32::from(a.abs_diff(b)).pow(2)).sum::<u32>();
    let mut groups: Vec<([u8; 3], u32)> = Vec::new();
    let mut group_of = HashMap::new();
    for (rgb, count) in exact {
        let group = groups.iter().position(|(seed, _)| distance(*seed, rgb) <= NEAR).unwrap_or_else(|| {
            groups.push((rgb, 0));
            groups.len() - 1
        });
        groups[group].1 += count;
        group_of.insert(rgb, group);
    }

    let (w, h) = (width as usize, height as usize);
    let border = (0..w * h).filter(|i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1);
    let (mut edge, mut shown, mut on_edge) = (0, 0, vec![0; groups.len()]);
    for p in border.map(|i| pixels[i]) {
        edge += 1;
        if p[3] >= half {
            shown += 1;
            if let Some(&group) = group_of.get(&[p[0], p[1], p[2]]) {
                on_edge[group] += 1;
            }
        }
    }
    let backdrop = (shown * 4 >= edge * 3)
        .then(|| (0..groups.len()).max_by_key(|&g| on_edge[g]))
        .flatten()
        .filter(|&g| on_edge[g] * 4 >= shown * 3);

    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|&a, &b| groups[b].1.cmp(&groups[a].1).then(groups[a].0.cmp(&groups[b].0)));
    let list = order
        .into_iter()
        .filter(|&group| groups[group].1 as f64 >= 0.01 * visible as f64)
        .take(6)
        .map(|group| {
            let ([r, g, b], count) = groups[group];
            let mut color =
                json!({"hex": format!("#{r:02x}{g:02x}{b:02x}"), "share": round(count as f64 / visible as f64)});
            if backdrop == Some(group) {
                color["background"] = json!(true);
            }
            color
        })
        .collect();
    (round(visible as f64 / (w * h).max(1) as f64), list)
}
