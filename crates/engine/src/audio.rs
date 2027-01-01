//! Sample-exact timeline mixing from per-asset PCM caches (48 kHz stereo f32).

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context as _, Result};
use memmap2::Mmap;

use crate::effects::transition_window;
use crate::level::{self, Levels};
use crate::loudness::db_to_gain;
use crate::media::extract_pcm;
use crate::model::{Asset, AssetKind, CHANNELS, Clip, ClipContent, Mono, Project, SAMPLE_RATE, Stem, Track, TrackKind};
use crate::retime::Retime;
use crate::sound_effects::{Calibration, Effects, Frame, GRID, Rack, Resample, calibrate};
use crate::speech::is_heard;
use crate::stems::{ensure_stem, stem_path};
use crate::stretch::Stretch;

/// Short fades at clip edges with nothing to crossfade with, so they do not click.
pub(crate) const EDGE_FADE: i64 = (SAMPLE_RATE / 200) as i64; // 5 ms
/// How far a cut's crossfade reaches on each side of it.
const CUT_FADE_US: i64 = 10_000;
/// Sound past a cut joins the crossfade only where it is quiet: below this level (-45 dBFS), or
/// this far below (-20 dB) the loudest moment of the sound kept next to the cut. Otherwise it may
/// be the start of a deleted word, which must not come back.
pub(crate) const QUIET_RMS: f32 = 0.0056;
const QUIET_BELOW_KEPT: f32 = 0.1;
const KEPT_CONTEXT_US: i64 = 200_000;
/// Ducking listens to speech in 10 ms blocks of the files: a block louder than -40 dBFS is speech, or in a recording
/// whose room is louder than -50 dBFS or whose voice is fainter than -20 dBFS, one between the two (`what_tells_speech`).
const SPEECH_BLOCK: i64 = (SAMPLE_RATE / 100) as i64;
const SPEECH_RMS: f32 = 0.01;
/// The loud blocks of a recording stand this far, 12 dB, over its quiet ones when somebody speaks in it.
const SPOKEN: f32 = 4.0;
/// How far speech stands out of its room, 10 dB, and its quiet syllables lie under its loud ones, 20 dB.
const OVER_ROOM: f32 = 3.162;
const UNDER_VOICE: f32 = 0.1;
/// How many blocks spread over a file tell its room and its voice, so an hour is read as little as a minute.
const SPEECH_LOOKS: usize = 1024;
/// A ducked clip starts going down this long before speech, so the first word is clear, stays down
/// through gaps between words up to the hold and comes back over the release.
const DUCK_ATTACK: i64 = SAMPLE_RATE as i64 * 150 / 1000;
const DUCK_HOLD: i64 = SAMPLE_RATE as i64 * 250 / 1000;
const DUCK_RELEASE: i64 = SAMPLE_RATE as i64 * 400 / 1000;

/// Where a cut is in the files on both sides: their caches, where each side stops or starts in its
/// file and its speed.
type CutKey = (PathBuf, i64, u32, PathBuf, i64, u32);
/// What gains of Match loudness and Even out volume follow from: the cache a clip plays, the one without
/// reverb with its share, and the two settings.
type LevelKey = (PathBuf, Option<PathBuf>, u32, bool, u32);

pub fn us_to_samples(us: i64) -> i64 {
    (us as i128 * SAMPLE_RATE as i128 / 1_000_000) as i64
}

pub fn samples_to_us(s: i64) -> i64 {
    (s as i128 * 1_000_000 / SAMPLE_RATE as i128) as i64
}

pub struct Pcm {
    map: Mmap,
}

impl Pcm {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        Ok(Self { map: unsafe { Mmap::map(&file)? } })
    }

    pub fn samples(&self) -> &[f32] {
        let len = self.map.len() / 4 * 4;
        bytemuck::cast_slice(&self.map[..len])
    }

    pub fn frames(&self) -> usize {
        self.samples().len() / CHANNELS
    }
}

/// Makes the cache `out` from the one at `raw`: `make` gets its samples and hands over what it writes in order. It
/// appears whole by a rename, and nothing of it stays when `make` fails.
pub(crate) fn rewrite(
    raw: &Path,
    out: &Path,
    make: impl FnOnce(&[f32], &mut dyn FnMut(&[f32]) -> Result<()>) -> Result<()>,
) -> Result<()> {
    let pcm = Pcm::open(raw).with_context(|| format!("Reading {}", raw.display()))?;
    let tmp = out.with_file_name(format!(".nuzky-sound-{}.part", crate::edit::new_id()));
    let file = File::options().write(true).create_new(true).open(&tmp)?;
    let result = (|| {
        let mut writer = BufWriter::with_capacity(1 << 20, file);
        make(pcm.samples(), &mut |frames| Ok(writer.write_all(bytemuck::cast_slice(frames))?))?;
        writer.flush()?;
        drop(writer);
        std::fs::rename(&tmp, out)?;
        Ok(())
    })();
    if result.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    result
}

pub fn has_audio(asset: &Asset) -> bool {
    asset.has_audio && asset.kind != AssetKind::Image
}

/// All consumers use the same source revision, including desktop waveform extraction. The name
/// holds the asset id, the source's size and time and a hash of its path, since a copied project
/// can reuse an asset id for another file of the same size and time.
pub fn pcm_path(cache_dir: &Path, asset: &Asset) -> PathBuf {
    cache_dir.join("pcm").join(format!("{}.{}.{PCM_VERSION}.f32", asset.id, crate::media::file_key(&asset.path)))
}

/// Raised whenever extraction changes its output, so caches made before are extracted again.
/// v4: gaps are filled by timestamp for long audio-only recordings too.
pub(crate) const PCM_VERSION: &str = "v4";

/// Raised whenever waveform peaks change, so peaks made before are made again. Their name also carries
/// the extraction's version, since they describe its samples.
const PEAKS_VERSION: &str = "p1";

/// Where the waveform peaks of the cache at `pcm` are: written while it is extracted.
pub fn peaks_for(pcm: &Path) -> PathBuf {
    pcm.with_extension(format!("{PEAKS_VERSION}.peaks"))
}

/// Removes the files of `asset` beside `path` that older versions made and nothing reads any more:
/// caches, their peaks and blocks, and their locks, whose name after the asset id and the source's
/// revision is none of `current` (`v4.f32`, say). Other revisions of the current versions stay: a
/// project may still play from them.
pub(crate) fn remove_older_versions(path: &Path, asset: &Asset, current: &[String]) {
    let (Some(dir), prefix) = (path.parent(), format!("{}.", asset.id)) else {
        return;
    };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(&prefix) else { continue };
        let rest = rest.strip_suffix(".lock").unwrap_or(rest);
        // Caches from before the revision was in the name have none.
        let kind = rest.split_once('.').map_or(rest, |(_, kind)| kind);
        if !current.iter().any(|c| c == kind) {
            std::fs::remove_file(entry.path()).ok();
        }
    }
}

/// The kinds of file a cache of version `version` has: itself and its measured blocks.
pub(crate) fn with_blocks(version: String) -> [String; 2] {
    [format!("{version}.f32"), format!("{version}.{}.blocks", level::VERSION)]
}

/// Those of a cache whose waveform peaks are written with it.
pub(crate) fn with_peaks(version: String) -> [String; 3] {
    let peaks = format!("{version}.{PEAKS_VERSION}.peaks");
    let [cache, blocks] = with_blocks(version);
    [cache, blocks, peaks]
}

/// Locks `<path>.lock`, so only one process makes the cache at `path`; released when the file is dropped.
/// Waiting for another caller still asks `progress`, so a cancelled job stops at once.
pub(crate) fn lock_cache(path: &Path, progress: &mut impl FnMut(f32) -> Result<()>) -> Result<File> {
    std::fs::create_dir_all(path.parent().unwrap())?;
    let mut lock_path = path.as_os_str().to_os_string();
    lock_path.push(".lock");
    let lock = File::options().read(true).write(true).create(true).truncate(false).open(lock_path)?;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) => {
                progress(0.0)?;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

/// Extracts the PCM cache for `asset` unless it already exists. Concurrent callers for the
/// same file (import, export and captions) wait for one extraction instead of racing.
/// An error from `progress` stops the extraction, or the wait for another caller's; the next call
/// starts it again.
pub fn ensure_pcm(cache_dir: &Path, asset: &Asset, mut progress: impl FnMut(f32) -> Result<()>) -> Result<PathBuf> {
    let path = pcm_path(cache_dir, asset);
    // A cache appears whole by a rename, so one that exists needs no lock. Its lock may still be held
    // after its owner let go: a process that another thread is starting keeps a copy until it runs.
    if path.exists() {
        return Ok(path);
    }
    let _lock = lock_cache(&path, &mut progress)?;
    if !path.exists() {
        extract_pcm(Path::new(&asset.path), &path, &peaks_for(&path), progress)?;
        remove_older_versions(&path, asset, &with_peaks(PCM_VERSION.into()));
    }
    Ok(path)
}

/// What a clip's sound goes through before the mix: each is a cache of its file, made once in the
/// background, with the raw cache's length and every sound on the same sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chain {
    /// The part of the file's sound the rest works on.
    pub stem: Stem,
    /// Reduce echo, before Clean voice.
    pub dereverb: bool,
    pub clean_voice: bool,
}

impl Chain {
    /// Where its cache of `asset` is.
    pub fn path(self, cache_dir: &Path, asset: &Asset) -> PathBuf {
        let mut path = stem_path(cache_dir, asset, self.stem);
        if self.dereverb {
            path = crate::dereverb::path_for(cache_dir, &path);
        }
        if self.clean_voice {
            path = crate::voice::path_for(cache_dir, &path);
        }
        path
    }

    /// Makes its cache of `asset` unless it is there, and the caches it is made from. Concurrent
    /// callers wait for one of them; an error from `progress` stops the work.
    pub fn ensure(
        self,
        cache_dir: &Path,
        asset: &Asset,
        mut progress: impl FnMut(f32) -> Result<()>,
    ) -> Result<PathBuf> {
        match (self.dereverb, self.clean_voice) {
            (false, false) => ensure_stem(cache_dir, asset, self.stem, progress),
            (false, true) => crate::voice::ensure_voice_pcm(cache_dir, asset, self.stem, progress),
            (true, false) => crate::dereverb::ensure_dereverb_pcm(cache_dir, asset, self.stem, progress),
            (true, true) => {
                // Cleaning takes about a fifth of the time taking the reverb out does.
                let echo = crate::dereverb::ensure_dereverb_pcm(cache_dir, asset, self.stem, |p| progress(p * 0.8))?;
                crate::voice::ensure_cleaned(cache_dir, asset, &echo, |p| progress(0.8 + p * 0.2))
            }
        }
    }
}

/// The chains `clip` plays: its sound, cleaned with Clean voice, and with Reduce echo the same without
/// reverb; and whether their blocks are measured, for Match loudness and Even out volume.
pub fn chains(clip: &Clip) -> (Vec<Chain>, bool) {
    let ClipContent::Media { stem, clean_voice, dereverb, normalize, leveler, .. } = &clip.content else {
        return (Vec::new(), false);
    };
    let mut chains = vec![Chain { stem: *stem, dereverb: false, clean_voice: *clean_voice }];
    if *dereverb > 0.0 {
        chains.push(Chain { stem: *stem, dereverb: true, clean_voice: *clean_voice });
    }
    (chains, *normalize || *leveler > 0.0)
}

/// Match loudness and Even out volume for the sound of `dry` mixed with `share` of `wet`, or None
/// while their blocks are not measured.
fn levels_of(dry: &Path, wet: Option<&Path>, share: f32, normalize: bool, leveler: f32) -> Option<Levels> {
    // The one without reverb is measured last, so while it is not, the other is not read for nothing.
    let wet = match wet {
        Some(wet) => Some(level::read_blocks(wet)?),
        None => None,
    };
    let mut blocks = level::read_blocks(dry)?;
    if let Some(wet) = wet {
        blocks = level::blend(&blocks, &wet, share);
    }
    Some(level::levels(&blocks, normalize, leveler))
}

/// The gain Match loudness gives `clip` in dB as it plays now, or None without it and until its sound is
/// measured.
pub fn match_gain_db(cache_dir: &Path, project: &Project, clip: &Clip) -> Option<f64> {
    let ClipContent::Media { asset_id, stem, clean_voice, dereverb, normalize: true, leveler, .. } = &clip.content
    else {
        return None;
    };
    let asset = project.asset(asset_id)?;
    // The caches the mixer plays: what is ready of what the clip asks for.
    let dry = played(*stem, *clean_voice).into_iter().find(|chain| chain.path(cache_dir, asset).exists())?;
    let wet = Some(Chain { dereverb: true, ..dry }.path(cache_dir, asset)).filter(|w| *dereverb > 0.0 && w.exists());
    levels_of(&dry.path(cache_dir, asset), wet.as_deref(), *dereverb, true, *leveler)?.match_db
}

