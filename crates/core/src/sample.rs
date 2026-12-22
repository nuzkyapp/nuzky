//! The sample video of the tour for new users: its file with its transcript, and the tour's AI edit of it. That edit
//! is Nuzky's own, with no agent, network or model: a real run of the project's session, live on the timeline, that
//! the user can stop and undo in one step like any agent's.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{Asset, ClipContent};
use nuzky_mcp::{sample, transcript};
use nuzky_session::{EndAction, Expect, host::Host, store, transcripts::TranscriptStore};
use serde::Serialize;

const VIDEO: &[u8] = include_bytes!("../../../assets/sample/spotlight-effect.mp4");
/// In a numbered folder of Nuzky's data folder, the first one free or holding this video, so a file that
/// changed there, and projects using it, are left as they are.
const FILE: &str = "The spotlight effect.mp4";
/// What a project of the sample is called.
pub const PROJECT: &str = "Sample video";
/// She speaks without retakes, so the cut finds none and only shortens pauses.
const LABEL: &str = "Cut long pauses";
/// An agent's pause length (edit_transcript's `shorten_pauses_us`); the Transcript tab's 0.5 s would cut 1.3 s
/// of this minute, too little to see.
const PAUSE_US: i64 = 300_000;
/// Between the cut and the captions, so the timeline is seen changing twice.
pub const BREATH: Duration = Duration::from_millis(800);

/// Whether `path` is a tour's own project, `<id>.nuzky` in the tour folder; reels made of it sit beside it as
/// `<id>-reel-<n>.nuzky` and are the person's.
pub fn is_tour_project(path: &Path) -> bool {
    let parent = path.parent().and_then(Path::file_name).is_some_and(|name| name == "tour");
    let id = path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.chars().all(|c| c.is_ascii_hexdigit()));
    parent && id && path.extension().is_some_and(|x| x == nuzky_session::store::EXTENSION)
}

/// A new project file in `dir`, after removing the earlier tours' projects there that nothing has open.
pub fn tour_project(dir: &Path) -> PathBuf {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !is_tour_project(&path) {
            continue;
        }
        let Ok(lock) = nuzky_session::lock_project(&path, true) else { continue };
        let _ = std::fs::remove_dir_all(crate::agent_panel::chats_dir(&path));
        for suffix in [nuzky_session::HISTORY_SUFFIX, ".checkpoint.json"] {
            let _ = std::fs::remove_file(store::sidecar(&path, suffix));
        }
        let _ = std::fs::remove_file(&path);
        drop(lock);
        let _ = std::fs::remove_file(store::sidecar(&path, ".lock"));
    }
    dir.join(format!("{}.{}", new_id(), store::EXTENSION))
}

/// What the tour's edit did, counted as the run's card counts it.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SampleRun {
    pub before_us: i64,
    pub after_us: i64,
    /// Words cut out, those of retakes included.
    pub words: usize,
    /// Earlier attempts at a sentence that were cut out.
    pub retakes: usize,
    /// Cuts without a word: pauses shortened or removed.
    pub pauses: usize,
    /// Captions on the timeline once it is done.
    pub captions: usize,
}

/// The sample's file in `data`, written when it is not there yet, with its transcript stored unless the file
/// has one, which the user may have made again.
pub fn install(data: &Path, transcripts: &TranscriptStore) -> Result<Asset> {
    let path = (1..)
        .map(|n| data.join(format!("samples/{n}/{FILE}")))
        .find(|path| std::fs::read(path).map_or(true, |bytes| bytes == VIDEO))
        .context("no folder for the sample")?;
    if !path.exists() {
        nuzky_mcp::sounds::publish(&path, |file| Ok(std::io::Write::write_all(file, VIDEO)?))?;
    }
    let mut asset = nuzky_engine::media::probe(&path, new_id())?;
    asset.credit = Some(sample::manifest().credit.clone());
    if transcripts.get(&asset)?.is_none() {
        transcripts.put(&asset, &sample::transcript())?;
    }
    Ok(asset)
}

