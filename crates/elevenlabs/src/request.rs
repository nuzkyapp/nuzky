//! Requests to ElevenLabs and its errors in plain words. Its answers are told apart by the `code` in their body: a key it
//! does not know comes back as HTTP 400 (seen on 31 Dec 2026), not as the 401 its documentation names.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

pub(crate) const TEST_SERVER: &str = "http://127.0.0.1:";
const POLL: Duration = Duration::from_millis(100);
const MAX_ANSWER_BYTES: u64 = 256 << 20;
/// Ten minutes of music or a long text take minutes, with nothing sent before the end.
const MAX_WAIT: Duration = Duration::from_secs(10 * 60);

/// No redirect is followed, as the key would go along to wherever it leads.
pub(crate) fn agent(api: &str, wait: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(!api.starts_with(TEST_SERVER))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION"), " (https://nuzky.app)"))
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(wait))
        .timeout_recv_body(Some(wait))
        .build()
        .into()
}

/// The answer to a request made for `what`, such as "make music", or why there is none.
pub(crate) fn answer(response: Result<ureq::http::Response<ureq::Body>, ureq::Error>, what: &str) -> Result<Vec<u8>> {
    let mut response = response.map_err(|error| unreached(&error))?;
    let mut bytes = Vec::new();
    let read = response.body_mut().with_config().limit(MAX_ANSWER_BYTES).reader().read_to_end(&mut bytes);
    read.map_err(|error| {
        anyhow!("OFFLINE: The answer from ElevenLabs stopped. Check your internet connection. ({error})")
    })?;
    let status = response.status().as_u16();
    if (200..300).contains(&status) { Ok(bytes) } else { Err(refused(status, &bytes, what)) }
}

fn unreached(error: &ureq::Error) -> anyhow::Error {
    anyhow!("OFFLINE: Can't reach ElevenLabs. Check your internet connection. ({error})")
}

fn refused(status: u16, body: &[u8], what: &str) -> anyhow::Error {
    #[derive(Deserialize, Default)]
    struct Detail {
        #[serde(default)]
        code: String,
        #[serde(default)]
        status: String,
        #[serde(default)]
        message: String,
    }
    let detail = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|mut body| serde_json::from_value::<Detail>(body["detail"].take()).ok())
        .unwrap_or_default();
    let code = if detail.code.is_empty() { &detail.status } else { &detail.code };
    match (code.as_str(), status) {
        ("invalid_api_key" | "missing_api_key" | "unauthorized" | "sign_in_required", _) => {
            anyhow!("ELEVENLABS_KEY: ElevenLabs doesn't know this API key. Copy it again, or make a new one.")
        }
        ("insufficient_permissions" | "missing_permissions", _) => {
            anyhow!(
                "KEY_NOT_ALLOWED: This ElevenLabs key may not {what}. Allow it for the key at ElevenLabs, or make a new key."
            )
        }
        ("insufficient_credits" | "quota_exceeded", _) | (_, 402) => {
            anyhow!("OUT_OF_CREDITS: Your ElevenLabs account or this key has too few credits left to {what}.")
        }
        ("feature_not_available" | "subscription_required", _) => {
            anyhow!("PLAN_NEEDED: Your ElevenLabs plan can't {what}.{}", said(&detail.message))
        }
        (_, 429) => anyhow!("RATE_LIMITED: ElevenLabs is busy with other requests. Try again in a minute."),
        (_, 401) => anyhow!("ELEVENLABS_KEY: ElevenLabs doesn't accept this API key."),
        (_, 500..) => {
            anyhow!("SOURCE_FAILED: ElevenLabs couldn't {what} just now (HTTP {status}). Try again in a minute.")
        }
        _ => anyhow!("ELEVENLABS_REFUSED: ElevenLabs didn't {what}.{}", said(&detail.message)),
    }
}

/// What ElevenLabs says about it, on one line and short.
pub(crate) fn said(message: &str) -> String {
    let words: Vec<&str> = message.split_whitespace().collect();
    if words.is_empty() {
        String::new()
    } else {
        format!(" It says: {}", words.join(" ").chars().take(300).collect::<String>())
    }
}

pub(crate) fn get<T: DeserializeOwned>(api: &str, key: &str, path: &str, what: &str) -> Result<T> {
    let request = agent(api, Duration::from_secs(20)).get(format!("{api}{path}")).header("xi-api-key", key);
    read(&answer(request.call(), what)?)
}

pub(crate) fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).context("SOURCE_FAILED: ElevenLabs sent something unexpected")
}

/// Posts `body` and answers what comes back; `cancel` ends the wait at once, though ElevenLabs may still charge for it.
pub(crate) fn post(
    api: &str,
    key: &str,
    path: &str,
    body: Value,
    what: &'static str,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    let (url, agent, key) = (format!("{api}{path}"), agent(api, MAX_WAIT), key.to_owned());
    apart(cancel, move || {
        let request = agent.post(url).header("xi-api-key", &key).header("content-type", "application/json");
        answer(request.send(body.to_string()), what)
    })
}

/// Downloads a file ElevenLabs answered with the address of. It lies in its storage, so the key stays here.
pub(crate) fn fetch(api: &str, url: &str, what: &'static str, cancel: &AtomicBool) -> Result<Vec<u8>> {
    let testing = api.starts_with(TEST_SERVER) && url.starts_with(api);
    anyhow::ensure!(
        url.starts_with("https://") || testing,
        "SOURCE_FAILED: ElevenLabs answered with an address Nuzky does not download from"
    );
    let (url, agent) = (url.to_owned(), agent(api, MAX_WAIT));
    apart(cancel, move || answer(agent.get(url).call(), what))
}

/// Runs `work` on a thread of its own, so `cancel` stops the wait within 100 ms while a server keeps silent.
pub(crate) fn apart<T: Send + 'static>(
    cancel: &AtomicBool,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("elevenlabs".into()).spawn(move || tx.send(work()).ok())?;
    loop {
        match rx.recv_timeout(POLL) {
            Ok(done) => return done,
            Err(RecvTimeoutError::Timeout) => stopped(cancel)?,
            Err(RecvTimeoutError::Disconnected) => {
                bail!("SOURCE_FAILED: The request to ElevenLabs stopped unexpectedly")
            }
        }
    }
}

pub(crate) fn stopped(cancel: &AtomicBool) -> Result<()> {
    anyhow::ensure!(!cancel.load(Ordering::Relaxed), "CANCELLED: stopped");
    Ok(())
}
