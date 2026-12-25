//! Clips played backwards and on speed ramps show, in the preview and in the export, the frames FFmpeg decodes at
//! the source times a ramp or reverse puts there, worked out here apart from the engine.
use crate::qa_support::*;
use nuzky_engine::worker::VideoWorker;
use nuzky_engine::{
    Renderer, Wait,
    edit::EditCmd,
    export::{ExportOptions, export, frame_time_us},
    model::*,
};
use std::{path::Path, sync::atomic::AtomicBool};

const FPS: u32 = 30;

fn apply(p: &mut Project, edit: serde_json::Value) {
    p.apply(serde_json::from_value::<EditCmd>(edit).unwrap()).unwrap();
}

fn update(p: &mut Project, mut edit: serde_json::Value) {
    edit["type"] = "updateClip".into();
    edit["clipId"] = "qa-clip".into();
    apply(p, edit);
}

/// Numbered frames in H.264 with B-frames and a keyframe every `gop` of them.
pub fn counter(path: &Path, rate: &str, seconds: f64, gop: &str) {
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("testsrc2=size=96x64:rate={rate}:duration={seconds}"),
            "-vf",
            "drawtext=text='%{n}':x=4:y=4:fontsize=22:fontcolor=white:box=1:boxcolor=black",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-g",
            gop,
            "-bf",
            "3",
            "-crf",
            "16",
            "-pix_fmt",
            "yuv420p",
        ],
        path,
    );
}

/// The source frame `frame` looks most like.
fn closest(frame: &[u8], truth: &[u8], frame_len: usize) -> (usize, f64) {
    truth.chunks(frame_len).map(|f| mae(frame, f)).enumerate().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
}

/// How a case retimes a clip of 0.5 s to 3.5 s of the counter, and the source time it plays at each timeline offset,
/// worked out on paper: the speed moves evenly from the first to the second, so the source covered by offset `u` is
/// the area under that line.
struct Case {
    name: &'static str,
    edit: serde_json::Value,
    speeds: (f64, f64),
    reverse: bool,
}

const FROM: f64 = 500_000.0;
const LENGTH: f64 = 3_000_000.0;

impl Case {
    fn duration(&self) -> f64 {
        LENGTH / ((self.speeds.0 + self.speeds.1) / 2.0)
    }

    fn source(&self, u: f64) -> f64 {
        let d = self.duration();
        let x = u / d;
        let (v0, v1) = self.speeds;
        let covered = d * (v0 * x + (v1 - v0) * x * x / 2.0);
        if self.reverse { FROM + LENGTH - covered } else { FROM + covered }
    }

    /// The source frame shown at `u`: forwards the one at or before its time, backwards the one before it, a frame
    /// within a millisecond of it counting as at it.
    fn frame(&self, pts: &[i64], u: f64) -> usize {
        let s = self.source(u).round() as i64;
        pts.iter().rposition(|&p| if self.reverse { p < s - 1_000 } else { p <= s + 1_000 }).unwrap()
    }
}

