use crate::qa_support::*;
use nuzky_engine::{
    Pending, Renderer, Wait,
    edit::TimeRange,
    enhance::{self, Made, enlarged},
    export::{ExportOptions, export},
    matte,
    media::probe,
    model::*,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const W: u32 = 180;
const H: u32 = 320;

/// A moving pattern as a phone records it: HEVC on its side, with every fourth frame missing, 5 s long.
fn phone(dir: &Path) -> PathBuf {
    let sideways = dir.join("sideways.mov");
    let pattern = format!("testsrc2=s={H}x{W}:r=30:d=5,select='mod(n\\,4)'");
    let encode = ["-c:v", "libx265", "-preset", "ultrafast", "-tag:v", "hvc1", "-pix_fmt", "yuv420p"];
    let from = ["-f", "lavfi", "-i", &pattern, "-fps_mode", "vfr"];
    ff(&[&from[..], &encode, &["-x265-params", "log-level=error:crf=12"]].concat(), &sideways);
    let out = dir.join("phone.mov");
    ff(&["-display_rotation:v:0", "-90", "-i", sideways.to_str().unwrap(), "-c", "copy"], &out);
    out
}

/// Stands in for the model: the picture enlarged with its colours inverted, so a frame tells which file it is from.
fn inverted(rgba: &[u8], (w, h): (u32, u32), _first: bool) -> anyhow::Result<Made> {
    let (ew, eh) = enlarged((w, h));
    let at = |x: u32, y: u32| ((y * h / eh * w + x * w / ew) * 4) as usize;
    let pixel = |i: usize| [255 - rgba[i], 255 - rgba[i + 1], 255 - rgba[i + 2], 255];
    let rgba = (0..eh).flat_map(|y| (0..ew).flat_map(move |x| pixel(at(x, y)))).collect();
    Ok(Made { rgba, gain: 2.0 })
}

/// The copy shows the frames of the original at their own times, across the files it is kept in and from a jump into any
/// of them; until all of it is made the clip shows the original, and stopping keeps what is done.
#[test]
fn an_enhanced_phone_clip_shows_its_copy_frame_for_frame_once_all_of_it_is_made() {
    if !available() {
        return;
    }
    let dir = dir("enhance");
    let cache = dir.join("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let asset = probe(&phone(&dir), "a".into()).unwrap();
    assert_eq!((asset.width, asset.height, asset.rotation), (W, H, 90), "{asset:?}");
    let mut recorded = Project::new("enhance");
    (recorded.canvas.width, recorded.canvas.height) = (W, H);
    // From 1 s to 4.5 s of the file, so three files of the copy and none past them.
    let mut c = clip("c", &asset.id, 0, 3_500_000);
    if let ClipContent::Media { source_in_us, .. } = &mut c.content {
        *source_in_us = 1_000_000;
    }
    recorded.assets.push(asset);
    recorded.tracks[0].clips.push(c);
    let mut project = recorded.clone();
    if let ClipContent::Media { enhance, .. } = &mut project.tracks[0].clips[0].content {
        *enhance = true;
    }
    let frame = |renderer: &mut Renderer, project: &Project, t: i64| {
        renderer.render(project, t, W, H, Wait::Exact, false).unwrap()
    };
    let negative = |rgba: Vec<u8>| -> Vec<u8> {
        rgba.as_chunks::<4>().0.iter().flat_map(|p| [255 - p[0], 255 - p[1], 255 - p[2], 255]).collect()
    };
    let started = || {
        let mut renderer = Renderer::new().unwrap();
        renderer.use_mattes(cache.clone(), Pending::Fail);
        renderer
    };

    let missing = enhance::missing(&cache, &project);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].1, BTreeSet::from([0, 1, 2]));
    let (asset, chunks) = &missing[0];
    let stopped = enhance::prepare(&cache, asset, chunks, &mut inverted, &mut |p| {
        anyhow::ensure!(p < 0.6, "CANCELLED: job cancelled");
        Ok(())
    });
    assert!(stopped.unwrap_err().to_string().starts_with("CANCELLED"));
    assert_eq!(enhance::missing(&cache, &project)[0].1, BTreeSet::from([1, 2]));
    let unfinished =
        |file: std::io::Result<std::fs::DirEntry>| file.unwrap().path().extension() == Some("part".as_ref());
    assert!(!std::fs::read_dir(cache.join("enhanced")).unwrap().any(unfinished), "stopping left an unfinished file");
    let mut renderer = started();
    assert!(mae(&frame(&mut renderer, &project, 500_000), &frame(&mut renderer, &recorded, 500_000)) < 0.5);

    enhance::prepare(&cache, asset, chunks, &mut inverted, &mut |_| Ok(())).unwrap();
    matte::check(&cache, &project).unwrap();
    assert_eq!(enhance::gain(&cache, &project, "c"), Some(2.0));
    // Forwards over both joins, then jumps into the files, just before, at and just after where they begin.
    let steps = (0..100).map(|i| 200_000 + i * 33_000);
    let jumps = [3_400_000, 1_000_000, 999_000, 3_001_000, 0, 2_990_000];
    for t in steps.chain(jumps) {
        let off = mae(&frame(&mut renderer, &project, t), &negative(frame(&mut renderer, &recorded, t)));
        // The frame next to it differs by more than 8.
        assert!(off < 4.0, "{t}: {off}");
    }

    // Cuts of one file whose copy has a gap between them: the last takes nothing over from the first, which ends right
    // before the gap.
    let mut cuts = recorded.clone();
    let cut = |id: &str, start: i64, from: i64, length: i64| {
        let mut c = clip(id, "a", start, length);
        if let ClipContent::Media { source_in_us, enhance, .. } = &mut c.content {
            (*source_in_us, *enhance) = (from, true);
        }
        c
    };
    // The last plays backwards to right after the start of its first file, before which nothing is made.
    let mut backwards = cut("z", 2_850_000, 4_050_000, 900_000);
    if let ClipContent::Media { reverse, .. } = &mut backwards.content {
        *reverse = true;
    }
    cuts.tracks[0].clips = vec![cut("x", 0, 0, 1_950_000), cut("y", 1_950_000, 4_000_000, 900_000), backwards];
    let mut plain = cuts.clone();
    for c in &mut plain.tracks[0].clips {
        if let ClipContent::Media { enhance, .. } = &mut c.content {
            *enhance = false;
        }
    }
    drop(renderer);
    std::fs::remove_dir_all(&cache).unwrap();
    for (asset, chunks) in enhance::missing(&cache, &cuts) {
        assert_eq!(chunks, BTreeSet::from([0, 2]));
        enhance::prepare(&cache, &asset, &chunks, &mut inverted, &mut |_| Ok(())).unwrap();
    }
    let mut renderer = started();
    for t in (0..111).map(|i| i * 33_333) {
        let off = mae(&frame(&mut renderer, &cuts, t), &negative(frame(&mut renderer, &plain, t)));
        assert!(off < 4.0, "cuts at {t}: {off}");
    }
}

