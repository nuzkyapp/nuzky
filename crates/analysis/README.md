# nuzky-analysis

Local, synchronous analysis for editing proposals. All public results
implement serde. Times are integer microseconds relative to the media's
container origin; ranges are half-open.
Functions return `anyhow::Result` except the lexical `filler_words` helper.

```rust,ignore
loudness_cancellable(asset: &Asset, cache: &Path, window_us: i64, cancelled: impl Fn() -> bool)
    -> Result<Vec<f32>>
program_loudness_cancellable(asset: &Asset, cache: &Path, cancelled: impl Fn() -> bool)
    -> Result<ProgramLoudness>
silences_cancellable(asset: &Asset, cache: &Path, params: SilenceParams, cancelled: impl Fn() -> bool)
    -> Result<Vec<Range>>
scene_cuts(asset: &Asset, params: SceneParams) -> Result<Vec<SceneCut>>
transcribe_by_region(source: AudioSource<'_>, model: &Path, vad: &Path, language: &str, names: &[String],
    cancelled: impl Fn() -> bool, progress: impl FnMut(f32), recognised: impl FnMut(&Transcript, bool))
    -> Result<(Transcript, Vec<(usize, usize)>)>
align_to_sound(words: &mut [Word], asset: &Asset, cache: &Path, aligner: Option<&Aligner>,
    cancelled: impl Fn() -> bool, progress: impl FnMut(f32)) -> Result<bool>
filler_words(transcript: &Transcript, language: &str) -> Vec<Range>
```

`AudioSource::Asset { asset, cache }` uses the engine's 48 kHz stereo PCM cache.
The engine's `pcm_path` includes the asset ID, source file size and modification
time (nanoseconds), so a size or mtime change generates a new cache path. A change
that preserves both size and mtime is not detected; this is not a content hash.
`Transcript` contains `language`, `words` (`start_us`, `end_us`, `text`,
`probability`) and `segments` (`start_us`, `end_us`, `text`). `SceneCut` contains
`time_us` and `score`, rather than just an integer, so callers can rank proposals.

## Behaviour and limits

- Loudness is non-overlapping RMS dBFS, including the final partial window. Channels
  contribute equally; silence is a finite -120 dBFS. `program_loudness_cancellable` is ITU-R
  BS.1770-4 / EBU R128 from the engine's `loudness::Meter`, the one the Reels export levels
  with: `integrated_lufs` (K-weighted, gated; `None` when nothing passes the -70 LUFS gate)
  and `true_peak_dbtp` (4x oversampled; -120 for digital silence). It agrees with FFmpeg's
  `ebur128` within 0.1 LU and 0.1 dB.
- `moments` finds stretches of a long recording that may work as videos of their own, without a model: it scores
  whole sentences of 15 to 60 s by their opening, the turn of the topic (words before against words after), pace and
  loudness against the speech within 150 s, and the ending. Word rules exist for Czech and English; what it takes for
  laughter or applause is only a loud pause, and it does not understand what is said.
- Silence uses 10 ms RMS windows. Default threshold is the 10th percentile +6 dB,
  capped at -35 dBFS to avoid treating a steady foreground signal as silence.
  `threshold_db: Some(dbfs)` overrides it. Runs must last 400 ms before subtracting
  120 ms at each end, including at file edges. A steady quiet music bed can be treated as
  background; loud or changing music can hide pauses. This is not speech VAD.
- Scenes compare every decoded frame at 64x36 RGB, with a minimum score of 0.18,
  an adaptive recent-motion threshold and 300 ms minimum separation. RGB catches
  equal-luma colour changes. Source orientation makes the score invariant to fixed
  rotation metadata; real PTS preserve VFR timing. Fades are excluded deliberately.
  Fast motion and flashes may yield false cuts, while visually similar cuts may
  be missed. Resolution changes within a stream depend on engine decoder support.
- Transcription uses local Whisper and Silero files; no downloads or network calls.
  Silero regions have 120 ms padding and a 300 ms minimum silence. Each region is
  decoded separately, then token ranges are mapped to source time.
  This prevents a token spanning a removed pause from being assigned to the wrong
  side. The context is loaded once, with greedy decoding and no temperature fallback;
  on the processor it takes half of its threads, four to eight. Output is repeatable
  for a fixed model/build/hardware; cross-platform floating-point bit identity is not
  promised. With `auto`, the language is detected once on up to 30 s of speech and used
  for every region.
- Whisper's encoder always works on 30 s, so regions up to 28 s together share one run of
  it (`windows.rs`), 2 s of silence between them, on the processor and with a model that
  decodes with few layers (`large-v3-turbo`). The decoder still writes each region on its
  own and does not hear the speech of the others (whisper.cpp is patched for it,
  `docs/BUILDING.md`). A region's text counts once two of its decodings, which hear
  different parts of the silence, agree in 94 % of their letters; one that loops, repeats
  itself or gets no such agreement is recognised alone, with its own run of the encoder.
