//! Shapes are drawn by the renderer at the output's own resolution: an edge is as sharp in a 4K frame as in a 1080p
//! one, an outline is as wide on the picture at any resolution and however far the shape is scaled, fills, lines and
//! arrows take their colours, and the export shows what the preview does.
mod qa_support;
use nuzky_engine::{
    Renderer, Wait,
    edit::EditCmd,
    export::{ExportOptions, export},
    model::*,
};
use qa_support::*;
use std::sync::atomic::AtomicBool;

const LENGTH_US: i64 = 400_000;

fn white(width: u32, height: u32) -> Project {
    let mut p = Project::new("Shapes");
    p.canvas =
        Canvas { width, height, fps: 25, background: "#ffffff".into(), background_blur: 0.0, quality_chosen: false };
    p
}

fn add(p: &mut Project, kind: ShapeKind, style: ShapeStyle, transform: Transform) -> String {
    let cmd = EditCmd::AddShape {
        start_us: 0,
        duration_us: Some(LENGTH_US),
        kind,
        style: Some(style),
        transform: Some(transform),
    };
    p.apply(cmd).unwrap().select[0].clone()
}

fn outline(width: f32, height: f32, color: &str, stroke: f32) -> ShapeStyle {
    ShapeStyle { width, height, fill: None, stroke_color: color.into(), stroke_width: stroke, radius: 0.0 }
}

fn at(x: f32, y: f32, scale: f32) -> Transform {
    Transform { x, y, scale, ..Transform::default() }
}

/// How much of the pixel the shape covers, from its red channel: the shapes here are blue or black on white.
fn ink(rgba: &[u8], w: u32, x: u32, y: u32) -> f32 {
    1.0 - rgba[((y * w + x) * 4) as usize] as f32 / 255.0
}

