//! MP4 export: the preview renderer at canvas resolution, H.264 + AAC, on a phone also HEVC + AAC, or for HDR 10-bit HEVC in
//! HLG + AAC. A delivery preset fixes the format a platform expects and levels the sound to its loudness. The sound alone
//! goes out as WAV.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result, anyhow, bail};
use ff::software::scaling;
use ff::util::{color, format::Pixel, frame};
use ffmpeg_next as ff;

use crate::audio::{Chain, Mixer, chains, has_audio};
use crate::check::{Measured, Watch};
use crate::edit::TimeRange;
use crate::loudness::{Limiter, Meter, balance_change, db_to_gain};
use crate::media::{Scaler, init};
use crate::model::{AssetKind, CHANNELS, Clip, ClipContent, Project, SAMPLE_RATE, Track, TrackKind};
use crate::render::{Pending, Renderer, Wait};
use crate::replace::{in_use, remove, replace};

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    High,
    Recommended,
    Small,
}

impl Quality {
    pub fn crf(self) -> u8 {
        match self {
            Self::High => 17,
            Self::Recommended => 21,
            Self::Small => 26,
        }
    }
}

/// A platform's delivery format, shared by the export dialog, MCP and the CLI. Every preset writes
/// H.264 High, or 10-bit HEVC for HDR, and AAC 48 kHz stereo with the sound levelled to its loudness.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    /// Instagram Reels and TikTok: 1080x1920 at 30 fps.
    Reels,
    /// YouTube Shorts: 1080x1920 at the project frame rate.
    Shorts,
    /// YouTube: 1920x1080 at the project frame rate.
    #[serde(rename = "youtube_1080p")]
    Youtube1080p,
    /// YouTube: 3840x2160 at the project frame rate.
    #[serde(rename = "youtube_4k")]
    Youtube4k,
    /// Instagram feed: 1080x1350 at 30 fps.
    InstagramFeed,
    /// A square feed post: 1080x1080 at 30 fps.
    Square,
}

impl Delivery {
    pub const ALL: [Self; 6] =
        [Self::Reels, Self::Shorts, Self::Youtube1080p, Self::Youtube4k, Self::InstagramFeed, Self::Square];

    pub fn label(self) -> &'static str {
        match self {
            Self::Reels => "Reels & TikTok",
            Self::Shorts => "YouTube Shorts",
            Self::Youtube1080p => "YouTube 1080p",
            Self::Youtube4k => "YouTube 4K",
            Self::InstagramFeed => "Instagram feed",
            Self::Square => "Square",
        }
    }

    /// Short side in pixels.
    pub fn resolution(self) -> u32 {
        match self {
            Self::Youtube4k => 2160,
            _ => 1080,
        }
    }

    /// `None` keeps the project frame rate, or the one asked for, up to `MAX_DELIVERY_FPS`:
    /// YouTube wants a video at the rate it was shot. Instagram plays everything at 30.
    pub fn fps(self) -> Option<u32> {
        match self {
            Self::Reels | Self::InstagramFeed | Self::Square => Some(30),
            Self::Shorts | Self::Youtube1080p | Self::Youtube4k => None,
        }
    }

    /// The canvas width to height ratio the preset is made for.
    pub fn aspect(self) -> (u32, u32) {
        match self {
            Self::Reels | Self::Shorts => (9, 16),
            Self::Youtube1080p | Self::Youtube4k => (16, 9),
            Self::InstagramFeed => (4, 5),
            Self::Square => (1, 1),
        }
    }

    /// Integrated loudness of the file in LUFS, where YouTube, Instagram and TikTok all normalise
    /// playback, or the most it is raised to (`BALANCE_LU`). Its true peak stays under -1 dBTP, which
    /// `LIMITER_CEILING_DB` keeps for every preset.
    pub fn loudness(self) -> f64 {
        -14.0
    }
}

/// The most frames per second a delivery preset writes; YouTube takes no more.
pub const MAX_DELIVERY_FPS: u32 = 60;

/// The file the sound alone goes into, named by its extension. Each is 48 kHz stereo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFormat {
    /// 24-bit PCM, which every audio editor opens.
    Wav,
    /// 24-bit FLAC: the same samples, lossless, in a smaller file.
    Flac,
    /// AAC in MP4 at `LOSSY_BIT_RATE`.
    M4a,
    /// MP3 at `LOSSY_BIT_RATE`, which needs FFmpeg's libmp3lame encoder.
    Mp3,
}

/// Bits per second of the M4A and MP3 sound alone, as of the sound of a video export.
const LOSSY_BIT_RATE: usize = 192_000;

impl AudioFormat {
    /// The format a path's extension names: `.wav`, `.flac`, `.m4a` or `.mp3`.
    pub fn of(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "wav" => Self::Wav,
            "flac" => Self::Flac,
            "m4a" => Self::M4a,
            "mp3" => Self::Mp3,
            _ => return None,
        })
    }

    fn ext(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::M4a => "m4a",
            Self::Mp3 => "mp3",
        }
    }

    fn muxer(self) -> &'static str {
        match self {
            Self::M4a => "ipod",
            other => other.ext(),
        }
    }

    /// Refuses a format this copy of FFmpeg cannot write, such as MP3 without libmp3lame.
    pub fn check(self) -> Result<()> {
        self.encoder().map(drop)
    }

    fn encoder(self) -> Result<ff::Codec> {
        init();
        let found = match self {
            Self::Wav => ff::encoder::find(ff::codec::Id::PCM_S24LE),
            Self::Flac => ff::encoder::find_by_name("flac"),
            Self::M4a => ff::encoder::find_by_name("aac"),
            Self::Mp3 => ff::encoder::find_by_name("libmp3lame"),
        };
        found.ok_or_else(|| match self {
            Self::Mp3 => {
                anyhow!("MP3_UNAVAILABLE: this copy of FFmpeg has no libmp3lame encoder. Export as M4A instead.")
            }
            _ => anyhow!("This copy of FFmpeg has no {} encoder", self.ext().to_uppercase()),
        })
    }

    /// 24-bit samples in 32-bit integers for WAV and FLAC, floats a channel apiece for the lossy encoders.
    fn sample(self) -> ff::format::Sample {
        use ff::format::sample::Type;
        match self {
            Self::Wav | Self::Flac => ff::format::Sample::I32(Type::Packed),
            Self::M4a | Self::Mp3 => ff::format::Sample::F32(Type::Planar),
        }
    }
}

/// How loud the sound alone goes out.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum AudioLoudness {
    /// The levels of the project, as the preview plays them.
    #[default]
    Project,
    /// Levelled to -16 LUFS, which podcast apps expect.
    Podcast,
    /// Levelled to -14 LUFS, where YouTube, Instagram and TikTok play, as the delivery presets level a video.
    Social,
}

