//! VA-API, through which Linux encodes on AMD and Intel graphics. Unlike the other hardware encoders in FFmpeg it takes
//! only pictures that are on the card already, so this opens the card and copies them there.

use std::ffi::CString;
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail, ensure};
use ff::ffi::{self, AVBufferRef};
use ff::{format::Pixel, frame};
use ffmpeg_next as ff;

/// Every graphics card that draws without a screen, in the order the system numbers them.
pub(crate) fn cards() -> Vec<PathBuf> {
    let entries = std::fs::read_dir("/dev/dri").into_iter().flatten().flatten().map(|entry| entry.path());
    let mut cards: Vec<_> = entries
        .filter(|path| path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("renderD")))
        .collect();
    cards.sort();
    cards
}

/// Memory of one card for pictures of one size and format.
pub(crate) struct Surfaces(*mut AVBufferRef);

// SAFETY: FFmpeg counts the references to a buffer atomically, and nothing else here holds this one.
unsafe impl Send for Surfaces {}

impl Drop for Surfaces {
    fn drop(&mut self) {
        // SAFETY: the reference is this value's own.
        unsafe { ffi::av_buffer_unref(&mut self.0) };
    }
}

impl Surfaces {
    pub(crate) fn new(card: &std::path::Path, pixel: Pixel, (w, h): (u32, u32)) -> Result<Self> {
        let name = CString::new(card.to_string_lossy().as_bytes()).context("The card's name")?;
        // SAFETY: each pointer is checked before it is read, and the device is given up once the frames hold it.
        unsafe {
            let mut device = std::ptr::null_mut();
            let kind = ffi::AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI;
            let opened = ffi::av_hwdevice_ctx_create(&mut device, kind, name.as_ptr(), std::ptr::null_mut(), 0);
            if opened < 0 {
                bail!("{} has no VA-API driver: {}", card.display(), ff::Error::from(opened));
            }
            let surfaces = Self(ffi::av_hwframe_ctx_alloc(device));
            ffi::av_buffer_unref(&mut device);
            ensure!(!surfaces.0.is_null(), "Out of memory");
            let frames = (*surfaces.0).data.cast::<ffi::AVHWFramesContext>();
            (*frames).format = Pixel::VAAPI.into();
            (*frames).sw_format = pixel.into();
            (*frames).width = w as i32;
            (*frames).height = h as i32;
            let ready = ffi::av_hwframe_ctx_init(surfaces.0);
            if ready < 0 {
                bail!("{} holds no {w}×{h} pictures: {}", card.display(), ff::Error::from(ready));
            }
            Ok(surfaces)
        }
    }

    /// Has an encoder that is not open yet take its pictures from here.
    pub(crate) fn give(&self, encoder: &mut ff::encoder::video::Video) -> Result<()> {
        encoder.set_format(Pixel::VAAPI);
        // SAFETY: the encoder frees the reference it is given.
        unsafe {
            let own = ffi::av_buffer_ref(self.0);
            ensure!(!own.is_null(), "Out of memory");
            (*encoder.as_mut_ptr()).hw_frames_ctx = own;
        }
        Ok(())
    }

    /// `picture` on the card, with its time and colours.
    pub(crate) fn copy(&self, picture: &frame::Video) -> Result<frame::Video> {
        let mut copy = frame::Video::empty();
        // SAFETY: both frames are FFmpeg's own, and the copy takes its memory from these surfaces.
        unsafe {
            let done = match ffi::av_hwframe_get_buffer(self.0, copy.as_mut_ptr(), 0) {
                0.. => ffi::av_hwframe_transfer_data(copy.as_mut_ptr(), picture.as_ptr(), 0),
                failed => failed,
            };
            let done = if done < 0 { done } else { ffi::av_frame_copy_props(copy.as_mut_ptr(), picture.as_ptr()) };
            if done < 0 {
                bail!("The graphics card did not take a picture: {}", ff::Error::from(done));
            }
        }
        Ok(copy)
    }
}

