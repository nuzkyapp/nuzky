//! Enhance: a small or old video or photo plays from an enlarged, sharper copy that a model made of it
//! (`nuzky_vision::enhance`). The original stays as it is and shows again the moment the setting is off.
//!
//! Only what clips show is copied, in the same 2 s chunks of source time as person mattes (`crate::matte`), each a file
//! of its own, so a trim adds chunks and a stopped job goes on where it was. A copy keeps the original's frame times and
//! stored orientation, as preview proxies do (`crate::proxy`), so the two swap without moving a cut. Until all a clip
//! shows is copied, it shows the original; an export makes the rest first (`check`). A phone, whose memory the model does
//! not fit in, always shows and exports the original.

use std::collections::{BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use ff::software::scaling;
use ff::util::{color, format::Pixel, frame};
use ffmpeg_next as ff;

use crate::audio::lock_cache;
use crate::edit::MAIN_TRACK;
use crate::effects::transition_window;
use crate::matte::{CHUNK_US, WHOLE_CLIP, chunk_of, shown_chunks, shown_span, shown_until};
use crate::media::{Pieces, VideoDecoder, file_key, is_hdr, matrix, set_sws_colorspace, sws_colorspace};
use crate::model::{Asset, AssetKind, Clip, ClipContent, Project};

/// Raised whenever copies are made differently, so ones made before are made again.
pub const ENHANCE_VERSION: &str = "e2";
/// Pictures enhanced before a run of chunks, so the first one kept has settled as the ones after it.
const CONTEXT: usize = 4;
/// The largest original: Full HD, or a little more as in 2048 × 1080. Larger pictures are sharp in any project.
const MAX_PIXELS: u64 = 2_350_000;
const TIME_BASE: (i32, i32) = (1, 1_000_000);
/// A keyframe every 15 frames, as in proxies, so a jump in the preview stays short.
const GOP: u32 = 15;
/// Edges at least this many times as steep as in a plain enlargement read as sharper.
pub const HELPS: f32 = 1.15;

const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// Fails where the model cannot run.
pub fn available() -> Result<()> {
    ensure!(!PHONE, "CANNOT_ENHANCE: clips are enhanced in Nuzky on a computer; the phone shows the original");
    Ok(())
}

fn folder(dir: &Path) -> PathBuf {
    dir.join("enhanced")
}

/// Names are `<size>-<time>-<path hash>.<chunk>.<version>.<mp4 or png>`, after the file as it is now.
fn chunk_path(dir: &Path, key: &str, chunk: i64, kind: AssetKind) -> PathBuf {
    let ext = if kind == AssetKind::Image { "png" } else { "mp4" };
    folder(dir).join(format!("{key}.{chunk}.{ENHANCE_VERSION}.{ext}"))
}

/// How much steeper the edges of a chunk became, as text beside it.
fn gain_path(dir: &Path, key: &str, chunk: i64) -> PathBuf {
    folder(dir).join(format!("{key}.{chunk}.{ENHANCE_VERSION}.gain"))
}

pub(crate) fn is_on(clip: &Clip) -> bool {
    matches!(clip.content, ClipContent::Media { enhance: true, .. })
}

/// How many times larger the copy is than the original.
pub const ENLARGED: u32 = 2;

/// The size of the copy, always even as H.264 needs.
pub fn enlarged((w, h): (u32, u32)) -> (u32, u32) {
    (w * ENLARGED, h * ENLARGED)
}

/// Why a file cannot be enhanced, as far as the project knows it.
pub fn unfit(asset: &Asset) -> Option<&'static str> {
    if asset.kind == AssetKind::Audio {
        Some("Only video and image clips can be enhanced")
    } else if asset.empty_shot {
        Some("This shot is still empty")
    } else if u64::from(asset.width) * u64::from(asset.height) > MAX_PIXELS {
        Some("This clip is larger than Full HD, so it needs no enlarging")
    } else {
        None
    }
}

