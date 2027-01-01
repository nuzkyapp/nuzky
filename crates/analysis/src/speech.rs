use std::path::Path;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::{Context, Result, ensure};
use nuzky_engine::model::Asset;
pub use nuzky_engine::speech::Word;
use nuzky_engine::writing;
use serde::{Deserialize, Serialize};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperError, WhisperState,
    WhisperVadContext, WhisperVadContextParams, WhisperVadParams,
};

use crate::{
    Range,
    audio::{open_pcm, speech_rate},
    card::Watch,
    windows::{Region, recognise_regions},
};

pub(crate) const RATE: usize = 16_000;
const CS: usize = RATE / 100;
const GAP: usize = RATE / 5;
/// Audio Whisper encodes in one pass.
pub(crate) const WINDOW: usize = 30 * RATE;
/// Most tokens of the user's names one recognition reads: whisper.cpp keeps at most half of its 448-token text
/// context as the prompt and drops its start beyond that, which would cut the oldest name in half.
const HINT_TOKENS: usize = 200;

/// Keeps Vulkan on FP32: FP16 moves Whisper word times by up to 330 ms, and FP32 is as fast. ggml reads
/// `GGML_VK_DISABLE_F16` when its backend starts, so a binary calls this first in `main`.
///
/// # Safety
/// No other thread may read or write the environment meanwhile.
pub unsafe fn keep_vulkan_fp32() {
    if std::env::var_os("GGML_VK_DISABLE_F16").is_some() {
        return;
    }
    unsafe { std::env::set_var("GGML_VK_DISABLE_F16", "1") };
    // ggml reads it with getenv, which on Windows sees the C runtime's own copy of the environment, not the one
    // set_var changes.
    #[cfg(windows)]
    {
        unsafe extern "C" {
            fn _putenv_s(name: *const std::ffi::c_char, value: *const std::ffi::c_char) -> i32;
        }
        unsafe { _putenv_s(c"GGML_VK_DISABLE_F16".as_ptr(), c"1".as_ptr()) };
    }
}

/// Vulkan where the `gpu` feature is on, ggml found a graphics card and it did not end Nuzky before (`card`), Metal on
/// a Mac that has a Metal device.
/// whisper.cpp lists a Metal device even without one and then crashes allocating the model there, before the CPU
/// retry.
pub fn use_gpu() -> bool {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        #[link(name = "Metal", kind = "framework")]
        unsafe extern "C" {
            fn MTLCreateSystemDefaultDevice() -> *mut std::ffi::c_void;
        }
        static METAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        // The iOS Simulator's Metal lacks what whisper.cpp's kernels use, and the app dies compiling them there.
        // SAFETY: takes no arguments; the default device stays alive for the process, as in whisper.cpp.
        *METAL.get_or_init(|| !cfg!(target_abi = "sim") && !unsafe { MTLCreateSystemDefaultDevice() }.is_null())
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        crate::card::usable()
    }
}

pub enum AudioSource<'a> {
    /// Mono at 16 kHz.
    Samples(&'a [f32]),
    Asset {
        asset: &'a Asset,
        cache: &'a Path,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    /// Detected ISO language, or the requested code. "auto" if no speech was found.
    pub language: String,
    pub words: Vec<Word>,
    pub segments: Vec<Segment>,
    /// The language Whisper clearly hears in it, whatever was requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<String>,
    /// Where the word timing model hears words the text lacks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unwritten: Vec<Range>,
}

/// The language speech is recognised in: the one asked for, or with "auto" the one Whisper hears.
#[derive(Clone, Copy)]
pub struct Spoken<'a> {
    /// ISO code, or "auto".
    pub language: &'a str,
    /// What "auto" takes the speech for when Whisper is not sure of what it hears, as the computer's own language.
    pub likely: Option<&'a str>,
    /// Can refuse the language "auto" clearly heard, before a word is recognised in it.
    pub accept: &'a dyn Fn(&str) -> Result<()>,
}

impl<'a> From<&'a str> for Spoken<'a> {
    fn from(language: &'a str) -> Self {
        Self { language, likely: None, accept: &|_| Ok(()) }
    }
}

