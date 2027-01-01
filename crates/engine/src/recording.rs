//! Writes a screen recording as it happens: pictures of the screen become a silent H.264 video of one size, each shown
//! from the moment the system drew it, up to sixty a second, which decodes on every computer Nuzky runs on.

use std::path::Path;
use std::sync::mpsc;
use std::thread::JoinHandle;

use anyhow::{Context as _, Result, anyhow, ensure};
use ff::software::scaling;
use ff::util::{color, format::Pixel, frame};
use ffmpeg_next as ff;

use crate::media::{Scaler, init};

const TIME_BASE: (i32, i32) = (1, 90_000);
/// Pictures waiting to be encoded. The reader waits for room past that, so a short hiccup drops none.
const QUEUE: usize = 4;

/// A picture of the screen, 8 bits each of blue, green, red and an unused one.
pub struct Picture<'a> {
    pub pixels: &'a [u8],
    /// Bytes from one row to the next.
    pub stride: usize,
    pub width: u32,
    pub height: u32,
}

impl Picture<'_> {
    /// A frame of the top left `width` x `height` of it that points to its own pixels. It must not outlive them.
    unsafe fn framed(&self, (width, height): (u32, u32)) -> Result<frame::Video> {
        use ff::ffi::*;
        unsafe extern "C" fn kept(_: *mut std::ffi::c_void, _: *mut u8) {}
        let needed = self.stride * (height as usize - 1) + width as usize * 4;
        ensure!(
            width <= self.width
                && height <= self.height
                && self.stride >= width as usize * 4
                && self.pixels.len() >= needed,
            "The picture of the screen is smaller than its size"
        );
        let mut frame = frame::Video::empty();
        // SAFETY: the fields of a new frame. Marked read only, so nothing writes into the borrowed pixels.
        unsafe {
            let f = frame.as_mut_ptr();
            let pixels = self.pixels.as_ptr().cast_mut();
            let flags = AV_BUFFER_FLAG_READONLY as i32;
            (*f).buf[0] = av_buffer_create(pixels, self.pixels.len() as _, Some(kept), std::ptr::null_mut(), flags);
            ensure!(!(*f).buf[0].is_null(), "No memory for a picture of the screen");
            (*f).data[0] = pixels;
            (*f).linesize[0] = self.stride as i32;
            (*f).format = AVPixelFormat::AV_PIX_FMT_BGR0 as i32;
            (*f).width = width as i32;
            (*f).height = height as i32;
        }
        Ok(frame)
    }
}

/// Where a picture of `size` goes in a video of `video`: left, top, width and height in pixels. One that is no longer
/// the video's size, as of a window resized while it is recorded, fits inside on black.
pub fn placed(size: (u32, u32), video: (u32, u32)) -> [u32; 4] {
    if even(size) == video {
        return [0, 0, video.0, video.1];
    }
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let scale = (f64::from(video.0) / w).min(f64::from(video.1) / h);
    let side = |v: f64, most: u32| (((v * scale / 2.0).round() as u32) * 2).clamp(2, most);
    let (width, height) = (side(w, video.0), side(h, video.1));
    [(video.0 - width) / 4 * 2, (video.1 - height) / 4 * 2, width, height]
}

/// H.264 takes only even sides; a picture with an odd one loses its last row or column.
pub fn even((width, height): (u32, u32)) -> (u32, u32) {
    ((width & !1).max(2), (height & !1).max(2))
}

/// A picture, or the one before again, and when it shows, in microseconds from the first.
type Shown = (i64, Option<frame::Video>);

/// Converts pictures as they come and encodes them on a thread of its own.
pub struct Writer {
    queue: Option<mpsc::SyncSender<Shown>>,
    /// Frames the encoder is done with.
    spare: mpsc::Receiver<frame::Video>,
    thread: Option<JoinHandle<Result<()>>>,
    scaler: Option<(Scaler, (u32, u32))>,
    size: (u32, u32),
    /// How often a picture had to wait for room in the queue.
    waits: u32,
}

