//! A commentary read aloud from text (`nuzky_vision::speak`): the sound made once and kept, its file among the
//! project's recordings with the text and the voice, the times of its words as its transcript, and the edits that put
//! it on the timeline or in the place of the speech it was before, captions included.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::Project;
use nuzky_engine::edit::{EditCmd, TimeRange, new_id};
use nuzky_engine::model::{Asset, AssetKind, Clip, ClipContent, MAX_SCRIPT_CHARS, Speech, Track, TrackKind};
use nuzky_engine::speech::Word;
use nuzky_session::jobs::check_cancel;
use nuzky_session::transcripts::{Record, Segment, TranscriptStore, VERSION};
use nuzky_session::{ProjectSession, SessionState};
use nuzky_vision::speak::{self, SpokenWord, VOICES, Voice};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::params::Captions;
use crate::transcript::Derived;

/// The transcript's `model` and `alignment` of speech Nuzky made: nothing recognised it, the voice gave its times.
const MADE: &str = "read-aloud";
const NAME_CHARS: usize = 32;

/// Where the speech goes.
#[derive(Clone, Debug)]
pub enum Place {
    At(i64),
    /// In the place of the clip with this id, which plays text read aloud before.
    Instead(String),
}

/// The voice `id`, or an error that lists the voices there are.
pub fn voice(id: &str) -> Result<&'static Voice> {
    speak::voice(id).with_context(|| {
        let known: Vec<String> = VOICES.iter().map(|v| format!("{} ({})", v.id, v.speaks)).collect();
        format!("UNKNOWN_VOICE: there is no voice {id}. The voices are {}.", known.join(", "))
    })
}

/// The text a voice reads: something in English, and no more than a voiceover script may hold.
pub fn check_text(text: &str) -> Result<&str> {
    let text = text.trim();
    ensure!(!text.is_empty(), "NOTHING_TO_SAY: Write what the voice should say.");
    ensure!(
        text.chars().count() <= MAX_SCRIPT_CHARS,
        "TEXT_TOO_LONG: A voice reads at most {MAX_SCRIPT_CHARS} characters at once."
    );
    if let Some(why) = no_voice_for(text) {
        bail!("LANGUAGE_NOT_SPOKEN: {why}");
    }
    Ok(text)
}

/// Why no voice may read the text: it is in a language none speaks, and read as if it were English it would be gibberish.
pub fn no_voice_for(text: &str) -> Option<String> {
    speak::unspoken(text).map(|language| match language {
        "" => "This text does not look English, and the voices speak only English.".to_owned(),
        language => format!("There is no {language} voice yet. The voices speak only English."),
    })
}

/// The sound of a text with a voice, in the cache.
pub struct Made {
    pub path: PathBuf,
    words: Vec<Said>,
}

#[derive(Serialize, Deserialize)]
struct Said {
    text: String,
    start_us: i64,
    end_us: i64,
}

impl From<SpokenWord> for Said {
    fn from(word: SpokenWord) -> Self {
        Self { text: word.text, start_us: word.start_us, end_us: word.end_us }
    }
}

/// Reads `text` aloud with `voice`, whose models are there, or answers what was made of them before: listening to a
/// text and then adding it gives the same sound.
pub fn make(
    text: &str,
    voice: &Voice,
    cache: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(f32),
) -> Result<Made> {
    let text = check_text(text)?;
    let folder = cache.join("speech");
    let models: String = voice.models().iter().map(|model| model.sha256).collect();
    let key = Sha256::digest(format!("{}\n{models}\n{text}", speak::VERSION));
    let key: String = key.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
    let (path, times) = (folder.join(format!("{key}.wav")), folder.join(format!("{key}.json")));
    // The words are written last, so with them the sound is whole.
    let words = || serde_json::from_slice(&std::fs::read(&times).ok()?).ok();
    if path.is_file()
        && let Some(words) = words()
    {
        return Ok(Made { path, words });
    }
    let spoken = speak::speak(text, voice, &nuzky_analysis::models_dir(), &folder, cancel, progress)?;
    check_cancel(cancel)?;
    let words: Vec<Said> = spoken.words.into_iter().map(Said::from).collect();
    let mut sound = nuzky_engine::audio::wav_header(spoken.rate, spoken.samples.len() as u64).to_vec();
    sound.extend(spoken.samples.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
    write_whole(&path, &sound)?;
    write_whole(&times, &serde_json::to_vec(&words)?)?;
    Ok(Made { path, words })
}

/// The sound `make` made under the name `sound`, for listening to it.
pub fn made(sound: &str, cache: &Path) -> Result<PathBuf> {
    ensure!(sound.bytes().all(|b| b.is_ascii_hexdigit()), "INVALID_ARGUMENTS: {sound} is not a sound");
    let path = cache.join("speech").join(format!("{sound}.wav"));
    ensure!(path.is_file(), "SOUND_UNAVAILABLE: this speech was cleared; read it aloud again");
    Ok(path)
}

/// Writes a file under another name first, so nobody reads half of it.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let part = path.with_extension(format!("{}.part", new_id()));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path)).with_context(|| {
        let _ = std::fs::remove_file(&part);
        format!("Writing {}. Free some disk space and try again", path.display())
    })
}

