//! Preview proxies: a light H.264 copy of video this computer does not preview smoothly from the original
//! (`crate::plays`), such as 4K HEVC from phones, made in the background. The preview and thumbnails decode it
//! instead of the original once it is there; export never reads it. A proxy keeps the original's frame times,
//! colours and stored orientation, so the two swap without moving a cut, and differs from it only by compression.
//! It is a pure cache, named after the file's path, size and time: a missing one only makes the preview slower.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use ff::software::scaling;
use ff::util::{color, format::Pixel, frame};
use ffmpeg_next as ff;

use crate::audio::lock_cache;
use crate::hold;
use crate::media::{
    Scaler, VideoDecoder, file_key, is_full_range, is_image_format, matrix, open_input, sws_colorspace, video_stream,
};

/// Raised when proxies made before no longer do, so they are made again.
pub const PROXY_VERSION: &str = "v2";
pub(crate) const PHONE: bool = cfg!(any(target_os = "ios", target_os = "android"));
/// Proxies are at most 1080p: the preview is at most 1280 px on its longer side. A phone's are 720p, which is that
/// size, as they take its space and battery.
const SHORT_SIDE: u32 = if PHONE { 720 } else { 1080 };
/// H.264 up to this size plays from the file itself.
const LIGHT_SIDE: u32 = 1080;
/// A keyframe every 15 frames, so a jump decodes at most 14 frames before the one it shows.
const GOP: u32 = 15;
/// How often using a proxy is written down.
const USED_AGAIN: Duration = Duration::from_secs(10 * 60);
/// Frame times in microseconds, the unit `VideoDecoder` reports them in.
const TIME_BASE: (i32, i32) = (1, 1_000_000);

pub fn proxy_path(cache_dir: &Path, source: &Path) -> PathBuf {
    cache_dir.join("proxy").join(format!("{}.{PROXY_VERSION}.mp4", file_key(&source.to_string_lossy())))
}

/// The proxy of `source`, when it has been made.
pub fn ready(cache_dir: &Path, source: &Path) -> Option<PathBuf> {
    Some(proxy_path(cache_dir, source)).filter(|path| path.exists())
}

/// Whether the proxy at `path` is there, which counts as using it: one unused for long goes by itself
/// (`nuzky_core::storage::trim_copies`), by the time of its last change.
pub fn used(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else { return false };
    if meta.modified().is_ok_and(|at| at.elapsed().is_ok_and(|unused| unused > USED_AGAIN)) {
        let file = std::fs::File::options().write(true).open(path);
        file.and_then(|file| file.set_modified(SystemTime::now())).ok();
    }
    true
}

/// The decoder the preview reads `source` with: its proxy once made, else the file itself.
pub fn open_decoder(cache_dir: &Path, source: &Path) -> Result<VideoDecoder> {
    match ready(cache_dir, source).filter(|proxy| used(proxy)) {
        Some(proxy) => VideoDecoder::open_proxy(&proxy),
        None => VideoDecoder::open_for_seeking(source),
    }
}

/// Whether the video at `path` may be too slow to preview from the original (`crate::plays` finds out): HEVC, AV1 and
/// VP9, which phones record and which decode slowly, and anything larger than a proxy. Not stills, nor video with
/// transparency, which a proxy would show opaque.
pub fn wanted(path: &Path) -> Result<bool> {
    let input = open_input(path)?;
    let Some(stream) = video_stream(&input).filter(|_| !is_image_format(&input)) else { return Ok(false) };
    if encoder().is_none() {
        return Ok(false);
    }
    let heavy = matches!(stream.parameters().id(), ff::codec::Id::HEVC | ff::codec::Id::AV1 | ff::codec::Id::VP9);
    let decoder = ff::codec::context::Context::from_parameters(stream.parameters())?.decoder().video()?;
    let alpha = decoder
        .format()
        .descriptor()
        .is_some_and(|d| unsafe { (*d.as_ptr()).flags } & ff::ffi::AV_PIX_FMT_FLAG_ALPHA as u64 != 0);
    Ok(!alpha && (heavy || decoder.width().min(decoder.height()) > LIGHT_SIDE))
}

/// libx264, or a phone's own H.264 encoder: the phone's FFmpeg has no libx264.
pub(crate) fn encoder() -> Option<ff::Codec> {
    ["libx264", "h264_videotoolbox", "h264_mediacodec"].into_iter().find_map(ff::encoder::find_by_name)
}

