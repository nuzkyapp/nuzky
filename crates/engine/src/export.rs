//! Video export: the preview renderer at canvas resolution into MP4 (H.264, HEVC or AV1 with AAC, or for HDR 10-bit HEVC
//! in HLG) or MOV (ProRes with PCM). A delivery preset fixes the size a platform expects and levels the sound to its
//! loudness. The sound alone goes out as WAV.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result, anyhow, bail, ensure};
use ff::software::scaling;
use ff::util::{format::Pixel, frame};
use ffmpeg_next as ff;

use crate::audio::{Chain, Mixer, Mixers, chains, has_audio};
use crate::check::{Measured, Watch};
use crate::edit::TimeRange;
use crate::encoder::{Encoder, Rate, Video, is_hardware};
pub use crate::encoder::{EncoderChoice, FormatOffer, Target, VideoCodec, VideoEncoderFailed, hardware_bits_per_pixel};
use crate::loudness::{Limiter, Meter, balance_change, db_to_gain};
use crate::media::{Scaler, init};
use crate::model::{AssetKind, CHANNELS, Clip, ClipContent, Project, SAMPLE_RATE, Track, TrackKind};
use crate::planes::Layout;
use crate::render::{Pending, Renderer};
use crate::replace::{in_use, remove, replace};
use crate::retime::NEAR_US;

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
/// H.264 High unless another codec is asked for, or 10-bit HEVC for HDR, and 48 kHz stereo with the sound levelled to
/// its loudness.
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
    /// The format of the video; HDR is always HEVC. Another one than H.264 takes only the size, the frame rate and the
    /// loudness of a delivery preset.
    pub codec: VideoCodec,
    pub encoder: EncoderChoice,
    /// Bits per second of the picture on average, in place of the quality; not with ProRes, which sets its own.
    pub bitrate: Option<u32>,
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
            codec: VideoCodec::H264,
            encoder: EncoderChoice::Auto,
            bitrate: None,
            audio_only: false,
            audio_loudness: AudioLoudness::Project,
            range: None,
        }
    }
}

impl ExportOptions {
    /// The format the video goes out in.
    pub fn video_codec(&self) -> VideoCodec {
        if self.hdr { VideoCodec::Hevc } else { self.codec }
    }

    /// The video these options make of `project`, for its encoder.
    pub fn target(&self, project: &Project) -> Result<Target> {
        let (w, h) = export_size(project, self)?;
        Ok(Target { codec: self.video_codec(), hdr: self.hdr, size: (w, h, export_fps(project, self)) })
    }
}

/// The least and the most bits per second a video may be asked for.
pub const BITRATES: std::ops::RangeInclusive<u32> = 100_000..=500_000_000;
/// The most SVT-AV1 opens with.
const AV1_BITRATE: u32 = 100_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportPhase {
    /// The passes that measure and level the sound, for a delivery preset or a loudness of the sound alone.
    Loudness,
    Rendering,
    /// Rendering from the start again after the hardware encoder failed.
    RenderingAgain,
}

