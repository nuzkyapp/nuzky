mod qa_support;
use nuzky_engine::{
    Renderer, Wait,
    media::{VideoDecoder, decode_size, probe},
    model::*,
    worker::{Missed, Patience, VideoWorker},
};
use qa_support::*;
use std::{
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

fn check_seek(path: &Path, extra_times: &[i64]) {
    let timestamps = pts(path);
    let a = probe(path, "seek".into()).unwrap();
    let truth = raw(path, &[]);
    let frame_len = (a.width * a.height * 4) as usize;
    assert_eq!(truth.len() / frame_len, timestamps.len());
    let mut decoder = VideoDecoder::open_for_seeking(path).unwrap();
    let mut worker = VideoWorker::spawn_for_seeking(path.into());
    let mut rng = Rng(0xCAFE_1234);
    let mut times = vec![0, 1, *timestamps.last().unwrap()];
    times.extend(extra_times);
    for _ in 0..12 {
        let index = (rng.next() as usize) % (timestamps.len() - 1);
        times.extend([timestamps[index], timestamps[index + 1] - 1]);
    }
    let mut failures = Vec::new();
    for t in times {
        let expected = timestamps.iter().rposition(|&p| p <= t).unwrap();
        decoder.seek(t).unwrap();
        let mut candidate = None;
        while let Some((ts, frame)) = decoder.next_frame().unwrap() {
            if ts > t {
                break;
            }
            candidate = Some((ts, frame));
        }
        if let Some((ts, frame)) = candidate {
            let rgba = decoder.convert(&frame, ts, a.width, a.height).unwrap();
            let error = mae(&rgba.data, &truth[expected * frame_len..(expected + 1) * frame_len]);
            if ts != timestamps[expected] || error > 1.0 {
                failures.push(format!("decoder t={t}: pts={ts} expected={} MAE={error}", timestamps[expected]));
            }
        } else {
            failures.push(format!("decoder t={t}: no candidate"));
        }
        let rgba = worker.get(t, (a.width, a.height), false, until_decoded(), false).unwrap().expect("worker frame");
        let error = mae(&rgba.data, &truth[expected * frame_len..(expected + 1) * frame_len]);
        if !worker.exact || rgba.t_us != timestamps[expected] || error > 1.0 {
            failures.push(format!(
                "worker t={t}: pts={} expected={} exact={} MAE={error}",
                rgba.t_us, timestamps[expected], worker.exact
            ));
        }
    }
    assert!(failures.is_empty(), "{}\n{}", path.display(), failures.join("\n"));
}

#[test]
fn cfr_h264_long_gop_b_frames_seek_matches_ffmpeg_pts_and_pixels() {
    if !available() {
        return;
    }
    let d = dir("seek-cfr");
    let mut failures = Vec::new();
    for rate in ["25", "30000/1001", "30", "60"] {
        let path = d.join(format!("counter-{}.mp4", rate.replace('/', "_")));
        ff(
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("testsrc2=size=96x64:rate={rate}:duration={}", if rate == "25" { 10.4 } else { 3.0 }),
                "-vf",
                "drawtext=text='%{n}':x=4:y=4:fontsize=22:fontcolor=white:box=1:boxcolor=black",
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-g",
                "250",
                "-bf",
                "3",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
            ],
            &path,
        );
        if std::panic::catch_unwind(|| check_seek(&path, &[])).is_err() {
            failures.push(rate);
        }
    }
    assert!(failures.is_empty(), "Failed rates: {failures:?}");
}
#[test]
fn vfr_and_hevc_10_bit_seek_matches_ffmpeg() {
    if !available() {
        return;
    }
    let d = dir("seek-vfr-hevc");
    let encoders = run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"]));
    let has_x265 = String::from_utf8_lossy(&encoders.stdout).contains("libx265");
    let mut failures = Vec::new();
    for hevc in [false, true] {
        let path = d.join(if hevc { "hevc10.mp4" } else { "vfr.mp4" });
        let filter = "drawtext=text='%{n}':x=4:y=4:fontsize=22:fontcolor=white:box=1:boxcolor=black,setpts='if(lt(N,20),N/(30*TB),(20/30+(N-20)/12)/TB)'";
        let vaapi_filter = format!("{filter},format=p010le,hwupload");
        let mut args =
            vec!["-f", "lavfi", "-i", "testsrc2=size=96x64:rate=30:duration=2", "-vf", filter, "-fps_mode", "vfr"];
        if hevc && has_x265 {
            // Centre-sited chroma: from FFmpeg 9.1 the CLI places the usual left-sited chroma where the file says, half
            // a pixel from where the engine's swscale context, which takes every file as centre-sited, draws it.
            args.extend([
                "-c:v",
                "libx265",
                "-x265-params",
                "pools=1:frame-threads=1:keyint=250:bframes=3:chromaloc=1:log-level=error",
                "-pix_fmt",
                "yuv420p10le",
            ]);
        } else if hevc {
            args[5] = &vaapi_filter;
            args.splice(0..0, ["-vaapi_device", "/dev/dri/renderD128"]);
            args.extend(["-c:v", "hevc_vaapi", "-profile:v", "main10"]);
        } else {
            args.extend(["-c:v", "libx264", "-threads", "2", "-g", "250", "-bf", "3"]);
        }
        ff(&args, &path);
        if std::panic::catch_unwind(|| check_seek(&path, &[])).is_err() {
            failures.push(hevc);
        }
    }
    assert!(failures.is_empty(), "Failed HEVC flags {failures:?}");
}
/// HEVC whose pictures decode row by row on several threads (wavefronts, as Apple's encoder and x265 write them) lands
/// on the same frames as FFmpeg after every seek, also with B-frames.
#[test]
fn hevc_with_wavefronts_seeks_match_ffmpeg() {
    if !available() {
        return;
    }
    let encoders =
        String::from_utf8_lossy(&run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout).into_owned();
    let d = dir("seek-hevc-wavefronts");
    let source = ["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=30:duration=2"];
    let mut checked = 0;
    if encoders.contains("libx265") {
        let path = d.join("x265.mp4");
        ff(&[&source[..], &["-c:v", "libx265", "-x265-params", "keyint=30:bframes=3:log-level=error"]].concat(), &path);
        check_seek(&path, &[]);
        checked += 1;
    }
    if encoders.contains("hevc_videotoolbox") {
        let path = d.join("apple.mov");
        // GitHub's macOS runners have no hardware HEVC encoder; NV12 lets Apple's software one skip the pixel
        // conversion inside VideoToolbox, which fails there too (-12905).
        ff(
            &[
                &source[..],
                &[
                    "-c:v",
                    "hevc_videotoolbox",
                    "-allow_sw",
                    "1",
                    "-pix_fmt",
                    "nv12",
                    "-b:v",
                    "4M",
                    "-g",
                    "30",
                    "-tag:v",
                    "hvc1",
                ],
            ]
            .concat(),
            &path,
        );
        check_seek(&path, &[]);
        checked += 1;
    }
    if checked == 0 {
        eprintln!("SKIP: ffmpeg without an HEVC encoder");
    }
}
#[test]
fn rotation_display_matrices_match_ffmpeg_autorotate() {
    if !available() {
        return;
    }
    let d = dir("rotation");
    let source = d.join("base.mp4");
    ff(&["-f", "lavfi", "-i", "testsrc2=size=96x64:rate=25:duration=0.2", "-c:v", "libx264", "-threads", "2"], &source);
    let mut renderer = Renderer::new().unwrap();
    for angle in [90, 180, 270] {
        let path = d.join(format!("rotate-{angle}.mp4"));
        ff(&["-display_rotation", &angle.to_string(), "-i", source.to_str().unwrap(), "-c", "copy"], &path);
        assert!(
            info(&path)["streams"][0]["side_data_list"].as_array().is_some_and(|a| !a.is_empty()),
            "fixture has no display matrix"
        );
        let p = project(&path, 200_000);
        let (w, h) = if angle == 180 { (96, 64) } else { (64, 96) };
        assert_eq!((p.assets[0].width, p.assets[0].height), (w, h));
        assert_eq!(p.assets[0].rotation, (360 - angle) % 360);
        let got = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
        let expected = raw(&path, &["-frames:v", "1"]);
        let error = mae(&got, &expected);
        assert!(error < 3.0, "rotation {angle}: pixel MAE={error}");
    }
}
#[test]
fn odd_tiny_and_4k_frames_decode_without_corruption() {
    if !available() {
        return;
    }
    let d = dir("sizes");
    for (w, h) in [(1, 1), (3, 5), (1080, 1918), (3840, 2160)] {
        let p = d.join(format!("{w}x{h}.{}", if w == 3840 { "mp4" } else { "png" }));
        if w == 3840 {
            ff(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    "color=white:s=3840x2160:r=25",
                    "-frames:v",
                    "1",
                    "-c:v",
                    "libx264",
                    "-threads",
                    "2",
                    "-preset",
                    "ultrafast",
                    "-pix_fmt",
                    "yuv420p",
                ],
                &p,
            );
        } else {
            ff(
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=white:s=2x2,scale={w}:{h}"),
                    "-frames:v",
                    "1",
                    "-pix_fmt",
                    "rgb24",
                ],
                &p,
            );
        }
        let start = Instant::now();
        let mut decoder = VideoDecoder::open(&p).unwrap();
        assert_eq!(decoder.source_size(), (w, h));
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        let size = decode_size((w, h), 0, (w as f32, h as f32), 8192);
        let rgba = decoder.convert(&f, t, size.0, size.1).unwrap();
        assert_eq!(rgba.data.len(), (size.0 * size.1 * 4) as usize);
        assert!(rgba.data.iter().all(|&v| v >= 253));
        eprintln!("QA decode {w}x{h}: {:?}", start.elapsed());
    }
}
#[test]
fn full_range_444_rgb_alpha_and_gif() {
    if !available() {
        return;
    }
    let d = dir("pixels");
    let mut failures = Vec::new();
    for (name, codec, pix) in [
        ("full.mkv", "mjpeg", "yuvj420p"),
        ("444.mkv", "libx264", "yuv444p"),
        ("rgb.png", "png", "rgb24"),
        ("alpha.png", "png", "rgba"),
        ("anim.gif", "gif", "rgb8"),
    ] {
        let p = d.join(name);
        ff(
            &[
                "-f",
                "lavfi",
                "-i",
                "nullsrc=s=64x64:r=10:d=0.3,format=rgba,geq=r='16+X*3':g='16+X*3':b='16+X*3':a=128",
                "-frames:v",
                if name.ends_with("gif") { "3" } else { "1" },
                "-c:v",
                codec,
                "-threads",
                "2",
                "-pix_fmt",
                pix,
            ],
            &p,
        );
        let mut decoder = VideoDecoder::open(&p).unwrap();
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        let rgba = decoder.convert(&f, t, 64, 64).unwrap();
        let expected = raw(&p, &["-frames:v", "1"]);
        let error = mae(&rgba.data, &expected);
        if error > 1.0 {
            failures.push(format!("{name} MAE={error}"));
        }
        if name == "full.mkv" && ((rgba.data[0] as i16 - 16).abs() > 4 || (rgba.data[63 * 4] as i16 - 205).abs() > 4) {
            failures.push(format!("range {}..{}", rgba.data[0], rgba.data[63 * 4]));
        }
        if name == "alpha.png" {
            assert_eq!(rgba.data[3], 128);
        }
        if name == "anim.gif" {
            assert_eq!(probe(&p, "gif".into()).unwrap().kind, AssetKind::Video);
            assert_eq!(pts(&p).len(), 3);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
// An RGB image has no YUV matrix. One 720 px or taller was once converted through BT.601 and back through
// BT.709, which drew a screenshot's purple (254, 0, 253) as (255, 39, 255).
#[test]
fn saturated_png_colours_match_ffmpeg_in_preview_thumbnails_and_export() {
    if !available() {
        return;
    }
    const COLOURS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [254, 0, 253]];
    let d = dir("png-colours");
    let middles = |frame: &[u8], w: u32, h: u32| -> Vec<[u8; 4]> {
        let (w, y) = (w as usize, h as usize / 2);
        (0..4).map(|i| frame[(y * w + (2 * i + 1) * w / 8) * 4..][..4].try_into().unwrap()).collect()
    };
    let mut failures = Vec::new();
    let mut compare = |what: String, ours: Vec<[u8; 4]>, theirs: &[[u8; 4]], tolerance: u8| {
        if ours.iter().flatten().zip(theirs.iter().flatten()).any(|(a, b)| a.abs_diff(*b) > tolerance) {
            failures.push(format!("{what}: {ours:?}, FFmpeg {theirs:?}"));
        }
    };
    for (w, h) in [(320, 180), (1280, 720)] {
        for (pix, alpha) in [("rgb24", 255), ("rgba", 160)] {
            let p = d.join(format!("{w}x{h}-{pix}.png"));
            let band = |c: usize| {
                let terms = COLOURS.iter().enumerate();
                let terms = terms.map(|(i, v)| format!("{}*between(X,{},{})", v[c], i * w / 4, (i + 1) * w / 4 - 1));
                terms.collect::<Vec<_>>().join("+")
            };
            let source =
                format!("nullsrc=s={w}x{h},format=rgba,geq=r='{}':g='{}':b='{}':a={alpha}", band(0), band(1), band(2));
            ff(&["-f", "lavfi", "-i", &source, "-frames:v", "1", "-pix_fmt", pix], &p);
            let (w, h) = (w as u32, h as u32);
            let reference = middles(&raw(&p, &[]), w, h);

            // Thumbnails and the preview decode at the size they show, often smaller than the file.
            let mut decoder = VideoDecoder::open(&p).unwrap();
            let (t, f) = decoder.next_frame().unwrap().unwrap();
            for (cw, ch) in [(w, h), (w / 2, h / 2), (w * 120 / h, 120)] {
                let rgba = decoder.convert(&f, t, cw, ch).unwrap();
                compare(format!("{w}x{h} {pix} decoded at {cw}x{ch}"), middles(&rgba.data, cw, ch), &reference, 1);
            }

            // On a canvas half its size the preview, `nuzky frame` and the export scale it, as in most projects.
            let mut timeline = project(&p, 200_000);
            (timeline.canvas.width, timeline.canvas.height) = (w / 2, h / 2);
            timeline.canvas.background = "#000000".into();
            let over_black = format!("color=black:s={w}x{h},format=rgba[bg];[bg][0:v]overlay=format=rgb:shortest=1");
            let theirs = middles(&raw(&p, &["-filter_complex", &over_black, "-frames:v", "1"]), w, h);
            let frame = Renderer::new().unwrap().render(&timeline, 0, w / 2, h / 2, Wait::Exact, false).unwrap();
            compare(format!("{w}x{h} {pix} drawn"), middles(&frame, w / 2, h / 2), &theirs, 1);

            // The export is BT.709 4:2:0 in limited range.
            let out = d.join(format!("{w}x{h}-{pix}.mp4"));
            let options = nuzky_engine::export::ExportOptions {
                preset: "ultrafast".into(),
                replace_existing: true,
                ..Default::default()
            };
            let cancel = std::sync::atomic::AtomicBool::new(false);
            nuzky_engine::export::export(&timeline, &d.join("cache"), &out, &options, &cancel, |_| {}).unwrap();
            let through_yuv = format!(
                "{over_black},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,scale=in_color_matrix=bt709:in_range=tv:flags={SWS_FLAGS}"
            );
            let theirs = middles(&raw(&p, &["-filter_complex", &through_yuv, "-frames:v", "1"]), w, h);
            let exported = middles(&raw(&out, &["-frames:v", "1"]), w / 2, h / 2);
            compare(format!("{w}x{h} {pix} exported"), exported, &theirs, 3);
        }
    }
    // Shown tiny, swscale scales in two steps and sets the matrix only on the first. FFmpeg 6 scales the same way,
    // so the reference is the frame at full size, which the two steps round a few values off.
    let video =
        ["-vf", "scale=out_color_matrix=bt709", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-c:v", "libx264"];
    for (name, args) in [("tiny.png", &["-pix_fmt", "rgb24"][..]), ("tiny.mp4", &video[..])] {
        let p = d.join(name);
        ff(&[&["-f", "lavfi", "-i", "color=0xFE00FD:s=3840x2160", "-frames:v", "1"], args].concat(), &p);
        let mut decoder = VideoDecoder::open(&p).unwrap();
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        let rgba = decoder.convert(&f, t, 28, 16).unwrap();
        let theirs = middles(&raw(&p, &[]), 3840, 2160);
        compare(format!("3840x2160 {name} decoded at 28x16"), middles(&rgba.data, 28, 16), &theirs, 5);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The levels tests' patches: greys from black to white, skin, sky, grass and colours inside the gamut.
#[rustfmt::skip]
const LEVEL_RGB: [[f64; 3]; 32] = [
    [0.0; 3], [8.0; 3], [24.0; 3], [48.0; 3], [72.0; 3], [96.0; 3], [118.0; 3], [140.0; 3],
    [164.0; 3], [188.0; 3], [210.0; 3], [232.0; 3], [245.0; 3], [255.0; 3], [128.0; 3], [64.0; 3],
    [224.0, 172.0, 140.0], [198.0, 134.0, 98.0], [141.0, 85.0, 36.0], [255.0, 219.0, 172.0],
    [90.0, 140.0, 210.0], [135.0, 206.0, 235.0], [60.0, 120.0, 40.0], [120.0, 180.0, 60.0],
    [200.0, 40.0, 40.0], [40.0, 160.0, 80.0], [50.0, 60.0, 180.0], [230.0, 200.0, 40.0],
    [30.0, 30.0, 40.0], [250.0, 240.0, 230.0], [170.0, 90.0, 160.0], [20.0, 200.0, 200.0],
];

/// The levels test's frame: 8 x 4 flat patches over 1920 x 1080.
const LEVEL_PATCHES: (usize, usize) = (8, 4);
const LEVEL_FRAME: (usize, usize) = (1920, 1080);

/// RGB in 0..255 of BT.709 Y'CbCr, as the standard defines it.
fn bt709_rgb([y, u, v]: [f64; 3], full: bool) -> [f64; 3] {
    let (offset, [ky, kc]) = if full { (0.0, [255.0; 2]) } else { (16.0, [219.0, 224.0]) };
    let (y, pb, pr) = ((y - offset) / ky, (u - 128.0) / kc, (v - 128.0) / kc);
    let (r, b) = (y + 1.5748 * pr, y + 1.8556 * pb);
    let g = (y - 0.2126 * r - 0.0722 * b) / 0.7152;
    [r, g, b].map(|c| (c * 255.0).clamp(0.0, 255.0))
}

fn bt709_yuv([r, g, b]: [f64; 3], full: bool) -> [f64; 3] {
    let (offset, [ky, kc]) = if full { (0.0, [255.0; 2]) } else { (16.0, [219.0, 224.0]) };
    let y = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
    [offset + ky * y, 128.0 + kc * (b / 255.0 - y) / 1.8556, 128.0 + kc * (r / 255.0 - y) / 1.5748]
}

/// RGB in 0..255 of 10-bit limited range BT.2020 Y'CbCr, still in the HDR signal's own curve.
fn bt2020_rgb([y, u, v]: [f64; 3]) -> [f64; 3] {
    let (y, pb, pr) = ((y - 64.0) / 876.0, (u - 512.0) / 896.0, (v - 512.0) / 896.0);
    let (r, b) = (y + 1.4746 * pr, y + 1.8814 * pb);
    let g = (y - 0.2627 * r - 0.0593 * b) / 0.678;
    [r, g, b].map(|c| (c * 255.0).clamp(0.0, 255.0))
}

fn bt2020_yuv([r, g, b]: [f64; 3]) -> [f64; 3] {
    let y = (0.2627 * r + 0.678 * g + 0.0593 * b) / 255.0;
    [64.0 + 876.0 * y, 512.0 + 896.0 * (b / 255.0 - y) / 1.8814, 512.0 + 896.0 * (r / 255.0 - y) / 1.4746]
}

fn yuv_at(f: &ffmpeg_next::frame::Video, x: usize, y: usize) -> [f64; 3] {
    let wide = f.format() == ffmpeg_next::format::Pixel::YUV420P10LE;
    let at = |plane: usize, x: usize, y: usize| {
        let row = &f.data(plane)[y * f.stride(plane)..];
        if wide { f64::from(u16::from_le_bytes([row[2 * x], row[2 * x + 1]])) } else { f64::from(row[x]) }
    };
    [at(0, x, y), at(1, x / 2, y / 2), at(2, x / 2, y / 2)]
}

/// The mean signed and mean absolute difference of `rgba`, the levels test's frame drawn at `w` x `h`, from `want`
/// of each patch, where no filter reaches over the patch's edge.
fn patch_error(rgba: &[u8], (w, h): (usize, usize), want: &[[f64; 3]]) -> (f64, f64) {
    let ((cols, rows), (fw, fh)) = (LEVEL_PATCHES, LEVEL_FRAME);
    let (kx, ky) = (fw as f64 / w as f64, fh as f64 / h as f64);
    let (mx, my) = (2.0 * kx.max(1.0) + 4.0, 2.0 * ky.max(1.0) + 4.0);
    let patch = |x: f64, y: f64| {
        (y / (fh / rows) as f64).floor() as isize * cols as isize + (x / (fw / cols) as f64).floor() as isize
    };
    let (mut sum, mut abs, mut n) = (0.0, 0.0, 0.0);
    for (i, pixel) in rgba.chunks(4).enumerate() {
        let (x, y) = (((i % w) as f64 + 0.5) * kx, ((i / w) as f64 + 0.5) * ky);
        let p = patch(x, y);
        if patch(x - mx, y - my) != p || patch(x + mx, y + my) != p {
            continue;
        }
        for (&got, want) in pixel.iter().zip(want[p as usize]) {
            let d = got as f64 - want;
            (sum, abs, n) = (sum + d, abs + d.abs(), n + 1.0);
        }
    }
    (sum / n, abs / n)
}

// The preview and thumbnails decode at the size they show, and export often does too. Scaling, swscale's default RGB
// output drew limited range SDR about 2 levels of 255 darker than BT.709 on Apple Silicon, and at the file's own size
// x86 drew it 0.7 levels darker. The FFmpeg references of the other tests had the same bias, so here the reference is
// BT.709 of the decoded Y'CbCr, worked out by hand.
#[test]
fn sdr_bt709_matches_an_exact_conversion_at_every_size() {
    if !available() {
        return;
    }
    let ((cols, rows), (fw, fh)) = (LEVEL_PATCHES, LEVEL_FRAME);
    let encoders =
        String::from_utf8_lossy(&run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout).into_owned();
    let h264 = ["-c:v", "libx264"];
    // As an iPhone records SDR: HEVC tagged hvc1 in a QuickTime file.
    let hevc = ["-c:v", "libx265", "-x265-params", "log-level=error:pools=1:frame-threads=1", "-tag:v", "hvc1"];
    let mut files = vec![("h264.mp4", false, &h264[..]), ("h264-full.mp4", true, &h264[..])];
    if encoders.contains("libx265") {
        files.push(("iphone-hevc.mov", false, &hevc[..]));
    } else {
        eprintln!("SKIP: HEVC, ffmpeg without libx265");
    }
    let d = dir("sdr-levels");
    let mut renderer = Renderer::new().unwrap();
    let mut failures = Vec::new();
    let mut check = |what: String, rgba: &[u8], size: (usize, usize), want: &[[f64; 3]]| {
        let (mean, abs) = patch_error(rgba, size, want);
        eprintln!("QA SDR levels {what} at {}x{}: mean {mean:+.2}, mean absolute {abs:.2}", size.0, size.1);
        if mean.abs() > 0.5 || abs > 1.0 {
            failures.push(format!("{what} at {}x{}: off by {mean:+.2} on average, {abs:.2} absolute", size.0, size.1));
        }
    };
    for (name, full, codec) in files {
        let mut yuv = Vec::new();
        for (plane, step) in [(0, 1), (1, 2), (2, 2)] {
            for y in (0..fh).step_by(step) {
                for x in (0..fw).step_by(step) {
                    yuv.push(bt709_yuv(LEVEL_RGB[y * rows / fh * cols + x * cols / fw], full)[plane].round() as u8);
                }
            }
        }
        let (raw, path) = (d.join(format!("{name}.yuv")), d.join(name));
        std::fs::write(&raw, yuv).unwrap();
        let range = if full { "pc" } else { "tv" };
        let tags = ["-color_range", range, "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];
        let input = ["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "1920x1080", "-r", "30", "-stream_loop", "2"];
        let output = ["-crf", "4", "-pix_fmt", "yuv420p", "-frames:v", "3"];
        ff(&[&input[..], &tags, &["-i", raw.to_str().unwrap()], codec, &output, &tags].concat(), &path);
        std::fs::remove_file(&raw).unwrap();

        let mut decoder = VideoDecoder::open_for_seeking(&path).unwrap();
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        let full_range =
            f.color_range() == ffmpeg_next::color::Range::JPEG || f.format() == ffmpeg_next::format::Pixel::YUVJ420P;
        assert_eq!(full_range, full, "{name}");
        let centre = |i: usize| ((2 * (i % cols) + 1) * fw / cols / 2, (2 * (i / cols) + 1) * fh / rows / 2);
        let want: Vec<_> = (0..cols * rows).map(|i| bt709_rgb(yuv_at(&f, centre(i).0, centre(i).1), full)).collect();
        // Thumbnails and the preview convert the decoded frame at the size they show.
        for (w, h) in [(fw, fh), (1280, 720), (960, 540), (214, 120)] {
            let rgba = decoder.convert(&f, t, w as u32, h as u32).unwrap();
            check(format!("{name} decoded"), &rgba.data, (w, h), &want);
        }
        // The preview, `nuzky frame` and export draw it.
        let mut timeline = project(&path, 100_000);
        for (w, h) in [(1280, 720), (640, 360)] {
            let frame = renderer.render(&timeline, 0, w as u32, h as u32, Wait::Exact, false).unwrap();
            check(format!("{name} drawn"), &frame, (w, h), &want);
        }
        // Exported smaller than the file, read back as BT.709 in limited range.
        (timeline.canvas.width, timeline.canvas.height) = (1280, 720);
        let out = d.join(format!("{name}-720p.mp4"));
        let options = nuzky_engine::export::ExportOptions {
            preset: "ultrafast".into(),
            replace_existing: true,
            ..Default::default()
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        nuzky_engine::export::export(&timeline, &d.join("cache"), &out, &options, &cancel, |_| {}).unwrap();
        let (_, e) = VideoDecoder::open(&out).unwrap().next_frame().unwrap().unwrap();
        assert_eq!(e.color_range(), ffmpeg_next::color::Range::MPEG);
        let to_rgba = |i: usize| bt709_rgb(yuv_at(&e, i % 1280, i / 1280), false).map(|c| c.round() as u8);
        let exported: Vec<u8> = (0..1280 * 720).flat_map(|i| to_rgba(i).into_iter().chain([255])).collect();
        check(format!("{name} exported"), &exported, (1280, 720), &want);
        // A phone video previews from a proxy, made on the GPU's decoder where there is one.
        if nuzky_engine::proxy::wanted(&path).unwrap() {
            let proxy = nuzky_engine::proxy::ensure_proxy(&d.join("cache"), &path, |_| Ok(())).unwrap();
            let mut decoder = VideoDecoder::open_proxy(&proxy).unwrap();
            let (t, f) = decoder.next_frame().unwrap().unwrap();
            let rgba = decoder.convert(&f, t, 1280, 720).unwrap();
            check(format!("{name} from its proxy"), &rgba.data, (1280, 720), &want);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// HDR from phones is 10-bit. swscale's default RGB output drew it about 1.6 levels of 255 darker than BT.2020 at every
// size, and its 8-bit proxy 1.7 darker. The tone mapping starts from these values, so here they are compared with
// BT.2020 of the decoded Y'CbCr, worked out by hand.
#[test]
fn hdr_bt2020_matches_an_exact_conversion_at_every_size() {
    if !available() {
        return;
    }
    let encoders =
        String::from_utf8_lossy(&run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout).into_owned();
    if !encoders.contains("libx265") {
        eprintln!("SKIP: ffmpeg without libx265");
        return;
    }
    let ((cols, rows), (fw, fh)) = (LEVEL_PATCHES, LEVEL_FRAME);
    let d = dir("hdr-levels");
    let mut failures = Vec::new();
    let mut check = |what: String, rgba: &[u8], size: (usize, usize), want: &[[f64; 3]]| {
        let (mean, abs) = patch_error(rgba, size, want);
        eprintln!("QA HDR levels {what} at {}x{}: mean {mean:+.2}, mean absolute {abs:.2}", size.0, size.1);
        if mean.abs() > 0.5 || abs > 1.0 {
            failures.push(format!("{what} at {}x{}: off by {mean:+.2} on average, {abs:.2} absolute", size.0, size.1));
        }
    };
    let mut yuv = Vec::new();
    for (plane, step) in [(0, 1), (1, 2), (2, 2)] {
        for y in (0..fh).step_by(step) {
            for x in (0..fw).step_by(step) {
                let value = bt2020_yuv(LEVEL_RGB[y * rows / fh * cols + x * cols / fw])[plane].round() as u16;
                yuv.extend(value.to_le_bytes());
            }
        }
    }
    let raw = d.join("patches.yuv");
    std::fs::write(&raw, yuv).unwrap();
    // As an iPhone records HDR (HLG) and Android phones HDR10 (PQ): 10-bit HEVC tagged hvc1 in a QuickTime file.
    for transfer in ["arib-std-b67", "smpte2084"] {
        let path = d.join(format!("{transfer}.mov"));
        let tags =
            ["-color_range", "tv", "-colorspace", "bt2020nc", "-color_primaries", "bt2020", "-color_trc", transfer];
        let input = ["-f", "rawvideo", "-pix_fmt", "yuv420p10le", "-s", "1920x1080", "-r", "30", "-stream_loop", "2"];
        let x265 =
            ["-c:v", "libx265", "-x265-params", "log-level=error:pools=1:frame-threads=1:crf=4", "-tag:v", "hvc1"];
        let output = ["-pix_fmt", "yuv420p10le", "-frames:v", "3"];
        ff(&[&input[..], &tags, &["-i", raw.to_str().unwrap()], &x265, &output, &tags].concat(), &path);

        let mut decoder = VideoDecoder::open_for_seeking(&path).unwrap();
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        assert_eq!(f.format(), ffmpeg_next::format::Pixel::YUV420P10LE, "{transfer}");
        let centre = |i: usize| ((2 * (i % cols) + 1) * fw / cols / 2, (2 * (i / cols) + 1) * fh / rows / 2);
        let want: Vec<_> = (0..cols * rows).map(|i| bt2020_rgb(yuv_at(&f, centre(i).0, centre(i).1))).collect();
        for (w, h) in [(fw, fh), (1280, 720), (960, 540), (214, 120)] {
            let rgba = decoder.convert(&f, t, w as u32, h as u32).unwrap();
            assert_ne!(rgba.transfer, nuzky_engine::media::Transfer::Sdr, "{transfer}");
            check(format!("{transfer} decoded"), &rgba.data, (w, h), &want);
        }
        // The preview shows a phone video from its 8-bit proxy, made on the GPU's decoder where there is one.
        let proxy = nuzky_engine::proxy::ensure_proxy(&d.join("cache"), &path, |_| Ok(())).unwrap();
        let mut decoder = VideoDecoder::open_proxy(&proxy).unwrap();
        let (t, f) = decoder.next_frame().unwrap().unwrap();
        let rgba = decoder.convert(&f, t, 1280, 720).unwrap();
        check(format!("{transfer} from its proxy"), &rgba.data, (1280, 720), &want);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn png_alpha_composites_over_video() {
    if !available() {
        return;
    }
    let d = dir("alpha-composite");
    let video = d.join("blue.mp4");
    let png = d.join("red-half.png");
    ff(&["-f", "lavfi", "-i", "color=blue:s=64x64:r=25:d=0.2", "-c:v", "libx264", "-threads", "2"], &video);
    ff(&["-f", "lavfi", "-i", "color=red@0.5:s=64x64,format=rgba", "-frames:v", "1", "-pix_fmt", "rgba"], &png);
    let mut p = project(&video, 200_000);
    let asset = probe(&png, "overlay".into()).unwrap();
    p.tracks.push(Track {
        id: "overlay-track".into(),
        kind: TrackKind::Video,
        name: String::new(),
        muted: false,
        hidden: false,
        keep_in_place: false,
        clips: vec![clip("over", &asset.id, 0, 200_000)],
        translation: None,
    });
    p.assets.push(asset);
    let frame = Renderer::new().unwrap().render(&p, 0, 64, 64, Wait::Exact, false).unwrap();
    let pixel = &frame[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 4];
    assert!(
        (pixel[0] as i16 - 127).abs() < 5 && pixel[1] < 5 && (pixel[2] as i16 - 127).abs() < 5 && pixel[3] == 255,
        "half-red over blue: {pixel:?}"
    );
}

#[test]
fn preview_decodes_new_media_after_a_clip_is_relinked() {
    if !available() {
        return;
    }
    let d = dir("relink");
    let (blue, red) = (d.join("blue.mp4"), d.join("red.mp4"));
    ff(&["-f", "lavfi", "-i", "color=blue:s=64x64:r=25:d=0.2", "-c:v", "libx264", "-threads", "2"], &blue);
    ff(&["-f", "lavfi", "-i", "color=red:s=64x64:r=25:d=0.2", "-c:v", "libx264", "-threads", "2"], &red);
    // The preview keeps one renderer across projects; a copied project keeps its clip ids.
    let mut renderer = Renderer::new().unwrap();
    let mut p = project(&blue, 200_000);
    let centre = |frame: &[u8]| frame[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 3].to_vec();
    let before = centre(&renderer.render(&p, 0, 64, 64, Wait::Exact, false).unwrap());
    assert!(before[2] > 200 && before[0] < 50, "blue: {before:?}");
    p.assets[0].path = red.to_string_lossy().into_owned();
    let after = centre(&renderer.render(&p, 0, 64, 64, Wait::Exact, false).unwrap());
    assert!(after[0] > 200 && after[2] < 50, "red: {after:?}");
    // The decoder of the old file goes at once, not after idling, even when the new file fails.
    assert_eq!(renderer.decoders(), 1);
    let broken = d.join("broken.mp4");
    std::fs::write(&broken, b"not a video").unwrap();
    p.assets[0].path = broken.to_string_lossy().into_owned();
    assert!(renderer.render(&p, 0, 64, 64, Wait::Exact, false).is_err());
    assert_eq!(renderer.decoders(), 1);
}

#[test]
fn cold_seek_immediately_before_keyframe_uses_previous_frame() {
    if !available() {
        return;
    }
    let d = dir("seek-keyframe-boundary");
    let path = d.join("gop10.mp4");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=96x64:r=25:d=0.8",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-g",
            "10",
            "-keyint_min",
            "10",
            "-sc_threshold",
            "0",
            "-bf",
            "3",
        ],
        &path,
    );
    let truth = raw(&path, &[]);
    let timestamps = pts(&path);
    let mut failures = Vec::new();
    for t in [399_900, 399_990, 399_999, 400_000, 400_001] {
        let expected = timestamps.iter().rposition(|&p| p <= t).unwrap();
        let mut decoder = VideoDecoder::open(&path).unwrap();
        decoder.seek(t).unwrap();
        let first = decoder.next_frame().unwrap().unwrap().0;
        let mut worker = VideoWorker::spawn(path.clone());
        let frame = worker.get(t, (96, 64), false, until_decoded(), false).unwrap().unwrap();
        let error = mae(&frame.data, &truth[expected * 96 * 64 * 4..(expected + 1) * 96 * 64 * 4]);
        eprintln!(
            "QA keyframe boundary want={t} first_after_seek={first} worker={} expected={} exact={} MAE={error}",
            frame.t_us, timestamps[expected], worker.exact
        );
        if frame.t_us != timestamps[expected] || error > 1.0 {
            failures.push(format!(
                "want={t}: returned {}, expected {}, exact={}",
                frame.t_us, timestamps[expected], worker.exact
            ));
        }
    }
    // Diagnose the proposed repair without changing VideoDecoder: seek in stream ticks,
    // explicitly rounding the upper bound down. A 1/12800 tick must not round up to .4s.
    #[expect(clippy::disallowed_methods, reason = "the FFmpeg reference reads a file the test made")]
    let mut input = ffmpeg_next::format::input(&path).unwrap();
    let stream = input.streams().best(ffmpeg_next::media::Type::Video).unwrap();
    let index = stream.index();
    let tb = stream.time_base();
    let tick = 399_999_i64 * tb.denominator() as i64 / (1_000_000 * tb.numerator() as i64);
    let result =
        unsafe { ffmpeg_next::ffi::avformat_seek_file(input.as_mut_ptr(), index as i32, i64::MIN, tick, tick, 0) };
    assert_eq!(result, 0);
    let first = input.packets().find(|(s, _)| s.index() == index).unwrap().1.pts().unwrap();
    eprintln!("QA stream-tick diagnostic: time_base={tb}, floor_tick={tick}, first_packet_pts={first}");
    assert!(first <= tick);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A frame deep into a long keyframe interval takes its decoder a while. A caller that asks again gets `Pending` and
/// later the exact frame, Stop ends the wait at once, and the decoder's thread stops its seek at the next packet, so a
/// cancelled export or cover ends within seconds instead of after the seek.
#[test]
fn waiting_through_a_long_seek_gives_way_to_stop_and_to_a_caller_that_asks_again() {
    assert!(available(), "ffmpeg is required for this test");
    let path = dir("long-seek").join("long-gop.mp4");
    let grain = "testsrc2=s=1920x1080:r=60:d=12,noise=alls=4:allf=t";
    let gop = ["-g", "600", "-keyint_min", "600", "-sc_threshold", "0", "-pix_fmt", "yuv420p", "-colorspace", "bt709"];
    ff(&[&["-f", "lavfi", "-i", grain, "-c:v", "libx264", "-preset", "veryfast"][..], &gop].concat(), &path);
    let timestamps = pts(&path);
    let index = timestamps.iter().rposition(|&p| p < 10_000_000).unwrap();
    let t = timestamps[index];
    let size = (1920, 1080);

    let mut worker = VideoWorker::spawn(path.clone());
    let stop = AtomicBool::new(false);
    let soon = Patience { stop: &stop, within: Some(Duration::from_millis(1)) };
    assert_eq!(worker.get(t, size, false, Some(soon), false).map(|_| ()), Err(Missed::Pending));
    let frame = worker.get(t, size, false, until_decoded(), false).unwrap().unwrap();
    assert!(worker.exact && frame.t_us == t, "got the frame at {} for {t}", frame.t_us);
    // Used until the frame came, so a renderer does not drop it as idle after a long wait and seek all over again.
    assert!(worker.last_used.elapsed() < Duration::from_millis(50), "last used {:?} ago", worker.last_used.elapsed());
    let truth = raw(&path, &["-vf", &format!("select=eq(n\\,{index})"), "-frames:v", "1"]);
    assert!(mae(&frame.data, &truth) < 1.0, "differs from FFmpeg's frame by {}", mae(&frame.data, &truth));

    let mut worker = VideoWorker::spawn(path);
    let started = Instant::now();
    let waited = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            stop.store(true, Ordering::Relaxed);
        });
        worker.get(t, size, false, Some(Patience { stop: &stop, within: None }), false).map(|_| ())
    });
    let stopped = started.elapsed();
    let dropping = Instant::now();
    drop(worker);
    let dropped = dropping.elapsed();
    assert_eq!(waited, Err(Missed::Stopped), "the seek ended before Stop");
    assert!(stopped < Duration::from_millis(400), "Stop ended the wait after {stopped:?}");
    assert!(dropped < Duration::from_millis(60), "the decoder finished its seek before letting go: {dropped:?}");
}

/// Inserts a big-endian EXIF APP1 segment with only an Orientation tag after the JPEG SOI marker.
fn with_exif_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    assert_eq!(&jpeg[..2], [0xFF, 0xD8]);
    let tiff = [b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation, 0, 0, 0, 0, 0, 0];
    let mut out = jpeg[..2].to_vec();
    out.extend([0xFF, 0xE1, 0, (2 + 6 + tiff.len()) as u8]);
    out.extend(b"Exif\0\0");
    out.extend(tiff);
    out.extend(&jpeg[2..]);
    out
}
#[test]
fn exif_orientation_of_still_images_matches_ffmpeg_autorotate() {
    if !available() {
        return;
    }
    let d = dir("exif-orientation");
    let source = d.join("source.jpg");
    ff(&["-f", "lavfi", "-i", "testsrc2=size=96x64", "-frames:v", "1", "-q:v", "2"], &source);
    let jpeg = std::fs::read(&source).unwrap();
    let mut renderer = Renderer::new().unwrap();
    // Orientations 2, 4, 5 and 7 mirror, as front cameras ask for.
    let all = [
        (1, 0, false),
        (2, 0, true),
        (3, 180, false),
        (4, 180, true),
        (5, 90, true),
        (6, 90, false),
        (7, 270, true),
        (8, 270, false),
    ];
    for (orientation, rotation, mirror) in all {
        let path = d.join(format!("orientation-{orientation}.jpg"));
        std::fs::write(&path, with_exif_orientation(&jpeg, orientation)).unwrap();
        let p = project(&path, 200_000);
        let (w, h) = if rotation % 180 == 90 { (64, 96) } else { (96, 64) };
        let a = &p.assets[0];
        assert_eq!((a.width, a.height, a.rotation, a.mirror), (w, h, rotation, mirror), "{orientation}");
        let got = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
        let expected = raw(&path, &["-frames:v", "1"]);
        let error = mae(&got, &expected);
        assert!(error < 3.0, "orientation {orientation}: pixel MAE={error}");
    }
}

/// The graphic added to `p` at 0 for 3 s, drawn at 1 s at canvas size.
fn graphic_at_one_second(p: &mut Project, scene: serde_json::Value) -> Vec<u8> {
    let cmd = nuzky_engine::edit::EditCmd::AddGraphic {
        start_us: 0,
        duration_us: Some(3_000_000),
        scene,
        values: None,
        cues: None,
        transform: None,
    };
    let id = p.apply(cmd).unwrap().select[0].clone();
    let clip = p.tracks.iter().flat_map(|t| &t.clips).find(|c| c.id == id).unwrap();
    let picture = nuzky_engine::graphics::picture(p, clip, 1_000_000, 1.0).unwrap();
    assert_eq!(picture.width as usize * picture.height as usize * 4, picture.data.len());
    picture.data.to_vec()
}

/// Graphics are drawn with a margin of 48 u around their artboard; on a 1920 x 1080 canvas a u is a pixel.
const GRAPHIC_MARGIN: usize = 48;

#[test]
fn a_graphic_shows_a_turned_photo_upright_as_ffmpeg_does() {
    if !available() {
        return;
    }
    let d = dir("graphic-exif");
    let source = d.join("source.jpg");
    ff(&["-f", "lavfi", "-i", "testsrc2=size=96x64", "-frames:v", "1", "-q:v", "2"], &source);
    let path = d.join("orientation-6.jpg");
    std::fs::write(&path, with_exif_orientation(&std::fs::read(&source).unwrap(), 6)).unwrap();
    let mut p = project(&path, 200_000);
    (p.canvas.width, p.canvas.height) = (1920, 1080);
    let id = p.assets[0].id.clone();
    let scene =
        serde_json::json!({"artboard": {"anchor": "topLeft"}, "root": {"type": "image", "assetId": id, "h": 96}});
    let picture = graphic_at_one_second(&mut p, scene);
    let width = GRAPHIC_MARGIN * 2 + 64;
    let mut got = Vec::new();
    for y in GRAPHIC_MARGIN..GRAPHIC_MARGIN + 96 {
        let row = (y * width + GRAPHIC_MARGIN) * 4;
        got.extend(&picture[row..row + 64 * 4]);
    }
    let expected = raw(&path, &["-frames:v", "1"]);
    let error = mae(&got, &expected);
    assert!(error < 3.0, "pixel MAE={error} against FFmpeg's upright picture");
}

#[test]
fn a_highlighter_multiplies_over_its_picture_keeps_transparency_and_zooms_with_it() {
    if !available() {
        return;
    }
    let d = dir("graphic-highlight");
    let shot = d.join("shot.png");
    let draw = "color=c=black:s=200x100,format=rgba,geq=r='if(lt(X\\,80)\\,255\\,0)':g='if(lt(X\\,80)\\,255\\,0)':\
                b='if(lt(X\\,80)\\,255\\,0)':a='if(lt(X\\,80)+between(X\\,90\\,109)\\,255\\,0)'";
    ff(&["-f", "lavfi", "-i", draw, "-frames:v", "1"], &shot);
    let mut p = project(&shot, 200_000);
    (p.canvas.width, p.canvas.height) = (1920, 1080);
    let id = p.assets[0].id.clone();
    let card = |scale: f32| {
        serde_json::json!({"artboard": {"anchor": "topLeft"}, "root": {"type": "group", "scale": scale, "children": [
            {"type": "image", "id": "shot", "assetId": id, "w": 200},
            {"type": "path", "on": "shot", "d": "M0 50 L100 50", "stroke": "#FFE14D", "strokeWidth": 10, "cap": "butt",
                "blend": "multiply"}]}})
    };
    let width = GRAPHIC_MARGIN * 2 + 200;
    let at = |picture: &[u8], x: usize, y: usize| -> [u8; 4] {
        let i = ((GRAPHIC_MARGIN + y) * width + GRAPHIC_MARGIN + x) * 4;
        picture[i..i + 4].try_into().unwrap()
    };
    let near = |got: [u8; 4], want: [u8; 4]| got.iter().zip(want).all(|(g, w)| (*g as i16 - w as i16).abs() <= 3);

    let flat = graphic_at_one_second(&mut p, card(1.0));
    assert!(near(at(&flat, 40, 50), [255, 225, 77, 255]), "white under the marker: {:?}", at(&flat, 40, 50));
    assert!(near(at(&flat, 100, 50), [0, 0, 0, 255]), "black text stays black: {:?}", at(&flat, 100, 50));
    assert!(near(at(&flat, 40, 20), [255, 255, 255, 255]), "white away from it: {:?}", at(&flat, 40, 20));
    assert_eq!(at(&flat, 150, 20)[3], 0, "the PNG's transparency is kept");

    let zoomed = graphic_at_one_second(&mut p, card(2.0));
    assert!(near(at(&zoomed, 12, 42), [255, 225, 77, 255]), "the marker zooms with it: {:?}", at(&zoomed, 12, 42));
    assert!(near(at(&zoomed, 12, 30), [255, 255, 255, 255]), "{:?}", at(&zoomed, 12, 30));

    let moved = d.join("moved.png");
    std::fs::rename(&shot, &moved).unwrap();
    let gone = graphic_at_one_second(&mut p, card(1.0));
    assert_eq!(at(&gone, 40, 20)[3], 0, "a missing picture is left out");
    assert!(near(at(&gone, 40, 50), [255, 225, 77, 255]), "and the rest still draws");
    let issues = nuzky_engine::graphics::issues(&p);
    assert!(issues.iter().any(|(_, why)| why.contains("is missing")), "{issues:?}");
    let relinked = probe(&moved, id.clone()).unwrap();
    p.apply(nuzky_engine::edit::EditCmd::RelinkAssets { assets: vec![relinked] }).unwrap();
    let back = graphic_at_one_second(&mut p, card(1.0));
    assert!(near(at(&back, 40, 20), [255, 255, 255, 255]), "relinked, it shows again: {:?}", at(&back, 40, 20));
}

#[test]
fn panorama_zoomed_past_the_gpu_texture_limit_renders_downscaled() {
    if !available() {
        return;
    }
    let d = dir("panorama");
    let path = d.join("panorama.jpg");
    ff(&["-f", "lavfi", "-i", "color=red:s=20000x3000", "-frames:v", "1"], &path);
    let mut p = project(&path, 200_000);
    (p.canvas.width, p.canvas.height) = (1080, 1920);
    // Filling the portrait canvas shows the panorama 12 800 px wide, past the 8192 px default limit.
    let ClipContent::Media { transform, .. } = &mut p.tracks[0].clips[0].content else { unreachable!() };
    transform.scale = (1920.0 / 3000.0) / (1080.0 / 20000.0);
    let mut renderer = Renderer::new().unwrap();
    assert!(renderer.max_texture_dimension() < 12_800);
    let frame = renderer.render(&p, 0, 1080, 1920, Wait::Exact, false).unwrap();
    assert!(frame.as_chunks::<4>().0.iter().all(|px| px[0] > 250 && px[1] < 5 && px[2] < 5), "not filled with red");
}

#[test]
fn mpeg_ts_seek_matches_ffmpeg_pts_and_pixels() {
    if !available() {
        return;
    }
    let d = dir("seek-mpegts");
    let path = d.join("counter.ts");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=96x64:rate=25:duration=10",
            "-vf",
            "drawtext=text='%{n}':x=4:y=4:fontsize=22:fontcolor=white:box=1:boxcolor=black",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-g",
            "50",
            "-bf",
            "3",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
        ],
        &path,
    );
    // Keyframes every 2 s. Without an index the demuxer lands after the keyframe, so the decoder
    // used to start at the next one: up to a GOP late, or nothing at all in the last GOP.
    check_seek(&path, &[1_999_999, 3_960_000, 3_999_999, 4_000_000, 7_999_999, 9_000_000, 2_000_000]);
}

#[test]
fn hlg_and_pq_sources_are_tone_mapped_like_apples_hlg_conversion() {
    if !available() {
        return;
    }
    let encoders =
        String::from_utf8_lossy(&run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout).into_owned();
    if !encoders.contains("libx265") {
        eprintln!("SKIP: ffmpeg without libx265");
        return;
    }
    // HLG signal of a phone shot: greys from shadows to highlights, skin, a lit wall and a red that only
    // looks saturated once converted from BT.2020. Phones put faces and walls around and above HDR
    // reference white (75 %).
    const PATCHES: [[f64; 3]; 8] = [
        [0.25; 3],
        [0.5; 3],
        [0.75; 3],
        [0.85; 3],
        [0.95; 3],
        [0.62, 0.55, 0.50],
        [0.85, 0.83, 0.76],
        [0.70, 0.30, 0.25],
    ];
    // The same light as PQ: HLG on its nominal 1000 nit display, then the PQ curve.
    let hlg_to_pq = |e: [f64; 3]| -> [f64; 3] {
        let scene =
            e.map(|v| if v <= 0.5 { v * v / 3.0 } else { (((v - 0.55991073) / 0.17883277).exp() + 0.28466892) / 12.0 });
        let luma = 0.2627 * scene[0] + 0.678 * scene[1] + 0.0593 * scene[2];
        scene.map(|s| {
            let y = (luma.powf(0.2) * s / 10.0).powf(0.1593017578125);
            ((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y)).powf(78.84375)
        })
    };
    // What Apple's SDR conversion shows for the HLG patches encoded as below: avconvert -p
    // PresetHighestQuality on macOS 27.0.1, read back from the centres of its BT.709 patches. The checks run
    // on Linux, which has no AVFoundation.
    const APPLE: [[f64; 3]; 8] = [
        [55.0; 3],
        [98.0; 3],
        [155.0; 3],
        [190.0; 3],
        [232.0; 3],
        [131.0, 102.0, 93.0],
        [198.0, 180.0, 150.0],
        [177.0, 25.0, 40.0],
    ];
    let d = dir("hdr");
    let mut renderer = Renderer::new().unwrap();
    for transfer in ["arib-std-b67", "smpte2084"] {
        let pq = transfer == "smpte2084";
        let source = d.join(format!("{transfer}.ppm"));
        let mut ppm = b"P6\n640 80\n65535\n".to_vec();
        for _ in 0..80 {
            for x in 0..640 {
                let patch = if pq { hlg_to_pq(PATCHES[x / 80]) } else { PATCHES[x / 80] };
                ppm.extend(patch.iter().flat_map(|v| ((v * 65535.0).round() as u16).to_be_bytes()));
            }
        }
        std::fs::write(&source, ppm).unwrap();
        let path = d.join(format!("{transfer}.mp4"));
        // PQ declares a 1000 nit peak like phone HDR10. Nuzky reads the light the same with any peak, as
        // Apple does.
        let metadata = if pq {
            ":master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1):max-cll=1000,400"
        } else {
            ""
        };
        let x265 = format!(
            "pools=1:frame-threads=1:log-level=error:crf=4:colorprim=bt2020:transfer={transfer}:colormatrix=bt2020nc:range=limited{metadata}"
        );
        let input = source.to_str().unwrap();
        let yuv = "scale=in_range=pc:out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le";
        ff(&["-i", input, "-vf", yuv, "-c:v", "libx265", "-x265-params", &x265, "-frames:v", "1"], &path);
        let frame = renderer.render(&project(&path, 200_000), 0, 640, 80, Wait::Exact, false).unwrap();
        let patch = |rgba: &[u8], i: usize| -> [f64; 3] {
            let pixels: Vec<&[u8]> = (20..60)
                .flat_map(|y| (i * 80 + 20..i * 80 + 60).map(move |x| (y * 640 + x) * 4))
                .map(|p| &rgba[p..p + 3])
                .collect();
            std::array::from_fn(|c| pixels.iter().map(|p| p[c] as f64).sum::<f64>() / pixels.len() as f64)
        };
        let ours: Vec<_> = (0..PATCHES.len()).map(|i| patch(&frame, i)).collect();
        eprintln!("QA HDR {transfer}: Nuzky {ours:.0?}\n  Apple {APPLE:.0?}");
        for i in 0..7 {
            let off = (0..3).map(|c| (ours[i][c] - APPLE[i][c]).abs()).fold(0.0, f64::max);
            assert!(off <= 8.0, "{transfer} patch {i}: Nuzky {:?}, Apple {:?}", ours[i], APPLE[i]);
        }
        // Highlights above reference white keep their steps instead of all clipping to white.
        assert!(ours[4][1] - ours[3][1] > 20.0, "{transfer}: highlights {:?} {:?}", ours[3], ours[4]);
        // Apple shows this red more saturated, with less green and blue than a plain conversion to BT.709
        // gives. It must still show as bright and stay a red.
        let red = ours[7];
        assert!((red[0] - APPLE[7][0]).abs() <= 10.0 && red[1] < 60.0 && red[2] < 60.0, "{transfer}: red {red:?}");
    }
}

#[test]
fn lit_skin_from_a_phone_keeps_its_shades() {
    if !available() {
        return;
    }
    let encoders =
        String::from_utf8_lossy(&run(Command::new("ffmpeg").args(["-hide_banner", "-encoders"])).stdout).into_owned();
    if !encoders.contains("libx265") {
        eprintln!("SKIP: ffmpeg without libx265");
        return;
    }
    // HLG skin of an iPhone clip lit by a window, from the face's median to the brightest spot on the
    // forehead. Its red used to reach SDR white from the middle of this ramp on, so foreheads and cheeks
    // showed as flat orange patches.
    const MEDIAN: [f64; 3] = [0.71, 0.60, 0.51];
    const LIT: [f64; 3] = [0.94, 0.89, 0.82];
    const STEPS: usize = 8;
    let d = dir("hdr-skin");
    let source = d.join("skin.ppm");
    let mut ppm = format!("P6\n{} 40\n65535\n", STEPS * 40).into_bytes();
    for _ in 0..40 {
        for x in 0..STEPS * 40 {
            let t = (x / 40) as f64 / (STEPS - 1) as f64;
            ppm.extend(
                (0..3).flat_map(|c| (((MEDIAN[c] + (LIT[c] - MEDIAN[c]) * t) * 65535.0).round() as u16).to_be_bytes()),
            );
        }
    }
    std::fs::write(&source, ppm).unwrap();
    let path = d.join("skin.mp4");
    let yuv = "scale=in_range=pc:out_color_matrix=bt2020nc:out_range=tv,format=yuv420p10le";
    let x265 = "pools=1:frame-threads=1:log-level=error:crf=4:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited";
    ff(&["-i", source.to_str().unwrap(), "-vf", yuv, "-c:v", "libx265", "-x265-params", x265, "-frames:v", "1"], &path);
    let width = STEPS * 40;
    let frame =
        Renderer::new().unwrap().render(&project(&path, 200_000), 0, width as u32, 40, Wait::Exact, false).unwrap();
    let frame = &frame[..];
    let reds: Vec<f64> = (0..STEPS)
        .map(|i| {
            let pixels: Vec<f64> = (10..30)
                .flat_map(|y| (i * 40 + 10..i * 40 + 30).map(move |x| frame[(y * width + x) * 4] as f64))
                .collect();
            pixels.iter().sum::<f64>() / pixels.len() as f64
        })
        .collect();
    eprintln!("QA HDR lit skin red: {reds:.0?}");
    assert!(reds.windows(2).all(|w| w[1] - w[0] >= 2.0) && reds[STEPS - 1] < 248.0, "red of lit skin: {reds:?}");
}

/// Black where the frame shows nothing; the gradient below is never black.
fn black(frame: &[u8], width: usize, x: usize, y: usize) -> bool {
    frame[(y * width + x) * 4..][..3].iter().all(|&v| v < 12)
}

fn crop_and_shape(p: &mut Project, crop: Crop, shape: Option<Shape>) {
    let ClipContent::Media { transform, shape: current, .. } = &mut p.tracks[0].clips[0].content else {
        unreachable!()
    };
    transform.crop = Some(crop);
    *current = shape;
}

#[test]
fn crop_circle_border_and_shadow_match_ffmpeg() {
    if !available() {
        return;
    }
    let d = dir("crop-shape");
    // A gradient with blue everywhere, so nothing of the picture is black and a shifted crop shows.
    let gradient = "color=black:s=320x180,format=rgb24,geq=r='X*255/W':g='Y*255/H':b=128";
    let source = d.join("gradient.png");
    ff(&["-f", "lavfi", "-i", gradient, "-frames:v", "1"], &source);
    let mut p = project(&source, 200_000);
    let mut renderer = Renderer::new().unwrap();
    let mut frame = |p: &Project, w, h| renderer.render(p, 0, w, h, Wait::Exact, false).unwrap();

    // Cropped edges are cut off to the pixel and the rest stays where it was.
    crop_and_shape(&mut p, Crop { left: 0.25, top: 0.1, right: 0.15, bottom: 0.2 }, None);
    let cropped = frame(&p, 320, 180);
    let error = mae(&cropped, &raw(&source, &["-vf", "crop=192:126:80:18,pad=320:180:80:18:black"]));
    assert!(error < 0.5, "crop: pixel MAE={error}");
    for y in 18..144 {
        assert!(black(&cropped, 320, 79, y) && !black(&cropped, 320, 80, y), "left edge at row {y}");
        assert!(!black(&cropped, 320, 271, y) && black(&cropped, 320, 272, y), "right edge at row {y}");
    }
    assert!(black(&cropped, 320, 150, 17) && !black(&cropped, 320, 150, 18) && black(&cropped, 320, 150, 144));

    // A border sits outside the crop: 6 px of red, then the background again.
    let border = Shape { border_width: 6.0, border_color: "#ff0000".into(), ..Shape::default() };
    crop_and_shape(&mut p, Crop { left: 0.25, top: 0.1, right: 0.15, bottom: 0.2 }, Some(border));
    let bordered = frame(&p, 320, 180);
    let px = |x: usize, y: usize| &bordered[(y * 320 + x) * 4..][..3];
    assert!([74, 79].iter().all(|&x| px(x, 80) == [255, 0, 0]) && black(&bordered, 320, 73, 80), "{:?}", px(74, 80));
    assert!(px(150, 12) == [255, 0, 0] && black(&bordered, 320, 150, 11) && px(150, 149) == [255, 0, 0]);
    assert_eq!(&bordered[(80 * 320 + 150) * 4..][..4], &cropped[(80 * 320 + 150) * 4..][..4], "inside is unchanged");

    // Fully rounded corners on a square crop: a circle, as FFmpeg cuts it, at export and preview sizes.
    let round = Shape { radius: 1.0, ..Shape::default() };
    crop_and_shape(&mut p, Crop { left: 0.21875, right: 0.21875, ..Crop::default() }, Some(round));
    let circle = frame(&p, 320, 180);
    let reference = raw(
        &source,
        &[
            "-filter_complex",
            "color=black:s=320x180[bg];[0]format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='255*lte(hypot(X+0.5-160,Y+0.5-90),90)'[fg];[bg][fg]overlay=format=auto",
            "-frames:v",
            "1",
        ],
    );
    let error = mae(&circle, &reference);
    assert!(error < 1.0, "circle: pixel MAE={error}");
    assert!(black(&circle, 320, 72, 2) && black(&circle, 320, 247, 177) && !black(&circle, 320, 160, 2));
    let half = frame(&p, 160, 90);
    let shrunk: Vec<u8> = (0..90 * 160 * 4)
        .map(|i| {
            let (c, x, y) = (i % 4, i / 4 % 160, i / 640);
            let at = |dx: usize, dy: usize| circle[((2 * y + dy) * 320 + 2 * x + dx) * 4 + c] as u32;
            ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8
        })
        .collect();
    let error = mae(&half, &shrunk);
    assert!(error < 2.0, "circle at half size: pixel MAE={error}");

    // A shadow darkens the white canvas below the layer, less above it, and nothing far away.
    p.canvas.background = "#ffffff".into();
    crop_and_shape(&mut p, Crop::default(), Some(Shape { shadow: 1.0, ..Shape::default() }));
    let ClipContent::Media { transform, .. } = &mut p.tracks[0].clips[0].content else { unreachable!() };
    transform.scale = 0.5;
    let shadowed = frame(&p, 320, 180);
    let grey = |x: usize, y: usize| shadowed[(y * 320 + x) * 4];
    assert!(
        grey(160, 136) < 200 && grey(160, 43) > grey(160, 136) && grey(160, 170) == 255,
        "{:?}",
        [grey(160, 136), grey(160, 43)]
    );

    // The blurred background shows only what the crop keeps: the darker red left half, not the red right one.
    p.canvas.background_blur = 1.0;
    crop_and_shape(&mut p, Crop { right: 0.5, ..Crop::default() }, None);
    let ClipContent::Media { transform, .. } = &mut p.tracks[0].clips[0].content else { unreachable!() };
    transform.scale = 1.0;
    let blurred = frame(&p, 320, 180);
    let red = blurred[(90 * 320 + 310) * 4];
    assert!(red < 140, "red {red} of the cut-off half shows in the background");
}

fn masked(p: &mut Project, mask: Option<Mask>) {
    let ClipContent::Media { transform, .. } = &mut p.tracks[0].clips[0].content else { unreachable!() };
    transform.mask = mask;
}

/// The gradient over black with FFmpeg's alpha `a` (0 to 255 of X and Y, the pixel's top-left corner).
fn ffmpeg_mask(source: &Path, a: &str) -> Vec<u8> {
    let graph = format!(
        "color=black:s=320x180[bg];[0]format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='{a}'[fg];[bg][fg]overlay=format=auto"
    );
    raw(source, &["-filter_complex", &graph, "-frames:v", "1"])
}

#[test]
fn circle_rectangle_and_linear_masks_match_ffmpeg_in_preview_and_export() {
    if !available() {
        return;
    }
    let d = dir("mask");
    let gradient = "color=black:s=320x180,format=rgb24,geq=r='X*255/W':g='Y*255/H':b=128";
    let source = d.join("gradient.png");
    ff(&["-f", "lavfi", "-i", gradient, "-frames:v", "1"], &source);
    let mut p = project(&source, 200_000);
    let mut renderer = Renderer::new().unwrap();
    let mut frame = |p: &Project, w, h| renderer.render(p, 0, w, h, Wait::Exact, false).unwrap();
    let mut failures = Vec::new();
    let mut check = |what: &str, ours: &[u8], theirs: &[u8], most: f64| {
        let error = mae(ours, theirs);
        if error >= most {
            failures.push(format!("{what}: pixel MAE={error}"));
        }
    };

    // A round circle of radius 48 px right of and above the middle, cut to the pixel.
    let circle = Mask { x: 0.1, y: -0.1, width: 0.3, height: 0.3 * 320.0 / 180.0, ..Mask::default() };
    masked(&mut p, Some(circle));
    let ours = frame(&p, 320, 180);
    check("circle", &ours, &ffmpeg_mask(&source, "255*lte(hypot(X+0.5-192,Y+0.5-72),48)"), 1.0);
    // The preview at half the size draws the same circle, half as large.
    let half = frame(&p, 160, 90);
    let shrunk: Vec<u8> = (0..90 * 160 * 4)
        .map(|i| {
            let (c, x, y) = (i % 4, i / 4 % 160, i / 640);
            let at = |dx: usize, dy: usize| ours[((2 * y + dy) * 320 + 2 * x + dx) * 4 + c] as u32;
            ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8
        })
        .collect();
    check("circle at half size", &half, &shrunk, 2.0);

    // A rectangle 160 × 72 px turned 30° clockwise, inverted: the picture shows only around it.
    let turned =
        Mask { kind: MaskKind::Rectangle, width: 0.5, height: 0.4, rotation: 30.0, invert: true, ..Mask::default() };
    masked(&mut p, Some(turned));
    let (dx, dy) = ("(X+0.5-160)", "(Y+0.5-90)");
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let inside = format!("lte(abs({dx}*{c}+{dy}*{s}),80)*lte(abs({dy}*{c}-{dx}*{s}),36)");
    check("inverted turned rectangle", &frame(&p, 320, 180), &ffmpeg_mask(&source, &format!("255*(1-{inside})")), 1.5);

    // A linear mask with half the shorter side of feather: the top shows, fading out over 90 px around the middle.
    let linear = Mask { kind: MaskKind::Linear, feather: 0.5, ..Mask::default() };
    masked(&mut p, Some(linear));
    let t = "clip((Y+0.5-45)/90,0,1)";
    let fade = format!("255*(1-{t}*{t}*(3-2*{t}))");
    let ours = frame(&p, 320, 180);
    check("linear with feather", &ours, &ffmpeg_mask(&source, &fade), 1.0);

    // The export draws the same mask: the frame through BT.709 4:2:0 as FFmpeg's reference goes through it.
    let out = d.join("linear.mp4");
    let options = nuzky_engine::export::ExportOptions {
        preset: "ultrafast".into(),
        replace_existing: true,
        ..Default::default()
    };
    let cancel = std::sync::atomic::AtomicBool::new(false);
    nuzky_engine::export::export(&p, &d.join("cache"), &out, &options, &cancel, |_| {}).unwrap();
    let reference = d.join("linear-reference.png");
    std::fs::write(d.join("linear-reference.rgba"), &ours).unwrap();
    ff(
        &[
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            "320x180",
            "-i",
            d.join("linear-reference.rgba").to_str().unwrap(),
        ],
        &reference,
    );
    let through_yuv = format!(
        "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,scale=in_color_matrix=bt709:in_range=tv:flags={SWS_FLAGS}"
    );
    check("exported", &raw(&out, &["-frames:v", "1"]), &raw(&reference, &["-vf", &through_yuv]), 1.5);

    // Without a mask the clip shows whole again.
    masked(&mut p, None);
    check("no mask", &frame(&p, 320, 180), &raw(&source, &["-vf", "format=rgba"]), 0.5);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn crop_follows_the_picture_as_shown_after_exif_rotation_and_mirroring() {
    if !available() {
        return;
    }
    let d = dir("crop-orientation");
    let source = d.join("gradient.jpg");
    let gradient = "color=black:s=96x64,format=rgb24,geq=r='X*255/W':g='Y*255/H':b=128";
    ff(&["-f", "lavfi", "-i", gradient, "-frames:v", "1", "-q:v", "2"], &source);
    let jpeg = std::fs::read(&source).unwrap();
    let mut renderer = Renderer::new().unwrap();
    // Upright, turned 90° and turned 90° with a mirror, as a front camera saves selfies.
    for orientation in [1, 6, 5] {
        let path = d.join(format!("orientation-{orientation}.jpg"));
        std::fs::write(&path, with_exif_orientation(&jpeg, orientation)).unwrap();
        let mut p = project(&path, 200_000);
        let (w, h) = (p.canvas.width, p.canvas.height);
        crop_and_shape(&mut p, Crop { left: 0.25, top: 0.125, right: 0.125, bottom: 0.25 }, None);
        let got = renderer.render(&p, 0, w, h, Wait::Exact, false).unwrap();
        let (left, top) = (w / 4, h / 8);
        let filter = format!("crop={}:{}:{left}:{top},pad={w}:{h}:{left}:{top}:black", w * 5 / 8, h * 5 / 8);
        let error = mae(&got, &raw(&path, &["-frames:v", "1", "-vf", &filter]));
        assert!(error < 3.0, "orientation {orientation}: pixel MAE={error}");
    }
}

/// How far a caption in a small preview is from the export scaled down by FFmpeg, as the mean pixel error
/// over the caption's rows.
fn caption_preview_error(name: &str, style: TextStyle, scale: f32) -> f64 {
    use nuzky_engine::edit::{CaptionSegment, EditCmd, TransformPatch};
    let d = dir(name);
    // Grey, so the black outline shows like it does over a video.
    let grey = d.join("grey.png");
    ff(&["-f", "lavfi", "-i", "color=0x808080:s=1080x1920", "-frames:v", "1"], &grey);
    let mut p = project(&grey, 1_000_000);
    let segment = CaptionSegment { start_us: 0, end_us: 1_000_000, text: "Poslední dva".into(), words: Vec::new() };
    let transform = Some(TransformPatch { scale: Some(scale), ..TransformPatch::default() });
    p.apply(EditCmd::AddCaptions {
        segments: vec![segment],
        style,
        anim_in: None,
        anim_out: None,
        transform,
        translation: None,
    })
    .unwrap();
    let mut renderer = Renderer::new().unwrap();
    let export = d.join("export.rgba");
    // As export draws its frames.
    std::fs::write(&export, renderer.render(&p, 500_000, 1080, 1920, Wait::Exact, true).unwrap()).unwrap();
    // The preview of a vertical video beside the library, the inspector and the AI panel in a 1080p window.
    let (w, h) = (296, 526);
    let preview = renderer.render(&p, 500_000, w, h, Wait::Exact, false).unwrap();
    let reference = d.join("reference.rgba");
    let scale = format!("scale={w}:{h}:flags=area");
    let input = ["-f", "rawvideo", "-pix_fmt", "rgba", "-s", "1080x1920", "-i", export.to_str().unwrap()];
    ff(&[&input[..], &["-vf", &scale, "-f", "rawvideo", "-pix_fmt", "rgba"]].concat(), &reference);
    let reference = std::fs::read(&reference).unwrap();
    // Only the rows of the caption: the plain frame around it would hide any difference.
    let row = w as usize * 4;
    let lit: Vec<usize> = (0..h as usize)
        .filter(|y| reference[y * row..(y + 1) * row].as_chunks::<4>().0.iter().any(|px| px[0].abs_diff(128) > 40))
        .collect();
    let band = lit[0] * row..(lit[lit.len() - 1] + 1) * row;
    mae(&preview[band.clone()], &reference[band])
}

#[test]
fn captions_in_a_small_preview_match_the_export_scaled_down_by_ffmpeg() {
    if !available() {
        return;
    }
    let style = TextStyle {
        font_family: None,
        font_size: 110.0,
        color: "#ffffff".into(),
        bold: true,
        font_weight: None,
        stroke_width: 11.0,
        stroke_color: "#000000".into(),
        background: None,
        max_width: None,
        highlight: None,
        keywords: None,
        shadow: None,
        letter_case: Default::default(),
        letter_spacing: 0.0,
        line_spacing: 0.0,
        align: TextAlign::Center,
        box_radius: BOX_RADIUS,
        max_lines: None,
        even_lines: false,
    };
    let error = caption_preview_error("preview-captions", style, 1.0);
    assert!(error < 4.0, "caption pixel MAE={error}");
}

#[test]
fn a_shadowed_caption_in_a_small_preview_matches_the_export_scaled_down_by_ffmpeg() {
    if !available() {
        return;
    }
    // The creator's CapCut look at 152 %: size 12, a black shadow at 41 %, Blur 23 %, Distance 5, -45°, in
    // capitals and spaced, over two lines; then a hard shadow up and to the left, where a misplaced one shows.
    let size = 12.0 * 5.1;
    let reel = TextShadow { color: "#000000".into(), opacity: 0.41, blur: 23.0, distance: 5.0, angle: -45.0 };
    let hard = TextShadow { color: "#000000".into(), opacity: 1.0, blur: 7.0, distance: 20.0, angle: 135.0 };
    for (name, shadow) in [("preview-shadowed-captions", reel), ("preview-hard-shadow", hard)] {
        let style = TextStyle {
            font_family: None,
            font_size: size,
            color: "#fff059".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
            stroke_color: "#000000".into(),
            background: None,
            max_width: Some(300.0),
            highlight: None,
            keywords: None,
            shadow: Some(shadow),
            letter_case: LetterCase::Upper,
            letter_spacing: 0.05,
            line_spacing: 0.1,
            align: TextAlign::Center,
            box_radius: BOX_RADIUS,
            max_lines: None,
            even_lines: false,
        };
        let error = caption_preview_error(name, style, 1.52);
        assert!(error < 4.0, "{name}: caption pixel MAE={error}");
    }
}

/// A freeze frame is the frame its video showed at the playhead, HDR tone mapped, turned and mirrored as an iPhone
/// selfie is, and stays that frame for its whole length while the video around it moves.
#[test]
fn a_freeze_frame_shows_the_frame_its_video_showed_at_the_playhead() {
    use nuzky_engine::edit::EditCmd;
    if !available() {
        return;
    }
    let d = dir("freeze-frame");
    let stored = d.join("stored.mp4");
    let x265 = "pools=1:frame-threads=1:log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited";
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=30:duration=2",
            "-vf",
            "format=yuv420p10le",
            "-c:v",
            "libx265",
            "-x265-params",
            x265,
        ],
        &stored,
    );
    let path = d.join("selfie.mp4");
    let source = stored.to_str().unwrap();
    ff(&["-display_rotation", "90", "-display_hflip", "-i", source, "-c", "copy"], &path);
    let mut original = project(&path, 2_000_000);
    let (w, h) = (original.canvas.width, original.canvas.height);
    // Frozen during its entry animation, it holds the size and fade it had there.
    original.tracks[0].clips[0].anim_in = Some(Animation { kind: AnimationKind::ZoomOut, duration_us: 1_500_000 });
    let mut frozen = original.clone();
    let at = 1_016_000;
    let cmd = EditCmd::FreezeFrame { clip_id: "qa-clip".into(), at_us: at, duration_us: None };
    frozen.apply(cmd).unwrap();
    let mut renderer = Renderer::new().unwrap();
    let shown = renderer.render(&original, at, w, h, Wait::Exact, false).unwrap();
    let later = renderer.render(&original, 1_500_000, w, h, Wait::Exact, false).unwrap();
    assert!(mae(&shown, &later) > 5.0, "the video moves, so a held frame can be told apart");
    for t in [at, 2_500_000, 3_990_000] {
        let got = renderer.render(&frozen, t, w, h, Wait::Exact, false).unwrap();
        assert!(got == shown, "at {t} µs the freeze shows another frame: MAE {}", mae(&got, &shown));
    }
    let after = renderer.render(&frozen, 4_016_000 + 484_000, w, h, Wait::Exact, false).unwrap();
    assert!(mae(&after, &later) < 1.0, "after the freeze the video plays on from where it stopped");
}
