//! What an author and the gallery's maintainer run before a plugin is listed: the check of the Gallery itself on a
//! folder, the pictures of its looks, and the list Nuzky reads.
use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail, ensure};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::{Effect, Transition, TransitionKind};
use nuzky_engine::plugin_effects::{EffectDef, EffectKind};
use nuzky_engine::{Project, Renderer, Wait, media::probe};
use serde_json::{Value, json};

use crate::plugin_gallery::{
    self as gallery, Listed, Listing, MAX_PREVIEW_BYTES, MAX_PREVIEW_FRAMES, PREVIEW, effect_file, preview_file,
};
use crate::plugins::{self, Manifest};

const CANVAS: (u32, u32) = (1280, 720);
const LENGTH_US: i64 = 2_000_000;

fn described(folder: &Path) -> Result<(Manifest, Value)> {
    let text = std::fs::read_to_string(folder.join("plugin.json"))
        .with_context(|| format!("{}: no plugin.json", folder.display()))?;
    let value: Value = serde_json::from_str(&text).context("plugin.json")?;
    let manifest = plugins::manifest(&value)?;
    ensure!(
        folder.file_name().is_some_and(|name| *name == *manifest.id),
        "the folder must be named {} like the id in plugin.json",
        manifest.id
    );
    Ok((manifest, value))
}

/// The plugin as the gallery would list it, once everything Nuzky checks when it installs one holds.
fn listed(folder: &Path) -> Result<Listed> {
    let (manifest, value) = described(folder)?;
    let author = manifest.author.clone().context("plugin.json: the Gallery needs author")?;
    ensure!(manifest.license.is_some(), "plugin.json: the Gallery needs license, an SPDX id such as MIT");
    let mut found = BTreeMap::new();
    gallery::files_in(folder, "", 1, &mut found).context("the folder holds a link or a folder in a folder")?;
    // What save_plugin keeps of the version before; the Gallery takes none of it.
    let kept = |path: &str| path.starts_with("plugin.prev.") || path.ends_with(".prev.wgsl");
    let files = found
        .iter()
        .filter(|(path, _)| !kept(path))
        .map(|(path, file)| {
            let sha256 = gallery::sha256(file).with_context(|| format!("{path} can't be read"))?;
            Ok(Listing { path: path.clone(), size: file.metadata()?.len(), sha256 })
        })
        .collect::<Result<_>>()?;
    let listed = Listed { author, manifest: value, files };
    gallery::checked(&listed)?;
    for effect in &manifest.effects {
        let file = effect_file(&effect.id);
        let source = std::fs::read_to_string(folder.join(&file)).with_context(|| file.clone())?;
        plugins::effect_problem(&file, effect.kind, &source).map_err(|why| anyhow!(why))?;
        let picture = preview_file(&effect.id);
        let bytes = std::fs::read(folder.join(&picture))
            .map_err(|_| anyhow!("{picture} is missing: make it with nuzky gallery prepare"))?;
        ensure!(
            gallery::is_preview(effect.kind, &bytes),
            "{picture} must be a JPEG {} pixels wide and 1 to {MAX_PREVIEW_FRAMES} times {} high, twice for a colour \
             look, without it and with it",
            PREVIEW.0,
            PREVIEW.1
        );
    }
    Ok(listed)
}

/// Draws the picture of each look over `pictures`, or over two drawn landscapes, and checks the folder as the Gallery
/// does. Returns what it wrote.
pub fn prepare(folder: &Path, pictures: &[&Path]) -> Result<Vec<String>> {
    let folder = &dunce::canonicalize(folder).with_context(|| format!("{} is not a folder", folder.display()))?;
    let (manifest, _) = described(folder)?;
    for effect in &manifest.effects {
        let file = effect_file(&effect.id);
        let source = std::fs::read_to_string(folder.join(&file)).with_context(|| file.clone())?;
        plugins::effect_problem(&file, effect.kind, &source).map_err(|why| anyhow!(why))?;
    }
    let mut made = Vec::new();
    if !manifest.effects.is_empty() {
        let work = std::env::temp_dir().join(format!("nuzky-gallery-{}", new_id()));
        std::fs::create_dir_all(&work)?;
        let drawn = previews(folder, &manifest, pictures, &work);
        std::fs::remove_dir_all(&work).ok();
        for (path, bytes) in drawn? {
            std::fs::write(folder.join(&path), bytes).with_context(|| path.clone())?;
            made.push(path);
        }
    }
    listed(folder)?;
    Ok(made)
}