/// What a clip playing `stem` sounds as, best first, until what it asks for is ready: without cleaning, and while its
/// file is not split the voice as the whole sound and the background as none, so together they are never heard twice.
fn played(stem: Stem, clean_voice: bool) -> Vec<Chain> {
    let mut chains = vec![Chain { stem, dereverb: false, clean_voice }];
    if clean_voice {
        chains.push(Chain { stem, dereverb: false, clean_voice: false });
    }
    if stem == Stem::Voice {
        chains.push(Chain { stem: Stem::Full, dereverb: false, clean_voice: false });
    }
    chains
}

/// A side is heard as missing when it is this much quieter than the other: 30 dB, in power.
const SILENT_SIDE: f64 = 1e-3;
/// Below this mean power of the louder side (-50 dBFS) a file is too quiet to tell.
const AUDIBLE_POWER: f64 = 1e-5;
/// How many stretches of `SIDE_LOOK` frames spread over a file are compared, so a file of an hour is
/// read as little as one of a minute.
const SIDE_LOOKS: usize = 64;
const SIDE_LOOK: usize = SAMPLE_RATE as usize / 4;

/// The side of `asset`'s sound that has it all, `Mono::Left` or `Mono::Right`, when a microphone
/// recorded on one side only; None for sound on both sides and until its cache is prepared. Each cache
/// is read once per process.
pub fn sound_only_in(cache_dir: &Path, asset: &Asset) -> Option<Mono> {
    static KNOWN: std::sync::Mutex<Option<HashMap<PathBuf, Option<Mono>>>> = std::sync::Mutex::new(None);
    if !has_audio(asset) {
        return None;
    }
    let path = pcm_path(cache_dir, asset);
    if let Some(known) = KNOWN.lock().unwrap().get_or_insert_default().get(&path) {
        return *known;
    }
    // A cache appears whole by a rename, so one that opens is complete.
    let side = one_side(&path).ok()?;
    KNOWN.lock().unwrap().get_or_insert_default().insert(path, side);
    side
}

fn one_side(path: &Path) -> Result<Option<Mono>> {
    let pcm = Pcm::open(path)?;
    let frames = pcm.frames();
    let look = SIDE_LOOK.min(frames);
    let looks = if frames <= SIDE_LOOK * SIDE_LOOKS { frames.div_ceil(look.max(1)) } else { SIDE_LOOKS };
    let mut power = [0f64; CHANNELS];
    let mut counted = 0usize;
    for i in 0..looks {
        let first = if looks > 1 { (frames - look) * i / (looks - 1) } else { 0 };
        for frame in pcm.samples()[first * CHANNELS..(first + look) * CHANNELS].as_chunks::<CHANNELS>().0 {
            for (sum, s) in power.iter_mut().zip(frame) {
                *sum += (*s as f64).powi(2);
            }
        }
        counted += look;
    }
    let [left, right] = power.map(|p| p / counted.max(1) as f64);
    Ok(if left.max(right) < AUDIBLE_POWER {
        None
    } else if right < left * SILENT_SIDE {
        Some(Mono::Left)
    } else if left < right * SILENT_SIDE {
        Some(Mono::Right)
    } else {
        None
    })
}

pub struct Mixer {
    cache_dir: PathBuf,
    /// Keyed by cache file, which names the source revision, so media rebound under the same
    /// asset id plays its own sound.
    sources: Arc<Mutex<HashMap<PathBuf, Option<Arc<Pcm>>>>>,
    /// How far each cut's crossfade reads past its clips, measured once from the files.
    cuts: HashMap<CutKey, (i64, i64)>,
    /// What tells speech in each raw cache, and which of its 10 ms blocks are speech, found once when ducking first
    /// asks: 0 not yet, 1 quiet, 2 speech.
    speech: HashMap<PathBuf, (Tells, Vec<u8>)>,
    /// Pieces of sound that keeps its pitch, by cache, the file frame at the anchor and speed.
    stretches: HashMap<(PathBuf, i64, u32), Stretch>,
    /// Gains of Match loudness and Even out volume per block of a file, by the caches they were
    /// measured from, the share of the one without reverb and the settings.
    levels: HashMap<LevelKey, Arc<Vec<f32>>>,
    /// The effects of the clips played last, with the sound they made, the latest first.
    racks: Vec<(RackKey, Playing)>,
    /// How many of them stay for the next buffer.
    racks_kept: usize,
    /// Mixes only this track, by its place in the project, as it sounds in the whole mix, ducking included.
    pub(crate) only: Option<usize>,
}

impl Mixer {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            sources: Default::default(),
            cuts: HashMap::new(),
            speech: HashMap::new(),
            stretches: HashMap::new(),
            levels: HashMap::new(),
            racks: Vec::new(),
            racks_kept: 16,
            only: None,
        }
    }

    /// A mixer for another thread that reads the files this one has open.
    fn beside(&self) -> Self {
        let racks_kept = self.racks_kept;
        Self { sources: self.sources.clone(), racks_kept, ..Self::new(self.cache_dir.clone()) }
    }

    /// The sound `stem` of `asset` plays with: the best of `played` that is ready. Only cache files change hands
    /// here; no processing runs.
    fn source(&mut self, asset: &Asset, stem: Stem, clean_voice: bool) -> Option<(Chain, PathBuf, Arc<Pcm>)> {
        played(stem, clean_voice).into_iter().find_map(|chain| {
            let path = chain.path(&self.cache_dir, asset);
            self.open(path.clone(), asset).map(|pcm| (chain, path, pcm))
        })
    }

    /// With Reduce echo, the sound of `dry` without reverb, once it is ready.
    fn dereverbed(&mut self, asset: &Asset, dry: Chain) -> Option<(PathBuf, Arc<Pcm>)> {
        let path = Chain { dereverb: true, ..dry }.path(&self.cache_dir, asset);
        self.open(path.clone(), asset).map(|pcm| (path, pcm))
    }

    /// The gain of each block of the file that `dry`, and `wet` by `share`, play, once measured.
    fn levels(
        &mut self,
        dry: &Path,
        wet: Option<&Path>,
        share: f32,
        normalize: bool,
        leveler: f32,
    ) -> Option<Arc<Vec<f32>>> {
        let key = (dry.to_path_buf(), wet.map(Path::to_path_buf), share.to_bits(), normalize, leveler.to_bits());
        if let Some(gains) = self.levels.get(&key) {
            return Some(gains.clone());
        }
        let gains = Arc::new(levels_of(dry, wet, share, normalize, leveler)?.gains);
        if self.levels.len() >= 64 {
            self.levels.clear();
        }
        self.levels.insert(key, gains.clone());
        Some(gains)
    }

    fn open(&mut self, path: PathBuf, asset: &Asset) -> Option<Arc<Pcm>> {
        let mut sources = self.sources.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Some(pcm)) = sources.get(&path) {
            return Some(pcm.clone());
        }
        // Missing caches are retried, since extraction or cleaning may still be running. Another
        // revision of this asset's cache of the same kind (raw, cleaned, without reverb) is no
        // longer played.
        let pcm = Pcm::open(&path).ok().map(Arc::new);
        let prefix = format!("{}.", asset.id);
        let kind = |path: &Path| {
            let name = path.file_name()?.to_str()?.strip_prefix(&prefix)?;
            name.split_once('.').map(|(_, kind)| kind.to_owned())
        };
        let own = kind(&path);
        sources.retain(|other, _| other.parent() != path.parent() || kind(other).is_none() || kind(other) != own);
        sources.insert(path, pcm.clone());
        pcm
    }

    /// Mixes `out.len() / 2` stereo frames starting at timeline sample `start`.
    pub fn mix(&mut self, project: &Project, start: i64, out: &mut [f32]) {
        self.mix_unclipped(project, start, out);
        clip_at_full_scale(out);
    }

    /// The mix before it is clipped at full scale, for a limiter to hold its peaks instead.
    pub(crate) fn mix_unclipped(&mut self, project: &Project, start: i64, out: &mut [f32]) {
        out.fill(0.0);
        let frames = (out.len() / CHANNELS) as i64;
        let end = start + frames;
        let mut ducking: Option<Vec<f32>> = None;
        for (place, track) in project.tracks.iter().enumerate() {
            if track.muted || track.kind == TrackKind::Text || self.only.is_some_and(|only| only != place) {
                continue;
            }
            for (index, clip) in track.clips.iter().enumerate() {
                let ClipContent::Media {
                    asset_id,
                    source_in_us,
                    volume,
                    speed,
                    fade_in_us,
                    fade_out_us,
                    duck_db,
                    dereverb,
                    mono,
                    ..
                } = &clip.content
                else {
                    continue;
                };
                if let Some(effects) = Effects::of(clip) {
                    self.mix_effects(project, track, index, &effects, start, &mut ducking, out);
                    continue;
                }
                let c0 = us_to_samples(clip.start_us);
                let c1 = us_to_samples(clip.end_us());
                let previous = index.checked_sub(1).map(|i| &track.clips[i]);
                let next = track.clips.get(index + 1);
                let transition_in = previous.and_then(|_| transition_into(track, clip));
                let transition_out = next.and_then(|next| transition_into(track, next));
                // Cuts read the files, so only clips that can sound in this buffer look at theirs.
                let reach = us_to_samples(CUT_FADE_US);
                let earliest = transition_in.map_or(c0 - reach, |(a, _)| us_to_samples(a));
                let latest = transition_out.map_or(c1 + reach, |(_, b)| us_to_samples(b));
                if start.max(earliest) >= end.min(latest) || *volume <= 0.0 {
                    continue;
                }
                let incoming = self.incoming(project, track, index);
                let outgoing = self.outgoing(project, track, index);
                let incoming = incoming.map(|(a, b)| (us_to_samples(a), us_to_samples(b)));
                let outgoing = outgoing.map(|(a, b)| (us_to_samples(a), us_to_samples(b)));
                let begin = incoming.map(|w| w.0).unwrap_or(c0);
                let finish = outgoing.map(|w| w.1).unwrap_or(c1);
                let (from, to) = (start.max(begin), end.min(finish));
                if from >= to || *volume <= 0.0 {
                    continue;
                }
                let Some(asset) = project.asset(asset_id) else { continue };
                if !has_audio(asset) {
                    continue;
                }
                let Some(map) = Retime::of(clip) else { continue };
                let Some(Prepared { path, pcm, wet, levels }) = self.prepared(asset, clip) else { continue };
                let samples = pcm.samples();
                let wet = wet.as_ref().map(|(_, pcm)| pcm.samples());
                let src0 = *source_in_us as f64 * SAMPLE_RATE as f64 / 1_000_000.0;
                let origin = clip.start_us as f64 * SAMPLE_RATE as f64 / 1_000_000.0;
                let (available_start, available_end) = available(&map, src0, origin, *speed as f64, pcm.frames());
                let begin = begin.max(available_start);
                let finish = finish.min(available_end);
                // A split leaves pieces that play on seamlessly; ramping there would dip the sound.
                let joined_before = begin == c0 && index > 0 && continues(&track.clips[index - 1], clip);
                let joined_after = finish == c1 && track.clips.get(index + 1).is_some_and(|next| continues(clip, next));
                let edges = (if joined_before { 0 } else { EDGE_FADE }, if joined_after { 0 } else { EDGE_FADE });
                let duck = (*duck_db > 0.0).then(|| &*ducking.get_or_insert_with(|| self.ducking(project, start, end)));
                let (from, to) = (from.max(begin), to.min(finish));
                if from >= to {
                    continue;
                }
                let stretch = keeps_pitch(clip).then(|| {
                    let run = |i: &usize| continues(&track.clips[*i], &track.clips[*i + 1]);
                    let first = (0..index).rev().take_while(run).last().unwrap_or(index);
                    let last = (index..track.clips.len() - 1).take_while(run).last().map_or(index, |i| i + 1);
                    let heard_from = self.incoming(project, track, first).map(|w| w.0);
                    let heard_until = self.outgoing(project, track, last).map(|w| w.1);
                    let (first, last) = (&track.clips[first], &track.clips[last]);
                    let (heard_from, heard_until) =
                        (heard_from.unwrap_or(first.start_us), heard_until.unwrap_or(last.end_us()));
                    let Run { place, anchor, kept } = run_of(first, last, heard_from, heard_until, *speed as f64);
                    let stretch = self.stretch(path, anchor, *speed as f64);
                    stretch.reach(samples, from - place, to - place);
                    (place, &*stretch, kept)
                });
                for i in from..to {
                    let src = file_sample(&map, src0, origin, *speed as f64, i as f64);
                    let mut gain = volume
                        * gain_at(i, begin, finish, edges, incoming, outgoing)
                        * fade_gain(i, c0, c1, us_to_samples(*fade_in_us), us_to_samples(*fade_out_us));
                    if let Some(duck) = duck {
                        gain *= db_to_gain(-(*duck_db * duck[(i - start) as usize]) as f64);
                    }
                    if let Some(levels) = &levels {
                        gain *= level::gain_at(levels, src);
                    }
                    let o = ((i - start) as usize) * CHANNELS;
                    let frame = std::array::from_fn(|ch| {
                        let read = |samples| match stretch {
                            Some((place, stretch, kept)) => stretch.sample(samples, i - place, ch, kept),
                            None => sample_at(samples, src, ch),
                        };
                        let sample = read(samples);
                        match wet {
                            Some(wet) => sample + (read(wet) - sample) * *dereverb,
                            None => sample,
                        }
                    });
                    for (ch, sample) in heard(*mono, frame).into_iter().enumerate() {
                        out[o + ch] += sample * gain;
                    }
                }
            }
        }
    }
}

