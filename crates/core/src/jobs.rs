//! The slow work running beside the editor, by id (`kind:…`), each with the flag that stops it, and which work may
//! not run beside which. Each shell turns a job's progress into its own events; the rules are the same on both.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use nuzky_engine::model::Project;
use nuzky_session::{SessionState, host::Host};

/// Where a job says how far it is, from 0 to 1, and in which phase.
pub type Report<'a> = &'a mut dyn FnMut(f32, Option<&str>);

/// The kind of a job: its id up to the first `:`.
pub fn kind(id: &str) -> &str {
    id.split(':').next().unwrap_or(id)
}

/// Speech recognition: on the desktop captions, transcripts and learning the style; on the phone transcribing too.
const RECOGNITION: [&str; 4] = ["captions", "transcript", "transcribe", "style"];

/// Work on the open project whose result only that project can take: recognition (files recognised by then keep their
/// transcript), Reframe, following, the face check, picking the cover and finding its person, finding and making
/// reels, splitting sound, reading text aloud, dubbing, finding moments to zoom on
/// and listening for silence.
const PROJECT_WORK: [&str; 15] = [
    "captions",
    "transcript",
    "transcribe",
    "reframe",
    "follow",
    "faces",
    "reels",
    "reels-find",
    "cover-pick",
    "cover-mask",
    "split-sound",
    "speech",
    "dub",
    "zooms",
    "pauses",
];

/// Files whose sound is decoded at the same time. Each holds four files open, and macOS lets an app started from the
/// Finder open 256.
const SOUNDS_AT_ONCE: usize = 4;

/// The jobs running now, by id with the flag that stops each.
#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, Arc<AtomicBool>>>);

