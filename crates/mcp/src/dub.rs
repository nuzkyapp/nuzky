//! Dubbing a timeline into another language on the user's ElevenLabs account: the speech goes there without the music, comes
//! back in the other language, and a copy of the timeline plays it in place of the original, with captions of what it says
//! where the original had captions. The original stays as it is. ElevenLabs charges as soon as it has the speech, so what
//! it was given is remembered: dubbing the same speech into the same language again picks up that dub.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, ensure};
use nuzky_elevenlabs::{Dub, DubStep, Dubbed, PRICES};
use nuzky_engine::Project;
use nuzky_engine::edit::{CopiedClip, EditCmd, new_id};
use nuzky_engine::export::ExportOptions;
use nuzky_engine::model::{Asset, AssetKind, Clip, ClipContent, Track, TrackKind};
use nuzky_engine::speech::{Word, is_heard};
use nuzky_session::is_voiceover;
use nuzky_session::jobs::check_cancel;
use nuzky_session::transcripts::{Record, Segment, TranscriptStore, VERSION};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::elevenlabs;
use crate::params::Captions;
use crate::read_aloud::{self, write_whole};

/// What Nuzky offers to dub into, of the languages ElevenLabs dubs (31 Dec 2026).
pub const LANGUAGES: [(&str, &str); 20] = [
    ("en", "English"),
    ("es", "Spanish"),
    ("pt", "Portuguese"),
    ("de", "German"),
    ("fr", "French"),
    ("it", "Italian"),
    ("pl", "Polish"),
    ("sk", "Slovak"),
    ("cs", "Czech"),
    ("uk", "Ukrainian"),
    ("nl", "Dutch"),
    ("sv", "Swedish"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("id", "Indonesian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("ru", "Russian"),
];
/// The model and alignment a transcript of a dub names: ElevenLabs gave the times of its sentences.
const MADE: &str = "elevenlabs-dub";
/// How many dubs are remembered.
const REMEMBERED: usize = 100;

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "DubRequest"))]
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// One of `LANGUAGES`.
    pub to: String,
    /// Whether every speaker keeps their own voice, rather than getting one of ElevenLabs'.
    pub same_voice: bool,
    /// The files of `DubPlan::unknown` in which somebody speaks, by id.
    #[serde(default)]
    pub also: Vec<String>,
}

/// What there is to dub on a timeline, shown before anything is sent.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DubPlan {
    /// The language of the speech, as its transcript has it; None before one is made.
    pub from: Option<String>,
    pub duration_us: i64,
    /// About what ElevenLabs charges for one language, in US dollars.
    pub price: f64,
    /// The languages to choose from, by code and name.
    pub languages: Vec<(String, String)>,
    /// The music that stays as it is and is not sent.
    pub music_stays: bool,
    /// Whether somebody speaks for certain, besides in the files of `unknown`.
    pub speaks: bool,
    /// The user's own sound files that may be a song or a voice, by id and name. They stay as they are unless the request
    /// names them.
    pub unknown: Vec<(String, String)>,
}

pub fn language_name(code: &str) -> Result<&'static str> {
    LANGUAGES.iter().find(|(c, _)| *c == code).map(|(_, name)| *name).with_context(|| {
        let known: Vec<&str> = LANGUAGES.iter().map(|(code, _)| *code).collect();
        format!("INVALID_LANGUAGE: dubs go into {}", known.join(", "))
    })
}

/// Whether a clip is heard at all, as speech, music or an effect.
fn sounds(project: &Project, track: &Track, clip: &Clip) -> bool {
    !track.muted
        && matches!(&clip.content, ClipContent::Media { volume, .. } if *volume > 0.0)
        && project.clip_asset(clip).is_some_and(nuzky_engine::audio::has_audio)
}

/// The heard files of a timeline by who speaks in them, by id. Sounds of the library are in neither: they stay.
#[derive(Default)]
struct Files {
    /// Videos, voiceovers and text read aloud.
    speech: HashSet<String>,
    /// Whether `speech` has more than files whose transcripts have no words.
    surely: bool,
    /// Sound files of the user's own on a track that keeps its place, with their names: a song lies there as well as a
    /// comment recorded elsewhere, and a song that is sung has words too, so only they know.
    unknown: Vec<(String, String)>,
}

