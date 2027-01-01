//! Desktops on X11, which let any app see the screen, the other windows and the mouse: Nuzky lists the windows, writes
//! the picture itself and draws the pointer into it. Clicks come from XInput 2, which is asked for mouse buttons only
//! and only while recording. Wayland has none of this; there the desktop's portal records (`linux`).

use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use nuzky_engine::pointer::{Pointer, Trail};
use nuzky_engine::recording::Picture;
use x11rb::connection::Connection;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::damage::{ConnectionExt as _, ReportLevel};
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xfixes::{ConnectionExt as _, CursorNotifyMask};
use x11rb::protocol::xinput::{ConnectionExt as _, Device, EventMask, XIEventMask};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, MapState, Window};
use x11rb::protocol::{Event, damage, shm};
use x11rb::rust_connection::RustConnection;

use super::ScreenWindow;
use super::film::{Area, Camera, FULL, Film, REST, room, share};
use crate::CmdResult;

const FAILED: &str = "The screen could not be recorded. Try again.";
const WINDOW_GONE: &str = "That window could not be recorded. Check that it is still open, then pick it again.";

/// How often Nuzky asks whether something changed.
const EVERY: Duration = Duration::from_millis(2);

/// Whether this desktop runs on X11.
pub fn here() -> bool {
    match std::env::var("XDG_SESSION_TYPE").as_deref() {
        Ok("x11") => true,
        Ok("wayland") => false,
        _ => std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some(),
    }
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_FRAME_EXTENTS,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        _GTK_FRAME_EXTENTS,
    }
}

