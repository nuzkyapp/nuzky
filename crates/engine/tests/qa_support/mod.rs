#![allow(dead_code)]
use nuzky_engine::{media::probe, model::*, worker::Patience};
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{OnceLock, atomic::AtomicBool},
};

/// `VideoWorker::get` waits for the exact frame as long as decoding goes on.
pub fn until_decoded() -> Option<Patience<'static>> {
    static NEVER: AtomicBool = AtomicBool::new(false);
    Some(Patience { stop: &NEVER, within: None })
}

pub fn dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tmp-test/qa").join(name);
    std::fs::create_dir_all(&p).unwrap();
    p
}
pub fn available() -> bool {
    if Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) {
        true
    } else {
        eprintln!("SKIP: ffmpeg CLI is unavailable");
        false
    }
}
pub fn run(cmd: &mut Command) -> Output {
    let out = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(out.status.success(), "{cmd:?}\n{}", String::from_utf8_lossy(&out.stderr));
    out
}
pub fn has_encoder(name: &str) -> bool {
    let encoders = run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout;
    let found = String::from_utf8_lossy(&encoders).contains(name);
    if !found {
        eprintln!("SKIP: ffmpeg without {name}");
    }
    found
}
pub fn ff(args: &[&str], out: &Path) {
    run(Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-threads", "2", "-filter_threads", "1"])
        .args(args)
        .arg(out));
}
/// The swscale flags `raw()` converts to RGBA with, as the engine does at a file's own size. Without full_chroma_int
/// FFmpeg draws scaled and 10-bit SDR about 2 levels darker than BT.709. On x86 accurate_rnd keeps 8-bit video off a
/// converter 0.7 levels darker, and neighbor draws its nearest chroma sample as that converter does. An explicit
/// `scale` filter ignores `-sws_flags`; give it these as its `flags`.
pub const SWS_FLAGS: &str = if cfg!(any(target_arch = "x86", target_arch = "x86_64")) {
    "neighbor+full_chroma_int+accurate_rnd"
} else {
    "bilinear+full_chroma_int"
};
/// The H.264 and HEVC decoders say that chroma samples lie on the left. From FFmpeg 9.1 on, `scale` shifts them for it on
/// the way to RGBA; earlier versions and the engine do not.
const CHROMA_UNPLACED: &str = "setparams=chroma_location=unspecified";
fn ffmpeg_places_chroma() -> bool {
    static PLACES: OnceLock<bool> = OnceLock::new();
    *PLACES.get_or_init(|| {
        let help = run(Command::new("ffmpeg").args(["-hide_banner", "-h", "filter=setparams"])).stdout;
        String::from_utf8_lossy(&help).contains("chroma_location")
    })
}
pub fn raw(path: &Path, extra: &[&str]) -> Vec<u8> {
    let mut extra: Vec<String> = extra.iter().map(|arg| arg.to_string()).collect();
    if ffmpeg_places_chroma() && !extra.iter().any(|arg| arg == "-filter_complex") {
        match extra.iter().position(|arg| arg == "-vf") {
            Some(at) => extra[at + 1].insert_str(0, &format!("{CHROMA_UNPLACED},")),
            None => extra.extend(["-vf".into(), CHROMA_UNPLACED.into()]),
        }
    }
    run(Command::new("ffmpeg")
        .args(["-v", "error", "-threads", "2", "-filter_threads", "1", "-i"])
        .arg(path)
        .args(extra)
        .args(["-sws_flags", SWS_FLAGS])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-fps_mode", "passthrough", "-"]))
    .stdout
}
pub fn info(path: &Path) -> serde_json::Value {
    let o =
        run(Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(path));
    serde_json::from_slice(&o.stdout).unwrap()
}
pub fn pts(path: &Path) -> Vec<i64> {
    let o = run(Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "frame=best_effort_timestamp_time",
            "-of",
            "json",
        ])
        .arg(path));
    let j: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let origin = info(path)["format"]["start_time"].as_str().unwrap_or("0").parse::<f64>().unwrap();
    j["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            ((f["best_effort_timestamp_time"].as_str().unwrap().parse::<f64>().unwrap() - origin) * 1e6).round() as i64
        })
        .collect()
}
pub fn clip(id: &str, asset: &str, start: i64, duration: i64) -> Clip {
    Clip::new(
        id.into(),
        start,
        duration,
        ClipContent::Media {
            asset_id: asset.into(),
            source_in_us: 0,
            volume: 1.0,
            transform: Transform::default(),
            speed: 1.0,
            keep_pitch: false,
            adjust: Adjust::default(),
            fade_in_us: 0,
            fade_out_us: 0,
            clean_voice: false,
            dereverb: 0.0,
            normalize: false,
            leveler: 0.0,
            voice_effect: Default::default(),
            equalizer: Default::default(),
            room: Default::default(),
            shape: None,
            duck_db: 0.0,
            mono: Default::default(),
            background: Default::default(),
            eye_contact: false,
            flip_horizontal: false,
            flip_vertical: false,
            stabilize: Default::default(),
            enhance: false,
            chroma_key: Default::default(),
            cutout: Default::default(),
            stem: Default::default(),
            log: Default::default(),
            lut: Default::default(),
            reverse: false,
            ramp: Vec::new(),
        },
    )
}
pub fn project(path: &Path, duration: i64) -> Project {
    let mut p = Project::new("QA");
    let a = probe(path, "qa-source".into()).unwrap();
    p.canvas.width = a.width.max(2);
    p.canvas.height = a.height.max(2);
    p.tracks[0].clips.push(clip("qa-clip", &a.id, 0, duration));
    p.assets.push(a);
    p
}
pub fn mae(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(&x, &y)| (x as f64 - y as f64).abs()).sum::<f64>() / a.len() as f64
}
pub fn pcm(path: &Path) -> Vec<f32> {
    std::fs::read(path).unwrap().as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect()
}
/// The sound of a file as FFmpeg decodes it: 48 kHz stereo float.
pub fn decode(path: &Path, extra: &[&str]) -> Vec<f32> {
    let out = run(Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .arg("-vn")
        .args(extra)
        .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"]));
    out.stdout.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect()
}
/// Amplitude of a tone in the left channel of 48 kHz stereo sound that holds whole periods of it.
pub fn amplitude(stereo: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (n, x) in stereo.iter().step_by(CHANNELS).enumerate() {
        let a = std::f64::consts::TAU * hz * n as f64 / 48_000.0;
        (re, im) = (re + f64::from(*x) * a.cos(), im + f64::from(*x) * a.sin());
    }
    2.0 * f64::hypot(re, im) / (stereo.len() / CHANNELS) as f64
}
/// RGBA `w`×`h` shrunk to half by averaging each 2×2 block.
pub fn half(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let mut out = Vec::with_capacity(w * h);
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            for c in 0..4 {
                let at = |x: usize, y: usize| rgba[(y * w + x) * 4 + c] as u32;
                out.push(((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8);
            }
        }
    }
    out
}
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
