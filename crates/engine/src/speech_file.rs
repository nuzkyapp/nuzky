//! The sound of a media file as a small file a speech recogniser elsewhere reads: mono FLAC at 16 kHz, in the file's own
//! time from its first sample.

use std::path::Path;

use anyhow::{Context, Result};
use ffmpeg_next as ff;

use crate::audio::{Pcm, ensure_pcm};
use crate::model::{Asset, CHANNELS, SAMPLE_RATE};

const RATE: u32 = 16_000;
const STEP: usize = (SAMPLE_RATE / RATE) as usize;
/// The reach of the low-pass filter to each side, in samples at 48 kHz.
const REACH: usize = 48;
const CUTOFF_HZ: f64 = 7_400.0;

/// Writes the sound of `asset` to `out`. An error from `progress`, which hears the share done, stops it.
pub fn write(cache_dir: &Path, asset: &Asset, out: &Path, mut progress: impl FnMut(f32) -> Result<()>) -> Result<()> {
    let pcm = Pcm::open(&ensure_pcm(cache_dir, asset, |part| progress(part * 0.7))?)?;
    let written = encode(pcm.samples(), out, &mut |part| progress(0.7 + part * 0.3));
    if written.is_err() {
        std::fs::remove_file(out).ok();
    }
    written
}

fn encode(stereo: &[f32], out: &Path, progress: &mut dyn FnMut(f32) -> Result<()>) -> Result<()> {
    let codec = ff::encoder::find_by_name("flac").context("FFmpeg has no FLAC encoder")?;
    let mut file = ff::format::output_as(out, "flac").with_context(|| format!("Cannot create {}", out.display()))?;
    let mut encoder = ff::codec::context::Context::new_with_codec(codec).encoder().audio()?;
    let base = (1, RATE as i32);
    encoder.set_rate(RATE as i32);
    encoder.set_channel_layout(ff::ChannelLayout::MONO);
    encoder.set_format(ff::format::Sample::I16(ff::format::sample::Type::Packed));
    encoder.set_time_base(base);
    if file.format().flags().contains(ff::format::Flags::GLOBAL_HEADER) {
        encoder.set_flags(ff::codec::Flags::GLOBAL_HEADER);
    }
    let mut encoder = encoder.open_as(codec).context("Opening the FLAC encoder failed")?;
    let mut stream = file.add_stream(codec)?;
    stream.set_parameters(&encoder);
    stream.set_time_base(base);
    file.write_header()?;
    let drain = |encoder: &mut ff::encoder::Audio, file: &mut ff::format::context::Output| -> Result<()> {
        let to = file.stream(0).context("The file has no stream")?.time_base();
        let mut packet = ff::Packet::empty();
        while encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(0);
            packet.rescale_ts(base, to);
            packet.write_interleaved(file)?;
        }
        Ok(())
    };
    let filter = low_pass();
    let total = (stereo.len() / CHANNELS).div_ceil(STEP);
    let size = (encoder.frame_size() as usize).max(1);
    let mut at = 0;
    while at < total {
        let samples = size.min(total - at);
        let mut frame = ff::frame::Audio::new(encoder.format(), samples, ff::ChannelLayout::MONO);
        frame.set_rate(RATE);
        frame.set_pts(Some(at as i64));
        for (i, sample) in frame.plane_mut::<i16>(0).iter_mut().enumerate() {
            *sample = to_16_bits(filtered(stereo, (at + i) * STEP, &filter));
        }
        encoder.send_frame(&frame)?;
        drain(&mut encoder, &mut file)?;
        at += samples;
        progress(at as f32 / total as f32)?;
    }
    encoder.send_eof()?;
    drain(&mut encoder, &mut file)?;
    file.write_trailer()?;
    Ok(())
}

fn low_pass() -> Vec<f32> {
    use std::f64::consts::PI;
    let tap = |k: i64| {
        let (x, turn) = (k as f64, 2.0 * CUTOFF_HZ / f64::from(SAMPLE_RATE));
        let sinc = if k == 0 { turn } else { (PI * turn * x).sin() / (PI * x) };
        sinc * (0.5 + 0.5 * (PI * x / (REACH as f64 + 1.0)).cos())
    };
    let taps: Vec<f64> = (-(REACH as i64)..=REACH as i64).map(tap).collect();
    let sum: f64 = taps.iter().sum();
    taps.into_iter().map(|tap| (tap / sum) as f32).collect()
}

fn filtered(stereo: &[f32], centre: usize, filter: &[f32]) -> f32 {
    let frames = stereo.len() / CHANNELS;
    let first = centre.saturating_sub(REACH);
    let past = (centre + REACH + 1).min(frames);
    let taps = &filter[first + REACH - centre..];
    let mono = stereo[first * CHANNELS..past * CHANNELS].as_chunks::<CHANNELS>().0;
    mono.iter().zip(taps).map(|(frame, tap)| frame.iter().sum::<f32>() / CHANNELS as f32 * tap).sum()
}

fn to_16_bits(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16
}
