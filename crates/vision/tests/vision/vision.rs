//! Cover frames and subject masks on a real face with the real models. The face is the NASA
//! interview in scripts/fixtures.sh; run it with
//! `scripts/isolated.sh cargo test --workspace --test vision vision:: -- --ignored`.
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use nuzky_engine::{
    Pending, Project, Renderer, Wait,
    edit::EditCmd,
    media::probe,
    model::{Background, ClipContent, TrackKind},
};
use nuzky_vision::{Candidate, segment_subject, thumbnail_frames};

fn fixture(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test").join(name);
    dunce::canonicalize(&path).unwrap_or_else(|_| panic!("{} is missing: run scripts/fixtures.sh", path.display()))
}

fn models() -> PathBuf {
    let data = std::env::var_os("XDG_DATA_HOME").expect("run with scripts/isolated.sh");
    PathBuf::from(data).join("nuzky/models")
}

/// A 1080×1920 main track of `(file, source in, source out)` pieces, back to back.
fn timeline(pieces: &[(&str, i64, i64)]) -> Project {
    let mut project = Project::new("covers");
    for (i, &(name, from, to)) in pieces.iter().enumerate() {
        let id = format!("asset-{i}");
        project.apply(EditCmd::AddAssets { assets: vec![probe(&fixture(name), id.clone()).unwrap()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: id, start_us: None, track_id: None }).unwrap();
        let clip = project.tracks.iter_mut().find(|t| t.kind == TrackKind::Video).unwrap().clips.last_mut().unwrap();
        if let ClipContent::Media { source_in_us, .. } = &mut clip.content {
            *source_in_us = from;
        }
        clip.duration_us = to - from;
    }
    let main = project.tracks.iter_mut().find(|t| t.kind == TrackKind::Video).unwrap();
    let mut start = 0;
    for clip in &mut main.clips {
        clip.start_us = start;
        start += clip.duration_us;
    }
    assert_eq!((project.canvas.width, project.canvas.height), (1080, 1920));
    project
}

fn frames(project: &Project) -> Vec<Candidate> {
    thumbnail_frames(project, &models(), None, &AtomicBool::new(false), &mut |_, _| {}).unwrap()
}

fn summary(candidates: &[Candidate]) -> String {
    candidates.iter().map(|c| format!("{} {:.3} {:?}\n", c.time_us, c.score, c.parts)).collect()
}

/// The same take played on over a cut, then with the second piece moved a tenth of the canvas to the right.
#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn a_join_says_how_far_the_head_jumps() {
    let mut project = timeline(&[("close-head.mp4", 0, 2_000_000), ("close-head.mp4", 2_000_000, 4_000_000)]);
    let join = |project: &Project| {
        nuzky_vision::joins::joins(project, &[2_000_000], &models(), &AtomicBool::new(false), &mut |_| {}).unwrap()[0]
            .clone()
    };
    let played_on = join(&project);
    assert!(played_on.moves.unwrap() < 0.01 && played_on.changed < 0.1, "{played_on:?}");
    let ClipContent::Media { transform, .. } = &mut project.tracks[0].clips[1].content else { panic!() };
    transform.x = 0.1;
    let moved = join(&project);
    assert!((moved.moves.unwrap() - 0.1).abs() < 0.015, "{moved:?}");
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn open_eyes_win_over_a_blink_and_a_blur() {
    // [0,3) s open eyes blurred, [3,6) the blink, [6,12) sharp open eyes.
    let candidates = frames(&timeline(&[("face-thumb.mp4", 0, 12_000_000)]));
    let report = summary(&candidates);
    let part = |c: &Candidate, name: &str| c.parts[name];
    let segment = |c: &Candidate| c.time_us / 3_000_000;
    let scores = |keep: fn(i64) -> bool| candidates.iter().filter(move |c| keep(segment(c))).map(|c| c.score);
    assert!(segment(&candidates[0]) >= 2, "a sharp open-eyed frame wins:\n{report}");
    let worst_open = scores(|s| s >= 2).fold(f32::MAX, f32::min);
    let best_blurred = scores(|s| s == 0).fold(f32::MIN, f32::max);
    let best_blink = scores(|s| s == 1).fold(f32::MIN, f32::max);
    assert!(best_blurred > f32::MIN && best_blink > f32::MIN, "every segment is offered:\n{report}");
    assert!(worst_open > best_blurred && worst_open > best_blink, "{report}");
    for c in &candidates {
        match segment(c) {
            0 => assert!(part(c, "sharpness") < 0.3 && part(c, "eyes_open") > 0.9, "blurred: {report}"),
            1 => assert!(part(c, "eyes_open") < 0.5, "blink: {report}"),
            _ => assert!(part(c, "sharpness") > 0.9 && part(c, "eyes_open") > 0.9, "open: {report}"),
        }
        assert_eq!(c.faces.len(), 1, "{report}");
    }
    // Candidates are best first and at least 2 s apart.
    assert!(candidates.windows(2).all(|w| w[0].score >= w[1].score), "{report}");
    for (i, a) in candidates.iter().enumerate() {
        assert!(candidates[i + 1..].iter().all(|b| (a.time_us - b.time_us).abs() >= 2_000_000), "{report}");
    }
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn frames_beside_a_cut_are_not_offered() {
    // The only open eyes are 0.8 s between two cuts; every frame of them is within 0.4 s of one.
    let project = timeline(&[
        ("face-thumb.mp4", 3_000_000, 6_000_000),
        ("face-thumb.mp4", 6_000_000, 6_800_000),
        ("face-thumb.mp4", 3_000_000, 6_000_000),
    ]);
    let candidates = frames(&project);
    let report = summary(&candidates);
    assert!(!candidates.is_empty(), "the blinks away from the cuts are offered");
    for c in &candidates {
        for cut in [0, 3_000_000, 3_800_000, 6_800_000] {
            assert!((c.time_us - cut).abs() >= 400_000, "{} is beside the cut at {cut}:\n{report}", c.time_us);
        }
        assert!(c.parts["eyes_open"] < 0.5, "only blinks are settled:\n{report}");
    }
}

/// The hand-drawn outline of the person in face-open.png, filled.
fn reference(width: u32, height: u32) -> Vec<bool> {
    let data: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/face-open-person.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!((data["width"].as_u64(), data["height"].as_u64()), (Some(width as u64), Some(height as u64)));
    let polygon: Vec<(f32, f32)> = data["polygon"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32))
        .collect();
    let mut inside = vec![false; (width * height) as usize];
    for y in 0..height {
        let cy = y as f32 + 0.5;
        // Even-odd crossings of this row, sorted, fill between pairs.
        let mut xs: Vec<f32> = polygon
            .iter()
            .zip(polygon.iter().cycle().skip(1))
            .filter(|((_, y0), (_, y1))| (*y0 <= cy) != (*y1 <= cy))
            .map(|((x0, y0), (x1, y1))| x0 + (cy - y0) / (y1 - y0) * (x1 - x0))
            .collect();
        xs.sort_by(f32::total_cmp);
        for pair in xs.as_chunks::<2>().0 {
            for x in 0..width {
                let cx = x as f32 + 0.5;
                if cx >= pair[0] && cx < pair[1] {
                    inside[(y * width + x) as usize] = true;
                }
            }
        }
    }
    inside
}

fn read_mask(path: &Path) -> (u32, u32, Vec<u8>) {
    let mut reader =
        png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap())).read_info().unwrap();
    let mut alpha = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut alpha).unwrap();
    assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Grayscale, png::BitDepth::Eight));
    (info.width, info.height, alpha)
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn the_mask_follows_the_person() {
    let cache =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tmp-test/vision-cache-{}", std::process::id()));
    let cancel = AtomicBool::new(false);
    let still = timeline(&[("face-open.png", 0, 3_000_000)]);
    let mask = segment_subject(&still, 1_000_000, &models(), &cache, &cancel, &mut |_| {}).unwrap();
    assert!(!mask.cached && mask.person, "{mask:?}");
    let (width, height, alpha) = read_mask(&mask.path);
    assert_eq!((width, height), (1080, 1920));
    let person = reference(width, height);
    let (both, either) = alpha.iter().zip(&person).fold((0u32, 0u32), |(both, either), (&a, &p)| {
        let m = a >= 128;
        (both + (m && p) as u32, either + (m || p) as u32)
    });
    let iou = both as f32 / either as f32;
    assert!(iou > 0.95, "IoU {iou} against the hand-drawn outline");
    let share = person.iter().filter(|&&p| p).count() as f32 / person.len() as f32;
    assert!((mask.subject_share - share).abs() < 0.03, "{mask:?} against {share}");

    // The same frame comes from the cache; another frame is masked anew.
    let again = segment_subject(&still, 2_000_000, &models(), &cache, &cancel, &mut |_| {}).unwrap();
    assert!(again.cached && again.path == mask.path, "{again:?}");
    let blink = timeline(&[("face-blink.png", 0, 3_000_000)]);
    let other = segment_subject(&blink, 1_000_000, &models(), &cache, &cancel, &mut |_| {}).unwrap();
    assert!(!other.cached && other.path != mask.path, "{other:?}");
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
fn missing_models_fail_with_a_code_before_any_work() {
    let empty = std::env::temp_dir().join(format!("nuzky-no-models-{}", std::process::id()));
    let project = Project::new("empty");
    let error = thumbnail_frames(&project, &empty, None, &AtomicBool::new(false), &mut |_, _| {}).unwrap_err();
    assert!(format!("{error:#}").starts_with("MODEL_MISSING: face detector"), "{error:#}");
    let error = segment_subject(&project, 0, &empty, &empty, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
    assert!(format!("{error:#}").contains("subject mask (birefnet-lite.onnx)"), "{error:#}");
    let asset = nuzky_engine::model::Asset {
        id: "a".into(),
        name: "a.mp4".into(),
        path: empty.join("a.mp4").to_string_lossy().into(),
        kind: nuzky_engine::model::AssetKind::Video,
        duration_us: 1_000_000,
        width: 1080,
        height: 1920,
        fps: 30.0,
        has_audio: false,
        rotation: 0,
        mirror: false,
        credit: None,
        part: None,
    };
    let chunks = std::collections::BTreeSet::from([0]);
    let error =
        nuzky_vision::matte::prepare_file(&asset, &chunks, &empty, &empty, &AtomicBool::new(false), &mut |_| {})
            .unwrap_err();
    assert!(format!("{error:#}").contains("person outline (rvm-mobilenetv3.onnx)"), "{error:#}");
}

/// A clip of `name` from `from` to `to` with `background`, rendered strictly, after finding the person with the
/// real model.
fn background_clip(name: &str, from: i64, to: i64, background: Background, cache: &Path) -> (Project, Renderer) {
    let mut project = timeline(&[(name, from, to)]);
    let clip = &mut project.tracks[0].clips[0];
    if let ClipContent::Media { background: b, .. } = &mut clip.content {
        *b = background;
    }
    nuzky_vision::matte::prepare(&project, cache, &models(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    assert!(nuzky_engine::matte::missing(cache, &project).is_empty());
    let mut renderer = Renderer::new().unwrap();
    renderer.use_mattes(cache.to_path_buf(), Pending::Fail);
    (project, renderer)
}

/// Pure green is what shows behind the person.
fn is_green(p: &[u8]) -> bool {
    p[1] > 200 && p[0] < 80 && p[2] < 80
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn a_background_goes_behind_the_person_along_their_outline_and_holds_still() {
    let cache =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tmp-test/matte-cache-{}", std::process::id()));
    let green = Background::Color { color: "#00ff00".into() };
    // face-thumb.mp4 from 6 s on is face-open.png held still: the outline drawn by hand on it is the reference.
    let (project, mut renderer) = background_clip("face-thumb.mp4", 6_000_000, 12_000_000, green.clone(), &cache);
    let frame = renderer.render(&project, 1_500_000, 1080, 1920, Wait::Exact, false).unwrap();
    let person = reference(1080, 1920);
    let (both, either) = frame.as_chunks::<4>().0.iter().zip(&person).fold((0u32, 0u32), |(both, either), (p, &r)| {
        let m = !is_green(p);
        (both + (m && r) as u32, either + (m || r) as u32)
    });
    let iou = both as f32 / either as f32;
    eprintln!("still: IoU {iou:.4} against the hand-drawn outline");
    assert!(iou > 0.99, "IoU {iou} against the hand-drawn outline");
    // The same picture frame after frame: no pixel of the outline changes visibly, by a quarter of its cover.
    let at = |renderer: &mut Renderer, t: i64| -> Vec<u8> {
        renderer
            .render(&project, t, 270, 480, Wait::Exact, false)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(cover_over_green)
            .collect()
    };
    let first = at(&mut renderer, 300_000);
    for t in (333_333..5_000_000).step_by(333_333) {
        let moved = at(&mut renderer, t).iter().zip(&first).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        assert!(moved <= 20, "{moved} pixels of the outline moved at {t} us on a still picture");
    }

    // A phone video of the person talking, stored sideways: the outline follows them without flicker. Flicker is
    // the outline changing where the picture did not.
    let (project, mut renderer) = background_clip("talking-head.mov", 0, 8_000_000, green, &cache);
    let (w, h) = (270usize, 480usize);
    let source = nuzky_engine::matte::without_backgrounds(&project);
    let mut plain = Renderer::new().unwrap();
    let (mut changed, mut band, mut previous) = (0f64, 0u64, None::<(Vec<u8>, Vec<u8>)>);
    for i in 0..240 {
        let t = i * 33_333 + 16_000;
        let alpha: Vec<u8> = renderer
            .render(&project, t, w as u32, h as u32, Wait::Exact, false)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(cover_over_green)
            .collect();
        let picture: Vec<u8> = plain
            .render(&source, t, w as u32, h as u32, Wait::Exact, false)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| ((p[0] as u32 * 2 + p[1] as u32 * 7 + p[2] as u32) / 10) as u8)
            .collect();
        if let Some((last_alpha, last_picture)) = &previous {
            for k in 0..w * h {
                let edge = (16..240).contains(&alpha[k]) || (16..240).contains(&last_alpha[k]);
                if edge && picture[k].abs_diff(last_picture[k]) < 4 {
                    changed += alpha[k].abs_diff(last_alpha[k]) as f64 / 255.0;
                    band += 1;
                }
            }
        }
        previous = Some((alpha, picture));
    }
    let flicker = changed / band.max(1) as f64;
    eprintln!("talking head: edge flicker {flicker:.4} over {band} samples");
    assert!(band > 10_000 && flicker < 0.03, "edge flicker {flicker:.4} over {band} samples");
    std::fs::remove_dir_all(cache).unwrap();
}

/// How much of a pixel over green is the person, 0 to 255.
fn cover_over_green(p: &[u8; 4]) -> u8 {
    255 - p[1].saturating_sub(p[0].max(p[2]))
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn a_wide_shot_keeps_none_of_the_room_beside_the_person() {
    let cache = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../tmp-test/matte-wide-{}", std::process::id()));
    let mut project = timeline(&[("wide-head.mp4", 0, 10_000_000)]);
    (project.canvas.width, project.canvas.height) = (1920, 1080);
    if let ClipContent::Media { background, .. } = &mut project.tracks[0].clips[0].content {
        *background = Background::Color { color: "#00ff00".into() };
    }
    nuzky_vision::matte::prepare(&project, &cache, &models(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    let mut renderer = Renderer::new().unwrap();
    renderer.use_mattes(cache.clone(), Pending::Fail);
    let (w, h) = (960usize, 540usize);
    // She sits a third of the way across for 5 s, slides to two thirds and stays: the wall and the NASA logo to her
    // right, the top 45 % of the picture past 55 % of its width and then past 86 %, are room in every frame.
    for t in (0..10_000_000).step_by(500_000).filter(|t| !(5_000_000..6_500_000).contains(t)) {
        let frame = renderer.render(&project, t + 16_000, w as u32, h as u32, Wait::Exact, false).unwrap();
        let from = if t < 5_000_000 { w * 55 / 100 } else { w * 86 / 100 };
        let room: Vec<&[u8; 4]> = (0..h * 45 / 100)
            .flat_map(|y| (from..w).map(move |x| y * w + x))
            .map(|i| &frame.as_chunks::<4>().0[i])
            .collect();
        let kept = room.iter().filter(|p| !is_green(&p[..])).count() as f32 / room.len() as f32;
        assert!(kept < 0.002, "{:.1} % of the room beside her kept at {t} us", kept * 100.0);
    }
    std::fs::remove_dir_all(cache).unwrap();
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn captions_where_reels_put_them_cover_a_close_selfie_and_the_suggested_place_does_not() {
    use nuzky_engine::edit::{CaptionSegment, caption_preset};
    use nuzky_vision::covered::covered_faces;
    let mut project = timeline(&[("close-head.mp4", 0, 6_000_000)]);
    let reel = caption_preset("Reel").unwrap();
    let segments = ["Hello there", "this is", "a close", "selfie"]
        .iter()
        .enumerate()
        .map(|(i, text)| CaptionSegment {
            start_us: i as i64 * 1_500_000,
            end_us: (i as i64 + 1) * 1_500_000,
            text: text.to_string(),
            words: Vec::new(),
        })
        .collect();
    project
        .apply(EditCmd::AddCaptions {
            segments,
            style: reel.style.clone(),
            anim_in: reel.anim_in,
            anim_out: reel.anim_out,
            transform: None,
            translation: None,
        })
        .unwrap();
    let check = |project: &Project| covered_faces(project, &models(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    let covered = check(&project);
    let summary = format!("{covered:#?}");
    // Her mouth is at about 1220 px of 1920, where captions start.
    assert_eq!(covered.len(), 4, "{summary}");
    let safe = project.canvas.safe_area().unwrap();
    for c in &covered {
        assert_eq!(c.kind, "caption");
        assert!(c.face[1] < 1220 && c.face[1] + c.face[3] > 1220, "the face spans the mouth: {summary}");
        let moved = c.suggestion.as_ref().unwrap_or_else(|| panic!("a place for {}: {summary}", c.label)).layer;
        assert!(
            moved[1] as f32 >= safe.top && (moved[1] + moved[3]) as f32 <= safe.bottom,
            "inside the safe area: {summary}"
        );
    }
    for c in &covered {
        for edit in &c.suggestion.as_ref().unwrap().edits {
            project.apply(edit.clone()).unwrap();
        }
    }
    let after = check(&project);
    assert!(after.is_empty(), "the moved captions are clear of her face: {after:#?}");
    // Without the face model the check does not run, and says what to install.
    let empty = std::env::temp_dir().join(format!("nuzky-no-models-{}", std::process::id()));
    let error = covered_faces(&project, &empty, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
    assert!(format!("{error:#}").starts_with("MODEL_MISSING"), "{error:#}");
}

#[test]
#[ignore = "Requires scripts/fixtures.sh media and models; run with scripts/isolated.sh"]
fn a_card_over_a_close_selfie_is_found_by_its_name_and_moved_clear_and_a_tag_in_the_corner_is_not() {
    use nuzky_vision::covered::covered_faces;
    let mut project = timeline(&[("close-head.mp4", 0, 6_000_000)]);
    let card = serde_json::json!({"name": "Selfie card", "artboard": {"anchor": "center"}, "root": {"type": "plate",
        "enter": "rise", "children": [{"type": "text", "role": "title", "text": "Close selfie"},
            {"type": "text", "role": "body", "text": "A card over her face"}]}});
    let tag = serde_json::json!({"name": "Corner tag", "artboard": {"anchor": "topLeft"}, "root": {"type": "plate",
        "enter": "fade", "children": [{"type": "text", "role": "label", "text": "NASA"}]}});
    for scene in [card, tag] {
        let duration_us = Some(6_000_000);
        project
            .apply(EditCmd::AddGraphic { start_us: 0, duration_us, scene, values: None, cues: None, transform: None })
            .unwrap();
    }
    let check = |project: &Project| covered_faces(project, &models(), &AtomicBool::new(false), &mut |_| {}).unwrap();
    let covered = check(&project);
    let summary = format!("{covered:#?}");
    let found: Vec<_> = covered.iter().map(|c| (c.kind, c.label.as_str())).collect();
    assert_eq!(found, [("graphic", "Selfie card")], "{summary}");
    let safe = project.canvas.safe_area().unwrap();
    let place = covered[0].suggestion.as_ref().unwrap_or_else(|| panic!("a place for the card: {summary}"));
    assert!(
        place.layer[1] as f32 >= safe.top && (place.layer[1] + place.layer[3]) as f32 <= safe.bottom,
        "inside the safe area: {summary}"
    );
    for edit in &place.edits {
        project.apply(edit.clone()).unwrap();
    }
    let after = check(&project);
    assert!(after.is_empty(), "the moved card is clear of her face: {after:#?}");
}
