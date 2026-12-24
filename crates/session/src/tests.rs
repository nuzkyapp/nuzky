use super::*;
use nuzky_engine::model::{Adjust, Asset, AssetKind, Clip, ClipContent, TrackKind, Transform};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("nuzky-session-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        // The session resolves symlinks in the project path; macOS's temp dir sits under the /var symlink.
        let path = dunce::canonicalize(dir).unwrap().join("project.nuzky");
        storage::save(&path, &Project::new("Original")).unwrap();
        Self(path)
    }
    fn open(&self) -> ProjectSession {
        ProjectSession::open(&self.0, Mode::Write, None).unwrap()
    }
    fn disk(&self) -> Project {
        serde_json::from_slice(&fs::read(&self.0).unwrap()).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}
fn rename(name: &str) -> Vec<EditCmd> {
    vec![EditCmd::RenameProject { name: name.into() }]
}
fn apply(session: &ProjectSession, run: &str, name: &str) {
    session.apply_edits(run, &new_id(), rename(name), Expect::default()).unwrap();
}

#[test]
fn lock_excludes_writers_and_releases_on_drop() {
    let f = Fixture::new();
    let s = f.open();
    assert!(ProjectSession::open(&f.0, Mode::Write, None).err().unwrap().to_string().contains("PROJECT_BUSY"));
    drop(s);
    assert!(ProjectSession::open(&f.0, Mode::Write, None).is_ok());
}

#[test]
fn readonly_refuses_all_mutations() {
    let f = Fixture::new();
    let s = ProjectSession::open(&f.0, Mode::ReadOnly, None).unwrap();
    assert!(s.begin_run("test".into()).unwrap_err().to_string().contains("READ_ONLY"));
    assert!(s.apply_edits("a", "b", rename("changed"), Expect::default()).is_err());
    assert!(s.end_run("a", EndAction::Keep).is_err());
    assert!(s.undo_run("a").is_err());
    assert!(s.edit(rename("Bad"), None, Expect::default()).unwrap_err().to_string().contains("READ_ONLY"));
    assert!(s.undo().unwrap_err().to_string().contains("READ_ONLY"));
    assert!(s.redo().unwrap_err().to_string().contains("READ_ONLY"));
    assert!(s.stop_run().unwrap_err().to_string().contains("READ_ONLY"));
    assert_eq!(f.disk().name, "Original");
}

#[test]
fn run_checkpoints_saves_each_batch_and_keeps_one_undo_entry() {
    let f = Fixture::new();
    let s = f.open();
    let run = s.begin_run("AI edit".into()).unwrap();
    let checkpoint: Value =
        serde_json::from_slice(&fs::read(storage::sidecar(&f.0, ".checkpoint.json")).unwrap()).unwrap();
    assert_eq!(checkpoint["project"]["name"], "Original");
    assert!(s.begin_run("other".into()).is_err());
    apply(&s, &run.run_id, "First");
    assert_eq!(f.disk().name, "First");
    apply(&s, &run.run_id, "Second");
    assert_eq!(f.disk().name, "Second");
    assert!(s.undo_run(&run.run_id).is_err());
    s.end_run(&run.run_id, EndAction::Keep).unwrap();
    assert!(!storage::sidecar(&f.0, ".checkpoint.json").exists());
    s.undo_run(&run.run_id).unwrap();
    assert_eq!(f.disk().name, "Original");
    assert!(s.undo_run(&run.run_id).is_err());
    assert!(s.state().unwrap().stamp.revision > run.stamp.revision);
}

#[test]
fn retries_are_idempotent_and_conflicting_content_is_rejected() {
    let f = Fixture::new();
    let s = f.open();
    let run = s.begin_run("a".into()).unwrap();
    let rev = Some(run.stamp.revision);
    let first = s
        .apply_edits(
            &run.run_id,
            "req",
            rename("First"),
            Expect { revision: rev, speech_layout_key: None, ..Expect::default() },
        )
        .unwrap();
    apply(&s, &run.run_id, "Second");
    let retry = s
        .apply_edits(
            &run.run_id,
            "req",
            rename("First"),
            Expect { revision: rev, speech_layout_key: None, ..Expect::default() },
        )
        .unwrap();
    assert_eq!(serde_json::to_value(first).unwrap(), serde_json::to_value(retry).unwrap());
    assert_eq!(f.disk().name, "Second");
    assert!(
        s.apply_edits(
            &run.run_id,
            "req",
            rename("Other"),
            Expect { revision: rev, speech_layout_key: None, ..Expect::default() }
        )
        .unwrap_err()
        .to_string()
        .contains("REQUEST_CONFLICT")
    );
    s.end_run(&run.run_id, EndAction::Keep).unwrap();
    assert!(
        s.apply_edits(
            &run.run_id,
            "req",
            rename("First"),
            Expect { revision: rev, speech_layout_key: None, ..Expect::default() }
        )
        .unwrap_err()
        .to_string()
        .contains("INVALID_RUN")
    );
}

#[test]
fn stale_revision_and_wrong_or_expired_run_do_not_mutate() {
    let f = Fixture::new();
    let s = f.open();
    let r = s.begin_run("a".into()).unwrap();
    assert!(
        s.apply_edits(
            &r.run_id,
            "a",
            rename("Bad"),
            Expect { revision: Some(r.stamp.revision + 1), speech_layout_key: None, ..Expect::default() }
        )
        .unwrap_err()
        .to_string()
        .contains("STALE_REVISION")
    );
    assert!(s.apply_edits("wrong", "a", rename("Bad"), Expect::default()).is_err());
    s.end_run(&r.run_id, EndAction::Keep).unwrap();
    assert!(s.apply_edits(&r.run_id, "a", rename("Bad"), Expect::default()).is_err());
    assert_eq!(f.disk().name, "Original");
}

#[test]
fn batch_and_post_validation_errors_roll_back_memory_disk_and_revision() {
    let f = Fixture::new();
    let s = f.open();
    let r = s.begin_run("a".into()).unwrap();
    let mut edits = rename("Bad");
    edits.push(EditCmd::SplitClip { clip_id: "missing".into(), at_us: 1 });
    assert!(s.apply_edits(&r.run_id, "fail", edits, Expect::default()).is_err());
    let mut a = asset();
    a.duration_us = -1;
    assert!(s.apply_edits(&r.run_id, "fail", vec![EditCmd::AddAssets { assets: vec![a] }], Expect::default()).is_err());
    assert_eq!(s.state().unwrap().project, f.disk());
    assert_eq!(s.state().unwrap().stamp.revision, r.stamp.revision);
    assert_eq!(f.disk().name, "Original");
    s.apply_edits(&r.run_id, "fail", rename("retry"), Expect::default()).unwrap();
}

#[test]
fn continuous_editing_still_saves_within_the_maximum_wait() {
    use std::sync::mpsc;
    let f = Fixture::new();
    let (tx, rx) = mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    let began = Instant::now();
    for i in 0.. {
        s.edit(rename(&format!("Edit {i}")), Some("typing".into()), Expect::default()).unwrap();
        if rx.try_iter().any(|event| matches!(event, SessionEvent::Saved { error: None, .. })) {
            break;
        }
        assert!(began.elapsed() < SAVE_MAX_WAIT + Duration::from_secs(1), "edits faster than the debounce never saved");
        std::thread::sleep(SAVE_DEBOUNCE / 4);
    }
    assert!(began.elapsed() >= SAVE_MAX_WAIT.min(SAVE_DEBOUNCE * 2), "saved before the debounce could apply");
    assert_ne!(f.disk().name, "Original");
}

#[test]
fn begin_run_saves_pending_user_edits_before_its_checkpoint() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("User typing"), Some("typing".into()), Expect::default()).unwrap();
    assert_eq!(f.disk().name, "Original");
    s.begin_run("AI".into()).unwrap();
    // A crash now must not lose the user's edit when the user keeps the file.
    assert_eq!(f.disk().name, "User typing");
}