/// `unfit`, and what only the file itself tells: HDR pictures and transparent video stay as recorded.
pub fn unfit_file(asset: &Asset) -> Option<&'static str> {
    if let Some(reason) = unfit(asset) {
        return Some(reason);
    }
    if is_hdr(Path::new(&asset.path)).unwrap_or(false) {
        return Some("HDR footage can't be enhanced yet; its brightness would be lost");
    }
    let clear = || {
        let decoder = VideoDecoder::open(Path::new(&asset.path)).ok()?;
        (asset.kind == AssetKind::Video && decoder.has_alpha()).then_some(())
    };
    clear().map(|()| "Video with transparency can't be enhanced")
}

/// Each file that a drawn enhanced clip shows, with the chunks of it that clips show.
pub fn needed(project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    shown_chunks(project, |clip, asset| {
        if !PHONE && is_on(clip) && unfit(asset).is_none() { WHOLE_CLIP.to_vec() } else { Vec::new() }
    })
}

/// What `needed` asks for that is not made yet.
pub fn missing(cache_dir: &Path, project: &Project) -> Vec<(Asset, BTreeSet<i64>)> {
    needed(project)
        .into_iter()
        .filter_map(|(asset, chunks)| {
            let key = file_key(&asset.path);
            let left: BTreeSet<i64> =
                chunks.into_iter().filter(|&c| !chunk_path(cache_dir, &key, c, asset.kind).exists()).collect();
            (!left.is_empty()).then_some((asset, left))
        })
        .collect()
}

/// The first of `chunks` of `asset` that is not made yet, which a job making them works on.
pub fn next_chunk(cache_dir: &Path, asset: &Asset, chunks: &BTreeSet<i64>) -> Option<i64> {
    let key = file_key(&asset.path);
    chunks.iter().copied().find(|&c| !chunk_path(cache_dir, &key, c, asset.kind).exists())
}

/// Fails when an enhanced clip shows a part of its file that is not enhanced yet, naming the file.
pub fn check(cache_dir: &Path, project: &Project) -> Result<()> {
    if let Some((asset, _)) = missing(cache_dir, project).first() {
        bail!("ENHANCE_MISSING: {} is not enhanced yet", asset.name);
    }
    Ok(())
}

/// The project with only the clips `clip_ids`, enhanced: what enhancing them would need.
pub fn only(project: &Project, clip_ids: &[String]) -> Project {
    let mut own = project.clone();
    for clip in own.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        if let ClipContent::Media { enhance, .. } = &mut clip.content {
            *enhance = clip_ids.contains(&clip.id);
        }
    }
    own
}

/// The project with every clip showing its original, for a look that does not wait for the copies.
pub fn off(project: &Project) -> Project {
    only(project, &[])
}

/// The project with only the clips that show around `t_us` enhanced, for one frame of it. A transition shows a clip up to
/// this long before its start and past its end.
pub fn around(project: &Project, t_us: i64) -> Project {
    const NEAR_US: i64 = 3_000_000;
    let mut own = project.clone();
    for clip in own.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        let near = clip.start_us - NEAR_US <= t_us && t_us < clip.end_us() + NEAR_US;
        if let ClipContent::Media { enhance, .. } = &mut clip.content {
            *enhance &= near;
        }
    }
    own
}

/// The project with only the clips enhanced that show at some moment from `from_us` to `to_us`, both included.
pub(crate) fn within(project: &Project, from_us: i64, to_us: i64) -> Project {
    let mut own = project.clone();
    for (track, shown) in own.tracks.iter_mut().zip(&project.tracks) {
        let main = track.id == MAIN_TRACK;
        for (i, clip) in track.clips.iter_mut().enumerate() {
            let starts = transition_window(clip).filter(|_| main).map_or(clip.start_us, |w| w.0.min(clip.start_us));
            let there = starts <= to_us && from_us < shown_until(&shown.clips, i, main);
            if let ClipContent::Media { enhance, .. } = &mut clip.content {
                *enhance &= there;
            }
        }
    }
    own
}

/// How many pictures of `asset` the `chunks` hold.
pub fn pictures(asset: &Asset, chunks: &BTreeSet<i64>) -> f64 {
    if asset.kind == AssetKind::Image {
        return 1.0;
    }
    let shown: i64 = chunks.iter().map(|c| ((c + 1) * CHUNK_US).min(asset.duration_us) - c * CHUNK_US).sum();
    (shown.max(0) as f64 / 1e6 * if asset.fps > 1.0 { asset.fps } else { 30.0 }).max(1.0)
}

