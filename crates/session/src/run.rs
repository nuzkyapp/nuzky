use serde::Serialize;

use nuzky_engine::model::ClipContent;

use super::*;

#[derive(Serialize)]
struct Checkpoint<'a> {
    run_id: &'a str,
    label: &'a str,
    session_epoch: &'a str,
    revision: u64,
    project: &'a Project,
}

pub(crate) struct Run {
    pub(crate) info: RunInfo,
    touched: Instant,
    ending: Option<EndAction>,
    /// The project when the run began, to tell the user what it changed.
    before: Project,
    /// The user's message the run answers, for an agent of the AI panel.
    pub(crate) message: Option<Message>,
    awake: Option<Box<dyn Send>>,
}

/// A message to the AI panel's agent: the conversation it belongs to and its number. For an agent outside the panel, whose
/// messages nobody counts, the run its changes began with, and no number.
#[derive(Clone, PartialEq)]
pub(crate) struct Message {
    conversation: String,
    number: Option<u64>,
}

/// What a run shares its undo step with.
enum Answers<'a> {
    /// The runs of this conversation for the message now, or for the one this version was made for.
    Message(&'a str, Option<u64>),
    /// This run and those that joined it.
    Run(Option<&'a str>),
}

/// The runs that answered one message, joined into the newest undo step.
pub(crate) struct Answer {
    message: Message,
    /// The run whose key the undo step keeps.
    first: String,
    before: Project,
    /// The runs joined to it, each with the project it began from.
    joined: Vec<(String, Project)>,
}

fn run_key(id: &str) -> String {
    format!("run:{id}")
}

impl ProjectSession {
    pub(crate) fn register_job<T>(&self, run: Option<&str>, register: impl FnOnce() -> Result<T>) -> Result<T> {
        let inner = self.inner.lock().unwrap();
        if let Some(run) = run {
            inner.owns_run(run)?;
        }
        register()
    }

    pub fn check_run(&self, run_id: &str) -> Result<()> {
        self.inner.lock().unwrap().owns_run(run_id)
    }

    /// Whether the open run belongs to a message before the user's last one, whose changes are an undo step of their own.
    pub fn run_of_an_earlier_message(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        let of = inner.run.as_ref().and_then(|run| run.message.as_ref());
        of.and_then(|message| message.number).is_some_and(|number| number < inner.message)
    }

    /// Whether the user stopped the run.
    pub fn run_stopped(&self, run_id: &str) -> bool {
        self.inner.lock().unwrap().stopped_runs.contains(run_id)
    }

    /// A call from the client that owns the open run postpones its idle auto-keep. `tool`: the tool it calls, which
    /// the editor is told; none while it only waits for a job.
    pub fn touch_run(&self, tool: Option<&str>, owns: impl FnOnce(&str) -> bool) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        if inner.run.as_ref().is_some_and(|run| owns(&run.info.run_id)) {
            inner.touch()?;
            if let Some(name) = tool {
                inner.emit(SessionEvent::Tool { name: name.to_owned() });
            }
        }
        Ok(())
    }

    pub fn begin_run(&self, label: String) -> Result<RunResult> {
        self.begin_run_as(label, None)
    }

    /// `agent`: the name of the agent's MCP client, which the editor shows on the agent's pointer.
    pub fn begin_run_as(&self, label: String, agent: Option<String>) -> Result<RunResult> {
        self.begin(label, agent, None)
    }

    /// A run of an agent outside the panel, one undo step with the run `first` and those that joined it, unless
    /// something came between them; without one it is the first itself.
    pub fn begin_run_after(&self, label: String, first: Option<&str>) -> Result<RunResult> {
        self.begin(label, None, Some(Answers::Run(first)))
    }

    /// A run of the AI panel's agent in `conversation`. All it keeps for one message of the user is one undo step,
    /// however many runs it takes, unless the user edits between them.
    pub fn begin_panel_run(&self, label: String, agent: Option<String>, conversation: &str) -> Result<RunResult> {
        self.begin(label, agent, Some(Answers::Message(conversation, None)))
    }

    /// A run of the AI panel that puts in `version`, which `keep_beside` kept. It belongs to the message the version was
    /// made for, however many came since, so undoing it takes back nothing of a later one.
    pub fn begin_version_run(&self, label: String, conversation: &str, version: u64) -> Result<RunResult> {
        self.begin(label, None, Some(Answers::Message(conversation, Some(version))))
    }

    /// The user sent the AI panel's agent a message: what it changes from now on is an undo step of its own.
    pub fn new_message(&self) {
        self.inner.lock().unwrap().message += 1;
    }

    fn begin(&self, label: String, agent: Option<String>, answers: Option<Answers>) -> Result<RunResult> {
        let awake = self.awake();
        let mut inner = self.inner.lock().unwrap();
        inner.expire()?;
        inner.writable()?;
        inner.here()?;
        ensure!(inner.run.is_none(), "RUN_BUSY: a run is already open");
        inner.recovered()?;
        let run_id = new_id();
        inner.record();
        inner.editor.seal();
        // The project file must hold the user's debounced edits before "keep" can mean it.
        inner.flush()?;
        let checkpoint = Checkpoint {
            run_id: &run_id,
            label: &label,
            session_epoch: &inner.epoch,
            revision: inner.editor.revision,
            project: &inner.editor.project,
        };
        inner
            .writer
            .as_ref()
            .context("READ_ONLY: no writer")?
            .checkpoint(serde_json::to_value(checkpoint).context("Serializing checkpoint")?)?;
        let info = RunInfo { run_id: run_id.clone(), label, agent };
        let before = inner.editor.project.clone();
        let message = answers.map(|answers| {
            let (id, version) = match answers {
                Answers::Message(id, version) => (id, version),
                Answers::Run(first) => {
                    return Message { conversation: first.unwrap_or(&run_id).to_owned(), number: None };
                }
            };
            if let Some(message) = version.and_then(|version| inner.beside.get(&version)) {
                return message.clone();
            }
            if let Some(version) = version {
                // From an earlier visit: of no message of this one.
                inner.message += 1;
                let message = Message { conversation: id.to_owned(), number: Some(inner.message) };
                inner.beside.insert(version, message.clone());
                return message;
            }
            Message { conversation: id.to_owned(), number: Some(inner.message) }
        });
        inner.run = Some(Run { info: info.clone(), touched: Instant::now(), ending: None, before, message, awake });
        log::info!(target: "action", "ai run started");
        inner.emit(SessionEvent::Run(Some(info)));
        Ok(RunResult { run_id, stamp: inner.stamp() })
    }

    pub fn apply_edits(
        &self,
        run_id: &str,
        request_id: &str,
        cmds: Vec<EditCmd>,
        expect: Expect,
    ) -> Result<EditResult> {
        let asked = serde_json::to_value(&cmds).context("Serializing edit request")?;
        self.apply_prepared(run_id, request_id, asked, cmds, expect, None)
    }

    /// Whether this request of the run was applied before, so its edits need no preparing again.
    pub fn applied(&self, run_id: &str, request_id: &str) -> bool {
        self.inner.lock().unwrap().requests.contains_key(&(run_id.to_owned(), request_id.to_owned()))
    }

    /// `apply_edits` for edits that something was added to since the agent asked for them: a retry is known by `asked`,
    /// the edits as they were sent. The result has what `tell` says of the batch, also for a retry.
    pub fn apply_prepared(
        &self,
        run_id: &str,
        request_id: &str,
        asked: serde_json::Value,
        cmds: Vec<EditCmd>,
        expect: Expect,
        tell: Option<Tell>,
    ) -> Result<EditResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.writable()?;
        inner.not_stopped(run_id)?;
        inner.expire()?;
        ensure!(!request_id.is_empty(), "INVALID_REQUEST: request_id cannot be empty");
        inner.owns_run(run_id)?;
        inner.touch()?;
        ensure!(
            inner.run.as_ref().is_some_and(|run| run.ending.is_none()),
            "RUN_ENDING: retry ending the run before editing"
        );
        let key = (run_id.to_owned(), request_id.to_owned());
        if let Some(previous) = inner.requests.get(&key) {
            ensure!(
                previous.content == asked && previous.expect == expect,
                "REQUEST_CONFLICT: request_id was used with different content"
            );
            // A failed save must never cause the batch to execute twice on retry.
            inner.flush()?;
            return Ok(previous.result.clone());
        }
        inner.check_expect(&expect)?;
        let origin = inner.run_origin()?;
        let cmds = inner.on_timeline(cmds, &expect);
        let mut result = inner.apply(cmds, Some(run_key(run_id)), origin, tell)?;
        let project = match &expect.timeline {
            Some(id) => &inner.editor.project.viewing(id)?,
            None => &inner.editor.project,
        };
        result.graphics = result
            .clips
            .iter()
            .filter(|change| matches!(change.clip.content, ClipContent::Graphic { .. }))
            .map(|change| GraphicFindings {
                clip_id: change.clip.id.clone(),
                findings: nuzky_engine::graphics::check::findings(project, &change.clip),
            })
            .collect();
        inner.requests.insert(key, Request { content: asked, expect, result: result.clone() });
        inner.flush()?;
        Ok(result)
    }

    /// Puts `project` in place of the open project as part of the run, such as what agents made on copies of it.
    pub fn replace_in_run(&self, run_id: &str, mut project: Project) -> Result<Stamp> {
        let mut inner = self.inner.lock().unwrap();
        inner.writable()?;
        inner.not_stopped(run_id)?;
        inner.expire()?;
        inner.owns_run(run_id)?;
        inner.touch()?;
        let origin = inner.run_origin()?;
        let Origin::Run { label, .. } = &origin else { unreachable!("a run has a run's origin") };
        let label = label.clone();
        project.show_change(&inner.editor.project);
        let (key, revision) = (run_key(run_id), inner.editor.revision);
        if inner.editor.coalescing() != Some(key.as_str()) {
            inner.record();
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            inner.editor.replace_project_checked(project, Some(key), validate)
        }))
        .map_err(|_| anyhow::anyhow!("EDIT_REJECTED: engine failed while replacing the project; project unchanged"))?
        .map_err(|error| anyhow::anyhow!("EDIT_REJECTED: {error:#}"))?;
        if inner.editor.revision != revision {
            inner.editor.name_step(&label);
            inner.history.tip = Some(Tip::new(label, Some(run_id.to_owned())));
            inner.changed(origin);
        }
        inner.flush()?;
        Ok(inner.stamp())
    }

    pub fn end_run(&self, run_id: &str, action: EndAction) -> Result<RunResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.writable()?;
        inner.not_stopped(run_id)?;
        inner.expire()?;
        inner.owns_run(run_id)?;
        inner.finish(action)?;
        Ok(RunResult { run_id: run_id.into(), stamp: inner.stamp() })
    }

    pub fn stop_run(&self) -> Result<RunResult> {
        self.stop_run_with(|_| {}, EndAction::Keep)
    }

    /// Ends the open run for the user: `Keep` leaves its changes as one undo step, `Discard` takes them back.
    pub(crate) fn stop_run_with(&self, revoked: impl FnOnce(&str), action: EndAction) -> Result<RunResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.writable()?;
        let run_id = inner.run.as_ref().context("INVALID_RUN: no open run")?.info.run_id.clone();
        inner.stopped_runs.insert(run_id.clone());
        revoked(&run_id);
        inner.finish(action)?;
        log::info!(target: "action", "user stopped the ai run");
        Ok(RunResult { run_id, stamp: inner.stamp() })
    }

    /// Takes back the run `run_id`; an earlier run it joined for the same message stays.
    pub fn undo_run(&self, run_id: &str) -> Result<RunResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        let joined = inner.split_answer(run_id);
        ensure!(inner.newest_run() == Some(run_id), "UNDO_UNAVAILABLE: run is not the last history entry");
        let result = inner.undo_newest(run_id)?;
        if joined && let Some(Answer { first, before, .. }) = &inner.answer {
            inner.summarize(first.clone(), first.clone(), before);
        }
        Ok(result)
    }

    /// Takes back what the AI panel's agent changed for the user's last message, when that is the newest undo step.
    pub fn undo_message(&self) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        let Some(first) =
            inner.answer.as_ref().filter(|a| a.message.number == Some(inner.message)).map(|a| a.first.clone())
        else {
            return Ok(());
        };
        if inner.editor.last_key() == Some(run_key(&first).as_str()) {
            inner.undo_newest(&first)?;
        }
        Ok(())
    }

    /// Takes back the undo step that began with the run `run_id`, with every run that joined it, as Undo does.
    pub fn undo_answer(&self, run_id: &str) -> Result<RunResult> {
        let mut inner = self.inner.lock().unwrap();
        inner.user_editable()?;
        ensure!(
            inner.editor.last_key() == Some(run_key(run_id).as_str()),
            "UNDO_UNAVAILABLE: run is not the last history entry"
        );
        inner.undo_newest(run_id)
    }
}