/// A part of the timeline goes out as soon as the clips it shows are enhanced, those a transition brings into it included.
#[test]
fn an_export_of_a_part_waits_only_for_the_enhanced_clips_it_shows() {
    if !available() {
        return;
    }
    let dir = dir("enhance-part");
    let cache = dir.join("cache");
    let _ = std::fs::remove_dir_all(&cache);
    let mut project = Project::new("part");
    (project.canvas.width, project.canvas.height) = (W, H);
    project.assets.push(probe(&phone(&dir), "a".into()).unwrap());
    let cut = |id: &str, start: i64, from: i64| {
        let mut c = clip(id, "a", start, 900_000);
        if let ClipContent::Media { source_in_us, enhance, .. } = &mut c.content {
            (*source_in_us, *enhance) = (from, true);
        }
        c
    };
    project.tracks[0].clips = vec![cut("x", 0, 0), cut("y", 900_000, 4_000_000)];
    enhance::prepare(&cache, &project.assets[0], &BTreeSet::from([2]), &mut inverted, &mut |_| Ok(())).unwrap();

    let run = |project: &Project, range: Option<(i64, i64)>| {
        let range = range.map(|(start_us, end_us)| TimeRange { start_us, end_us });
        let options = ExportOptions { range, replace_existing: true, ..ExportOptions::default() };
        export(project, &cache, &dir.join("part.mp4"), &options, &AtomicBool::new(false), |_| {})
    };
    run(&project, Some((900_000, 1_800_000))).unwrap();
    let waits = |project: &Project, range| {
        assert!(format!("{:#}", run(project, range).unwrap_err()).starts_with("ENHANCE_MISSING"), "{range:?}");
    };
    waits(&project, Some((800_000, 1_800_000)));
    waits(&project, None);
    project.tracks[0].clips[1].transition_in = Some(Transition::new(TransitionKind::Dissolve, 400_000));
    waits(&project, Some((900_000, 1_800_000)));
    run(&project, Some((1_100_000, 1_800_000))).unwrap();
}