/// Local transcription, greedy decoding without random temperature fallback.
/// Silero VAD compaction is explicitly mapped back to source time. Token times are
/// Whisper estimates, not forced alignment; inspect before destructive editing.
/// Also returns the original VAD regions, retained only while measuring a new transcript. `names` are the
/// user's spellings of names, oldest first, which Whisper reads as text heard just before each region: it then
/// tends to write a name it hears that way. A hint, not a rule: it never adds a name nobody said.
/// `recognised` gets the transcript so far after each region, and whether Whisper recognises more of them, beside
/// which the word timing model can hear these words (`Aligner::hear_closed`).
#[allow(clippy::too_many_arguments)]
pub fn transcribe_by_region<'a>(
    source: AudioSource<'_>,
    model_path: &Path,
    vad_model_path: &Path,
    spoken: impl Into<Spoken<'a>>,
    names: &[String],
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(f32),
    mut recognised: impl FnMut(&Transcript, bool),
) -> Result<(Transcript, Vec<(usize, usize)>)> {
    let check = || {
        ensure!(!cancelled(), "CANCELLED: transcription cancelled");
        Ok::<_, anyhow::Error>(())
    };
    check()?;
    let Spoken { language, likely, accept } = spoken.into();
    crate::check_language(language)?;
    ensure!(model_path.is_file(), "Speech model not found: {}", model_path.display());
    let converted;
    let whole = matches!(source, AudioSource::Samples(_));
    let audio: &[f32] = match source {
        AudioSource::Samples(samples) => samples,
        AudioSource::Asset { asset, cache } => {
            let pcm = open_pcm(asset, cache, &cancelled)?;
            converted = speech_rate(pcm.samples());
            &converted
        }
    };
    ensure!(audio.iter().all(|s| s.is_finite()), "Speech audio contains non-finite samples");
    let mut transcript = Transcript {
        language: language.into(),
        words: Vec::new(),
        segments: Vec::new(),
        heard: None,
        unwritten: Vec::new(),
    };
    if audio.is_empty() {
        progress(1.0);
        return Ok((transcript, Vec::new()));
    }
    check()?;
    let mut regions = voice_regions(audio, vad_model_path)?;
    // One person reading one text: a word alone between two pauses, such as "Souhlasím," was lost as silence.
    if whole && let (Some(first), Some(last)) = (regions.first(), regions.last()) {
        regions = vec![(first.0, last.1)];
    }
    check()?;
    if regions.is_empty() {
        progress(1.0);
        return Ok((transcript, regions));
    }
    let mut recogniser = Recogniser::load(model_path)?;
    // Detect once on up to 30 s of speech: the first region alone may be a short
    // greeting, and its guess would then decide every later region.
    let enough = regions.iter().scan(0, |len, &(start, end)| {
        (*len < WINDOW).then(|| {
            *len += end - start + GAP;
            (start, end)
        })
    });
    let (speech, _) = compact_audio(audio, &enough.collect::<Vec<_>>());
    if transcript.language == "auto" {
        // Its own state: recognising on the detecting one marked the first region as no speech.
        recogniser.new_state()?;
        let abort: &dyn Fn() -> bool = &cancelled;
        let threads = recogniser.threads();
        recogniser.recognise(&speech, abort, "Detecting the spoken language", None, || {
            // Without the names, which are often English and would pull a Czech take towards English.
            let mut params = recognition_params("auto", &[], threads);
            params.set_detect_language(true);
            // SAFETY: `abort` outlives `recognise`, which returns once no callback runs any more.
            unsafe { stop_on(&mut params, &abort) };
            params
        })?;
        let (language, sure) = decide(&recogniser.chances()?, likely);
        check()?;
        if sure {
            accept(language)?;
            transcript.heard = Some(language.into());
        }
        transcript.language = language.into();
    } else if recogniser.on_gpu {
        // On the processor this would take a short file about as long as its words.
        transcript.heard = recogniser.hears(&speech)?;
        check()?;
    }
    let hint = hint_tokens(recogniser.context(), names);
    recogniser.new_state()?;
    recognise_regions(
        &mut recogniser,
        audio,
        &regions,
        &hint,
        &mut transcript,
        &cancelled,
        &mut progress,
        &mut recognised,
    )?;
    Ok((transcript, regions))
}

/// Seconds into a region by which its text begins. The voice detector starts a region 120 ms before the speech; allowed to
/// begin a second into it, Whisper left out first words such as "Na jednom konci" and whole sentences such as "To je
/// všechno.".
const SPEECH_BEGINS: f32 = 0.4;

/// Speech without a pause that a text leaves out once it is this long, in samples. The decoder may stop after a short
/// sentence and call the rest silence, as with "That's everything. Thanks for watching, and see you next week.", and it
/// does so again whatever silence it hears. The voice detector ends a region at a shorter pause. With 0.5 s here and 0.3
/// above, twice as much was recognised again for three more of 1052 sentences.
const LEFT_OUT: usize = RATE * 7 / 10;

/// Whether segments `written` at these places leave [`LEFT_OUT`] or more between `from` and `end` uncovered in a row.
fn leaves_out(written: impl Iterator<Item = (usize, usize)>, from: usize, end: usize) -> bool {
    let mut until = from;
    written.chain([(end, end)]).any(|(start, stop)| {
        let gap = start.min(end).saturating_sub(until);
        until = until.max(stop);
        gap >= LEFT_OUT
    })
}

/// The chance from which Whisper counts as sure of a language.
const SURE: f32 = 0.8;
/// How many times likelier than the computer's language another one has to be. Whisper is sure of a wrong language mostly
/// among ones alike, Slovak heard as Polish, and then still gives the right one a few hundredths. With both conditions
/// none of 324 recordings of 5 s and more in nine languages was taken for another than the computer's when it was in that
/// one, and no English one for the computer's; of 288 up to 3 s it was 11.
const CLEARLY: f32 = 50.0;

/// The language to recognise speech in and whether Whisper is sure of it: the likeliest of `chances`, but `likely` when
/// that is not clearly another one.
fn decide<'a>(chances: &[(&'a str, f32)], likely: Option<&str>) -> (&'a str, bool) {
    let (heard, chance) = chances.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or(("en", 0.0));
    let expected = chances.iter().copied().find(|(language, _)| Some(*language) == likely);
    match expected {
        Some((language, other)) if language != heard && (chance < SURE || chance < other * CLEARLY) => {
            (language, false)
        }
        _ => (heard, chance >= SURE),
    }
}

