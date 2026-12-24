//! What the AI panel's own agents are spared, since each of their steps sends the whole conversation again: opening and
//! ending runs, asking after a job every half minute and asking for the frames of an export. An MCP client gets none of
//! it, as Nuzky does not know where its messages begin and end; Claude Code in a terminal is spared what can be without
//! knowing it (`alone`, `crate::claude_code`). See docs/AI-ARCHITECTURE.md, What a request costs.
use std::sync::LazyLock;
use std::time::Duration;

use super::*;

/// The run_id that asks for a run by name, for a tool that only looks when it gets none.
const OPEN: &str = "open";
/// The longest a wait for a job lasts: under the five minutes that a prompt cache, and a run without calls, live.
pub(crate) const LONGEST_WAIT: Duration = Duration::from_secs(nuzky_agent::LONGEST_WAIT_S);
/// What needs no run of its own and may take long, or refuses one: a run Nuzky opened is kept before it.
const AFTER_A_RUN: &[&str] =
    &["export_video", "export_timeline", "export_thumbnail", "rough_cut", "transcribe", "undo_to"];
/// Those that hand the cut on, so the agent first hears of a word it cut through.
const HANDS_ON: &[&str] = &["export_video", "export_timeline"];
/// Tools that take a run's id for that run alone.
const OF_ONE_RUN: &[&str] = &["end_run", "undo_run"];

/// The tools that work in a run.
static IN_A_RUN: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let tools = crate::catalog().unwrap_or_default();
    let takes = tools.iter().filter(|tool| {
        !OF_ONE_RUN.contains(&&*tool.name)
            && tool.input_schema.get("properties").is_some_and(|properties| !properties["run_id"].is_null())
    });
    takes.map(|tool| tool.name.to_string()).collect()
});

const BEGIN_RUN: &str = "Open an editing run yourself, which you rarely need: a tool that changes the project opens one when you leave run_id out, or joins the one open, and Nuzky keeps it when you export, transcribe or finish answering. All you change for one message is one undo step anyway. A run you open here is yours to end.";
const END_RUN: &str = "Keep or discard the open run now; leave run_id out for the one open. You rarely need keep: exporting and finishing your answer keep it. Call it in the same step as the last edit when you cut speech with apply_edits and do not export: keep lists cuts_through_words [{t_us, split_words, kept_words}] when a cut takes part of a word. Hear it with get_waveform and move that edge with an apply_edits trimClip so each word of kept_words plays whole and the other split words not at all. kept_words keep their middle, so get_transcript and the captions already have them and stay as they are. discard takes back what the open run changed.";
const JOB: &str = "Read a job's progress and result, wait for it or cancel it. Leave timeout_s out: wait then answers when the job is done, when the user writes to you, or after a few minutes with the job still running; then call it again. elapsed_s and remaining_s are whole seconds; remaining_s comes once enough progress has been measured. Cancellation is cooperative after the current engine operation; completed assets remain stored when a later asset is cancelled.";
const EXPORT: &str = "Here it answers once the export is done; call job only when it comes back running. It first keeps the run Nuzky opened for you. When a cut takes part of a word it first answers not_exported with cuts_through_words instead: mend them as end_run says and call it again, or call it again at once to export them as they are. A done export comes with the picture of the first page of check.frame_time_us, so look only at the others.";
const MIX: &str = "run_id \"open\" mixes without begin_run.";

/// The catalogue as the panel's agents get it: no run_id is required, and the tools say what Nuzky does for them.
pub(crate) fn adapt(tools: &mut [rmcp::model::Tool]) {
    for tool in tools {
        let name = tool.name.to_string();
        if IN_A_RUN.contains(&name) || name == "end_run" {
            let schema = Arc::make_mut(&mut tool.input_schema);
            if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
                required.retain(|field| field != "run_id");
            }
        }
        let about = tool.description.as_deref().unwrap_or_default();
        let said = match name.as_str() {
            "begin_run" => BEGIN_RUN.to_owned(),
            "end_run" => END_RUN.to_owned(),
            "job" => JOB.to_owned(),
            "export_video" => format!("{about} {EXPORT}"),
            "mix_sound" => format!("{about} {MIX}"),
            _ => continue,
        };
        tool.description = Some(said.into());
    }
}

/// What Nuzky keeps track of for a panel's agent through one of its turns.
#[derive(Default)]
pub(super) struct Kept {
    /// The run Nuzky opened for it, which Nuzky ends.
    run: Option<String>,
    /// The agent heard which words the cuts go through, and Nuzky opened no run since.
    heard: bool,
    /// The cuts through words it was told of.
    told: HashSet<String>,
    /// The cuts through words that were there before Claude Code in a terminal began its change, by their words.
    before: Option<Vec<Value>>,
    /// Those its changes made since its last export, by their words.
    made: Vec<Value>,
    /// The exports whose first frames it has seen.
    seen: HashSet<String>,
}

