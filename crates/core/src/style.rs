//! Learning the creator's style as jobs do it: from recordings and the videos cut from them, from timelines cut in
//! another editor, and measuring a finished video as a template. Each learns the way the CLI's `nuzky style` does, so
//! the same files teach the same. And hearing of the style's changes, whoever makes them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use nuzky_mcp::style::{self, Evidence, Hearing};
use nuzky_mcp::transcript::{self, download_speech};
use nuzky_session::transcripts::TranscriptStore;
use serde::{Deserialize, Serialize};

use crate::jobs::{Report, check_cancelled};
use crate::telemetry;

/// A raw recording and the finished video the creator cut from it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Deserialize, Clone)]
pub struct StylePair {
    pub recording: String,
    pub cut: String,
}

/// How one pair of a style learning job ended, sent as `style-pair`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StylePairResult {
    pub job_id: String,
    pub index: usize,
    /// The share of the finished video's speech found in the recording.
    pub matched: Option<f32>,
    /// Why nothing was learned from the pair.
    pub error: Option<String>,
}

/// How one timeline of a style learning job ended, sent as `style-timeline`.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StyleTimelineResult {
    pub job_id: String,
    pub index: usize,
    /// The recordings learned from.
    pub learned: Vec<String>,
    /// Recordings not learned from, each with why.
    pub skipped: Vec<(String, String)>,
    /// Why nothing was read from the file.
    pub error: Option<String>,
}

/// What learning from timelines found, kept until the creator uses it.
pub struct TimelineLessons {
    /// EDIT.md as what was learned would make it.
    pub preview: String,
    pub kept: Vec<Evidence>,
    /// The version of the style the preview was made from.
    pub version: u64,
}

/// Learns from 1 to 3 pairs of job `job_id`, heard as `hearing` says, keeping what each teaches; a pair that does not
/// match is skipped and `pair` hears why.
pub fn learn_pairs(
    job_id: &str,
    pairs: &[StylePair],
    hearing: &Hearing,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
    pair_ended: &mut dyn FnMut(&StylePairResult),
) -> anyhow::Result<()> {
    download_speech(&hearing.model, cancel, |value, phase| report(value, Some(phase)))?;
    let transcripts = TranscriptStore::open()?;
    let store = style::Store::default();
    pairs.iter().flat_map(|pair| [&pair.recording, &pair.cut]).for_each(|path| telemetry::forget_file(Path::new(path)));
    let mut learned = 0;
    for (index, pair) in pairs.iter().enumerate() {
        check_cancelled(cancel)?;
        let at = |part: f32| (index as f32 + part) / pairs.len() as f32;
        let result = (|| {
            let mut video = |path: &str, from: f32, to: f32| {
                let half = (to - from) / 2.0;
                report(at(from), Some("Recognising speech"));
                style::video(Path::new(path), "auto", hearing, &transcripts, cache, cancel, |stage| match stage {
                    transcript::Stage::Waiting => report(at(from), Some("Waiting for another transcription")),
                    transcript::Stage::Recognising(part) => report(at(from + part * half), Some("Recognising speech")),
                    transcript::Stage::Heard(_) => {}
                    transcript::Stage::DownloadingAligner(_) => {
                        report(at(from + half), Some("Downloading word timing model"))
                    }
                    transcript::Stage::Aligning(part) => {
                        report(at(from + (1.0 + part) * half), Some("Recognising speech"))
                    }
                })
            };
            let recording = video(&pair.recording, 0.0, 0.4)?;
            let cut = video(&pair.cut, 0.4, 0.7)?;
            report(at(0.7), Some("Comparing sound and picture"));
            style::compare(&recording, &cut, &transcripts, cache, &|| cancel.load(Ordering::Relaxed))
        })();
        let mut event = StylePairResult { job_id: job_id.into(), index, matched: None, error: None };
        match result {
            Ok(evidence) => {
                event.matched = evidence.matched;
                store.keep_evidence(evidence)?;
                learned += 1;
            }
            Err(_) if cancel.load(Ordering::Relaxed) => anyhow::bail!("CANCELLED: job cancelled"),
            Err(error) => event.error = Some(format!("{error:#}")),
        }
        pair_ended(&event);
    }
    anyhow::ensure!(learned > 0, "None of the finished videos was cut from its recording, so nothing was learned.");
    Ok(())
}

