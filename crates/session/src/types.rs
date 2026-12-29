use std::path::PathBuf;

use nuzky_engine::{Project, edit::EditOutcome, model::Clip, timelines::Shown};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    ReadOnly,
    Write,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndAction {
    Keep,
    Discard,
}

#[derive(Clone, Copy, Debug)]
pub enum RecoveryAction {
    Keep,
    Restore,
}

#[derive(Clone, Debug, Serialize)]
pub struct Stamp {
    pub revision: u64,
    pub session_epoch: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunInfo {
    pub run_id: String,
    pub label: String,
    /// The name the agent's MCP client gave when it connected, such as `claude-code`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionState {
    pub project: Project,
    pub speech_layout_key: String,
    #[serde(flatten)]
    pub stamp: Stamp,
    pub open_run: Option<RunInfo>,
    pub recovery_checkpoint: Option<PathBuf>,
    pub selection: Vec<String>,
    pub playhead_us: i64,
    /// What the undo, redo or restore that made this revision did to timelines other than the open one.
    #[serde(skip)]
    pub shown: Option<Shown>,
    pub undo_run_id: Option<String>,
    pub read_only: bool,
    /// The person's other device that edits the project now, which this one only shows meanwhile.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elsewhere: Option<String>,
}

impl SessionState {
    /// For edits worked out from this state, on the timeline it had open: they apply while nothing changed since, also
    /// after the user went to look at another timeline.
    pub fn unchanged(&self) -> Expect {
        Expect { revision: Some(self.stamp.revision), ..self.same_timeline() }
    }

    /// For edits timed by the speech of this state's open timeline: they apply while it plays the same.
    pub fn same_speech(&self) -> Expect {
        Expect { speech_layout_key: Some(self.speech_layout_key.clone()), ..self.same_timeline() }
    }

    /// For edits meant for this state's open timeline, wherever the user is by then.
    pub fn same_timeline(&self) -> Expect {
        Expect { timeline: Some(self.project.open_timeline().0.to_owned()), ..Expect::default() }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ClipChange {
    pub track_id: String,
    #[serde(flatten)]
    pub clip: Clip,
}

#[derive(Clone, Debug, Serialize)]
pub struct EditResult {
    #[serde(flatten)]
    pub stamp: Stamp,
    #[serde(flatten)]
    pub outcome: EditOutcome,
    pub changed: Vec<String>,
    /// Actual positions after magnetic packing, for created and changed clips.
    pub clips: Vec<ClipChange>,
    /// What an agent's batch left wrong in each graphic it added or changed; empty outside a run.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub graphics: Vec<GraphicFindings>,
    /// What `apply_prepared` was asked to tell of the batch.
    #[serde(skip)]
    pub told: serde_json::Value,
}

/// Tells the agent that sent a batch what it did, from the project before and after it.
pub type Tell<'a> = &'a dyn Fn(&Project, &Project, &EditOutcome) -> serde_json::Value;

#[derive(Clone, Debug, Serialize)]
pub struct GraphicFindings {
    pub clip_id: String,
    pub findings: Vec<nuzky_engine::graphics::check::Finding>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunResult {
    #[serde(flatten)]
    pub stamp: Stamp,
    pub run_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expect {
    pub revision: Option<u64>,
    pub speech_layout_key: Option<String>,
    /// The timeline the edits are for, by id, when it may not be the open one; that one stays open.
    pub timeline: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    User,
    /// The user went to another timeline; nothing on any of them changed.
    Opened,
    Run {
        run_id: String,
        label: String,
    },
    Undo,
    Redo,
    Recovery,
    /// A version from the history, through `undo_to`.
    Restore,
    /// The person's other device changed the project, or took it over or gave it back.
    Elsewhere,
}

#[derive(Clone, Debug)]
pub enum SessionEvent {
    Job {
        id: String,
        kind: &'static str,
        status: &'static str,
        progress: f32,
        error: Option<String>,
    },
    TranscriptsChanged,
    Changed {
        revision: u64,
        origin: Origin,
    },
    Run(Option<RunInfo>),
    /// The agent that owns the open run called this tool, so the editor's pointer goes where that work happens.
    Tool {
        name: String,
    },
    /// What the run that is ending changed, sent just before `Run(None)`, and again for the runs left in a step once
    /// the agent took back the last of them.
    RunSummary {
        run_id: String,
        changes: Vec<crate::summary::RunChange>,
        /// The first run of the undo step it is part of, itself unless it joined an earlier run for the same message:
        /// `changes` count from there.
        step: String,
        /// The project differs from what it was before that step, so there is something to undo.
        changed: bool,
    },
    Saved {
        revision: u64,
        error: Option<String>,
    },
}
