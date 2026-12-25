//! Exports of videos whose every frame carries its number (`coded`): each source frame shows exactly when the timeline
//! says, none is missing, shown twice or out of order, and the sound stays with the picture.
//!
//! The tests CI runs take small pictures through each kind of edit. The ignored ones go through every combination of
//! frame rates, every transition, every preset and a long timeline:
//! `cargo test --workspace --test qa qa_frames:: -- --ignored --nocapture`.
use crate::{
    coded::{Coded, Expected, Fade, Fault, Half, Piece, Played, SIZE, Seen, Shot, Timing},
    qa_support::*,
};
use nuzky_engine::{
    edit::EditCmd,
    export::{Delivery, EncoderChoice, ExportOptions, VideoCodec, export, format_offers, frame_time_us},
    media::probe,
    model::*,
};
use serde_json::{Value, json};
use std::{path::PathBuf, process::Command, sync::atomic::AtomicBool, time::Instant};

/// H.264 with B-frames and a keyframe every two seconds, and sound no encoder moved.
const H264: [&str; 13] = [
    "-c:v",
    "libx264",
    "-preset",
    "veryfast",
    "-g",
    "60",
    "-bf",
    "3",
    "-pix_fmt",
    "yuv420p",
    "-c:a",
    "pcm_s16le",
    "-shortest",
];

/// The exact time of picture `n`.
fn at(n: usize, fps: u32) -> f64 {
    n as f64 * 1e6 / f64::from(fps)
}

struct Bench {
    dir: PathBuf,
    failures: Vec<String>,
    started: Instant,
}

impl Bench {
    fn new(name: &str) -> Option<Self> {
        available().then(|| {
            let dir = dir(&format!("frames-{name}-{}", nuzky_engine::edit::new_id()));
            Self { dir, failures: Vec::new(), started: Instant::now() }
        })
    }

    fn coded(&self, name: &str, half: Half, first: usize, timing: Timing, frames: usize) -> Coded {
        Coded::new(self.dir.join(name), half, first, timing, frames).write(&H264)
    }

    fn options(&self) -> ExportOptions {
        ExportOptions { preset: "ultrafast".into(), replace_existing: true, ..Default::default() }
    }

    fn export(&self, name: &str, p: &Project, options: &ExportOptions) -> PathBuf {
        let out = self.dir.join(name);
        let done = export(p, &self.dir.join("cache"), &out, options, &AtomicBool::new(false), |_| {});
        done.unwrap_or_else(|error| panic!("{name}: {error:#}"));
        out
    }

    /// Exports `p` and keeps what is wrong with the file for `finish`.
    fn check(&mut self, name: &str, p: &Project, options: &ExportOptions, expected: &Expected) {
        let out = self.export(name, p, options);
        let faults = expected.check(name, &out);
        eprintln!("QA frames {name}: {} faults, {:.1} s in", faults.len(), self.started.elapsed().as_secs_f64());
        self.failures.extend(faults);
    }

    /// Keeps the files of a failed test.
    fn finish(self) {
        assert!(self.failures.is_empty(), "{} faults:\n{}", self.failures.len(), self.failures.join("\n"));
        std::fs::remove_dir_all(self.dir).unwrap();
    }
}

fn apply(p: &mut Project, edit: Value) {
    p.apply(serde_json::from_value::<EditCmd>(edit.clone()).unwrap()).unwrap_or_else(|e| panic!("{edit}: {e:#}"));
}

/// The videos one after another on the main track, on a canvas of their size.
fn timeline(videos: &[&Coded], fps: u32) -> Project {
    let mut p = Project::new("Frames QA");
    for (i, video) in videos.iter().enumerate() {
        p.assets.push(probe(&video.path, format!("video-{i}")).unwrap());
        apply(&mut p, json!({"type": "addClip", "assetId": format!("video-{i}")}));
    }
    ((p.canvas.width, p.canvas.height), p.canvas.fps) = (videos[0].size, fps);
    p
}

/// Applies `edit` to the clip at `index` of the main track.
fn edit(p: &mut Project, index: usize, mut edit: Value) {
    edit["clipId"] = p.tracks[0].clips[index].id.clone().into();
    apply(p, edit);
}