/// Opens the tour's run on the sample project of `host`, with the transcript of each of its files stored; the shell
/// calls it while the project is still the one the caller saw, so opening another project ends the run and with it
/// the edit. Answers the run and the sample's files.
pub fn begin(host: &Host) -> Result<(String, Vec<Asset>)> {
    let state = host.session.state()?;
    ensure!(state.open_run.is_none(), "RUN_ACTIVE: stop the open run before editing");
    let samples = main_samples(&state.project)?;
    for asset in &samples {
        if host.transcripts.get(asset)?.is_none() {
            host.transcripts.put(asset, &sample::transcript())?;
        }
    }
    let run_id = host.session.begin_run(LABEL.into())?.run_id;
    Ok((run_id, samples))
}

/// What "Remove retakes and pauses" in the Transcript tab cuts with pauses of `PAUSE_US`, then after `breath`
/// captions of what is left, in the run `begin` opened. The session lock is held only while each edit is
/// applied, so the timeline shows both.
pub fn run(host: &Host, run_id: &str, samples: &[Asset], breath: Duration) -> Result<SampleRun> {
    let before = host.session.state()?.project;
    let done = edit(host, run_id, samples, breath).and_then(|()| host.session.end_run(run_id, EndAction::Keep));
    if let Err(error) = done {
        // Stop, or another project opening, ended the run, keeping what it had done.
        if host.session.check_run(run_id).is_err() {
            bail!("CANCELLED: the edit was stopped");
        }
        host.session.end_run(run_id, EndAction::Discard)?;
        return Err(error);
    }
    let after = host.session.state()?.project;
    let captions = after.tracks.iter().filter(|t| t.is_captions()).map(|t| t.clips.len()).sum();
    let (recap, _) = nuzky_mcp::recap::recap(before, after, &host.transcripts)?;
    let totals = recap.totals();
    Ok(SampleRun {
        before_us: totals.before_us,
        after_us: totals.after_us,
        words: totals.words.unwrap_or(0),
        retakes: totals.retakes.unwrap_or(0),
        pauses: totals.pauses.unwrap_or(0),
        captions,
    })
}

/// The assets of the main track's clips, when every one of them is the sample.
fn main_samples(project: &nuzky_engine::Project) -> Result<Vec<Asset>> {
    let mut assets: Vec<Asset> = Vec::new();
    for clip in project.tracks.iter().filter(|t| t.id == nuzky_engine::edit::MAIN_TRACK).flat_map(|t| &t.clips) {
        if let ClipContent::Media { asset_id, .. } = &clip.content
            && !assets.iter().any(|a| a.id == *asset_id)
        {
            assets.extend(project.asset(asset_id).cloned());
        }
    }
    ensure!(
        !assets.is_empty() && assets.iter().all(sample::is_sample),
        "NOT_SAMPLE: this edit is only for the sample video. Open it again from the tour."
    );
    Ok(assets)
}

