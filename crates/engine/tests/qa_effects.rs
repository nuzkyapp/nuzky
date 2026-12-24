//! Plugin effects on real files: the preview, the export as FFmpeg decodes it, a saved frame and a cover show the
//! same picture, also when the preview is smaller; an effect keeps to the picture as shown on rotated phone video; a
//! missing or failing effect leaves the clip drawn without it, and a GPU that never finishes holds no frame for long.
mod qa_support;
use nuzky_engine::{
    Pending, Renderer, Wait,
    export::{ExportOptions, export},
    model::*,
    plugin_effects::{self, Lookup},
};
use qa_support::*;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Dark bands `spacing` canvas pixels high across the picture as shown.
const SCANLINES: &str = "fn effect(p: Pixel) -> vec4<f32> {
    let band = u32(floor(p.uv.y * p.size.y / p.params[0]));
    if band % 2u == 1u {
        return vec4<f32>(p.color.rgb * p.params[1], p.color.a);
    }
    return p.color;
}
";

/// Nuzky's data folder for this test binary, with its plugins; export and every renderer read it.
fn data() -> &'static Path {
    static DATA: OnceLock<PathBuf> = OnceLock::new();
    DATA.get_or_init(|| {
        let data = dir("effects-data");
        // Set once, before any renderer of this binary starts.
        unsafe { std::env::set_var("NUZKY_DATA_DIR", &data) };
        data
    })
}

fn install(plugin: &str, effect: &str, source: &str) {
    let folder = data().join("plugins").join(plugin);
    std::fs::create_dir_all(folder.join("effects")).unwrap();
    let manifest = serde_json::json!({
        "nuzkyPlugin": plugin_effects::API, "id": plugin, "name": "Lines", "description": "Scanlines.",
        "version": "1.0.0", "effects": [{"id": effect, "name": "Scanlines", "params": [
            {"type": "number", "id": "spacing", "label": "Spacing", "min": 1, "max": 64, "step": 1, "default": 8},
            {"type": "number", "id": "dim", "label": "Dim", "min": 0, "max": 1, "step": 0.05, "default": 0.25}
        ]}]
    });
    std::fs::write(folder.join("plugin.json"), manifest.to_string()).unwrap();
    std::fs::write(folder.join("effects").join(format!("{effect}.wgsl")), source).unwrap();
}

fn with_effect(mut project: Project, plugin: &str) -> Project {
    project.tracks[0].clips[0].effects = vec![Effect {
        plugin: plugin.into(),
        effect: "scanlines".into(),
        name: "Scanlines".into(),
        version: "1.0.0".into(),
        params: BTreeMap::from([("spacing".into(), EffectValue::Number(8.0))]),
    }];
    project
}

/// Phone video turned a quarter by its display matrix, upright 64 × 96.
fn rotated(d: &Path) -> PathBuf {
    let base = d.join("base.mp4");
    ff(&["-f", "lavfi", "-i", "testsrc2=size=96x64:rate=25:duration=0.4", "-c:v", "libx264", "-crf", "8"], &base);
    let path = d.join("rotated.mp4");
    ff(&["-display_rotation", "90", "-i", base.to_str().unwrap(), "-c", "copy"], &path);
    path
}

