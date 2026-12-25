//! A 3D scene of a motion graphic as the renderer draws it: over the footage where it is clear, alike in a small preview
//! and a full export and while playing, in the light of an HDR export, bending the footage through glass, and left out
//! without losing the graphic's flat part when it cannot be drawn.
use nuzky_engine::{Renderer, Wait, edit::EditCmd, model::*};
use serde_json::{Value, json};
use std::time::Duration;

const LENGTH_US: i64 = 4_000_000;

fn project(background: &str, scene: Value) -> Project {
    let mut p = Project::new("Three");
    p.canvas = Canvas {
        width: 1080,
        height: 1920,
        fps: 30,
        background: background.into(),
        background_blur: 0.0,
        quality_chosen: false,
    };
    let cmd = EditCmd::AddGraphic {
        start_us: 0,
        duration_us: Some(LENGTH_US),
        scene,
        values: None,
        cues: None,
        transform: None,
    };
    p.apply(cmd).unwrap();
    p
}

/// A lit wall of tiles with a letter and a glass ball in front, moving.
fn busy() -> Value {
    json!({"three": {"background": "#203040", "camera": {"position": ["sin(t)", 0, 18.7], "aperture": 0.1},
        "lights": [{"type": "directional", "position": [-5, 7, 8]},
            {"type": "spot", "position": [0, 8, 4], "intensity": 2, "haze": 0.3}],
        "objects": [
            {"type": "box", "points": {"tiles": [11, 18], "rows": 9, "columns": 3}, "position": ["px", "py", -1.5],
             "size": ["pw", "ph", 0.6], "color": "#2B7A78"},
            {"type": "text", "text": "Ř", "size": 6, "position": [0, 2, 0], "color": "#FF7A3D"},
            {"type": "sphere", "radius": 1.5, "position": [0, -4, 1], "glass": 1, "roughness": 0.05}]}})
}

/// A renderer that waits as an export does: Windows without a graphics card draws `busy` at 540×960 for 48 s when
/// nothing else runs.
fn renderer(hdr: bool) -> Renderer {
    let mut renderer = Renderer::with_range(hdr).unwrap();
    renderer.wait_for_effects();
    renderer
}

fn frame(p: &Project, t_us: i64, (w, h): (u32, u32), wait: Wait, playing: bool) -> Vec<u8> {
    let mut renderer = renderer(false);
    // The first frame of playback is as detailed on every computer; the next ones follow how fast it draws.
    let out = renderer.render(p, t_us, w, h, wait, playing).unwrap();
    assert!(renderer.skipped_effects().is_empty(), "{:?}", renderer.skipped_effects());
    out
}

/// The size of an export, or a smaller one without a graphics card: `less` on Windows, whose software driver draws `busy`
/// for 90 s at 1080×1920 and for over 6 minutes in 4K, and at most 1080×1920 on Linux, where 4K kept GitHub's tests
/// waiting for half a minute after all others had ended.
fn export_size(size: (u32, u32), less: (u32, u32)) -> (u32, u32) {
    let renderer = Renderer::new().unwrap();
    let adapter = renderer.adapter_name();
    if adapter.contains("Microsoft Basic Render Driver") {
        less
    } else if adapter.contains("llvmpipe") {
        (size.0.min(1080), size.1.min(1920))
    } else {
        size
    }
}

fn mean(rgba: &[u8], w: u32, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> [f32; 3] {
    let mut sum = [0.0; 3];
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            (0..3).for_each(|c| sum[c] += rgba[i + c] as f32);
        }
    }
    sum.map(|s| s / ((x1 - x0) * (y1 - y0)) as f32)
}

/// The mean and the largest difference of two pictures over blocks of `block` pixels of the smaller one.
fn difference(a: &[u8], (aw, ah): (u32, u32), b: &[u8], bw: u32, block: u32) -> (f32, f32) {
    let k = bw / aw;
    let (mut sum, mut most, mut n) = (0.0f32, 0.0f32, 0.0f32);
    for y in (0..ah - block).step_by(block as usize) {
        for x in (0..aw - block).step_by(block as usize) {
            let one = mean(a, aw, (x, y, x + block, y + block));
            let two = mean(b, bw, (x * k, y * k, (x + block) * k, (y + block) * k));
            let d = one.iter().zip(two).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            (sum, most, n) = (sum + d, most.max(d), n + 1.0);
        }
    }
    (sum / n, most)
}

#[test]
fn a_small_preview_and_playback_show_what_the_export_does() {
    let p = project("#000000", busy());
    let size = export_size((1080, 1920), (540, 960));
    let full = frame(&p, 1_000_000, size, Wait::Exact, false);
    let small = frame(&p, 1_000_000, (270, 480), Wait::Exact, false);
    let (average, most) = difference(&small, (270, 480), &full, size.0, 10);
    assert!(average < 1.5 && most < 14.0, "a small preview differs by {average}, at most {most}");
    let playing = frame(&p, 1_000_000, (270, 480), Wait::Ready, true);
    let (average, most) = difference(&playing, (270, 480), &small, 270, 10);
    assert!(average < 2.5 && most < 24.0, "playback differs by {average}, at most {most}");
}

