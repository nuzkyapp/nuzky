//! How a cut will look before it is made: the last picture before it against the first one after it, drawn as the
//! planned project draws them, with their framing. It says how far the speaker's head jumps, how much of the picture
//! changes and whether the eyes are shut on either side.
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result};
use nuzky_engine::{Project, Renderer};
use serde::Serialize;

use crate::frame::Frame;
use crate::models;
use crate::nets::{Blendshapes, Detection, FaceMesh, Yunet};
use crate::thumbnails::in_parallel;
use crate::timeline;

/// Long side of the picture looked at; a face a tenth of it wide still gives its eyes.
const LOOK_SIDE: u32 = 640;
/// Long side of the copy two pictures are compared in, coarse enough that grain and codec noise vanish.
const COMPARE_SIDE: u32 = 64;
/// A cell of that copy this much lighter or darker has changed.
const CHANGED: f32 = 0.06;
const BLACK: f32 = 0.02;

/// The speaker's face in one picture, in shares of the picture's height.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Face {
    /// Between the eyes.
    pub at: [f32; 2],
    /// From the eyes to the mouth.
    pub size: f32,
    /// From the outer corner of one eye to that of the other.
    pub width: f32,
    /// 0 open to 1 shut, of the more closed eye.
    pub blink: f32,
    /// Head turn, 0 to the camera.
    pub yaw: f32,
}

pub struct Look {
    pub face: Option<Face>,
    small: Vec<f32>,
    /// Width over height.
    aspect: f32,
}

/// A cut as it will look.
#[derive(Clone, Debug, Serialize)]
pub struct Join {
    pub t_us: i64,
    /// Where the face is after the cut, as a transform's offset from the middle of the canvas.
    pub at: Option<[f32; 2]>,
    /// How far the head jumps, in shares of the picture's width; none without a face on both sides.
    pub moves: Option<f32>,
    /// How many times larger the face is after the cut.
    pub grows: Option<f32>,
    pub turn: Option<f32>,
    /// Share of the picture that changes, black bars around it left out.
    pub changed: f32,
    /// How shut the eyes are before and after the cut.
    pub blink: [f32; 2],
}

pub(crate) struct Looker {
    renderer: Renderer,
    yunet: Yunet,
    mesh: FaceMesh,
    blend: Blendshapes,
}

impl Looker {
    pub(crate) fn new(models_dir: &Path) -> Result<Self> {
        Ok(Self {
            renderer: Renderer::new().context("Starting frame renderer")?,
            yunet: Yunet::load(models_dir)?,
            mesh: FaceMesh::load(models_dir)?,
            blend: Blendshapes::load(models_dir)?,
        })
    }

    pub(crate) fn look(&mut self, project: &Project, t: i64, size: (u32, u32), cancel: &AtomicBool) -> Result<Look> {
        let frame = timeline::render(&mut self.renderer, project, t, size, cancel)?;
        Ok(Look { face: self.face(&frame, cancel)?, small: frame.fit(COMPARE_SIDE).luma(), aspect: size.0 as f32 / size.1 as f32 })
    }

    fn face(&mut self, frame: &Frame, cancel: &AtomicBool) -> Result<Option<Face>> {
        let area = |d: &Detection| d.rect[2] * d.rect[3];
        let faces = self.yunet.detect(frame, cancel)?;
        let Some(face) = faces.iter().max_by(|a, b| area(a).total_cmp(&area(b))) else { return Ok(None) };
        let Some(found) = self.mesh.landmarks(frame, face, cancel)? else { return Ok(None) };
        let expression = self.blend.expression(&found, cancel)?;
        // Outer eye corners and mouth corners: they hold still while the speaker blinks and talks.
        let middle = |a: usize, b: usize| {
            [0, 1].map(|k| (found.points[a][k] + found.points[b][k]) / 2.0 / frame.height as f32)
        };
        let (eyes, mouth) = (middle(33, 263), middle(61, 291));
        Ok(Some(Face {
            at: eyes,
            size: (eyes[0] - mouth[0]).hypot(eyes[1] - mouth[1]).max(1e-3),
            width: ((found.points[33][0] - found.points[263][0]).hypot(found.points[33][1] - found.points[263][1])
                / frame.height as f32)
                .max(1e-3),
            blink: expression.blink,
            yaw: expression.yaw,
        }))
    }
}

/// How many times larger a face is by its height and its width: a smile or a nod changes one of them, a turn the other,
/// and only another distance to the camera both.
fn grows(height: f32, width: f32) -> f32 {
    match (height >= 1.0, width >= 1.0) {
        (true, true) => height.min(width),
        (false, false) => height.max(width),
        _ => 1.0,
    }
}

/// How the picture changes from `before` to `after`.
pub(crate) fn compare(t_us: i64, before: &Look, after: &Look) -> Join {
    let faces = before.face.zip(after.face);
    let distance = faces.map(|(a, b)| (a.at[0] - b.at[0]).hypot(a.at[1] - b.at[1]));
    // Black on both sides is the canvas around the picture.
    let shown = || before.small.iter().zip(&after.small).filter(|(a, b)| a.max(**b) > BLACK);
    let changed = shown().filter(|(a, b)| (*a - *b).abs() > CHANGED).count();
    Join {
        t_us,
        at: after.face.map(|f| [f.at[0] / after.aspect - 0.5, f.at[1] - 0.5]),
        moves: distance.map(|d| d / after.aspect),
        grows: faces.map(|(a, b)| grows(b.size / a.size, b.width / a.width)),
        turn: faces.map(|(a, b)| (a.yaw - b.yaw).abs()),
        changed: changed as f32 / shown().count().max(1) as f32,
        blink: [before, after].map(|look| look.face.map_or(0.0, |f| f.blink)),
    }
}

/// How the cuts of `project` at `times` look. Fails with `MODEL_MISSING` when the face models are not installed.
pub fn joins(
    project: &Project,
    times: &[i64],
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Vec<Join>> {
    models::require(models::FACES, models_dir)?;
    let picture = timeline::picture(project);
    let size = timeline::size(&picture, LOOK_SIDE);
    let end = picture.duration_us();
    in_parallel(
        times,
        cancel,
        progress,
        || Looker::new(models_dir),
        |looker, &t, cancel| {
            let before = looker.look(&picture, (t - 1).clamp(0, end - 1), size, cancel)?;
            let after = looker.look(&picture, t.clamp(0, end - 1), size, cancel)?;
            Ok(compare(t, &before, &after))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_grows_only_when_its_height_and_width_do() {
        assert_eq!(grows(1.2, 1.15), 1.15);
        assert_eq!(grows(0.8, 0.9), 0.9);
        assert_eq!(grows(1.2, 0.98), 1.0);
    }
}