impl Backend {
    fn of_the_panel(&self) -> bool {
        self.answer_within.is_some()
    }

    /// Waits for a job as long as the panel's agent lets a tool take, `seconds`, rather than the time any MCP client does.
    pub fn waiting(mut self, seconds: Option<u64>) -> Self {
        self.wait_within = seconds.map(|seconds| Duration::from_secs(seconds).min(LONGEST_WAIT));
        self
    }

    /// Shows a finished export at the width ChatGPT asks for when it looks itself, half the tokens of the usual one.
    pub fn with_small_frames(mut self) -> Self {
        self.frame_width = Some(200);
        self
    }

    /// Gives a call that changes the project the run it is part of, opening one when none is.
    pub(super) fn enter_run(
        &self,
        name: &str,
        arguments: &mut Value,
        state: &mut SessionState,
        runs: &mut HashSet<String>,
    ) -> Result<()> {
        let into_the_style = name == "use_template" && arguments["target"] == "style";
        if !self.of_the_panel()
            || self.client.access != Access::Write
            || !(IN_A_RUN.contains(name) || name == "end_run")
            || !arguments.is_object()
            || names_a_run(arguments)
            || into_the_style
        {
            return Ok(());
        }
        let mut mine = state.open_run.as_ref().filter(|run| runs.contains(&run.run_id)).map(|run| run.run_id.clone());
        // The user wrote again since, and what the agent changes from then on is a step of its own.
        if name != "end_run"
            && let Some(run) = mine.take_if(|run| self.may_end(run) && self.host.session.run_of_an_earlier_message())
        {
            self.keep_run(&run)?;
        }
        let run = match mine {
            Some(run) => run,
            None if name == "end_run" => return Ok(()),
            None => {
                // A call still on its way when the user pressed Stop must not start over.
                let stopped = runs.iter().any(|run| self.host.session.run_stopped(run));
                ensure!(!stopped && !self.host.jobs.gone(&self.client.id), "RUN_STOPPED: run was stopped by the user");
                let run = self.begin_run(label(name), None)?.run_id;
                runs.insert(run.clone());
                let mut kept = self.kept.lock().unwrap();
                (kept.run, kept.heard) = (Some(run.clone()), false);
                drop(kept);
                *state = self.host.session.state()?;
                run
            }
        };
        arguments["run_id"] = json!(run);
        Ok(())
    }

    /// Keeps the run Nuzky opened before a call that needs none, so the editor is free while it goes on. Gives the
    /// answer instead of the call when an export would hand on a cut through a word the agent has not heard of.
    pub(super) fn leave_run(&self, name: &str, arguments: &Value, state: &mut SessionState) -> Result<Option<Value>> {
        let waits = name == "job" && arguments["action"] == "wait";
        if !self.of_the_panel() && HANDS_ON.contains(&name) {
            let made = std::mem::take(&mut self.kept.lock().unwrap().made);
            if made.is_empty() {
                return Ok(None);
            }
            let mut through = self.cuts_through_words();
            through.retain(|cut| made.contains(&words_of(cut)));
            return Ok(self.not_exported(through));
        }
        if !self.of_the_panel() || !(waits || AFTER_A_RUN.contains(&name)) {
            return Ok(None);
        }
        // Another call of the agent may be writing into it; a wait holds no run lock, as every read.
        let writing = if waits { self.runs.try_lock().ok() } else { None };
        if writing.is_some() {
            *state = self.host.session.state()?;
        }
        let open = state.open_run.as_ref().map(|run| run.run_id.clone()).filter(|run| self.may_end(run));
        if let Some(run) = open.filter(|_| !waits || writing.is_some()) {
            self.keep_run(&run)?;
            *state = self.host.session.state()?;
        }
        if !HANDS_ON.contains(&name) || std::mem::replace(&mut self.kept.lock().unwrap().heard, true) {
            return Ok(None);
        }
        Ok(self.not_exported(self.unheard_cuts_through_words()))
    }

    /// The answer in place of an export that would hand on the cuts `through` words, if any.
    fn not_exported(&self, through: Vec<Value>) -> Option<Value> {
        if through.is_empty() {
            return None;
        }
        let mend = self.mends(&through);
        let fix = if mend.is_empty() {
            "Hear each with get_waveform and move its edge with an apply_edits trimClip so that each word of kept_words plays whole and any other split word not at all"
        } else {
            "Apply mend as the edits of an apply_edits, which leaves every word as the captions have it"
        };
        let mut answer = json!({"cuts_through_words": through,
            "not_exported": format!("these cuts take part of a word, and a viewer hears it broken. {fix}, then export; call this again at once only to export them as they are")});
        if !mend.is_empty() {
            answer["mend"] = json!(mend);
        }
        Some(answer)
    }

