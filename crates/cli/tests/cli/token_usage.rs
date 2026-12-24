//! What one AI message costs: the AI panel's own ChatGPT or Claude turn cuts, captions and exports the sample video
//! with the real tools, every request's usage is counted, and the result is checked as docs/AI-ARCHITECTURE.md (What a
//! request costs) checks it. It needs a model API, so it is ignored by default: run it with scripts/token-usage.sh,
//! which can also take a video of your own with its transcript and your own message.
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nuzky_agent::{AgentEvent, ChatGptRequest, ClaudeRequest, Message, Tools, Turn};
use nuzky_engine::{
    edit::new_id,
    model::{ClipContent, TrackKind},
};
use nuzky_mcp::{Access, Backend, Client};
use serde_json::{Value, json};

const PROMPT: &str = "Udělej z toho hotové video: vystřihni pauzy a přeřeknutí, přidej titulky a vyexportuj to.";
/// The sample's restarted sentence; the cut keeps only its second attempt.
const RETAKE: &str = "because in reality because of the spotlight effect";

static USAGE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Keeps the usage lines the turns log for each answer.
struct Capture;

impl log::Log for Capture {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.target().starts_with("nuzky_agent")
    }

    fn log(&self, record: &log::Record) {
        let line = record.args().to_string();
        if record.target().starts_with("nuzky_agent") && line.contains("usage") {
            USAGE.lock().unwrap().push(line);
        }
    }

    fn flush(&self) {}
}

/// The tools as the panel runs them, counting what each call gives back.
struct Recorded {
    backend: Backend,
    calls: Mutex<Vec<(String, usize, usize)>>,
    log: Mutex<Vec<String>>,
    export: Mutex<Option<Value>>,
}

impl Tools for Recorded {
    fn call(&self, name: &str, arguments: Value) -> Value {
        let asked: String = arguments.to_string().chars().take(300).collect();
        self.log.lock().unwrap().push(format!("{name} {asked}"));
        let result = serde_json::to_value(self.backend.answer(name, arguments)).unwrap_or_default();
        let content = result["content"].as_array().cloned().unwrap_or_default();
        let text: usize = content.iter().filter_map(|part| part["text"].as_str()).map(str::len).sum();
        let images = content.iter().filter(|part| part["type"] == "image").count();
        self.calls.lock().unwrap().push((name.to_owned(), text, images));
        let done = &result["structuredContent"];
        // export_video, or rough_cut under export, answers with the finished job when it finished in time, else job does.
        for job in [done, &done["export"]] {
            if job["kind"] == "export" && job["status"] == "done" {
                *self.export.lock().unwrap() = Some(job.clone());
            }
        }
        result
    }

    fn end(&self) -> anyhow::Result<()> {
        self.backend.disconnect()
    }
}

struct Setting {
    agent: String,
    api: String,
    key: String,
    model: String,
    effort: Option<String>,
}

impl Setting {
    fn from_env() -> Self {
        let var = |name: &str| {
            std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set; see scripts/token-usage.sh"))
        };
        let agent = var("NUZKY_TOKENS_AGENT");
        assert!(agent == "chatgpt" || agent == "claude", "NUZKY_TOKENS_AGENT is chatgpt or claude");
        let effort = std::env::var("NUZKY_TOKENS_EFFORT").unwrap_or_else(|_| "high".into());
        Setting {
            agent,
            api: var("NUZKY_TOKENS_API").trim_end_matches('/').to_owned(),
            key: var("NUZKY_TOKENS_KEY"),
            model: var("NUZKY_TOKENS_MODEL"),
            effort: (!effort.is_empty()).then_some(effort),
        }
    }
}

/// A project of the video on the main track: the sample, or `NUZKY_TOKENS_VIDEO`, used where it lies.
fn project_of(dir: &Path, video: Option<&Path>) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let video = match video {
        Some(video) => dunce::canonicalize(video).unwrap(),
        None => {
            let copy = dir.join("spotlight-effect.mp4");
            std::fs::copy(root.join("assets/sample/spotlight-effect.mp4"), &copy).unwrap();
            copy
        }
    };
    let project = dir.join("Sample.nuzky");
    let made =
        std::process::Command::new(env!("CARGO_BIN_EXE_nuzky")).arg("new").arg(&project).arg(&video).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    project
}

fn structured(backend: &Backend, tool: &str, arguments: Value) -> Value {
    let result = backend.call(tool, arguments).unwrap_or_else(|error| panic!("{tool}: {error:#}"));
    assert_ne!(result.is_error, Some(true), "{tool}: {result:?}");
    match result.structured_content {
        Some(value) => value,
        None => result
            .content
            .iter()
            .find_map(|part| part.as_text().and_then(|text| serde_json::from_str(&text.text).ok()))
            .unwrap_or_else(|| panic!("{tool} gave no JSON")),
    }
}

