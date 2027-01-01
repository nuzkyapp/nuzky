use crate::qa_support::*;
use nuzky_engine::{
    Renderer, Wait,
    export::{ExportOptions, export},
    media::{Transfer, VideoDecoder},
    proxy,
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
};

/// Size the proxy and the original are compared at, in stored orientation.
const SMALL: (u32, u32) = (480, 270);

/// A phone clip: HEVC 10 bit HLG, 2560x1440 stored and shown portrait, at variable frame rate (jittered
/// 30 fps, then 12 fps), with B-frames, and with the picture starting 101.667 ms after the sound. Its second
/// keyframe, at 1.4 s, splits it into two parts where the GPU makes the proxy.
fn phone_clip(d: &Path) -> Option<PathBuf> {
    if !has_encoder("libx265") {
        return None;
    }
    let stored = d.join("stored.mov");
    let times = "setpts='(61+if(lt(N,24),N*20+eq(mod(N,4),1)*7,480+(N-24)*50))/600/TB'";
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=2560x1440:r=30:d=1.6",
            "-f",
            "lavfi",
            "-i",
            "sine=f=440:r=48000:d=3",
            "-vf",
            &format!("settb=1/600,{times},scale=out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le"),
            "-fps_mode",
            "vfr",
            "-enc_time_base",
            "1/600",
            "-c:v",
            "libx265",
            "-preset",
            "ultrafast",
            "-x265-params",
            "pools=2:frame-threads=1:log-level=error:keyint=30:bframes=3:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited",
            "-tag:v",
            "hvc1",
            "-video_track_timescale",
            "600",
            "-c:a",
            "aac",
        ],
        &stored,
    );
    let path = d.join("phone.mov");
    ff(
        &["-display_rotation", "-90", "-i", stored.to_str().unwrap(), "-c", "copy", "-video_track_timescale", "600"],
        &path,
    );
    Some(path)
}

fn frame_times(mut decoder: VideoDecoder) -> Vec<i64> {
    std::iter::from_fn(|| decoder.next_frame().unwrap().map(|(t, _)| t)).collect()
}

fn render(project: &nuzky_engine::Project, renderer: &mut Renderer, t: i64) -> Vec<u8> {
    renderer.render(project, t, 270, 480, Wait::Exact, false).unwrap()
}

/// The most any picture of the proxy differs from FFmpeg's of the original, whose colours `scale` names. Checks that
/// the proxy has all its frames, at the times FFmpeg reads.
fn worst_error(source: &Path, proxy: &Path, scale: &str, transfer: Transfer) -> f64 {
    let reference = pts(source);
    assert_eq!(frame_times(VideoDecoder::open_proxy(proxy).unwrap()), reference, "proxy frame times");
    let (w, h) = SMALL;
    let truth = run(Command::new("ffmpeg")
        .args(["-v", "error", "-noautorotate", "-i"])
        .arg(source)
        .args(["-vf", &format!("scale={w}:{h}:flags=bilinear:{scale},format=rgba")])
        .args(["-f", "rawvideo", "-fps_mode", "passthrough", "-"]))
    .stdout;
    let size = (w * h * 4) as usize;
    assert_eq!(truth.len(), size * reference.len());
    let mut decoder = VideoDecoder::open_proxy(proxy).unwrap();
    let mut worst = 0f64;
    for i in 0..reference.len() {
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        let rgba = decoder.convert(&f, t, w, h).unwrap();
        assert_eq!(rgba.transfer, transfer, "frame {i} keeps its transfer");
        worst = worst.max(mae(&rgba.data, &truth[i * size..(i + 1) * size]));
    }
    worst
}