#[test]
fn preview_export_frame_and_cover_show_the_same_effect() {
    if !available() {
        return;
    }
    install("lines", "scanlines", SCANLINES);
    let d = dir("effects-surfaces");
    let mut plain = project(&rotated(&d), 400_000);
    plain.canvas.fps = 25;
    assert_eq!((plain.assets[0].width, plain.assets[0].height, plain.assets[0].rotation), (64, 96, 270));
    let (w, h) = (plain.canvas.width, plain.canvas.height);
    let p = with_effect(plain.clone(), "lines");
    let t = 120_000;

    let mut frame = Renderer::new().unwrap();
    frame.use_mattes(d.join("cache"), Pending::Fail);
    let saved = frame.render(&p, t, w, h, Wait::Exact, false).unwrap();
    assert!(frame.skipped_effects().is_empty(), "{:?}", frame.skipped_effects());
    let without = frame.render(&plain, t, w, h, Wait::Exact, false).unwrap();
    let changed = mae(&saved, &without);
    assert!(changed > 20.0, "the effect changes the picture: MAE {changed}");

    // The bands run across the picture as shown, not across the file's own rows: every pixel of a dark row is dimmed
    // to a quarter, every other pixel is as it was.
    let row = (w * 4) as usize;
    for y in 0..h as usize {
        let dim = if (y / 8) % 2 == 1 { 0.25 } else { 1.0 };
        let off = (y * row..(y + 1) * row)
            .filter(|i| i % 4 != 3)
            .map(|i| (saved[i] as f32 - without[i] as f32 * dim).abs())
            .fold(0.0, f32::max);
        assert!(off <= 1.5, "row {y}: a pixel is {off} levels from {dim} of the picture");
    }

    let mut preview = Renderer::new().unwrap();
    preview.use_proxies(d.join("cache"));
    preview.use_mattes(d.join("cache"), Pending::Original);
    let shown = preview.render(&p, t, w, h, Wait::Exact, false).unwrap();
    assert!(mae(&shown, &saved) < 0.5, "preview and saved frame differ: MAE {}", mae(&shown, &saved));

    let mut cover = p.clone();
    cover.thumbnails = vec![serde_json::from_value(serde_json::json!({"format": "cover_9x16", "timeUs": t})).unwrap()];
    let thumbnail = cover.thumbnails[0].clone();
    let picture = frame.thumbnail_frame(&cover, &thumbnail).unwrap();
    assert!(mae(&picture.data, &saved) < 0.5, "the cover's frame differs: MAE {}", mae(&picture.data, &saved));

    let out = d.join("export.mp4");
    let options = ExportOptions { preset: "ultrafast".into(), crf: 4, replace_existing: true, ..Default::default() };
    let measured = export(&p, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
    assert!(measured.drawn_without.is_empty(), "{:?}", measured.drawn_without);
    let decoded = raw(&out, &[]);
    let size = (w * h * 4) as usize;
    let index = (t * 25 / 1_000_000) as usize;
    let exported = &decoded[index * size..(index + 1) * size];
    let error = mae(exported, &saved);
    eprintln!("QA effects: changed {changed:.1}, export MAE {error:.2}");
    assert!(error < 4.0, "the export differs from the preview: MAE {error}");
}

#[test]
fn a_missing_plugin_draws_the_clip_without_its_effect_and_says_so() {
    if !available() {
        return;
    }
    data();
    let d = dir("effects-missing");
    let plain = project(&rotated(&d), 400_000);
    let p = with_effect(plain.clone(), "not-installed");
    let (w, h) = (plain.canvas.width, plain.canvas.height);
    let mut renderer = Renderer::new().unwrap();
    let drawn = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
    assert_eq!(renderer.skipped_effects(), ["Scanlines"]);
    assert_eq!(drawn, renderer.render(&plain, 0, w, h, Wait::Exact, false).unwrap());
    assert!(renderer.skipped_effects().is_empty());
    assert_eq!(renderer.effects_drawn_without(), ["Scanlines"]);
    let issues = plugin_effects::issues(&p);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].sentence(), "Scanlines is not installed on this computer, so the clip is drawn without it.");
}

