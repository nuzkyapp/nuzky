//! What the desktop's portal does for Nuzky's Flatpak in the place of the system's own Trash and file manager, which its
//! sandbox does not reach.

use std::os::fd::{FromRawFd, IntoRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use dbus::arg::{OwnedFd, PropMap};
use dbus::blocking::{Connection, Proxy};

const TIMEOUT: Duration = Duration::from_secs(10);

fn desktop(bus: &Connection) -> Proxy<'_, &Connection> {
    bus.with_proxy("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", TIMEOUT)
}

/// Names the file to the portal without opening it: for one opened to read, the portal would not move it to the Trash.
fn descriptor(path: &Path) -> Result<OwnedFd> {
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_PATH).open(path)?;
    // SAFETY: the file gives its descriptor away, so only this closes it.
    Ok(unsafe { OwnedFd::from_raw_fd(file.into_raw_fd()) })
}

pub fn trash(path: &Path) -> Result<()> {
    let refused = "the desktop didn't move it to the Trash";
    let file = descriptor(path)?;
    let bus = Connection::new_session()?;
    let (moved,): (u32,) =
        desktop(&bus).method_call("org.freedesktop.portal.Trash", "TrashFile", (file,)).context(refused)?;
    ensure!(moved == 1, refused);
    Ok(())
}

/// Shows a file in the file manager.
pub fn show_in_folder(path: &Path) -> Result<()> {
    let file = descriptor(path)?;
    let bus = Connection::new_session()?;
    let (_,): (dbus::Path,) = desktop(&bus)
        .method_call("org.freedesktop.portal.OpenURI", "OpenDirectory", ("", file, PropMap::new()))
        .context("the desktop didn't open the folder")?;
    Ok(())
}