- Whisper may stop after a short sentence and call the speech after it silence ("That's
  everything. Thanks for watching, and see you next week."), or begin late and leave out
  the first words. The voice detector ends a region at a pause, so a text has to begin
  within 0.4 s of the region's start, and one that leaves out 0.7 s or more of the region
  does not count in a window, so the region is recognised alone. What Whisper leaves
  out there too is not recognised on its own: over laughter it made up "subtitles by".
- Subword bytes are joined before UTF-8 decoding, preserving Czech characters.
  Non-speech annotation spans and segments with high no-speech probability are
  omitted. Word probability is the mean of text-token probabilities. Token timing
  is an estimate, not forced alignment. Zero-duration token estimates are retained
  as words; they cannot be used directly as deletion ranges. The 48->16 kHz box
  filter follows the existing caption path, not a high-quality antialias resampler.
- `align_to_sound` measures word times in the sound after recognition. With an `Aligner`
  (`align_model(language)`: Czech `wav2vec2-xls-r-300m-cs-250` quantised to 8 bits, 373 MB,
  English `wav2vec2-base-960h`, 207 MB, and for every other language `omniASR-CTC-300M-v2`,
  360 MB, all Apache-2.0 GGUF files run on the CPU,
  where each convolution of the feature encoder is one matrix product that reads its
  input in place), a wav2vec2 CTC model hears which letter is spoken in every 20 ms frame
  and a Viterbi path spells the words through those frames. Words a second apart in Whisper's
  times are aligned separately; a stretch over 20 s runs in windows with 2 s of context. A
  word the model cannot spell (digits, acronyms, `např.`, letters outside its alphabet) is
  one placeholder per character, and with words the model hears too faintly it shares the
  gap between measured neighbours in proportion to Whisper's durations. A stretch whose
  path costs over 1 nat per frame more than the model's own guess (other speech, music,
  a hallucinated sentence) keeps Whisper's times. Measured edges then follow the sound
  into the gap while it stays within 20 dB of the word's own level, so a held vowel before
  a pause ends where it ends and the room's echo is not the word; between two measured
  words with no quiet moment the cut is the middle of the gap the model left. Without a
  model the words keep `align_words`: Whisper's estimates moved into the nearest pause.
  On 25 s of real Czech connected speech (`tests/analysis/alignment.rs`) the model's boundaries
  land on average 4 ms and at most 30 ms past the hand-checked ranges; `align_words`
  alone missed by 85 ms on average and up to 270 ms. The Czech model measured those 25 s in
  3.0 s on a 16-thread Ryzen 7 5800X3D; a stop is noticed between its layers.
- Czech fillers are `ehm`, `hmm`, `eee`; English fillers are `um`, `uh`, `erm`.
  `jakoby`, `prostě`, `like`, and `you know` require >=150 ms pauses or commas on
  both sides (file edges count). Adjacent repeated words separated by <=250 ms
  propose deleting earlier copies, keeping the last. Sentence punctuation blocks
  repetition matching. This is conservative lexical detection, not semantic
  understanding: intentional repetition and ambiguous discourse words need review.
  Unsupported languages produce no filler proposals. `auto` uses transcript language.

## CLI

```sh
cargo run -p nuzky-analysis --bin nuzky-analyze -- clip.mp4 silences
cargo run -p nuzky-analysis --bin nuzky-analyze -- clip.mp4 words --lang cs \
  --model /path/ggml-small.bin --vad-model /path/ggml-silero-v5.1.2.bin
```

Commands: `loudness`, `silences`, `scenes`, `still`, `beats`, `words`, `fillers`. `words` prints Whisper's
own estimates, before `align_to_sound`. Output is one compact
JSON value on stdout; errors and native diagnostics go to stderr. Loudness reports
100 ms RMS windows plus `integrated_lufs` (null for silence) and `true_peak_dbtp`. `--cache` selects
a cache directory; default is the OS temp directory's `nuzky-analysis` folder.
CLI cache IDs depend on canonical path, file size and modification time. API callers
keep asset IDs stable; `pcm_path` performs the same size+mtime invalidation for them.

Model discovery checks the `models` folder of Nuzky's data folder (`$NUZKY_DATA_DIR`, else
`$XDG_DATA_HOME/nuzky` or `~/.local/share/nuzky` on Linux and `~/Library/Application Support/nuzky`
on macOS) and `tmp-test/xdg/data/nuzky/models`. Explicit model paths take priority. Silero is also looked up alongside the chosen Whisper model.

## Verification

The tests include synthetic tones/noisy pauses, UTF-8 token joining and time mapping,
conservative filler/stutter cases, and FFmpeg-generated hard cuts, slow fades, rotation
and VFR; run them by name with `cargo test --workspace <name>`. FFmpeg with libx264 must
be available.
Fixtures stay under `tmp-test/analysis`. Real model checks are separate so ordinary
tests do not require hundreds of MB of model files.
