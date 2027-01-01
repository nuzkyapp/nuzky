//! A project the same person edits on another of their devices meanwhile (`nuzky_core::nearby`): the open one follows
//! what comes from there and takes no edits of its own until it is taken back.

use std::panic::{AssertUnwindSafe, catch_unwind};

use anyhow::{Result, ensure};
use nuzky_engine::Project;

use crate::history::Tip;
use crate::{Expect, Origin, ProjectSession, Stamp, validate};

/// What comes from the other device while it edits is one undo step.
const STEP: &str = "nearby";

impl ProjectSession {
    /// Leaves the project to the device called `device`: edits here are refused until `None` takes it back. Refuses
    /// while an AI run is open or a leftover edit waits for an answer.
    pub fn lend(&self, device: Option<&str>) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        inner.expire()?;
        inner.writable()?;
        if inner.elsewhere.as_deref() == device {
            return Ok(inner.stamp());
        }
        if device.is_some() {
            ensure!(inner.run.is_none(), "RUN_ACTIVE: stop the open run before editing");
            inner.recovered()?;
        }
        inner.record();
        inner.editor.seal();
        inner.elsewhere = device.map(str::to_owned);
        inner.changed(Origin::Elsewhere);
        inner.flush()?;
        Ok(inner.stamp())
    }

    /// The device that edits the project now, when it is not this one.
    pub fn lent_to(&self) -> Option<String> {
        self.inner.lock().unwrap().elsewhere.clone()
    }

    /// Puts the project as the other device has it in place of this one, as one undo step called `label`. The project as
    /// it was here stays a version. The person may have moved the video to a team or out of one there, which goes with it.
    pub fn follow(&self, mut project: Project, label: &str, expect: Expect) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        inner.expire()?;
        inner.writable()?;
        ensure!(inner.run.is_none(), "RUN_ACTIVE: stop the open run before editing");
        inner.recovered()?;
        inner.check_expect(&expect)?;
        crate::network::check(&project)?;
        let continues = inner.editor.coalescing() == Some(STEP);
        if !continues {
            inner.record();
        }
        let shown = project.show_change(&inner.editor.project);
        let team = project.team.clone();
        let revision = inner.editor.revision;
        catch_unwind(AssertUnwindSafe(|| inner.editor.replace_project_checked(project, Some(STEP.into()), validate)))
            .map_err(|_| anyhow::anyhow!("EDIT_REJECTED: the project from the other device could not be read"))??;
        if inner.editor.revision != revision {
            inner.shown = Some((inner.editor.revision, shown));
            if !continues {
                inner.editor.name_step(label);
            }
            inner.history.tip = Some(Tip::user(label));
            inner.changed(Origin::Elsewhere);
            if inner.elsewhere.is_none() {
                inner.record();
                inner.editor.seal();
            }
        }
        if inner.editor.set_team(team) {
            inner.changed(Origin::Elsewhere);
        }
        inner.flush()?;
        Ok(inner.stamp())
    }
}
