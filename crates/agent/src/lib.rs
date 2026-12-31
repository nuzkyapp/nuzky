//! Runs the agent for one turn of Nuzky's AI panel. Claude Code runs as `claude -p`, Codex as
//! `codex exec --json`, each with its built-in tools off but its provider's web search, and Nuzky's
//! MCP server for everything else, and OpenCode as `opencode run --format json`, with Nuzky's tools
//! as its only tools, and Gemini as Antigravity CLI's `agy` in print mode, as a custom agent with Nuzky's tools
//! and Google's web search as its only tools; one process serves one message and the next continues the
//! conversation with the agent's own resume. ChatGPT runs in Nuzky on the user's ChatGPT sign-in, with Nuzky's tools
//! and OpenAI's web search as its only tools, and so do, on the phone, Claude on the user's Anthropic API key and the
//! models of OpenRouter on the user's key. Every search shows as a step.
//! See docs/AI-ARCHITECTURE.md, "AI panel".

mod anthropic;
mod antigravity;
mod ask;
mod chatgpt;
mod claude;
mod codex;
mod discover;
mod event;
mod flatpak;
mod offer;
mod opencode;
mod openrouter;
mod sound;
mod turn;
mod user_env;

pub use anthropic::{ClaudeRequest, Service, check_key, forget_thinking};
pub use antigravity::{ANSWER_BYTES as ANTIGRAVITY_ANSWER_BYTES, models as antigravity_models};
pub use ask::{Asked, ask};
pub use chatgpt::{ChatGptRequest, Tools};
pub use codex::INSTRUCTED_VAR;
#[cfg(unix)]
pub use discover::terminal_path;
pub use discover::{AgentId, AgentInfo, SignIn, executable, find, run, run_with_input, run_without_path, signed_in};
#[cfg(windows)]
pub use discover::{kill_tree, no_window};
pub use event::{AgentEvent, ErrorCode, ToolStatus};
pub use flatpak::{Sandbox, hidden, on_host, one_file_only, runtime_dir, sandbox, videos, work_dir};
pub use offer::{OFFERED_VAR, named as tools_named, needed as needed_tools};
pub use opencode::models as opencode_models;
pub use openrouter::{LONGEST_EFFECT_SECONDS, OpenRouter, company as sound_company, dollars as sound_dollars};
pub use sound::make as make_sound;
pub use turn::{LONGEST_WAIT_S, McpServer, Message, Turn, TurnRequest, WAIT_VAR, gets_whole};
#[cfg(target_os = "linux")]
pub use user_env::in_appimage;
pub use user_env::{user_command, user_var};