/// Whisper with its model on the graphics card or the processor. When the card fails without ending the app, as one
/// that holds the model but not its buffers, it goes on on the processor.
pub(crate) struct Recogniser<'a> {
    model: &'a Path,
    /// What is on the card is freed in this order, while `watch` still notes a crash.
    state: Option<WhisperState>,
    context: Option<WhisperContext>,
    watch: Option<Watch>,
    on_gpu: bool,
    windows: usize,
    /// The window whose audio the state holds encoded.
    encoded: Option<usize>,
}

impl<'a> Recogniser<'a> {
    pub(crate) fn load(model: &'a Path) -> Result<Self> {
        crate::ggml::ready()?;
        let gpu = use_gpu();
        let mut recogniser =
            Self { model, state: None, context: None, watch: None, on_gpu: gpu, windows: 0, encoded: None };
        if !gpu {
            if crate::card_failed() {
                warn(
                    "Recognising speech on the processor, as the graphics card stopped Nuzky before (Settings › Models)",
                );
            }
            recogniser.context = Some(processor_context(model).context("Loading speech model")?);
            return Ok(recogniser);
        }
        if LEAVES_FAILED_GPU {
            recogniser.watch = Watch::start(&crate::models_dir());
        }
        let mut params = WhisperContextParameters::default();
        params.use_gpu(true);
        // whisper-rs turns off the flash attention whisper.cpp uses by default; on a Mac's GPU it recognises 10 minutes
        // of talk about 14 % faster (docs/PERFORMANCE.md), and an iPhone's is built alike. Other GPUs keep what they were
        // checked with.
        params.flash_attn(cfg!(target_vendor = "apple"));
        match WhisperContext::new_with_params(model, params) {
            Ok(context) => recogniser.context = Some(context),
            Err(error) => recogniser.use_processor(&error)?,
        }
        Ok(recogniser)
    }

    pub(crate) fn context(&self) -> &WhisperContext {
        self.context.as_ref().expect("a loaded recogniser has a model")
    }

    pub(crate) fn new_state(&mut self) -> Result<()> {
        (self.state, self.encoded) = (None, None);
        let made = match self.fails_for_test("state") {
            true => Err(WhisperError::InitError),
            false => self.context().create_state(),
        };
        self.state = Some(
            match made {
                Err(error) if self.on_gpu && LEAVES_FAILED_GPU => {
                    self.use_processor(&error)?;
                    self.context().create_state()
                }
                made => made,
            }
            .context("Creating speech recognition state")?,
        );
        Ok(())
    }

