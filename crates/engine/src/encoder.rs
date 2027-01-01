//! The formats a video goes out in and the encoders that write them: software ones, and the hardware ones of the
//! computer or the phone where they open.

use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context as _, Result, anyhow};
use ff::util::{color, format::Pixel};
use ffmpeg_next as ff;

use crate::export::Quality;
use crate::media::init;
use crate::vaapi::{self, Surfaces, Tidy};

/// The format of an exported video.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    /// MP4 that plays everywhere.
    #[default]
    H264,
    /// MP4 for newer devices; its software encoder makes smaller files than H.264.
    Hevc,
    /// MP4 for the newest devices; its software encoder makes smaller files than H.264.
    Av1,
    /// MOV for another editor: ProRes 422 HQ, 422 or 422 LT by the quality, with 24-bit PCM sound.
    #[serde(rename = "prores_422")]
    Prores422,
    /// MOV for another editor with a transparent background: the canvas background is left out.
    #[serde(rename = "prores_4444")]
    Prores4444,
}

impl VideoCodec {
    pub const ALL: [Self; 5] = [Self::H264, Self::Hevc, Self::Av1, Self::Prores422, Self::Prores4444];

    pub fn label(self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::Hevc => "HEVC",
            Self::Av1 => "AV1",
            Self::Prores422 => "ProRes 422",
            Self::Prores4444 => "ProRes 4444",
        }
    }

    /// The extension of its files.
    pub fn ext(self) -> &'static str {
        if self.is_prores() { "mov" } else { "mp4" }
    }

    pub fn is_prores(self) -> bool {
        matches!(self, Self::Prores422 | Self::Prores4444)
    }

    /// Whether the canvas background is left out, so another editor sees through the video there.
    pub fn is_transparent(self) -> bool {
        self == Self::Prores4444
    }

    /// The software encoder, for a video its hardware encoder failed on.
    pub(crate) fn software(self) -> Option<ff::Codec> {
        let name = match self {
            Self::H264 => "libx264",
            Self::Hevc => "libx265",
            Self::Av1 => "libsvtav1",
            Self::Prores422 | Self::Prores4444 => "prores_ks",
        };
        let other = || Some(ff::encoder::find(ff::codec::Id::H264)?).filter(|c| self == Self::H264 && !is_hardware(c));
        ff::encoder::find_by_name(name).or_else(other)
    }

    /// Tried in this order; one that this FFmpeg has still opens only where the graphics chip and its driver do.
    fn hardware(self) -> &'static [&'static str] {
        match self {
            Self::H264 => &["h264_videotoolbox", "h264_nvenc", "h264_qsv", "h264_amf", "h264_vaapi", "h264_mediacodec"],
            Self::Hevc => &["hevc_videotoolbox", "hevc_nvenc", "hevc_qsv", "hevc_amf", "hevc_vaapi", "hevc_mediacodec"],
            Self::Av1 => &["av1_nvenc", "av1_qsv", "av1_amf"],
            Self::Prores422 | Self::Prores4444 => &["prores_videotoolbox"],
        }
    }
}

/// What encodes the video.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum EncoderChoice {
    /// The hardware encoder where there is one, but software for H.264 and HDR, which keep the picture of a hardware
    /// encoder in a much smaller file.
    #[default]
    Auto,
    Hardware,
    Software,
}

/// A video to encode: its format and its width, height and frame rate. HDR is always HEVC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub codec: VideoCodec,
    pub hdr: bool,
    pub size: (u32, u32, u32),
}

/// What one format offers for a video of one size, for the export dialog.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatOffer {
    pub codec: VideoCodec,
    pub hardware: bool,
    pub software: bool,
    /// The hardware encoder keeps a quality, as the software one does, and writes no more than that takes.
    pub by_quality: bool,
    /// Why this computer cannot write it, as a sentence for the user; absent when it can.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub unavailable: Option<String>,
}

