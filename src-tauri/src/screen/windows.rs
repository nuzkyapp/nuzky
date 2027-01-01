//! Windows.Graphics.Capture, which Windows has since 10 1903 and which needs no permission: it hands over pictures of a
//! screen or a window with the pointer in them, and Windows draws a yellow border around what is recorded. The pointer
//! comes from the system's position of it, and clicks from a low-level mouse hook that lives only while recording.

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use nuzky_engine::pointer::{Pointer, Trail};
use nuzky_engine::recording::Picture;
use windows::Foundation::Metadata::ApiInformation;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{CloseHandle, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{
    DWM_TIMING_INFO, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetCompositionTimingInfo, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    GetCurrentThread, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, EnumWindows, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetCursorPos, GetWindow,
    GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, HC_ACTION, IsIconic, IsWindow, IsWindowVisible, MSG,
    MSLLHOOKSTRUCT, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN,
    WM_XBUTTONDOWN, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WindowFromPoint,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, factory, w};

use super::ScreenWindow;
use super::film::{Area, Camera, FULL, Film, REST, room, share};
use crate::CmdResult;

const OLD_WINDOWS: &str = "SCREEN_UNSUPPORTED: Recording the screen needs Windows 10 version 1903 or newer. Record it \
                           with another app and import the video.";
const FAILED: &str = "The screen could not be recorded. Try again.";
const WINDOW_GONE: &str = "That window could not be recorded. Check that it is still open, then pick it again.";
/// One picture being read, one waiting for a later one, the newest one and one Windows draws into.
const BUFFERS: i32 = 4;

#[derive(Clone, Copy)]
enum Source {
    Screen(isize),
    Window(isize),
}

fn window(handle: isize) -> HWND {
    HWND(handle as *mut c_void)
}

/// Positions in pixels of the screen, whatever scale each monitor has.
fn in_pixels() {
    // SAFETY: changes only the calling thread, which is one of this module's own or a blocking worker.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

fn area(rect: RECT) -> Area {
    [rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top]
}

fn bounds(hwnd: HWND) -> Option<Area> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is the size this attribute takes.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    Some(area(rect))
}

impl Source {
    /// Where it is on the desktop now. None for a minimized, hidden or closed window and a screen unplugged.
    fn area(self) -> Option<Area> {
        match self {
            Source::Window(handle) => {
                // SAFETY: a stale handle only makes the calls answer no.
                let shown = unsafe { IsWindowVisible(window(handle)).as_bool() && !IsIconic(window(handle)).as_bool() };
                shown.then(|| bounds(window(handle))).flatten()
            }
            Source::Screen(handle) => {
                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                // SAFETY: `info` says its size.
                unsafe { GetMonitorInfoW(HMONITOR(handle as *mut c_void), &mut info) }
                    .as_bool()
                    .then(|| area(info.rcMonitor))
            }
        }
    }

    fn there(self) -> bool {
        match self {
            // SAFETY: a stale handle only makes the call answer no.
            Source::Window(handle) => unsafe { IsWindow(Some(window(handle))) }.as_bool(),
            Source::Screen(_) => self.area().is_some(),
        }
    }

    fn item(self) -> windows::core::Result<GraphicsCaptureItem> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: a stale handle is an error.
        unsafe {
            match self {
                Source::Window(handle) => interop.CreateForWindow(window(handle)),
                Source::Screen(handle) => interop.CreateForMonitor(HMONITOR(handle as *mut c_void)),
            }
        }
    }
}

/// What is recorded and the size of its video, for placing the pointer on it.
#[derive(Clone, Copy)]
pub struct Target {
    source: Source,
    video: (u32, u32),
}

/// Records the main screen, or the window `id`, into `path`.
pub fn record(id: Option<u32>, path: &Path) -> CmdResult<(Film, Target)> {
    // The eighth version of this contract is Windows 10 1903, the first that lets an app name what it records.
    let contract = HSTRING::from("Windows.Foundation.UniversalApiContract");
    let new = ApiInformation::IsApiContractPresentByMajor(&contract, 8).unwrap_or(false);
    if !new || !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
        return Err(OLD_WINDOWS.into());
    }
    if !room(path) {
        return Err(FULL.into());
    }
    let source = match id {
        Some(id) => Source::Window(id as i32 as isize),
        // SAFETY: no pointers.
        None => Source::Screen(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize),
    };
    let film = Film::start(path, move || Capture::of(source)).ok_or(if id.is_some() { WINDOW_GONE } else { FAILED })?;
    let video = film.size;
    Ok((film, Target { source, video }))
}