/// Keeps what was `made` from `text` as a file of the project's own beside the recorded voiceovers, and stores when its
/// words are said, so captions and the transcript have them without recognising anything.
pub fn keep(made: &Made, text: &str, voice: &Voice, transcripts: &TranscriptStore) -> Result<Asset> {
    let text = check_text(text)?;
    let folder = nuzky_session::store::data_dir().join("recordings");
    std::fs::create_dir_all(&folder).with_context(|| format!("Creating {}", folder.display()))?;
    let path = folder.join(format!("voiceover-{}.wav", new_id()));
    std::fs::copy(&made.path, &path)
        .with_context(|| format!("Writing {}. Free some disk space and try again", path.display()))?;
    let asset = describe(&path, text, voice).and_then(|asset| {
        transcripts.put(&asset, &record(made, &asset, voice, transcripts)?)?;
        Ok(asset)
    });
    asset.inspect_err(|_| drop(std::fs::remove_file(&path)))
}

fn describe(path: &Path, text: &str, voice: &Voice) -> Result<Asset> {
    let mut asset = nuzky_engine::media::probe(path, new_id()).context("Reading the speech")?;
    ensure!(asset.kind == AssetKind::Audio, "Reading the speech: it is not a sound");
    asset.name = name(text);
    asset.speech = Some(Speech { text: text.to_owned(), voice: voice.id.to_owned() });
    Ok(asset)
}

/// The first words of the text, as a clip on the timeline shows them.
fn name(text: &str) -> String {
    let mut name = String::new();
    for word in text.split_whitespace() {
        if !name.is_empty() && name.chars().count() + word.chars().count() >= NAME_CHARS {
            return name + "…";
        }
        name += if name.is_empty() { "" } else { " " };
        name.extend(word.chars().take(NAME_CHARS));
    }
    name
}

fn record(made: &Made, asset: &Asset, voice: &Voice, transcripts: &TranscriptStore) -> Result<Record> {
    let end = |us: i64| us.min(asset.duration_us);
    let words: Vec<Word> = made
        .words
        .iter()
        .map(|w| Word { start_us: end(w.start_us), end_us: end(w.end_us), text: w.text.clone(), probability: 1.0 })
        .collect();
    let segments = words
        .split_inclusive(|word| word.text.ends_with(['.', '!', '?', '…']))
        .filter_map(|said| {
            let text = said.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            Some(Segment { start_us: said.first()?.start_us, end_us: said.last()?.end_us, text })
        })
        .collect();
    Ok(Record {
        version: VERSION,
        fingerprint: transcripts.fingerprint(asset)?,
        duration_us: asset.duration_us,
        model: MADE.into(),
        language: voice.language.into(),
        words,
        segments,
        alignment: Some(MADE.into()),
    })
}

/// The clip `id` with its track, when it plays text read aloud, and what it says.
pub fn spoken<'a>(project: &'a Project, id: &str) -> Option<(&'a Track, &'a Clip, &'a Speech)> {
    project.tracks.iter().find_map(|track| {
        let clip = track.clips.iter().find(|clip| clip.id == id)?;
        let ClipContent::Media { asset_id, .. } = &clip.content else { return None };
        Some((track, clip, project.asset(asset_id)?.speech.as_ref()?))
    })
}

/// The clip that plays `asset`.
pub fn clip_of<'a>(project: &'a Project, asset: &Asset) -> Option<&'a Clip> {
    let mut clips = project.tracks.iter().flat_map(|t| &t.clips);
    clips.find(|c| matches!(&c.content, ClipContent::Media { asset_id, .. } if *asset_id == asset.id))
}

