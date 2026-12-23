use crate::qa_support::*;
use nuzky_engine::{
    export::{
        AudioLoudness, Delivery, EncoderChoice, ExportOptions, ExportPhase, Quality, VideoCodec, export, export_size,
        hardware_hevc,
    },
    loudness::Meter,
    media::probe,
    model::*,
};
use std::{
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
fn source(path: &Path) {
    ff(&["-f", "lavfi", "-i", "color=red:s=64x64:r=25:d=0.4", "-c:v", "libx264", "-threads", "2"], path);
}
fn options() -> ExportOptions {
    ExportOptions { preset: "ultrafast".into(), replace_existing: true, ..ExportOptions::default() }
}
#[test]
fn export_odd_canvas_duration_and_av_cut_match_timeline() {
    if !available() {
        return;
    }
    let d = dir("export-cut");
    let mut p = Project::new("Cut QA");
    p.canvas.width = 65;
    p.canvas.height = 67;
    p.canvas.fps = 25;
    for (id, color, tone, start, duration) in [("a", "red", 440, 0, 600_000), ("b", "blue", 880, 600_000, 400_000)] {
        let path = d.join(format!("{id}.mp4"));
        ff(
            &[
                "-f",
                "lavfi",
                "-i",
                &format!("color={color}:s=64x64:r=25:d=1"),
                "-f",
                "lavfi",
                "-i",
                &format!("sine=f={tone}:r=48000:d=1"),
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-c:a",
                "aac",
            ],
            &path,
        );
        p.assets.push(probe(&path, id.into()).unwrap());
        let mut c = clip(id, id, start, duration);
        if let ClipContent::Media { source_in_us, .. } = &mut c.content {
            *source_in_us = 200_000;
        }
        p.tracks[0].clips.push(c);
    }
    // Recreate only this test's caches: input IDs are intentionally stable for reproduction.
    let cache = d.join("cache");
    for a in &p.assets {
        let f = nuzky_engine::audio::pcm_path(&cache, a);
        if f.exists() {
            std::fs::remove_file(f).unwrap();
        }
    }
    let out = d.join("cut.mp4");
    export(&p, &cache, &out, &options(), &AtomicBool::new(false), |_| {}).unwrap();
    let j = info(&out);
    let streams = j["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    let audio = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
    assert_eq!(video["width"].as_u64().unwrap() % 2, 0);
    assert_eq!(video["height"].as_u64().unwrap() % 2, 0);
    assert_eq!(video["nb_frames"].as_str().unwrap(), "25");
    let mut failures = Vec::new();
    for (name, s, tolerance) in [("video", video, 0.001), ("audio", audio, 1024.0 / 48000.0 + 0.001)] {
        let duration = s["duration"].as_str().unwrap().parse::<f64>().unwrap();
        let start = s["start_time"].as_str().unwrap().parse::<f64>().unwrap();
        eprintln!("QA export {name} start={start} duration={duration}");
        if start.abs() > 0.001 || (duration - 1.0).abs() > tolerance {
            failures.push(format!("{name}: start={start}, duration={duration}"));
        }
    }
    let pixels = raw(&out, &[]);
    let frame_len = (video["width"].as_u64().unwrap() * video["height"].as_u64().unwrap() * 4) as usize;
    let center = (video["height"].as_u64().unwrap() / 2 * video["width"].as_u64().unwrap()
        + video["width"].as_u64().unwrap() / 2) as usize
        * 4;
    if pixels.len() / frame_len != 25 {
        failures.push(format!("decoded {} frames instead of 25", pixels.len() / frame_len));
    }
    for (frame, red) in [(14, true), (15, false), (24, false)] {
        if (frame + 1) * frame_len > pixels.len() {
            continue;
        }
        let px = &pixels[frame * frame_len + center..frame * frame_len + center + 3];
        if if red { px[0] < 200 || px[2] > 30 } else { px[2] < 200 || px[0] > 30 } {
            failures.push(format!("frame {frame}: {px:?}"));
        }
    }
    let audio = run(Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&out)
        .args(["-f", "f32le", "-ac", "1", "-ar", "48000", "-"]))
    .stdout;
    let samples: Vec<f32> = audio.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect();
    let power = |center: usize, f: f64| {
        let mut re = 0.0;
        let mut im = 0.0;
        for (n, &x) in samples[center - 240..center + 240].iter().enumerate() {
            let a = std::f64::consts::TAU * f * n as f64 / 48000.0;
            re += x as f64 * a.cos();
            im += x as f64 * a.sin();
        }
        re * re + im * im
    };
    let switch = (26000..32000).step_by(48).find(|&n| power(n, 880.0) > power(n, 440.0)).unwrap();
    eprintln!("QA tone switch {switch} samples = {:.3}s", switch as f64 / 48000.0);
    if (switch as i64 - 28800).abs() > 1024 {
        failures.push(format!("tone switch sample={switch}, expected=28800"));
    }
    assert!(!out.with_extension("nuzky-part.mp4").exists());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
/// Red, green and blue seconds at 440, 660 and 880 Hz over music that turns from 300 to 1000 Hz at 1.5 s. A part from
/// 1.21 s to 2.4 s holds only what the timeline shows and plays there: it starts on the next frame, 1.24 s, so it is
/// 1.16 s of green, then blue from 2.0 s, the music as it plays at those times, and the sound alone is its very samples.
/// The check reads it in the file's own time.
#[test]
fn export_of_a_part_holds_only_that_part_of_the_timeline() {
    if !available() {
        return;
    }
    let d = dir(&format!("export-part-{}", nuzky_engine::edit::new_id()));
    let mut p = Project::new("Part QA");
    (p.canvas.width, p.canvas.height, p.canvas.fps) = (64, 64, 25);
    for (i, (id, colour, tone)) in
        [("red", "red", 440), ("green", "lime", 660), ("blue", "blue", 880)].into_iter().enumerate()
    {
        let path = d.join(format!("{id}.mp4"));
        let (picture, sound) = (format!("color={colour}:s=64x64:r=25:d=1"), format!("sine=f={tone}:r=48000:d=1"));
        ff(
            &[
                "-f",
                "lavfi",
                "-i",
                &picture,
                "-f",
                "lavfi",
                "-i",
                &sound,
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-c:a",
                "pcm_s16le",
            ],
            &path,
        );
        p.assets.push(probe(&path, id.into()).unwrap());
        p.tracks[0].clips.push(clip(id, id, i as i64 * 1_000_000, 1_000_000));
    }
    let song = d.join("music.wav");
    let music = ["-f", "lavfi", "-i", "sine=f=300:r=48000:d=1.5", "-f", "lavfi", "-i", "sine=f=1000:r=48000:d=1.5"];
    ff(&[&music[..], &["-filter_complex", "[0][1]concat=n=2:v=0:a=1", "-c:a", "pcm_s16le"]].concat(), &song);
    p.assets.push(probe(&song, "music".into()).unwrap());
    // A 3 kHz beep that starts where the part ends, heard nowhere inside it.
    let beep = d.join("beep.wav");
    ff(&["-f", "lavfi", "-i", "sine=f=3000:r=48000:d=0.6", "-c:a", "pcm_s16le"], &beep);
    p.assets.push(probe(&beep, "beep".into()).unwrap());
    for (id, clips) in
        [("music", vec![clip("song", "music", 0, 3_000_000)]), ("beep", vec![clip("beep", "beep", 2_400_000, 600_000)])]
    {
        let mut track = p.tracks[0].clone();
        (track.id, track.kind, track.clips) = (id.into(), TrackKind::Audio, clips);
        p.tracks.push(track);
    }
    let range = nuzky_engine::edit::TimeRange { start_us: 1_210_000, end_us: 2_400_000 };
    let (cache, out) = (d.join("cache"), d.join("part.mp4"));
    let part = ExportOptions { range: Some(range), ..options() };
    let measured = export(&p, &cache, &out, &part, &AtomicBool::new(false), |_| {}).unwrap();

    let j = info(&out);
    let streams = j["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(video["nb_frames"], "29", "{video}");
    let length = |s: &serde_json::Value| s["duration"].as_str().unwrap().parse::<f64>().unwrap();
    assert!((length(video) - 1.16).abs() < 0.001, "{video}");
    let audio = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
    assert!((length(audio) - 1.16).abs() < 1024.0 / 48_000.0 + 0.001, "{audio}");
    let pixels = raw(&out, &[]);
    let frame = 64 * 64 * 4;
    let colours: Vec<&str> = pixels
        .chunks(frame)
        .map(|f| match [f[2080] > 150, f[2081] > 150, f[2082] > 150] {
            [true, false, false] => "red",
            [false, true, false] => "green",
            [false, false, true] => "blue",
            _ => "other",
        })
        .collect();
    let mut want = vec!["green"; 19];
    want.extend(["blue"; 10]);
    assert_eq!(colours, want, "frames 1.24 s to 2.0 s are green, 2.0 s to 2.4 s blue");

    let sound =
        run(Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&out).args(["-f", "f32le", "-ac", "1", "-"])).stdout;
    let sound: Vec<f32> = sound.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect();
    // A tone's amplitude over a quarter of a second of the file from `at`, which holds whole periods of each.
    let tone = |hz: f64, at: f64| {
        let start = (at * 48_000.0) as usize;
        let (mut re, mut im) = (0.0, 0.0);
        for (n, x) in sound[start..start + 12_000].iter().enumerate() {
            let a = std::f64::consts::TAU * hz * n as f64 / 48_000.0;
            (re, im) = (re + f64::from(*x) * a.cos(), im + f64::from(*x) * a.sin());
        }
        2.0 * (re * re + im * im).sqrt() / 12_000.0
    };
    let heard = |at: f64| [440.0, 660.0, 880.0, 300.0, 1000.0].map(|hz| tone(hz, at) > 0.03);
    assert_eq!(heard(0.0), [false, true, false, true, false], "green's 660 Hz and the music's 300 Hz first");
    assert_eq!(heard(0.8), [false, false, true, false, true], "blue's 880 Hz and the music's 1000 Hz from 2.0 s");
    // The last AAC frame runs past the part; the beep the timeline plays from 2.4 s stays out of it. The file's last
    // 512 samples lie past the part whether or not the decoder trims the encoder's delay.
    let (mut re, mut im) = (0.0, 0.0);
    for (n, x) in sound[sound.len() - 512..].iter().enumerate() {
        let a = std::f64::consts::TAU * 3000.0 * n as f64 / 48_000.0;
        (re, im) = (re + f64::from(*x) * a.cos(), im + f64::from(*x) * a.sin());
    }
    let beep = 2.0 * (re * re + im * im).sqrt() / 512.0;
    assert!(beep < 0.01, "the beep after the part is heard at {beep}");

    // The check finds stretches in the file's own time and looks at the frames on each side of the cut at 2.0 s.
    assert_eq!((measured.start_us, measured.duration_us, measured.frames), (1_240_000, 1_160_000, 29));
    let review = nuzky_engine::check::review(&p, &measured, &|| false, &mut |_| {}).unwrap();
    let looks: Vec<i64> = review.frame_time_us.concat();
    assert!(looks.contains(&720_000) && looks.contains(&760_000), "{looks:?}");
    assert!(looks.iter().all(|&t| (0..1_160_000).contains(&t)), "{looks:?}");
    assert!(review.findings.iter().all(|f| 0 <= f.start_us && f.end_us <= 1_160_000), "{:?}", review.findings);

    // The sound alone of the same part starts at 1.21 s itself: the samples the timeline plays from there.
    let wav = d.join("part.wav");
    let alone = ExportOptions { audio_only: true, ..part.clone() };
    export(&p, &cache, &wav, &alone, &AtomicBool::new(false), |_| {}).unwrap();
    let samples = |path: &Path| {
        let bytes = run(Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(path).args(["-f", "f32le", "-"])).stdout;
        bytes.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect::<Vec<f32>>()
    };
    let got = samples(&wav);
    assert_eq!(got.len(), (115_200 - 58_080) * 2, "1.21 s to 2.4 s of stereo samples");
    let mut playback = vec![0.0; got.len()];
    nuzky_engine::audio::Mixer::new(cache.clone()).mix(&p, 58_080, &mut playback);
    let worst = got.iter().zip(&playback).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "the part differs from playback by {worst}");
    // Levelled, the gain is measured on the part and the limiter starts on its first sample.
    let social = d.join("social.wav");
    let levelled = ExportOptions { audio_loudness: AudioLoudness::Social, ..alone.clone() };
    export(&p, &cache, &social, &levelled, &AtomicBool::new(false), |_| {}).unwrap();
    assert_eq!(samples(&social).len(), got.len());

    for refused in [(0, 0), (2_000_000, 1_000_000), (-1, 1_000_000), (0, 3_000_001), (2_390_000, 2_400_000)] {
        let range = nuzky_engine::edit::TimeRange { start_us: refused.0, end_us: refused.1 };
        let options = ExportOptions { range: Some(range), ..options() };
        let error = export(&p, &cache, &d.join("refused.mp4"), &options, &AtomicBool::new(false), |_| {});
        assert!(error.is_err(), "{refused:?}");
    }
    assert!(!d.join("refused.mp4").exists());
    std::fs::remove_dir_all(d).unwrap();
}
#[test]
fn export_cancellation_is_prompt_and_preserves_destination() {
    if !available() {
        return;
    }
    let d = dir("export-cancel");
    let input = d.join("source.mp4");
    source(&input);
    let p = project(&input, 2_000_000);
    let out = d.join("destination.mp4");
    std::fs::write(&out, b"existing destination").unwrap();
    let cancel = AtomicBool::new(false);
    let mut cancelled_at = None;
    let mut last = 0;
    let result = export(&p, &d.join("cache"), &out, &options(), &cancel, |progress| {
        last = progress.frame;
        if progress.frame == 2 {
            cancel.store(true, Ordering::Relaxed);
            cancelled_at = Some(Instant::now());
        }
    });
    let since_cancel = cancelled_at.expect("the export reached frame 2").elapsed();
    assert!(result.is_err());
    assert!(format!("{:#}", result.unwrap_err()).contains("cancel"));
    assert!(since_cancel.as_secs_f64() < 5.0, "cancellation took {since_cancel:?}");
    assert_eq!(last, 2);
    assert_eq!(std::fs::read(&out).unwrap(), b"existing destination");
    assert!(!out.with_extension("nuzky-part.mp4").exists());
}
#[test]
fn export_refuses_to_overwrite_source() {
    if !available() {
        return;
    }
    let d = dir("export-source");
    let input = d.join("source.mp4");
    source(&input);
    let before = std::fs::read(&input).unwrap();
    let p = project(&input, 200_000);
    let result = export(&p, &d.join("cache"), &input, &options(), &AtomicBool::new(false), |_| {});
    assert!(result.is_err());
    assert_eq!(std::fs::read(&input).unwrap(), before);
}
#[test]
fn export_temp_path_must_not_destroy_a_source() {
    if !available() {
        return;
    }
    let d = dir("export-temp-source");
    let input = d.join("result.nuzky-part.mp4");
    source(&input);
    let before = std::fs::read(&input).unwrap();
    let p = project(&input, 200_000);
    let out = d.join("result.mp4");
    let result = export(&p, &d.join("cache"), &out, &options(), &AtomicBool::new(false), |_| {});
    assert!(
        std::fs::read(&input).is_ok_and(|bytes| bytes == before),
        "source destroyed by temporary export path, export result={result:?}"
    );
}
#[test]
fn failed_final_rename_leaves_no_temporary_export() {
    if !available() {
        return;
    }
    let d = dir("export-rename-failure");
    let input = d.join("source.mp4");
    source(&input);
    let p = project(&input, 200_000);
    let out = d.join("existing-directory.mp4");
    std::fs::create_dir_all(&out).unwrap();
    let result = export(&p, &d.join("cache"), &out, &options(), &AtomicBool::new(false), |_| {});
    assert!(result.is_err());
    assert!(!out.with_extension("nuzky-part.mp4").exists(), "complete temporary export remains after failed rename");
}

#[test]
fn missing_image_fails_exact_render_and_export_but_preview_survives() {
    let d = dir(&format!("missing-image-{}", nuzky_engine::edit::new_id()));
    let path = d.join("deleted-image.ppm");
    std::fs::write(&path, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
    let mut project = Project::new("missing image");
    project.canvas.width = 64;
    project.canvas.height = 64;
    project.assets.push(probe(&path, "image".into()).unwrap());
    project.tracks[0].clips.push(clip("clip", "image", 0, 100_000));
    std::fs::remove_file(&path).unwrap();
    let mut renderer = nuzky_engine::Renderer::new().unwrap();
    let error = renderer.render(&project, 0, 64, 64, nuzky_engine::Wait::Exact, false).unwrap_err();
    assert!(error.to_string().contains("deleted-image.ppm"), "{error}");
    renderer.render(&project, 0, 64, 64, nuzky_engine::Wait::Ready, false).unwrap();
    let out = d.join("export.mp4");
    let error = export(&project, &d.join("cache"), &out, &options(), &AtomicBool::new(false), |_| {}).unwrap_err();
    assert!(error.to_string().contains("deleted-image.ppm"), "{error}");
    assert!(!out.exists());
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 0);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn export_ignores_missing_unused_muted_and_zero_volume_audio() {
    let d = dir(&format!("unused-audio-{}", nuzky_engine::edit::new_id()));
    let image = d.join("image.ppm");
    std::fs::write(&image, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
    let mut p = Project::new("used audio only");
    p.canvas.width = 64;
    p.canvas.height = 64;
    p.assets.push(probe(&image, "image".into()).unwrap());
    p.tracks[0].clips.push(clip("image", "image", 0, 100_000));
    for id in ["unused", "muted", "zero"] {
        p.assets.push(Asset {
            id: id.into(),
            name: id.into(),
            path: d.join(format!("{id}.wav")).to_string_lossy().into(),
            kind: AssetKind::Audio,
            duration_us: 100_000,
            width: 0,
            height: 0,
            fps: 0.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        });
    }
    let mut muted = p.tracks[0].clone();
    muted.id = "muted".into();
    muted.kind = TrackKind::Audio;
    muted.muted = true;
    muted.clips = vec![clip("muted", "muted", 0, 100_000)];
    let mut zero = muted.clone();
    zero.id = "zero".into();
    zero.muted = false;
    zero.clips = vec![clip("zero", "zero", 0, 100_000)];
    if let ClipContent::Media { volume, .. } = &mut zero.clips[0].content {
        *volume = 0.0;
    }
    p.tracks.extend([muted, zero]);
    let out = d.join("out.mp4");
    export(&p, &d.join("cache"), &out, &options(), &AtomicBool::new(false), |_| {}).unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > 0);
    assert!(!d.join("cache/pcm").exists());
    p.tracks[1].muted = false;
    p.tracks[1].hidden = true;
    let error = export(&p, &d.join("cache"), &out, &options(), &AtomicBool::new(false), |_| {}).unwrap_err();
    assert!(format!("{error:#}").contains("muted.wav"));
    std::fs::remove_dir_all(d).unwrap();
}

/// The sound alone is the timeline as it plays: a WAV of 24-bit PCM at 48 kHz stereo exactly as long as the timeline,
/// with the cut, each clip's volume and Match loudness, the music under it and nothing of a muted track.
#[test]
fn audio_only_export_is_the_timeline_sound_with_its_edits() {
    if !available() {
        return;
    }
    let d = dir(&format!("audio-only-{}", nuzky_engine::edit::new_id()));
    // A voice whose first second is 440 Hz and second 660 Hz, so the cut shows in what plays after it.
    let voice = d.join("voice.wav");
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=f=440:r=48000:d=1",
            "-f",
            "lavfi",
            "-i",
            "sine=f=660:r=48000:d=1",
            "-filter_complex",
            "[0][1]concat=n=2:v=0:a=1",
            "-c:a",
            "pcm_s16le",
        ],
        &voice,
    );
    let (music, muted) = (d.join("music.wav"), d.join("muted.wav"));
    ff(&["-f", "lavfi", "-i", "sine=f=880:r=48000:d=2", "-c:a", "pcm_s16le"], &music);
    ff(&["-f", "lavfi", "-i", "sine=f=220:r=48000:d=2", "-c:a", "pcm_s16le"], &muted);
    let mut p = Project::new("audio only");
    p.canvas.width = 64;
    p.canvas.height = 64;
    for (id, path) in [("voice", &voice), ("music", &music), ("muted", &muted)] {
        p.assets.push(probe(path, id.into()).unwrap());
    }
    let audio_track = |id: &str, clips: Vec<Clip>| {
        let mut track = p.tracks[0].clone();
        (track.id, track.kind, track.clips) = (id.into(), TrackKind::Audio, clips);
        track
    };
    let mut first = clip("first", "voice", 0, 600_000);
    let mut second = clip("second", "voice", 600_000, 400_000);
    let mut under = clip("under", "music", 0, 1_000_000);
    if let ClipContent::Media { volume, .. } = &mut first.content {
        *volume = 0.5;
    }
    // 0.6 s to 1.2 s of the voice is cut out; the rest plays at -16 LUFS.
    if let ClipContent::Media { source_in_us, normalize, .. } = &mut second.content {
        (*source_in_us, *normalize) = (1_200_000, true);
    }
    if let ClipContent::Media { volume, .. } = &mut under.content {
        *volume = 0.25;
    }
    let mut silent = audio_track("muted", vec![clip("unheard", "muted", 0, 1_000_000)]);
    silent.muted = true;
    let tracks = [audio_track("voice", vec![first, second]), audio_track("music", vec![under]), silent];
    p.tracks = tracks.into();
    assert_eq!(p.duration_us(), 1_000_000);

    let (out, cache) = (d.join("sound.wav"), d.join("cache"));
    let audio = ExportOptions { audio_only: true, ..options() };
    export(&p, &cache, &out, &audio, &AtomicBool::new(false), |_| {}).unwrap();
    let j = info(&out);
    let stream = &j["streams"][0];
    assert_eq!(j["format"]["format_name"], "wav", "{j}");
    assert_eq!(
        (stream["codec_name"].as_str(), stream["sample_rate"].as_str()),
        (Some("pcm_s24le"), Some("48000")),
        "{j}"
    );
    assert_eq!(stream["channels"], 2, "{j}");
    let sound = run(Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&out).args(["-f", "f32le", "-"])).stdout;
    let sound: Vec<f32> = sound.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect();
    assert_eq!(sound.len(), 48_000 * 2, "exactly the timeline's second of stereo samples");

    // Sample for sample what the preview plays, to 24 bits.
    let mut playback = vec![0.0; sound.len()];
    nuzky_engine::audio::Mixer::new(cache.clone()).mix(&p, 0, &mut playback);
    let worst = sound.iter().zip(&playback).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "the file differs from playback by {worst}");

    // Amplitude of a tone in the left channel over a quarter of a second from `at`, which holds whole periods of it.
    let tone = |hz: f64, at: f64| {
        let start = (at * 48_000.0) as usize;
        let (mut re, mut im) = (0.0, 0.0);
        for n in 0..12_000 {
            let a = std::f64::consts::TAU * hz * n as f64 / 48_000.0;
            re += f64::from(sound[(start + n) * 2]) * a.cos();
            im += f64::from(sound[(start + n) * 2]) * a.sin();
        }
        2.0 * (re * re + im * im).sqrt() / 12_000.0
    };
    // FFmpeg's sine is 1/8 of full scale.
    let near = |got: f64, want: f64| (got - want).abs() < want * 0.05 + 1e-4;
    let before_cut = [tone(440.0, 0.1), tone(880.0, 0.1), tone(660.0, 0.1), tone(220.0, 0.1)];
    assert!(near(before_cut[0], 0.0625) && near(before_cut[1], 0.03125), "volumes 0.5 and 0.25: {before_cut:?}");
    assert!(before_cut[2] < 1e-3 && before_cut[3] < 1e-3, "no 660 Hz before the cut, no muted track: {before_cut:?}");
    let after_cut = [tone(660.0, 0.7), tone(880.0, 0.7), tone(440.0, 0.7), tone(220.0, 0.7)];
    assert!(after_cut[0] > 0.125 * 1.2, "Match loudness raises the voice towards -16 LUFS: {after_cut:?}");
    assert!(near(after_cut[1], 0.03125), "the music plays on under the cut: {after_cut:?}");
    assert!(after_cut[2] < 1e-3 && after_cut[3] < 1e-3, "the cut 440 Hz and the muted track stay out: {after_cut:?}");
    assert!(
        std::fs::read_dir(&d).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(".nuzky-part"))
    );
    std::fs::remove_dir_all(d).unwrap();
}

