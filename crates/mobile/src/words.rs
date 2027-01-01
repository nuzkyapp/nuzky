//! Speech on the phone: its models, recognising it, the transcript and the cuts made from it, saved names, chapters
//! and suggested B-roll. All of it is the desktop's (`nuzky_core::speech`, `transcript` and `broll`).

use std::path::Path;

use anyhow::{Error, Result, bail};
use nuzky_analysis::{ALIGN_MODELS, VAD_MODEL, align_model, models_dir};
use nuzky_core::broll;
use nuzky_core::online_speech as online;
use nuzky_core::speech::{self, CaptionRequest, PHRASE_MAX_WORDS, SpeechRequest};
use nuzky_core::transcript::{self, PauseSpeed, Target};
use nuzky_engine::edit::{CaptionPreset, caption_preset};
use nuzky_mcp::glossary;
use nuzky_mcp::online_speech;
use nuzky_mcp::speech_models;
use nuzky_mcp::transcript::{
    Tightness, Timing, VAD_INTEGRITY, cut_level, heard_assets, missing_model_bytes, model_path,
};
use nuzky_session::host::Host;
use nuzky_session::transcripts::TranscriptStore;
use serde::Serialize;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::Open;
use crate::vision::Opened;
use crate::{App, jobs, platform, said};

pub const AREA: Area = Area { free, app, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "speechModels" => Ok(models(language(args))),
        "names" => names(glossary::list()),
        "saveName" => args.text("name").and_then(|name| names(glossary::add(&name))),
        "renameName" => {
            args.text("from").and_then(|from| args.text("to").and_then(|to| names(glossary::rename(&from, &to))))
        }
        "setOnlineSpeech" => {
            let keep = if args.flag("on") { online_speech::agree() } else { online_speech::turn_off() };
            keep.map(|()| Value::Null)
        }
        "deleteName" => args.text("name").and_then(|name| names(glossary::remove(&name))),
        _ => return None,
    })
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "downloadModels" => download(args),
        "removeSpeechModel" => remove(args, app),
        "onlineSpeech" => look_online(args, app),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "transcribe" => recognise(args, open, cache, None),
        "captions" => caption_request(args, open).and_then(|captions| recognise(args, open, cache, Some(captions))),
        "recognised" => recognised(open),
        "transcript" => view(args, open),
        "transcriptText" => text(args, open),
        "chapters" => reading(open, transcript::explain, transcript::chapters),
        "suggestBroll" => reading(open, broll::explain, broll::suggest),
        "cutWords" => cut(args, open, |args| {
            Ok(Target::Words { delete: args.read("delete")?, hesitations: indexes(args, "hesitations")? })
        }),
        "removePauses" => cut(args, open, |args| {
            Ok(Target::Pauses {
                only: args.read("only")?,
                hesitations: indexes(args, "hesitations")?,
                sped: indexes(args, "sped")?,
            })
        }),
        "removeRetakes" => cut(args, open, |_| Ok(Target::Retakes)),
        "chooseTake" => choose_take(args, open),
        "correctWords" => correct(args, open),
        "addBroll" => add_broll(args, open),
        _ => return None,
    })
}

fn names(list: Result<Vec<String>>) -> Result<Value> {
    Ok(json!(list?))
}

/// The language spoken in the videos as Whisper names it, or `auto`.
fn language<'a>(args: &Args<'a>) -> &'a str {
    args.0["language"].as_str().unwrap_or("auto")
}

/// The speech models, the voice detector and the word timing model of `language`, null for a language without one, each
/// with its size and whether it is on the phone, and whether every word timing model is; `kept` is how much of a model
/// is, also of one only partly downloaded, and `needsGb` the memory it needs when this phone has less. `language` in the
/// answer is the one all of it is for, with `auto` the phone's. `recommended` is null when no model the phone holds writes
/// sense in it, `noMemory` says the same of a language chosen, never of `auto`, whose videos may be in another one, and
/// `retired` is how much of the phone the files of models no longer offered take.
fn models(language: &str) -> Value {
    let no_memory = speech_models::check_memory(language).is_err();
    let language = speech_models::likely(language);
    let dir = models_dir();
    let kept = |file: &Path, size: u64| size - missing_model_bytes(file, size);
    let sizes = |file: &str, size: u64| json!({ "bytes": size, "installed": kept(&dir.join(file), size) == size });
    json!({
        "language": language,
        "models": speech_models::offered().iter().map(|(id, label, integrity)| {
            let kept = kept(&model_path(id), integrity.size);
            json!({
                "id": id, "label": label, "bytes": integrity.size, "kept": kept, "installed": kept == integrity.size,
                "needsGb": platform::lacks_memory(integrity.size),
                "wordsWrong": speech_models::words_wrong(id, language),
            })
        }).collect::<Vec<_>>(),
        "recommended": Some(speech_models::recommended(language)).filter(|model| !speech_models::poor(model, language)),
        "noMemory": no_memory,
        "retired": speech_models::retired_bytes(),
        "fastHere": speech_models::fast_here(),
        "automatic": automatic(language),
        "voiceDetector": sizes(VAD_MODEL, VAD_INTEGRITY.size),
        "wordTiming": align_model(language).map(|model| sizes(model.file, model.size)),
        "timingInstalled": ALIGN_MODELS.iter().all(|model| kept(&dir.join(model.file), model.size) == model.size),
    })
}