impl Target {
    /// The matrix, primaries and transfer the file is written in.
    pub(crate) fn colors(&self) -> (color::Space, color::Primaries, color::TransferCharacteristic) {
        if self.hdr {
            (color::Space::BT2020NCL, color::Primaries::BT2020, color::TransferCharacteristic::ARIB_STD_B67)
        } else {
            (color::Space::BT709, color::Primaries::BT709, color::TransferCharacteristic::BT709)
        }
    }

    /// The encoder `choice` stands for here, or the other kind where that one is missing.
    pub(crate) fn encoder(&self, choice: EncoderChoice) -> Option<ff::Codec> {
        init();
        let hardware = match choice {
            EncoderChoice::Auto => self.codec != VideoCodec::H264 && !self.hdr,
            EncoderChoice::Hardware => true,
            EncoderChoice::Software => false,
        };
        if hardware {
            self.hardware().or_else(|| self.codec.software())
        } else {
            // A phone's only H.264 encoder is taken as it is: one refused while the app was in the background is not gone.
            let any = || ff::encoder::find(ff::codec::Id::H264).filter(|_| self.codec == VideoCodec::H264);
            self.codec.software().or_else(any).or_else(|| self.hardware())
        }
    }

    /// The first hardware encoder that opens for this video.
    pub(crate) fn hardware(&self) -> Option<ff::Codec> {
        init();
        let built = self.codec.hardware().iter().filter_map(|name| ff::encoder::find_by_name(name));
        built.into_iter().find(|codec| self.opens(*codec))
    }

    fn opens(&self, codec: ff::Codec) -> bool {
        if let Some(&(.., opens)) = known().iter().find(|(name, at, _)| name == codec.name() && at == self) {
            return opens;
        }
        let video = Video { target: *self, codec, rate: Rate::Quality(Quality::Recommended.crf()), speed: "medium" };
        let opened = video.open(false).and_then(|encoder| {
            drop(encoder);
            if video.on_card() { crate::export::check_picture(&video) } else { Ok(()) }
        });
        let opens = opened.inspect_err(|error| log::info!("No {} at {self:?}: {error:#}", codec.name())).is_ok();
        known().push((codec.name().to_owned(), *self, opens));
        opens
    }

    /// Takes the hardware encoder `codec` off for this video after it failed partway, so later exports and offers do
    /// without it.
    pub(crate) fn failed(&self, codec: ff::Codec) {
        let mut known = known();
        known.retain(|(name, at, _)| name != codec.name() || at != self);
        known.push((codec.name().to_owned(), *self, false));
    }

    /// Why this computer cannot write this video, as a sentence for the user; `None` when it can.
    pub fn unavailable(&self) -> Option<String> {
        if self.encoder(EncoderChoice::Auto).is_some() {
            return None;
        }
        let label = self.codec.label();
        let built = self.codec.hardware().iter().any(|name| ff::encoder::find_by_name(name).is_some());
        Some(if built {
            format!("This computer has no {label} encoder that works at this size and frame rate.")
        } else {
            format!("This copy of FFmpeg has no {label} encoder.")
        })
    }

    pub fn offer(&self) -> FormatOffer {
        let hardware = self.hardware();
        FormatOffer {
            codec: self.codec,
            hardware: hardware.is_some(),
            by_quality: hardware.is_some_and(|codec| on_card(&codec)),
            software: self.codec.software().is_some(),
            unavailable: self.unavailable(),
        }
    }
}

/// Which hardware encoders open for which videos.
type Known = Vec<(String, Target, bool)>;
static KNOWN: Mutex<Known> = Mutex::new(Vec::new());

fn known() -> MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn is_hardware(codec: &ff::Codec) -> bool {
    let kinds = ["_videotoolbox", "_nvenc", "_qsv", "_amf", "_vaapi", "_mediacodec"];
    kinds.iter().any(|kind| codec.name().ends_with(kind))
}