impl AudioLoudness {
    /// Integrated loudness of the file in LUFS, its true peak under -1 dBTP; `None` keeps the project's levels.
    pub fn lufs(self) -> Option<f64> {
        match self {
            Self::Project => None,
            Self::Podcast => Some(-16.0),
            Self::Social => Some(Delivery::Reels.loudness()),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ExportOptions {
    pub crf: u8,
    pub replace_existing: bool,
    /// The credits file of CC BY sounds and footage may replace one beside the video. Asked apart from the video,
    /// since a creator may keep their own notes in a file of that name.
    pub replace_credits: bool,
    /// Captions written beside the video once it is saved, as `subtitles::files` names them.
    pub captions: Vec<(PathBuf, String)>,
    /// The chapters file written beside the video once it is saved (`chapters::file_path`).
    pub chapters: Option<(PathBuf, String)>,
    /// The captions files may replace ones beside the video, asked apart from the video like the credits.
    pub replace_captions: bool,
    /// The chapters file may replace the one beside the video that someone agreed to replace.
    pub replace_chapters: bool,
    /// x264 speed preset.
    pub preset: String,
    /// Short side of the output in pixels (720, 1080, 1440, 2160); `None` keeps the canvas size.
    pub resolution: Option<u32>,
    /// Output frame rate; `None` uses the project frame rate.
    pub fps: Option<u32>,
    /// Delivery preset; `resolution` and `fps` must then be `None` or the preset's own values.
    pub delivery: Option<Delivery>,
    /// HDR: 10-bit HEVC in HLG BT.2020, as iPhones record HDR, keeping the light and colour of HDR footage. The video
    /// needs HDR footage (`hdr_footage`) and FFmpeg the libx265 encoder or VideoToolbox.
    pub hdr: bool,
    /// SDR as HEVC (`hvc1`) from the phone's hardware encoder, which keeps the picture in a smaller file than H.264. Set it
    /// only where `hardware_hevc` says the encoder opens; HDR chooses its own. A delivery preset then gives the size, the
    /// frame rate and the loudness, not its H.264.
    pub hevc: bool,
    /// Only the sound, as the timeline plays it and as long as it, in the `AudioFormat` the path's extension names.
    /// Takes no delivery preset or HDR; the size, frame rate and quality are not used.
    pub audio_only: bool,
    /// How loud the sound alone goes out; only with `audio_only`.
    pub audio_loudness: AudioLoudness,
    /// Only this part of the timeline, as it plays there (`span`); `None` is all of it. Takes no captions or chapters
    /// files, which are for the whole video.
    pub range: Option<TimeRange>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            crf: Quality::Recommended.crf(),
            replace_existing: false,
            replace_credits: false,
            captions: Vec::new(),
            chapters: None,
            replace_captions: false,
            replace_chapters: false,
            // Every platform encodes the upload again and keeps only the detail the file still has. At the
            // same CRF, medium keeps visibly more of it than veryfast, for about twice the export time.
            preset: "medium".into(),
            resolution: None,
            fps: None,
            delivery: None,
            hdr: false,
            hevc: false,
            audio_only: false,
            audio_loudness: AudioLoudness::Project,
            range: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportPhase {
    /// The passes that measure and level the sound, for a delivery preset or a loudness of the sound alone.
    Loudness,
    Rendering,
}

impl ExportPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loudness => "Measuring loudness",
            Self::Rendering => "Rendering",
        }
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub phase: ExportPhase,
    /// Frames rendered so far; 0 while the loudness is measured.
    pub frame: u64,
    pub total_frames: u64,
    /// The whole export from 0 to 1, loudness passes included.
    pub fraction: f32,
}

/// Renders the timeline, or the part of it `options.range` asks for, to `out` and returns what `check::review` needs
/// to look for black frames, a frozen picture and silence in it. Returns early with an error if `cancel` is set.
pub fn export(
    project: &Project,
    cache_dir: &Path,
    out: &Path,
    options: &ExportOptions,
    cancel: &AtomicBool,
    mut progress: impl FnMut(ExportProgress),
) -> Result<Measured> {
    init();
    let duration = project.duration_us();
    if duration <= 0 {
        bail!("The timeline is empty");
    }
    check_options(project, options)?;
    let span = span(project, options)?;
    let sound = sound_format(out, options)?;
    check_source_path(project, out)?;
    // CC BY sounds and footage go out with their credits, beside the video and under the same consent.
    let credits = crate::credits::credits(project);
    let credits_out = crate::credits::credits_path(out);
    if credits.is_some() && !options.replace_credits && credits_out.symlink_metadata().is_ok() {
        bail!("OUTPUT_EXISTS: {} already exists; choose a new export path", credits_out.display());
    }
    let captions = options.captions.iter().filter(|_| !options.replace_captions);
    let chapters = options.chapters.iter().filter(|_| !options.replace_chapters);
    if let Some((path, _)) = captions.chain(chapters).find(|(path, _)| path.symlink_metadata().is_ok()) {
        bail!("OUTPUT_EXISTS: {} already exists; choose a new export path", path.display());
    }
    check_writable(out, options.replace_existing)?;
    remove_abandoned_parts(out);
    prepare_sound(project, cache_dir, cancel)?;
    let measured = if let Some(format) = sound {
        write_beside_as(out, format.ext(), options.replace_existing, cancel, |tmp| {
            write_sound(project, cache_dir, tmp, format, options.audio_loudness, cancel, &mut progress, span)
        })?
    } else {
        // A clip with a background needs its person outlines made first (`nuzky_vision::matte::prepare`).
        crate::matte::check(cache_dir, project)?;
        write_beside(out, options.replace_existing, cancel, |tmp| {
            encode(project, cache_dir, tmp, options, cancel, &mut progress, span)
        })?
    };
    if let Some(text) = credits {
        write_text(&text, &credits_out, options.replace_credits).with_context(|| {
            format!("The video is saved, but its credits could not be written to {}", credits_out.display())
        })?;
    }
    crate::subtitles::write(&options.captions, options.replace_captions)
        .context("The video is saved, but its captions could not be written")?;
    if let Some((path, text)) = &options.chapters {
        write_text(text, path, options.replace_chapters).with_context(|| {
            format!("The video is saved, but its chapters could not be written to {}", path.display())
        })?;
    }
    Ok(measured)
}

/// `export` with a phone's encoder: HEVC that fails partway is not used again and the video is written in H.264, and an
/// encoder the system took away while drawing was held (`hold`) starts again. Answers the options the file went out with.
pub fn export_again(
    project: &Project,
    cache_dir: &Path,
    out: &Path,
    mut options: ExportOptions,
    cancel: &AtomicBool,
    mut progress: impl FnMut(ExportProgress),
) -> Result<(Measured, ExportOptions)> {
    let mut render = |options: &ExportOptions| {
        crate::hold::again_after_hold(cancel, || export(project, cache_dir, out, options, cancel, &mut progress))
    };
    let measured = match render(&options) {
        Err(error) if options.hevc && error.downcast_ref::<VideoEncoderFailed>().is_some() => {
            log::warn!("HEVC export failed partway, writing H.264 instead: {error:#}");
            let (w, h) = export_size(project, &options)?;
            hardware_hevc_failed((w, h, export_fps(project, &options)));
            options.hevc = false;
            render(&options)?
        }
        rendered => rendered?,
    };
    Ok((measured, options))
}

/// The format of the sound alone the path asks for, checked before any work starts; `None` for a video.
pub fn sound_format(out: &Path, options: &ExportOptions) -> Result<Option<AudioFormat>> {
    if !options.audio_only {
        return Ok(None);
    }
    let format = AudioFormat::of(out).context("The sound alone is saved as .wav, .flac, .m4a or .mp3")?;
    format.check()?;
    Ok(Some(format))
}

/// Prepares the sound of every file heard in `project` as its clips play it: decoded into the cache, cleaned
/// and without reverb where a clip asks for it, and measured for Match loudness and Even out volume.
pub(crate) fn prepare_sound(project: &Project, cache_dir: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut heard = std::collections::HashMap::<&str, (std::collections::HashSet<Chain>, bool)>::new();
    for clip in heard_clips(project) {
        if let ClipContent::Media { asset_id, .. } = &clip.content {
            let (chains, levels) = chains(clip);
            let entry = heard.entry(asset_id.as_str()).or_default();
            entry.0.extend(chains);
            entry.1 |= levels;
        }
    }
    for asset in project.assets.iter().filter(|a| has_audio(a)) {
        let Some((chains, levels)) = heard.get(asset.id.as_str()) else { continue };
        for chain in chains {
            let path = chain.ensure(cache_dir, asset, |_| check_cancel(cancel))?;
            if *levels {
                crate::level::ensure_blocks(&path, |_| check_cancel(cancel))?;
            }
        }
    }
    Ok(())
}

/// Writes `out` through a temporary `.nuzky-part-*` file beside it, so rename stays on the same filesystem and
/// nothing half written ever has its name.
pub(crate) fn write_beside<T>(
    out: &Path,
    replace_existing: bool,
    cancel: &AtomicBool,
    write: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    write_beside_as(out, "mp4", replace_existing, cancel, write)
}

/// `write_beside` for a file of another kind, which the temporary file's extension `ext` names.
fn write_beside_as<T>(
    out: &Path,
    ext: &str,
    replace_existing: bool,
    cancel: &AtomicBool,
    write: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let tmp = reserve(out, ext)?;
    let result = write(&tmp).and_then(|written| publish(&tmp, out, replace_existing, cancel).map(|()| written));
    if result.is_err() {
        // Report why the export failed, not a secondary cleanup problem.
        if let Err(e) = std::fs::remove_file(&tmp) {
            log::warn!("Cannot remove temporary export {}: {e}", tmp.display());
        }
    }
    result
}

/// An empty file beside `out` under a name of its own.
fn reserve(out: &Path, ext: &str) -> Result<PathBuf> {
    loop {
        let path = out.with_file_name(format!("{PART}{}.{ext}", uuid::Uuid::new_v4()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                use std::io::ErrorKind::{NotFound, PermissionDenied, ReadOnlyFilesystem};
                // Windows' Controlled Folder Access answers that the file is not found.
                let protected = cfg!(windows) && e.kind() == NotFound && out.parent().is_some_and(Path::is_dir);
                let why = if protected || matches!(e.kind(), PermissionDenied | ReadOnlyFilesystem) {
                    "NOT_WRITABLE: cannot write to the export folder"
                } else {
                    "Cannot reserve temporary export file"
                };
                return Err(e).context(why);
            }
        }
    }
}

/// Fails when `out`'s folder does not take new files or a program holds the file to replace, so an export finds out
/// before its work.
pub fn check_writable(out: &Path, replace_existing: bool) -> Result<()> {
    if replace_existing && in_use(out) {
        return Err(destination_in_use(out));
    }
    if let Err(error) = remove(&reserve(out, "tmp")?, std::time::Duration::from_millis(200)) {
        log::warn!("Cannot remove the file that tried the export folder: {error}");
    }
    Ok(())
}

const PART: &str = ".nuzky-part-";
const PART_ABANDONED: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);

/// Removes what exports that crashed or lost power left in `out`'s folder a week ago or longer.
fn remove_abandoned_parts(out: &Path) {
    let files = out.parent().and_then(|folder| std::fs::read_dir(folder).ok()).into_iter().flatten().flatten();
    for file in files.filter(|file| file.file_name().to_string_lossy().starts_with(PART)) {
        let age =
            file.metadata().ok().filter(|meta| meta.is_file()).and_then(|meta| meta.modified().ok()?.elapsed().ok());
        if age.is_some_and(|age| age > PART_ABANDONED)
            && let Err(error) = std::fs::remove_file(file.path())
        {
            log::warn!("Cannot remove an abandoned export: {error}");
        }
    }
}

/// Media clips whose sound is in the export: on a heard track, above zero volume, inside the timeline.
pub fn heard_clips(project: &Project) -> impl Iterator<Item = &Clip> {
    let duration = project.duration_us();
    project.tracks.iter().filter(|track| !track.muted && track.kind != TrackKind::Text).flat_map(|t| &t.clips).filter(
        move |clip| {
            matches!(&clip.content, ClipContent::Media { volume, .. } if *volume > 0.0)
                && clip.end_us() > 0
                && clip.start_us < duration
        },
    )
}

/// Writes `text` to `out` through a temporary file beside it, replacing a file there only with `replace_existing`.
pub fn write_text(text: &str, out: &Path, replace_existing: bool) -> Result<()> {
    let tmp = out.with_file_name(format!(".nuzky-part-{}.txt", uuid::Uuid::new_v4()));
    std::fs::write(&tmp, text).with_context(|| format!("Cannot write {}", tmp.display()))?;
    let result = publish(&tmp, out, replace_existing, &AtomicBool::new(false));
    if result.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    result
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("CANCELLED: export cancelled");
    }
    Ok(())
}

