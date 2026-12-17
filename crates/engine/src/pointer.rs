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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_read_between_samples_and_held_past_them() {
        let pointer = Pointer { version: VERSION, moves: vec![(1_000, 0.25, 0.5), (3_000, 0.75, 0.0)], clicks: vec![] };
        assert_eq!(pointer.at(0), Some([0.25, 0.5]));
        assert_eq!(pointer.at(2_000), Some([0.5, 0.25]));
        assert_eq!(pointer.at(9_000), Some([0.75, 0.0]));
        assert_eq!(Pointer::default().at(0), None);
        assert_eq!(sidecar(Path::new("/r/screen-1.mov")), Path::new("/r/screen-1.mov.pointer.json"));
    }
}
