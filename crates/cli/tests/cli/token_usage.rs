//! One message to an AI agent on a project of its own, started as the app starts it, for scripts/token-usage.py, which
//! counts what the message costs. It needs a model API, so it is ignored by default. The script's spec, a JSON file
//! named by `NUZKY_TOKENS_SPEC`, says the agent, the media, the message and what the result has to be; the answer, the
//! facts of the edited project and what is wrong with it go to `result.json` in the spec's folder.
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use nuzky_agent::{AgentEvent, AgentId, ChatGptRequest, ClaudeRequest, McpServer, Turn, TurnRequest};
use nuzky_core::agent_panel::{AgentPanel, PromptContext, for_claude, in_app_tools, message};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{AssetKind, Clip, ClipContent, LetterCase, Project, TrackKind};
use nuzky_mcp::{Access, Backend, Client, ipc::Listener};
use nuzky_session::{Mode, ProjectSession, host::Host, transcripts::Record};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Spec {
    /// chatgpt, codex, opencode, claude-panel or claude-terminal, or claude-phone for its first request.
    agent: String,
    model: String,
    effort: String,
    /// The Responses API for ChatGPT; Claude Code reads its own address from the environment.
    api: String,
    /// What the script's proxy knows this run by; the provider's key stays with the script.
    key: String,
    dir: PathBuf,
    timeline: Vec<Media>,
    unused: Vec<Media>,
    prompt: String,
    checks: Checks,
    timeout_s: u64,
    /// What crates/mobile/src/ai.rs adds to the guide and leaves out of the tools.
    #[serde(default)]
    guide_note: String,
    #[serde(default)]
    left_out: Vec<String>,
}

