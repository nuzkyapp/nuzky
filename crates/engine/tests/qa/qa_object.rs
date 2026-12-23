//! Objects cut out of clips, with outlines written as following an object writes them, a white square moving fast over
//! grey being the object: every frame of a phone's sideways video gets its own, both ways in time from the mark and
//! however the clip plays, the preview and the export agree, and what is taken out shows what is behind.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::qa_support::*;
use nuzky_engine::export::{ExportOptions, export};
use nuzky_engine::media::probe;
use nuzky_engine::model::*;
use nuzky_engine::object::{self, Frames, From, Outline, Seen, Writer};
use nuzky_engine::{Pending, Renderer, Wait};

const W: u32 = 360;
const H: u32 = 640;
const SQUARE: i64 = 120;
const TOP: i64 = 260;
const STEP: i64 = 30;
const EDGE: i64 = 8;
const SIDE: u32 = 256;

/// The square over grey at 30 fps, stored sideways in HEVC with a rotation and frames left out, as phones record.
fn phone_video(dir: &Path) -> std::path::PathBuf {
    let (sideways, out) = (dir.join("sideways.mov"), dir.join("phone.mov"));
    let picture = format!("color=0x505050:s={W}x{H}:r=30:d=5");
    let square = format!("color=white:s={SQUARE}x{SQUARE}:r=30:d=5");
    let moves = format!("[0:v][1:v]overlay=x='20+{STEP}*mod(n\\,8)':y={TOP},transpose=2,select='lt(mod(n\\,5)\\,3)'");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            &picture,
            "-f",
            "lavfi",
            "-i",
            &square,
            "-filter_complex",
            &moves,
            "-fps_mode",
            "vfr",
            "-c:v",
            "libx265",
            "-preset",
            "veryfast",
            "-x265-params",
            "log-level=error:crf=10",
            "-tag:v",
            "hvc1",
            "-pix_fmt",
            "yuv420p",
        ],
        &sideways,
    );
    ff(&["-display_rotation:v:0", "-90", "-i", sideways.to_str().unwrap(), "-c", "copy"], &out);
    out
}

/// Follows the bright square along every track the project needs, in the order the model would see the frames.
fn follow(cache: &Path, project: &Project) {
    for (asset, tracks) in object::missing(cache, project) {
        for track in tracks {
            let mut frames = Frames::open(&asset, SIDE).unwrap();
            let [size, upright] = frames.sizes();
            let mut writer = Writer::new(cache, &asset, &track, size, track.chunks()[0]).unwrap();
            frames.start(From::Mark(track.mark.at_us), track.backward).unwrap();
            while let Some((t_us, square)) = frames.next_frame().unwrap() {
                if object::past(&track, t_us) && !track.backward {
                    break;
                }
                let grid: Vec<f32> = square.as_chunks::<4>().0.iter().map(|p| p[0] as f32 - 168.0).collect();
                let picture: Vec<u8> = (0..upright.0 * upright.1)
                    .flat_map(|i| {
                        let (x, y) = (i % upright.0 * SIDE / upright.0, i / upright.0 * SIDE / upright.1);
                        square[(y * SIDE + x) as usize * 4..][..4].to_vec()
                    })
                    .collect();
                let alpha = object::outline(&grid, SIDE as usize, &picture, upright);
                writer.add(&Outline { t_us, alpha: frames.stored(&alpha), seen: Seen::Sure }).unwrap();
                if object::past(&track, t_us) {
                    break;
                }
            }
            writer.finish(track.to).unwrap();
        }
    }
    assert!(object::missing(cache, project).is_empty());
}

/// Pixels that do not show `inside` where the square is in the clip as recorded, or `outside` elsewhere, but for its
/// edge.
fn wrong(shown: &[u8], recorded: &[u8], inside: [u8; 3], outside: [u8; 3]) -> usize {
    let row = (TOP + SQUARE / 2) as usize * W as usize;
    let x0 = (0..W as usize).find(|x| recorded[(row + x) * 4] > 168).expect("the square is in every frame") as i64;
    let off = |p: &[u8], c: [u8; 3]| (0..3).any(|i| p[i].abs_diff(c[i]) > 60);
    let wrong = |(i, p): (usize, &[u8; 4])| {
        let (x, y) = ((i as u32 % W) as i64, (i as u32 / W) as i64);
        let within = |m: i64| x >= x0 + m && x < x0 + SQUARE - m && y >= TOP + m && y < TOP + SQUARE - m;
        if within(EDGE) { off(p, inside) } else { !within(-EDGE) && off(p, outside) }
    };
    shown.as_chunks::<4>().0.iter().enumerate().filter(|(i, p)| wrong((*i, p))).count()
}