/// The graphics card, or the processor where no driver is installed.
fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut last = anyhow!("No Direct3D 11 device");
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let (mut device, mut context) = (None, None);
        // SAFETY: both are written only on success.
        let made = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        };
        match (made, device, context) {
            (Ok(()), Some(device), Some(context)) => {
                // SAFETY: Windows draws into the pictures from threads of its own.
                let _ = unsafe { context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
                return Ok((device, context));
            }
            (Err(error), ..) => last = error.into(),
            _ => {}
        }
    }
    Err(last)
}

/// The newest picture Windows drew. One nobody took goes back to Windows.
#[derive(Default)]
struct Newest {
    frame: Mutex<Option<Direct3D11CaptureFrame>>,
    came: Condvar,
}

impl Newest {
    fn put(&self, frame: Direct3D11CaptureFrame) {
        if let Some(missed) = self.frame.lock().unwrap().replace(frame) {
            missed.Close().ok();
        }
        self.came.notify_one();
    }

    fn take(&self, deadline: Instant) -> Option<Direct3D11CaptureFrame> {
        let patience = deadline.saturating_duration_since(Instant::now());
        let (mut frame, _) =
            self.came.wait_timeout_while(self.frame.lock().unwrap(), patience, |f| f.is_none()).unwrap();
        frame.take()
    }
}

/// The system's clock in the 100 ns the pictures are stamped with: now, and how long a refresh of the screen takes.
fn clock() -> (i64, i64) {
    let (mut now, mut rate) = (0, 1);
    let mut timing = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    // SAFETY: all live through the calls, and `timing` says its size. The clock cannot fail since Windows XP.
    unsafe {
        QueryPerformanceCounter(&mut now).ok();
        QueryPerformanceFrequency(&mut rate).ok();
        DwmGetCompositionTimingInfo(HWND::default(), &mut timing).ok();
    }
    let (now, rate, refresh) = (i128::from(now), i128::from(rate.max(1)), i128::from(timing.qpcRefreshPeriod));
    ((now * 10_000_000 / rate) as i64, (refresh * 10_000_000 / rate).min(500_000) as i64)
}

/// Windows drawing what `source` shows into pictures on the graphics card, and the one they are read back through.
struct Capture {
    source: Source,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    shared: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    newest: Arc<Newest>,
    arrivals: i64,
    /// The size of the pictures in `pool`.
    size: SizeInt32,
    staging: Option<(ID3D11Texture2D, (u32, u32))>,
}

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

impl Capture {
    fn of(source: Source) -> Result<Capture> {
        in_pixels();
        let (device, context) = device()?;
        // SAFETY: the device made above.
        let shared: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?) }?.cast()?;
        let item = source.item()?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&shared, FORMAT, BUFFERS, size)?;
        let newest = Arc::new(Newest::default());
        let arriving = newest.clone();
        let arrivals =
            pool.FrameArrived(&TypedEventHandler::<Direct3D11CaptureFramePool, _>::new(move |pool, _| {
                if let Some(frame) = pool.as_ref().and_then(|pool| pool.TryGetNextFrame().ok()) {
                    arriving.put(frame);
                }
                Ok(())
            }))?;
        let session = pool.CreateCaptureSession(&item)?;
        // Windows 11 24H2 otherwise skips pictures of a 60 Hz screen that come a little early; older ones have no limit.
        session.SetMinUpdateInterval(TimeSpan { Duration: 10_000 }).ok();
        session.StartCapture()?;
        Ok(Capture { source, device, context, shared, pool, session, newest, arrivals, size, staging: None })
    }

    fn read(&mut self, frame: &Direct3D11CaptureFrame, show: &mut dyn FnMut(&Picture) -> Result<()>) -> Result<()> {
        let size = (self.size.Width.max(1) as u32, self.size.Height.max(1) as u32);
        // SAFETY: the surface of a live frame as large as `size`; the rows stay inside the mapping.
        unsafe {
            let texture: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            // Drawn before the buffers took the size of a window that grew.
            if desc.Width < size.0 || desc.Height < size.1 {
                return Ok(());
            }
            if self.staging.as_ref().is_none_or(|(_, have)| *have != size) {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: size.0,
                    Height: size.1,
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                    ..desc
                };
                let mut made = None;
                self.device.CreateTexture2D(&desc, None, Some(&mut made))?;
                self.staging = Some((made.context("No memory for a picture of the screen")?, size));
            }
            let (staging, _) = self.staging.as_ref().context("No memory for a picture of the screen")?;
            let whole = D3D11_BOX { left: 0, top: 0, front: 0, right: size.0, bottom: size.1, back: 1 };
            self.context.CopySubresourceRegion(staging, 0, 0, 0, 0, &texture, 0, Some(&whole));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let length = stride * (size.1 as usize - 1) + size.0 as usize * 4;
            let pixels = std::slice::from_raw_parts(mapped.pData.cast::<u8>(), length);
            let shown = show(&Picture { pixels, stride, width: size.0, height: size.1 });
            self.context.Unmap(staging, 0);
            shown
        }
    }
}

