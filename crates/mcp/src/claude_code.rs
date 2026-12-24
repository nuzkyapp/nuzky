//! What Claude Code in a terminal gets beside what every MCP client does, as each of its steps sends the whole conversation
//! again. Its limits were measured with Claude Code 2.1.358. See docs/AI-ARCHITECTURE.md, What a request costs.
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rmcp::{
    RoleServer,
    model::{CallToolResult, ProgressNotificationParam, Tool},
    service::RequestContext,
};
use serde_json::{Map, Value, json};

use crate::tools::{alone, frames};

/// It takes the tools it wants by name before it has read what any of them does, so it is told here which. First, as it
/// cuts instructions at 4,096 characters.
const START: &str = "Load Nuzky's tools in one search, only those you need now: get_state, get_guide, get_transcript and inspect_frames, and
- to cut a talking video, captions and export included: analyze, rough_cut, job
- for captions on a video you do not cut: build_captions
- to answer a question about the footage: frame_sheet
Load others once a topic of the guide or a step names them, in the same step as your other calls: rough_cut does what edit_transcript, reframe, build_captions and export_video do one by one, and get_state says whether anything needs transcribe. Export to a bare file name unless the user says where: it lands beside the project.
When one call makes every change left, as the title and pictures after a rough_cut, send it without run_id, begin_run and end_run. Calls of one step run in the order you send them: put inspect_frames of what an edit changes after it in the same step, and end_run before export_video.

";
const JOB: &str = "Read a job's progress and result, wait for it or cancel it. Leave timeout_s out: one wait then lasts until the job ends, so call it once. When it goes on in the background you get its answer once it is there; do not ask again meanwhile. It answers sooner when the open Nuzky app asks the user about a model (phase waiting_for_user): tell them, then wait again. Ending a wait leaves the job running; cancel it when the user wants it stopped. export_video and rough_cut wait for their export themselves; one the user interrupted goes on, and exporting of get_state has its job_id. Cancellation is cooperative after the current engine operation; completed assets remain stored when a later asset is cancelled.";
const RUN_ID: &str = "Leave it out when this call makes all the changes a message asks for, or all that rough_cut left: Nuzky keeps it at once as one undo step and answers its run_id. Only if that change then needs another for the same message, pass that run_id, and both are one undo step; every change has a request_id of its own. For several changes use begin_run and end_run.";

/// A call it moved to the background after two minutes brings its pictures as files, which the model has not seen.
const AS_FILES: &str = "; if they came as saved files, Read those files now, before you answer";

/// It ends a tool that takes longer when the user set this, in milliseconds; a server it starts sees it.
const LIMIT_VAR: &str = "MCP_TOOL_TIMEOUT";
/// Without that it waits as long as the tool goes on, in the background after two minutes when it runs in a terminal, but
/// ends one it heard nothing from for 30 minutes, and a job may not know how far it is.
const LONGEST_WAIT: Duration = Duration::from_secs(25 * 60);
/// The least a wait lasts while the job runs, as for any client.
const LEAST_WAIT: Duration = Duration::from_secs(25);
/// How long the app is asked to wait at a time, so little is left waiting there when the user interrupts.
const ONE_WAIT_S: u64 = 10;

/// Whether a request comes from Claude Code that Nuzky's AI panel did not start.
pub(crate) fn asks(context: &RequestContext<RoleServer>) -> bool {
    std::env::var_os(crate::bridge::CONVERSATION_VAR).is_none()
        && context.client_info().is_some_and(|client| client.name == "claude-code")
}

pub(crate) fn instructions(instructions: &str) -> String {
    format!("{START}{instructions}")
}

/// The tools with what differs for it.
pub(crate) fn adapt(tools: &mut [Tool]) {
    for tool in tools {
        if tool.name == "job" {
            tool.description = Some(JOB.into());
        }
        if alone::TOOLS.contains(&&*tool.name) {
            let schema = Arc::make_mut(&mut tool.input_schema);
            if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
                required.retain(|field| field != "run_id");
            }
            schema["properties"]["run_id"]["description"] = json!(RUN_ID);
        }
    }
}

/// A change without a run gets one of its own; a call that only reads, such as a dry run, needs none.
pub(crate) fn alone(tool: &str, arguments: Map<String, Value>) -> Map<String, Value> {
    let mut arguments = Value::Object(arguments);
    if alone::TOOLS.contains(&tool)
        && arguments["run_id"].is_null()
        && !crate::rules::find(tool).is_some_and(|rules| rules.reads(&arguments))
    {
        arguments["run_id"] = json!(alone::ALONE);
    }
    match arguments {
        Value::Object(arguments) => arguments,
        _ => Map::new(),
    }
}

/// How long one wait may last, when it asks for one without saying how long.
pub(crate) fn wait(tool: &str, arguments: &Map<String, Value>) -> Option<Duration> {
    let asked = tool == "job"
        && arguments.get("action").is_some_and(|action| action == "wait")
        && arguments.get("timeout_s").is_none_or(Value::is_null);
    asked.then(|| longest(std::env::var(LIMIT_VAR).ok().as_deref())).flatten()
}

