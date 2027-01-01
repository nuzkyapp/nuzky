//! A commentary read aloud from text (`nuzky_vision::speak`): the sound made once and kept, its file among the
//! project's recordings with the text and the voice, the times of its words as its transcript, and the edits that put
//! it on the timeline or in the place of the speech it was before, captions included.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::{AlignModel, Aligner, Followed};
use nuzky_engine::Project;
use nuzky_engine::edit::{EditCmd, TimeRange, new_id};
use nuzky_engine::model::{Asset, AssetKind, Clip, ClipContent, MAX_SCRIPT_CHARS, Speech, Track, TrackKind};
use nuzky_engine::speech::{TimelineWord, Word};
use nuzky_session::jobs::check_cancel;
use nuzky_session::transcripts::{Record, Segment, TranscriptStore, VERSION};
use nuzky_session::{ProjectSession, SessionState};
use nuzky_vision::models::Model;
use nuzky_vision::speak::{self, Engine, SpokenWord, VOICES, Voice};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::elevenlabs;
use crate::model_download::check_room;
use crate::own_voices;
use crate::params::Captions;
use crate::transcript::{Derived, download_failed, missing_model_bytes};

/// The transcript's `model` and `alignment` of speech Nuzky made: nothing recognised it, the voice gave its times.
const MADE: &str = "read-aloud";
const NAME_CHARS: usize = 32;
const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));
/// Held in the models folder by whoever reads with a natural voice.
pub(crate) const NATURAL_TURN: &str = ".natural-voice.lock";

/// Where the speech goes.
#[derive(Clone, Debug)]
pub enum Place {
    At(i64),
    /// In the place of the clip with this id, which plays text read aloud before.
    Instead(String),
}

/// Every voice: those of the person's ElevenLabs account, those they made of their own, then those that come with Nuzky.
pub fn voices() -> Vec<Voice> {
    elevenlabs::voices().into_iter().chain(local_voices()).collect()
}

/// The voices that speak on this computer.
fn local_voices() -> impl Iterator<Item = Voice> {
    own_voices::all().into_iter().chain(VOICES.iter().cloned())
}

/// The voice `id`, or an error that lists the voices there are. "own" is the voice the person made of their own, whose id
/// an agent cannot know.
pub fn voice(id: &str) -> Result<Voice> {
    if id == "own" {
        let mut own = own_voices::all();
        ensure!(
            !own.is_empty(),
            "NO_OWN_VOICE: The user has made no voice of their own. Only they can, by reading a text into the microphone in the app: Voiceover › Read aloud › Make a voice of your own."
        );
        let known: Vec<String> = own.iter().map(|v| format!("{} ({})", v.id, v.name)).collect();
        ensure!(own.len() == 1, "WHICH_OWN_VOICE: The user made several: {}. Ask which one.", known.join(", "));
        return Ok(own.remove(0));
    }
    speak::voice(id)
        .cloned()
        .or_else(|| own_voices::find(id))
        .or_else(|| elevenlabs::voice(id))
        .with_context(|| format!("UNKNOWN_VOICE: there is no voice {id}. {}", choice()))
}

/// The voices in words, for an agent to choose from: how each sounds and what it would take.
pub fn choice() -> String {
    let voices = local_voices().map(|voice| {
        let kind = if voice.is_own() {
            "the user's own"
        } else if voice.natural() && voice.caution.is_some() {
            "natural, experimental"
        } else if voice.natural() {
            "natural"
        } else {
            "light, sounds more like a computer"
        };
        let here = match (unavailable(&voice), left(&voice)) {
            (Some(_), _) => "does not run on this computer".to_owned(),
            (None, 0) => "downloaded".into(),
            (None, left) => format!("{} MB to download, which the user is asked about", left.div_ceil(1_000_000)),
        };
        format!("{} ({}, {}, {kind}, {here})", voice.id, voice.speaks, voice.sounds.to_lowercase())
    });
    format!("The voices are {}.{}", voices.collect::<Vec<_>>().join("; "), elevenlabs::choice().unwrap_or_default())
}

/// The text `voice` reads: something in its language, and no more than a voiceover script may hold.
pub fn check_text<'a>(text: &'a str, voice: &Voice) -> Result<&'a str> {
    let text = text.trim();
    ensure!(!text.is_empty(), "NOTHING_TO_SAY: Write what the voice should say.");
    ensure!(
        text.chars().count() <= MAX_SCRIPT_CHARS,
        "TEXT_TOO_LONG: A voice reads at most {MAX_SCRIPT_CHARS} characters at once."
    );
    if let Some(no) = no_voice_for(text, voice) {
        let known = no.instead.iter().filter_map(|id| self::voice(id).ok()).map(|v| format!("{} ({})", v.id, v.speaks));
        let known: Vec<String> = known.collect();
        let instead = if known.is_empty() { "".into() } else { format!(" There are also {}.", known.join(", ")) };
        bail!("LANGUAGE_NOT_SPOKEN: {}{instead}", no.why);
    }
    Ok(text)
}

/// Before an ElevenLabs voice reads a long text for an agent, the user has to agree to what it costs.
pub fn check_price(text: &str, voice: &Voice, agreed: bool) -> Result<()> {
    let thousands = text.trim().chars().count() as f64 / 1000.0;
    let paid = matches!(voice.engine, Engine::ElevenLabs { .. });
    let dollars = if paid { thousands * nuzky_elevenlabs::PRICES.speech_thousand_characters } else { 0.0 };
    crate::sounds::ask_before(crate::sounds::MakerName::ElevenLabs, dollars, agreed)
}