impl Inner {
    fn undo_newest(&mut self, run_id: &str) -> Result<RunResult> {
        self.record();
        if let Some(shown) = self.editor.undo() {
            self.shown = Some((self.editor.revision, shown));
        }
        self.changed(Origin::Undo);
        self.history.tip = Some(Tip::user(self.undo_label(run_id)));
        self.record();
        self.flush()?;
        Ok(RunResult { run_id: run_id.into(), stamp: self.stamp() })
    }

    fn not_stopped(&self, id: &str) -> Result<()> {
        ensure!(!self.stopped_runs.contains(id), "RUN_STOPPED: run was stopped by the user");
        Ok(())
    }

    fn owns_run(&self, id: &str) -> Result<()> {
        self.not_stopped(id)?;
        ensure!(self.run.as_ref().is_some_and(|r| r.info.run_id == id), "INVALID_RUN: run is not open or has ended");
        Ok(())
    }

    fn run_origin(&self) -> Result<Origin> {
        let info = &self.run.as_ref().context("INVALID_RUN: no open run")?.info;
        Ok(Origin::Run { run_id: info.run_id.clone(), label: info.label.clone() })
    }

    pub(super) fn expire(&mut self) -> Result<()> {
        if self.run.as_ref().is_some_and(|r| r.touched.elapsed() >= self.timeout) {
            self.finish(EndAction::Keep)?;
        }
        Ok(())
    }

