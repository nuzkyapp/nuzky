//! What the open project needs prepared in the background, file by file, and what of the work running no clip needs
//! any more: its decoded sound, the sound its clips' Voice settings play, the preview proxies of heavy video, and the
//! person, the eyes and the camera's motion in the frames clips with a background, eye contact or stabilization show,
//! and the copies of enhanced clips.
//! Each shell starts the jobs and keeps the files that failed, which are not tried again; missing media waits for
//! relinking.

use std::cell::LazyCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use nuzky_analysis::models_dir;
use nuzky_engine::audio::{Chain, chains, has_audio};
use nuzky_engine::model::{Asset, AssetKind, ClipContent, Project, TrackKind};
use nuzky_engine::object::Track;
use nuzky_vision::models::{self, Model};

use crate::jobs::{Jobs, check_cancelled};

/// The files of `project` whose sound is not decoded into `cache` yet, each with its sound cache, leaving out those
/// that `failed`. The files clips play come first, as only a few are decoded at a time.
pub fn sound_to_decode(project: &Project, cache: &Path, failed: &HashSet<PathBuf>) -> Vec<(Asset, PathBuf)> {
    let placed = placed(project);
    let mut files: Vec<_> = project
        .assets
        .iter()
        .filter(|a| has_audio(a) && Path::new(&a.path).is_file())
        .map(|asset| (asset.clone(), nuzky_engine::audio::pcm_path(cache, asset)))
        .filter(|(_, path)| !path.exists() && !failed.contains(path))
        .collect();
    files.sort_by_key(|(asset, _)| !placed.contains(asset.id.as_str()));
    files
}

/// The files the clips of `project` play, on all its timelines, by id.
pub fn placed(project: &Project) -> HashSet<&str> {
    let clips = project.all_tracks().flat_map(|t| &t.clips);
    clips
        .filter_map(|clip| match &clip.content {
            ClipContent::Media { asset_id, .. } => Some(asset_id.as_str()),
            _ => None,
        })
        .collect()
}

/// The preparation of the sound clips play with their Voice settings, a job per file and kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    /// Splits the sound of files whose clips play the voice or the background alone, as in a project from another
    /// computer or after the cache was cleared; not while the model is missing.
    Split,
    /// Cleans the voice.
    Voice,
    /// Takes the reverb out, and cleans that when a clip also cleans the voice.
    Dereverb,
    /// Measures the loudness of what is ready, for Match loudness and Even out volume.
    Level,
}

impl Sound {
    pub const ALL: [Sound; 4] = [Sound::Split, Sound::Voice, Sound::Dereverb, Sound::Level];