/// Frames a mixer of `Mixers` takes at once, 5 s.
const AHEAD: usize = SAMPLE_RATE as usize * 5;

/// The timeline mix read straight through, by several mixers side by side where nothing else needs the processor: each
/// mixes a part of what comes next. A mix does not depend on where a buffer starts, so it is the one a single mixer makes.
pub(crate) struct Mixers {
    mixers: Vec<Mixer>,
    /// The mix of the parts from timeline frame `from` on.
    ahead: Vec<f32>,
    from: i64,
}

impl Mixers {
    pub(crate) fn one(cache_dir: &Path) -> Self {
        Self::new(cache_dir, 1)
    }

    /// One mixer for each core, at most eight. Only one where memory is short: on a phone, and for a clip played backwards
    /// or on a ramp whose pitch moves, of which every mixer holds about a minute (`Playing::retimed`).
    pub(crate) fn several(cache_dir: &Path, project: &Project) -> Self {
        let phone = cfg!(any(target_os = "ios", target_os = "android"));
        let holds_sound = |clip: &Clip| {
            crate::retime::is_retimed(clip) && Effects::of(clip).is_some_and(|effects| effects.pitch() != 1.0)
        };
        let one = phone || project.tracks.iter().flat_map(|track| &track.clips).any(holds_sound);
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        Self::new(cache_dir, if one { 1 } else { cores })
    }

    fn new(cache_dir: &Path, count: usize) -> Self {
        let mut first = Mixer::new(cache_dir.to_path_buf());
        if count > 1 {
            // A part is one buffer, so only the clip at its end may play on.
            first.racks_kept = 1;
        }
        let others: Vec<Mixer> = (1..count).map(|_| first.beside()).collect();
        Self { mixers: std::iter::once(first).chain(others).collect(), ahead: Vec::new(), from: 0 }
    }

    /// How many parts of the timeline are mixed at once.
    pub(crate) fn count(&self) -> usize {
        self.mixers.len()
    }

    /// Mixes only the track at `place` of the project from now on (`Mixer::only`).
    pub(crate) fn only(&mut self, place: usize) {
        self.mixers.iter_mut().for_each(|mixer| mixer.only = Some(place));
        self.ahead.clear();
    }

    /// `Mixer::mix`.
    pub(crate) fn mix(&mut self, project: &Project, start: i64, out: &mut [f32]) {
        self.mix_unclipped(project, start, out);
        clip_at_full_scale(out);
    }

    /// `Mixer::mix_unclipped`.
    pub(crate) fn mix_unclipped(&mut self, project: &Project, mut start: i64, mut out: &mut [f32]) {
        if let [mixer] = &mut self.mixers[..] {
            return mixer.mix_unclipped(project, start, out);
        }
        while !out.is_empty() {
            if !(self.from..self.from + (self.ahead.len() / CHANNELS) as i64).contains(&start) {
                self.mix_ahead(project, start);
            }
            let ready = &self.ahead[(start - self.from) as usize * CHANNELS..];
            let (now, rest) = out.split_at_mut(ready.len().min(out.len()));
            now.copy_from_slice(&ready[..now.len()]);
            start += (now.len() / CHANNELS) as i64;
            out = rest;
        }
    }

    fn mix_ahead(&mut self, project: &Project, from: i64) {
        self.from = from;
        self.ahead.resize(self.mixers.len() * AHEAD * CHANNELS, 0.0);
        std::thread::scope(|scope| {
            let parts = self.ahead.chunks_mut(AHEAD * CHANNELS);
            for ((mixer, part), start) in self.mixers.iter_mut().zip(parts).zip((from..).step_by(AHEAD)) {
                scope.spawn(move || mixer.mix_unclipped(project, start, part));
            }
        });
    }
}

fn clip_at_full_scale(samples: &mut [f32]) {
    for s in samples {
        *s = s.clamp(-1.0, 1.0);
    }
}

/// The sound a clip plays: its cache, the one without reverb when it plays that too, and the gain of each block of the
/// file.
struct Prepared {
    path: PathBuf,
    pcm: Arc<Pcm>,
    wet: Option<(PathBuf, Arc<Pcm>)>,
    levels: Option<Arc<Vec<f32>>>,
}

/// Pieces split from one clip, whose sound plays on from one to the next: where the first starts on the timeline, the
/// frame of the file it starts at and the part of the file they play, so sound cut away stays away.
struct Run {
    place: i64,
    anchor: i64,
    kept: (i64, i64),
}

fn run_of(first: &Clip, last: &Clip, heard_from: i64, heard_until: i64, speed: f64) -> Run {
    let source_in = |clip: &Clip| match &clip.content {
        ClipContent::Media { source_in_us, .. } => *source_in_us as f64,
        _ => unreachable!("only media has sound"),
    };
    let source_at = |clip: &Clip, us: i64| {
        (source_in(clip) + (us - clip.start_us) as f64 * speed) * SAMPLE_RATE as f64 / 1_000_000.0
    };
    let kept = (source_at(first, heard_from).floor() as i64, source_at(last, heard_until).ceil() as i64);
    let origin = first.start_us as f64 * SAMPLE_RATE as f64 / 1_000_000.0;
    let place = origin.round();
    let src0 = source_in(first) * SAMPLE_RATE as f64 / 1_000_000.0;
    Run { place: place as i64, anchor: (src0 + (place - origin) * speed).round() as i64, kept }
}

/// The timeline samples a file of `frames` frames can sound at: PCM cannot hold an edge sample like video holds a frame.
fn available(map: &Retime, src0: f64, origin: f64, speed: f64, frames: usize) -> (i64, i64) {
    if map.is_retimed() {
        let at = |sample: f64| origin + map.offset_of(samples_to_us_f64(sample)) * SAMPLE_RATE as f64 / 1e6;
        let (a, b) = (at(0.0), at(frames as f64));
        (a.min(b).ceil() as i64, a.max(b).ceil() as i64)
    } else {
        ((origin - src0 / speed).ceil() as i64, (origin + (frames as f64 - src0) / speed).ceil() as i64)
    }
}

/// All that the sound of a run of clips with effects follows from, besides its volume and ducking.
#[derive(PartialEq)]
struct RackKey {
    effects: Effects,
    /// The caches it plays and whether their loudness is measured.
    files: (PathBuf, Option<PathBuf>, bool),
    /// Each clip's start and length, start in the file, speed, whether it plays backwards, ramp and fades.
    clips: Vec<Timing>,
    /// Reduce echo, Match loudness, Even out volume, Mono and Keep pitch.
    settings: (f32, bool, f32, Mono, bool),
    /// Where the crossfades on both sides start and end.
    crossfades: [Option<(i64, i64)>; 2],
}

/// The effects of a run of clips while it plays.
struct Playing {
    rack: Rack,
    pitch: Option<Resample>,
    /// The sound of a run played backwards or on a ramp whose pitch moves, as far as it is needed around where it
    /// plays, and its pieces.
    retimed: Option<(Vec<Frame>, Stretch)>,
}

impl Mixer {
    fn prepared(&mut self, asset: &Asset, clip: &Clip) -> Option<Prepared> {
        let ClipContent::Media { stem, clean_voice, dereverb, normalize, leveler, .. } = &clip.content else {
            return None;
        };
        let (chain, path, pcm) = self.source(asset, *stem, *clean_voice)?;
        let wet = (*dereverb > 0.0).then(|| self.dereverbed(asset, chain)).flatten();
        let levels = (*normalize || *leveler > 0.0)
            .then(|| self.levels(&path, wet.as_ref().map(|w| w.0.as_path()), *dereverb, *normalize, *leveler))
            .flatten();
        Some(Prepared { path, pcm, wet, levels })
    }

    fn stretch(&mut self, path: PathBuf, anchor: i64, speed: f64) -> &mut Stretch {
        let key = (path, anchor, (speed as f32).to_bits());
        if self.stretches.len() >= 256 && !self.stretches.contains_key(&key) {
            self.stretches.clear();
        }
        self.stretches.entry(key).or_insert_with(|| Stretch::new(anchor, speed))
    }