/// Cuts pictures `from..to` out and closes the gap.
fn cut(p: &mut Project, from: usize, to: usize) {
    let fps = p.canvas.fps;
    let [start, end] = [from, to].map(|n| frame_time_us(n as u64, fps));
    apply(p, json!({"type": "rippleDeleteRanges", "ranges": [{"startUs": start, "endUs": end}]}));
}

fn expected(pieces: Vec<Piece>, fps: u32) -> Expected {
    let length = pieces.iter().map(|p| p.start + p.length).fold(0.0, f64::max);
    Expected { pieces, fps, length, moving: None, sound_within: 1_500.0 }
}

/// The check itself: files broken by FFmpeg in one place each, and the faults it has to name.
#[test]
fn a_broken_export_is_told_picture_by_picture() {
    let Some(bench) = Bench::new("broken") else { return };
    let video = bench.coded("source.mkv", Half::Top, 0, Timing::Steady(30, 1), 60);
    let p = timeline(&[&video], 30);
    let expected = expected(vec![Piece::new(&video, 0.0, at(60, 30), 0.0)], 30);
    let good = bench.export("good.mp4", &p, &bench.options());
    assert_eq!(expected.faults(&Played::read(&good)), []);

    let shot = |n| Shot([Seen::Number(n), Seen::Nothing]);
    let broken = |name: &str, args: &[&str]| {
        let out = bench.dir.join(name);
        ff(&[&["-i", good.to_str().unwrap()], args, &["-c:v", "libx264", "-preset", "ultrafast"]].concat(), &out);
        let played = Played::read(&out);
        let said = expected.check(name, &out);
        eprintln!("QA frames broken:\n{}", said.join("\n"));
        expected.faults(&played)
    };
    // Which picture of the good file each picture of the broken one shows; -1 leaves one out.
    let order = |change: &dyn Fn(&mut Vec<i32>)| {
        let mut order: Vec<i32> = (0..60).collect();
        change(&mut order);
        let order: Vec<String> = order.iter().map(i32::to_string).collect();
        format!("shuffleframes={}", order.join(" "))
    };
    let dropped = format!("{},setpts=N/30/TB", order(&|o| o[20] = -1));
    let faults = broken("dropped.mp4", &["-vf", &dropped, "-c:a", "copy"]);
    assert_eq!(faults, [Fault::Missing { shot: shot(20), at: 20 }]);
    let faults = broken("stuck.mp4", &["-vf", &order(&|o| o[33] = 32), "-c:a", "copy"]);
    assert_eq!(faults, [Fault::Repeated { shot: shot(32), at: 33 }, Fault::Missing { shot: shot(33), at: 33 }]);
    let faults = broken("swapped.mp4", &["-vf", &order(&|o| o.swap(40, 41)), "-c:a", "copy"]);
    assert!(
        matches!(faults[..], [Fault::Swapped { shot: s, at, wanted }] if at.abs_diff(wanted) == 1 && (s == shot(40) || s == shot(41))),
        "{faults:?}"
    );
    let smudge = "drawbox=x=40:y=0:w=20:h=24:color=gray:t=fill:enable='eq(n,25)'";
    let faults = broken("smudged.mp4", &["-vf", smudge, "-c:a", "copy"]);
    let smudged = Shot([Seen::Garbled, Seen::Nothing]);
    assert_eq!(faults, [Fault::Foreign { shot: smudged, at: 25 }, Fault::Missing { shot: shot(25), at: 25 }]);

    let faults = broken("late.mp4", &["-af", "adelay=40:all=1", "-c:a", "aac"]);
    assert_eq!(faults.len(), 5, "{faults:?}");
    assert!(faults.iter().all(|f| matches!(f, Fault::Sound { by, .. } if (by - 40_000).abs() < 1_000)), "{faults:?}");
    // Sound that runs 1 % slow is further off with every mark.
    let faults = broken("drift.mp4", &["-af", "asetrate=47520,aresample=48000", "-c:a", "aac"]);
    let off: Vec<i64> =
        faults.iter().filter_map(|f| if let Fault::Sound { by, .. } = f { Some(*by) } else { None }).collect();
    assert!(off.len() >= 4 && off.is_sorted() && (off[off.len() - 1] - 17_000).abs() < 3_000, "{faults:?}");
    bench.finish();
}