/// Why a voice may not read a text: it is in another language, and read as if it were its own it would be gibberish.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NoVoice {
    pub why: String,
    /// The voices that speak the text's language, or may when it is not known.
    pub instead: Vec<String>,
}

pub fn no_voice_for(text: &str, voice: &Voice) -> Option<NoVoice> {
    let language = speak::unspoken(text, &voice.language)?;
    let online = elevenlabs::voices_in(language).into_iter();
    let own = voice.speaks.split(" (").next().unwrap_or(&voice.speaks);
    if let Engine::ElevenLabs { voice: id, .. } = &voice.engine {
        let same = |v: &Voice| matches!(&v.engine, Engine::ElevenLabs { voice, .. } if voice == id);
        let why = match language {
            "" => format!("This text does not look {own}."),
            language => format!("This text is in {language}, not {own}."),
        };
        return Some(NoVoice { why, instead: online.filter(same).map(|voice| voice.id.into()).collect() });
    }
    let speaks = |v: &Voice| v.language != voice.language && v.speaks.split(" (").next() == Some(language);
    let local = local_voices()
        .filter(|v| speaks(v) || (v.language != voice.language && language.is_empty()))
        .filter(|v| unavailable(v).is_none());
    let instead: Vec<Voice> = online.chain(local).collect();
    let why = match language {
        "" => format!("This text does not look {own}, and {} speaks only {own}.", voice.name),
        language if instead.is_empty() && local_voices().any(|v| speaks(&v)) => {
            format!("The {language} voices do not run on this computer, and {} speaks only {own}.", voice.name)
        }
        language if instead.is_empty() => {
            format!("There is no {language} voice yet, and {} speaks only {own}.", voice.name)
        }
        language => format!("This text is in {language}, and {} speaks only {own}.", voice.name),
    };
    Some(NoVoice { why, instead: instead.into_iter().map(|voice| voice.id.into()).collect() })
}

/// Where it is kept which terms the person agreed to, by voice.
fn agreements() -> PathBuf {
    nuzky_session::store::data_dir().join("voice-terms.json")
}

fn agreed_terms() -> BTreeMap<String, String> {
    std::fs::read(agreements()).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

/// Whether the voice may be downloaded: it has no terms, or the person agreed to them as they are now.
pub fn agreed(voice: &Voice) -> bool {
    voice.terms.is_none_or(|terms| agreed_terms().get(voice.id.as_ref()).is_some_and(|url| url == terms.url))
}

/// Keeps that the person agreed to the voice's terms.
pub fn agree(voice: &Voice) -> Result<()> {
    let Some(terms) = voice.terms else { return Ok(()) };
    let mut all = agreed_terms();
    all.insert(voice.id.to_string(), terms.url.into());
    write_whole(&agreements(), &serde_json::to_vec_pretty(&all)?)
}

/// The files the voice needs: its own, and for one of nuzky-speaker the word timing model of its language, which hears whether
/// it said every word and when. Captions use that one too, so it is not removed with the voice.
pub fn files(voice: &Voice) -> Vec<Model> {
    let mut files = voice.models();
    if voice.apart()
        && let Some(model) = nuzky_analysis::align_model(&voice.language)
    {
        let AlignModel { file, url, size, sha256, .. } = *model;
        files.push(Model { file, label: "word timing model", url, size, sha256 });
    }
    files
}

/// Why the voice cannot speak on this computer; it is not downloaded then.
pub fn unavailable(voice: &Voice) -> Option<String> {
    if voice.apart() { speak::unavailable(voice.is_own()) } else { speak::too_large(voice) }
}

/// Fails for a voice that cannot speak here, before anything of it is downloaded.
pub fn require_here(voice: &Voice) -> Result<()> {
    let Some(why) = unavailable(voice) else { return Ok(()) };
    let online = if voice.natural() {
        " A connected ElevenLabs account (Settings › AI) brings voices that sound like a person to any computer."
    } else {
        ""
    };
    bail!("VOICE_NOT_HERE: {why} Pick another voice.{online}")
}

/// What is left to download of the voice, in bytes.
pub fn left(voice: &Voice) -> u64 {
    let dir = nuzky_analysis::models_dir();
    files(voice).iter().map(|model| missing_model_bytes(&model.path(&dir), model.size)).sum()
}

/// Whether the voice is here only in part, so somebody asked for it before. The word timing model captions use too does
/// not count alone: whoever has just that one has not said yes to the voice.
pub fn started(voice: &Voice) -> bool {
    let dir = nuzky_analysis::models_dir();
    let left_of = |model: &Model| missing_model_bytes(&model.path(&dir), model.size);
    let models = voice.models();
    models.iter().any(|model| (1..model.size).contains(&left_of(model)))
        || voice.optional && models.iter().any(|model| left_of(model) == 0) && left(voice) > 0
}

/// Downloads the voice, going on where it stopped before. Whoever calls it has asked the person.
pub fn download(voice: &Voice, cancel: &AtomicBool, progress: impl FnMut(f32, &str)) -> Result<()> {
    nuzky_vision::runtime::require()?;
    require_here(voice)?;
    ensure!(
        agreed(voice),
        "TERMS_NOT_AGREED: The voice {} has terms of use that have to be agreed to before it is downloaded.",
        voice.name
    );
    check_room(left(voice))?;
    let phase = format!("Downloading the voice {}", voice.name);
    crate::vision_models::download_models(&files(voice), false, &phase, cancel, progress)
        .map_err(|error| download_failed(error, "voice"))
}

/// The voices that come with Nuzky and speak with the same model, so they are removed together.
pub fn sharing(voice: &Voice) -> impl Iterator<Item = &'static Voice> {
    let models = voice.models();
    VOICES.iter().filter(move |other| other.models().iter().any(|model| models.iter().any(|m| m.file == model.file)))
}

