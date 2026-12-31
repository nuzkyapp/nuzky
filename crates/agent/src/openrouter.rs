//! A sound made by a model of OpenRouter on the user's own API key: an effect by its speech endpoint
//! (https://openrouter.ai/docs/guides/overview/multimodal/tts), music by a chat completion that streams sound.

use std::cell::Cell;
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Error, Result, anyhow, bail, ensure};
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};

/// Takes a prompt that describes any sound; at most 120 s a request.
const EFFECTS: &str = "bytedance-seed/seed-audio-1-0";
/// Always makes 30 s.
const SHORT_MUSIC: &str = "google/lyria-3-clip-preview";
/// Makes 45 s to 5 min, as long as its prompt says.
const LONG_MUSIC: &str = "google/lyria-4";
const SHORT_MUSIC_SECONDS: f64 = 30.0;
pub const LONGEST_EFFECT_SECONDS: f64 = 120.0;

/// OpenRouter's prices on 31 Dec 2026 (https://openrouter.ai/api/v1/models?output_modalities=all).
const EFFECT_DOLLARS_A_SECOND: f64 = 0.0025;
const SHORT_MUSIC_DOLLARS: f64 = 0.04;
const LONG_MUSIC_DOLLARS: f64 = 0.10;

const TIMEOUT: Duration = Duration::from_secs(10 * 60);
const POLL: Duration = Duration::from_millis(100);
const MAX_BYTES: u64 = 60 << 20;
const MAX_ERROR_BYTES: u64 = 64 << 10;

/// The user's account at OpenRouter: its address, or a test server's, and their API key.
#[derive(Clone)]
pub struct OpenRouter {
    pub api: String,
    pub key: String,
}

/// The company whose AI makes the sound for OpenRouter.
pub fn company(music: bool) -> &'static str {
    if music { "Google" } else { "ByteDance" }
}

/// About what OpenRouter charges for a sound, in dollars.
pub fn dollars(music: bool, seconds: f64) -> f64 {
    match (music, seconds <= SHORT_MUSIC_SECONDS) {
        (false, _) => seconds * EFFECT_DOLLARS_A_SECOND,
        (true, true) => SHORT_MUSIC_DOLLARS,
        (true, false) => LONG_MUSIC_DOLLARS,
    }
}

impl OpenRouter {
    /// The file of the sound `description` asks for, about `seconds` long, and its extension. It is asked for once: a
    /// second request could be charged as well.
    pub fn make_sound(
        &self,
        description: &str,
        music: bool,
        seconds: f64,
        stopped: &dyn Fn() -> bool,
    ) -> Result<(Vec<u8>, &'static str)> {
        let (account, left) = (self.clone(), Arc::new(AtomicBool::new(false)));
        let (url, body) = request(&account.api, description.trim_end_matches('.'), music, seconds);
        let (tx, rx) = mpsc::channel();
        let gone = left.clone();
        std::thread::Builder::new().name("make-sound".into()).spawn(move || {
            tx.send(account.ask(&url, &body, music, &gone)).ok();
        })?;
        let started = Instant::now();
        let bytes = loop {
            match rx.recv_timeout(POLL) {
                Ok(answer) => break answer?,
                Err(RecvTimeoutError::Disconnected) => bail!("SOUND_FAILED: Making the sound stopped unexpectedly."),
                Err(RecvTimeoutError::Timeout) => {}
            }
            let stopped = stopped();
            if stopped || started.elapsed() > TIMEOUT {
                left.store(true, Ordering::Relaxed);
                ensure!(!stopped, "CANCELLED: making the sound stopped");
                bail!("SOUND_FAILED: OpenRouter took too long to make the sound. {MAY_COST}");
            }
        };
        let kind = extension(&bytes);
        Ok((bytes, kind))
    }