/// Makes the proxy of `source` unless it exists. Concurrent callers wait for one of them. An error from
/// `progress` stops it and leaves nothing behind; the next call starts again.
pub fn ensure_proxy(cache_dir: &Path, source: &Path, mut progress: impl FnMut(f32) -> Result<()>) -> Result<PathBuf> {
    let path = proxy_path(cache_dir, source);
    let _lock = lock_cache(&path, &mut progress)?;
    if !path.exists() {
        let tmp = path.with_extension(format!("mp4.{}.part", crate::edit::new_id()));
        let result = transcode(source, &tmp, &mut progress).and_then(|()| Ok(std::fs::rename(&tmp, &path)?));
        if result.is_err() {
            std::fs::remove_file(&tmp).ok();
        }
        result?;
        remove_others(&path);
    }
    Ok(path)
}

/// Removes the proxies of earlier versions of this file, or of this format, and unfinished ones: nothing
/// reads them any more. Names are `<size>-<time>-<path hash>.<version>.mp4`.
fn remove_others(path: &Path) {
    let source = |name: &str| name.split('.').next().and_then(|key| key.rsplit('-').next()).map(str::to_owned);
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return;
    };
    let lock = format!("{name}.lock");
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let other = entry.file_name().to_string_lossy().into_owned();
        if other != name && other != lock && source(&other) == source(&name) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// Decodes on the GPU where FFmpeg can, a few parts of the video at once, and in software where it cannot or the
/// GPU fails on a frame. Both give the same frames. A GPU a hold took away fails the copy, for `hold::again_after_hold`.
fn transcode(source: &Path, out: &Path, progress: &mut impl FnMut(f32) -> Result<()>) -> Result<()> {
    let holds = hold::count();
    let stopped = Cell::new(false);
    let mut report = |p| progress(p).inspect_err(|_| stopped.set(true));
    match on_gpu(source, &mut report) {
        Ok((decoders, starts)) => match encode(decoders, &starts, out, &mut report) {
            Err(e) if !stopped.get() && hold::count() == holds => {
                log::warn!("Decoding {} in software: {e:#}", source.display())
            }
            done => return done,
        },
        Err(e) if stopped.get() => return Err(e),
        Err(_) => {}
    }
    encode(vec![VideoDecoder::open(source)?], &[i64::MIN], out, &mut report)
}

/// FFmpeg hands the GPU's decoder one frame of a video at a time. Two parts at once nearly double what it decodes
/// (4K HEVC on an M4 Pro: 150 frames a second, 280 with two); a third adds little and takes another encoder's
/// memory.
const PARTS_AT_ONCE: usize = 2;
/// Long clips use larger parts to avoid tearing down and reopening the encoder every 2 s; short clips stay at 2 s
/// so both decoders still share the work.
fn part_us(duration: i64) -> i64 {
    (duration / (PARTS_AT_ONCE as i64 * 2)).clamp(2_000_000, 10_000_000)
}
/// A decoder starts a part at most this many parts after the one being written, so however slow one part is, no
/// more than this many later parts wait for it in memory.
const PARTS_AHEAD: usize = 2;

/// GPU decoders for the parts of the video, and where the parts start.
fn on_gpu(source: &Path, progress: &mut impl FnMut(f32) -> Result<()>) -> Result<(Vec<VideoDecoder>, Vec<i64>)> {
    let first = VideoDecoder::open_hardware(source)?;
    // A phone has one decoder for 4K. On Windows a decoder of 4K takes about half a gigabyte of the graphics card's
    // memory, and how many an old card holds is unknown. So their video is one part.
    if PHONE || cfg!(windows) {
        return Ok((vec![first], vec![i64::MIN]));
    }
    let starts = part_starts(source, progress)?;
    let mut decoders = vec![first];
    for _ in 1..PARTS_AT_ONCE.min(starts.len()) {
        decoders.push(VideoDecoder::open_hardware(source)?);
    }
    Ok((decoders, starts))
}

/// The times the parts of a video start at: the first at its start, the others at a keyframe, where decoding
/// needs nothing of the part before. A seek there can still decode a few frames of the part before, which
/// `decode_parts` drops. A long video takes a while to look through, so Stop is heard here too.
fn part_starts(source: &Path, progress: &mut impl FnMut(f32) -> Result<()>) -> Result<Vec<i64>> {
    let mut file = VideoDecoder::open(source)?;
    let duration = file.duration_us();
    let step = part_us(duration);
    let mut starts = vec![i64::MIN];
    for target in (1..).map(|i| i * step).take_while(|t| *t < duration) {
        progress(0.0)?;
        if let Some(t) = file.keyframe_at(target)
            && t > (*starts.last().unwrap()).max(0)
        {
            starts.push(t);
        }
    }
    Ok(starts)
}