#[test]
fn a_scene_draws_at_the_sizes_thumbnails_and_measuring_ask_for() {
    let p = project("#000000", busy());
    for size in [(9, 16), (36, 64), (60, 106), export_size((2160, 3840), (270, 480))] {
        let out = frame(&p, 1_000_000, size, Wait::Exact, false);
        assert!(mean(&out, size.0, (0, 0, size.0, size.1))[1] > 40.0, "{size:?}");
    }
}

#[test]
fn the_scene_keeps_the_picked_colour_and_leaves_the_footage_clear_around_it() {
    let scene = json!({"three": {"env": {"footage": 0}, "objects": [
        {"type": "box", "size": [4, 4, 1], "color": "#C83C28", "roughness": 0.9, "clearcoat": 0, "grain": 0}]}});
    let p = project("#3050a0", scene);
    let out = frame(&p, 0, (540, 960), Wait::Exact, false);
    assert_eq!(mean(&out, 540, (10, 10, 60, 60)).map(f32::round), [48.0, 80.0, 160.0]);
    let [r, g, b] = mean(&out, 540, (240, 450, 300, 510));
    assert!((r - 200.0).abs() < 45.0 && r > 2.2 * g && r > 2.2 * b, "{r} {g} {b}");
}

#[test]
fn glass_shows_the_footage_behind_it_and_a_shadow_falls_on_it() {
    let glass = json!({"three": {"env": {"boxes": []}, "lights": [], "objects": [
        {"type": "sphere", "radius": 3, "glass": 1, "roughness": 0.02}]}});
    let out = frame(&project("#20c040", glass), 0, (540, 960), Wait::Exact, false);
    let [r, g, b] = mean(&out, 540, (260, 470, 280, 490));
    assert!(g > 120.0 && g > r * 1.5 && g > b * 1.3, "{r} {g} {b}");
    let shadow = json!({"three": {"wall": -1, "lights": [{"type": "directional", "position": [-6, 0, 8]}], "objects": [
        {"type": "box", "size": [3, 3, 0.4]}]}});
    let out = frame(&project("#ffffff", shadow), 0, (540, 960), Wait::Exact, false);
    let (lit, dark) = (mean(&out, 540, (60, 460, 90, 500))[0], mean(&out, 540, (356, 460, 372, 500))[0]);
    assert!(lit > 225.0 && dark < lit - 40.0, "{lit} {dark}");
}

#[test]
fn an_hdr_frame_draws_the_scene_at_the_light_of_sdr_white() {
    let scene = json!({"three": {"background": "#808080", "objects": []}});
    let p = project("#000000", scene);
    let mut renderer = renderer(true);
    let out = renderer.render(&p, 0, 270, 480, Wait::Exact, false).unwrap();
    let texel = |i: usize| f32::from(u16::from_le_bytes([out[i], out[i + 1]])) / 65535.0;
    let middle = texel((240 * 270 + 135) * 8);
    assert!((0.35..0.6).contains(&middle), "mid grey is {middle} of HLG");
}

#[test]
fn a_scene_too_slow_to_play_is_still_whole_in_a_still() {
    let scene = json!({"name": "Broken 3D", "three": {"objects": [{"type": "sphere", "radius": 4, "color": "#ff0000"}]},
        "artboard": {"anchor": "center"}, "root": {"type": "box", "w": 200, "h": 200, "fill": "#00ff00"}});
    let p = project("#000000", scene);
    let mut renderer = Renderer::new().unwrap();
    renderer.set_gpu_timeout(Duration::from_millis(200));
    // Whole 3D frames may take a computer without a graphics card longer than the minute the preview gives them.
    renderer.set_export_limits(Duration::from_secs(600), Duration::from_secs(600));
    let both = renderer.render(&p, 500_000, 270, 480, Wait::Exact, false).unwrap();
    assert!(mean(&both, 270, (75, 240, 80, 245))[0] > 60.0);
    renderer.hang_gpu(1);
    let played = renderer.render(&p, 500_000, 270, 480, Wait::Ready, true).unwrap();
    assert_eq!(mean(&played, 270, (75, 240, 80, 245)), [0.0; 3], "the frame that hung plays without the 3D part");
    let after = renderer.render(&p, 500_000, 270, 480, Wait::Exact, false).unwrap();
    assert!(mean(&after, 270, (75, 240, 80, 245))[0] > 60.0, "a paused frame and an export have it");
    assert!(renderer.skipped_effects().is_empty());
}
