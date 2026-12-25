//! Where something found in the picture as recorded shows once its clip is stabilized (`nuzky_engine::stabilize`), so
//! Follow and Reframe place what the user sees.
use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use nuzky_engine::{
    Project,
    effects::source_time,
    model::Clip,
    stabilize::{self, Cameras, Warp},
};

use crate::nets::check_cancel;

pub(crate) struct Steadied<'a> {
    project: &'a Project,
    cameras: Cameras,
}

impl<'a> Steadied<'a> {
    /// The steady cameras of `clips`, whose motion is measured first where it is not yet.
    pub(crate) fn new(project: &'a Project, clips: &[&Clip], cache_dir: &Path, cancel: &AtomicBool) -> Result<Self> {
        let mut own = project.clone();
        for track in &mut own.tracks {
            track.clips.retain(|c| clips.iter().any(|clip| clip.id == c.id));
        }
        for (asset, _) in stabilize::missing(cache_dir, &own) {
            let missing = stabilize::missing(cache_dir, project);
            let Some((_, chunks)) = missing.iter().find(|(a, _)| a.path == asset.path) else { continue };
            stabilize::prepare(cache_dir, &asset, chunks, &mut |_| check_cancel(cancel))?;
        }
        Ok(Self { project, cameras: Cameras::new(cache_dir.to_owned()) })
    }

    /// How the picture of `clip` is steadied `u` into it; `None` when it shows as recorded.
    pub(crate) fn warp(&mut self, clip: &Clip, u: i64) -> Option<Warp> {
        self.cameras
            .warp(self.project, clip, source_time(clip, clip.start_us + u))
            .map(|warp| warp.flipped(clip.flips()))
    }
}