/// How much steeper the edges of what the clip shows became, on average; `None` while nothing of it is made.
pub fn gain(cache_dir: &Path, project: &Project, clip_id: &str) -> Option<f32> {
    let (asset, chunks) = needed(&only(project, &[clip_id.to_owned()])).into_iter().next()?;
    let key = file_key(&asset.path);
    let gains: Vec<f32> = chunks
        .iter()
        .filter_map(|&c| std::fs::read_to_string(gain_path(cache_dir, &key, c)).ok()?.trim().parse().ok())
        .filter(|gain: &f32| gain.is_finite())
        .collect();
    (!gains.is_empty()).then(|| gains.iter().sum::<f32>() / gains.len() as f32)
}

/// An enhanced picture: RGBA pixels of the size `enlarged` gives, and how much steeper its edges are than those of a
/// plain enlargement.
pub struct Made {
    pub rgba: Vec<u8>,
    pub gain: f32,
}

/// Enhances one picture, RGBA pixels in the file's own orientation and their size; `true` when it does not follow the
/// one before.
pub type Enhance<'a> = &'a mut dyn FnMut(&[u8], (u32, u32), bool) -> Result<Made>;

/// The picture `asset` shows at `at_us`, as RGBA pixels in the file's own orientation, and its size.
pub fn picture_at(asset: &Asset, at_us: i64) -> Result<(Vec<u8>, (u32, u32))> {
    if let Some(reason) = unfit_file(asset) {
        bail!("CANNOT_ENHANCE: {reason}");
    }
    let mut decoder = VideoDecoder::open(Path::new(&asset.path))?;
    let size = decoder.source_size();
    decoder.seek(at_us.max(0))?;
    let [covering, next] = decoder.frame_covering(at_us.max(0), [None, None])?;
    let (t, f) = covering.or(next).with_context(|| format!("{} has no picture there", asset.name))?;
    Ok((decoder.convert(&f, t, size.0, size.1)?.data.to_vec(), size))
}

/// Makes the `chunks` of `asset`'s enhanced copy that are not made yet, from the file itself. Other callers for the same
/// file wait for this one. An error from `progress` stops it and leaves the finished chunks, never half of one.
pub fn prepare(
    cache_dir: &Path,
    asset: &Asset,
    chunks: &BTreeSet<i64>,
    enhance: Enhance,
    progress: &mut dyn FnMut(f32) -> Result<()>,
) -> Result<()> {
    let key = file_key(&asset.path);
    let _lock = lock_cache(&folder(cache_dir).join(&key), &mut |p| progress(p))?;
    let todo: Vec<i64> =
        chunks.iter().copied().filter(|&c| !chunk_path(cache_dir, &key, c, asset.kind).exists()).collect();
    if todo.is_empty() {
        return Ok(());
    }
    if let Some(reason) = unfit_file(asset) {
        bail!("CANNOT_ENHANCE: {reason}");
    }
    remove_older(cache_dir, &key);
    let into = Into { dir: cache_dir, key: &key };
    if asset.kind == AssetKind::Image {
        let (picture, size) = picture_at(asset, 0)?;
        progress(0.0)?;
        let made = enhance(&picture, size, true)?;
        return into.keep_image(&made, enlarged(size));
    }
    let total = pictures(asset, &todo.iter().copied().collect());
    let mut done = 0.0;
    let mut runs: Vec<(i64, i64)> = Vec::new();
    for c in todo {
        match runs.last_mut() {
            Some(run) if run.1 + 1 == c => run.1 = c,
            _ => runs.push((c, c)),
        }
    }
    let mut decoder = VideoDecoder::open(Path::new(&asset.path))?;
    for run in runs {
        copy_run(&into, &mut decoder, run, enhance, &mut |pictures| {
            done += pictures;
            progress((done / total).min(1.0) as f32)
        })?;
    }
    Ok(())
}