/// Refuses a delivery preset the project cannot meet, or HDR without HDR footage or its encoder, before any work starts.
pub fn check_options(project: &Project, options: &ExportOptions) -> Result<()> {
    span(project, options)?;
    if options.audio_only {
        if options.hdr || options.delivery.is_some() {
            bail!("The sound alone exports without a preset or HDR");
        }
        return Ok(());
    }
    if options.audio_loudness != AudioLoudness::Project {
        bail!("Only the sound alone takes a loudness of its own; a video takes a delivery preset");
    }
    if options.hdr {
        check_hdr(project)?;
    }
    let Some(delivery) = options.delivery else { return Ok(()) };
    let (w, h) = (project.canvas.width, project.canvas.height);
    let (aw, ah) = delivery.aspect();
    if w as u64 * ah as u64 != h as u64 * aw as u64 {
        bail!(
            "{} needs a {aw}:{ah} video and this one is {}. Switch the format to {aw}:{ah}, then export again.",
            delivery.label(),
            ratio(w, h)
        );
    }
    let fixed = [("resolution", options.resolution, Some(delivery.resolution())), ("fps", options.fps, delivery.fps())];
    for (name, given, wanted) in fixed {
        if let (Some(given), Some(wanted)) = (given, wanted)
            && given != wanted
        {
            bail!("{} exports at {name} {wanted}; leave {name} out or set it to {wanted}", delivery.label());
        }
    }
    let fps = export_fps(project, options);
    if fps > MAX_DELIVERY_FPS {
        bail!(
            "{} takes at most {MAX_DELIVERY_FPS} fps and this export is {fps} fps. Set fps to {MAX_DELIVERY_FPS} or less.",
            delivery.label()
        );
    }
    Ok(())
}

/// The names of the HDR files the video shows: on a video track that is not hidden, without a log profile, which says how
/// its picture encodes light whatever its file claims. A file that cannot be read counts as not HDR.
pub fn hdr_footage(project: &Project) -> Vec<String> {
    init();
    let mut names = Vec::new();
    let shown = project.tracks.iter().filter(|t| !t.hidden && t.kind == TrackKind::Video).flat_map(|t| &t.clips);
    for clip in shown.filter(|clip| clip.start_us < project.duration_us()) {
        let ClipContent::Media { asset_id, log, .. } = &clip.content else { continue };
        let Some(asset) = project.asset(asset_id).filter(|a| a.kind != AssetKind::Audio && log.is_none()) else {
            continue;
        };
        if !names.contains(&asset.name) && crate::media::is_hdr(Path::new(&asset.path)).unwrap_or(false) {
            names.push(asset.name.clone());
        }
    }
    names
}

/// The HEVC encoder an HDR export writes with: libx265, or without it Apple's own, as on an iPhone. FFmpeg gives
/// Android's encoders only 8-bit frames. Phones and platforms play 10-bit HEVC in HLG as HDR.
fn hdr_encoder() -> Option<ff::Codec> {
    init();
    ["libx265", "hevc_videotoolbox"].into_iter().find_map(ff::encoder::find_by_name)
}

const NO_HDR_ENCODER: &str = if cfg!(target_os = "android") {
    "Nuzky can't write HDR with Android's video encoder."
} else {
    "This copy of FFmpeg has no libx265 encoder, which HDR export needs."
};

/// Why this video cannot export in HDR, as a sentence for the user; `None` when it can.
pub fn hdr_unavailable(project: &Project) -> Option<&'static str> {
    if hdr_encoder().is_none() {
        Some(NO_HDR_ENCODER)
    } else if hdr_footage(project).is_empty() {
        Some("No clip in this video was filmed in HDR.")
    } else {
        None
    }
}

fn check_hdr(project: &Project) -> Result<()> {
    match hdr_unavailable(project) {
        Some(why) => bail!("HDR_UNAVAILABLE: {why} Export in SDR."),
        None => Ok(()),
    }
}

pub fn export_fps(project: &Project, options: &ExportOptions) -> u32 {
    options.fps.or(options.delivery.and_then(Delivery::fps)).unwrap_or(project.canvas.fps)
}

/// The part of the timeline the file holds, in timeline microseconds: all of it, or `options.range`. A video's part
/// starts on its first frame in the range, so each of its frames is the one the whole video shows at that time.
pub fn span(project: &Project, options: &ExportOptions) -> Result<std::ops::Range<i64>> {
    let duration = project.duration_us();
    let Some(TimeRange { start_us, end_us }) = options.range else { return Ok(0..duration) };
    if !(0 <= start_us && start_us < end_us && end_us <= duration) {
        bail!("The part to export must start before it ends, inside the video from 0 to {duration} µs");
    }
    if !options.captions.is_empty() || options.chapters.is_some() {
        bail!("Captions and chapters files go with the whole video, not with a part of it");
    }
    let fps = export_fps(project, options);
    if options.audio_only || fps == 0 {
        return Ok(start_us..end_us);
    }
    let first = frame_time_us(frame_count(start_us, fps), fps);
    if first >= end_us {
        bail!("The part to export is shorter than a frame");
    }
    Ok(first..end_us)
}

fn ratio(w: u32, h: u32) -> String {
    let (mut a, mut b) = (w, h);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let d = a.max(1);
    format!("{}:{}", w / d, h / d)
}

pub fn check_source_path(project: &Project, path: &Path) -> Result<()> {
    if let Ok(target) = dunce::canonicalize(path)
        && project.assets.iter().any(|a| dunce::canonicalize(&a.path).ok().as_ref() == Some(&target))
    {
        bail!("{} is used in this project. Choose another file name.", path.display());
    }
    Ok(())
}

const HELD_PATIENCE: std::time::Duration = std::time::Duration::from_secs(5);

fn destination_in_use(out: &Path) -> anyhow::Error {
    anyhow!("DESTINATION_IN_USE: {}", out.display())
}

pub(crate) fn publish(tmp: &Path, out: &Path, replace_existing: bool, cancel: &AtomicBool) -> Result<()> {
    publish_with(tmp, out, replace_existing, cancel, |from, to| std::fs::hard_link(from, to))
}

/// `link` is `hard_link`, replaceable in tests by a filesystem without hard links.
fn publish_with(
    tmp: &Path,
    out: &Path,
    replace_existing: bool,
    cancel: &AtomicBool,
    link: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("CANCELLED: export cancelled");
    }
    let cannot_write = |error: std::io::Error| anyhow!(error).context(format!("Cannot write {}", out.display()));
    if replace_existing {
        return replace(tmp, out, HELD_PATIENCE)
            .map_err(|error| if in_use(out) { destination_in_use(out) } else { cannot_write(error) });
    }
    let exists = || anyhow!("OUTPUT_EXISTS: choose a new export path");
    // Linking on the same filesystem atomically refuses an existing destination.
    match link(tmp, out) {
        Ok(()) => std::fs::remove_file(tmp).context("Removing published export temporary file")?,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Err(exists()),
        // FAT32 and exFAT, e.g. USB sticks, have no hard links. Claiming the name first still
        // never replaces a file that was there; the rename then swaps in the export.
        Err(error) => {
            log::debug!("Cannot hard link {} ({error}); publishing by rename", out.display());
            match std::fs::OpenOptions::new().write(true).create_new(true).open(out) {
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Err(exists()),
                Err(error) => return Err(cannot_write(error)),
            }
            if let Err(error) = std::fs::rename(tmp, out) {
                std::fs::remove_file(out).ok();
                return Err(cannot_write(error));
            }
        }
    }
    Ok(())
}

/// FFmpeg for the phones is built without x264.
const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// The width and height of the video `options` export, both even.
pub fn export_size(project: &Project, options: &ExportOptions) -> Result<(u32, u32)> {
    output_size(project, options, u32::MAX)
}

fn output_size(project: &Project, options: &ExportOptions, max_dimension: u32) -> Result<(u32, u32)> {
    let (w, h) = (project.canvas.width, project.canvas.height);
    if w < 2 || h < 2 {
        bail!("Canvas dimensions must be at least 2 pixels");
    }
    let short = options.resolution.or(options.delivery.map(Delivery::resolution)).unwrap_or(w.min(h));
    if !(2..=7680).contains(&short) {
        bail!("Export resolution must be between 2 and 7680");
    }
    let scale = short as f64 / w.min(h) as f64;
    let even = |v: u32| (v as f64 * scale / 2.0).round().max(1.0) * 2.0;
    let (w, h) = (even(w), even(h));
    if w > max_dimension as f64 || h > max_dimension as f64 {
        bail!("This resolution is larger than your GPU supports (max {max_dimension} px)");
    }
    Ok((w as u32, h as u32))
}

/// Start of frame `index`, rounded to the nearest microsecond like cut points made at the
/// playhead, so a clip starting on a frame is the one shown on that frame. Computed from the
/// integer index, never by accumulating rounded durations.
pub fn frame_time_us(index: u64, fps: u32) -> i64 {
    ((2 * index as i128 * 1_000_000 + fps as i128) / (2 * fps as i128)) as i64
}

/// Number of frames that start before `duration_us`.
pub(crate) fn frame_count(duration_us: i64, fps: u32) -> u64 {
    if duration_us <= 0 {
        return 0;
    }
    // frame_time_us(i) < d exactly when i < (2d - 1) * fps / 2_000_000.
    (((2 * duration_us as i128 - 1) * fps as i128 + 1_999_999) / 2_000_000) as u64
}