    /// The kind of its jobs, which start their ids.
    pub fn kind(self) -> &'static str {
        match self {
            Sound::Split => "split",
            Sound::Voice => "voice",
            Sound::Dereverb => "dereverb",
            Sound::Level => "level",
        }
    }

    /// What its job does, before the file's name.
    pub fn label(self) -> &'static str {
        match self {
            Sound::Split => "Splitting voice and background",
            Sound::Voice => "Cleaning voice",
            Sound::Dereverb => "Reducing echo",
            Sound::Level => "Measuring loudness",
        }
    }

    /// What the clips of `project`, on all its timelines, need of it, per file: the chains to make, or for `Level` the chains to measure.
    /// Taking the reverb out comes before cleaning what is left, as a step of its own.
    pub fn wanted(self, project: &Project) -> HashMap<String, Vec<Chain>> {
        let mut wanted: HashMap<String, Vec<Chain>> = HashMap::new();
        for clip in project.all_tracks().flat_map(|t| &t.clips) {
            let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
            let (mut chains, blocks) = chains(clip);
            if self == Sound::Split {
                chains = chains.iter().map(|c| Chain { stem: c.stem, dereverb: false, clean_voice: false }).collect();
            }
            chains.retain(|chain| match self {
                Sound::Split => !chain.stem.is_full(),
                Sound::Voice => !chain.dereverb && chain.clean_voice,
                Sound::Dereverb => chain.dereverb,
                Sound::Level => blocks,
            });
            if chains.is_empty() {
                continue;
            }
            if self == Sound::Dereverb {
                chains.insert(0, Chain { clean_voice: false, ..chains[0] });
            }
            let work = wanted.entry(asset_id.clone()).or_default();
            for chain in chains {
                if !work.contains(&chain) {
                    work.push(chain);
                }
            }
        }
        wanted
    }

    /// The files of `project` that need it now, each with the steps left and the file each makes, leaving out those
    /// that `failed`; its jobs of files no clip needs it for any more stop. Work on the voice or the background waits
    /// until the file is split, and measuring for the sound it measures.
    pub fn to_prepare(
        self,
        project: &Project,
        cache: &Path,
        jobs: &Jobs,
        failed: &HashSet<PathBuf>,
    ) -> Vec<(Asset, Vec<(Chain, PathBuf)>)> {
        let wanted = self.wanted(project);
        jobs.cancel_unwanted(self.kind(), |asset| wanted.contains_key(asset));
        if self == Sound::Split
            && (wanted.is_empty()
                || nuzky_engine::stems::available().is_err()
                || models::require(models::SEPARATION, &models_dir()).is_err())
        {
            return Vec::new();
        }
        let mut files = Vec::new();
        for asset in project.assets.iter().filter(|a| wanted.contains_key(a.id.as_str()) && has_audio(a)) {
            if !Path::new(&asset.path).is_file() {
                continue;
            }
            let work: Vec<_> = wanted[asset.id.as_str()]
                .iter()
                .filter(|chain| {
                    self == Sound::Split || chain.stem.is_full() || nuzky_engine::stems::split(cache, asset)
                })
                .filter_map(|&chain| {
                    let made = chain.path(cache, asset);
                    let path =
                        if self == Sound::Level { nuzky_engine::level::blocks_path(&made) } else { made.clone() };
                    (!path.exists() && !failed.contains(&path) && (self != Sound::Level || made.exists()))
                        .then_some((chain, path))
                })
                .collect();
            if !work.is_empty() {
                files.push((asset.clone(), work));
            }
        }
        files
    }

    /// Makes the steps `work` of `asset` one after another. A step no clip needs any more, as cleaning once Clean
    /// voice is off while Reduce echo stays, is left out, or stops as if cancelled; `needed` is asked at most twice a
    /// second. `making` is the file being made, which a failure or a panic leaves unmade.
    #[allow(clippy::too_many_arguments)]
    pub fn make(
        self,
        work: &[(Chain, PathBuf)],
        cache: &Path,
        asset: &Asset,
        cancel: &AtomicBool,
        needed: impl Fn(&Chain) -> bool,
        making: &mut PathBuf,
        report: &mut dyn FnMut(f32),
    ) -> anyhow::Result<()> {
        for (index, (chain, output)) in work.iter().enumerate() {
            if !needed(chain) {
                continue;
            }
            making.clone_from(output);
            check_cancelled(cancel)?;
            let mut asked = Instant::now();
            let progress = |part| {
                if asked.elapsed() > Duration::from_millis(500) {
                    asked = Instant::now();
                    if !needed(chain) {
                        cancel.store(true, Ordering::Relaxed);
                    }
                }
                check_cancelled(cancel)?;
                report((index as f32 + part) / work.len() as f32);
                Ok(())
            };
            self.step(chain, cache, asset, progress)?;
        }
        check_cancelled(cancel)
    }

    /// Makes or measures `chain` of `asset`.
    fn step(
        self,
        chain: &Chain,
        cache: &Path,
        asset: &Asset,
        progress: impl FnMut(f32) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        match self {
            Sound::Level => nuzky_engine::level::ensure_blocks(&chain.path(cache, asset), progress).map(|_| ()),
            _ => chain.ensure(cache, asset, progress).map(|_| ()),
        }
    }
}

/// A video whose preview may need a proxy.
pub struct Heavy {
    pub asset: Asset,
    /// The proxy's path.
    pub path: PathBuf,
    /// How many videos the preview decodes at once where this one shows (`nuzky_engine::plays::at_once`).
    pub at_once: usize,
}

/// Records the earliest start of each media asset on `track` in `places`, keeping the lowest tier and then the
/// earliest start there.
fn record_places<'a>(track: &'a nuzky_engine::model::Track, tier: u8, places: &mut HashMap<&'a str, (u8, i64)>) {
    for clip in &track.clips {
        let ClipContent::Media { asset_id, .. } = &clip.content else { continue };
        let place = (tier, clip.start_us);
        places.entry(asset_id.as_str()).and_modify(|current| *current = (*current).min(place)).or_insert(place);
    }
}