#[test]
fn proxy_keeps_the_frame_times_colours_and_orientation_and_export_never_reads_it() {
    let d = dir("proxy");
    let Some(clip) = phone_clip(&d) else { return };
    let project = project(&clip, 2_700_000);
    // The app knows files by the absolute path the import stored, and so are their proxies.
    let source = PathBuf::from(&project.assets[0].path);
    let cache = d.join("cache");
    std::fs::remove_dir_all(&cache).ok();
    assert!(proxy::wanted(&source).unwrap(), "HEVC from a phone previews from a proxy");
    let small = d.join("small.mp4");
    ff(&["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=0.2", "-c:v", "libx264", "-threads", "2"], &small);
    assert!(!proxy::wanted(&small).unwrap(), "small H.264 decodes fast enough");

    // A stopped job leaves nothing behind.
    assert!(proxy::ensure_proxy(&cache, &source, |_| anyhow::bail!("CANCELLED: stop")).is_err());
    let left: Vec<_> = std::fs::read_dir(cache.join("proxy")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(left.iter().all(|name| name.to_string_lossy().ends_with(".lock")), "{left:?}");

    let made = proxy::ensure_proxy(&cache, &source, |_| Ok(())).unwrap();
    assert_eq!(proxy::ready(&cache, &source), Some(made.clone()));
    let stream = &info(&made)["streams"][0];
    assert_eq!(
        (stream["codec_name"].as_str(), stream["width"].as_u64(), stream["height"].as_u64()),
        (Some("h264"), Some(1920), Some(1080))
    );
    assert_eq!(stream["has_b_frames"].as_u64(), Some(0));

    // The proxy has the original's frames at the original's times, as FFmpeg reads them, and its pictures match
    // FFmpeg's of the original, HLG and its BT.2020 matrix included.
    let reference = pts(&source);
    assert_eq!(reference.len(), 48);
    assert_eq!(frame_times(VideoDecoder::open(&source).unwrap()), reference);
    let worst = worst_error(&source, &made, "in_color_matrix=bt2020:in_range=limited", Transfer::Hlg);
    assert!(worst < 2.5, "proxy pixels differ from FFmpeg's original by MAE {worst:.2}");

    // The preview from the proxy shows what it shows from the original: turned upright and tone mapped.
    assert_eq!((project.assets[0].width, project.assets[0].height, project.assets[0].rotation), (1440, 2560, 90));
    let (mut original, mut preview) = (Renderer::new().unwrap(), Renderer::new().unwrap());
    preview.use_proxies(cache.clone());
    for t in [0, 100_000, 433_333, 1_000_000, 2_650_000] {
        let error = mae(&render(&project, &mut preview, t), &render(&project, &mut original, t));
        assert!(error < 2.0, "preview at {t} us differs from the original's by MAE {error:.2}");
    }

    // Swap in a proxy that is plainly another picture: the preview shows it, export still shows the file.
    let magenta = d.join("magenta.mp4");
    ff(&["-f", "lavfi", "-i", "color=magenta:s=192x108:r=30:d=3", "-c:v", "libx264", "-threads", "2"], &magenta);
    drop(preview);
    std::fs::rename(&magenta, &made).unwrap();
    let mut fresh = Renderer::new().unwrap();
    fresh.use_proxies(cache.clone());
    let centre = (240 * 270 + 135) * 4;
    let shown = render(&project, &mut fresh, 1_000_000)[centre..centre + 3].to_vec();
    assert!(shown[0] > 200 && shown[1] < 60 && shown[2] > 200, "the preview reads the proxy: {shown:?}");
    let options = ExportOptions {
        resolution: Some(270),
        preset: "ultrafast".into(),
        replace_existing: true,
        ..ExportOptions::default()
    };
    let (with, without) = (d.join("with-proxy.mp4"), d.join("without-proxy.mp4"));
    export(&project, &cache, &with, &options, &AtomicBool::new(false), |_| {}).unwrap();
    export(&project, &d.join("cache-without"), &without, &options, &AtomicBool::new(false), |_| {}).unwrap();
    assert!(raw(&with, &[]) == raw(&without, &[]), "export reads the original whether a proxy exists or not");
}

/// The 8-bit video phones record beside HDR: H.264 and HEVC at a variable frame rate, turned upright, with B-frames.
#[test]
fn proxy_of_8_bit_phone_video_has_the_pictures_ffmpeg_decodes() {
    let d = dir("proxy-8-bit");
    let cache = d.join("cache");
    std::fs::remove_dir_all(&cache).ok();
    for (encoder, tag) in [("libx264", "avc1"), ("libx265", "hvc1")] {
        if !has_encoder(encoder) {
            continue;
        }
        let (stored, clip) = (d.join(format!("{encoder}-stored.mov")), d.join(format!("{encoder}.mov")));
        let times = "settb=1/600,setpts='if(lt(N,24),N*20+eq(mod(N,4),1)*7,480+(N-24)*50)'";
        let colours =
            ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"];
        let encode = ["-c:v", encoder, "-preset", "ultrafast", "-bf", "3", "-g", "30", "-tag:v", tag];
        let vf = format!("{times},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p");
        let input = ["-f", "lavfi", "-i", "testsrc2=s=2560x1440:r=30:d=1.6", "-vf", &vf];
        let rate = ["-fps_mode", "vfr", "-enc_time_base", "1/600", "-video_track_timescale", "600"];
        ff(&[&input[..], &rate, &encode, &colours].concat(), &stored);
        ff(&["-display_rotation", "-90", "-i", stored.to_str().unwrap(), "-c", "copy"], &clip);
        let made = proxy::ensure_proxy(&cache, &clip, |_| Ok(())).unwrap();
        let worst = worst_error(&clip, &made, "in_color_matrix=bt709:in_range=limited", Transfer::Sdr);
        assert!(worst < 2.5, "{encoder}: proxy pixels differ from FFmpeg's original by MAE {worst:.2}");
    }
}

/// A recorded call changes its size on the way, as the connection allows. The proxy shows all of every picture, as the
/// original and its export do, and reads nothing past a smaller one.
#[test]
fn proxy_of_a_video_that_changes_its_size_shows_whole_pictures() {
    if !has_encoder("libvpx-vp9") {
        return;
    }
    let d = dir("proxy-resized");
    let cache = d.join("cache");
    std::fs::remove_dir_all(&cache).ok();
    let part = |name: &str, size: &str| {
        let input = format!("testsrc2=s={size}:r=30:d=0.5");
        let encode = ["-pix_fmt", "yuv420p", "-colorspace", "bt709", "-c:v", "libvpx-vp9", "-deadline", "realtime"];
        ff(&[&["-f", "lavfi", "-i", &input][..], &encode].concat(), &d.join(name));
    };
    part("small.webm", "640x360");
    part("large.webm", "1280x720");
    let list = d.join("parts.txt");
    std::fs::write(&list, "file small.webm\nfile large.webm\nfile small.webm\n").unwrap();
    let clip = d.join("call.webm");
    ff(&["-f", "concat", "-i", list.to_str().unwrap(), "-c", "copy"], &clip);

    let made = proxy::ensure_proxy(&cache, &clip, |_| Ok(())).unwrap();
    let (mut original, mut copy) = (VideoDecoder::open(&clip).unwrap(), VideoDecoder::open_proxy(&made).unwrap());
    // Small enough that the detail a picture loses at the proxy's size does not count.
    let (w, h) = (160, 90);
    let mut frames = 0;
    while let Some((t, f)) = original.next_frame().unwrap() {
        let (at, g) = copy.next_frame().unwrap().expect("the proxy has every frame");
        assert_eq!(at, t);
        let error = mae(&copy.convert(&g, at, w, h).unwrap().data, &original.convert(&f, t, w, h).unwrap().data);
        assert!(error < 2.0, "the picture at {t} us differs by MAE {error:.2}");
        frames += 1;
    }
    assert_eq!(frames, 45);
}