/// Copies the chunks from the first to the last of `run`, which follow each other. Each file starts with the picture
/// that still shows when its chunk begins, so a jump into it finds that one there.
fn copy_run(
    into: &Into,
    decoder: &mut VideoDecoder,
    (first, last): (i64, i64),
    enhance: Enhance,
    step: &mut dyn FnMut(f64) -> Result<()>,
) -> Result<()> {
    let size = decoder.source_size();
    let frame_us = decoder.frame_duration_us.max(1);
    let (start, end) = (first * CHUNK_US, (last + 1) * CHUNK_US);
    let begin = |chunk: i64, like: &frame::Video, shown: Option<&(i64, Made)>| -> Result<Writer> {
        let mut writer = Writer::create(into, chunk, like, enlarged(size), frame_us)?;
        if let Some((t, made)) = shown {
            writer.add(*t, made)?;
        }
        Ok(writer)
    };
    decoder.seek((start - CONTEXT as i64 * frame_us).max(0))?;
    let mut before: VecDeque<(i64, frame::Video)> = VecDeque::new();
    let mut writer: Option<Writer> = None;
    let mut shown: Option<(i64, Made)> = None;
    let mut like = None;
    let mut fresh = true;
    let mut seen = i64::MIN;
    loop {
        let decoded = decoder.next_frame()?.filter(|(t, _)| *t < end);
        if let Some((t, f)) = &decoded {
            // A frame at the time of the one before is never shown, and H.264 needs rising times.
            if *t <= seen {
                continue;
            }
            seen = *t;
            if *t < start {
                before.push_back((*t, f.clone()));
                if before.len() > CONTEXT {
                    before.pop_front();
                }
                continue;
            }
        }
        for (t, f) in before.drain(..) {
            step(0.0)?;
            let picture = decoder.convert(&f, t, size.0, size.1)?;
            shown = Some((t, enhance(&picture.data, size, std::mem::take(&mut fresh))?));
            like = Some(f);
        }
        let Some((t, f)) = decoded else { break };
        let picture = decoder.convert(&f, t, size.0, size.1)?;
        let made = enhance(&picture.data, size, std::mem::take(&mut fresh))?;
        let mut open = match writer.take() {
            Some(open) => open,
            None => begin(first, &f, shown.as_ref())?,
        };
        while open.chunk < chunk_of(t) {
            if open.is_empty() {
                open.add(t, &made)?;
            }
            let next = open.chunk + 1;
            open.finish()?;
            open = begin(next, &f, shown.as_ref())?;
        }
        open.add(t, &made)?;
        writer = Some(open);
        (shown, like) = (Some((t, made)), Some(f));
        step(1.0)?;
    }
    // Past the last picture of the file that one goes on showing.
    let Some(like) = like else { bail!("The video has no pictures there") };
    let mut open = match writer {
        Some(open) => open,
        None => begin(first, &like, shown.as_ref())?,
    };
    while open.chunk < last {
        let next = open.chunk + 1;
        open.finish()?;
        open = begin(next, &like, shown.as_ref())?;
    }
    open.finish()
}

struct Into<'a> {
    dir: &'a Path,
    key: &'a str,
}

impl Into<'_> {
    /// Moves what `write` made into its place whole, or removes it.
    fn keep(&self, chunk: i64, kind: AssetKind, gain: f32, tmp: &Path) -> Result<()> {
        // First, so a copy that is there always has its gain.
        std::fs::write(gain_path(self.dir, self.key, chunk), format!("{gain:.3}"))?;
        std::fs::rename(tmp, chunk_path(self.dir, self.key, chunk, kind))
            .context("CACHE_UNAVAILABLE: keeping the enhanced copy")
    }

    fn keep_image(&self, made: &Made, (w, h): (u32, u32)) -> Result<()> {
        let tmp = folder(self.dir).join(format!(".{}.{}.part", self.key, crate::edit::new_id()));
        let written = png(&made.rgba, w, h)
            .and_then(|bytes| Ok(std::fs::write(&tmp, bytes)?))
            .and_then(|()| self.keep(0, AssetKind::Image, made.gain, &tmp));
        std::fs::remove_file(&tmp).ok();
        written
    }
}

/// A picture as a PNG file, its transparency kept.
pub fn png(rgba: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header()?.write_image_data(rgba).context("Encoding the PNG")?;
    Ok(bytes)
}

/// A file being written, removed when it was not moved into its place.
struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

