//! The voices of nuzky-speaker, a program of its own (packaging/speaker): the natural ones by MOSS-TTS Local, a model of
//! 4.5 billion parameters, and a person's own by Ming 3.0 (`person`). Each speaks with what it is given of a voice, so
//! the voice stays the same from one sentence to the next. Each time it says a text a little differently, and now and
//! then it skips a word, says something else or stops for seconds; so everything it says is listened to, said again when
//! words are missing or it no longer sounds like the person, and its long pauses are shortened.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;

use super::letters::{Letters, Said as Text};
use super::person::{self, Kept};
use super::voices::{Engine, MING, MOSS, Voice};
use super::{Heard, LEVEL, Listen, PEAK, Piece, Said, Share, written_spans};
use crate::nets::check_cancel;

/// What listens takes sound of this rate.
pub(super) const HEARD_AT: u32 = 16_000;
/// How many times it says a piece until every word is there.
const TRIES: u32 = 4;
/// Of the words of a piece, the share that may still be missing after that. With more it is no longer the text.
const MISSING: f32 = 0.34;
/// The longest pause that stays, in seconds, and what a longer one becomes: after a sentence, after another mark, and
/// between words with none.
const PAUSES: [(f64, f64); 3] = [(0.75, 0.5), (0.5, 0.3), (0.35, 0.15)];
/// Quieter than this share of the voice is a pause.
const QUIET: f32 = 0.06;

/// Why the natural voices, or a person's `own`, do not run on this computer; nothing is downloaded for them then.
pub fn unavailable(own: bool) -> Option<String> {
    here::unavailable(own)
}

/// Apple silicon, whose memory the graphics share.
#[cfg(target_os = "macos")]
mod here {
    use super::{missing, program};

    /// The memory a computer needs for the natural voices, in bytes: they take 7 GB while they read, and the system, the
    /// app and a browser want theirs.
    const NATURAL_NEEDS: u64 = 16_000_000_000;

    /// The same for a person's own voice, which takes 2 GB: every Mac it runs on has it.
    const OWN_NEEDS: u64 = 8_000_000_000;

    pub(super) fn unavailable(own: bool) -> Option<String> {
        let (what, needs, least) =
            if own { ("A voice of your own", OWN_NEEDS, 8) } else { ("The natural voices", NATURAL_NEEDS, 16) };
        let s = if own { "s" } else { "" };
        if !cfg!(target_arch = "aarch64") {
            return Some(format!("{what} run{s} only on a Mac with Apple silicon."));
        }
        let memory = memory();
        if memory < needs {
            let gb = memory.div_ceil(1 << 30);
            return Some(format!("{what} need{s} a Mac with {least} GB of memory. This one has {gb} GB."));
        }
        program().err().map(|error| missing(&error))
    }

    fn memory() -> u64 {
        let mut bytes = 0u64;
        let mut size = size_of::<u64>();
        // SAFETY: the name is NUL-terminated, and `bytes` has the size `size` says, which hw.memsize fills.
        let failed = unsafe {
            libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut bytes).cast(), &mut size, std::ptr::null_mut(), 0)
        };
        if failed == 0 { bytes } else { 0 }
    }

    /// nuzky-speaker takes the graphics by itself.
    pub(super) fn runs_on(_own: bool) -> Vec<String> {
        Vec::new()
    }

    /// There is nothing else to try.
    pub(super) fn leave_graphics() {}

    pub(super) fn left_graphics() -> bool {
        false
    }
}

/// Windows and Linux: the voices read on the graphics, through Vulkan, and a person's own one on the processor where there
/// are none fit for it. How fast they read hangs on how fast the graphics go through the model, so nuzky-speaker measures
/// that on this very computer (docs/research/2027-01-01-voices-on-pcs.md).
#[cfg(not(target_os = "macos"))]
mod here {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use anyhow::{Context, Result, bail};
    use serde::Deserialize;

    use super::{hidden, missing, program};