fn reels() -> ExportOptions {
    ExportOptions { delivery: Some(Delivery::Reels), replace_existing: true, ..ExportOptions::default() }
}

/// Voiced syllables at 3.3 per second in phrases of 2.2 s, each phrase opening with a plosive
/// burst: speech's 19 dB between true peak and loudness, without needing a voice synthesiser.
const SPEECH: &str = "(sin(2*PI*130*t)+0.7*sin(2*PI*260*t)+0.5*sin(2*PI*390*t)+0.35*sin(2*PI*700*t)\
    +0.25*sin(2*PI*1100*t)+0.15*sin(2*PI*2500*t))*pow(max(0\\,sin(2*PI*3.3*t))\\,4)*between(mod(t\\,3)\\,0\\,2.2)\
    +4.5*exp(-150*mod(t\\,3))*sin(2*PI*2200*t)";

/// A talking head of `seconds`: a still picture, the speech-like sound through `level`
/// (an FFmpeg audio filter) and quiet pink room tone. Sound stays float PCM, so only the export
/// changes it.
fn talking_head(path: &Path, seconds: u32, level: &str, size: (u32, u32), fps: u32) {
    ff(
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("color=c=0x2b3a4a:s={}x{}:r={fps}:d={seconds}", size.0, size.1),
            "-f",
            "lavfi",
            "-i",
            &format!("aevalsrc={SPEECH}|{SPEECH}:s=48000:d={seconds}"),
            "-f",
            "lavfi",
            "-i",
            &format!("anoisesrc=color=pink:amplitude=0.004:seed=1:sample_rate=48000:duration={seconds}"),
            "-filter_complex",
            &format!("[1:a]{level}[s];[s][2:a]amix=inputs=2:normalize=0[a]"),
            "-map",
            "0:v",
            "-map",
            "[a]",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "pcm_f32le",
        ],
        path,
    );
}

