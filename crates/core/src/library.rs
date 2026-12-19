//! The projects the user has, as the library lists them.

use std::path::Path;

/// The path a project is known by: canonical where it exists, so every list and the editor agree.
pub fn key(path: &Path) -> String {
    dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned()
}