#[test]
fn cut_moved_and_trimmed_clips_show_every_frame_once() {
    let Some(mut bench) = Bench::new("cuts") else { return };
    let a = bench.coded("a.mp4", Half::Top, 0, Timing::Steady(30, 1), 90);
    let b = bench.coded("b.mp4", Half::Bottom, 500, Timing::Steady(30, 1), 60);
    let mut p = timeline(&[&a, &b], 30);
    let odd = (SIZE.0 + 1, SIZE.1 + 1);
    (p.canvas.width, p.canvas.height) = odd;
    // Pictures 20 to 40 of the first video go, then 31 to 32 of what is left, one alone, and the start of the second.
    cut(&mut p, 20, 41);
    cut(&mut p, 31, 32);
    cut(&mut p, 68, 75);
    let piece = |video, start: usize, end: usize, from: usize| {
        Piece::new(video, at(start, 30), at(end - start, 30), at(from, 30))
    };
    let cuts = vec![piece(&a, 0, 20, 0), piece(&a, 20, 31, 41), piece(&a, 31, 68, 53), piece(&b, 68, 121, 7)];
    bench.check("cut.mp4", &p, &bench.options(), &expected(cuts, 30));

    // The last clip split in the middle and its end moved to the front.
    let second = p.tracks[0].clips.len() - 1;
    edit(&mut p, second, json!({"type": "splitClip", "atUs": frame_time_us(100, 30)}));
    edit(&mut p, second + 1, json!({"type": "moveClip", "trackId": "main", "startUs": 0}));
    let moved = vec![
        piece(&b, 0, 21, 39),
        piece(&a, 21, 41, 0),
        piece(&a, 41, 52, 41),
        piece(&a, 52, 89, 53),
        piece(&b, 89, 121, 7),
    ];
    bench.check("moved.mp4", &p, &bench.options(), &expected(moved, 30));
    bench.finish();
}

#[test]
fn faster_slower_ramped_and_backwards_clips_show_the_frames_of_their_moment() {
    let Some(mut bench) = Bench::new("speed") else { return };
    let video = bench.coded("source.mp4", Half::Top, 0, Timing::Steady(30, 1), 90);
    // Sound that keeps its pitch is put together from pieces of 21 ms moved to fit each other; a click can fall between.
    let hummed = Coded::new(bench.dir.join("hum.mp4"), Half::Top, 0, Timing::Steady(30, 1), 90);
    let hummed = hummed.marked(60_000.0).write(&H264);
    let cases = [
        ("twice.mp4", json!({"type": "updateClip", "speed": 2.0, "keepPitch": false}), (2.0, 2.0), false),
        ("twice-pitch.mp4", json!({"type": "updateClip", "speed": 2.0}), (2.0, 2.0), false),
        ("half.mp4", json!({"type": "updateClip", "speed": 0.5, "keepPitch": false}), (0.5, 0.5), false),
        (
            "ramp.mp4",
            json!({"type": "updateClip", "ramp": [{"at": 0.0, "speed": 2.0}, {"at": 1.0, "speed": 0.5}]}),
            (2.0, 0.5),
            false,
        ),
        ("backwards.mp4", json!({"type": "updateClip", "reverse": true}), (1.0, 1.0), true),
    ];
    for (name, change, speeds, backwards) in cases {
        let (video, sound_within) = if name.contains("pitch") { (&hummed, 12_000.0) } else { (&video, 1_500.0) };
        let mut p = timeline(&[video], 30);
        // Pictures 10 to 69, so the clip starts and ends inside its file.
        cut(&mut p, 70, 90);
        cut(&mut p, 0, 10);
        edit(&mut p, 0, change);
        let length = at(60, 30) / ((speeds.0 + speeds.1) / 2.0);
        let piece = Piece { speeds, backwards, ..Piece::new(video, 0.0, length, at(10, 30)) };
        bench.check(name, &p, &bench.options(), &Expected { sound_within, ..expected(vec![piece], 30) });
    }
    bench.finish();
}