fn encode(
    project: &Project,
    cache_dir: &Path,
    out: &Path,
    options: &ExportOptions,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(ExportProgress),
    span: std::ops::Range<i64>,
) -> Result<Measured> {
    let delivery = options.delivery;
    let fps = export_fps(project, options);
    if fps == 0 || fps > 240 {
        bail!("Export frame rate must be between 1 and 240");
    }
    let mut renderer = Renderer::with_range(options.hdr)?;
    renderer.use_mattes(cache_dir.to_path_buf(), Pending::Fail);
    let (w, h) = output_size(project, options, renderer.max_texture_dimension())?;
    let first_frame = frame_count(span.start, fps);
    let total_frames = frame_count(span.end, fps) - first_frame;
    let first_sample = crate::audio::us_to_samples(span.start);
    let total_samples = crate::audio::us_to_samples(span.end) - first_sample;

    let vcodec = match delivery {
        _ if options.hdr => hdr_encoder().with_context(|| format!("HDR_UNAVAILABLE: {NO_HDR_ENCODER}"))?,
        _ if options.hevc => hardware_hevc_encoder().context("No hardware HEVC encoder in this FFmpeg build")?,
        // Another H.264 encoder would not promise the profile and settings the platforms expect. A phone has only its own.
        Some(delivery) if !PHONE => ff::encoder::find_by_name("libx264").ok_or_else(|| {
            anyhow!("{} needs the libx264 encoder, which this FFmpeg build does not have", delivery.label())
        })?,
        _ => ff::encoder::find_by_name("libx264")
            .or_else(|| ff::encoder::find(ff::codec::Id::H264))
            .ok_or_else(|| anyhow!("No H.264 encoder available in this FFmpeg build"))?,
    };
    let render_start = if delivery.is_some() { LOUDNESS_SHARE } else { 0.0 };
    let mut sound = match delivery {
        Some(delivery) => {
            let report = |fraction: f32| {
                progress(ExportProgress {
                    phase: ExportPhase::Loudness,
                    frame: 0,
                    total_frames,
                    fraction: fraction * LOUDNESS_SHARE,
                })
            };
            let samples = first_sample..first_sample + total_samples;
            let gain = plan_gain(project, cache_dir, samples, delivery.loudness(), cancel, report)?;
            Sound::Leveled(Box::new(Leveled::new(cache_dir, project, gain, first_sample)))
        }
        None => Sound::Leveled(Box::new(Leveled::held(cache_dir, project, first_sample))),
    };
    let mut mp4 = if options.hdr && vcodec.name() != "libx265" {
        Mp4Writer::create(out, vcodec, (w, h, fps), options.crf, &[], true)?
    } else if options.hdr {
        // x265 keeps the detail of x264 at a CRF about this much higher, in a smaller file.
        let crf = options.crf.saturating_add(HEVC_CRF_OFFSET);
        let x265 = [("preset", options.preset.as_str()), ("x265-params", "log-level=error")];
        Mp4Writer::create(out, vcodec, (w, h, fps), crf, &x265, true)?
    } else {
        let profile = if delivery.is_some() && vcodec.name() == "libx264" { ("profile", "high") } else { ("", "") };
        let x264 = [("preset", options.preset.as_str()), profile];
        Mp4Writer::create(out, vcodec, (w, h, fps), options.crf, &x264, false)?
    };
    let mut watch = Watch::new(fps, span.start, span.end - span.start);
    let render = |i| {
        let t = frame_time_us(first_frame + i, fps);
        let pixels = renderer.render_until(project, t, w, h, Wait::Exact, true, cancel)?;
        progress(ExportProgress {
            phase: ExportPhase::Rendering,
            frame: i + 1,
            total_frames,
            fraction: render_start + (1.0 - render_start) * (i + 1) as f32 / total_frames.max(1) as f32,
        });
        Ok(pixels)
    };
    let write = |i, pixels: Vec<u8>| {
        watch.frame(i, &pixels, w, h, options.hdr);
        mp4.frame(i, &pixels)?;
        let next = crate::audio::us_to_samples(frame_time_us(first_frame + i + 1, fps)) - first_sample;
        mp4.sound_until(next.min(total_samples), |pos, mix| {
            sound.fill(project, first_sample + pos, mix);
            let in_part = (total_samples - pos).clamp(0, (mix.len() / CHANNELS) as i64) as usize;
            mix[in_part * CHANNELS..].fill(0.0);
            watch.sound(pos, mix);
        })
    };
    overlap(total_frames, cancel, render, write)?;
    mp4.finish()?;
    Ok(Measured { drawn_without: renderer.effects_drawn_without().to_vec(), ..watch.finish() })
}

/// The sound alone of `span` of the timeline, mixed as it plays, in `format`. With a target loudness it is
/// levelled as a delivery preset levels a video: measured first, then through the true-peak limiter. In WAV and FLAC
/// louder than full scale is clipped, as the speakers clip it in the preview.
#[allow(clippy::too_many_arguments)]
fn write_sound(
    project: &Project,
    cache_dir: &Path,
    out: &Path,
    format: AudioFormat,
    loudness: AudioLoudness,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(ExportProgress),
    span: std::ops::Range<i64>,
) -> Result<Measured> {
    let first = crate::audio::us_to_samples(span.start);
    let total = crate::audio::us_to_samples(span.end) - first;
    let codec = format.encoder()?;
    let (render_start, mut sound) = match loudness.lufs() {
        Some(target) => {
            let report = |fraction: f32| {
                progress(ExportProgress {
                    phase: ExportPhase::Loudness,
                    frame: 0,
                    total_frames: 0,
                    fraction: fraction * SOUND_LOUDNESS_SHARE,
                })
            };
            let gain = plan_gain(project, cache_dir, first..first + total, target, cancel, report)?;
            (SOUND_LOUDNESS_SHARE, Sound::Leveled(Box::new(Leveled::new(cache_dir, project, gain, first))))
        }
        None if matches!(format, AudioFormat::M4a | AudioFormat::Mp3) => {
            (0.0, Sound::Leveled(Box::new(Leveled::held(cache_dir, project, first))))
        }
        None => (0.0, Sound::Mix(Box::new(Mixer::new(cache_dir.to_path_buf())))),
    };
    let mut octx =
        ff::format::output_as(out, format.muxer()).with_context(|| format!("Cannot create {}", out.display()))?;
    let global_header = octx.format().flags().contains(ff::format::Flags::GLOBAL_HEADER);
    let mut enc = ff::codec::context::Context::new_with_codec(codec).encoder().audio()?;
    enc.set_rate(SAMPLE_RATE as i32);
    enc.set_channel_layout(ff::ChannelLayout::STEREO);
    enc.set_format(format.sample());
    enc.set_time_base((1, SAMPLE_RATE as i32));
    match format {
        AudioFormat::M4a | AudioFormat::Mp3 => enc.set_bit_rate(LOSSY_BIT_RATE),
        // FFmpeg's FLAC encoder takes 24 bits of its 32-bit samples only when told.
        AudioFormat::Flac => unsafe { (*enc.as_mut_ptr()).bits_per_raw_sample = 24 },
        AudioFormat::Wav => {}
    }
    if global_header {
        enc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let mut enc =
        enc.open_with(ff::Dictionary::new()).with_context(|| format!("Opening the {} encoder failed", codec.name()))?;
    let index = {
        let mut st = octx.add_stream(codec)?;
        st.set_parameters(&enc);
        st.set_time_base((1, SAMPLE_RATE as i32));
        st.index()
    };
    let mut header = ff::Dictionary::new();
    match format {
        // RF64 once the file outgrows the 4 GB a WAV can say, after about four hours.
        AudioFormat::Wav => header.set("rf64", "auto"),
        AudioFormat::M4a => header.set("movflags", "+faststart"),
        AudioFormat::Flac | AudioFormat::Mp3 => {}
    }
    octx.write_header_with(header)?;
    let drain = |enc: &mut ff::encoder::Audio, octx: &mut ff::format::context::Output| -> Result<()> {
        let to = octx.stream(index).unwrap().time_base();
        let mut packet = ff::Packet::empty();
        while enc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(index);
            packet.rescale_ts((1, SAMPLE_RATE as i32), to);
            packet.write_interleaved(octx)?;
        }
        Ok(())
    };
    // The encoder's own frame size; PCM takes any.
    let step = match enc.frame_size() {
        0 => 4096,
        size => size as usize,
    };
    let mut watch = Watch::new(project.canvas.fps, span.start, span.end - span.start);
    let mut mix = vec![0f32; step * CHANNELS];
    let to_24_bits = |s: f32| ((s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32) << 8;
    let (mut pos, mut reported) = (0, 0);
    while pos < total {
        check_cancel(cancel)?;
        let frames = step.min((total - pos) as usize);
        let mix = &mut mix[..frames * CHANNELS];
        sound.fill(project, first + pos, mix);
        watch.sound(pos, mix);
        let mut frame = frame::Audio::new(format.sample(), frames, ff::ChannelLayout::STEREO);
        frame.set_rate(SAMPLE_RATE);
        let samples = mix.as_chunks::<CHANNELS>().0;
        if format.sample().is_planar() {
            for ch in 0..CHANNELS {
                for (out, sample) in frame.plane_mut::<f32>(ch).iter_mut().zip(samples) {
                    *out = sample[ch];
                }
            }
        } else {
            for (out, [l, r]) in frame.plane_mut::<(i32, i32)>(0).iter_mut().zip(samples) {
                *out = (to_24_bits(*l), to_24_bits(*r));
            }
        }
        frame.set_pts(Some(pos));
        enc.send_frame(&frame)?;
        drain(&mut enc, &mut octx)?;
        pos += frames as i64;
        if pos - reported >= MEASURE_CHUNK as i64 || pos >= total {
            reported = pos;
            progress(ExportProgress {
                phase: ExportPhase::Rendering,
                frame: 0,
                total_frames: 0,
                fraction: render_start + (1.0 - render_start) * pos as f32 / total as f32,
            });
        }
    }
    enc.send_eof()?;
    drain(&mut enc, &mut octx)?;
    octx.write_trailer()?;
    Ok(watch.finish())
}

/// Makes items `0..count` in order and hands each to `write` on another thread, so making the next one overlaps
/// writing the one before. The hand-off holds no item, so at most two exist at once. Both sides stop at `cancel`,
/// the writer before an item it has not started; the first error of either side ends both and is returned.
fn overlap<T: Send>(
    count: u64,
    cancel: &AtomicBool,
    mut make: impl FnMut(u64) -> Result<T>,
    mut write: impl FnMut(u64, T) -> Result<()> + Send,
) -> Result<()> {
    let (hand, take) = std::sync::mpsc::sync_channel(0);
    let writer_failed = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || {
            let written = (0..).zip(take).try_for_each(|(i, item)| {
                check_cancel(cancel)?;
                write(i, item)
            });
            writer_failed.store(written.is_err(), Ordering::SeqCst);
            written
        });
        let mut made_first = false;
        let made = (0..count).try_for_each(|i| {
            check_cancel(cancel)?;
            let item = make(i).inspect_err(|_| made_first = !writer_failed.load(Ordering::SeqCst))?;
            // Refused only once the writer has stopped on an error, which is the one returned.
            hand.send(item).map_err(|_| anyhow!("The export writer stopped"))
        });
        drop(hand);
        let written: Result<()> = writer.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        if made_first { made.and(written) } else { written.and(made) }
    })
}

