use zyphra_textnorm::Normalizer;

use crate::{Bytes, answer, text};

/// The rules with their memory of what they read, for any thread. Free it with `nzf_textnorm_free`.
#[unsafe(no_mangle)]
pub extern "C" fn nzf_textnorm_new() -> *mut Normalizer {
    Box::into_raw(Box::new(Normalizer::new()))
}

/// The text as it is said in `language`.
///
/// # Safety
/// `rules` was not freed; `written` points to `len` bytes and `language` to `language_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_textnorm_normalize(
    rules: *const Normalizer,
    written: *const u8,
    len: usize,
    language: *const u8,
    language_len: usize,
) -> *mut Bytes {
    answer(|| {
        unsafe { &*rules }
            .normalize(&unsafe { text(written, len) }, &unsafe { text(language, language_len) })
            .into_bytes()
    })
}

/// # Safety
/// `rules` was not freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nzf_textnorm_free(rules: *mut Normalizer) {
    drop(unsafe { Box::from_raw(rules) });
}
