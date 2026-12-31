//! What the FFmpeg this build links against can tell about a HEIC photo stored as tiles. `ffmpeg-sys-next` hands its
//! dependents one variable for each version whose headers it found. CI and the Linux release build with 6.1, which has
//! neither field.

/// A switch for the code, and the first FFmpeg whose headers have the fields that code reads.
const SWITCHES: [(&str, &str); 2] =
    [("tile_grids", "DEP_FFMPEG_FFMPEG_7_1"), ("tile_grid_side_data", "DEP_FFMPEG_FFMPEG_8_0")];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    for (switch, version) in SWITCHES {
        println!("cargo::rustc-check-cfg=cfg({switch})");
        if matches!(std::env::var(version).as_deref(), Ok("true")) {
            println!("cargo::rustc-cfg={switch}");
        }
    }
}
