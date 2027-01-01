//! Splitting a recording's sound into the voice and what is left without it: music, the street, the room.
//!
//! Both are PCM caches per file, made once in the background, with the raw cache's length and every sound on the same
//! sample, so cuts, speed and word times do not move. The background is the raw sound minus the voice, so the two play
//! exactly as the recording until one of them changes. The model that finds the voice runs in `nuzky_vision::separate`,
//! which each app registers here (`separate_with`), so everything that prepares sound can make them.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context as _, Result, ensure};

use crate::audio::{
    PCM_VERSION, Pcm, PeakWriter, ensure_pcm, has_audio, lock_cache, pcm_path, peaks_for, remove_older_versions,
    with_peaks,
};
use crate::model::{Asset, CHANNELS, ClipContent, Project, Stem};

/// Raised whenever the separation changes its output, so sound split before is split again.
const VERSION: &str = "split1";
/// Part of the progress bar the raw cache takes when it is extracted first.
const RAW_SHARE: f32 = 0.05;

/// A phone without the memory the model takes.
const NO_SEPARATOR: &str = "SPLIT_UNAVAILABLE: Splitting sound into voice and background needs a phone with at least 6 GB of memory. Open the project in Nuzky on a computer for that.";

/// Finds the voice in interleaved 48 kHz stereo sound and hands it on in order, as long as the sound. An error from the
/// progress callback, which gets the share done several times a second, stops it.
type Separator =
    dyn Fn(&[f32], &mut dyn FnMut(&[f32]) -> Result<()>, &mut dyn FnMut(f32) -> Result<()>) -> Result<()> + Send + Sync;

static SEPARATOR: OnceLock<Box<Separator>> = OnceLock::new();

/// Registers what finds the voice, once per process.
pub fn separate_with(
    separator: impl Fn(&[f32], &mut dyn FnMut(&[f32]) -> Result<()>, &mut dyn FnMut(f32) -> Result<()>) -> Result<()>
    + Send
    + Sync
    + 'static,
) {
    let _ = SEPARATOR.set(Box::new(separator));
}

/// Whether sound can be split in this process, with the reason when it cannot.
pub fn available() -> Result<()> {
    SEPARATOR.get().map(|_| ()).context(NO_SEPARATOR)
}

/// What a cache of `stem` has in its name after the raw cache's version.
fn version(stem: Stem) -> String {
    match stem {
        Stem::Full => String::new(),
        Stem::Voice => format!(".{VERSION}-voice"),
        Stem::Background => format!(".{VERSION}-background"),
    }
}

/// The versions of the caches that further processing starts from: the whole sound and its two parts.
pub(crate) fn sources() -> [String; 3] {
    [Stem::Full, Stem::Voice, Stem::Background].map(|stem| format!("{PCM_VERSION}{}", version(stem)))
}

/// Where the sound of `stem` of `asset` is cached; the raw cache for all of it.
pub fn stem_path(cache_dir: &Path, asset: &Asset, stem: Stem) -> PathBuf {
    let raw = pcm_path(cache_dir, asset);
    if stem.is_full() {
        return raw;
    }
    let name = raw.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    cache_dir.join("stems").join(format!("{name}{}.f32", version(stem)))
}

/// Both parts of the sound of `asset` are there.
pub fn split(cache_dir: &Path, asset: &Asset) -> bool {
    [Stem::Voice, Stem::Background].iter().all(|&stem| stem_path(cache_dir, asset, stem).exists())
}

/// The files of `project` whose clips play the voice or the background alone and that are not split in `cache_dir`.
pub fn missing<'a>(cache_dir: &Path, project: &'a Project) -> Vec<&'a Asset> {
    let clips = || project.tracks.iter().flat_map(|t| &t.clips);
    let plays = |asset: &Asset| {
        clips().any(|clip| {
            matches!(&clip.content, ClipContent::Media { asset_id, stem, .. } if !stem.is_full() && *asset_id == asset.id)
        })
    };
    project.assets.iter().filter(|a| has_audio(a) && plays(a) && !split(cache_dir, a)).collect()
}

