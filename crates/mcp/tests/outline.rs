use std::path::{Path, PathBuf};
use std::sync::Arc;

use nuzky_engine::Project;
use nuzky_engine::edit::EditCmd;
use nuzky_mcp::{Access, Backend, Client};
use serde_json::{Value, json};

fn project(dir: &Path) -> PathBuf {
    let video = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sample/spotlight-effect.mp4");
    let mut project = Project::new("Set");
    let asset = nuzky_engine::media::probe(&video.canonicalize().unwrap(), "talk.mp4".into()).unwrap();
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

/// The panel's agent sees a set with its speaker in one call; any other client is told which job to wait for.
#[test]
#[ignore = "needs ffmpeg, a GPU and the person model from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn looking_at_a_set_waits_for_its_speaker_in_the_panel() {
    let dir = std::env::temp_dir().join(format!("nuzky-outline-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = project(&dir);
    let look = |backend: &Backend| backend.answer("inspect_frames", json!({"times_us": [1_500_000], "width": 320}));
    let text = |answer: &rmcp::model::CallToolResult| -> String {
        let value: Value = serde_json::to_value(answer).unwrap();
        value["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect()
    };
    let panel = Backend::open(&path, false, dir.join("panel")).unwrap().answering_jobs();
    let seen = look(&panel);
    assert_ne!(seen.is_error, Some(true), "{}", text(&seen));
    let host = Arc::clone(&Backend::open(&path, false, dir.join("client")).unwrap().host);
    let client = Backend::shared(host, &path, Client { id: "client".into(), access: Access::ReadOnly }).unwrap();
    let told = look(&client);
    assert!(text(&told).contains("MATTE_NOT_READY"), "{}", text(&told));
    client.close();
    std::fs::remove_dir_all(&dir).unwrap();
}
