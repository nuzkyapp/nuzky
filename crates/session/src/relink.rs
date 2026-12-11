use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow, ensure};
use nuzky_engine::{Project, edit::EditCmd, media::probe, model::Asset};

/// The media whose file is gone, by id.
pub fn missing(project: &Project) -> Vec<String> {
    project.assets.iter().filter(|a| !Path::new(&a.path).is_file()).map(|a| a.id.clone()).collect()
}

/// The media for `RelinkAssets`: `asset_id`, whose file must be missing, read from `path`, then every other missing
/// media of the project found where it moved too: under the folder that took the place of its old one, as when a folder
/// on the way was renamed, or else beside `path` by its file's name when no other media of the project has that name.
/// Found files that do not fit their clips stay missing.
pub fn relink(project: &Project, asset_id: &str, path: &Path) -> Result<Vec<Asset>> {
    crate::local_media_path(&path.to_string_lossy())?;
    let old = project.asset(asset_id).ok_or_else(|| anyhow!("Unknown media"))?;
    ensure!(!Path::new(&old.path).is_file(), "{} is not missing", old.name);
    let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy());
    ensure!(path.is_file(), "{name} is not a file");
    let picked =
        probe(path, asset_id.into()).map_err(|_| anyhow!("{name} is not a video, sound or picture Nuzky can open"))?;
    let mut trial = project.clone();
    trial.apply(EditCmd::RelinkAssets { assets: vec![picked.clone()] })?;
    let moved = moved_folder(Path::new(&old.path), Path::new(&picked.path));
    let beside = Path::new(&picked.path).parent().map(Path::to_path_buf);
    let mut assets = vec![picked];
    for other in project.assets.iter().filter(|a| a.id != asset_id && !Path::new(&a.path).is_file()) {
        let gone = Path::new(&other.path);
        let name_of = |path: &str| Path::new(path).file_name().map(|n| n.to_string_lossy().to_lowercase());
        let alone = project.assets.iter().all(|a| a.path == other.path || name_of(&a.path) != name_of(&other.path));
        let under_moved = moved.as_ref().and_then(|(from, to)| Some(to.join(gone.strip_prefix(from).ok()?)));
        let next_to_picked = beside.as_ref().zip(gone.file_name()).filter(|_| alone).map(|(dir, file)| dir.join(file));
        for candidate in [under_moved, next_to_picked].into_iter().flatten().filter(|p| p.is_file()) {
            let Ok(found) = probe(&candidate, other.id.clone()) else { continue };
            if trial.apply(EditCmd::RelinkAssets { assets: vec![found.clone()] }).is_ok() {
                assets.push(found);
                break;
            }
        }
    }
    Ok(assets)
}

/// The folder on the way to `old` that `new` names differently, and what took its place, when the two paths end the
/// same after it. None when the file itself has another name.
fn moved_folder(old: &Path, new: &Path) -> Option<(PathBuf, PathBuf)> {
    let (mut from, mut to) = (old, new);
    while let (Some(a), Some(b)) = (from.file_name(), to.file_name())
        && a == b
    {
        (from, to) = (from.parent()?, to.parent()?);
    }
    (from != old).then(|| (from.to_path_buf(), to.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use nuzky_engine::model::AssetKind;

    use super::*;

    /// A silent mono WAV of `seconds`.
    fn wav(path: &Path, seconds: u32) {
        let data = seconds * 48_000 * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend([48_000u32, 96_000].iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend(b"data");
        bytes.extend(data.to_le_bytes());
        bytes.resize(bytes.len() + data as usize, 0);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn sound(id: &str, path: &Path) -> Asset {
        Asset {
            id: id.into(),
            name: path.file_name().unwrap().to_string_lossy().into(),
            path: path.to_string_lossy().into(),
            kind: AssetKind::Audio,
            duration_us: 2_000_000,
            width: 0,
            height: 0,
            fps: 0.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        }
    }

    #[test]
    fn a_renamed_folder_is_found_for_the_other_missing_media_that_fit() {
        let dir =
            dunce::canonicalize(std::env::temp_dir()).unwrap().join(format!("nuzky-relink-{}", std::process::id()));
        let (old, new) = (dir.join("Trip"), dir.join("Trip 2024"));
        let mut project = Project::new("trip");
        let assets = ["day 1/a.wav", "day 2/b.wav", "day 2/short.wav", "elsewhere.wav", "day 3/a.wav"];
        let assets: Vec<_> = assets.iter().map(|f| sound(f, &old.join(f))).collect();
        project.apply(EditCmd::AddAssets { assets: assets.clone() }).unwrap();
        for asset in &assets {
            project.apply(EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some(0), track_id: None }).unwrap();
        }
        wav(&new.join("day 1/a.wav"), 2);
        wav(&new.join("day 2/b.wav"), 3);
        wav(&new.join("day 2/short.wav"), 1);
        wav(&new.join("day 1/elsewhere.wav"), 2);

        let found = relink(&project, "day 1/a.wav", &new.join("day 1/a.wav")).unwrap();
        let ids: Vec<_> = found.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(
            ids,
            ["day 1/a.wav", "day 2/b.wav", "elsewhere.wav"],
            "short.wav is shorter than its clip, and a.wav of day 3 is not guessed from a.wav of day 1"
        );
        assert_eq!(Path::new(&found[1].path), new.join("day 2/b.wav"));
        assert_eq!(found[1].duration_us, 3_000_000);
        assert_eq!(Path::new(&found[2].path), new.join("day 1/elsewhere.wav"));
        project.apply(EditCmd::RelinkAssets { assets: found }).unwrap();
        crate::validate(&project).unwrap();

        let short = relink(&project, "day 2/short.wav", &new.join("day 2/short.wav")).unwrap_err();
        assert_eq!(short.to_string(), "short.wav is 1.0 s and the clips of short.wav need 2.0 s of it");
        let linked = relink(&project, "day 2/b.wav", &new.join("day 2/b.wav")).unwrap_err();
        assert_eq!(linked.to_string(), "b.wav is not missing");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_renamed_folder_is_where_the_paths_start_to_differ() {
        let (from, to) = moved_folder(Path::new("/m/Trip/day 1/a.mp4"), Path::new("/m/Trip 2024/day 1/a.mp4")).unwrap();
        assert_eq!((from.as_path(), to.as_path()), (Path::new("/m/Trip"), Path::new("/m/Trip 2024")));
        assert_eq!(moved_folder(Path::new("/m/a.mp4"), Path::new("/m/b.mp4")), None);
    }
}