impl ExportPhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Loudness => "Measuring loudness",
            Self::Rendering => "Rendering",
            Self::RenderingAgain => "Hardware encoder failed, rendering again",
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
    check_extension(out, options)?;
    let sound = sound_format(out, options)?;
    let empty = project.empty_shots().iter().filter(|c| c.start_us < span.end && c.end_us() > span.start).count();
    if sound.is_none() && empty > 0 {
        let shots = if empty == 1 { "1 shot is".to_owned() } else { format!("{empty} shots are") };
        bail!("EMPTY_SHOTS: {shots} still empty. Put your footage in, or delete them.");
    }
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
        write_beside(out, format.ext(), options.replace_existing, cancel, |tmp| {
            write_sound(project, cache_dir, tmp, format, options.audio_loudness, cancel, &mut progress, span)
        })?
    } else {
        // A clip with a background needs its person outlines made first (`nuzky_vision::matte::prepare`).
        crate::matte::check(cache_dir, &waited_for(project, options)?)?;
        write_beside(out, options.video_codec().ext(), options.replace_existing, cancel, |tmp| {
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

/// The project as an export with `options` waits for it: a part of the timeline needs the enhanced copies of only the clips
/// it shows, as each takes far longer to make than it plays.
pub fn waited_for(project: &Project, options: &ExportOptions) -> Result<Project> {
    if options.range.is_none() {
        return Ok(project.clone());
    }
    let (span, fps) = (span(project, options)?, export_fps(project, options).max(1));
    let first = frame_count(span.start, fps);
    let last = frame_count(span.end, fps).max(first + 1) - 1;
    let [from, to] = [first, last].map(|frame| crate::render::settled(project, frame_time_us(frame, fps)));
    Ok(crate::enhance::within(project, from, to))
}

/// A finished export and how it was written.
pub struct Exported {
    pub measured: Measured,
    /// The options the file went out with: `encoder` says which kind wrote it, `codec` H.264 where nothing else could.
    pub options: ExportOptions,
    /// What was asked for and did not work out, as a sentence for the user.
    pub note: Option<String>,
}

/// `export` that does not end with a hardware encoder: one that fails partway is not used again and the video is written
/// by the software encoder of its format, or in H.264 where there is none, as on a phone. An encoder the system took away
/// while drawing was held (`hold`) starts again.
pub fn export_again(
    project: &Project,
    cache_dir: &Path,
    out: &Path,
    mut options: ExportOptions,
    cancel: &AtomicBool,
    mut progress: impl FnMut(ExportProgress),
) -> Result<Exported> {
    let mut again = false;
    let mut render = |options: &ExportOptions, again: bool| {
        crate::hold::again_after_hold(cancel, || {
            export(project, cache_dir, out, options, cancel, |p| {
                let phase =
                    if again && p.phase == ExportPhase::Rendering { ExportPhase::RenderingAgain } else { p.phase };
                progress(ExportProgress { phase, ..p })
            })
        })
    };
    if options.audio_only {
        return Ok(Exported { measured: render(&options, false)?, options, note: None });
    }
    let mut note = None;
    loop {
        let target = options.target(project)?;
        let codec = target.encoder(options.encoder).ok_or_else(|| Video::missing(&target))?;
        let hardware = is_hardware(&codec);
        if options.encoder == EncoderChoice::Hardware && !hardware {
            let label = target.codec.label();
            note = Some(format!(
                "This computer has no hardware {label} encoder that works at this size, so the video was encoded in software."
            ));
        }
        let error = match render(&options, again) {
            Ok(measured) => {
                options.encoder = if hardware { EncoderChoice::Hardware } else { EncoderChoice::Software };
                return Ok(Exported { measured, options, note });
            }
            Err(error) => error,
        };
        let in_mp4 = !options.hdr && matches!(options.codec, VideoCodec::Hevc | VideoCodec::Av1);
        if !hardware
            || error.downcast_ref::<VideoEncoderFailed>().is_none()
            || !(target.codec.software().is_some() || in_mp4)
        {
            return Err(error);
        }
        log::warn!("The {} encoder failed partway: {error:#}", codec.name());
        target.failed(codec);
        again = true;
        note = Some(if target.codec.software().is_some() {
            options.encoder = EncoderChoice::Software;
            "The hardware encoder failed, so the video was encoded in software. It is complete.".into()
        } else {
            options.encoder = EncoderChoice::Auto;
            let label = std::mem::take(&mut options.codec).label();
            format!(
                "The hardware encoder failed, so the video was written in H.264 instead of {label}. It is complete."
            )
        });
    }
}

/// Refuses a path another format's files end with: editors open ProRes only as MOV.
pub fn check_extension(out: &Path, options: &ExportOptions) -> Result<()> {
    let codec = options.video_codec();
    if options.audio_only
        || !codec.is_prores()
        || out.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(codec.ext()))
    {
        return Ok(());
    }
    bail!("{} is saved as .{}; end the file name with it", codec.label(), codec.ext())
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

/// Writes `out` through a temporary `.nuzky-part-*` file beside it with the extension `ext`, so rename stays on the same
/// filesystem and nothing half written ever has its name.
pub(crate) fn write_beside<T>(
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
    write_beside(out, "txt", replace_existing, &AtomicBool::new(false), |tmp| {
        std::fs::write(tmp, text).with_context(|| format!("Cannot write {}", tmp.display()))
    })
}

pub(crate) fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("CANCELLED: export cancelled");
    }
    Ok(())
}

/// Refuses a delivery preset the project cannot meet, HDR without HDR footage or its encoder, and a format nothing here
/// writes, before any work starts.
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
        if !matches!(options.codec, VideoCodec::H264 | VideoCodec::Hevc) {
            bail!("HDR goes out as HEVC; leave the codec out or set it to hevc");
        }
        if let Some(why) = hdr_unavailable(project) {
            bail!("HDR_UNAVAILABLE: {why} Export in SDR.");
        }
    }
    if let Some(bitrate) = options.bitrate {
        if options.codec.is_prores() {
            bail!("ProRes sets its own bit rate; leave the bit rate out");
        }
        let most = if options.video_codec() == VideoCodec::Av1 { AV1_BITRATE } else { *BITRATES.end() };
        if !(*BITRATES.start()..=most).contains(&bitrate) {
            let label = options.video_codec().label();
            bail!("The bit rate of {label} goes from {} to {} Mbps", *BITRATES.start() as f64 / 1e6, most / 1_000_000);
        }
    }
    if options.video_codec() != VideoCodec::H264 && !options.hdr {
        let target = options.target(project)?;
        if target.encoder(options.encoder).is_none() {
            return Err(Video::missing(&target));
        }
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

/// Whether an encoder writes HDR here: libx265, or without it Apple's own, as on an iPhone. Not every Android phone has
/// one that takes 10 bits, so there it must open. Phones and platforms play 10-bit HEVC in HLG as HDR.
fn writes_hdr() -> bool {
    if cfg!(target_os = "android") {
        return hdr_opens((1280, 720, 30));
    }
    init();
    ["libx265", "hevc_videotoolbox"].into_iter().any(|name| ff::encoder::find_by_name(name).is_some())
}

const NO_HDR_ENCODER: &str = if cfg!(target_os = "android") {
    "This phone's video encoder can't write HDR."
} else {
    "This copy of FFmpeg has no libx265 encoder, which HDR export needs."
};

/// Why this video cannot export in HDR, as a sentence for the user; `None` when it can.
pub fn hdr_unavailable(project: &Project) -> Option<&'static str> {
    if !writes_hdr() {
        Some(NO_HDR_ENCODER)
    } else if hdr_footage(project).is_empty() {
        Some("No clip in this video was filmed in HDR.")
    } else {
        None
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

/// Where the user's other programs find `path`: Flatpak's document portal shows Nuzky a file picked outside the folders
/// the Flatpak sees in a folder of its own, and says where it really is.
pub fn outside_path(path: PathBuf) -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(outside) = portal_path(&path) {
        return outside;
    }
    path
}

#[cfg(target_os = "linux")]
fn portal_path(path: &Path) -> Option<PathBuf> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut value = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: both names end in NUL, and the call writes at most the length it is given.
    let length = unsafe {
        let name = c"user.document-portal.host-path".as_ptr();
        libc::getxattr(path.as_ptr(), name, value.as_mut_ptr().cast(), value.len())
    };
    value.truncate(usize::try_from(length).ok()?);
    while value.last() == Some(&0) {
        value.pop();
    }
    (!value.is_empty()).then(|| std::ffi::OsString::from_vec(value).into())
}

