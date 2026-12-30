use anyhow::Result;
use nuzky_engine::Project;
use nuzky_engine::timelines::{Shown, TimelineInfo};
use serde::Serialize;

use crate::ProjectSession;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    // ts-rs warns that it ignores this; `SnapshotCanvas` in typescript.rs adds the safe area to the TypeScript type.
    #[serde(serialize_with = "snapshot_project")]
    pub project: Project,
    /// Every timeline of the project, in the user's order; the project's own tracks are the open one's.
    timelines: Vec<TimelineInfo>,
    /// What the undo, redo or restore that made this revision did to timelines other than the open one.
    shown: Option<Shown>,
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
    pub select: Vec<String>,
    /// Set when agents cannot attach to this project live; editing works without them.
    pub agent_bridge_error: Option<String>,
    /// Opened to look at only, because a newer Nuzky saved it with what this one does not know.
    read_only: bool,
    /// The person's other device that edits the project now; `read_only` too meanwhile.
    elsewhere: Option<String>,
    /// The media whose file is gone, by id, for the user to relink.
    missing: Vec<String>,
}

pub fn snapshot_project<S: serde::Serializer>(project: &Project, serializer: S) -> Result<S::Ok, S::Error> {
    // The clips transcript cuts keep would grow every snapshot; the Transcript reads the cuts from its view.
    // `Snapshot::timelines` lists the timelines; the clips of those not open would grow every snapshot too.
    let shown = Project { speech_cuts: Vec::new(), timelines: Vec::new(), ..project.clone() };
    let mut value = serde_json::to_value(&shown).map_err(serde::ser::Error::custom)?;
    value["canvas"]["safeArea"] =
        serde_json::to_value(project.canvas.safe_area()).map_err(serde::ser::Error::custom)?;
    value.serialize(serializer)
}

impl ProjectSession {
    pub fn snapshot(&self, mut select: Vec<String>, agent_bridge_error: Option<String>) -> Result<Snapshot> {
        let (state, can_undo, can_redo) = self.view()?;
        select.retain(|id| state.project.tracks.iter().any(|t| t.clips.iter().any(|c| c.id == *id)));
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
            read_only: state.read_only || state.elsewhere.is_some(),
            elsewhere: state.elsewhere,
            missing: crate::missing(&state.project),
            timelines: state.project.list_timelines(),
            shown: state.shown,
            project: state.project,
        })
    }
}
