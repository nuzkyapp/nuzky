//! The desktop portal's ScreenCast, which works on Wayland and in a Flatpak without any permission of Nuzky's own: the
//! desktop asks the user which screen or window to share and shows that it is being recorded. PipeWire hands over the
//! picture, and GStreamer, which WebKitGTK brings along, writes it to a file.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dbus::Message;
use dbus::arg::{PropMap, RefArg, Variant};
use dbus::blocking::Connection;
use dbus::message::MatchRule;

use crate::CmdResult;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENCAST: &str = "org.freedesktop.portal.ScreenCast";
const TIMEOUT: Duration = Duration::from_secs(10);
/// How long the user has to pick what to record.
const PATIENCE: Duration = Duration::from_secs(5 * 60);
const MONITOR_OR_WINDOW: u32 = 1 | 2;
/// The pointer drawn into the picture.
const EMBEDDED: u32 = 2;

const NO_PORTAL: &str = "SCREEN_UNSUPPORTED: This desktop doesn't let apps record the screen. It needs \
                         xdg-desktop-portal with screen sharing, which GNOME and KDE Plasma have. Record it with another \
                         app and import the video.";
const NO_GSTREAMER: &str = "SCREEN_UNSUPPORTED: Recording the screen needs GStreamer's gst-launch-1.0 with its PipeWire \
                            and good plugins. Install them (Fedora: gstreamer1 pipewire-gstreamer \
                            gstreamer1-plugins-good; Ubuntu: gstreamer1.0-tools gstreamer1.0-pipewire \
                            gstreamer1.0-plugins-good), then try again.";

/// What the user let Nuzky record. The desktop stops sharing it once this goes.
pub struct Cast {
    bus: Mutex<Connection>,
    session: dbus::Path<'static>,
    node: u32,
    pipewire: OwnedFd,
    /// The picture's size at the start, even both ways, which the file keeps when the window changes its own.
    size: Option<(u32, u32)>,
    encoder: &'static [&'static str],
}

impl Drop for Cast {
    fn drop(&mut self) {
        let bus = self.bus.lock().unwrap();
        let session = bus.with_proxy(PORTAL, &self.session, TIMEOUT);
        if let Err(error) = session.method_call::<(), _, _, _>("org.freedesktop.portal.Session", "Close", ()) {
            log::debug!("Closing the screen recording's session: {error}");
        }
    }
}

/// Best first. Each writes what Nuzky reads on every system; H.264 comes from the Flatpak's runtime or a plugin the user
/// installed, VP8 from GStreamer's good plugins.
const ENCODERS: [&[&str]; 3] = [
    &["x264enc", "speed-preset=superfast", "tune=zerolatency", "pass=qual", "quantizer=20", "key-int-max=60"],
    &["openh264enc", "rate-control=quality", "bitrate=16000000", "complexity=low", "gop-size=60", "!", "h264parse"],
    &["vp8enc", "deadline=1", "cpu-used=8", "threads=8", "target-bitrate=16000000", "keyframe-max-dist=60"],
];

fn has(element: &str) -> bool {
    nuzky_agent::user_command("gst-inspect-1.0")
        .args(["--exists", element])
        .status()
        .is_ok_and(|status| status.success())
}

