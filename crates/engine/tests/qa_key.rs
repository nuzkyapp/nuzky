//! Chroma key: patches of known colours in front of a screen, drawn over a track below, against what each patch must
//! look like; and the screen's colour found and picked in a phone's sideways video.
mod qa_support;

use std::path::{Path, PathBuf};

use nuzky_engine::key::{find_screen, pick_color};
use nuzky_engine::media::probe;
use nuzky_engine::model::*;
use nuzky_engine::{Pending, Renderer, Wait, matte};
use qa_support::*;

const GREEN: [u8; 3] = [56, 161, 87];
const BLUE: [u8; 3] = [24, 86, 196];
const BELOW: [u8; 3] = [224, 112, 48];
const CELL: usize = 40;
const H: u32 = CELL as u32;

/// Every patch side by side in a PNG, each `CELL` pixels wide.
fn patches(dir: &Path, name: &str, colours: &[[u8; 3]]) -> PathBuf {
    let mut ppm = format!("P6\n{} {H}\n255\n", colours.len() * CELL).into_bytes();
    for _ in 0..H {
        ppm.extend(colours.iter().flat_map(|c| c.repeat(CELL)));
    }
    let (source, out) = (dir.join(format!("{name}.ppm")), dir.join(format!("{name}.png")));
    std::fs::write(&source, ppm).unwrap();
    ff(&["-i", source.to_str().unwrap()], &out);
    out
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn key(color: [u8; 3]) -> ChromaKey {
    ChromaKey::Color { color: hex(color), strength: 0.5, softness: 0.5, spill: 0.5 }
}

fn set_key(project: &mut Project, track: usize, key: ChromaKey) {
    let ClipContent::Media { chroma_key, .. } = &mut project.tracks[track].clips[0].content else { panic!() };
    *chroma_key = key;
}

/// The picture at `path` over a plain one on the main track, with `key`.
fn over(dir: &Path, path: &Path, key: ChromaKey) -> Project {
    let mut project = Project::new("key");
    let top = probe(path, "top".into()).unwrap();
    let below = probe(&patches(dir, "below", &[BELOW; 3]), "below".into()).unwrap();
    (project.canvas.width, project.canvas.height) = (top.width, top.height);
    let mut plain = clip("below", "below", 0, 2_000_000);
    if let ClipContent::Media { transform, .. } = &mut plain.content {
        transform.scale = 20.0;
    }
    project.tracks[0].clips.push(plain);
    let over = Track {
        id: "over".into(),
        kind: TrackKind::Video,
        name: "Over".into(),
        muted: false,
        hidden: false,
        keep_in_place: false,
        clips: vec![clip("top", "top", 0, 2_000_000)],
        translation: None,
    };
    project.tracks.insert(1, over);
    project.assets.extend([below, top]);
    set_key(&mut project, 1, key);
    project
}

fn draw(renderer: &mut Renderer, project: &Project) -> Vec<u8> {
    let (w, h) = (project.canvas.width, project.canvas.height);
    renderer.render(project, 500_000, w, h, Wait::Exact, false).unwrap()
}

/// The colour in the middle of patch `i`.
fn patch(rgba: &[u8], i: usize, count: usize) -> [u8; 3] {
    let at = (H as usize / 2 * count * CELL + i * CELL + CELL / 2) * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2]]
}

fn off(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap()
}

/// `share` of `front` over `back`, as a strand of hair thinner than a pixel leaves it.
fn mix(front: [u8; 3], back: [u8; 3], share: f32) -> [u8; 3] {
    std::array::from_fn(|c| (front[c] as f32 * share + back[c] as f32 * (1.0 - share)).round() as u8)
}