#[test]
fn only_the_run_owner_postpones_idle_auto_keep() {
    let f = Fixture::new();
    let timeout = Duration::from_millis(300);
    let s = ProjectSession::open_with_idle_timeout(&f.0, Mode::Write, timeout, None).unwrap();
    let run = s.begin_run("abandoned".into()).unwrap().run_id;
    apply(&s, &run, "Agent");
    // The UI keeps reading the project and the user keeps trying to edit.
    let began = Instant::now();
    while s.state().unwrap().open_run.is_some() {
        assert!(began.elapsed() < timeout * 5, "UI activity kept the abandoned run open");
        s.view().unwrap();
        s.stamp();
        let _ = s.edit(rename("User"), None, Expect::default());
        let _ = s.apply_edits("someone-else", &new_id(), rename("Other"), Expect::default());
        s.touch_run(None, |_| false).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    let run = s.begin_run("active".into()).unwrap().run_id;
    let began = Instant::now();
    while began.elapsed() < timeout * 3 {
        s.touch_run(None, |id| id == run).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(s.state().unwrap().open_run.map(|r| r.run_id), Some(run.clone()));
    apply(&s, &run, "Still open");
}

#[test]
fn idle_timeout_and_disconnect_keep_edits() {
    let f = Fixture::new();
    let s = ProjectSession::open_with_idle_timeout(&f.0, Mode::Write, Duration::from_millis(30), None).unwrap();
    let r = s.begin_run("a".into()).unwrap();
    apply(&s, &r.run_id, "Changed");
    // Observe disk without touching the session: the background timer must do the work.
    let deadline = Instant::now() + Duration::from_secs(2);
    while storage::sidecar(&f.0, ".checkpoint.json").exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(s.state().unwrap().open_run.is_none());
    s.undo_run(&r.run_id).unwrap();
    let r = s.begin_run("b".into()).unwrap();
    apply(&s, &r.run_id, "Disconnected");
    s.disconnect().unwrap();
    s.undo_run(&r.run_id).unwrap();
    assert_eq!(f.disk().name, "Original");
}

#[test]
fn leftover_checkpoint_is_reported_and_not_overwritten_and_epoch_changes() {
    let f = Fixture::new();
    let s = f.open();
    let epoch = s.state().unwrap().stamp.session_epoch;
    drop(s);
    let path = storage::sidecar(&f.0, ".checkpoint.json");
    fs::write(&path, b"crash checkpoint").unwrap();
    let s = f.open();
    assert_ne!(epoch, s.state().unwrap().stamp.session_epoch);
    assert_eq!(s.state().unwrap().recovery_checkpoint, Some(path.clone()));
    assert!(s.begin_run("a".into()).is_err());
    assert_eq!(fs::read(path).unwrap(), b"crash checkpoint");
}

fn asset() -> Asset {
    Asset {
        id: "a".into(),
        name: "a".into(),
        path: std::env::temp_dir().join("missing.mov").to_string_lossy().into(),
        kind: AssetKind::Video,
        duration_us: 10_000_000,
        width: 1080,
        height: 1920,
        fps: 30.0,
        has_audio: true,
        rotation: 0,
        mirror: false,
        credit: None,
        part: None,
        empty_shot: false,
        speech: None,
    }
}
fn media_clip() -> Clip {
    Clip::new(
        "c".into(),
        0,
        5_000_000,
        ClipContent::Media {
            asset_id: "a".into(),
            source_in_us: 0,
            speed: 1.0,
            keep_pitch: false,
            volume: 1.0,
            transform: Transform::default(),
            adjust: Adjust::default(),
            fade_in_us: 0,
            fade_out_us: 0,
            clean_voice: false,
            dereverb: 0.0,
            normalize: false,
            leveler: 0.0,
            voice_effect: Default::default(),
            equalizer: Default::default(),
            room: Default::default(),
            shape: None,
            duck_db: 0.0,
            mono: Default::default(),
            background: Default::default(),
            eye_contact: false,
            stabilize: Default::default(),
            enhance: false,
            chroma_key: Default::default(),
            cutout: Default::default(),
            stem: Default::default(),
            log: Default::default(),
            lut: Default::default(),
            reverse: false,
            ramp: Vec::new(),
        },
    )
}
#[test]
fn validates_references_overlaps_source_ranges_and_unique_ids() {
    let mut p = Project::new("test");
    p.assets.push(asset());
    p.tracks[0].clips.push(media_clip());
    validate(&p).unwrap();
    let mut bad = p.clone();
    bad.assets.clear();
    assert!(validate(&bad).is_err());
    let mut bad = p.clone();
    let mut clip = media_clip();
    clip.id = "other".into();
    bad.tracks[0].clips.push(clip);
    assert!(validate(&bad).is_err());
    let mut bad = p.clone();
    bad.tracks[0].clips[0].duration_us = 11_000_000;
    assert!(validate(&bad).is_err());
    let mut bad = p.clone();
    bad.assets.push(asset());
    assert!(validate(&bad).is_err());
    let mut bad = p.clone();
    bad.tracks[0].clips[0].start_us = 10;
    assert!(validate(&bad).is_err());
    let mut bad = p.clone();
    if let ClipContent::Media { speed, .. } = &mut bad.tracks[0].clips[0].content {
        *speed = f32::NAN;
    }
    assert!(validate(&bad).is_err());
}

/// Speed 0 is a freeze frame only for a silent video on a video track holding a frame the file has; any other
/// clip at speed 0 or below 0.1x would divide by its speed or play sound frozen in place.
#[test]
fn speed_zero_is_valid_only_as_a_silent_freeze_frame_of_a_video() {
    let freeze = |volume: f32, source_in: i64, kind: AssetKind, track: TrackKind, speed: f32| {
        let mut p = Project::new("test");
        p.assets.push(Asset { kind, ..asset() });
        p.tracks[0].kind = track;
        p.tracks[0].clips.push(media_clip());
        if let ClipContent::Media { speed: s, volume: v, source_in_us, .. } = &mut p.tracks[0].clips[0].content {
            (*s, *v, *source_in_us) = (speed, volume, source_in);
        }
        validate(&p)
    };
    use TrackKind::{Audio, Video};
    freeze(0.0, 9_999_999, AssetKind::Video, Video, 0.0).unwrap();
    for (volume, source_in, kind, track, speed) in [
        (1.0, 0, AssetKind::Video, Video, 0.0),
        (0.0, 10_000_000, AssetKind::Video, Video, 0.0),
        (0.0, 0, AssetKind::Image, Video, 0.0),
        (0.0, 0, AssetKind::Video, Audio, 0.0),
        (0.0, 0, AssetKind::Video, Video, 0.05),
        (0.0, 0, AssetKind::Video, Video, -1.0),
    ] {
        assert!(
            freeze(volume, source_in, kind, track, speed).is_err(),
            "{volume} {source_in} {kind:?} {track:?} {speed}"
        );
    }
    // Frozen at the start of a clip that pops in, the still is the invisible picture it shows there.
    let mut p = Project::new("test");
    p.assets.push(asset());
    let mut popping = media_clip();
    popping.anim_in =
        Some(nuzky_engine::model::Animation { kind: nuzky_engine::model::AnimationKind::Pop, duration_us: 400_000 });
    p.tracks[0].clips.push(popping);
    p.apply(EditCmd::FreezeFrame { clip_id: "c".into(), at_us: 0, duration_us: None }).unwrap();
    validate(&p).unwrap();
}

#[test]
fn checkpoint_cleanup_failure_leaves_discard_consistent_and_retryable() {
    let f = Fixture::new();
    let s = f.open();
    let run = s.begin_run("test".into()).unwrap().run_id;
    apply(&s, &run, "Changed");
    let checkpoint = storage::sidecar(&f.0, ".checkpoint.json");
    let saved = fs::read(&checkpoint).unwrap();
    fs::remove_file(&checkpoint).unwrap();
    fs::create_dir(&checkpoint).unwrap();
    assert!(s.end_run(&run, EndAction::Discard).is_err());
    assert_eq!(s.state().unwrap().project, f.disk());
    assert_eq!(f.disk().name, "Original");
    fs::remove_dir(&checkpoint).unwrap();
    fs::write(&checkpoint, saved).unwrap();
    s.end_run(&run, EndAction::Discard).unwrap();
    assert_eq!(f.disk().name, "Original");
}

#[test]
fn extreme_times_cannot_poison_session_or_partially_commit() {
    let f = Fixture::new();
    let s = f.open();
    let run = s.begin_run("overflow".into()).unwrap();
    let mut huge = asset();
    huge.duration_us = i64::MAX;
    let result = s.apply_edits(
        &run.run_id,
        "overflow",
        vec![
            EditCmd::AddAssets { assets: vec![huge] },
            EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None },
            EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None },
        ],
        Expect::default(),
    );
    assert!(result.is_err());
    assert_eq!(s.state().unwrap().project, f.disk());
    assert_eq!(s.state().unwrap().stamp.revision, run.stamp.revision);
    apply(&s, &run.run_id, "Still usable");
    assert_eq!(f.disk().name, "Still usable");
}

