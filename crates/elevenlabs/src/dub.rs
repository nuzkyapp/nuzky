//! Dubbing a recording into another language. ElevenLabs charges once the recording is sent and a dub it began goes on
//! there when Nuzky stops waiting, so the project it made is told at once: whoever keeps its id can come back for the dub
//! without paying again.

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::{ElevenLabs, request};

const DUB: &str = "dub";
const MODEL: &str = "dubbing_v2.5";
const LOOK_AGAIN: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_secs(5) };
/// A dub that takes longer than this is stuck.
const MAX_WAIT: Duration = Duration::from_secs(3 * 60 * 60);
/// Sending that gets no further for this long has lost its connection.
const STALLED: Duration = Duration::from_secs(60);
/// The longest wait for the project once the whole recording is there, and the longest after a stop.
const MAX_ANSWER: Duration = Duration::from_secs(10 * 60);
const LAST_ANSWER: Duration = Duration::from_secs(20);
/// How often in a row asking may fail before the wait ends, as a connection drops now and then.
const MAX_FAILED: u32 = 24;

/// What to dub.
pub struct Dub<'a> {
    /// The recording, with only the speech in it.
    pub sound: &'a Path,
    /// The language spoken in it (BCP 47); None has ElevenLabs find out.
    pub from: Option<&'a str>,
    pub to: &'a str,
    /// Whether every speaker keeps their own voice, rather than getting one of ElevenLabs'.
    pub same_voice: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DubStep {
    /// The share of the recording that is sent.
    Sending(u8),
    /// ElevenLabs has it as the project with this id, and it is charged.
    Sent(String),
    /// It listens to what is said.
    Listening,
    Dubbing,
}

pub struct Dubbed {
    /// The dub as FLAC, as long as the recording.
    pub sound: PathBuf,
    /// What it says as WebVTT, timed to the recording.
    pub subtitles: Option<String>,
    /// ElevenLabs did not allow a copy of somebody's voice, so another one speaks for them.
    pub replaced: bool,
}

#[derive(Deserialize)]
struct Warning {
    #[serde(rename = "type", default)]
    kind: String,
}

fn replaces(warnings: &[Warning]) -> bool {
    warnings.iter().any(|warning| warning.kind == "voices_not_permitted")
}

#[derive(Deserialize)]
struct Failure {
    #[serde(default, alias = "error")]
    message: String,
}

#[derive(Deserialize)]
struct Project {
    project_id: String,
    status: String,
    #[serde(default)]
    language_ids: Vec<String>,
    error: Option<Failure>,
    #[serde(default)]
    warnings: Vec<Warning>,
}

#[derive(Deserialize)]
struct Language {
    status: String,
    outputs: Option<Outputs>,
    error: Option<Failure>,
    #[serde(default)]
    warnings: Vec<Warning>,
}

#[derive(Deserialize)]
struct Outputs {
    lossless_audio: Option<String>,
    subtitles: Option<String>,
}

impl ElevenLabs {
    /// Sends the recording and waits for its dub, which goes to `into`.
    pub fn dub(&self, dub: &Dub, into: &Path, cancel: &AtomicBool, step: &mut dyn FnMut(DubStep)) -> Result<Dubbed> {
        let project = self.send(dub, cancel, step)?;
        step(DubStep::Sent(project.clone()));
        self.dubbed(&project, into, cancel, step)
    }