/// Deletes the files of the voice and of those that share its model, with what was downloaded of them. Of a person's own
/// voice it deletes the voice and the sounds kept from listening to it, and leaves the model and the speech in projects.
pub fn remove(voice: &Voice, cache: &Path) -> Result<()> {
    if voice.is_own() {
        return own_voices::remove(&voice.id, cache);
    }
    remove_models(sharing(voice).flat_map(Voice::models), voice.apart())
}

/// Deletes the model of people's own voices. The voices stay, and speak again once it is back.
pub fn remove_own_model() -> Result<()> {
    remove_models([speak::MING], true)
}

/// `apart` when nuzky-speaker speaks with them.
fn remove_models(models: impl IntoIterator<Item = Model>, apart: bool) -> Result<()> {
    let dir = nuzky_analysis::models_dir();
    // The command line or another Nuzky may be reading with it.
    let turn = dir.join(NATURAL_TURN);
    let busy = "MODEL_IN_USE: Wait until the text is read aloud, then remove the voice.";
    let _turn = apart.then(|| crate::speech_models::held(&turn, busy)).transpose()?;
    // Each file once, as a lock taken twice is refused.
    let shared: BTreeMap<&str, Model> = models.into_iter().map(|model| (model.file, model)).collect();
    // A download on the command line would lose what it has and fail at its end.
    let downloads = shared.values().map(|model| {
        let busy = "MODEL_IN_USE: Wait for the voice to download, then remove it.";
        crate::speech_models::held(&dir.join(format!("{}.lock", model.file)), busy)
    });
    let _downloads = downloads.collect::<Result<Vec<_>>>()?;
    for model in shared.into_values() {
        for path in [model.path(&dir), dir.join(format!("{}.part", model.file))] {
            remove_if_there(&path).with_context(|| format!("Removing {}", path.display()))?;
        }
    }
    if apart && dir.is_dir() {
        crate::speech_models::remove_unneeded_timing(&dir).context("Removing the word timing model")?;
    }
    Ok(())
}

/// The voice saying its sample, as a file in the cache. A person's own voice says it once it is asked to first.
pub fn sample(voice: &Voice, cache: &Path, cancel: &AtomicBool) -> Result<PathBuf> {
    if voice.is_own() {
        return Ok(make(voice.sample_text(), voice, cache, cancel, &mut |_| {})?.path);
    }
    if let Engine::ElevenLabs { voice: id, .. } = &voice.engine {
        let path = cache.join("speech").join(format!("sample-{id}.mp3"));
        if !path.is_file() {
            let url =
                elevenlabs::sample(id).context("SOUND_UNAVAILABLE: ElevenLabs has no recording of this voice.")?;
            write_whole(&path, &elevenlabs::labs().sample(&url, cancel)?)?;
        }
        return Ok(path);
    }
    let path = cache.join("speech").join(format!("sample-{}.ogg", voice.id));
    if std::fs::read(&path).ok().as_deref() != Some(voice.sample) {
        write_whole(&path, voice.sample)?;
    }
    Ok(path)
}

/// The sound of a text with a voice, in the cache.
pub struct Made {
    pub path: PathBuf,
    words: Vec<SpokenWord>,
}

/// How far reading aloud is.
#[derive(Clone, Copy, Debug)]
pub enum Reading {
    /// Another voice reads on this device, and this one waits for it: a natural one, on a phone any.
    Waiting,
    /// The share of the text that is read.
    At(f32),
}

