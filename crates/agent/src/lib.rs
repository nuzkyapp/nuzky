//! Runs the agent for one turn of Nuzky's AI panel; one process serves one message and the next continues the
//! conversation with the agent's own resume.
//!
//! On a computer: Claude Code as `claude -p` and Codex as `codex exec --json`, each with its built-in tools off but its
//! provider's web search, and Nuzky's MCP server for everything else; `opencode run --format json` with Nuzky's tools
//! alone; Gemini as Antigravity CLI's `agy` in print mode, as a custom agent with Nuzky's tools and Google's web search.
//! A phone runs no other program, so none of these is in its app.
//!
//! In Nuzky itself: ChatGPT on the user's ChatGPT sign-in, with Nuzky's tools and OpenAI's web search as its only tools,
//! and, on the phone, Claude on the user's Anthropic API key and the models of OpenRouter on the user's key. Every search
//! shows as a step.
//!
//! See docs/AI-ARCHITECTURE.md, "AI panel".

mod agent_id;
mod anthropic;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod antigravity;
mod ask;
mod chatgpt;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod claude;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod codex;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod discover;
mod event;
mod flatpak;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod installed;
mod offer;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod offered_list;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod opencode;
mod openrouter;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod sound;
mod turn;
mod user_env;

pub use agent_id::AgentId;
pub use anthropic::{ClaudeRequest, Service, check_key, forget_thinking};
pub use ask::{Asked, ask};
pub use chatgpt::{ChatGptRequest, Tools};
#[cfg(all(unix, not(any(target_os = "ios", target_os = "android"))))]
pub use discover::terminal_path;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use discover::{AgentInfo, SignIn, find, run, run_with_input, run_without_path, signed_in};
#[cfg(windows)]
pub use discover::{kill_tree, no_window};
pub use event::{AgentEvent, ErrorCode, ToolStatus};
pub use flatpak::{Sandbox, hidden, in_work_dir, on_host, one_file_only, runtime_dir, sandbox, videos, work_dir};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use installed::{McpServer, TurnRequest, gets_whole};
pub use offer::{
    GIVEN_VAR, OFFERED_VAR, definition as tool_definition, keep_offered, named as tools_named, needed as needed_tools,
};
pub use openrouter::{LONGEST_EFFECT_SECONDS, OpenRouter, company as sound_company, dollars as sound_dollars};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use sound::{available as makes_sounds, make as make_sound};
pub use turn::{INSTRUCTED_VAR, LONGEST_WAIT_S, Message, Turn, WAIT_VAR};
#[cfg(target_os = "linux")]
pub use user_env::in_appimage;
pub use user_env::{executable, user_command, user_var};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use {
    antigravity::{ANSWER_BYTES as ANTIGRAVITY_ANSWER_BYTES, models as antigravity_models},
    opencode::models as opencode_models,
};

/// ChatGPT makes sounds only through Codex, which no phone runs.
#[cfg(any(target_os = "ios", target_os = "android"))]
pub fn make_sound(_: &str, _: f64, _: &dyn Fn() -> bool) -> anyhow::Result<String> {
    anyhow::bail!("CODEX_MISSING: ChatGPT makes sounds only on a computer with Codex.")
}