/// Puts right what the drivers write. They fill up a bit rate the picture does not need with empty data. And the card
/// encodes whole blocks of HEVC, whose size Mesa before 26 writes for the picture's: a 1080p video would be 1088 high with
/// garbage in the last rows.
pub(crate) struct Tidy(*mut ffi::AVBSFContext);

// SAFETY: nothing else holds the filter.
unsafe impl Send for Tidy {}

impl Drop for Tidy {
    fn drop(&mut self) {
        // SAFETY: the filter is this value's own.
        unsafe { ffi::av_bsf_free(&mut self.0) };
    }
}

impl Tidy {
    /// For the stream that starts with the packet `first` and shows `w` × `h`.
    pub(crate) fn new(first: &ff::Packet, hevc: bool, (w, h): (u32, u32)) -> Result<Self, ff::Error> {
        let (codec, filters) = if hevc {
            let (wide, high) = coded_size(first).ok_or(ff::Error::InvalidData)?;
            let (Some(right), Some(bottom)) = (wide.checked_sub(w), high.checked_sub(h)) else {
                return Err(ff::Error::InvalidData);
            };
            let crop = format!("crop_left=0:crop_top=0:crop_right={right}:crop_bottom={bottom}");
            (ffi::AVCodecID::AV_CODEC_ID_HEVC, format!("hevc_metadata={crop},filter_units=remove_types=38"))
        } else {
            (ffi::AVCodecID::AV_CODEC_ID_H264, "filter_units=remove_types=12".into())
        };
        let filters = CString::new(filters).map_err(|_| ff::Error::InvalidData)?;
        let mut tidy = Self(std::ptr::null_mut());
        // SAFETY: the list is there once it is parsed, and it is freed with this value.
        unsafe {
            done(ffi::av_bsf_list_parse_str(filters.as_ptr(), &mut tidy.0))?;
            (*(*tidy.0).par_in).codec_type = ffi::AVMediaType::AVMEDIA_TYPE_VIDEO;
            (*(*tidy.0).par_in).codec_id = codec;
            done(ffi::av_bsf_init(tidy.0))?;
        }
        Ok(tidy)
    }

    pub(crate) fn apply(&mut self, packet: &mut ff::Packet) -> Result<(), ff::Error> {
        use ff::packet::Mut;
        // SAFETY: the filters take the packet's data and give one packet back for each.
        unsafe {
            done(ffi::av_bsf_send_packet(self.0, packet.as_mut_ptr()))?;
            done(ffi::av_bsf_receive_packet(self.0, packet.as_mut_ptr()))
        }
    }
}

fn done(code: i32) -> Result<(), ff::Error> {
    if code < 0 { Err(ff::Error::from(code)) } else { Ok(()) }
}

/// The size of the whole blocks in the HEVC stream that starts with `first`.
fn coded_size(first: &ff::Packet) -> Option<(u32, u32)> {
    let data = first.data()?;
    // SAFETY: the parser only reads the packet, and both it and its context are freed here.
    unsafe {
        let codec = ffi::avcodec_find_decoder(ffi::AVCodecID::AV_CODEC_ID_HEVC);
        let mut context = ffi::avcodec_alloc_context3(codec);
        let parser = ffi::av_parser_init(ffi::AVCodecID::AV_CODEC_ID_HEVC as _);
        let mut size = None;
        if !context.is_null() && !parser.is_null() {
            (*parser).flags |= ffi::PARSER_FLAG_COMPLETE_FRAMES;
            let (mut out, mut length) = (std::ptr::null_mut(), 0);
            let none = ffi::AV_NOPTS_VALUE;
            let read = data.len() as i32;
            ffi::av_parser_parse2(parser, context, &mut out, &mut length, data.as_ptr(), read, none, none, 0);
            size = Some(((*parser).coded_width as u32, (*parser).coded_height as u32)).filter(|size| size.0 > 0);
        }
        if !parser.is_null() {
            ffi::av_parser_close(parser);
        }
        ffi::avcodec_free_context(&mut context);
        size
    }
}