    /// Threads for what runs on the processor. Recognition there takes half of the processor's threads, which leaves
    /// the rest to the editor, but never fewer than four nor more than eight, which gain nothing.
    pub(crate) fn threads(&self) -> i32 {
        match self.on_gpu {
            true => 4,
            false => std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(4, 8) as i32),
        }
    }

    /// Encoding several regions at once pays off when the encoder takes most of the time: always on the processor, on
    /// the graphics card only with a model that decodes with few layers, as the most accurate one. There the others
    /// take as long to write each region twice as the encoder saves (docs/PERFORMANCE.md).
    pub(crate) fn gains_by_windows(&self) -> bool {
        !self.on_gpu || self.context().model_n_audio_layer() >= 4 * self.context().model_n_text_layer()
    }

    pub(crate) fn next_window(&mut self) -> usize {
        self.windows += 1;
        self.windows
    }

    /// What `recognise` heard, placed by `mapping`, with how many tokens it took and their mean log-probability.
    pub(crate) fn said(
        &self,
        mapping: &[Mapping],
        alone: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(Transcript, usize, f32)> {
        let state = self.state.as_ref().expect("recognise comes first");
        let language =
            whisper_rs::get_lang_str(state.full_lang_id_from_state()).context("Missing detected language")?;
        let mut said = Transcript {
            language: language.into(),
            words: Vec::new(),
            segments: Vec::new(),
            heard: None,
            unwritten: Vec::new(),
        };
        let end_token = self.context().token_eot();
        append_segments(state, end_token, mapping, alone, &mut said, &cancelled)?;
        let (mut tokens, mut sure) = (0, 0.0);
        for segment in state.as_iter() {
            for token in (0..segment.n_tokens()).filter_map(|i| segment.get_token(i)) {
                if token.token_id() < end_token {
                    tokens += 1;
                    sure += token.token_data().plog;
                }
            }
        }
        Ok((said, tokens, sure / tokens.max(1) as f32))
    }

    /// Whether the text of what `recognise` heard leaves out speech between its samples `from` and `end`.
    pub(crate) fn leaves_out(&self, from: usize, end: usize) -> bool {
        let state = self.state.as_ref().expect("recognise comes first");
        let sample = |hundredths: i64| usize::try_from(hundredths).unwrap_or(0) * CS;
        leaves_out(state.as_iter().map(|s| (sample(s.start_timestamp()), sample(s.end_timestamp()))), from, end)
    }

    /// How likely each language is after `recognise` detected it, from the same pass whisper.cpp chose the likeliest in.
    fn chances(&self) -> Result<Vec<(&'static str, f32)>> {
        let state = self.state.as_ref().expect("recognise comes first");
        let logits = state.get_logits().context("Reading the detected language")?;
        let heard: Vec<_> = (0..=whisper_rs::get_lang_max_id())
            .filter_map(|id| {
                let token = usize::try_from(self.context().token_lang(id)).ok()?;
                Some((whisper_rs::get_lang_str(id)?, *logits.get(token)?))
            })
            .collect();
        let most = heard.iter().map(|(_, logit)| *logit).fold(f32::NEG_INFINITY, f32::max);
        let sum: f32 = heard.iter().map(|(_, logit)| (logit - most).exp()).sum();
        Ok(heard.into_iter().map(|(language, logit)| (language, (logit - most).exp() / sum)).collect())
    }

    /// The language Whisper is sure `speech` is in. Leaves the state unfit for recognising.
    fn hears(&mut self, speech: &[f32]) -> Result<Option<String>> {
        self.new_state()?;
        let state = self.state.as_mut().expect("new_state comes first");
        let Ok((id, chances)) = state.pcm_to_mel(speech, 4).and_then(|()| state.lang_detect(0, 4)) else {
            return Ok(None);
        };
        let sure = chances.get(id as usize).is_some_and(|&chance| chance >= SURE);
        Ok(whisper_rs::get_lang_str(id).filter(|_| sure).map(str::to_owned))
    }

    /// Recognises `audio`, or one `region` of it, with what `params` gives, and again when the GPU was taken away
    /// meanwhile or the card failed.
    pub(crate) fn recognise<'p, 'h>(
        &mut self,
        audio: &[f32],
        cancelled: &dyn Fn() -> bool,
        doing: &'static str,
        region: Option<&Region<'_>>,
        mut params: impl FnMut() -> FullParams<'p, 'h>,
    ) -> Result<&WhisperState> {
        loop {
            wait_while_held(&cancelled)?;
            let holds = HOLDS.load(Ordering::Acquire);
            if self.fails_for_test("crash") {
                crate::card::crash_for_test();
            }
            let failing = self.fails_for_test("recognition");
            let state = self.state.as_mut().expect("new_state comes first");
            if let Some(region) = region {
                state.decode_region(region.from, region.len, self.encoded == Some(region.window), region.heard);
            }
            let result = if failing { Err(WhisperError::FailedToEncode) } else { state.full(params(), audio) };
            self.encoded = region.filter(|_| result.is_ok()).map(|region| region.window);
            let Err(error) = result else { break };
            if cancelled() {
                anyhow::bail!("CANCELLED: transcription cancelled");
            }
            // The GPU was taken away meanwhile, so the audio is recognised again once it is back.
            if HOLDS.load(Ordering::Acquire) != holds {
                continue;
            }
            if !(self.on_gpu && LEAVES_FAILED_GPU) {
                return Err(anyhow::Error::new(error).context(doing));
            }
            self.use_processor(&error)?;
            self.new_state()?;
        }
        Ok(self.state.as_ref().expect("new_state comes first"))
    }

    fn use_processor(&mut self, error: &WhisperError) -> Result<()> {
        warn(&format!("Speech recognition failed on the graphics card ({error}); going on on the processor"));
        (self.state, self.context) = (None, None);
        (self.watch, self.on_gpu, self.encoded) = (None, false, None);
        self.context = Some(processor_context(self.model).context("Loading speech model on CPU after GPU failure")?);
        Ok(())
    }

    fn fails_for_test(&self, how: &str) -> bool {
        self.on_gpu && crate::card::test_failure().is_some_and(|asked| asked == how)
    }
}

/// Metal keeps failing as it did: no such failure is known there, and an iPhone app in the background, which may not
/// use the GPU, must not load the model a second time.
const LEAVES_FAILED_GPU: bool = !cfg!(any(target_os = "macos", target_os = "ios"));

fn processor_context(model: &Path) -> Result<WhisperContext, WhisperError> {
    let mut params = WhisperContextParameters::default();
    params.use_gpu(false);
    WhisperContext::new_with_params(model, params)
}

/// Into the app's log, or on stderr in the CLI and an agent's server, which have none.
fn warn(message: &str) {
    if log::max_level() == log::LevelFilter::Off { eprintln!("{message}") } else { log::warn!("{message}") }
}

pub(crate) fn recognise_again(
    recogniser: &mut Recogniser<'_>,
    audio: &[f32],
    pieces: &[(usize, usize)],
    language: &str,
    names: &[String],
    cancelled: &dyn Fn() -> bool,
    progress: &mut dyn FnMut(f32),
) -> Result<Transcript> {
    let mut transcript = Transcript {
        language: language.into(),
        words: Vec::new(),
        segments: Vec::new(),
        heard: None,
        unwritten: Vec::new(),
    };
    let hint = hint_tokens(recogniser.context(), names);
    recogniser.new_state()?;
    recognise_regions(recogniser, audio, pieces, &hint, &mut transcript, cancelled, progress, &mut |_, _| {})?;
    Ok(transcript)
}