/// The rates cameras, phones and screen recorders write, a cut in the middle and an export at 30 and 60 pictures.
#[test]
fn every_source_frame_rate_keeps_its_frames_and_sound_in_time() {
    let Some(mut bench) = Bench::new("rates") else { return };
    for (name, timing, fps) in [
        ("29.97.mp4", Timing::Steady(30_000, 1001), 30),
        ("23.976.mov", Timing::Steady(24_000, 1001), 30),
        ("25.mp4", Timing::Steady(25, 1), 30),
        ("59.94.mp4", Timing::Steady(60_000, 1001), 30),
        ("phone.mov", Timing::Phone, 30),
        // Matroska and WebM keep times in whole milliseconds.
        ("30.mkv", Timing::Steady(30, 1), 30),
        ("60.mkv", Timing::Steady(60, 1), 60),
        ("29.97.mkv", Timing::Steady(30_000, 1001), 30),
    ] {
        rate(&mut bench, name, timing, fps);
    }
    bench.finish();
}

fn rate(bench: &mut Bench, name: &str, timing: Timing, fps: u32) {
    let frames = match timing {
        Timing::Steady(num, den) => (2 * num).div_ceil(den) as usize,
        Timing::Phone => 60,
    };
    let codec = if name.ends_with(".mp4") { ["-c:a", "aac"] } else { ["-c:a", "pcm_s16le"] };
    let codec = [&H264[..], &codec].concat();
    let video = Coded::new(bench.dir.join(name), Half::Top, 0, timing, frames).write(&codec);
    let mut p = timeline(&[&video], fps);
    let whole = (video.duration() / 1e6 * f64::from(fps)).ceil() as usize;
    let (from, to) = (whole / 3, whole / 3 + 7);
    cut(&mut p, whole - 5, whole);
    cut(&mut p, from, to);
    let rest = whole - 5 - to;
    let pieces = vec![
        Piece::new(&video, 0.0, at(from, fps), 0.0),
        Piece::new(&video, at(from, fps), at(rest, fps), at(to, fps)),
    ];
    bench.check(&format!("{name}-at-{fps}.mp4"), &p, &bench.options(), &expected(pieces, fps));
}

/// Two clips of 45 pictures, joined by 12 pictures of a transition.
fn joined<'a>(a: &'a Coded, b: &'a Coded, kind: Value) -> (Project, Expected<'a>) {
    let mut p = timeline(&[a, b], 30);
    let length = at(45, 30);
    cut(&mut p, 45, 75);
    let black = kind == "fadeBlack";
    let transition = json!({"kind": kind, "durationUs": 400_000});
    edit(&mut p, 1, json!({"type": "setTransition", "transition": transition}));
    let fade = Some(Fade { from: length - 200_000.0, to: length + 200_000.0, black });
    let first = Piece { fade_out: fade, ..Piece::new(a, 0.0, length, 0.0) };
    let second = Piece { fade_in: fade, ..Piece::new(b, length, length, at(15, 30)) };
    (p, expected(vec![first, second], 30))
}

fn pair(bench: &Bench) -> (Coded, Coded) {
    (
        bench.coded("a.mp4", Half::Top, 0, Timing::Steady(30, 1), 60),
        bench.coded("b.mp4", Half::Bottom, 500, Timing::Steady(30, 1), 60),
    )
}

/// A dissolve shows both clips at once and each has to go on frame by frame; so has what is left of them in a fade
/// through black.
#[test]
fn both_clips_play_on_through_a_transition() {
    let Some(mut bench) = Bench::new("transitions") else { return };
    let (a, b) = pair(&bench);
    for kind in ["dissolve", "fadeBlack"] {
        let (p, expected) = joined(&a, &b, kind.into());
        bench.check(&format!("{kind}.mp4"), &p, &bench.options(), &expected);
    }
    bench.finish();
}

