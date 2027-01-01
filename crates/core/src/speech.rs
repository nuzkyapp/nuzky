//! Speech recognition: its models (which are there, removing one, what setting it up downloads and whether it fits),
//! and the job that recognises the heard files and makes captions from their words.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Context;
use nuzky_analysis::{CaptionGrouping, VAD_MODEL, models_dir};
use nuzky_engine::edit::{CaptionPreset, TimeRange};
use nuzky_engine::model::{Animation, Asset, Project, TextStyle, language_name};
use nuzky_engine::speech::{Word, map_words};
pub use nuzky_mcp::model_download::free_bytes;
use nuzky_mcp::online_speech::made;
pub use nuzky_mcp::speech_models::download_setup;
use nuzky_mcp::speech_models::{self, mb};
use nuzky_mcp::transcript::{self, Timing, VAD_INTEGRITY, download_speech, missing_model_bytes};
use nuzky_session::transcripts::{Record, TranscriptStore};
use serde::{Deserialize, Serialize};

use crate::jobs::{Jobs, Open, Report, check_cancelled, count_label, kind};
use crate::online_speech;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechModel {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: u32,
    pub downloaded: bool,
}

pub fn speech_models() -> Vec<SpeechModel> {
    speech_models::offered()
        .iter()
        .map(|(id, label, integrity)| SpeechModel {
            id,
            label,
            size_mb: mb(integrity.size),
            downloaded: speech_models::missing(id) == 0,
        })
        .collect()
}

/// Deletes a downloaded speech model as `speech_models::remove` does. Refused while speech is recognised, by a job of
/// `jobs`, one of `others` (the agents' jobs) or another Nuzky process, or while a model downloads.
pub fn remove_speech_model(jobs: &Jobs, others: Vec<&str>, id: &str) -> Result<Vec<SpeechModel>, String> {
    // Held while the files go, so no recognition or download in this app starts in between.
    let running = jobs.lock().unwrap();
    let mut kinds = running.keys().map(|id| kind(id)).chain(others);
    let in_use = kinds.find_map(|kind| match kind {
        "speech-model" | "models" => {
            Some("MODEL_IN_USE: Wait for the speech model download to finish, then remove the model.")
        }
        "captions" | "transcript" | "transcribe" | "transcription" | "style" | "own-voice" => {
            Some("MODEL_IN_USE: Wait for speech recognition to finish, then remove the model.")
        }
        _ => None,
    });
    if let Some(why) = in_use {
        return Err(why.into());
    }
    speech_models::remove(id).map_err(|e| format!("{e:#}"))?;
    Ok(speech_models())
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSetupModel {
    pub id: &'static str,
    /// What is left of the model's own file.
    pub missing_mb: u32,
    /// Words out of 100 it gets wrong in the language, as Nuzky measured; None for a language not measured.
    pub words_wrong: Option<f64>,
    /// How many times quicker than the most accurate model it is on this kind of computer; None for that model.
    pub quicker: Option<u8>,
    /// Codes of the languages it is good in, as `speech_models::good_in`.
    pub good_in: Vec<&'static str>,
}

/// What `start_speech_setup` would still download in a language, part by part, so Get set up can say what its
/// Download size is made of: the model picked, the voice detector and the language's word timing model.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSetup {
    /// The language all of this is for: the one asked about, and for "auto" the computer's when the app offers it.
    pub language: String,
    /// Recognition runs on the GPU: Metal on macOS, Vulkan on Linux and Windows.
    pub gpu: bool,
    /// That card has little memory, so a smaller model is recommended, as on the processor.
    pub small_card: bool,
    /// The graphics card crashed Nuzky while it recognised speech, so the processor does until the person asks for the
    /// card again.
    pub card_failed: bool,
    /// None when the language has no word timing model, so its word times are estimates.
    pub word_timing_mb: Option<u32>,
    pub word_timing_missing_mb: u32,
    pub voice_detector_missing_mb: u32,
    pub models: Vec<SpeechSetupModel>,
    /// The model for this computer and the language.
    pub recommended: &'static str,
    /// The model captions use until the user picks one.
    pub automatic: &'static str,
    /// The model the user picked; None while Nuzky chooses.
    pub picked: Option<&'static str>,
    /// What the file of Fast, a model Nuzky no longer offers, still takes; None once it is gone.
    pub retired_mb: Option<u32>,
}