/// The model captions use until the user picks one: the recommended one, or a more accurate one already on the phone that fits its memory.
fn automatic(language: &str) -> &'static str {
    let recommended = speech_models::recommended(language);
    let fitting =
        speech_models::offered().iter().rev().filter(|(.., file)| platform::lacks_memory(file.size).is_none());
    let mut ids = fitting.map(|(id, ..)| *id);
    ids.find(|id| *id == recommended || speech_models::missing(id) == 0 && !speech_models::poor(id, language))
        .unwrap_or(recommended)
}

/// Downloads speech model `model` and what recognising `language` needs beside it, the word timing model only with
/// `wordTiming`, continuing a download that stopped. Refused with `NO_SPACE` when it does not fit.
fn download(args: &Args) -> Result<Value> {
    let model = args.text("model")?;
    let language = language(args).to_owned();
    let needed = if args.flag("wordTiming") { speech_models::likely(&language).to_owned() } else { "auto".into() };
    let size = speech::check_setup(&model, &needed).map_err(Error::msg)?;
    jobs::spawn("models", move |cancel, report| {
        speech::download_setup(&model, size, &needed, cancel, &mut |p, phase| report(p, phase.unwrap_or_default()))?;
        Ok(models(&language))
    })
}

fn remove(args: &Args, app: &App) -> Result<Value> {
    let others = app.open.as_ref().map(|open| open.host.jobs.running()).unwrap_or_default();
    speech::remove_speech_model(&jobs::JOBS, others, &args.text("id")?).map_err(Error::msg)?;
    Ok(models(language(args)))
}

/// Whether ElevenLabs recognises speech, what it would charge for the speech of the open project or of `clipIds` in it,
/// and whether this phone falls short in the language with `model`.
fn look_online(args: &Args, app: &App) -> Result<Value> {
    let (model, clip_ids) = (args.text("model")?, args.read::<Option<Vec<String>>>("clipIds")?);
    let (language, host) = (language(args).to_owned(), app.open.as_ref().map(|open| open.host.clone()));
    jobs::spawn("reading", move |_, _| {
        let asked = (model.as_str(), language.as_str());
        let look = match &host {
            Some(host) => {
                let project = host.session.state()?.project;
                online::look(Some(&project), &host.transcripts, asked, clip_ids.as_deref())
            }
            None => online::look(None, &TranscriptStore::open()?, asked, None),
        };
        Ok(json!(look?))
    })
}

/// Captions in `look`, whose sizes are the canvas's, or else in the built-in style `preset`: up to `maxWords` words
/// each like the computer's Generate, whole phrases with 0, what suits the video without it; over the clips `clipIds` alone when given.
fn caption_request(args: &Args, open: &Open) -> Result<CaptionRequest> {
    let look = match args.read::<Option<CaptionPreset>>("look")? {
        Some(look) => look,
        None => {
            let preset = caption_preset(&args.text("preset")?).ok_or_else(|| Error::msg("Unknown caption style"))?;
            let mut look = preset.clone();
            look.style.scale_pixels(open.project()?.canvas.unit());
            look
        }
    };
    let max_words = args.0["maxWords"].as_u64().map(|words| if words == 0 { PHRASE_MAX_WORDS } else { words as u8 });
    Ok(CaptionRequest {
        model: args.text("model")?,
        language: language(args).to_owned(),
        style: look.style,
        anim_in: look.anim_in,
        anim_out: look.anim_out,
        max_words,
        clip_ids: args.read("clipIds")?,
    })
}

/// Recognises the speech of every clip with sound that has no words yet, or with `refresh` of every one, and then makes
/// `captions` from it. Fails at once with `MODEL_MISSING` when that needs a model the phone does not have. The job ends
/// with a `note`: how many words or captions, and what did not go as asked.
fn recognise(args: &Args, open: &Open, cache: &Path, captions: Option<CaptionRequest>) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let kind = if captions.is_some() { "captions" } else { "transcribe" };
    let request = SpeechRequest {
        model: args.text("model")?,
        language: language(args).to_owned(),
        refresh: args.flag("refresh"),
        any_model: args.flag("anyModel"),
        timing: args.read::<Option<Timing>>("timing")?.unwrap_or_default(),
        captions,
    };
    speech::check_request(&request).map_err(Error::msg)?;
    if speech_models::poor(&request.model, &request.language) {
        speech_models::check_memory(&request.language)?;
    }
    let store = open.host.transcripts.clone();
    let assets = request.assets(open.project()?).map_err(Error::msg)?;
    let ready =
        online::asked(&request) || (model_path(&request.model).is_file() && models_dir().join(VAD_MODEL).is_file());
    if !ready && !request.unheard(&store, assets.clone()).is_empty() {
        bail!("MODEL_MISSING: Download the captions model first.");
    }
    let (host, cache) = (Opened::of(open.host.clone()), cache.to_path_buf());
    jobs::spawn(kind, move |cancel, report| {
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let note = speech::run_speech(&host, (&store, &cache), assets, &request, cancel, report, &mut |_| {})
            .map_err(said(explain_recognition))?;
        Ok(json!({ "note": note }))
    })
}