/// Reads `text` aloud with `voice`, whose models are there, or answers what was made of them before: listening to a
/// text and then adding it gives the same sound.
pub fn make(
    text: &str,
    voice: &Voice,
    cache: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Reading),
) -> Result<Made> {
    let text = check_text(text, voice)?;
    let folder = cache.join("speech");
    let models: String = voice.models().iter().map(|model| model.sha256).collect();
    let key = Sha256::digest(format!("{}\n{}\n{models}\n{text}", speak::VERSION, voice.id));
    let key: String = key.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    // What a person's own voice said is found by its name when the voice is deleted.
    let key = if voice.is_own() { format!("{}-{key}", voice.id) } else { key };
    let (path, times) = (folder.join(format!("{key}.wav")), folder.join(format!("{key}.json")));
    // The words are written last, so with them the sound is whole.
    let words = || serde_json::from_slice(&std::fs::read(&times).ok()?).ok();
    if path.is_file()
        && let Some(words) = words()
    {
        return Ok(Made { path, words });
    }
    let mut parts = nuzky_elevenlabs::Parts::new(&folder);
    let spoken = if let Engine::ElevenLabs { voice: id, .. } = &voice.engine {
        speak_online(text, (id, &voice.language), &mut parts, cancel, progress)
    } else if voice.apart() {
        speak_naturally(text, voice, &folder, cancel, progress)
    } else {
        // A phone has the memory for one voice at a time, whether a person or an agent asks for it.
        let _turn = PHONE
            .then(|| {
                std::fs::create_dir_all(&folder)?;
                crate::transcript::recognition_slot(&folder.join("voice.lock"), cancel, |waiting| {
                    progress(if waiting { Reading::Waiting } else { Reading::At(0.0) });
                })
            })
            .transpose()?;
        if PHONE && let Some(words) = words() {
            return Ok(Made { path, words });
        }
        speak::speak(text, voice, &nuzky_analysis::models_dir(), &folder, None, cancel, &mut |part| {
            progress(Reading::At(part))
        })
    }?;
    check_cancel(cancel)?;
    let mut sound = nuzky_engine::audio::wav_header(spoken.rate, spoken.samples.len() as u64).to_vec();
    sound.extend(spoken.samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
    write_whole(&path, &sound)?;
    write_whole(&times, &serde_json::to_vec(&spoken.words)?)?;
    parts.clear();
    if voice.is_own() && own_voices::find(&voice.id).is_none() {
        own_voices::remove(&voice.id, cache)?;
        bail!("UNKNOWN_VOICE: {} was deleted meanwhile", voice.name);
    }
    Ok(Made { path, words: spoken.words })
}

/// Read on the user's ElevenLabs account, which charges for it; kept by the text like every other, so what was listened to
/// is not paid for again when it is added.
fn speak_online(
    text: &str,
    (voice, language): (&str, &str),
    parts: &mut nuzky_elevenlabs::Parts,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Reading),
) -> Result<speak::Spoken> {
    let part = &mut |part| progress(Reading::At(part));
    let said = elevenlabs::labs().speak(voice, text, language, parts, cancel, part)?;
    let words = said.words.into_iter();
    Ok(speak::Spoken {
        samples: said.samples.into_iter().map(|sample| f32::from(sample) / 32768.0).collect(),
        rate: said.rate,
        words: words.map(|w| SpokenWord { text: w.text, start_us: w.start_us, end_us: w.end_us }).collect(),
    })
}

/// One voice of nuzky-speaker speaks at a time on this computer, in the app, for an agent and on the command line: two would need
/// 14 GB of memory.
fn speak_naturally(
    text: &str,
    voice: &Voice,
    data: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Reading),
) -> Result<speak::Spoken> {
    require_here(voice)?;
    let models = nuzky_analysis::models_dir();
    nuzky_vision::models::require(&files(voice), &models)?;
    let _turn = crate::transcript::recognition_slot(&models.join(NATURAL_TURN), cancel, |waiting| {
        progress(if waiting { Reading::Waiting } else { Reading::At(0.0) });
    })?;
    let timing = nuzky_analysis::align_model(&voice.language).context("No model hears this voice's language")?;
    let aligner = Aligner::load(&models.join(timing.file))?;
    let listen = |words: &[&str], sound: &[f32]| {
        let stop = || cancel.load(std::sync::atomic::Ordering::Relaxed);
        let heard = aligner.follow(words, sound, &stop)?;
        Ok(heard
            .into_iter()
            .map(|word| match word {
                Followed::At { start_us, end_us } => speak::Heard::At(start_us as f64 / 1e6, end_us as f64 / 1e6),
                Followed::Lost => speak::Heard::Lost,
                Followed::Unspelled => speak::Heard::Unknown,
            })
            .collect())
    };
    speak::speak(text, voice, &models, data, Some(&listen), cancel, &mut |part| progress(Reading::At(part)))
}

/// The sound `make` made under the name `sound`, for listening to it.
pub fn made(sound: &str, cache: &Path) -> Result<PathBuf> {
    ensure!(sound.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'), "INVALID_ARGUMENTS: {sound} is not a sound");
    let path = cache.join("speech").join(format!("{sound}.wav"));
    ensure!(path.is_file(), "SOUND_UNAVAILABLE: this speech was cleared; read it aloud again");
    Ok(path)
}

pub(crate) fn remove_if_there(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Writes a file under another name first, so nobody reads half of it.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let part = path.with_extension(format!("{}.part", new_id()));
    let folder = path.parent().context("The file has no folder")?;
    let written = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&part, bytes));
    written.and_then(|()| std::fs::rename(&part, path)).with_context(|| {
        let _ = std::fs::remove_file(&part);
        format!("Writing {}. Free some disk space and try again", path.display())
    })
}

/// Keeps what was `made` from `text` as a file of the project's own beside the recorded voiceovers, and stores when its
/// words are said, so captions and the transcript have them without recognising anything.
pub fn keep(made: &Made, text: &str, voice: &Voice, transcripts: &TranscriptStore) -> Result<Asset> {
    let text = check_text(text, voice)?;
    let folder = nuzky_session::store::data_dir().join("recordings");
    std::fs::create_dir_all(&folder).with_context(|| format!("Creating {}", folder.display()))?;
    let path = folder.join(format!("voiceover-{}.wav", new_id()));
    std::fs::copy(&made.path, &path)
        .with_context(|| format!("Writing {}. Free some disk space and try again", path.display()))?;
    let asset = describe(&path, text, voice).and_then(|asset| {
        transcripts.put(&asset, &record(made, &asset, voice, transcripts)?)?;
        Ok(asset)
    });
    asset.inspect_err(|_| drop(std::fs::remove_file(&path)))
}

fn describe(path: &Path, text: &str, voice: &Voice) -> Result<Asset> {
    let mut asset = nuzky_engine::media::probe(path, new_id()).context("Reading the speech")?;
    ensure!(asset.kind == AssetKind::Audio, "Reading the speech: it is not a sound");
    asset.name = name(text);
    asset.speech = Some(Speech { text: text.to_owned(), voice: voice.id.to_string() });
    Ok(asset)
}

