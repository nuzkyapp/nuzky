//! The recap of an edit: what it cut, from an agent's run or from the raw import, and the video that shows it with
//! its sounds and end card.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

use anyhow::{Result, ensure};
use nuzky_engine::edit::MAIN_TRACK;
use nuzky_engine::model::{Project, Track};
use nuzky_engine::recap::{Recap, RecapOptions, RecapTotals, SAMPLE_MAX_US};
use nuzky_session::host::Host;
use nuzky_session::summary::RunChange;
use serde::Serialize;

use crate::jobs::Report;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecapInfo {
    pub totals: RecapTotals,
    /// The lengths and what went, written as the run summary writes them.
    pub before: String,
    pub after: String,
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub removed: Option<String>,
    /// Passages cut; a recap has nothing to show without one.
    pub cuts: usize,
    /// How long the recap is with its end card.
    pub duration_us: i64,
    /// Files a cut touches that have no transcript.
    pub untranscribed: Vec<String>,
}

/// The recap of the run `run_id`, or of everything since the raw import, and the files its cuts touch that have no
/// transcript.
pub fn build(host: &Host, run_id: Option<&str>) -> Result<(Recap, Vec<String>)> {
    let (before, after) = match run_id {
        Some(id) => host.session.run_pair(id)?,
        None => {
            let project = host.session.state()?.project;
            let before = nuzky_mcp::recap::raw_import(&project, &host.session.kept_main_assets()?)?;
            (before, project)
        }
    };
    ensure!(after.duration_us() > 0, "Add something to the timeline before exporting a recap.");
    nuzky_mcp::recap::recap(before, after, &host.transcripts)
}

static NEWEST: LazyLock<Mutex<HashMap<String, u64>>> = LazyLock::new(Default::default);

/// One count of what a run changed. A run its agent goes on with or takes back is counted again under the same id, each
/// time beside the others, so on a busy computer an older count can be done last.
pub struct Count {
    run_id: String,
    number: u64,
}

impl Count {
    /// Starts the newest count of the run `run_id`.
    pub fn start(run_id: &str) -> Self {
        let mut newest = NEWEST.lock().unwrap();
        let number = newest.entry(run_id.to_owned()).or_default();
        *number += 1;
        Self { run_id: run_id.to_owned(), number: *number }
    }

    /// Does `tell` unless a newer count of the run has started, which then says what holds.
    pub fn tell(&self, tell: impl FnOnce()) {
        let newest = NEWEST.lock().unwrap();
        if newest.get(&self.run_id) == Some(&self.number) {
            tell();
        }
    }
}

/// The lines `changes` of the run `run_id` with what its cut removed, after the line about the length, and whether it cut
/// something a recap can show. It reads the history and the transcripts, so it may take a moment. Fails when the run
/// changed nothing or is not kept.
pub fn run_changes(host: &Host, run_id: &str, mut changes: Vec<RunChange>) -> Result<(Vec<RunChange>, bool)> {
    let (before, after) = host.session.run_pair(run_id)?;
    // Of several timelines each line starts with its timeline's name.
    let on =
        after.has_timelines().then(|| after.open_timeline()).map(|(id, name)| (id.to_owned(), format!("{name}: ")));
    let (recap, _) = nuzky_mcp::recap::recap(before, after, &host.transcripts)?;
    if let Some(text) = nuzky_mcp::recap::line(&recap.totals()) {
        let named = on.as_ref().map_or("", |(_, name)| name);
        let after = |prefixes: &[&str]| {
            changes.iter().position(|c| {
                c.text.strip_prefix(named).is_some_and(|text| prefixes.iter().any(|prefix| text.starts_with(prefix)))
            })
        };
        let at = after(&["Cut out "])
            .or_else(|| after(&["Shortened the video ", "Lengthened the video "]))
            .map_or(0, |i| i + 1);
        changes.insert(
            at,
            RunChange {
                text: format!("{named}{text}"),
                clip_ids: Vec::new(),
                at_us: None,
                timeline_id: on.map(|(id, _)| id),
            },
        );
    }
    Ok((changes, !recap.cuts.is_empty()))
}