fn words_of(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// What the docs check after a rough cut: no word cut through, the restarted sentence cut (the sample's only), captions
/// over all the speech, a 9:16 picture and an export whose check found nothing.
fn quality(backend: &Backend, export: Option<&Value>, sample: bool) -> Vec<String> {
    let mut problems = Vec::new();
    let state = backend.host.session.state().unwrap();
    let canvas = &state.project.canvas;
    if canvas.width * 16 != canvas.height * 9 {
        problems.push(format!("canvas is {}x{}, not 9:16", canvas.width, canvas.height));
    }
    // Reframed, the picture fills the vertical frame, or fits it over a blurred copy of itself.
    let main = state.project.tracks.iter().find(|track| track.kind == TrackKind::Video);
    for clip in main.into_iter().flat_map(|track| &track.clips) {
        let ClipContent::Media { asset_id, transform, .. } = &clip.content else { continue };
        let Some(asset) = state.project.assets.iter().find(|asset| &asset.id == asset_id) else { continue };
        let (w, h) = (f64::from(asset.width), f64::from(asset.height));
        let (cw, ch) = (f64::from(canvas.width), f64::from(canvas.height));
        let fills = (cw / w).max(ch / h) / (cw / w).min(ch / h);
        let scale = f64::from(transform.scale);
        if scale < fills * 0.99 && canvas.background_blur <= 0.0 {
            problems.push(format!("clip {} shows the picture at scale {scale:.2}, not filling the frame", clip.id));
        }
    }
    let transcript = structured(backend, "get_transcript", json!({}));
    let words = transcript["words"].as_array().cloned().unwrap_or_default();
    let text = words_of(&words.iter().filter_map(|w| w[3].as_str()).collect::<Vec<_>>().join(" "));
    if sample && text.contains(RETAKE) {
        problems.push("the restarted sentence is still there".into());
    }
    let captions: Vec<(i64, i64)> = state
        .project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Text && track.name == "Captions")
        .flat_map(|track| track.clips.iter().map(|clip| (clip.start_us, clip.start_us + clip.duration_us)))
        .collect();
    let uncaptioned: Vec<&str> = words
        .iter()
        .filter(|word| {
            let middle = (word[1].as_i64().unwrap() + word[2].as_i64().unwrap()) / 2;
            !captions.iter().any(|(start, end)| (*start..*end).contains(&middle))
        })
        .filter_map(|word| word[3].as_str())
        .collect();
    if !uncaptioned.is_empty() {
        problems.push(format!("{} words without a caption: {}", uncaptioned.len(), uncaptioned.join(" ")));
    }
    let mut from = 0;
    loop {
        let duration = state.project.duration_us();
        let page = structured(backend, "get_waveform", json!({"each_cut": true, "range_us": [from, duration]}));
        for cut in page["cuts"].as_array().into_iter().flatten() {
            if cut["split_words"].as_array().is_some_and(|split| !split.is_empty()) {
                problems.push(format!("the cut at {} takes part of {}", cut["t_us"], cut["split_words"]));
            }
        }
        match page["next_from_us"].as_i64() {
            Some(next) => from = next,
            None => break,
        }
    }
    match export {
        None => problems.push("nothing was exported".into()),
        Some(job) if job["revision"].as_u64() != Some(state.stamp.revision) => problems.push(format!(
            "the last finished export is of revision {}, the project is at {}",
            job["revision"], state.stamp.revision
        )),
        Some(job) => {
            let result = &job["result"];
            if !Path::new(result["path"].as_str().unwrap_or_default()).is_file() {
                problems.push(format!("the export {} is not there", result["path"]));
            }
            let check = &result["check"];
            if check.get("skipped").is_some() {
                problems.push(format!("the export's check was skipped: {}", check["skipped"]));
            }
            for finding in check["findings"].as_array().into_iter().flatten() {
                if finding["cause"].is_null() {
                    problems.push(format!("the export's check found {finding}"));
                }
            }
        }
    }
    problems
}

