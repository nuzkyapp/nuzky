//! naga, usvg with resvg, zyphra-textnorm and i_overlay for C. It hands over what they say and knows nothing of Nuzky.
//!
//! Answers are `Bytes`, which the caller copies out and frees. A panic becomes an answer that says so. naga, usvg and
//! resvg go as deep as their input is nested, and no stack that overflows can be caught, so they run on one that is
//! large enough whatever the caller's is.

mod outlines;
mod svg;
mod textnorm;
mod wgsl;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};

extern crate wgpu_native;

/// What a call answers, until `nzf_bytes_free`.
pub struct Bytes {
    data: Vec<u8>,
    panicked: bool,
}

impl Bytes {
    fn new(data: Vec<u8>) -> Self {
        Self { data, panicked: false }
    }
}

/// Runs `work` on a stack of `bytes`, of which the system hands out only what is used.
fn with_stack<T: Send>(bytes: usize, work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(bytes).spawn_scoped(scope, work);
        match thread.expect("a thread for the library").join() {
            Ok(done) => done,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

fn said(panic: Box<dyn Any + Send>) -> String {
    match panic.downcast::<String>() {
        Ok(text) => *text,
        Err(panic) => panic.downcast_ref::<&str>().map_or_else(|| "panicked".to_owned(), |text| (*text).to_owned()),
    }
}

fn answer(work: impl FnOnce() -> Vec<u8>) -> *mut Bytes {
    Box::into_raw(Box::new(match catch_unwind(AssertUnwindSafe(work)) {
        Ok(data) => Bytes::new(data),
        Err(panic) => Bytes { data: said(panic).into_bytes(), panicked: true },
    }))
}

/// # Safety
/// `data` points to `len` values, or `len` is 0.
unsafe fn slice<'a, T>(data: *const T, len: usize) -> &'a [T] {
    if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(data, len) } }
}

/// # Safety
/// As `slice`.
unsafe fn text<'a>(data: *const u8, len: usize) -> std::borrow::Cow<'a, str> {
    String::from_utf8_lossy(unsafe { slice(data, len) })
}

/// # Safety
/// `bytes` is an answer that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_bytes_len(bytes: *const Bytes) -> usize {
    unsafe { &*bytes }.data.len()
}

/// Whether the library failed; the answer is then its message.
///
/// # Safety
/// `bytes` is an answer that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_bytes_panicked(bytes: *const Bytes) -> bool {
    unsafe { &*bytes }.panicked
}

/// Copies the first `room` bytes of the answer.
///
/// # Safety
/// `bytes` is an answer that was not freed and `out` has room for `room` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_bytes_copy(bytes: *const Bytes, out: *mut u8, room: usize) {
    let data = &unsafe { &*bytes }.data;
    let len = data.len().min(room);
    if len > 0 {
        unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, len) };
    }
}

/// # Safety
/// `bytes` is an answer that was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_bytes_free(bytes: *mut Bytes) {
    drop(unsafe { Box::from_raw(bytes) });
}