    /// Adds the sound of a clip with effects to `out`, which starts at `start`: at the first of the clips split from one,
    /// all of them as the one sound they are, and what their room rings on with after the last.
    #[allow(clippy::too_many_arguments)]
    fn mix_effects(
        &mut self,
        project: &Project,
        track: &Track,
        index: usize,
        effects: &Effects,
        start: i64,
        ducking: &mut Option<Vec<f32>>,
        out: &mut [f32],
    ) {
        let end = start + (out.len() / CHANNELS) as i64;
        let plays_on = |i: usize| {
            track
                .clips
                .get(i + 1)
                .is_some_and(|next| continues(&track.clips[i], next) && transition_into(track, next).is_none())
        };
        if index > 0 && plays_on(index - 1) {
            return;
        }
        let last = (index..track.clips.len()).find(|&i| !plays_on(i)).unwrap_or(index);
        let clips = &track.clips[index..=last];
        let (clip, ending) = (&clips[0], &clips[clips.len() - 1]);
        let ClipContent::Media {
            asset_id, volume, speed, duck_db, dereverb, normalize, leveler, mono, keep_pitch, ..
        } = &clip.content
        else {
            return;
        };
        let reach = us_to_samples(CUT_FADE_US);
        let earliest = match transition_into(track, clip) {
            Some((from, _)) if index > 0 => us_to_samples(from),
            _ => us_to_samples(clip.start_us) - reach,
        };
        let latest = match track.clips.get(last + 1).and_then(|next| transition_into(track, next)) {
            Some((_, until)) => us_to_samples(until),
            None => us_to_samples(ending.end_us()) + reach,
        };
        if start.max(earliest) >= end.min(latest + effects.tail()) || *volume <= 0.0 {
            return;
        }
        let incoming = self.incoming(project, track, index);
        let outgoing = self.outgoing(project, track, last);
        let Some(asset) = project.asset(asset_id).filter(|asset| has_audio(asset)) else { return };
        let Some(maps) = clips.iter().map(Retime::of).collect::<Option<Vec<_>>>() else { return };
        let Some(Prepared { path, pcm, wet, levels }) = self.prepared(asset, clip) else { return };
        let speed = *speed as f64;
        let samples = pcm.samples();
        let timings: Vec<Timing> = clips.iter().filter_map(timing).collect();
        let exact = |us: i64| us as f64 * SAMPLE_RATE as f64 / 1_000_000.0;
        let origins: Vec<(f64, f64)> =
            timings.iter().map(|(start, _, source_in, ..)| (exact(*source_in), exact(*start))).collect();
        let speeds: Vec<f64> = timings.iter().map(|(_, _, _, speed, ..)| *speed as f64).collect();
        let starts: Vec<i64> = clips.iter().map(|clip| us_to_samples(clip.start_us)).collect();
        let of = |i: i64| starts.partition_point(|&s| s <= i).max(1) - 1;
        let final_piece = clips.len() - 1;
        let windows = [incoming, outgoing].map(|w| w.map(|(a, b)| (us_to_samples(a), us_to_samples(b))));
        let begin = windows[0].map_or(starts[0], |w| w.0);
        let finish = windows[1].map_or(us_to_samples(ending.end_us()), |w| w.1);
        let begin = begin.max(available(&maps[0], origins[0].0, origins[0].1, speeds[0], pcm.frames()).0);
        let (src0, origin) = origins[final_piece];
        let finish = finish.min(available(&maps[final_piece], src0, origin, speeds[final_piece], pcm.frames()).1);
        let (from, to) = (start.max(begin), end.min(finish + effects.tail()));
        if begin >= finish || from >= to {
            return;
        }
        if *duck_db > 0.0 && ducking.is_none() {
            *ducking = Some(self.ducking(project, start, end));
        }

        let retimed = maps[0].is_retimed();
        let run = run_of(
            clip,
            ending,
            incoming.map_or(clip.start_us, |w| w.0),
            outgoing.map_or(ending.end_us(), |w| w.1),
            speed,
        );
        let pitch = effects.pitch();
        let keeps = keeps_pitch(clip);
        let key = RackKey {
            effects: *effects,
            files: (path.clone(), wet.as_ref().map(|w| w.0.clone()), levels.is_some()),
            clips: timings,
            settings: (*dereverb, *normalize, *leveler, *mono, *keep_pitch),
            crossfades: [incoming, outgoing],
        };
        let wet = wet.as_ref().map(|(_, pcm)| pcm.samples());
        let blend = |read: &dyn Fn(&[f32], usize) -> f32| -> Frame {
            std::array::from_fn(|channel| {
                let sample = read(samples, channel);
                wet.map_or(sample, |wet| sample + (read(wet, channel) - sample) * *dereverb)
            })
        };
        let level = |src: f64| levels.as_ref().map_or(1.0, |levels| level::gain_at(levels, src));
        let source = |i: i64| {
            let piece = of(i);
            file_sample(&maps[piece], origins[piece].0, origins[piece].1, speeds[piece], i as f64)
        };
        let mut playing = match self.racks.iter().position(|(known, _)| *known == key) {
            Some(place) => self.racks.remove(place).1,
            None => {
                let file = format!(
                    "{:?} {:?} {dereverb} {normalize} {leveler} {mono:?} {}",
                    key.files.0, key.files.1, key.files.2
                );
                let as_recorded = key.files.0 == pcm_path(&self.cache_dir, asset)
                    && key.files.1.is_none()
                    && mono.is_off()
                    && *leveler == 0.0;
                let peaks = || as_recorded.then(|| prepared_peaks(&self.cache_dir, asset)).flatten();
                let calibration: Calibration = calibrate(&file, effects, pitch, pcm.frames(), peaks, |at| {
                    let gain = level(at as f64);
                    heard(*mono, blend(&|samples, channel| samples[at * CHANNELS + channel])).map(|s| s * gain)
                });
                let rate = if keeps || retimed { pitch } else { pitch * speed };
                Playing {
                    rack: Rack::new(*effects, calibration),
                    pitch: (pitch != 1.0).then(|| Resample::new(rate)),
                    retimed: None,
                }
            }
        };

        let as_played = |from: i64, frames: &mut [Frame], mixer: &mut Self| {
            frames.fill([0.0; CHANNELS]);
            let (a, b) = (from.max(begin), (from + frames.len() as i64).min(finish));
            if a >= b {
                return;
            }
            let stretch = keeps.then(|| {
                let stretch = mixer.stretch(path.clone(), run.anchor, speed);
                stretch.reach(samples, a - run.place, b - run.place);
                &*stretch
            });
            for i in a..b {
                let src = source(i);
                let frame = blend(&|samples, channel| match stretch {
                    Some(stretch) => stretch.sample(samples, i - run.place, channel, run.kept),
                    None => sample_at(samples, src, channel),
                });
                let gain = level(src);
                frames[(i - from) as usize] = heard(*mono, frame).map(|s| s * gain);
            }
        };
        if retimed && pitch != 1.0 && playing.retimed.is_none() {
            playing.retimed = Some((Vec::new(), Stretch::new(0, 1.0 / pitch)));
        }
        let Playing { rack, pitch: resample, retimed: around } = &mut playing;
        let mut plain = |from: i64, frames: &mut [Frame]| {
            let Some(resample) = resample else { return as_played(from, frames, self) };
            frames.fill([0.0; CHANNELS]);
            let (a, b) = (from.max(begin), (from + frames.len() as i64).min(finish));
            if a >= b {
                return;
            }
            let place = if around.is_some() { begin } else { run.place };
            let (first, past) = resample.needs(a - place, b - place);
            let stretched: Vec<Frame> = match around {
                Some((around, stretch)) => {
                    let kept = (0, finish - begin);
                    let (from, to) = stretch.reads(first, past);
                    let (from, to) = (from.clamp(kept.0, kept.1), to.clamp(kept.0, kept.1));
                    let (known_from, known_to) = (stretch.offset, stretch.offset + around.len() as i64);
                    if from < known_from || to > known_to {
                        let mut wanted = vec![[0f32; CHANNELS]; (to - from) as usize];
                        let known = known_from.clamp(from, to)..known_to.clamp(from, to);
                        let (before, rest) = wanted.split_at_mut((known.start - from) as usize);
                        let (same, after) = rest.split_at_mut((known.end - known.start) as usize);
                        if !same.is_empty() {
                            same.copy_from_slice(&around[(known.start - known_from) as usize..][..same.len()]);
                        }
                        as_played(begin + from, before, self);
                        as_played(begin + known.end, after, self);
                        (*around, stretch.offset) = (wanted, from);
                    }
                    let around = around.as_flattened();
                    stretch.reach(around, first, past);
                    (first..past).map(|at| std::array::from_fn(|c| stretch.sample(around, at, c, kept))).collect()
                }
                None => {
                    let slower = if keeps { speed / pitch } else { 1.0 / pitch };
                    let stretch = self.stretch(path.clone(), run.anchor, slower);
                    stretch.reach(samples, first, past);
                    (first..past)
                        .map(|at| blend(&|samples, channel| stretch.sample(samples, at, channel, run.kept)))
                        .map(|frame| heard(*mono, frame))
                        .collect()
                }
            };
            for i in a..b {
                let gain = if around.is_some() { 1.0 } else { level(source(i)) };
                frames[(i - from) as usize] = resample.frame(&stretched, first, i - place).map(|s| s * gain);
            }
        };
        let at = |(start, length, .., fade_in, fade_out): &Timing| {
            [*start, start + length, *fade_in, *fade_out].map(us_to_samples)
        };
        let fades: Vec<[i64; 4]> = key.clips.iter().map(at).collect();
        let fade = |i: i64| {
            let [from, until, fade_in, fade_out] = fades[of(i)];
            gain_at(i, begin, finish, (EDGE_FADE, EDGE_FADE), windows[0], windows[1])
                * fade_gain(i, from, until, fade_in, fade_out)
        };
        let mut i = from;
        while i < to {
            let n = i.div_euclid(GRID as i64);
            let block = rack.block(n, &mut plain, &fade);
            for (frame, at) in block[i.rem_euclid(GRID as i64) as usize..].iter().zip(i..to) {
                let o = (at - start) as usize;
                let duck = ducking.as_ref().filter(|_| *duck_db > 0.0);
                let gain = volume * duck.map_or(1.0, |duck| db_to_gain(-(*duck_db * duck[o]) as f64));
                for (channel, s) in frame.iter().enumerate() {
                    out[o * CHANNELS + channel] += s * gain;
                }
            }
            i = (n + 1) * GRID as i64;
        }
        self.racks.insert(0, (key, playing));
        self.racks.truncate(self.racks_kept);
    }
}

type Timing = (i64, i64, i64, f32, bool, Vec<crate::model::SpeedPoint>, i64, i64);

/// Where and how a clip plays its file, and its fades.
fn timing(clip: &Clip) -> Option<Timing> {
    let ClipContent::Media { source_in_us, speed, reverse, ramp, fade_in_us, fade_out_us, .. } = &clip.content else {
        return None;
    };
    Some((clip.start_us, clip.duration_us, *source_in_us, *speed, *reverse, ramp.clone(), *fade_in_us, *fade_out_us))
}

impl Mixer {
    /// Where the sound of `track.clips[index]` starts before the clip: a transition or a cut's crossfade.
    fn incoming(&mut self, project: &Project, track: &Track, index: usize) -> Option<(i64, i64)> {
        let (previous, clip) = (track.clips.get(index.checked_sub(1)?)?, &track.clips[index]);
        transition_into(track, clip).or_else(|| self.cut_window(project, previous, clip))
    }

    /// Where the sound of `track.clips[index]` plays on after the clip: a transition or a cut's crossfade.
    fn outgoing(&mut self, project: &Project, track: &Track, index: usize) -> Option<(i64, i64)> {
        let (clip, next) = (&track.clips[index], track.clips.get(index + 1)?);
        transition_into(track, next).or_else(|| self.cut_window(project, clip, next))
    }
}

/// Where a transition into `clip` plays; only the main track has them.
fn transition_into(track: &Track, clip: &Clip) -> Option<(i64, i64)> {
    if track.id == crate::edit::MAIN_TRACK { transition_window(clip) } else { None }
}

/// The file sample a clip plays at timeline sample `i`, where the picture is (`crate::retime`): `src0` and
/// `origin` are its source start and its start on the timeline, in samples.
fn file_sample(map: &Retime, src0: f64, origin: f64, speed: f64, i: f64) -> f64 {
    if map.is_retimed() {
        map.source_at(samples_to_us_f64(i - origin)) * SAMPLE_RATE as f64 / 1e6
    } else {
        src0 + (i - origin) * speed
    }
}

fn samples_to_us_f64(samples: f64) -> f64 {
    samples * 1e6 / SAMPLE_RATE as f64
}

fn sample_at(samples: &[f32], position: f64, channel: usize) -> f32 {
    if !position.is_finite() || position < 0.0 || position >= (samples.len() / CHANNELS) as f64 {
        return 0.0;
    }
    let index = position.floor() as usize;
    let p = (position - index as f64) as f32;
    let a = samples[index * CHANNELS + channel];
    let b = samples.get((index + 1) * CHANNELS + channel).copied().unwrap_or(0.0);
    a + (b - a) * p
}

/// A stereo frame of a clip's file as a clip set to `mono` plays it.
fn heard(mono: Mono, [left, right]: [f32; CHANNELS]) -> [f32; CHANNELS] {
    match mono {
        Mono::Off => [left, right],
        Mono::Both => [(left + right) / 2.0; CHANNELS],
        Mono::Left => [left; CHANNELS],
        Mono::Right => [right; CHANNELS],
    }
}

fn fade_gain(i: i64, start: i64, end: i64, fade_in: i64, fade_out: i64) -> f32 {
    let ramp = |n: i64, d: i64| if d > 0 { (n as f32 / d as f32).clamp(0.0, 1.0) } else { 1.0 };
    ramp(i - start, fade_in) * ramp(end - 1 - i, fade_out)
}

fn cleans_voice(clip: &Clip) -> bool {
    matches!(clip.content, ClipContent::Media { clean_voice: true, .. })
}

/// Only a steady speed forwards keeps the pitch; on a ramp or backwards the pitch follows the speed, as a tape's does.
fn keeps_pitch(clip: &Clip) -> bool {
    matches!(clip.content, ClipContent::Media { keep_pitch: true, speed, .. } if speed != 1.0)
        && !crate::retime::is_retimed(clip)
}

/// Whether `next` starts where `clip` ends and plays on from the same source at the same
/// level, as the two halves of a split do. Halves that differ in a Voice setting or Keep pitch, or
/// that duck differently, sound different, so they crossfade like a cut.
fn continues(clip: &Clip, next: &Clip) -> bool {
    let (
        ClipContent::Media {
            asset_id: a,
            source_in_us: source_a,
            volume: volume_a,
            speed: speed_a,
            duck_db: duck_a,
            mono: mono_a,
            dereverb: dereverb_a,
            normalize: normalize_a,
            leveler: leveler_a,
            stem: stem_a,
            ..
        },
        ClipContent::Media {
            asset_id: b,
            source_in_us: source_b,
            volume: volume_b,
            speed: speed_b,
            duck_db: duck_b,
            mono: mono_b,
            dereverb: dereverb_b,
            normalize: normalize_b,
            leveler: leveler_b,
            stem: stem_b,
            ..
        },
    ) = (&clip.content, &next.content)
    else {
        return false;
    };
    let source_end = source_a + (clip.duration_us as f64 * *speed_a as f64).round() as i64;
    let plays_on = match (Retime::of(clip), Retime::of(next)) {
        // Pieces of a clip played backwards or on a ramp meet where the one before stops, at the same speed.
        (Some(x), Some(y)) if x.is_retimed() || y.is_retimed() => {
            let end = clip.duration_us as f64;
            x.reverse() == y.reverse()
                && (x.source_at(end) - y.source_at(0.0)).abs() <= samples_to_us(1) as f64
                && (x.speed_at(end) - y.speed_at(0.0)).abs() <= 1e-3 * x.speed_at(end)
        }
        _ => speed_a == speed_b && (source_b - source_end).abs() <= samples_to_us(1),
    };
    a == b
        && clip.end_us() == next.start_us
        && plays_on
        && volume_a == volume_b
        && duck_a == duck_b
        && mono_a == mono_b
        && stem_a == stem_b
        && (dereverb_a, normalize_a, leveler_a) == (dereverb_b, normalize_b, leveler_b)
        && Effects::of(clip) == Effects::of(next)
        && cleans_voice(clip) == cleans_voice(next)
        && keeps_pitch(clip) == keeps_pitch(next)
}

