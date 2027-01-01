//! What the open project's clips need made in the background, as jobs the editor shows: decoded sound, the sound of
//! their Voice settings, a light copy of video that decodes slowly for the preview, and the person or the eyes in the
//! frames they show. What is needed is `nuzky_core::prepare`, as on the desktop.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nuzky_core::jobs::check_cancelled;
use nuzky_core::prepare::{Heavy, People, Sound, placed, proxies_to_make, sound_to_decode};
use nuzky_engine::audio::{Chain, ensure_pcm};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{AssetKind, Project};
use nuzky_engine::{hold, plays, proxy};
use nuzky_preview::{Engine, Msg};
use serde_json::{Value, json};

use crate::jobs;

/// The files that failed or that the user stopped, which are not tried again while the project is open.
#[derive(Default)]
pub struct Skipped {
    sound: Mutex<HashSet<PathBuf>>,
    copies: Mutex<HashSet<PathBuf>>,
    people: Mutex<HashSet<String>>,
    objects: Mutex<HashSet<String>>,
}

impl Skipped {
    /// The files through which no object is followed until the user says so.
    pub fn objects(&self) -> HashSet<String> {
        self.objects.lock().unwrap().clone()
    }

    pub fn follow_again(&self, path: &str) {
        self.objects.lock().unwrap().remove(path);
    }

    /// The user stopped following the object in the file at `path`; what is done stays.
    pub fn stop_following(&self, path: &str) {
        self.objects.lock().unwrap().insert(path.to_owned());
    }

    fn of(&self, people: People) -> &Mutex<HashSet<String>> {
        if people == People::Objects { &self.objects } else { &self.people }
    }
}

/// The disk space a copy for the preview leaves free: projects, exports and the phone itself need it more.
const KEEP_FREE: u64 = 2_000_000_000;

/// Starts what `project` lacks. Each kind takes one file at a time, decoding sound a few, and looks at the open
/// project again when a job ends: the next file was waiting for it, or a clip changed meanwhile. Work no clip needs
/// any more stops.
pub fn start(skipped: &Arc<Skipped>, engine: &Arc<Engine>, project: &Project, cache: &Path) {
    decode_sound(skipped, project, cache);
    make_voice(skipped, project, cache);
    copy_heavy(skipped, engine, project, cache);
    for people in People::ALL {
        find_people(skipped, engine, project, cache, people);
    }
}

/// Starts what the open project lacks now: after a change, and once a job let go of its slot.
pub fn go_on() {
    crate::with_open(|open, cache| {
        if let Ok(project) = open.project() {
            start(&open.shared.skipped, &open.engine, &project, cache);
        }
    });
}

/// Videos that are not on the timeline wait until they are, as their sound takes room on the phone.
fn decode_sound(skipped: &Arc<Skipped>, project: &Project, cache: &Path) {
    let failed = skipped.sound.lock().unwrap().clone();
    let placed = placed(project);
    for (asset, path) in sound_to_decode(project, cache, &failed) {
        if asset.kind != AssetKind::Audio && !placed.contains(asset.id.as_str()) {
            continue;
        }
        let key = format!("audio:{}", asset.id);
        let job = id(&key);
        let (skipped, cache) = (skipped.clone(), cache.to_path_buf());
        let work = move |cancel: &AtomicBool, report: jobs::Report| {
            let label = format!("Sound of {}", asset.name);
            report(0.0, &label);
            let result = ensure_pcm(&cache, &asset, |part| {
                report(part, &label);
                check_cancelled(cancel)
            });
            keep_failure(&skipped.sound, path, result.is_err(), cancel);
            result.map(|_| Value::Null)
        };
        jobs::spawn_as(key, job, "audio", work, go_on).ok();
    }
}

fn make_voice(skipped: &Arc<Skipped>, project: &Project, cache: &Path) {
    for sound in Sound::ALL {
        let failed = skipped.sound.lock().unwrap().clone();
        for (asset, steps) in sound.to_prepare(project, cache, &jobs::JOBS, &failed) {
            let key = format!("{}:{}", sound.kind(), asset.id);
            let job = id(&key);
            let (skipped, cache) = (skipped.clone(), cache.to_path_buf());
            let work = move |cancel: &AtomicBool, report: jobs::Report| {
                let label = format!("{} in {}", sound.label(), asset.name);
                report(0.0, &label);
                let needed = |chain: &Chain| {
                    crate::with_open(|open, _| {
                        let project = open.project().ok()?;
                        Some(sound.wanted(&project).get(&asset.id)?.contains(chain))
                    })
                    .flatten()
                    .unwrap_or(false)
                };
                let mut making = steps[0].1.clone();
                let report = &mut |part| report(part, &label);
                let result = sound.make(&steps, &cache, &asset, cancel, needed, &mut making, report);
                keep_failure(&skipped.sound, making, result.is_err(), cancel);
                result.map(|()| Value::Null)
            };
            jobs::spawn_as(key, job, "audio", work, go_on).ok();
        }
    }
}