/// The videos of `project` without a proxy whose original is not known to play smoothly here (`nuzky_engine::plays`),
/// leaving out those `skipped`; open-timeline videos first, those playing at once before the rest, then closed
/// timelines, then the rest of the library. Proxy jobs of files that left the project stop, and the proxies it has
/// count as used.
pub fn proxies_to_make(project: &Project, cache: &Path, jobs: &Jobs, skipped: &HashSet<PathBuf>) -> Vec<Heavy> {
    let wanted: HashSet<&str> = project.assets.iter().map(|a| a.path.as_str()).collect();
    jobs.cancel_unwanted("proxy", |source| wanted.contains(source));
    let videos = project.assets.iter().filter(|a| a.kind == AssetKind::Video && Path::new(&a.path).is_file());
    let without: Vec<_> = videos
        .map(|asset| (asset, nuzky_engine::proxy::proxy_path(cache, Path::new(&asset.path))))
        .filter(|(_, path)| !nuzky_engine::proxy::used(path) && !skipped.contains(path))
        .collect();
    if without.is_empty() {
        return Vec::new();
    }
    let mut places: HashMap<&str, (u8, i64)> = HashMap::new();
    for track in &project.tracks {
        let tier = if track.kind == TrackKind::Video && !track.hidden { 0 } else { 1 };
        record_places(track, tier, &mut places);
    }
    for (_, content) in project.closed() {
        for track in &content.tracks {
            record_places(track, 1, &mut places);
        }
    }
    let at_once = nuzky_engine::plays::at_once(project);
    let mut heavy: Vec<_> = without
        .into_iter()
        .map(|(asset, path)| {
            let at_once = at_once.get(asset.id.as_str()).copied().unwrap_or(1);
            Heavy { asset: asset.clone(), path, at_once }
        })
        .filter(|heavy| !nuzky_engine::plays::known(cache, Path::new(&heavy.asset.path), heavy.at_once))
        .collect();
    heavy.sort_by_key(|heavy| {
        let (tier, start_us) = places.get(heavy.asset.id.as_str()).copied().unwrap_or((2, i64::MAX));
        (tier, std::cmp::Reverse(heavy.at_once), start_us)
    });
    heavy
}

/// What is found in the frames clips show, as a job per file: the person behind whom a clip's background goes, the eyes
/// of a clip with eye contact, how the camera of a stabilized one moved, the sharper copy an enhanced one shows, or the
/// object cut out of one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum People {
    Mattes,
    Eyes,
    Motion,
    Copies,
    Objects,
}

/// The parts of a file one job works on.
#[derive(Clone, Debug)]
pub enum Parts {
    /// Chunks of its time, as `nuzky_engine::matte` numbers them.
    Chunks(BTreeSet<i64>),
    /// Objects followed from where they are marked.
    Objects(Vec<Track>),
}

/// The tracks each running job of an object follows, by its file.
static FOLLOWING: Mutex<Vec<(String, Vec<Track>)>> = Mutex::new(Vec::new());

fn following() -> MutexGuard<'static, Vec<(String, Vec<Track>)>> {
    FOLLOWING.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Tells `FOLLOWING` of a job for as long as it runs.
struct Follows(String);

impl Follows {
    fn start(path: &str, tracks: &[Track]) -> Self {
        following().push((path.to_owned(), tracks.to_vec()));
        Self(path.to_owned())
    }
}

impl Drop for Follows {
    fn drop(&mut self) {
        following().retain(|(path, _)| *path != self.0);
    }
}

/// The parts of each file that clips of the open project show enhanced and that are not made yet; those of its closed
/// timelines only while a job makes some.
static TO_ENHANCE: Mutex<Vec<(String, BTreeSet<i64>)>> = Mutex::new(Vec::new());