/// A driver that hangs on a shader or crashes ends the device; the preview draws the frame again without the effect, and
/// so does every other picture nobody keeps. An export still draws it, also when the GPU fails on it once; only what fails
/// twice there is left out, and the export says so.
#[test]
fn an_effect_the_preview_gave_up_on_is_still_exported() {
    if !available() {
        return;
    }
    let d = dir("effects-broken");
    let plain = project(&rotated(&d), 400_000);
    let (w, h) = (plain.canvas.width, plain.canvas.height);
    for (plugin, lose) in [("lose-device", true), ("time-out", false)] {
        // Each case its own shader, so marking one broken leaves the other alone.
        install(plugin, "scanlines", &format!("{SCANLINES}// {plugin}\n"));
        let p = with_effect(plain.clone(), plugin);
        let mut renderer = Renderer::new().unwrap();
        let without = renderer.render(&plain, 0, w, h, Wait::Exact, false).unwrap();
        let drawn = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
        assert!(mae(&drawn, &without) > 20.0, "{plugin}: the effect draws first");
        if lose {
            renderer.lose_gpu();
        } else {
            // A real GPU can finish the frame before a zero limit is first checked, as lavapipe did on CI.
            renderer.hang_gpu(1);
            renderer.set_gpu_timeout(Duration::ZERO);
        }
        let after = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
        assert_eq!(after, without, "{plugin}: the frame is drawn without the effect");
        assert_eq!(renderer.skipped_effects(), ["Scanlines"], "{plugin}");
        let state = || plugin_effects::lookup(&data().join("plugins"), plugin, "scanlines");
        let Lookup::Slow(_, why) = state() else { panic!("{plugin}: the effect is not left to the export") };
        assert!(why.contains(if lose { "stopped" } else { "longer than" }), "{plugin}: {why}");
        renderer.set_gpu_timeout(Duration::from_secs(10));
        assert_eq!(renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap(), without, "{plugin}: the next frame");
        let mut other = Renderer::new().unwrap();
        assert_eq!(other.render(&p, 0, w, h, Wait::Exact, false).unwrap(), without, "{plugin}: another renderer");
        assert!(plugin_effects::issues(&p)[0].sentence().starts_with("Scanlines is too slow"), "{plugin}");

        let out = d.join(format!("{plugin}.mp4"));
        let options =
            ExportOptions { preset: "ultrafast".into(), crf: 4, replace_existing: true, ..Default::default() };
        let measured = export(&p, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(measured.drawn_without.is_empty(), "{plugin}: the export has the effect");
        assert!(mae(&raw(&out, &[])[..drawn.len()], &drawn) < 4.0, "{plugin}: the export has the effect");

        let mut exporting = Renderer::new().unwrap();
        exporting.wait_for_effects();
        if lose {
            exporting.lose_gpu();
        } else {
            exporting.set_export_limits(Duration::from_millis(200), Duration::from_secs(600));
            exporting.hang_gpu(1);
        }
        assert_eq!(exporting.render(&p, 0, w, h, Wait::Exact, true).unwrap(), drawn, "{plugin}: drawn once more");
        exporting.set_export_limits(Duration::from_millis(200), Duration::from_millis(200));
        exporting.hang_gpu(2);
        assert_eq!(exporting.render(&p, 0, w, h, Wait::Exact, true).unwrap(), without, "{plugin}: given up on");
        assert_eq!(exporting.effects_drawn_without(), ["Scanlines"], "{plugin}: the export says so");
        assert!(matches!(state(), Lookup::Broken(_)), "{plugin}: broken for the next export");
    }
}

/// Every other canvas row dimmed to a quarter: finer than a preview at half size can show row by row.
const ROWS: &str = "fn effect(p: Pixel) -> vec4<f32> {
    if u32(floor(p.uv.y * p.size.y)) % 2u == 1u {
        return vec4<f32>(p.color.rgb * 0.25, p.color.a);
    }
    return p.color;
}
";

/// RGBA `w`×`h` shrunk to half by averaging each 2×2 block.
fn half(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            for c in 0..4 {
                let at = |x: usize, y: usize| rgba[(y * w + x) * 4 + c] as u32;
                out.push(((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8);
            }
        }
    }
    out
}

