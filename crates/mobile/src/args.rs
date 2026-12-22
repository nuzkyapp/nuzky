//! The arguments of a call, and the areas of the app that answer calls of their own.

use std::path::Path;

use anyhow::{Context, Result};
use nuzky_engine::export::Quality;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::App;
use crate::open::Open;
use crate::work::Settings;

pub struct Args<'a>(pub &'a Value);

impl Args<'_> {
    pub fn text(&self, name: &str) -> Result<String> {
        self.maybe_text(name).map(str::to_owned).with_context(|| format!("{name} is missing"))
    }

    pub fn maybe_text(&self, name: &str) -> Option<&str> {
        self.0[name].as_str()
    }

    pub fn int(&self, name: &str) -> Result<i64> {
        self.0[name].as_i64().with_context(|| format!("{name} is missing"))
    }

    pub fn flag(&self, name: &str) -> bool {
        self.0[name].as_bool().unwrap_or(false)
    }

    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Result<T> {
        serde_json::from_value(self.0[name].clone()).with_context(|| format!("{name} is not valid"))
    }

    /// The short side, the frame rate and the quality of an export; what is absent is the project's own, and the
    /// recommended quality.
    pub fn export_settings(&self) -> Result<Settings> {
        let number = |name: &str| self.0[name].as_u64().map(|v| v as u32);
        let quality = self.read::<Option<Quality>>("quality")?.unwrap_or(Quality::Recommended);
        Ok((number("resolution"), number("fps"), quality))
    }

    /// The session the caller's project belongs to, which `Open::check_epoch` compares before a change.
    pub fn epoch(&self) -> Option<&str> {
        self.maybe_text("epoch")
    }
}

/// The calls one part of the app answers, listed in `AREAS`; each function answers `None` for a method that is not its own.
pub struct Area {
    /// Calls that need neither the library nor a project. They run without the app's lock, so they may wait.
    pub free: fn(&str, &Args) -> Option<Result<Value>>,
    /// Calls about the library, the cache or settings. They hold the app's lock, so slow work belongs in a job.
    pub app: fn(&str, &Args, &mut App) -> Option<Result<Value>>,
    /// Calls about the open project, under the same lock.
    pub project: fn(&str, &Args, &Open, &Path) -> Option<Result<Value>>,
}