fn to_enhance() -> MutexGuard<'static, Vec<(String, BTreeSet<i64>)>> {
    TO_ENHANCE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl People {
    pub const ALL: [People; 5] = [People::Motion, People::Eyes, People::Mattes, People::Objects, People::Copies];

    /// The kind of its jobs, whose ids go on with the file's path.
    pub fn kind(self) -> &'static str {
        match self {
            People::Mattes => "matte",
            People::Eyes => "eyes",
            People::Motion => "stabilize",
            People::Copies => "enhance",
            People::Objects => "object",
        }
    }

    /// What its job of the file called `name` is called.
    pub fn label(self, name: &str) -> String {
        match self {
            People::Mattes => format!("Finding the person in {name}"),
            People::Eyes => format!("Measuring the eyes in {name}"),
            People::Motion => format!("Measuring the camera's motion in {name}"),
            People::Copies => format!("Enhancing {name}"),
            People::Objects => format!("Following the object in {name}"),
        }
    }

    fn models(self) -> &'static [Model] {
        match self {
            People::Mattes => models::BACKGROUND,
            People::Eyes => models::EYES,
            People::Motion => &[],
            People::Copies => models::ENHANCE,
            People::Objects => models::OBJECT,
        }
    }

    /// The files of `project` it is not done for, each with the parts left, leaving out missing media and those that
    /// `failed`; its jobs of files no clip of any timeline needs it for any more stop, so looking at another timeline
    /// stops none. None while its models are not installed.
    pub fn to_prepare(
        self,
        project: &Project,
        cache: &Path,
        jobs: &Jobs,
        failed: &HashSet<String>,
    ) -> Vec<(Asset, Parts)> {
        let chunks = |files: Vec<(Asset, BTreeSet<i64>)>| -> Vec<(Asset, Parts)> {
            files.into_iter().map(|(asset, chunks)| (asset, Parts::Chunks(chunks))).collect()
        };
        let missing_on = |project: &Project| match self {
            People::Mattes => chunks(nuzky_engine::matte::missing(cache, project)),
            People::Eyes => chunks(nuzky_engine::eyes::missing(cache, project)),
            People::Motion => chunks(nuzky_engine::stabilize::missing(cache, project)),
            People::Copies => chunks(nuzky_engine::enhance::missing(cache, project)),
            People::Objects => nuzky_engine::object::missing(cache, project)
                .into_iter()
                .map(|(asset, tracks)| (asset, Parts::Objects(tracks)))
                .collect(),
        };
        let missing = missing_on(project);
        let wanted: HashSet<&str> = missing.iter().map(|(asset, _)| asset.path.as_str()).collect();
        // Read only while a job runs that may be for one of them.
        let closed = LazyCell::new(|| -> Vec<Project> {
            project.closed().filter_map(|(timeline, _)| project.viewing(&timeline.id).ok()).collect()
        });
        let missing_there = LazyCell::new(|| -> Vec<(Asset, Parts)> { closed.iter().flat_map(&missing_on).collect() });
        jobs.cancel_unwanted(self.kind(), |source| {
            wanted.contains(source) || missing_there.iter().any(|(asset, _)| asset.path == source)
        });
        if self == People::Objects {
            // Marked again meanwhile, the object is not followed on from where it was marked before; the job that ends
            // starts one for the marks there are now, and what it made so far stays.
            for (path, tracks) in following().iter() {
                let follows = |track: &Track| {
                    let wanted = |project: &Project| nuzky_engine::object::wanted(project, path, track);
                    wanted(project) || closed.iter().any(wanted)
                };
                if !tracks.iter().all(follows) {
                    jobs.cancel(&format!("{}:{path}", self.kind()));
                }
            }
        }
        if self == People::Copies {
            let working = jobs.kinds().iter().any(|kind| kind == self.kind());
            let there = if working { missing_there.as_slice() } else { &[] };
            let parts = missing.iter().chain(there).filter_map(|(asset, parts)| match parts {
                Parts::Chunks(chunks) => Some((asset.path.clone(), chunks.clone())),
                Parts::Objects(_) => None,
            });
            *to_enhance() = parts.collect();
        }
        let models = self.models();
        if missing.is_empty() || (!models.is_empty() && models::require(models, &models_dir()).is_err()) {
            return Vec::new();
        }
        missing
            .into_iter()
            .filter(|(asset, _)| Path::new(&asset.path).is_file() && !failed.contains(&asset.path))
            .collect()
    }

    /// Whether a job making `parts` of `asset` works on one that no clip shows any more, such as after the start of a long
    /// take was cut off. It stops then, and the one after it makes only what clips show now. Enhancing takes far longer
    /// than the video plays, so only it asks.
    pub fn outdated(self, asset: &Asset, parts: &Parts, cache: &Path) -> bool {
        let (People::Copies, Parts::Chunks(chunks)) = (self, parts) else { return false };
        let Some(next) = nuzky_engine::enhance::next_chunk(cache, asset, chunks) else { return false };
        !to_enhance().iter().any(|(path, wanted)| *path == asset.path && wanted.contains(&next))
    }

    /// Looks for it in `parts` of `asset`, into `cache`, a part at a time. Answers whether a person is in the
    /// file, whose clips show as recorded without one.
    pub fn prepare(
        self,
        asset: &Asset,
        parts: &Parts,
        cache: &Path,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(f32),
    ) -> anyhow::Result<bool> {
        let models = models_dir();
        let chunks = match parts {
            Parts::Chunks(chunks) => chunks,
            Parts::Objects(tracks) => {
                let _follows = Follows::start(&asset.path, tracks);
                return nuzky_vision::object::prepare_file(asset, tracks, cache, &models, cancel, progress)
                    .map(|()| true);
            }
        };
        match self {
            People::Mattes => {
                nuzky_vision::matte::prepare_file(asset, chunks, cache, &models, cancel, progress)?;
                Ok(!nuzky_engine::matte::nobody(cache, &asset.path))
            }
            People::Eyes => {
                nuzky_vision::eyes::prepare_file(asset, chunks, cache, &models, cancel, progress).map(|()| true)
            }
            People::Copies => {
                nuzky_vision::enhance::prepare_file(asset, chunks, cache, &models, cancel, progress).map(|()| true)
            }
            People::Motion | People::Objects => nuzky_engine::stabilize::prepare(cache, asset, chunks, &mut |p| {
                check_cancelled(cancel)?;
                progress(p);
                Ok(())
            })
            .map(|()| true),
        }
    }
}

