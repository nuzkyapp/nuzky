//! Writing a file whole, and replacing one on Windows, which refuses while another program holds it open without
//! sharing its deletion.

use std::io::{Error, Result};
use std::path::Path;
use std::time::{Duration, Instant};

/// Another program holds the file: access denied or a sharing violation. Elsewhere open files can be replaced.
pub fn held(error: &Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32))
}

/// Renames `from` over `to`, waiting up to `patience` for a program that holds one of them, as a virus scan, a backup
/// or a file preview does for a moment.
pub fn replace(from: &Path, to: &Path, patience: Duration) -> Result<()> {
    once_let_go(patience, || std::fs::rename(from, to))
}

/// Removes the file at `path` with the same patience.
pub fn remove(path: &Path, patience: Duration) -> Result<()> {
    once_let_go(patience, || std::fs::remove_file(path))
}

/// Writes a file beside `path` and renames it into place, so a reader never sees half of it, a failure leaves nothing
/// behind and a hard link to the old file keeps its contents.
pub fn write_whole(path: &Path, bytes: impl AsRef<[u8]>) -> Result<()> {
    let part = path.with_file_name(format!(".nuzky-part-{}.part", crate::edit::new_id()));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path)).inspect_err(|_| {
        std::fs::remove_file(&part).ok();
    })
}

fn once_let_go(patience: Duration, change: impl Fn() -> Result<()>) -> Result<()> {
    let deadline = Instant::now() + patience;
    loop {
        match change() {
            Err(error) if held(&error) && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            result => return result,
        }
    }
}

/// Whether a program holds the file at `path` so that it could not be replaced now.
pub fn in_use(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const SHARE_ALL: u32 = 0x7;
        const ERROR_SHARING_VIOLATION: i32 = 32;
        let opened = std::fs::OpenOptions::new().access_mode(DELETE).share_mode(SHARE_ALL).open(path);
        opened.is_err_and(|error| error.raw_os_error() == Some(ERROR_SHARING_VIOLATION))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn a_file_a_player_holds_is_in_use_and_is_replaced_once_it_lets_go() {
        const SHARE_READ: u32 = 0x1;
        let dir = std::env::temp_dir().join(format!("nuzky-replace-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (new, old) = (dir.join("new.mp4"), dir.join("Promo.mp4"));
        std::fs::write(&new, "new").unwrap();
        std::fs::write(&old, "old").unwrap();
        assert!(!in_use(&old));
        let player = std::fs::OpenOptions::new().read(true).share_mode(SHARE_READ).open(&old).unwrap();
        assert!(in_use(&old));
        assert!(held(&replace(&new, &old, Duration::ZERO).unwrap_err()));
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(player);
        });
        replace(&new, &old, Duration::from_secs(5)).unwrap();
        closing.join().unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "new");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
