//! The folder a team's copies live in, which goes with them, also after a crash.

use anyhow::{Context, Result};
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LOCK: &str = "in-use.lock";

fn folder() -> PathBuf {
    nuzky_session::store::data_dir().join("agent-copies")
}

/// A folder of one team, removed when dropped. It holds a lock, so another Nuzky's `sweep` leaves it alone.
pub struct Copies {
    pub path: PathBuf,
    lock: Option<File>,
}

impl Copies {
    pub fn new() -> Result<Self> {
        Self::within(&folder())
    }

    fn within(parent: &Path) -> Result<Self> {
        let path = parent.join(uuid::Uuid::new_v4().to_string());
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path).context("COPY_FAILED: making a folder for the agents' copies")?;
        let lock = OpenOptions::new().write(true).create_new(true).open(path.join(LOCK));
        let lock = lock.and_then(|lock| lock.try_lock().map(|()| lock).map_err(Into::into));
        Ok(Self { path, lock: Some(lock.context("COPY_FAILED: locking the agents' copies")?) })
    }
}

impl Drop for Copies {
    fn drop(&mut self) {
        // Windows removes no file that is open.
        self.lock.take();
        // A copy that closes at this moment can still write its file into the folder.
        for left in (0..40).rev() {
            match fs::remove_dir_all(&self.path) {
                Err(_) if left > 0 && self.path.exists() => std::thread::sleep(Duration::from_millis(50)),
                Err(error) if self.path.exists() => {
                    log::warn!("Cannot remove the agents' copies in {}: {error}", self.path.display());
                }
                _ => break,
            }
        }
    }
}

/// Removes the copies of teams whose Nuzky ended before it could.
pub fn sweep() {
    sweep_in(&folder());
}

fn sweep_in(parent: &Path) {
    for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
        let named = entry.file_name().to_str().is_some_and(|name| uuid::Uuid::parse_str(name).is_ok());
        if !named || !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let path = entry.path();
        let ours = match OpenOptions::new().write(true).open(path.join(LOCK)) {
            Ok(lock) => lock.try_lock().is_ok(),
            // Made a moment ago by another Nuzky, which locks it next, or left without its lock long ago.
            Err(_) => entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() > 3600)),
        };
        if ours && let Err(error) = fs::remove_dir_all(&path) {
            log::warn!("Cannot remove old agents' copies in {}: {error}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_go_with_their_team_and_a_crashed_teams_at_the_next_start() {
        let parent = std::env::temp_dir().join(format!("nuzky-copies-{}", uuid::Uuid::new_v4()));
        let (live, crashed) = (Copies::within(&parent).unwrap(), Copies::within(&parent).unwrap());
        let (kept, left) = (live.path.clone(), crashed.path.clone());
        fs::write(left.join("1.nuzky"), "{}").unwrap();
        let mut crashed = std::mem::ManuallyDrop::new(crashed);
        crashed.lock.take();
        fs::create_dir(parent.join("mine")).unwrap();
        sweep_in(&parent);
        assert!(kept.exists() && !left.exists() && parent.join("mine").exists());
        drop(live);
        assert!(!kept.exists());
        fs::remove_dir_all(parent).unwrap();
    }
}