#[test]
fn readonly_sessions_take_no_lock_and_reload_writer_changes() {
    let f = Fixture::new();
    let reader = ProjectSession::open(&f.0, Mode::ReadOnly, None).unwrap();
    let writer = f.open();
    let second_reader = ProjectSession::open(&f.0, Mode::ReadOnly, None).unwrap();
    let run = writer.begin_run("writer".into()).unwrap();
    apply(&writer, &run.run_id, "Written");
    assert_eq!(reader.state().unwrap().project, writer.state().unwrap().project);
    assert_eq!(second_reader.state().unwrap().project, f.disk());
    assert_eq!(reader.state().unwrap().stamp.revision, 1);
    assert_eq!(reader.state().unwrap().stamp.revision, 1);
}

fn checkpoint(f: &Fixture, project: &Project) -> PathBuf {
    let path = storage::sidecar(&f.0, ".checkpoint.json");
    storage::save(&path, &serde_json::json!({"project": project})).unwrap();
    path
}

#[test]
fn recovery_keep_preserves_file_and_restore_validates_and_saves() {
    for action in [RecoveryAction::Keep, RecoveryAction::Restore] {
        let f = Fixture::new();
        let path = checkpoint(&f, &Project::new("Before"));
        let bytes = fs::read(&f.0).unwrap();
        let s = f.open();
        assert!(s.begin_run("blocked".into()).is_err());
        let stamp = s.resolve_recovery(action).unwrap();
        match action {
            RecoveryAction::Keep => {
                assert_eq!(fs::read(&f.0).unwrap(), bytes);
                assert_eq!(stamp.revision, 0);
            }
            RecoveryAction::Restore => {
                assert_eq!(f.disk().name, "Before");
                assert_eq!(stamp.revision, 1);
            }
        }
        assert_eq!(s.state().unwrap().project, f.disk());
        assert!(s.state().unwrap().recovery_checkpoint.is_none());
        assert!(!path.exists());
        assert!(s.begin_run("unblocked".into()).is_ok());
    }
}

#[test]
fn recovery_refuses_readonly_open_run_missing_and_invalid_checkpoint() {
    let f = Fixture::new();
    let mut invalid = Project::new("Invalid");
    invalid.canvas.fps = 0;
    let path = checkpoint(&f, &invalid);
    let s = ProjectSession::open(&f.0, Mode::ReadOnly, None).unwrap();
    for action in [RecoveryAction::Keep, RecoveryAction::Restore] {
        assert!(s.resolve_recovery(action).unwrap_err().to_string().contains("READ_ONLY"));
    }
    drop(s);
    let s = f.open();
    assert!(s.resolve_recovery(RecoveryAction::Restore).unwrap_err().to_string().contains("INVALID_PROJECT"));
    fs::write(&path, b"broken json").unwrap();
    assert!(s.resolve_recovery(RecoveryAction::Restore).is_err());
    assert_eq!(f.disk().name, "Original");
    assert_eq!(s.state().unwrap().stamp.revision, 0);
    assert!(path.exists());
    s.resolve_recovery(RecoveryAction::Keep).unwrap();
    for action in [RecoveryAction::Keep, RecoveryAction::Restore] {
        assert!(s.resolve_recovery(action).unwrap_err().to_string().contains("NO_RECOVERY"));
    }
    s.begin_run("open".into()).unwrap();
    for action in [RecoveryAction::Keep, RecoveryAction::Restore] {
        assert!(s.resolve_recovery(action).unwrap_err().to_string().contains("RUN_BUSY"));
    }
}

#[test]
fn add_short_video_validates_one_frame_source_overrun() {
    let mut a = asset();
    a.duration_us = 10_000;
    let mut project = Project::new("Short video");
    project.canvas.fps = 30;
    let mut editor = Editor::new(project);
    editor
        .apply_batch(
            vec![
                EditCmd::AddAssets { assets: vec![a] },
                EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None },
            ],
            None,
        )
        .unwrap();
    assert_eq!(editor.project.tracks[0].clips[0].duration_us, 33_334);
    validate(&editor.project).unwrap();
    editor.project.tracks[0].clips[0].duration_us = 43_335;
    assert!(validate(&editor.project).is_err());
}

#[test]
fn user_run_user_share_history_and_redo_restores_whole_run() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("User before"), Some("typing".into()), Expect::default()).unwrap();
    let run = s.begin_run("AI".into()).unwrap().run_id;
    apply(&s, &run, "AI first");
    apply(&s, &run, "AI last");
    s.end_run(&run, EndAction::Keep).unwrap();
    s.edit(rename("User after"), Some("typing".into()), Expect::default()).unwrap();
    assert!(s.undo_run(&run).is_err());
    for expected in ["AI last", "User before", "Original"] {
        s.undo().unwrap();
        assert_eq!(s.state().unwrap().project.name, expected);
    }
    s.redo().unwrap();
    s.redo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "AI last");
    assert_eq!(s.state().unwrap().undo_run_id, Some(run.clone()));
    s.undo_run(&run).unwrap();
    assert_eq!(f.disk().name, "User before");
    s.redo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "AI last");
    s.redo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "User after");
}

/// As when an agent makes a rough cut, which is a run by itself, and then corrects a caption in another.
#[test]
fn all_the_runs_for_one_message_are_one_undo_step() {
    let f = Fixture::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    s.edit(rename("User"), None, Expect::default()).unwrap();
    let run = |label: &str, names: &[&str]| {
        let run = s.begin_panel_run(label.into(), None, "chat").unwrap().run_id;
        names.iter().for_each(|name| apply(&s, &run, name));
        s.end_run(&run, EndAction::Keep).unwrap();
        run
    };
    let name = || s.state().unwrap().project.name;
    s.new_message();
    let cut = run("Rough cut", &["Cut", "Captioned"]);
    let looked = run("Look", &[]);
    let fixed = run("Capitalise caption", &["Fixed"]);
    let steps: Vec<_> = rx
        .try_iter()
        .filter_map(|e| if let SessionEvent::RunSummary { run_id, step, .. } = e { Some((run_id, step)) } else { None })
        .collect();
    assert_eq!(steps, [(cut.clone(), cut.clone()), (looked.clone(), looked), (fixed.clone(), cut.clone())]);
    // A recap of the first shows all of the step; of the second, what that one did.
    let names = |run: &str| s.run_pair(run).map(|(before, after)| (before.name, after.name)).unwrap();
    assert_eq!(names(&cut), ("User".into(), "Fixed".into()));
    assert_eq!(names(&fixed), ("Captioned".into(), "Fixed".into()));
    s.undo().unwrap();
    assert_eq!(name(), "User");
    s.redo().unwrap();
    assert_eq!(name(), "Fixed");

    // The agent can still take back only its last run, and what it makes instead joins the rest again.
    assert_eq!(s.state().unwrap().undo_run_id, Some(fixed.clone()));
    assert!(s.undo_run(&cut).unwrap_err().to_string().contains("UNDO_UNAVAILABLE"));
    s.undo_run(&fixed).unwrap();
    assert_eq!(name(), "Captioned");
    // The first run's card then tells of what stays.
    let summary = || {
        rx.try_iter()
            .filter_map(|e| {
                if let SessionEvent::RunSummary { step, changed, .. } = e { Some((step, changed)) } else { None }
            })
            .last()
    };
    assert_eq!(summary(), Some((cut.clone(), true)));
    assert_eq!(names(&cut), ("User".into(), "Captioned".into()));
    // A discarded run left nothing to undo, so its card offers none, and the first run's Undo stays.
    let discarded = s.begin_panel_run("Try".into(), None, "chat").unwrap().run_id;
    apply(&s, &discarded, "Tried");
    s.end_run(&discarded, EndAction::Discard).unwrap();
    assert_eq!(name(), "Captioned");
    assert_eq!(summary(), Some((discarded, false)));
    assert_eq!(s.next_run(false), Some(cut.clone()));
    run("Fix again", &["Fixed again"]);
    assert_eq!(names(&cut), ("User".into(), "Fixed again".into()));
    s.undo_answer(&cut).unwrap();
    assert_eq!(name(), "User");
    s.redo().unwrap();

    // The user's next message is another step, and so is what follows an edit of their own.
    s.new_message();
    run("Zoom", &["Zoomed"]);
    s.edit(rename("User between"), None, Expect::default()).unwrap();
    run("Music", &["Music added"]);
    for expected in ["User between", "Zoomed", "Fixed again", "User", "Original"] {
        s.undo().unwrap();
        assert_eq!(name(), expected);
    }
}

