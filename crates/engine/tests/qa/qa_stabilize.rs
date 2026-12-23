use crate::qa_support::*;
use nuzky_engine::{
    Pending, Renderer, Wait, Whole,
    edit::EditCmd,
    export::{ExportOptions, export},
    key::pick_color,
    media::probe,
    model::*,
    stabilize,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const W: u32 = 360;
const H: u32 = 640;

/// A still pattern without a dark spot filmed by a shaking hand, as a phone records it: HEVC on its side, with every
/// seventh frame missing. `pan` is how far the hand also turns to the right, in pixels a second.
fn handheld(dir: &Path, name: &str, pan: u32) -> PathBuf {
    let sideways = dir.join(format!("sideways-{name}"));
    let pattern = "nullsrc=s=1200x900:r=30:d=0.03,geq=lum='150+45*sin(X/11)*cos(Y/17)+45*sin((X+2*Y)/29)*sin((X-Y)/7)'\
                   :cb=128:cr=128,loop=loop=119:size=1:start=0,setpts=N/30/TB";
    let shaken = format!(
        "crop={W}:{H}:x='300+{pan}*t+9*sin(11*t)+5*sin(31*t)':y='130+10*sin(9*t+1)+5*cos(37*t)':exact=1,\
         select='mod(n\\,7)',transpose=2"
    );
    let encode = ["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-pix_fmt", "yuv420p"];
    let from = ["-f", "lavfi", "-i", pattern, "-vf", &shaken, "-fps_mode", "vfr"];
    ff(&[&from[..], &encode, &["-x265-params", "log-level=error:crf=10"]].concat(), &sideways);
    let out = dir.join(name);
    ff(&["-display_rotation:v:0", "-90", "-i", sideways.to_str().unwrap(), "-c", "copy"], &out);
    out
}

fn stabilized(path: &Path, how: Stabilize) -> Project {
    let asset = probe(path, "a".into()).unwrap();
    assert_eq!((asset.width, asset.height, asset.rotation), (W, H, 90), "{asset:?}");
    let mut project = Project::new("stabilize");
    (project.canvas.width, project.canvas.height) = (W, H);
    let mut c = clip("c", &asset.id, 0, 3_600_000);
    if let ClipContent::Media { stabilize, .. } = &mut c.content {
        *stabilize = how;
    }
    project.assets.push(asset);
    project.tracks[0].clips.push(c);
    project
}

fn prepare(cache: &Path, project: &Project) {
    for (asset, chunks) in stabilize::missing(cache, project) {
        stabilize::prepare(cache, &asset, &chunks, &mut |_| Ok(())).unwrap();
    }
}

fn frame(renderer: &mut Renderer, project: &Project, t: i64) -> Vec<u8> {
    renderer.render(project, t, W, H, Wait::Exact, false).unwrap()
}

/// The darkest pixel of the picture's edges: the pattern has none under 40, an empty edge shows the black canvas.
fn darkest_edge(rgba: &[u8]) -> u8 {
    let edge = |i: usize| {
        let (x, y) = (i as u32 % W, i as u32 / W);
        x == 0 || y == 0 || x == W - 1 || y == H - 1
    };
    let pixels = rgba.as_chunks::<4>().0.iter().enumerate().filter(|(i, _)| edge(*i));
    pixels.map(|(_, p)| p[1]).min().unwrap()
}

#[test]
fn a_shaky_phone_video_stands_still_across_a_split_and_a_speed_change_in_the_preview_and_the_export() {
    if !available() {
        return;
    }
    let dir = dir("stabilize");
    let cache = dir.join("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let mut project = stabilized(&handheld(&dir, "shaky.mov", 0), Stabilize::Tripod);
    let mut recorded = project.clone();
    if let ClipContent::Media { stabilize, .. } = &mut recorded.tracks[0].clips[0].content {
        *stabilize = Stabilize::None;
    }

    // Until it is measured the preview shows the clip as recorded, and an export refuses.
    let mut preview = Renderer::new().unwrap();
    preview.use_mattes(cache.clone(), Pending::Original);
    assert_eq!(frame(&mut preview, &project, 500_000), frame(&mut preview, &recorded, 500_000));
    let mut strict = Renderer::new().unwrap();
    strict.use_mattes(cache.clone(), Pending::Fail);
    let error = strict.render(&project, 0, W, H, Wait::Exact, false).unwrap_err();
    assert!(format!("{error:#}").starts_with("MOTION_MISSING"), "{error:#}");
    let out = dir.join("out.mp4");
    let _ = std::fs::remove_file(&out);
    let run =
        |project: &Project| export(project, &cache, &out, &ExportOptions::default(), &AtomicBool::new(false), |_| {});
    let error = run(&project).unwrap_err();
    assert!(format!("{error:#}").starts_with("MOTION_MISSING"), "{error:#}");

    // Split in two, the second part twice as fast: still one steady camera, measured once.
    prepare(&cache, &project);
    project.apply(EditCmd::SplitClip { clip_id: "c".into(), at_us: 1_800_000 }).unwrap();
    let second = project.tracks[0].clips[1].id.clone();
    let speed: EditCmd =
        serde_json::from_value(serde_json::json!({"type": "updateClip", "clipId": second, "speed": 2.0})).unwrap();
    project.apply(speed).unwrap();
    assert!(stabilize::missing(&cache, &project).is_empty());

    let first = frame(&mut strict, &project, 0);
    let times: Vec<i64> = (1..13).map(|i| i * 200_000).collect();
    for &t in &times {
        let steady = frame(&mut strict, &project, t);
        assert!(mae(&first, &steady) < 3.0, "at {t}: {}", mae(&first, &steady));
        assert!(darkest_edge(&steady) > 40, "an empty edge at {t}: {}", darkest_edge(&steady));
        assert_eq!(steady, frame(&mut preview, &project, t), "the preview at {t}");
    }
    let shaken: f64 = times.iter().map(|&t| mae(&frame(&mut preview, &recorded, t), &first)).sum();
    assert!(shaken / times.len() as f64 > 15.0, "the recording shakes: {shaken}");

    // While a chroma key's colour is picked, a click takes the colour that shows under it.
    let whole = |steady| Some(Whole { clip_id: "c".into(), steady });
    preview.set_unkeyed(whole(false));
    let shown = frame(&mut preview, &project, 1_000_000);
    let spots: Vec<(u32, u32)> = (1..9).flat_map(|x| (1..9).map(move |y| (x * W / 9, y * H / 9))).collect();
    let off = spots.iter().map(|&(x, y)| {
        let at = [(x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32];
        let picked = parse_color(&pick_color(&cache, &project, "c", 1_000_000, at).unwrap())[1] * 255.0;
        (picked - f32::from(shown[((y * W + x) * 4 + 1) as usize])).abs()
    });
    let off = off.sum::<f32>() / spots.len() as f32;
    assert!(off < 10.0, "a click takes another colour than it shows: {off}");

    // A mask lies on the steady picture, so it is drawn over that one, without the masks there are.
    let mut masked = project.clone();
    if let ClipContent::Media { transform, .. } = &mut masked.tracks[0].clips[0].content {
        transform.masks =
            serde_json::from_value(serde_json::json!([{"kind": "circle", "width": 0.2, "height": 0.2}])).unwrap();
    }
    preview.set_unkeyed(whole(true));
    assert_eq!(frame(&mut preview, &masked, 1_000_000), frame(&mut strict, &project, 1_000_000));

    run(&project).unwrap();
    let exported = raw(&out, &[]);
    let size = (W * H * 4) as usize;
    for (n, picture) in exported.chunks_exact(size).enumerate().step_by(9) {
        let t = (n as f64 * project.frame_duration_us()) as i64;
        assert!(mae(picture, &frame(&mut strict, &project, t)) < 4.0, "exported frame {n}");
    }
}

#[test]
fn a_pan_goes_on_without_the_shake() {
    if !available() {
        return;
    }
    let dir = dir("stabilize");
    let cache = dir.join("cache-pan");
    let _ = std::fs::remove_dir_all(&cache);
    let project = stabilized(&handheld(&dir, "pan.mov", 90), Stabilize::Smooth { strength: 0.5 });
    prepare(&cache, &project);
    let result = stabilize::Cameras::new(cache.clone()).result(&project, &project.tracks[0].clips[0]).unwrap();
    assert!(result.zoom > 1.01 && result.zoom <= 1.15, "{result:?}");
    assert!(result.shake_after < result.shake_before / 20.0, "{result:?}");
    // The picture moves on as the camera turned: 90 px a second, a little more for the zoom.
    let mut renderer = Renderer::new().unwrap();
    renderer.use_mattes(cache, Pending::Fail);
    let mut at = |t: i64| frame(&mut renderer, &project, t);
    let (a, b) = (at(1_500_000), at(1_900_000));
    let moved = |by: usize| {
        let row = |p: &[u8], x: usize, y: usize| p[(y * W as usize + x) * 4 + 1] as f64;
        let points = (100..540).step_by(3).flat_map(|y| (60..240).step_by(3).map(move |x| (x, y)));
        points.map(|(x, y)| (row(&a, x + by, y) - row(&b, x, y)).abs()).sum::<f64>()
    };
    let best = (0..80).min_by(|&x, &y| moved(x).total_cmp(&moved(y))).unwrap();
    assert!((34..=44).contains(&best), "moved {best} px in 0.4 s");
}