/// Lets whisper.cpp stop after its current encoder or decoder step when `abort` returns true.
///
/// # Safety
/// `abort` must stay alive until every `full` call that uses `params` has returned.
pub(crate) unsafe fn stop_on(params: &mut FullParams<'_, '_>, abort: &&dyn Fn() -> bool) {
    unsafe extern "C" fn poll(data: *mut std::ffi::c_void) -> bool {
        // SAFETY: `data` is the `&&dyn Fn` passed to `stop_on`, alive for the whole `full` call.
        unsafe { (*(data as *const &dyn Fn() -> bool))() }
    }
    unsafe {
        params.set_abort_callback(Some(poll));
        params.set_abort_callback_user_data(abort as *const &dyn Fn() -> bool as *mut std::ffi::c_void);
    }
}

/// Gives `progress` whisper.cpp's percentage of the audio a `full` call has recognised.
///
/// # Safety
/// `progress` must stay alive until every `full` call that uses `params` has returned.
pub(crate) unsafe fn report_on(params: &mut FullParams<'_, '_>, progress: &mut &mut dyn FnMut(i32)) {
    use whisper_rs::whisper_rs_sys::{whisper_context, whisper_state};
    unsafe extern "C" fn report(
        _: *mut whisper_context,
        _: *mut whisper_state,
        percent: std::ffi::c_int,
        data: *mut std::ffi::c_void,
    ) {
        // SAFETY: `data` is the `&mut &mut dyn FnMut` passed to `report_on`, alive for the whole `full` call.
        unsafe { (*(data as *mut &mut dyn FnMut(i32)))(percent) }
    }
    unsafe {
        params.set_progress_callback(Some(report));
        params.set_progress_callback_user_data(progress as *mut &mut dyn FnMut(i32) as *mut std::ffi::c_void);
    }
}

static HELD: AtomicBool = AtomicBool::new(false);
static HOLDS: AtomicU64 = AtomicU64::new(0);

/// Tells recognition that the process may not use the GPU for now, as an iPhone app in the background: it waits
/// between speech regions until it is told so again with `false`, and recognises again a region that failed meanwhile.
pub fn hold_recognition(on: bool) {
    if on {
        HOLDS.fetch_add(1, Ordering::AcqRel);
    }
    HELD.store(on, Ordering::Release);
}

fn wait_while_held(cancelled: &impl Fn() -> bool) -> Result<()> {
    while HELD.load(Ordering::Acquire) {
        ensure!(!cancelled(), "CANCELLED: transcription cancelled");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}

/// The newest of `names` that fit in [`HINT_TOKENS`], as Whisper's tokens of " Nůžky, Claude Code.".
fn hint_tokens(context: &WhisperContext, names: &[String]) -> Vec<i32> {
    (0..names.len())
        .find_map(|oldest| {
            // With the space before it, as openai-whisper tokenizes a prompt: the names then read as words heard
            // mid-sentence. Without it "Clod Code" was heard where "Claude Code" was said.
            let text = format!(" {}.", names[oldest..].join(", "));
            // Every token holds at least one byte, so this many never overflows the buffer.
            context.tokenize(&text, text.len() + 1).ok().filter(|tokens| tokens.len() <= HINT_TOKENS)
        })
        .unwrap_or_default()
}

pub(crate) fn recognition_params<'a, 'b>(language: &'a str, hint: &'b [i32], threads: i32) -> FullParams<'a, 'b> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    if !hint.is_empty() {
        params.set_tokens(hint);
    }
    params.set_n_threads(threads);
    params.set_language((language != "auto").then_some(language));
    params.set_token_timestamps(true);
    params.set_split_on_word(true);
    params.set_no_context(true);
    params.set_temperature(0.0);
    params.set_temperature_inc(0.0);
    params.set_max_initial_ts(SPEECH_BEGINS);
    // Suppressing symbols also bans the opening quote Whisper sometimes needs before a word, and it then
    // skips the word: a restarted "Hele, mě…" lost its "Hele". Annotations are dropped in WordBuilder instead.
    params.set_suppress_nst(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params
}

/// With `alone` the decoder heard no speech but the region of `mapping`, so every word is said there, even when its
/// estimated time is past the region's end.
fn append_segments(
    state: &whisper_rs::WhisperState,
    end_token: i32,
    mapping: &[Mapping],
    alone: bool,
    transcript: &mut Transcript,
    cancelled: &impl Fn() -> bool,
) -> Result<()> {
    for segment in state.as_iter() {
        ensure!(!cancelled(), "CANCELLED: transcription cancelled");
        let text = segment.to_str_lossy().context("Reading transcript segment")?;
        if is_annotation(&text) || segment.no_speech_probability() > 0.6 {
            continue;
        }
        let mut words = WordBuilder::default();
        for index in 0..segment.n_tokens() {
            let token = segment.get_token(index).context("Missing speech token")?;
            if token.token_id() >= end_token {
                continue;
            }
            let data = token.token_data();
            let start = data.t0.max(0).saturating_mul(10_000);
            let end = data.t1.max(data.t0).max(0).saturating_mul(10_000);
            words.push(token.to_bytes().context("Reading speech token")?, start, end, data.p);
        }
        let mut compact_words = words.finish();
        if transcript.language == "zh" {
            compact_words.iter_mut().for_each(|word| word.text = writing::simplified(&word.text));
        }
        drop_credits(&mut compact_words);
        let mut segment_words = Vec::new();
        for mut word in compact_words {
            let range = match (alone, mapping) {
                (true, [region]) => Some(region.nearest(word.start_us, word.end_us)),
                _ => original_range(mapping, word.start_us, word.end_us),
            };
            if let Some(range) = range {
                word.start_us = range.start_us;
                word.end_us = range.end_us;
                segment_words.push(word);
            }
        }
        // Segment boundaries must not reintroduce the silence removed by VAD.
        for group in segment_words.chunk_by(|a, b| b.start_us - a.end_us < 300_000) {
            if let (Some(first), Some(last)) = (group.first(), group.last()) {
                transcript.segments.push(Segment {
                    start_us: first.start_us,
                    end_us: last.end_us,
                    text: writing::join(group.iter().map(|w| &w.text)),
                });
            }
        }
        transcript.words.extend(segment_words);
    }
    Ok(())
}

fn voice_regions(audio: &[f32], model: &Path) -> Result<Vec<(usize, usize)>> {
    let model = model.to_str().context("VAD model path must be UTF-8")?;
    ensure!(!model.contains('\0'), "VAD model path contains a NUL byte");
    crate::ggml::ready()?;
    let mut context_params = WhisperVadContextParams::new();
    context_params.set_n_threads(1);
    context_params.set_use_gpu(false);
    let mut context = WhisperVadContext::new(model, context_params).context("Loading voice detector")?;
    let mut params = WhisperVadParams::new();
    params.set_speech_pad(120);
    params.set_min_silence_duration(300);
    let segments = context.segments_from_samples(params, audio).context("Detecting speech")?;
    let mut regions: Vec<(usize, usize)> = Vec::new();
    for segment in segments {
        let start = ((segment.start.max(0.0) as f64 * CS as f64).round() as usize).min(audio.len());
        let end = ((segment.end.max(0.0) as f64 * CS as f64).round() as usize).min(audio.len());
        if end <= start {
            continue;
        }
        match regions.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => regions.push((start, end)),
        }
    }
    Ok(regions)
}