#[test]
fn discard_preserves_user_history_and_has_no_redo() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("User"), None, Expect::default()).unwrap();
    let run = s.begin_run("AI".into()).unwrap().run_id;
    apply(&s, &run, "AI");
    s.end_run(&run, EndAction::Discard).unwrap();
    assert_eq!(f.disk(), s.state().unwrap().project);
    let revision = s.state().unwrap().stamp.revision;
    assert_eq!(s.redo().unwrap().revision, revision);
    assert_eq!(s.state().unwrap().project.name, "User");
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "Original");
}

#[test]
fn active_run_blocks_user_edits_undo_redo_and_stop_revokes_late_calls() {
    let f = Fixture::new();
    let s = f.open();
    let run = s.begin_run("AI".into()).unwrap().run_id;
    assert!(s.edit(rename("Bad"), None, Expect::default()).unwrap_err().to_string().contains("RUN_ACTIVE"));
    assert!(s.undo().unwrap_err().to_string().contains("RUN_ACTIVE"));
    assert!(s.redo().unwrap_err().to_string().contains("RUN_ACTIVE"));
    apply(&s, &run, "AI");
    s.stop_run().unwrap();
    assert_eq!(f.disk(), s.state().unwrap().project);
    let next = s.begin_run("Next".into()).unwrap().run_id;
    assert!(
        s.apply_edits(&run, "late", rename("Bad"), Expect::default()).unwrap_err().to_string().contains("RUN_STOPPED")
    );
    s.end_run(&next, EndAction::Keep).unwrap();
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "Original");
}

#[test]
fn speech_expectation_allows_caption_restyle_but_rejects_moved_speech() {
    let f = Fixture::new();
    let mut project = f.disk();
    project.assets.push(asset());
    project.tracks[0].clips.push(media_clip());
    storage::save(&f.0, &project).unwrap();
    let s = f.open();
    let key = s.state().unwrap().speech_layout_key;
    let caption: EditCmd = serde_json::from_value(serde_json::json!({
        "type": "addText", "startUs": 0, "text": "Caption",
        "style": {"fontSize": 64, "color": "#ffffff", "bold": false, "strokeWidth": 0, "strokeColor": "#000000"}
    }))
    .unwrap();
    let id = s.edit(vec![caption], None, Expect::default()).unwrap().outcome.created[0].clone();
    let restyle = serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": id,
        "style": {"fontSize": 80, "color": "#ffffff", "bold": true, "strokeWidth": 0, "strokeColor": "#000000"}
    }))
    .unwrap();
    s.edit(vec![restyle], None, Expect { revision: None, speech_layout_key: Some(key.clone()), ..Expect::default() })
        .unwrap();
    let run = s.begin_run("speech".into()).unwrap().run_id;
    s.apply_edits(
        &run,
        "caption",
        rename("Unrelated"),
        Expect { revision: None, speech_layout_key: Some(key.clone()), ..Expect::default() },
    )
    .unwrap();
    let speed = serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": "c", "speed": 2})).unwrap();
    s.apply_edits(
        &run,
        "speed",
        vec![speed],
        Expect { revision: None, speech_layout_key: Some(key.clone()), ..Expect::default() },
    )
    .unwrap();
    assert!(
        s.apply_edits(
            &run,
            "stale",
            rename("Bad"),
            Expect { revision: None, speech_layout_key: Some(key.clone()), ..Expect::default() }
        )
        .unwrap_err()
        .to_string()
        .contains("SPEECH_CHANGED")
    );
    s.end_run(&run, EndAction::Keep).unwrap();
    assert!(
        s.edit(rename("Bad"), None, Expect { revision: None, speech_layout_key: Some(key), ..Expect::default() })
            .unwrap_err()
            .to_string()
            .contains("SPEECH_CHANGED")
    );
}

#[test]
fn user_validation_failure_preserves_history_redo_revision_and_coalescing() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("First"), Some("typing".into()), Expect::default()).unwrap();
    let before = s.state().unwrap();
    let mut bad = asset();
    bad.duration_us = -1;
    let invalid = vec![EditCmd::AddAssets { assets: vec![bad] }];
    assert!(s.edit(invalid.clone(), None, Expect::default()).is_err());
    assert_eq!(s.state().unwrap().project, before.project);
    assert_eq!(s.state().unwrap().stamp.revision, before.stamp.revision);
    s.edit(rename("Second"), Some("typing".into()), Expect::default()).unwrap();
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "Original");
    assert!(s.edit(invalid, None, Expect::default()).is_err());
    s.redo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "Second");
}

#[test]
fn user_autosave_debounces_and_events_follow_commits_with_origins() {
    use std::sync::mpsc;
    let f = Fixture::new();
    let (tx, rx) = mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    s.edit(rename("User first"), Some("typing".into()), Expect::default()).unwrap();
    s.edit(rename("User last"), Some("typing".into()), Expect::default()).unwrap();
    assert_eq!(f.disk().name, "Original");
    for revision in [1, 2] {
        assert!(
            matches!(rx.recv_timeout(Duration::from_secs(2)).unwrap(), SessionEvent::Changed { revision: r, origin: Origin::User } if r == revision)
        );
    }
    assert!(matches!(
        rx.recv_timeout(SAVE_DEBOUNCE + Duration::from_secs(2)).unwrap(),
        SessionEvent::Saved { revision: 2, error: None }
    ));
    assert_eq!(f.disk(), s.state().unwrap().project);
    let run = s.begin_run("AI".into()).unwrap().run_id;
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Saved { revision: 2, error: None }));
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Run(Some(info)) if info.run_id == run && info.label == "AI"));
    apply(&s, &run, "AI");
    assert!(
        matches!(rx.recv().unwrap(), SessionEvent::Changed { revision: 3, origin: Origin::Run { run_id, label } } if run_id == run && label == "AI")
    );
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Saved { revision: 3, error: None }));
    assert_eq!(f.disk(), s.state().unwrap().project);
    s.end_run(&run, EndAction::Keep).unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Saved { revision: 3, error: None }));
    // What the run changed comes just before the run ends, so the UI can show it with the run.
    assert!(
        matches!(rx.recv().unwrap(), SessionEvent::RunSummary { run_id, changes, step, changed: true } if run_id == run && step == run && !changes.is_empty())
    );
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Run(None)));
    s.undo_run(&run).unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Changed { revision: 4, origin: Origin::Undo }));
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Saved { revision: 4, error: None }));
    s.redo().unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Changed { revision: 5, origin: Origin::Redo }));
}

#[test]
fn autosave_failure_emits_error_and_next_change_retries() {
    let f = Fixture::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    fs::remove_file(&f.0).unwrap();
    fs::create_dir(&f.0).unwrap();
    s.edit(rename("First"), None, Expect::default()).unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Changed { .. }));
    assert!(matches!(
        rx.recv_timeout(SAVE_DEBOUNCE + Duration::from_secs(2)).unwrap(),
        SessionEvent::Saved { revision: 1, error: Some(_) }
    ));
    fs::remove_dir(&f.0).unwrap();
    s.edit(rename("Second"), None, Expect::default()).unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Changed { .. }));
    assert!(matches!(
        rx.recv_timeout(SAVE_DEBOUNCE + Duration::from_secs(2)).unwrap(),
        SessionEvent::Saved { revision: 2, error: None }
    ));
    assert_eq!(f.disk(), s.state().unwrap().project);
}

#[test]
fn a_failed_autosave_is_tried_again_without_another_edit() {
    let f = Fixture::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    fs::remove_file(&f.0).unwrap();
    fs::create_dir(&f.0).unwrap();
    s.edit(rename("First"), None, Expect::default()).unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Changed { .. }));
    let failed = rx.recv_timeout(SAVE_DEBOUNCE + Duration::from_secs(2)).unwrap();
    assert!(matches!(failed, SessionEvent::Saved { revision: 1, error: Some(_) }));
    fs::remove_dir(&f.0).unwrap();
    let saved = rx.recv_timeout(SAVE_RETRY + Duration::from_secs(2)).unwrap();
    assert!(matches!(saved, SessionEvent::Saved { revision: 1, error: None }));
    assert_eq!(f.disk(), s.state().unwrap().project);
}