pub(crate) fn publish(tmp: &Path, out: &Path, replace_existing: bool, cancel: &AtomicBool) -> Result<()> {
    publish_with(tmp, out, replace_existing, cancel, |from, to| std::fs::hard_link(from, to))?;
    // Where a Flatpak may write only the file the user named, any other goes under a hidden name nobody would look for.
    if outside_path(out.to_owned()).file_name() != out.file_name() {
        std::fs::remove_file(out).ok();
        bail!(
            "FLATPAK_FOLDER: Flatpak lets Nuzky save only the file you named there. Keep its name and ending as you \
             chose them, or save in your Videos folder."
        );
    }
    Ok(())
}

/// `link` is `hard_link`, replaceable in tests by a filesystem without hard links.
fn publish_with(
    tmp: &Path,
    out: &Path,
    replace_existing: bool,
    cancel: &AtomicBool,
    link: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    check_cancel(cancel)?;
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

/// Number of frames that start before `duration_us`, without one it leaves less than `NEAR_US` of.
pub(crate) fn frame_count(duration_us: i64, fps: u32) -> u64 {
    let duration_us = duration_us - NEAR_US;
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
    renderer.wait_for_effects();
    renderer.draw_an_export();
    if PHONE {
        renderer.take_coded(project);
    }
    let (w, h) = output_size(project, options, renderer.max_texture_dimension())?;
    let first_frame = frame_count(span.start, fps);
    let total_frames = (frame_count(span.end, fps) - first_frame).max(1);
    let first_sample = crate::audio::us_to_samples(span.start);
    let total_samples = crate::audio::us_to_samples(span.end) - first_sample;

    let target = Target { codec: options.video_codec(), hdr: options.hdr, size: (w, h, fps) };
    let codec = target.encoder(options.encoder).ok_or_else(|| Video::missing(&target))?;
    if let Some(delivery) = delivery
        && target.codec == VideoCodec::H264
        && !PHONE
        && options.encoder != EncoderChoice::Hardware
        && codec.name() != "libx264"
    {
        // Another H.264 encoder would not promise the profile and settings the platforms expect.
        bail!("{} needs the libx264 encoder, which this FFmpeg build does not have", delivery.label());
    }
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
            Sound::Leveled(Box::new(Leveled::new(Mixers::one(cache_dir), project, gain, first_sample)))
        }
        None => Sound::Leveled(Box::new(Leveled::held(Mixers::one(cache_dir), project, first_sample))),
    };
    let rate = options.bitrate.map_or(Rate::Quality(options.crf), Rate::Bits);
    let mut file = VideoWriter::create(out, &Video { target, codec, rate, speed: &options.preset })?;
    let planes = file.planes().filter(|_| PHONE);
    if planes.is_some() {
        renderer.give_planes();
    }
    let clear;
    let project = if target.codec.is_transparent() {
        clear = without_background(project);
        &clear
    } else {
        project
    };
    let mut watch = Watch::new(fps, span.start, span.end - span.start);
    let side = renderer.max_texture_dimension();
    let k = w as f32 / project.canvas.width.max(1) as f32;
    let graphics = |i, which: fn(&Clip) -> bool| {
        crate::render::graphics_at(project, frame_time_us(first_frame + i, fps), k, side, which)
    };
    let mut ahead = None;
    let mut render = |i| {
        let mut start = |i| renderer.start(project, frame_time_us(first_frame + i, fps), (w, h), cancel);
        let started = match ahead.take() {
            Some(started) => started,
            None => start(i)?,
        };
        // While drawing is held, the next frame waits until this one is out of the GPU, which the hold waits for.
        let next = i + 1 < total_frames && !crate::hold::held();
        ahead = next.then(|| start(i + 1)).transpose()?;
        let pixels = renderer.finish(started, cancel)?;
        progress(ExportProgress {
            phase: ExportPhase::Rendering,
            frame: i + 1,
            total_frames,
            fraction: render_start + (1.0 - render_start) * (i + 1) as f32 / total_frames.max(1) as f32,
        });
        Ok(pixels)
    };
    let write = |i, pixels: Vec<u8>| {
        match &planes {
            Some(layout) => {
                watch.planes(i, &pixels, layout);
                file.frame_in_planes(i, &pixels, layout)?;
            }
            None => {
                watch.frame(i, &pixels, w, h, options.hdr);
                file.frame(i, &pixels)?;
            }
        }
        let next = crate::audio::us_to_samples(frame_time_us(first_frame + i + 1, fps)) - first_sample;
        file.sound_until(next.min(total_samples), |pos, mix| {
            sound.fill(project, first_sample + pos, mix);
            let in_part = (total_samples - pos).clamp(0, (mix.len() / CHANNELS) as i64) as usize;
            mix[in_part * CHANNELS..].fill(0.0);
            watch.sound(pos, mix);
        })
    };
    crate::graphics::ahead::drawing_ahead(project, total_frames, graphics, |started| {
        let render = |i| {
            started(i);
            render(i)
        };
        overlap(total_frames, cancel, render, write)
    })?;
    file.finish()?;
    Ok(Measured {
        drawn_without: renderer.effects_drawn_without().to_vec(),
        transparent: target.codec.is_transparent(),
        ..watch.finish()
    })
}

