//! The pointer of a screen recording: where it was and where it clicked. Record screen keeps it in a file beside the
//! recording (`screen-….mov.pointer.json`), so zooms can go where the user clicked and a vertical frame can follow the
//! pointer. Other media has none.
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::Asset;

pub const VERSION: u32 = 1;

/// Times are microseconds from the recording's first frame. x and y are fractions of its picture, from the left and
/// from the top, outside 0..=1 where the pointer was off it, as on another screen or outside the window recorded.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Pointer {
    pub version: u32,
    /// Where the pointer was, in time order: [time, x, y].
    pub moves: Vec<(i64, f32, f32)>,
    /// Where a mouse button went down, in time order: [time, x, y].
    pub clicks: Vec<(i64, f32, f32)>,
}

/// A `Pointer` as it is recorded.
#[derive(Default)]
pub struct Trail {
    pointer: Pointer,
    /// The last look, kept when the pointer starts to move after resting, so it is not read as moving all along.
    last: Option<(i64, f32, f32)>,
}

impl Trail {
    /// The pointer is at `[x, y]`.
    pub fn look(&mut self, t_us: i64, [x, y]: [f32; 2]) {
        let moves = &mut self.pointer.moves;
        if moves.last().is_none_or(|&(_, px, py)| (px - x).abs() > 1e-4 || (py - y).abs() > 1e-4) {
            if let Some(rest) = self.last.filter(|rest| moves.last().is_some_and(|m| m.0 < rest.0)) {
                moves.push(rest);
            }
            moves.push((t_us, x, y));
        }
        self.last = Some((t_us, x, y));
    }

    pub fn click(&mut self, t_us: i64, [x, y]: [f32; 2]) {
        self.pointer.clicks.push((t_us, x, y));
    }

    pub fn finish(mut self) -> Pointer {
        self.pointer.version = VERSION;
        self.pointer.clicks.sort_by_key(|c| c.0);
        self.pointer
    }
}

/// The file beside `media` that keeps its pointer.
pub fn sidecar(media: &Path) -> PathBuf {
    let mut name = media.file_name().unwrap_or_default().to_os_string();
    name.push(".pointer.json");
    media.with_file_name(name)
}

impl Pointer {
    /// The pointer recorded with the asset's file, or None for media recorded without one.
    pub fn of(asset: &Asset) -> Option<Pointer> {
        let bytes = std::fs::read(sidecar(Path::new(&asset.path))).ok()?;
        serde_json::from_slice::<Pointer>(&bytes).ok().filter(|p| p.version == VERSION)
    }

    pub fn save(&self, media: &Path) -> Result<()> {
        let path = sidecar(media);
        std::fs::write(&path, serde_json::to_vec(self)?).with_context(|| format!("Writing {}", path.display()))
    }

    /// Where the pointer was at `t_us`, on the line between the samples around it. Before the first sample and after
    /// the last it holds; None without any.
    pub fn at(&self, t_us: i64) -> Option<[f32; 2]> {
        let i = self.moves.partition_point(|m| m.0 <= t_us);
        match (i.checked_sub(1).map(|i| self.moves[i]), self.moves.get(i).copied()) {
            (Some(a), Some(b)) => {
                let p = (t_us - a.0) as f32 / (b.0 - a.0).max(1) as f32;
                Some([a.1 + (b.1 - a.1) * p, a.2 + (b.2 - a.2) * p])
            }
            (Some(m), None) | (None, Some(m)) => Some([m.1, m.2]),
            (None, None) => None,
        }
    }
}
