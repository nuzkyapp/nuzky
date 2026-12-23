//! A cut exported for another editor through the CLI: OpenTimelineIO comes back into Nuzky as the same timeline,
//! and Final Cut Pro XML and Premiere Pro XML name the same files at the same places, with the captions beside them.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::media::probe;
use nuzky_engine::model::{ClipContent, Project, TrackKind};
use serde_json::json;

fn dir(name: &str) -> PathBuf {
    let root = dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let dir = root.join("tmp-test").join("timeline-export").join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("runtime")).unwrap();
    std::fs::create_dir_all(dir.join("home")).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.join("runtime"), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

fn cli(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nuzky"));
    command
        .env("HOME", dir.join("home"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .env("XDG_CACHE_HOME", dir.join("cache"))
        .env("XDG_RUNTIME_DIR", dir.join("runtime"));
    command
}

fn run(command: &mut Command) -> Output {
    let out = command.output().expect("starting nuzky or ffmpeg");
    assert!(out.status.success(), "{command:?}: {}", String::from_utf8_lossy(&out.stderr));
    out
}

fn ffmpeg(args: &[&str], out: &Path) {
    run(Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).arg(out));
}

fn edit(project: &mut Project, cmd: serde_json::Value) {
    project.apply(serde_json::from_value::<EditCmd>(cmd).unwrap()).unwrap();
}

/// A talk recorded at 29.97 on a phone, cut on a 30 fps timeline: a quieter first part that fades in, a part at
/// double speed that a dissolve leads into and a frozen frame; B-roll and a photo above it, music under it that fades
/// out, and captions.
fn project(dir: &Path) -> Project {
    let media = dir.join("media");
    std::fs::create_dir_all(&media).unwrap();
    let (talk, broll, photo, song) =
        (media.join("talk.mov"), media.join("b roll.mov"), media.join("photo.png"), media.join("song.m4a"));
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30000/1001:duration=20",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=20",
            "-ac",
            "2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
        &talk,
    );
    ffmpeg(&["-f", "lavfi", "-i", "smptebars=size=180x320:rate=30:duration=5", "-pix_fmt", "yuv420p"], &broll);
    ffmpeg(&["-f", "lavfi", "-i", "color=c=green:size=400x300", "-frames:v", "1"], &photo);
    ffmpeg(
        &["-f", "lavfi", "-i", "sine=frequency=220:sample_rate=48000:duration=30", "-ac", "2", "-c:a", "aac"],
        &song,
    );
    let mut project = Project::new("Talk");
    edit(&mut project, json!({"type": "setCanvas", "width": 1080, "height": 1920, "fps": 30}));
    let assets: Vec<_> = [&talk, &broll, &photo, &song].iter().map(|p| probe(p, new_id()).unwrap()).collect();
    let id = |i: usize| assets[i].id.clone();
    project.apply(EditCmd::AddAssets { assets: assets.clone() }).unwrap();
    edit(&mut project, json!({"type": "addClip", "assetId": id(0)}));
    edit(&mut project, json!({"type": "addClip", "assetId": id(0)}));
    let main = |project: &Project| project.tracks[0].clips.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
    let [first, second] = main(&project).try_into().unwrap();
    edit(
        &mut project,
        json!({"type": "trimClip", "clipId": first, "startUs": 0, "durationUs": 4_000_000, "sourceInUs": 2_000_000}),
    );
    edit(&mut project, json!({"type": "updateClip", "clipId": first, "volume": 0.5, "fadeInUs": 500_000}));
    edit(
        &mut project,
        json!({"type": "trimClip", "clipId": second, "startUs": 4_000_000, "durationUs": 4_000_000, "sourceInUs": 10_000_000}),
    );
    edit(&mut project, json!({"type": "updateClip", "clipId": second, "speed": 2.0}));
    edit(
        &mut project,
        json!({"type": "setTransition", "clipId": second, "transition": {"kind": "dissolve", "durationUs": 500_000}}),
    );
    edit(&mut project, json!({"type": "freezeFrame", "clipId": second, "atUs": 5_000_000, "durationUs": 1_000_000}));
    // The last clip runs to the end of its recording, between frames, as a take's last words often do.
    edit(&mut project, json!({"type": "addClip", "assetId": id(0)}));
    let last = main(&project).pop().unwrap();
    let (length, at) = (assets[0].duration_us, project.tracks[0].clips.last().unwrap().start_us);
    edit(
        &mut project,
        json!({"type": "trimClip", "clipId": last, "startUs": at, "durationUs": 1_234_567, "sourceInUs": length - 1_234_567}),
    );
    edit(&mut project, json!({"type": "addOverlay", "assetId": id(1), "startUs": 1_000_000, "durationUs": 1_500_000}));
    edit(&mut project, json!({"type": "addOverlay", "assetId": id(2), "startUs": 3_000_000, "durationUs": 1_000_000}));
    edit(&mut project, json!({"type": "addClip", "assetId": id(3), "startUs": 0}));
    let music = project.tracks.iter().find(|t| t.kind == TrackKind::Audio).unwrap().clips[0].id.clone();
    edit(
        &mut project,
        json!({"type": "trimClip", "clipId": music, "startUs": 0, "durationUs": 6_000_000, "sourceInUs": 5_000_000}),
    );
    edit(&mut project, json!({"type": "updateClip", "clipId": music, "volume": 0.25, "fadeOutUs": 1_000_000}));
    let style = nuzky_engine::edit::caption_presets()[0].style.clone();
    let segments = json!([{"startUs": 0, "endUs": 1_500_000, "text": "Hello there"}, {"startUs": 1_500_000, "endUs": 3_000_000, "text": "and welcome"}]);
    edit(&mut project, json!({"type": "addCaptions", "segments": segments, "style": style}));
    project
}