#[test]
fn failed_run_flush_retries_created_clip_without_duplicates() {
    let f = Fixture::new();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    let run = s.begin_run("retry".into()).unwrap().run_id;
    let edits = vec![
        EditCmd::AddAssets { assets: vec![asset()] },
        EditCmd::AddClip { asset_id: "a".into(), start_us: None, track_id: None },
    ];
    fs::remove_file(&f.0).unwrap();
    fs::create_dir(&f.0).unwrap();
    assert!(s.apply_edits(&run, "clip", edits.clone(), Expect::default()).is_err());
    let committed = s.state().unwrap();
    assert_eq!(committed.project.tracks[0].clips.len(), 1);
    assert_eq!(committed.stamp.revision, 1);
    assert!(rx.try_iter().any(|event| matches!(event, SessionEvent::Saved { revision: 1, error: Some(_) })));
    fs::remove_dir(&f.0).unwrap();
    let result = s.apply_edits(&run, "clip", edits, Expect::default()).unwrap();
    assert_eq!(result.outcome.created, vec![committed.project.tracks[0].clips[0].id.clone()]);
    assert_eq!(result.stamp.revision, 1);
    assert_eq!(f.disk(), committed.project);
    assert_eq!(s.state().unwrap().project, committed.project);
}

#[test]
fn failed_discard_blocks_more_batches_and_retry_cannot_change_its_action() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("User"), None, Expect::default()).unwrap();
    let run = s.begin_run("discard".into()).unwrap().run_id;
    apply(&s, &run, "AI");
    fs::remove_file(&f.0).unwrap();
    fs::create_dir(&f.0).unwrap();
    assert!(s.end_run(&run, EndAction::Discard).is_err());
    assert_eq!(s.state().unwrap().project.name, "User");
    assert!(
        s.apply_edits(&run, "late", rename("Bad"), Expect::default()).unwrap_err().to_string().contains("RUN_ENDING")
    );
    fs::remove_dir(&f.0).unwrap();
    s.end_run(&run, EndAction::Keep).unwrap();
    assert_eq!(f.disk().name, "User");
    s.redo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "User");
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "Original");
}

#[test]
fn stale_user_revision_and_reserved_run_key_do_not_commit() {
    let f = Fixture::new();
    let s = f.open();
    assert!(
        s.edit(rename("Bad"), None, Expect { revision: Some(1), speech_layout_key: None, ..Expect::default() })
            .unwrap_err()
            .to_string()
            .contains("STALE_REVISION")
    );
    assert!(
        s.edit(rename("Bad"), Some("run:spoof".into()), Expect::default())
            .unwrap_err()
            .to_string()
            .contains("INVALID_REQUEST")
    );
    assert_eq!(s.state().unwrap().stamp.revision, 0);
    assert_eq!(s.state().unwrap().project, f.disk());
}

#[test]
fn recovery_restore_is_undoable_and_emits_recovery_before_saved() {
    let f = Fixture::new();
    checkpoint(&f, &Project::new("Before run"));
    let original = f.disk();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    assert!(s.edit(rename("Bad"), None, Expect::default()).unwrap_err().to_string().contains("RECOVERY_PENDING"));
    s.resolve_recovery(RecoveryAction::Restore).unwrap();
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Changed { revision: 1, origin: Origin::Recovery }));
    assert!(matches!(rx.recv().unwrap(), SessionEvent::Saved { revision: 1, error: None }));
    assert_eq!(f.disk(), s.state().unwrap().project);
    assert_eq!(f.disk().name, "Before run");
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().project, original);
    s.redo().unwrap();
    assert_eq!(s.state().unwrap().project.name, "Before run");
}

#[test]
fn recovery_save_retry_preserves_one_undo_step_and_checkpoint() {
    let f = Fixture::new();
    let original = f.disk();
    let mut restored = Project::new("Before run");
    restored.assets.push(asset());
    restored.tracks[0].clips.push(media_clip());
    let checkpoint_path = checkpoint(&f, &restored);
    let s = f.open();
    fs::remove_file(&f.0).unwrap();
    fs::create_dir(&f.0).unwrap();
    assert!(s.resolve_recovery(RecoveryAction::Restore).unwrap_err().to_string().contains("SAVE_FAILED"));
    assert_eq!(s.state().unwrap().project, restored);
    assert_eq!(s.state().unwrap().stamp.revision, 1);
    assert!(checkpoint_path.exists());
    assert!(s.undo().unwrap_err().to_string().contains("RECOVERY_PENDING"));
    fs::remove_dir(&f.0).unwrap();
    assert_eq!(s.resolve_recovery(RecoveryAction::Restore).unwrap().revision, 1);
    assert!(!checkpoint_path.exists());
    assert_eq!(f.disk(), restored);
    assert_eq!(s.undo().unwrap().revision, 2);
    assert_eq!(s.state().unwrap().project, original);
    assert_eq!(s.undo().unwrap().revision, 2);
    assert_eq!(s.redo().unwrap().revision, 3);
    assert_eq!(s.state().unwrap().project, restored);
}

fn labels(s: &ProjectSession) -> Vec<String> {
    s.list_history(MAX_VERSIONS).unwrap().versions.into_iter().map(|v| v.label).collect()
}

#[test]
fn versions_follow_steps_and_runs_and_survive_a_torn_file() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("Typed"), None, Expect::default()).unwrap();
    // One typing burst is one undo step, so one version.
    for name in ["B", "Bu", "Burst"] {
        s.edit(rename(name), Some("typing".into()), Expect::default()).unwrap();
    }
    // The next gesture ends it, so it stays a version of its own.
    for name in ["Dragged", "Dragged on"] {
        s.edit(rename(name), Some("drag".into()), Expect::default()).unwrap();
        // Reading in the middle of the drag shows it first, without splitting it into versions.
        let list = s.list_history(10).unwrap();
        assert_eq!((list.versions[0].label.as_str(), list.versions.len()), ("Rename project", 4));
        assert_eq!(list.versions[0].hash, list.current_hash);
    }
    let run = s.begin_run("Tighten".into()).unwrap().run_id;
    apply(&s, &run, "Run 1");
    apply(&s, &run, "Run 2");
    assert_eq!(s.list_history(10).unwrap().versions.len(), 4, "an open run is a version only once it ends");
    s.end_run(&run, EndAction::Keep).unwrap();
    let discarded = s.begin_run("Thrown away".into()).unwrap().run_id;
    apply(&s, &discarded, "Never kept");
    s.end_run(&discarded, EndAction::Discard).unwrap();
    s.undo().unwrap();
    assert_eq!(labels(&s), ["Undo", "Tighten", "Rename project", "Rename project", "Rename project", "Opened"]);
    let list = s.list_history(10).unwrap();
    assert_eq!(list.versions[1].run_id.as_deref(), Some(run.as_str()));
    assert_eq!(list.current_hash, list.versions[0].hash);
    assert_eq!(list.versions[0].hash, list.versions[2].hash, "the undo is back at the drag");
    drop(s);

    let file = storage::sidecar(&f.0, HISTORY_SUFFIX);
    let mut torn = fs::read_to_string(&file).unwrap();
    torn.push_str("{\"index\":9,\"hash\":\"ab");
    fs::write(&file, torn).unwrap();
    let s = f.open();
    assert_eq!(labels(&s), ["Undo", "Tighten", "Rename project", "Rename project", "Rename project", "Opened"]);
    s.edit(rename("After"), None, Expect::default()).unwrap();
    drop(s);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.lines().all(|line| serde_json::from_str::<Value>(line).is_ok()), "the torn line was replaced");
    assert_eq!(labels(&f.open())[..2], ["Rename project", "Undo"]);
}