pub fn speech_setup(language: &str) -> SpeechSetup {
    let language = speech_models::likely(language);
    let align = nuzky_analysis::align_model(language);
    SpeechSetup {
        language: language.to_owned(),
        gpu: speech_models::on_gpu(),
        small_card: nuzky_analysis::small_card(),
        card_failed: nuzky_analysis::card_failed(),
        word_timing_mb: align.map(|model| mb(model.size)),
        word_timing_missing_mb: align
            .map_or(0, |model| mb(missing_model_bytes(&models_dir().join(model.file), model.size))),
        voice_detector_missing_mb: mb(missing_model_bytes(&models_dir().join(VAD_MODEL), VAD_INTEGRITY.size)),
        models: speech_models::offered()
            .iter()
            .map(|(id, ..)| SpeechSetupModel {
                id,
                missing_mb: mb(speech_models::missing(id)),
                words_wrong: speech_models::words_wrong(id, language),
                quicker: speech_models::quicker(id),
                good_in: speech_models::good_in(id),
            })
            .collect(),
        recommended: speech_models::recommended(language),
        automatic: speech_models::automatic(language),
        picked: speech_models::picked(),
        retired_mb: Some(mb(speech_models::retired_bytes())).filter(|mb| *mb > 0),
    }
}

/// `speech_models::check_setup` with its reason as the shells show it.
pub fn check_setup(model: &str, language: &str) -> Result<u64, String> {
    speech_models::check_setup(model, language).map_err(|e| format!("{e:#}"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionRequest {
    pub model: String,
    /// ISO code such as "cs", or "auto".
    pub language: String,
    pub style: TextStyle,
    /// Entry and exit animations of every caption, from the caption style.
    #[serde(default)]
    pub anim_in: Option<Animation>,
    #[serde(default)]
    pub anim_out: Option<Animation>,
    /// Most words on screen at once, PHRASE_MAX_WORDS for whole phrases; `None` keeps what the captions there hold,
    /// else what suits the shape of the video.
    #[serde(default)]
    pub max_words: Option<u8>,
    /// Makes captions only over these clips, keeping the other captions; `None` captions the whole video.
    #[serde(default)]
    pub clip_ids: Option<Vec<String>>,
}

pub const PHRASE_MAX_WORDS: u8 = 12;
const GONE: &str = "A selected clip was removed. Select the clips again.";

/// What Generate captions: the timeline ranges of the clips `clip_ids`, or the whole video, and the heard files there,
/// which it transcribes first when they have no transcript. Caption style tiles show what it would make from the same.
pub struct CaptionScope {
    pub ranges: Option<Vec<TimeRange>>,
    pub heard: HashSet<String>,
}

pub fn caption_scope(project: &Project, clip_ids: Option<&[String]>) -> anyhow::Result<CaptionScope> {
    Ok(match clip_ids {
        Some(ids) => {
            let ranges = transcript::clip_ranges(project, ids).context(GONE)?;
            CaptionScope { heard: transcript::heard_assets_in(project, &ranges), ranges: Some(ranges) }
        }
        None => CaptionScope { ranges: None, heard: transcript::heard_assets(project) },
    })
}

impl CaptionScope {
    /// Every heard file it captions has a transcript.
    pub fn ready(&self, derived: &transcript::Derived) -> bool {
        derived.untranscribed.iter().all(|id| !self.heard.contains(id))
    }
}

/// How Generate groups words into captions of `project`: at most `max_words`, else as `CaptionRequest` says.
pub fn grouping(project: &Project, max_words: Option<u8>) -> CaptionGrouping {
    nuzky_mcp::caption_choices::grouping(project, max_words.map(usize::from))
}

/// What a recognition job does; captions are built from the words once they are all there.
pub struct SpeechRequest {
    pub model: String,
    pub language: String,
    /// Recognise every heard file again, not only those without a transcript.
    pub refresh: bool,
    /// Go on with the model also where it writes nonsense in the language heard.
    pub any_model: bool,
    pub timing: Timing,
    pub captions: Option<CaptionRequest>,
}

impl SpeechRequest {
    /// The job's kind: `captions` or `transcript`.
    pub fn kind(&self) -> &'static str {
        if self.captions.is_some() { "captions" } else { "transcript" }
    }

    /// What the job is called.
    pub fn label(&self) -> String {
        match self.captions.as_ref().map(|c| c.clip_ids.as_deref()) {
            Some(Some(ids)) => format!("Captions for {}", count_label(ids.len(), "clip", "clips")),
            Some(None) => "Auto captions".into(),
            None => "Transcript".into(),
        }
    }

    /// Checks the request against `project` before the job starts, and answers the heard files it recognises.
    pub fn assets(&self, project: Project) -> Result<Vec<Asset>, String> {
        let clip_ids = self.captions.as_ref().and_then(|c| c.clip_ids.as_deref());
        let heard = caption_scope(&project, clip_ids).map_err(|_| GONE.to_owned())?.heard;
        if heard.is_empty() {
            return Err(if self.captions.as_ref().is_some_and(|c| c.clip_ids.is_some()) {
                "None of the selected clips has sound to caption.".into()
            } else {
                "No video clip with sound on the timeline to transcribe.".into()
            });
        }
        Ok(project.assets.into_iter().filter(|a| heard.contains(&a.id)).collect())
    }

    /// The files of `assets` the job recognises: every one with `refresh` but those read aloud from text, whose words are
    /// known and those ElevenLabs would only recognise the same again, else those without a transcript and those recognised in a language they are not spoken in, once theirs is
    /// asked for. One that cannot be read is left out, and the transcript says why.
    pub fn unheard(&self, store: &TranscriptStore, mut assets: Vec<Asset>) -> Vec<Asset> {
        let same = |stored: &Record| online_speech::asked(self) && made(stored, &self.language);
        let again = |stored: &Record| {
            let spoken = stored.mistaken_for();
            self.refresh && !same(stored)
                || spoken.is_some_and(|spoken| self.language == "auto" || self.language == spoken)
        };
        assets.retain(|asset| {
            store.get(asset).is_ok_and(|stored| stored.is_none_or(|stored| asset.speech.is_none() && again(&stored)))
        });
        assets
    }

    /// What to do when the words of `assets` are not in the language asked for or clearly not in that of their speech,
    /// about the first such file; empty when all are fine.
    fn advice(&self, store: &TranscriptStore, assets: &[Asset]) -> String {
        let recognised: Vec<(&str, Record)> = assets
            .iter()
            .filter(|asset| asset.speech.is_none())
            .filter_map(|asset| Some((asset.name.as_str(), store.get(asset).ok()??)))
            .filter(|(_, stored)| !stored.words.is_empty())
            .collect();
        if let (Some(asked), Some((file, stored))) = (language_name(&self.language), recognised.first())
            && recognised.iter().all(|(_, stored)| stored.language != self.language)
        {
            let was = language_name(&stored.language).unwrap_or("another language");
            return format!(
                ". {file} was recognised as {was}. If it is spoken in {asked}, choose Transcribe again in Transcript"
            );
        }
        let spoken = recognised
            .iter()
            .find_map(|(file, stored)| Some(format!("{file} sounds like {}", language_name(stored.mistaken_for()?)?)));
        spoken.map_or_else(String::new, |spoken| {
            format!(". {spoken}: choose it under Spoken language, then make this again")
        })
    }
}

/// What to do about a transcript whose model writes nonsense in its language.
fn weak_advice(stored: &Record) -> String {
    if let Some(error) = speech_models::check_memory(&stored.language).err() {
        return format!(". Most words are wrong. {}", error.to_string().trim_start_matches("MODEL_NO_MEMORY: "));
    }
    format!(
        ". {} gets about {:.0}% of {} {} wrong: choose {} under Accuracy, then Transcribe again in Transcript",
        speech_models::name(&stored.model),
        speech_models::words_wrong(&stored.model, &stored.language).unwrap_or_default().round(),
        language_name(&stored.language).unwrap_or("these"),
        speech_models::counted(&stored.language),
        speech_models::name(speech_models::trusted(&stored.language)),
    )
}

/// Words the running job has just recognised, where the timeline plays them now, for the shell to show before the
/// transcript is ready. Their times are estimates until then.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HeardWords {
    pub session_epoch: String,
    pub timeline_id: String,
    pub words: Vec<HeardWord>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HeardWord {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
}

/// `words` of `asset` on the job's timeline as it is now; none once another project is open.
fn heard_words(open: &impl Open, asset: &Asset, words: &[Word]) -> Option<HeardWords> {
    let view = open.read("", &mut |host| host.session.state_on(open.timeline())).ok()?;
    let sources = HashMap::from([(asset.id.clone(), words.to_vec())]);
    let words = map_words(&view.project, &sources)
        .into_iter()
        .map(|word| HeardWord { start_us: word.start_us, end_us: word.end_us, text: word.text })
        .collect::<Vec<_>>();
    (!words.is_empty()).then(|| HeardWords {
        session_epoch: view.stamp.session_epoch,
        timeline_id: open.timeline().to_owned(),
        words,
    })
}

/// Checks the model and the language of a recognition job before anything else.
pub fn check_request(request: &SpeechRequest) -> Result<(), String> {
    if online_speech::asked(request) {
        nuzky_mcp::online_speech::check_agreed().map_err(|e| format!("{e:#}"))?;
    } else if speech_models::file(&request.model).is_none() {
        return Err("Unknown speech model".into());
    }
    nuzky_analysis::check_language(&request.language).map_err(|e| format!("{e:#}"))
}

/// Recognises `assets` of the project `open` reaches, storing each transcript in `store`, and then, for captions,
/// makes them from the words as one undo step. `heard` gets the words as they are recognised. Answers what the job
/// ends with.
pub fn run_speech(
    open: &impl Open,
    (store, cache): (&TranscriptStore, &Path),
    assets: Vec<Asset>,
    request: &SpeechRequest,
    cancel: &AtomicBool,
    report: Report,
    heard: &mut dyn FnMut(HeardWords),
) -> anyhow::Result<Option<String>> {
    const SWITCHED: &str = "Another project was opened, so the speech recognition result was not applied.";
    let unheard = request.unheard(store, assets.clone());
    let poor = |stored: &Record| speech_models::poor(&stored.model, &stored.language);
    let recognised = unheard.clone();
    let estimated = recognise(open, (store, cache), unheard, request, cancel, &mut *report, heard)?;
    check_cancelled(cancel)?;
    let mut advice = request.advice(store, &assets);
    let stored = |asset| store.get(asset).ok().flatten();
    if advice.is_empty()
        && !request.any_model
        && let Some(weak) = recognised.iter().filter_map(stored).find(|stored| !stored.words.is_empty() && poor(stored))
    {
        advice = weak_advice(&weak);
    }
    // Recognition goes on without the word timing model, for example offline; say so.
    let note = match request.timing {
        _ if !estimated => "",
        Timing::Installed => ". Word times are estimated: the word timing model is not downloaded",
        _ => ". Word times are estimated: the word timing model could not be loaded",
    };
    let (view, derived) = open.read(SWITCHED, &mut |host| {
        let view = host.session.state_on(open.timeline())?;
        let derived = transcript::derive(&view.project, &host.transcripts)?;
        Ok((view, derived))
    })?;
    if derived.words.is_empty() {
        anyhow::bail!(
            derived.unavailable.first().map_or("No speech was recognised.", |u| u.reason.as_str()).to_owned()
        );
    }
    let Some(captions) = &request.captions else {
        let reasons: Vec<&str> = derived.unavailable.iter().map(|u| u.reason.as_str()).collect();
        let unavailable = if reasons.is_empty() { String::new() } else { format!(". {}", reasons.join(" ")) };
        return Ok(Some(count_label(derived.words.len(), "word", "words") + note + &advice + &unavailable));
    };
    let scope = caption_scope(&view.project, captions.clip_ids.as_deref())?;
    if let Some(unavailable) = derived.unavailable.iter().find(|u| scope.heard.contains(&u.asset_id)) {
        anyhow::bail!(unavailable.reason.clone());
    }
    anyhow::ensure!(scope.ready(&derived), "A clip was added during recognition. Generate the captions again.");
    report(1.0, Some("Grouping captions"));
    let look = CaptionPreset {
        name: String::new(),
        style: captions.style.clone(),
        anim_in: captions.anim_in,
        anim_out: captions.anim_out,
    };
    let (cmd, count) = transcript::prepare_captions(
        &view,
        &derived,
        look,
        grouping(&view.project, captions.max_words),
        scope.ranges.as_deref(),
        cache,
        cancel,
    )?;
    check_cancelled(cancel)?;
    // Edits made meanwhile that move the speech refuse the captions through the speech layout key.
    let mut cmd = Some(cmd);
    open.edit(SWITCHED, &mut |host| {
        let cmd = cmd.take().context("captions applied twice")?;
        host.session.edit(vec![cmd], None, view.same_speech()).context("Applying captions")
    })?;
    let clips = captions.clip_ids.as_ref().map(|ids| format!(" to {}", count_label(ids.len(), "clip", "clips")));
    Ok(Some(count_label(count, "caption", "captions") + &clips.unwrap_or_default() + note + &advice))
}

/// Recognises each file once, in its own time, storing every transcript as soon as it is ready.
/// True when a file's words were to be measured but kept Whisper's estimates.
fn recognise(
    open: &impl Open,
    (store, cache): (&TranscriptStore, &Path),
    assets: Vec<Asset>,
    request: &SpeechRequest,
    cancel: &AtomicBool,
    report: Report,
    show: &mut dyn FnMut(HeardWords),
) -> anyhow::Result<bool> {
    if assets.is_empty() {
        report(1.0, Some("Using stored transcripts"));
        return Ok(false);
    }
    if online_speech::asked(request) {
        return online_speech::recognise((store, cache), &assets, request, cancel, report).map(|()| false);
    }
    let mut estimated = false;
    let models = download_speech(&request.model, cancel, |value, phase| report(value, Some(phase)))?;
    let mut recognised = HashSet::new();
    let heard = if request.timing == Timing::Off { 1.0 } else { 0.5 };
    let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
    let mut done = 0.0;
    for asset in &assets {
        check_cancelled(cancel)?;
        // The same file imported twice is recognised once.
        if !recognised.insert(store.fingerprint(asset)?) {
            done += asset.duration_us.max(1) as f64;
            continue;
        }
        let weight = asset.duration_us.max(1) as f64;
        let fraction = |part: f32| ((done + weight * f64::from(part)) / total) as f32;
        report(fraction(0.0), Some("Recognising speech"));
        let stage = |stage: transcript::Stage| match stage {
            transcript::Stage::Waiting => report(fraction(0.0), Some("Waiting for another transcription")),
            transcript::Stage::Recognising(part) => report(fraction(part * heard), Some("Recognising speech")),
            transcript::Stage::Heard(words) => {
                if let Some(words) = heard_words(open, asset, words) {
                    show(words);
                }
            }
            transcript::Stage::DownloadingAligner(_) => report(fraction(0.5), Some("Downloading word timing model")),
            transcript::Stage::Aligning(part) => {
                report(fraction(heard + part * (1.0 - heard)), Some("Measuring word times"))
            }
        };
        let SpeechRequest { model, language, any_model, timing, .. } = request;
        let (any_model, timing) = (*any_model, *timing);
        let record =
            transcript::recognise(store, asset, cache, model, &models, language, any_model, timing, cancel, stage)
                .with_context(|| format!("Transcribing {}", asset.name))?;
        done += weight;
        estimated |= timing != Timing::Off
            && record.alignment.is_none()
            && !record.words.is_empty()
            && nuzky_analysis::align_model(&record.language).is_some();
    }
    Ok(estimated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::fixtures::{file, store_words};
    use nuzky_engine::model::AssetKind;

    #[test]
    fn a_file_recognised_in_a_wrong_language_is_recognised_again_once_its_own_is_chosen() {
        let dir = std::env::temp_dir().join(format!("app-speech-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        // Recognised as Czech: one spoken in Czech, one in English, and one from before Nuzky looked.
        let assets =
            [("czech.mp4", Some("cs")), ("english.mp4", Some("en")), ("older.mp4", None)].map(|(name, heard)| {
                let asset = file(&dir, name, AssetKind::Video);
                store_words(&store, &asset);
                let record = Record { heard: heard.map(str::to_owned), ..store.get(&asset).unwrap().unwrap() };
                store.put(&asset, &record).unwrap();
                asset
            });
        let request = |language: &str| SpeechRequest {
            model: "fixture".into(),
            language: language.into(),
            refresh: false,
            any_model: false,
            timing: Timing::Off,
            captions: None,
        };
        let again = |language| {
            let unheard = request(language).unheard(&store, assets.to_vec());
            unheard.into_iter().map(|asset| asset.name).collect::<Vec<_>>()
        };
        for (language, files) in
            [("cs", vec![]), ("de", vec![]), ("en", vec!["english.mp4"]), ("auto", vec!["english.mp4"])]
        {
            assert_eq!(again(language), files, "{language}");
        }
        let advice = |language, asset: usize| request(language).advice(&store, &assets[asset..=asset]);
        assert_eq!(advice("cs", 0), "");
        assert!(advice("cs", 1).contains("english.mp4 sounds like English"), "{}", advice("cs", 1));
        assert_eq!(advice("cs", 2), "");
        for asset in [0, 2] {
            assert!(advice("en", asset).contains("If it is spoken in English, choose Transcribe again"), "{asset}");
        }
        let guessed =
            Record { language: "ru".into(), heard: Some("ru".into()), ..store.get(&assets[2]).unwrap().unwrap() };
        store.put(&assets[2], &guessed).unwrap();
        assert!(advice("uk", 2).contains("If it is spoken in Ukrainian"), "a guess Nuzky does not offer");
        let english = Record { language: "en".into(), ..store.get(&assets[1]).unwrap().unwrap() };
        store.put(&assets[1], &english).unwrap();
        assert_eq!(request("cs").advice(&store, &assets[..2]), "", "a video in two languages");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