fn edit(host: &Host, run_id: &str, samples: &[Asset], breath: Duration) -> Result<()> {
    let going = || host.session.check_run(run_id);
    // Hesitations and key words are heard in the sound, so the edit is the same however soon it starts.
    for asset in samples {
        nuzky_engine::audio::ensure_pcm(&host.cache_dir, asset, |_| going())?;
    }
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    let hesitations = transcript::hesitations(&state.project, &derived, &host.cache_dir);
    let ranges = crate::transcript::retake_ranges(
        &state.project,
        &derived,
        transcript::Tightness::pauses(PAUSE_US),
        &hesitations,
    )?;
    if !ranges.is_empty() {
        let cut = transcript::plan_cut(&state.project, &derived, ranges)?;
        let expect = Expect { revision: Some(state.stamp.revision), speech_layout_key: Some(state.speech_layout_key) };
        host.session.apply_edits(run_id, &new_id(), vec![cut.edit], expect)?;
    }
    let until = Instant::now() + breath;
    while Instant::now() < until {
        going()?;
        std::thread::sleep(Duration::from_millis(50));
    }
    let state = host.session.state()?;
    let derived = transcript::derive(&state.project, &host.transcripts)?;
    let energy =
        nuzky_analysis::prepared_word_energy(&state.project, &derived.words, &derived.sources, &host.cache_dir)?;
    let keys = nuzky_analysis::key_words(&derived.words, &energy);
    let look = nuzky_engine::edit::caption_presets()[0].clone();
    let (captions, _) = transcript::caption_edit(
        &derived.words,
        &keys,
        &state.project,
        look,
        crate::speech::grouping(&state.project, None, None),
    )?;
    let expect = Expect { revision: Some(state.stamp.revision), speech_layout_key: None };
    host.session.apply_edits(run_id, &new_id(), vec![captions], expect)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_session::{Mode, ProjectSession};
    use sha2::{Digest, Sha256};

    /// A data folder of its own, with no models in it, and the sample installed there.
    fn installed(name: &str) -> (std::path::PathBuf, TranscriptStore, Asset) {
        let dir = std::env::temp_dir().join(format!("nuzky-sample-{name}-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(dir).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        let asset = install(&dir, &store).unwrap();
        (dir, store, asset)
    }

    #[test]
    fn the_bundled_transcript_belongs_to_the_bundled_video() {
        let manifest = sample::manifest();
        let sha256: String = Sha256::digest(VIDEO).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!((VIDEO.len() as u64, sha256.as_str()), (manifest.bytes, manifest.sha256.as_str()));
        // Storing the transcript checks its fingerprint and duration against the file.
        let (dir, store, asset) = installed("install");
        assert_eq!(store.get(&asset).unwrap(), Some(sample::transcript()));
        assert!(sample::is_sample(&asset));
        assert_eq!(asset.credit.as_ref().unwrap().author, "Dianne Glavaš");
        // Words the user recognised again stay, as projects of the sample read them.
        let mut again = sample::transcript();
        again.model = "small".into();
        again.words[0].text = "Again".into();
        store.put(&asset, &again).unwrap();
        install(&dir, &store).unwrap();
        assert_eq!(store.get(&asset).unwrap(), Some(again));
        let file = Path::new(&asset.path);
        let written = std::fs::metadata(file).unwrap().modified().unwrap();
        assert_eq!(install(&dir, &store).unwrap().path, asset.path);
        assert_eq!(std::fs::metadata(file).unwrap().modified().unwrap(), written);
        // A file changed since is someone's, and projects may use it: the sample goes beside it.
        std::fs::write(file, b"not the sample").unwrap();
        assert!(!sample::is_sample(&asset));
        let beside = install(&dir, &store).unwrap();
        assert!(std::fs::read(file).unwrap() == b"not the sample");
        assert_ne!(beside.path, asset.path);
        assert!(std::fs::read(&beside.path).unwrap() == VIDEO);
        assert_eq!(install(&dir, &store).unwrap().path, beside.path);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_new_tour_removes_the_earlier_tours_projects_but_the_open_one() {
        let (dir, _, asset) = installed("again");
        let tours = dir.join("tour");
        let project = store::project_from_media(PROJECT, vec![asset]).unwrap();
        let earlier = tour_project(&tours);
        store::create(&earlier, &project).unwrap();
        let history = store::sidecar(&earlier, nuzky_session::HISTORY_SUFFIX);
        std::fs::write(&history, "{}").unwrap();
        let reel = tours.join(format!("{}-reel-1.nuzky", new_id()));
        store::create(&reel, &project).unwrap();
        let open = tour_project(&tours);
        assert!(!earlier.exists() && !history.exists() && !store::sidecar(&earlier, ".lock").exists());
        assert!(reel.exists() && !is_tour_project(&reel) && is_tour_project(&open));
        store::create(&open, &project).unwrap();
        let session = ProjectSession::open(&open, Mode::Write, None).unwrap();
        let next = tour_project(&tours);
        assert!(open.exists() && next != open);
        drop(session);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
