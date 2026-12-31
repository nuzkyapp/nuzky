use serde::{Deserialize, Serialize};

/// Who answers in the AI panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentId {
    Claude,
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    Opencode,
    Codex,
    Antigravity,
    /// Runs in Nuzky on the user's ChatGPT sign-in, so there is nothing to install or find.
    #[serde(rename = "chatgpt")]
    ChatGpt,
    /// Runs in Nuzky on the user's OpenRouter API key, on the phone.
    #[serde(rename = "openrouter")]
    OpenRouter,
}

impl AgentId {
    pub fn name(self) -> &'static str {
        match self {
            AgentId::Claude => "Claude Code",
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            AgentId::Opencode => "OpenCode",
            AgentId::Codex => "Codex",
            AgentId::Antigravity => "Antigravity CLI",
            AgentId::ChatGpt => "ChatGPT",
            AgentId::OpenRouter => "OpenRouter",
        }
    }
}
