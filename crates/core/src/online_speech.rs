//! Recognising the open project's speech on the user's ElevenLabs account (`nuzky_mcp::online_speech`): what it would
//! cost, whether this device falls short without it, and the recognition itself in the jobs of `speech`.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nuzky_engine::model::{Asset, Project, language_name};
use nuzky_mcp::online_speech::{self, Cost, MODEL, Stage};
use nuzky_mcp::speech_models;
use nuzky_mcp::transcript::Timing;
use nuzky_session::transcripts::{Record, TranscriptStore};
use serde::Serialize;

use crate::jobs::{Report, check_cancelled};
use crate::speech::{SpeechRequest, caption_scope};

/// Where the speech of the open project can be recognised, for the panels that start it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnlineSpeech {
    /// An ElevenLabs account is connected.
    pub connected: bool,
    /// The user agreed to have speech recognised there, so nothing asks again.
    pub agreed: bool,
    /// Captions and transcripts are recognised there now.
    pub on: bool,
    /// What it gets when the files without a transcript are recognised, and when every file is recognised again.
    pub missing: Cost,
    pub again: Cost,
    /// What it has already and charges for, while the words did not come yet.
    pub awaited: Cost,
    /// The language asked about, when ElevenLabs says that it gets at most 5 of 100 words wrong in it.
    pub excellent_in: Option<String>,
    /// This device gets many words of the language wrong; None where it does well or nobody measured.
    pub short: Option<FallsShort>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FallsShort {
    /// The code of the language.
    pub language: String,
    /// The model used here, as the app calls it, and the words out of 100 it gets wrong in it.
    pub model: String,
    pub words_wrong: f64,
    /// The most accurate model this device has the memory for, when that gets fewer wrong.
    pub better: Option<BetterModel>,
    /// ElevenLabs says that it gets at most 5 of 100 wrong in it.
    pub excellent_there: bool,
    /// A transcript of this project was already made so.
    pub made: bool,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BetterModel {
    pub name: String,
    pub words_wrong: f64,
}

fn better(model: &str, language: &str) -> Option<BetterModel> {
    let wrong = |id: &str| speech_models::words_wrong(id, language);
    let used = wrong(model)?;
    let fitting = speech_models::offered().iter().filter(|(id, ..)| speech_models::fits(id));
    let fewer = fitting.filter_map(|(id, name, _)| Some((name, wrong(id).filter(|wrong| *wrong < used)?)));
    let (name, words_wrong) = fewer.min_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(BetterModel { name: (*name).into(), words_wrong })
}

/// Looks at the speech `clip_ids` play, or all of it, for recognition in `language` with `model` on this device.
pub fn look(
    project: Option<&Project>,
    store: &TranscriptStore,
    (model, language): (&str, &str),
    clip_ids: Option<&[String]>,
) -> Result<OnlineSpeech> {
    let heard: Vec<Asset> = match project {
        Some(project) => {
            let ids = caption_scope(project, clip_ids)?.heard;
            project.assets.iter().filter(|asset| ids.contains(&asset.id)).cloned().collect()
        }
        None => Vec::new(),
    };
    let cost = |refresh| {
        let request = SpeechRequest {
            model: MODEL.into(),
            language: language.into(),
            refresh,
            any_model: false,
            timing: Timing::Off,
            captions: None,
        };
        online_speech::cost(store, &request.unheard(store, heard.clone()), language)
    };
    let records: Vec<Option<Record>> = heard.iter().filter_map(|asset| store.get(asset).ok()).collect();
    Ok(OnlineSpeech {
        connected: nuzky_mcp::elevenlabs::connected(),
        agreed: online_speech::agreed(),
        on: online_speech::on(),
        missing: cost(false),
        again: cost(true),
        awaited: online_speech::awaited(store, &heard, language),
        excellent_in: Some(speech_models::likely(language)).filter(|l| online_speech::excellent(l)).map(str::to_owned),
        short: falls_short(&records, model, language),
    })
}

fn weak(model: &str, language: &str) -> Option<f64> {
    speech_models::words_wrong(model, language).filter(|_| !speech_models::good_in(model).contains(&language))
}

fn falls_short(records: &[Option<Record>], model: &str, language: &str) -> Option<FallsShort> {
    let poor = records.iter().flatten().find_map(|record| {
        weak(speech_models::recommended(&record.language), &record.language)?;
        weak(&record.model, &record.language).map(|wrong| (record.model.as_str(), record.language.as_str(), wrong))
    });
    let short = |model: &str, language: &str, words_wrong, made| FallsShort {
        model: speech_models::name(model).into(),
        better: better(model, language),
        excellent_there: online_speech::excellent(language),
        language: language.into(),
        words_wrong,
        made,
    };
    if let Some((model, language, words_wrong)) = poor {
        return Some(short(model, language, words_wrong, true));
    }
    if !records.is_empty() && records.iter().all(Option::is_some) {
        return None;
    }
    let known = records.iter().flatten().next().map(|record| record.language.as_str());
    let language = if language == "auto" { known.unwrap_or(speech_models::likely(language)) } else { language };
    language_name(language)?;
    weak(speech_models::recommended(language), language)?;
    Some(short(model, language, weak(model, language)?, false))
}

/// The price as the apps write it beside the work it is for, and nothing for work that costs nothing more.
fn priced(cost: Cost) -> String {
    let cents = (cost.price * 100.0 - 1e-6).ceil().max(1.0) as u64;
    match cents {
        _ if cost.duration_us == 0 => String::new(),
        1..100 => format!(", about {cents}¢"),
        _ => format!(", about ${}.{:02}", cents / 100, cents % 100),
    }
}

/// Recognises each file once, storing every transcript as soon as it is there. Every phase names what ElevenLabs charges
/// for these very files, whatever started the work.
pub(crate) fn recognise(
    (store, cache): (&TranscriptStore, &Path),
    assets: &[Asset],
    request: &SpeechRequest,
    cancel: &AtomicBool,
    report: Report,
) -> Result<()> {
    let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
    let price = priced(online_speech::cost(store, assets, &request.language));
    let [preparing, sending, waiting] =
        ["Preparing sound", "Sending sound", "ElevenLabs transcribes"].map(|phase| format!("{phase}{price}"));
    let (mut done, mut recognised) = (0.0, HashSet::new());
    for asset in assets {
        check_cancelled(cancel)?;
        online_speech::check_agreed()?;
        let weight = asset.duration_us.max(1) as f64;
        if recognised.insert(store.fingerprint(asset)?) {
            let mut stage = |stage| {
                let (part, phase) = match stage {
                    Stage::Preparing(part) => (part * 0.4, preparing.as_str()),
                    Stage::Sending(part) => (0.4 + part * 0.6, sending.as_str()),
                    Stage::Waiting => return report(0.0, Some(&waiting)),
                };
                report(((done + weight * f64::from(part)) / total) as f32, Some(phase));
            };
            online_speech::recognise(store, asset, cache, &request.language, cancel, &mut stage)?;
        }
        done += weight;
    }
    Ok(())
}

/// Whether `request` has speech recognised by ElevenLabs.
pub fn asked(request: &SpeechRequest) -> bool {
    request.model == MODEL
}