    pub(super) fn touch(&mut self) -> Result<()> {
        self.expire()?;
        if let Some(run) = &mut self.run {
            run.touched = Instant::now();
        }
        Ok(())
    }

    /// Makes the run kept last one undo step with the earlier runs that answered the same message, when nothing came
    /// between them. Gives the first of them and the project before it.
    fn join_answer(&mut self, run: &Run) -> (String, Project) {
        let id = &run.info.run_id;
        let alone = (id.clone(), run.before.clone());
        let Some(message) = &run.message else { return alone };
        if let Some(answer) = self.answer.as_mut().filter(|answer| answer.message == *message) {
            if let Some(between) = self.editor.join_last(&run_key(&answer.first), &run_key(id)) {
                answer.joined.push((id.clone(), between));
            }
            // Also when ending the run is tried again after a failed save.
            if answer.joined.last().is_some_and(|(joined, _)| joined == id) {
                if let Some(tip) = &mut self.history.tip {
                    tip.since = Some(answer.first.clone());
                }
                return (answer.first.clone(), answer.before.clone());
            }
        }
        // A run that changed nothing made no step, so the next one still joins the step before it.
        if self.editor.last_key() == Some(run_key(id).as_str()) {
            let (first, before) = alone.clone();
            self.answer = Some(Answer { message: message.clone(), first, before, joined: Vec::new() });
        }
        alone
    }

