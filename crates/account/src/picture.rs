//! The picture of a Google account, kept beside `account.json` so it shows without the network and is asked for once.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// Signing in never waits longer for it.
const TIMEOUT: Duration = Duration::from_secs(5);

fn path(dir: &Path) -> PathBuf {
    dir.join("account-picture")
}

/// Google's own hosts only, as the address comes from the server; a test server on this computer may name itself.
fn allowed(url: &str, issuer: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    let host = uri.host().unwrap_or_default();
    (uri.scheme_str() == Some("https") && host.ends_with(".googleusercontent.com"))
        || (host == "127.0.0.1" && issuer.starts_with("http://127.0.0.1:"))
}

fn kind(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        _ => None,
    }
}

fn download(http: &ureq::Agent, url: &str) -> Result<Vec<u8>> {
    let mut response = http.get(url).config().timeout_global(Some(TIMEOUT)).build().call()?;
    let status = response.status().as_u16();
    ensure!(status == 200, "Google answered {status}");
    let bytes = response.body_mut().with_config().limit(nuzky_oauth::MAX_BYTES).read_to_vec()?;
    kind(&bytes).context("not a JPEG or PNG")?;
    Ok(bytes)
}

/// Keeps the picture at `asked` in place of the one at `kept`, and answers which one is kept now. Without the network the
/// one there stays.
pub(crate) fn keep(
    http: &ureq::Agent,
    dir: &Path,
    issuer: &str,
    kept: Option<String>,
    asked: Option<String>,
) -> Option<String> {
    let Some(asked) = asked.filter(|url| allowed(url, issuer)) else {
        remove(dir);
        return None;
    };
    if kept.as_ref() == Some(&asked) && path(dir).exists() {
        return kept;
    }
    match download(http, &asked).and_then(|bytes| nuzky_oauth::write_private(&path(dir), &bytes)) {
        Ok(()) => Some(asked),
        Err(error) => {
            log::warn!("Downloading the account's picture failed: {error:#}");
            kept
        }
    }
}

/// The picture as a data URL for the window, whose content policy loads none from the network.
pub(crate) fn read(dir: &Path) -> Option<String> {
    let bytes = fs::read(path(dir)).ok()?;
    Some(format!("data:{};base64,{}", kind(&bytes)?, STANDARD.encode(&bytes)))
}

pub(crate) fn remove(dir: &Path) {
    let _ = fs::remove_file(path(dir));
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_googles_pictures_are_downloaded() {
        let server = crate::ISSUER;
        assert!(allowed("https://lh3.googleusercontent.com/a/abc=s96-c", server));
        for other in [
            "http://lh3.googleusercontent.com/a/abc",
            "https://example.com/a.jpg",
            "https://example.com?x.googleusercontent.com/",
            "https://lh3.googleusercontent.com@example.com/a",
            "http://127.0.0.1:80/a.jpg",
        ] {
            assert!(!allowed(other, server), "{other}");
        }
    }
}
