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
    /// This device gets many words of the language wrong; None where it does well or nobody measured.
    pub short: Option<FallsShort>,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FallsShort {
    /// The code of the language.
    pub language: String,
    /// Words out of 100 that the model used here gets wrong in it.
    pub words_wrong: f64,
    /// ElevenLabs says that it gets at most 5 of 100 wrong in it.
    pub excellent_there: bool,
    /// A transcript of this project was already made so.
    pub made: bool,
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
        short: falls_short(&records, model, language),
    })
}

fn weak(model: &str, language: &str) -> Option<f64> {
    speech_models::words_wrong(model, language).filter(|_| !speech_models::good_in(model).contains(&language))
}

fn falls_short(records: &[Option<Record>], model: &str, language: &str) -> Option<FallsShort> {
    let poor = records.iter().flatten().find_map(|record| {
        weak(speech_models::recommended(&record.language), &record.language)?;
        Some((record.language.clone(), weak(&record.model, &record.language)?))
    });
    let short = |language: String, words_wrong, made| FallsShort {
        excellent_there: online_speech::excellent(&language),
        language,
        words_wrong,
        made,
    };
    if let Some((language, words_wrong)) = poor {
        return Some(short(language, words_wrong, true));
    }
    if !records.is_empty() && records.iter().all(Option::is_some) {
        return None;
    }
    let known = records.iter().flatten().next().map(|record| record.language.as_str());
    let language = if language == "auto" { known.unwrap_or(speech_models::likely(language)) } else { language };
    language_name(language)?;
    weak(speech_models::recommended(language), language)?;
    Some(short(language.to_owned(), weak(model, language)?, false))
}

/// What the job says it costs, such as ", about 3 cents on ElevenLabs".
pub(crate) fn price_note(cost: Cost) -> String {
    if cost.duration_us == 0 { String::new() } else { format!(", {}", online_speech::about(cost.price)) }
}

/// Recognises each file once, storing every transcript as soon as it is there.
pub(crate) fn recognise(
    (store, cache): (&TranscriptStore, &Path),
    assets: &[Asset],
    request: &SpeechRequest,
    cancel: &AtomicBool,
    report: Report,
) -> Result<()> {
    online_speech::check_agreed()?;
    let total = assets.iter().map(|asset| asset.duration_us.max(1) as f64).sum::<f64>();
    let waiting =
        format!("ElevenLabs is transcribing{}", price_note(online_speech::cost(store, assets, &request.language)));
    let (mut done, mut recognised) = (0.0, HashSet::new());
    for asset in assets {
        check_cancelled(cancel)?;
        let weight = asset.duration_us.max(1) as f64;
        if recognised.insert(store.fingerprint(asset)?) {
            let mut stage = |stage| {
                let (part, phase) = match stage {
                    Stage::Preparing(part) => (part * 0.4, "Preparing the sound for ElevenLabs"),
                    Stage::Sending(part) => (0.4 + part * 0.6, "Sending the sound to ElevenLabs"),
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