impl Writer {
    /// A video for pictures of `size`, which it keeps when a later picture has another.
    pub fn create(path: &Path, size: (u32, u32)) -> Result<Writer> {
        let size = even(size);
        let mut encoding = Encoding::create(path, size)?;
        let (queue, pictures) = mpsc::sync_channel::<Shown>(QUEUE);
        let (done, spare) = mpsc::channel();
        let thread = std::thread::Builder::new().name("nuzky-screen-encoder".into()).spawn(move || {
            let mut shown = Ok(());
            for (at_us, picture) in pictures {
                if let Some(picture) = picture {
                    done.send(std::mem::replace(&mut encoding.frame, picture)).ok();
                }
                shown = encoding.show(at_us);
                if shown.is_err() {
                    break;
                }
            }
            encoding.finish().and(shown)
        })?;
        Ok(Writer { queue: Some(queue), spare, thread: Some(thread), scaler: None, size, waits: 0 })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Whether this computer encodes slower than the pictures come.
    pub fn behind(&self) -> bool {
        self.waits >= 10
    }

    /// Shows `picture`, or the one before it again, from `at_us` on, after every moment given before.
    pub fn show(&mut self, at_us: i64, picture: Option<&Picture>) -> Result<()> {
        let shown = (at_us, picture.map(|picture| self.draw(picture)).transpose()?);
        let queue = self.queue.as_ref().context("The recording is finished")?;
        let gone = || anyhow!("The encoder stopped");
        match queue.try_send(shown) {
            Ok(()) => Ok(()),
            Err(mpsc::TrySendError::Full(shown)) => {
                self.waits += 1;
                queue.send(shown).map_err(|_| gone())
            }
            Err(mpsc::TrySendError::Disconnected(_)) => Err(gone()),
        }
    }

    fn draw(&mut self, picture: &Picture) -> Result<frame::Video> {
        let [left, top, width, height] = placed((picture.width, picture.height), self.size);
        let whole = (width, height) == self.size;
        let from = if whole { self.size } else { (picture.width, picture.height) };
        if self.scaler.as_ref().is_none_or(|(_, have)| *have != from) {
            let colours = [(ff::ffi::SWS_CS_DEFAULT, true), (ff::ffi::SWS_CS_ITU709, false)];
            let (source, video) = ((Pixel::BGRZ, from.0, from.1), (Pixel::YUV420P, width, height));
            self.scaler = Some((Scaler::new(source, video, scaling::Flags::BILINEAR, colours)?, from));
        }
        let (scaler, _) = self.scaler.as_mut().context("The picture of the screen cannot be converted")?;
        let mut video = self.spare.try_recv().unwrap_or_else(|_| blank(self.size));
        // SAFETY: a frame the encoder may still read gets planes of its own.
        let writable = unsafe { ff::ffi::av_frame_make_writable(video.as_mut_ptr()) };
        ensure!(writable >= 0, "No memory for a picture of the screen");
        // SAFETY: dropped at the end of this function, before the picture.
        let source = unsafe { picture.framed(from)? };
        if whole {
            scaler.run(&source, &mut video)?;
            return Ok(video);
        }
        let mut drawn = frame::Video::new(Pixel::YUV420P, width, height);
        scaler.run(&source, &mut drawn)?;
        black(&mut video);
        for (plane, shift) in [(0, 0), (1, 1), (2, 1)] {
            let (stride, from) = (video.stride(plane), drawn.stride(plane));
            let (left, width) = ((left >> shift) as usize, (width >> shift) as usize);
            let rows = video.data_mut(plane).chunks_mut(stride).skip((top >> shift) as usize);
            for (to, row) in rows.zip(drawn.data(plane).chunks(from).take((height >> shift) as usize)) {
                to[left..left + width].copy_from_slice(&row[..width]);
            }
        }
        Ok(video)
    }

    /// Waits for the pictures given so far and completes the file, which holds what came before an error.
    pub fn finish(mut self) -> Result<()> {
        self.queue = None;
        let thread = self.thread.take().context("The recording is finished")?;
        thread.join().map_err(|_| anyhow!("The encoder of the recording crashed"))?
    }
}

struct Encoding {
    octx: ff::format::context::Output,
    encoder: ff::encoder::video::Encoder,
    frame: frame::Video,
    last: i64,
}

impl Encoding {
    fn create(path: &Path, size: (u32, u32)) -> Result<Encoding> {
        init();
        let codec = ff::encoder::find_by_name("libx264").context("This FFmpeg has no libx264")?;
        let mut octx = ff::format::output(path)?;
        let mut enc = ff::codec::context::Context::new_with_codec(codec).encoder().video()?;
        enc.set_width(size.0);
        enc.set_height(size.1);
        enc.set_format(Pixel::YUV420P);
        enc.set_time_base(TIME_BASE);
        enc.set_frame_rate(Some((60, 1)));
        enc.set_gop(60);
        enc.set_max_b_frames(0);
        enc.set_colorspace(color::Space::BT709);
        enc.set_color_range(color::Range::MPEG);
        // SAFETY: plain fields of the encoder, set before it opens.
        unsafe {
            let ctx = enc.as_mut_ptr();
            (*ctx).color_primaries = color::Primaries::BT709.into();
            (*ctx).color_trc = color::TransferCharacteristic::BT709.into();
        }
        enc.set_flags(ff::codec::Flags::GLOBAL_HEADER);
        // The app being recorded needs the processor more than the file needs to be small.
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut options = ff::Dictionary::new();
        // The quicker preset keeps up with sixty 4K pictures a second where the other lost a third of them, and makes
        // files twice as large.
        let (preset, crf) = if size.0 * size.1 > 2560 * 1440 { ("ultrafast", "20") } else { ("superfast", "18") };
        options.set("preset", preset);
        options.set("crf", crf);
        options.set("threads", &(cores / 2).clamp(1, 8).to_string());
        let encoder = enc.open_with(options).context("Opening the H.264 encoder failed")?;
        let mut stream = octx.add_stream(codec)?;
        stream.set_parameters(&encoder);
        stream.set_time_base(TIME_BASE);
        octx.write_header()?;
        Ok(Encoding { octx, encoder, frame: blank(size), last: -1 })
    }