impl Files {
    fn of(project: &Project, transcripts: &TranscriptStore) -> Self {
        let mut files = Self::default();
        let mut known: HashMap<&str, bool> = HashMap::new();
        let clips = project.tracks.iter().flat_map(|track| track.clips.iter().map(move |clip| (track, clip)));
        for (track, clip) in clips.filter(|(track, clip)| is_heard(project, track, clip)) {
            let Some(asset) = project.clip_asset(clip) else { continue };
            let silent = *known
                .entry(&asset.id)
                .or_insert_with(|| transcripts.get(asset).ok().flatten().is_some_and(|said| said.words.is_empty()));
            let sound = asset.kind == AssetKind::Audio;
            let told = asset.speech.is_some() || is_voiceover(Path::new(&asset.path));
            let file = (asset.id.clone(), asset.name.clone());
            if sound && silent {
                continue;
            } else if sound && !told && track.kind == TrackKind::Audio && track.keep_in_place {
                if !files.unknown.contains(&file) {
                    files.unknown.push(file);
                }
            } else {
                files.surely |= !silent;
                files.speech.insert(file.0);
            }
        }
        files.unknown.retain(|(id, _)| !files.speech.contains(id));
        files
    }
}

/// The speech of a timeline as it was when it was given to be dubbed. What else is heard is neither sent nor silenced,
/// also when it shares a track with the speech.
pub struct Speech<'a> {
    project: &'a Project,
    /// The files that are dubbed.
    files: HashSet<String>,
}

impl<'a> Speech<'a> {
    /// `project` has full paths.
    pub fn of(project: &'a Project, transcripts: &TranscriptStore, request: &Request) -> Result<Self> {
        let Files { speech: mut files, surely, unknown } = Files::of(project, transcripts);
        let also: Vec<String> = unknown.into_iter().map(|(id, _)| id).filter(|id| request.also.contains(id)).collect();
        ensure!(
            surely || !also.is_empty(),
            "NOTHING_TO_DUB: Dubbing needs a video or a voiceover where somebody speaks."
        );
        files.extend(also);
        // Before ElevenLabs charges for it: the captions of the speech become captions of the dub.
        if project.tracks.iter().any(Track::is_speech_captions) {
            crate::transcript::ensure_drawn(Some(&request.to))?;
        }
        Ok(Self { project, files })
    }

    fn dubs(files: &HashSet<String>, project: &Project, track: &Track, clip: &Clip) -> bool {
        is_heard(project, track, clip) && project.clip_asset(clip).is_some_and(|asset| files.contains(&asset.id))
    }

    /// The timeline with only the speech to hear.
    fn alone(&self) -> Project {
        let mut only = self.project.clone();
        for (track, was) in only.tracks.iter_mut().zip(&self.project.tracks) {
            for (clip, heard) in track.clips.iter_mut().zip(&was.clips) {
                if let ClipContent::Media { volume, .. } = &mut clip.content
                    && !Self::dubs(&self.files, self.project, was, heard)
                {
                    *volume = 0.0;
                }
            }
        }
        only
    }

    /// The language spoken, as its transcripts have it; None before there are any.
    pub fn language(&self, transcripts: &TranscriptStore) -> Option<String> {
        crate::transcript::heard_language(&self.alone(), transcripts).ok().flatten()
    }

    /// The files that are dubbed in `now`, when it still says the same at the same times, so that a dub of the speech
    /// fits it.
    fn still_in(&self, now: &Project, transcripts: &TranscriptStore) -> Option<HashSet<String>> {
        let mut files = Files::of(now, transcripts).speech;
        files.extend(self.files.iter().cloned());
        let times = |project: &Project, files: &HashSet<String>| {
            let clips = project.tracks.iter().flat_map(|track| track.clips.iter().map(move |clip| (track, clip)));
            let mut times: Vec<_> = clips
                .filter(|(track, clip)| Self::dubs(files, project, track, clip))
                .filter_map(|(_, clip)| match &clip.content {
                    ClipContent::Media { asset_id, source_in_us, speed, reverse, ramp, .. } => {
                        let source = (asset_id.clone(), *source_in_us, *speed, *reverse, ramp.clone());
                        Some((clip.start_us, clip.duration_us, source))
                    }
                    _ => None,
                })
                .collect();
            times.sort_by(|a, b| (a.0, a.1, &a.2.0, a.2.1).cmp(&(b.0, b.1, &b.2.0, b.2.1)));
            times
        };
        (times(self.project, &self.files) == times(now, &files)).then_some(files)
    }
}