/// The first words of the text, as a clip on the timeline shows them.
fn name(text: &str) -> String {
    let mut name = String::new();
    for word in text.split_whitespace() {
        if !name.is_empty() && name.chars().count() + word.chars().count() >= NAME_CHARS {
            return name + "…";
        }
        name += if name.is_empty() { "" } else { " " };
        name.extend(word.chars().take(NAME_CHARS));
    }
    name
}

fn record(made: &Made, asset: &Asset, voice: &Voice, transcripts: &TranscriptStore) -> Result<Record> {
    let end = |us: i64| us.min(asset.duration_us);
    let words: Vec<Word> = made
        .words
        .iter()
        .map(|w| Word { start_us: end(w.start_us), end_us: end(w.end_us), text: w.text.clone(), probability: 1.0 })
        .collect();
    let segments = words
        .split_inclusive(|word| word.text.ends_with(['.', '!', '?', '…', '。', '！', '？']))
        .filter_map(|said| {
            let text = nuzky_engine::writing::join(said.iter().map(|w| &w.text));
            Some(Segment { start_us: said.first()?.start_us, end_us: said.last()?.end_us, text })
        })
        .collect();
    Ok(Record {
        version: VERSION,
        fingerprint: transcripts.fingerprint(asset)?,
        duration_us: asset.duration_us,
        model: MADE.into(),
        language: voice.language.to_string(),
        words,
        segments,
        alignment: Some(MADE.into()),
        heard: None,
        unwritten: Vec::new(),
    })
}

/// The clip `id` with its track, when it plays text read aloud, and what it says.
pub fn spoken<'a>(project: &'a Project, id: &str) -> Option<(&'a Track, &'a Clip, &'a Speech)> {
    project.tracks.iter().find_map(|track| {
        let clip = track.clips.iter().find(|clip| clip.id == id)?;
        Some((track, clip, project.asset(played(clip)?)?.speech.as_ref()?))
    })
}

/// The clip that plays `asset`.
pub fn clip_of<'a>(project: &'a Project, asset: &Asset) -> Option<&'a Clip> {
    let mut clips = project.tracks.iter().flat_map(|t| &t.clips);
    clips.find(|c| played(c) == Some(&asset.id))
}

/// The edits that put `asset`, made by `keep`, on the timeline of `project`. With `captions`,
/// and wherever the speech it replaces had them, its words become captions in the look the others have. `media` is the
/// project with full paths.
pub fn plan(
    project: &Project,
    media: &Project,
    asset: &Asset,
    place: &Place,
    captions: bool,
    stores: (&TranscriptStore, &Path),
    cancel: &AtomicBool,
) -> Result<Vec<EditCmd>> {
    let add = match place {
        Place::At(start_us) => vec![
            EditCmd::AddAssets { assets: vec![asset.clone()] },
            EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some((*start_us).max(0)), track_id: None },
        ],
        Place::Instead(clip_id) => {
            ensure!(
                spoken(project, clip_id).is_some(),
                "NOT_READ_ALOUD: The clip {clip_id} is gone or was not read aloud from text."
            );
            vec![EditCmd::ReplaceSpeech { clip_id: clip_id.clone(), asset: asset.clone() }]
        }
    };
    let mut after = project.clone();
    for command in &add {
        after.apply(command.clone())?;
    }
    let clip = clip_of(&after, asset).context("The speech has no clip")?;
    let (clip_id, end) = (clip.id.clone(), clip.end_us());
    let mut after_media = after.clone();
    for asset in &mut after_media.assets {
        if let Some(known) = media.asset(&asset.id) {
            asset.path.clone_from(&known.path);
        }
    }
    let old: Vec<(i64, String)> = match place {
        Place::At(_) => Vec::new(),
        Place::Instead(clip_id) => captions_of(project, clip_id),
    };
    if !captions && old.is_empty() {
        return Ok(add);
    }
    let mut commands = add;
    // Captions past the end of the picture would make the video longer, all black.
    let span = TimeRange { start_us: clip.start_us, end_us: picture_end(project).map_or(end, |last| last.min(end)) };
    let scope = if captions { vec![span] } else { free_of_others(project, span, &old) };
    let (said, shown) = said_by(&after_media, &clip_id, stores.0)?;
    let captioned = |range: &TimeRange| said.words.iter().any(|w| (range.start_us..range.end_us).contains(&w.start_us));
    if scope.iter().any(captioned) {
        // Its captions that start outside of it, as after it was moved, make way for the new ones too.
        let outside = old.iter().map(|(start, _)| TimeRange { start_us: *start, end_us: start + 1 });
        let outside = outside.filter(|r| !scope.iter().any(|s| (s.start_us..s.end_us).contains(&r.start_us)));
        let mut replaced: Vec<TimeRange> = outside.chain(scope.iter().cloned()).collect();
        replaced.sort_by_key(|r| r.start_us);
        let stopped = || cancel.load(std::sync::atomic::Ordering::Relaxed);
        let args = Captions::over(vec![clip_id]);
        let cache = stores.1;
        let (mut edit, _) =
            crate::tools::captions_of(&args, &after, &after_media, (&said, &shown), Some(&replaced), cache, &stopped)?;
        crate::transcript::keep_clear(&mut edit, &after_media, false, cancel);
        commands.push(edit);
    } else if !old.is_empty() {
        commands.push(EditCmd::DeleteClips { clip_ids: old.into_iter().map(|(_, id)| id).collect() });
    }
    check_cancel(cancel)?;
    Ok(commands)
}