/// Phone footage in HLG, which an HDR export needs.
fn hdr_source(bench: &Bench) -> Option<Coded> {
    let encoders = run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout;
    String::from_utf8_lossy(&encoders).contains("libx265").then(|| {
        let x265 =
            "pools=1:frame-threads=1:log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc";
        let codec = ["-c:v", "libx265", "-preset", "veryfast", "-x265-params", x265, "-pix_fmt", "yuv420p10le"];
        let tagged = ["-tag:v", "hvc1", "-c:a", "aac"];
        Coded::new(bench.dir.join("hlg.mov"), Half::Top, 0, Timing::Steady(30, 1), 45)
            .write(&[&codec[..], &tagged].concat())
    })
}

#[test]
fn every_export_format_holds_the_same_frames_and_sound() {
    let Some(mut bench) = Bench::new("formats") else { return };
    let video = bench.coded("source.mp4", Half::Top, 0, Timing::Steady(30, 1), 45);
    let p = timeline(&[&video], 30);
    let whole = || expected(vec![Piece::new(&video, 0.0, at(45, 30), 0.0)], 30);
    for offer in format_offers(&p, &bench.options()).unwrap() {
        for (there, encoder) in [(offer.software, EncoderChoice::Software), (offer.hardware, EncoderChoice::Hardware)] {
            if !there {
                eprintln!("SKIP: no {encoder:?} encoder of {:?}", offer.codec);
                continue;
            }
            // At its fastest, SVT-AV1 leaves holes in squares this sharp, also when FFmpeg runs it; the app never asks for it.
            let preset = if offer.codec == VideoCodec::Av1 { "medium" } else { "ultrafast" }.into();
            let options = ExportOptions { codec: offer.codec, encoder, preset, ..bench.options() };
            let name = format!("{:?}-{encoder:?}.{}", offer.codec, if offer.codec.is_prores() { "mov" } else { "mp4" });
            bench.check(&name, &p, &options, &whole());
        }
    }
    let half = ExportOptions { resolution: Some(SIZE.1 / 2), ..bench.options() };
    bench.check("half-size.mp4", &p, &half, &whole());
    for ext in ["wav", "flac", "m4a", "mp3"] {
        let options = ExportOptions { audio_only: true, ..bench.options() };
        bench.check(&format!("sound.{ext}"), &p, &options, &whole());
    }
    if let Some(hdr) = hdr_source(&bench) {
        let options = ExportOptions { hdr: true, ..bench.options() };
        let expected = expected(vec![Piece::new(&hdr, 0.0, at(45, 30), 0.0)], 30);
        bench.check("hdr.mp4", &timeline(&[&hdr], 30), &options, &expected);
    }
    bench.finish();
}

#[test]
#[ignore = "300 exports; the tests above cover the rates and speeds that failed"]
fn every_pair_of_frame_rates_at_every_speed_from_mp4() {
    every_pair_of_frame_rates("mp4");
}

#[test]
#[ignore = "270 exports; the tests above cover the rates and speeds that failed"]
fn every_pair_of_frame_rates_at_every_speed_from_matroska() {
    every_pair_of_frame_rates("mkv");
}

/// Every rate a file and an export meet at, at the speeds people pick.
fn every_pair_of_frame_rates(container: &str) {
    let Some(mut bench) = Bench::new(container) else { return };
    let rates = [(24_000, 1001), (24, 1), (25, 1), (30_000, 1001), (30, 1), (50, 1), (60_000, 1001), (60, 1), (120, 1)];
    let mut timings = rates.map(|(num, den)| Timing::Steady(num, den)).to_vec();
    // Whole milliseconds are too coarse to say when the frames of a phone start.
    if container == "mp4" {
        timings.push(Timing::Phone);
    }
    let speeds = [(1.0, false), (1.5, false), (2.0, false), (0.5, false), (1.0, true), (2.0, true)];
    for timing in timings {
        let (name, frames) = match timing {
            Timing::Steady(num, den) => (format!("{num}-{den}"), (2 * num).div_ceil(den) as usize),
            Timing::Phone => ("phone".into(), 60),
        };
        let video = bench.coded(&format!("{name}.{container}"), Half::Top, 0, timing, frames);
        for (fps, (speed, backwards)) in [24, 25, 30, 50, 60].into_iter().flat_map(|fps| speeds.map(|s| (fps, s))) {
            let mut p = timeline(&[&video], fps);
            let (from, to) = (fps as usize / 3, fps as usize * 5 / 3);
            cut(&mut p, to, fps as usize * 21 / 10);
            cut(&mut p, 0, from);
            if backwards {
                edit(&mut p, 0, json!({"type": "updateClip", "reverse": true}));
            }
            edit(&mut p, 0, json!({"type": "updateClip", "speed": speed, "keepPitch": false}));
            let length = at(to - from, fps) / speed;
            let piece = Piece { speeds: (speed, speed), backwards, ..Piece::new(&video, 0.0, length, at(from, fps)) };
            let way = if backwards { "-back" } else { "" };
            let out = format!("{name}-{container}-at-{fps}-{speed}x{way}.mp4");
            bench.check(&out, &p, &bench.options(), &expected(vec![piece], fps));
        }
    }
    bench.finish();
}