/// What dubbing the open timeline of `project` takes, or why there is nothing to dub.
pub fn plan(project: &Project, transcripts: &TranscriptStore) -> Result<DubPlan> {
    let Files { speech, surely, unknown } = Files::of(project, transcripts);
    ensure!(
        surely || !unknown.is_empty(),
        "NOTHING_TO_DUB: Dubbing needs a video or a voiceover where somebody speaks."
    );
    let maybe = |id: &str| unknown.iter().any(|(file, _)| file == id);
    let stays = |track: &Track, clip: &Clip| {
        let known = |asset: &Asset| maybe(&asset.id) || Speech::dubs(&speech, project, track, clip);
        sounds(project, track, clip) && !project.clip_asset(clip).is_some_and(known)
    };
    let music_stays = project.tracks.iter().any(|track| track.clips.iter().any(|clip| stays(track, clip)));
    // With nothing else to dub, the one file only the user knows of is what there is.
    let from = match &unknown[..] {
        _ if surely => Speech { project, files: speech.clone() }.language(transcripts),
        [(only, _)] => Speech { project, files: HashSet::from([only.clone()]) }.language(transcripts),
        _ => None,
    };
    let duration_us = project.duration_us();
    Ok(DubPlan {
        from,
        duration_us,
        price: duration_us as f64 / 60e6 * PRICES.dub_minute,
        languages: LANGUAGES.iter().map(|(code, name)| ((*code).into(), (*name).into())).collect(),
        music_stays,
        speaks: surely,
        unknown,
    })
}

fn remembered_at() -> PathBuf {
    nuzky_session::store::data_dir().join("dubs.json")
}

/// The dubbing projects ElevenLabs was paid for, by what it was given.
fn remembered() -> BTreeMap<String, String> {
    std::fs::read(remembered_at()).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn remember(key: &str, project: Option<&str>) -> Result<()> {
    let mut dubs = remembered();
    match project {
        Some(project) => {
            while dubs.len() >= REMEMBERED {
                dubs.pop_first();
            }
            dubs.insert(key.into(), project.into());
        }
        None => drop(dubs.remove(key)),
    }
    write_whole(&remembered_at(), &serde_json::to_vec(&dubs)?)
}

/// Has the speech dubbed. `progress` hears how far it is, and in words.
pub fn make(
    speech: &Speech,
    from: Option<&str>,
    request: &Request,
    cache: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32, &str),
) -> Result<Dubbed> {
    let name = language_name(&request.to)?;
    ensure!(from != Some(&*request.to), "SAME_LANGUAGE: This video already speaks {name}.");
    let labs = elevenlabs::labs();
    ensure!(elevenlabs::connected(), "ELEVENLABS_NOT_CONNECTED: Dubbing needs your ElevenLabs API key.");
    let folder = cache.join("dubs");
    std::fs::create_dir_all(&folder).with_context(|| format!("Creating {}", folder.display()))?;
    let sound = folder.join(format!("speech-{}.flac", new_id()));
    let preparing = "Preparing the speech";
    progress(0.0, preparing);
    let options = ExportOptions { audio_only: true, ..ExportOptions::default() };
    let done = nuzky_engine::export::export(&speech.alone(), cache, &sound, &options, cancel, |p| {
        progress(p.fraction * 0.1, preparing);
    })
    .and_then(|_| {
        let hash = Sha256::digest(std::fs::read(&sound).context("Reading the speech")?);
        let hash: String = hash.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
        let key = format!("{hash}-{}-{}", request.to, if request.same_voice { "same" } else { "other" });
        let dubbing = format!("Dubbing into {name}");
        let mut kept = Ok(());
        let mut step = |step: DubStep| match step {
            DubStep::Sending(percent) => progress(0.1 + f32::from(percent) * 0.001, "Sending the speech"),
            DubStep::Sent(project) => kept = remember(&key, Some(&project)),
            DubStep::Listening => progress(0.0, "ElevenLabs is listening"),
            DubStep::Dubbing => progress(0.0, &dubbing),
        };
        let into = folder.join(format!("dub-{}.flac", new_id()));
        let mut earlier = None;
        if let Some(project) = remembered().get(&key).cloned() {
            match labs.dubbed(&project, &into, cancel, &mut step) {
                // The account is another one by now, or the dub was deleted there, so it is sent anew.
                Err(error) if error.to_string().starts_with("DUB_GONE") => remember(&key, None)?,
                done => earlier = Some(done),
            }
        }
        let dubbed = earlier.unwrap_or_else(|| {
            let dub = Dub { sound: &sound, from, to: &request.to, same_voice: request.same_voice };
            labs.dub(&dub, &into, cancel, &mut step)
        });
        kept.inspect_err(|error| log::warn!("The dub is not remembered: {error:#}")).ok();
        // One that failed there fails again; the next try starts anew.
        let gone = |error: &anyhow::Error| ["DUB_FAILED", "DUB_GONE"].iter().any(|c| error.to_string().starts_with(c));
        dubbed.inspect_err(|error| {
            if gone(error) {
                remember(&key, None).ok();
            }
        })
    });
    std::fs::remove_file(&sound).ok();
    done
}