/// Integrated loudness (LUFS) and true peak (dBTP) as FFmpeg's EBU R128 meter reads the file.
fn ebur128(path: &Path) -> (f64, f64) {
    let out = run(Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-i"]).arg(path).args([
        "-vn",
        "-af",
        "ebur128=peak=true",
        "-f",
        "null",
        "-",
    ]));
    let log = String::from_utf8_lossy(&out.stderr);
    let summary = &log[log.rfind("Summary:").expect("ebur128 summary")..];
    let value = |key: &str, unit: &str| -> f64 {
        let rest = &summary[summary.find(key).unwrap() + key.len()..];
        rest[..rest.find(unit).unwrap()].trim().parse().unwrap()
    };
    (value("I:", "LUFS"), value("Peak:", "dBFS"))
}

/// The sound of a file as FFmpeg decodes it: 48 kHz stereo float.
fn decode(path: &Path) -> Vec<f32> {
    let out = run(Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"]));
    out.stdout.as_chunks::<4>().0.iter().map(|&b| f32::from_le_bytes(b)).collect()
}

/// Top-level MP4 boxes in file order.
fn atoms(path: &Path) -> Vec<String> {
    let bytes = std::fs::read(path).unwrap();
    let mut found = Vec::new();
    let mut at = 0usize;
    while at + 8 <= bytes.len() {
        let mut size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        found.push(String::from_utf8_lossy(&bytes[at + 4..at + 8]).into_owned());
        if size == 1 {
            size = u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap()) as usize;
        } else if size == 0 {
            break;
        }
        at += size.max(8);
    }
    found
}

