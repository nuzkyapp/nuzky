use nuzky_agent::*;
use std::time::{Duration, Instant};
fn main() {
    let which = std::env::args().nth(1).unwrap();
    let model = std::env::args().nth(2);
    let id = if which == "codex" { AgentId::Codex } else { AgentId::Opencode };
    let info = find(id);
    println!("FOUND {info:?} signed_in={:?}", info.path.as_deref().map(|p| signed_in(id, p)));
    let Some(exe) = info.path else { return };
    let stub = std::env::current_dir().unwrap().join("crates/agent/examples/stub.mjs");
    let (tx, rx) = std::sync::mpsc::channel();
    let node = if cfg!(windows) { "C:\\Program Files\\nodejs\\node.exe" } else { "node" };
    let began = Instant::now();
    let turn = Turn::start(
        TurnRequest {
            agent: id, exe, session: "x".into(), resume: false, model, effort: None,
            prompt: "Say hi".into(),
            cwd: std::env::temp_dir().join("nuzky-agent"),
            mcp: McpServer { command: node.into(), args: vec![stub.to_string_lossy().into_owned()],
                env: vec![("NUZKY_DATA_DIR".into(), "C:\\Users\\a b\\x".into())], tools: serde_json::Value::Null, instructions: String::new() },
        },
        move |e| { tx.send(e).ok(); },
    );
    let turn = match turn { Ok(t) => t, Err(e) => { println!("START FAILED {e:#}"); return } };
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(90)) {
        println!("{:.1}s {e:?}", began.elapsed().as_secs_f32());
    }
    println!("running after: {}", turn.running());
}