/// Writes one chunk of a copy, under a name of its own until it is whole, with the colours a picture of the original
/// names.
struct Writer<'a> {
    into: &'a Into<'a>,
    chunk: i64,
    encoder: ff::encoder::video::Encoder,
    scaler: scaling::Context,
    rgba: frame::Video,
    yuv: frame::Video,
    output: ff::format::context::Output,
    /// After `output`, which closes the file first: Windows neither moves nor removes an open one.
    tmp: Part,
    frame_us: i64,
    gains: (f32, u32),
}

impl<'a> Writer<'a> {
    fn create(into: &'a Into<'a>, chunk: i64, like: &frame::Video, (w, h): (u32, u32), frame_us: i64) -> Result<Self> {
        let codec = crate::proxy::encoder().context("An enhanced copy needs an H.264 encoder")?;
        let space = matrix(like);
        let mut encoder = ff::codec::context::Context::new_with_codec(codec).encoder().video()?;
        encoder.set_width(w);
        encoder.set_height(h);
        encoder.set_format(Pixel::YUV420P);
        encoder.set_time_base(TIME_BASE);
        encoder.set_frame_rate(Some((1_000_000, frame_us.clamp(1, i32::MAX as i64) as i32)));
        encoder.set_gop(GOP);
        encoder.set_max_b_frames(0);
        encoder.set_colorspace(space);
        encoder.set_color_range(color::Range::MPEG);
        unsafe {
            let context = encoder.as_mut_ptr();
            (*context).color_primaries = like.color_primaries().into();
            (*context).color_trc = like.color_transfer_characteristic().into();
        }
        if codec.name() != "h264_mediacodec" {
            encoder.set_flags(ff::codec::Flags::GLOBAL_HEADER);
        }
        let mut options = ff::Dictionary::new();
        if codec.name() == "libx264" {
            options.set("preset", "veryfast");
            options.set("tune", "fastdecode");
            // Hardly to be told from the pictures themselves, as an export compresses them once more.
            options.set("crf", "14");
            options.set("threads", "4");
        } else {
            let pixels = f64::from(w) * f64::from(h) * 1e6 / frame_us.max(1) as f64;
            encoder.set_bit_rate((pixels * crate::export::hardware_bits_per_pixel(14, false)) as usize);
        }
        let encoder = encoder.open_with(options).context("Opening the H.264 encoder for the enhanced copy failed")?;
        let mut scaler = scaling::Context::get(Pixel::RGBA, w, h, Pixel::YUV420P, w, h, scaling::Flags::BICUBIC)?;
        set_sws_colorspace(&mut scaler, sws_colorspace(space), true, sws_colorspace(space), false);
        let tmp = Part(folder(into.dir).join(format!(".{}.{}.part", into.key, crate::edit::new_id())));
        let mut output =
            ff::format::output_as(&tmp.0, "mp4").with_context(|| format!("Cannot create {}", tmp.0.display()))?;
        let mut stream = output.add_stream(codec)?;
        stream.set_parameters(ff::codec::Parameters::from(&encoder));
        stream.set_time_base(TIME_BASE);
        // The edit list that starts the picture at its time is in the movie's units, by default milliseconds.
        let mut header = ff::Dictionary::new();
        header.set("movie_timescale", &TIME_BASE.1.to_string());
        output.write_header_with(header)?;
        Ok(Self {
            into,
            chunk,
            encoder,
            scaler,
            rgba: frame::Video::new(Pixel::RGBA, w, h),
            yuv: frame::Video::new(Pixel::YUV420P, w, h),
            output,
            tmp,
            frame_us,
            gains: (0.0, 0),
        })
    }

    fn is_empty(&self) -> bool {
        self.gains.1 == 0
    }

    fn add(&mut self, t_us: i64, made: &Made) -> Result<()> {
        let (row, stride) = (self.rgba.width() as usize * 4, self.rgba.stride(0));
        ensure!(made.rgba.len() == row * self.rgba.height() as usize, "The model gave a picture of another size");
        for (to, from) in self.rgba.data_mut(0).chunks_mut(stride).zip(made.rgba.chunks_exact(row)) {
            to[..row].copy_from_slice(from);
        }
        self.scaler.run(&self.rgba, &mut self.yuv)?;
        self.yuv.set_pts(Some(t_us));
        self.encoder.send_frame(&self.yuv)?;
        self.gains = (self.gains.0 + made.gain, self.gains.1 + 1);
        self.write_packets()
    }