/// What the recap of the run `run_id`, or of everything since the raw import, shows.
pub fn info(host: &Host, run_id: Option<&str>) -> Result<RecapInfo> {
    let (recap, missing) = build(host, run_id)?;
    let untranscribed = missing
        .iter()
        .filter_map(|id| {
            recap.before.asset(id).map(|a| {
                Path::new(&a.path)
                    .file_name()
                    .map_or_else(|| a.name.clone(), |name| name.to_string_lossy().into_owned())
            })
        })
        .collect();
    let totals = recap.totals();
    Ok(RecapInfo {
        totals,
        before: nuzky_engine::recap::duration_text(totals.before_us),
        after: nuzky_engine::recap::duration_text(totals.after_us),
        removed: nuzky_mcp::recap::line(&totals),
        cuts: recap.cuts.len(),
        duration_us: nuzky_engine::recap::duration_us(&recap, true),
        untranscribed,
    })
}

/// Checks that the recap written to `out` replaces none of the files of the projects it is made of nor of the
/// project as it is `now`: a recap of an older run must not replace a file imported since, either. Also that the credits
/// it needs can go beside it, before it is rendered.
pub fn check_sources(recap: &Recap, now: &Project, out: &Path) -> Result<()> {
    for project in [&recap.before, &recap.after, now] {
        nuzky_engine::export::check_source_path(project, out)?;
    }
    if nuzky_engine::credits::credits(&recap.after).is_some() {
        crate::export::takes_files_beside(out).map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

/// Writes the recap to `out` with its three sounds, once the person behind its clip backgrounds is found; `prepared`
/// runs after finding them, also when that stopped partway, so the preview can use what was found. Answers what the
/// recap says it was drawn without.
pub fn render(
    mut recap: Recap,
    cache: &Path,
    out: &Path,
    options: &RecapOptions,
    cancel: &AtomicBool,
    report: Report,
    prepared: &mut dyn FnMut(),
) -> Result<Option<String>> {
    nuzky_session::jobs::check_cancel(cancel)?;
    let sound = |id: &str| nuzky_mcp::sounds::asset(id, cache, || cancel.load(Ordering::Relaxed), |_| {});
    recap.swish = Some(sound("nuzky:swish-tiny")?);
    recap.whoosh = Some(sound("nuzky:swish-short")?);
    recap.land = Some(sound("nuzky:soft-hit")?);
    if !nuzky_engine::matte::prepared(cache, &recap.after) {
        let done = crate::vision::prepare_mattes(&recap.after, cache, cancel, report);
        prepared();
        done?;
    }
    crate::split::split_missing(&recap.after, cache, cancel, report)?;
    let drawn_without = nuzky_engine::hold::again_after_hold(cancel, || {
        nuzky_engine::recap::render(&recap, cache, out, options, cancel, |p| report(p, Some("Rendering recap")))
    })?;
    let both = |after: &[Track], before: &[Track]| Project { tracks: [after, before].concat(), ..recap.after.clone() };
    // The recording shows its main track alone, and the finished cut only its start.
    let mut start = recap.after.tracks.clone();
    start.iter_mut().for_each(|track| track.clips.retain(|clip| clip.start_us < SAMPLE_MAX_US));
    start.retain(|track| !track.hidden);
    let recorded: Vec<Track> = recap.before.tracks.iter().filter(|track| track.id == MAIN_TRACK).cloned().collect();
    Ok(nuzky_engine::plugin_effects::left_out(
        &both(&recap.after.tracks, &recap.before.tracks),
        &both(&start, &recorded),
        &drawn_without,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_count_done_last_says_nothing() {
        let (first, other) = (Count::start("counted-run"), Count::start("another-run"));
        let second = Count::start("counted-run");
        let mut said = Vec::new();
        second.tell(|| said.push("second"));
        first.tell(|| said.push("first"));
        other.tell(|| said.push("other"));
        assert_eq!(said, ["second", "other"]);
    }
}