pub(crate) struct Mapping {
    pub compact_start: usize,
    pub source_start: usize,
    pub len: usize,
}

impl Mapping {
    /// Where the word lies in the region. Its middle stays before the region's end, as words belong to regions by it.
    fn nearest(&self, start_us: i64, end_us: i64) -> Range {
        let (from, to) = (sample_us(self.source_start), sample_us(self.source_start + self.len) - 1);
        let place = |us: i64| (us - sample_us(self.compact_start) + from).clamp(from, to);
        Range { start_us: place(start_us), end_us: place(end_us) }
    }
}

pub(crate) fn compact_audio(audio: &[f32], regions: &[(usize, usize)]) -> (Vec<f32>, Vec<Mapping>) {
    let mut joined = Vec::new();
    let mut mapping = Vec::new();
    for &(start, end) in regions {
        if !joined.is_empty() {
            joined.resize(joined.len() + GAP, 0.0);
        }
        mapping.push(Mapping { compact_start: joined.len(), source_start: start, len: end - start });
        joined.extend_from_slice(&audio[start..end]);
    }
    // Whisper rejects very short buffers; this tail is deliberately absent from the map.
    joined.resize(joined.len().max(RATE), 0.0);
    (joined, mapping)
}

fn sample_us(sample: usize) -> i64 {
    (sample as i128 * 1_000_000 / RATE as i128) as i64
}

fn original_range(mapping: &[Mapping], start_us: i64, end_us: i64) -> Option<Range> {
    let mut best = None;
    let mut overlap = 0;
    for entry in mapping {
        let start = start_us.max(sample_us(entry.compact_start));
        let end = end_us.min(sample_us(entry.compact_start + entry.len));
        if start_us == end_us
            && start_us >= sample_us(entry.compact_start)
            && start_us < sample_us(entry.compact_start + entry.len)
        {
            let time = start_us + sample_us(entry.source_start) - sample_us(entry.compact_start);
            return Some(Range { start_us: time, end_us: time });
        }
        if end - start > overlap {
            overlap = end - start;
            let offset = sample_us(entry.source_start) - sample_us(entry.compact_start);
            best = Some(Range { start_us: start + offset, end_us: end + offset });
        }
    }
    best
}

#[derive(Default)]
struct WordBuilder {
    bytes: Vec<u8>,
    /// The tokens of the word being built.
    tokens: Vec<Token>,
    words: Vec<Word>,
}

struct Token {
    /// Where its text ends in the word.
    until: usize,
    start: i64,
    end: i64,
    probability: f64,
}