/// Learns from the timelines at `paths` of job `job_id` and answers EDIT.md as what was learned would make it,
/// without changing the style; `timeline_ended` hears how each timeline went.
pub fn learn_timelines(
    job_id: &str,
    paths: &[String],
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
    timeline_ended: &mut dyn FnMut(&StyleTimelineResult),
) -> anyhow::Result<TimelineLessons> {
    let hearing = Hearing::default();
    download_speech(&hearing.model, cancel, |value, phase| report(value, Some(phase)))?;
    let transcripts = TranscriptStore::open()?;
    let store = style::Store::default();
    let mut kept = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        check_cancelled(cancel)?;
        let plan = style::plan(Path::new(path));
        let mut event = StyleTimelineResult {
            job_id: job_id.into(),
            index,
            learned: Vec::new(),
            skipped: Vec::new(),
            error: plan.error,
        };
        if event.error.is_none() {
            let count = plan.recordings.len().max(1) as f32;
            let mut read = 0;
            let taught =
                style::timeline_lessons(Path::new(path), &transcripts, &|| cancel.load(Ordering::Relaxed), |media| {
                    let at = (index as f32 + read as f32 / count) / paths.len() as f32;
                    let half = 0.5 / count / paths.len() as f32;
                    read += 1;
                    report(at, Some("Recognising speech"));
                    style::video(media, "auto", &hearing, &transcripts, cache, cancel, |stage| match stage {
                        transcript::Stage::Waiting => report(at, Some("Waiting for another transcription")),
                        transcript::Stage::Recognising(part) => report(at + part * half, Some("Recognising speech")),
                        transcript::Stage::Heard(_) => {}
                        transcript::Stage::DownloadingAligner(_) => {
                            report(at + half, Some("Downloading word timing model"))
                        }
                        transcript::Stage::Aligning(part) => {
                            report(at + (1.0 + part) * half, Some("Recognising speech"))
                        }
                    })
                });
            match taught {
                Ok(taught) => {
                    for (recording, evidence) in taught {
                        match evidence {
                            Ok(evidence) => {
                                kept.push(evidence);
                                event.learned.push(recording);
                            }
                            Err(why) => event.skipped.push((recording, why)),
                        }
                    }
                }
                Err(_) if cancel.load(Ordering::Relaxed) => anyhow::bail!("CANCELLED: job cancelled"),
                Err(error) => event.error = Some(format!("{error:#}")),
            }
        }
        timeline_ended(&event);
    }
    anyhow::ensure!(!kept.is_empty(), "No recording with speech is cut in these projects, so nothing was learned.");
    let sources: Vec<_> = kept.iter().map(Evidence::source).collect();
    let (preview, version) = store.replacing(&nuzky_analysis::style::learned(&sources))?;
    Ok(TimelineLessons { preview, kept, version })
}

/// Gets the speech model measuring a template reads, as the first 5% of its job.
pub fn template_model(hearing: &Hearing, cancel: &AtomicBool, report: Report) -> anyhow::Result<()> {
    download_speech(&hearing.model, cancel, |value, phase| report(value * 0.05, Some(phase)))?;
    Ok(())
}

/// Measures the finished video at `path` as a template, called `name` when it came from a link and heard as `hearing`
/// says, reporting from `start` of the job on.
pub fn measure_template(
    path: &Path,
    name: Option<&str>,
    start: f32,
    hearing: &Hearing,
    cache: &Path,
    cancel: &AtomicBool,
    report: Report,
) -> anyhow::Result<nuzky_analysis::style::Template> {
    let report = std::cell::RefCell::new(report);
    let half = (0.4 - start) / 2.0;
    telemetry::forget_file(path);
    style::measure(
        path,
        name,
        hearing,
        cache,
        cancel,
        |stage| {
            let mut report = report.borrow_mut();
            match stage {
                transcript::Stage::Waiting => report(start, Some("Waiting for another transcription")),
                transcript::Stage::Recognising(part) => report(start + part * half, Some("Recognising speech")),
                transcript::Stage::Heard(_) => {}
                transcript::Stage::DownloadingAligner(_) => report(start + half, Some("Downloading word timing model")),
                transcript::Stage::Aligning(part) => report(start + (1.0 + part) * half, Some("Recognising speech")),
            }
        },
        &mut |part| report.borrow_mut()(0.4 + part * 0.55, Some("Reading the picture")),
    )
}

