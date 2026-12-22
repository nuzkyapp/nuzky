//! Looks at phone video against FFmpeg: a sideways HEVC file with a display rotation and one with a variable frame rate.
//! Run it with `scripts/isolated.sh cargo test --workspace --test vision looks:: -- --ignored`.
use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use nuzky_engine::media::probe;
use nuzky_vision::looks::{self, Eyes, GRID};

fn output(program: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(program).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

/// The cells of the frame FFmpeg shows at `t`: the last one that started by then, upright.
fn reference(path: &str, t: i64) -> Vec<u8> {
    let entries = "packet=pts_time";
    let listed =
        output("ffprobe", &["-v", "error", "-select_streams", "v", "-show_entries", entries, "-of", "csv=p=0", path]);
    let mut starts: Vec<f64> =
        String::from_utf8(listed).unwrap().lines().filter_map(|l| l.trim_end_matches(',').parse().ok()).collect();
    starts.sort_by(f64::total_cmp);
    let index = starts.iter().filter(|&&s| s - starts[0] <= t as f64 / 1e6 + 1e-4).count() - 1;
    let filter = format!("select=eq(n\\,{index}),format=gbrp,scale={GRID}:{GRID}:flags=area");
    output(
        "ffmpeg",
        &["-v", "error", "-i", path, "-vf", &filter, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
    )
}

#[test]
#[ignore = "Requires the media from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn looks_at_phone_video_show_what_ffmpeg_shows() {
    let cache = std::env::temp_dir().join(nuzky_engine::edit::new_id());
    for name in ["talking-head.mov", "first-reel.mov", "phone_hevc_vfr.mov"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test").join(name);
        let asset = probe(&dunce::canonicalize(path).unwrap(), name.into()).unwrap();
        let times = [0, 1_500_000, 3_000_000];
        looks::look(&asset, &times, &cache, Path::new("/none"), Eyes::default(), &AtomicBool::new(false), &mut |_| {})
            .unwrap();
        let seen = looks::read(&cache, &asset);
        for t in times {
            let ours = &seen.looks[&t].cells;
            let off = |theirs: Vec<u8>| {
                assert_eq!(ours.len(), theirs.len());
                ours.iter().zip(&theirs).map(|(a, b)| f32::from(a.abs_diff(*b))).sum::<f32>() / ours.len() as f32
            };
            let (now, later) = (off(reference(&asset.path, t)), off(reference(&asset.path, t + 700_000)));
            eprintln!("{name} at {t}: {now} steps from FFmpeg, {later} from its frame 0.7 s later");
            // FFmpeg turns the test pattern's untagged colours into RGB otherwise, so that file only tells the moment.
            let pattern = name == "phone_hevc_vfr.mov";
            assert!(now < 2.0 || pattern, "{name} at {t}: {now} steps from FFmpeg");
            assert!(now < later || !pattern, "{name} at {t} shows another moment");
        }
    }
    std::fs::remove_dir_all(cache).unwrap();
}
