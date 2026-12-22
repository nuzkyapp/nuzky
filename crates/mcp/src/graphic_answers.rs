//! Graphics in tool answers: what an agent asked for, not the scene Nuzky made of it, which is ten times as long and
//! would go again with every later request.

use nuzky_engine::Project;
use nuzky_engine::graphics::kit;
use serde_json::Value;

fn clips_of(value: &mut Value) -> impl Iterator<Item = &mut Value> {
    value.as_array_mut().into_iter().flatten().filter(|clip| clip["content"]["type"] == "graphic")
}

/// Graphics in the `tracks` of a state as they were asked for, with their times where their words play now.
pub(crate) fn as_asked(tracks: &mut Value, project: &Project) {
    let clips = || project.tracks.iter().flat_map(|track| &track.clips);
    for track in tracks.as_array_mut().into_iter().flatten() {
        for clip in clips_of(&mut track["clips"]) {
            let Some(asked) = clips().find(|c| clip["id"] == c.id.as_str()).and_then(|c| kit::told(project, c)) else {
                continue;
            };
            if let Some(content) = clip["content"].as_object_mut() {
                content.insert("scene".into(), asked);
                content.retain(|key, _| !matches!(key.as_str(), "cues" | "sceneUs" | "offsetUs"));
            }
        }
    }
}

/// The graphics an edit changed without their scenes, which the agent has just sent: where each is and for how long.
pub(crate) fn without_scenes(clips: &mut Value) {
    for clip in clips_of(clips) {
        if let Some(content) = clip["content"].as_object_mut() {
            content.retain(|key, _| key == "type");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::EditCmd;
    use serde_json::json;

    #[test]
    fn an_agent_reads_back_what_it_asked_for() {
        let mut project = Project::new("p");
        let scene = json!({"kind": "number", "value": 12, "title": "Months", "color": "#1F4D3A"});
        let add = EditCmd::AddGraphic {
            start_us: 1_000_000,
            duration_us: None,
            scene,
            values: None,
            cues: None,
            transform: None,
        };
        project.apply(add).unwrap();
        let mut tracks = serde_json::to_value(&project.tracks).unwrap();
        as_asked(&mut tracks, &project);
        let clip = &tracks.as_array().unwrap().last().unwrap()["clips"][0];
        assert_eq!(clip["content"]["scene"]["title"], "Months");
        assert!(clip["content"]["scene"].get("root").is_none(), "{clip}");
        let mut clips = json!([clip]);
        without_scenes(&mut clips);
        assert_eq!(clips[0]["content"], json!({"type": "graphic"}));
    }
}