fn previews(folder: &Path, manifest: &Manifest, pictures: &[&Path], work: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let mut assets = Vec::new();
    for index in 0..2 {
        let picture = match pictures.get(index).or(pictures.first()) {
            Some(picture) => picture.to_path_buf(),
            None => {
                let path = work.join(format!("scene-{index}.jpg"));
                std::fs::write(&path, nuzky_engine::thumbnail::jpeg(&landscape(index), CANVAS.0, CANVAS.1, 2)?)?;
                path
            }
        };
        let mut asset = probe(&picture, new_id())?;
        asset.path = dunce::canonicalize(&picture)?.to_string_lossy().into_owned();
        assets.push(asset);
    }
    let mut renderer = Renderer::new()?;
    renderer.use_plugins(folder.parent().map(Path::to_path_buf));
    let mut out = Vec::new();
    for def in &manifest.effects {
        let (project, from, length) = scene(manifest, def, &assets)?;
        let color = def.kind == EffectKind::Color;
        let count = if color { 2 } else { MAX_PREVIEW_FRAMES };
        let mut plain = project.clone();
        plain.tracks[0].clips[0].effects.clear();
        let mut frames = Vec::new();
        for frame in 0..count {
            let at = from + length * i64::from(frame) / i64::from(count);
            let shown = if color && frame == 0 { &plain } else { &project };
            frames.extend(renderer.render(shown, at, PREVIEW.0, PREVIEW.1, Wait::Exact, false)?);
            if let Some(name) = renderer.skipped_effects().first() {
                bail!(
                    "{name} did not draw: {}",
                    nuzky_engine::plugin_effects::issues_in(&project, folder.parent())
                        .first()
                        .map_or_else(String::new, |issue| issue.sentence())
                );
            }
        }
        let bytes = [3, 6, 10, 16, 24]
            .into_iter()
            .map(|quality| nuzky_engine::thumbnail::jpeg(&frames, PREVIEW.0, PREVIEW.1 * count, quality))
            .find(|bytes| bytes.as_ref().is_ok_and(|b| b.len() as u64 <= MAX_PREVIEW_BYTES) || bytes.is_err())
            .with_context(|| format!("the picture of {} stays over {} KB", def.name, MAX_PREVIEW_BYTES >> 10))??;
        out.push((preview_file(&def.id), bytes));
    }
    Ok(out)
}

/// A look with its defaults on a picture, or between two, with the time its preview starts and how long it plays.
fn scene(manifest: &Manifest, def: &EffectDef, assets: &[nuzky_engine::model::Asset]) -> Result<(Project, i64, i64)> {
    let mut project = Project::new("Preview");
    (project.canvas.width, project.canvas.height) = CANVAS;
    let look = Effect {
        plugin: manifest.id.clone(),
        effect: def.id.clone(),
        name: def.name.clone(),
        version: manifest.version.clone(),
        params: BTreeMap::new(),
    };
    project.apply(EditCmd::AddAssets { assets: assets.to_vec() })?;
    let mut clips = Vec::new();
    for asset in assets {
        let add = EditCmd::AddClip { asset_id: asset.id.clone(), start_us: None, track_id: None };
        clips.extend(project.apply(add)?.select);
    }
    if def.kind != EffectKind::Transition {
        project.apply(EditCmd::SetEffects { clip_id: clips[0].clone(), effects: vec![look] })?;
        return Ok((project, 0, LENGTH_US));
    }
    let transition = Transition { look: Some(look), ..Transition::new(TransitionKind::Dissolve, 1_000_000) };
    project.apply(EditCmd::SetTransition { clip_id: clips[1].clone(), transition: Some(transition) })?;
    let clip = &project.tracks[0].clips[1];
    let (start, end) = nuzky_engine::effects::transition_window(clip).context("the transition has no time")?;
    Ok((project, start - 100_000, end - start + 200_000))
}