/// Encoded frames of one part, in order.
struct Batch {
    part: usize,
    /// The encoder's, with the first frame of the part.
    parameters: Option<ff::codec::Parameters>,
    packets: Vec<ff::Packet>,
    last: bool,
}

/// What a decoder thread hands its encoder thread.
enum Decoded {
    Frame(usize, i64, frame::Video),
    End(usize),
}

/// Decodes, scales and encodes the parts of the video that start at `starts`, each decoder with its own encoder,
/// and writes their frames in order. A part encoded separately starts with a keyframe and needs the same stream
/// headers.
fn encode(
    decoders: Vec<VideoDecoder>,
    starts: &[i64],
    out: &Path,
    progress: &mut impl FnMut(f32) -> Result<()>,
) -> Result<()> {
    let codec = encoder().context("Preview proxies need an H.264 encoder")?;
    let duration = decoders[0].duration_us().max(1);
    let frame_us = decoders[0].frame_duration_us;
    let mut octx = ff::format::output_as(out, "mp4").with_context(|| format!("Cannot create {}", out.display()))?;
    let (next, written) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let (done, stop) = (AtomicI64::new(0), AtomicBool::new(false));
    // When writing falls behind, the encoders wait after a few frames instead of their frames piling up here.
    let (batches, encoded) = mpsc::sync_channel::<Result<Batch>>(8);
    std::thread::scope(|scope| {
        for mut decoder in decoders {
            // Decoding waits for the decoder, scaling and encoding for the CPU: on threads of their own they overlap.
            let (frames, decoded) = mpsc::sync_channel(2);
            let (next, written, done, stop) = (&next, &written, &done, &stop);
            scope.spawn(move || {
                if let Err(e) = decode_parts(&mut decoder, starts, duration, next, written, done, stop, &frames) {
                    frames.send(Err(e)).ok();
                }
            });
            let batches = batches.clone();
            scope.spawn(move || {
                if let Err(e) = encode_parts(decoded, codec, frame_us, &batches) {
                    batches.send(Err(e)).ok();
                }
            });
        }
        drop(batches);
        // Writing drops `encoded` when it ends, so an encoder waiting to hand over a frame stops too.
        let result =
            write_parts(encoded, &mut octx, codec, starts.len(), frame_us, duration, &done, &written, progress);
        if result.is_err() {
            stop.store(true, Ordering::Relaxed);
        }
        result
    })
}