/// The edits that put `asset`, made by `keep`, on the timeline of `project`. With `captions`,
/// and wherever the speech it replaces had them, its words become captions in the look the others have. `media` is the
/// project with full paths.
pub fn plan(
    project: &Project,
    media: &Project,
    asset: &Asset,
    place: &Place,
    captions: bool,
    stores: (&TranscriptStore, &Path),
    cancel: &AtomicBool,
) -> Result<Vec<EditCmd>> {
    let add = match place {
        Place::At(start_us) => vec![
            EditCmd::AddAssets { assets: vec![asset.clone()] },
            EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some((*start_us).max(0)), track_id: None },
        ],
        Place::Instead(clip_id) => {
            ensure!(
                spoken(project, clip_id).is_some(),
                "NOT_READ_ALOUD: The clip {clip_id} is gone or was not read aloud from text."
            );
            vec![EditCmd::ReplaceSpeech { clip_id: clip_id.clone(), asset: asset.clone() }]
        }
    };
    let mut after = project.clone();
    for command in &add {
        after.apply(command.clone())?;
    }
    let clip = clip_of(&after, asset).context("The speech has no clip")?;
    let (clip_id, end) = (clip.id.clone(), clip.end_us());
    let mut after_media = after.clone();
    for asset in &mut after_media.assets {
        if let Some(known) = media.asset(&asset.id) {
            asset.path.clone_from(&known.path);
        }
    }
    let old: Vec<(i64, String)> = match place {
        Place::At(_) => Vec::new(),
        Place::Instead(_) => old_captions(project, &after, &clip_id),
    };
    if !captions && old.is_empty() {
        return Ok(add);
    }
    let mut commands = add;
    // Captions past the end of the picture would make the video longer, all black.
    let span = TimeRange { start_us: clip.start_us, end_us: picture_end(project).map_or(end, |last| last.min(end)) };
    let scope = if captions { vec![span] } else { free_of_others(project, span, &old) };
    let said = said_by(&after_media, &clip_id, stores.0)?;
    let captioned = |range: &TimeRange| said.words.iter().any(|w| (range.start_us..range.end_us).contains(&w.start_us));
    if scope.iter().any(captioned) {
        // Its captions that start outside of it, as after it was moved, make way for the new ones too.
        let outside = old.iter().map(|(start, _)| TimeRange { start_us: *start, end_us: start + 1 });
        let outside = outside.filter(|r| !scope.iter().any(|s| (s.start_us..s.end_us).contains(&r.start_us)));
        let mut replaced: Vec<TimeRange> = outside.chain(scope.iter().cloned()).collect();
        replaced.sort_by_key(|r| r.start_us);
        let stopped = || cancel.load(std::sync::atomic::Ordering::Relaxed);
        let args = Captions::over(vec![clip_id]);
        let cache = stores.1;
        let (mut edit, _) =
            crate::tools::captions_of(&args, &after, &after_media, &said, Some(&replaced), cache, &stopped)?;
        crate::transcript::keep_clear(&mut edit, &after_media, false, cancel);
        commands.push(edit);
    } else if !old.is_empty() {
        commands.push(EditCmd::DeleteClips { clip_ids: old.into_iter().map(|(_, id)| id).collect() });
    }
    check_cancel(cancel)?;
    Ok(commands)
}

/// Where the picture and its titles end, without the captions; none on a timeline of sound alone.
fn picture_end(project: &Project) -> Option<i64> {
    let shown = project.tracks.iter().filter(|t| t.kind != TrackKind::Audio && !t.is_captions());
    shown.flat_map(|t| &t.clips).map(Clip::end_us).max()
}

/// The parts of `span` no caption is over but those in `own`.
fn free_of_others(project: &Project, span: TimeRange, own: &[(i64, String)]) -> Vec<TimeRange> {
    let captions = project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    let mut others: Vec<&Clip> = captions.filter(|c| !own.iter().any(|(_, id)| *id == c.id)).collect();
    others.sort_by_key(|c| c.start_us);
    let mut free = Vec::new();
    let mut from = span.start_us;
    for other in others {
        if other.start_us > from {
            free.push(TimeRange { start_us: from, end_us: other.start_us.min(span.end_us) });
        }
        from = from.max(other.end_us());
    }
    free.push(TimeRange { start_us: from, end_us: span.end_us });
    free.retain(|r| r.start_us < r.end_us);
    free
}

