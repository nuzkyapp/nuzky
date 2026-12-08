pub use nuzky_session::store::*;

use std::path::PathBuf;

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("nuzky")
}