    /// The memory of a card for the natural voices, which take 6.5 GB of it, and for a person's own, which takes 1.8, in
    /// bytes: cards sold with 8 and with 4 GB.
    const CARD_NEEDS: [f64; 2] = [8e9, 4e9];
    /// Graphics that share the computer's memory leave the rest of it to everything else: a computer sold with 16 GB.
    const SHARED_NEEDS: f64 = 15e9;
    /// A computer sold with 8 GB, for a person's own voice.
    const OWN_NEEDS: f64 = 7e9;
    /// Graphics that go through the model this fast, in bytes a second, take about two minutes for a minute of speech.
    const READS: f64 = 90e9;
    /// With fewer threads than these, making a voice and reading with it takes minutes.
    const OWN_THREADS: usize = 4;
    /// A driver that answers later than this does not work.
    const ANSWERS: Duration = Duration::from_secs(30);

    #[derive(Clone, Deserialize)]
    struct Device {
        backend: String,
        index: usize,
        /// "gpu" for a card with memory of its own, "igpu" for graphics that share the computer's, "cpu".
        kind: String,
        name: String,
        bytes: f64,
        /// How fast graphics go through a model. A processor does not say.
        #[serde(default)]
        reads: f64,
    }

    /// What nuzky-speaker can compute on. Asked once, as nobody puts a card into a running computer.
    fn devices() -> Result<&'static [Device]> {
        static DEVICES: OnceLock<Result<Vec<Device>, String>> = OnceLock::new();
        let devices = DEVICES.get_or_init(|| {
            let asked = ask(false).or_else(|error| {
                log::warn!("nuzky-speaker does not get on with the graphics driver: {error:#}");
                ask(true)
            });
            asked.map_err(|error| format!("{error:#}"))
        });
        devices.as_deref().map_err(|error| anyhow::anyhow!("{error}"))
    }

    /// Without the graphics, a driver that ends nuzky-speaker or never answers still leaves the processor.
    fn ask(without_graphics: bool) -> Result<Vec<Device>> {
        #[derive(Deserialize)]
        struct Answer {
            devices: Vec<Device>,
        }
        let mut command = hidden(&program()?);
        if without_graphics {
            command.env("GGML_DISABLE_VULKAN", "1");
        }
        let mut child = command
            .arg("devices")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("starting nuzky-speaker")?;
        let asked = Instant::now();
        while child.try_wait()?.is_none() {
            if asked.elapsed() > ANSWERS {
                child.kill().ok();
                child.wait().ok();
                bail!("nuzky-speaker did not say what it can compute on");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut said = String::new();
        child.stdout.take().context("nuzky-speaker says nothing")?.read_to_string(&mut said)?;
        let answer: Answer = serde_json::from_str(&said).context("reading what nuzky-speaker can compute on")?;
        for device in &answer.devices {
            log::info!(
                "Voices: {} has {:.1} GB and reads {:.0} GB/s",
                device.name,
                device.bytes / 1e9,
                device.reads / 1e9
            );
        }
        Ok(answer.devices)
    }

    /// The processor's cores, of which more than eight hardly read faster.
    fn threads() -> usize {
        std::thread::available_parallelism().map_or(4, |threads| threads.get() / 2).clamp(4, 8)
    }

    fn memory_fits(device: &Device, own: bool) -> bool {
        if device.kind == "igpu" { shared() >= SHARED_NEEDS } else { device.bytes >= CARD_NEEDS[usize::from(own)] }
    }

    /// The computer's own memory.
    fn shared() -> f64 {
        devices().ok().and_then(|all| all.iter().find(|device| device.kind == "cpu")).map_or(0.0, |device| device.bytes)
    }

    /// The graphics that read fastest of those whose memory holds the model, or else the one nearest to it.
    fn graphics(own: bool) -> Option<&'static Device> {
        let graphics = devices().ok()?.iter().filter(|device| device.kind != "cpu");
        graphics.max_by(|a, b| {
            let fits = |device| (memory_fits(device, own), device.reads);
            fits(a).partial_cmp(&fits(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
    }

    /// Whether the processor has what nuzky-speaker is compiled for (scripts/build-speaker.mjs).
    fn processor_fits() -> bool {
        #[cfg(target_arch = "x86_64")]
        return is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
            && is_x86_feature_detected!("f16c")
            && is_x86_feature_detected!("bmi2");
        #[cfg(not(target_arch = "x86_64"))]
        false
    }

    pub(super) fn unavailable(own: bool) -> Option<String> {
        let what = if own { "A voice of your own needs" } else { "The natural voices need" };
        if !processor_fits() {
            return Some(format!("{what} a processor with AVX2, which this computer's does not have."));
        }
        let devices = match devices() {
            Ok(devices) => devices,
            Err(error) => return Some(missing(&error)),
        };
        let gb = |bytes: f64| (bytes / f64::from(1 << 30)).round();
        if own {
            let processor = devices.iter().find(|device| device.kind == "cpu")?;
            return if processor.bytes < OWN_NEEDS {
                Some(format!("{what} a computer with 8 GB of memory. This one has {} GB.", gb(processor.bytes)))
            } else if std::thread::available_parallelism().is_ok_and(|threads| threads.get() < OWN_THREADS) {
                Some(format!(
                    "{what} a processor that runs {OWN_THREADS} threads at once. This one would take minutes."
                ))
            } else {
                None
            };
        }
        let card = "a graphics card with 8 GB of its own memory";
        match graphics(false) {
            None => Some(format!("{what} {card} and a current driver. Nuzky found no card here.")),
            Some(found) if !memory_fits(found, false) && found.kind == "gpu" => {
                Some(format!("{what} {card}. The {} has {} GB.", found.name, gb(found.bytes)))
            }
            Some(found) if !memory_fits(found, false) || found.reads < READS => {
                Some(format!("{what} {card}. On the {} a minute of speech would take many to read.", found.name))
            }
            Some(_) => None,
        }
    }

    static LEFT: AtomicBool = AtomicBool::new(false);

    /// Has a person's own voice read on the processor until Nuzky starts again.
    pub(super) fn leave_graphics() {
        LEFT.store(true, Ordering::Relaxed);
    }

    pub(super) fn left_graphics() -> bool {
        LEFT.load(Ordering::Relaxed)
    }

    /// The backend, the device and the threads for nuzky-speaker.
    pub(super) fn runs_on(own: bool) -> Vec<String> {
        let fit =
            graphics(own).filter(|found| !own || memory_fits(found, true) && found.reads >= READS && !left_graphics());
        let (backend, index) = fit.map_or(("cpu", 0), |found| (found.backend.as_str(), found.index));
        vec![backend.into(), index.to_string(), threads().to_string()]
    }
}

/// Does `work` with a person's own voice, and once more when nuzky-speaker failed on the graphics, as it then runs on the
/// processor.
pub(super) fn own_or_again<T>(mut work: impl FnMut() -> Result<T>) -> Result<T> {
    let before = here::left_graphics();
    work().or_else(|error| {
        if here::left_graphics() == before {
            return Err(error);
        }
        log::warn!("A voice of one's own failed on the graphics and goes on on the processor: {error:#}");
        work()
    })
}

fn missing(error: &anyhow::Error) -> String {
    log::error!("nuzky-speaker cannot run: {error:#}");
    "The part of Nuzky that runs this voice is missing. Install Nuzky again to get it back.".into()
}

/// A command that opens no console window on Windows.
fn hidden(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
    command
}

/// nuzky-speaker: the installed app's own copy, and for debug builds the one scripts/build-speaker.mjs keeps.
fn program() -> Result<PathBuf> {
    const NAME: &str = if cfg!(windows) { "nuzky-speaker.exe" } else { "nuzky-speaker" };
    /// From the folder of the app's own program.
    const BUNDLED: &str = if cfg!(target_os = "macos") {
        "../Frameworks"
    } else if cfg!(windows) {
        ""
    } else {
        "../lib/Nuzky"
    };
    if let Some(path) = std::env::var_os("NUZKY_SPEAKER") {
        return Ok(path.into());
    }
    let exe = std::env::current_exe().and_then(dunce::canonicalize).context("finding Nuzky")?;
    let bundled = exe.parent().unwrap_or(Path::new(".")).join(BUNDLED).join(NAME);
    let dev = cfg!(debug_assertions).then(|| {
        let deps = option_env!("NUZKY_DEPS").map(PathBuf::from);
        let local = || Some(PathBuf::from(option_env!("LOCALAPPDATA")?).join("Nuzky/build-deps"));
        let home = || Some(PathBuf::from(option_env!("HOME")?).join(".cache/nuzky/deps"));
        deps.or_else(|| if cfg!(windows) { local() } else { home() })
    });
    [Some(bundled), dev.flatten().map(|deps| deps.join("speaker").join(NAME))]
        .into_iter()
        .flatten()
        .find(|path| path.is_file())
        .context("nuzky-speaker is missing; a debug build finds it after `node scripts/build-speaker.mjs`")
}

/// Mono sound at `rate`.
#[derive(Clone, Default)]
pub(super) struct Sound {
    pub samples: Vec<f32>,
    pub rate: u32,
}

/// What nuzky-speaker answered: the sound, and with it what was asked of it as text.
pub(super) struct Answered {
    pub sound: Sound,
    pub text: String,
}

#[derive(Deserialize)]
struct Answer {
    error: Option<String>,
    #[serde(default)]
    rate: u32,
    #[serde(default)]
    text: String,
    #[serde(default)]
    channels: usize,
    #[serde(default)]
    frames: usize,
}

/// nuzky-speaker with the model in memory. It ends with this value, which gives the memory back.
pub(super) struct Speaker {
    child: Child,
    requests: ChildStdin,
    answers: Receiver<Result<Answered>>,
    /// A person's own voice on graphics, which the processor can take over.
    replaceable: bool,
}

impl Drop for Speaker {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

impl Speaker {
    /// `model` of `family`, as audio.cpp calls it, for the `task` "tts" or "clon".
    pub fn start(family: &str, model: &Path, task: &str, cancel: &AtomicBool) -> Result<Self> {
        let own = family == person::FAMILY;
        let device = here::runs_on(own);
        let replaceable = own && device.first().is_some_and(|backend| backend != "cpu");
        let mut child = hidden(&program()?)
            .args([family.as_ref(), model.as_os_str(), task.as_ref()])
            .args(device)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Starting the voice")?;
        let requests = child.stdin.take().context("The voice takes no text")?;
        let mut output = BufReader::new(child.stdout.take().context("The voice gives no sound")?);
        let (send, answers) = channel();
        // Read on a thread of its own, so a stop is heard while the voice speaks.
        std::thread::Builder::new().name("natural-voice".into()).spawn(move || {
            loop {
                let answer = receive(&mut output);
                let over = answer.is_err();
                if send.send(answer).is_err() || over {
                    return;
                }
            }
        })?;
        let speaker = Self { child, requests, answers, replaceable };
        // It says when the model is loaded, without a sound.
        speaker.answer(cancel)?;
        Ok(speaker)
    }

    fn answer(&self, cancel: &AtomicBool) -> Result<Answered> {
        loop {
            check_cancel(cancel)?;
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                Ok(answer) => return answer.inspect_err(|_| self.failed()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.failed();
                    bail!(STOPPED)
                }
            }
        }
    }

    /// Has it say `text` with `options`, going on from the sound `after` when there is one.
    pub fn say(
        &mut self,
        text: &str,
        language: &str,
        options: &[(&str, &str)],
        after: Option<&Sound>,
        cancel: &AtomicBool,
    ) -> Result<Answered> {
        let options: serde_json::Map<_, _> =
            options.iter().map(|(name, value)| ((*name).to_owned(), (*value).into())).collect();
        let mut request = serde_json::json!({"text": text, "language": language, "options": options});
        let mut sound = Vec::new();
        if let Some(after) = after {
            request["voice"] = serde_json::json!({"rate": after.rate, "frames": after.samples.len()});
            sound.extend(after.samples.iter().flat_map(|sample| sample.to_le_bytes()));
        }
        writeln!(self.requests, "{request}")
            .and_then(|()| self.requests.write_all(&sound))
            .and_then(|()| self.requests.flush())
            .map_err(|_| anyhow!(STOPPED))
            .inspect_err(|_| self.failed())?;
        self.answer(cancel)
    }

    fn failed(&self) {
        if self.replaceable {
            here::leave_graphics();
        }
    }
}

const STOPPED: &str = "VOICE_STOPPED: The voice stopped before it was done. It needs more free memory: close what you do not need and try again.";

fn receive(output: &mut impl BufRead) -> Result<Answered> {
    let mut line = String::new();
    ensure!(output.read_line(&mut line).unwrap_or(0) > 0, STOPPED);
    let answer: Answer = serde_json::from_str(&line).context("The voice answered something else than sound")?;
    if let Some(error) = answer.error {
        bail!("The voice could not speak: {error}");
    }
    let mut bytes = vec![0; answer.frames * answer.channels * 4];
    output.read_exact(&mut bytes).map_err(|_| anyhow!(STOPPED))?;
    let samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let samples =
        samples.chunks_exact(answer.channels.max(1)).map(|f| f.iter().sum::<f32>() / f.len() as f32).collect();
    Ok(Answered { sound: Sound { samples, rate: answer.rate }, text: answer.text })
}

/// What speaks in the voice.
enum Speaks<'a> {
    Natural { codes: &'a str },
    Own(Kept),
}

impl Speaks<'_> {
    /// Says `text` once, and whether it no longer sounds like the voice.
    fn say(
        &self,
        speaker: &mut Speaker,
        text: &str,
        language: &str,
        seed: u32,
        cancel: &AtomicBool,
    ) -> Result<(Sound, bool)> {
        let seed = seed.to_string();
        match self {
            Self::Natural { codes } => {
                // 12.5 frames a second, for a text said slowly and with pauses; it babbles on past that.
                let frames = (text.chars().count() * 3 / 2 + 50).to_string();
                let options = [("reference_codes", *codes), ("seed", &seed), ("max_tokens", &frames)];
                Ok((speaker.say(text, language, &options, None, cancel)?.sound, false))
            }
            Self::Own(kept) => kept.say(speaker, text, language, &seed, cancel),
        }
    }
}

/// Something it said, with where its words are.
struct Take {
    sound: Sound,
    words: Vec<Heard>,
    lost: usize,
    /// It does not sound like the person.
    unlike: bool,
}

/// The pieces as `voice` says them, and the rate of their sound.
pub(super) fn read(
    pieces: &[Piece],
    voice: &Voice,
    models: &Path,
    listen: &Listen,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<(u32, Vec<Option<Said>>)> {
    let language = &*voice.language;
    let (speaks, family, model, task) = match &voice.engine {
        Engine::Moss { codes, .. } => (Speaks::Natural { codes }, "moss_tts_local", MOSS, "tts"),
        Engine::Ming(person) => (Speaks::Own(Kept::open(person)?), person::FAMILY, MING, person::TASK),
        _ => bail!("{} is no voice of nuzky-speaker", voice.id),
    };
    let reader = Letters::new(language);
    // A person's own voice says a word alone too.
    let long = |text: Text| if voice.natural() { text.long_enough(language) } else { text };
    let texts: Vec<Text> = pieces.iter().map(|piece| long(reader.read(piece.text))).collect();
    // Loading the model takes a while, and nothing says how far it is.
    let mut share = Share::new(pieces, 0.05, 1.0, progress);
    let mut speaker = Speaker::start(family, &model.path(models), task, cancel)?;
    let (mut said, mut rate) = (Vec::new(), 0);
    for (i, text) in texts.into_iter().enumerate() {
        let places = text.places();
        if places.is_empty() {
            said.push(None);
            continue;
        }
        let words: Vec<&str> = places.iter().map(|place| &text.text[place.clone()]).collect();
        // Whether the words of a sentence before the text were said does not matter.
        let first = text.words.iter().find(|range| !range.is_empty()).map_or(0, |range| range.start);
        let rewritten = text.rewritten();
        let mut best: Option<Take> = None;
        for seed in 1..=TRIES {
            let (sound, unlike) = speaks.say(&mut speaker, &text.text, language, seed, cancel)?;
            rate = sound.rate;
            let mut heard = listen(&words, &resampled(&sound.samples, sound.rate, HEARD_AT))?;
            if !matches!(language, "cs" | "en") {
                said_otherwise(&sound, &words, &rewritten, &mut heard);
            }
            let own = &heard[first.min(heard.len())..];
            let lost = own.iter().filter(|word| **word == Heard::Lost).count() + more(&sound, own);
            if best.as_ref().is_none_or(|best| (lost, unlike) < (best.lost, best.unlike)) {
                best = Some(Take { sound, words: heard, lost, unlike });
            }
            if lost == 0 && !unlike {
                break;
            }
            log::info!("The voice lost {lost} of {} words, unlike itself: {unlike}; it says them again", words.len());
        }
        let take = best.context("The voice said nothing")?;
        ensure!(
            take.lost as f32 <= (words.len() - first) as f32 * MISSING,
            "VOICE_LOST: The voice could not say “{}”. Write it in other words, or pick another voice.",
            pieces[i].text.chars().take(80).collect::<String>()
        );
        let ends: Vec<char> = places.iter().map(|place| mark_after(&text.text[place.end..])).collect();
        let (samples, spans) = finished(take, &ends);
        said.push(Some(Said { spans: written_spans(&text, &spans), samples, written: text.written }));
        share.at(i, 1.0);
    }
    Ok((rate, said))
}

/// Takes the lost words among `rewritten` for said where the voice speaks for as long as they take: the word timing model
/// of every language but Czech and English hears "vierundzwanzig" as 24 and "kilometer" as km, and misses their letters.
/// Words of one letter, such as the Russian в, run into the next one.
fn said_otherwise(sound: &Sound, words: &[&str], rewritten: &[bool], heard: &mut [Heard]) {
    /// Nobody says a letter in less, in seconds.
    const LETTER: f64 = 0.02;
    let loud = loudness(sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let step = |seconds: f64| ((seconds * 100.0) as usize).min(loud.len());
    let mut from = 0;
    while from < heard.len() {
        if heard[from] != Heard::Lost {
            from += 1;
            continue;
        }
        let to = (from..heard.len()).find(|&i| heard[i] != Heard::Lost).unwrap_or(heard.len());
        let start =
            heard[..from].iter().rev().find_map(|word| if let Heard::At(_, end) = word { Some(*end) } else { None });
        let end = heard[to..].iter().find_map(|word| if let Heard::At(start, _) = word { Some(*start) } else { None });
        let (start, end) = (start.map_or(0, step), end.map_or(loud.len(), step));
        let spoken = loud[start.min(end)..end].iter().filter(|level| **level > voice * QUIET).count() as f64 / 100.0;
        let between = |word: &&Heard| !matches!(word, Heard::At(..));
        let first = from - heard[..from].iter().rev().take_while(between).count();
        let last = to + heard[to..].iter().take_while(between).count();
        let letters: usize = words[first..last].iter().map(|word| word.chars().count()).sum();
        if spoken >= letters as f64 * LETTER {
            for i in (from..to).filter(|&i| rewritten[i] || words[i].chars().count() == 1) {
                heard[i] = Heard::Unknown;
            }
        }
        from = to;
    }
}

/// How many times the voice said something between two words of the text that is not in it.
fn more(sound: &Sound, words: &[Heard]) -> usize {
    /// Shorter than this it is the end of a word or a breath, in steps.
    const LONG: usize = 35;
    let loud = loudness(sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let step = |seconds: f64| (seconds * 100.0) as usize;
    let between = words.windows(2).filter_map(|pair| match pair {
        [Heard::At(_, from), Heard::At(to, _)] => loud.get(step(*from)..step(*to)),
        _ => None,
    });
    between.filter(|gap| gap.iter().filter(|level| **level > voice * QUIET * 2.0).count() > LONG).count()
}

/// The mark between a word and the next one, or a space.
fn mark_after(rest: &str) -> char {
    rest.chars().take_while(|c| !c.is_alphanumeric()).find(|c| !c.is_whitespace()).unwrap_or(' ')
}

/// The sound of `take` at the level of the other pieces with its long pauses shortened, and where each word is in it.
/// `marks` are those after each word.
fn finished(mut take: Take, marks: &[char]) -> (Vec<f32>, Vec<(usize, usize)>) {
    level(&mut take.sound);
    let (rate, step) = (f64::from(take.sound.rate), step(take.sound.rate));
    let mut spans = placed(&take);
    let loud = loudness(&take.sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let quiet = |step: usize| loud.get(step).is_none_or(|&level| level < voice * QUIET);
    let heard = &take.sound.samples;
    let samples = |seconds: f64| (seconds * rate) as usize;
    // What hears the words lets the last sound of one go early, so each lasts until the voice falls silent.
    for word in 0..spans.len() {
        let next = spans.get(word + 1).map_or(heard.len(), |next| next.0);
        let reach = (spans[word].1 + samples(0.3)).min(next);
        while spans[word].1 + step <= reach && !quiet(spans[word].1 / step) {
            spans[word].1 += step;
        }
    }
    let mut cuts = Vec::new();
    for word in 1..spans.len() {
        let (from, to) = (spans[word - 1].1, spans[word].0);
        let (most, stays) = match marks[word - 1] {
            '.' | '!' | '?' | '…' => PAUSES[0],
            ' ' => PAUSES[2],
            _ => PAUSES[1],
        };
        if to.saturating_sub(from) > samples(most) {
            let stays = samples(stays) / 2;
            cuts.push((from + stays, to - stays));
        }
    }
    let mut sound = Vec::with_capacity(heard.len());
    let mut at = 0;
    for &(from, to) in &cuts {
        sound.extend_from_slice(&heard[at..from]);
        // Both sides are quiet, and a short crossing keeps even their hiss from clicking.
        let cross = samples(0.01).min(sound.len()).min(from - at);
        let start = sound.len() - cross;
        for i in 0..cross {
            let share = i as f32 / cross as f32;
            sound[start + i] = sound[start + i] * (1.0 - share) + heard[to - cross + i] * share;
        }
        at = to;
    }
    sound.extend_from_slice(&heard[at..]);
    let moved =
        |sample: usize| sample - cuts.iter().filter(|cut| cut.1 <= sample).map(|cut| cut.1 - cut.0).sum::<usize>();
    (sound, spans.into_iter().map(|(from, to)| (moved(from), moved(to))).collect())
}

/// Every word's place: those not heard share what lies between the ones that were.
fn placed(take: &Take) -> Vec<(usize, usize)> {
    let sample = |seconds: f64| ((seconds * f64::from(take.sound.rate)) as usize).min(take.sound.samples.len());
    let mut spans: Vec<Option<(usize, usize)>> = take
        .words
        .iter()
        .map(|word| if let Heard::At(from, to) = word { Some((sample(*from), sample(*to))) } else { None })
        .collect();
    let mut word = 0;
    while word < spans.len() {
        if spans[word].is_some() {
            word += 1;
            continue;
        }
        let end = (word..spans.len()).find(|&i| spans[i].is_some()).unwrap_or(spans.len());
        let from = word.checked_sub(1).and_then(|i| spans[i]).map_or(0, |span| span.1);
        let to = spans.get(end).copied().flatten().map_or(take.sound.samples.len(), |span| span.0).max(from);
        let count = end - word;
        for i in 0..count {
            spans[word + i] = Some((from + (to - from) * i / count, from + (to - from) * (i + 1) / count));
        }
        word = end;
    }
    spans.into_iter().flatten().collect()
}

/// Loudness is measured over this many samples, 10 ms.
fn step(rate: u32) -> usize {
    rate as usize / 100
}

fn loudness(sound: &Sound) -> Vec<f32> {
    let parts = sound.samples.chunks(step(sound.rate).max(1));
    parts.map(|part| (part.iter().map(|s| s * s).sum::<f32>() / part.len() as f32).sqrt()).collect()
}

/// Brings the voice to `LEVEL`, as each time it speaks it is a little louder or quieter.
fn level(sound: &mut Sound) {
    let loud = loudness(sound);
    let voice = loud.iter().copied().fold(0f32, f32::max);
    let heard: Vec<f32> = loud.into_iter().filter(|level| *level > voice * QUIET).collect();
    let peak = sound.samples.iter().fold(0f32, |peak, s| peak.max(s.abs()));
    if heard.is_empty() || peak == 0.0 {
        return;
    }
    let rms = (heard.iter().map(|level| level * level).sum::<f32>() / heard.len() as f32).sqrt();
    let gain = (LEVEL / rms).min(PEAK / peak);
    sound.samples.iter_mut().for_each(|sample| *sample *= gain);
}

/// `sound` of the rate `from` at the rate `to`, through a windowed sinc that takes out what a slower rate cannot hold.
pub fn resampled(sound: &[f32], from: u32, to: u32) -> Vec<f32> {
    const REACH: f64 = 16.0;
    if from == to || sound.is_empty() {
        return sound.to_vec();
    }
    let step = f64::from(from) / f64::from(to);
    let wide = step.max(1.0);
    let filter = |x: f64| {
        let x = x / wide * 0.95;
        let sinc = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
        sinc * (0.5 + 0.5 * (std::f64::consts::PI * x / (REACH * 0.95)).cos())
    };
    (0..(sound.len() as f64 / step) as usize)
        .map(|i| {
            let at = i as f64 * step;
            let near =
                (at - REACH * wide).ceil().max(0.0) as usize..=((at + REACH * wide) as usize).min(sound.len() - 1);
            let (sum, weight) = near.fold((0.0, 0.0), |(sum, weight), k| {
                let share = filter(k as f64 - at);
                (sum + share * f64::from(sound[k]), weight + share)
            });
            (sum / weight) as f32
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    /// A voice that stops for seconds in the middle of a sentence would leave a hole in the video, and captions after it
    /// would come late.
    #[test]
    fn a_long_pause_is_shortened_and_the_words_after_it_move_with_the_sound() {
        const RATE: u32 = 48_000;
        let tone = |seconds: f64| (0..(seconds * f64::from(RATE)) as usize).map(|i| (i as f32 * 0.05).sin() * 0.3);
        let quiet = |seconds: f64| std::iter::repeat_n(0f32, (seconds * f64::from(RATE)) as usize);
        let samples = tone(0.5).chain(quiet(4.0)).chain(tone(0.5)).chain(quiet(0.2)).chain(tone(0.5)).collect();
        let sound = Sound { samples, rate: RATE };
        let words = vec![Heard::At(0.0, 0.45), Heard::At(4.5, 4.9), Heard::Lost, Heard::At(5.2, 5.7)];
        let (sound, spans) = finished(Take { sound, words, lost: 1, unlike: false }, &['.', ' ', ' ', '.']);
        let at = |sample: usize| sample as f64 / f64::from(RATE);
        assert!((at(sound.len()) - 2.2).abs() < 0.05, "{}", at(sound.len()));
        assert!((at(spans[1].0) - 1.0).abs() < 0.03 && (at(spans[3].0) - 1.7).abs() < 0.03, "{spans:?}");
        assert!(spans.windows(2).all(|pair| pair[0].1 <= pair[1].0), "{spans:?}");
        let start = &sound[spans[1].0 + 200..spans[1].0 + 2_000];
        assert!(start.iter().any(|s| s.abs() > 0.05), "the word is where its span says");
    }

    /// A text with a date or a price was refused, as the number it says is heard as digits.
    #[test]
    fn a_number_is_taken_for_said_only_where_the_voice_speaks() {
        let words = ["Dezember", "zweihundertfünfzig", "Euro"];
        let heard = |spoken: bool| {
            let tone =
                |on: bool, steps: usize| (0..steps * 480).map(move |i| if on { (i as f32 * 0.05).sin() } else { 0.0 });
            let samples = tone(true, 50).chain(tone(spoken, 100)).chain(tone(true, 50)).collect();
            let mut heard = [Heard::At(0.0, 0.5), Heard::Lost, Heard::At(1.5, 2.0)];
            said_otherwise(&Sound { samples, rate: 48_000 }, &words, &[false, true, false], &mut heard);
            heard[1]
        };
        assert_eq!([heard(true), heard(false)], [Heard::Unknown, Heard::Lost]);
    }
}