struct Desktop {
    x: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl Desktop {
    fn open() -> Result<Desktop> {
        let (x, screen) = x11rb::connect(None)?;
        let root = x.setup().roots[screen].root;
        let atoms = Atoms::new(&x)?.reply()?;
        Ok(Desktop { x, root, atoms })
    }

    fn numbers(&self, window: Window, property: Atom) -> Vec<u32> {
        let read = || -> Result<Vec<u32>> {
            let reply = self.x.get_property(false, window, property, AtomEnum::ANY, 0, 4096)?.reply()?;
            Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
        };
        read().unwrap_or_default()
    }

    fn text(&self, window: Window, property: Atom) -> String {
        let read = || -> Result<String> {
            let reply = self.x.get_property(false, window, property, AtomEnum::ANY, 0, 1024)?.reply()?;
            Ok(String::from_utf8_lossy(&reply.value).into_owned())
        };
        read().unwrap_or_default()
    }

    /// The windows of apps, from the back to the front where the window manager says so.
    fn clients(&self) -> Vec<Window> {
        let stacked = self.numbers(self.root, self.atoms._NET_CLIENT_LIST_STACKING);
        if stacked.is_empty() { self.numbers(self.root, self.atoms._NET_CLIENT_LIST) } else { stacked }
    }

    /// The name of the app a window belongs to, as the app tells the window manager.
    fn class(&self, window: Window) -> Option<String> {
        // The name of the instance, then of the app, each ended by a zero.
        let class = self.text(window, AtomEnum::WM_CLASS.into());
        class.split('\0').filter(|name| !name.is_empty()).nth(1).map(str::to_owned)
    }

    /// Whether `window` is Nuzky's. Its process alone does not tell in a Flatpak, where every app counts its own.
    fn ours(&self, window: Window) -> bool {
        self.numbers(window, self.atoms._NET_WM_PID).first() == Some(&std::process::id())
            && self.class(window).is_some_and(|class| class.eq_ignore_ascii_case("nuzky-app"))
    }

    /// Whether `frame`, a window right on the screen, is Nuzky's with its title bar.
    fn holds_ours(&self, frame: Window) -> bool {
        let mut ours = self.clients().into_iter().filter(|&window| self.ours(window));
        ours.any(|window| window == frame || self.frame(window).is_ok_and(|around| around == frame))
    }

    /// The window of the window manager that holds `window`, or `window` itself.
    fn frame(&self, mut window: Window) -> Result<Window> {
        loop {
            let parent = self.x.query_tree(window)?.reply()?.parent;
            if parent == self.root || parent == x11rb::NONE {
                return Ok(window);
            }
            window = parent;
        }
    }

    fn place(&self, window: Window) -> Result<Area> {
        let size = self.x.get_geometry(window)?.reply()?;
        let at = self.x.translate_coordinates(window, self.root, 0, 0)?.reply()?;
        Ok([at.dst_x.into(), at.dst_y.into(), size.width.into(), size.height.into()])
    }

    /// Where a window is with the border X itself draws around it, which its picture holds too.
    fn bordered(&self, window: Window) -> Result<Area> {
        let border = i32::from(self.x.get_geometry(window)?.reply()?.border_width);
        let [left, top, width, height] = self.place(window)?;
        Ok([left - border, top - border, width + 2 * border, height + 2 * border])
    }

    /// A window with its title bar and without the shadow some apps draw around themselves.
    fn visible(&self, window: Window) -> Result<Area> {
        let [left, top, width, height] = self.place(window)?;
        let edges = |property: Atom| match self.numbers(window, property)[..] {
            [left, right, top, bottom] => [left, right, top, bottom].map(|edge| edge as i32),
            _ => [0; 4],
        };
        let (bar, shadow) = (edges(self.atoms._NET_FRAME_EXTENTS), edges(self.atoms._GTK_FRAME_EXTENTS));
        let [l, r, t, b] = std::array::from_fn(|i| bar[i] - shadow[i]);
        // A window manager may name edges its frame does not have.
        let [x, y, w, h] = self.bordered(self.frame(window)?)?;
        let (x0, y0) = ((left - l).max(x), (top - t).max(y));
        Ok([x0, y0, (left + width + r).min(x + w) - x0, (top + height + b).min(y + h) - y0])
    }

    fn on_screen(&self, window: Window) -> bool {
        let attributes = self.x.get_window_attributes(window).ok().and_then(|cookie| cookie.reply().ok());
        attributes.is_some_and(|a| a.map_state == MapState::VIEWABLE)
    }

    /// The main monitor, or the first one.
    fn main_screen(&self) -> Result<Area> {
        let monitors = self.x.randr_get_monitors(self.root, true)?.reply()?.monitors;
        let main = monitors.iter().find(|m| m.primary).or(monitors.first()).context("No monitor")?;
        Ok([main.x.into(), main.y.into(), main.width.into(), main.height.into()])
    }

    fn listed(&self, window: Window) -> Option<ScreenWindow> {
        let kinds = self.numbers(window, self.atoms._NET_WM_WINDOW_TYPE);
        let furniture = [self.atoms._NET_WM_WINDOW_TYPE_DESKTOP, self.atoms._NET_WM_WINDOW_TYPE_DOCK];
        if kinds.iter().any(|kind| furniture.contains(kind)) || self.ours(window) || !self.on_screen(window) {
            return None;
        }
        let [_, _, width, height] = self.visible(window).ok()?;
        if width < 100 || height < 100 {
            return None;
        }
        let app = app_name(&self.class(window)?);
        let title = match self.text(window, self.atoms._NET_WM_NAME) {
            title if title.is_empty() => self.text(window, AtomEnum::WM_NAME.into()),
            title => title,
        };
        Some(ScreenWindow { id: window, title: without_app(&title, &app), app })
    }
}

/// "Google chrome" for the class "Google-chrome" and "Nautilus" for "org.gnome.Nautilus".
fn app_name(class: &str) -> String {
    let name = if class.split('.').count() > 2 { class.rsplit('.').next().unwrap_or(class) } else { class };
    let mut letters = name.replace(['-', '_'], " ").chars().collect::<Vec<_>>();
    if let Some(first) = letters.first_mut() {
        first.make_ascii_uppercase();
    }
    letters.into_iter().collect()
}

/// A title without the app's name at its end, as in "Inbox - Google Chrome".
fn without_app(title: &str, app: &str) -> String {
    let split = title.rsplit_once([' ', '\u{a0}'].as_slice()).map(|_| title.len().saturating_sub(app.len()));
    let rest = split.filter(|&at| title.is_char_boundary(at) && title[at..].eq_ignore_ascii_case(app));
    let rest = rest.map(|at| title[..at].trim_end_matches([' ', '-', '\u{2013}', '\u{2014}']));
    rest.filter(|rest| !rest.is_empty()).unwrap_or(title).to_owned()
}

/// Ordinary windows of other apps, at least 100 pixels each way, frontmost first.
pub fn windows() -> Vec<ScreenWindow> {
    let desktop = match Desktop::open() {
        Ok(desktop) => desktop,
        Err(error) => {
            log::warn!("The windows cannot be listed: {error:#}");
            return Vec::new();
        }
    };
    desktop.clients().into_iter().rev().filter_map(|window| desktop.listed(window)).collect()
}

/// What is recorded and the size of its video, for placing the pointer on it.
#[derive(Clone, Copy)]
pub struct Target {
    window: Option<Window>,
    video: (u32, u32),
}

impl Desktop {
    /// Where what is recorded is now. None for a window that is minimized or closed.
    fn area(&self, window: Option<Window>) -> Option<Area> {
        match window {
            Some(window) => self.on_screen(window).then(|| self.visible(window).ok()).flatten(),
            None => self.main_screen().ok(),
        }
    }
}

/// Records the main screen, or `window`, into `path`.
pub fn record(window: Option<Window>, path: &Path) -> CmdResult<(Film, Target)> {
    if !room(path) {
        return Err(FULL.into());
    }
    let film = Film::start(path, move || Screen::of(window));
    let film = film.ok_or(if window.is_some() { WINDOW_GONE } else { FAILED })?;
    let video = film.size;
    Ok((film, Target { window, video }))
}

/// Memory the X server writes pictures into.
struct Shared {
    segment: shm::Seg,
    at: *mut u8,
    length: usize,
}

impl Shared {
    fn new(x: &RustConnection, length: usize) -> Result<Shared> {
        // SAFETY: a new file of this process, mapped whole; the mapping is checked before use and freed in `drop`.
        let (at, file) = unsafe {
            let file = libc::memfd_create(c"nuzky-screen".as_ptr(), libc::MFD_CLOEXEC);
            ensure!(file >= 0, "No memory for a picture of the screen");
            let file = OwnedFd::from_raw_fd(file);
            ensure!(libc::ftruncate(file.as_raw_fd(), length as i64) == 0, "No memory for a picture of the screen");
            let (rights, shared) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED);
            (libc::mmap(std::ptr::null_mut(), length, rights, shared, file.as_raw_fd(), 0), file)
        };
        ensure!(at != libc::MAP_FAILED, "No memory for a picture of the screen");
        let shared = Shared { segment: x.generate_id()?, at: at.cast(), length };
        x.shm_attach_fd(shared.segment, file, false)?.check()?;
        Ok(shared)
    }

    fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the mapping made in `new`; the X server writes only while this thread waits for its answer.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.length) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `new`, freed once.
        unsafe { libc::munmap(self.at.cast(), self.length) };
    }
}

struct Screen {
    desktop: Desktop,
    window: Option<Window>,
    /// The window of the window manager around `window`, whose picture X keeps also where others cover it.
    frame: Option<Window>,
    shared: Option<Shared>,
    /// Says when something was drawn in `frame`, or on the screen.
    damage: damage::Damage,
    /// Whether something was drawn since the last picture, and where the pointer was in it.
    drawn: bool,
    pointer: (i16, i16),
    /// Pictures that failed one after another.
    failures: u32,
}

impl Screen {
    fn of(window: Option<Window>) -> Result<Screen> {
        let desktop = Desktop::open()?;
        let x = &desktop.x;
        let setup = x.setup();
        let little = setup.image_byte_order == ImageOrder::LSB_FIRST;
        x.composite_query_version(0, 4)?.reply()?;
        x.xfixes_query_version(5, 0)?.reply()?;
        x.shm_query_version()?.reply()?;
        x.damage_query_version(1, 1)?.reply()?;
        // The pointer turning into a hand is a new picture too.
        x.xfixes_select_cursor_input(desktop.root, CursorNotifyMask::DISPLAY_CURSOR)?.check()?;
        let frame = window.map(|window| desktop.frame(window)).transpose()?;
        let depth = x.get_geometry(frame.unwrap_or(desktop.root))?.reply()?.depth;
        let wide = setup.pixmap_formats.iter().any(|f| f.depth == depth && f.bits_per_pixel == 32);
        ensure!(little && wide && matches!(depth, 24 | 32), "This screen's colours are not 24 bits");
        if let Some(frame) = frame {
            x.composite_redirect_window(frame, Redirect::AUTOMATIC)?.check()?;
        }
        let damage = x.generate_id()?;
        x.damage_create(damage, frame.unwrap_or(desktop.root), ReportLevel::NON_EMPTY)?.check()?;
        Ok(Screen { desktop, window, frame, shared: None, damage, drawn: true, pointer: (0, 0), failures: 0 })
    }