/// After the user's last edit of an AI's cut, learning waits this long for the next one.
pub const LEARN_AFTER: std::time::Duration = std::time::Duration::from_secs(10);

/// Learns from the project as it is now, after the user edited an AI's cut: what it needs is taken at once, and the
/// rest runs on its own thread, so closing or switching the project never waits.
pub fn learn_edits(host: &nuzky_session::host::Host) {
    let taken = host.session.state().and_then(|s| style::moment(&host.session, s.project, s.open_run.is_some(), true));
    crate::export::learn(taken, host.transcripts.clone());
}

/// Makes what timeline learning learned from `evidence` the style: EDIT.md as the job showed it, so only over the
/// version `seen` it was shown over; a style changed since is never replaced unseen. What it learned is kept from
/// then on, as learning from videos keeps it.
pub fn use_learned(evidence: &[Evidence], seen: u64) -> anyhow::Result<style::StyleView> {
    let sources: Vec<nuzky_analysis::style::Source> = evidence.iter().map(Evidence::source).collect();
    // One key per recording of a timeline file: "timeline:<file>:<recording>".
    let projects: std::collections::BTreeSet<&str> =
        evidence.iter().map(|e| e.key.rsplit_once(':').map_or(e.key.as_str(), |(file, _)| file)).collect();
    let label = match projects.len() {
        1 => "Learned from 1 project".to_owned(),
        n => format!("Learned from {n} projects"),
    };
    let store = style::Store::default();
    store.replace(&nuzky_analysis::style::learned(&sources), &label, Some(seen))?;
    for evidence in evidence {
        store.keep_evidence(evidence.clone())?;
    }
    store.view()
}

/// What `watch` saw change.
pub enum Changed {
    Style,
    /// The Transcript slider's step.
    CutLevel,
}

/// Tells `heard` whenever the style changes, whoever changes it: the AI panel's agent and other
/// agents (their own processes), learning, `nuzky style learn`, another window or a text editor.
/// A change of the style or of My caption styles, whoever made it, also syncs them with the
/// Nuzky account. A change of the style or of the Transcript slider's step, which an agent can set
/// and the style can suggest, moves the slider. It looks at their files twice a second, a few
/// `stat`s each time.
pub fn watch(heard: impl Fn(Changed) + Send + 'static) {
    fn stamp(paths: &[PathBuf]) -> Vec<Option<(SystemTime, u64)>> {
        paths.iter().map(|p| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())))).collect()
    }
    let style = || stamp(&style::Store::default().files());
    let synced = || {
        let [edit_md, versions, _] = style::Store::default().files();
        stamp(&[edit_md, versions, nuzky_mcp::caption_styles::path().unwrap_or_default()])
    };
    let cut_level = || {
        let [edit_md, ..] = style::Store::default().files();
        stamp(&[edit_md, nuzky_mcp::cut_level::path().unwrap_or_default()])
    };
    let spawned = std::thread::Builder::new().name("style-watch".into()).spawn(move || {
        let (mut last, mut last_synced, mut last_level) = (style(), synced(), cut_level());
        loop {
            std::thread::sleep(Duration::from_millis(500));
            crate::rest::wait();
            let now = style();
            if now != last {
                last = now;
                heard(Changed::Style);
            }
            let now = cut_level();
            if now != last_level {
                last_level = now;
                heard(Changed::CutLevel);
            }
            let now = synced();
            if now != last_synced {
                last_synced = now;
                crate::sync::nudge();
            }
        }
    });
    if let Err(error) = spawned {
        log::error!("Changes of the style made elsewhere will show only when the page opens again: {error}");
    }
}