/// Makes the light copy (`nuzky_engine::proxy`) the preview plays in place of a video that decodes slowly. A copy the
/// background broke starts again when the user is back, and one stopped as its file left the project when the file
/// comes back.
fn copy_heavy(skipped: &Arc<Skipped>, engine: &Arc<Engine>, project: &Project, cache: &Path) {
    let left_out = skipped.copies.lock().unwrap().clone();
    for Heavy { asset, path, at_once } in proxies_to_make(project, cache, &jobs::JOBS, &left_out) {
        let key = format!("proxy:{}", asset.path);
        let (skipped, engine, cache) = (skipped.clone(), engine.clone(), cache.to_path_buf());
        let work = move |cancel: &AtomicBool, report: jobs::Report| {
            let source = PathBuf::from(&asset.path);
            let room = nuzky_core::speech::free_bytes(&cache).is_none_or(|free| free > KEEP_FREE);
            // A file that cannot be read shows its error in the preview.
            if !room || !proxy::wanted(&source).unwrap_or(false) {
                skipped.copies.lock().unwrap().insert(path);
                return Ok(Value::Null);
            }
            if plays::smoothly(&cache, &source, at_once, cancel) {
                return Ok(Value::Null);
            }
            let label = format!("Preview of {}", asset.name);
            report(0.0, &label);
            let result = hold::again_after_hold(cancel, || {
                proxy::ensure_proxy(&cache, &source, |part| {
                    hold::wait(cancel);
                    report(part, &label);
                    check_cancelled(cancel)
                })
            });
            let still_here = |project: Project| project.assets.iter().any(|a| a.path == asset.path);
            if result.is_err() && crate::with_open(|open, _| open.project().is_ok_and(still_here)) == Some(true) {
                skipped.copies.lock().unwrap().insert(path);
            }
            engine.send(Msg::Redraw);
            result.map(|_| Value::Null)
        };
        jobs::spawn_as(key, id("proxy"), "proxy", work, go_on).ok();
    }
}

/// Finds the person or the eyes in the frames clips show, a file at a time; the preview shows them as recorded until
/// then and switches as parts get done. Nothing starts while the models are missing.
fn find_people(skipped: &Arc<Skipped>, engine: &Arc<Engine>, project: &Project, cache: &Path, people: People) {
    let failed = skipped.of(people).lock().unwrap().clone();
    for (asset, chunks) in people.to_prepare(project, cache, &jobs::JOBS, &failed) {
        let key = format!("{}:{}", people.kind(), asset.path);
        let (skipped, engine, cache) = (skipped.clone(), engine.clone(), cache.to_path_buf());
        let work = move |cancel: &AtomicBool, report: jobs::Report| {
            let label = people.label(&asset.name);
            report(0.0, &label);
            let mut drawn = Instant::now();
            let result = people.prepare(&asset, &chunks, &cache, cancel, &mut |part| {
                report(part, &label);
                if drawn.elapsed() > Duration::from_secs(1) {
                    drawn = Instant::now();
                    engine.send(Msg::Redraw);
                }
            });
            engine.send(Msg::Redraw);
            keep_failure(skipped.of(people), asset.path, result.is_err(), cancel);
            result.map(|found| json!({ "found": found, "name": asset.name }))
        };
        jobs::spawn_as(key, id(people.kind()), people.kind(), work, go_on).ok();
    }
}

/// A job's id; of sound it starts with the setting and the file, by which the panels follow it.
fn id(start: &str) -> String {
    format!("{start}:{}", new_id())
}

fn keep_failure<T: Eq + std::hash::Hash>(set: &Mutex<HashSet<T>>, what: T, failed: bool, cancel: &AtomicBool) {
    if failed && !cancel.load(Ordering::Relaxed) {
        set.lock().unwrap().insert(what);
    }
}