/// Where the picture and its titles end, without the captions; none on a timeline of sound alone.
fn picture_end(project: &Project) -> Option<i64> {
    let shown = project.tracks.iter().filter(|t| t.kind != TrackKind::Audio && !t.is_captions());
    shown.flat_map(|t| &t.clips).map(Clip::end_us).max()
}

/// The parts of `span` no caption is over but those in `own`.
fn free_of_others(project: &Project, span: TimeRange, own: &[(i64, String)]) -> Vec<TimeRange> {
    let captions = project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    let mut others: Vec<&Clip> = captions.filter(|c| !own.iter().any(|(_, id)| *id == c.id)).collect();
    others.sort_by_key(|c| c.start_us);
    let mut free = Vec::new();
    let mut from = span.start_us;
    for other in others {
        if other.start_us > from {
            free.push(TimeRange { start_us: from, end_us: other.start_us.min(span.end_us) });
        }
        from = from.max(other.end_us());
    }
    free.push(TimeRange { start_us: from, end_us: span.end_us });
    free.retain(|r| r.start_us < r.end_us);
    free
}

/// The words the clip `id` says, muted or not, and how captions show them after what is said before it.
pub(crate) fn said_by(
    media: &Project,
    id: &str,
    transcripts: &TranscriptStore,
) -> Result<(Derived, Vec<TimelineWord>)> {
    let mut heard = media.clone();
    for track in &mut heard.tracks {
        let Some(clip) = track.clips.iter_mut().find(|c| c.id == id) else { continue };
        track.muted = false;
        if let ClipContent::Media { volume, .. } = &mut clip.content {
            *volume = 1.0;
        }
    }
    let mut said = crate::transcript::derive(&heard, transcripts)?;
    let mut shown = said.caption_words();
    shown.retain(|word| word.clip_id == id);
    said.words.retain(|word| word.clip_id == id);
    Ok((said, shown))
}

/// What agents and the command line hear of speech on the timeline: its clip, how long it is and when its words are said.
pub fn answer(project: &Project, asset: &Asset, transcripts: &TranscriptStore) -> Result<Value> {
    let clip = clip_of(project, asset).context("The speech has no clip")?;
    let track = project.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == clip.id));
    let words = transcripts.get(asset)?.map_or(0, |record| record.words.len());
    let captions = caption_ids(project, clip.start_us, clip.end_us()).len();
    let over = |c: &&Clip| c.id != clip.id && c.start_us < clip.end_us() && clip.start_us < c.end_us();
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(over);
    let talks_over: Vec<&str> = clips.map(|c| c.id.as_str()).filter(|id| spoken(project, id).is_some()).collect();
    Ok(json!({
        "clip_id": clip.id, "track_id": track.map(|t| &t.id), "asset_id": asset.id,
        "start_us": clip.start_us, "end_us": clip.end_us(), "words": words, "captions": captions,
        "talks_over": talks_over,
        "past_the_picture_us": picture_end(project).map_or(0, |last| (clip.end_us() - last).max(0)),
    }))
}

/// Every voice, for a list to choose from.
pub fn list() -> Value {
    let models = nuzky_analysis::models_dir();
    // The id of such a voice ends with the language it reads in.
    let online: Value = elevenlabs::languages().into_iter().map(|(code, _)| code).collect();
    let voices = voices().into_iter().map(|voice| {
        let missing = nuzky_vision::models::missing(&files(&voice), &models);
        let mut listed = json!({
            "id": voice.id, "name": voice.name, "own": voice.is_own(), "language": voice.language, "speaks": voice.speaks,
            "sounds": voice.sounds, "natural": voice.natural(), "memory_mb": voice.memory_mb(),
            "not_here": unavailable(&voice),
            "optional": voice.optional, "caution": voice.caution, "sample_text": voice.sample_text(),
            "terms": voice.terms.map(|terms| json!({
                "name": terms.name, "url": terms.url, "duty": terms.duty, "never_use_for": terms.forbidden,
                "agreed": agreed(&voice),
            })),
            "downloaded": missing.is_empty(),
            "download_mb": missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000),
        });
        if matches!(voice.engine, Engine::ElevenLabs { .. }) {
            listed["languages"] = online.clone();
        }
        listed
    });
    voices.collect()
}

/// Plans and applies an edit on the project as it is now, again when it changed in between.
pub fn with_newest<T>(
    session: &ProjectSession,
    on: &str,
    mut edit: impl FnMut(&SessionState) -> Result<T>,
) -> Result<T> {
    let mut tries = 0;
    loop {
        tries += 1;
        match edit(&session.state_on(on)?) {
            Err(error) if tries < 5 && format!("{error:#}").contains("STALE_REVISION") => {}
            done => return done,
        }
    }
}

/// Refuses a voice whose words would become captions this device cannot draw, before anybody pays for the reading.
pub fn check_captions(project: &Project, place: &Place, captions: bool, voice: &Voice) -> Result<()> {
    let again = matches!(place, Place::Instead(id) if captioned(project, id));
    if captions || again { crate::transcript::ensure_drawn(Some(&voice.language)) } else { Ok(()) }
}