impl Deref for Jobs {
    type Target = Mutex<HashMap<String, Arc<AtomicBool>>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Jobs {
    /// Takes the slot of job `id` and answers the flag that stops it, or none while it may not start (`busy`).
    pub fn register(&self, id: &str) -> Option<Arc<AtomicBool>> {
        let mut jobs = self.0.lock().unwrap();
        if busy(&jobs, id) {
            return None;
        }
        let flag = Arc::new(AtomicBool::new(false));
        jobs.insert(id.to_string(), flag.clone());
        Some(flag)
    }

    pub fn unregister(&self, id: &str) {
        self.0.lock().unwrap().remove(id);
    }

    /// Stops job `id`; false when it is not running.
    pub fn cancel(&self, id: &str) -> bool {
        let jobs = self.0.lock().unwrap();
        jobs.get(id).inspect(|flag| flag.store(true, Ordering::Relaxed)).is_some()
    }

    /// Stops every job whose kind is not one of `keep`.
    pub fn cancel_all_but(&self, keep: &[&str]) {
        for (id, flag) in self.0.lock().unwrap().iter() {
            if !keep.contains(&kind(id)) {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Stops the jobs `prefix:<what>` whose `<what>` is not `wanted`, as a file no clip needs any more.
    pub fn cancel_unwanted(&self, prefix: &str, wanted: impl Fn(&str) -> bool) {
        for (id, flag) in self.0.lock().unwrap().iter() {
            if id.strip_prefix(prefix).and_then(|rest| rest.strip_prefix(':')).is_some_and(|what| !wanted(what)) {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    /// Opening `next` stops the project work of the one open before, so `next` shows none of it, and preparing the
    /// sound, finding the beat or making the preview copy of files `next` does not have; `prepare_media` stops what
    /// else no clip of `next` needs. Exports, downloads and learning the style go on.
    pub fn stop_project_work(&self, next: &Project) {
        for (id, cancel) in self.0.lock().unwrap().iter() {
            let (kind, asset) = id.split_once(':').unwrap_or((id, ""));
            let gone = matches!(kind, "audio" | "beats") && !next.assets.iter().any(|a| a.id == asset)
                || kind == "proxy" && !next.assets.iter().any(|a| a.path == asset);
            if PROJECT_WORK.contains(&kind) || gone {
                cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    /// The kinds of the jobs running now, one per job.
    pub fn kinds(&self) -> Vec<String> {
        self.0.lock().unwrap().keys().map(|id| kind(id).to_owned()).collect()
    }
}

/// Exports run one at a time; captions, transcripts and style learning share one recognition slot. Project work
/// being stopped leaves its slot at once, so the project opened next can start its own: the lock beside the models
/// (`transcript::recognise`) makes recognition wait until the last one has let go. A stopped preview copy leaves its
/// slot at once too. Sound is decoded a few files at a time.
fn busy(jobs: &HashMap<String, Arc<AtomicBool>>, id: &str) -> bool {
    let kind = self::kind(id);
    let conflicts = |(running, cancel): (&String, &Arc<AtomicBool>)| {
        let running = self::kind(running);
        let stopping = (PROJECT_WORK.contains(&running) || running == "proxy") && cancel.load(Ordering::Relaxed);
        match kind {
            "export" => running == "export",
            _ if RECOGNITION.contains(&kind) => RECOGNITION.contains(&running) && !stopping,
            "vision-models" | "scene-model" | "separation-model" | "enhance-model" | "object-model" | "voice-model"
            | "cover-pick" | "cover-mask" | "cover-export" | "reframe" | "follow" | "faces" | "reels" | "reels-find"
            | "split-sound" | "speech" | "dub" | "own-voice" | "zooms"
            // The phone shows one sign-in page at a time, whoever's it is.
            | "signIn"
            // Each one decodes a whole video; the next file waits, so the preview keeps some of the machine.
            | "proxy" | "matte" | "object" | "eyes" | "stabilize" | "enhance" | "enhance-look" => {
                running == kind && !stopping
            }
            _ => false,
        }
    };
    let decoding =
        || jobs.iter().filter(|(id, stop)| self::kind(id) == "audio" && !stop.load(Ordering::Relaxed)).count();
    jobs.contains_key(id) || jobs.iter().any(conflicts) || kind == "audio" && decoding() >= SOUNDS_AT_ONCE
}

/// What `work` makes of each of `items`, in their order, done on up to `at_once` threads.
pub fn several<T: Send, R: Send>(items: Vec<T>, at_once: usize, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let count = items.len();
    let items = Mutex::new(items.into_iter().enumerate());
    let next = || items.lock().unwrap().next();
    let mut done: Vec<(usize, R)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..at_once.min(count))
            .map(|_| {
                scope.spawn(|| std::iter::from_fn(next).map(|(place, item)| (place, work(item))).collect::<Vec<_>>())
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)))
            .collect()
    });
    done.sort_by_key(|(place, _)| *place);
    done.into_iter().map(|(_, made)| made).collect()
}

pub fn check_cancelled(cancel: &AtomicBool) -> anyhow::Result<()> {
    anyhow::ensure!(!cancel.load(Ordering::Relaxed), "CANCELLED: job cancelled");
    Ok(())
}

/// A job that panicked. What the panic said and where is in the log (`diagnostics`); people read that Nuzky hit a bug.
pub fn crashed(p: &Box<dyn std::any::Any + Send>) -> anyhow::Error {
    let text = p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str));
    anyhow::anyhow!("CRASHED: {}", text.unwrap_or("unknown error"))
}

/// `work`, with a panic in it answered as `crashed`.
pub fn catching<T>(work: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_else(|p| Err(crashed(&p)))
}

pub fn count_label(count: usize, singular: &str, plural: &str) -> String {
    format!("{count} {}", if count == 1 { singular } else { plural })
}

/// How a job reaches the project it was started for once its result is ready: the shell's open project, if it is
/// still that one.
pub trait Open {
    /// Runs `read` on the job's project while it is still the open one, or fails with `switched`.
    fn read<T>(&self, switched: &str, read: &mut dyn FnMut(&Host) -> anyhow::Result<T>) -> anyhow::Result<T>;

    /// Runs `edit` on the job's project while it is still the open one, or fails with `switched`, and shows the
    /// editor what it changed, as for an agent's edits.
    fn edit<T>(&self, switched: &str, edit: &mut dyn FnMut(&Host) -> anyhow::Result<T>) -> anyhow::Result<T>;

    /// The timeline the job was started for, by id; the user may look at another one meanwhile.
    fn timeline(&self) -> &str;

    /// The job's project as it is now, on the job's timeline.
    fn state(&self, switched: &str) -> anyhow::Result<SessionState> {
        self.read(switched, &mut |host| host.session.state_on(self.timeline()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The project opened next starts its own work at once, while the last one's is still stopping.
    #[test]
    fn project_work_being_stopped_leaves_its_slot() {
        let jobs: HashMap<_, _> = ["transcript:a", "reframe:a", "export:a", "vision-models:a"]
            .map(|id| (id.to_string(), Arc::new(AtomicBool::new(false))))
            .into();
        let next = ["captions:b", "style:b", "reframe:b", "export:b", "vision-models:b"];
        let started = || next.into_iter().filter(|id| !busy(&jobs, id)).collect::<Vec<_>>();
        assert_eq!(started(), Vec::<&str>::new());
        jobs.values().for_each(|cancel| cancel.store(true, Ordering::Relaxed));
        assert_eq!(
            started(),
            ["captions:b", "style:b", "reframe:b"],
            "an export or a download keeps its slot until it ends"
        );
        assert!(busy(&jobs, "transcript:a"), "the stopping job keeps its own id until it ends");
    }

    /// macOS lets an app open 256 files, so decoding the sound of 100 imported ones at once left some without it.
    #[test]
    fn the_sound_of_many_files_is_decoded_a_few_at_a_time() {
        let jobs = Jobs::default();
        let running: Vec<_> = (0..100).filter_map(|file| jobs.register(&format!("audio:{file}"))).collect();
        assert_eq!(running.len(), SOUNDS_AT_ONCE);
        jobs.unregister("audio:0");
        assert!(jobs.register("audio:50").is_some() && jobs.register("audio:51").is_none());
        running[1].store(true, Ordering::Relaxed);
        assert!(jobs.register("audio:51").is_some(), "a file that left the project holds nobody up");
    }

    /// A cancelled preview copy leaves its slot for the next file, and switching projects stops only the copies of
    /// files the next project does not have.
    #[test]
    fn a_cancelled_proxy_leaves_its_slot_and_only_absent_ones_stop_on_switch() {
        let jobs = Jobs::default();
        let first = jobs.register("proxy:/videos/a.mov").unwrap();
        assert!(jobs.register("proxy:/videos/b.mov").is_none(), "one file at a time");
        first.store(true, Ordering::Relaxed);
        let second = jobs.register("proxy:/videos/b.mov").unwrap();
        assert!(jobs.register("proxy:/videos/c.mov").is_none(), "the next one still waits");
        jobs.unregister("proxy:/videos/a.mov");

        let mut next = Project::new("Next");
        let kept = serde_json::json!({
            "id": "kept", "name": "b", "path": "/videos/b.mov", "kind": "video",
            "durationUs": 1_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": false
        });
        next.assets.push(serde_json::from_value(kept).unwrap());
        jobs.stop_project_work(&next);
        assert!(!second.load(Ordering::Relaxed), "a proxy for an asset next still has goes on");
        jobs.unregister("proxy:/videos/b.mov");

        let absent = jobs.register("proxy:/videos/gone.mov").unwrap();
        jobs.stop_project_work(&next);
        assert!(absent.load(Ordering::Relaxed), "a proxy for an asset next lacks stops");

        let mut win = Project::new("Win");
        let kept_win = serde_json::json!({
            "id": "keep", "name": "keep", "path": r"C:\Users\me\keep.mp4", "kind": "video",
            "durationUs": 1_000_000, "width": 1920, "height": 1080, "fps": 30.0, "hasAudio": false
        });
        win.assets.push(serde_json::from_value(kept_win).unwrap());
        let (keep_flag, gone_flag) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let mut running = jobs.0.lock().unwrap();
            running.insert(r"proxy:C:\Users\me\keep.mp4".into(), keep_flag.clone());
            running.insert(r"proxy:C:\Users\me\gone.mp4".into(), gone_flag.clone());
        }
        jobs.stop_project_work(&win);
        assert!(!keep_flag.load(Ordering::Relaxed), "a proxy for a Windows path next still has goes on");
        assert!(gone_flag.load(Ordering::Relaxed), "a proxy for a Windows path next lacks stops");
    }
}