/// `project` on a canvas that is see-through where no clip covers it.
fn without_background(project: &Project) -> Project {
    let mut project = project.clone();
    project.canvas.background = "#00000000".into();
    project.canvas.background_blur = 0.0;
    project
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
            (SOUND_LOUDNESS_SHARE, Sound::Leveled(Box::new(Leveled::new(Mixers::one(cache_dir), project, gain, first))))
        }
        None if matches!(format, AudioFormat::M4a | AudioFormat::Mp3) => {
            (0.0, Sound::Leveled(Box::new(Leveled::held(Mixers::one(cache_dir), project, first))))
        }
        None => (0.0, Sound::Mix(Box::new(Mixer::new(cache_dir.to_path_buf())))),
    };
    let mut octx =
        ff::format::output_as(out, format.muxer()).with_context(|| format!("Cannot create {}", out.display()))?;
    let (mut enc, index) = add_sound(&mut octx, codec, format.sample(), |enc| match format {
        AudioFormat::M4a | AudioFormat::Mp3 => enc.set_bit_rate(LOSSY_BIT_RATE),
        // FFmpeg's FLAC encoder takes 24 bits of its 32-bit samples only when told.
        AudioFormat::Flac => unsafe { (*enc.as_mut_ptr()).bits_per_raw_sample = 24 },
        AudioFormat::Wav => {}
    })?;
    let mut header = ff::Dictionary::new();
    match format {
        // RF64 once the file outgrows the 4 GB a WAV can say, after about four hours.
        AudioFormat::Wav => header.set("rf64", "auto"),
        AudioFormat::M4a => header.set("movflags", "+faststart"),
        AudioFormat::Flac | AudioFormat::Mp3 => {}
    }
    octx.write_header_with(header)?;
    // The encoder's own frame size; PCM takes any.
    let step = match enc.frame_size() {
        0 => 4096,
        size => size as usize,
    };
    let mut watch = Watch::new(project.canvas.fps, span.start, span.end - span.start);
    let mut mix = vec![0f32; step * CHANNELS];
    let (mut pos, mut reported) = (0, 0);
    while pos < total {
        check_cancel(cancel)?;
        let frames = step.min((total - pos) as usize);
        let mix = &mut mix[..frames * CHANNELS];
        sound.fill(project, first + pos, mix);
        watch.sound(pos, mix);
        encode_audio(&mut enc, pos, mix)?;
        drain_audio(&mut enc, &mut octx, index)?;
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
    drain_audio(&mut enc, &mut octx, index)?;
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

/// Whether the phone's hardware HEVC encoder, VideoToolbox or MediaCodec, opens for `w` × `h` at `fps`.
pub fn hardware_hevc(size: (u32, u32, u32)) -> bool {
    Target { codec: VideoCodec::Hevc, hdr: false, size }.hardware().is_some()
}

/// Whether the encoder of an HDR export opens for `w` × `h` at `fps`.
pub fn hdr_opens(size: (u32, u32, u32)) -> bool {
    Target { codec: VideoCodec::Hevc, hdr: true, size }.encoder(EncoderChoice::Auto).is_some()
}

/// What each format offers for the video `options` make of `project`, in the order the export dialog lists them.
pub fn format_offers(project: &Project, options: &ExportOptions) -> Result<Vec<FormatOffer>> {
    let target = ExportOptions { hdr: false, ..options.clone() }.target(project)?;
    Ok(VideoCodec::ALL
        .map(|codec| Target { codec, hdr: options.hdr && codec == VideoCodec::Hevc, ..target }.offer())
        .to_vec())
}

/// A video file written a frame at a time: MP4 with AAC, or MOV of ProRes with 24-bit PCM, the sound at 48 kHz stereo.
pub(crate) struct VideoWriter {
    octx: ff::format::context::Output,
    venc: Encoder,
    aenc: ff::encoder::Audio,
    vindex: usize,
    aindex: usize,
    to_yuv: Scaler,
    rgba: frame::Video,
    yuv: frame::Video,
    target: Target,
    /// Set where a debug build breaks the hardware encoder, to see an export go on without it.
    breaks_at: Option<u64>,
    /// The next audio sample to write.
    audio_pos: i64,
    mix: Vec<f32>,
}

impl VideoWriter {
    pub(crate) fn create(out: &Path, video: &Video) -> Result<Self> {
        let Target { codec: format, hdr, size: (w, h, fps) } = video.target;
        let vcodec = video.codec;
        let mut octx =
            ff::format::output_as(out, format.ext()).with_context(|| format!("Cannot create {}", out.display()))?;
        let global_header = octx.format().flags().contains(ff::format::Flags::GLOBAL_HEADER);
        let venc = video.open(global_header).context(VideoEncoderFailed)?;
        let yuv = venc.pixel;
        let vindex = {
            let mut st = octx.add_stream(vcodec)?;
            st.set_parameters(&venc.encoder);
            if vcodec.id() == ff::codec::Id::HEVC {
                // Apple's players and the Photos app play HEVC in MP4 only with the hvc1 sample entry.
                unsafe { (*(*st.as_mut_ptr()).codecpar).codec_tag = u32::from_le_bytes(*b"hvc1") };
            }
            st.set_time_base((1, fps as i32));
            st.index()
        };

        // The native AAC encoder; libfdk_aac is not GPL compatible.
        let sound = if format.is_prores() { "pcm_s24le" } else { "aac" };
        let acodec = ff::encoder::find_by_name(sound).ok_or_else(|| anyhow!("No {sound} encoder available"))?;
        let sample = if format.is_prores() {
            ff::format::Sample::I32(ff::format::sample::Type::Packed)
        } else {
            ff::format::Sample::F32(ff::format::sample::Type::Planar)
        };
        let (aenc, aindex) = add_sound(&mut octx, acodec, sample, |enc| {
            if !format.is_prores() {
                enc.set_bit_rate(192_000);
            }
        })?;
        let aframe_size = (aenc.frame_size() as usize).max(1024);

        let mut header_opts = ff::Dictionary::new();
        if !format.is_prores() {
            // The index goes first, so a player online starts at once. It writes the file twice, too much for ProRes.
            header_opts.set("movflags", "+faststart");
        }
        octx.write_header_with(header_opts)?;

        Ok(Self {
            octx,
            venc,
            aenc,
            vindex,
            aindex,
            to_yuv: to_yuv(w, h, yuv, hdr)?,
            rgba: frame::Video::new(if hdr { Pixel::RGBA64LE } else { Pixel::RGBA }, w, h),
            yuv: tagged_frame(yuv, &video.target),
            target: video.target,
            breaks_at: breaks_at().filter(|_| video.hardware()),
            audio_pos: 0,
            mix: vec![0f32; aframe_size * CHANNELS],
        })
    }

    /// The layout the encoder takes its pictures in, where the graphics chip can make it.
    pub(crate) fn planes(&self) -> Option<Layout> {
        let Target { hdr, size: (w, h, _), .. } = self.target;
        let fits = self.venc.pixel == if hdr { Pixel::P010LE } else { Pixel::YUV420P };
        fits.then(|| Layout::new((w, h), hdr))
    }

    /// Frame `index` in the encoder's own `layout`.
    pub(crate) fn frame_in_planes(&mut self, index: u64, planes: &[u8], layout: &Layout) -> Result<()> {
        self.next_picture(index)?;
        layout.copy(planes, &mut self.yuv);
        self.send(index)
    }

    /// Frame `index`: RGBA as the renderer draws it, `w` × `h`, rows without padding; 16-bit little-endian in HLG BT.2020
    /// for HDR.
    pub(crate) fn frame(&mut self, index: u64, pixels: &[u8]) -> Result<()> {
        self.next_picture(index)?;
        let stride = self.rgba.stride(0);
        let (w, h, _) = self.target.size;
        let row = w as usize * if self.target.hdr { 8 } else { 4 };
        let dst = self.rgba.data_mut(0);
        for y in 0..h as usize {
            let dst = &mut dst[y * stride..y * stride + row];
            dst.copy_from_slice(&pixels[y * row..(y + 1) * row]);
            if self.target.codec.is_transparent() {
                crate::graphics::straight_alpha(dst);
            }
        }
        self.to_yuv.run(&self.rgba, &mut self.yuv).context("Converting the frame to YUV failed")?;
        self.send(index)
    }

    /// Makes room for picture `index`: an encoder with frames in flight still reads the last one.
    fn next_picture(&mut self, index: u64) -> Result<()> {
        if self.breaks_at == Some(index) {
            return Err(anyhow!("NUZKY_BREAK_HARDWARE_ENCODER").context(VideoEncoderFailed));
        }
        if unsafe { ff::ffi::av_frame_is_writable(self.yuv.as_mut_ptr()) } == 0 {
            self.yuv = tagged_frame(self.yuv.format(), &self.target);
        }
        Ok(())
    }

    fn send(&mut self, index: u64) -> Result<()> {
        self.yuv.set_pts(Some(index as i64));
        self.venc.send(&self.yuv).context(VideoEncoderFailed)?;
        self.drain_video()
    }

    /// Writes sound up to sample `until` in whole AAC frames; `fill` mixes the frame starting at a sample, each
    /// call continuing where the last ended.
    pub(crate) fn sound_until(&mut self, until: i64, mut fill: impl FnMut(i64, &mut [f32])) -> Result<()> {
        while self.audio_pos < until {
            fill(self.audio_pos, &mut self.mix);
            encode_audio(&mut self.aenc, self.audio_pos, &self.mix)?;
            self.audio_pos += (self.mix.len() / CHANNELS) as i64;
            drain_audio(&mut self.aenc, &mut self.octx, self.aindex)?;
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<()> {
        self.venc.encoder.send_eof().context(VideoEncoderFailed)?;
        self.drain_video()?;
        self.aenc.send_eof()?;
        drain_audio(&mut self.aenc, &mut self.octx, self.aindex)?;
        self.octx.write_trailer()?;
        Ok(())
    }

    fn drain_video(&mut self) -> Result<()> {
        let to = self.octx.stream(self.vindex).unwrap().time_base();
        let mut packet = ff::Packet::empty();
        loop {
            match self.venc.receive(&mut packet) {
                Ok(()) => {}
                Err(ff::Error::Eof | ff::Error::Other { errno: ff::util::error::EAGAIN }) => return Ok(()),
                Err(error) => return Err(error).context(VideoEncoderFailed),
            }
            packet.set_stream(self.vindex);
            packet.set_duration(1);
            packet.rescale_ts((1, self.target.size.2 as i32), to);
            packet.write_interleaved(&mut self.octx)?;
        }
    }
}

/// Errs when the file of `video`'s encoder does not show the picture it was given: a driver can write another one, or
/// one of another size, without a word. It compares every row and column, also of the colours, of the last of a few
/// frames.
pub(crate) fn check_picture(video: &Video) -> Result<()> {
    struct Gone(PathBuf);
    impl Drop for Gone {
        fn drop(&mut self) {
            std::fs::remove_file(&self.0).ok();
        }
    }
    /// So far may a row or column be off on average, of 255.
    const OFF: f64 = 6.0;
    const FRAMES: u64 = 4;
    let Target { hdr, size: (w, h, _), .. } = video.target;
    let (wide, high) = (w as usize, h as usize);
    let mut drawn = Vec::with_capacity(wide * high * if hdr { 8 } else { 4 });
    for y in 0..high {
        for x in 0..wide {
            for share in [(x + 1) as f64 / wide as f64, (y + 1) as f64 / high as f64, 0.5, 1.0] {
                if hdr {
                    drawn.extend_from_slice(&((share * 65_535.0) as u16).to_le_bytes());
                } else {
                    drawn.push((share * 255.0) as u8);
                }
            }
        }
    }
    let file = Gone(std::env::temp_dir().join(format!("nuzky-encoder-{}.mp4", crate::edit::new_id())));
    let mut writer = VideoWriter::create(&file.0, video)?;
    for index in 0..FRAMES {
        writer.frame(index, &drawn)?;
    }
    let given = writer.rgba.clone();
    writer.finish()?;
    let mut decoder = crate::media::VideoDecoder::open(&file.0)?;
    let mut shown = None;
    while let Some((_, frame)) = decoder.next_frame()? {
        shown = Some(frame);
    }
    let shown = shown.context("The encoder wrote no picture")?;
    ensure!((shown.width(), shown.height()) == (w, h), "The encoder wrote {}×{}", shown.width(), shown.height());
    let mut wanted = frame::Video::new(shown.format(), w, h);
    to_yuv(w, h, shown.format(), hdr)?.run(&given, &mut wanted)?;
    let level = |frame: &frame::Video, plane: usize, x: usize, y: usize| {
        let row = &frame.data(plane)[y * frame.stride(plane)..];
        if hdr { f64::from(u16::from_le_bytes([row[x * 2], row[x * 2 + 1]])) / 4.0 } else { f64::from(row[x]) }
    };
    let mut worst = 0f64;
    for plane in 0..shown.planes() {
        let (wide, high) = (shown.plane_width(plane) as usize, shown.plane_height(plane) as usize);
        let (mut rows, mut columns) = (vec![0.0; high], vec![0.0; wide]);
        for (y, row) in rows.iter_mut().enumerate() {
            for (x, column) in columns.iter_mut().enumerate() {
                let off = (level(&shown, plane, x, y) - level(&wanted, plane, x, y)).abs();
                *row += off / wide as f64;
                *column += off / high as f64;
            }
        }
        worst = rows.into_iter().chain(columns).fold(worst, f64::max);
    }
    ensure!(worst <= OFF, "The encoder wrote another picture than it was given, {worst:.0} of 255 off");
    Ok(())
}

/// Adds 48 kHz stereo sound to the file: its encoder, opened after `set` made its own settings, and its stream's index.
fn add_sound(
    octx: &mut ff::format::context::Output,
    codec: ff::Codec,
    sample: ff::format::Sample,
    set: impl FnOnce(&mut ff::codec::encoder::audio::Audio),
) -> Result<(ff::encoder::Audio, usize)> {
    let mut enc = ff::codec::context::Context::new_with_codec(codec).encoder().audio()?;
    enc.set_rate(SAMPLE_RATE as i32);
    enc.set_channel_layout(ff::ChannelLayout::STEREO);
    enc.set_format(sample);
    enc.set_time_base((1, SAMPLE_RATE as i32));
    set(&mut enc);
    if octx.format().flags().contains(ff::format::Flags::GLOBAL_HEADER) {
        enc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let enc =
        enc.open_with(ff::Dictionary::new()).with_context(|| format!("Opening the {} encoder failed", codec.name()))?;
    let mut st = octx.add_stream(codec)?;
    st.set_parameters(&enc);
    st.set_time_base((1, SAMPLE_RATE as i32));
    let index = st.index();
    Ok((enc, index))
}

/// Writes what the sound encoder has ready into the stream `index`.
fn drain_audio(enc: &mut ff::encoder::Audio, octx: &mut ff::format::context::Output, index: usize) -> Result<()> {
    let to = octx.stream(index).unwrap().time_base();
    let mut packet = ff::Packet::empty();
    while enc.receive_packet(&mut packet).is_ok() {
        packet.set_stream(index);
        packet.rescale_ts((1, SAMPLE_RATE as i32), to);
        packet.write_interleaved(octx)?;
    }
    Ok(())
}

/// A frame for the encoder that says its colours itself: FFmpeg's ProRes encoder writes them into each picture from the
/// frame alone, and players that read them there would show a picture without them in BT.601.
fn tagged_frame(yuv: Pixel, target: &Target) -> frame::Video {
    let (w, h, _) = target.size;
    let mut frame = frame::Video::new(yuv, w, h);
    let (space, primaries, transfer) = target.colors();
    frame.set_color_space(space);
    frame.set_color_primaries(primaries);
    frame.set_color_transfer_characteristic(transfer);
    frame.set_color_range(ff::color::Range::MPEG);
    frame
}

/// The frame a debug build breaks the hardware encoder at, from `NUZKY_BREAK_HARDWARE_ENCODER`.
fn breaks_at() -> Option<u64> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("NUZKY_BREAK_HARDWARE_ENCODER").ok()?.parse().ok()
}

/// From the renderer's RGBA to `yuv`: in BT.709, or for HDR from 16-bit RGBA in BT.2020.
fn to_yuv(w: u32, h: u32, yuv: Pixel, hdr: bool) -> Result<Scaler> {
    let (rgba, matrix) =
        if hdr { (Pixel::RGBA64LE, ff::ffi::SWS_CS_BT2020) } else { (Pixel::RGBA, ff::ffi::SWS_CS_ITU709) };
    let colorspace = [(ff::ffi::SWS_CS_DEFAULT, true), (matrix, false)];
    Scaler::new((rgba, w, h), (yuv, w, h), scaling::Flags::BICUBIC, colorspace)
}

/// The picture of `size` in `pixels`, as the renderer draws it, in the encoder's format `yuv`.
#[cfg(test)]
pub(crate) fn converted(pixels: &[u8], (w, h): (u32, u32), yuv: Pixel, hdr: bool) -> frame::Video {
    let mut rgba = frame::Video::new(if hdr { Pixel::RGBA64LE } else { Pixel::RGBA }, w, h);
    let (stride, row) = (rgba.stride(0), pixels.len() / h as usize);
    for (to, from) in rgba.data_mut(0).chunks_exact_mut(stride).zip(pixels.chunks_exact(row)) {
        to[..row].copy_from_slice(from);
    }
    let mut picture = frame::Video::new(yuv, w, h);
    to_yuv(w, h, yuv, hdr).unwrap().run(&rgba, &mut picture).unwrap();
    picture
}

/// Ceiling in dBTP the limiter holds the levelled mix under. The AAC encoder adds peaks of its
/// own: decoded files measured 0.2 to 0.4 dB over the ceiling for speech, 0.8 dB for music and
/// up to 1.6 dB for limited bursts of broadband noise such as claps, so -3 keeps
/// all of them under -1 dBTP.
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
    mixers: Mixers,
    gain: f32,
    limiter: Limiter,
    /// Timeline frame the mixer reads next.
    read: i64,
    input: Vec<f32>,
}

impl Leveled {
    /// Starting at timeline frame `from`.
    fn new(mixers: Mixers, project: &Project, gain_db: f64, from: i64) -> Self {
        Self::under(LIMITER_CEILING_DB, mixers, project, gain_db, from)
    }

    /// The project's own levels, with only their peaks held.
    fn held(mixers: Mixers, project: &Project, from: i64) -> Self {
        Self::under(KEPT_CEILING_DB, mixers, project, 0.0, from)
    }

    fn under(ceiling_db: f64, mixers: Mixers, project: &Project, gain_db: f64, from: i64) -> Self {
        let mut leveled = Self {
            mixers,
            gain: db_to_gain(gain_db),
            limiter: Limiter::new(db_to_gain(ceiling_db)),
            read: from,
            input: vec![0.0; Limiter::latency() * CHANNELS],
        };
        leveled.mixers.mix_unclipped(project, from, &mut leveled.input);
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
        self.mixers.mix_unclipped(project, self.read, &mut self.input);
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
    mut meter: Meter,
    samples: std::ops::Range<i64>,
    cancel: &AtomicBool,
    mut fill: impl FnMut(i64, &mut [f32]),
    mut report: impl FnMut(f32),
) -> Result<(crate::loudness::Loudness, Vec<f64>)> {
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
    let threads = Mixers::several(cache_dir, project).count().min(places.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || -> Result<Vec<(usize, Vec<f64>)>> {
        let mut mixers = Mixers::one(cache_dir);
        let mut done = Vec::new();
        while let Some(&place) = places.get(next.fetch_add(1, Ordering::Relaxed)) {
            mixers.only(place);
            let fill = |pos, out: &mut [f32]| mixers.mix(project, pos, out);
            done.push((place, measure(Meter::without_peak(), samples.clone(), cancel, fill, |_| {})?.1));
        }
        Ok(done)
    };
    let mut blocks = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        let done = threads.into_iter().map(|t| t.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        Ok::<_, anyhow::Error>(done.collect::<Result<Vec<_>>>()?.concat())
    })?;
    blocks.sort_by_key(|(place, _)| *place);
    Ok(blocks.into_iter().map(|(_, blocks)| blocks).collect())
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
    let mut mixers = Mixers::several(cache_dir, project);
    let (source, blocks) = measure(
        Meter::new(),
        samples.clone(),
        cancel,
        |pos, out| mixers.mix(project, pos, out),
        |f| report(f / passes),
    )?;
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
        let mut leveled = Leveled::new(Mixers::several(cache_dir, project), project, gain, samples.start);
        let at = pass as f32;
        let (result, held) = measure(
            Meter::new(),
            samples.clone(),
            cancel,
            |_, out| leveled.fill(project, out),
            |f| report((at + f) / passes),
        )?;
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

fn encode_audio(enc: &mut ff::encoder::Audio, pos: i64, mix: &[f32]) -> Result<()> {
    let mut f = frame::Audio::new(enc.format(), mix.len() / CHANNELS, ff::ChannelLayout::STEREO);
    f.set_rate(SAMPLE_RATE);
    let samples = mix.as_chunks::<CHANNELS>().0;
    if enc.format().is_planar() {
        for ch in 0..CHANNELS {
            for (out, sample) in f.plane_mut::<f32>(ch).iter_mut().zip(samples) {
                *out = sample[ch];
            }
        }
    } else {
        for (out, [l, r]) in f.plane_mut::<(i32, i32)>(0).iter_mut().zip(samples) {
            *out = (to_24_bits(*l), to_24_bits(*r));
        }
    }
    f.set_pts(Some(pos));
    enc.send_frame(&f)?;
    Ok(())
}

/// A sample in the upper 24 of 32 bits, clipped at full scale.
fn to_24_bits(sample: f32) -> i32 {
    ((sample.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32) << 8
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

    /// The encoder of an iPhone, which takes 10 bits in another layout than libx265.
    #[test]
    fn videotoolbox_writes_hdr_in_ten_bits() {
        init();
        let Some(codec) = ff::encoder::find_by_name("hevc_videotoolbox") else { return };
        let dir = std::env::temp_dir().join(format!("nuzky-hdr-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.mp4");
        let target = Target { codec: VideoCodec::Hevc, hdr: true, size: (640, 360, 30) };
        let rate = Rate::Quality(Quality::Recommended.crf());
        let mut mp4 =
            VideoWriter::create(&out, &Video { target, codec, rate, speed: "medium" }).expect("the encoder opens");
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
        let recorded = Scaler::new(
            (Pixel::BGRZ, w, h),
            (Pixel::YUV420P, w, h),
            scaling::Flags::BILINEAR,
            [(ff::ffi::SWS_CS_DEFAULT, true), (ff::ffi::SWS_CS_ITU709, false)],
        );
        let exported = to_yuv(w, h, Pixel::YUV420P, false);
        for (format, flags, threaded) in
            [(Pixel::RGBA, scaling::Flags::BICUBIC, exported), (Pixel::BGRZ, scaling::Flags::BILINEAR, recorded)]
        {
            let mut rgba = frame::Video::new(format, w, h);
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
            let mut one_pass = scaling::Context::get(format, w, h, Pixel::YUV420P, w, h, flags).unwrap();
            let (from, to) = (ff::ffi::SWS_CS_DEFAULT, ff::ffi::SWS_CS_ITU709);
            crate::media::set_sws_colorspace(&mut one_pass, from, true, to, false);
            let mut expected = frame::Video::new(Pixel::YUV420P, w, h);
            one_pass.run(&rgba, &mut expected).unwrap();

            let mut to_yuv = threaded.unwrap();
            // A machine with one core converts on one thread; the pixels must match either way.
            let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
            assert!(to_yuv.threads() > 1 || cores == 1, "the conversion runs on {} thread", to_yuv.threads());
            let mut got = frame::Video::new(Pixel::YUV420P, w, h);
            to_yuv.run(&rgba, &mut got).unwrap();
            for plane in 0..3 {
                let width = got.plane_width(plane) as usize;
                let row = |f: &frame::Video, y: usize| f.data(plane)[y * f.stride(plane)..][..width].to_vec();
                let differ =
                    (0..got.plane_height(plane) as usize).filter(|&y| row(&got, y) != row(&expected, y)).count();
                assert_eq!(differ, 0, "{differ} rows of plane {plane} differ from {format:?}");
            }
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
        assert_eq!(frame_count(1, 30), 0);
        assert_eq!(frame_count(91_900_000, 30), 2757);
        // A timeline ending on a frame's time has no frame at the end itself, also where cuts rounded it up.
        assert_eq!(frame_count(4_466_667, 30), 134);
        assert_eq!(frame_count(4_466_668, 30), 134);
        assert_eq!(frame_count(4_470_000, 30), 135);
        for d in [33_333, 33_334, 1_000_000, 4_466_666, 4_466_667, 91_900_000] {
            let n = frame_count(d, 30);
            assert!(frame_time_us(n - 1, 30) < d && frame_time_us(n, 30) >= d - NEAR_US, "{d}");
        }
    }
}