#[test]
fn versions_stay_bounded_and_a_tampered_one_is_refused() {
    let f = Fixture::new();
    let s = f.open();
    for i in 0..MAX_VERSIONS + 30 {
        s.edit(rename(&format!("Name {i}")), None, Expect::default()).unwrap();
    }
    let list = s.list_history(MAX_VERSIONS).unwrap();
    assert_eq!((list.versions.len(), list.older), (MAX_VERSIONS, 0));
    assert_eq!(list.versions[0].index, MAX_VERSIONS as u64 + 30, "indices stay as older versions go");
    let oldest = list.versions.last().unwrap().index;
    assert!(s.undo_to(Target::Index(oldest - 1)).unwrap_err().to_string().starts_with("UNKNOWN_VERSION"));
    drop(s);
    let file = storage::sidecar(&f.0, HISTORY_SUFFIX);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.lines().count() <= 2 * MAX_VERSIONS, "the file is written again once it holds twice what is kept");
    let s = f.open();
    assert_eq!(s.list_history(MAX_VERSIONS).unwrap().versions.len(), MAX_VERSIONS);
    drop(s);

    // A version whose project was changed in the file no longer matches its hash, so it is dropped.
    fs::write(&file, text.replace("\"name\":\"Name 100\"", "\"name\":\"Forged\"")).unwrap();
    let s = f.open();
    let error = s.undo_to(Target::Index(101)).unwrap_err().to_string();
    assert!(error.starts_with("UNKNOWN_VERSION"), "{error}");
    assert_eq!(s.state().unwrap().project.name, format!("Name {}", MAX_VERSIONS + 29));
    // The same project made again is a sound version of its own.
    s.edit(rename("Name 100"), None, Expect::default()).unwrap();
    s.undo_to(Target::Index(102)).unwrap();
    assert_eq!(s.state().unwrap().project.name, "Name 101");
    s.undo_to(Target::Index(MAX_VERSIONS as u64 + 31)).unwrap();
    assert_eq!(s.state().unwrap().project.name, "Name 100");
}

#[test]
fn media_in_a_data_folder_that_moved_is_found_and_other_media_stays() {
    let root = std::env::temp_dir().join(format!("nuzky-moved-{}", new_id()));
    let data = root.join("new/Documents/nuzky");
    fs::create_dir_all(data.join("media")).unwrap();
    fs::write(data.join("media/a.mov"), "a").unwrap();
    let here = format!("{}/", data.display());
    let project = |path: String| {
        let mut project = Project::new("Trip");
        project.assets.push(Asset { path, ..asset() });
        project
    };
    let before = format!("{}/old/Documents/nuzky/", root.display());
    let moved = |path: String| store::moved_into(&project(path), &data);
    assert_eq!(moved(format!("{before}media/a.mov")), Some((before.clone(), here.clone())));
    assert_eq!(moved(format!("{before}media/gone.mov")), None, "it is not in the folder now either");
    assert_eq!(moved(format!("{here}media/a.mov")), None);
    assert_eq!(moved("/elsewhere/a.mov".into()), None);
    fs::remove_dir_all(root).unwrap();
}

/// The first save event with `revision` (or any, with None), and its error.
fn saved(rx: &std::sync::mpsc::Receiver<SessionEvent>, revision: Option<u64>) -> Option<String> {
    loop {
        if let SessionEvent::Saved { revision: at, error } =
            rx.recv_timeout(SAVE_DEBOUNCE + Duration::from_secs(2)).unwrap()
            && revision.is_none_or(|r| r == at)
        {
            return error;
        }
    }
}

#[test]
fn versions_that_cannot_be_written_show_as_not_saved_until_they_are() {
    let f = Fixture::new();
    let file = storage::sidecar(&f.0, HISTORY_SUFFIX);
    fs::create_dir(&file).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let s = ProjectSession::open(&f.0, Mode::Write, Some(tx)).unwrap();
    let error = saved(&rx, None).unwrap();
    assert!(error.contains("saving versions"), "{error}");
    s.edit(rename("First"), None, Expect::default()).unwrap();
    assert!(saved(&rx, Some(1)).is_some(), "the project is on disk, but its versions are not");
    fs::remove_dir(&file).unwrap();
    s.edit(rename("Second"), None, Expect::default()).unwrap();
    assert_eq!(saved(&rx, Some(2)), None);
    drop(s);
    assert_eq!(labels(&f.open()), ["Rename project", "Rename project", "Opened"], "nothing kept in memory was lost");
}

#[cfg(unix)]
#[test]
fn a_linked_versions_file_is_replaced_not_followed() {
    let f = Fixture::new();
    let file = storage::sidecar(&f.0, HISTORY_SUFFIX);
    drop(f.open());
    // Someone else's project folder: its versions file links to the versions of another project.
    let other = f.0.with_file_name("other.nuzky.history.jsonl");
    fs::rename(&file, &other).unwrap();
    std::os::unix::fs::symlink(&other, &file).unwrap();
    let before = fs::read(&other).unwrap();
    let s = f.open();
    s.edit(rename("Mine"), None, Expect::default()).unwrap();
    drop(s);
    assert_eq!(fs::read(&other).unwrap(), before);
    assert!(fs::symlink_metadata(&file).unwrap().is_file());
    assert_eq!(labels(&f.open()), ["Rename project", "Opened"]);
}

#[cfg(windows)]
#[test]
fn a_save_waits_for_another_program_holding_the_project_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    // Shared for reading only, as Python, many editors and file previews open a file: Windows then refuses to
    // replace it until that program lets go.
    const FILE_SHARE_READ: u32 = 1;
    let held = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&f.0).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        drop(held);
    });
    storage::save_waiting(&f.0, &Project::new("Saved")).unwrap();
    release.join().unwrap();
    assert_eq!(f.disk().name, "Saved");
}

#[test]
fn replace_newest_is_one_step_and_refuses_as_a_whole() {
    let f = Fixture::new();
    let s = f.open();
    let original = s.state().unwrap().project;
    s.edit(rename("Cut"), None, Expect::default()).unwrap();
    let at = |s: &ProjectSession| Expect {
        revision: Some(s.state().unwrap().stamp.revision),
        speech_layout_key: None,
        ..Expect::default()
    };

    // An agent's run opened after the UI read the project: nothing changes, the cut and its undo stay.
    let expect = at(&s);
    let run = s.begin_run("AI".into()).unwrap().run_id;
    let refused = s.replace_newest(&original, rename("Recut"), expect.clone()).unwrap_err();
    assert!(refused.to_string().contains("RUN_ACTIVE"), "{refused:#}");
    assert_eq!(s.state().unwrap().project.name, "Cut");
    assert_eq!(s.peek(false).unwrap().project, original);
    apply(&s, &run, "AI");
    s.end_run(&run, EndAction::Keep).unwrap();

    // The newest step is someone else's now.
    let moved = s.replace_newest(&original, rename("Recut"), expect).unwrap_err();
    assert!(moved.to_string().contains("STALE_REVISION"), "{moved:#}");
    s.undo().unwrap();
    s.undo().unwrap();
    s.redo().unwrap();
    let cut = s.state().unwrap();
    assert_eq!(cut.project.name, "Cut");
    let wrong_base = s.replace_newest(&cut.project, rename("Recut"), at(&s)).unwrap_err();
    assert!(wrong_base.to_string().contains("STALE_REVISION"), "{wrong_base:#}");
    let mut bad = asset();
    bad.duration_us = -1;
    assert!(s.replace_newest(&original, vec![EditCmd::AddAssets { assets: vec![bad] }], at(&s)).is_err());
    assert_eq!(s.state().unwrap().project, cut.project);
    assert_eq!(s.state().unwrap().stamp.revision, cut.stamp.revision);
    assert_eq!(s.peek(false).unwrap().project, original);

    s.replace_newest(&original, rename("Recut"), at(&s)).unwrap();
    assert_eq!(s.state().unwrap().project.name, "Recut");
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().project, original);
}

/// A project in format 0, which keeps its name as `title`, as the Nuzky `by` saved it.
fn format_0(name: &str, by: Option<&str>) -> String {
    let by = by.map(|by| format!(r#","savedBy":"{by}""#)).unwrap_or_default();
    format!(
        r##"{{"version":0,"title":"{name}","canvas":{{"width":1080,"height":1920,"fps":30,"background":"#000000"}},"assets":[],"tracks":[{{"id":"main","kind":"video","name":"Main","muted":false,"hidden":false,"clips":[]}}]{by}}}"##
    )
}

fn title_to_name(file: &mut serde_json::Map<String, Value>) -> Result<()> {
    let title = file.remove("title").context("no title")?;
    file.insert("name".into(), title);
    Ok(())
}

/// The step from format 0, which no Nuzky wrote: format 1 is the first. It stands in for the first real step.
const STEPS: &[Migration] = &[Migration { from: 0, run: title_to_name }];

fn open_old(path: &Path) -> Result<ProjectSession> {
    ProjectSession::open_migrating(path, Mode::Write, IDLE_TIMEOUT, None, STEPS)
}

fn backups(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".bak"))
        .collect();
    names.sort();
    names
}