impl Camera for Capture {
    fn look(&mut self, after: Instant, show: &mut dyn FnMut(Instant, &Picture) -> Result<()>) -> Result<()> {
        let (now, (clock, refresh)) = (Instant::now(), clock());
        let drawn = |frame: &Direct3D11CaptureFrame| -> Result<Instant> {
            // Windows stamps a picture with the refresh it will be shown at, the one after it was drawn with the pointer.
            let age = clock - (frame.SystemRelativeTime()?.Duration - refresh);
            let apart = Duration::from_nanos(age.unsigned_abs() * 100);
            Ok(if age < 0 { now + apart } else { now.checked_sub(apart).unwrap_or(now) })
        };
        let Some(mut frame) = self.newest.take(now + REST) else { return Ok(()) };
        // A screen faster than the video: a later picture takes this one's place, if one comes.
        while drawn(&frame)? < after {
            let Some(later) = self.newest.take(after + Duration::from_millis(10)) else { break };
            std::mem::replace(&mut frame, later).Close()?;
        }
        // A window of another size is cut to the old one, or has its old edge beside it; the next picture fits.
        let size = frame.ContentSize()?;
        if size == self.size {
            let drawn = drawn(&frame)?;
            self.read(&frame, &mut |picture| show(drawn, picture))?;
        }
        frame.Close()?;
        if size != self.size && size.Width > 0 && size.Height > 0 {
            self.size = size;
            self.pool.Recreate(&self.shared, FORMAT, BUFFERS, size)?;
        }
        Ok(())
    }

    fn there(&self) -> bool {
        // SAFETY: no pointers. It fails once the graphics driver restarted, after which no picture comes.
        self.source.there() && unsafe { self.device.GetDeviceRemovedReason() }.is_ok()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.pool.RemoveFrameArrived(self.arrivals).ok();
        self.session.Close().ok();
        if let Some(frame) = self.newest.take(Instant::now()) {
            frame.Close().ok();
        }
        self.pool.Close().ok();
    }
}

thread_local! {
    /// Mouse buttons that went down in other apps, as the hook of this thread hears them.
    static CLICKS: RefCell<Vec<(Instant, POINT)>> = const { RefCell::new(Vec::new()) };
}

/// Hears every mouse message on its way to an app, and keeps only where a button went down outside Nuzky.
unsafe extern "system" fn hear(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    let down = [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN].contains(&(message.0 as u32));
    if code == HC_ACTION as i32 && down {
        // SAFETY: for these messages Windows passes this structure.
        let at = unsafe { (*(event.0 as *const MSLLHOOKSTRUCT)).pt };
        if !ours(at) {
            CLICKS.with_borrow_mut(|clicks| clicks.push((Instant::now(), at)));
        }
    }
    // SAFETY: passes on what Windows handed over.
    unsafe { CallNextHookEx(None, code, message, event) }
}

fn owner(hwnd: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: a stale handle leaves it 0.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
    process
}

/// Whether the window at `at` is Nuzky's. The web view inside belongs to another process, its window to Nuzky.
fn ours(at: POINT) -> bool {
    // SAFETY: no pointers.
    owner(unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) }) == std::process::id()
}

/// Where the pointer was and clicked until `done`, in microseconds from `first_frame` and fractions of the video.
pub fn follow_pointer(first_frame: Instant, target: Target, done: &AtomicBool) -> Pointer {
    in_pixels();
    // Windows holds the mouse until the hook answered, also while writing the video keeps every processor busy.
    // SAFETY: this thread's own priority.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) }.ok();
    CLICKS.take();
    // SAFETY: the hook is removed below, before this thread ends.
    let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hear), None, 0) }
        .inspect_err(|error| log::warn!("The recording keeps no clicks: {error}"))
        .ok();
    let time = |at: Instant| {
        at.saturating_duration_since(first_frame).as_micros() as i64
            - first_frame.saturating_duration_since(at).as_micros() as i64
    };
    let mut trail = Trail::default();
    while !done.load(Ordering::Acquire) {
        // The hook is called while this thread waits for messages.
        // SAFETY: `message` lives through the calls.
        unsafe {
            MsgWaitForMultipleObjectsEx(None, 10, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {}
        }
        let clicks = CLICKS.take();
        // A window may be moved while it is recorded, and nothing is on it while it is minimized.
        let Some(area) = target.source.area() else { continue };
        for (at, point) in clicks {
            trail.click(time(at), share(area, target.video, (point.x, point.y)));
        }
        let mut at = POINT::default();
        // SAFETY: `at` lives through the call, which fails while the lock screen shows.
        if unsafe { GetCursorPos(&mut at) }.is_ok() {
            trail.look(time(Instant::now()), share(area, target.video, (at.x, at.y)));
        }
    }
    if let Some(hook) = hook {
        // SAFETY: the hook set above, removed once.
        unsafe { UnhookWindowsHookEx(hook) }.ok();
    }
    trail.finish()
}