/// Keeps the dub among the project's recordings, with its subtitles as its transcript, so captions need no recognition.
pub fn keep(dubbed: &Dubbed, request: &Request, transcripts: &TranscriptStore) -> Result<Asset> {
    let folder = nuzky_session::store::data_dir().join("recordings");
    std::fs::create_dir_all(&folder).with_context(|| format!("Creating {}", folder.display()))?;
    let path = folder.join(format!("voiceover-{}.flac", new_id()));
    let kept = (|| {
        std::fs::copy(&dubbed.sound, &path)
            .with_context(|| format!("Writing {}. Free some disk space and try again", path.display()))?;
        let mut asset = nuzky_engine::media::probe(&path, new_id()).context("Reading the dub")?;
        ensure!(asset.kind == AssetKind::Audio, "DUB_FAILED: ElevenLabs sent a dub Nuzky can't play");
        asset.name = format!("{} dub", language_name(&request.to)?);
        let segments = dubbed.subtitles.as_deref().map(cues).unwrap_or_default();
        if !segments.is_empty() {
            let record = Record {
                version: VERSION,
                fingerprint: transcripts.fingerprint(&asset)?,
                duration_us: asset.duration_us,
                model: MADE.into(),
                language: request.to.clone(),
                words: segments.iter().flat_map(words).filter(|w| w.end_us <= asset.duration_us).collect(),
                segments,
                alignment: Some(MADE.into()),
                heard: None,
                unwritten: Vec::new(),
            };
            transcripts.put(&asset, &record)?;
        }
        Ok(asset)
    })();
    std::fs::remove_file(&dubbed.sound).ok();
    kept.inspect_err(|_: &anyhow::Error| drop(std::fs::remove_file(&path)))
}

