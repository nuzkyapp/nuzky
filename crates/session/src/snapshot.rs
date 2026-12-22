use anyhow::Result;
use nuzky_engine::Project;
use serde::Serialize;

use crate::ProjectSession;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    // ts-rs warns that it ignores this; `SnapshotCanvas` in typescript.rs adds the safe area to the TypeScript type.
    #[serde(serialize_with = "snapshot_project")]
    pub project: Project,
    revision: u64,
    session_epoch: String,
    /// Label of the AI run editing the project.
    open_run_label: Option<String>,
    /// The MCP client name of the agent editing the project, when it gave one.
    open_run_agent: Option<String>,
    recovery: bool,
    can_undo: bool,
    can_redo: bool,
    /// The first AI run of the step Undo would take back, when a run made it.
    undo_run: Option<String>,
    /// The first AI run of the step Redo would make again, when a run made it.
    redo_run: Option<String>,
    path: String,
    select: Vec<String>,
    /// Set when agents cannot attach to this project live; editing works without them.
    pub agent_bridge_error: Option<String>,
    /// Opened to look at only, because a newer Nuzky saved it with what this one does not know.
    read_only: bool,
    /// The media whose file is gone, by id, for the user to relink.
    missing: Vec<String>,
}

pub fn snapshot_project<S: serde::Serializer>(project: &Project, serializer: S) -> Result<S::Ok, S::Error> {
    let mut value = serde_json::to_value(project).map_err(serde::ser::Error::custom)?;
    value["canvas"]["safeArea"] =
        serde_json::to_value(project.canvas.safe_area()).map_err(serde::ser::Error::custom)?;
    // The clips transcript cuts keep would grow every snapshot; the Transcript reads the cuts from its view.
    if let Some(object) = value.as_object_mut() {
        object.remove("speechCuts");
    }
    value.serialize(serializer)
}

impl ProjectSession {
    pub fn snapshot(&self, select: Vec<String>, agent_bridge_error: Option<String>) -> Result<Snapshot> {
        let (state, can_undo, can_redo) = self.view()?;
        Ok(Snapshot {
            revision: state.stamp.revision,
            session_epoch: state.stamp.session_epoch,
            open_run_agent: state.open_run.as_ref().and_then(|run| run.agent.clone()),
            open_run_label: state.open_run.map(|run| run.label),
            // A project open to look at keeps its checkpoint for a Nuzky that can save it.
            recovery: state.recovery_checkpoint.is_some() && !state.read_only,
            can_undo,
            can_redo,
            undo_run: self.next_run(false),
            redo_run: self.next_run(true),
            path: self.path().to_string_lossy().into_owned(),
            select,
            agent_bridge_error,
            read_only: state.read_only,
            missing: crate::missing(&state.project),
            project: state.project,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn snapshot_canvas_exposes_safe_area_without_changing_saved_project() {
        #[derive(serde::Serialize)]
        struct View<'a> {
            #[serde(serialize_with = "super::snapshot_project")]
            project: &'a nuzky_engine::Project,
        }
        let mut project = nuzky_engine::Project::new("test");
        project.canvas.width = 1080;
        project.canvas.height = 1920;
        let snapshot = serde_json::to_value(View { project: &project }).unwrap();
        assert_eq!(
            snapshot["project"]["canvas"]["safeArea"],
            serde_json::json!({"left":60.0,"top":250.0,"right":900.0,"bottom":1420.0})
        );
        assert!(serde_json::to_value(&project).unwrap()["canvas"].get("safeArea").is_none());
        project.canvas.height = 1080;
        assert!(serde_json::to_value(View { project: &project }).unwrap()["project"]["canvas"]["safeArea"].is_null());
        let limits = serde_json::to_value(*nuzky_engine::edit::LIMITS).unwrap();
        assert_eq!(limits["maxTransitionUs"], 2_000_000);
        assert_eq!(limits["maxSpeed"], 10.0);
    }
}