/// Each picture and sound clip as the timeline plays it: its track, file, place, part of the file, speed, volume,
/// fades and the transition into it.
fn cut(project: &Project) -> Vec<String> {
    let mut out = Vec::new();
    for track in project.tracks.iter().filter(|t| t.kind != TrackKind::Text) {
        for clip in &track.clips {
            let ClipContent::Media { asset_id, source_in_us, volume, speed, fade_in_us, fade_out_us, .. } =
                &clip.content
            else {
                continue;
            };
            let asset = project.assets.iter().find(|a| &a.id == asset_id).unwrap();
            let file = Path::new(&asset.path).file_name().unwrap().to_string_lossy();
            // Times land on the 30 fps frames, a frame is 33 333 µs.
            let frame = |us: i64| (us as f64 * 30.0 / 1e6).round() as i64;
            let source = if asset.kind == nuzky_engine::model::AssetKind::Image { 0 } else { frame(*source_in_us) };
            let transition = clip.transition_in.as_ref().map(|t| format!(" {:?} {}", t.kind, frame(t.duration_us)));
            out.push(format!(
                "{:?} {file} at {} for {} from {source} speed {speed} volume {volume} fades {} {}{}",
                track.kind,
                frame(clip.start_us),
                frame(clip.duration_us),
                frame(*fade_in_us),
                frame(*fade_out_us),
                transition.unwrap_or_default()
            ));
        }
    }
    out
}

#[test]
fn a_cut_goes_to_other_editors_and_comes_back_from_opentimelineio_the_same() {
    let dir = dir("round-trip");
    let project = project(&dir);
    let saved = dir.join("Talk.nuzky");
    nuzky_session::publish_new(&saved, &project).unwrap();

    let otio = dir.join("out").join("Talk.otio");
    std::fs::create_dir_all(otio.parent().unwrap()).unwrap();
    let out = run(cli(&dir).arg("timeline").arg(&saved).arg(&otio));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("Captions: ") && dir.join("out/Talk.srt").is_file(), "{said}");
    assert_eq!(
        std::fs::read_to_string(dir.join("out/Talk.srt")).unwrap(),
        "1\n00:00:00,000 --> 00:00:01,500\nHello there\n\n2\n00:00:01,500 --> 00:00:03,000\nand welcome\n\n"
    );
    assert!(said.contains("Not brought over: Volume and sound fades (2 times)"), "{said}");

    let back = dir.join("Back.nuzky");
    let out = run(cli(&dir).arg("new").arg(&back).arg("--from").arg(&otio));
    assert!(out.stderr.is_empty(), "everything came back: {}", String::from_utf8_lossy(&out.stderr));
    let back = nuzky_session::store::load(&back).unwrap();
    let expected = cut(&project);
    assert_eq!(cut(&back), expected);
    assert!(expected.iter().any(|c| c.contains("Dissolve 15")) && expected.iter().any(|c| c.contains("speed 0")));

    // The same cut for Final Cut Pro and Premiere Pro, with the same files at the same places.
    for (file, editor) in [("Talk.fcpxml", "Final Cut Pro XML"), ("Talk.xml", "Premiere Pro XML")] {
        // A folder of its own, as the captions beside each would otherwise be there already.
        let path = dir.join(editor).join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let out = run(cli(&dir).arg("timeline").arg(&saved).arg(&path));
        assert!(String::from_utf8_lossy(&out.stderr).contains(editor));
        let text = std::fs::read_to_string(&path).unwrap();
        let xml = roxmltree::Document::parse_with_options(
            &text,
            roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() },
        )
        .unwrap();
        let files: Vec<_> = xml
            .descendants()
            .filter_map(|n| n.attribute("src").or_else(|| (n.has_tag_name("pathurl")).then(|| n.text().unwrap_or(""))))
            .collect();
        assert!(files.iter().any(|f| f.ends_with("/media/b%20roll.mov")), "{files:?}");
        assert!(files.iter().all(|f| f.starts_with("file://")), "{files:?}");
    }
    let refused = cli(&dir).arg("timeline").arg(&saved).arg(&otio).output().unwrap();
    assert!(String::from_utf8_lossy(&refused.stderr).contains("OUTPUT_EXISTS: Talk.otio and Talk.srt already exist"));
    std::fs::remove_dir_all(&dir).ok();
}