/// Both clips around every transition, and through those that leave the pictures where they are.
#[test]
#[ignore = "an export of each transition; the test above reads both clips through two"]
fn every_transition_leaves_the_frames_around_it_alone() {
    let Some(mut bench) = Bench::new("every-transition") else { return };
    let (a, b) = pair(&bench);
    for kind in TransitionKind::ALL {
        let (p, mut expected) = joined(&a, &b, serde_json::to_value(kind).unwrap());
        if !matches!(kind, TransitionKind::Dissolve | TransitionKind::FadeBlack) {
            expected.moving = Some((at(39, 30), at(51, 30)));
        }
        bench.check(&format!("{kind:?}.mp4"), &p, &bench.options(), &expected);
    }
    bench.finish();
}

#[test]
#[ignore = "renders 1080p and 4K"]
fn every_delivery_preset_keeps_the_frames_and_sound() {
    let Some(mut bench) = Bench::new("presets") else { return };
    for delivery in Delivery::ALL {
        let (w, h) = delivery.aspect();
        let side = 256 / w.max(h);
        let name = format!("{delivery:?}");
        let video = Coded::new(bench.dir.join(format!("{name}.mov")), Half::Top, 0, Timing::Steady(60, 1), 90);
        let video = video.sized((w * side / 2 * 2, h * side / 2 * 2)).write(&H264);
        let mut p = timeline(&[&video], 60);
        (p.canvas.width, p.canvas.height) = (w * 120, h * 120);
        let options = ExportOptions { delivery: Some(delivery), ..bench.options() };
        let fps = delivery.fps().unwrap_or(60);
        let expected = expected(vec![Piece::new(&video, 0.0, 1_500_000.0, 0.0)], fps);
        bench.check(&format!("{name}.mp4"), &p, &options, &expected);
    }
    bench.finish();
}

/// Three minutes in a hundred cuts of odd lengths, whose rounded times must not add up.
#[test]
#[ignore = "exports three minutes"]
fn a_long_cut_video_stays_exact_to_the_end() {
    let Some(mut bench) = Bench::new("long") else { return };
    let video = bench.coded("source.mp4", Half::Top, 0, Timing::Steady(30, 1), 900);
    let mut p = timeline(&[&video; 1], 30);
    for _ in 1..10 {
        apply(&mut p, json!({"type": "addClip", "assetId": "video-0"}));
    }
    let mut pieces = Vec::new();
    let mut start = 0;
    // From the end, so the times of the earlier cuts hold: of every 90 pictures the last 7 to 43 go.
    let kept: Vec<usize> = (0..100).map(|i| 83 - i * 17 % 37).collect();
    for (i, kept) in kept.iter().enumerate().rev() {
        cut(&mut p, i * 90 + kept, (i + 1) * 90);
    }
    for (i, kept) in kept.iter().enumerate() {
        pieces.push(Piece::new(&video, at(start, 30), at(*kept, 30), at(i * 90 % 900, 30)));
        start += kept;
    }
    bench.check("long.mp4", &p, &bench.options(), &expected(pieces, 30));
    bench.finish();
}