/// Hills under an evening sky, or under a morning one, so a preview needs nobody's photo.
fn landscape(index: usize) -> Vec<u8> {
    let (w, h) = (CANVAS.0 as usize, CANVAS.1 as usize);
    let evening = index == 0;
    let (top, low, sun, near, far) = if evening {
        ([38.0, 44.0, 92.0], [255.0, 158.0, 94.0], [255.0, 236.0, 190.0], [24.0, 22.0, 40.0], [150.0, 84.0, 98.0])
    } else {
        ([72.0, 150.0, 214.0], [214.0, 236.0, 240.0], [255.0, 255.0, 246.0], [22.0, 74.0, 58.0], [132.0, 178.0, 176.0])
    };
    let centre = if evening { (0.68, 0.50) } else { (0.27, 0.24) };
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) };
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let away = ((u - centre.0) * w as f32 / h as f32).hypot(v - centre.1);
            let mut c = mix(top, low, (v / 0.68).clamp(0.0, 1.0).powf(1.3));
            c = mix(c, sun, (0.55 * (-away * 5.0).exp()).max(((0.075 - away) * 260.0).clamp(0.0, 1.0)));
            for ridge in 0..5 {
                let depth = ridge as f32 / 4.0;
                let phase = (index * 7 + ridge * 5) as f32;
                let wave = (u * (3.1 + depth * 2.3) + phase).sin() * 0.055
                    + (u * (8.3 - depth) + phase * 1.7).sin() * 0.022
                    + (u * 31.0 + phase * 2.9).sin() * 0.005 * (1.0 + depth);
                let edge = 0.52 + depth * 0.32 + wave;
                let under = ((v - edge) * h as f32).clamp(0.0, 1.0);
                let haze = mix(
                    mix(far, near, depth.powf(0.8)),
                    low,
                    (0.35 * (1.0 - depth)) * (1.0 - (v - edge) * 3.0).clamp(0.0, 1.0),
                );
                c = mix(c, haze, under);
            }
            out.extend(c.map(|v| v.round().clamp(0.0, 255.0) as u8));
            out.push(255);
        }
    }
    out
}

/// Checks every plugin of the gallery's repository at `repo` and returns its index.json, whose files Nuzky takes from
/// `commit`. A plugin whose files changed under the same version is refused, since projects remember the version.
pub fn index(repo: &Path, commit: &str) -> Result<String> {
    ensure!(
        commit.len() == 40 && commit.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
        "the commit must be its full 40 hex digits"
    );
    let before: Value = std::fs::read(repo.join("index.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let before = before["plugins"].as_array().cloned().unwrap_or_default();
    let mut folders: Vec<_> = std::fs::read_dir(repo.join("plugins"))
        .context("the repository has no plugins folder")?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    let mut plugins = Vec::new();
    for folder in folders {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let now = listed(&folder).with_context(|| format!("plugins/{name}"))?;
        let now = serde_json::to_value(now)?;
        let same = |was: &&Value| {
            was["manifest"]["id"] == now["manifest"]["id"] && was["manifest"]["version"] == now["manifest"]["version"]
        };
        if let Some(was) = before.iter().find(same) {
            ensure!(
                was["files"] == now["files"],
                "plugins/{name} changed but is still version {}; raise it in plugin.json",
                now["manifest"]["version"].as_str().unwrap_or_default()
            );
        }
        plugins.push(now);
    }
    let index = json!({"nuzkyGallery": 1, "commit": commit, "plugins": plugins});
    Ok(serde_json::to_string_pretty(&index)? + "\n")
}
