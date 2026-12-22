use nuzky_engine::model::{Adjust, ClipContent};
use nuzky_engine::{Project, Renderer, Wait};

const RAMP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/color-ramp.ppm");

/// One still image filling a canvas of its own size, drawn as CLI frames draw it.
fn render(renderer: &mut Renderer, path: &str, (width, height): (u32, u32), adjust: Adjust) -> Vec<u8> {
    let project: Project = serde_json::from_value(serde_json::json!({
        "version": 1, "name": "Color",
        "canvas": { "width": width, "height": height, "fps": 30, "background": "#000000" },
        "assets": [{
            "id": "still", "name": "Still", "path": path,
            "kind": "image", "durationUs": 0, "width": width, "height": height,
            "fps": 0, "hasAudio": false
        }],
        "tracks": [{ "id": "main", "kind": "video", "clips": [{
            "id": "still", "startUs": 0, "durationUs": 1_000_000,
            "content": {
                "type": "media", "assetId": "still", "sourceInUs": 0,
                "speed": 1, "volume": 1,
                "transform": { "x": 0, "y": 0, "scale": 1, "rotation": 0, "opacity": 1 },
                "adjust": adjust
            }
        }] }]
    }))
    .unwrap();
    let ClipContent::Media { adjust: loaded, .. } = &project.tracks[0].clips[0].content else { panic!() };
    assert_eq!(*loaded, adjust);
    renderer.render(&project, 0, width, height, Wait::Exact, false).unwrap()
}

/// 256 x 16: greys from black to white in the upper half, colours in the lower half.
fn ramp(renderer: &mut Renderer, adjust: Adjust) -> Vec<u8> {
    render(renderer, RAMP, (256, 16), adjust)
}

fn rgb(frame: &[u8], x: usize) -> [i32; 3] {
    let p = &frame[(4 * 256 + x) * 4..];
    [p[0], p[1], p[2]].map(i32::from)
}

fn each_control(amount: f32) -> Vec<(&'static str, Adjust)> {
    let d = Adjust::default();
    let mut controls = vec![
        ("exposure", Adjust { exposure: amount, ..d }),
        ("brightness", Adjust { brightness: amount, ..d }),
        ("contrast", Adjust { contrast: amount, ..d }),
        ("highlights", Adjust { highlights: amount, ..d }),
        ("shadows", Adjust { shadows: amount, ..d }),
        ("saturation", Adjust { saturation: amount, ..d }),
        ("temperature", Adjust { temperature: amount, ..d }),
        ("tint", Adjust { tint: amount, ..d }),
    ];
    // Fade only goes up from 0.
    if amount > 0.0 {
        controls.push(("fade", Adjust { fade: amount, ..d }));
    }
    controls
}

/// Brightness, shadows and white balance once added a constant or mixed towards one: +50 brightness drew black
/// as 51 grey, -50 drew white as 204, and warming drew black as brown.
#[test]
fn light_and_colour_controls_keep_black_and_white() {
    let mut renderer = Renderer::new().unwrap();
    let d = Adjust::default();
    for amount in [-0.5, 0.5] {
        for (name, adjust) in [
            ("temperature", Adjust { temperature: amount, ..d }),
            ("tint", Adjust { tint: amount, ..d }),
            ("brightness", Adjust { brightness: amount, ..d }),
            ("shadows", Adjust { shadows: amount, ..d }),
        ] {
            let frame = ramp(&mut renderer, adjust);
            assert_eq!(rgb(&frame, 0), [0; 3], "{name} {amount}: black");
            // A white balance leaves white faintly tinted, but as light as before.
            let [r, g, b] = rgb(&frame, 255).map(|v| v as f32);
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            assert!(luma >= 250.0, "{name} {amount}: white {:?}", rgb(&frame, 255));
        }
    }
}

/// An 8 x 8 picture of one colour, drawn with `adjust`.
fn swatch(renderer: &mut Renderer, colour: [u8; 3], adjust: Adjust) -> [i32; 3] {
    let [r, g, b] = colour;
    let path = format!("{}/swatch-{r}-{g}-{b}.ppm", env!("CARGO_TARGET_TMPDIR"));
    let mut ppm = b"P6\n8 8\n255\n".to_vec();
    ppm.extend(colour.repeat(64));
    std::fs::write(&path, ppm).unwrap();
    let frame = render(renderer, &path, (8, 8), adjust);
    [frame[0], frame[1], frame[2]].map(i32::from)
}

/// Hue in degrees in OKLab, where equal angles look like equal turns of colour.
fn oklab_hue(rgb: [i32; 3]) -> f64 {
    let [r, g, b] = rgb.map(|c| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let green_red = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let blue_yellow = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    blue_yellow.atan2(green_red).to_degrees()
}

/// Temperature once kept the picture's brightness by moving green against red and blue, so warming turned skin
/// towards red and cooling towards olive: at +/-50 this skin's hue moved by -7 and +9 degrees.
#[test]
fn temperature_keeps_the_hue_of_skin() {
    const SKIN: [u8; 3] = [153, 112, 79];
    let mut renderer = Renderer::new().unwrap();
    let skin = SKIN.map(i32::from);
    for amount in [-0.5, 0.5] {
        let shown = swatch(&mut renderer, SKIN, Adjust { temperature: amount, ..Adjust::default() });
        assert!((shown[0] - skin[0]).abs() >= 10, "temperature {amount} left the skin as it was: {shown:?}");
        let moved = oklab_hue(shown) - oklab_hue(skin);
        assert!(moved.abs() <= 6.0, "temperature {amount}: {shown:?} moved the hue by {moved:.1} degrees");
    }
}

/// At full strength every control still draws darker greys darker and keeps neighbouring greys apart. Contrast and
/// brightness once clipped: contrast +100 drew a quarter of the greys as black, so dark hair and clothes went flat.
/// Exposure is left out of the second part, as more light than white holds is white; vignette darkens by place.
#[test]
fn every_control_keeps_a_grey_ramp_in_order() {
    let mut renderer = Renderer::new().unwrap();
    for amount in [-1.0, 1.0] {
        for (name, adjust) in each_control(amount) {
            let frame = ramp(&mut renderer, adjust);
            let mut flat = 1;
            for x in 1..256 {
                let (was, now) = (rgb(&frame, x - 1), rgb(&frame, x));
                assert!((0..3).all(|c| now[c] >= was[c]), "{name} {amount}: {was:?} then {now:?} at {x}");
                flat = if now == was { flat + 1 } else { 1 };
                assert!(name == "exposure" || flat <= 8, "{name} {amount}: {flat} greys up to {x} all draw as {now:?}");
            }
        }
    }
}
