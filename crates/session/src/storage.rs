use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use anyhow::{Context, Result, bail};
use nuzky_engine::{Project, format::Saved};
use serde::{Serialize, de::DeserializeOwned};

pub(crate) fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Temporary JSON writes live beside their destination, inside its sidecar namespace.
pub fn json_temp_path(path: &Path) -> PathBuf {
    sidecar(path, &format!(".{}.tmp", nuzky_engine::edit::new_id()))
}

pub fn save(path: &Path, value: &impl Serialize) -> Result<()> {
    save_bytes(path, &serde_json::to_vec_pretty(value).context("Serializing project state")?, false)
}

/// As `save`, for the project's writer thread only: on Windows it may wait a second, which the UI thread must not.
pub(crate) fn save_waiting(path: &Path, value: &impl Serialize) -> Result<()> {
    save_bytes(path, &serde_json::to_vec_pretty(value).context("Serializing project state")?, true)
}

pub(crate) fn save_bytes(path: &Path, bytes: &[u8], wait: bool) -> Result<()> {
    let tmp = json_temp_path(path);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .with_context(|| format!("Creating {}", tmp.display()))?;
        file.write_all(bytes).context("Writing project state")?;
        file.sync_all().context("Syncing project state")?;
        replace(&tmp, path, wait).with_context(|| format!("Saving {}", path.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Windows refuses to replace a file another program holds open without sharing its deletion, as a virus scan,
/// a backup or a file preview does for a moment, so a save that may `wait` waits a second for it to let go.
fn replace(from: &Path, to: &Path, wait: bool) -> std::io::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    loop {
        match fs::rename(from, to) {
            Err(error)
                if wait
                    && cfg!(windows)
                    && error.kind() == std::io::ErrorKind::PermissionDenied
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// Writes a new project file without ever replacing one, also one created since the caller looked.
pub fn publish_new(path: &Path, project: &Project) -> Result<()> {
    publish_new_bytes(path, &serde_json::to_vec_pretty(&Saved::new(project))?)
}

/// Saves the project at `path` as `save` does, with the Nuzky that saved it.
pub fn save_project(path: &Path, project: &Project) -> Result<()> {
    save(path, &Saved::new(project))
}

fn publish_new_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = json_temp_path(path);
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        // Unlike rename, hard_link refuses a destination created since the existence check.
        match fs::hard_link(&tmp, path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(anyhow::Error::new(error).context("Publishing new project"));
            }
            // FAT32 and exFAT have no hard links: claim the name first, so nothing is replaced.
            Err(_) => {
                OpenOptions::new().write(true).create_new(true).open(path).context("Publishing new project")?;
                if let Err(error) = fs::rename(&tmp, path) {
                    let _ = fs::remove_file(path);
                    return Err(anyhow::Error::new(error).context("Publishing new project"));
                }
            }
        }
        Ok(())
    })();
    drop(file);
    let _ = fs::remove_file(tmp);
    result
}

/// What was said about settings files kept aside, until the app shows it.
static SET_ASIDE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ON_SET_ASIDE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static SHOWN: AtomicBool = AtomicBool::new(false);

/// This process shows the person what `take_set_aside` returns, so a settings file that is not valid may be kept
/// aside here. Elsewhere, as in an agent or the CLI started on their own, nobody would hear of it: it is an error.
pub fn show_set_aside() {
    SHOWN.store(true, Ordering::Relaxed);
}

/// Calls `notify` each time a settings file is kept aside, for the app to show what `take_set_aside` returns.
pub fn on_set_aside(notify: impl Fn() + Send + Sync + 'static) {
    let _ = ON_SET_ASIDE.set(Box::new(notify));
}

/// What was said about the settings files kept aside since the last call.
pub fn take_set_aside() -> Vec<String> {
    std::mem::take(&mut SET_ASIDE.lock().unwrap())
}

/// The settings `path` holds, or their default when there is no file. In the app (`show_set_aside`), a file that is not
/// valid is kept aside as `<file>.unreadable-<id>`, so nothing writes over it, and the default comes back; the app says
/// so, naming the settings as `what` ("Your caption styles"). A file that cannot be read, or is not valid elsewhere, is
/// an error, so nothing writes over it either.
pub fn read_settings<T: DeserializeOwned + Default>(path: &Path, what: &str) -> Result<T> {
    let unreadable = || format!("SETTINGS_UNREADABLE: {what} could not be read");
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) => return Err(error).with_context(unreadable),
    };
    let error = match serde_json::from_slice(&bytes) {
        Ok(value) => return Ok(value),
        Err(error) if !SHOWN.load(Ordering::Relaxed) => return Err(error).with_context(unreadable),
        Err(error) => error,
    };
    let aside = sidecar(path, &format!(".unreadable-{}", nuzky_engine::edit::new_id()));
    match fs::rename(path, &aside) {
        Ok(()) => {}
        // Another reader kept it aside first and says so.
        Err(gone) if gone.kind() == std::io::ErrorKind::NotFound => return Ok(T::default()),
        Err(failed) => return Err(failed).with_context(unreadable),
    }
    log::error!("{} is not valid ({error}); keeping it as {}", path.display(), aside.display());
    let name = aside.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    SET_ASIDE
        .lock()
        .unwrap()
        .push(format!("{what} could not be read. Nuzky kept the file as {name} and started anew."));
    if let Some(notify) = ON_SET_ASIDE.get() {
        notify();
    }
    Ok(T::default())
}