    fn send(&self, dub: &Dub, cancel: &AtomicBool, step: &mut dyn FnMut(DubStep)) -> Result<String> {
        let file = File::open(dub.sound).context("Reading the sound to dub")?;
        let length = file.metadata()?.len();
        let boundary = format!("nuzky-{}", uuid::Uuid::new_v4().simple());
        let mut fields = vec![("target_language", dub.to), ("model_id", MODEL)];
        fields.extend(dub.from.map(|from| ("source_language", from)));
        if !dub.same_voice {
            fields.push(("disable_voice_cloning", "true"));
        }
        let mut head: String = fields
            .iter()
            .map(|(name, value)| {
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
            })
            .collect();
        let kind = dub.sound.extension().and_then(|e| e.to_str()).unwrap_or("flac").to_ascii_lowercase();
        // The user's file name stays here.
        head += &format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.{kind}\"\r\nContent-Type: audio/{kind}\r\n\r\n"
        );
        let tail = format!("\r\n--{boundary}--\r\n");
        let total = head.len() as u64 + length + tail.len() as u64;
        let (stop, sent) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let body = Cursor::new(head).chain(file.take(length)).chain(Cursor::new(tail));
        let mut body = Sending { body, sent: sent.clone(), total, stop: stop.clone() };
        let (key, api) = (self.key()?, self.api.clone());
        let done = std::thread::Builder::new().name("elevenlabs-send".into()).spawn(move || {
            let request = request::agent(&api, MAX_ANSWER)
                .post(format!("{api}/v1/dubbing/project"))
                .header("xi-api-key", &key)
                .header("content-type", format!("multipart/form-data; boundary={boundary}"))
                .header("content-length", total.to_string());
            request::answer(request.send(ureq::SendBody::from_reader(&mut body)), DUB)
        })?;
        let (mut gone, mut moved, mut stopping) = (0, Instant::now(), None::<Instant>);
        while !done.is_finished() {
            std::thread::sleep(Duration::from_millis(50));
            let now = sent.load(Ordering::Relaxed);
            if now != gone {
                let percent = |bytes: u64| (bytes * 100 / total) as u8;
                if percent(now) != percent(gone) {
                    step(DubStep::Sending(percent(now)));
                }
                (gone, moved) = (now, Instant::now());
            }
            if cancel.load(Ordering::Relaxed) {
                stopping.get_or_insert_with(Instant::now);
            }
            // Once all of it is there, the project exists and is charged, so its id is waited for even when stopped.
            let over = match (gone >= total, stopping) {
                (false, Some(_)) => true,
                (false, None) => moved.elapsed() > STALLED,
                (true, Some(since)) => since.elapsed() > LAST_ANSWER,
                (true, None) => moved.elapsed() > MAX_ANSWER,
            };
            if over {
                stop.store(true, Ordering::Relaxed);
                request::stopped(cancel)?;
                bail!("OFFLINE: Sending the speech to ElevenLabs got stuck. Check your internet connection.");
            }
        }
        let answer =
            done.join().map_err(|_| anyhow::anyhow!("SOURCE_FAILED: Sending to ElevenLabs stopped unexpectedly"))?;
        if answer.is_err() {
            request::stopped(cancel)?;
        }
        Ok(request::read::<Project>(&answer?)?.project_id)
    }

    /// Waits for the dub of a project `dub` told about, and puts it to `into`. DUB_GONE says that the account has no such
    /// project, and DUB_FAILED that nothing will come of it.
    pub fn dubbed(
        &self,
        project: &str,
        into: &Path,
        cancel: &AtomicBool,
        step: &mut dyn FnMut(DubStep),
    ) -> Result<Dubbed> {
        ensure!(is_id(project), "INVALID_ARGUMENTS: {project} is not a dubbing project");
        let key = self.key()?;
        let ask = |path: String| {
            let (api, key) = (self.api.clone(), key.clone());
            request::apart(cancel, move || {
                let request = request::agent(&api, Duration::from_secs(20)).get(format!("{api}{path}"));
                request::answer(request.header("xi-api-key", &key).call(), DUB)
            })
        };
        let home = format!("/v1/dubbing/project/{project}");
        let (begun, mut failed, mut language) = (Instant::now(), 0, None::<String>);
        let mut replaced = false;
        loop {
            let look = ask(match &language {
                Some(id) => format!("{home}/language/{id}"),
                None => home.clone(),
            });
            match look {
                Err(error) if passing(&error) && failed < MAX_FAILED => failed += 1,
                Err(error) if error.to_string().starts_with("ELEVENLABS_REFUSED") => {
                    bail!("DUB_GONE: This dub is no longer on your ElevenLabs account.")
                }
                Err(error) => return Err(error),
                Ok(answer) if language.is_none() => {
                    failed = 0;
                    let project: Project = request::read(&answer)?;
                    replaced = replaces(&project.warnings);
                    match project.status.as_str() {
                        "failed" => bail!(not_dubbed(project.error)),
                        "rejected" => {
                            bail!("DUB_FAILED: ElevenLabs doesn't dub this recording, as it breaks its rules.")
                        }
                        "ready" => {
                            let id = project.language_ids.into_iter().next().filter(|id| is_id(id));
                            language = Some(id.context("SOURCE_FAILED: ElevenLabs lost the language to dub into")?);
                            continue;
                        }
                        _ => step(DubStep::Listening),
                    }
                }
                Ok(answer) => {
                    failed = 0;
                    let language: Language = request::read(&answer)?;
                    match (language.status.as_str(), language.outputs) {
                        ("failed", _) => bail!(not_dubbed(language.error)),
                        ("completed" | "stale", Some(Outputs { lossless_audio: Some(sound), subtitles })) => {
                            let dubbed = self.fetch(&sound, subtitles, into, cancel)?;
                            return Ok(Dubbed { replaced: replaced || replaces(&language.warnings), ..dubbed });
                        }
                        _ => step(DubStep::Dubbing),
                    }
                }
            }
            ensure!(
                begun.elapsed() < MAX_WAIT,
                "SOURCE_FAILED: ElevenLabs hasn't finished the dub in three hours. Dub again later to get it without paying twice."
            );
            let until = Instant::now() + LOOK_AGAIN;
            while Instant::now() < until {
                request::stopped(cancel)?;
                std::thread::sleep(LOOK_AGAIN.min(Duration::from_millis(100)));
            }
        }
    }

    /// The signed addresses lead to ElevenLabs' storage, so they are asked without the key.
    fn fetch(&self, sound: &str, subtitles: Option<String>, into: &Path, cancel: &AtomicBool) -> Result<Dubbed> {
        let load = |url: &str| request::fetch(&self.api, url, DUB, cancel);
        let bytes = load(sound)?;
        let subtitles = subtitles.map(|url| load(&url)).transpose()?;
        let part = into.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
        std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, into)).with_context(|| {
            std::fs::remove_file(&part).ok();
            format!("Writing {}. Free some disk space and try again", into.display())
        })?;
        Ok(Dubbed {
            sound: into.to_owned(),
            subtitles: subtitles.map(|vtt| String::from_utf8_lossy(&vtt).into_owned()),
            replaced: false,
        })
    }
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn passing(error: &anyhow::Error) -> bool {
    ["OFFLINE", "RATE_LIMITED", "SOURCE_FAILED"].iter().any(|code| error.to_string().starts_with(code))
}

fn not_dubbed(error: Option<Failure>) -> String {
    format!("DUB_FAILED: ElevenLabs couldn't dub this.{}", request::said(&error.map(|e| e.message).unwrap_or_default()))
}

/// The body on its way, which counts how much is gone and ends with an error once stopped before the last byte.
struct Sending<R> {
    body: R,
    sent: Arc<AtomicU64>,
    total: u64,
    stop: Arc<AtomicBool>,
}

impl<R: Read> Read for Sending<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.sent.load(Ordering::Relaxed) < self.total && self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        let read = self.body.read(buffer)?;
        self.sent.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}