impl WordBuilder {
    fn push(&mut self, bytes: &[u8], start: i64, end: i64, probability: f32) {
        for part in bytes.split_inclusive(u8::is_ascii_whitespace) {
            if part.first().is_some_and(u8::is_ascii_whitespace) {
                self.flush();
            }
            // Quotation marks are not heard, so a quote token gives no time to the word it opens.
            let content = part.trim_ascii();
            if content.iter().any(|&b| b != b'"') {
                self.bytes.extend(content.iter().filter(|&&b| b != b'"'));
                let probability = if probability.is_finite() { probability.clamp(0.0, 1.0) as f64 } else { 0.0 };
                self.tokens.push(Token { until: self.bytes.len(), start, end, probability });
            }
            if part.last().is_some_and(u8::is_ascii_whitespace) {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        if self.bytes.is_empty() {
            return;
        }
        // Tokens can split a Czech UTF-8 character; decode only after joining bytes.
        let text = String::from_utf8_lossy(&self.bytes).into_owned();
        // Bytes that are not text make it longer, and then no phrase is known by its tokens.
        let ends = if text.len() == self.bytes.len() { writing::phrase_ends(&text) } else { Vec::new() };
        let (mut from, mut first) = (0, 0);
        for end in ends.into_iter().chain([text.len()]) {
            // A token that reaches into the next phrase gives its time to both.
            let last = self.tokens.partition_point(|token| token.until < end).min(self.tokens.len() - 1);
            let tokens = &self.tokens[first..=last];
            self.words.push(Word {
                start_us: tokens[0].start,
                end_us: tokens[tokens.len() - 1].end,
                text: text[from..end].to_owned(),
                probability: (tokens.iter().map(|token| token.probability).sum::<f64>() / tokens.len() as f64) as f32,
            });
            first = if self.tokens[last].until == end { (last + 1).min(self.tokens.len() - 1) } else { last };
            from = end;
        }
        self.bytes.clear();
        self.tokens.clear();
    }

    fn finish(mut self) -> Vec<Word> {
        self.flush();
        // An annotation runs from its opener to the word that closes it, punctuation after the closer
        // allowed: "(smích), Ahoj" or "* music playing * Hello". An opener nothing closes is speech.
        let mut annotation = vec![false; self.words.len()];
        let mut i = 0;
        while i < self.words.len() {
            let text = self.words[i].text.trim_matches('.');
            let end = match text.chars().next() {
                Some('[') => Some(']'),
                Some('(') => Some(')'),
                Some('*') => Some('*'),
                _ => None,
            };
            let close = end.and_then(|end| {
                (i..self.words.len()).find(|&j| {
                    let word = if j == i { &text[1..] } else { self.words[j].text.as_str() };
                    word.trim_end_matches(|c: char| !c.is_alphanumeric() && c != end).ends_with(end)
                })
            });
            match close {
                Some(j) => {
                    annotation[i..=j].fill(true);
                    i = j + 1;
                }
                None => i += 1,
            }
        }
        let mut annotation = annotation.into_iter();
        self.words.retain(|word| {
            let text = word.text.trim_matches('.');
            !annotation.next().unwrap_or(false) && !is_annotation(text) && text.chars().any(char::is_alphanumeric)
        });
        self.words
    }
}

/// Who made the subtitles Whisper learned from, as letters alone. It writes them where nobody speaks, and nobody says them.
const CREDITS: &[&str] = &[
    "请不吝点赞订阅转发打赏支持明镜与点点栏目",
    "ترجمةنانسيقنقر",
    "υπότιτλοιauthorwave",
    "субтитрысделалdimatorzok",
    "субтитрысоздавалdimatorzok",
    "редакторсубтитровасинецкаякорректораегорова",
    "titulkyvytvořiljohnyx",
    "subtitlesbytheamaraorgcommunity",
    "untertitelderamaraorgcommunity",
    "subtítulosrealizadosporlacomunidaddeamaraorg",
    "soustitresréalisésparlacommunautédamaraorg",
    "sottotitolicreatidallacomunitàamaraorg",
    "legendaspelacomunidadeamaraorg",
    "napisystworzoneprzezspołecznośćamaraorg",
    "ondertitelsingedienddoordeamaraorggemeenschap",
];

fn drop_credits(words: &mut Vec<Word>) {
    let letters =
        |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let mut text = String::new();
    let places: Vec<std::ops::Range<usize>> = words
        .iter()
        .map(|word| {
            let from = text.len();
            text.push_str(&letters(&word.text));
            from..text.len()
        })
        .collect();
    let found: Vec<_> =
        CREDITS.iter().flat_map(|credit| text.match_indices(credit).map(|(at, of)| at..at + of.len())).collect();
    let mut places = places.into_iter();
    words.retain(|_| {
        let place = places.next().unwrap_or_default();
        !found.iter().any(|credit| credit.start < place.end && place.start < credit.end)
    });
}

fn is_annotation(text: &str) -> bool {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '.');
    // One annotation only: "[Hudba] Ahoj. [Hudba]" is speech between two of them.
    [('[', ']'), ('(', ')'), ('*', '*')]
        .iter()
        .any(|&(a, b)| text.strip_prefix(a).and_then(|rest| rest.find(b).map(|i| i + 1 == rest.len())) == Some(true))
        || text.chars().all(|c| c == '♪' || c == '♫' || c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_clearly_in_another_language_than_the_computer_is_recognised_in_its_own() {
        let clear = [("cs", 0.001), ("en", 0.97), ("pl", 0.01)];
        assert_eq!(decide(&clear, Some("cs")), ("en", true));
        let alike = [("cs", 0.03), ("pl", 0.93), ("en", 0.01)];
        assert_eq!(decide(&alike, Some("cs")), ("cs", false));
        let unclear = [("cs", 0.001), ("pl", 0.6), ("en", 0.3)];
        assert_eq!(decide(&unclear, Some("cs")), ("cs", false));
        assert_eq!(decide(&unclear, None), ("pl", false));
    }

    #[test]
    fn speech_a_text_stops_before_is_left_out_of_it() {
        // "That's everything. Thanks for watching, and see you next week.", written as its first sentence.
        assert!(leaves_out([(0, 16_000)].into_iter(), 0, 63_296));
        assert!(leaves_out([(13_000, 32_000), (32_000, 60_000)].into_iter(), 0, 63_296));
        assert!(!leaves_out([(2_000, 16_000), (16_000, 60_000)].into_iter(), 0, 63_296));
    }

    #[test]
    #[ignore = "requires the Silero model in tmp-test/xdg/data/nuzky/models"]
    fn speech_is_found_within_a_moment_on_a_busy_computer() {
        let model =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test/xdg/data/nuzky/models").join(crate::VAD_MODEL);
        let sound: Vec<f32> = (0..16_000 * 20).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let done = AtomicBool::new(false);
        let took = std::thread::scope(|scope| {
            for _ in 0..std::thread::available_parallelism().unwrap().get() {
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        std::hint::spin_loop()
                    }
                });
            }
            let started = std::time::Instant::now();
            let found = voice_regions(&sound, &model);
            let took = started.elapsed();
            done.store(true, Ordering::Relaxed);
            found.unwrap();
            took
        });
        assert!(took < std::time::Duration::from_secs(2), "finding speech in 20 s of sound took {took:?}");
    }

    #[test]
    #[ignore = "requires the small model in tmp-test/xdg/data/nuzky/models"]
    fn a_stop_request_ends_recognition_inside_whisper() {
        let model = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test/xdg/data/nuzky/models/ggml-small.bin");
        let mut recogniser = Recogniser::load(&model).unwrap();
        recogniser.new_state().unwrap();
        let tone: Vec<f32> = (0..16_000 * 5).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        let asked = std::cell::Cell::new(0);
        let cancelled = || {
            asked.set(asked.get() + 1);
            true
        };
        let abort: &dyn Fn() -> bool = &cancelled;
        let recognised = recogniser.recognise(&tone, abort, "Recognising", None, || {
            let mut params = recognition_params("en", &[], 4);
            // SAFETY: `abort` outlives `recognise`.
            unsafe { stop_on(&mut params, &abort) };
            params
        });
        let error = recognised.err().unwrap();
        // Whisper asked once, after the encoder, and stopped there instead of decoding.
        assert_eq!(asked.get(), 2, "one poll inside whisper plus the one that classifies the error");
        assert_eq!(error.to_string(), "CANCELLED: transcription cancelled");
    }

    #[test]
    fn compaction_maps_boundaries_without_spanning_removed_pause() {
        let audio = vec![0.5; 160_000];
        let (_, mapping) = compact_audio(&audio, &[(16_000, 32_000), (112_000, 128_000)]);
        assert_eq!(original_range(&mapping, 200_000, 400_000), Some(Range { start_us: 1_200_000, end_us: 1_400_000 }));
        assert_eq!(
            original_range(&mapping, 1_200_000, 1_500_000),
            Some(Range { start_us: 7_000_000, end_us: 7_300_000 })
        );
        assert_eq!(original_range(&mapping, 1_000_000, 1_200_000), None);
        assert_eq!(
            original_range(&mapping, 900_000, 1_250_000),
            Some(Range { start_us: 1_900_000, end_us: 2_000_000 })
        );
    }

    #[test]
    fn joins_utf8_subwords_and_drops_annotations() {
        let mut builder = WordBuilder::default();
        builder.push(b" P\xc5", 0, 100_000, 0.8);
        builder.push(b"\x99\xc3\xad", 100_000, 200_000, 0.9);
        builder.push(b"klad", 200_000, 300_000, 1.0);
        builder.push(b". [Music playing] Ahoj", 300_000, 500_000, 0.9);
        let words = builder.finish();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Příklad.");
        assert!((words[0].probability - 0.9).abs() < 1e-6);
        assert_eq!(words[1].text, "Ahoj");
    }

    #[test]
    fn credits_of_subtitles_nobody_said_are_left_out() {
        let word = |text: &str| Word { start_us: 0, end_us: 0, text: text.into(), probability: 0.9 };
        for (said, left) in [
            (vec!["للأطفال", "ترجمة", "نانسي", "قنقر", "تذكر"], vec!["للأطفال", "تذكر"]),
            (
                vec!["金属", "请", "不吝点", "赞", "订阅", "转发", "打赏", "支持", "明镜", "与", "点点栏目"],
                vec!["金属"],
            ),
            (vec!["Titulky", "vytvořil", "můj", "kamarád."], vec!["Titulky", "vytvořil", "můj", "kamarád."]),
        ] {
            let mut words: Vec<Word> = said.into_iter().map(word).collect();
            drop_credits(&mut words);
            assert_eq!(words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>(), left);
        }
    }

    #[test]
    fn writing_without_spaces_is_heard_phrase_by_phrase() {
        let mut builder = WordBuilder::default();
        for (i, token) in ["今日", "は", "天", "気で", "す。"].into_iter().enumerate() {
            builder.push(token.as_bytes(), i as i64 * 100, i as i64 * 100 + 100, 1.0);
        }
        let words: Vec<_> = builder.finish().into_iter().map(|w| (w.start_us, w.end_us, w.text)).collect();
        assert_eq!(words, [(0, 200, "今日は".into()), (200, 500, "天気です。".into())]);
    }
}
