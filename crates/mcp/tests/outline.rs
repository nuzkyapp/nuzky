use std::path::{Path, PathBuf};

use nuzky_engine::Project;
use nuzky_engine::edit::EditCmd;
use nuzky_mcp::Backend;
use serde_json::json;

fn project(dir: &Path) -> PathBuf {
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sample/spotlight-effect.mp4");
    let mut project = Project::new("Set");
    let asset = nuzky_engine::media::probe(&dunce::canonicalize(video).unwrap(), "talk.mp4".into()).unwrap();
    let id = asset.id.clone();
    project.assets.push(asset);
    let clip = json!({"type": "addClip", "assetId": id, "startUs": 0, "sourceInUs": 0, "durationUs": 3_000_000});
    project.apply(serde_json::from_value::<EditCmd>(clip).unwrap()).unwrap();
    let scene = json!({"kind": "title", "title": "On the wall", "look": "studio"});
    let graphic = json!({"type": "addGraphic", "startUs": 0, "durationUs": 2_500_000, "scene": scene});
    project.apply(serde_json::from_value::<EditCmd>(graphic).unwrap()).unwrap();
    let path = dir.join("set.nuzky");
    std::fs::write(&path, serde_json::to_vec(&project).unwrap()).unwrap();
    path
}

/// An agent sees a set with its speaker on the first call, without being sent to wait for a job.
#[test]
#[ignore = "needs ffmpeg, a GPU and the person model from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn looking_at_a_set_waits_for_its_speaker() {
    let dir = std::env::temp_dir().join(format!("nuzky-outline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let agent = Backend::open(&project(&dir), false, dir.join("cache")).unwrap();
    let seen = agent.answer("inspect_frames", json!({"times_us": [1_500_000], "width": 320}));
    assert_ne!(seen.is_error, Some(true), "{seen:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}