    fn write_packets(&mut self) -> Result<()> {
        let time_base = self.output.stream(0).map_or(TIME_BASE.into(), |s| s.time_base());
        let mut packet = ff::Packet::empty();
        while self.encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(0);
            packet.set_duration(self.frame_us);
            packet.rescale_ts(TIME_BASE, time_base);
            packet.write(&mut self.output)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.encoder.send_eof()?;
        self.write_packets()?;
        self.output.write_trailer()?;
        let Self { into, chunk, output, tmp, gains, .. } = self;
        drop(output);
        into.keep(chunk, AssetKind::Video, gains.0 / gains.1.max(1) as f32, &tmp.0)
    }
}

/// Removes the copies of earlier versions of the file or of this format: nothing reads them any more.
fn remove_older(cache_dir: &Path, key: &str) {
    let source = |name: &str| name.split('.').next().and_then(|key| key.rsplit('-').next()).map(str::to_owned);
    for entry in std::fs::read_dir(folder(cache_dir)).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.starts_with(&format!("{key}.")) && name.contains(&format!(".{ENHANCE_VERSION}."));
        if !ours && !name.starts_with('.') && !name.ends_with(".lock") && source(&name) == source(key) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// The enhanced copies a renderer reads.
pub(crate) struct Copies {
    dir: PathBuf,
    /// What was found whole: the file and the first and last chunk.
    whole: HashSet<(String, i64, i64)>,
}

impl Copies {
    pub(crate) fn new(dir: PathBuf) -> Self {
        Self { dir, whole: HashSet::new() }
    }

    /// The copy `clip` shows, once all it shows is made.
    pub(crate) fn find(&mut self, project: &Project, clip: &Clip, asset: &Asset) -> Option<Copy> {
        if PHONE || !is_on(clip) || unfit(asset).is_some() {
            return None;
        }
        let key = file_key(&asset.path);
        let (first, last) = if asset.kind == AssetKind::Image {
            (0, 0)
        } else {
            let track = project.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == clip.id));
            let (a, b) = match track.and_then(|t| Some((t, t.clips.iter().position(|c| c.id == clip.id)?))) {
                Some((track, i)) => shown_span(&track.clips, i, asset, track.id == MAIN_TRACK),
                None => shown_span(std::slice::from_ref(clip), 0, asset, false),
            };
            (chunk_of(a), chunk_of(b))
        };
        let run = (key.clone(), first, last);
        if !self.whole.contains(&run) {
            // From the end, which is made last.
            if (first..=last).rev().any(|c| !chunk_path(&self.dir, &key, c, asset.kind).exists()) {
                return None;
            }
            self.whole.insert(run);
        }
        Some(Copy { dir: self.dir.clone(), key, chunks: (first, last), kind: asset.kind })
    }
}

/// An enhanced copy a decoder reads instead of the original.
#[derive(Clone)]
pub(crate) struct Copy {
    dir: PathBuf,
    key: String,
    /// The first and the last the clip shows.
    chunks: (i64, i64),
    kind: AssetKind,
}

impl Copy {
    /// What tells its decoder from the original's, and from that of another part of the copy: one that read to the end
    /// of its part takes it for the end of the video.
    pub(crate) fn id(&self) -> String {
        let (first, last) = self.chunks;
        format!("{}#{first}-{last}", chunk_path(&self.dir, &self.key, first, self.kind).display())
    }

    /// Nothing of the copy is before it.
    pub(crate) fn start_us(&self) -> i64 {
        self.chunks.0 * CHUNK_US
    }

    pub(crate) fn open(&self) -> Result<VideoDecoder> {
        let copy = self.clone();
        if self.kind == AssetKind::Image {
            return VideoDecoder::open(&chunk_path(&self.dir, &self.key, 0, self.kind));
        }
        let path = move |chunk| chunk_path(&copy.dir, &copy.key, chunk, copy.kind);
        VideoDecoder::open_pieces(Pieces::new(CHUNK_US, Box::new(path)), self.chunks.0)
    }
}
