// Temporary driver around Turn::start; not part of the change.
use nuzky_agent::*;
use std::time::{Duration, Instant};
fn main() {
    let var = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    let info = find(AgentId::Opencode);
    println!("FOUND {:?} {:?}", info.path, info.version);
    let Some(exe) = info.path else { return };
    let cwd = var("PROBE_CWD").map_or_else(|| std::env::temp_dir().join("nuzky-agent"), Into::into);
    if var("PROBE_MODELS").is_some() {
        let began = Instant::now();
        println!(
            "MODELS {:?} in {:.1}s",
            opencode_models(&exe, info.version.as_deref(), &cwd),
            began.elapsed().as_secs_f32()
        );
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let mut prompt: Message = var("PROBE_TEXT").unwrap_or("- say hi".into()).as_str().into();
    prompt.images = var("PROBE_IMAGE").into_iter().map(Into::into).collect();
    let stop = var("PROBE_STOP").map(|s| Duration::from_secs_f32(s.parse().unwrap()));
    let began = Instant::now();
    let turn = Turn::start(
        TurnRequest {
            agent: AgentId::Opencode,
            exe,
            version: info.version,
            session: var("PROBE_SESSION").unwrap_or("6f1b1f0e-0000-4000-8000-0123456789ab".into()),
            resume: var("PROBE_SESSION").is_some(),
            model: var("PROBE_MODEL"),
            effort: None,
            prompt,
            cwd,
            mcp: McpServer {
                command: var("PROBE_NODE").unwrap_or("node".into()).into(),
                args: vec![var("PROBE_STUB").unwrap(), "nuzky".into(), var("PROBE_MCPLOG").unwrap()],
                env: vec![("NUZKY_DATA_DIR".into(), "/a b/x".into())],
                tools: serde_json::Value::Null,
                instructions: String::new(),
            },
        },
        move |e| {
            tx.send(e).ok();
        },
    );
    let turn = match turn {
        Ok(t) => t,
        Err(e) => {
            println!("START FAILED {e:#}");
            return;
        }
    };
    let mut stopped = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(e) => println!("{:.1}s {}", began.elapsed().as_secs_f32(), serde_json::to_string(&e).unwrap()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) if began.elapsed() > Duration::from_secs(45) => {
                println!("NO END after 45 s");
                turn.stop();
                std::thread::sleep(Duration::from_secs(3));
                break;
            }
            Err(_) => {}
        }
        if !stopped && stop.is_some_and(|s| began.elapsed() > s) {
            stopped = true;
            println!("{:.1}s STOP", began.elapsed().as_secs_f32());
            turn.stop();
        }
    }
    println!("running after: {}", turn.running());
    if stopped {
        std::thread::sleep(Duration::from_millis(3500));
    }
}