/// Decodes the next part no other decoder took, until none is left: its frames from its start up to the next
/// part's, the first part's from the start of the file.
#[allow(clippy::too_many_arguments)]
fn decode_parts(
    decoder: &mut VideoDecoder,
    starts: &[i64],
    duration: i64,
    next: &AtomicUsize,
    written: &AtomicUsize,
    done: &AtomicI64,
    stop: &AtomicBool,
    frames: &mpsc::SyncSender<Result<Decoded>>,
) -> Result<()> {
    loop {
        let part = next.fetch_add(1, Ordering::Relaxed);
        let Some(&start) = starts.get(part) else { return Ok(()) };
        while part > written.load(Ordering::Relaxed) + PARTS_AHEAD {
            if stop.load(Ordering::Relaxed) {
                bail!("Stopped");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let end = starts.get(part + 1).copied().unwrap_or(i64::MAX);
        if start != i64::MIN {
            decoder.seek(start)?;
        }
        let (mut last, mut reached) = (i64::MIN, start.max(0));
        while let Some((t, f)) = decoder.next_frame()? {
            if stop.load(Ordering::Relaxed) {
                bail!("Stopped");
            }
            if t >= end {
                break;
            }
            // A frame at the time of the one before is never shown, and H.264 needs rising times.
            if t < start || t <= last {
                continue;
            }
            last = t;
            done.fetch_add(t.max(reached) - reached, Ordering::Relaxed);
            reached = t.max(reached);
            if frames.send(Ok(Decoded::Frame(part, t, f))).is_err() {
                // The encoder failed and said why.
                return Ok(());
            }
        }
        done.fetch_add(end.min(duration).max(reached) - reached, Ordering::Relaxed);
        if frames.send(Ok(Decoded::End(part))).is_err() {
            return Ok(());
        }
    }
}

/// On one thread, scaling 4K held up both the decoder and the encoder; more than two gain nothing (docs/PERFORMANCE.md).
const SCALING_THREADS: i64 = 2;

/// What a scaler was built for: source format and size, destination size, matrix and full range.
type ScalerKey = (Pixel, u32, u32, u32, u32, color::Space, bool);

/// Scales and encodes the decoded frames, each part with an encoder of its own. The scaler and its destination frame
/// are reused across parts.
fn encode_parts(
    decoded: mpsc::Receiver<Result<Decoded>>,
    codec: ff::Codec,
    frame_us: i64,
    batches: &mpsc::SyncSender<Result<Batch>>,
) -> Result<()> {
    let send = |batch| batches.send(Ok(batch)).map_err(|_| anyhow::anyhow!("Stopped"));
    let mut encoder = None;
    let mut scaler: Option<(ScalerKey, Scaler, frame::Video)> = None;
    for message in decoded {
        match message? {
            Decoded::Frame(part, t, mut f) => {
                let mut parameters = None;
                // The encoder reads every frame at the size it was opened with, so one of another size, as in a
                // recorded call, is scaled to that too.
                let (enc, (w, h)) = match &mut encoder {
                    Some((enc, size)) => (enc, *size),
                    None => {
                        let opened = open_encoder(codec, &f, frame_us)?;
                        parameters = Some(ff::codec::Parameters::from(&opened));
                        let (enc, size) = encoder.insert((opened, proxy_size(&f)));
                        (enc, *size)
                    }
                };
                if f.format() == Pixel::YUV420P && f.width() == w && f.height() == h {
                    f.set_pts(Some(t));
                    // The original's frame types would be forced on the encoder, which places its own keyframes.
                    f.set_kind(ff::util::picture::Type::None);
                    enc.send_frame(&f)?;
                } else {
                    let key = (f.format(), f.width(), f.height(), w, h, matrix(&f), is_full_range(&f));
                    if scaler.as_ref().is_none_or(|(cached, ..)| *cached != key) {
                        let (format, sw, sh, _, _, space, full) = key;
                        // Only the size and bit depth change: the same matrix and range on both sides.
                        let colours = [(sws_colorspace(space), full); 2];
                        let to = (Pixel::YUV420P, w, h);
                        let flags = scaling::Flags::BILINEAR;
                        let made = Scaler::on_threads(SCALING_THREADS, (format, sw, sh), to, flags, colours)?;
                        scaler = Some((key, made, frame::Video::new(Pixel::YUV420P, w, h)));
                    }
                    let (_, scaler, yuv) = scaler.as_mut().expect("scaler was just built");
                    scaler.run(&f, yuv)?;
                    yuv.set_pts(Some(t));
                    enc.send_frame(yuv)?;
                }
                send(Batch { part, parameters, packets: receive_packets(enc), last: false })?;
            }
            Decoded::End(part) => {
                let mut packets = Vec::new();
                if let Some((mut enc, _)) = encoder.take() {
                    enc.send_eof()?;
                    packets = receive_packets(&mut enc);
                }
                send(Batch { part, parameters: None, packets, last: true })?;
            }
        }
    }
    Ok(())
}

/// Writes the parts' frames in order as they come, and reports progress while it waits.
#[allow(clippy::too_many_arguments)]
fn write_parts(
    rx: mpsc::Receiver<Result<Batch>>,
    octx: &mut ff::format::context::Output,
    codec: ff::Codec,
    parts: usize,
    frame_us: i64,
    duration: i64,
    done: &AtomicI64,
    written: &AtomicUsize,
    progress: &mut impl FnMut(f32) -> Result<()>,
) -> Result<()> {
    let (mut part, mut waiting) = (0, std::collections::BTreeMap::<usize, Vec<Batch>>::new());
    let mut header: Option<Vec<u8>> = None;
    while part < parts {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(batch) => {
                let batch = batch?;
                waiting.entry(batch.part).or_default().push(batch);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("A part of the preview proxy was not made"),
        }
        while let Some(batches) = waiting.remove(&part) {
            let mut finished = false;
            for batch in batches {
                if let Some(parameters) = &batch.parameters {
                    match &header {
                        None => header = Some(start_stream(octx, codec, parameters)?),
                        Some(first) if *first != extradata(parameters) => {
                            bail!("The parts of the preview proxy need different stream headers")
                        }
                        Some(_) => {}
                    }
                }
                let time_base = octx.stream(0).map(|s| s.time_base()).unwrap_or(TIME_BASE.into());
                for mut packet in batch.packets {
                    packet.set_stream(0);
                    // Every frame but the last lasts until the next one; the muxer takes the last one's from here.
                    packet.set_duration(frame_us);
                    packet.rescale_ts(TIME_BASE, time_base);
                    packet.write(octx)?;
                }
                finished |= batch.last;
            }
            if !finished {
                break;
            }
            part += 1;
            written.store(part, Ordering::Relaxed);
        }
        progress(done.load(Ordering::Relaxed) as f32 / duration as f32)?;
    }
    if header.is_none() {
        bail!("The video has no frames");
    }
    octx.write_trailer()?;
    Ok(())
}

fn extradata(parameters: &ff::codec::Parameters) -> Vec<u8> {
    unsafe {
        let p = parameters.as_ptr();
        if (*p).extradata.is_null() {
            return Vec::new();
        }
        std::slice::from_raw_parts((*p).extradata, (*p).extradata_size as usize).to_vec()
    }
}

fn start_stream(
    octx: &mut ff::format::context::Output,
    codec: ff::Codec,
    parameters: &ff::codec::Parameters,
) -> Result<Vec<u8>> {
    let mut stream = octx.add_stream(codec)?;
    stream.set_parameters(parameters.clone());
    stream.set_time_base(TIME_BASE);
    // The edit list that starts the picture after the sound is in the movie's units, by default milliseconds.
    let mut header = ff::Dictionary::new();
    header.set("movie_timescale", &TIME_BASE.1.to_string());
    octx.write_header_with(header)?;
    Ok(extradata(parameters))
}

fn receive_packets(enc: &mut ff::encoder::video::Encoder) -> Vec<ff::Packet> {
    let mut packets = Vec::new();
    let mut packet = ff::Packet::empty();
    while enc.receive_packet(&mut packet).is_ok() {
        packets.push(std::mem::replace(&mut packet, ff::Packet::empty()));
    }
    packets
}

/// The proxy's size for a frame: at most `SHORT_SIDE` on its shorter side, even each way.
fn proxy_size(f: &frame::Video) -> (u32, u32) {
    let scale = (SHORT_SIDE as f64 / f.width().min(f.height()) as f64).min(1.0);
    let even = |v: u32| ((v as f64 * scale / 2.0).round() as u32).max(1) * 2;
    (even(f.width()), even(f.height()))
}

/// The encoder, with the colours of the original's first frame.
fn open_encoder(codec: ff::Codec, f: &frame::Video, frame_us: i64) -> Result<ff::encoder::video::Encoder> {
    let (w, h) = proxy_size(f);
    // Named, so the smaller proxy is not shown with the matrix guessed for its own height.
    let (space, full) = (matrix(f), is_full_range(f));
    let mut enc = ff::codec::context::Context::new_with_codec(codec).encoder().video()?;
    enc.set_width(w);
    enc.set_height(h);
    enc.set_format(Pixel::YUV420P);
    enc.set_time_base(TIME_BASE);
    enc.set_frame_rate(Some((1_000_000, frame_us.clamp(1, i32::MAX as i64) as i32)));
    enc.set_gop(GOP);
    enc.set_max_b_frames(0);
    enc.set_colorspace(space);
    enc.set_color_range(if full { color::Range::JPEG } else { color::Range::MPEG });
    unsafe {
        let ctx = enc.as_mut_ptr();
        (*ctx).color_primaries = f.color_primaries().into();
        (*ctx).color_trc = f.color_transfer_characteristic().into();
    }
    // MP4 keeps the stream headers once, not before every keyframe. FFmpeg's MediaCodec encoder has none to give before
    // it encodes; MP4 takes them from its first packet.
    if codec.name() != "h264_mediacodec" {
        enc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let mut options = ff::Dictionary::new();
    if codec.name() == "libx264" {
        options.set("preset", "veryfast");
        options.set("tune", "fastdecode");
        options.set("crf", "20");
        // Four threads, eight cores for the two parts at once: 10 minutes of 1080p phone HEVC on an M4 Pro take 40 s
        // instead of 58 s with two (docs/PERFORMANCE.md). Decoding the original for the preview meanwhile takes about
        // a quarter of a core. A processor of fewer than eight cores keeps half of them for the preview.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        options.set("threads", &(cores / 2).clamp(1, 4).to_string());
    } else {
        // A phone's encoder takes a bit rate in place of a quality.
        let pixels = f64::from(w) * f64::from(h) * 1e6 / frame_us.max(1) as f64;
        enc.set_bit_rate((pixels * crate::export::hardware_bits_per_pixel(20, false)) as usize);
    }
    enc.open_with(options).context("Opening the H.264 encoder for the preview proxy failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_grow_with_the_length_of_the_clip() {
        assert_eq!(part_us(1_000_000), 2_000_000);
        assert_eq!(part_us(8_000_000), 2_000_000);
        assert_eq!(part_us(12_000_000), 3_000_000);
        assert_eq!(part_us(60_000_000), 10_000_000);
        assert_eq!(part_us(120_000_000), 10_000_000);
    }
}