    /// Reads `area` of the screen, or of the frame's own picture, and draws the pointer into it.
    fn read(&mut self, area: Area) -> Result<(u32, u32)> {
        let x = &self.desktop.x;
        let [left, top, width, height] = area;
        let length = width as usize * height as usize * 4;
        if self.shared.as_ref().is_none_or(|shared| shared.length < length) {
            if let Some(old) = self.shared.take() {
                x.shm_detach(old.segment)?;
            }
            self.shared = Some(Shared::new(x, length)?);
        }
        let shared = self.shared.as_mut().context("No memory for a picture of the screen")?;
        let (picture, [from_left, from_top, ..]) = match self.frame {
            Some(frame) => {
                let pixmap = x.generate_id()?;
                x.composite_name_window_pixmap(frame, pixmap)?.check()?;
                (pixmap, self.desktop.bordered(frame)?)
            }
            None => (self.desktop.root, [0; 4]),
        };
        let (at_x, at_y) = ((left - from_left) as i16, (top - from_top) as i16);
        let (w, h) = (width as u16, height as u16);
        let format = ImageFormat::Z_PIXMAP.into();
        let read = x.shm_get_image(picture, at_x, at_y, w, h, !0, format, shared.segment, 0)?.reply();
        if self.frame.is_some() {
            x.free_pixmap(picture)?;
        }
        read?;
        let cursor = x.xfixes_get_cursor_image()?.reply()?;
        self.pointer = (cursor.x, cursor.y);
        let corner =
            (i32::from(cursor.x) - i32::from(cursor.xhot) - left, i32::from(cursor.y) - i32::from(cursor.yhot) - top);
        let wide = i32::from(cursor.width).max(1);
        let pixels = shared.pixels();
        for (i, &color) in cursor.cursor_image.iter().enumerate() {
            let (px, py) = (corner.0 + i as i32 % wide, corner.1 + i as i32 / wide);
            if !(0..width).contains(&px) || !(0..height).contains(&py) || color >> 24 == 0 {
                continue;
            }
            let at = (py as usize * width as usize + px as usize) * 4;
            let [blue, green, red, alpha] = color.to_le_bytes();
            for (under, over) in pixels[at..at + 3].iter_mut().zip([blue, green, red]) {
                *under = over.saturating_add((u32::from(*under) * u32::from(255 - alpha) / 255) as u8);
            }
        }
        Ok((width as u32, height as u32))
    }
}