fn explain_recognition(error: Error) -> String {
    let text = format!("{error:#}");
    if text.contains("SPEECH_CHANGED") {
        return "The video changed while its captions were being made. Make them again.".into();
    }
    text
}

/// The model and the language the timeline's speech was recognised with, null before it was.
fn recognised(open: &Open) -> Result<Value> {
    reading(open, transcript::explain, |host| {
        let project = host.session.state()?.project;
        let heard = heard_assets(&project);
        let mut records = project.assets.iter().filter(|a| heard.contains(&a.id));
        let record = records.find_map(|asset| host.transcripts.get(asset).ok().flatten());
        Ok(record.map(|record| json!({ "model": record.model, "language": record.language })))
    })
}

/// Answers a question about the open project's speech as a job: an hour of speech takes a phone a second or more, and
/// the shell's calls wait for each other.
pub fn reading<T: Serialize>(
    open: &Open,
    explain: fn(Error) -> String,
    read: impl FnOnce(&Host) -> Result<T> + Send + 'static,
) -> Result<Value> {
    let host = open.host.clone();
    jobs::spawn("reading", move |_, _| Ok(serde_json::to_value(read(&host).map_err(said(explain))?)?))
}

/// The timeline's speech at step `level` of the slider, 1 (Natural) to 5 (Aggressive), and with `speed`, for pauses
/// that get that many times faster instead of being cut.
fn view(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let (level, speed) = (level(args)?, speed(args)?);
    reading(open, transcript::explain, move |host| transcript::view(host, level, speed))
}

/// The transcript as text, each paragraph led by its time with `timed`.
fn text(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let timed = args.flag("timed");
    reading(open, transcript::explain, move |host| {
        transcript::text(&host.session.state()?.project, &host.transcripts, timed)
    })
}

fn level(args: &Args) -> Result<u8> {
    Ok(u8::try_from(args.int("level")?)?)
}

fn tightness(args: &Args) -> Result<Tightness> {
    cut_level(level(args)?)
}

fn speed(args: &Args) -> Result<PauseSpeed> {
    args.read("speed")
}

/// The numbers `name` lists, none when it is left out.
fn indexes(args: &Args, name: &str) -> Result<Vec<usize>> {
    Ok(args.read::<Option<_>>(name)?.unwrap_or_default())
}

/// An edit made from the transcript as one undo step, answered with what `edit` says and the project after it.
fn edited(
    args: &Args,
    open: &Open,
    explain: fn(Error) -> String,
    edit: impl FnOnce(&Host, &str) -> Result<Value>,
) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let mut done = edit(&open.host, &args.text("key")?).map_err(said(explain))?;
    done["snapshot"] = open.snapshot()?;
    Ok(done)
}

/// Cuts `target` at step `level`, or with `speed` plays its pauses that many times faster. Answers where the cut starts
/// and how much time it took out.
fn cut(args: &Args, open: &Open, target: fn(&Args) -> Result<Target>) -> Result<Value> {
    let (target, tightness, speed) = (target(args)?, tightness(args)?, speed(args)?);
    edited(args, open, transcript::explain, |host, key| {
        let (_, start_us, removed_us) = transcript::cut(host, key, target, tightness, speed)?;
        Ok(json!({ "startUs": start_us, "removedUs": removed_us }))
    })
}

/// Keeps take `take` of group `group` and cuts the others; `key` is the view's `takesKey`. Answers where the take starts
/// and how much time came back and went.
fn choose_take(args: &Args, open: &Open) -> Result<Value> {
    let (group, take) = (args.read("group")?, args.read("take")?);
    let (tightness, speed) = (tightness(args)?, speed(args)?);
    edited(args, open, transcript::explain, |host, key| {
        let (_, start_us, restored_us, removed_us) = transcript::choose(host, key, group, take, tightness, speed)?;
        Ok(json!({ "startUs": start_us, "restoredUs": restored_us, "removedUs": removed_us }))
    })
}

/// Corrects how word `i` reads, in the transcript and in the captions that show it; `expected` is the word as the panel
/// showed it. Answers how many caption clips changed.
fn correct(args: &Args, open: &Open) -> Result<Value> {
    let fix = (args.read("i")?, args.text("text")?, Some(args.text("expected")?));
    edited(args, open, transcript::explain, |host, key| {
        Ok(json!({ "captions": transcript::correct(host, key, &[fix])? }))
    })
}

/// Shows each chosen recording over the sentence that names it.
fn add_broll(args: &Args, open: &Open) -> Result<Value> {
    let choices = args.read::<Vec<broll::BrollChoice>>("choices")?;
    edited(args, open, broll::explain, |host, key| Ok(json!({ "added": broll::add(host, key, &choices)?.len() })))
}