#[test]
fn an_older_format_is_kept_beside_the_project_before_this_nuzky_saves_it_in_its_own() {
    use sha2::Digest;
    let f = Fixture::new();
    let old = format_0("Trip", Some("0.1.16"));
    fs::write(&f.0, &old).unwrap();
    // Its versions and an unfinished AI edit, in the same format.
    let before = format_0("Before", None);
    let hash: String = sha2::Sha256::digest(before.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let line = format!(r#"{{"index":0,"hash":"{hash}","label":"Rename project","at_ms":1,"project":{before}}}"#);
    fs::write(storage::sidecar(&f.0, HISTORY_SUFFIX), format!("{line}\n")).unwrap();
    fs::write(storage::sidecar(&f.0, ".checkpoint.json"), format!(r#"{{"project":{}}}"#, format_0("Checkpoint", None)))
        .unwrap();
    // Read-only, nothing is kept: nothing is saved.
    drop(ProjectSession::open(&f.0, Mode::ReadOnly, None).err());
    assert!(backups(&f.0).is_empty());

    let s = open_old(&f.0).unwrap();
    assert_eq!(backups(&f.0), ["project.nuzky.v0.1.16.bak"]);
    assert_eq!(fs::read_to_string(storage::sidecar(&f.0, ".v0.1.16.bak")).unwrap(), old);
    // Opening changes nothing on disk; in memory the project is in this Nuzky's format.
    assert_eq!(fs::read_to_string(&f.0).unwrap(), old);
    assert_eq!(s.state().unwrap().project.name, "Trip");

    s.resolve_recovery(RecoveryAction::Restore).unwrap();
    assert_eq!(f.disk().name, "Checkpoint");
    let saved: Value = serde_json::from_slice(&fs::read(&f.0).unwrap()).unwrap();
    assert_eq!((saved["version"].clone(), saved["savedBy"].clone()), (1.into(), format::NUZKY_VERSION.into()));
    let kept = s.list_history(10).unwrap().versions.into_iter().find(|v| v.index == 0).unwrap();
    assert!(s.undo_to(Target::Index(kept.index)).unwrap().changed);
    assert_eq!(f.disk().name, "Before");
    drop(s);

    // Now in this Nuzky's format, it needs no step and nothing more is kept.
    drop(open_old(&f.0).unwrap());
    assert_eq!(backups(&f.0).len(), 1);
    // The same file saved again by the Nuzky before keeps a backup of its own; none replaces another, and a file
    // that does not say which Nuzky saved it is named as Nuzky 0.1.15 and older saved it.
    fs::write(&f.0, format_0("Edited", Some("0.1.16"))).unwrap();
    drop(open_old(&f.0).unwrap());
    fs::write(&f.0, format_0("Edited again", None)).unwrap();
    drop(open_old(&f.0).unwrap());
    assert_eq!(
        backups(&f.0),
        ["project.nuzky.v0.1.15-or-older.bak", "project.nuzky.v0.1.16-2.bak", "project.nuzky.v0.1.16.bak"]
    );
    assert_eq!(fs::read_to_string(storage::sidecar(&f.0, ".v0.1.16.bak")).unwrap(), old);
    assert_eq!(
        fs::read_to_string(storage::sidecar(&f.0, ".v0.1.16-2.bak")).unwrap(),
        format_0("Edited", Some("0.1.16"))
    );
}

#[test]
fn a_project_a_newer_nuzky_saved_opens_only_to_read_and_stays_as_it_was() {
    let f = Fixture::new();
    let mut file = serde_json::to_value(format::Saved::new(&Project::new("From the future"))).unwrap();
    file["savedBy"] = "9.0.0".into();
    file["tracks"][0]["glow"] = 0.5.into();
    let bytes = serde_json::to_vec_pretty(&file).unwrap();
    fs::write(&f.0, &bytes).unwrap();

    let refused = ProjectSession::open(&f.0, Mode::Write, None).err().unwrap().to_string();
    assert!(refused.starts_with("NEWER_PROJECT: “From the future” was saved by Nuzky 9.0.0 with things"), "{refused}");
    let s = ProjectSession::open(&f.0, Mode::ReadOnly, None).unwrap();
    let state = s.state().unwrap();
    assert!(state.read_only && state.project.name == "From the future");
    assert!(s.edit(rename("Changed"), None, Expect::default()).unwrap_err().to_string().starts_with("READ_ONLY"));
    drop(s);
    // A newer format is refused the same way, even with nothing this Nuzky does not know.
    let mut newer = file.clone();
    newer["version"] = (nuzky_engine::model::PROJECT_VERSION + 1).into();
    newer["tracks"][0].as_object_mut().unwrap().remove("glow");
    fs::write(&f.0, serde_json::to_vec(&newer).unwrap()).unwrap();
    assert!(ProjectSession::open(&f.0, Mode::Write, None).err().unwrap().to_string().starts_with("NEWER_PROJECT:"));
    // One with a value past what this Nuzky allows cannot be opened at all, and only an older one's is damaged.
    for (saved_by, says) in [("9.0.0", "NEWER_FORMAT: “From the future”"), ("0.1.0", "INVALID_PROJECT:")] {
        let mut beyond = serde_json::to_value(format::Saved::new(&Project::new("From the future"))).unwrap();
        beyond["savedBy"] = saved_by.into();
        beyond["canvas"]["fps"] = 100_000.into();
        fs::write(&f.0, serde_json::to_vec(&beyond).unwrap()).unwrap();
        let opened = ProjectSession::open(&f.0, Mode::Write, None).err().unwrap().to_string();
        let listed = store::read_valid(&f.0).unwrap_err().to_string();
        assert!(opened.starts_with(says) && listed.starts_with(says), "{opened} / {listed}");
    }
    fs::write(&f.0, &bytes).unwrap();
    assert_eq!(fs::read(&f.0).unwrap(), bytes);
    assert!(backups(&f.0).is_empty());
}

#[test]
fn flush_saves_edits_without_ending_the_open_run() {
    let f = Fixture::new();
    let s = f.open();
    s.edit(rename("Pending"), None, Expect::default()).unwrap();
    let run = s.begin_run("test".into()).unwrap();
    s.flush().unwrap();
    assert_eq!(f.disk().name, "Pending");
    assert_eq!(s.state().unwrap().open_run.unwrap().run_id, run.run_id);
    apply(&s, &run.run_id, "Still open");
    s.flush().unwrap();
    assert_eq!(f.disk().name, "Still open");
    assert_eq!(s.state().unwrap().open_run.unwrap().run_id, run.run_id);
}

#[test]
fn a_version_kept_beside_the_project_goes_in_later_and_one_undo_takes_the_message_back() {
    let f = Fixture::new();
    let s = f.open();
    let first = s.begin_panel_run("Cut".into(), None, "chat").unwrap().run_id;
    apply(&s, &first, "Cut");
    s.end_run(&first, EndAction::Keep).unwrap();
    let lock = s.begin_panel_run("Making 2 versions".into(), None, "chat").unwrap().run_id;
    let looks: Vec<_> = ["Neon", "Paper"]
        .map(|name| s.keep_beside(&Project { name: name.into(), ..f.disk() }, &format!("Version {name}")).unwrap())
        .into();
    s.end_run(&lock, EndAction::Keep).unwrap();
    assert_eq!(f.disk().name, "Cut", "keeping versions leaves the project alone");
    assert_eq!(s.run_versions().unwrap().unwrap().1.unwrap().name, "Original");

    let use_look = |index| {
        let run = s.begin_version_run("Version".into(), "after Stop all", index).unwrap().run_id;
        s.replace_in_run(&run, s.kept(&Target::Index(index)).unwrap()).unwrap();
        s.end_run(&run, EndAction::Keep).unwrap();
    };
    use_look(looks[1].index);
    assert_eq!(f.disk().name, "Paper");
    let (before, after) = s.run_pair(&first).unwrap();
    assert_eq!((before.name.as_str(), after.name.as_str()), ("Original", "Paper"));
    s.undo().unwrap();
    s.flush().unwrap();
    assert_eq!(f.disk().name, "Original", "one undo takes back the cut and the version");
    s.redo().unwrap();
    use_look(looks[0].index);
    assert_eq!(f.disk().name, "Neon", "the others are still there");

    s.new_message();
    let later = s.begin_panel_run("Later".into(), None, "chat").unwrap().run_id;
    apply(&s, &later, "Later");
    s.end_run(&later, EndAction::Keep).unwrap();
    s.undo_message().unwrap();
    assert_eq!(f.disk().name, "Neon", "the last message alone is taken back");
    s.undo_message().unwrap();
    assert_eq!(f.disk().name, "Neon", "and nothing before it");
    s.redo().unwrap();
    use_look(looks[1].index);
    s.undo().unwrap();
    s.flush().unwrap();
    assert_eq!(f.disk().name, "Later", "a version of an earlier message is a step of its own");
    drop(s);
    let s = f.open();
    assert_eq!(s.kept(&Target::Index(looks[1].index)).unwrap().name, "Paper", "also after a restart");
    let (put_in, before) = s.run_versions().unwrap().unwrap();
    assert_eq!((put_in.name.as_str(), before.unwrap().name.as_str()), ("Paper", "Later"));
}

#[test]
fn a_run_that_changed_nothing_before_a_crash_asks_nothing() {
    let f = Fixture::new();
    let path = checkpoint(&f, &f.disk());
    let s = f.open();
    assert!(s.state().unwrap().recovery_checkpoint.is_none() && !path.exists());
}

#[test]
fn a_replaced_project_must_be_valid_and_the_run_must_own_it() {
    let f = Fixture::new();
    let s = f.open();
    let run = s.begin_run("AI".into()).unwrap().run_id;
    let mut invalid = f.disk();
    invalid.canvas.fps = 0;
    assert!(s.replace_in_run(&run, invalid).unwrap_err().to_string().contains("EDIT_REJECTED"));
    assert!(s.replace_in_run("other", f.disk()).unwrap_err().to_string().starts_with("INVALID_RUN"));
    s.replace_in_run(&run, Project { name: "New".into(), ..f.disk() }).unwrap();
    assert_eq!(f.disk().name, "New");
    s.stop_run().unwrap();
    assert!(s.replace_in_run(&run, f.disk()).unwrap_err().to_string().starts_with("RUN_STOPPED"));
}

/// A long video and its vertical copy, with the copy open.
fn two_timelines(s: &ProjectSession) -> String {
    let long = nuzky_engine::timelines::FIRST_TIMELINE.to_owned();
    let copy = EditCmd::DuplicateTimeline {
        timeline_id: long,
        name: Some("Short".into()),
        width: Some(1920),
        height: Some(1080),
    };
    s.edit(vec![copy], None, Expect::default()).unwrap();
    s.state().unwrap().project.open_timeline().0.to_owned()
}

fn script(text: &str) -> Vec<EditCmd> {
    vec![EditCmd::SetScript { text: text.into() }]
}

/// Agents made a version of the short video; the long one was worked on before the user put it in.
#[test]
fn a_version_agents_made_of_one_timeline_leaves_the_others_as_they_are() {
    let long = nuzky_engine::timelines::FIRST_TIMELINE;
    let f = Fixture::new();
    let s = f.open();
    let short = two_timelines(&s);
    let look = Project { script: "neon".into(), ..s.state().unwrap().project };
    let look = s.keep_beside(&look, "Version 1").unwrap().index;
    s.open_timeline(long).unwrap();
    s.edit(script("worked on since"), None, Expect::default()).unwrap();
    drop(s);
    let s = f.open();

    let scripts = |p: &Project| [short.as_str(), long].map(|id| p.viewing(id).unwrap().script);
    let kept = s.kept(&Target::Index(look)).unwrap();
    assert_eq!(
        (kept.open_timeline().0, scripts(&kept)),
        (short.as_str(), ["neon", "worked on since"].map(String::from))
    );
    let run = s.begin_version_run("Version 1".into(), "user", look).unwrap().run_id;
    s.replace_in_run(&run, kept).unwrap();
    s.end_run(&run, EndAction::Keep).unwrap();
    assert_eq!(scripts(&s.state().unwrap().project), ["neon", "worked on since"]);
    s.undo().unwrap();
    assert_eq!(scripts(&s.state().unwrap().project), ["", "worked on since"], "one undo takes the version alone back");

    s.edit(vec![EditCmd::DeleteTimeline { timeline_id: short.clone() }], None, Expect::default()).unwrap();
    assert!(s.kept(&Target::Index(look)).unwrap_err().to_string().starts_with("TIMELINE_GONE"));
}

/// The project had one timeline when the version was made; its copy is the only one now.
#[test]
fn a_version_of_a_timeline_since_deleted_leaves_the_copy_made_of_it_alone() {
    let long = nuzky_engine::timelines::FIRST_TIMELINE;
    let f = Fixture::new();
    let s = f.open();
    let look = s.keep_beside(&s.state().unwrap().project, "Version 1").unwrap().index;
    two_timelines(&s);
    s.edit(vec![EditCmd::DeleteTimeline { timeline_id: long.into() }], None, Expect::default()).unwrap();
    assert!(s.kept(&Target::Index(look)).unwrap_err().to_string().starts_with("TIMELINE_GONE"));
}

/// Work that began on one timeline ends there after the user went to another, and going there is no undo step, no
/// version and no reason to refuse the work.
#[test]
fn looking_at_another_timeline_changes_nothing_and_work_ends_on_the_one_it_began_on() {
    let long = nuzky_engine::timelines::FIRST_TIMELINE;
    let f = Fixture::new();
    let s = f.open();
    let short = two_timelines(&s);
    let began = s.state().unwrap();
    let versions = s.list_history(50).unwrap();
    s.open_timeline(long).unwrap();
    s.flush().unwrap();
    assert_eq!(f.disk().open_timeline().0, long, "the project opens where it was left");
    let now = s.list_history(50).unwrap();
    assert_eq!((now.versions.len(), &now.current_hash), (versions.versions.len(), &versions.current_hash));
    assert!(
        s.edit(script("late"), None, Expect { revision: began.unchanged().revision, ..Expect::default() }).is_err()
    );

    s.edit(script("late"), None, began.unchanged()).unwrap();
    let state = s.state().unwrap();
    assert_eq!((state.project.open_timeline().0, state.project.script.as_str()), (long, ""));
    assert_eq!(state.project.viewing(&short).unwrap().script, "late");
    assert!(s.edit(script("later"), None, began.unchanged()).is_err(), "the timeline changed since");

    // Undo goes where the change was made and says so once.
    s.undo().unwrap();
    let state = s.state().unwrap();
    assert_eq!((state.project.open_timeline().0, state.project.script.as_str()), (short.as_str(), ""));
    assert_eq!(state.shown.unwrap().opened.as_deref(), Some("Short"));
    s.open_timeline(long).unwrap();
    assert!(s.state().unwrap().shown.is_none());
    s.undo().unwrap();
    assert_eq!(s.state().unwrap().shown.unwrap().gone, ["Short"], "it was taken away unseen");
}

#[test]
fn an_ai_run_across_timelines_is_one_step_and_a_discarded_one_leaves_the_user_where_they_were() {
    let long = nuzky_engine::timelines::FIRST_TIMELINE;
    let f = Fixture::new();
    let s = f.open();
    let short = two_timelines(&s);
    s.open_timeline(long).unwrap();
    let before = s.state().unwrap().project;
    let open = |id: &str| EditCmd::OpenTimeline { timeline_id: id.into() };
    for end in [EndAction::Discard, EndAction::Keep] {
        let run = s.begin_run("AI edit".into()).unwrap().run_id;
        assert!(s.open_timeline(&short).unwrap_err().to_string().contains("RUN_ACTIVE"));
        s.apply_edits(&run, "a", script("long"), Expect::default()).unwrap();
        s.apply_edits(&run, "b", vec![open(&short)], Expect::default()).unwrap();
        s.apply_edits(&run, "c", script("short"), Expect::default()).unwrap();
        s.end_run(&run, end).unwrap();
        if matches!(end, EndAction::Discard) {
            assert_eq!(s.state().unwrap().project, before);
        } else {
            assert_eq!(s.state().unwrap().project.open_timeline().0, short);
            let (was, now) = s.run_pair(&run).unwrap();
            assert_eq!((was.script.as_str(), now.script.as_str()), ("", "long"));
            s.undo().unwrap();
            assert!(s.state().unwrap().project.same_as(&before));
        }
    }
    // A run that only looked around leaves the user's step the newest.
    let run = s.begin_run("Look".into()).unwrap().run_id;
    let other = if s.state().unwrap().project.open_timeline().0 == long { &short } else { long };
    s.apply_edits(&run, "look", vec![open(other)], Expect::default()).unwrap();
    s.end_run(&run, EndAction::Keep).unwrap();
    assert_eq!(s.peek(false).unwrap().label, "Duplicate timeline");
}