#[test]
fn shades_of_the_screen_go_and_other_colours_stay() {
    if !available() {
        return;
    }
    let dir = dir("key-colours");
    let mut renderer = Renderer::new().unwrap();
    let shade = |c: [u8; 3], light: f32| c.map(|v| (v as f32 * light).round().min(255.0) as u8);
    // White, black, skin, dark and fair hair, a yellow shirt, khaki and a red one.
    let kept = [
        [245; 3],
        [12, 12, 14],
        [220, 170, 145],
        [58, 40, 32],
        [212, 180, 130],
        [250, 210, 20],
        [120, 110, 80],
        [190, 30, 40],
    ];
    for screen in [GREEN, BLUE] {
        let gone = [screen, shade(screen, 0.8), shade(screen, 1.2)];
        let colours: Vec<[u8; 3]> = gone.iter().chain(&kept).copied().collect();
        let project = over(&dir, &patches(&dir, &hex(screen)[1..], &colours), key(screen));
        let shown = draw(&mut renderer, &project);
        for i in 0..gone.len() {
            let got = patch(&shown, i, colours.len());
            assert!(off(got, BELOW) <= 3, "shade {i} of {screen:?} shows {got:?}, not the track below");
        }
        for (i, colour) in kept.iter().enumerate() {
            let got = patch(&shown, gone.len() + i, colours.len());
            assert!(off(got, *colour) <= 12, "{colour:?} in front of {screen:?} became {got:?}");
        }
    }
}

#[test]
fn a_strand_over_the_screen_keeps_its_own_colour_over_the_track_below() {
    if !available() {
        return;
    }
    let dir = dir("key-strands");
    let mut renderer = Renderer::new().unwrap();
    for (name, hair) in [("dark", [58, 40, 32]), ("fair", [225, 205, 170])] {
        let colours: Vec<[u8; 3]> = [0.75, 0.5].iter().map(|&share| mix(hair, GREEN, share)).collect();
        let project = over(&dir, &patches(&dir, name, &colours), key(GREEN));
        let shown = draw(&mut renderer, &project);
        for i in 0..colours.len() {
            let [r, g, b] = patch(&shown, i, colours.len()).map(i32::from);
            // The hair and the track below are both red over green over blue, while the recorded pixel is green first.
            // A solid pixel stays a little paler than the hair: taking out more would turn grey hair pink.
            assert!(r > g && g > b, "{name} hair over the screen, patch {i}, shows green: {:?}", [r, g, b]);
        }
    }
}