/// Asks the desktop to let the user pick a screen or a window. Errs with `CANCELLED` when they close the question.
pub fn ask() -> CmdResult<Cast> {
    let whole = |encoder: &&[&str]| encoder.split(|part| *part == "!").all(|element| has(element[0]));
    let encoder = ENCODERS.into_iter().find(whole).filter(|_| has("pipewiresrc") && has("qtmux"));
    let encoder = encoder.ok_or(NO_GSTREAMER)?;
    let unavailable = |error: dbus::Error| {
        log::warn!("The desktop portal cannot record the screen: {error}");
        NO_PORTAL.to_owned()
    };
    let bus = Connection::new_session().map_err(unavailable)?;
    let session_token = token();
    let created = request(&bus, "CreateSession", |mut options| {
        options.insert("session_handle_token".into(), text(&session_token));
        bus.with_proxy(PORTAL, PATH, TIMEOUT).method_call(SCREENCAST, "CreateSession", (options,))
    })?;
    let session = created.get("session_handle").and_then(|handle| handle.as_str()).ok_or(NO_PORTAL)?.to_owned();
    let session = dbus::Path::new(session).map_err(|_| NO_PORTAL)?;
    request(&bus, "SelectSources", |mut options| {
        options.insert("types".into(), Variant(Box::new(MONITOR_OR_WINDOW)));
        options.insert("cursor_mode".into(), Variant(Box::new(EMBEDDED)));
        bus.with_proxy(PORTAL, PATH, TIMEOUT).method_call(SCREENCAST, "SelectSources", (&session, options))
    })?;
    let started = request(&bus, "Start", |options| {
        bus.with_proxy(PORTAL, PATH, TIMEOUT).method_call(SCREENCAST, "Start", (&session, "", options))
    })?;
    let (node, shared) = started.get("streams").and_then(first_stream).ok_or(NO_PORTAL)?;
    let remote = || {
        let (pipewire,): (dbus::arg::OwnedFd,) = bus
            .with_proxy(PORTAL, PATH, TIMEOUT)
            .method_call(SCREENCAST, "OpenPipeWireRemote", (&session, PropMap::new()))
            .map_err(unavailable)?;
        // SAFETY: the message gave this process its own copy of the descriptor, which nothing else closes.
        CmdResult::Ok(unsafe { OwnedFd::from_raw_fd(pipewire.into_fd()) })
    };
    let size = picture_size(&remote()?, node).map(|picture| file_size(picture, shared));
    log::info!("Recording a picture of {size:?}");
    let pipewire = remote()?;
    Ok(Cast { bus: Mutex::new(bus), session, node, pipewire, size, encoder })
}

/// The size of the file for a picture of that many pixels, even both ways. GNOME sends a window on a picture as big as
/// its monitor, so the file takes the shape of what is shared, as large as the picture has room for.
fn file_size((width, height): (u32, u32), shared: Option<(u32, u32)>) -> (u32, u32) {
    let (w, h) = shared.filter(|&(w, h)| w > 0 && h > 0).unwrap_or((width, height));
    let scale = (f64::from(width) / f64::from(w)).min(f64::from(height) / f64::from(h));
    let even = |side: u32| ((f64::from(side) * scale / 2.0).round() as u32 * 2).max(2);
    (even(w), even(h))
}

/// The size of the first picture, in pixels; what the portal says is in the desktop's scaled units.
fn picture_size(pipewire: &OwnedFd, node: u32) -> Option<(u32, u32)> {
    let fd = pipewire.as_raw_fd();
    let mut command = nuzky_agent::user_command("timeout");
    command.args(["3", "gst-launch-1.0", "-v", "pipewiresrc", &format!("fd={fd}"), &format!("path={node}")]);
    command.args(["num-buffers=1", "!", "video/x-raw", "!", "fakesink"]);
    // SAFETY: one system call between fork and exec.
    unsafe { command.pre_exec(move || inherit(fd)) };
    let said = String::from_utf8_lossy(&command.output().ok()?.stdout).into_owned();
    let number = |name: &str| {
        let (_, rest) = said.split_once(&format!("{name}=(int)"))?;
        rest.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok()
    };
    Some((number("width")?, number("height")?))
}

/// `gst-launch-1.0` writing what the user picked to `path` until it is interrupted, when it finishes the file.
pub fn recorder(cast: &Cast, path: &Path) -> Command {
    let fd = cast.pipewire.as_raw_fd();
    let mut command = nuzky_agent::user_command("gst-launch-1.0");
    // A screen where nothing moves sends no new pictures, so the last one is sent again.
    command.args(["-q", "-e", "pipewiresrc", &format!("fd={fd}"), &format!("path={}", cast.node)]);
    command.args([
        "do-timestamp=true",
        "keepalive-time=100",
        "!",
        // Both in one: this takes the window out of GNOME's picture, which converting alone does not.
        "videoconvertscale",
        "add-borders=true",
    ]);
    // The encoders take an even size, a window can have an odd one, and the file cannot change its size on the way.
    let size = cast.size.map_or_else(
        || "width=[2,16384,2],height=[2,16384,2]".to_owned(),
        |(width, height)| format!("width={width},height={height},pixel-aspect-ratio=1/1"),
    );
    let format = format!("video/x-raw,format=I420,framerate=30/1,{size}");
    command.args(["!", "videorate", "!", &format, "!", "queue", "max-size-buffers=60", "max-size-bytes=0", "!"]);
    command.args(cast.encoder).args(["!", "queue", "!", "qtmux"]);
    // Readable at any moment, as the desktop's own Stop ends the picture without a word; an ordinary file once finished.
    command.args(["fragment-duration=1000", "fragment-mode=first-moov-then-finalise", "!", "filesink"]);
    let mut location = std::ffi::OsString::from("location=");
    location.push(path);
    command.arg(location);
    // SAFETY: one system call between fork and exec.
    unsafe { command.pre_exec(move || inherit(fd)) };
    command
}

