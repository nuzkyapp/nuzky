//! The addresses of Nuzky's issue forms, filled in with what Nuzky knows, and the system as a bug report names it.
//! Nothing is sent: the person opens the form in their browser, reads it and submits it themselves.

use serde::Deserialize;

const X_PROFILE: &str = "https://x.com/mach_builds";

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedbackKind {
    Idea,
    Message,
}

const NEW_ISSUE: &str = "https://github.com/nuzkyapp/nuzky/issues/new";
/// GitHub refuses addresses much longer than this.
const MAX_URL: usize = 7000;

/// The idea form or the X profile.
pub fn feedback_url(kind: FeedbackKind, version: &str) -> String {
    match kind {
        // The forms in .github/ISSUE_TEMPLATE take these fields from the address by their ids.
        FeedbackKind::Idea => form(&[("template", "feature_request.yml"), ("version", version)]),
        FeedbackKind::Message => X_PROFILE.into(),
    }
}

fn form(fields: &[(&str, &str)]) -> String {
    let mut url = url::Url::parse(NEW_ISSUE).unwrap();
    url.query_pairs_mut().extend_pairs(fields);
    url.into()
}

/// The bug report form with the description and a summary of the report filled in. A long description is cut and the
/// summary loses lines from its end until the address fits; the report the person attaches holds them whole.
pub fn bug_url(version: &str, description: &str, summary: &[String]) -> String {
    // Counted in bytes: each one takes up to three characters of the address.
    let whole = description.trim();
    let mut bytes = 0;
    let mut description: String = whole
        .chars()
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= 1200
        })
        .collect();
    if description.len() < whole.len() {
        description.push('…');
    }
    let system = system();
    let fields = |lines: &[String]| {
        form(&[
            ("template", "bug_report.yml"),
            ("version", version),
            ("system", &system),
            ("what-happened", &description),
            ("diagnostics", &lines.join("\n")),
        ])
    };
    (0..=summary.len())
        .rev()
        .map(|n| fields(&summary[..n]))
        .find(|url| url.len() <= MAX_URL)
        .unwrap_or_else(|| fields(&[]))
}

/// The system as a person reading a bug report wants it, with its version where the system says it.
pub fn system() -> String {
    let name = match std::env::consts::OS {
        "linux" => {
            let pretty = std::fs::read_to_string("/etc/os-release").ok().and_then(|release| {
                release.lines().find_map(|line| {
                    line.strip_prefix("PRETTY_NAME=").map(|name| name.trim().trim_matches(['\"', '\'']).to_owned())
                })
            });
            pretty.map_or_else(|| "Linux".into(), |name| format!("Linux ({name})"))
        }
        "macos" => std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
            .ok()
            .and_then(|plist| {
                let after = plist.split("<key>ProductVersion</key>").nth(1)?;
                let version = after.split("<string>").nth(1)?.split("</string>").next()?;
                Some(format!("macOS {}", version.trim()))
            })
            .unwrap_or_else(|| "macOS".into()),
        #[cfg(windows)]
        "windows" => windows_version().unwrap_or_else(|| "Windows".into()),
        #[cfg(target_os = "ios")]
        "ios" => phone("iOS", ios("kern.osproductversion"), ios("hw.machine")),
        #[cfg(target_os = "android")]
        "android" => phone("Android", android("ro.build.version.release"), android("ro.product.model")),
        os => os.into(),
    };
    format!("{name} · {}", std::env::consts::ARCH)
}

/// "iOS 26.2, iPhone18,3": the version and the model of a phone.
#[cfg(any(target_os = "ios", target_os = "android"))]
fn phone(name: &str, version: Option<String>, model: Option<String>) -> String {
    let version = version.map(|v| format!(" {v}")).unwrap_or_default();
    let model = model.map(|m| format!(", {m}")).unwrap_or_default();
    format!("{name}{version}{model}")
}