#[cfg(test)]
mod tests {
    use nuzky_engine::edit::EditCmd;

    use super::*;

    /// Cleaning the voice or enhancing the picture of an hour of video takes long, which another timeline opened
    /// meanwhile must not throw away.
    #[test]
    fn looking_at_another_timeline_stops_no_preparation() {
        let mut project = Project::new("Trip");
        let asset = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4", "kind": "video",
            "durationUs": 4_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true});
        project.apply(EditCmd::AddAssets { assets: vec![serde_json::from_value(asset).unwrap()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let clip = project.tracks[0].clips[0].id.clone();
        let better = serde_json::json!({"type": "updateClip", "clipId": clip, "cleanVoice": true, "enhance": true});
        project.apply(serde_json::from_value(better).unwrap()).unwrap();
        let cache = Path::new("/nonexistent");
        let (asset, chunks) = nuzky_engine::enhance::missing(cache, &project).remove(0);
        let parts = Parts::Chunks(chunks);
        project.apply(EditCmd::AddTimeline { name: None, width: None, height: None }).unwrap();

        let jobs = Jobs::default();
        let stop = jobs.register("voice:v").unwrap();
        let _enhancing = jobs.register("enhance:/tmp/v.mp4").unwrap();
        let outdated = |project: &Project| {
            People::Copies.to_prepare(project, cache, &jobs, &HashSet::new());
            People::Copies.outdated(&asset, &parts, cache)
        };
        Sound::Voice.to_prepare(&project, cache, &jobs, &HashSet::new());
        assert!(!stop.load(Ordering::Relaxed) && !outdated(&project), "the timeline it is for is only closed");
        let first = nuzky_engine::timelines::FIRST_TIMELINE.to_owned();
        project.apply(EditCmd::DeleteTimeline { timeline_id: first }).unwrap();
        Sound::Voice.to_prepare(&project, cache, &jobs, &HashSet::new());
        assert!(stop.load(Ordering::Relaxed) && outdated(&project));
    }

    /// The open timeline gets its copies first, those decoding more than one video at once before the rest, then the
    /// closed timelines, then the library's.
    #[test]
    fn proxies_come_for_the_open_timeline_first() {
        let dir = std::env::temp_dir().join(format!("prepare-proxies-{}", nuzky_engine::edit::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("cache");
        let mut assets = Vec::new();
        for id in ["high", "early", "late", "closed", "library"] {
            let path = dir.join(format!("{id}.mp4"));
            std::fs::write(&path, b"").unwrap();
            let asset = serde_json::json!({
                "id": id, "name": id, "path": path.to_string_lossy(), "kind": "video",
                "durationUs": 1_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": false
            });
            assets.push(serde_json::from_value(asset).unwrap());
        }
        let mut project = Project::new("Import");
        project.apply(EditCmd::AddAssets { assets }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "closed".into(), start_us: Some(0), track_id: None }).unwrap();
        project.apply(EditCmd::AddTimeline { name: None, width: None, height: None }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "high".into(), start_us: Some(2_000_000), track_id: None }).unwrap();
        let high = project.tracks[0].clips[0].id.clone();
        let faster = serde_json::json!({"type": "updateClip", "clipId": high, "speed": 1.5});
        project.apply(serde_json::from_value(faster).unwrap()).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "early".into(), start_us: Some(0), track_id: None }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "late".into(), start_us: Some(4_000_000), track_id: None }).unwrap();
        let jobs = Jobs::default();
        let made = proxies_to_make(&project, &cache, &jobs, &HashSet::new());
        let order: Vec<_> = made.iter().map(|heavy| heavy.asset.id.as_str()).collect();
        assert_eq!(order, ["high", "early", "late", "closed", "library"]);
        let at_once = nuzky_engine::plays::at_once(&project);
        assert_eq!(made[0].at_once, at_once["high"]);
        assert!(made[0].at_once > made[1].at_once);
        std::fs::remove_dir_all(&dir).ok();
    }
}