/// The effect draws on the clip's own grid in a preview at half size too, and the preview shrinks its picture, so
/// stripes one canvas pixel high come out as the export's stripes seen from further away, not as one dark field.
#[test]
fn a_smaller_preview_shows_what_the_export_shows() {
    if !available() {
        return;
    }
    install("rows", "scanlines", ROWS);
    let d = dir("effects-smaller");
    let grey = d.join("grey.mp4");
    ff(
        &["-f", "lavfi", "-i", "color=c=0x909090:size=64x64:rate=25:duration=0.4", "-c:v", "libx264", "-crf", "0"],
        &grey,
    );
    let mut p = with_effect(project(&grey, 400_000), "rows");
    p.canvas.fps = 25;
    let t = 120_000;

    let out = d.join("export.mp4");
    let options = ExportOptions { preset: "ultrafast".into(), crf: 0, replace_existing: true, ..Default::default() };
    export(&p, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
    let size = 64 * 64 * 4;
    let index = (t * 25 / 1_000_000) as usize;
    let exported = raw(&out, &[])[index * size..(index + 1) * size].to_vec();
    let row = |y: usize| exported[y * 64 * 4] as i32;
    assert!(row(0) - row(1) > 60, "the export has the stripes: rows {} and {}", row(0), row(1));

    let mut preview = Renderer::new().unwrap();
    preview.use_proxies(d.join("cache"));
    preview.use_mattes(d.join("cache"), Pending::Original);
    let shown = preview.render(&p, t, 32, 32, Wait::Exact, false).unwrap();
    let error = mae(&shown, &half(&exported, 64, 64));
    eprintln!("QA effects: half-size preview MAE {error:.2}");
    assert!(error < 4.0, "the half-size preview differs from the export seen at that size: MAE {error}");
}

/// A frame that times out with an effect is drawn again without it, and that try is bounded too, so a GPU that
/// never finishes either try ends the frame with an error within seconds instead of holding the preview or export.
#[test]
fn a_gpu_that_never_finishes_ends_the_frame_within_seconds() {
    if !available() {
        return;
    }
    install("never-ends", "scanlines", &format!("{SCANLINES}// never ends\n"));
    let d = dir("effects-hung");
    let p = with_effect(project(&rotated(&d), 400_000), "never-ends");
    let (tx, rx) = std::sync::mpsc::channel();
    let shown = p.clone();
    std::thread::spawn(move || {
        let mut renderer = Renderer::new().unwrap();
        renderer.set_gpu_timeout(Duration::from_millis(200));
        renderer.hang_gpu(2);
        let (w, h) = (shown.canvas.width, shown.canvas.height);
        tx.send(renderer.render(&shown, 0, w, h, Wait::Exact, false).map(drop).map_err(|e| format!("{e:#}"))).ok();
    });
    // Three devices open on the way, which takes Windows without a graphics card ten seconds each on a busy computer.
    let result = rx.recv_timeout(Duration::from_secs(120)).expect("the frame never ended");
    let error = result.expect_err("a GPU that never finishes draws no frame");
    assert!(error.contains("longer than 10 s"), "{error}");
    assert!(matches!(plugin_effects::lookup(&data().join("plugins"), "never-ends", "scanlines"), Lookup::Slow(..)));
}

/// A plugin's transition starts on the outgoing clip and ends on the incoming one, the same in a smaller preview and the
/// export. Without its plugin, and once it hung the GPU, the cut has the plain transition the project names beside it.
#[test]
fn a_plugin_transition_draws_between_two_clips_and_leaves_a_plain_one_without_it() {
    if !available() {
        return;
    }
    let sweep = "fn transition(p: Pixel) -> vec4<f32> {\n    return select(nuzky_from(p.uv), nuzky_to(p.uv), p.uv.x < p.progress);\n}\n";
    let folder = data().join("plugins/sweep");
    std::fs::create_dir_all(folder.join("effects")).unwrap();
    let manifest = |version: &str| {
        serde_json::json!({"nuzkyPlugin": plugin_effects::API, "id": "sweep", "name": "Sweep", "description": "Sweeps.",
            "version": version, "effects": [{"id": "sweep", "name": "Sweep", "kind": "transition"}]})
        .to_string()
    };
    std::fs::write(folder.join("plugin.json"), manifest("1.0.0")).unwrap();
    std::fs::write(folder.join("effects/sweep.wgsl"), sweep).unwrap();
    let d = dir("effects-transition");
    let video = rotated(&d);
    let mut plain = project(&video, 400_000);
    let mut second = plain.tracks[0].clips[0].clone();
    (second.id, second.start_us) = ("second".into(), 400_000);
    second.transition_in = Some(Transition::new(TransitionKind::Dissolve, 200_000));
    if let ClipContent::Media { adjust, .. } = &mut second.content {
        adjust.saturation = -1.0;
    }
    plain.tracks[0].clips.push(second);
    let mut swept = plain.clone();
    let look = Effect {
        plugin: "sweep".into(),
        effect: "sweep".into(),
        name: "Sweep".into(),
        version: "1.0.0".into(),
        params: BTreeMap::new(),
    };
    swept.tracks[0].clips[1].transition_in.as_mut().unwrap().look = Some(look);
    let mut alone = plain.clone();
    alone.tracks[0].clips[1].transition_in = None;

    let (w, h) = (plain.canvas.width, plain.canvas.height);
    let mut renderer = Renderer::new().unwrap();
    renderer.use_mattes(d.join("cache"), Pending::Original);
    let mut draw = |p: &Project, t: i64, w: u32, h: u32| renderer.render(p, t, w, h, Wait::Exact, false).unwrap();
    let start = draw(&swept, 300_000, w, h);
    assert!(mae(&start, &draw(&alone, 300_000, w, h)) < 1.0, "it starts on the outgoing clip");
    let half = draw(&swept, 400_000, w, h);
    let grey = |x: u32| {
        let at = ((h / 2 * w + x) * 4) as usize;
        half[at..at + 3].iter().max().unwrap() - half[at..at + 3].iter().min().unwrap() < 4
    };
    assert!((2..w / 2 - 2).all(grey), "the incoming clip fills the left half");
    assert!(!(w / 2 + 2..w - 2).all(grey), "the outgoing clip keeps the right half");
    let small = draw(&swept, 400_000, w / 2, h / 2);
    assert!((1..w / 4 - 1).all(|x| {
        let at = ((h / 4 * (w / 2) + x) * 4) as usize;
        small[at..at + 3].iter().max().unwrap() - small[at..at + 3].iter().min().unwrap() < 6
    }));
    let dissolved = draw(&plain, 400_000, w, h);
    assert!(mae(&half, &dissolved) > 3.0);

    std::fs::write(folder.join("plugin.json"), manifest("1.10.0")).unwrap();
    let issues = plugin_effects::issues(&swept);
    assert_eq!((issues[0].installed.as_deref(), issues[0].transition), (Some("1.10.0"), true), "{issues:?}");
    assert_eq!(draw(&swept, 400_000, w, h), half, "another version still draws");

    let mut stuck = Renderer::new().unwrap();
    stuck.set_gpu_timeout(Duration::from_millis(200));
    stuck.hang_gpu(1);
    let without = stuck.render(&swept, 400_000, w, h, Wait::Exact, false).unwrap();
    assert!(mae(&without, &dissolved) < 1.0, "a transition that hangs leaves the plain one");
    assert!(plugin_effects::issues(&swept)[0].sentence().starts_with("Sweep is too slow for the preview"));

    std::fs::remove_dir_all(&folder).unwrap();
    assert!(mae(&draw(&swept, 400_000, w, h), &dissolved) < 0.01, "without the plugin the cut dissolves");
    let out = d.join("export.mp4");
    let options = ExportOptions { preset: "ultrafast".into(), replace_existing: true, ..Default::default() };
    let measured = export(&swept, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(measured.drawn_without, ["Sweep"]);
}

/// An export's cancel ends the wait for a GPU that does not finish, and does not count against the effect.
#[test]
fn cancel_ends_the_wait_for_a_stuck_gpu() {
    if !available() {
        return;
    }
    install("cancelled", "scanlines", &format!("{SCANLINES}// cancelled\n"));
    let d = dir("effects-cancel");
    let p = with_effect(project(&rotated(&d), 400_000), "cancelled");
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = std::sync::mpsc::channel();
    let (shown, stopped) = (p.clone(), stop.clone());
    let drawing = std::thread::spawn(move || {
        let mut renderer = Renderer::new().unwrap();
        renderer.set_gpu_timeout(Duration::from_secs(60));
        renderer.hang_gpu(1);
        let (w, h) = (shown.canvas.width, shown.canvas.height);
        tx.send(Instant::now()).ok();
        let result = renderer.render_until(&shown, 0, w, h, Wait::Exact, true, &stopped);
        tx.send(Instant::now()).ok();
        result.map(drop).map_err(|e| format!("{e:#}")).expect_err("a stopped frame draws nothing");
        renderer.render(&shown, 0, w, h, Wait::Exact, true).expect("the next frame draws on a new device");
    });
    rx.recv_timeout(Duration::from_secs(30)).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let cancelled = Instant::now();
    stop.store(true, Ordering::Relaxed);
    let ended = rx.recv_timeout(Duration::from_secs(30)).expect("cancel did not end the frame");
    assert!(ended.duration_since(cancelled) < Duration::from_secs(3), "{:?}", ended.duration_since(cancelled));
    assert!(matches!(plugin_effects::lookup(&data().join("plugins"), "cancelled", "scanlines"), Lookup::Ready(_)));
    drawing.join().unwrap();
}