/// Whether the encoder takes only pictures that are on the graphics card.
fn on_card(codec: &ff::Codec) -> bool {
    codec.name().ends_with("_vaapi")
}

/// The context of an error the video encoder gave while opening or taking frames, so an export can tell it from a
/// source or disk failure and go on without a hardware encoder.
#[derive(Debug)]
pub struct VideoEncoderFailed;

impl std::fmt::Display for VideoEncoderFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The video encoder failed")
    }
}

/// How much of the picture the file keeps.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Rate {
    /// The x264 CRF of a `Quality`, which each encoder takes as what keeps about the same picture.
    Quality(u8),
    /// Bits per second on average.
    Bits(u32),
}

/// The x265 CRF that keeps the detail of x264 is about this much higher, in a smaller file.
const HEVC_CRF_OFFSET: u8 = 2;

/// The bits per pixel of each frame a hardware encoder writes for the quality x264 keeps at `crf`, as hardware
/// encoders take a bit rate and no CRF. Each gave Apple's encoders at least the VMAF of x264 at the CRF of each
/// `Quality` on four 1080p clips, three of people talking and one of a slow screen.
pub fn hardware_bits_per_pixel(crf: u8, hevc: bool) -> f64 {
    let (best, balanced, smaller) = if hevc { (0.19, 0.11, 0.056) } else { (0.26, 0.15, 0.085) };
    by_quality(crf, best, balanced, smaller)
}

/// The quantizer a VA-API encoder keeps for the quality x264 keeps at `crf`. By a bit rate AMD's wrote a quarter to a
/// half of it and a worse picture than x264 (docs/PERFORMANCE.md, Hardware encoding on Linux).
fn card_quantizer(crf: u8, hevc: bool) -> u8 {
    let (best, balanced, smaller) = if hevc { (22, 26, 29) } else { (18, 20, 25) };
    by_quality(crf, best, balanced, smaller)
}

/// So much finer are the pictures the others are made from, which still shots show for seconds.
const CARD_KEYFRAMES: f32 = -8.0;

fn by_quality<T>(crf: u8, best: T, balanced: T, smaller: T) -> T {
    if crf <= Quality::High.crf() {
        best
    } else if crf <= Quality::Recommended.crf() {
        balanced
    } else {
        smaller
    }
}

/// An open encoder, which takes pictures of the format `pixel`.
pub(crate) struct Encoder {
    pub encoder: ff::encoder::Video,
    pub pixel: Pixel,
    /// The card's memory each picture is copied to first, for an encoder that reads only from there.
    surfaces: Option<Surfaces>,
    tidy: Option<Tidy>,
}

impl Encoder {
    fn new(encoder: ff::encoder::Video, pixel: Pixel, surfaces: Option<Surfaces>) -> Self {
        Self { encoder, pixel, surfaces, tidy: None }
    }

    pub(crate) fn send(&mut self, picture: &ff::frame::Video) -> Result<()> {
        let copy = self.surfaces.as_ref().map(|surfaces| surfaces.copy(picture)).transpose()?;
        Ok(self.encoder.send_frame(copy.as_ref().unwrap_or(picture))?)
    }

    pub(crate) fn receive(&mut self, packet: &mut ff::Packet) -> Result<(), ff::Error> {
        self.encoder.receive_packet(packet)?;
        if self.surfaces.is_none() {
            return Ok(());
        }
        if self.tidy.is_none() {
            let size = (self.encoder.width(), self.encoder.height());
            self.tidy = Some(Tidy::new(packet, self.encoder.id() == ff::codec::Id::HEVC, size)?);
        }
        self.tidy.as_mut().map_or(Ok(()), |tidy| tidy.apply(packet))
    }
}

/// An encoder and what it is to write.
#[derive(Clone, Copy)]
pub(crate) struct Video<'a> {
    pub target: Target,
    pub codec: ff::Codec,
    pub rate: Rate,
    /// x264's speed preset.
    pub speed: &'a str,
}