#[test]
fn an_object_is_cut_out_of_every_frame_alike_in_the_preview_and_the_export() {
    if !available() {
        return;
    }
    const WHITE: [u8; 3] = [255; 3];
    const GREY: [u8; 3] = [80; 3];
    const GREEN: [u8; 3] = [0, 255, 0];
    let dir = dir("object");
    let cache = dir.join("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let asset = probe(&phone_video(&dir), "a".into()).unwrap();
    assert_eq!((asset.width, asset.height, asset.rotation), (W, H, 90), "{asset:?}");
    let mut project = Project::new("object");
    (project.canvas.width, project.canvas.height) = (W, H);
    project.assets.push(asset.clone());
    project.tracks[0].clips.push(clip("c", "a", 0, asset.duration_us));
    let recorded = project.clone();
    let mark = CutoutMark { at_us: 2_700_000, add: vec![[0.5, 0.5]], remove: Vec::new() };
    let cut = |project: &mut Project, remove: bool, fill: Background| {
        let ClipContent::Media { cutout, background, .. } = &mut project.tracks[0].clips[0].content else { panic!() };
        *cutout = Cutout::Object { marks: vec![mark.clone()], remove };
        *background = fill;
    };
    let green = || Background::Color { color: "#00ff00".into() };
    cut(&mut project, false, green());

    // Nothing is followed yet: an export refuses and the preview shows the clip as recorded.
    let out = dir.join("out.mp4");
    let _ = std::fs::remove_file(&out);
    let (options, never) = (ExportOptions::default(), AtomicBool::new(false));
    let error = export(&project, &cache, &out, &options, &never, |_| {}).unwrap_err();
    assert!(format!("{error:#}").starts_with("OBJECT_MISSING") && !out.exists(), "{error:#}");
    let mut preview = Renderer::new().unwrap();
    preview.use_mattes(cache.clone(), Pending::Original);
    let mut draw = |project: &Project, t: i64| preview.render(project, t, W, H, Wait::Exact, false).unwrap();
    assert_eq!(wrong(&draw(&project, 0), &draw(&recorded, 0), WHITE, GREY), 0);

    follow(&cache, &project);
    let times: Vec<i64> = (0..29).map(|i| i * 166_667).collect();
    for &t in &times {
        let plain = draw(&recorded, t);
        assert_eq!(wrong(&draw(&project, t), &plain, WHITE, GREEN), 0, "kept at {t}");
    }
    export(&project, &cache, &out, &options, &never, |_| {}).unwrap();
    let exported = raw(&out, &[]);
    let frames = exported.as_chunks::<{ (W * H * 4) as usize }>().0;
    for i in [0, 40, 80, 82, 120] {
        let plain = draw(&recorded, i * 33_334);
        assert_eq!(wrong(&frames[i as usize], &plain, WHITE, GREEN), 0, "exported frame {i}");
    }

    // Taken out instead, the same outlines leave the rest of the picture, and nothing behind it shows the canvas.
    project.canvas.background = "#00ff00".into();
    cut(&mut project, true, Background::None);
    assert!(object::missing(&cache, &project).is_empty());
    for &t in &times {
        let plain = draw(&recorded, t);
        assert_eq!(wrong(&draw(&project, t), &plain, GREEN, GREY), 0, "taken out at {t}");
    }

    // Played backwards the clip shows other frames at other times, each still with its own outline.
    let mut backward = project.clone();
    for p in [&mut backward, &mut project] {
        let ClipContent::Media { reverse, .. } = &mut p.tracks[0].clips[0].content else { panic!() };
        *reverse = true;
    }
    let ClipContent::Media { cutout, .. } = &mut backward.tracks[0].clips[0].content else { panic!() };
    *cutout = Cutout::None;
    for &t in &times[..20] {
        let plain = draw(&backward, t);
        assert_eq!(wrong(&draw(&project, t), &plain, GREEN, GREY), 0, "backwards at {t}");
    }
}