/// The edits that copy the open timeline, silence what was dubbed on the copy and play the dub there, and open the
/// original again; and the name of the copy. Captions of the speech on the copy become captions of the dub, and
/// translations of them are hidden there. `media` is the project with full paths. A dub that no longer fits, as the speech
/// was cut since, goes nowhere.
pub fn edits(
    speech: &Speech,
    (project, media): (&Project, &Project),
    asset: &Asset,
    request: &Request,
    stores: (&TranscriptStore, &Path),
    cancel: &AtomicBool,
) -> Result<(Vec<EditCmd>, String)> {
    let files = speech.still_in(media, stores.0).context(
        "DUB_OUTDATED: The speech changed meanwhile, so the dub no longer fits. Undo that and dub again to get it without paying twice, or dub it as it is now.",
    )?;
    let original = project.open_timeline().0.to_owned();
    let name = free_name(project, language_name(&request.to)?);
    let mut after = project.clone();
    let mut commands = Vec::new();
    let mut apply = |after: &mut Project, command: EditCmd| -> Result<()> {
        after.apply(command.clone())?;
        commands.push(command);
        Ok(())
    };
    let (timeline_id, copy) = (original.clone(), Some(name.clone()));
    // Tracks keep their ids on the copy; its clips get new ones each time this is applied, so nothing below names them.
    apply(&mut after, EditCmd::DuplicateTimeline { timeline_id, name: copy, width: None, height: None })?;
    let track = |track_id: String, muted, hidden| EditCmd::UpdateTrack {
        track_id,
        muted,
        hidden,
        keep_in_place: None,
        locked: None,
    };
    // A track with speech falls silent; a song or an effect that shares it plays on from a track of its own.
    let dubs = |on: &Track, clip: &Clip| Speech::dubs(&files, media, on, clip);
    let mut stay = Vec::new();
    for on in media.tracks.iter().filter(|on| on.clips.iter().any(|clip| dubs(on, clip))) {
        let others =
            on.clips.iter().filter(|clip| on.kind == TrackKind::Audio && sounds(media, on, clip) && !dubs(on, clip));
        stay.extend(others.map(|clip| CopiedClip {
            clip: clip.clone(),
            track_id: format!("beside-{}", on.id),
            track_kind: TrackKind::Audio,
            keep_in_place: on.keep_in_place,
        }));
        apply(&mut after, track(on.id.clone(), Some(true), None))?;
    }
    if let Some(at_us) = stay.iter().map(|copied| copied.clip.start_us).min() {
        apply(&mut after, EditCmd::PasteClips { clips: stay, at_us, unit: None })?;
    }
    let translated: Vec<String> =
        after.tracks.iter().filter(|t| t.is_captions() && t.translation.is_some()).map(|t| t.id.clone()).collect();
    for id in translated {
        apply(&mut after, track(id, None, Some(true)))?;
    }
    let length = after.duration_us();
    apply(&mut after, EditCmd::AddAssets { assets: vec![asset.clone()] })?;
    // Pasted rather than added, so it is cut with the picture instead of keeping its place as music does.
    let mut trial = after.clone();
    let start_us = Some(0);
    trial.apply(EditCmd::AddClip { asset_id: asset.id.clone(), start_us, track_id: None })?;
    let mut clip = read_aloud::clip_of(&trial, asset).context("The dub has no clip")?.clone();
    clip.duration_us = clip.duration_us.min(length);
    let clip = CopiedClip { clip, track_id: "dub".into(), track_kind: TrackKind::Audio, keep_in_place: false };
    apply(&mut after, EditCmd::PasteClips { clips: vec![clip], at_us: 0, unit: None })?;
    if after.tracks.iter().any(Track::is_speech_captions) {
        let clip = read_aloud::clip_of(&after, asset).context("The dub has no clip")?.id.clone();
        let mut full = after.clone();
        for asset in &mut full.assets {
            if let Some(known) = media.asset(&asset.id) {
                asset.path.clone_from(&known.path);
            }
        }
        let (said, shown) = read_aloud::said_by(&full, &clip, stores.0)?;
        if !said.words.is_empty() {
            let args = Captions::over(vec![clip]);
            let stopped = || cancel.load(std::sync::atomic::Ordering::Relaxed);
            let edit = crate::tools::captions_of(&args, &after, &full, (&said, &shown), None, stores.1, &stopped)?.0;
            apply(&mut after, edit)?;
        }
    }
    apply(&mut after, EditCmd::OpenTimeline { timeline_id: original })?;
    check_cancel(cancel)?;
    Ok((commands, name))
}

/// The id of the timeline called `name`, which `edits` gave to no other.
pub fn timeline_called(project: &Project, name: &str) -> Option<String> {
    project.timelines.iter().find(|t| t.name == name).map(|t| t.id.clone())
}

fn free_name(project: &Project, name: &str) -> String {
    let taken: Vec<String> = project.timelines.iter().map(|t| t.name.clone()).collect();
    let mut names = std::iter::once(name.to_owned()).chain((2..).map(|n| format!("{name} {n}")));
    names.find(|name| !taken.contains(name)).unwrap_or_else(|| name.to_owned())
}

/// The cues of WebVTT subtitles.
fn cues(vtt: &str) -> Vec<Segment> {
    let us = |time: &str| -> Option<i64> {
        let mut seconds = 0.0;
        for part in time.trim().split(':') {
            seconds = seconds * 60.0 + part.replace(',', ".").parse::<f64>().ok()?;
        }
        Some((seconds * 1e6).round() as i64)
    };
    let vtt = vtt.replace("\r\n", "\n");
    let cue = |block: &str| {
        let (before, after) = block.split_once("-->")?;
        let (times, text) = after.split_once('\n')?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let (start_us, end_us) = (us(before.lines().last()?)?, us(times.split_whitespace().next()?)?);
        (!text.is_empty() && start_us < end_us).then_some(Segment { start_us, end_us, text })
    };
    vtt.split("\n\n").filter_map(cue).collect()
}