    /// The run that made the newest undo step, of the runs joined in it the last.
    pub(super) fn newest_run(&self) -> Option<&str> {
        let run = self.editor.last_key()?.strip_prefix("run:")?;
        let joined = self.answer.as_ref().filter(|answer| answer.first == run).and_then(|answer| answer.joined.last());
        Some(joined.map_or(run, |(id, _)| id))
    }

    /// The newest run of an answer is a step of its own again, so its agent can undo it alone. False when it was not
    /// joined to an earlier one.
    fn split_answer(&mut self, run_id: &str) -> bool {
        let Some(answer) = &mut self.answer else { return false };
        if self.editor.last_key() == Some(run_key(&answer.first).as_str())
            && let Some((_, between)) = answer.joined.pop_if(|(id, _)| id == run_id)
        {
            let label = self.history.run_label(run_id).unwrap_or_default().to_owned();
            self.editor.split_last(between, &run_key(run_id), &label);
            self.history.split(run_id);
            return true;
        }
        false
    }

    fn summarize(&self, run_id: String, step: String, before: &Project) {
        let project = &self.editor.project;
        let changes = crate::summary::summarize(before, project);
        self.emit(SessionEvent::RunSummary { run_id, changes, step, changed: !before.same_as(project) });
    }

    pub(super) fn finish(&mut self, action: EndAction) -> Result<()> {
        let run = self.run.as_mut().context("INVALID_RUN: no open run")?;
        let action = *run.ending.get_or_insert(action);
        let _awake = run.awake.take();
        if matches!(action, EndAction::Discard) && self.editor.drop_last(&run_key(&run.info.run_id)) {
            self.changed(self.run_origin()?);
            // Back to how the run found the project, which is the newest version.
            self.history.tip = None;
        }
        // A run that is taken back leaves the user on the timeline it began on.
        if matches!(action, EndAction::Discard)
            && let Some(began_on) = self.run.as_ref().map(|run| run.before.open_timeline().0.to_owned())
            && self.editor.open(&began_on).unwrap_or(false)
        {
            self.changed(self.run_origin()?);
        }
        let run = self.run.take().context("INVALID_RUN: no open run")?;
        let (step, before) = match action {
            EndAction::Keep => self.join_answer(&run),
            EndAction::Discard => (run.info.run_id.clone(), run.before.clone()),
        };
        self.run = Some(run);
        // A kept run is a version.
        self.record();
        self.editor.seal();
        self.flush()?;
        // On failure leave the marker and the run available for another finish attempt.
        fs::remove_file(storage::sidecar(&self.path, ".checkpoint.json")).context("Removing run checkpoint")?;
        let run = self.run.take().context("INVALID_RUN: no open run")?;
        self.requests.clear();
        self.summarize(run.info.run_id, step, &before);
        log::info!(target: "action", "ai run {}", if matches!(action, EndAction::Keep) { "kept" } else { "discarded" });
        self.emit(SessionEvent::Run(None));
        Ok(())
    }
}