    fn ask(&self, url: &str, body: &Value, music: bool, left: &AtomicBool) -> Result<Vec<u8>> {
        let http: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_global(Some(TIMEOUT))
            .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        let body = body.to_string();
        let sent = Cell::new(false);
        let mut leaving = Leaving { body: body.as_bytes(), sent: &sent };
        let answer = http
            .post(url)
            .header("authorization", format!("Bearer {}", self.key))
            .header("content-type", "application/json")
            .header("content-length", body.len().to_string())
            .send(ureq::SendBody::from_reader(&mut leaving));
        let mut response = answer.map_err(|error| if sent.get() { lost(error) } else { unreachable_now(error) })?;
        let status = response.status().as_u16();
        let json =
            response.headers().get("content-type").is_some_and(|kind| kind.as_bytes().starts_with(b"application/json"));
        if status != 200 || json {
            let said = response.body_mut().with_config().limit(MAX_ERROR_BYTES).read_to_string().unwrap_or_default();
            let said: Value = serde_json::from_str(&said).unwrap_or_default();
            let status = if status == 200 { code(&said["error"]) } else { Some(status) };
            return Err(refusal(status, &said["error"], music));
        }
        if music {
            return streamed(BufReader::new(response.into_body().into_reader()), left);
        }
        response.body_mut().with_config().limit(MAX_BYTES).read_to_vec().map_err(lost)
    }
}

fn request(api: &str, description: &str, music: bool, seconds: f64) -> (String, Value) {
    if !music {
        let input = format!(
            "{description}. Only this sound, no spoken words, no singing and no music. {seconds} seconds long."
        );
        return (format!("{api}/audio/speech"), json!({"model": EFFECTS, "input": input, "response_format": "mp3"}));
    }
    let short = seconds <= SHORT_MUSIC_SECONDS;
    let length = if short { String::new() } else { format!(" The whole piece is {seconds} seconds long.") };
    let content = format!("Instrumental only, no vocals. {description}.{length}");
    let body = json!({
        "model": if short { SHORT_MUSIC } else { LONG_MUSIC },
        "modalities": ["text", "audio"],
        "stream": true,
        "messages": [{"role": "user", "content": content}],
    });
    (format!("{api}/chat/completions"), body)
}

/// The sound in a streamed answer, whole or not at all.
fn streamed(lines: impl BufRead, left: &AtomicBool) -> Result<Vec<u8>> {
    let (mut sound, mut ended) = (Vec::new(), false);
    for line in lines.lines() {
        ensure!(!left.load(Ordering::Relaxed), "CANCELLED: making the sound stopped");
        let line = line.map_err(lost)?;
        let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
        if data == "[DONE]" {
            ended = true;
            break;
        }
        let event: Value = serde_json::from_str(data).unwrap_or_default();
        let choice = &event["choices"][0];
        let error = [&event["error"], &choice["error"]].into_iter().find(|error| !error.is_null());
        if let Some(error) = error {
            return Err(refusal(code(error), error, true));
        }
        match choice["finish_reason"].as_str() {
            Some("content_filter") => return Err(refused(true)),
            Some("error") => return Err(refusal(None, &Value::Null, true)),
            Some(_) => ended = true,
            None => {}
        }
        if let Some(part) = choice["delta"]["audio"]["data"].as_str() {
            let part = BASE64_STANDARD.decode(part);
            sound.extend(part.map_err(|_| anyhow!("SOUND_FAILED: OpenRouter sent a damaged sound. Try again."))?);
            ensure!(sound.len() as u64 <= MAX_BYTES, "SOUND_FAILED: OpenRouter sent a file too big for a sound.");
        }
    }
    ensure!(ended, lost("the stream ended early"));
    ensure!(!sound.is_empty(), "SOUND_FAILED: OpenRouter sent no sound. Try again or describe it in another way.");
    Ok(sound)
}

/// A request's body that tells once it began to leave for OpenRouter.
struct Leaving<'a> {
    body: &'a [u8],
    sent: &'a Cell<bool>,
}

impl Read for Leaving<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.sent.set(true);
        self.body.read(buffer)
    }
}

const MAY_COST: &str = "It may have used your credit already.";

fn unreachable_now(error: impl std::fmt::Display) -> Error {
    anyhow!("OFFLINE: Can't reach OpenRouter. Check your internet connection. ({error})")
}

