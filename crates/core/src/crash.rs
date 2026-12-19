//! Where Nuzky ended when the end was no panic: a crash in a graphics driver, FFmpeg, whisper.cpp, WebView2 or the
//! system. The signal or exception, the library it happened in, the thread and how long Nuzky had run go into the file
//! that marks this Nuzky as running (diagnostics.rs), so the next start can say where the last one ended. A handler
//! runs while the app falls apart, so it neither allocates nor locks; it writes once and lets the crash go on.
//!
//! What it writes names no file or folder of the person: a library's file name, a thread's name, numbers, and why
//! whisper.cpp stopped, as its code words it.

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod recording;

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use recording::{Allocator, install};

/// The record a crashed Nuzky left, as a report and Help improve Nuzky tell it.
#[derive(Debug, Default, PartialEq)]
pub struct Crash {
    pub kind: String,
    pub library: Option<String>,
    pub offset: Option<String>,
    pub thread: Option<String>,
    pub after_seconds: Option<u64>,
    /// Why whisper.cpp stopped the app.
    pub note: Option<String>,
    /// Bytes of an allocation that failed before it ended.
    pub failed_allocation: Option<u64>,
}

impl Crash {
    /// What a marker holds; None when the crash wrote nothing, as when the process was killed or the power went.
    pub fn read(text: &str) -> Option<Self> {
        let mut crash = Crash::default();
        let clean = |value: &str, chars: usize| -> String {
            let value: String = value.chars().filter(|c| !c.is_control()).take(chars).collect();
            crate::diagnostics::scrub(value.trim())
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once(": ") else { continue };
            match key {
                "crash" if crash.kind.is_empty() => crash.kind = clean(value, 80),
                "in" if crash.library.is_none() => {
                    let (library, offset) = value.rsplit_once(" +0x").unwrap_or((value, ""));
                    crash.library = Some(clean(library, 80));
                    crash.offset = offset.chars().all(|c| c.is_ascii_hexdigit()).then(|| format!("0x{offset}"));
                }
                "thread" if crash.thread.is_none() => crash.thread = Some(clean(value, 80)).filter(|t| !t.is_empty()),
                "after" => crash.after_seconds = value.trim().parse().ok(),
                "note" if crash.note.is_none() => {
                    // ggml names the source file by the folders of the computer that built it.
                    let note = match value.split_once(": ") {
                        Some((place, why)) => format!("{}: {why}", place.rsplit(['/', '\\']).next().unwrap_or(place)),
                        None => value.to_owned(),
                    };
                    crash.note = Some(clean(&note, 400));
                }
                "memory" if crash.failed_allocation.is_none() => crash.failed_allocation = value.trim().parse().ok(),
                _ => {}
            }
        }
        (!crash.kind.is_empty() || crash.failed_allocation.is_some()).then_some(crash)
    }

    /// One line for the report, such as "It crashed in igvk64.dll at +0x64ea72 on the preview-engine thread, 5 s
    /// after starting: access violation writing memory."
    pub fn sentence(&self) -> String {
        if self.kind.is_empty() {
            let bytes = self.failed_allocation.unwrap_or_default();
            return format!("No crash was noted, but before it ended {} of memory could not be had.", size(bytes));
        }
        let mut text = "It crashed".to_owned();
        if let Some(library) = &self.library {
            text += &format!(" in {library}");
            if let Some(offset) = &self.offset {
                text += &format!(" at +{offset}");
            }
        }
        if let Some(thread) = &self.thread {
            text += &format!(" on the {thread} thread");
        }
        if let Some(seconds) = self.after_seconds {
            text += &format!(", {} after starting", duration(seconds));
        }
        text += &format!(": {}", self.kind);
        text.push('.');
        if let Some(note) = &self.note {
            text += &format!(" whisper.cpp said: {note}");
        }
        if let Some(bytes) = self.failed_allocation {
            text += &format!(" Before that, {} of memory could not be had.", size(bytes));
        }
        text
    }

    pub fn facts(&self) -> serde_json::Value {
        serde_json::json!({
            "kind": self.kind, "library": self.library, "offset": self.offset, "thread": self.thread,
            "afterSeconds": self.after_seconds, "note": self.note, "failedAllocation": self.failed_allocation,
        })
    }
}

fn duration(seconds: u64) -> String {
    match seconds {
        0..120 => format!("{seconds} s"),
        120..7200 => format!("{} min", seconds / 60),
        _ => format!("{} h", seconds / 3600),
    }
}

fn size(bytes: u64) -> String {
    match bytes {
        0..0x100000 => format!("{} KB", bytes.div_ceil(1024)),
        0x100000..0x40000000 => format!("{} MB", bytes >> 20),
        _ => format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_reads_as_where_and_why_it_ended() {
        let windows =
            "crash: access violation writing memory\nin: igvk64.dll +0x64ea72\nthread: preview-engine\nafter: 5\n";
        let crash = Crash::read(windows).unwrap();
        assert_eq!(
            crash.sentence(),
            "It crashed in igvk64.dll at +0x64ea72 on the preview-engine thread, 5 s after starting: access violation \
             writing memory."
        );
        let speech = "note: D:\\a\\nuzky\\whisper.cpp\\ggml\\src\\ggml-vulkan.cpp:5120: GGML_ASSERT(buf) failed\n\
                      crash: abort\nthread: speech\nafter: 4000\n";
        assert_eq!(
            Crash::read(speech).unwrap().sentence(),
            "It crashed on the speech thread, 66 min after starting: abort. whisper.cpp said: ggml-vulkan.cpp:5120: \
             GGML_ASSERT(buf) failed"
        );
        let out_of_memory = "memory: 3221225472\ncrash: SIGABRT\nafter: 9000\nthread: main\n";
        assert_eq!(
            Crash::read(out_of_memory).unwrap().sentence(),
            "It crashed on the main thread, 2 h after starting: SIGABRT. Before that, 3.0 GB of memory could not be had."
        );
        assert_eq!(
            Crash::read("memory: 52428800\n").unwrap().sentence(),
            "No crash was noted, but before it ended 50 MB of memory could not be had."
        );
        assert_eq!(Crash::read(""), None, "killed or the power went: nothing to say");
    }
}
