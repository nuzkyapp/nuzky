//! The log as the terminal Nuzky was started from shows it.

use std::io::{IsTerminal as _, Write as _, stderr};

use log::{Level, LevelFilter, Metadata, Record};

pub struct Terminal {
    /// From the shortest start of a target to the longest; the last one that fits a target decides.
    levels: Vec<(String, LevelFilter)>,
    containing: String,
    colors: bool,
}

impl Terminal {
    /// Shows what `RUST_LOG` asks for, or `otherwise` without it.
    pub fn from_env(otherwise: &str) -> Self {
        Self::new(std::env::var("RUST_LOG").as_deref().unwrap_or(otherwise), colors())
    }

    /// `shown` is a level for everything, `target=level` or a target alone for all of it, with commas between them, and
    /// after a slash a text the message has to contain: `info,wgpu_core=warn/surface`.
    fn new(shown: &str, colors: bool) -> Self {
        let (targets, containing) = shown.split_once('/').unwrap_or((shown, ""));
        let mut levels = Vec::new();
        for part in targets.split(',').map(str::trim).filter(|part| !part.is_empty()) {
            let (target, level) = match part.split_once('=') {
                Some((target, level)) => (target.trim(), level.trim()),
                None if part.parse::<LevelFilter>().is_ok() => ("", part),
                None => (part, ""),
            };
            match level.parse() {
                Ok(level) => levels.push((target.to_owned(), level)),
                Err(_) if level.is_empty() => levels.push((target.to_owned(), LevelFilter::Trace)),
                Err(_) => eprintln!("RUST_LOG: {level:?} is not a level, so {part:?} is ignored"),
            }
        }
        if levels.is_empty() {
            levels.push((String::new(), LevelFilter::Error));
        }
        levels.sort_by_key(|(target, _)| target.len());
        Self { levels, containing: containing.to_owned(), colors }
    }

    /// The most detailed level it shows of anything.
    pub fn max_level(&self) -> LevelFilter {
        self.levels.iter().map(|(_, level)| *level).max().unwrap_or(LevelFilter::Off)
    }

    pub fn enabled(&self, metadata: &Metadata) -> bool {
        let fits = |(target, _): &&(String, LevelFilter)| metadata.target().starts_with(target.as_str());
        self.levels.iter().rev().find(fits).is_some_and(|(_, level)| metadata.level() <= *level)
    }

    pub fn shows(&self, record: &Record) -> bool {
        self.enabled(record.metadata())
            && (self.containing.is_empty() || record.args().to_string().contains(&self.containing))
    }

    pub fn log(&self, record: &Record) {
        // A terminal that closed is no reason to end.
        stderr().write_all(self.line(record, jiff::Timestamp::now()).as_bytes()).ok();
    }

    fn line(&self, record: &Record, now: jiff::Timestamp) -> String {
        let (gray, color, plain) = match record.level() {
            _ if !self.colors => ("", "", ""),
            Level::Error => ("\x1b[90m", "\x1b[1m\x1b[31m", "\x1b[0m"),
            Level::Warn => ("\x1b[90m", "\x1b[33m", "\x1b[0m"),
            Level::Info => ("\x1b[90m", "\x1b[32m", "\x1b[0m"),
            Level::Debug => ("\x1b[90m", "\x1b[34m", "\x1b[0m"),
            Level::Trace => ("\x1b[90m", "\x1b[36m", "\x1b[0m"),
        };
        let (level, target) = (record.level(), record.target());
        let text = record.args().to_string().replace('\n', "\n    ");
        format!("{gray}[{plain}{now:.0} {color}{level:<5}{plain} {target}{gray}]{plain} {text}\n")
    }
}

/// A console of Windows shows colours only to a program that turns them on, so there the log has none.
fn colors() -> bool {
    let set = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    !cfg!(windows)
        && set("NO_COLOR").is_none()
        && set("TERM").is_some_and(|term| term != "dumb")
        && stderr().is_terminal()
}
