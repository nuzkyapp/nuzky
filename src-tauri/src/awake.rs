//! Keeps the computer from going to sleep when left idle while an export, a transcription or an AI agent works, and
//! lets it sleep again once the last of them ends. The display still turns off, and the system lets go of the hold
//! itself when Nuzky quits or crashes.

use std::sync::{Condvar, Mutex, MutexGuard, Once, PoisonError};

const REASON: &str = "Finishing an export, a transcription or an AI edit";

/// How many holders live, and how many times work began while none did: a hold asked for when work began is not the
/// one for work that began again after it ended.
struct Holders {
    count: usize,
    began: u64,
}

static HOLDERS: Mutex<Holders> = Mutex::new(Holders { count: 0, began: 0 });
static CHANGED: Condvar = Condvar::new();
static KEEPER: Once = Once::new();

/// The computer stays awake while any of these lives. Taking and dropping one never waits for the system: a thread of
/// its own asks the system, so neither an edit nor the end of a job does.
#[must_use]
pub(crate) struct Awake(());

pub(crate) fn hold() -> Awake {
    KEEPER.call_once(|| {
        if let Err(error) = std::thread::Builder::new().name("nuzky-awake".into()).spawn(keep) {
            log::warn!("Cannot keep the computer awake while Nuzky works: {error}");
        }
    });
    let mut holders = holders();
    if holders.count == 0 {
        holders.began += 1;
    }
    holders.count += 1;
    CHANGED.notify_one();
    Awake(())
}

impl Drop for Awake {
    fn drop(&mut self) {
        holders().count -= 1;
        CHANGED.notify_one();
    }
}

fn holders() -> MutexGuard<'static, Holders> {
    HOLDERS.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(target_os = "linux")]
fn wanted() -> bool {
    holders().count > 0
}

