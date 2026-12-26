//! The desktop's portal, which records the screen (`screen::linux`) and does for Nuzky's Flatpak what its sandbox keeps
//! from it: the system's own Trash and file manager.

use std::collections::HashMap;
use std::os::fd::{FromRawFd, IntoRawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use dbus::Message;
use dbus::arg::{OwnedFd, PropMap, RefArg, Variant};
use dbus::blocking::Connection;
use dbus::message::MatchRule;

pub const NAME: &str = "org.freedesktop.portal.Desktop";
pub const PATH: &str = "/org/freedesktop/portal/desktop";
const TIMEOUT: Duration = Duration::from_secs(10);

pub fn token() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    format!("nuzky_{}", COUNT.fetch_add(1, Ordering::Relaxed))
}

pub fn text(text: &str) -> Variant<Box<dyn RefArg>> {
    Variant(Box::new(text.to_owned()))
}

/// Makes a request with `call` and waits at most `patience` for its answer, a code and results, which comes as a signal
/// at a path both sides know. The portal drops a request whose connection closes before that.
pub fn request(
    bus: &Connection,
    patience: Duration,
    call: impl FnOnce(PropMap) -> Result<(dbus::Path<'static>,), dbus::Error>,
) -> Result<Option<(u32, PropMap)>> {
    let token = token();
    let sender = bus.unique_name().trim_start_matches(':').replace('.', "_");
    let path = dbus::Path::new(format!("{PATH}/request/{sender}/{token}")).map_err(anyhow::Error::msg)?;
    let answer: Arc<Mutex<Option<(u32, PropMap)>>> = Arc::default();
    let heard = answer.clone();
    let rule = MatchRule::new_signal("org.freedesktop.portal.Request", "Response").with_path(path);
    let watch = bus.add_match(rule, move |(): (), _: &Connection, message: &Message| {
        *heard.lock().unwrap() = message.read2().ok();
        false
    })?;
    call(HashMap::from([("handle_token".to_owned(), text(&token))]))?;
    let deadline = Instant::now() + patience;
    let answered = loop {
        let heard = answer.lock().unwrap().take();
        if heard.is_some() || Instant::now() >= deadline {
            break heard;
        }
        bus.process(Duration::from_millis(100))?;
    };
    bus.remove_match(watch).ok();
    Ok(answered)
}

fn descriptor(path: &Path, flags: i32) -> Result<OwnedFd> {
    let file = std::fs::OpenOptions::new().read(true).custom_flags(flags).open(path)?;
    // SAFETY: the file gives its descriptor away, so only this closes it.
    Ok(unsafe { OwnedFd::from_raw_fd(file.into_raw_fd()) })
}

pub fn trash(path: &Path) -> Result<()> {
    let refused = "the desktop didn't move it to the Trash";
    // Only named: the portal does not move a file that is open to read alone. To show one, it wants it open.
    let file = descriptor(path, libc::O_PATH)?;
    let bus = Connection::new_session()?;
    let (moved,): (u32,) = bus
        .with_proxy(NAME, PATH, TIMEOUT)
        .method_call("org.freedesktop.portal.Trash", "TrashFile", (file,))
        .context(refused)?;
    ensure!(moved == 1, refused);
    Ok(())
}

/// Whether GTK asks the desktop for its file dialog, as in a Flatpak, and the desktop has none: the dialog then closes at
/// once, as if cancelled. The portal runs without one when no package that draws it is installed.
pub fn file_dialog_missing() -> bool {
    let asks = nuzky_agent::sandbox().is_some() || std::env::var("GTK_USE_PORTAL").is_ok_and(|on| on.starts_with('1'));
    if !asks {
        return false;
    }
    let Ok(bus) = Connection::new_session() else { return false };
    let version: Result<(Variant<u32>,), dbus::Error> = bus.with_proxy(NAME, PATH, TIMEOUT).method_call(
        "org.freedesktop.DBus.Properties",
        "Get",
        ("org.freedesktop.portal.FileChooser", "version"),
    );
    // Any other error, such as a portal slow to start, says nothing about the dialog.
    let missing =
        ["InvalidArgs", "UnknownInterface", "UnknownMethod", "UnknownObject", "ServiceUnknown", "NameHasNoOwner"];
    version.is_err_and(|error| {
        error
            .name()
            .and_then(|name| name.strip_prefix("org.freedesktop.DBus.Error."))
            .is_some_and(|name| missing.contains(&name))
    })
}

/// Shows a file in the file manager.
pub fn show_in_folder(path: &Path) -> Result<()> {
    let file = descriptor(path, 0)?;
    let bus = Connection::new_session()?;
    let answer = request(&bus, TIMEOUT, |options| {
        let desktop = bus.with_proxy(NAME, PATH, TIMEOUT);
        desktop.method_call("org.freedesktop.portal.OpenURI", "OpenDirectory", ("", file, options))
    })
    .context("the desktop didn't open the folder")?;
    ensure!(!matches!(answer, Some((code, _)) if code != 0), "the desktop didn't open the folder");
    Ok(())
}