fn pixel(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// The outline crossed along a column or a row: its width in output pixels, the sum of what each pixel shows of it,
/// and how many pixels it covers only in part, which a sharp edge keeps to one or two at each side.
fn crossing(samples: impl Iterator<Item = f32>) -> (f32, usize) {
    let samples: Vec<f32> = samples.collect();
    let width = samples.iter().sum();
    let partial = samples.iter().filter(|&&c| c > 0.05 && c < 0.95).count();
    (width, partial)
}

#[test]
fn an_ellipse_keeps_a_sharp_edge_and_its_outline_width_at_every_resolution_and_scale() {
    let mut p = white(1920, 1080);
    // Almost as wide as the picture and a sixth as high, the oval from issue #469 that came out with a fat line as a
    // sticker.
    add(&mut p, ShapeKind::Ellipse, outline(1800.0, 300.0, "#0000ff", 6.0), at(0.0, 0.0, 1.0));
    let mut renderer = Renderer::new().unwrap();
    for out_w in [1920, 3840] {
        let k = out_w / 1920;
        let (w, h) = (out_w, 1080 * k);
        let frame = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
        // Down the middle, through the top of the ellipse 150 px above the centre.
        let (top, partial) = crossing((0..h / 2).map(|y| ink(&frame, w, w / 2, y)));
        assert!(
            (top - 6.0 * k as f32).abs() < 0.5,
            "{out_w} px wide: the outline at the top is {top} px, not {}",
            6 * k
        );
        assert!(partial <= 4, "{out_w} px wide: {partial} pixels of the outline's edges are blurred");
        // Across the narrow end, where the curve is tightest, the outline is just as wide.
        let (end, partial) = crossing((0..w / 8).map(|x| ink(&frame, w, x, h / 2)));
        assert!(
            (end - 6.0 * k as f32).abs() < 0.75,
            "{out_w} px wide: the outline at the end is {end} px, not {}",
            6 * k
        );
        assert!(partial <= 4, "{out_w} px wide: {partial} pixels of the outline's end are blurred");
        // Without a fill the picture shows through the middle.
        assert_eq!(pixel(&frame, w, w / 2, h / 2), [255, 255, 255]);
    }

    // Scaled to a third, the ellipse is smaller but its outline as wide.
    let mut small = white(1920, 1080);
    add(&mut small, ShapeKind::Ellipse, outline(1800.0, 300.0, "#0000ff", 6.0), at(0.0, 0.0, 1.0 / 3.0));
    let frame = renderer.render(&small, 0, 1920, 1080, Wait::Exact, false).unwrap();
    let (top, _) = crossing((0..540).map(|y| ink(&frame, 1920, 960, y)));
    assert!((top - 6.0).abs() < 0.5, "scaled to a third, the outline is {top} px, not 6");
    let first = (0..540).find(|&y| ink(&frame, 1920, 960, y) > 0.5).unwrap();
    assert!((488..=492).contains(&first), "scaled to a third, the top of the ellipse is at {first}, not 490");
}

#[test]
fn fills_corners_lines_and_arrows_take_their_colours() {
    let mut p = white(1920, 1080);
    let rounded = ShapeStyle { fill: Some("#00ff00".into()), radius: 0.5, ..outline(600.0, 400.0, "#000000", 10.0) };
    // Centred 480 px left of the middle.
    add(&mut p, ShapeKind::RoundedRectangle, rounded, at(-0.25, 0.0, 1.0));
    add(&mut p, ShapeKind::Arrow, outline(500.0, 0.0, "#ff0000", 12.0), at(0.2, -0.3, 1.0));
    add(&mut p, ShapeKind::Line, outline(500.0, 0.0, "#0000ff", 16.0), at(0.2, 0.3, 1.0));
    let mut renderer = Renderer::new().unwrap();
    let frame = renderer.render(&p, 0, 1920, 1080, Wait::Exact, false).unwrap();
    let at = |x, y| pixel(&frame, 1920, x, y);
    // The rounded rectangle spans x 180..780 and y 340..740: filled, outlined 10 px inside its edge, its corners round.
    assert_eq!(at(480, 540), [0, 255, 0]);
    assert_eq!(at(185, 540), [0, 0, 0]);
    assert_eq!(at(195, 540), [0, 255, 0]);
    assert_eq!(at(182, 342), [255, 255, 255], "the corner of a rounded rectangle is cut off");
    // The arrow runs from x 1094 to 1594 on y 216: a 12 px shaft and a head 48 px long, 58 px wide.
    let red = |x: u32, y: u32| at(x, y)[0] > 200 && at(x, y)[1] < 60;
    let thick = |x: u32| (100..330).filter(|&y| red(x, y)).count();
    assert!((11..=13).contains(&thick(1300)), "the shaft is {} px thick", thick(1300));
    assert!((50..=62).contains(&thick(1550)), "the head is {} px wide near its base", thick(1550));
    assert!(red(1588, 216) && !red(1598, 216), "the arrow points right and ends at its tip");
    // The line runs from x 1094 to 1594 on y 864, 16 px thick, with round ends.
    let blue = |x: u32, y: u32| at(x, y)[2] > 200 && at(x, y)[0] < 60;
    assert!(blue(1344, 857) && blue(1344, 870) && !blue(1344, 853) && !blue(1344, 874));
    assert!(blue(1096, 864) && !blue(1096, 857), "a line's end is round");
}

#[test]
fn a_short_thick_arrow_still_ends_in_a_point() {
    // 480 px long and 40 px thick, scaled to a tenth: 48 px long with its line thicker than its head is wide.
    let mut p = white(1920, 1080);
    add(&mut p, ShapeKind::Arrow, outline(480.0, 0.0, "#ff0000", 40.0), at(0.0, 0.0, 0.1));
    let frame = Renderer::new().unwrap().render(&p, 0, 1920, 1080, Wait::Exact, false).unwrap();
    let red = |x: u32, y: u32| pixel(&frame, 1920, x, y)[1] < 128;
    let tall = |x: u32| (500..580).filter(|&y| red(x, y)).count();
    // The tip is at x 984: two pixels before it the arrow is about two pixels high, not the round end of its line.
    assert!(tall(982) <= 4, "two pixels before the tip the arrow is {} px high", tall(982));
    assert!((38..=42).contains(&tall(962)), "the line is {} px thick", tall(962));
    assert!(!(985..1000).any(|x| red(x, 540)), "nothing passes the tip");
}

#[test]
fn the_export_draws_shapes_as_the_preview_does() {
    if !available() {
        return;
    }
    let d = dir("shapes-export");
    let mut p = white(640, 360);
    add(&mut p, ShapeKind::Ellipse, outline(600.0, 120.0, "#0a84ff", 4.0), at(0.0, 0.0, 1.0));
    let filled = ShapeStyle { fill: Some("#30d158".into()), radius: 0.3, ..outline(200.0, 120.0, "#000000", 6.0) };
    add(&mut p, ShapeKind::RoundedRectangle, filled, at(-0.25, -0.25, 1.0));
    add(&mut p, ShapeKind::Arrow, outline(200.0, 0.0, "#ff453a", 8.0), at(0.25, 0.3, 1.0));
    let mut renderer = Renderer::new().unwrap();
    let shown = renderer.render(&p, 200_000, 640, 360, Wait::Exact, false).unwrap();

    let out = d.join("export.mp4");
    let options = ExportOptions { preset: "ultrafast".into(), crf: 4, replace_existing: true, ..Default::default() };
    export(&p, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
    let decoded = raw(&out, &[]);
    let size = 640 * 360 * 4;
    let index = 5;
    let error = mae(&decoded[index * size..(index + 1) * size], &shown);
    assert!(error < 4.0, "the export differs from the preview: MAE {error}");
}