#[cfg(target_os = "ios")]
fn ios(name: &str) -> Option<String> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut buffer = [0u8; 64];
    let mut size = buffer.len();
    // SAFETY: the name is NUL-terminated, and size is the buffer's length in bytes.
    let status =
        unsafe { libc::sysctlbyname(name.as_ptr(), buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) };
    // The size counts the closing NUL.
    (status == 0).then(|| String::from_utf8_lossy(&buffer[..size.saturating_sub(1)]).into_owned())
}

#[cfg(target_os = "android")]
fn android(name: &str) -> Option<String> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut buffer = [0u8; libc::PROP_VALUE_MAX as usize];
    // SAFETY: the name is NUL-terminated, and the buffer has the size the system writes at most.
    let length = unsafe { libc::__system_property_get(name.as_ptr(), buffer.as_mut_ptr().cast()) };
    (length > 0).then(|| String::from_utf8_lossy(&buffer[..length as usize]).into_owned())
}

/// "Windows 11 24H2 (26100)". Windows 11 still names itself Windows 10 in the registry, so its build tells them apart.
#[cfg(windows)]
fn windows_version() -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let read = |name: &str| {
        let mut buffer = [0u16; 64];
        let mut size = std::mem::size_of_val(&buffer) as u32;
        // SAFETY: both names are NUL-terminated, and size is the buffer's length in bytes.
        let status = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                wide(name).as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        // The size counts the closing NUL.
        (status == 0).then(|| String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)]))
    };
    let build: u32 = read("CurrentBuild")?.parse().ok()?;
    let release = if build >= 22000 { 11 } else { 10 };
    Some(match read("DisplayVersion") {
        Some(version) => format!("Windows {release} {version} ({build})"),
        None => format!("Windows {release} ({build})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(url: &str) -> Vec<(String, String)> {
        let url = url::Url::parse(url).unwrap();
        assert_eq!(url.origin().ascii_serialization(), "https://github.com");
        assert_eq!(url.path(), "/nuzkyapp/nuzky/issues/new");
        url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect()
    }

    #[test]
    fn feedback_links_open_the_issue_forms_with_what_nuzky_knows() {
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(
            fields(&feedback_url(FeedbackKind::Idea, "0.2.0")),
            [pair("template", "feature_request.yml"), pair("version", "0.2.0")]
        );
        assert_eq!(feedback_url(FeedbackKind::Message, "0.2.0"), X_PROFILE);
        let summary = ["Nuzky 0.2.0 (abc1234)".to_owned(), "Last actions:".to_owned()];
        assert_eq!(
            fields(&bug_url("0.2.0 (abc1234)", "  The sound is late.\n", &summary)),
            [
                pair("template", "bug_report.yml"),
                pair("version", "0.2.0 (abc1234)"),
                pair("system", &system()),
                pair("what-happened", "The sound is late."),
                pair("diagnostics", "Nuzky 0.2.0 (abc1234)\nLast actions:"),
            ]
        );
        for (form, ids) in [
            (
                include_str!("../../../.github/ISSUE_TEMPLATE/bug_report.yml"),
                ["version", "system", "what-happened", "diagnostics"].as_slice(),
            ),
            (include_str!("../../../.github/ISSUE_TEMPLATE/feature_request.yml"), ["version"].as_slice()),
        ] {
            for id in ids {
                assert!(form.lines().any(|line| line.trim() == format!("id: {id}")), "the form has no field {id}");
            }
        }
    }

    /// GitHub answers a too long address with an error page, so a long summary is cut to fit and keeps its start.
    #[test]
    fn a_long_summary_is_cut_to_fit_the_address() {
        let summary: Vec<String> =
            (0..400).map(|n| format!("  2026-10-19T14:02:{n:02}Z user splitClip atUs={n}")).collect();
        let url = bug_url("0.2.0", &"ž".repeat(3000), &summary);
        assert!(bug_url("0.2.0", &"🎬".repeat(600), &[]).len() <= MAX_URL);
        assert!(url.len() <= MAX_URL, "{}", url.len());
        let diagnostics = fields(&url).into_iter().find(|(k, _)| k == "diagnostics").unwrap().1;
        assert!(diagnostics.starts_with(&summary[0]) && diagnostics.lines().count() > 20, "{diagnostics}");
    }
}