/// The x265 CRF an HDR export uses above the x264 one of its quality.
const HEVC_CRF_OFFSET: u8 = 2;

/// The bits per pixel of each frame a phone's hardware encoder writes for the quality x264 keeps at `crf`, as hardware
/// encoders take a bit rate and no CRF. Each gave Apple's encoders at least the VMAF of x264 at the CRF of each
/// `Quality` on four 1080p clips, three of people talking and one of a slow screen.
pub fn hardware_bits_per_pixel(crf: u8, hevc: bool) -> f64 {
    let (best, balanced, smaller) = if hevc { (0.19, 0.11, 0.056) } else { (0.26, 0.15, 0.085) };
    if crf <= Quality::High.crf() {
        best
    } else if crf <= Quality::Recommended.crf() {
        balanced
    } else {
        smaller
    }
}

fn hardware_hevc_encoder() -> Option<ff::Codec> {
    init();
    ["hevc_videotoolbox", "hevc_mediacodec"].into_iter().find_map(ff::encoder::find_by_name)
}

/// Which sizes and frame rates the encoders open at, in SDR and in HDR.
type HevcOpens = Vec<(((u32, u32, u32), bool), bool)>;
static HEVC_OPENS: std::sync::Mutex<HevcOpens> = std::sync::Mutex::new(Vec::new());

/// Whether the phone's hardware HEVC encoder, VideoToolbox or MediaCodec, opens for `w` × `h` at `fps`.
pub fn hardware_hevc(size: (u32, u32, u32)) -> bool {
    hevc_opens(size, false)
}

/// Whether the encoder of an HDR export opens for `w` × `h` at `fps`.
pub fn hdr_opens(size: (u32, u32, u32)) -> bool {
    hevc_opens(size, true)
}

fn hevc_opens(size: (u32, u32, u32), hdr: bool) -> bool {
    let mut known = HEVC_OPENS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&(_, opens)) = known.iter().find(|(at, _)| *at == (size, hdr)) {
        return opens;
    }
    let codec = if hdr { hdr_encoder() } else { hardware_hevc_encoder() };
    let opens = codec.is_some_and(|codec| {
        open_video(codec, size, Quality::Recommended.crf(), &[], hdr, false)
            .inspect_err(|error| log::info!("No HEVC export at {size:?}, HDR {hdr}: {error:#}"))
            .is_ok()
    });
    known.push(((size, hdr), opens));
    opens
}

/// The context of an error the video encoder gave while opening or taking frames, so a phone export can tell it from a
/// source or disk failure and write H.264 after HEVC fails.
#[derive(Debug)]
pub struct VideoEncoderFailed;

impl std::fmt::Display for VideoEncoderFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The video encoder failed")
    }
}

/// Takes HEVC off for `w` × `h` at `fps` after an encoder that opened failed partway, so later exports and
/// estimates there use H.264.
pub fn hardware_hevc_failed(size: (u32, u32, u32)) {
    let mut known = HEVC_OPENS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    known.retain(|(at, _)| *at != (size, false));
    known.push(((size, false), false));
}

fn open_video(
    vcodec: ff::Codec,
    (w, h, fps): (u32, u32, u32),
    crf: u8,
    options: &[(&str, &str)],
    hdr: bool,
    global_header: bool,
) -> Result<ff::encoder::Video> {
    let mut venc = ff::codec::context::Context::new_with_codec(vcodec).encoder().video()?;
    let hardware = vcodec.name().ends_with("_videotoolbox") || vcodec.name().ends_with("_mediacodec");
    let (yuv, space, primaries, trc) = if hdr {
        use ff::ffi::{AVColorPrimaries::AVCOL_PRI_BT2020, AVColorTransferCharacteristic::AVCOL_TRC_ARIB_STD_B67};
        // VideoToolbox takes 10 bits only in P010.
        let yuv = if hardware { Pixel::P010LE } else { Pixel::YUV420P10LE };
        (yuv, color::Space::BT2020NCL, AVCOL_PRI_BT2020, AVCOL_TRC_ARIB_STD_B67)
    } else {
        use ff::ffi::{AVColorPrimaries::AVCOL_PRI_BT709, AVColorTransferCharacteristic::AVCOL_TRC_BT709};
        (Pixel::YUV420P, color::Space::BT709, AVCOL_PRI_BT709, AVCOL_TRC_BT709)
    };
    venc.set_width(w);
    venc.set_height(h);
    venc.set_format(yuv);
    venc.set_time_base((1, fps as i32));
    venc.set_frame_rate(Some((fps as i32, 1)));
    venc.set_colorspace(space);
    venc.set_color_range(color::Range::MPEG);
    unsafe {
        let ctx = venc.as_mut_ptr();
        (*ctx).color_primaries = primaries;
        (*ctx).color_trc = trc;
        if vcodec.id() == ff::codec::Id::HEVC && !hdr {
            (*ctx).profile = ff::ffi::AV_PROFILE_HEVC_MAIN;
        } else if hdr && hardware {
            (*ctx).profile = ff::ffi::AV_PROFILE_HEVC_MAIN_10;
        }
    }
    // For a global header FFmpeg's MediaCodec encoder encodes a frame, ends the stream and flushes, after which
    // Android's own H.264 encoder takes no more frames; MP4 takes the parameter sets from the first packet instead.
    if global_header && !vcodec.name().ends_with("_mediacodec") {
        venc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let mut vopts = ff::Dictionary::new();
    for (name, value) in options.iter().filter(|(name, _)| !name.is_empty()) {
        vopts.set(name, value);
    }
    if hardware {
        let bits = hardware_bits_per_pixel(crf, vcodec.id() == ff::codec::Id::HEVC);
        venc.set_bit_rate((f64::from(w) * f64::from(h) * f64::from(fps) * bits) as usize);
    } else {
        vopts.set("crf", &crf.to_string());
    }
    venc.open_with(vopts).with_context(|| format!("Opening the {} encoder failed", vcodec.name()))
}

/// An MP4 of H.264 or HEVC video, or 10-bit HEVC in HLG for HDR, and AAC sound at 48 kHz stereo, written a frame at a
/// time.
pub(crate) struct Mp4Writer {
    octx: ff::format::context::Output,
    venc: ff::encoder::Video,
    aenc: ff::encoder::Audio,
    vindex: usize,
    aindex: usize,
    fps: u32,
    w: u32,
    h: u32,
    to_yuv: Scaler,
    rgba: frame::Video,
    yuv: frame::Video,
    /// Frames come as 16-bit RGBA in HLG BT.2020 and go out as 10-bit HEVC.
    hdr: bool,
    aframe_size: usize,
    /// The next audio sample to write.
    audio_pos: i64,
    mix: Vec<f32>,
}

impl Mp4Writer {
    /// `options` are encoder options; an empty name is skipped. `hdr` takes 16-bit RGBA frames in HLG BT.2020 and
    /// writes them as 10-bit HEVC, which `vcodec` must be.
    pub(crate) fn create(
        out: &Path,
        vcodec: ff::Codec,
        (w, h, fps): (u32, u32, u32),
        crf: u8,
        options: &[(&str, &str)],
        hdr: bool,
    ) -> Result<Self> {
        let mut octx = ff::format::output(out).with_context(|| format!("Cannot create {}", out.display()))?;
        let global_header = octx.format().flags().contains(ff::format::Flags::GLOBAL_HEADER);
        let venc = open_video(vcodec, (w, h, fps), crf, options, hdr, global_header).context(VideoEncoderFailed)?;
        let yuv = venc.format();
        let vindex = {
            let mut st = octx.add_stream(vcodec)?;
            st.set_parameters(&venc);
            if vcodec.id() == ff::codec::Id::HEVC {
                // Apple's players and the Photos app play HEVC in MP4 only with the hvc1 sample entry.
                unsafe { (*(*st.as_mut_ptr()).codecpar).codec_tag = u32::from_le_bytes(*b"hvc1") };
            }
            st.set_time_base((1, fps as i32));
            st.index()
        };

        // The native AAC encoder; libfdk_aac is not GPL compatible.
        let acodec = ff::encoder::find_by_name("aac").ok_or_else(|| anyhow!("No AAC encoder available"))?;
        let mut aenc = ff::codec::context::Context::new_with_codec(acodec).encoder().audio()?;
        aenc.set_rate(SAMPLE_RATE as i32);
        aenc.set_channel_layout(ff::ChannelLayout::STEREO);
        aenc.set_format(ff::format::Sample::F32(ff::format::sample::Type::Planar));
        aenc.set_bit_rate(192_000);
        aenc.set_time_base((1, SAMPLE_RATE as i32));
        if global_header {
            aenc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
        }
        let aenc = aenc.open_with(ff::Dictionary::new()).context("Opening the AAC encoder failed")?;
        let aframe_size = (aenc.frame_size() as usize).max(1024);
        let aindex = {
            let mut st = octx.add_stream(acodec)?;
            st.set_parameters(&aenc);
            st.set_time_base((1, SAMPLE_RATE as i32));
            st.index()
        };

        let mut header_opts = ff::Dictionary::new();
        header_opts.set("movflags", "+faststart");
        octx.write_header_with(header_opts)?;

        Ok(Self {
            octx,
            venc,
            aenc,
            vindex,
            aindex,
            fps,
            w,
            h,
            to_yuv: to_yuv(w, h, yuv)?,
            rgba: frame::Video::new(if hdr { Pixel::RGBA64LE } else { Pixel::RGBA }, w, h),
            yuv: frame::Video::new(yuv, w, h),
            hdr,
            aframe_size,
            audio_pos: 0,
            mix: vec![0f32; aframe_size * CHANNELS],
        })
    }

    /// Frame `index`: straight RGBA, `w` × `h`, rows without padding; 16-bit little-endian for HDR.
    pub(crate) fn frame(&mut self, index: u64, pixels: &[u8]) -> Result<()> {
        let stride = self.rgba.stride(0);
        let row = self.w as usize * if self.hdr { 8 } else { 4 };
        let dst = self.rgba.data_mut(0);
        for y in 0..self.h as usize {
            dst[y * stride..y * stride + row].copy_from_slice(&pixels[y * row..(y + 1) * row]);
        }
        self.to_yuv.run(&self.rgba, &mut self.yuv).context("Converting the frame to YUV failed")?;
        self.yuv.set_pts(Some(index as i64));
        self.venc.send_frame(&self.yuv).context(VideoEncoderFailed)?;
        self.drain_video()
    }

    /// Writes sound up to sample `until` in whole AAC frames; `fill` mixes the frame starting at a sample, each
    /// call continuing where the last ended.
    pub(crate) fn sound_until(&mut self, until: i64, mut fill: impl FnMut(i64, &mut [f32])) -> Result<()> {
        while self.audio_pos < until {
            fill(self.audio_pos, &mut self.mix);
            encode_audio(&mut self.aenc, self.audio_pos, &self.mix, self.aframe_size)?;
            self.audio_pos += self.aframe_size as i64;
            self.drain_audio()?;
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        self.venc.send_eof().context(VideoEncoderFailed)?;
        self.drain_video()?;
        self.aenc.send_eof()?;
        self.drain_audio()?;
        self.octx.write_trailer()?;
        Ok(())
    }

    fn drain_video(&mut self) -> Result<()> {
        let to = self.octx.stream(self.vindex).unwrap().time_base();
        let mut packet = ff::Packet::empty();
        while self.venc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.vindex);
            packet.set_duration(1);
            packet.rescale_ts((1, self.fps as i32), to);
            packet.write_interleaved(&mut self.octx)?;
        }
        Ok(())
    }

    fn drain_audio(&mut self) -> Result<()> {
        let to = self.octx.stream(self.aindex).unwrap().time_base();
        let mut packet = ff::Packet::empty();
        while self.aenc.receive_packet(&mut packet).is_ok() {
            packet.set_stream(self.aindex);
            packet.rescale_ts((1, SAMPLE_RATE as i32), to);
            packet.write_interleaved(&mut self.octx)?;
        }
        Ok(())
    }
}