fn reels_project(path: &Path, seconds: u32) -> Project {
    project(path, seconds as i64 * 1_000_000)
}

/// Checks the delivery format; returns the integrated loudness and true peak.
fn check_delivery_file(out: &Path, seconds: f64, width: u32, height: u32, fps: u32) -> (f64, f64) {
    let j = info(out);
    let streams = j["streams"].as_array().unwrap();
    let video = streams.iter().find(|s| s["codec_type"] == "video").unwrap();
    let audio = streams.iter().find(|s| s["codec_type"] == "audio").unwrap();
    let fields = |stream: &serde_json::Value, keys: &[&str]| -> Vec<String> {
        keys.iter().map(|k| stream[*k].to_string().trim_matches('"').to_owned()).collect()
    };
    assert_eq!(
        fields(video, &["codec_name", "profile", "width", "height", "r_frame_rate", "avg_frame_rate", "pix_fmt"]),
        ["h264", "High", &width.to_string(), &height.to_string(), &format!("{fps}/1"), &format!("{fps}/1"), "yuv420p"]
    );
    assert_eq!(
        fields(video, &["color_space", "color_transfer", "color_primaries", "color_range"]),
        ["bt709", "bt709", "bt709", "tv"]
    );
    assert_eq!(fields(audio, &["codec_name", "sample_rate", "channels"]), ["aac", "48000", "2"]);
    // x264 writes its settings into the stream; these are medium's, which veryfast (ref=1 subme=2 trellis=0)
    // was not, and which keep the detail the platforms' own encode starts from.
    let bytes = std::fs::read(out).unwrap();
    let settings = String::from_utf8_lossy(&bytes);
    let settings: String = settings
        .split("options: ")
        .nth(1)
        .expect("x264 settings in the stream")
        .chars()
        .take_while(|&c| c != '\0')
        .collect();
    for option in ["ref=3", "subme=7", "trellis=1"] {
        assert!(settings.split(' ').any(|s| s == option), "{option} missing from x264 settings: {settings}");
    }
    let boxes = atoms(out);
    let position = |name: &str| boxes.iter().position(|b| b == name).unwrap();
    assert!(position("moov") < position("mdat"), "moov must come first so playback starts at once: {boxes:?}");
    for stream in [video, audio] {
        let duration: f64 = stream["duration"].as_str().unwrap().parse().unwrap();
        let kind = &stream["codec_type"];
        assert!((duration - seconds).abs() <= 1024.0 / 48000.0 + 0.001, "{kind} lasts {duration} s");
    }
    ebur128(out)
}