#[test]
fn reversed_and_ramped_clips_show_the_frames_ffmpeg_decodes_there_in_preview_and_export() {
    let d = dir("retime-frames");
    let source = d.join("counter.mp4");
    counter(&source, "30", 4.0, "60");
    let pts = pts(&source);
    let truth = raw(&source, &[]);
    let frame_len = 96 * 64 * 4;
    assert_eq!(truth.len() / frame_len, pts.len());
    let cases = [
        Case { name: "backwards", edit: serde_json::json!({"reverse": true}), speeds: (1.0, 1.0), reverse: true },
        Case { name: "backwards-2x", edit: serde_json::json!({"speed": 2.0}), speeds: (2.0, 2.0), reverse: true },
        Case {
            name: "ramp-down",
            edit: serde_json::json!({"ramp": [{"at": 0.0, "speed": 2.0}, {"at": 1.0, "speed": 0.5}]}),
            speeds: (2.0, 0.5),
            reverse: false,
        },
        Case {
            name: "ramp-up-backwards",
            edit: serde_json::json!({"ramp": [{"at": 0.0, "speed": 0.5}, {"at": 1.0, "speed": 3.0}]}),
            speeds: (0.5, 3.0),
            reverse: true,
        },
    ];
    let cache = d.join("cache");
    let mut failures = Vec::new();
    for case in &cases {
        let mut p = project(&source, 3_000_000);
        p.canvas.fps = FPS;
        if let ClipContent::Media { source_in_us, .. } = &mut p.tracks[0].clips[0].content {
            *source_in_us = FROM as i64;
        }
        if case.reverse {
            update(&mut p, serde_json::json!({"reverse": true}));
        }
        update(&mut p, case.edit.clone());
        let clip = &p.tracks[0].clips[0];
        let expected_duration = case.duration();
        assert!(
            (clip.duration_us as f64 - expected_duration).abs() <= 1.0,
            "{}: the clip is {} µs long, not {expected_duration}",
            case.name,
            clip.duration_us
        );

        let out = d.join(format!("{}.mp4", case.name));
        let options =
            ExportOptions { preset: "ultrafast".into(), crf: 12, replace_existing: true, ..Default::default() };
        let started = std::time::Instant::now();
        export(&p, &cache, &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
        eprintln!("QA retime {}: exported {:.2} s in {:?}", case.name, expected_duration / 1e6, started.elapsed());
        let exported = raw(&out, &[]);
        let frames = exported.len() / frame_len;
        assert!(frames + 1 >= (expected_duration / 1e6 * FPS as f64) as usize, "{}: {frames} frames", case.name);

        // The preview plays through the clip as playback does, then jumps to a few frames as a paused playhead does.
        let mut renderer = Renderer::new().unwrap();
        let mut times: Vec<u64> = (0..frames as u64).collect();
        times.extend([frames as u64 / 2, 3, frames as u64 - 2, 10]);
        for (n, i) in times.into_iter().enumerate() {
            let t = frame_time_us(i, FPS);
            let want = case.frame(&pts, t as f64);
            let playing = n < frames;
            let shown = renderer.render(&p, t, 96, 64, Wait::Exact, playing).unwrap();
            let (got, error) = closest(&shown, &truth, frame_len);
            if got != want {
                failures.push(format!("{} preview at {t} µs: frame {got} (MAE {error:.2}), not {want}", case.name));
            }
            if playing {
                let (got, error) = closest(&exported[i as usize * frame_len..][..frame_len], &truth, frame_len);
                if got != want {
                    failures.push(format!("{} export at {t} µs: frame {got} (MAE {error:.2}), not {want}", case.name));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} frames wrong:\n{}", failures.len(), failures.join("\n"));
}

/// Played backwards, the decoder serves frames from pieces it decoded forwards; a playhead that jumps back on the
/// timeline (later in the file) or pauses there still gets the exact frame, never the last one it had. Nor does a clip
/// that goes on forwards from where a fast one played backwards ended, whose decoder an export gives it.
#[test]
fn backwards_playback_that_jumps_or_pauses_shows_the_frame_there() {
    let d = dir("retime-jump");
    let source = d.join("counter.mp4");
    counter(&source, "30", 4.0, "60");
    let pts = pts(&source);
    let frame_of = |t: i64| pts[pts.iter().rposition(|&p| p <= t).unwrap()];
    let mut worker = VideoWorker::spawn(source.clone());
    let mut failures = Vec::new();
    let mut ask = |t: i64, playing: bool| {
        let got = worker.get(t, (96, 64), playing, until_decoded(), true).unwrap().unwrap();
        if got.t_us != frame_of(t) || !worker.exact {
            failures.push(format!(
                "at {t} µs playing {playing}: frame {} exact {}, not {}",
                got.t_us,
                worker.exact,
                frame_of(t)
            ));
        }
    };
    for i in 0..40 {
        ask(3_000_000 - 1 - i * 33_333, true);
    }
    // Half a second back on the timeline, still playing, then paused a little further on.
    ask(2_200_000, true);
    ask(2_150_000, true);
    ask(2_600_000, false);
    ask(3_500_000, false);
    for ahead in [1, 15] {
        let mut worker = VideoWorker::spawn(source.clone());
        for t in [pts[60], pts[60 + ahead]] {
            let got = worker.get(t, (96, 64), true, until_decoded(), true).map(|frame| frame.map(|f| f.t_us));
            if got != Ok(Some(t)) {
                failures.push(format!("{ahead} frames after the first one, at {t} µs: {got:?}"));
            }
        }
    }
    for speed in [5, 7, 10] {
        let mut worker = VideoWorker::spawn(source.clone());
        let back = (0..60 / speed).map(|i| (3_500_000 - i * speed * 33_333, true));
        let last = 3_500_000 - (60 / speed - 1) * speed * 33_333;
        for (t, backward) in back.chain((1..40).map(|i| (last + i * 33_333, false))) {
            let got = worker.get(t, (1920, 1080), true, until_decoded(), backward).unwrap().unwrap();
            if got.t_us != frame_of(t) {
                failures.push(format!(
                    "{speed}x, backwards {backward}, at {t} µs: frame {}, not {}",
                    got.t_us,
                    frame_of(t)
                ));
            }
            // As an export draws and encodes the frame, the decoder reads ahead.
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
