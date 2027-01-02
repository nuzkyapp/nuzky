mod qa_support;
use nuzky_engine::{
    Renderer, Wait,
    edit::{EditCmd, TimeRange},
};
use qa_support::*;
use std::time::Duration;

#[test]
fn cut_pieces_of_one_file_share_a_decoder_and_show_the_right_frames() {
    if !available() {
        return;
    }
    let d = dir("pieces-share-decoder");
    let path = d.join("counter.mp4");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=96x64:rate=25:duration=6",
            "-vf",
            "drawtext=text='%{n}':x=4:y=4:fontsize=22:fontcolor=white:box=1:boxcolor=black",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-g",
            "25",
            "-pix_fmt",
            "yuv420p",
        ],
        &path,
    );
    let timestamps = pts(&path);
    let truth = raw(&path, &[]);
    let mut p = project(&path, 6_000_000);
    let ranges = (0..9).map(|k| TimeRange { start_us: 400_000 + k * 600_000, end_us: 600_000 + k * 600_000 }).collect();
    p.apply(EditCmd::RippleDeleteRanges { ranges, keep_track_ids: None }).unwrap();
    assert_eq!(p.tracks[0].clips.len(), 10);
    let mut renderer = Renderer::new().unwrap();
    for playing in [false, true] {
        for t in (0..p.duration_us()).step_by(80_000) {
            let wait = if playing { Wait::Ready } else { Wait::Exact };
            let frame = renderer.render(&p, t, 96, 64, wait, playing).unwrap();
            // Playback also prefetches the pieces starting within the next second: up to three here.
            assert!(renderer.decoders() <= if playing { 4 } else { 1 }, "{} decoders at {t}", renderer.decoders());
            if playing {
                continue;
            }
            let clip = p.tracks[0].clips.iter().find(|c| c.contains(t)).unwrap();
            let source = nuzky_engine::effects::source_time(clip, t);
            let index = timestamps.iter().rposition(|&ts| ts <= source).unwrap();
            let error = mae(&frame, &truth[index * 96 * 64 * 4..(index + 1) * 96 * 64 * 4]);
            assert!(error < 3.0, "t={t} source={source}: MAE {error}");
        }
    }
}

/// Playing backwards across a cut into another file shows that file's last frame at once, as playing forwards
/// shows the next file's first frame: its decoder read it while the clip after the cut played. A preview that changes
/// its size then keeps that frame until one of the new size is decoded.
#[test]
fn playing_backwards_across_a_cut_shows_the_earlier_file_at_once() {
    if !available() {
        return;
    }
    let d = dir("backwards-across-a-cut");
    let (red, blue) = (d.join("red.mp4"), d.join("blue.mp4"));
    for (path, colour) in [(&red, "red"), (&blue, "blue")] {
        let source = format!("color=c={colour}:size=96x64:rate=25:duration=3");
        ff(&["-f", "lavfi", "-i", &source, "-c:v", "libx264", "-g", "25", "-pix_fmt", "yuv420p"], path);
    }
    let mut p = project(&red, 3_000_000);
    let second = nuzky_engine::media::probe(&blue, "qa-blue".into()).unwrap();
    p.tracks[0].clips.push(clip("qa-blue-clip", &second.id, 3_000_000, 3_000_000));
    p.assets.push(second);
    let red_after = |p: &nuzky_engine::model::Project, from: i64, at: i64| {
        let mut renderer = Renderer::new().unwrap();
        renderer.set_reverse(true);
        for t in (at + 40_000..=from).rev().step_by(40_000) {
            renderer.render(p, t, 192, 128, Wait::Ready, true).unwrap();
            std::thread::sleep(Duration::from_millis(40));
        }
        [(192, 128), (48, 32)].map(|(w, h)| {
            let frame = renderer.render(p, at, w, h, Wait::Ready, true).unwrap();
            frame.chunks(4).filter(|px| px[0] > 150 && px[2] < 100).count()
        })
    };
    let [red_pixels, resized] = red_after(&p, 5_000_000, 2_960_000);
    assert!(red_pixels * 10 > 192 * 128 * 9, "{red_pixels} of {} pixels are red at the cut", 192 * 128);
    assert!(resized * 10 > 48 * 32 * 9, "{resized} of {} pixels are red once the preview is smaller", 48 * 32);
    // A 2 s wipe shows the earlier file a second before the cut, from the wipe's first frame backwards.
    p.tracks[0].clips[1].transition_in =
        Some(nuzky_engine::model::Transition::new(nuzky_engine::model::TransitionKind::WipeLeft, 2_000_000));
    let [red_pixels, _] = red_after(&p, 5_500_000, 3_960_000);
    assert!(red_pixels > 100, "{red_pixels} pixels are red where the wipe starts");
}