impl Mixer {
    /// Where two pieces of sound that do not play on from each other meet, they overlap and
    /// crossfade over up to 10 ms on each side of the cut, so a cut neither clicks nor dips. Each
    /// side reaches past its clip only into quiet sound its file has; a cut with nothing quiet to
    /// spare on either side keeps the edge ramps.
    fn cut_window(&mut self, project: &Project, before: &Clip, after: &Clip) -> Option<(i64, i64)> {
        let (
            ClipContent::Media {
                asset_id: id_before,
                source_in_us: source_before,
                speed: speed_before,
                stem: stem_before,
                ..
            },
            ClipContent::Media {
                asset_id: id_after,
                source_in_us: source_after,
                speed: speed_after,
                stem: stem_after,
                ..
            },
        ) = (&before.content, &after.content)
        else {
            return None;
        };
        // A clip played backwards or on a ramp has the file past its edge on another side than its speed says, so
        // it does not reach across a cut and keeps its edge ramps.
        if before.end_us() != after.start_us
            || continues(before, after)
            || crate::retime::is_retimed(before)
            || crate::retime::is_retimed(after)
        {
            return None;
        }
        let (asset_before, asset_after) = (project.asset(id_before)?, project.asset(id_after)?);
        let (source_after, speed_before, speed_after) = (*source_after, *speed_before as f64, *speed_after as f64);
        let stop = source_before + (before.duration_us as f64 * speed_before).round() as i64;
        // A cache still being made is measured again once it is there; a picture has none.
        let mut file = |asset: &Asset, stem: Stem| match has_audio(asset) {
            true => self.source(asset, stem, false).map(|(_, path, pcm)| (path, Some(pcm))),
            false => Some((pcm_path(&self.cache_dir, asset), None)),
        };
        let (path_before, pcm_before) = file(asset_before, *stem_before)?;
        let (path_after, pcm_after) = file(asset_after, *stem_after)?;
        let key = (
            path_before,
            stop,
            (speed_before as f32).to_bits(),
            path_after,
            source_after,
            (speed_after as f32).to_bits(),
        );
        let (early, late) = match self.cuts.get(&key) {
            Some(&reach) => reach,
            None => {
                // How much of each file lies past the cut, in its own time.
                let ahead = ((CUT_FADE_US as f64 * speed_after) as i64).min(source_after).max(0);
                let behind = ((CUT_FADE_US as f64 * speed_before) as i64).min(asset_before.duration_us - stop).max(0);
                let kept_after = (source_after, source_after + KEPT_CONTEXT_US);
                let early = pcm_after.is_some_and(|pcm| quiet(&pcm, (source_after - ahead, source_after), kept_after));
                let kept_before = (stop - KEPT_CONTEXT_US, stop);
                let late = pcm_before.is_some_and(|pcm| quiet(&pcm, (stop, stop + behind), kept_before));
                let reach = (
                    if early && ahead > 0 { (ahead as f64 / speed_after) as i64 } else { 0 },
                    if late && behind > 0 { (behind as f64 / speed_before) as i64 } else { 0 },
                );
                if self.cuts.len() >= 4096 {
                    self.cuts.clear();
                }
                self.cuts.insert(key, reach);
                reach
            }
        };
        (early + late > 0).then_some((after.start_us - early, after.start_us + late))
    }

    /// How far ducked clips are down at each frame of `start..end`: 0 at full level, 1 down by their
    /// whole `duck_db`. Speech is heard clips that do not duck themselves; the result depends only on
    /// the timeline, never on where a buffer starts, so playback and export agree.
    fn ducking(&mut self, project: &Project, start: i64, end: i64) -> Vec<f32> {
        // Speech this far around the buffer still moves it; nothing further can.
        let first = (start - DUCK_HOLD - DUCK_RELEASE).div_euclid(SPEECH_BLOCK);
        let last = (end + DUCK_ATTACK).div_euclid(SPEECH_BLOCK) + 1;
        let mut speech = vec![false; (last - first) as usize];
        for track in &project.tracks {
            for (index, clip) in track.clips.iter().enumerate() {
                // A clip that lowers itself is never speech.
                let ClipContent::Media { asset_id, source_in_us, speed, stem, duck_db: 0.0, .. } = &clip.content else {
                    continue;
                };
                if !is_heard(project, track, clip) {
                    continue;
                }
                // Across a transition its sound starts early or plays on, as the mix has it.
                let begin = (index > 0).then(|| transition_into(track, clip)).flatten().map_or(clip.start_us, |w| w.0);
                let finish = track.clips.get(index + 1).and_then(|next| transition_into(track, next));
                let (c0, c1) = (us_to_samples(begin), us_to_samples(finish.map_or(clip.end_us(), |w| w.1)));
                let blocks = c0.div_euclid(SPEECH_BLOCK).max(first)..(c1.div_euclid(SPEECH_BLOCK) + 1).min(last);
                if blocks.is_empty() {
                    continue;
                }
                let Some(asset) = project.asset(asset_id) else { continue };
                let Some((_, path, pcm)) = self.source(asset, *stem, false) else { continue };
                let samples = pcm.samples();
                let (tells, file) = self.speech.entry(path).or_insert_with(|| {
                    (what_tells_speech(samples), vec![0; pcm.frames().div_ceil(SPEECH_BLOCK as usize)])
                });
                let Some(map) = Retime::of(clip) else { continue };
                let src0 = *source_in_us as f64 * SAMPLE_RATE as f64 / 1_000_000.0;
                let origin = clip.start_us as f64 * SAMPLE_RATE as f64 / 1_000_000.0;
                let src = |t: i64| file_sample(&map, src0, origin, *speed as f64, t as f64);
                for block in blocks {
                    // The part of the timeline block the clip sounds in, and every block of the file it plays.
                    let (a, b) = ((block * SPEECH_BLOCK).max(c0), ((block + 1) * SPEECH_BLOCK).min(c1));
                    let (low, high) = (src(a).min(src(b - 1)), src(a).max(src(b - 1)));
                    if a >= b || high < 0.0 {
                        continue;
                    }
                    let (from, to) = (low.max(0.0) as i64 / SPEECH_BLOCK, high as i64 / SPEECH_BLOCK);
                    for i in from as usize..=to as usize {
                        if i >= file.len() {
                            break;
                        }
                        if file[i] == 0 {
                            match tells {
                                Tells::Level(level) => file[i] = if block_rms(samples, i) > *level { 2 } else { 1 },
                                Tells::Voice => hear(samples, i, file),
                            }
                        }
                        speech[(block - first) as usize] |= file[i] == 2;
                    }
                }
            }
        }
        if self.speech.len() > 256 {
            self.speech.clear();
        }
        // Where the latest speech before each block ended and the next one after it starts.
        let at = |index: usize| (first + index as i64) * SPEECH_BLOCK;
        let mut ended = vec![None; speech.len()];
        let mut starts = vec![None; speech.len()];
        for index in 1..speech.len() {
            ended[index] = if speech[index - 1] { Some(at(index)) } else { ended[index - 1] };
        }
        for index in (0..speech.len().saturating_sub(1)).rev() {
            starts[index] = if speech[index + 1] { Some(at(index + 1)) } else { starts[index + 1] };
        }
        (start..end)
            .map(|i| {
                let index = (i.div_euclid(SPEECH_BLOCK) - first) as usize;
                if speech[index] {
                    return 1.0;
                }
                let release =
                    ended[index].map_or(0.0, |e| 1.0 - (i - e - DUCK_HOLD).max(0) as f32 / DUCK_RELEASE as f32);
                let attack = starts[index].map_or(0.0, |s| 1.0 - (s - i) as f32 / DUCK_ATTACK as f32);
                release.max(attack).clamp(0.0, 1.0)
            })
            .collect()
    }
}

/// Whether `range` of the file is quiet next to the sound kept in `kept` (both in the file's own time).
fn quiet(pcm: &Pcm, range: (i64, i64), kept: (i64, i64)) -> bool {
    let samples = pcm.samples();
    let frame = |us: i64| (us_to_samples(us.max(0)) as usize).min(pcm.frames());
    let rms = |a: usize, b: usize| {
        let part = &samples[a * CHANNELS..b.max(a) * CHANNELS];
        (part.iter().map(|s| s * s).sum::<f32>() / part.len().max(1) as f32).sqrt()
    };
    let level = rms(frame(range.0), frame(range.1));
    if level <= QUIET_RMS {
        return true;
    }
    let (from, to) = (frame(kept.0), frame(kept.1));
    let window = (SAMPLE_RATE / 100) as usize;
    let loudest = (from..to).step_by(window).map(|a| rms(a, (a + window).min(to))).fold(0.0, f32::max);
    level <= loudest * QUIET_BELOW_KEPT
}

/// RMS of the 10 ms block `index` of interleaved `samples`.
fn block_rms(samples: &[f32], index: usize) -> f32 {
    let size = SPEECH_BLOCK as usize * CHANNELS;
    let part = &samples[(index * size).min(samples.len())..((index + 1) * size).min(samples.len())];
    (part.iter().map(|s| s * s).sum::<f32>() / part.len().max(1) as f32).sqrt()
}

/// How the speech of a recording is told from the rest of it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tells {
    /// Blocks louder than this are speech.
    Level(f32),
    /// Somebody speaks in a place about as loud as they are, such as beside a waterfall, so their voice tells.
    Voice,
}

/// -40 dBFS, higher where the room alone is about that loud, so music still comes back in the pauses, and lower where the
/// voice is faint, so it still goes down. A recording that is as loud throughout tells by its level neither: with a voice
/// in it the voice does, and without one, such as the street under a shot nobody speaks in, it stays at -40 dBFS.
fn what_tells_speech(samples: &[f32]) -> Tells {
    let blocks = samples.len() / (SPEECH_BLOCK as usize * CHANNELS);
    let looks = blocks.min(SPEECH_LOOKS);
    let mut levels: Vec<f32> =
        (0..looks).map(|i| block_rms(samples, i * blocks / looks)).filter(|level| *level > 1e-5).collect();
    if levels.len() < 20 {
        return Tells::Level(SPEECH_RMS);
    }
    levels.sort_by(f32::total_cmp);
    let (room, voice) = (levels[levels.len() / 20], levels[levels.len() * 19 / 20]);
    if voice < SPEECH_RMS {
        return Tells::Level(SPEECH_RMS);
    }
    if voice < room * SPOKEN {
        return if room > SPEECH_RMS / 2.0 && somebody_speaks(samples) {
            Tells::Voice
        } else {
            Tells::Level(SPEECH_RMS)
        };
    }
    Tells::Level(SPEECH_RMS.min(voice * UNDER_VOICE).max((room * OVER_ROOM).min(voice / 2.0)))
}

/// Blocks a voice is listened for in at once, 2 s, after a second that only lets the model settle.
const HEARD_AT_ONCE: usize = 200;
const SETTLES: usize = 100;
/// A block this likely is a voice.
const VOICE: f32 = 0.5;

/// Marks the 2 s around block `i` in `file`.
fn hear(samples: &[f32], i: usize, file: &mut [u8]) {
    let size = SPEECH_BLOCK as usize * CHANNELS;
    let from = i / HEARD_AT_ONCE * HEARD_AT_ONCE;
    let to = (from + HEARD_AT_ONCE).min(file.len());
    let before = from.saturating_sub(SETTLES);
    let likely = crate::voice::speech_likelihood(&samples[before * size..(to * size).min(samples.len())]);
    for (block, mark) in file[from..to].iter_mut().enumerate() {
        *mark = if likely.get(from - before + block).is_some_and(|&likely| likely >= VOICE) { 2 } else { 1 };
    }
}

/// Whether there is a voice in a twentieth or more of up to 8 stretches of a recording.
fn somebody_speaks(samples: &[f32]) -> bool {
    let blocks = samples.len() / (SPEECH_BLOCK as usize * CHANNELS);
    let stretches = blocks.div_ceil(HEARD_AT_ONCE).min(8);
    let mut file = vec![0; blocks];
    for stretch in 0..stretches {
        hear(samples, stretch * blocks / stretches, &mut file);
    }
    let heard = file.iter().filter(|&&mark| mark > 0).count();
    file.iter().filter(|&&mark| mark == 2).count() * 20 >= heard.max(1)
}

/// `edges` are the de-click ramp lengths at the start and the end; 0 leaves that edge open.
fn gain_at(
    i: i64,
    start: i64,
    end: i64,
    edges: (i64, i64),
    incoming: Option<(i64, i64)>,
    outgoing: Option<(i64, i64)>,
) -> f32 {
    if i < start || i >= end {
        return 0.0;
    }
    let ramp = |n: i64, d: i64| if d > 0 { (n as f32 / d as f32).clamp(0.0, 1.0) } else { 1.0 };
    let mut gain = ramp(i - start, edges.0).min(ramp(end - 1 - i, edges.1));
    for (window, entering) in [(incoming, true), (outgoing, false)] {
        if let Some((a, b)) = window {
            let p = ((i - a) as f64 / (b - a).max(1) as f64).clamp(0.0, 1.0);
            let angle = p * std::f64::consts::FRAC_PI_2;
            gain *= if entering { angle.sin() as f32 } else { angle.cos() as f32 };
        }
    }
    gain
}