/// From the renderer's RGBA to `yuv`: 8 bits in BT.709, 10 bits from 16-bit RGBA in BT.2020.
fn to_yuv(w: u32, h: u32, yuv: Pixel) -> Result<Scaler> {
    let (rgba, matrix) = match yuv {
        Pixel::YUV420P => (Pixel::RGBA, ff::ffi::SWS_CS_ITU709),
        _ => (Pixel::RGBA64LE, ff::ffi::SWS_CS_BT2020),
    };
    let colorspace = [(ff::ffi::SWS_CS_DEFAULT, true), (matrix, false)];
    Scaler::new((rgba, w, h), (yuv, w, h), scaling::Flags::BICUBIC, colorspace)
}

/// Ceiling in dBTP the limiter holds the levelled mix under. The AAC encoder adds peaks of its
/// own: decoded files measured 0.2 to 0.4 dB over the ceiling for speech, 0.8 dB for music and
/// up to 1.6 dB for limited bursts of broadband noise such as claps (qa_export
/// `reels_true_peak_survives_aac_on_hard_material`), so -3 keeps all of them under -1 dBTP.
pub(crate) const LIMITER_CEILING_DB: f64 = -3.0;
/// Ceiling in dBTP of an export that keeps the project's levels: only peaks a lossy encoder would lift over full scale
/// are held, such as those of a recording that is overdriven already.
const KEPT_CEILING_DB: f64 = -1.0;
/// The most a quiet timeline is raised, so near silence never turns into loud noise.
const MAX_GAIN_DB: f64 = 24.0;
/// Close enough to the target to stop measuring; AAC moves the level by about as much.
const TOLERANCE_LU: f64 = 0.1;
/// The most the limiter may move the tracks of the mix against each other, such as speech and the music between it. A
/// mix whose loudest track has no room up to the target stays under it: more gain would only bring the rest up to it.
/// Nobody hears 1 dB.
const BALANCE_LU: f64 = 1.0;
/// Levelled passes at most after the first measurement. Speech lands in one or two; sound
/// whose loudness sits in the peaks the limiter holds takes more.
const LEVELLING_PASSES: usize = 6;
/// Part of the progress bar the loudness passes take before rendering starts: they took 1 % of
/// a 47 s Reels export in a release build and 4 % in a debug one.
const LOUDNESS_SHARE: f32 = 0.05;
/// Part of the progress bar the loudness passes take in an export of the sound alone, which writes as fast as it
/// mixes, as each pass does.
const SOUND_LOUDNESS_SHARE: f32 = 0.5;
/// Audio between cancellation checks in the loudness passes, in frames (one second).
const MEASURE_CHUNK: usize = SAMPLE_RATE as usize;

/// The sound that goes into the file: the project mix as it plays for a lossless file, else that mix through the
/// true-peak limiter, for a delivery preset at the planned gain.
enum Sound {
    Mix(Box<Mixer>),
    Leveled(Box<Leveled>),
}

impl Sound {
    /// `pos` must continue where the previous call ended.
    fn fill(&mut self, project: &Project, pos: i64, out: &mut [f32]) {
        match self {
            Self::Mix(mixer) => mixer.mix(project, pos, out),
            Self::Leveled(leveled) => {
                debug_assert_eq!(pos, leveled.read - Limiter::latency() as i64);
                leveled.fill(project, out)
            }
        }
    }
}

/// The timeline mix at a fixed gain through the true-peak limiter, frame for frame in step with
/// the timeline: the limiter's look-ahead is read before the first frame comes out.
struct Leveled {
    mixer: Mixer,
    gain: f32,
    limiter: Limiter,
    /// Timeline frame the mixer reads next.
    read: i64,
    input: Vec<f32>,
}

impl Leveled {
    /// Starting at timeline frame `from`.
    fn new(cache_dir: &Path, project: &Project, gain_db: f64, from: i64) -> Self {
        Self::under(LIMITER_CEILING_DB, cache_dir, project, gain_db, from)
    }

    /// The project's own levels, with only their peaks held.
    fn held(cache_dir: &Path, project: &Project, from: i64) -> Self {
        Self::under(KEPT_CEILING_DB, cache_dir, project, 0.0, from)
    }

    fn under(ceiling_db: f64, cache_dir: &Path, project: &Project, gain_db: f64, from: i64) -> Self {
        let mut leveled = Self {
            mixer: Mixer::new(cache_dir.to_path_buf()),
            gain: db_to_gain(gain_db),
            limiter: Limiter::new(db_to_gain(ceiling_db)),
            read: from,
            input: vec![0.0; Limiter::latency() * CHANNELS],
        };
        leveled.mixer.mix_unclipped(project, from, &mut leveled.input);
        leveled.read = from + Limiter::latency() as i64;
        for frame in leveled.input.as_chunks::<CHANNELS>().0 {
            let early = leveled.limiter.push(std::array::from_fn(|c| frame[c] * leveled.gain));
            debug_assert!(early.is_none());
        }
        leveled
    }

    /// The next `out.len() / CHANNELS` frames of the timeline.
    fn fill(&mut self, project: &Project, out: &mut [f32]) {
        self.input.resize(out.len(), 0.0);
        self.mixer.mix_unclipped(project, self.read, &mut self.input);
        self.read += (out.len() / CHANNELS) as i64;
        for (out, frame) in out.as_chunks_mut::<CHANNELS>().0.iter_mut().zip(self.input.as_chunks::<CHANNELS>().0) {
            let gain = self.gain;
            let leveled = self.limiter.push(std::array::from_fn(|c| frame[c] * gain));
            out.copy_from_slice(&leveled.expect("the look-ahead is read first"));
        }
    }
}