impl Screen {
    /// Whether the picture is another one than the last: something was drawn, or the pointer moved.
    fn changed(&mut self) -> Result<bool> {
        let x = &self.desktop.x;
        while let Some(event) = x.poll_for_event()? {
            self.drawn |= matches!(event, Event::DamageNotify(_) | Event::XfixesCursorNotify(_));
        }
        let at = x.query_pointer(self.desktop.root)?.reply()?;
        Ok(self.drawn || (at.root_x, at.root_y) != self.pointer)
    }
}

impl Camera for Screen {
    fn look(&mut self, after: Instant, show: &mut dyn FnMut(Instant, &Picture) -> Result<()>) -> Result<()> {
        let rested = Instant::now() + REST;
        loop {
            let now = Instant::now();
            if now >= after && self.changed()? {
                break;
            }
            if now >= rested {
                return Ok(());
            }
            std::thread::sleep(EVERY);
        }
        let Some(area) = self.desktop.area(self.window).filter(|a| a[2] > 0 && a[3] > 0) else {
            std::thread::sleep(REST);
            return Ok(());
        };
        // What is drawn from here on makes the next picture.
        self.desktop.x.damage_subtract(self.damage, x11rb::NONE, x11rb::NONE)?;
        self.drawn = false;
        let now = Instant::now();
        let (width, height) = match self.read(area) {
            Ok(size) => size,
            // A window that moves, or a screen that changes its size, between the question and the picture shows in the
            // next one. One that keeps failing, as after the window manager gave it another frame, ends the recording.
            Err(_) if self.failures < 30 => {
                (self.drawn, self.failures) = (true, self.failures + 1);
                std::thread::sleep(REST);
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        self.failures = 0;
        let Some(shared) = self.shared.as_mut() else { return Ok(()) };
        let pixels = &shared.pixels()[..width as usize * height as usize * 4];
        show(now, &Picture { pixels, stride: width as usize * 4, width, height })
    }

    fn there(&self) -> bool {
        let Some(window) = self.window else { return true };
        self.desktop.x.get_window_attributes(window).is_ok_and(|cookie| cookie.reply().is_ok())
    }
}

/// Where the pointer was and clicked until `done`, in microseconds from `first_frame` and fractions of the video.
pub fn follow_pointer(first_frame: Instant, target: Target, done: &AtomicBool) -> Pointer {
    let mut trail = Trail::default();
    if let Err(error) = follow(first_frame, target, done, &mut trail) {
        log::warn!("The recording keeps no more of the pointer: {error:#}");
    }
    trail.finish()
}

fn follow(first_frame: Instant, target: Target, done: &AtomicBool, trail: &mut Trail) -> Result<()> {
    let desktop = Desktop::open()?;
    let x = &desktop.x;
    x.xinput_xi_query_version(2, 2)?.reply()?;
    let presses = EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![XIEventMask::RAW_BUTTON_PRESS] };
    x.xinput_xi_select_events(desktop.root, &[presses])?.check()?;
    while !done.load(Ordering::Acquire) {
        std::thread::sleep(Duration::from_millis(10));
        let mut clicked = false;
        while let Some(event) = x.poll_for_event()? {
            // Buttons 4 to 7 are the wheel.
            clicked |= matches!(event, Event::XinputRawButtonPress(press) if !(4..=7).contains(&press.detail));
        }
        let now = Instant::now();
        let at = x.query_pointer(desktop.root)?.reply()?;
        // A window may be moved while it is recorded, and nothing is on it while it is minimized.
        let Some(area) = desktop.area(target.window) else { continue };
        let on_video = share(area, target.video, (at.root_x.into(), at.root_y.into()));
        let t = now.saturating_duration_since(first_frame).as_micros() as i64;
        if clicked && !desktop.holds_ours(at.child) {
            trail.click(t, on_video);
        }
        trail.look(t, on_video);
    }
    Ok(())
}