/// The words the clip `id` says, muted or not.
fn said_by(media: &Project, id: &str, transcripts: &TranscriptStore) -> Result<Derived> {
    let mut heard = media.clone();
    for track in &mut heard.tracks {
        let Some(clip) = track.clips.iter_mut().find(|c| c.id == id) else { continue };
        track.muted = false;
        if let ClipContent::Media { volume, .. } = &mut clip.content {
            *volume = 1.0;
        }
    }
    let mut said = crate::transcript::derive(&heard, transcripts)?;
    said.words.retain(|word| word.clip_id == id);
    Ok(said)
}

/// What agents and the command line hear of speech on the timeline: its clip, how long it is and when its words are said.
pub fn answer(project: &Project, asset: &Asset, transcripts: &TranscriptStore) -> Result<Value> {
    let clip = clip_of(project, asset).context("The speech has no clip")?;
    let track = project.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == clip.id));
    let words = transcripts.get(asset)?.map_or(0, |record| record.words.len());
    let captions = caption_ids(project, clip.start_us, clip.end_us()).len();
    let over = |c: &&Clip| c.id != clip.id && c.start_us < clip.end_us() && clip.start_us < c.end_us();
    let clips = project.tracks.iter().flat_map(|t| &t.clips).filter(over);
    let talks_over: Vec<&str> = clips.map(|c| c.id.as_str()).filter(|id| spoken(project, id).is_some()).collect();
    Ok(json!({
        "clip_id": clip.id, "track_id": track.map(|t| &t.id), "asset_id": asset.id,
        "start_us": clip.start_us, "end_us": clip.end_us(), "words": words, "captions": captions,
        "talks_over": talks_over,
        "past_the_picture_us": picture_end(project).map_or(0, |last| (clip.end_us() - last).max(0)),
    }))
}

/// Every voice, for a list to choose from.
pub fn list() -> Value {
    let models = nuzky_analysis::models_dir();
    let voices = VOICES.iter().map(|voice| {
        let missing = nuzky_vision::models::missing(&voice.models(), &models);
        json!({
            "id": voice.id, "name": voice.name, "language": voice.language, "speaks": voice.speaks,
            "downloaded": missing.is_empty(),
            "download_mb": missing.iter().map(|m| m.size).sum::<u64>().div_ceil(1_000_000),
        })
    });
    voices.collect()
}

/// Plans and applies an edit on the project as it is now, again when it changed in between.
pub fn with_newest<T>(session: &ProjectSession, mut edit: impl FnMut(&SessionState) -> Result<T>) -> Result<T> {
    let mut tries = 0;
    loop {
        tries += 1;
        match edit(&session.state()?) {
            Err(error) if tries < 5 && format!("{error:#}").contains("STALE_REVISION") => {}
            done => return done,
        }
    }
}

/// How far from the speech, and then from each of its captions found, the others are looked for: moving, trimming or
/// speeding up a sound leaves its captions where they were.
const AROUND_US: i64 = 1_000_000;

/// Whether captions there say what the clip `id`, read aloud, says, so reading it again changes them too.
pub fn captioned(project: &Project, id: &str) -> bool {
    spoken(project, id).is_some_and(|(_, clip, speech)| !captions_saying(project, &[clip], &speech.text).is_empty())
}

/// The captions of what the speech `clip_id` and its pieces said before, with where they start.
fn old_captions(before: &Project, after: &Project, clip_id: &str) -> Vec<(i64, String)> {
    let Some((track, clip, speech)) = spoken(before, clip_id) else { return Vec::new() };
    let gone = |id: &str| !after.tracks.iter().flat_map(|t| &t.clips).any(|c| c.id == id);
    let pieces: Vec<&Clip> = track.clips.iter().filter(|c| c.id == clip.id || gone(&c.id)).collect();
    captions_saying(before, &pieces, &speech.text)
}