    /// Whether Nuzky opened the run and no job, such as a reframe or a voice, has yet to write into it.
    fn may_end(&self, run: &str) -> bool {
        self.kept.lock().unwrap().run.as_deref() == Some(run) && !self.host.jobs.works_in(run)
    }

    /// Keeps the run as the agent's end_run does.
    pub(super) fn keep_run(&self, run: &str) -> Result<nuzky_session::RunResult> {
        if let Err(error) = self.lay_out_round_speakers(run) {
            log::warn!("Colour fields keep their usual place for the speaker: {error:#}");
        }
        self.host.session.end_run(run, nuzky_session::EndAction::Keep)
    }

    /// Notes the cuts end_run told the agent of.
    pub(super) fn heard_of(&self, through: &[Value]) {
        let mut kept = self.kept.lock().unwrap();
        kept.heard = true;
        kept.told.extend(through.iter().map(Value::to_string));
        drop(kept);
        self.cut_since(through);
    }

    /// Notes the cuts through words there are before a change of Claude Code in a terminal: those are the user's own.
    pub(super) fn before_a_change(&self) {
        if !self.of_the_panel() {
            let before = self.cuts_through_words().iter().map(words_of).collect();
            self.kept.lock().unwrap().before = Some(before);
        }
    }

    /// Those of `through` that its change made, which an export is then held for once.
    pub(super) fn cut_since(&self, through: &[Value]) -> Vec<Value> {
        let mut kept = self.kept.lock().unwrap();
        let Some(mut before) = kept.before.take() else { return Vec::new() };
        let new = |cut: &&Value| match before.iter().position(|words| *words == words_of(cut)) {
            Some(i) => {
                before.swap_remove(i);
                false
            }
            None => true,
        };
        let made: Vec<Value> = through.iter().filter(new).cloned().collect();
        kept.made.extend(made.iter().map(words_of));
        made
    }

    /// The cuts through words the agent was not told of yet, which it then was.
    pub(super) fn unheard_cuts_through_words(&self) -> Vec<Value> {
        let mut through = self.cuts_through_words();
        self.kept.lock().unwrap().hear(&mut through);
        through
    }

    /// Whether the panel's agent ends a run without naming one while none is open.
    pub(super) fn nothing_to_end(&self, arguments: &Value) -> bool {
        self.of_the_panel() && !names_a_run(arguments)
    }

    /// Keeps the run left open at the end of the agent's turn.
    pub(super) fn keep_at_the_end(&self, run: &str) -> Result<()> {
        match self.of_the_panel() {
            true => self.keep_run(run),
            false => self.host.session.end_run(run, nuzky_session::EndAction::Keep),
        }
        .map(|_| ())
    }

    /// How long `job` waits, and the longest it may be asked to.
    pub(super) fn job_wait(&self) -> (u64, u64) {
        self.wait_within.map_or((25, 30), |within| (within.as_secs(), within.as_secs().max(30)))
    }

    /// The first page of a finished export's frames, to go beside its answer, as the agent would look at it next.
    pub(super) fn first_frames(&self, name: &str, answer: &Value) -> Option<ContentBlock> {
        if !self.of_the_panel() || !matches!(name, "export_video" | "rough_cut" | "job") {
            return None;
        }
        let job = if name == "rough_cut" { &answer["export"] } else { answer };
        let id = job["job_id"].as_str()?;
        let times = job["result"]["check"]["frame_time_us"][0].as_array().filter(|times| !times.is_empty())?;
        if job["kind"] != "export" || job["owner"] != self.client.id.as_str() || job["status"] != "done" {
            return None;
        }
        if !self.kept.lock().unwrap().seen.insert(id.to_owned()) {
            return None;
        }
        let look = parse(json!({"export_job_id": id, "times_us": times, "width": self.frame_width}))
            .and_then(|look| self.inspect_export(id, &look));
        look.ok()?.content.into_iter().find(|part| part.as_image().is_some())
    }
}

/// A cut through words without its time, which other changes move.
fn words_of(cut: &Value) -> Value {
    json!([cut["split_words"], cut["kept_words"]])
}

fn names_a_run(arguments: &Value) -> bool {
    !arguments["run_id"].is_null() && arguments["run_id"] != OPEN
}

impl Kept {
    /// Leaves in `through` the cuts the agent has not been told of, and notes them.
    fn hear(&mut self, through: &mut Vec<Value>) {
        through.retain(|cut| self.told.insert(cut.to_string()));
    }
}

/// The name of a run Nuzky opens for `tool`, which the editor and the versions show: `build_captions` is "Build captions".
pub(super) fn label(tool: &str) -> String {
    let words = tool.replace('_', " ");
    let (first, rest) = words.split_at(1);
    first.to_uppercase() + rest
}
