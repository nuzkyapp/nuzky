//! Shapes are drawn by the renderer at the output's own resolution: an edge is as sharp in a 4K frame as in a 1080p
//! one, an outline is as wide on the picture at any resolution and however far the shape is scaled, fills, lines and
//! arrows take their colours, and the export shows what the preview does.
use crate::qa_support::*;
use nuzky_engine::{
    Renderer, Wait,
    edit::EditCmd,
    export::{ExportOptions, export},
    model::*,
};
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