/// Loudness of the timeline frames `samples` and of their blocks, read in one-second chunks from `fill`.
fn measure(
    samples: std::ops::Range<i64>,
    cancel: &AtomicBool,
    mut fill: impl FnMut(i64, &mut [f32]),
    mut report: impl FnMut(f32),
) -> Result<(crate::loudness::Loudness, Vec<f64>)> {
    let mut meter = Meter::new();
    let mut chunk = vec![0f32; MEASURE_CHUNK * CHANNELS];
    let total = samples.end - samples.start;
    let mut pos = samples.start;
    while pos < samples.end {
        check_cancel(cancel)?;
        let frames = MEASURE_CHUNK.min((samples.end - pos) as usize);
        let chunk = &mut chunk[..frames * CHANNELS];
        fill(pos, chunk);
        meter.push(chunk);
        pos += frames as i64;
        report((pos - samples.start) as f32 / total as f32);
    }
    Ok(meter.finish_with_blocks())
}

/// The blocks of each track that sounds in the timeline frames `samples`, by itself as it plays in the mix; none for a
/// single track, whose levels are no balance anybody set, so the limiter may even them out.
fn tracks_alone(
    project: &Project,
    cache_dir: &Path,
    samples: &std::ops::Range<i64>,
    cancel: &AtomicBool,
) -> Result<Vec<Vec<f64>>> {
    let heard: std::collections::HashSet<&str> = heard_clips(project).map(|clip| clip.id.as_str()).collect();
    let sounds = |track: &Track| track.clips.iter().any(|clip| heard.contains(clip.id.as_str()));
    let places: Vec<usize> = (0..project.tracks.len()).filter(|&place| sounds(&project.tracks[place])).collect();
    if places.len() < 2 {
        return Ok(Vec::new());
    }
    let mut mixer = Mixer::new(cache_dir.to_path_buf());
    places
        .into_iter()
        .map(|place| {
            mixer.only = Some(place);
            Ok(measure(samples.clone(), cancel, |pos, out| mixer.mix(project, pos, out), |_| {})?.1)
        })
        .collect()
}

/// A gain tried for the mix, and how far under the target loudness and the balance's limit it left it.
struct Pass {
    gain: f64,
    loudness: f64,
    balance: f64,
}

/// Gain in dB that brings the timeline frames `samples` to `target` LUFS once the limiter has held its peaks, or as near
/// as it gets without changing the balance of the mix by more than `BALANCE_LU`, from audio-only passes: the mix as it
/// plays, then the levelled mix until it lands there. Silence stays silence: with nothing above the -70 LUFS gate
/// there is no gain.
fn plan_gain(
    project: &Project,
    cache_dir: &Path,
    samples: std::ops::Range<i64>,
    target: f64,
    cancel: &AtomicBool,
    mut report: impl FnMut(f32),
) -> Result<f64> {
    let passes = (1 + LEVELLING_PASSES) as f32;
    let mut mixer = Mixer::new(cache_dir.to_path_buf());
    let (source, blocks) =
        measure(samples.clone(), cancel, |pos, out| mixer.mix(project, pos, out), |f| report(f / passes))?;
    let Some(lufs) = source.integrated else {
        log::info!("Loudness: nothing above -70 LUFS, exported as it is");
        return Ok(0.0);
    };
    let mut gain = (target - lufs).min(MAX_GAIN_DB);
    log::info!("Loudness: timeline {lufs:.2} LUFS, {:.2} dBTP; gain {gain:+.2} dB", source.true_peak_db());
    if source.true_peak_db() + gain <= LIMITER_CEILING_DB {
        // The limiter has nothing to hold, so the gain lands exactly.
        return Ok(gain);
    }
    // The limiter takes away part of every step up, more the harder it works, and more of the loud passages. The
    // loudness still only grows with the gain, and so does the change of the balance, so the passes close in on the
    // most gain both have room for from both sides. The limiter holds nothing yet at the gain that takes the peaks to
    // its ceiling.
    let tracks = tracks_alone(project, cache_dir, &samples, cancel)?;
    let free = LIMITER_CEILING_DB - source.true_peak_db();
    let mut tried = vec![Pass { gain: free, loudness: target - lufs - free, balance: BALANCE_LU }];
    let mut best = gain;
    for pass in 1..=LEVELLING_PASSES {
        let mut leveled = Leveled::new(cache_dir, project, gain, samples.start);
        let at = pass as f32;
        let (result, held) =
            measure(samples.clone(), cancel, |_, out| leveled.fill(project, out), |f| report((at + f) / passes))?;
        let Some(got) = result.integrated else { break };
        let balance = BALANCE_LU - balance_change(&blocks, &held, gain, &tracks);
        log::info!(
            "Loudness pass {pass}: gain {gain:+.2} dB gives {got:.2} LUFS, {:.2} dBTP, balance {:.2} LU off",
            result.true_peak_db(),
            BALANCE_LU - balance
        );
        let previous = tried.len() - 1;
        tried.push(Pass { gain, loudness: target - got, balance });
        // The balance counts only once a pass changed it too much; until then the loudness leads.
        let unbalanced = tried.iter().any(|pass| pass.balance < 0.0);
        let room = |pass: &Pass| if unbalanced { pass.loudness.min(pass.balance) } else { pass.loudness };
        let closest = tried[1..].iter().min_by(|a, b| room(a).abs().total_cmp(&room(b).abs()));
        best = closest.map_or(gain, |pass| pass.gain);
        let left = room(&tried[previous + 1]);
        if left.abs() <= TOLERANCE_LU || (left > 0.0 && gain >= MAX_GAIN_DB) {
            break;
        }
        let nearest = |over: bool| {
            let side = tried.iter().filter(|pass| (room(pass) <= 0.0) == over);
            side.min_by(|a, b| room(a).abs().total_cmp(&room(b).abs()))
        };
        let last = &tried[previous];
        let slope = if (gain - last.gain).abs() > 1e-6 && room(last) != left {
            ((room(last) - left) / (gain - last.gain)).clamp(0.1, 1.0)
        } else {
            1.0
        };
        let mut next = gain + left / slope;
        if let (Some(under), Some(over)) = (nearest(false), nearest(true))
            && !(under.gain < next && next < over.gain)
        {
            next = under.gain + room(under) * (over.gain - under.gain) / (room(under) - room(over));
        }
        gain = next.min(MAX_GAIN_DB);
    }
    Ok(best)
}

