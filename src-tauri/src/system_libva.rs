//! The video encoder of AMD and Intel graphics in the AppImage. FFmpeg does not start without libva, so the AppImage
//! carries one, but libva loads only drivers no newer than itself, and the driver is the system's. Where the system has
//! a libva of its own, which fits its driver, the program starts once more with that one.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

const LIBRARIES: [&str; 3] = ["libva.so.2", "libva-drm.so.2", "libva-x11.so.2"];
const FOLDERS: [&str; 3] = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib"];
/// Set for the second start, to what `LD_PRELOAD` was before.
const AGAIN: &str = "NUZKY_LD_PRELOAD";

/// # Safety
/// Only before any other thread starts, as it changes the environment.
pub unsafe fn prefer() {
    if let Some(before) = std::env::var_os(AGAIN) {
        // SAFETY: the caller's. What this program starts must not load them too.
        unsafe {
            std::env::remove_var(AGAIN);
            if before.is_empty() { std::env::remove_var("LD_PRELOAD") } else { std::env::set_var("LD_PRELOAD", before) }
        }
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    let beside = program.parent().map(|folder| folder.join("../lib").join(LIBRARIES[0]));
    let Some(Ok(carried)) = beside.map(dunce::canonicalize) else { return };
    if FOLDERS.iter().any(|folder| carried.starts_with(folder)) {
        return;
    }
    let Some(ours) = FOLDERS.iter().find_map(|folder| system(Path::new(folder))) else { return };
    let before = std::env::var_os("LD_PRELOAD").unwrap_or_default();
    let mut preload = ours.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>().join(":");
    if !before.is_empty() {
        preload = format!("{preload}:{}", before.to_string_lossy());
    }
    let mut args = std::env::args_os();
    let name = args.next().unwrap_or_else(|| program.clone().into());
    let failed =
        std::process::Command::new(&program).arg0(name).args(args).env(AGAIN, before).env("LD_PRELOAD", preload).exec();
    eprintln!("Starting with the system's libva failed: {failed}");
}

/// The libraries in `folder`, when all are there and for 64 bits.
fn system(folder: &Path) -> Option<Vec<PathBuf>> {
    let wide = |path: &PathBuf| {
        let mut head = [0; 5];
        std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut head)).is_ok() && head == *b"\x7fELF\x02"
    };
    let paths: Vec<PathBuf> = LIBRARIES.iter().map(|name| folder.join(name)).collect();
    paths.iter().all(wide).then_some(paths)
}
