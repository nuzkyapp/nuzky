//! Sending a recording as a form. ElevenLabs charges once the whole of it is there.

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use crate::{ElevenLabs, request};

/// Sending that gets no further for this long has lost its connection.
const STALLED: Duration = Duration::from_secs(60);
/// The longest wait for an answer once the whole recording is there.
const MAX_ANSWER: Duration = Duration::from_secs(30 * 60);

/// What hears, on the thread that sends, how the request goes on, also when nobody waits for it any more.
pub trait Told: Send + 'static {
    /// The whole recording is there, so it is charged unless ElevenLabs refuses it.
    fn all_sent(&mut self) {}
    fn answered(&mut self, _answer: &Result<Vec<u8>>) {}
}

impl Told for () {}

pub(crate) struct Upload<'a> {
    pub path: &'static str,
    /// What it is for, such as "dub".
    pub what: &'static str,
    pub fields: Vec<(&'static str, &'a str)>,
    pub sound: &'a Path,
    /// How long the answer is still waited for after a stop, once the whole recording is there.
    pub last_answer: Duration,
}

impl Upload<'_> {
    /// Sends the recording and waits for the answer. `sent` hears the share of it that is gone, in percent. A stop before
    /// the last byte ends the request; after it the request goes on by itself, and `told` hears what comes of it.
    pub fn send(
        self,
        labs: &ElevenLabs,
        cancel: &AtomicBool,
        sent: &mut dyn FnMut(u8),
        told: impl Told,
    ) -> Result<Vec<u8>> {
        let Self { path, what, fields, sound, last_answer } = self;
        let file = File::open(sound).context("Reading the sound to send")?;
        let length = file.metadata()?.len();
        let boundary = format!("nuzky-{}", uuid::Uuid::new_v4().simple());
        let mut head: String = fields
            .iter()
            .map(|(name, value)| {
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
            })
            .collect();
        let kind = sound.extension().and_then(|e| e.to_str()).unwrap_or("flac").to_ascii_lowercase();
        // The user's file name stays here.
        head += &format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"speech.{kind}\"\r\nContent-Type: audio/{kind}\r\n\r\n"
        );
        let tail = format!("\r\n--{boundary}--\r\n");
        let total = head.len() as u64 + length + tail.len() as u64;
        let (stop, gone) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let body = Cursor::new(head).chain(file.take(length)).chain(Cursor::new(tail));
        let mut body = Sending { body, sent: gone.clone(), total, stop: stop.clone(), told };
        let (key, api) = (labs.key()?, labs.api.clone());
        let done = std::thread::Builder::new().name("elevenlabs-send".into()).spawn(move || {
            let request = request::agent(&api, MAX_ANSWER)
                .post(format!("{api}{path}"))
                .header("xi-api-key", &key)
                .header("content-type", format!("multipart/form-data; boundary={boundary}"))
                .header("content-length", total.to_string());
            let answer = request::answer(request.send(ureq::SendBody::from_reader(&mut body)), what);
            body.told.answered(&answer);
            answer
        })?;
        let (mut before, mut moved, mut stopping) = (0, Instant::now(), None::<Instant>);
        while !done.is_finished() {
            std::thread::sleep(Duration::from_millis(50));
            let now = gone.load(Ordering::Relaxed);
            if now != before {
                let percent = |bytes: u64| (bytes * 100 / total) as u8;
                if percent(now) != percent(before) {
                    sent(percent(now));
                }
                (before, moved) = (now, Instant::now());
            }
            if cancel.load(Ordering::Relaxed) {
                stopping.get_or_insert_with(Instant::now);
            }
            let over = match (before >= total, stopping) {
                (false, Some(_)) => true,
                (false, None) => moved.elapsed() > STALLED,
                (true, Some(since)) => since.elapsed() >= last_answer,
                (true, None) => moved.elapsed() > MAX_ANSWER,
            };
            if over {
                stop.store(true, Ordering::Relaxed);
                request::stopped(cancel)?;
                bail!("OFFLINE: Sending the speech to ElevenLabs got stuck. Check your internet connection.");
            }
        }
        let answer = done.join().map_err(|_| anyhow!("SOURCE_FAILED: Sending to ElevenLabs stopped unexpectedly"))?;
        if answer.is_err() {
            request::stopped(cancel)?;
        }
        answer
    }
}

/// The body on its way, which counts how much is gone and ends with an error once stopped before the last byte.
struct Sending<R, T> {
    body: R,
    sent: Arc<AtomicU64>,
    total: u64,
    stop: Arc<AtomicBool>,
    told: T,
}

impl<R: Read, T: Told> Read for Sending<R, T> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.sent.load(Ordering::Relaxed) < self.total && self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        let read = self.body.read(buffer)?;
        let before = self.sent.fetch_add(read as u64, Ordering::Relaxed);
        if before < self.total && before + read as u64 >= self.total {
            self.told.all_sent();
        }
        Ok(read)
    }
}