/// Each answer's input tokens, cached ones included, cached tokens and output tokens, from the usage lines its turn
/// logged: ChatGPT logs one per answer, Claude its input at the start and its output at the end.
fn answers(lines: &[String]) -> Vec<(u64, u64, u64)> {
    let mut answers: Vec<(u64, u64, u64)> = Vec::new();
    for line in lines {
        let Some(usage) = line.find('{').and_then(|at| serde_json::from_str::<Value>(&line[at..]).ok()) else {
            continue;
        };
        let n = |key: &str| usage[key].as_u64().unwrap_or(0);
        if line.starts_with("ChatGPT usage") {
            let cached = usage["input_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
            answers.push((n("input_tokens"), cached, n("output_tokens")));
        } else if line.contains("usage at start") {
            let cached = n("cache_read_input_tokens");
            answers.push((n("input_tokens") + n("cache_creation_input_tokens") + cached, cached, 0));
        } else if line.contains("usage at end")
            && let Some(last) = answers.last_mut()
        {
            last.2 = n("output_tokens");
        }
    }
    answers
}

#[test]
#[ignore = "needs a model API; run scripts/token-usage.sh"]
fn a_rough_cut_of_the_sample_costs_this_many_tokens() {
    if std::env::var_os("NUZKY_TOKENS_AGENT").is_none() {
        eprintln!("Skipped: scripts/check.sh runs every ignored test, and this one pays for a model");
        return;
    }
    let setting = Setting::from_env();
    log::set_logger(&Capture).unwrap();
    log::set_max_level(log::LevelFilter::Info);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test/token-usage");
    let dir = root.join(format!("{}-{}", setting.agent, new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let video = std::env::var_os("NUZKY_TOKENS_VIDEO").map(PathBuf::from);
    let project = project_of(&dir, video.as_deref());
    let backend = Backend::open(&project, true, dir.join("cache")).unwrap().answering_jobs();
    let host = backend.host.clone();
    let asset = host.session.state().unwrap().project.assets[0].clone();
    let transcript = match std::env::var_os("NUZKY_TOKENS_TRANSCRIPT") {
        Some(path) => serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap(),
        None => nuzky_mcp::sample::transcript(),
    };
    host.transcripts.put(&asset, &transcript).unwrap();
    let prompt = std::env::var_os("NUZKY_TOKENS_PROMPT")
        .map(|path| std::fs::read_to_string(path).unwrap())
        .unwrap_or_else(|| PROMPT.to_owned());
    let tools =
        Arc::new(Recorded { backend, calls: Mutex::default(), log: Mutex::default(), export: Mutex::default() });
    let run: Arc<dyn Tools> = tools.clone();
    let (tx, rx) = mpsc::channel();
    let emit = move |event: AgentEvent| {
        if matches!(event, AgentEvent::Done { .. } | AgentEvent::Error { .. }) {
            let _ = tx.send(event);
        }
    };
    let started = Instant::now();
    let catalog = nuzky_mcp::tool_list().unwrap();
    let history = Arc::default();
    let _turn = if setting.agent == "chatgpt" {
        let key = setting.key.clone();
        Turn::chatgpt(
            ChatGptRequest {
                api: setting.api.clone(),
                model: setting.model.clone(),
                effort: setting.effort.clone(),
                guide: nuzky_mcp::instructions(),
                tools: catalog,
                prompt: Message::from(prompt.as_str()),
                history,
                token: Arc::new(move |_| Ok(key.clone())),
                run,
            },
            emit,
        )
    } else {
        Turn::claude_api(
            ClaudeRequest {
                api: setting.api.clone(),
                key: setting.key.clone(),
                model: setting.model.clone(),
                effort: setting.effort.clone(),
                guide: nuzky_mcp::instructions(),
                tools: catalog,
                prompt: Message::from(prompt.as_str()),
                history,
                run,
            },
            emit,
        )
    }
    .unwrap();
    let end = rx.recv_timeout(Duration::from_secs(60 * 60)).expect("the turn did not end within an hour");
    let seconds = started.elapsed().as_secs();
    let answers = answers(&USAGE.lock().unwrap());
    let checker = Backend::shared(host.clone(), &project, Client { id: new_id(), access: Access::ReadOnly }).unwrap();
    let problems = quality(&checker, tools.export.lock().unwrap().as_ref(), video.is_none());
    let sentences = structured(&checker, "get_transcript", json!({"detail": "sentences"}))["sentences"].clone();
    let said: Vec<&str> = sentences.as_array().into_iter().flatten().filter_map(|s| s["text"].as_str()).collect();
    let calls = tools.calls.lock().unwrap().clone();
    let input: u64 = answers.iter().map(|a| a.0).sum();
    let cached: u64 = answers.iter().map(|a| a.1).sum();
    let output: u64 = answers.iter().map(|a| a.2).sum();
    let mut by_tool: Vec<(String, usize, usize, usize)> = Vec::new();
    for (name, text, images) in &calls {
        match by_tool.iter_mut().find(|row| &row.0 == name) {
            Some(row) => (row.1, row.2, row.3) = (row.1 + 1, row.2 + text, row.3 + images),
            None => by_tool.push((name.clone(), 1, *text, *images)),
        }
    }
    let report = json!({
        "agent": setting.agent,
        "model": setting.model,
        "effort": setting.effort,
        "end": format!("{end:?}"),
        "seconds": seconds,
        "requests": answers.len(),
        "input_tokens": input,
        "cached_tokens": cached,
        "output_tokens": output,
        "first_request_input_tokens": answers.first().map(|a| a.0),
        "per_request_input_tokens": answers.iter().map(|a| a.0).collect::<Vec<_>>(),
        "tool_calls": by_tool.iter().map(|(name, count, text, images)| json!({"tool": name, "calls": count, "text_chars": text, "images": images})).collect::<Vec<_>>(),
        "problems": problems,
        "duration_us": host.session.state().unwrap().project.duration_us(),
        "text": said.join(" "),
        "calls": tools.log.lock().unwrap().clone(),
    });
    std::fs::write(dir.join("report.json"), serde_json::to_string_pretty(&report).unwrap()).unwrap();
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    assert!(matches!(end, AgentEvent::Done { stopped: false }), "the turn ended with {end:?}");
    assert!(!answers.is_empty(), "no usage was logged");
    assert!(problems.is_empty(), "the cut is not as good: {problems:#?}");
}