fn encode_audio(enc: &mut ff::encoder::Audio, pos: i64, mix: &[f32], frame_size: usize) -> Result<()> {
    let mut f = frame::Audio::new(
        ff::format::Sample::F32(ff::format::sample::Type::Planar),
        frame_size,
        ff::ChannelLayout::STEREO,
    );
    f.set_rate(SAMPLE_RATE);
    for ch in 0..CHANNELS {
        let plane = f.plane_mut::<f32>(ch);
        for (n, s) in plane.iter_mut().enumerate().take(frame_size) {
            *s = mix[n * CHANNELS + ch];
        }
    }
    f.set_pts(Some(pos));
    enc.send_frame(&f)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_removes_parts_left_long_ago_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("nuzky-parts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = std::time::SystemTime::now() - PART_ABANDONED - std::time::Duration::from_secs(60);
        for (name, age) in [(".nuzky-part-a.mp4", Some(old)), (".nuzky-part-b.mp4", None), ("holiday.mp4", Some(old))] {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            if let Some(age) = age {
                file.set_modified(age).unwrap();
            }
        }
        remove_abandoned_parts(&dir.join("new.mp4"));
        check_writable(&dir.join("new.mp4"), false).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|file| file.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, [".nuzky-part-b.mp4", "holiday.mp4"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hardware_bit_rates_grow_with_the_quality_and_hevc_takes_fewer() {
        let rates = |hevc| {
            [Quality::Small, Quality::Recommended, Quality::High].map(|q| hardware_bits_per_pixel(q.crf(), hevc))
        };
        for hevc in [false, true] {
            let [smaller, balanced, best] = rates(hevc);
            assert!(smaller < balanced && balanced < best, "hevc {hevc}: {smaller} {balanced} {best}");
        }
        for (hevc, h264) in rates(true).into_iter().zip(rates(false)) {
            assert!(hevc < h264, "HEVC {hevc} against H.264 {h264}");
        }
    }

    #[test]
    fn a_video_encoder_error_stays_recognisable_under_later_context() {
        init();
        let Some(codec) = ff::encoder::find_by_name("libx264").or_else(|| ff::encoder::find(ff::codec::Id::H264))
        else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("nuzky-encoder-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut mp4 =
            Mp4Writer::create(&dir.join("out.mp4"), codec, (64, 64, 30), Quality::Recommended.crf(), &[], false)
                .unwrap();
        mp4.venc.send_eof().unwrap();
        let error = mp4.frame(0, &[0; 64 * 64 * 4]).unwrap_err().context("Exporting failed");
        assert!(error.downcast_ref::<VideoEncoderFailed>().is_some(), "{error:#}");
        drop(mp4);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The encoder of an iPhone, which takes 10 bits in another layout than libx265.
    #[test]
    fn videotoolbox_writes_hdr_in_ten_bits() {
        init();
        let Some(codec) = ff::encoder::find_by_name("hevc_videotoolbox") else { return };
        let dir = std::env::temp_dir().join(format!("nuzky-hdr-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.mp4");
        let mut mp4 = Mp4Writer::create(&out, codec, (640, 360, 30), Quality::Recommended.crf(), &[], true)
            .expect("the encoder opens");
        let white = [u16::MAX.to_le_bytes(); 4].concat().repeat(640 * 360);
        (0..3).for_each(|i| mp4.frame(i, &white).unwrap());
        mp4.finish().unwrap();
        assert!(crate::media::is_hdr(&out).unwrap());
        let mut input = crate::media::open_input(&out).unwrap();
        let mut decoder = ff::codec::context::Context::from_parameters(input.stream(0).unwrap().parameters())
            .unwrap()
            .decoder()
            .video()
            .unwrap();
        let mut frame = frame::Video::empty();
        let mut shown = false;
        for (_, packet) in input.packets().filter(|(stream, _)| stream.index() == 0) {
            decoder.send_packet(&packet).unwrap();
            shown |= decoder.receive_frame(&mut frame).is_ok();
        }
        decoder.send_eof().unwrap();
        if !shown {
            decoder.receive_frame(&mut frame).unwrap();
        }
        assert_eq!(frame.format(), Pixel::YUV420P10LE);
        let luma = u16::from_le_bytes([frame.data(0)[0], frame.data(0)[1]]);
        assert!((932..=948).contains(&luma), "white is 940 in 10 bits, not {luma}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn publish_refuses_late_collision_unless_replace_was_confirmed() {
        let dir = std::env::temp_dir().join(format!("nuzky-publish-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join("rendered.mp4");
        let out = dir.join("out.mp4");
        let cancel = AtomicBool::new(false);
        std::fs::write(&tmp, b"rendered").unwrap();
        std::fs::write(&out, b"appeared during rendering").unwrap();
        assert!(!ExportOptions::default().replace_existing);
        assert!(publish(&tmp, &out, false, &cancel).unwrap_err().to_string().contains("OUTPUT_EXISTS"));
        assert_eq!(std::fs::read(&out).unwrap(), b"appeared during rendering");
        assert!(tmp.exists());
        publish(&tmp, &out, true, &cancel).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"rendered");
        assert!(!tmp.exists());
        std::fs::remove_file(&out).unwrap();
        std::fs::write(&tmp, b"new render").unwrap();
        publish(&tmp, &out, false, &cancel).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"new render");
        assert!(!tmp.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn publish_without_hard_links_claims_the_name_and_never_replaces() {
        // EPERM, what Linux returns for a hard link on FAT32 and exFAT.
        let no_links = |_: &Path, _: &Path| Err(std::io::Error::from_raw_os_error(1));
        let dir = std::env::temp_dir().join(format!("nuzky-publish-fat-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join("rendered.mp4");
        let out = dir.join("out.mp4");
        let cancel = AtomicBool::new(false);
        std::fs::write(&tmp, b"rendered").unwrap();
        std::fs::write(&out, b"appeared during rendering").unwrap();
        let error = publish_with(&tmp, &out, false, &cancel, no_links).unwrap_err();
        assert!(error.to_string().contains("OUTPUT_EXISTS"), "{error:#}");
        assert_eq!(std::fs::read(&out).unwrap(), b"appeared during rendering");
        assert!(tmp.exists());
        std::fs::remove_file(&out).unwrap();
        publish_with(&tmp, &out, false, &cancel, no_links).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"rendered");
        assert!(!tmp.exists());
        // A failed rename leaves neither the claimed name nor a partial file behind.
        let other = dir.join("other.mp4");
        assert!(publish_with(&tmp, &other, false, &cancel, no_links).is_err());
        assert!(!other.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn publish_honors_cancel_after_rendering_in_both_modes() {
        let dir = std::env::temp_dir().join(format!("nuzky-cancel-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join("rendered.mp4");
        let out = dir.join("out.mp4");
        std::fs::write(&tmp, b"finished render").unwrap();
        let cancel = AtomicBool::new(false);
        cancel.store(true, Ordering::Relaxed);
        for replace in [false, true] {
            assert!(publish(&tmp, &out, replace, &cancel).unwrap_err().to_string().contains("cancelled"));
            assert!(!out.exists());
            std::fs::write(&out, b"original").unwrap();
            assert!(publish(&tmp, &out, replace, &cancel).is_err());
            assert_eq!(std::fs::read(&out).unwrap(), b"original");
            std::fs::remove_file(&out).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn yuv_on_several_threads_is_the_one_pass_conversion() {
        init();
        let (w, h) = (1920, 1080);
        let mut rgba = frame::Video::new(Pixel::RGBA, w, h);
        let stride = rgba.stride(0);
        // Noise, so a band edge that filtered or rounded chroma differently would show.
        let mut seed = 1u32;
        for row in rgba.data_mut(0).chunks_mut(stride) {
            for byte in &mut row[..w as usize * 4] {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                *byte = seed as u8;
            }
        }
        let mut one_pass =
            scaling::Context::get(Pixel::RGBA, w, h, Pixel::YUV420P, w, h, scaling::Flags::BICUBIC).unwrap();
        crate::media::set_sws_colorspace(&mut one_pass, ff::ffi::SWS_CS_DEFAULT, true, ff::ffi::SWS_CS_ITU709, false);
        let mut expected = frame::Video::new(Pixel::YUV420P, w, h);
        one_pass.run(&rgba, &mut expected).unwrap();

        let mut to_yuv = to_yuv(w, h, Pixel::YUV420P).unwrap();
        // A machine with one core converts on one thread; the pixels must match either way.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        assert!(to_yuv.threads() > 1 || cores == 1, "the conversion runs on {} thread", to_yuv.threads());
        let mut got = frame::Video::new(Pixel::YUV420P, w, h);
        to_yuv.run(&rgba, &mut got).unwrap();
        for plane in 0..3 {
            let width = got.plane_width(plane) as usize;
            let row = |f: &frame::Video, y: usize| f.data(plane)[y * f.stride(plane)..][..width].to_vec();
            let differ = (0..got.plane_height(plane) as usize).filter(|&y| row(&got, y) != row(&expected, y)).count();
            assert_eq!(differ, 0, "{differ} rows of plane {plane} differ");
        }
    }

    #[test]
    fn overlap_writes_in_order_and_stops_at_cancel_or_either_sides_error() {
        let cancel = AtomicBool::new(false);
        let mut written = Vec::new();
        overlap(
            5,
            &cancel,
            |i| Ok(i * 10),
            |i, item| {
                written.push((i, item));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(written, [(0, 0), (1, 10), (2, 20), (3, 30), (4, 40)]);

        // Cancelled while item 4 waits to be handed over: the writer must not write it.
        let mut written = Vec::new();
        let error = overlap(10, &cancel, Ok, |i, _| {
            written.push(i);
            if i == 3 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                cancel.store(true, Ordering::Relaxed);
            }
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().starts_with("CANCELLED"), "{error:#}");
        assert_eq!(written, [0, 1, 2, 3]);

        cancel.store(false, Ordering::Relaxed);
        let error = overlap(10, &cancel, Ok, |i, _| if i == 2 { bail!("disk full") } else { Ok(()) }).unwrap_err();
        assert_eq!(error.to_string(), "disk full");
        let error = overlap(10, &cancel, |i| if i == 2 { bail!("decoding failed") } else { Ok(i) }, |_, _| Ok(()));
        assert_eq!(error.unwrap_err().to_string(), "decoding failed");
        // Making fails while the writer is busy with the frame before; the writer failing after it does not hide it.
        let error = overlap(
            10,
            &cancel,
            |i| if i == 2 { bail!("decoding failed") } else { Ok(i) },
            |i, _| {
                if i == 1 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    bail!("disk full");
                }
                Ok(())
            },
        );
        assert_eq!(error.unwrap_err().to_string(), "decoding failed");
    }

    #[test]
    fn frames_start_on_the_rounded_times_cuts_are_made_at() {
        // The playhead snaps to round(134 / 30 s) = 4_466_667 µs; the frame must not be 4_466_666.
        assert_eq!(frame_time_us(134, 30), 4_466_667);
        assert_eq!(frame_time_us(1, 30), 33_333);
        assert_eq!(frame_time_us(30, 30), 1_000_000);
        assert_eq!(frame_time_us(1, 24), 41_667);
    }

    #[test]
    fn frame_count_covers_frames_that_start_before_the_end() {
        assert_eq!(frame_count(0, 30), 0);
        assert_eq!(frame_count(1, 30), 1);
        assert_eq!(frame_count(91_900_000, 30), 2757);
        // A timeline ending on a rounded-up frame time has no frame at the end itself.
        assert_eq!(frame_count(4_466_667, 30), 134);
        assert_eq!(frame_count(4_466_668, 30), 135);
        for d in [1, 33_333, 33_334, 1_000_000, 4_466_666, 4_466_667, 91_900_000] {
            let n = frame_count(d, 30);
            assert!(frame_time_us(n - 1, 30) < d && frame_time_us(n, 30) >= d, "{d}");
        }
    }

    #[test]
    fn oversized_portrait_export_returns_error() {
        let project = Project::new("oversized");
        let options = ExportOptions { resolution: Some(7680), ..ExportOptions::default() };
        let result = output_size(&project, &options, 8192);
        assert!(result.is_err(), "7680 x 13654 exceeds the 8192 px device limit");
        assert_eq!(result.unwrap_err().to_string(), "This resolution is larger than your GPU supports (max 8192 px)");
    }

    #[test]
    fn output_resolution_keeps_aspect_and_even_dimensions() {
        let mut project = Project::new("size");
        let options = ExportOptions { resolution: Some(720), ..ExportOptions::default() };
        assert_eq!(output_size(&project, &options, 8192).unwrap(), (720, 1280));
        project.canvas.width = 1920;
        project.canvas.height = 1080;
        assert_eq!(output_size(&project, &options, 8192).unwrap(), (1280, 720));
        project.canvas.width = 1001;
        project.canvas.height = 777;
        let (w, h) = output_size(&project, &options, 8192).unwrap();
        assert_eq!((w % 2, h % 2, h), (0, 0, 720));
        assert!((w as f64 / h as f64 - 1001.0 / 777.0).abs() < 0.002);
    }
}