/// The captions that read `text`, whatever became of `clips`, which say it, since they were made: from those around the
/// clips on to those around every one found, until there are no more.
fn captions_saying(project: &Project, clips: &[&Clip], text: &str) -> Vec<(i64, String)> {
    let tracks = project.tracks.iter().filter(|t| t.is_speech_captions());
    let mut captions: Vec<&Clip> = tracks.flat_map(|t| &t.clips).collect();
    captions.sort_by_key(|c| c.start_us);
    let said = plain(text);
    let mut around: Vec<(i64, i64)> = clips.iter().map(|clip| (clip.start_us, clip.end_us())).collect();
    let mut found: Vec<&Clip> = Vec::new();
    loop {
        let near = |caption: &&Clip| {
            let (start, end) = (caption.start_us, caption.end_us());
            around.iter().any(|(from, to)| start < to + AROUND_US && from - AROUND_US < end)
        };
        let more = reading(&captions.iter().copied().filter(near).collect::<Vec<_>>(), &said);
        if more.len() <= found.len() {
            return found.into_iter().map(|c| (c.start_us, c.id.clone())).collect();
        }
        around.extend(more.iter().map(|c| (c.start_us, c.end_us())));
        found = more;
    }
}

/// Those of `captions` that read `said`: the words of all of them are laid along it in order, and those of a caption at
/// least half of whose words fall in place are of it. Someone else's captions, such as of the video under it, share only
/// a stray word with it.
fn reading<'a>(captions: &[&'a Clip], said: &[String]) -> Vec<&'a Clip> {
    let words = |caption: &Clip| match &caption.content {
        ClipContent::Text { text, .. } => plain(text),
        _ => Vec::new(),
    };
    let (mut written, mut owners) = (Vec::new(), Vec::new());
    for (i, caption) in captions.iter().enumerate() {
        let words = words(caption);
        owners.extend(std::iter::repeat_n(i, words.len()));
        written.extend(words);
    }
    let placed = in_order(&written, said);
    let matched = placed.iter().filter(|placed| **placed).count();
    let of_the_text = matched * 2 >= written.len() || matched * 2 >= said.len();
    if matched < said.len().min(2) || !of_the_text {
        return Vec::new();
    }
    let share = |i: usize| {
        let of = |counted: bool| owners.iter().zip(&placed).filter(|(o, p)| **o == i && (**p || !counted)).count();
        of(true) * 2 >= of(false) && of(true) > 0
    };
    captions.iter().enumerate().filter(|(i, _)| share(*i)).map(|(_, c)| *c).collect()
}

