//! The eyes of clips with eye contact (`nuzky_engine::eyes`), measured with YuNet and Face Mesh: the engine decodes,
//! filters and stores them, this runs the models.
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nuzky_engine::{eyes, model::Asset};

use crate::frame::Frame;
use crate::models;
use crate::nets::{FaceMesh, Yunet, check_cancel};

/// The longer side of the copy YuNet looks for the face in.
const DETECT_SIDE: u32 = 640;
/// The side of Face Mesh's crop in pixels; a wider face is averaged over more points per pixel.
const MESH_SIDE: f32 = 256.0;
/// Face Mesh crops 1.5 times the face's box.
const MESH_SCALE: f32 = 1.5;

/// Measures the `chunks` of one file's eyes, as `nuzky_engine::eyes::needed` names them; `nuzky_vision::matte::prepare`
/// measures every file a project needs. Fails with `MODEL_MISSING` before any work when the face models are not installed.
pub fn prepare_file(
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    cache_dir: &Path,
    models_dir: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<()> {
    models::require(models::EYES, models_dir)?;
    let (mut yunet, mut mesh) = (Yunet::load(models_dir)?, FaceMesh::load(models_dir)?);
    let mut measure = |rgba: &[u8], (width, height): (u32, u32)| -> Result<Option<Vec<[f32; 3]>>> {
        let frame = Frame { width, height, rgba: rgba.to_vec() };
        let small = frame.fit(DETECT_SIDE);
        let k = width as f32 / small.width as f32;
        // The speaker is the largest face.
        let faces = yunet.detect(&small, cancel)?;
        let Some(face) = faces.iter().max_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3]))) else {
            return Ok(None);
        };
        let face = face.scaled(k);
        let taps = (face.rect[2].max(face.rect[3]) * MESH_SCALE / MESH_SIDE).ceil().max(1.0) as usize;
        Ok(mesh.landmarks_sampled(&frame, &face, taps, cancel)?.map(|landmarks| landmarks.points))
    };
    eyes::prepare(cache_dir, asset, chunks, &mut measure, &mut |p| {
        check_cancel(cancel)?;
        progress(p);
        Ok(())
    })
}
