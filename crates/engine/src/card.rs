//! The pictures of a hardware video decoder: a Windows graphics card's, and a Mac's or a phone's in an export.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use ff::util::{format::Pixel, frame};
use ffmpeg_next as ff;

use crate::media::VideoDecoder;

/// Reads the pictures a Windows graphics card decoded, and compares some with the software decoder's: the first few of
/// the file, and a few again `CHECK_EVERY_US` or more away from the last ones, forwards or back. Windows computers and
/// Android phones have decoders and drivers of many makers and ages, and one that decodes wrongly reports no error,
/// while the copy or the export made from its pictures stays. Apple's ignores where a file crops its pictures on the
/// left or at the top, and changes the colours of one with transparency: that is wrong from the first picture, so the
/// first few are enough.
pub(crate) struct Card {
    path: PathBuf,
    /// Copied from the card, in its layout. New memory for every picture of 4K took longer than filling it.
    copied: frame::Video,
    /// Laid out as the software decoder's, and used again once nobody holds them.
    pictures: Vec<frame::Video>,
    /// The software decoder and how many more pictures to compare with it.
    software: Option<(VideoDecoder, usize)>,
    /// Where the last check started.
    checked_us: Option<i64>,
}

/// Enough for the frames between the first two a phone's encoder predicts from.
const CHECKED_FRAMES: usize = 5;
const CHECK_EVERY_US: u64 = 10_000_000;

impl Card {
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            copied: frame::Video::empty(),
            pictures: Vec::new(),
            software: None,
            checked_us: None,
        }
    }

    /// The picture of `f`, which is in the card's memory, with its time and colours.
    pub fn picture(&mut self, f: &frame::Video) -> Result<frame::Video> {
        let (w, h) = (f.width(), f.height());
        if (self.copied.width(), self.copied.height()) != (w, h) {
            self.copied = frame::Video::empty();
        }
        if unsafe { ff::ffi::av_hwframe_transfer_data(self.copied.as_mut_ptr(), f.as_ptr(), 0) } < 0 {
            bail!("Cannot read the picture of the graphics card");
        }
        let format = match self.copied.format() {
            Pixel::NV12 => Pixel::YUV420P,
            Pixel::P010LE => Pixel::YUV420P10LE,
            other => bail!("The graphics card gave a picture in {other:?}"),
        };
        let free = self.pictures.iter().position(|p| {
            (p.format(), p.width(), p.height()) == (format, w, h)
                && unsafe { ff::ffi::av_frame_is_writable(p.as_ptr().cast_mut()) } > 0
        });
        let free = free.unwrap_or_else(|| {
            self.pictures.push(frame::Video::new(format, w, h));
            self.pictures.len() - 1
        });
        lay_out(&self.copied, &mut self.pictures[free]);
        let mut picture = frame::Video::empty();
        unsafe {
            if ff::ffi::av_frame_ref(picture.as_mut_ptr(), self.pictures[free].as_ptr()) < 0
                || ff::ffi::av_frame_copy_props(picture.as_mut_ptr(), f.as_ptr()) < 0
            {
                bail!("Cannot keep the picture of the graphics card");
            }
        }
        Ok(picture)
    }

    /// Checks that a jump in the file cut short start again where it lands.
    pub fn jumped(&mut self) {
        if self.software.take().is_some() {
            self.checked_us = None;
        }
    }

    /// Errs when the card's picture at `t` is not the software decoder's.
    pub fn compare(&mut self, t: i64, card: &frame::Video) -> Result<()> {
        // MediaCodec does not say which pictures are keyframes.
        let starts = card.is_key() || cfg!(target_os = "android");
        let due = self
            .checked_us
            .is_none_or(|checked| !cfg!(target_vendor = "apple") && starts && t.abs_diff(checked) >= CHECK_EVERY_US);
        if due {
            let mut software = VideoDecoder::open(&self.path)?;
            software.seek(t)?;
            self.software = Some((software, CHECKED_FRAMES));
            self.checked_us = Some(t);
        }
        let Some((software, left)) = &mut self.software else { return Ok(()) };
        let mut plain = false;
        let same = loop {
            match software.next_frame()? {
                Some((at, _)) if at < t => {}
                Some((at, picture)) => {
                    plain = is_plain(&picture);
                    let planes =
                        matches!(card.format(), Pixel::NV12 | Pixel::P010LE).then(|| planar(card)).transpose()?;
                    break at == t && same_picture(planes.as_ref().unwrap_or(card), &picture);
                }
                None => break false,
            }
        };
        if !same {
            bail!("The graphics card's picture at {t} µs is not the software decoder's");
        }
        // One colour all over looks right however wrong it is decoded.
        *left -= usize::from(!plain);
        if *left == 0 {
            self.software = None;
        }
        Ok(())
    }
}

