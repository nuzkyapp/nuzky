//! How fast the preview draws and plays a phone clip under what people put on it, alone and stacked, on this GPU and on
//! one made as slow as a common laptop's. docs/PERFORMANCE.md (The preview under stacked looks) explains the numbers.
//!
//!     cargo run --release -p nuzky-preview --example preview_stacks [-- name...]
//!
//! With names it measures only the scenarios whose name holds one of them. Needs FFmpeg with x265 on the PATH.

use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use nuzky_engine::media::probe;
use nuzky_engine::model::{Asset, Clip, Project, Track};
use nuzky_engine::object::{self, Outline, Seen};
use nuzky_engine::{Pending, Renderer, Wait, enhance, matte, proxy, stabilize};
use nuzky_preview::{Engine, Events, FLAG_PLAYING, FrameSink, Msg, Transport};
use serde_json::{Value, json};

/// How many times slower than this computer's GPU each pretended one is.
const GPUS: [u32; 3] = [1, 4, 16];
/// The largest preview of a 1080 × 1920 video.
const SIZE: (u32, u32) = (720, 1280);
const FPS: i64 = 30;
const LENGTH_US: i64 = 5_000_000;
const PLAYED: Duration = Duration::from_millis(1500);

fn ffmpeg(args: &[&str]) -> Result<()> {
    let run = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status().context("Running ffmpeg")?;
    ensure!(run.success(), "ffmpeg failed");
    Ok(())
}

/// Five seconds as a phone records them: HEVC stored sideways, shaken by hand, with grain, a green screen around a
/// moving pattern that stands for the person. The 4K one is 10 bit HLG, the 1080p one 8 bit SDR, as `Enhance` needs.
fn phone_video(out: &Path, (w, h): (u32, u32), hdr: bool) -> Result<()> {
    let stored = out.with_extension("stored.mov");
    let (pw, ph) = (h / 2, w / 2);
    let (bw, bh) = (w + 64, h + 64);
    let person = format!("testsrc2=s={}x{}:r=30:d=5", ph & !1, pw & !1);
    let screen = format!("color=0x18a048:s={bw}x{bh}:r=30:d=5");
    let shake = format!("crop={w}:{h}:x='32+14*sin(n*0.9)+6*sin(n*2.3)':y='32+12*sin(n*1.1+1)'");
    let colour =
        if hdr { ",scale=out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le" } else { ",format=yuv420p" };
    let graph = format!("[0:v][1:v]overlay=x='(W-w)/2':y='(H-h)/2+20*sin(n/9)',{shake},noise=alls=8:allf=t{colour}");
    let tags = if hdr { ":colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc" } else { "" };
    let x265 = format!("log-level=error:keyint=60{tags}");
    let rate = if hdr { "40M" } else { "12M" };
    let file = |path: &Path| path.to_str().context("A path is not UTF-8").map(str::to_owned);
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        &screen,
        "-f",
        "lavfi",
        "-i",
        &person,
        "-filter_complex",
        &graph,
        "-c:v",
        "libx265",
        "-preset",
        "ultrafast",
        "-b:v",
        rate,
        "-x265-params",
        &x265,
        "-tag:v",
        "hvc1",
        &file(&stored)?,
    ])?;
    let turned = out.with_extension("part.mov");
    ffmpeg(&["-display_rotation:v:0", "-90", "-i", &file(&stored)?, "-c", "copy", &file(&turned)?])?;
    std::fs::remove_file(&stored)?;
    std::fs::rename(&turned, out)?;
    Ok(())
}

/// The media and what Nuzky prepares from them, made once per version of this file.
fn folder() -> Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    include_str!("preview_stacks.rs").split("// --- Scenarios").next().hash(&mut hasher);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test");
    let folder = root.join(format!("preview-stacks-{:08x}", hasher.finish() as u32));
    std::fs::create_dir_all(folder.join("cache"))?;
    for (name, size, hdr) in [("1080p", (1920, 1080), false), ("4K", (3840, 2160), true)] {
        let path = folder.join(format!("{name}.mov"));
        if !path.exists() {
            eprintln!("Making {}", path.display());
            phone_video(&path, size, hdr)?;
        }
    }
    let lut = folder.join("luts");
    std::fs::create_dir_all(&lut)?;
    let steps = (0..33).flat_map(|b| (0..33).flat_map(move |g| (0..33).map(move |r| [r, g, b])));
    let rows = steps.map(|c| c.map(|v| format!("{:.5}", (v as f32 / 32.0).powf(0.9))).join(" ")).collect::<Vec<_>>();
    std::fs::write(lut.join(format!("{LUT}.cube")), format!("LUT_3D_SIZE 33\n{}\n", rows.join("\n")))?;
    Ok(folder)
}