/// The words of a cue, which share its time by their length.
fn words(cue: &Segment) -> Vec<Word> {
    let letters = |word: &str| word.chars().count() as i64 + 1;
    let total: i64 = cue.text.split(' ').map(letters).sum();
    let at = |said: i64| cue.start_us + (cue.end_us - cue.start_us) * said / total.max(1);
    let mut said = 0;
    let word = |text: &str| {
        let start_us = at(said);
        said += letters(text);
        Word { start_us, end_us: at(said), text: text.to_owned(), probability: 1.0 }
    };
    cue.text.split(' ').map(word).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitles_of_a_dub_become_words_in_their_time() {
        let vtt = "WEBVTT\r\n\r\n1\r\n00:00:01.000 --> 00:00:03.000 align:start\r\nWe looked\r\nall week.\r\n\r\n00:04.500 --> 00:05.000\r\nYes.\r\n";
        let cues = cues(vtt);
        let said: Vec<(i64, i64, &str)> = cues.iter().map(|c| (c.start_us, c.end_us, &*c.text)).collect();
        assert_eq!(said, [(1_000_000, 3_000_000, "We looked all week."), (4_500_000, 5_000_000, "Yes.")]);
        let words = words(&cues[0]);
        assert_eq!(words.iter().map(|w| &*w.text).collect::<Vec<_>>(), ["We", "looked", "all", "week."]);
        assert_eq!((words[0].start_us, words[3].end_us), (1_000_000, 3_000_000));
        assert!(words.windows(2).all(|pair| pair[0].end_us == pair[1].start_us));
    }

    #[test]
    fn a_song_that_shares_a_track_with_a_comment_is_neither_sent_nor_silenced() {
        let folder = std::env::temp_dir().join(format!("nuzky-dub-{}", new_id()));
        let transcripts = TranscriptStore::at(folder.clone()).unwrap();
        let sound = |id: &str, seconds: i64| -> Asset {
            serde_json::from_value(serde_json::json!({"id": id, "name": id, "path": format!("/nowhere/{id}.m4a"),
                "kind": "audio", "durationUs": seconds * 1_000_000, "width": 0, "height": 0, "fps": 0.0, "hasAudio": true}))
            .unwrap()
        };
        let mut project = Project::new("Song and comment");
        project.apply(EditCmd::AddAssets { assets: vec![sound("song", 10), sound("comment", 5)] }).unwrap();
        for (id, start_us) in [("song", 0), ("comment", 12_000_000)] {
            project.apply(EditCmd::AddClip { asset_id: id.into(), start_us: Some(start_us), track_id: None }).unwrap();
        }
        assert_eq!(project.tracks.iter().filter(|track| track.kind == TrackKind::Audio).count(), 1);
        let heard = |project: &Project| -> Vec<(String, i64)> {
            let clips = project.tracks.iter().flat_map(|track| track.clips.iter().map(move |clip| (track, clip)));
            let heard = clips.filter(|(track, clip)| sounds(project, track, clip));
            let mut heard: Vec<_> =
                heard.map(|(_, clip)| (project.clip_asset(clip).unwrap().id.clone(), clip.start_us)).collect();
            heard.sort();
            heard
        };
        let names: Vec<String> = plan(&project, &transcripts).unwrap().unknown.into_iter().map(|(id, _)| id).collect();
        assert_eq!(names, ["song", "comment"]);
        let request = Request { to: "en".into(), same_voice: true, also: vec!["comment".into()] };
        let speech = Speech::of(&project, &transcripts, &request).unwrap();
        assert_eq!(heard(&speech.alone()), [("comment".into(), 12_000_000)]);

        let dub = sound("dub", 17);
        let stores = (&transcripts, folder.as_path());
        let go = AtomicBool::new(false);
        let (edits, name) = edits(&speech, (&project, &project), &dub, &request, stores, &go).unwrap();
        let mut after = project.clone();
        edits.into_iter().for_each(|edit| drop(after.apply(edit).unwrap()));
        assert_eq!(heard(&after), heard(&project));
        after.apply(EditCmd::OpenTimeline { timeline_id: timeline_called(&after, &name).unwrap() }).unwrap();
        assert_eq!(heard(&after), [("dub".into(), 0), ("song".into(), 0)]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