fn text(read: impl FnOnce(&mut [u16]) -> i32) -> String {
    let mut buffer = [0; 512];
    let length = read(&mut buffer).max(0) as usize;
    String::from_utf16_lossy(&buffer[..length.min(buffer.len())])
}

/// The program's own name, such as "Google Chrome", or its file's.
fn program(process: u32) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the handle is closed here, and `length` says the size of the buffer.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let read = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        CloseHandle(handle).ok();
        read.ok()?;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize]));
    described(&buffer).or_else(|| Some(path.file_stem()?.to_string_lossy().into_owned()))
}

/// The description in the version information of the program at the path in `file`, which ends with a zero.
fn described(file: &[u16]) -> Option<String> {
    let file = PCWSTR(file.as_ptr());
    // SAFETY: `VerQueryValueW` points into `info`, which outlives every read, and says how long the value is.
    unsafe {
        let size = GetFileVersionInfoSizeW(file, None);
        let mut info = vec![0u8; size as usize];
        GetFileVersionInfoW(file, None, size, info.as_mut_ptr().cast()).ok()?;
        let value = |key: PCWSTR| {
            let (mut at, mut length) = (std::ptr::null_mut(), 0);
            VerQueryValueW(info.as_ptr().cast(), key, &mut at, &mut length).as_bool().then_some((at, length as usize))
        };
        let (language, bytes) = value(w!("\\VarFileInfo\\Translation"))?;
        if bytes < 4 {
            return None;
        }
        let [language, page] = *language.cast::<[u16; 2]>();
        let key = HSTRING::from(format!("\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"));
        let (name, length) = value(PCWSTR(key.as_ptr()))?;
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(name.cast::<u16>(), length));
        Some(name.trim_end_matches('\0').trim().to_owned()).filter(|name| !name.is_empty())
    }
}

/// What an app shows itself as, and its window's title without that name at the end, as in "Inbox - Google Chrome".
fn named(hwnd: HWND, title: &str) -> (String, String) {
    // SAFETY: the buffer says its size.
    let class = text(|buffer| unsafe { GetClassNameW(hwnd, buffer) });
    // Apps from the Store live in a window of the system's, whose title is their name.
    let app = if class == "ApplicationFrameWindow" { None } else { program(owner(hwnd)) };
    let Some(app) = app else { return (title.to_owned(), String::new()) };
    let short = title.strip_suffix(app.as_str()).map(|rest| rest.trim_end_matches([' ', '-', '\u{2013}', '\u{2014}']));
    let short = short.filter(|rest| !rest.is_empty()).unwrap_or(title).to_owned();
    (app, short)
}

fn listed(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: a window that closed meanwhile only makes the calls fail; `cloaked` is the size this attribute takes.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let tool = style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 || owned;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).ok();
        IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && cloaked == 0
            && (!tool || style & WS_EX_APPWINDOW.0 != 0)
            && owner(hwnd) != std::process::id()
            && !["Progman", "WorkerW"].contains(&text(|buffer| GetClassNameW(hwnd, buffer)).as_str())
    }
}

/// Ordinary windows of other apps, at least 100 pixels each way, frontmost first.
pub fn windows() -> impl Iterator<Item = ScreenWindow> {
    unsafe extern "system" fn keep(hwnd: HWND, into: LPARAM) -> BOOL {
        // SAFETY: the vector below, which outlives the enumeration.
        unsafe { (*(into.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    in_pixels();
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: `keep` runs only during the call.
    unsafe { EnumWindows(Some(keep), LPARAM(&raw mut all as isize)) }.ok();
    all.into_iter()
        .filter(|&hwnd| listed(hwnd))
        .filter(|&hwnd| bounds(hwnd).is_some_and(|[_, _, width, height]| width >= 100 && height >= 100))
        .filter_map(|hwnd| {
            // SAFETY: the buffer says its size.
            let title = text(|buffer| unsafe { GetWindowTextW(hwnd, buffer) });
            let title = title.trim();
            (!title.is_empty()).then(|| named(hwnd, title)).map(|(app, title)| ScreenWindow {
                id: hwnd.0 as usize as u32,
                app,
                title,
            })
        })
}
