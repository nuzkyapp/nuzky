//! Whether an API key of the user's works, asked of the company it belongs to with a request that costs nothing and says
//! nothing about the user or their projects.

use anyhow::Result;
use nuzky_agent::Service;
use nuzky_mcp::elevenlabs::{self, Credits};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Works,
    /// The company doesn't know the key.
    Rejected,
    /// The company takes the key, but its limit or its credit is used up.
    NoCredit,
    /// The company could not be asked, or did not say.
    Unchecked,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCheck {
    pub state: State,
    /// What to know or do about it; after a code, as in an error, when the key does not work.
    pub detail: Option<String>,
    /// What is left at ElevenLabs, when its key may read it.
    pub credits: Option<Credits>,
}

impl KeyCheck {
    fn works(detail: Option<String>) -> Self {
        Self { state: State::Works, detail, credits: None }
    }

    fn failed(error: &anyhow::Error) -> Self {
        let detail = error.to_string();
        let state = match detail.split(':').next() {
            Some("KEY_REJECTED" | "ELEVENLABS_KEY") => State::Rejected,
            Some("OUT_OF_CREDITS") => State::NoCredit,
            _ => State::Unchecked,
        };
        Self { state, detail: Some(detail), credits: None }
    }
}

pub fn ai(service: Service, api: &str, key: &str) -> KeyCheck {
    match nuzky_agent::check_key(service, api, key) {
        Ok(()) => {
            KeyCheck::works(Some(format!("{} doesn't tell Nuzky whether your account has credit.", service.company())))
        }
        Err(error) => KeyCheck::failed(&error),
    }
}

/// What asking ElevenLabs about its key came to.
pub fn elevenlabs(asked: Result<Option<Credits>>) -> KeyCheck {
    match asked {
        Ok(Some(credits)) if credits.used_up() => KeyCheck {
            state: State::NoCredit,
            detail: Some(
                "Your ElevenLabs credits are used up. Add credits at ElevenLabs, or wait until they renew.".into(),
            ),
            credits: Some(credits),
        },
        Ok(Some(credits)) => KeyCheck { credits: Some(credits), ..KeyCheck::works(None) },
        Ok(None) => KeyCheck::works(Some("It may not read how many credits you have left.".into())),
        Err(error) => KeyCheck::failed(&error),
    }
}

pub fn connected_elevenlabs() -> KeyCheck {
    elevenlabs(elevenlabs::labs().check())
}

pub fn freesound() -> KeyCheck {
    match nuzky_mcp::sounds::check_freesound() {
        Ok(()) => KeyCheck::works(None),
        Err(error) => match KeyCheck::failed(&error) {
            check if check.state == State::Rejected => KeyCheck {
                detail: Some("Freesound doesn't know it. Remove it, then copy it again from Freesound.".into()),
                ..check
            },
            check => check,
        },
    }
}
