//! The pictures of a template that has none of its own: one from another person, whose file never says what the video
//! it was made from showed. They are drawn from what it does hold: its texts, logos and layout, over shots in the
//! colour of its logo with what belongs there written in them.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use nuzky_engine::Project;
use nuzky_engine::model::{AssetKind, Clip, ClipContent, Track, TrackKind, Transform};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::library::Library;

/// Part of the files' names, raised when the pictures come to look otherwise.
const LOOK: u8 = 1;
/// A tall card has room for two moments beside each other.
const MOMENTS: usize = 2;
/// The hue, 0 to 1, and saturation of the shots of a template without a colour of its own.
const PLAIN: (f32, f32) = (0.61, 0.16);
/// How light the shots are, one after another, so the moments beside each other differ.
const LIGHT: [f32; 2] = [0.24, 0.33];

/// The files of the template's pictures, drawn when they are not yet, in the order they play: two moments of a tall
/// template, else one. `version` names what the template holds.
pub fn files(library: &Library, version: &str, project: &Project) -> Result<Vec<PathBuf>> {
    let folder = library.cache().join("template-pictures");
    let name: String = Sha256::digest(version.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
    let wanted = if project.canvas.height > project.canvas.width { MOMENTS } else { 1 };
    let at = moments(project, wanted);
    let files: Vec<PathBuf> = (0..at.len()).map(|n| folder.join(format!("{name}-{LOOK}-{n}.png"))).collect();
    if files.iter().all(|file| file.is_file()) {
        return Ok(files);
    }
    let dressed = dressed(library.cache(), project)?;
    for (file, at) in files.iter().zip(at) {
        let png = library.picture_at(dressed.clone(), at).context("The template's picture could not be drawn")?;
        nuzky_mcp::sounds::publish(file, |out| Ok(std::io::Write::write_all(out, &png)?))?;
    }
    Ok(files)
}

fn plays(clip: &Clip, at: i64) -> bool {
    clip.start_us <= at && at < clip.end_us()
}

/// The texts, logos and shapes over the shots at `at`.
fn over_shots(project: &Project, at: i64) -> impl Iterator<Item = &Clip> {
    let shown = move |clip: &&Clip| {
        plays(clip, at)
            && !matches!(clip.content, ClipContent::Adjustment { .. })
            && project.clip_asset(clip).is_none_or(|asset| !asset.empty_shot)
    };
    let above = project.tracks.iter().skip(1).filter(|t| t.kind != TrackKind::Audio && !t.hidden);
    above.flat_map(|t| &t.clips).filter(shown)
}

/// The moments that tell the most, each of another shot, in the order they play.
fn moments(project: &Project, wanted: usize) -> Vec<i64> {
    let mut best: Vec<(usize, i64)> = project
        .empty_shots()
        .iter()
        .filter_map(|shot| {
            let within = [5, 7, 3, 9, 1].map(|tenth| shot.start_us + shot.duration_us * tenth / 10);
            within.into_iter().rev().map(|at| (over_shots(project, at).count(), at)).max_by_key(|(count, _)| *count)
        })
        .collect();
    best.sort_by_key(|(count, at)| (std::cmp::Reverse(*count), *at));
    best.truncate(wanted);
    let mut at: Vec<i64> = best.into_iter().map(|(_, at)| at).collect();
    at.sort_unstable();
    if at.is_empty() { vec![crate::library::poster_time(project)] } else { at }
}

/// `project` with its empty shots in the colour of its logo and their names written in them.
fn dressed(cache: &Path, project: &Project) -> Result<Project> {
    let mut out = project.clone();
    let (hue, saturation) = colour_of(cache, project).unwrap_or(PLAIN);
    let shots: Vec<Clip> = project.empty_shots().into_iter().cloned().collect();
    let mut names = Vec::new();
    for (n, shot) in shots.iter().enumerate() {
        let ClipContent::Media { asset_id, .. } = &shot.content else { continue };
        let Some(asset) = out.assets.iter_mut().find(|a| a.id == *asset_id) else { continue };
        asset.path = plain_picture(cache, (asset.width, asset.height), rgb(hue, saturation, LIGHT[n % LIGHT.len()]))?
            .to_string_lossy()
            .into_owned();
        let name = asset.name.trim().to_owned();
        if !name.is_empty() {
            names.push(name_over(project, shot, n, name)?);
        }
    }
    let mut track: Track = serde_json::from_value(json!({ "id": "shot-names", "kind": "text", "clips": [] }))?;
    track.clips = names;
    out.tracks.push(track);
    Ok(out)
}

/// The shot's name where no text of the template is in the way.
fn name_over(project: &Project, shot: &Clip, n: usize, text: String) -> Result<Clip> {
    let taken: Vec<f32> = over_shots(project, shot.start_us + shot.duration_us / 2)
        .filter_map(|clip| clip.own_transform().map(|t| t.y))
        .collect();
    let free = |y: &f32| taken.iter().all(|other| (other - y).abs() > 0.14);
    let y = [0.0, 0.18, -0.18, 0.34, -0.34].into_iter().find(free).unwrap_or(0.0);
    let side = project.canvas.width.min(project.canvas.height) as f32;
    let style = serde_json::from_value(json!({
        "color": "#ffffff", "fontSize": side * if project.canvas.width > project.canvas.height { 0.13 } else { 0.1 }, "fontWeight": 600, "maxWidth": side * 0.8, "maxLines": 4, "evenLines": true
    }))?;
    let transform = Transform { y, opacity: 0.72, ..Transform::default() };
    let content = ClipContent::Text { text, style, transform, words: Vec::new() };
    Ok(Clip::new(format!("shot-name-{n}"), shot.start_us, shot.duration_us, content))
}

fn plain_picture(cache: &Path, (width, height): (u32, u32), [r, g, b]: [u8; 3]) -> Result<PathBuf> {
    let (width, height) = (width.clamp(2, 1920), height.clamp(2, 1920));
    let path = cache.join("template-pictures").join(format!("shot-{width}x{height}-{r:02x}{g:02x}{b:02x}.png"));
    if !path.is_file() {
        let png = nuzky_engine::enhance::png(&[r, g, b, 255].repeat((width * height) as usize), width, height)?;
        nuzky_mcp::sounds::publish(&path, |out| Ok(std::io::Write::write_all(out, &png)?))?;
    }
    Ok(path)
}

/// The hue and a quiet saturation of the most colourful logo or picture the template keeps, else of its texts.
fn colour_of(cache: &Path, project: &Project) -> Option<(f32, f32)> {
    let mut weights = [0.0_f32; 24];
    let mut count = |[r, g, b]: [u8; 3], share: f32| {
        let (hue, saturation, value) = hsv(r, g, b);
        if saturation > 0.35 && value > 0.25 {
            weights[(hue * 24.0) as usize % 24] += saturation * share;
        }
    };
    for asset in project.assets.iter().filter(|a| a.kind == AssetKind::Image && !a.empty_shot) {
        let Ok(Some((rgba, ..))) = crate::thumbs::frame(cache, asset, 64.0, 96) else { continue };
        let share = 1.0 / (rgba.len() / 4).max(1) as f32;
        rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 127).for_each(|p| count([p[0], p[1], p[2]], share));
    }
    for clip in project.tracks.iter().flat_map(|t| &t.clips) {
        if let ClipContent::Text { style, .. } = &clip.content
            && let Some(rgb) = hex(&style.color)
        {
            count(rgb, 0.02);
        }
    }
    let (at, weight) = weights.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    (*weight > 0.0).then_some(((at as f32 + 0.5) / 24.0, 0.42))
}

fn hex(colour: &str) -> Option<[u8; 3]> {
    let part = |at: usize| u8::from_str_radix(colour.strip_prefix('#')?.get(at..at + 2)?, 16).ok();
    Some([part(0)?, part(2)?, part(4)?])
}

fn hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let [r, g, b] = [r, g, b].map(|v| f32::from(v) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let range = most - least;
    if range <= f32::EPSILON {
        return (0.0, 0.0, most);
    }
    let sixth = match most {
        m if m == r => ((g - b) / range).rem_euclid(6.0),
        m if m == g => (b - r) / range + 2.0,
        _ => (r - g) / range + 4.0,
    };
    (sixth / 6.0, range / most, most)
}

fn rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = saturation * lightness.min(1.0 - lightness);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + hue * 12.0).rem_euclid(12.0);
        ((lightness - chroma * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}