/// The waveform peaks of interleaved stereo `samples`, `PEAKS_PER_SECOND` of 0..=255.
pub fn peaks(samples: &[f32]) -> Vec<u8> {
    samples.chunks(PEAK_FRAMES * CHANNELS).map(|c| peak(loudest(0.0, c))).collect()
}

fn loudest(from: f32, samples: &[f32]) -> f32 {
    samples.iter().fold(from, |m, s| m.max(s.abs()))
}

fn peak(loudest: f32) -> u8 {
    (loudest.min(1.0) * 255.0) as u8
}

/// Waveform peaks per second of sound: each is the loudest sample of either channel over 20 ms.
pub const PEAKS_PER_SECOND: u32 = 50;
pub(crate) const PEAK_FRAMES: usize = (SAMPLE_RATE / PEAKS_PER_SECOND) as usize;

/// Writes the waveform peaks of samples as they are extracted. They reach the file every second of
/// sound, so a reader sees the decoded part grow.
pub(crate) struct PeakWriter {
    file: File,
    /// The loudest sample of the peak being filled, and how many frames it has.
    loudest: f32,
    frames: usize,
    pending: Vec<u8>,
}

impl PeakWriter {
    pub(crate) fn create(path: &Path) -> Result<Self> {
        Ok(Self { file: File::create(path)?, loudest: 0.0, frames: 0, pending: Vec::new() })
    }

    /// Interleaved samples of `channels` channels.
    pub(crate) fn push(&mut self, samples: &[f32], channels: usize) -> Result<()> {
        let mut rest = samples;
        while !rest.is_empty() {
            let (part, tail) = rest.split_at(((PEAK_FRAMES - self.frames) * channels).min(rest.len()));
            self.loudest = loudest(self.loudest, part);
            self.add(part.len() / channels);
            rest = tail;
        }
        self.write(false)
    }

    pub(crate) fn silence(&mut self, mut frames: u64) -> Result<()> {
        while frames > 0 {
            let part = ((PEAK_FRAMES - self.frames) as u64).min(frames);
            self.add(part as usize);
            frames -= part;
        }
        self.write(false)
    }

    fn add(&mut self, frames: usize) {
        self.frames += frames;
        if self.frames == PEAK_FRAMES {
            self.pending.push(peak(self.loudest));
            (self.loudest, self.frames) = (0.0, 0);
        }
    }

    fn write(&mut self, all: bool) -> Result<()> {
        if self.pending.len() >= PEAKS_PER_SECOND as usize || all {
            self.file.write_all(&self.pending)?;
            self.pending.clear();
        }
        Ok(())
    }

    /// Writes the last peak, which the end of the sound may leave short.
    pub(crate) fn finish(mut self) -> Result<()> {
        if self.frames > 0 {
            self.pending.push(peak(self.loudest));
        }
        self.write(true)
    }
}

/// Waveform peaks `from..to` (at `PEAKS_PER_SECOND`) of `asset`'s sound, and whether they are final.
/// While its cache is extracted, only the part decoded so far is there. A cache extracted or split before peaks were
/// written gets them from its samples, reading only that part. Until the file is split the voice shows the whole sound
/// and the background none, as they play.
pub fn waveform_peaks(cache_dir: &Path, asset: &Asset, stem: Stem, from: usize, to: usize) -> Result<(Vec<u8>, bool)> {
    // Nothing will be decoded: no sound, or the file is gone.
    if !has_audio(asset) || !Path::new(&asset.path).is_file() {
        return Ok((Vec::new(), true));
    }
    let pcm = stem_path(cache_dir, asset, stem);
    if !stem.is_full() && !pcm.exists() {
        let whole = match stem {
            Stem::Voice => waveform_peaks(cache_dir, asset, Stem::Full, from, to)?.0,
            _ => Vec::new(),
        };
        return Ok((whole, false));
    }
    let peaks = peaks_for(&pcm);
    let total = match std::fs::metadata(&pcm) {
        Ok(cache) => (cache.len() as usize / (CHANNELS * 4)).div_ceil(PEAK_FRAMES),
        Err(_) => return Ok((read_bytes(&peaks, from, to).unwrap_or_default(), false)),
    };
    let to = to.min(total);
    if from >= to {
        return Ok((Vec::new(), true));
    }
    if std::fs::metadata(&peaks).is_ok_and(|p| p.len() as usize == total) {
        return Ok((read_bytes(&peaks, from, to)?, true));
    }
    let pcm = Pcm::open(&pcm)?;
    let end = (to * PEAK_FRAMES).min(pcm.frames());
    Ok((self::peaks(&pcm.samples()[from * PEAK_FRAMES * CHANNELS..end * CHANNELS]), true))
}

/// All waveform peaks of `asset`'s sound from their file, once its cache is prepared. None before, and
/// for a cache extracted before peaks were written, whose peaks would take reading all of it.
pub fn prepared_peaks(cache_dir: &Path, asset: &Asset) -> Option<Vec<u8>> {
    let pcm = pcm_path(cache_dir, asset);
    let total = (std::fs::metadata(&pcm).ok()?.len() as usize / (CHANNELS * 4)).div_ceil(PEAK_FRAMES);
    std::fs::read(peaks_for(&pcm)).ok().filter(|peaks| peaks.len() == total)
}

/// Bytes `from..to` of the file, fewer where it ends.
fn read_bytes(path: &Path, from: usize, to: usize) -> Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from as u64))?;
    let mut out = Vec::new();
    file.take(to.saturating_sub(from) as u64).read_to_end(&mut out)?;
    Ok(out)
}