impl Video<'_> {
    pub(crate) fn hardware(&self) -> bool {
        is_hardware(&self.codec)
    }

    pub(crate) fn on_card(&self) -> bool {
        on_card(&self.codec)
    }

    fn pixel(&self) -> Pixel {
        match (self.target.codec, self.hardware()) {
            (VideoCodec::Prores422, true) => Pixel::P210LE,
            (VideoCodec::Prores422, false) => Pixel::YUV422P10LE,
            (VideoCodec::Prores4444, true) => Pixel::AYUV64LE,
            (VideoCodec::Prores4444, false) => Pixel::YUVA444P10LE,
            // Hardware takes 10 bits only in P010.
            _ if self.target.hdr => {
                if self.hardware() {
                    Pixel::P010LE
                } else {
                    Pixel::YUV420P10LE
                }
            }
            _ if self.codec.name().ends_with("_qsv") || self.on_card() => Pixel::NV12,
            _ => Pixel::YUV420P,
        }
    }

    pub(crate) fn open(&self, global_header: bool) -> Result<Encoder> {
        let pixel = self.pixel();
        if !self.on_card() {
            return Ok(Encoder::new(self.open_with(None, false, global_header)?, pixel, None));
        }
        let (w, h, _) = self.target.size;
        let mut failed = anyhow!("This computer has no graphics card with VA-API");
        // Newer Intel graphics have only the encoder FFmpeg calls low power, and it takes that one only when told.
        for (card, low_power) in vaapi::cards().into_iter().flat_map(|card| [(card.clone(), false), (card, true)]) {
            let opened = Surfaces::new(&card, pixel, (w, h))
                .and_then(|surfaces| Ok((self.open_with(Some(&surfaces), low_power, global_header)?, surfaces)));
            match opened {
                Ok((encoder, surfaces)) => return Ok(Encoder::new(encoder, pixel, Some(surfaces))),
                Err(error) => failed = error.context(format!("{} does not encode this", card.display())),
            }
        }
        Err(failed)
    }

    fn open_with(
        &self,
        surfaces: Option<&Surfaces>,
        low_power: bool,
        global_header: bool,
    ) -> Result<ff::encoder::Video> {
        let Target { codec: format, hdr, size: (w, h, fps) } = self.target;
        let name = self.codec.name();
        let mut venc = ff::codec::context::Context::new_with_codec(self.codec).encoder().video()?;
        let (space, primaries, transfer) = self.target.colors();
        venc.set_width(w);
        venc.set_height(h);
        match surfaces {
            Some(surfaces) => surfaces.give(&mut venc)?,
            None => venc.set_format(self.pixel()),
        }
        venc.set_time_base((1, fps as i32));
        venc.set_frame_rate(Some((fps as i32, 1)));
        venc.set_colorspace(space);
        venc.set_color_range(color::Range::MPEG);
        unsafe {
            let ctx = venc.as_mut_ptr();
            (*ctx).color_primaries = primaries.into();
            (*ctx).color_trc = transfer.into();
            if format == VideoCodec::Hevc && self.hardware() {
                (*ctx).profile = if hdr { ff::ffi::AV_PROFILE_HEVC_MAIN_10 } else { ff::ffi::AV_PROFILE_HEVC_MAIN };
            }
        }
        // For a global header FFmpeg's MediaCodec encoder encodes a frame, ends the stream and flushes, after which
        // Android's own H.264 encoder takes no more frames; MP4 takes the parameter sets from the first packet instead.
        // AMD's driver writes others than the ones FFmpeg's VA-API encoder would put there, and HEVC is garbled with those.
        if global_header && !name.ends_with("_mediacodec") && !self.on_card() {
            venc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
        }
        let mut options = ff::Dictionary::new();
        if low_power {
            options.set("low_power", "1");
        }
        if format.is_prores() {
            let profile = match (format, self.rate) {
                (VideoCodec::Prores4444, _) => 4,
                (_, Rate::Quality(crf)) => by_quality(crf, 3, 2, 1),
                (_, Rate::Bits(_)) => 2,
            };
            options.set("profile", &format!("{profile}"));
            if !self.hardware() {
                // Final Cut Pro warns about ProRes that does not name Apple's encoder.
                options.set("vendor", "apl0");
                use ff::codec::threading::{Config, Type};
                venc.set_threading(Config { kind: Type::Frame, count: 0 });
            }
        } else if self.on_card() {
            match self.rate {
                Rate::Quality(crf) => {
                    options.set("rc_mode", "CQP");
                    options.set("qp", &card_quantizer(crf, format != VideoCodec::H264).to_string());
                    unsafe { (*venc.as_mut_ptr()).i_quant_offset = CARD_KEYFRAMES };
                }
                // Told an average and a peak, AMD's stops at a quality of its own, far under the bit rate.
                Rate::Bits(bits) => {
                    options.set("rc_mode", "CBR");
                    venc.set_bit_rate(bits as usize);
                    unsafe {
                        let ctx = venc.as_mut_ptr();
                        (*ctx).rc_max_rate = i64::from(bits);
                        (*ctx).rc_buffer_size = bits.saturating_mul(2).min(i32::MAX as u32) as i32;
                    }
                }
            }
        } else if self.hardware() {
            let bits = match self.rate {
                Rate::Bits(bits) => f64::from(bits),
                Rate::Quality(crf) => {
                    let pixels = f64::from(w) * f64::from(h) * f64::from(fps);
                    pixels * hardware_bits_per_pixel(crf, format != VideoCodec::H264)
                }
            };
            venc.set_bit_rate(bits as usize);
            if !name.ends_with("_videotoolbox") && !name.ends_with("_mediacodec") {
                // Without a peak these keep a constant bit rate, which starves the frames that move.
                unsafe {
                    let ctx = venc.as_mut_ptr();
                    (*ctx).rc_max_rate = (bits * 2.0) as i64;
                    (*ctx).rc_buffer_size = (bits * 2.0).min(f64::from(i32::MAX)) as i32;
                }
            }
        } else {
            let speed = match (name, self.speed) {
                ("libsvtav1", "ultrafast" | "superfast" | "veryfast") => "12",
                ("libsvtav1", _) => "8",
                (_, speed) => speed,
            };
            options.set("preset", speed);
            // Without loss H.264 takes a profile few players have.
            if name == "libx264" && !matches!(self.rate, Rate::Quality(0)) {
                options.set("profile", "high");
            }
            if name == "libx265" {
                options.set("x265-params", "log-level=error");
            }
            match self.rate {
                Rate::Bits(bits) => {
                    venc.set_bit_rate(bits as usize);
                    if name == "libsvtav1" {
                        // On its own it went half over the bit rate on a few seconds of a phone held by hand.
                        venc.set_gop(fps * 2);
                        options.set("svtav1-params", "overshoot-pct=0:maxsection-pct=120");
                    }
                }
                Rate::Quality(crf) => {
                    // Within 1 VMAF of x264 on three of four clips, of people talking and of a phone held by hand.
                    let crf = match format {
                        VideoCodec::Hevc => crf.saturating_add(HEVC_CRF_OFFSET),
                        VideoCodec::Av1 => by_quality(crf, 22, 32, 40),
                        _ => crf,
                    };
                    options.set("crf", &crf.to_string());
                }
            }
        }
        venc.open_with(options).with_context(|| format!("Opening the {name} encoder failed"))
    }

    /// The sentence for a format nothing here writes.
    pub(crate) fn missing(target: &Target) -> anyhow::Error {
        anyhow!("FORMAT_UNAVAILABLE: {}", target.unavailable().unwrap_or_default())
    }
}