    fn show(&mut self, at_us: i64) -> Result<()> {
        self.last = (at_us * i64::from(TIME_BASE.1) / 1_000_000).max(self.last + 1);
        self.frame.set_pts(Some(self.last));
        self.encoder.send_frame(&self.frame)?;
        self.receive()
    }

    fn receive(&mut self) -> Result<()> {
        let mut packet = ff::Packet::empty();
        while self.encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(0);
            let time_base = self.octx.stream(0).context("The video has no stream")?.time_base();
            packet.rescale_ts(TIME_BASE, time_base);
            packet.write_interleaved(&mut self.octx)?;
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        self.encoder.send_eof()?;
        self.receive()?;
        self.octx.write_trailer()?;
        Ok(())
    }
}

fn blank((width, height): (u32, u32)) -> frame::Video {
    let mut frame = frame::Video::new(Pixel::YUV420P, width, height);
    frame.set_color_space(color::Space::BT709);
    frame.set_color_range(color::Range::MPEG);
    black(&mut frame);
    frame
}

fn black(frame: &mut frame::Video) {
    frame.data_mut(0).fill(16);
    frame.data_mut(1).fill(128);
    frame.data_mut(2).fill(128);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_keeps_its_size_and_time_when_the_window_changes_and_the_screen_rests() {
        let path = std::env::temp_dir().join(format!("recording-{}.mov", crate::edit::new_id()));
        let show = |writer: &mut Writer, at: i64, (w, h): (u32, u32), bgr: [u8; 3]| {
            let pixels = [bgr[0], bgr[1], bgr[2], 0].repeat((w * h) as usize);
            writer.show(at, Some(&Picture { pixels: &pixels, stride: w as usize * 4, width: w, height: h })).unwrap();
        };
        let mut writer = Writer::create(&path, (641, 361)).unwrap();
        show(&mut writer, 0, (641, 361), [0, 0, 255]);
        show(&mut writer, 16_700, (641, 361), [0, 0, 255]);
        // Nothing moved for a second, then the window got as high as wide.
        show(&mut writer, 1_000_000, (400, 400), [255, 0, 0]);
        writer.show(2_000_000, None).unwrap();
        writer.finish().unwrap();
        let asset = crate::media::probe(&path, "r".into()).unwrap();
        assert_eq!((asset.width, asset.height), (640, 360));
        assert!((2_000_000..2_050_000).contains(&asset.duration_us), "{}", asset.duration_us);
        assert_eq!(placed((400, 400), (640, 360)), [140, 0, 360, 360]);
        let pixel = |at: &str, x: u32| {
            let out = std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-i"])
                .arg(&path)
                .args(["-vf", &format!("fps=100,trim=start={at},crop=2:2:{x}:180"), "-frames:v", "1"])
                .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
                .output()
                .unwrap();
            [out.stdout[0], out.stdout[1], out.stdout[2]]
        };
        let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 6);
        assert!(near(pixel("0.9", 320), [255, 0, 0]), "{:?}", pixel("0.9", 320));
        assert!(near(pixel("1.5", 320), [0, 0, 255]), "{:?}", pixel("1.5", 320));
        assert!(near(pixel("1.5", 40), [0, 0, 0]), "{:?}", pixel("1.5", 40));
        std::fs::remove_file(&path).unwrap();
    }
}