#[derive(Deserialize)]
struct Media {
    path: PathBuf,
    /// The words recognised in it, with any fingerprint.
    transcript: Option<Record>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Checks {
    aspect: Option<[u32; 2]>,
    whole_words: bool,
    captions: bool,
    /// The spoken word in yellow.
    yellow_word: bool,
    max_lines: Option<usize>,
    once: Vec<String>,
    never: Vec<String>,
    keep: Vec<String>,
    max_gap_s: Option<f64>,
    /// Words with a sound after them that is no word, which may keep their pause.
    sound_after: Vec<String>,
    max_duration_s: Option<f64>,
    same_duration: bool,
    unchanged: bool,
    title: Option<Title>,
    pictures: Vec<Picture>,
}

#[derive(Deserialize)]
struct Picture {
    name: String,
    /// What is said while it shows.
    over: String,
}

#[derive(Deserialize)]
struct Title {
    text: String,
    from_s: f64,
    to_s: f64,
}

fn us(seconds: f64) -> i64 {
    (seconds * 1e6) as i64
}

fn structured(backend: &Backend, tool: &str, arguments: Value) -> Value {
    let result = backend.call(tool, arguments).unwrap_or_else(|error| panic!("{tool}: {error:#}"));
    assert_ne!(result.is_error, Some(true), "{tool}: {result:?}");
    result.structured_content.unwrap_or_else(|| {
        let text = result.content.iter().find_map(|part| part.as_text().map(|text| text.text.as_str()));
        serde_json::from_str(text.unwrap_or_default()).unwrap_or_else(|_| panic!("{tool} gave no JSON"))
    })
}

fn spoken(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_alphanumeric() || c == '\'' { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words heard on the timeline as (start, end, text), from the project itself: what get_transcript answers is among
/// what a change of the tools' answers changes.
fn words(host: &Host, project: &Project) -> Vec<(i64, i64, String)> {
    let heard = nuzky_mcp::transcript::derive(project, &host.transcripts).unwrap();
    heard.words.into_iter().map(|word| (word.start_us, word.end_us, word.text.trim().to_owned())).collect()
}

fn cut_words(backend: &Backend, duration: i64) -> Vec<String> {
    let mut problems = Vec::new();
    let mut from = 0;
    loop {
        let page = structured(backend, "get_waveform", json!({"each_cut": true, "range_us": [from, duration]}));
        for cut in page["cuts"].as_array().expect("get_waveform lists cuts") {
            if !cut["split_words"].as_array().expect("a cut lists split_words").is_empty() {
                problems.push(format!("the cut at {} takes part of {}", cut["t_us"], cut["split_words"]));
            }
        }
        match page["next_from_us"].as_i64() {
            Some(next) => from = next,
            None => return problems,
        }
    }
}

/// When a picture shows. Export's check calls one over the whole frame frozen, which is what the message asked for.
fn stills(project: &Project) -> Vec<[i64; 2]> {
    let still = |id: &str| project.assets.iter().any(|asset| asset.id == id && asset.kind == AssetKind::Image);
    let clips = project.tracks.iter().flat_map(|track| &track.clips);
    clips
        .filter(|clip| matches!(&clip.content, ClipContent::Media { asset_id, .. } if still(asset_id)))
        .map(|clip| [clip.start_us, clip.start_us + clip.duration_us])
        .collect()
}

fn picture_problems(project: &Project, aspect: [u32; 2]) -> Vec<String> {
    let canvas = &project.canvas;
    let mut problems = Vec::new();
    if canvas.width * aspect[1] != canvas.height * aspect[0] {
        problems.push(format!("canvas is {}x{}, not {}:{}", canvas.width, canvas.height, aspect[0], aspect[1]));
    }
    // Beside a still, as in a split screen, the video rightly takes a part of the frame.
    let shares = |clip: &Clip| {
        let near = 100_000;
        stills(project)
            .iter()
            .any(|[from, to]| *from <= clip.start_us + near && clip.start_us + clip.duration_us <= *to + near)
    };
    let main = project.tracks.iter().find(|track| track.kind == TrackKind::Video);
    for clip in main.into_iter().flat_map(|track| &track.clips) {
        let ClipContent::Media { asset_id, transform, .. } = &clip.content else { continue };
        let Some(asset) = project.assets.iter().find(|asset| &asset.id == asset_id) else { continue };
        let across = f64::from(canvas.width) / f64::from(asset.width);
        let down = f64::from(canvas.height) / f64::from(asset.height);
        let fills = across.max(down) / across.min(down);
        let scale = f64::from(transform.scale);
        if scale < fills * 0.99 && canvas.background_blur <= 0.0 && !shares(clip) {
            problems.push(format!("clip {} shows the picture at scale {scale:.2}, not filling the frame", clip.id));
        }
    }
    problems
}

fn yellow(colour: &str) -> bool {
    let part = |at: usize| colour.get(at..at + 2).and_then(|hex| u8::from_str_radix(hex, 16).ok());
    matches!((part(1), part(3), part(5)), (Some(190..), Some(150..), Some(..=130)))
}

/// Whether the next caption begins a sentence; "..." is one broken off.
fn ends_a_sentence(text: &str) -> bool {
    let text = text.trim_end_matches(|c: char| c.is_whitespace() || "\"'”’)»]".contains(c));
    text.ends_with(['.', '?', '!']) && !text.ends_with("..")
}

/// A first word in small letters; one such as "iPhone" is written so.
fn begins_small(text: &str) -> bool {
    let word = text.split(|c: char| !c.is_alphanumeric()).find(|word| !word.is_empty()).unwrap_or_default();
    word.starts_with(char::is_lowercase) && !word.contains(char::is_uppercase)
}

fn caption_problems(project: &Project, words: &[(i64, i64, String)], checks: &Checks) -> Vec<String> {
    let mut problems = Vec::new();
    let clips: Vec<_> = project.tracks.iter().filter(|track| track.is_captions()).flat_map(|t| &t.clips).collect();
    let uncaptioned: Vec<&str> = words
        .iter()
        .filter(|(start, end, _)| {
            let middle = (start + end) / 2;
            !clips.iter().any(|clip| (clip.start_us..clip.start_us + clip.duration_us).contains(&middle))
        })
        .map(|word| word.2.as_str())
        .collect();
    if !uncaptioned.is_empty() {
        problems.push(format!("{} words without a caption: {}", uncaptioned.len(), uncaptioned.join(" ")));
    }
    for track in project.tracks.iter().filter(|track| track.is_captions()) {
        let mut captions: Vec<_> = track
            .clips
            .iter()
            .filter_map(|clip| match &clip.content {
                ClipContent::Text { text, style, .. } => Some((clip.start_us, text, style.letter_case)),
                _ => None,
            })
            .collect();
        captions.sort_by_key(|caption| caption.0);
        for (i, (at, text, case)) in captions.iter().enumerate() {
            let begins = i == 0 || ends_a_sentence(captions[i - 1].1);
            if begins && *case == LetterCase::None && begins_small(text) {
                problems.push(format!("the caption {text:?} at {:.1} s begins small", *at as f64 / 1e6));
            }
        }
    }
    let texts = clips.iter().filter_map(|clip| match &clip.content {
        ClipContent::Text { text, style, .. } => Some((text, style)),
        _ => None,
    });
    for (text, style) in texts {
        if checks.yellow_word && !style.highlight.as_deref().is_some_and(yellow) {
            problems.push(format!("the caption {text:?} marks the spoken word with {:?}", style.highlight));
        }
        if let Some(most) = checks.max_lines
            && (text.lines().count() > most || style.max_lines.is_none_or(|lines| usize::from(lines) > most))
        {
            problems.push(format!("the caption {text:?} may take more than {most} lines"));
        }
    }
    problems
}

/// From when to when the phrase is said.
fn said_at(words: &[(i64, i64, String)], phrase: &str) -> Option<(i64, i64)> {
    let length = phrase.split_whitespace().count();
    let said = |part: &&[(i64, i64, String)]| {
        spoken(&part.iter().map(|word| word.2.as_str()).collect::<Vec<_>>().join(" ")) == phrase
    };
    words.windows(length).find(said).map(|part| (part[0].0, part[length - 1].1))
}

fn content_problems(project: &Project, words: &[(i64, i64, String)], checks: &Checks) -> Vec<String> {
    let mut problems = Vec::new();
    let said = spoken(&words.iter().map(|word| word.2.as_str()).collect::<Vec<_>>().join(" "));
    for phrase in &checks.once {
        match said.matches(phrase.as_str()).count() {
            1 => {}
            0 => problems.push(format!("{phrase:?} is gone")),
            times => problems.push(format!("{phrase:?} is still said {times} times")),
        }
    }
    problems.extend(checks.never.iter().filter(|p| said.contains(p.as_str())).map(|p| format!("{p:?} is still there")));
    problems.extend(checks.keep.iter().filter(|p| !said.contains(p.as_str())).map(|p| format!("{p:?} is gone")));
    if let Some(most) = checks.max_gap_s {
        let long = |pair: &&[(i64, i64, String)]| {
            pair[1].0 - pair[0].1 > us(most) && !checks.sound_after.contains(&spoken(&pair[0].2))
        };
        for pair in words.windows(2).filter(long) {
            let (at, gap) = (pair[0].1 as f64 / 1e6, (pair[1].0 - pair[0].1) as f64 / 1e6);
            problems.push(format!("a pause of {gap:.1} s is left at {at:.1} s"));
        }
    }
    let duration = project.duration_us();
    if let Some(most) = checks.max_duration_s
        && duration > us(most)
    {
        problems.push(format!("the video is {:.1} s long, over {most} s", duration as f64 / 1e6));
    }
    if let Some(title) = &checks.title {
        let (from, to) = (us(title.from_s), us(title.to_s));
        let shown = project.tracks.iter().filter(|track| !track.is_captions()).flat_map(|t| &t.clips).any(|clip| {
            matches!(&clip.content, ClipContent::Text { text, .. } if spoken(text).contains(&title.text))
                && clip.start_us <= from
                && clip.start_us + clip.duration_us >= to
        });
        if !shown {
            problems
                .push(format!("the title {:?} is not on screen from {} to {} s", title.text, title.from_s, title.to_s));
        }
    }
    for picture in &checks.pictures {
        let Some((from, to)) = said_at(words, &picture.over) else {
            problems.push(format!("{:?} is not said, so {} cannot show over it", picture.over, picture.name));
            continue;
        };
        let named = |path: &str| Path::new(path).file_name().is_some_and(|name| *name == *picture.name);
        let asset = project.assets.iter().find(|asset| named(&asset.path));
        let shown = project.tracks.iter().flat_map(|track| &track.clips).any(|clip| {
            matches!(&clip.content, ClipContent::Media { asset_id, .. } if asset.is_some_and(|a| &a.id == asset_id))
                && clip.duration_us >= 1_000_000
                && clip.start_us < to
                && clip.start_us + clip.duration_us > from
        });
        if !shown {
            problems.push(format!("{} is not shown over {:?}", picture.name, picture.over));
        }
    }
    problems
}

/// The project as the user has it before the message: the media on the main track, the files not used yet, and the
/// words already recognised.
fn prepare(spec: &Spec) -> PathBuf {
    let project = spec.dir.join("Video.nuzky");
    let media = spec.timeline.iter().map(|media| &media.path);
    let made = std::process::Command::new(env!("CARGO_BIN_EXE_nuzky")).arg("new").arg(&project).args(media).output();
    let made = made.unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let backend = Backend::open(&project, true, spec.dir.join("cache")).unwrap();
    if !spec.unused.is_empty() {
        let run = structured(&backend, "begin_run", json!({"label": "Import"}))["run_id"].clone();
        let paths: Vec<_> = spec.unused.iter().map(|media| &media.path).collect();
        structured(&backend, "import_media", json!({"run_id": run, "paths": paths}));
        structured(&backend, "end_run", json!({"run_id": run, "action": "keep"}));
    }
    let assets = backend.host.session.state().unwrap().project.assets;
    for media in spec.timeline.iter().chain(&spec.unused) {
        let Some(mut record) = media.transcript.clone() else { continue };
        let name = media.path.file_name().unwrap();
        let asset = assets.iter().find(|asset| Path::new(&asset.path).file_name() == Some(name)).unwrap();
        record.fingerprint = backend.host.transcripts.fingerprint(asset).unwrap();
        record.duration_us = asset.duration_us;
        backend.host.transcripts.put(asset, &record).unwrap();
    }
    backend.disconnect().unwrap();
    project
}

/// The message in the AI panel, sent as src-tauri/src/agent_panel.rs sends it. Gives the answer and the turn's end.
fn in_panel(spec: &Spec, host: &Arc<Host>, project: &Path, steps: &mut Vec<Value>) -> (String, String, bool) {
    let panel = AgentPanel::default();
    let state = host.session.state().unwrap();
    let context: PromptContext = serde_json::from_value(json!({"selection": null, "playhead_us": 0})).unwrap();
    let prompt = message(&spec.dir.join("cache"), &spec.prompt, &context, &state.project).unwrap();
    let chatgpt = spec.agent == "chatgpt";
    let phone = spec.agent == "claude-phone";
    let agent = match spec.agent.as_str() {
        "chatgpt" => AgentId::ChatGpt,
        "codex" => AgentId::Codex,
        "opencode" => AgentId::Opencode,
        _ => AgentId::Claude,
    };
    let conversation = panel.conversation(host, project, &new_id(), agent, Some(&spec.model), chatgpt || phone);
    let (tx, rx) = mpsc::channel();
    let emit = move |event: AgentEvent| {
        let _ = tx.send(event);
    };
    let (model, effort) = (spec.model.clone(), Some(spec.effort.clone()));
    let turn = if chatgpt {
        let key = spec.key.clone();
        let request = ChatGptRequest {
            api: spec.api.clone(),
            model,
            effort,
            guide: nuzky_mcp::instructions(),
            tools: nuzky_mcp::tool_list().unwrap(),
            prompt,
            history: conversation.history,
            token: Arc::new(move |_| Ok(key.clone())),
            run: in_app_tools(host.clone(), project, conversation.owner, None).unwrap(),
        };
        Turn::chatgpt(request, emit)
    } else if phone {
        let mut tools = nuzky_mcp::tool_list().unwrap();
        tools.as_array_mut().unwrap().retain(|tool| !spec.left_out.iter().any(|name| tool["name"] == **name));
        let request = ClaudeRequest {
            api: spec.api.clone(),
            key: spec.key.clone(),
            model,
            effort,
            guide: format!("{}\n\n{}", nuzky_mcp::instructions(), spec.guide_note),
            tools,
            prompt,
            history: conversation.history,
            run: for_claude(in_app_tools(host.clone(), project, conversation.owner, None).unwrap()),
        };
        Turn::claude_api(request, emit)
    } else {
        let found = nuzky_agent::find(agent);
        let runtime = std::env::var("XDG_RUNTIME_DIR").expect("scripts/isolated.sh sets XDG_RUNTIME_DIR");
        Turn::start(
            TurnRequest {
                agent,
                exe: found.path.expect("Claude Code is not installed"),
                version: found.version,
                session: conversation.session,
                resume: false,
                fork_of: None,
                model: Some(model),
                effort,
                prompt,
                cwd: Path::new(&runtime).join("nuzky-agent"),
                mcp: McpServer {
                    command: env!("CARGO_BIN_EXE_nuzky").into(),
                    args: ["mcp", "--project", &project.to_string_lossy(), "--allow-write"].map(str::to_owned).into(),
                    env: vec![
                        ("XDG_RUNTIME_DIR".into(), runtime),
                        (nuzky_mcp::bridge::CONVERSATION_VAR.into(), conversation.owner),
                    ],
                    // As agent_panel.rs does: the others read them from the MCP server.
                    tools: if agent == AgentId::Opencode { nuzky_mcp::tool_list().unwrap() } else { Value::Null },
                    instructions: match agent {
                        AgentId::Claude => nuzky_mcp::instructions(),
                        AgentId::Codex => nuzky_mcp::instructions_with_topics(),
                        _ => String::new(),
                    },
                },
            },
            emit,
        )
    }
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(spec.timeout_s);
    let mut answer = String::new();
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(AgentEvent::Text { text }) => answer.push_str(&text),
            Ok(AgentEvent::Tool { id, name, status, .. }) => {
                if !answer.is_empty() && !answer.ends_with('\n') {
                    answer.push('\n');
                }
                steps.push(json!({"id": id, "tool": name, "status": status}));
            }
            Ok(end @ AgentEvent::Done { stopped: false }) => return (answer, format!("{end:?}"), true),
            Ok(end @ (AgentEvent::Done { .. } | AgentEvent::Error { .. })) => {
                return (answer, format!("{end:?}"), false);
            }
            Ok(_) => {}
            Err(_) => {
                turn.end();
                return (answer, format!("not done in {} s", spec.timeout_s), false);
            }
        }
    }
}

/// The message in a terminal, to Claude Code set up as Connect sets it up. A step that is not Nuzky's would ask the
/// user, so it is refused, as `claude -p` does.
fn in_terminal(spec: &Spec) -> (String, String, bool) {
    let settings = std::env::var("CLAUDE_CONFIG_DIR").expect("scripts/token-usage.py sets CLAUDE_CONFIG_DIR");
    let server = json!({"command": env!("CARGO_BIN_EXE_nuzky"), "args": ["mcp", "--current", "--allow-write"]});
    std::fs::write(Path::new(&settings).join(".claude.json"), json!({"mcpServers": {"nuzky": server}}).to_string())
        .unwrap();
    // Outside the home folder and any repository, whose CLAUDE.md files Claude Code would read.
    let runtime = std::env::var("XDG_RUNTIME_DIR").expect("scripts/isolated.sh sets XDG_RUNTIME_DIR");
    let folder = Path::new(&runtime).join("terminal");
    std::fs::create_dir_all(&folder).unwrap();
    let log = spec.dir.join("claude.jsonl");
    let exe = nuzky_agent::find(AgentId::Claude).path.expect("Claude Code is not installed");
    let mut child = std::process::Command::new(exe)
        .args(["-p", "--output-format", "stream-json", "--verbose", "--allowedTools", "mcp__nuzky"])
        .args(["--model", &spec.model, "--effort", &spec.effort, "--", &spec.prompt])
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::fs::File::create(spec.dir.join("claude.err")).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(spec.timeout_s);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let lines = std::fs::read_to_string(log).unwrap();
    let last = lines.lines().rev().find_map(|line| serde_json::from_str::<Value>(line).ok()).unwrap_or_default();
    let done = status.success() && last["type"] == "result" && last["is_error"] == false;
    (last["result"].as_str().unwrap_or_default().to_owned(), format!("{status}, {}", last["subtype"]), done)
}

#[test]
#[ignore = "needs a model API; run scripts/token-usage.py"]
fn one_message_to_an_agent() {
    let Ok(spec) = std::env::var("NUZKY_TOKENS_SPEC") else {
        eprintln!("Skipped: scripts/check.sh runs every ignored test, and this one pays for a model");
        return;
    };
    let spec: Spec = serde_json::from_slice(&std::fs::read(spec).unwrap()).unwrap();
    let path = prepare(&spec);
    let session = ProjectSession::open(&path, Mode::Write, None).unwrap();
    let host = Arc::new(Host::new(session, spec.dir.join("cache")).unwrap());
    let before = host.session.state().unwrap();
    let app = Listener::start(host.clone(), Arc::new(AtomicBool::new(true))).unwrap();
    let started = Instant::now();
    // What the panel shows of the agent's work.
    let mut steps = Vec::new();
    let (answer, end, done) =
        if spec.agent == "claude-terminal" { in_terminal(&spec) } else { in_panel(&spec, &host, &path, &mut steps) };
    let seconds = started.elapsed().as_secs_f64();
    drop(app);

    let state = host.session.state().unwrap();
    let reader = Client { id: new_id(), access: Access::Write };
    let backend = Backend::shared(host.clone(), &path, reader).unwrap().answering_jobs();
    let (project, checks) = (&state.project, &spec.checks);
    let words = words(&host, project);
    let mut problems = content_problems(project, &words, checks);
    if let Some(aspect) = checks.aspect {
        problems.extend(picture_problems(project, aspect));
    }
    if checks.captions {
        problems.extend(caption_problems(project, &words, checks));
    }
    if checks.whole_words {
        problems.extend(cut_words(&backend, project.duration_us()));
    }
    if checks.same_duration && project.duration_us() != before.project.duration_us() {
        problems.push(format!("the video went from {} to {} us", before.project.duration_us(), project.duration_us()));
    }
    if checks.unchanged && serde_json::to_value(project).unwrap() != serde_json::to_value(&before.project).unwrap() {
        problems.push("the project changed".into());
    }
    if state.open_run.is_some() {
        problems.push("the agent left its run open".into());
    }
    let result = json!({
        "done": done,
        "stills": stills(project),
        "end": end,
        "seconds": seconds,
        "answer": answer,
        "steps": steps,
        "problems": problems,
        "revision": state.stamp.revision,
        "duration_s": project.duration_us() as f64 / 1e6,
        "said": words.iter().map(|word| word.2.as_str()).collect::<Vec<_>>().join(" "),
    });
    std::fs::write(spec.dir.join("result.json"), serde_json::to_string_pretty(&result).unwrap()).unwrap();
}