#[test]
fn reels_preset_writes_the_platform_format_at_minus_14_lufs() {
    if !available() {
        return;
    }
    let d = dir("reels-loudness");
    // (a) quiet speech near -26 LUFS whose plosives peak 19 dB above it, (b) a loud, clipped mix
    // near -6 LUFS with peaks over 0 dBTP that must come down.
    for (name, level, source_lufs) in [("quiet", "volume=0.1", -26.0), ("loud", "volume=3,asoftclip=type=tanh", -6.0)] {
        let input = d.join(format!("{name}.mkv"));
        talking_head(&input, 6, level, (108, 192), 30);
        let (lufs, peak) = ebur128(&input);
        eprintln!("QA reels {name} source: {lufs} LUFS, {peak} dBTP");
        assert!((lufs - source_lufs).abs() < 1.0, "{name} source is {lufs} LUFS");
        let out = d.join(format!("{name}-reel.mp4"));
        let started = Instant::now();
        let mut phases = Vec::new();
        export(&reels_project(&input, 6), &d.join("cache"), &out, &reels(), &AtomicBool::new(false), |p| {
            if phases.last() != Some(&p.phase) {
                phases.push(p.phase);
            }
        })
        .unwrap();
        let (lufs, peak) = check_delivery_file(&out, 6.0, 1080, 1920, 30);
        eprintln!("QA reels {name} export: {lufs} LUFS, {peak} dBTP in {:?}", started.elapsed());
        assert!((lufs + 14.0).abs() <= 1.0, "{name}: {lufs} LUFS");
        assert!(peak <= -1.0, "{name}: true peak {peak} dBTP");
        assert_eq!(phases, [ExportPhase::Loudness, ExportPhase::Rendering]);
    }
}

