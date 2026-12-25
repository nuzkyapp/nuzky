use super::*;

/// Whether the leftover checkpoint at `path` holds `project` as it is, so either answer to it would change nothing.
pub(crate) fn is_unchanged(path: &Path, project: &Project, migrations: &[Migration]) -> bool {
    let checkpoint: Option<Value> = fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    checkpoint
        .and_then(|mut checkpoint| format::read_value_with(checkpoint["project"].take(), migrations).ok())
        .is_some_and(|opened| !opened.newer() && opened.project.same_as(project))
}

impl ProjectSession {
    pub fn resolve_recovery(&self, action: RecoveryAction) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        inner.writable()?;
        ensure!(inner.run.is_none(), "RUN_BUSY: end the open run before recovery");
        let path = inner.recovery.as_ref().context("NO_RECOVERY: no leftover checkpoint")?.clone();
        if matches!(action, RecoveryAction::Restore) {
            let checkpoint: Value = serde_json::from_slice(&fs::read(&path).context("Reading recovery checkpoint")?)
                .context("Parsing recovery checkpoint")?;
            let checkpoint = format::read_value_with(checkpoint["project"].clone(), inner.migrations)
                .context("Parsing recovery checkpoint")?;
            if checkpoint.newer() {
                bail!(
                    "NEWER_PROJECT: the unfinished AI edit was saved by a newer Nuzky with what this one doesn't know, which restoring it here would lose. Keep the project as it is, or update Nuzky to restore it."
                );
            }
            network::check(&checkpoint.project)?;
            inner.record();
            let revision = inner.editor.revision;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                inner.editor.replace_project_checked(checkpoint.project, None, validate)
            }))
            .map_err(|_| {
                anyhow::anyhow!("EDIT_REJECTED: engine failed while restoring the checkpoint; project unchanged")
            })??;
            if inner.editor.revision != revision {
                inner.changed(Origin::Recovery);
                inner.editor.name_step("Restore previous version");
                inner.history.tip = Some(Tip::user("Restore previous version"));
                inner.record();
            }
        }
        inner.flush()?;
        fs::remove_file(&path).context("Removing recovery checkpoint")?;
        inner.recovery = None;
        Ok(inner.stamp())
    }
}