/// The connection broke once OpenRouter could have the request, which then goes on there.
fn lost(error: impl std::fmt::Display) -> Error {
    anyhow!("OFFLINE: The connection to OpenRouter was lost before the sound was whole. {MAY_COST} ({error})")
}

fn code(error: &Value) -> Option<u16> {
    error["code"].as_u64().and_then(|code| u16::try_from(code).ok())
}

fn refused(music: bool) -> Error {
    let rule = if music { " It makes nothing in the style of a named artist and no known song." } else { "" };
    anyhow!("SOUND_REFUSED: The AI refused to make this sound. Describe a different one.{rule}")
}

fn refusal(status: Option<u16>, error: &Value, music: bool) -> Error {
    /// What the services say when a description breaks their rules.
    const RULES: [&str; 10] = [
        "moderat",
        "safety",
        "prohibited",
        "content_blocked",
        "content_policy",
        "blocklist",
        "recitation",
        "refusal",
        "flagged",
        "sensitive",
    ];
    let message = error["message"].as_str().unwrap_or_default();
    // The lines under the first name the request.
    let said = message.lines().next().unwrap_or_default().trim();
    // The rest of the error can quote the description.
    let why = format!("{message} {} {}", error["metadata"]["error_type"], error["code"]).to_lowercase();
    let ruled_out = RULES.iter().any(|rule| why.contains(rule));
    let what = if music { "music" } else { "sound effects" };
    match status {
        Some(401) => {
            anyhow!("KEY_REJECTED: OpenRouter didn't accept your API key. Check it in Settings, AI for editing.")
        }
        Some(402) => anyhow!(
            "USAGE_LIMIT: Your OpenRouter credit has run out. Add credit on OpenRouter's website, then try again."
        ),
        Some(429) => anyhow!("RATE_LIMITED: Too many people use this AI just now. Try again in a minute."),
        Some(400 | 403) if ruled_out => refused(music),
        Some(403) if why.contains("region") || why.contains("country") => {
            anyhow!("SOUND_NOT_OFFERED: The AI that makes {what} isn't available in your country.")
        }
        // OpenRouter says so too when the account's own privacy settings rule the model out.
        Some(404) => anyhow!("SOUND_NOT_OFFERED: OpenRouter offers no AI for {what} to your account: {said}"),
        _ if ruled_out => refused(music),
        Some(408 | 500..) | None => {
            anyhow!("SOUND_FAILED: The AI that makes {what} isn't available just now. Try again in a few minutes.")
        }
        _ if said.is_empty() => {
            anyhow!("SOUND_FAILED: OpenRouter did not make the sound and gave no reason. Try again later.")
        }
        _ => anyhow!("SOUND_FAILED: OpenRouter did not make the sound: {said}"),
    }
}

/// What the bytes say they are; anything else is left to FFmpeg to recognise.
fn extension(bytes: &[u8]) -> &'static str {
    match bytes {
        [b'I', b'D', b'3', ..] | [0xff, 0xe0..=0xff, ..] => "mp3",
        [b'R', b'I', b'F', b'F', ..] => "wav",
        _ => "audio",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_cut_off_on_the_way_is_not_kept() {
        let part = |data: &str| format!("data: {}\n\n", json!({"choices": [{"delta": {"audio": {"data": data}}}]}));
        let whole = format!(": OPENROUTER PROCESSING\n\n{}{}data: [DONE]\n\n", part("SUQz"), part("AAE="));
        let read = |text: &str| streamed(text.as_bytes(), &AtomicBool::new(false));
        assert_eq!(read(&whole).unwrap(), b"ID3\x00\x01");
        assert!(read(&part("SUQz")).unwrap_err().to_string().starts_with("OFFLINE"));
        let blocked = json!({"error": {"code": 400, "message": "Blocked: prohibited_content"}, "choices": [{"finish_reason": "error"}]});
        assert!(read(&format!("data: {blocked}\n\n")).unwrap_err().to_string().starts_with("SOUND_REFUSED"));
    }
}