/// Without a preset the levels stay the project's, but an overdriven recording or a mix over full scale does not leave
/// the file over it.
#[test]
fn an_export_without_a_preset_keeps_the_levels_and_holds_the_peaks() {
    if !available() {
        return;
    }
    let d = dir("plain-peaks");
    for (name, level, most_lower) in [("quiet", "volume=0.1", 0.2), ("loud", "volume=3,asoftclip=type=tanh", 2.0)] {
        let input = d.join(format!("{name}.mkv"));
        talking_head(&input, 4, level, (108, 192), 30);
        let out = d.join(format!("{name}.mp4"));
        export(&reels_project(&input, 4), &d.join("cache"), &out, &options(), &AtomicBool::new(false), |_| {}).unwrap();
        let ((was, over), (lufs, peak)) = (ebur128(&input), ebur128(&out));
        eprintln!("QA plain {name}: source {was} LUFS {over} dBTP, export {lufs} LUFS {peak} dBTP");
        assert!((-0.2..=most_lower).contains(&(was - lufs)) && peak < 0.0, "{name}: {lufs} LUFS, {peak} dBTP");
    }
}

#[test]
fn reels_loudness_passes_stop_within_a_second_of_cancel() {
    if !available() {
        return;
    }
    let d = dir("reels-cancel");
    let input = d.join("long.mkv");
    // A minute of speech, which needs the limiter and so several levelling passes.
    talking_head(&input, 60, "volume=0.1", (108, 192), 30);
    let out = d.join("destination.mp4");
    std::fs::write(&out, b"existing destination").unwrap();
    let cancel = AtomicBool::new(false);
    let mut asked: Option<Instant> = None;
    let mut seen = Vec::new();
    let result = export(&reels_project(&input, 60), &d.join("cache"), &out, &reels(), &cancel, |p| {
        seen.push((p.phase, p.fraction));
        // A pass reports every second of sound: stop in the middle of the second pass, the
        // first one through the limiter.
        if asked.is_none() && seen.len() == 90 {
            cancel.store(true, Ordering::Relaxed);
            asked = Some(Instant::now());
        }
    });
    let stopped = asked.expect("the loudness passes reported progress").elapsed();
    let error = format!("{:#}", result.unwrap_err());
    eprintln!("QA reels cancel: stopped {stopped:?} after the request, {} reports", seen.len());
    assert!(error.starts_with("CANCELLED"), "{error}");
    assert!(stopped < Duration::from_secs(1), "stopping took {stopped:?}");
    assert_eq!(seen.len(), 90, "the pass went on after the request");
    assert!(seen.iter().all(|(phase, _)| *phase == ExportPhase::Loudness), "rendering started");
    assert!(seen.windows(2).all(|w| w[0].1 <= w[1].1), "progress went back");
    assert_eq!(std::fs::read(&out).unwrap(), b"existing destination");
    let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(left.iter().all(|n| !n.to_string_lossy().starts_with(".nuzky-part")), "{left:?}");
}

