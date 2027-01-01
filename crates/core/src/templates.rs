//! Templates (`nuzky_mcp::templates`) with the pictures of their cards, drawn as the projects' posters are.

use std::path::PathBuf;

use anyhow::Result;
use base64::Engine;
use nuzky_engine::Project;
use nuzky_mcp::templates::{self, EmptyClip, TemplateInfo};
use serde::Serialize;

use crate::library::Library;

/// Keeps `project` as a template. Its card shows the video it was made from, a picture that stays on this computer.
pub fn save(
    library: &Library,
    project: Project,
    name: &str,
    empty: &[EmptyClip],
    replace: bool,
) -> Result<TemplateInfo> {
    let info = templates::save(&project, name, Some(empty), replace)?;
    if let Some(png) = library.picture_of(project) {
        nuzky_mcp::sounds::publish(&templates::poster_path(&info.id), |file| {
            Ok(std::io::Write::write_all(file, &png)?)
        })?;
    }
    Ok(info)
}

/// What a template's card shows.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplatePictures {
    /// Data URLs, in the order they play; none when it cannot be drawn.
    pub urls: Vec<String>,
    /// Drawn from the template itself, so each is to be seen whole, and not a picture of the video it was made from.
    pub drawn: bool,
}

/// The files of the pictures and whether they are drawn from the template itself, as for one from another person.
fn files(library: &Library, id: &str) -> Result<(Vec<PathBuf>, bool)> {
    let own = templates::poster_path(id);
    if own.is_file() {
        return Ok((vec![own], false));
    }
    let project = templates::project(templates::timeline(id)?)?;
    let version = format!("{} {}", own.display(), templates::info(id)?.modified_ms);
    Ok((crate::template_picture::files(library, &version, &project)?, true))
}

/// The picture of a template to show alone.
pub fn picture_file(library: &Library, id: &str) -> Result<Option<PathBuf>> {
    Ok(files(library, id)?.0.into_iter().next())
}

pub fn pictures(library: &Library, id: &str) -> Result<TemplatePictures> {
    let url = |kind: &str, bytes: &[u8]| {
        format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    };
    if let Some(jpg) = templates::built_in_poster(id) {
        return Ok(TemplatePictures { urls: vec![url("jpeg", jpg)], drawn: false });
    }
    let (files, drawn) = files(library, id)?;
    let urls = files.iter().map(|file| Ok(url("png", &std::fs::read(file)?))).collect::<Result<_>>()?;
    Ok(TemplatePictures { urls, drawn })
}

/// The first of `pictures`.
pub fn poster(library: &Library, id: &str) -> Result<Option<String>> {
    Ok(pictures(library, id)?.urls.into_iter().next())
}