/// Whether reading the clip `id` again changes captions too, those made from what it says.
pub fn captioned(project: &Project, id: &str) -> bool {
    !captions_of(project, id).is_empty()
}

/// The captions made from the reading aloud the clip `id` is of, with where they start.
fn captions_of(project: &Project, id: &str) -> Vec<(i64, String)> {
    let Some(reading) = spoken(project, id).and_then(|(_, clip, _)| clip.reading_id()) else { return Vec::new() };
    let captions = project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    captions.filter(|c| c.reading.as_deref() == Some(reading)).map(|c| (c.start_us, c.id.clone())).collect()
}

/// The file the clip plays.
fn played(clip: &Clip) -> Option<&str> {
    match &clip.content {
        ClipContent::Media { asset_id, .. } => Some(asset_id),
        _ => None,
    }
}

fn caption_ids(project: &Project, from: i64, to: i64) -> Vec<String> {
    let captions = project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    captions.filter(|c| (from..to).contains(&c.start_us)).map(|c| c.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::CaptionSegment;

    /// Speech of `words`, one a second, as `make` and `keep` leave it.
    fn speech(dir: &Path, store: &TranscriptStore, id: &str, words: &str) -> Asset {
        let written: Vec<&str> = words.split(' ').collect();
        let frames = written.len() as u64 * 22_050;
        let path = dir.join(format!("{id}.wav"));
        let mut sound = nuzky_engine::audio::wav_header(22_050, frames).to_vec();
        sound.resize(44 + frames as usize * 2, id.len() as u8);
        std::fs::write(&path, sound).unwrap();
        let mut asset = nuzky_engine::media::probe(&path, id.into()).unwrap();
        asset.speech = Some(Speech { text: words.into(), voice: "en-heart".into() });
        let said = |(i, word): (usize, &&str)| SpokenWord {
            text: (*word).into(),
            start_us: i as i64 * 1_000_000,
            end_us: i as i64 * 1_000_000 + 800_000,
        };
        let made = Made { path, words: written.iter().enumerate().map(said).collect() };
        store.put(&asset, &record(&made, &asset, speak::voice("en-heart").unwrap(), store).unwrap()).unwrap();
        asset
    }

    /// Text read again takes only its own captions along: those of another speech it now runs into, and one of the video
    /// that happens to say a word of it, are someone's work. No caption goes past the end of the picture.
    #[test]
    fn speech_read_again_keeps_the_captions_of_others_and_none_past_the_picture() {
        let dir = std::env::temp_dir().join(format!("nuzky-read-aloud-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        let go = AtomicBool::new(false);
        let mut project = Project::new("read aloud");
        let picture = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4", "kind": "video",
            "durationUs": 12_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": false});
        project.apply(EditCmd::AddAssets { assets: vec![serde_json::from_value(picture).unwrap()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let read = |project: &mut Project, asset: &Asset, place: Place, captions: bool| {
            let edits = plan(project, project, asset, &place, captions, (&store, &dir), &go).unwrap();
            for edit in edits {
                project.apply(edit).unwrap();
            }
            clip_of(project, asset).unwrap().id.clone()
        };
        let texts = |project: &Project| -> Vec<(i64, String)> {
            let captions = project.tracks.iter().filter(|t| t.is_captions()).flat_map(|t| &t.clips);
            let text = |c: &Clip| match &c.content {
                ClipContent::Text { text, .. } => (c.start_us, text.replace('\n', " ")),
                _ => unreachable!(),
            };
            captions.map(text).collect()
        };

        let a = read(&mut project, &speech(&dir, &store, "a", "one more tip like this"), Place::At(0), true);
        read(&mut project, &speech(&dir, &store, "bb", "this is it"), Place::At(5_100_000), true);
        let second: Vec<_> = texts(&project).into_iter().filter(|(at, _)| *at >= 5_100_000).collect();
        assert!(!second.is_empty() && texts(&project).len() > second.len());
        let longer = speech(&dir, &store, "ccc", "another tip that is now much longer like it");
        read(&mut project, &longer, Place::Instead(a.clone()), false);
        let after = texts(&project);
        assert!(second.iter().all(|caption| after.contains(caption)), "{second:?} in {after:?}");
        assert!(after[0].1.starts_with("Another") && !after.iter().any(|(_, text)| text.contains("One")), "{after:?}");

        // Sped up and moved far since, and one written anew, its captions stand where they were and are still its own.
        let faster = serde_json::json!({"type": "updateClip", "clipId": a, "speed": 1.25});
        project.apply(serde_json::from_value(faster).unwrap()).unwrap();
        let track = project.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == a)).map(|t| t.id.clone());
        let moved = EditCmd::MoveClip { clip_id: a.clone(), track_id: track, start_us: 9_000_000, new_track: None };
        project.apply(moved).unwrap();
        let first = project.tracks.iter_mut().find(|t| t.is_captions()).unwrap().clips.first_mut().unwrap();
        let ClipContent::Text { text, .. } = &mut first.content else { unreachable!() };
        *text = "by hand".into();
        assert!(captioned(&project, &a));
        read(&mut project, &speech(&dir, &store, "ggggggg", "this"), Place::Instead(a.clone()), false);
        let after = texts(&project);
        assert_eq!(after.iter().filter(|caption| !second.contains(caption)).count(), 1, "{after:?}");
        assert!(second.iter().all(|caption| after.contains(caption)), "{after:?}");

        // A copy of a speech that was nudged since says something else: the captions of the first stay.
        let mut twice = Project { tracks: project.tracks[..1].to_vec(), ..project.clone() };
        let first = read(&mut twice, &speech(&dir, &store, "hhhhhhhh", "one more tip"), Place::At(2_000_000), true);
        let captions = texts(&twice);
        let track = twice.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == first)).map(|t| t.id.clone());
        let nudged =
            EditCmd::MoveClip { clip_id: first.clone(), track_id: track, start_us: 2_300_000, new_track: None };
        twice.apply(nudged).unwrap();
        twice
            .apply(serde_json::from_value(serde_json::json!({"type": "duplicateClip", "clipId": first})).unwrap())
            .unwrap();
        let copy = twice.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id != first && played(c) == Some("hhhhhhhh"));
        let copy = copy.unwrap().id.clone();
        assert!(!captioned(&twice, &copy) && captioned(&twice, &first));
        read(&mut twice, &speech(&dir, &store, "iiiiiiiii", "now this"), Place::Instead(copy), false);
        assert_eq!(texts(&twice), captions);

        // Pasted with its captions, nudged and read again, the pasted ones change and those of the first stay.
        let copied = twice.tracks[1..].iter().flat_map(|t| t.clips.iter().map(move |clip| (t, clip)));
        let copied = copied.filter(|(_, c)| played(c).is_none() || c.id == first).map(|(t, clip)| {
            serde_json::json!({"trackId": t.id, "trackKind": t.kind, "keepInPlace": t.keep_in_place, "clip": clip})
        });
        let paste = serde_json::json!({"type": "pasteClips", "clips": copied.collect::<Vec<_>>(), "atUs": 5_300_000});
        twice.apply(serde_json::from_value(paste).unwrap()).unwrap();
        assert_eq!(texts(&twice).len(), captions.len() * 2);
        let again = twice.tracks.iter().flat_map(|t| &t.clips).filter(|c| played(c) == Some("hhhhhhhh"));
        let again = again.max_by_key(|c| c.start_us).unwrap().id.clone();
        let track = twice.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == again)).map(|t| t.id.clone());
        let nudged =
            EditCmd::MoveClip { clip_id: again.clone(), track_id: track, start_us: 5_900_000, new_track: None };
        twice.apply(nudged).unwrap();
        read(&mut twice, &speech(&dir, &store, "jjjjjjjjjj", "that"), Place::Instead(again), false);
        let (kept, new): (Vec<_>, Vec<_>) = texts(&twice).into_iter().partition(|caption| captions.contains(caption));
        assert!(kept == captions && new.iter().all(|(_, text)| text == "that") && new.len() == 1, "{kept:?} {new:?}");

        // Captioned in two pieces and one moved to another track, either piece read again makes the speech whole.
        let mut pieces = Project { tracks: project.tracks[..1].to_vec(), ..project.clone() };
        let whole = speech(&dir, &store, "kkkkkkkkkkk", "we go to the big house");
        let left = read(&mut pieces, &whole, Place::At(1_000_000), false);
        let split = serde_json::json!({"type": "splitClip", "clipId": left, "atUs": 4_000_000});
        pieces.apply(serde_json::from_value(split).unwrap()).unwrap();
        let mut said = crate::transcript::derive(&pieces, &store).unwrap();
        said.words.retain(|w| w.start_us < 7_000_000);
        let args = Captions::over(pieces.tracks[1].clips.iter().map(|c| c.id.clone()).collect());
        let made =
            crate::tools::captions_of(&args, &pieces, &pieces, (&said, &said.words), None, &dir, &|| false).unwrap().0;
        pieces.apply(made).unwrap();
        assert!(texts(&pieces).len() > 1);
        let right = pieces.tracks[1].clips.iter().find(|c| c.id != left).unwrap().id.clone();
        let apart = EditCmd::MoveClip {
            clip_id: right.clone(),
            track_id: None,
            start_us: 4_000_000,
            new_track: Some(nuzky_engine::edit::TrackSide::Above),
        };
        pieces.apply(apart).unwrap();
        for (id, new) in [(left, "llllllllllll"), (right, "mmmmmmmmmmmmm")] {
            let mut whole = pieces.clone();
            read(&mut whole, &speech(&dir, &store, new, "new"), Place::Instead(id), false);
            assert_eq!(texts(&whole), [(1_000_000, "New".to_owned())]);
        }

        let mut video = Project { tracks: project.tracks[..1].to_vec(), ..project.clone() };
        let quiet = read(&mut video, &speech(&dir, &store, "dddd", "this and that"), Place::At(0), false);
        let style = crate::params::default_look().style;
        let other = CaptionSegment {
            start_us: 1_400_000,
            end_us: 2_400_000,
            text: "a".into(),
            words: Vec::new(),
            reading: None,
        };
        let add = EditCmd::AddCaptions {
            segments: vec![other],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        };
        video.apply(add).unwrap();
        read(&mut video, &speech(&dir, &store, "eeeee", "something else"), Place::Instead(quiet), false);
        assert_eq!(texts(&video), [(1_400_000, "a".to_owned())]);

        read(&mut video, &speech(&dir, &store, "ffffff", "one two three four five"), Place::At(10_000_000), true);
        let end = video.tracks.iter().filter(|t| t.is_captions()).flat_map(|t| &t.clips).map(Clip::end_us).max();
        assert!(texts(&video).len() > 1 && end <= Some(12_000_000), "{:?}", texts(&video));
        std::fs::remove_dir_all(dir).ok();
    }
}