/// Lets the child keep `fd`, which every descriptor of Nuzky's otherwise loses.
fn inherit(fd: RawFd) -> std::io::Result<()> {
    // SAFETY: fcntl only changes this descriptor's flag.
    match unsafe { libc::fcntl(fd, libc::F_SETFD, 0) } {
        -1 => Err(std::io::Error::last_os_error()),
        _ => Ok(()),
    }
}

fn token() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    format!("nuzky_screen_{}", COUNT.fetch_add(1, Ordering::Relaxed))
}

fn text(text: &str) -> Variant<Box<dyn RefArg>> {
    Variant(Box::new(text.to_owned()))
}

/// Makes one of the portal's requests and waits for its answer, which comes as a signal at a path both sides know.
fn request(
    bus: &Connection,
    what: &str,
    call: impl FnOnce(PropMap) -> Result<(dbus::Path<'static>,), dbus::Error>,
) -> CmdResult<PropMap> {
    let failed = |error: dbus::Error| {
        log::warn!("The desktop portal's {what} failed: {error}");
        NO_PORTAL.to_owned()
    };
    let token = token();
    let sender = bus.unique_name().trim_start_matches(':').replace('.', "_");
    let path = dbus::Path::new(format!("{PATH}/request/{sender}/{token}")).map_err(|_| NO_PORTAL)?;
    let answer: Arc<Mutex<Option<(u32, PropMap)>>> = Arc::default();
    let heard = answer.clone();
    let rule = MatchRule::new_signal("org.freedesktop.portal.Request", "Response").with_path(path);
    let watch = bus
        .add_match(rule, move |(): (), _: &Connection, message: &Message| {
            *heard.lock().unwrap() = message.read2().ok();
            false
        })
        .map_err(failed)?;
    let options: PropMap = HashMap::from([("handle_token".to_owned(), text(&token))]);
    call(options).map_err(failed)?;
    let deadline = Instant::now() + PATIENCE;
    let answered = loop {
        if let Some(answer) = answer.lock().unwrap().take() {
            break Some(answer);
        }
        if Instant::now() >= deadline {
            break None;
        }
        bus.process(Duration::from_millis(100)).map_err(failed)?;
    };
    bus.remove_match(watch).ok();
    match answered {
        Some((0, results)) => Ok(results),
        // The user closed the question, or left it.
        Some((1, _)) | None => Err("CANCELLED: nothing was picked to record".into()),
        Some((code, _)) => {
            log::warn!("The desktop portal refused {what} ({code})");
            Err(NO_PORTAL.into())
        }
    }
}

/// The PipeWire node of the first stream in `a(ua{sv})`, and how large the portal says it is.
fn first_stream(streams: &Variant<Box<dyn RefArg>>) -> Option<(u32, Option<(u32, u32)>)> {
    let mut stream = streams.0.as_iter()?.next()?.as_iter()?;
    let node = u32::try_from(stream.next()?.as_u64()?).ok()?;
    let mut properties = stream.next()?.as_iter()?;
    let mut size = None;
    while let (Some(name), Some(value)) = (properties.next(), properties.next()) {
        if name.as_str() == Some("size") {
            size = sides(value);
        }
    }
    Some((node, size))
}

/// The two numbers of `(ii)`, which may be wrapped in variants.
fn sides(value: &dyn RefArg) -> Option<(u32, u32)> {
    let mut inside = value.as_iter()?;
    let first = inside.next()?;
    let Some(width) = first.as_i64() else { return sides(first) };
    Some((u32::try_from(width).ok()?, u32::try_from(inside.next()?.as_i64()?).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_window_keeps_its_shape_and_a_screen_its_pixels() {
        assert_eq!(file_size((1600, 1000), Some((1600, 1000))), (1600, 1000));
        // The same screen at twice the scale.
        assert_eq!(file_size((3840, 2160), Some((1920, 1080))), (3840, 2160));
        assert_eq!(file_size((1600, 1000), Some((700, 520))), (1346, 1000));
        assert_eq!(file_size((641, 361), None), (642, 362));
    }
}