/// The loudness meter reads what FFmpeg's EBU R128 meter reads: K-weighting, gating and the
/// oversampled true peak on noise, speech-like sound, clipped sound and low and high tones.
#[test]
fn meter_agrees_with_ffmpeg_ebur128() {
    if !available() {
        return;
    }
    let d = dir("reels-meter");
    let sources: [(&str, String); 4] = [
        ("pink", "anoisesrc=color=pink:amplitude=0.3:seed=7:sample_rate=48000:duration=10".into()),
        ("speech", format!("aevalsrc=0.1*({SPEECH})|0.1*({SPEECH}):s=48000:d=10")),
        ("clipped", format!("aevalsrc=3*({SPEECH}):s=48000:d=10,asoftclip=type=tanh")),
        (
            "tones",
            "aevalsrc=0.3*sin(2*PI*40*t)+0.1*sin(2*PI*4000*t)*lt(t\\,5)|0.2*sin(2*PI*15000*t+1):s=48000:d=10".into(),
        ),
    ];
    for (name, graph) in sources {
        let path = d.join(format!("{name}.wav"));
        ff(&["-f", "lavfi", "-i", &graph, "-ac", "2", "-c:a", "pcm_f32le"], &path);
        let (lufs, peak) = ebur128(&path);
        let mut meter = Meter::new();
        meter.push(&decode(&path));
        let ours = meter.finish();
        let (our_lufs, our_peak) = (ours.integrated.unwrap(), ours.true_peak_db());
        eprintln!("QA meter {name}: FFmpeg {lufs} LUFS {peak} dBTP, ours {our_lufs:.2} LUFS {our_peak:.2} dBTP");
        // FFmpeg prints one decimal.
        assert!((our_lufs - lufs).abs() <= 0.1, "{name}: {our_lufs} LUFS, FFmpeg {lufs}");
        assert!((our_peak - peak).abs() <= 0.3, "{name}: {our_peak} dBTP, FFmpeg {peak}");
    }
}