#[test]
fn a_key_works_with_everything_else_on_the_clip() {
    if !available() {
        return;
    }
    let dir = dir("key-with");
    let skin = [220, 170, 145];
    let mut project = over(&dir, &patches(&dir, "with", &[GREEN, skin, GREEN]), key(GREEN));
    let mut renderer = Renderer::new().unwrap();
    // As an export draws: a missing outline of a person fails.
    renderer.use_mattes(dir.join("cache"), Pending::Fail);
    let background = |project: &mut Project, value: Background| {
        let ClipContent::Media { background, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
        *background = value;
    };

    // A colour behind fills where the screen was and needs no outline of a person, nor does a blur.
    background(&mut project, Background::Color { color: "#2040c0".into() });
    assert!(matte::missing(&dir.join("cache"), &project).is_empty());
    let shown = draw(&mut renderer, &project);
    assert!(off(patch(&shown, 0, 3), [0x20, 0x40, 0xc0]) <= 2 && off(patch(&shown, 1, 3), skin) <= 3);
    background(&mut project, Background::Blur { strength: 0.5 });
    let shown = draw(&mut renderer, &project);
    assert!(off(patch(&shown, 0, 3), BELOW) <= 3 && off(patch(&shown, 1, 3), skin) <= 3);
    background(&mut project, Background::None);

    // A shadow around the clip does not darken what shows through.
    let shadow = |project: &mut Project, value: Option<Shape>| {
        let ClipContent::Media { shape, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
        *shape = value;
    };
    shadow(&mut project, Some(Shape { shadow: 0.8, ..Shape::default() }));
    let shown = draw(&mut renderer, &project);
    assert!(off(patch(&shown, 0, 3), BELOW) <= 3, "{:?} is darker than the track below", patch(&shown, 0, 3));
    shadow(&mut project, None);

    // Adjust changes the subject, not what shows through.
    let ClipContent::Media { adjust, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
    adjust.saturation = -1.0;
    let shown = draw(&mut renderer, &project);
    let grey = patch(&shown, 1, 3);
    assert!(grey[0].abs_diff(grey[2]) <= 2, "{grey:?} is not grey");
    assert!(off(patch(&shown, 0, 3), BELOW) <= 3);

    // Picking the colour shows the clip with its screen.
    renderer.set_unkeyed(Some("top".into()));
    let ClipContent::Media { adjust, .. } = &mut project.tracks[1].clips[0].content else { panic!() };
    adjust.saturation = 0.0;
    assert!(off(patch(&draw(&mut renderer, &project), 0, 3), GREEN) <= 3);
    renderer.set_unkeyed(None);

    // Alone on the main track, a blurred canvas background does not bring the screen back.
    let top = project.tracks.remove(1);
    project.tracks[0].clips = top.clips;
    project.canvas.background = "#101820".into();
    project.canvas.background_blur = 0.6;
    let shown = draw(&mut renderer, &project);
    assert!(off(patch(&shown, 0, 3), [0x10, 0x18, 0x20]) <= 3, "{:?}", patch(&shown, 0, 3));
    assert!(off(patch(&shown, 1, 3), skin) <= 3);
}

/// Nuzky 0.1.15 and older would open the file and drop the key, so the file says a format they refuse.
#[test]
fn a_keyed_project_is_saved_in_a_format_older_nuzkys_refuse() {
    if !available() {
        return;
    }
    let dir = dir("key-format");
    let mut project = over(&dir, &patches(&dir, "format", &[GREEN; 3]), key(GREEN));
    assert_eq!(project.format(), 6);
    let saved = serde_json::to_value(&project).unwrap();
    assert_eq!(serde_json::from_value::<Project>(saved).unwrap(), project);
    set_key(&mut project, 1, ChromaKey::None);
    assert_eq!(project.format(), 1);
    assert!(!serde_json::to_string(&project).unwrap().contains("chromaKey"));
}

/// The left third of the upright picture is lit skin on top and grey below, the rest an unevenly lit screen.
#[test]
fn the_colour_is_found_and_picked_in_a_phones_sideways_video() {
    if !available() {
        return;
    }
    let dir = dir("key-phone");
    let (w, h) = (360usize, 640usize);
    let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            let light = 1.0 - 0.5 * y as f32 / h as f32;
            let screen = GREEN.map(|v| (v as f32 * light).round() as u8);
            ppm.extend(if x >= w / 3 {
                screen
            } else if y < h / 2 {
                [220, 170, 145]
            } else {
                [128; 3]
            });
        }
    }
    let (source, sideways, path) = (dir.join("upright.ppm"), dir.join("sideways.mov"), dir.join("phone.mov"));
    std::fs::write(&source, ppm).unwrap();
    let yuv = "transpose=2,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p";
    let tags = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];
    let args = ["-loop", "1", "-i", source.to_str().unwrap(), "-t", "2", "-r", "30", "-vf", yuv, "-c:v", "libx264"];
    ff(&[&args[..], &tags, &["-crf", "12"]].concat(), &sideways);
    ff(&["-display_rotation:v:0", "-90", "-i", sideways.to_str().unwrap(), "-c", "copy"], &path);
    let project = over(&dir, &path, ChromaKey::None);
    let cache = dir.join("cache");

    let rgb = |hex: String| parse_color(&hex)[..3].iter().map(|v| v * 255.0).collect::<Vec<_>>();
    let found = rgb(find_screen(&cache, &project, "top").unwrap().expect("a screen"));
    let light = found[1] / GREEN[1] as f32;
    assert!((0.7..=1.02).contains(&light), "{found:?} is a dark shade of the screen");
    assert!((0..3).all(|c| (found[c] - GREEN[c] as f32 * light).abs() < 6.0), "{found:?} is not the screen's colour");
    assert_eq!(find_screen(&cache, &project, "below").unwrap(), None, "a plain orange picture has no screen");

    for (at, want) in
        [([0.1, 0.1], [220.0, 170.0, 145.0]), ([0.1, 0.9], [128.0; 3]), ([0.8, 0.02], [55.0, 159.0, 86.0])]
    {
        let picked = rgb(pick_color(&cache, &project, "top", 500_000, at).unwrap());
        assert!((0..3).all(|c: usize| (picked[c] - want[c]).abs() < 6.0), "{at:?}: {picked:?}, not {want:?}");
    }
    assert!(pick_color(&cache, &project, "top", 500_000, [1.2, 0.5]).is_err());
}