/// Which of `written` are in the longest sequence of words it has in common with `said`.
fn in_order(written: &[String], said: &[String]) -> Vec<bool> {
    let width = said.len() + 1;
    let mut common = vec![0u16; (written.len() + 1) * width];
    for i in (0..written.len()).rev() {
        for j in (0..said.len()).rev() {
            common[i * width + j] = if written[i] == said[j] {
                common[(i + 1) * width + j + 1].saturating_add(1)
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut placed = vec![false; written.len()];
    while i < written.len() && j < said.len() {
        if written[i] == said[j] {
            placed[i] = true;
            (i, j) = (i + 1, j + 1);
        } else if common[(i + 1) * width + j] >= common[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    placed
}

/// The words of a text without what a caption may write differently: capitals and marks.
fn plain(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

fn caption_ids(project: &Project, from: i64, to: i64) -> Vec<String> {
    let captions = project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips);
    captions.filter(|c| (from..to).contains(&c.start_us)).map(|c| c.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nuzky_engine::edit::CaptionSegment;

    /// Speech of `words`, one a second, as `make` and `keep` leave it.
    fn speech(dir: &Path, store: &TranscriptStore, id: &str, words: &str) -> Asset {
        let written: Vec<&str> = words.split(' ').collect();
        let frames = written.len() as u64 * 22_050;
        let path = dir.join(format!("{id}.wav"));
        let mut sound = nuzky_engine::audio::wav_header(22_050, frames).to_vec();
        sound.resize(44 + frames as usize * 2, id.len() as u8);
        std::fs::write(&path, sound).unwrap();
        let mut asset = nuzky_engine::media::probe(&path, id.into()).unwrap();
        asset.speech = Some(Speech { text: words.into(), voice: "en-heart".into() });
        let said = |(i, word): (usize, &&str)| Said {
            text: (*word).into(),
            start_us: i as i64 * 1_000_000,
            end_us: i as i64 * 1_000_000 + 800_000,
        };
        let made = Made { path, words: written.iter().enumerate().map(said).collect() };
        store.put(&asset, &record(&made, &asset, speak::voice("en-heart").unwrap(), store).unwrap()).unwrap();
        asset
    }

    /// Text read again takes only its own captions along: those of another speech it now runs into, and one of the video
    /// that happens to say a word of it, are someone's work. No caption goes past the end of the picture.
    #[test]
    fn speech_read_again_keeps_the_captions_of_others_and_none_past_the_picture() {
        let dir = std::env::temp_dir().join(format!("nuzky-read-aloud-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = TranscriptStore::at(dir.join("transcripts")).unwrap();
        let go = AtomicBool::new(false);
        let mut project = Project::new("read aloud");
        let picture = serde_json::json!({"id": "v", "name": "v", "path": "/tmp/v.mp4", "kind": "video",
            "durationUs": 12_000_000, "width": 1080, "height": 1920, "fps": 30.0, "hasAudio": false});
        project.apply(EditCmd::AddAssets { assets: vec![serde_json::from_value(picture).unwrap()] }).unwrap();
        project.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let read = |project: &mut Project, asset: &Asset, place: Place, captions: bool| {
            let edits = plan(project, project, asset, &place, captions, (&store, &dir), &go).unwrap();
            for edit in edits {
                project.apply(edit).unwrap();
            }
            clip_of(project, asset).unwrap().id.clone()
        };
        let texts = |project: &Project| -> Vec<(i64, String)> {
            let captions = project.tracks.iter().filter(|t| t.is_captions()).flat_map(|t| &t.clips);
            let text = |c: &Clip| match &c.content {
                ClipContent::Text { text, .. } => (c.start_us, text.replace('\n', " ")),
                _ => unreachable!(),
            };
            captions.map(text).collect()
        };

        let a = read(&mut project, &speech(&dir, &store, "a", "první věta a konec"), Place::At(0), true);
        read(&mut project, &speech(&dir, &store, "bb", "druhý komentář"), Place::At(5_000_000), true);
        let second: Vec<_> = texts(&project).into_iter().filter(|(at, _)| *at >= 5_000_000).collect();
        assert!(!second.is_empty() && texts(&project).len() > second.len());
        let longer = speech(&dir, &store, "ccc", "nová věta je teď mnohem delší než byla");
        read(&mut project, &longer, Place::Instead(a.clone()), false);
        let after = texts(&project);
        assert!(second.iter().all(|caption| after.contains(caption)), "{second:?} in {after:?}");
        assert!(after[0].1.starts_with("nová") && !after.iter().any(|(_, text)| text.contains("první")), "{after:?}");

        // Sped up and moved since, its captions stand where they were and are still its own.
        let faster = serde_json::json!({"type": "updateClip", "clipId": a, "speed": 1.25});
        project.apply(serde_json::from_value(faster).unwrap()).unwrap();
        let track = project.tracks.iter().find(|t| t.clips.iter().any(|c| c.id == a)).map(|t| t.id.clone());
        let moved = EditCmd::MoveClip { clip_id: a.clone(), track_id: track, start_us: 3_000_000, new_track: None };
        project.apply(moved).unwrap();
        assert!(captioned(&project, &a));
        read(&mut project, &speech(&dir, &store, "ggggggg", "krátce"), Place::Instead(a), false);
        let after = texts(&project);
        assert_eq!(after.iter().filter(|caption| !second.contains(caption)).count(), 1, "{after:?}");
        assert!(second.iter().all(|caption| after.contains(caption)), "{after:?}");

        let mut video = Project { tracks: project.tracks[..1].to_vec(), ..project.clone() };
        let quiet = read(&mut video, &speech(&dir, &store, "dddd", "tohle a tamto"), Place::At(0), false);
        let style = crate::params::default_look().style;
        let other = CaptionSegment { start_us: 1_400_000, end_us: 2_400_000, text: "a".into(), words: Vec::new() };
        let add = EditCmd::AddCaptions {
            segments: vec![other],
            style,
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        };
        video.apply(add).unwrap();
        read(&mut video, &speech(&dir, &store, "eeeee", "něco jiného"), Place::Instead(quiet), false);
        assert_eq!(texts(&video), [(1_400_000, "a".to_owned())]);

        read(&mut video, &speech(&dir, &store, "ffffff", "jedna dvě tři čtyři pět"), Place::At(10_000_000), true);
        let end = video.tracks.iter().filter(|t| t.is_captions()).flat_map(|t| &t.clips).map(Clip::end_us).max();
        assert!(texts(&video).len() > 1 && end <= Some(12_000_000), "{:?}", texts(&video));
        std::fs::remove_dir_all(dir).ok();
    }
}