/// Whether the person stands at (x, y) of the upright picture, 0..1.
fn on_person(x: f32, y: f32) -> bool {
    ((x - 0.5) / 0.24).powi(2) + ((y - 0.55) / 0.36).powi(2) < 1.0
}

/// Makes what the project's clips need before they show their looks, with stand-ins for the models.
fn prepare(cache: &Path, project: &Project) -> Result<()> {
    for (asset, chunks) in matte::missing(cache, project) {
        let mut person = |pictures: &[Vec<u8>], (w, h): (u32, u32), _: bool| {
            let at = |i: u32| on_person((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            Ok(vec![(0..w * h).map(|i| at(i) as u8 as f32).collect(); pictures.len()])
        };
        matte::prepare(cache, &asset, &chunks, &mut person, &mut |_| Ok(()))?;
    }
    for (asset, tracks) in object::missing(cache, project) {
        for track in tracks {
            let mut frames = object::Frames::open(&asset, 256)?;
            let [size, (w, h)] = frames.sizes();
            let at = |i: u32| on_person((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
            let alpha: Vec<u8> = (0..w * h).map(|i| if at(i) { 255 } else { 0 }).collect();
            let mut writer = object::Writer::new(cache, &asset, &track, size, track.chunks()[0])?;
            frames.start(object::From::Mark(track.mark.at_us), track.backward)?;
            while let Some((t_us, _)) = frames.next_frame()? {
                if object::past(&track, t_us) {
                    break;
                }
                writer.add(&Outline { t_us, alpha: frames.stored(&alpha), seen: Seen::Sure })?;
            }
            writer.finish(track.to)?;
        }
    }
    for (asset, chunks) in stabilize::missing(cache, project) {
        stabilize::prepare(cache, &asset, &chunks, &mut |_| Ok(()))?;
    }
    for (asset, chunks) in enhance::missing(cache, project) {
        let mut twice = |rgba: &[u8], (w, h): (u32, u32), _: bool| {
            let row = |y: u32| (0..w * 2).flat_map(move |x| rgba[((y / 2 * w + x / 2) * 4) as usize..][..4].to_vec());
            Ok(enhance::Made { rgba: (0..h * 2).flat_map(row).collect(), gain: 2.0 })
        };
        enhance::prepare(cache, &asset, &chunks, &mut twice, &mut |_| Ok(()))?;
    }
    for asset in &project.assets {
        if proxy::wanted(Path::new(&asset.path))? {
            proxy::ensure_proxy(cache, Path::new(&asset.path), |_| Ok(()))?;
        }
    }
    Ok(())
}

// --- Scenarios

const LUT: &str = "0123456789abcdef";

fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            from.iter().for_each(|(key, value)| merge(into.entry(key.clone()).or_insert(Value::Null), value));
        }
        (into, from) => *into = from.clone(),
    }
}

fn effect(id: &str) -> Value {
    json!({"plugin": "nuzky", "effect": id, "name": id})
}

fn masks(kind: &str, count: usize) -> Value {
    let corner = |i: usize| {
        let turn = i as f32 / 64.0 * std::f32::consts::TAU;
        let reach = if i.is_multiple_of(2) { 0.5 } else { 0.42 };
        [0.5 + turn.cos() * reach, 0.5 + turn.sin() * reach]
    };
    let points: Vec<[f32; 2]> = if kind == "path" { (0..64).map(corner).collect() } else { Vec::new() };
    let one = |i: usize| {
        let (size, turn) = (1.0 - i as f32 * 0.03, i as f32 * 5.0);
        json!({"kind": kind, "x": 0.0, "y": 0.0, "width": size, "height": size, "rotation": turn, "feather": 0.05, "points": points})
    };
    json!({"content": {"transform": {"masks": (0..count).map(one).collect::<Vec<_>>()}}})
}

struct Scenario {
    name: &'static str,
    /// Merged into the clip in order.
    clip: Vec<Value>,
    /// Drawn over it: an adjustment layer, a caption.
    over: Vec<Value>,
    /// A second clip of the same video, small in a corner.
    beside: bool,
    combined: bool,
}

fn scenarios() -> Vec<Scenario> {
    let content = |value: Value| json!({"content": value});
    let effects = |ids: &[&str]| json!({"effects": ids.iter().map(|id| effect(id)).collect::<Vec<_>>()});
    let adjust = json!({"exposure": 0.2, "tint": 0.1, "highlights": -0.3, "shadows": 0.3, "fade": 0.1, "brightness": 0.1,
        "contrast": 0.2, "saturation": 0.2, "temperature": 0.1, "vignette": 0.3});
    let graded =
        || content(json!({"adjust": adjust, "lut": {"type": "file", "id": LUT, "name": "Look", "strength": 0.8}}));
    let steady = || content(json!({"stabilize": {"type": "smooth", "strength": 0.5}}));
    let enhanced = || content(json!({"enhance": true}));
    let keyed = || content(json!({"chromaKey": {"type": "color", "color": "#18a048"}}));
    let colour = || content(json!({"background": {"type": "color", "color": "#203040"}}));
    let blurred = || content(json!({"background": {"type": "blur", "strength": 0.7}}));
    let object = || content(json!({"cutout": {"type": "object", "marks": [{"atUs": 0, "add": [[0.5, 0.55]]}]}}));
    let nearer = || content(json!({"transform": {"scale": 1.1}}));
    let layer = |ids: &[&str]| {
        let mut layer = json!({"content": {"type": "adjustment", "adjust": adjust}});
        merge(&mut layer, &effects(ids));
        layer
    };
    let caption = || {
        json!({"content": {"type": "text", "text": "This is how it looks", "style": {"fontSize": 84.0,
        "color": "#ffffff", "bold": true, "strokeWidth": 8.0}, "transform": {"x": 0.0, "y": 0.25, "scale": 1.0, "rotation": 0.0, "opacity": 1.0}}})
    };
    let alone = |name, clip| Scenario { name, clip, over: vec![], beside: false, combined: false };
    let stack = |name, clip, over| Scenario { name, clip, over, beside: false, combined: true };
    vec![
        alone("plain", vec![]),
        alone("adjust and LUT", vec![graded()]),
        alone("stabilize", vec![steady()]),
        alone("enhance", vec![enhanced()]),
        alone("chroma key", vec![keyed(), colour()]),
        alone("object cutout", vec![object()]),
        alone("blur behind person", vec![blurred()]),
        alone("8 circle masks", vec![masks("circle", 8)]),
        alone("1 star mask", vec![masks("star", 1)]),
        alone("1 heart mask", vec![masks("heart", 1)]),
        alone("1 drawn mask", vec![masks("path", 1)]),
        alone("8 heart masks", vec![masks("heart", 8)]),
        alone("8 drawn masks", vec![masks("path", 8)]),
        alone("effect blur", vec![effects(&["blur"])]),
        alone("effect glow", vec![effects(&["glow"])]),
        alone("effect grain", vec![effects(&["grain"])]),
        alone("effect old film", vec![effects(&["old-film"])]),
        alone("effect vhs", vec![effects(&["vhs"])]),
        alone("effect glow, scaled 1.1", vec![effects(&["glow"]), nearer()]),
        alone("effect glow, scaled 2", vec![effects(&["glow"]), content(json!({"transform": {"scale": 2.0}}))]),
        Scenario { over: vec![layer(&["glow"])], ..alone("adjustment layer, glow", vec![]) },
        stack("talk: steady, blur, caption", vec![steady(), blurred(), graded(), nearer()], vec![caption()]),
        stack(
            "green screen: steady, key, glow",
            vec![steady(), keyed(), colour(), graded(), effects(&["glow"])],
            vec![caption()],
        ),
        stack("cutout in a heart", vec![object(), blurred(), masks("heart", 2), graded()], vec![caption()]),
        stack(
            "film look: 3 effects, layer",
            vec![graded(), effects(&["glow", "grain", "light-leak"]), nearer()],
            vec![layer(&["vhs"]), caption()],
        ),
        Scenario {
            beside: true,
            ..stack(
                "everything",
                vec![
                    steady(),
                    keyed(),
                    colour(),
                    graded(),
                    masks("heart", 8),
                    effects(&["blur", "glow", "grain"]),
                    nearer(),
                ],
                vec![layer(&["glow", "old-film"]), caption()],
            )
        },
    ]
}

fn track(id: &str, clip: Clip) -> Result<Track> {
    let mut track: Track = serde_json::from_value(json!({"id": id, "kind": "video", "clips": []}))?;
    track.clips.push(clip);
    Ok(track)
}

fn project(asset: &Asset, scenario: &Scenario) -> Result<Project> {
    let mut project = Project::new("Preview stacks");
    (project.canvas.width, project.canvas.height, project.canvas.fps) = (1080, 1920, FPS as u32);
    let make = |id: &str, parts: &[Value]| -> Result<Clip> {
        let mut clip = json!({"id": id, "startUs": 0, "durationUs": LENGTH_US});
        parts.iter().for_each(|part| merge(&mut clip, part));
        serde_json::from_value(clip).with_context(|| format!("{} does not make a clip", scenario.name))
    };
    let still = json!({"x": 0.0, "y": 0.0, "scale": 1.0, "rotation": 0.0, "opacity": 1.0});
    let media =
        json!({"content": {"type": "media", "assetId": asset.id, "sourceInUs": 0, "volume": 0.0, "transform": still}});
    let parts: Vec<Value> = std::iter::once(media.clone()).chain(scenario.clip.iter().cloned()).collect();
    project.tracks[0].clips.push(make("clip", &parts)?);
    if scenario.beside {
        let corner = json!({"content": {"transform": {"x": 0.28, "y": -0.3, "scale": 0.35}, "shape": {"radius": 0.3}}});
        project.tracks.push(track("beside", make("beside", &[media, corner])?)?);
    }
    for (i, over) in scenario.over.iter().enumerate() {
        let id = format!("over-{i}");
        project.tracks.push(track(&id, make(&id, std::slice::from_ref(over))?)?);
    }
    project.assets.push(asset.clone());
    Ok(project)
}

// --- Measuring

fn renderer(folder: &Path, gpu: u32) -> Result<Renderer> {
    let mut renderer = nuzky_preview::renderer(folder.join("cache"))()?;
    renderer.use_mattes(folder.join("cache"), Pending::Fail);
    renderer.use_luts(Some(folder.join("luts")));
    renderer.slow_gpu(gpu);
    Ok(renderer)
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or(f64::NAN)
}

/// The median time of a whole frame in full quality while playing, and the part of it on the GPU.
fn draw(folder: &Path, project: &Project, gpu: u32) -> Result<[f64; 2]> {
    let mut renderer = renderer(folder, gpu)?;
    renderer.render(project, 0, SIZE.0, SIZE.1, Wait::Exact, true)?;
    let clock = Instant::now();
    let (mut whole, mut drawn) = (Vec::new(), Vec::new());
    for i in 0..18 {
        std::thread::sleep((clock + Duration::from_millis(i * 33)).saturating_duration_since(Instant::now()));
        let started = Instant::now();
        renderer.render(project, i as i64 * 1_000_000 / FPS, SIZE.0, SIZE.1, Wait::Ready, true)?;
        whole.push(ms(started.elapsed()));
        drawn.push(ms(renderer.drawing()));
    }
    ensure!(renderer.skipped_effects().is_empty(), "drawn without {:?}", renderer.skipped_effects());
    Ok([median(whole.split_off(6)), median(drawn.split_off(6))])
}

struct Shown {
    at: Instant,
    due: Instant,
    playing: bool,
    height: u32,
    t_us: i64,
}

#[derive(Default)]
struct Screen(Mutex<Vec<Shown>>);

impl FrameSink for Screen {
    fn publish(&self, _: u32, height: u32, flags: u32, t_us: i64, due: Instant, _: u32, _: &[u8]) {
        let playing = flags & FLAG_PLAYING != 0;
        self.0.lock().unwrap().push(Shown { at: Instant::now(), due, playing, height, t_us });
    }
}

impl Screen {
    fn since(&self, start: Instant) -> Vec<Shown> {
        let mut shown = self.0.lock().unwrap();
        shown.drain(..).filter(|frame| frame.at >= start).collect()
    }

    /// Waits for a paused frame drawn after `start` and returns how long it took.
    fn paused(&self, start: Instant) -> Result<f64> {
        while start.elapsed() < Duration::from_secs(20) {
            let shown = self.0.lock().unwrap();
            if let Some(frame) = shown.iter().find(|f| f.at >= start && !f.playing) {
                return Ok(ms(frame.at - start));
            }
            drop(shown);
            std::thread::sleep(Duration::from_millis(2));
        }
        anyhow::bail!("no paused frame came for 20 s")
    }

    /// How long after `start` the frame came that no other followed for a while, the one the picture rests on.
    fn rested(&self, start: Instant) -> f64 {
        loop {
            let last = self.0.lock().unwrap().last().map(|frame| frame.at).filter(|at| *at >= start);
            match last {
                Some(at) if at.elapsed() > Duration::from_millis(900) => return ms(at - start),
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }
    }
}

struct Quiet;

impl Events for Quiet {
    fn transport(&self, _: Transport) {}

    fn error(&self, error: Option<&str>) {
        error.iter().for_each(|error| eprintln!("The preview failed: {error}"));
    }
}

/// Plays, pauses and drags a slider in the preview itself.
fn play(folder: &Path, project: &Project, gpu: u32) -> Result<Value> {
    let screen = Arc::new(Screen::default());
    let start = Instant::now();
    let from = folder.to_owned();
    let engine = Engine::start(Quiet, screen.clone(), Arc::new(project.clone()), folder.join("cache"), move || {
        renderer(&from, gpu)
    });
    engine.muted.store(true, std::sync::atomic::Ordering::Relaxed);
    engine.send(Msg::Resize(SIZE.0, SIZE.1));
    screen.paused(start)?;
    screen.rested(start);

    engine.send(Msg::Play);
    // The first second settles: the sound starts, the decoders fill and the preview finds what the GPU keeps up with.
    std::thread::sleep(Duration::from_millis(1000));
    let started = Instant::now();
    std::thread::sleep(PLAYED);
    let shown = screen.since(started);
    let half = Duration::from_micros(500_000 / FPS as u64);
    let on_time: BTreeSet<i64> = shown.iter().filter(|f| f.playing && f.at <= f.due + half).map(|f| f.t_us).collect();
    let sound = match (shown.first(), shown.last()) {
        (Some(a), Some(b)) => (b.t_us - a.t_us) as f64 / 1e6 / (b.due.max(a.due + half) - a.due).as_secs_f64(),
        _ => f64::NAN,
    };
    let height = median(shown.iter().map(|f| f.height as f64).collect());

    let paused = Instant::now();
    engine.send(Msg::Pause);
    let first = screen.paused(paused)?;
    let whole = screen.rested(paused);
    let heights = screen.since(paused).iter().map(|f| f.height).collect::<Vec<_>>();
    ensure!(heights.last() == Some(&SIZE.1), "the picture at rest is not whole: {heights:?}");

    // A slider dragged for a second sends an edit a display frame.
    let dragged = Instant::now();
    let mut edited = project.clone();
    let mut let_go = dragged;
    for i in 0..60 {
        edited.tracks[0].clips[0] = {
            let mut clip = serde_json::to_value(&project.tracks[0].clips[0])?;
            merge(&mut clip, &json!({"content": {"adjust": {"exposure": i as f32 / 60.0}}}));
            serde_json::from_value(clip)?
        };
        let_go = Instant::now();
        engine.send(Msg::Project(Arc::new(edited.clone())));
        std::thread::sleep((dragged + Duration::from_micros(i * 16_667)).saturating_duration_since(Instant::now()));
    }
    let settled = screen.rested(let_go);
    let answers = screen.since(dragged).iter().filter(|f| !f.playing && f.at <= let_go).count();
    let per_second = on_time.len() as f64 / PLAYED.as_secs_f64();
    println!(
        "    played on GPU ÷ {gpu:<3}{per_second:>5.1} of {FPS} frames a second in time, {height} high, sound at {sound:.2}x; \
         paused {first:.0} ms, whole {whole:.0} ms; {answers} pictures for 60 edits in a second, whole {settled:.0} ms after"
    );
    Ok(json!({"in_time": per_second, "height": height, "sound": sound, "pause_ms": first, "pause_whole_ms": whole,
        "edited": answers, "edit_whole_ms": settled}))
}

/// The share of played frames whose video was not decoded in time, from the recorded file and from its preview copy.
fn late(folder: &Path, project: &Project) -> Result<[f64; 2]> {
    let mut shares = [0.0; 2];
    for (share, copies) in shares.iter_mut().zip([false, true]) {
        let mut renderer = Renderer::new()?;
        if copies {
            renderer.use_proxies(folder.join("cache"));
        }
        renderer.render(project, 0, SIZE.0, SIZE.1, Wait::Exact, true)?;
        let clock = Instant::now();
        for i in 0..60 {
            std::thread::sleep((clock + Duration::from_millis(i * 33)).saturating_duration_since(Instant::now()));
            renderer.render(project, i as i64 * 1_000_000 / FPS, SIZE.0, SIZE.1, Wait::Ready, true)?;
        }
        *share = renderer.late_layers as f64 / 60.0 * 100.0;
    }
    Ok(shares)
}

fn main() -> Result<()> {
    let wanted: Vec<String> = std::env::args().skip(1).collect();
    let folder = folder()?;
    let assets = ["1080p", "4K"].map(|name| probe(&folder.join(format!("{name}.mov")), name.into()));
    let mut results = Vec::new();
    println!(
        "{} drawing {} × {}, ms a frame: whole frame / its part on the GPU",
        renderer(&folder, 1)?.adapter_name(),
        SIZE.0,
        SIZE.1
    );
    println!("{:<34}{:<7}{}", "", "clip", GPUS.map(|gpu| format!("{:>16}", format!("GPU ÷ {gpu}"))).concat());
    let started = Instant::now();
    for scenario in &scenarios() {
        project(&assets[0].as_ref().map_err(|e| anyhow::anyhow!("{e:#}"))?.clone(), scenario)?;
    }
    for scenario in scenarios().iter().filter(|s| wanted.is_empty() || wanted.iter().any(|w| s.name.contains(w))) {
        for asset in assets.iter().flatten() {
            if enhance::unfit(asset).is_some() && scenario.name == "enhance" {
                continue;
            }
            let project = project(asset, scenario)?;
            prepare(&folder.join("cache"), &project)?;
            let mut row = json!({"name": scenario.name, "clip": asset.id});
            print!("{:<34}{:<7}", scenario.name, asset.id);
            for gpu in GPUS {
                let [whole, drawn] = draw(&folder, &project, gpu)?;
                row[format!("draw_{gpu}")] = json!([whole, drawn]);
                print!("{:>16}", format!("{whole:.1} / {drawn:.1}"));
            }
            println!();
            if scenario.name == "plain" {
                let [recorded, copy] = late(&folder, &project)?;
                println!(
                    "    video late in {recorded:.0} % of frames from the recorded file, {copy:.0} % from its copy"
                );
                row["late_percent"] = json!([recorded, copy]);
            }
            // The 4K one plays from a copy of the same size as the 1080p one, so its video is the harder of the two.
            if scenario.combined && asset.id == "4K" {
                for gpu in GPUS {
                    row[format!("play_{gpu}")] = play(&folder, &project, gpu)?;
                }
            }
            results.push(row);
        }
    }
    let out = folder.join("bench.json");
    std::fs::write(&out, serde_json::to_vec_pretty(&results)?)?;
    println!("Took {:.0} s. Written to {}", started.elapsed().as_secs_f64(), out.display());
    Ok(())
}