/// Splits the sound of `asset` unless that is done already, extracting its raw cache first when needed, and answers
/// where `stem` is. Concurrent callers wait for one of them, and files take turns: the model needs gigabytes of memory
/// while it runs. An error from `progress` stops the work or the wait.
pub fn ensure_stem(
    cache_dir: &Path,
    asset: &Asset,
    stem: Stem,
    mut progress: impl FnMut(f32) -> Result<()>,
) -> Result<PathBuf> {
    if stem.is_full() {
        return ensure_pcm(cache_dir, asset, progress);
    }
    let path = stem_path(cache_dir, asset, stem);
    if split(cache_dir, asset) {
        return Ok(path);
    }
    let raw_share = if pcm_path(cache_dir, asset).exists() { 0.0 } else { RAW_SHARE };
    let raw = ensure_pcm(cache_dir, asset, |p| progress(p * raw_share))?;
    let _turn = lock_cache(&cache_dir.join("stems/separator"), &mut |_| progress(raw_share))?;
    if !split(cache_dir, asset) {
        write_stems(cache_dir, asset, &raw, |p| progress(raw_share + p * (1.0 - raw_share)))?;
        let kinds = [Stem::Voice, Stem::Background].map(|stem| with_peaks(format!("{PCM_VERSION}{}", version(stem))));
        remove_older_versions(&path, asset, &kinds.concat());
    }
    Ok(path)
}

