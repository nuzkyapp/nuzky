//! The creator's style (`nuzky_mcp::style`): reading and changing it, learning it from recordings with the videos cut
//! from them, and measuring a finished video the user likes as a template for the style or for one project. All of it is
//! the desktop's (`nuzky_core::style`); a video is heard as the phone's settings recognise speech.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Error, Result, ensure};
use nuzky_analysis::style::Template;
use nuzky_core::speech::check_setup;
use nuzky_core::style::StylePair;
use nuzky_core::style_form::{self, End};
use nuzky_engine::edit::new_id;
use nuzky_mcp::style::{Hearing, Store, StyleAction, StyleView, TemplateView, project_template};
use nuzky_mcp::transcript::Timing;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::open::Open;
use crate::{App, emit, jobs};

pub const AREA: Area = Area { free, app, project };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "styleView" => viewing(|store| store.view()),
        "styleAct" => args.read::<StyleAction>("action").and_then(|action| viewing(move |store| store.act(action))),
        "styleVersion" => args.read("index").and_then(|index| {
            jobs::spawn("library", move |_, _| Ok(json!({ "text": Store::default().version_text(index)? })))
        }),
        "rewriteStyle" => args.read::<Option<String>>("model").and_then(|model| {
            jobs::spawn("library", move |_, _| {
                if Store::default().to_rewrite()?.is_none() {
                    return Ok(json!(End::Nothing));
                }
                Ok(json!(style_form::rewrite(model.and_then(crate::ai::asked).as_ref())?))
            })
        }),
        "templatePreview" => measured(args).and_then(|(template, leave_out)| {
            jobs::spawn("library", move |_, _| Ok(json!(Store::default().adding_template(&template, &leave_out)?)))
        }),
        "templateAddToStyle" => measured(args).and_then(|(template, leave_out)| {
            let seen = args.read("seen")?;
            viewing(move |store| store.add_template(&template, &leave_out, "", Some(seen)))
        }),
        "templateForProject" => {
            measured(args).and_then(|(template, leave_out)| Ok(json!(project_template(&template, &leave_out)?)))
        }
        _ => return None,
    })
}

/// Work on the style that ends with it as the app shows it, as a job: learning is worked out anew each time, which takes
/// a second or more once a dozen long videos taught it.
fn viewing(work: impl FnOnce(Store) -> Result<StyleView> + Send + 'static) -> Result<Value> {
    jobs::spawn("library", move |_, _| Ok(json!(work(Store::default())?)))
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "learnStyle" => learn(args, app.cache.clone()),
        "measureTemplate" => measure(args, app.cache.clone()),
        _ => return None,
    })
}

fn project(_: &str, _: &Args, _: &Open, _: &Path) -> Option<Result<Value>> {
    None
}

/// The speech model and the word timing the settings chose. Refused with `NO_SPACE` when the model is still to be
/// downloaded and does not fit.
fn hearing(args: &Args) -> Result<Hearing> {
    let model = args.text("model")?;
    check_setup(&model, "auto").map_err(Error::msg)?;
    Ok(Hearing { model, timing: args.read::<Option<Timing>>("timing")?.unwrap_or_default() })
}

/// Learns from 1 to 3 recordings, each with the video cut from it, one after another. `stylePair` tells how each ended;
/// a pair that does not match is skipped. The style itself changes only when the user accepts what was learned.
fn learn(args: &Args, cache: PathBuf) -> Result<Value> {
    let pairs: Vec<StylePair> = args.read("pairs")?;
    ensure!((1..=3).contains(&pairs.len()), "Choose 1 to 3 recordings, each with the video you cut from it.");
    for path in pairs.iter().flat_map(|pair| [&pair.recording, &pair.cut]) {
        nuzky_session::local_media_path(path)?;
    }
    let hearing = hearing(args)?;
    let id = format!("style:{}", new_id());
    let job = id.clone();
    let work = move |cancel: &_, report: jobs::Report| {
        let report = &mut |part, phase: Option<&str>| report(part, phase.unwrap_or_default());
        // Every pick of a video is a copy of its own, so its decoded sound would never be found again. One a killed app
        // left goes first.
        let scratch = cache.join("learning");
        std::fs::remove_dir_all(&scratch).ok();
        let ended = nuzky_core::style::learn_pairs(&job, &pairs, &hearing, &scratch, cancel, report, &mut |ended| {
            emit("stylePair", &json!(ended), &[])
        });
        std::fs::remove_dir_all(&scratch).ok();
        ended.map(|()| Value::Null)
    };
    jobs::spawn_as(id.clone(), id, "style", work, || {})
}

/// What the last measured video teaches, with the id of the job that measured it.
static TEMPLATE: Mutex<Option<(String, Template)>> = Mutex::new(None);

/// Measures the finished video at `path` as a job that ends with what it teaches. Nothing of the style or a project
/// changes until the user takes it. It recognises speech too, so it holds learning's slot.
fn measure(args: &Args, cache: PathBuf) -> Result<Value> {
    let path = args.text("path")?;
    nuzky_session::local_media_path(&path)?;
    let hearing = hearing(args)?;
    let id = new_id();
    let job = format!("template:{id}");
    let kept = job.clone();
    let work = move |cancel: &_, report: jobs::Report| {
        let mut report = |part: f32, phase: Option<&str>| report(part, phase.unwrap_or_default());
        nuzky_core::style::template_model(&hearing, cancel, &mut report)?;
        let template =
            nuzky_core::style::measure_template(Path::new(&path), None, 0.05, &hearing, &cache, cancel, &mut report)?;
        jobs::check(cancel)?;
        let view = TemplateView::of(&template);
        *TEMPLATE.lock().unwrap() = Some((kept, template));
        Ok(json!(view))
    };
    jobs::spawn_as(format!("style:{id}"), job, "template", work, || {})
}

/// The template the job `jobId` measured, and the titles of its rules the user turned off.
fn measured(args: &Args) -> Result<(Template, Vec<String>)> {
    let job = args.text("jobId")?;
    let kept = TEMPLATE.lock().unwrap().clone().filter(|(id, _)| *id == job);
    let (_, template) = kept.context("NOT_MEASURED: measure the video again")?;
    Ok((template, args.read("leaveOut")?))
}
