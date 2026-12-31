//! A change that is all a message asks for, without the requests that only open and end a run around it. Nuzky does not
//! know where the messages of an agent outside the panel end, so the run lasts for that one call and nothing stays open
//! or locked after it. See docs/AI-ARCHITECTURE.md, Runs and undo.
use std::sync::PoisonError;

use super::*;

/// The run_id that asks for a run of the call's own.
pub(crate) const ALONE: &str = "alone";
/// The tools that take it: those that are done when they answer, so no job has yet to write into the run.
pub(crate) const TOOLS: &[&str] = &[
    "apply_edits",
    "apply_motion",
    "apply_zooms",
    "build_captions",
    "choose_take",
    "correct_words",
    "edit_transcript",
    "propose_chapters",
    "translate_captions",
];

/// The runs of single calls this client made.
#[derive(Default)]
pub(super) struct Alone {
    /// Each with the first of the undo step it is part of.
    first: HashMap<String, String>,
    last: Option<Last>,
}

/// The newest of them, to answer the same call again without changing the project twice.
struct Last {
    run: String,
    name: String,
    arguments: Value,
    answer: CallToolResult,
}

/// The run of a call that goes on: what the call changed is taken back unless it is kept.
struct Open<'a> {
    backend: &'a Backend,
    run: &'a str,
    kept: bool,
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        if !self.kept
            && let Err(error) = self.backend.host.session.end_run(self.run, nuzky_session::EndAction::Discard)
        {
            log::warn!("A failed call's run was not taken back: {error:#}");
        }
    }
}

impl Backend {
    /// Does the call in a run of its own when it asks for one, or names one of an earlier call, whose undo step it then
    /// joins. None for any other call.
    pub(super) fn call_alone(&self, name: &str, arguments: &Value) -> Result<Option<CallToolResult>> {
        let Some(asked) = arguments["run_id"].as_str().filter(|_| TOOLS.contains(&name)) else { return Ok(None) };
        if crate::rules::find(name).is_some_and(|rules| rules.reads(arguments)) {
            return Ok(None);
        }
        let mut alone = self.alone.lock().unwrap_or_else(PoisonError::into_inner);
        let first = alone.first.get(asked).cloned();
        if asked != ALONE && first.is_none() {
            return Ok(None);
        }
        ensure!(self.client.access == Access::Write, "READ_ONLY: this client cannot mutate");
        ensure!(!self.closed.load(Ordering::Acquire), "CLIENT_CLOSED: client disconnected");
        let mut sent = arguments.clone();
        let state = self.host.session.state()?;
        if let Some(run) = state.open_run.filter(|run| self.runs.lock().unwrap().contains(&run.run_id)) {
            sent["run_id"] = json!(run.run_id);
            return self.call_inner(name, sent).map(Some);
        }
        if let Some(last) = &alone.last
            && !arguments["request_id"].is_null()
            && (last.name.as_str(), &last.arguments) == (name, arguments)
            && state.undo_run_id.as_ref() == Some(&last.run)
        {
            return Ok(Some(last.answer.clone()));
        }
        let stopped = |(run, of): (&String, &String)| first.as_ref() == Some(of) && self.host.session.run_stopped(run);
        ensure!(!alone.first.iter().any(stopped), "RUN_STOPPED: run was stopped by the user");

        self.before_a_change();
        let run = self.host.session.begin_run_after(panel::label(name), first.as_deref())?.run_id;
        let mut open = Open { backend: self, run: &run, kept: false };
        self.runs.lock().unwrap().insert(run.clone());
        alone.first.insert(run.clone(), first.unwrap_or_else(|| run.clone()));
        sent["run_id"] = json!(run);
        let done = self.call_inner(name, sent)?;
        self.keep_run(&run)?;
        open.kept = true;

        let mut answer = done.structured_content.context("Tool produced a non-object result")?;
        answer["run_id"] = json!(run);
        answer["revision"] = json!(self.host.session.stamp().revision);
        if let Some(changed) = self.style_changed(&self.host.session.state()?.project) {
            answer["style_changed"] = json!(changed);
        }
        let through = self.unheard_cuts_through_words();
        if !through.is_empty() {
            answer["cuts_through_words"] = json!(through);
            let mend = self.mends(&self.cut_since(&through));
            if !mend.is_empty() {
                answer["mend"] = json!(mend);
            }
        }
        let answer = CallToolResult::structured(answer);
        alone.last = Some(Last {
            run: run.clone(),
            name: name.to_owned(),
            arguments: arguments.clone(),
            answer: answer.clone(),
        });
        Ok(Some(answer))
    }
}