#[test]
fn hevc_export_is_tagged_hvc1_and_its_bit_rate_follows_the_quality() {
    if !available() {
        return;
    }
    let d = dir("export-hevc");
    let src = d.join("src.mp4");
    ff(
        &["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=2", "-c:v", "libx264", "-crf", "8", "-pix_fmt", "yuv420p"],
        &src,
    );
    let p = project(&src, 2_000_000);
    let (w, h) = export_size(&p, &ExportOptions::default()).unwrap();
    if !hardware_hevc((w, h, p.canvas.fps)) {
        eprintln!("SKIP: no hardware HEVC encoder");
        return;
    }
    let mut rates = Vec::new();
    for quality in [Quality::Small, Quality::Recommended, Quality::High] {
        let out = d.join(format!("{quality:?}.mp4"));
        let options = ExportOptions {
            crf: quality.crf(),
            codec: VideoCodec::Hevc,
            encoder: EncoderChoice::Hardware,
            ..options()
        };
        export(&p, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
        let j = info(&out);
        let video = j["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap().clone();
        let field = |key: &str| video[key].as_str().unwrap_or_default().to_owned();
        assert_eq!(["codec_name", "codec_tag_string"].map(field), ["hevc", "hvc1"], "{quality:?}");
        rates.push(field("bit_rate").parse::<u64>().unwrap());
    }
    assert!(rates[0] < rates[1] && rates[1] < rates[2], "Smaller, Balanced and Best: {rates:?}");
}

/// A file for another editor to lay over its own video: see-through where no clip covers the canvas, and the colour of a
/// half see-through clip as it is, not darkened by what is behind it.
#[test]
fn prores_4444_leaves_the_canvas_background_out() {
    if !available() {
        return;
    }
    let d = dir("export-transparent");
    let src = d.join("src.mp4");
    ff(&["-f", "lavfi", "-i", "color=0xc86432:s=320x320:r=30:d=0.5", "-c:v", "libx264", "-crf", "4"], &src);
    let mut p = project(&src, 500_000);
    (p.canvas.width, p.canvas.height) = (320, 320);
    (p.canvas.background, p.canvas.background_blur) = ("#ff0000".into(), 0.5);
    let ClipContent::Media { transform, .. } = &mut p.tracks[0].clips[0].content else { unreachable!() };
    (transform.scale, transform.opacity) = (0.5, 0.5);
    for encoder in [EncoderChoice::Software, EncoderChoice::Auto] {
        let out = d.join(format!("{encoder:?}.mov"));
        let options = ExportOptions { codec: VideoCodec::Prores4444, encoder, ..options() };
        export(&p, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap();
        let frame = raw(&out, &["-frames:v", "1", "-vf", "scale=in_color_matrix=bt709", "-pix_fmt", "rgba"]);
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&frame[(y * 320 + x) * 4..][..4]).unwrap();
        assert_eq!(at(20, 20), [0; 4], "{encoder:?}: nothing covers the corner");
        let middle = at(160, 160);
        let near = middle.iter().zip([200, 100, 50, 128]).all(|(got, want)| got.abs_diff(want) <= 5);
        assert!(near, "{encoder:?}: the clip's own colour at half opacity, not {middle:?}");
    }
}