fn write_stems(cache_dir: &Path, asset: &Asset, raw: &Path, mut progress: impl FnMut(f32) -> Result<()>) -> Result<()> {
    let separate = SEPARATOR.get().context(NO_SEPARATOR)?;
    let pcm = Pcm::open(raw).with_context(|| format!("Reading {}", raw.display()))?;
    let input = pcm.samples();
    let input = &input[..input.len() / CHANNELS * CHANNELS];
    let part = cache_dir.join("stems").join(format!(".nuzky-stems-{}", crate::edit::new_id()));
    let parts = ["voice.part", "background.part", "voice-peaks.part", "background-peaks.part"]
        .map(|name| part.with_extension(name));
    let result = (|| {
        let create = |path: &PathBuf| -> Result<_> {
            Ok(BufWriter::with_capacity(1 << 20, File::options().write(true).create_new(true).open(path)?))
        };
        let (mut voice, mut background) = (create(&parts[0])?, create(&parts[1])?);
        let (mut voice_peaks, mut background_peaks) = (PeakWriter::create(&parts[2])?, PeakWriter::create(&parts[3])?);
        let mut done = 0;
        let mut rest = Vec::new();
        let mut write = |samples: &[f32]| -> Result<()> {
            let end = done + samples.len();
            ensure!(end <= input.len(), "The voice is longer than the sound it was found in");
            rest.clear();
            rest.extend(input[done..end].iter().zip(samples).map(|(whole, voice)| whole - voice));
            voice.write_all(bytemuck::cast_slice(samples))?;
            background.write_all(bytemuck::cast_slice(&rest))?;
            voice_peaks.push(samples, CHANNELS)?;
            background_peaks.push(&rest, CHANNELS)?;
            done = end;
            Ok(())
        };
        separate(input, &mut write, &mut progress)?;
        ensure!(done == input.len(), "The voice is shorter than the sound it was found in");
        voice.flush()?;
        background.flush()?;
        drop((voice, background));
        voice_peaks.finish()?;
        background_peaks.finish()?;
        let [voice, background] = [Stem::Voice, Stem::Background].map(|stem| stem_path(cache_dir, asset, stem));
        std::fs::rename(&parts[2], peaks_for(&voice))?;
        std::fs::rename(&parts[3], peaks_for(&background))?;
        std::fs::rename(&parts[1], background)?;
        std::fs::rename(&parts[0], voice)?;
        Ok(())
    })();
    if result.is_err() {
        for part in &parts {
            std::fs::remove_file(part).ok();
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::audio::{Mixer, us_to_samples};
    use crate::edit::{EditCmd, Editor, TimeRange};
    use crate::model::{AssetKind, Clip, SAMPLE_RATE};
    use crate::speech::{Word, map_words};

    const S: i64 = 1_000_000;

    fn mix(cache: &Path, project: &Project) -> Vec<f32> {
        let mut out = vec![0f32; us_to_samples(project.duration_us()) as usize * CHANNELS];
        Mixer::new(cache.to_path_buf()).mix(project, 0, &mut out);
        out
    }

    fn apart(a: &[f32], b: &[f32]) -> f32 {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }

    fn part(project: &Project, wanted: Stem) -> Vec<&Clip> {
        let clips = project.tracks.iter().flat_map(|t| &t.clips);
        clips.filter(|c| matches!(c.content, ClipContent::Media { stem, .. } if stem == wanted)).collect()
    }

    /// Splitting changes what can be edited, never what is heard: with the file split or still to split, after cuts and
    /// at another speed, the two parts play as the clip would, its words are heard once, and one undo brings it back.
    #[test]
    fn split_sound_plays_as_before_and_stays_with_the_picture() {
        let cache = std::env::temp_dir().join(format!("nuzky-stems-{}", std::process::id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let asset: Asset = serde_json::from_value(serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4",
            "kind": "video", "durationUs": 10 * S, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": true}))
        .unwrap();
        assert_eq!(asset.kind, AssetKind::Video);
        let tone = |i: usize, hz: f32| (std::f32::consts::TAU * hz * i as f32 / SAMPLE_RATE as f32).sin();
        let raw: Vec<f32> = (0..10 * SAMPLE_RATE as usize)
            .flat_map(|i| [0.3 * tone(i, 300.0) + 0.2 * tone(i, 90.0); CHANNELS])
            .collect();
        std::fs::write(pcm_path(&cache, &asset), bytemuck::cast_slice(&raw)).unwrap();

        let mut whole = Project::new("split");
        whole.apply(EditCmd::AddAssets { assets: vec![asset.clone()] }).unwrap();
        whole.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let picture = whole.tracks[0].clips[0].id.clone();
        let mut editor = Editor::new(whole.clone());
        editor.apply(EditCmd::SplitSound { clip_id: picture.clone() }, None).unwrap();
        assert_eq!((editor.project.format(), missing(&cache, &editor.project).len()), (7, 1));
        assert!(apart(&mix(&cache, &whole), &mix(&cache, &editor.project)) < 1e-6, "not split yet, heard once");
        assert!(editor.apply(EditCmd::SplitSound { clip_id: picture.clone() }, None).is_err());

        separate_with(|input, out, progress| {
            progress(0.5)?;
            out(&input.iter().map(|s| s * 0.6).collect::<Vec<_>>())
        });
        let stopped = ensure_stem(&cache, &asset, Stem::Voice, |p| {
            ensure!(p < 0.5, "CANCELLED: job cancelled");
            Ok(())
        });
        assert!(stopped.is_err() && !split(&cache, &asset), "a stopped split leaves nothing");
        ensure_stem(&cache, &asset, Stem::Voice, |_| Ok(())).unwrap();
        assert!(missing(&cache, &editor.project).is_empty());
        for stem in [Stem::Voice, Stem::Background] {
            let pcm = stem_path(&cache, &asset, stem);
            let whole = crate::audio::peaks(Pcm::open(&pcm).unwrap().samples());
            assert_eq!(std::fs::read(peaks_for(&pcm)).unwrap(), whole, "the waveform is written with the split");
        }
        assert!(apart(&mix(&cache, &whole), &mix(&cache, &editor.project)) < 1e-6, "split");

        let edits = [
            EditCmd::RippleDeleteRanges {
                ranges: vec![TimeRange { start_us: 2 * S, end_us: 4 * S }],
                keep_track_ids: None,
            },
            serde_json::from_value(
                serde_json::json!({"type": "updateClip", "clipId": picture, "speed": 1.5, "keepPitch": false}),
            )
            .unwrap(),
        ];
        for edit in edits {
            whole.apply(edit.clone()).unwrap();
            editor.apply(edit, None).unwrap();
            assert!(apart(&mix(&cache, &whole), &mix(&cache, &editor.project)) < 1e-4);
        }
        let place = |c: &Clip| {
            let ClipContent::Media { source_in_us, speed, .. } = c.content else { unreachable!() };
            (c.start_us, c.duration_us, source_in_us, speed)
        };
        let pictures: Vec<_> = editor.project.tracks[0].clips.iter().map(place).collect();
        for stem in [Stem::Voice, Stem::Background] {
            assert_eq!(part(&editor.project, stem).into_iter().map(place).collect::<Vec<_>>(), pictures, "{stem:?}");
        }
        let word = Word { start_us: S, end_us: S + 300_000, text: "hello".into(), probability: 1.0 };
        let heard = map_words(&editor.project, &HashMap::from([("v".to_owned(), vec![word])]));
        assert_eq!(heard.iter().map(|w| &w.clip_id).collect::<Vec<_>>(), [&part(&editor.project, Stem::Voice)[0].id]);

        // A new speed of one part alone takes the other along.
        let voice = part(&editor.project, Stem::Voice)[0].id.clone();
        let slower = serde_json::json!({"type": "updateClip", "clipId": voice, "speed": 2.0});
        editor.apply(serde_json::from_value(slower).unwrap(), None).unwrap();
        let [voices, rests] = [Stem::Voice, Stem::Background].map(|stem| place(part(&editor.project, stem)[0]));
        assert_eq!((voices, voices.3), (rests, 2.0));
        for _ in 0..4 {
            assert!(editor.undo().is_some());
        }
        assert!(part(&editor.project, Stem::Voice).is_empty() && editor.project.format() == 1);
        std::fs::remove_dir_all(cache).unwrap();
    }
}
