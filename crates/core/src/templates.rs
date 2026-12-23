//! Templates (`nuzky_mcp::templates`) with the pictures of their cards, drawn as the projects' posters are.

use anyhow::Result;
use base64::Engine;
use nuzky_engine::Project;
use nuzky_mcp::templates::{self, EmptyClip, TemplateInfo};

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

/// The picture on a template's card as a data URL: the one kept with it, else the template itself with its shots empty,
/// as for one from another computer.
pub fn poster(library: &Library, id: &str) -> Result<Option<String>> {
    let url = |kind: &str, bytes: &[u8]| {
        format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
    };
    if let Some(jpg) = templates::built_in_poster(id) {
        return Ok(Some(url("jpeg", jpg)));
    }
    let path = templates::poster_path(id);
    if let Ok(png) = std::fs::read(&path) {
        return Ok(Some(url("png", &png)));
    }
    let Some(png) = library.picture_of(templates::project(templates::timeline(id)?)?) else { return Ok(None) };
    nuzky_mcp::sounds::publish(&path, |file| Ok(std::io::Write::write_all(file, &png)?))?;
    Ok(Some(url("png", &png)))
}