/// The header of a WAV file with `frames` samples of 16-bit mono PCM at `rate`.
pub fn wav_header(rate: u32, frames: u64) -> [u8; 44] {
    let data = (frames * 2).min(u32::MAX as u64 - 36) as u32;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_test_wav(path: &Path, sample: i16, frames: u32) {
        let mut bytes = wav_header(48_000, frames.into()).to_vec();
        for _ in 0..frames {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn pcm_cache_child() {
        let Some(dir) = std::env::var_os("NUZKY_PCM_LOCK_TEST") else { return };
        let dir = PathBuf::from(dir);
        let asset: Asset = serde_json::from_slice(&std::fs::read(dir.join("asset.json")).unwrap()).unwrap();
        let id = std::process::id();
        std::fs::write(dir.join(format!("ready-{id}")), b"").unwrap();
        // Waiting asks `progress`; the content shows the published cache was reused.
        let path = ensure_pcm(&dir, &asset, |_| Ok(())).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), vec![0; 8]);
        std::fs::write(dir.join(format!("done-{id}")), b"").unwrap();
    }

    #[test]
    fn pcm_cache_serializes_processes_and_rechecks_after_lock() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("pcm-processes-{}", crate::edit::new_id()));
        std::fs::create_dir_all(dir.join("pcm")).unwrap();
        let source = dir.join("source.wav");
        write_test_wav(&source, 8192, 4800);
        let asset = crate::media::probe(&source, "same".into()).unwrap();
        std::fs::write(dir.join("asset.json"), serde_json::to_vec(&asset).unwrap()).unwrap();
        let path = pcm_path(&dir, &asset);
        let lock_path = format!("{}.lock", path.display());
        let lock = File::options().read(true).write(true).create(true).truncate(false).open(lock_path).unwrap();
        lock.lock().unwrap();
        let mut children: Vec<_> = (0..2)
            .map(|_| {
                std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "audio::tests::pcm_cache_child", "--nocapture"])
                    .env("NUZKY_PCM_LOCK_TEST", &dir)
                    .spawn()
                    .unwrap()
            })
            .collect();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !children.iter().all(|c| dir.join(format!("ready-{}", c.id())).exists()) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(children.iter_mut().all(|c| c.try_wait().unwrap().is_none()));
        assert!(!path.exists());
        std::fs::write(&path, [0; 8]).unwrap();
        drop(lock);
        for mut child in children {
            while child.try_wait().unwrap().is_none() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(child.wait().unwrap().success());
            assert!(dir.join(format!("done-{}", child.id())).exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replaced_source_reextracts_pcm_under_the_same_asset_id() {
        let cache = std::env::temp_dir().join(format!("pcm-replaced-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let source = cache.join("source.wav");
        write_test_wav(&source, 8_192, 4_800);
        let asset = Asset {
            id: "same-id".into(),
            name: "source".into(),
            path: source.to_string_lossy().into(),
            kind: AssetKind::Audio,
            duration_us: 100_000,
            has_audio: true,
            ..Asset::default()
        };
        let legacy = cache.join("pcm/same-id.v2.f32");
        std::fs::write(&legacy, b"old cache").unwrap();
        let older = cache.join("pcm/same-id.123-456.v3.f32");
        std::fs::write(&older, b"old cache").unwrap();
        std::fs::write(cache.join("pcm/same-id.123-456.v3.f32.lock"), b"").unwrap();
        let other = cache.join("pcm/other-id.123-456.v3.f32");
        std::fs::write(&other, b"another asset").unwrap();
        let first = ensure_pcm(&cache, &asset, |_| Ok(())).unwrap();
        assert_ne!(first, legacy);
        // Caches of older extraction versions go; another asset's cache is left alone.
        assert!(!legacy.exists() && !older.exists() && !cache.join("pcm/same-id.123-456.v3.f32.lock").exists());
        assert!(other.exists());
        let old_audio = std::fs::read(&first).unwrap();
        let modified = std::fs::metadata(&source).unwrap().modified().unwrap() + std::time::Duration::from_secs(2);
        write_test_wav(&source, 16_384, 4_800);
        File::options().write(true).open(&source).unwrap().set_modified(modified).unwrap();
        let second = ensure_pcm(&cache, &asset, |_| Ok(())).unwrap();
        assert_ne!(first, second);
        assert_ne!(std::fs::read(&second).unwrap(), old_audio);
        assert_eq!(std::fs::read(&first).unwrap(), old_audio);
        // A process that another thread is starting holds a copy of the lock until it runs its program.
        let held = lock_cache(&second, &mut |_| Ok(())).unwrap();
        assert_eq!(
            ensure_pcm(&cache, &asset, |_| panic!("unchanged source waited or extracted again")).unwrap(),
            second
        );
        drop(held);
        write_test_wav(&source, 16_384, 9_600);
        File::options().write(true).open(&source).unwrap().set_modified(modified).unwrap();
        let third = ensure_pcm(&cache, &asset, |_| Ok(())).unwrap();
        assert_ne!(second, third);
        assert_eq!(std::fs::metadata(&third).unwrap().len(), std::fs::metadata(&second).unwrap().len() * 2);
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn transition_without_source_handles_has_no_sample_step() {
        use crate::model::{Clip, Transform, Transition, TransitionKind};
        let cache = std::env::temp_dir().join(format!("nuzky-audio-edges-{}", std::process::id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let mut project = Project::new("source edges");
        for (id, value, speed, start) in [("a", 0.2f32, 2.0, 0), ("b", 0.4, 0.5, 1_000_000)] {
            let asset = Asset {
                id: id.into(),
                name: id.into(),
                duration_us: 2_000_000,
                width: 2,
                height: 2,
                fps: 30.0,
                has_audio: true,
                ..Asset::default()
            };
            std::fs::write(pcm_path(&cache, &asset), bytemuck::cast_slice(&vec![value; 96000 * CHANNELS])).unwrap();
            project.assets.push(asset);
            let mut clip = Clip::new(
                id.into(),
                start,
                1_000_000,
                ClipContent::Media {
                    asset_id: id.into(),
                    source_in_us: 0,
                    volume: 1.0,
                    transform: Transform::default(),
                    speed,
                    keep_pitch: false,
                    adjust: Default::default(),
                    fade_in_us: 0,
                    fade_out_us: 0,
                    clean_voice: false,
                    dereverb: 0.0,
                    normalize: false,
                    leveler: 0.0,
                    voice_effect: Default::default(),
                    equalizer: Default::default(),
                    room: Default::default(),
                    shape: None,
                    duck_db: 0.0,
                    mono: Default::default(),
                    background: Default::default(),
                    eye_contact: false,
                    flip_horizontal: false,
                    flip_vertical: false,
                    enhance: false,
                    stabilize: Default::default(),
                    chroma_key: Default::default(),
                    cutout: Default::default(),
                    stem: Default::default(),
                    log: Default::default(),
                    lut: Default::default(),
                    reverse: false,
                    ramp: Vec::new(),
                },
            );
            if id == "b" {
                clip.transition_in = Some(Transition::new(TransitionKind::Dissolve, 400_000));
            }
            project.tracks[0].clips.push(clip);
        }
        let mut mixer = Mixer::new(cache.clone());
        let mut out = vec![0.0; 1000 * CHANNELS];
        mixer.mix(&project, 47500, &mut out);
        let max_step = out
            .as_chunks::<CHANNELS>()
            .0
            .iter()
            .map(|f| f[0])
            .collect::<Vec<_>>()
            .windows(2)
            .map(|p| (p[1] - p[0]).abs())
            .fold(0.0f32, f32::max);
        drop(mixer);
        std::fs::remove_dir_all(cache).unwrap();
        assert!(max_step < 0.002, "sample step: {max_step}");
    }

    #[test]
    fn mixer_speed_and_crossfade_are_independent_of_buffer_boundaries() {
        use crate::model::{Clip, Transform, Transition, TransitionKind};
        let cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tmp-test")
            .join(format!("mixer-{}", std::process::id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let mut project = Project::new("audio test");
        for (id, value) in [("a", 0.2f32), ("b", 0.4)] {
            let asset = Asset {
                id: id.into(),
                name: id.into(),
                duration_us: 3_000_000,
                width: 2,
                height: 2,
                fps: 30.0,
                has_audio: true,
                ..Asset::default()
            };
            let samples = vec![value; 144000 * CHANNELS];
            std::fs::write(pcm_path(&cache, &asset), bytemuck::cast_slice(&samples)).unwrap();
            project.assets.push(asset);
            let mut clip = Clip::new(
                id.into(),
                if id == "a" { 0 } else { 1_000_000 },
                1_000_000,
                ClipContent::Media {
                    asset_id: id.into(),
                    source_in_us: 500_000,
                    volume: 1.0,
                    transform: Transform::default(),
                    speed: 2.0,
                    keep_pitch: false,
                    adjust: Default::default(),
                    fade_in_us: 0,
                    fade_out_us: 0,
                    clean_voice: false,
                    dereverb: 0.0,
                    normalize: false,
                    leveler: 0.0,
                    voice_effect: Default::default(),
                    equalizer: Default::default(),
                    room: Default::default(),
                    shape: None,
                    duck_db: 0.0,
                    mono: Default::default(),
                    background: Default::default(),
                    eye_contact: false,
                    flip_horizontal: false,
                    flip_vertical: false,
                    enhance: false,
                    stabilize: Default::default(),
                    chroma_key: Default::default(),
                    cutout: Default::default(),
                    stem: Default::default(),
                    log: Default::default(),
                    lut: Default::default(),
                    reverse: false,
                    ramp: Vec::new(),
                },
            );
            if id == "b" {
                clip.transition_in = Some(Transition::new(TransitionKind::Dissolve, 400_000));
            }
            project.tracks[0].clips.push(clip);
        }
        let mut mixer = Mixer::new(cache.clone());
        let mut whole = vec![0.0; 96000 * CHANNELS];
        mixer.mix(&project, 0, &mut whole);
        assert!((whole[48000 * CHANNELS] - 0.6 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        let mut chunks = vec![0.0; whole.len()];
        for (index, chunk) in chunks.chunks_mut(137 * CHANNELS).enumerate() {
            mixer.mix(&project, (index * 137) as i64, chunk);
        }
        assert_eq!(whole, chunks);
        drop(mixer);
        let samples: Vec<f32> = (0..144000).flat_map(|i| [i as f32 / 200000.0; CHANNELS]).collect();
        std::fs::write(pcm_path(&cache, &project.assets[0]), bytemuck::cast_slice(&samples)).unwrap();
        let mut mixer = Mixer::new(cache.clone());
        let mut frame = [0.0; CHANNELS];
        mixer.mix(&project, 1000, &mut frame);
        assert!((frame[0] - 26000.0 / 200000.0).abs() < 1e-6);
        drop(mixer);
        std::fs::remove_dir_all(cache).unwrap();
    }

    #[test]
    fn cuts_ramp_without_clicks_and_split_halves_play_on_seamlessly() {
        use crate::edit::{EditCmd, TimeRange};
        let cache = std::env::temp_dir().join(format!("nuzky-audio-cuts-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let asset = Asset {
            id: "m".into(),
            name: "m".into(),
            kind: AssetKind::Audio,
            duration_us: 4_000_000,
            has_audio: true,
            ..Asset::default()
        };
        // A rising level, so a cut jumps between different values.
        let samples: Vec<f32> = (0..192_000).flat_map(|i| [i as f32 / 192_000.0; CHANNELS]).collect();
        std::fs::write(pcm_path(&cache, &asset), bytemuck::cast_slice(&samples)).unwrap();
        let mut project = Project::new("cuts");
        project.apply(EditCmd::AddAssets { assets: vec![asset] }).unwrap();
        let id = project.apply(EditCmd::AddClip { asset_id: "m".into(), start_us: Some(0), track_id: None }).unwrap();
        let id = id.select[0].clone();
        let mix = |project: &Project| {
            let mut out = vec![0.0; 192_000 * CHANNELS];
            Mixer::new(cache.clone()).mix(project, 0, &mut out);
            out.as_chunks::<CHANNELS>().0.iter().map(|f| f[0]).collect::<Vec<_>>()
        };
        let whole = mix(&project);
        let mut split = project.clone();
        split.apply(EditCmd::SplitClip { clip_id: id, at_us: 1_000_000 }).unwrap();
        let difference = whole.iter().zip(mix(&split)).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        let mut cut = project.clone();
        let range = TimeRange { start_us: 1_000_000, end_us: 2_000_000 };
        cut.apply(EditCmd::RippleDeleteRanges { ranges: vec![range], keep_track_ids: Some(vec![]) }).unwrap();
        let cut = mix(&cut);
        let max_step = cut.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0f32, f32::max);
        std::fs::remove_dir_all(cache).unwrap();
        assert!(difference < 1e-6, "split changed the sound by {difference}");
        // Without the edge ramps the cut would jump from 0.25 to 0.5 in one sample.
        assert!(max_step < 0.01, "sample step at the cut: {max_step}");
        assert!((cut[47_000] - 47_000.0 / 192_000.0).abs() < 1e-6 && (cut[49_000] - 97_000.0 / 192_000.0).abs() < 1e-6);
    }

    /// A take as one asset whose samples `level(t)` gives, and a project playing it whole.
    fn take(cache: &Path, level: impl FnMut(f64) -> f32) -> Project {
        take_of(cache, 2, level)
    }

    fn take_of(cache: &Path, seconds: i64, mut level: impl FnMut(f64) -> f32) -> Project {
        use crate::edit::EditCmd;
        let asset = Asset {
            id: "take".into(),
            name: "take".into(),
            duration_us: seconds * 1_000_000,
            width: 2,
            height: 2,
            fps: 30.0,
            has_audio: true,
            ..Asset::default()
        };
        let samples: Vec<f32> = (0..seconds * 48_000).flat_map(|n| [level(n as f64 / 48_000.0); CHANNELS]).collect();
        std::fs::write(pcm_path(cache, &asset), bytemuck::cast_slice(&samples)).unwrap();
        let mut project = Project::new("take");
        project.apply(EditCmd::AddAssets { assets: vec![asset] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "take".into(), start_us: Some(0), track_id: None }).unwrap();
        project
    }

    fn cut(project: &mut Project, start_us: i64, end_us: i64) {
        let range = crate::edit::TimeRange { start_us, end_us };
        project.apply(crate::edit::EditCmd::RippleDeleteRanges { ranges: vec![range], keep_track_ids: None }).unwrap();
    }

    /// Room tone cut out of a pause: the two sides crossfade over the cut, reading past their
    /// clips, so the level neither drops to nothing nor jumps. Without sound to spare at the start
    /// of the file, the edge ramps stay.
    #[test]
    fn a_cut_in_a_pause_crossfades_without_a_dip_and_edges_without_sound_to_spare_still_ramp() {
        let cache = std::env::temp_dir().join(format!("nuzky-audio-crossfade-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let mut state = 0x9e37_79b9_u32;
        let mut noise = move || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as f32 / u32::MAX as f32 - 0.5
        };
        // Speech, a pause of quiet room tone around -53 dBFS, speech again.
        let mut project = take(&cache, |t| if (0.5..1.5).contains(&t) { noise() * 0.008 } else { noise() * 0.4 });
        cut(&mut project, 600_000, 1_400_000);
        let mut mixer = Mixer::new(cache.clone());
        let (a, b) = (project.tracks[0].clips[0].clone(), project.tracks[0].clips[1].clone());
        assert_eq!(mixer.cut_window(&project, &a, &b), Some((590_000, 610_000)));
        let mut out = vec![0.0; 57_600 * CHANNELS];
        mixer.mix(&project, 0, &mut out);
        let left: Vec<f32> = out.as_chunks::<CHANNELS>().0.iter().map(|f| f[0]).collect();
        let rms = |from: usize| (left[from..from + 96].iter().map(|s| s * s).sum::<f32>() / 96.0).sqrt();
        let steady = (26_400..27_360).step_by(96).map(rms).sum::<f32>() / 10.0;
        // 2 ms windows across the 20 ms crossfade around the cut at 0.6 s (sample 28 800).
        let lowest = (28_320..29_280).step_by(96).map(rms).fold(f32::MAX, f32::min);
        // The start of the file has no sound before it: the first clip still fades in.
        let first = left[..48].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        std::fs::remove_dir_all(cache).unwrap();
        assert!(lowest > steady * 0.5, "level at the cut {lowest} against {steady}");
        assert!(first < 0.1, "the first 1 ms rises from silence: {first}");
    }

    /// A word deleted from connected speech: the sound past the cut on both sides is that word,
    /// so nothing of it is read into the crossfade; the cut keeps the edge ramps instead.
    #[test]
    fn a_crossfade_never_brings_back_a_deleted_word() {
        let cache = std::env::temp_dir().join(format!("nuzky-audio-deleted-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        // Kept speech is a 200 Hz tone; the deleted word, 1.0–1.3 s, a loud steady level.
        let tone = |t: f64| 0.2 * (t * 2.0 * std::f64::consts::PI * 200.0).sin() as f32;
        let mut project = take(&cache, |t| if (1.0..1.3).contains(&t) { 0.8 } else { tone(t) });
        cut(&mut project, 1_000_000, 1_300_000);
        let mut mixer = Mixer::new(cache.clone());
        let (a, b) = (project.tracks[0].clips[0].clone(), project.tracks[0].clips[1].clone());
        assert_eq!(mixer.cut_window(&project, &a, &b), None);
        let mut out = vec![0.0; 960 * CHANNELS];
        mixer.mix(&project, 47_520, &mut out);
        // 20 ms around the cut: whole cycles of the tone, so any of the deleted level shows as an offset.
        let mean = out.as_chunks::<CHANNELS>().0.iter().map(|f| f[0]).sum::<f32>() / 960.0;
        std::fs::remove_dir_all(cache).unwrap();
        assert!(mean.abs() < 0.02, "the deleted word sounds at the cut: offset {mean}");
    }

    /// A voice at 130 Hz that says four syllables a second, 0.02 loud between them.
    fn syllables(t: f64) -> f32 {
        let loud = 0.02 + 0.98 * (std::f64::consts::PI * 4.0 * t).sin().powi(2);
        let voice: f64 = (1..30).map(|k| (std::f64::consts::TAU * 130.0 * k as f64 * t).sin() / k as f64).sum();
        (0.12 * loud * voice) as f32
    }

    fn change(project: &mut Project, clip: usize, change: serde_json::Value) {
        let mut edit = serde_json::json!({"type": "updateClip", "clipId": project.tracks[0].clips[clip].id});
        edit.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        project.apply(serde_json::from_value(edit).unwrap()).unwrap();
    }

    /// Playback from any place, in buffers of any size, backwards too, is the export's sound to the bit, and splitting a
    /// clip changes nothing.
    #[test]
    fn sound_effects_are_the_same_from_every_buffer_and_across_a_split() {
        let cache = std::env::temp_dir().join(format!("nuzky-audio-effects-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let effects = |voice: &str| serde_json::json!({"voiceEffect": {"kind": voice}, "room": {"kind": "hall"}, "equalizer": {"bassDb": -4, "trebleDb": 5}});
        let ways = [
            ("higher", serde_json::json!({})),
            ("robot", serde_json::json!({"speed": 1.25})),
            ("lower", serde_json::json!({"speed": 0.8, "keepPitch": false})),
            ("higher", serde_json::json!({"reverse": true})),
            ("radio", serde_json::json!({"ramp": [{"at": 0.0, "speed": 0.7}, {"at": 1.0, "speed": 1.6}]})),
        ];
        for (voice, how) in ways {
            let mut project = take(&cache, syllables);
            change(&mut project, 0, effects(voice));
            change(&mut project, 0, how.clone());
            let frames = us_to_samples(project.duration_us()) as usize;
            let mut whole = vec![0.0; frames * CHANNELS];
            Mixer::new(cache.clone()).mix(&project, 0, &mut whole);
            assert!(whole.iter().any(|s| s.abs() > 0.05), "{voice} {how}: silent");
            let mut backwards = whole.clone();
            backwards.fill(0.0);
            let mut mixer = Mixer::new(cache.clone());
            for (index, part) in backwards.chunks_mut(1000 * CHANNELS).enumerate().rev() {
                mixer.mix(&project, index as i64 * 1000, part);
            }
            assert!(backwards == whole, "{voice} {how}: the sound depends on the buffers");
            // The first two parts meet inside the clip.
            let early = AHEAD - SAMPLE_RATE as usize / 2;
            let mut side_by_side = vec![0.0; early * CHANNELS + whole.len()];
            Mixers::new(&cache, 3).mix(&project, -(early as i64), &mut side_by_side);
            assert!(side_by_side[early * CHANNELS..] == whole, "{voice} {how}: mixers side by side sound different");
            let id = project.tracks[0].clips[0].id.clone();
            let at_us = project.duration_us() * 2 / 5;
            project.apply(crate::edit::EditCmd::SplitClip { clip_id: id, at_us }).unwrap();
            let mut split = vec![0.0; frames * CHANNELS];
            Mixer::new(cache.clone()).mix(&project, 0, &mut split);
            let most = whole.iter().zip(&split).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            assert!(most < 2e-3, "{voice} {how}: a split changed the sound by {most}");
        }
        std::fs::remove_dir_all(cache).unwrap();
    }

    /// A long clip played backwards with another pitch starts at once and holds only the sound around where it plays, not
    /// a copy of the whole clip, and sounds the same from any place. A steady tone has no pause its pieces could start
    /// over at.
    #[test]
    fn a_long_clip_backwards_with_another_pitch_holds_only_the_sound_around_where_it_plays() {
        let cache = std::env::temp_dir().join(format!("nuzky-audio-long-reverse-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let tone = |t: f64| (0.2 + t as f32 * 1e-3) * (t * std::f64::consts::TAU * 440.0).sin() as f32;
        let mut project = take_of(&cache, 100, tone);
        change(&mut project, 0, serde_json::json!({"reverse": true, "voiceEffect": {"kind": "higher"}}));
        let mut whole = vec![0.0; 100 * 48_000 * CHANNELS];
        let held = |mixer: &Mixer| mixer.racks[0].1.retimed.as_ref().unwrap().0.len();
        let mut mixer = Mixer::new(cache.clone());
        let mut most = 0;
        for (index, part) in whole.chunks_mut(1000 * CHANNELS).enumerate() {
            mixer.mix(&project, index as i64 * 1000, part);
            most = most.max(held(&mixer));
        }
        assert!(whole.iter().any(|s| s.abs() > 0.05), "silent");
        for at in [97, 61, 34, 5] {
            let mut part = vec![0.0; 48_000 * CHANNELS];
            let mut mixer = Mixer::new(cache.clone());
            mixer.mix(&project, at * 48_000, &mut part);
            most = most.max(held(&mixer));
            let from = at as usize * 48_000 * CHANNELS;
            assert!(part[..] == whole[from..from + part.len()], "started at {at} s it sounds different");
        }
        std::fs::remove_dir_all(cache).unwrap();
        assert!(most < 60 * 48_000, "{} s of the clip are held", most / 48_000);
    }

    /// A room rings on over the next clip and then falls silent, and holds nothing of what was cut away.
    #[test]
    fn a_room_rings_on_past_its_clip_without_what_was_cut_away() {
        let cache = std::env::temp_dir().join(format!("nuzky-audio-room-{}", crate::edit::new_id()));
        let ring = |cut_away: f32| {
            let cache = cache.join(cut_away.to_string());
            std::fs::create_dir_all(cache.join("pcm")).unwrap();
            let mut project = take(&cache, |t| if t < 0.6 { syllables(t) } else { cut_away * syllables(t) });
            cut(&mut project, 600_000, 2_000_000);
            change(&mut project, 0, serde_json::json!({"room": {"kind": "largeRoom"}}));
            let mut silent = project.tracks[0].clips[0].clone();
            (silent.id, silent.start_us, silent.duration_us) = ("next".into(), 600_000, 1_400_000);
            if let ClipContent::Media { volume, room, .. } = &mut silent.content {
                (*volume, *room) = (0.0, Default::default());
            }
            project.tracks[0].clips.push(silent);
            assert_eq!(project.duration_us(), 2_000_000);
            let mut out = vec![0.0; 96_000 * CHANNELS];
            Mixer::new(cache.clone()).mix(&project, 0, &mut out);
            out
        };
        let (clean, loud) = (ring(1.0), ring(3.0));
        let level = |of: &[f32], from: usize, to: usize| {
            (of[from * CHANNELS..to * CHANNELS].iter().map(|s| s * s).sum::<f32>() / ((to - from) * CHANNELS) as f32)
                .sqrt()
        };
        let (spoken, early, late) =
            (level(&clean, 0, 28_800), level(&clean, 30_000, 35_000), level(&clean, 53_000, 65_000));
        assert!(early > spoken * 0.03 && late < early * 0.3 && late > 0.0, "{spoken} then {early} then {late}");
        assert_eq!(level(&clean, 79_000, 96_000), 0.0, "it never ends");
        let gain = level(&loud, 0, 28_800) / spoken;
        let most = clean.iter().zip(&loud).map(|(a, b)| (a * gain - b).abs()).fold(0.0f32, f32::max);
        std::fs::remove_dir_all(cache).unwrap();
        assert!(most < 1e-3, "what was cut away is heard in the room: {most}");
    }

    /// Every effect leaves a voice as loud as it was, whispered or shouted, with its peaks held and its words in place.
    #[test]
    fn sound_effects_keep_loudness_peaks_and_time() {
        let cache = std::env::temp_dir().join(format!("nuzky-audio-loudness-{}", crate::edit::new_id()));
        let of = |name: &str| {
            std::fs::create_dir_all(cache.join(name).join("pcm")).unwrap();
            cache.join(name)
        };
        let mix = |name: &str, project: &Project| {
            let mut out = vec![0.0; 96_000 * CHANNELS];
            Mixer::new(cache.join(name)).mix(project, 0, &mut out);
            out
        };
        let lufs = |sound: &[f32]| level::integrated_lufs(&level::blocks_of(sound)).unwrap();
        let steps = |sound: &[f32]| -> Vec<f32> {
            sound.chunks(480 * CHANNELS).map(|c| c.iter().map(|s| s * s).sum::<f32>().sqrt()).collect()
        };
        for (name, level, tame) in [("whispered", 0.02f32, false), ("shouted", 3.0, true)] {
            let project = take(&of(name), |t| (level * syllables(t)).clamp(-1.0, 1.0));
            let before = mix(name, &project);
            let voices = ["higher", "lower", "robot", "telephone", "megaphone", "radio"].map(|k| ("voiceEffect", k));
            let rooms = ["echo", "smallRoom", "largeRoom", "hall"].map(|k| ("room", k));
            for (field, kind) in voices.into_iter().chain(rooms) {
                let mut changed = project.clone();
                change(&mut changed, 0, serde_json::json!({field: {"kind": kind}}));
                let after = mix(name, &changed);
                let moved = lufs(&after) - lufs(&before);
                let peak = after.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(peak <= db_to_gain(-1.0) * 1.0001, "{kind} peaks at {peak}");
                assert!(moved < 2.0 && (moved > -2.5 || tame), "{kind} at {level} moved by {moved:.1} LU");
                if field == "voiceEffect" {
                    let (a, b) = (steps(&before), steps(&after));
                    let like = |lag: i64| (20..180).map(|i| a[i as usize] * b[(i + lag) as usize]).sum::<f32>();
                    let lag = (-10..=10).max_by(|&x, &y| like(x).total_cmp(&like(y))).unwrap();
                    assert!(lag.abs() <= 1, "{kind} is {lag}0 ms late");
                }
            }
        }
        let mut noise = 1u32;
        let mut sparse = take(&of("word"), |t| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let room = (noise >> 16) as f32 / 65_536.0 - 0.5;
            let clap = if (0.256..0.258).contains(&t) { 0.9 } else { 0.0 };
            0.004 * room + clap + if (1.52..1.74).contains(&t) { syllables(t) } else { 0.0 }
        });
        let spoken = |sound: &[f32]| lufs(&sound[62_400 * CHANNELS..91_200 * CHANNELS]);
        let before = spoken(&mix("word", &sparse));
        change(&mut sparse, 0, serde_json::json!({"voiceEffect": {"kind": "radio"}}));
        let moved = spoken(&mix("word", &sparse)) - before;
        let mut hummed = take(&of("hum"), |t| {
            let hum = 0.3 * (std::f64::consts::TAU * 50.0 * t).sin() as f32;
            hum + if (1.52..1.74).contains(&t) { syllables(t) } else { 0.0 }
        });
        let raw = pcm_path(&cache.join("hum"), &hummed.assets[0]);
        std::fs::write(peaks_for(&raw), peaks(Pcm::open(&raw).unwrap().samples())).unwrap();
        let cleaned: Vec<f32> = (0..96_000)
            .map(|n| n as f64 / 48_000.0)
            .flat_map(|t| [if (1.52..1.74).contains(&t) { syllables(t) } else { 0.0 }; CHANNELS])
            .collect();
        let voice = crate::voice::path_for(&cache.join("hum"), &raw);
        std::fs::create_dir_all(voice.parent().unwrap()).unwrap();
        std::fs::write(voice, bytemuck::cast_slice(&cleaned)).unwrap();
        change(&mut hummed, 0, serde_json::json!({"cleanVoice": true}));
        let before = spoken(&mix("hum", &hummed));
        change(&mut hummed, 0, serde_json::json!({"voiceEffect": {"kind": "radio"}}));
        let without_hum = spoken(&mix("hum", &hummed)) - before;
        std::fs::remove_dir_all(cache).unwrap();
        assert!(without_hum.abs() < 3.0, "a word whose hum Clean voice took out moved by {without_hum:.1} LU");
        assert!(moved.abs() < 3.0, "a word in noise moved by {moved:.1} LU");
    }

    /// Ducking hears speech wherever the mix plays it: in every block of a sped-up clip, and before a clip's
    /// start or past its end where a transition plays its sound.
    #[test]
    fn ducking_hears_speech_sped_up_and_across_a_transition() {
        use crate::edit::EditCmd;
        let cache = std::env::temp_dir().join(format!("nuzky-audio-ducking-{}", crate::edit::new_id()));
        std::fs::create_dir_all(cache.join("pcm")).unwrap();
        let heard = |project: &Project, from: f64, to: f64| {
            let (from, to) = ((from * 48_000.0) as i64, (to * 48_000.0) as i64);
            Mixer::new(cache.clone()).ducking(project, from, to).into_iter().fold(0.0f32, f32::max)
        };
        let edit = |project: &mut Project, cmd: serde_json::Value| {
            project.apply(serde_json::from_value::<EditCmd>(cmd).unwrap()).unwrap();
        };
        // A 10 ms sound at 0.92 s of the file played at 2x, at 0.46 s: in a block a reading at the middle of each
        // timeline block would skip.
        let mut fast = take(&cache, |t| if (0.92..0.93).contains(&t) { 0.5 } else { 0.0 });
        let id = fast.tracks[0].clips[0].id.clone();
        edit(&mut fast, serde_json::json!({"type": "updateClip", "clipId": id, "speed": 2.0}));
        let fast_word = heard(&fast, 0.45, 0.47);
        // Speech at 0.8–0.95 s of the file, cut out at 0.6–1.0 s: a 0.6 s dissolve plays it anyway, the first
        // clip's sound going on to 0.9 s and the second's starting at 0.3 s, both silent where the clips are.
        let mut cut = take(&cache, |t| if (0.8..0.95).contains(&t) { 0.5 } else { 0.0 });
        self::cut(&mut cut, 600_000, 1_000_000);
        let id = cut.tracks[0].clips[1].id.clone();
        edit(
            &mut cut,
            serde_json::json!({"type": "setTransition", "clipId": id, "transition": {"kind": "dissolve", "durationUs": 600_000}}),
        );
        assert_eq!(transition_window(&cut.tracks[0].clips[1]), Some((300_000, 900_000)));
        let (early, late) = (heard(&cut, 0.42, 0.53), heard(&cut, 0.81, 0.89));
        std::fs::remove_dir_all(cache).unwrap();
        assert_eq!(fast_word, 1.0, "speech played at 2x goes unheard");
        assert_eq!((early, late), (1.0, 1.0), "speech in a transition goes unheard");
    }
}