/// Keeps `bytes`, the project file as the Nuzky `saved_by` left it, beside it as `<project>.v<saved_by>.bak` before
/// this Nuzky saves it in a newer format. Never replaces a backup: one that holds something else leaves the name to it.
pub(crate) fn back_up(path: &Path, bytes: &[u8], saved_by: Option<&str>) -> Result<PathBuf> {
    // The file names it; a name it cannot have is not used.
    let by = match saved_by {
        None => "0.1.15-or-older",
        Some(by)
            if !by.is_empty()
                && by.len() <= 40
                && by.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)) =>
        {
            by
        }
        Some(_) => "unknown",
    };
    for n in 1..=100 {
        let backup = sidecar(path, &if n == 1 { format!(".v{by}.bak") } else { format!(".v{by}-{n}.bak") });
        match publish_new_bytes(&backup, bytes) {
            Ok(()) => return Ok(backup),
            Err(_) if fs::read(&backup).is_ok_and(|kept| kept == bytes) => return Ok(backup),
            Err(_) if backup.symlink_metadata().is_ok() => continue,
            Err(error) => {
                return Err(error).context("BACKUP_FAILED: keeping the project as it was before this Nuzky's format");
            }
        }
    }
    bail!("BACKUP_FAILED: a hundred backups of this project are already kept beside it")
}

/// No project at `path`, and no history or checkpoint left from one, which a new project there would inherit.
pub fn vacant(path: &Path) -> bool {
    [PathBuf::from(path), sidecar(path, crate::HISTORY_SUFFIX), sidecar(path, ".checkpoint.json")]
        .iter()
        .all(|p| p.symlink_metadata().is_err())
}

/// The returned file owns the OS lock; keep it alive through any pending writes.
pub fn lock_project(path: &Path, exclusive: bool) -> Result<File> {
    let path = if path.exists() {
        dunce::canonicalize(path).context("Resolving project path")?
    } else {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        dunce::canonicalize(parent)
            .context("Resolving project directory")?
            .join(path.file_name().context("Project needs a filename")?)
    };
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(sidecar(&path, ".lock"))
        .context("Opening project lock")?;
    let result = if exclusive { lock.try_lock() } else { lock.try_lock_shared() };
    match result {
        Ok(()) => Ok(lock),
        Err(TryLockError::WouldBlock) => bail!(
            "PROJECT_BUSY: This project is open in another Nuzky window or an AI agent is editing it. Close it there first."
        ),
        Err(TryLockError::Error(error)) => Err(error).context("Acquiring project lock"),
    }
}
