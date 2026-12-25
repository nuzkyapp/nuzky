//! Media on another computer. Windows connects to `\\server` as soon as it looks at a path there and tells that server
//! who asks, so a project waits for the user's word before anything looks at its media on a server they never allowed.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use nuzky_engine::{Project, model::Asset};
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
struct Allowed {
    servers: BTreeSet<String>,
}

fn file() -> PathBuf {
    crate::store::data_dir().join("network-servers.json")
}

fn allowed(file: &Path) -> Result<BTreeSet<String>> {
    Ok(crate::read_settings::<Allowed>(file, "The servers Nuzky may connect to")?.servers)
}

/// The server a Windows path is on, such as `\\nas`, or the whole path when it names neither a drive nor a server for
/// certain: Windows follows `..` out of a drive or a server in `//?/C:/../UNC/server`, though not in `\\?\`.
fn server(raw: &str) -> Option<String> {
    let path = raw.replace('/', r"\").to_lowercase();
    let device = path.starts_with(r"\\?\") || path.starts_with(r"\\.\");
    if device && (!raw.starts_with(r"\\?\") || path.split('\\').any(|part| part == "..")) {
        return Some(path);
    }
    let plain = path.strip_prefix(r"\\?\");
    if let [letter, b':', ..] = plain.unwrap_or(&path).as_bytes()
        && letter.is_ascii_alphabetic()
    {
        return None;
    }
    let rest = plain.map_or_else(|| path.strip_prefix(r"\\"), |plain| plain.strip_prefix(r"unc\"));
    let name = rest.and_then(|rest| rest.split('\\').next()).filter(|name| !name.is_empty());
    Some(name.map_or_else(|| path.clone(), |name| format!(r"\\{name}")))
}

fn waiting_in(assets: &[Asset], file: &Path) -> Vec<String> {
    let mut servers: BTreeSet<String> = assets.iter().filter_map(|asset| server(&asset.path)).collect();
    if !servers.is_empty() {
        let mut allowed = allowed(file).inspect_err(|error| log::error!("{error:#}")).unwrap_or_default();
        // Nuzky's own folder may be on a server too, with the media it makes.
        allowed.extend(server(&file.to_string_lossy()));
        servers.retain(|server| !allowed.contains(server));
    }
    servers.into_iter().collect()
}

/// Only Windows connects by looking at a path.
fn waiting_for(assets: &[Asset]) -> Vec<String> {
    if cfg!(windows) { waiting_in(assets, &file()) } else { Vec::new() }
}

/// The servers `project` has media on that the user has not allowed yet.
pub fn waiting(project: &Project) -> Vec<String> {
    waiting_for(&project.assets)
}

/// Fails before anything looks at the media of a project that waits for the user's word.
pub fn check(project: &Project) -> Result<()> {
    let servers = waiting(project);
    ensure!(
        servers.is_empty(),
        "NETWORK_MEDIA: This project uses media on {}. Open it from Projects in the Nuzky app, which asks first whether to connect.",
        servers.join(", ")
    );
    Ok(())
}

/// Keeps that the user allows `servers`, for every project.
pub fn allow(servers: Vec<String>) -> Result<()> {
    allow_in(servers, &file())
}

/// Keeps the servers of media the user picked from their own files as allowed, so their own project is not refused.
pub fn allow_picked(assets: &[Asset]) -> Result<()> {
    match waiting_for(assets) {
        servers if servers.is_empty() => Ok(()),
        servers => allow(servers),
    }
}

fn allow_in(servers: Vec<String>, file: &Path) -> Result<()> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap();
    let mut kept = allowed(file)?;
    kept.extend(servers);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::write_json_atomic(file, &Allowed { servers: kept })
        .context("STORE_WRITE_FAILED: cannot keep which servers Nuzky may connect to")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_waits_for_each_server_until_the_user_allows_it() {
        for (path, on) in [
            (r"C:\Videos\a.mp4", None),
            (r"\\?\c:\Videos\a.mp4", None),
            ("d:/Videos/a.mp4", None),
            (r"\\NAS\share\a.mp4", Some(r"\\nas")),
            ("//nas/share/a.mp4", Some(r"\\nas")),
            (r"\\?\UNC\nas\share\a.mp4", Some(r"\\nas")),
            ("//?/UNC/nas/share/a.mp4", Some(r"\\?\unc\nas\share\a.mp4")),
            ("//?/C:/../UNC/evil/a.mp4", Some(r"\\?\c:\..\unc\evil\a.mp4")),
            (r"\\?\UNC\nas\..\evil\a.mp4", Some(r"\\?\unc\nas\..\evil\a.mp4")),
            (r"\\evil.example@SSL@8443\share\a.mp4", Some(r"\\evil.example@ssl@8443")),
            (r"\\?\GLOBALROOT\Device\Mup\nas\a.mp4", Some(r"\\?\globalroot\device\mup\nas\a.mp4")),
        ] {
            assert_eq!(server(path).as_deref(), on, "{path}");
        }

        let dir = std::env::temp_dir().join(format!("nuzky-network-{}", nuzky_engine::edit::new_id()));
        let file = dir.join("network-servers.json");
        let mut project = Project::new("From somebody else");
        for (id, path) in [("a", r"\\nas\share\a.mp4"), ("b", r"\\NAS\share\b.mp4"), ("c", r"\\other\c.mp4")] {
            project.assets.push(Asset { id: id.into(), path: path.into(), ..Asset::default() });
        }
        assert_eq!(waiting_in(&project.assets, &file), [r"\\nas", r"\\other"]);
        allow_in(vec![r"\\nas".into()], &file).unwrap();
        assert_eq!(waiting_in(&project.assets, &file), [r"\\other"]);
        allow_in(vec![r"\\other".into()], &file).unwrap();
        assert!(waiting_in(&project.assets, &file).is_empty(), "the first server stays allowed");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn opening_a_project_with_media_on_a_server_nobody_allowed_is_refused() {
        let dir = std::env::temp_dir().join(format!("nuzky-network-{}", nuzky_engine::edit::new_id()));
        let path = dir.join("p.nuzky");
        let mut project = Project::new("From somebody else");
        let media = r"\\nuzky-test.invalid\share\a.mp4";
        project.assets.push(Asset { id: "a".into(), path: media.into(), width: 16, height: 16, ..Asset::default() });
        crate::store::create(&path, &project).unwrap();
        for mode in [crate::Mode::Write, crate::Mode::ReadOnly] {
            let error = crate::ProjectSession::open(&path, mode, None).err().unwrap().to_string();
            assert!(error.starts_with(r"NETWORK_MEDIA: This project uses media on \\nuzky-test.invalid"), "{error}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