/// The answer of a tool that ends with an export once that export is done, with its frames, so the agent spends no
/// request on waiting or looking. `started` is when the call began, which the user's limit counts from.
pub(crate) async fn exported<F: Future<Output = CallToolResult>>(
    tool: &str,
    result: CallToolResult,
    started: Instant,
    context: &RequestContext<RoleServer>,
    ask: impl Fn(&'static str, Value) -> F,
) -> CallToolResult {
    if !matches!(tool, "export_video" | "rough_cut") {
        return result;
    }
    let Some(mut answer) = result.structured_content.clone() else { return result };
    let job = if tool == "rough_cut" { &mut answer["export"] } else { &mut answer };
    let longest = longest(std::env::var(LIMIT_VAR).ok().as_deref()).map(|l| l.saturating_sub(started.elapsed()));
    let (Some(longest), true) = (longest, job["status"] == "running" && job["job_id"].is_string()) else {
        return result;
    };
    let wait = Map::from_iter([("job_id".into(), job["job_id"].clone()), ("action".into(), json!("wait"))]);
    let Some(done) = wait_for(longest, &wait, context, |arguments| ask("job", arguments)).await.structured_content
    else {
        return result;
    };
    if done["job_id"] != job["job_id"] {
        return result;
    }
    let mut pages = Vec::new();
    for look in frames::looks(&done, None) {
        let looked = ask("inspect_frames", look).await;
        if looked.is_error == Some(true) {
            break;
        }
        pages.push(looked);
    }
    *job = done;
    crate::limits::tool_result(frames::beside(answer, pages, AS_FILES))
}

/// The longest wait under the limit the user set; none when that leaves no more than any client gets.
fn longest(limit_ms: Option<&str>) -> Option<Duration> {
    let limit = limit_ms.and_then(|limit| limit.parse().ok()).filter(|limit| *limit > 0).map(Duration::from_millis);
    let longest = limit.map_or(LONGEST_WAIT, |limit| limit.saturating_sub(Duration::from_secs(10)).min(LONGEST_WAIT));
    (longest > LEAST_WAIT).then_some(longest)
}

/// Waits until the job ends, the user interrupts, or it needs them, saying how far it is meanwhile.
pub(crate) async fn wait_for<F: Future<Output = CallToolResult>>(
    longest: Duration,
    arguments: &Map<String, Value>,
    context: &RequestContext<RoleServer>,
    ask: impl Fn(Value) -> F,
) -> CallToolResult {
    let started = Instant::now();
    loop {
        let left = longest.saturating_sub(started.elapsed()).as_secs().min(ONE_WAIT_S);
        let mut arguments = arguments.clone();
        arguments.insert("timeout_s".into(), json!(left));
        let result = ask(Value::Object(arguments)).await;
        let job = result.structured_content.as_ref().unwrap_or(&Value::Null);
        let asks_the_user = job["phase"] == "waiting_for_user" && started.elapsed() >= LEAST_WAIT;
        let goes_on = job["status"] == "running" && job["cancel_requested"] != true && !asks_the_user;
        if !goes_on || left < ONE_WAIT_S || context.ct.is_cancelled() {
            return result;
        }
        if let (Some(token), Some(progress)) = (context.meta.get_progress_token(), job["progress"].as_f64()) {
            let said = ProgressNotificationParam::new(token, progress).with_total(1.0);
            let _ = context.peer.notify_progress(said.with_message(job["phase"].as_str().unwrap_or_default())).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_ends_before_the_limit_the_user_set() {
        assert_eq!(longest(None), Some(LONGEST_WAIT));
        assert_eq!(longest(Some("120000")), Some(Duration::from_secs(110)));
        assert_eq!(longest(Some("30000")), None);
    }

    #[test]
    fn only_a_call_that_changes_the_project_gets_a_run() {
        let run_of = |tool: &str, arguments: Value| {
            alone(tool, arguments.as_object().unwrap().clone()).remove("run_id").unwrap_or_default()
        };
        assert_eq!(run_of("edit_transcript", json!({"delete": []})), alone::ALONE);
        assert_eq!(run_of("edit_transcript", json!({"dry_run": true})), Value::Null);
        assert_eq!(run_of("translate_captions", json!({"language": "cs"})), Value::Null);
        assert_eq!(run_of("build_captions", json!({"run_id": "mine"})), "mine");
        assert_eq!(run_of("export_video", json!({})), Value::Null);
    }

    #[test]
    fn what_to_load_first_names_real_tools_and_leaves_room_for_the_style() {
        let tools = crate::catalog().unwrap();
        for name in START.split(|c: char| !(c.is_ascii_lowercase() || c == '_')).filter(|word| word.contains('_')) {
            assert!(name == "run_id" || tools.iter().any(|tool| tool.name == name), "{name}");
        }
        assert!(instructions("").len() <= 1_000);
    }
}