/// Lays a graphics card's picture out as the software decoder's, which swscale then converts to the same bytes: a card
/// interleaves the two chroma planes and keeps 10 bits in the upper ones of 16.
fn lay_out(card: &frame::Video, picture: &mut frame::Video) {
    let ten_bits = picture.format() == Pixel::YUV420P10LE;
    let bytes = if ten_bits { 2 } else { 1 };
    let sample = |s: [u8; 2]| (u16::from_le_bytes(s) >> 6).to_le_bytes();
    for plane in 0..3 {
        let (width, stride) = (picture.plane_width(plane) as usize * bytes, picture.stride(plane));
        let source = plane.min(1);
        let rows = card.data(source).chunks_exact(card.stride(source));
        for (to, from) in picture.data_mut(plane).chunks_exact_mut(stride).zip(rows) {
            let to = &mut to[..width];
            match (plane, ten_bits) {
                (0, false) => to.copy_from_slice(&from[..width]),
                (0, true) => {
                    for (to, from) in to.as_chunks_mut().0.iter_mut().zip(from.as_chunks().0) {
                        *to = sample(*from);
                    }
                }
                (_, false) => {
                    for (to, from) in to.iter_mut().zip(from.as_chunks::<2>().0) {
                        *to = from[plane - 1];
                    }
                }
                (_, true) => {
                    let first = 2 * (plane - 1);
                    for (to, from) in to.as_chunks_mut().0.iter_mut().zip(from.as_chunks::<4>().0) {
                        *to = sample([from[first], from[first + 1]]);
                    }
                }
            }
        }
    }
}

/// Whether the picture's brightness is the same everywhere.
fn is_plain(f: &frame::Video) -> bool {
    let bytes = if f.format() == Pixel::YUV420P10LE { 2 } else { 1 };
    let width = f.width() as usize * bytes;
    let data = f.data(0);
    let first = &data[..bytes];
    data.chunks_exact(f.stride(0)).all(|row| row[..width].chunks_exact(bytes).all(|sample| sample == first))
}

/// The picture `f`, in NV12 or P010, with its chroma in two planes, as the software decoder gives it.
pub(crate) fn planar(f: &frame::Video) -> Result<frame::Video> {
    let format = if f.format() == Pixel::P010LE { Pixel::YUV420P10LE } else { Pixel::YUV420P };
    let mut picture = frame::Video::new(format, f.width(), f.height());
    lay_out(f, &mut picture);
    if unsafe { ff::ffi::av_frame_copy_props(picture.as_mut_ptr(), f.as_ptr()) } < 0 {
        bail!("Cannot keep what the picture says about itself");
    }
    Ok(picture)
}

/// Whether two pictures have the same samples.
fn same_picture(card: &frame::Video, software: &frame::Video) -> bool {
    let bytes = match (card.format(), software.format()) {
        (Pixel::YUV420P, Pixel::YUV420P | Pixel::YUVJ420P) => 1,
        (Pixel::YUV420P10LE, Pixel::YUV420P10LE) => 2,
        _ => return false,
    };
    (card.width(), card.height()) == (software.width(), software.height())
        && (0..3).all(|plane| {
            let width = card.plane_width(plane) as usize * bytes;
            let rows = card.data(plane).chunks_exact(card.stride(plane));
            rows.zip(software.data(plane).chunks_exact(software.stride(plane)))
                .all(|(card, software)| card[..width] == software[..width])
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ff::software::scaling;

    /// The picture as a graphics card gives it, laid out again as the software decoder's.
    fn through_a_card(f: &frame::Video) -> frame::Video {
        let format = if f.format() == Pixel::YUV420P10LE { Pixel::P010LE } else { Pixel::NV12 };
        let (w, h) = (f.width(), f.height());
        let mut card = frame::Video::new(format, w, h);
        scaling::Context::get(f.format(), w, h, format, w, h, scaling::Flags::POINT)
            .unwrap()
            .run(f, &mut card)
            .unwrap();
        let mut picture = frame::Video::new(f.format(), w, h);
        lay_out(&card, &mut picture);
        assert!(unsafe { ff::ffi::av_frame_copy_props(picture.as_mut_ptr(), f.as_ptr()) } >= 0);
        picture
    }

    #[test]
    fn a_graphics_card_that_decodes_wrongly_is_noticed_at_the_start_and_later_in_the_file() {
        crate::media::init();
        for (name, encode) in [
            ("8.mp4", ["-c:v", "libx264", "-pix_fmt", "yuv420p"]),
            ("10.mov", ["-c:v", "libx265", "-pix_fmt", "yuv420p10le"]),
        ] {
            let path = std::env::temp_dir().join(format!("nuzky-card-{}-{name}", std::process::id()));
            let encoded = std::process::Command::new("ffmpeg")
                .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=322x182:r=10:d=12"])
                .args(encode)
                .args(["-g", "20", "-bf", "3", "-threads", "2"])
                .arg(&path)
                .status();
            if !encoded.is_ok_and(|status| status.success()) {
                eprintln!("skipping {name}: ffmpeg or its encoder is unavailable");
                continue;
            }
            // Decodes the file as a card would, with one sample of the frame at `broken` off by the least it can be.
            let decode = |broken: Option<usize>| -> Result<usize> {
                let mut decoder = VideoDecoder::open(&path)?;
                let mut card = Card::new(&path);
                let mut frames = 0;
                while let Some((t, f)) = decoder.next_frame()? {
                    let mut picture = through_a_card(&f);
                    if broken == Some(frames) {
                        let middle = picture.stride(2) * 40 + 100;
                        picture.data_mut(2)[middle] ^= 1;
                    }
                    card.compare(t, &picture)?;
                    frames += 1;
                }
                Ok(frames)
            };
            assert_eq!(decode(None).unwrap(), 120, "{name}: the right pictures pass");
            // Frame 100 is a keyframe 10 s into the file. A Mac's chip is checked only at the start.
            let later = [100, 100 + CHECKED_FRAMES - 1].into_iter().filter(|_| !cfg!(target_os = "macos"));
            for frame in [0, CHECKED_FRAMES - 1].into_iter().chain(later) {
                assert!(decode(Some(frame)).is_err(), "{name}: frame {frame} is wrong");
            }
            std::fs::remove_file(&path).ok();
        }
    }
}