/// Asks the system to stay awake once the first holder comes and lets go once the last one is gone; work that ended
/// and began again while the system was asked is asked for again. A system that cannot be asked leaves the work
/// running as before, which the log says.
fn keep() {
    let mut _held: Option<platform::Hold> = None;
    let mut held_for = None;
    let mut holders = holders();
    loop {
        let wanted = (holders.count > 0).then_some(holders.began);
        if wanted == held_for {
            holders = CHANGED.wait(holders).unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        held_for = wanted;
        drop(holders);
        _held = None;
        if wanted.is_some() {
            _held = platform::Hold::new()
                .inspect(|_| log::info!("Keeping the computer awake while Nuzky works"))
                .inspect_err(|error| log::warn!("Cannot keep the computer awake while Nuzky works: {error:#}"))
                .ok();
        } else {
            log::info!("The computer may sleep again");
        }
        holders = self::holders();
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2_foundation::NSString;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPMAssertionCreateWithName(kind: &NSString, level: u32, name: &NSString, id: *mut u32) -> i32;
        fn IOPMAssertionRelease(id: u32) -> i32;
    }

    const ASSERTION_LEVEL_ON: u32 = 255;

    pub(super) struct Hold(u32);

    impl Hold {
        pub(super) fn new() -> anyhow::Result<Hold> {
            let kind = NSString::from_str("PreventUserIdleSystemSleep");
            let mut id = 0;
            // SAFETY: NSString is the CFString IOKit takes, and both outlive the call.
            let status = unsafe {
                IOPMAssertionCreateWithName(&kind, ASSERTION_LEVEL_ON, &NSString::from_str(super::REASON), &mut id)
            };
            anyhow::ensure!(status == 0, "IOPMAssertionCreateWithName returned {status:#x}");
            Ok(Hold(id))
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            // SAFETY: the assertion this hold created and nothing else released.
            unsafe { IOPMAssertionRelease(self.0) };
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Power::{
        PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
    };
    use windows_sys::Win32::System::Threading::{
        POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
    };

    pub(super) struct Hold(OwnedHandle);

    impl Hold {
        pub(super) fn new() -> anyhow::Result<Hold> {
            let mut reason: Vec<u16> = super::REASON.encode_utf16().chain([0]).collect();
            let context = REASON_CONTEXT {
                Version: 0,
                Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
                Reason: REASON_CONTEXT_0 { SimpleReasonString: reason.as_mut_ptr() },
            };
            // SAFETY: the context and its reason outlive the call, which copies the reason.
            let handle = unsafe { PowerCreateRequest(&context) };
            anyhow::ensure!(
                handle != INVALID_HANDLE_VALUE,
                "PowerCreateRequest failed: {}",
                std::io::Error::last_os_error()
            );
            // SAFETY: PowerCreateRequest gave this handle to close; OwnedHandle closes it.
            let request = unsafe { OwnedHandle::from_raw_handle(handle) };
            // SAFETY: the request is open.
            let set = unsafe { PowerSetRequest(request.as_raw_handle(), PowerRequestSystemRequired) };
            anyhow::ensure!(set != 0, "PowerSetRequest failed: {}", std::io::Error::last_os_error());
            Ok(Hold(request))
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            // SAFETY: the request is open until OwnedHandle closes it after this.
            unsafe { PowerClearRequest(self.0.as_raw_handle(), PowerRequestSystemRequired) };
        }
    }
}

/// Two holds, as desktops honour either: logind's sleep lock, which systemd enforces and most desktops respect, and
/// the desktop portal's, through which GNOME and KDE stop their own suspend on idle, which an older systemd lets
/// past a lock of the same user.
#[cfg(target_os = "linux")]
mod platform {
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use dbus::Message;
    use dbus::arg::{OwnedFd, PropMap, Variant};
    use dbus::blocking::Connection;
    use dbus::message::MatchRule;

    const TIMEOUT: Duration = Duration::from_secs(5);
    const POLL: Duration = Duration::from_millis(100);
    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    const SUSPEND: u32 = 4;

    pub(super) struct Hold {
        _logind: Option<OwnedFd>,
        _portal: Option<Portal>,
    }

    impl Hold {
        pub(super) fn new() -> anyhow::Result<Hold> {
            let logind = logind();
            let portal = portal();
            if let (Err(logind), Err(portal)) = (&logind, &portal) {
                anyhow::bail!("logind: {logind}; desktop portal: {portal:#}");
            }
            if let Err(error) = &logind {
                log::info!("Keeping the computer awake without logind: {error}");
            }
            if let Err(error) = &portal {
                log::info!("Keeping the computer awake without the desktop portal: {error:#}");
            }
            Ok(Hold { _logind: logind.ok(), _portal: portal.ok() })
        }
    }

    /// logind keeps the lock while its file descriptor is open.
    fn logind() -> Result<OwnedFd, dbus::Error> {
        let bus = Connection::new_system()?;
        let logind = bus.with_proxy("org.freedesktop.login1", "/org/freedesktop/login1", TIMEOUT);
        let (fd,) = logind.method_call(
            "org.freedesktop.login1.Manager",
            "Inhibit",
            ("sleep", "Nuzky", super::REASON, "block"),
        )?;
        Ok(fd)
    }

    struct Portal {
        bus: Connection,
        request: dbus::Path<'static>,
    }

    /// The portal keeps it until the request closes or this connection ends, once its answer says the desktop took
    /// it: a desktop that cannot stop its suspend refuses only in that answer. Waiting for it ends as soon as the work
    /// does, so logind's lock never outlasts the work, and a request left unanswered ends with this connection.
    fn portal() -> anyhow::Result<Portal> {
        let bus = Connection::new_session()?;
        let token = "nuzky_awake";
        let sender = bus.unique_name().trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let answer = Arc::new(AtomicU32::new(u32::MAX));
        let heard = answer.clone();
        let rule = MatchRule::new_signal("org.freedesktop.portal.Request", "Response")
            .with_path(dbus::Path::new(path).map_err(anyhow::Error::msg)?);
        bus.add_match(rule, move |(): (), _: &Connection, message: &Message| {
            heard.store(message.read1::<u32>().unwrap_or(2), Ordering::Release);
            false
        })?;
        let options: PropMap = HashMap::from([
            ("handle_token".to_owned(), Variant(Box::new(token.to_owned()) as _)),
            ("reason".to_owned(), Variant(Box::new(super::REASON.to_owned()) as _)),
        ]);
        let (request,) = bus.with_proxy(PORTAL, "/org/freedesktop/portal/desktop", TIMEOUT).method_call(
            "org.freedesktop.portal.Inhibit",
            "Inhibit",
            ("", SUSPEND, options),
        )?;
        let deadline = Instant::now() + TIMEOUT;
        while answer.load(Ordering::Acquire) == u32::MAX && Instant::now() < deadline && super::wanted() {
            bus.process(POLL.min(deadline.saturating_duration_since(Instant::now())))?;
        }
        match answer.load(Ordering::Acquire) {
            0 => Ok(Portal { bus, request }),
            u32::MAX if !super::wanted() => anyhow::bail!("the work ended before the desktop answered"),
            u32::MAX => anyhow::bail!("the desktop did not answer"),
            code => anyhow::bail!("the desktop refused ({code})"),
        }
    }

    impl Drop for Portal {
        fn drop(&mut self) {
            let request = self.bus.with_proxy(PORTAL, &self.request, TIMEOUT);
            if let Err(error) = request.method_call::<(), _, _, _>("org.freedesktop.portal.Request", "Close", ()) {
                log::debug!("Closing the desktop portal's hold: {error}");
            }
        }
    }
}
