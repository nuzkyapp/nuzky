//! The sound of a whole video in one step (`mix_sound`): what each recorded voice needs, music that lasts as long as
//! the video and stays under the speech, sound effects whose hit falls on the picture, and a measure of whether every
//! word is still understood. An agent cannot hear, so everything here is measured from the sound itself.
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::{BandLevels, Beats, Hum, VoiceCheck, clarity, voice_check};
use nuzky_engine::audio::{Chain, Mixer, Pcm, chains, has_audio, pcm_path, sound_only_in, us_to_samples};
use nuzky_engine::edit::{CopiedClip, EditCmd, Editor, new_id};
use nuzky_engine::level::{self, Block, integrated_lufs, power_lufs};
use nuzky_engine::loudness::db_to_gain;
use nuzky_engine::model::{
    AnimationKind, Asset, AssetKind, CHANNELS, Clip, ClipContent, Mono, Project, SAMPLE_RATE, Track, TrackKind,
    TransitionKind,
};
use nuzky_engine::speech::{TimelineWord, is_heard};
use serde_json::{Value, json};

use crate::params::MixSound;
use crate::sounds;

/// Noise this far under the voice does not disturb.
const QUIET_ROOM_LU: f64 = 28.0;
/// A steady tone is heard in the pauses when it is this close under the voice.
const TONE_UNDER_DB: f64 = 45.0;
const MAINS_OFF_HZ: f64 = 0.4;
/// Close, dry speech dies away in 0.2 to 0.4 s; from here a room is heard to ring.
const RINGING_S: f64 = 0.6;
const DRIFT_LU: f64 = 8.0;
const CLIPS_PER_MIN: f64 = 20.0;
/// Takes are matched when they differ by this much, and a voice this quiet is raised.
const TAKES_LU: f64 = 3.0;
const FAINT_LUFS: f64 = -21.0;

/// Where nobody speaks the music plays this far under the voice, and under the speech further down by its ducking.
const MUSIC_UNDER_LU: f64 = 8.0;
const DUCK_DB: f32 = 12.0;
/// Music that starts or ends inside the video fades in this long.
const FADE_IN_US: i64 = 500_000;
/// In a loud place music plays this far over it between the words, and at most this far under it below them.
const OVER_PLACE_LU: f64 = 3.0;
const UNDER_PLACE_LU: f64 = 4.0;
/// Half a second of words, or of the place between them, is enough to measure.
const SPOKEN_BLOCKS: usize = 50;
const DUCK_STEP_DB: f32 = 3.0;
const MOST_DUCK_DB: f32 = 21.0;
/// Loudness of the music of a video in which nobody speaks, which the export then levels.
const ALONE_LUFS: f64 = -16.0;
/// The beat of a song is this sure; speech stays under 0.05, with music under it about 0.3.
const SONG_BEAT: f64 = 0.5;
/// A sound this long is music; a shorter one is an effect.
const SONG_US: i64 = 20_000_000;
const FADE_OUT_US: (i64, i64) = (1_500_000, 4_000_000);
/// A piece of a song ends this long before the bar the next one starts on, so the beat itself is never cut.
const BEFORE_BEAT_US: i64 = 15_000;
const CROSSFADE_US: i64 = 2_000_000;
/// A song's quiet ending, or a fade at the end of its file, is not looped.
const ENDING_US: i64 = 4_000_000;

/// The mix aims for words understood this well, and says where they are understood worse than `COVERED`.
const CLEAR: f64 = 0.85;
const COVERED: f64 = 0.7;
/// Without a transcript the speech is judged in pieces this long.
const PIECE_US: i64 = 500_000;

const SNAP_US: i64 = 250_000;
/// Effects chosen by Nuzky keep this distance, or less when the user wants many.
const APART_US: i64 = 2_500_000;
/// The hit of a long recording, such as applause, is looked for in its beginning.
const HIT_WITHIN: usize = 250;

pub const STOPPED: &str = "CANCELLED: mixing stopped";

/// Asks whether to go on, between parts of the work; an error stops it.
type Going<'a> = &'a dyn Fn() -> Result<()>;

pub struct Mixed {
    pub edits: Vec<EditCmd>,
    pub answer: Value,
}

struct Voice {
    asset: String,
    name: String,
    problems: Vec<String>,
    set: serde_json::Map<String, Value>,
    check: VoiceCheck,
}

/// Plans the sound of `project`, whose media have full paths; with `ask.run_id` it also changes it.
/// `ready` makes the sounds that are missing, or fails when that takes longer than a call may.
pub fn plan(
    project: &Project,
    words: &[TimelineWord],
    cache: &Path,
    ask: &MixSound,
    going: Going,
    ready: &dyn Fn(Vec<Missing>) -> Result<()>,
) -> Result<Mixed> {
    let length = length_us(project);
    ensure!(length > 0, "INVALID_PROJECT: the timeline is empty");
    ensure!(
        ask.music_under_db.is_none_or(|db| (-10.0..=50.0).contains(&db))
            && ask.duck_db.is_none_or(|db| (0.0..=40.0).contains(&db))
            && ask.auto_effects.is_none_or(|per_min| (0.0..=60.0).contains(&per_min))
            && ask.effects_db.is_none_or(|db| (-30.0..=20.0).contains(&db)),
        "INVALID_ARGUMENTS: music_under_db is -10 to 50, duck_db 0 to 40, auto_effects 0 to 60 and effects_db -30 to 20"
    );
    if let Some(kind) = ask.effect_kinds.iter().find(|kind| !FAMILIES.iter().any(|family| family.name == **kind)) {
        bail!("SOUND_UNKNOWN: {kind:?} is none of {}", families());
    }
    let mut trial = Trial { project: project.clone(), edits: Vec::new() };
    let changing = ask.run_id.is_some();
    ready(missing(&trial.project, cache))?;
    let asked = asked_song(&trial.project, ask);
    let (mut voices, leveled_by_hand) = voices(&trial.project, asked.as_deref(), cache, going)?;
    if let Some(wanted) = &ask.voice {
        let wanted: Vec<String> = wanted.iter().map(name).collect();
        voices.iter_mut().for_each(|voice| voice.set.retain(|setting, _| wanted.contains(setting)));
    }
    let speakers: Vec<String> = voices.iter().map(|voice| voice.asset.clone()).collect();
    let speakers: Vec<&str> = speakers.iter().map(String::as_str).collect();
    let transcribed = speakers.iter().all(|speaker| words.iter().any(|word| word.asset_id == *speaker));
    let speakers_words = if transcribed { words } else { &[] };
    let mut answer = json!({});
    let listen = |trial: &Trial| -> Result<(Heard, Vec<Block>, Option<Voiced>)> {
        let speech = Heard::of(&only(&trial.project, &speakers, true), cache, length, going)?;
        let place = place_of(&trial.project, &speakers);
        let around = if place.len() > speakers.len() {
            Heard::of(&only(&trial.project, &place, true), cache, length, going)?.blocks
        } else {
            speech.blocks.clone()
        };
        let voiced = Voiced::of(&speech.blocks, &around, speakers_words, &when(&trial.project, &speakers));
        Ok((speech, around, voiced.filter(|_| !speakers.is_empty())))
    };
    let fix = |trial: &mut Trial, voices: &[Voice]| -> Result<bool> {
        let edits = voice_edits(&trial.project, voices)?;
        if !changing || edits.is_empty() {
            return Ok(false);
        }
        trial.apply(edits)?;
        ready(missing(&trial.project, cache))?;
        Ok(true)
    };
    fix(&mut trial, &voices)?;
    let (mut speech, mut around, mut voiced) = listen(&trial)?;
    let may_level = ask.voice.as_ref().is_none_or(|wanted| wanted.iter().any(|fix| name(fix) == "normalize"));
    if let Some(quiet_once_clean) = voiced.map(|voiced| voiced.lufs).filter(|&lufs| lufs < FAINT_LUFS)
        && changing
        && may_level
        && !leveled_by_hand
    {
        for voice in voices.iter_mut().filter(|voice| !voice.set.contains_key("normalize")) {
            voice.problems.push(format!("quiet, {quiet_once_clean:.0} LUFS"));
            voice.set.insert("normalize".into(), json!(true));
        }
        if fix(&mut trial, &voices)? {
            (speech, around, voiced) = listen(&trial)?;
        }
    }
    answer["voice"] = said_voices(&voices);
    let voice_lufs = voiced.map(|voiced| voiced.lufs);
    let mut effects = Vec::new();
    // A level the user chose is theirs: what it covers is only said.
    let mut free = Free { music: false, effects: ask.effects_db.is_none() };
    if changing {
        let there: Vec<Clip> = songs(&trial.project, &speakers).into_iter().map(|(clip, _)| clip.clone()).collect();
        let usual = ask.music_under_db.is_none() && ask.duck_db.is_none();
        if stays(&trial.project, &there, ask, asked.as_deref()) {
            free.music = usual && there.iter().all(untouched);
            answer["music"] = keep_music(&mut trial, &there, ask, length, voiced, cache, going)?;
        } else if let Some(song) = song(&trial.project, ask, asked.clone(), &there, cache, going)? {
            free.music = usual && song.was.is_none();
            let until = last_word(words, length);
            answer["music"] = place_music(&mut trial, &song, ask, (length, until), voiced, cache, going)?;
        }
        let already;
        (effects, already) = place_effects(&mut trial, ask, length, voice_lufs, cache, going)?;
        if !effects.is_empty() || !already.is_empty() {
            answer["effects"] = json!(effects.iter().map(|effect| &effect.said).chain(&already).collect::<Vec<_>>());
        }
    }
    if voice_lufs.is_some() {
        let spans = spans(words, length);
        let mut covered = Vec::new();
        for round in 0.. {
            going()?;
            let rest = Heard::of(&only(&trial.project, &speakers, false), cache, length, going)?;
            let judged = judge(&spans, &speech, &rest);
            covered = judged.iter().filter(|(_, index)| *index < COVERED).map(|(span, _)| *span).collect();
            let short = percentile(judged.iter().map(|(_, index)| *index).collect(), 0.05) < CLEAR;
            if !changing || !(short || !covered.is_empty()) || round == 4 || !trial.quieter(&effects, &covered, free)? {
                break;
            }
        }
        if free.music {
            let duck = |(_, clip, _): (&Track, &Clip, &Asset)| ducking(clip);
            answer["music"]["duck_db"] = json!(tenth(sounding(&trial.project).map(duck).fold(0.0, f32::max)));
        }
        answer["speech"] = said_clarity(&trial.project, &covered, &speakers);
    }
    if voiced.is_some() && answer["music"].is_object() {
        let laid: Vec<&str> = sounding(&trial.project)
            .filter(|(track, _, asset)| {
                track.kind == TrackKind::Audio
                    && asset.kind == AssetKind::Audio
                    && (asset.duration_us >= SONG_US || asked.as_deref() == Some(&asset.id))
                    && !speakers.contains(&asset.id.as_str())
            })
            .map(|(_, _, asset)| asset.id.as_str())
            .collect();
        let others: Vec<&str> =
            trial.project.assets.iter().map(|asset| asset.id.as_str()).filter(|id| !laid.contains(id)).collect();
        let music = Heard::of(&only(&trial.project, &others, false), cache, length, going)?;
        if let Some(why) = hides(&around, &music.blocks, speakers_words, &when(&trial.project, &laid)) {
            answer["music"]["hard_to_hear"] = json!(why);
        }
    }
    Ok(Mixed { edits: trial.edits, answer })
}

/// How loud the words are and how loud the place they are said in is, in LUFS.
#[derive(Clone, Copy, Debug)]
struct Voiced {
    lufs: f64,
    /// Between the words; None without a transcript or without a gap to hear it in.
    place: Option<f64>,
}

impl Voiced {
    /// `words` of every speaker say when somebody speaks, however loud the place is; none leave it to the level. Only
    /// `filmed`, where the clips of the speakers play, is the place they speak in.
    fn of(speech: &[Block], around: &[Block], words: &[TimelineWord], filmed: &[(i64, i64)]) -> Option<Self> {
        let lufs = integrated_lufs(speech)?;
        let (said, between) = apart(speech.len(), words, filmed);
        let lufs = mean_lufs(speech, &said).filter(|_| said.len() >= SPOKEN_BLOCKS).unwrap_or(lufs);
        let place = place_lufs(around, words, &between, filmed);
        Some(Self { lufs, place })
    }

    /// How far under the voice music plays, and how much further it goes down under words, when nobody chose: as usual,
    /// or as much louder as the place asks for, but under the voice.
    fn music(self) -> (f64, f32) {
        let place = self.place.unwrap_or(f64::NEG_INFINITY);
        let between = (self.lufs - MUSIC_UNDER_LU).max(place + OVER_PLACE_LU).min(self.lufs - 2.0);
        let below = (self.lufs - MUSIC_UNDER_LU - f64::from(DUCK_DB)).max(place - UNDER_PLACE_LU).min(self.lufs - 10.0);
        (self.lufs - between, (between - below).clamp(3.0, DUCK_DB.into()) as f32)
    }
}

/// Whether what is heard `around` the music hides it where it `played`, in words, when it does.
fn hides(around: &[Block], music: &[Block], words: &[TimelineWord], played: &[(i64, i64)]) -> Option<String> {
    let (said, between) = apart(music.len(), words, played);
    let place = place_lufs(around, words, &between, played)?;
    let pauses = mean_lufs(music, &between).filter(|_| between.len() >= SPOKEN_BLOCKS).map(|music| place - music);
    if let Some(pauses) = pauses.filter(|&pauses| pauses > 3.0) {
        return Some(format!("also between the words the place is {pauses:.0} dB louder than the music"));
    }
    let under = place - mean_lufs(music, &said)?;
    (under > 10.0).then(|| {
        format!("under the words the place is {under:.0} dB louder than the music; louder it would cover them")
    })
}

/// From when to when the clips of `assets` play.
fn when(project: &Project, assets: &[&str]) -> Vec<(i64, i64)> {
    sounding(project)
        .filter(|(_, _, asset)| assets.contains(&asset.id.as_str()))
        .map(|(_, clip, _)| (clip.start_us, clip.end_us()))
        .collect()
}

/// The blocks of `spans` inside words, and those a third of a second and more away from any.
fn apart(blocks: usize, words: &[TimelineWord], spans: &[(i64, i64)]) -> (Vec<usize>, Vec<usize>) {
    let at = |us: i64| ((us / 10_000).max(0) as usize).min(blocks);
    let (mut said, mut between, mut free) = (Vec::new(), Vec::new(), 0);
    for word in words {
        between.extend(free..at(word.start_us - 300_000).max(free));
        said.extend(at(word.start_us)..at(word.end_us));
        free = free.max(at(word.end_us + 300_000));
    }
    if !words.is_empty() {
        between.extend(free..blocks);
    }
    let inside = |&i: &usize| spans.iter().any(|&(from, to)| (from..to).contains(&(i as i64 * 10_000)));
    said.retain(inside);
    between.retain(inside);
    (said, between)
}

fn tenth(db: f32) -> f64 {
    (f64::from(db) * 10.0).round() / 10.0
}

fn mean_lufs(blocks: &[Block], at: &[usize]) -> Option<f64> {
    let power = at.iter().filter_map(|&i| blocks.get(i)).map(|block| block[0] as f64).sum::<f64>();
    Some(power_lufs(power / at.len() as f64)).filter(|lufs| lufs.is_finite())
}

/// How loud the place is `between` the words, by its usual level, which a word the transcript missed does not move; when
/// the cuts left too little of it, by the quietest tenth of `spans`.
fn place_lufs(around: &[Block], words: &[TimelineWord], between: &[usize], spans: &[(i64, i64)]) -> Option<f64> {
    let level = |at: &[usize], share: usize| {
        let mut powers: Vec<f32> = at.iter().filter_map(|&i| around.get(i)).map(|block| block[0]).collect();
        powers.sort_by(f32::total_cmp);
        powers.get(powers.len() / share).map(|&power| power_lufs(power.into())).filter(|lufs| lufs.is_finite())
    };
    if words.is_empty() {
        None
    } else if between.len() >= SPOKEN_BLOCKS {
        level(between, 2)
    } else {
        level(&inside(around.len(), spans), 10)
    }
}

fn inside(blocks: usize, spans: &[(i64, i64)]) -> Vec<usize> {
    (0..blocks).filter(|&i| spans.iter().any(|&(from, to)| (from..to).contains(&(i as i64 * 10_000)))).collect()
}

/// Everything filmed or said, without the songs and the effects.
fn place_of<'a>(project: &'a Project, speakers: &[&'a str]) -> Vec<&'a str> {
    let mut place = speakers.to_vec();
    for (_, _, asset) in sounding(project) {
        if asset.kind == AssetKind::Video && !place.contains(&asset.id.as_str()) {
            place.push(&asset.id);
        }
    }
    place
}

/// What may be turned down to keep the words clear.
#[derive(Clone, Copy)]
struct Free {
    music: bool,
    effects: bool,
}

/// The project as the edits planned so far leave it.
struct Trial {
    project: Project,
    edits: Vec<EditCmd>,
}

impl Trial {
    fn apply(&mut self, edits: Vec<EditCmd>) -> Result<()> {
        let mut editor = Editor::new(std::mem::replace(&mut self.project, Project::new("")));
        let applied = editor.apply_batch(edits.clone(), None);
        self.project = editor.project;
        applied?;
        self.edits.extend(edits);
        Ok(())
    }

    /// Changes media clips on audio tracks that were planned here, in the trial and in the edits that paste them, or by
    /// an edit of their own when they were there before.
    fn set(&mut self, wanted: impl Fn(&Clip) -> bool, change: impl Fn(&mut f32, &mut f32)) -> Result<bool> {
        let mut changed = false;
        let mut updates = Vec::new();
        for clip in self.project.tracks.iter_mut().flat_map(|track| &mut track.clips) {
            if !wanted(clip) {
                continue;
            }
            let (id, start, duration) = (clip.id.clone(), clip.start_us, clip.duration_us);
            let ClipContent::Media { asset_id, volume, duck_db, .. } = &mut clip.content else { continue };
            let before = (*volume, *duck_db);
            change(volume, duck_db);
            if before == (*volume, *duck_db) {
                continue;
            }
            changed = true;
            let planned = self.edits.iter_mut().find_map(|edit| {
                let EditCmd::PasteClips { clips, .. } = edit else { return None };
                clips.iter_mut().map(|copied| &mut copied.clip).find(|clip| {
                    (clip.start_us, clip.duration_us) == (start, duration)
                        && matches!(&clip.content, ClipContent::Media { asset_id: a, .. } if a == asset_id)
                })
            });
            match planned.map(|clip| &mut clip.content) {
                Some(ClipContent::Media { volume: v, duck_db: d, .. }) => (*v, *d) = (*volume, *duck_db),
                _ => updates.push(update(&id, &json!({"volume": *volume, "duckDb": *duck_db}))?),
            }
        }
        self.edits.extend(updates);
        Ok(changed)
    }

    /// Turns down what covers words: the effects over them, else the music by ducking it further. False when neither
    /// helps any more.
    fn quieter(&mut self, effects: &[Placed], covered: &[Span], free: Free) -> Result<bool> {
        let over = |clip: &Clip| {
            let effect = |effect: &&Placed| effect.start_us == clip.start_us && effect.asset == asset_of(clip);
            effects.iter().any(|e| effect(&e))
                && covered.iter().any(|span| clip.start_us < span.end_us && span.start_us < clip.end_us())
        };
        let turned = free.effects && self.set(over, |volume, _| *volume *= db_to_gain(-4.0))?;
        let ducked =
            free.music && self.set(ducks, |_, duck| *duck = (*duck + DUCK_STEP_DB).min(MOST_DUCK_DB.max(*duck)))?;
        Ok(turned || ducked)
    }
}

fn update(clip_id: &str, fields: &Value) -> Result<EditCmd> {
    let mut edit = json!({"type": "updateClip", "clipId": clip_id});
    for (name, value) in fields.as_object().into_iter().flatten() {
        edit[name] = value.clone();
    }
    serde_json::from_value(edit).context("INVALID_ARGUMENTS")
}

fn asset_of(clip: &Clip) -> &str {
    match &clip.content {
        ClipContent::Media { asset_id, .. } => asset_id,
        ClipContent::Text { .. }
        | ClipContent::Adjustment { .. }
        | ClipContent::Shape { .. }
        | ClipContent::Graphic { .. } => "",
    }
}

fn ducks(clip: &Clip) -> bool {
    ducking(clip) > 0.0
}

fn volume_of(clip: &Clip) -> f32 {
    if let ClipContent::Media { volume, .. } = clip.content { volume } else { 1.0 }
}

fn ducking(clip: &Clip) -> f32 {
    if let ClipContent::Media { duck_db, .. } = clip.content { duck_db } else { 0.0 }
}

fn sounding(project: &Project) -> impl Iterator<Item = (&Track, &Clip, &Asset)> {
    project.tracks.iter().filter(|track| !track.muted && track.kind != TrackKind::Text).flat_map(move |track| {
        track.clips.iter().filter_map(move |clip| {
            let ClipContent::Media { asset_id, volume, .. } = &clip.content else { return None };
            let asset = project.asset(asset_id).filter(|asset| *volume > 0.0 && has_audio(asset))?;
            Some((track, clip, asset))
        })
    })
}

/// Where the picture and the words end; music longer than them does not count.
fn length_us(project: &Project) -> i64 {
    let seen = project.tracks.iter().filter(|track| track.kind != TrackKind::Audio).flat_map(|track| &track.clips);
    let picture = seen.map(Clip::end_us).max().unwrap_or(0);
    if picture > 0 { picture } else { project.duration_us() }
}

fn last_word(words: &[TimelineWord], length: i64) -> i64 {
    words.last().map_or(length, |word| word.end_us)
}

/// The sound of a file as a clip plays it, not made yet; for a long recording that takes minutes.
pub struct Missing {
    asset: Asset,
    chain: Chain,
    measured: bool,
}

/// Every cache the timeline plays that is not there.
fn missing(project: &Project, cache: &Path) -> Vec<Missing> {
    let mut found: Vec<Missing> = Vec::new();
    for (_, clip, asset) in sounding(project) {
        let (chains, measured) = chains(clip);
        for chain in chains {
            let path = chain.path(cache, asset);
            let there = path.exists() && (!measured || level::blocks_path(&path).exists());
            if !there && !found.iter().any(|m| (&m.asset.id, m.chain, m.measured) == (&asset.id, chain, measured)) {
                found.push(Missing { asset: asset.clone(), chain, measured });
            }
        }
    }
    found
}

/// Makes `missing`, reporting how far it is from 0 to 1.
pub fn make(missing: &[Missing], cache: &Path, going: Going, progress: impl Fn(f32)) -> Result<()> {
    for (index, sound) in missing.iter().enumerate() {
        let path = sound.chain.ensure(cache, &sound.asset, |done| {
            progress((index as f32 + done) / missing.len() as f32);
            going()
        })?;
        if sound.measured {
            level::ensure_blocks(&path, |_| going())?;
        }
    }
    Ok(())
}

// ---------- The voice ----------

/// Whether a sound file is a song, also one somebody sings in, which the voice check takes for speech.
fn is_song(asset: &Asset, asked: Option<&str>, cache: &Path, going: Going) -> bool {
    asset.kind == AssetKind::Audio
        && asset.duration_us >= SONG_US
        && (asked == Some(&asset.id)
            || nuzky_analysis::beats_cancellable(asset, cache, || going().is_err())
                .is_ok_and(|beats| beats.confidence >= SONG_BEAT))
}

fn voices(project: &Project, asked: Option<&str>, cache: &Path, going: Going) -> Result<(Vec<Voice>, bool)> {
    let mut voices: Vec<Voice> = Vec::new();
    let mut leveled_by_hand = false;
    for asset in &project.assets {
        let clips: Vec<&Clip> = project
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
            .filter(|(track, clip)| asset_of(clip) == asset.id && is_heard(project, track, clip) && !ducks(clip))
            .map(|(_, clip)| clip)
            .collect();
        if clips.is_empty() {
            continue;
        }
        going()?;
        let pcm = Pcm::open(&pcm_path(cache, asset))?;
        let Some(check) = voice_check(pcm.samples()) else { continue };
        if is_song(asset, asked, cache, going) {
            continue;
        }
        leveled_by_hand |= clips.iter().any(|clip| volume_of(clip) != 1.0);
        let (problems, set) = needs(&check, sound_only_in(cache, asset));
        let set = set.into_iter().filter(|(name, _)| !clips.iter().all(|clip| has(clip, name))).collect();
        voices.push(Voice { asset: asset.id.clone(), name: asset.name.clone(), problems, set, check });
    }
    let level = |voice: &Voice| voice.check.speech_lufs;
    let (quietest, loudest) = voices
        .iter()
        .map(level)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), lufs| (low.min(lufs), high.max(lufs)));
    // Volumes set by hand are the balance somebody chose; measured from the files, matching them would undo it.
    for voice in voices.iter_mut().filter(|_| !leveled_by_hand) {
        let why = if loudest - quietest >= TAKES_LU {
            format!("{:.0} LUFS, takes differ by {:.0} LU", level(voice), loudest - quietest)
        } else if quietest < FAINT_LUFS {
            format!("quiet, {:.0} LUFS", level(voice))
        } else {
            continue;
        };
        let matched = sounding(project).filter(|(_, clip, _)| asset_of(clip) == voice.asset);
        if !matched.map(|(_, clip, _)| clip).all(|clip| has(clip, "normalize")) {
            voice.problems.push(why);
            voice.set.insert("normalize".into(), json!(true));
        }
    }
    for voice in &mut voices {
        if voice.set.is_empty() {
            voice.problems.retain(|problem| problem.starts_with("clipped") || problem.starts_with("whine"));
        }
    }
    Ok((voices, leveled_by_hand))
}

/// Whether the clip already has a voice setting on.
fn has(clip: &Clip, setting: &str) -> bool {
    let ClipContent::Media { clean_voice, dereverb, normalize, leveler, mono, .. } = &clip.content else { return true };
    match setting {
        "cleanVoice" => *clean_voice,
        "dereverb" => *dereverb > 0.0,
        "normalize" => *normalize,
        "leveler" => *leveler > 0.0,
        "mono" => !mono.is_off(),
        _ => false,
    }
}

/// What is wrong with a recording, in words, and the least that fixes it.
fn needs(check: &VoiceCheck, only_in: Option<Mono>) -> (Vec<String>, serde_json::Map<String, Value>) {
    let (mut problems, mut set) = (Vec::new(), serde_json::Map::new());
    let mut need = |problem: String, setting: Option<(&str, Value)>| {
        problems.push(problem);
        if let Some((name, value)) = setting {
            set.insert(name.into(), value);
        }
    };
    if let Some(side) = only_in {
        need(
            format!("only in the {} ear", if side == Mono::Left { "left" } else { "right" }),
            Some(("mono", json!(side))),
        );
    }
    let clean = || Some(("cleanVoice", json!(true)));
    if let Some(noise) = check.noise_under_lu.filter(|&noise| noise < QUIET_ROOM_LU) {
        need(format!("noise only {noise:.0} dB under the voice"), clean());
    }
    let audible = |level_db: f64| level_db > check.speech_lufs - TONE_UNDER_DB;
    if let Some(spectrum) = &check.spectrum {
        // Music has tones near the mains' too, but not on two of its harmonics exactly.
        let on_mains = |hum: &&Hum| {
            let mains = f64::from(hum.mains_hz);
            let exact = |hz: f64| (hz - (hz / mains).round() * mains).abs() <= MAINS_OFF_HZ;
            hum.harmonics.iter().filter(|tone| audible(tone.level_db) && exact(tone.hz)).count() >= 2
        };
        if let Some(hum) = spectrum.hum.as_ref().filter(on_mains) {
            need(format!("{} Hz mains hum", hum.mains_hz), clean());
        }
        if let Some(whine) = spectrum.whine.first().filter(|tone| audible(tone.level_db)) {
            need(format!("whine at {:.0} Hz, stays quieter but heard", whine.hz), clean());
        }
    }
    if let Some(reverb) = check.reverb_s.filter(|&reverb| reverb >= RINGING_S) {
        let share = if reverb >= 0.8 { 0.8 } else { 0.5 };
        need(format!("ringing room, {reverb:.1} s"), Some(("dereverb", json!(share))));
    }
    if check.drift_lu >= DRIFT_LU {
        need(format!("loudness drifts by {:.0} LU", check.drift_lu), Some(("leveler", json!(0.5))));
    }
    if check.clipped_per_min >= CLIPS_PER_MIN {
        need("clipped by the microphone, which nothing here repairs".into(), None);
    }
    (problems, set)
}

fn voice_edits(project: &Project, voices: &[Voice]) -> Result<Vec<EditCmd>> {
    let mut edits = Vec::new();
    for voice in voices.iter().filter(|voice| !voice.set.is_empty()) {
        for (_, clip, _) in sounding(project).filter(|(_, clip, _)| asset_of(clip) == voice.asset && !ducks(clip)) {
            let missing: serde_json::Map<String, Value> =
                voice.set.iter().filter(|(name, _)| !has(clip, name)).map(|(n, v)| (n.clone(), v.clone())).collect();
            if !missing.is_empty() {
                edits.push(update(&clip.id, &Value::Object(missing))?);
            }
        }
    }
    Ok(edits)
}

fn said_voices(voices: &[Voice]) -> Value {
    let troubled: Vec<Value> = voices
        .iter()
        .filter(|voice| !voice.problems.is_empty())
        .map(|voice| json!({"file": voice.name, "problems": voice.problems.join("; "), "set": voice.set}))
        .collect();
    match (voices.is_empty(), troubled.is_empty()) {
        (true, _) => json!("nobody speaks"),
        (false, true) => json!("clean, nothing to set"),
        (false, false) => json!(troubled),
    }
}

// ---------- Music ----------

/// A song to lay under the video, and the clips it takes the place of.
struct Song {
    asset: Asset,
    new: bool,
    replaces: Vec<String>,
    /// The levels and fades somebody already chose for this song, which stay unless asked otherwise.
    was: Option<Was>,
}

#[derive(Clone, Copy)]
struct Was {
    volume: f32,
    duck_db: f32,
    fade_in_us: i64,
    fade_out_us: i64,
}

impl Was {
    fn of(there: &[Clip]) -> Option<Self> {
        let first = there.iter().min_by_key(|clip| clip.start_us).filter(|_| !there.iter().all(untouched))?;
        let ClipContent::Media { volume, duck_db, fade_in_us, .. } = first.content else { return None };
        Some(Self { volume, duck_db, fade_in_us, fade_out_us: last_fade(there) })
    }
}

/// Whether nobody has set the levels of a song's clip yet, as add_sound places it.
fn untouched(clip: &Clip) -> bool {
    volume_of(clip) == 1.0 && !ducks(clip)
}

fn last_fade(there: &[Clip]) -> i64 {
    match there.iter().max_by_key(|clip| clip.end_us()).map(|clip| &clip.content) {
        Some(ClipContent::Media { fade_out_us, .. }) => *fade_out_us,
        _ => 0,
    }
}

/// The clips of songs on the timeline: long sounds nobody speaks in.
fn songs<'a>(project: &'a Project, speakers: &[&str]) -> Vec<(&'a Clip, &'a Asset)> {
    sounding(project)
        .filter(|(track, _, asset)| {
            track.kind == TrackKind::Audio
                && asset.kind == AssetKind::Audio
                && asset.duration_us >= SONG_US
                && !speakers.contains(&asset.id.as_str())
        })
        .map(|(_, clip, asset)| (clip, asset))
        .collect()
}

/// The asset or library id of the song asked for.
fn asked_song(project: &Project, ask: &MixSound) -> Option<String> {
    let asked = ask.music.as_deref().map(str::trim).filter(|asked| !asked.is_empty())?;
    let id = sounds::of_mood(asked).unwrap_or_else(|| asked.to_owned());
    Some(sounds::existing(&project.assets, &id).map_or(id, |asset| asset.id.clone()))
}

/// Whether the music on the timeline stays where it is, with its cuts, its gaps, its fades and the part of the song it
/// plays. It is laid anew for another song or another range, and when it is still just as add_sound places it.
fn stays(project: &Project, there: &[Clip], ask: &MixSound, asked: Option<&str>) -> bool {
    let another = asked.is_some_and(|asked| there.iter().any(|clip| asset_of(clip) != asked));
    let as_added = matches!(there, [clip] if added(project, asset_of(clip))
        .is_some_and(|new| (clip.start_us, clip.duration_us, &clip.content) == (0, new.duration_us, &new.content)));
    !there.is_empty() && !another && ask.music_range_us.is_none() && !as_added
}

/// The clip add_sound makes of a sound of the project.
fn added(project: &Project, asset_id: &str) -> Option<Clip> {
    let asset = project.asset(asset_id)?.clone();
    let mut editor = Editor::new(Project::new(""));
    let place = EditCmd::AddClip { asset_id: asset.id.clone(), start_us: Some(0), track_id: None };
    editor.apply_batch(vec![EditCmd::AddAssets { assets: vec![asset] }, place], None).ok()?;
    editor.project.tracks.into_iter().flat_map(|track| track.clips).next()
}

/// Levels the music on the timeline where nobody has yet or the user asks to, clip by clip, and ends it with the video.
fn keep_music(
    trial: &mut Trial,
    there: &[Clip],
    ask: &MixSound,
    length: i64,
    voiced: Option<Voiced>,
    cache: &Path,
    going: Going,
) -> Result<Value> {
    let fresh = there.iter().all(untouched);
    let full = voiced.map_or(ALONE_LUFS, |voiced| voiced.lufs);
    let (usual_under, usual_duck) = voiced.map_or((0.0, 0.0), Voiced::music);
    let under = ask.music_under_db.or(fresh.then_some(usual_under));
    let duck = ask.duck_db.or(fresh.then_some(usual_duck));
    let mut titles: Vec<String> = Vec::new();
    for clip in there {
        let asset = trial.project.asset(asset_of(clip)).context("MISSING_ASSET: a song's file")?.clone();
        if let Some(under) = under {
            let loud = loud_passages(&blocks(&pcm_path(cache, &asset), going)?).unwrap_or(ALONE_LUFS);
            let volume = db_to_gain((full - under - loud).clamp(-60.0, 12.0));
            trial.set(|other| other.id == clip.id, |v, _| *v = volume)?;
        }
        if let Some(duck) = duck {
            trial.set(|other| other.id == clip.id, |_, d| *d = duck)?;
        }
        if !titles.contains(&asset.name) {
            titles.push(asset.name);
        }
    }
    // Pieces of a song that already plays under the video go with the end that was cut; a song that only starts past
    // the picture is somebody's ending and stays.
    let goes_on = |clip: &&Clip| {
        clip.start_us >= length && there.iter().any(|o| o.start_us < length && asset_of(o) == asset_of(clip))
    };
    let past: Vec<String> = there.iter().filter(goes_on).map(|clip| clip.id.clone()).collect();
    let mut edits = Vec::new();
    for clip in there.iter().filter(|clip| clip.start_us < length && clip.end_us() > length) {
        let duration_us = length - clip.start_us;
        edits.push(EditCmd::TrimClip {
            clip_id: clip.id.clone(),
            start_us: clip.start_us,
            duration_us,
            source_in_us: None,
        });
        edits.push(update(&clip.id, &json!({"fadeOutUs": last_fade(there).min(duration_us)}))?);
    }
    if !past.is_empty() {
        edits.push(EditCmd::DeleteClips { clip_ids: past });
    }
    if !edits.is_empty() {
        trial.apply(edits)?;
    }
    let left: Vec<Clip> = songs(&trial.project, &[])
        .into_iter()
        .filter(|(clip, _)| there.iter().any(|o| o.id == clip.id))
        .map(|(clip, _)| clip.clone())
        .collect();
    let from = left.iter().map(|clip| clip.start_us).min().unwrap_or(0);
    let to = left.iter().map(Clip::end_us).max().unwrap_or(length);
    let mut said = json!({"title": titles.join(", "), "range_us": [from, to], "kept": true});
    if let Some(under) = under {
        said["under_db"] = json!(under.round() + 0.0);
    }
    if let Some(duck) = duck {
        said["duck_db"] = json!(tenth(duck));
    }
    Ok(said)
}

fn song(
    project: &Project,
    ask: &MixSound,
    asked: Option<String>,
    there: &[Clip],
    cache: &Path,
    going: Going,
) -> Result<Option<Song>> {
    let replaces = there.iter().map(|clip| clip.id.clone()).collect();
    let Some(id) = asked.or_else(|| there.first().map(|clip| asset_of(clip).to_owned())) else { return Ok(None) };
    if let Some(asset) = project.asset(&id) {
        ensure!(has_audio(asset), "NO_SOUND: {} has no sound", asset.name);
        let was = Was::of(there).filter(|_| there.iter().all(|clip| asset_of(clip) == id));
        return Ok(Some(Song { asset: asset.clone(), new: false, replaces, was }));
    }
    ensure!(
        id.contains(':'),
        "MUSIC_UNKNOWN: {:?} is none of {}, nor a sound id from search_sounds or an asset id",
        ask.music.as_deref().unwrap_or_default(),
        sounds::moods().join(", ")
    );
    let asset = sounds::asset(&id, cache, || going().is_err(), |_| {})?;
    Ok(Some(Song { asset, new: true, replaces, was: None }))
}

/// A stretch of a song on one of two lanes, which overlap where one piece fades into the next.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    lane: usize,
    start_us: i64,
    source_us: i64,
    length_us: i64,
    fade_in_us: i64,
    fade_out_us: i64,
}

/// Pieces of a song `song` long that play for `length`: the song from its start, and when it is shorter, again from a bar
/// of it at a bar of it, so the beat goes on. A song without a beat fades into its beginning instead.
fn pieces(song: i64, beats: Option<&Beats>, length: i64) -> Vec<Piece> {
    let whole = |length_us| Piece { lane: 0, start_us: 0, source_us: 0, length_us, fade_in_us: 0, fade_out_us: 0 };
    if song >= length {
        return vec![whole(length)];
    }
    if let Some((from, to)) = beats.and_then(|beats| repeat(song, beats)) {
        let mut pieces = vec![whole(to)];
        let mut at = to;
        while at < length {
            let length_us = (to - from).min(length - at);
            pieces.push(Piece { start_us: at, source_us: from, length_us, ..whole(0) });
            at += length_us;
        }
        return pieces;
    }
    let overlap = CROSSFADE_US.min(song / 4);
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = 0;
    while pieces.is_empty() || at + overlap < length {
        let length_us = song.min(length - at);
        if let Some(before) = pieces.last_mut() {
            before.fade_out_us = overlap;
        }
        let fade_in_us = if at > 0 { overlap } else { 0 };
        pieces.push(Piece { lane: pieces.len() % 2, start_us: at, length_us, fade_in_us, ..whole(0) });
        at += song - overlap;
    }
    pieces
}

/// The part of a song that repeats, from bar to bar in fours: from where its beat is steady to before its ending.
fn repeat(song: i64, beats: &Beats) -> Option<(i64, i64)> {
    if beats.confidence < crate::beats::MIN_CONFIDENCE {
        return None;
    }
    let bars: Vec<i64> = beats.beats_us.iter().skip(beats.first_downbeat).step_by(4).copied().collect();
    let first = bars.iter().position(|&bar| bar >= beats.steady_from_us)?;
    let quiet_end = match beats.sections.as_slice() {
        [.., before, last] if before.level_db - last.level_db >= 6.0 => last.at_us,
        _ => song,
    };
    let last = bars.iter().rposition(|&bar| bar <= quiet_end.min(song - ENDING_US))?;
    let last = first + last.checked_sub(first)? / 4 * 4;
    let (from, to) = ((bars[first] - BEFORE_BEAT_US).max(0), bars[last] - BEFORE_BEAT_US);
    (to - from >= SONG_US / 2).then_some((from, to))
}

fn place_music(
    trial: &mut Trial,
    song: &Song,
    ask: &MixSound,
    (length, spoken_until): (i64, i64),
    voiced: Option<Voiced>,
    cache: &Path,
    going: Going,
) -> Result<Value> {
    let asset = &song.asset;
    let [from, to] = ask.music_range_us.unwrap_or([0, length]);
    ensure!(0 <= from && from < to && to <= length, "INVALID_RANGE: music_range_us must lie inside 0..{length}");
    let blocks = blocks(&nuzky_engine::audio::ensure_pcm(cache, asset, |_| going())?, going)?;
    // By its loud passages rather than its average, so a chorus is no louder under the voice than a verse.
    let loud = loud_passages(&blocks[..blocks.len().min(((to - from) / 10_000) as usize)]).unwrap_or(ALONE_LUFS);
    let full = voiced.map_or(ALONE_LUFS, |voiced| voiced.lufs);
    let (usual_under, usual_duck) = voiced.map_or((0.0, 0.0), Voiced::music);
    let volume = match (ask.music_under_db, song.was) {
        (None, Some(was)) => was.volume,
        (under, _) => db_to_gain((full - under.unwrap_or(usual_under) - loud).clamp(-60.0, 12.0)),
    };
    let duck = ask.duck_db.or(song.was.map(|was| was.duck_db)).unwrap_or(usual_duck);
    let mut said = json!({
        "title": asset.name, "under_db": (full - loud - 20.0 * f64::from(volume).log10()).round() + 0.0, "duck_db": tenth(duck),
    });
    let mut gone: Vec<String> = sounding(&trial.project)
        .filter(|(_, clip, other)| song.replaces.contains(&clip.id) && other.id != asset.id)
        .map(|(_, _, other)| other.name.clone())
        .collect();
    gone.dedup();
    let mut edits = Vec::new();
    if song.new {
        edits.push(EditCmd::AddAssets { assets: vec![asset.clone()] });
    }
    if !song.replaces.is_empty() {
        edits.push(EditCmd::DeleteClips { clip_ids: song.replaces.clone() });
    }
    let beats = (asset.duration_us < to - from)
        .then(|| nuzky_analysis::beats_cancellable(asset, cache, || going().is_err()).ok())
        .flatten();
    let mut pieces = pieces(asset.duration_us, beats.as_ref(), to - from);
    if let Some(first) = pieces.first_mut() {
        let usual = if from > 0 { FADE_IN_US } else { 0 };
        first.fade_in_us = song.was.map_or(usual, |was| was.fade_in_us).min(first.length_us);
    }
    if let Some(last) = pieces.last_mut() {
        let usual = (to - spoken_until).clamp(FADE_OUT_US.0, FADE_OUT_US.1).min((to - from) / 4);
        last.fade_out_us = song.was.map_or(usual, |was| was.fade_out_us).min(last.length_us);
    }
    pieces.iter_mut().for_each(|piece| piece.start_us += from);
    let lanes = [new_id(), new_id()];
    let clips = pieces.iter().map(|piece| copied(asset, piece, volume, duck, &lanes[piece.lane], true)).collect();
    edits.push(EditCmd::PasteClips { clips, at_us: from });
    trial.apply(edits)?;
    said["range_us"] = json!([from, to]);
    if !gone.is_empty() {
        said["replaced"] = json!(gone);
    }
    if let Some(credit) = asset.credit.as_ref().filter(|c| c.license == nuzky_engine::model::License::CcBy) {
        said["needs_credit"] = json!(credit);
    }
    Ok(said)
}

fn copied(asset: &Asset, piece: &Piece, volume: f32, duck_db: f32, track_id: &str, keep_in_place: bool) -> CopiedClip {
    let content = json!({
        "type": "media", "assetId": asset.id, "sourceInUs": piece.source_us, "volume": volume, "duckDb": duck_db,
        "fadeInUs": piece.fade_in_us, "fadeOutUs": piece.fade_out_us,
    });
    let content = serde_json::from_value(content).expect("a media clip");
    CopiedClip {
        clip: Clip::new(new_id(), piece.start_us, piece.length_us, content),
        track_id: track_id.to_owned(),
        track_kind: TrackKind::Audio,
        keep_in_place,
    }
}

fn blocks(pcm: &Path, going: Going) -> Result<Vec<Block>> {
    level::ensure_blocks(pcm, |_| going())?;
    level::read_blocks(pcm).with_context(|| format!("Reading the loudness of {}", pcm.display()))
}

/// How loud the louder passages of 3 s are.
fn loud_passages(blocks: &[Block]) -> Option<f64> {
    let mean = |part: &[Block]| part.iter().map(|b| b[0] as f64).sum::<f64>() / part.len() as f64;
    let passages: Vec<f64> =
        blocks.chunks(300).map(|part| power_lufs(mean(part))).filter(|lufs| *lufs > -60.0).collect();
    (!passages.is_empty()).then(|| percentile(passages, 0.8))
}

// ---------- Effects ----------

/// What a sound stands for, the built-in sounds that do, and how loud the loudest tenth of a second is against the voice.
struct Family {
    name: &'static str,
    sounds: &'static [&'static str],
    over_voice_lu: f64,
}

const FAMILIES: &[Family] = &[
    Family { name: "whoosh", sounds: &["whoosh", "swoosh", "swish-short"], over_voice_lu: -5.0 },
    Family { name: "swish", sounds: &["swish-tiny", "swipe-in", "swish-tiny-2"], over_voice_lu: -9.0 },
    Family { name: "pop", sounds: &["bubble-pop", "tap", "wood-tap"], over_voice_lu: -6.0 },
    Family { name: "click", sounds: &["click", "click-sharp", "tap"], over_voice_lu: -8.0 },
    Family { name: "hit", sounds: &["soft-hit", "punch"], over_voice_lu: -2.0 },
    Family { name: "boom", sounds: &["boom"], over_voice_lu: -2.0 },
    Family { name: "glitch", sounds: &["glitch", "glitch-2"], over_voice_lu: -7.0 },
    Family { name: "ding", sounds: &["ding", "success", "bell"], over_voice_lu: -7.0 },
];
const OTHER_OVER_VOICE_LU: f64 = -6.0;

fn families() -> String {
    FAMILIES.iter().map(|family| family.name).collect::<Vec<_>>().join(", ")
}

/// Something the picture does that a sound may land on.
#[derive(Clone, Debug)]
struct Moment {
    at_us: i64,
    what: String,
    family: &'static str,
    weight: u8,
}

struct Placed {
    asset: String,
    start_us: i64,
    said: Value,
}

/// What moves in the picture: transitions, hits over it, and graphics, pictures and titles as they come in.
fn moments(project: &Project) -> Vec<Moment> {
    let mut found = Vec::new();
    for (index, track) in project.tracks.iter().enumerate().filter(|(_, track)| !track.hidden && !track.is_captions()) {
        for clip in &track.clips {
            if let Some(transition) = clip.transition_in.filter(|_| index == 0)
                && let Some(family) = transition_family(transition.kind)
            {
                let what = format!("{} transition", name(&transition.kind));
                found.push(Moment { at_us: clip.start_us, what, family, weight: 3 });
            }
            let effect = clip.effects.iter().find_map(|effect| match effect.effect.as_str() {
                "flash" | "punch" | "shake" | "zoom-blur" => Some((effect.effect.clone(), "hit")),
                "glitch" | "rgb-split" => Some((effect.effect.clone(), "glitch")),
                _ => None,
            });
            if let (ClipContent::Adjustment { .. }, Some((what, family))) = (&clip.content, effect) {
                found.push(Moment { at_us: clip.start_us, what, family, weight: 4 });
            } else if index > 0 && track.kind != TrackKind::Audio {
                found.extend(entrance(clip));
            }
        }
    }
    let length = length_us(project);
    found.retain(|moment| moment.at_us < length);
    found.sort_by_key(|moment| moment.at_us);
    found
}

fn name(kind: &impl serde::Serialize) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn transition_family(kind: TransitionKind) -> Option<&'static str> {
    use TransitionKind::*;
    match kind {
        SlideLeft | SlideRight | SlideUp | SlideDown | ZoomIn | ZoomOut | Spin | CrossZoom | WhipLeft | WhipRight
        | WhipUp | WhipDown => Some("whoosh"),
        WipeLeft | WipeRight | WipeUp | WipeDown | Circle | Split => Some("swish"),
        Glitch | Mosaic => Some("glitch"),
        Dissolve | FadeBlack | FadeWhite | Blur | FilmBurn => None,
    }
}

/// A thing that comes in over the picture. It is there once a third of its entrance has played.
fn entrance(clip: &Clip) -> Option<Moment> {
    use AnimationKind::*;
    if let ClipContent::Graphic { scene, offset_us: 0, .. } = &clip.content {
        let (family, at_us) = graphic_entrance(scene).filter(|(_, at_us)| *at_us < clip.duration_us)?;
        return Some(Moment { at_us: clip.start_us + at_us, what: "graphic comes in".into(), family, weight: 2 });
    }
    let animation = clip.anim_in?;
    let family = match animation.kind {
        Pop | Bounce | ZoomIn | ZoomOut | Swing | Flip => "pop",
        SlideUp | SlideDown | SlideLeft | SlideRight | Rise | Wipe | Spin => "swish",
        Typewriter | Fade | Blur => return None,
    };
    let at_us = clip.start_us + animation.duration_us / 3;
    Some(Moment { at_us, what: format!("{} entrance", name(&animation.kind)), family, weight: 1 })
}

/// The first entrance of a graphic's scene that moves, by its preset, and when it lands.
fn graphic_entrance(scene: &Value) -> Option<(&'static str, i64)> {
    fn first(node: &Value, found: &mut Vec<(f64, &'static str)>) {
        match node {
            Value::Object(fields) => {
                if let Some(enter) = fields.get("enter") {
                    let preset = enter.as_str().or_else(|| enter["preset"].as_str()).unwrap_or_default();
                    let (at, dur) = (enter["at"].as_f64().unwrap_or(0.0), enter["dur"].as_f64().unwrap_or(0.6));
                    let family = match preset {
                        "pop" => Some("pop"),
                        "rise" | "drop" | "slide" | "grow" | "wipe" => Some("swish"),
                        _ => None,
                    };
                    found.extend(family.filter(|_| !enter["at"].is_string()).map(|family| (at + dur / 3.0, family)));
                }
                fields.values().for_each(|value| first(value, found));
            }
            Value::Array(items) => items.iter().for_each(|item| first(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    first(scene, &mut found);
    let (at, family) = found.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some((family, (at * 1e6) as i64))
}

/// The moments that get a sound when nobody chose them: the strongest first, apart from each other and from the
/// sounds already there, and no more than `per_min` a minute.
fn chosen(mut moments: Vec<Moment>, there: &[i64], length: i64, per_min: f64) -> Vec<Moment> {
    moments.sort_by_key(|moment| (std::cmp::Reverse(moment.weight), moment.at_us));
    let most = ((length as f64 / 60e6 * per_min).round() as usize).max(1).saturating_sub(there.len());
    let apart = APART_US.min((36e6 / per_min) as i64);
    let mut chosen: Vec<Moment> = Vec::new();
    for moment in moments {
        let near = |at: i64| (at - moment.at_us).abs() < apart;
        if chosen.len() < most && !there.iter().any(|&at| near(at)) && !chosen.iter().any(|c| near(c.at_us)) {
            chosen.push(moment);
        }
    }
    chosen.sort_by_key(|moment| moment.at_us);
    chosen
}

fn place_effects(
    trial: &mut Trial,
    ask: &MixSound,
    length: i64,
    voice_lufs: Option<f64>,
    cache: &Path,
    going: Going,
) -> Result<(Vec<Placed>, Vec<Value>)> {
    let moments = moments(&trial.project);
    let mut wanted: Vec<(Moment, String)> = Vec::new();
    for effect in &ask.effects {
        ensure!((0..length).contains(&effect.at_us), "INVALID_RANGE: at_us must be inside 0..{length}");
        let cuts = trial.project.tracks.first().into_iter().flat_map(|track| &track.clips).skip(1);
        let cuts = cuts.map(|clip| (clip.start_us, "cut".to_owned()));
        let near = moments.iter().map(|moment| (moment.at_us, moment.what.clone())).chain(cuts);
        let near = near.filter(|(at, _)| (at - effect.at_us).abs() <= SNAP_US);
        let (at_us, what) =
            near.min_by_key(|(at, _)| (at - effect.at_us).abs()).unwrap_or((effect.at_us, String::new()));
        wanted.push((Moment { at_us, what, family: "", weight: 0 }, effect.sound.trim().to_lowercase()));
    }
    if let Some(per_min) = ask.auto_effects.filter(|&per_min| per_min > 0.0) {
        let kinds = &ask.effect_kinds;
        let moments = moments.into_iter().filter(|m| kinds.is_empty() || kinds.iter().any(|kind| kind == m.family));
        let library = sounding(&trial.project).filter(|(track, _, asset)| {
            track.kind == TrackKind::Audio && asset.kind == AssetKind::Audio && asset.duration_us < SONG_US
        });
        let there: Vec<i64> =
            library.map(|(_, clip, _)| clip.start_us).chain(wanted.iter().map(|(moment, _)| moment.at_us)).collect();
        wanted.extend(
            chosen(moments.collect(), &there, length, per_min).into_iter().map(|m| (m.clone(), m.family.to_owned())),
        );
    }
    wanted.sort_by_key(|(moment, _)| moment.at_us);
    let reference = voice_lufs.unwrap_or(ALONE_LUFS - 4.0);
    let lane = new_id();
    let (mut assets, mut clips, mut placed) = (Vec::<Asset>::new(), Vec::new(), Vec::new());
    let mut already = Vec::new();
    let mut used = std::collections::HashMap::<&str, usize>::new();
    for (moment, sound) in &wanted {
        going()?;
        let family = FAMILIES.iter().find(|family| family.name == sound);
        let id = match family {
            Some(family) => {
                let turn = used.entry(family.name).or_default();
                *turn += 1;
                format!("nuzky:{}", family.sounds[(*turn - 1) % family.sounds.len()])
            }
            None => sound.clone(),
        };
        let over_db = ask.effects_db.unwrap_or(0.0);
        let same: Vec<String> = match family {
            Some(family) => family.sounds.iter().map(|sound| format!("nuzky:{sound}")).collect(),
            None => vec![id.clone()],
        };
        let same: Vec<&str> =
            same.iter().filter_map(|id| Some(sounds::existing(&trial.project.assets, id)?.id.as_str())).collect();
        let there = sounding(&trial.project).find(|(track, clip, asset)| {
            track.kind == TrackKind::Audio
                && same.contains(&asset.id.as_str())
                && (clip.start_us..clip.end_us()).contains(&moment.at_us)
        });
        if let Some((clip_id, asset)) = there.map(|(_, clip, asset)| (clip.id.clone(), asset.clone())) {
            if ask.effects_db.is_some() {
                let volume = effect_volume(&asset, family, reference, over_db, cache, going)?.map(|(volume, _)| volume);
                trial.set(|clip| clip.id == clip_id, |v, _| *v = volume.unwrap_or(*v))?;
            }
            already.push(json!({"at_us": moment.at_us, "sound": asset.name, "already_there": true}));
            continue;
        }
        let known = sounds::existing(&trial.project.assets, &id).or_else(|| sounds::existing(&assets, &id)).cloned();
        let asset = match known {
            Some(asset) => asset,
            None => {
                ensure!(
                    id.contains(':'),
                    "SOUND_UNKNOWN: {id:?} is none of {}, nor an id from search_sounds",
                    families()
                );
                let asset = sounds::asset(&id, cache, || going().is_err(), |_| {})?;
                assets.push(asset.clone());
                asset
            }
        };
        let Some((volume, hit)) = effect_volume(&asset, family, reference, over_db, cache, going)? else { continue };
        let start = moment.at_us - hit.at_us;
        let piece = Piece {
            lane: 0,
            start_us: start.max(0),
            source_us: (-start).max(0),
            length_us: (asset.duration_us - (-start).max(0)).min(length - start.max(0)),
            fade_in_us: 0,
            fade_out_us: 0,
        };
        let mut said = json!({"at_us": moment.at_us, "sound": asset.name});
        if !moment.what.is_empty() {
            said["on"] = json!(moment.what);
        }
        if asset.credit.as_ref().is_some_and(|c| c.license == nuzky_engine::model::License::CcBy) {
            said["needs_credit"] = json!(asset.credit);
        }
        clips.push(copied(&asset, &piece, volume, 0.0, &lane, false));
        placed.push(Placed { asset: asset.id.clone(), start_us: piece.start_us, said });
    }
    if !clips.is_empty() {
        let mut edits = Vec::new();
        if !assets.is_empty() {
            edits.push(EditCmd::AddAssets { assets });
        }
        let at_us = clips.iter().map(|copied| copied.clip.start_us).min().unwrap_or(0);
        edits.push(EditCmd::PasteClips { clips, at_us });
        trial.apply(edits)?;
    }
    Ok((placed, already))
}

/// How loud to play an effect so that it hits as loud against the voice as its family does, and where it hits.
fn effect_volume(
    asset: &Asset,
    family: Option<&Family>,
    reference: f64,
    over_db: f64,
    cache: &Path,
    going: Going,
) -> Result<Option<(f32, Hit)>> {
    let pcm = nuzky_engine::audio::ensure_pcm(cache, asset, |_| going())?;
    let over = family.map_or(OTHER_OVER_VOICE_LU, |family| family.over_voice_lu) + over_db;
    let volume = |hit: &Hit| db_to_gain(reference + over - hit.lufs).min(0.7 / hit.peak.max(0.01)).min(4.0);
    Ok(hit(&blocks(&pcm, going)?).map(|hit| (volume(&hit), hit)))
}

struct Hit {
    at_us: i64,
    /// Loudness of the loudest tenth of a second.
    lufs: f64,
    peak: f32,
}

/// Where a sound hits: the first moment about as loud as its loudest, which is the attack of a knock and the middle of
/// a whoosh.
fn hit(blocks: &[Block]) -> Option<Hit> {
    let beginning = &blocks[..blocks.len().min(HIT_WITHIN)];
    let smooth = |at: usize| {
        let near = &beginning[at.saturating_sub(1)..(at + 2).min(beginning.len())];
        near.iter().map(|b| b[0] as f64).sum::<f64>() / near.len() as f64
    };
    let loudest = (0..beginning.len()).map(smooth).fold(0.0, f64::max);
    let at = (0..beginning.len()).find(|&at| smooth(at) >= loudest / 2.0).filter(|_| loudest > 1e-9)?;
    let tenth = beginning.windows(10.min(beginning.len()).max(1));
    let power = tenth.map(|w| w.iter().map(|b| b[0] as f64).sum::<f64>() / w.len() as f64).fold(0.0, f64::max);
    let peak = beginning.iter().fold(0f32, |most, block| most.max(block[1]));
    Some(Hit { at_us: at as i64 * 10_000 + 5_000, lufs: power_lufs(power), peak })
}

// ---------- Whether the words are understood ----------

/// A part of the sound of the timeline, measured.
struct Heard {
    blocks: Vec<Block>,
    bands: BandLevels,
}

impl Heard {
    fn of(project: &Project, cache: &Path, length: i64, going: Going) -> Result<Self> {
        let mut mixer = Mixer::new(cache.to_path_buf());
        let mut heard = Heard { blocks: Vec::new(), bands: BandLevels::default() };
        let frames = us_to_samples(length);
        let mut buffer = vec![0f32; SAMPLE_RATE as usize * 5 * CHANNELS];
        let mut at = 0;
        while at < frames {
            going()?;
            let count = (frames - at).min((buffer.len() / CHANNELS) as i64);
            let part = &mut buffer[..count as usize * CHANNELS];
            mixer.mix(project, at, part);
            heard.blocks.extend(level::blocks_of(part));
            heard.bands.push(part);
            at += count;
        }
        Ok(heard)
    }
}

/// The project with only the sound of `speakers`, or with only the rest of it, which still ducks under them.
fn only(project: &Project, speakers: &[&str], speech: bool) -> Project {
    const SILENT: f32 = 1e-7;
    let mut project = project.clone();
    for clip in project.tracks.iter_mut().flat_map(|track| &mut track.clips) {
        let ClipContent::Media { asset_id, volume, duck_db, .. } = &mut clip.content else { continue };
        let speaks = speakers.contains(&asset_id.as_str()) && *duck_db == 0.0;
        if *volume > 0.0 && speaks != speech {
            *volume = if speech { 0.0 } else { SILENT };
        }
    }
    project
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    start_us: i64,
    end_us: i64,
    /// Its word, when there is a transcript.
    word: Option<usize>,
}

fn spans(words: &[TimelineWord], length: i64) -> Vec<Span> {
    if words.is_empty() {
        let piece = |start_us| Span { start_us, end_us: (start_us + PIECE_US).min(length), word: None };
        return (0..length).step_by(PIECE_US as usize).map(piece).collect();
    }
    let span = |(i, word): (usize, &TimelineWord)| Span { start_us: word.start_us, end_us: word.end_us, word: Some(i) };
    words.iter().enumerate().map(span).collect()
}

fn judge(spans: &[Span], speech: &Heard, rest: &Heard) -> Vec<(Span, f64)> {
    let index = |span: &Span| Some((*span, clarity(&speech.bands, &rest.bands, span.start_us, span.end_us)?));
    spans.iter().filter_map(index).collect()
}

fn said_clarity(project: &Project, covered: &[Span], speakers: &[&str]) -> Value {
    let mut ranges: Vec<(i64, i64, Option<usize>, Option<usize>)> = Vec::new();
    for span in covered {
        match ranges.last_mut() {
            Some(last) if span.start_us - last.1 < PIECE_US => (last.1, last.3) = (span.end_us, span.word),
            _ => ranges.push((span.start_us, span.end_us, span.word, span.word)),
        }
    }
    let by = |from: i64, to: i64| {
        let mut names: Vec<&str> = sounding(project)
            .filter(|(_, clip, asset)| {
                !speakers.contains(&asset.id.as_str()) && clip.start_us < to && from < clip.end_us()
            })
            .map(|(_, _, asset)| asset.name.as_str())
            .collect();
        names.dedup();
        names.join(", ")
    };
    let ranges: Vec<Value> = ranges
        .iter()
        .take(12)
        .map(|&(from, to, first, last)| {
            let mut said = json!({"range_us": [from, to], "under": by(from, to)});
            if let (Some(first), Some(last)) = (first, last) {
                said["words"] = json!([first, last]);
            }
            said
        })
        .collect();
    if ranges.is_empty() { json!("every word is clear") } else { json!({"hard_to_understand": ranges}) }
}

fn percentile(mut values: Vec<f64>, share: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(((values.len().max(1) - 1) as f64 * share).round() as usize).copied().unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beats(bpm: f64, song: i64) -> Beats {
        let beat = 60e6 / bpm;
        let beats_us = (0..).map(|i| 500_000 + (i as f64 * beat) as i64).take_while(|&t| t < song).collect();
        let (drops, sections) = (Vec::new(), Vec::new());
        Beats { bpm, confidence: 0.8, beats_us, first_downbeat: 0, steady_from_us: 8_000_000, drops, sections }
    }

    #[test]
    fn a_short_song_goes_on_in_bars_until_the_video_ends() {
        let (song, length) = (40_000_000, 130_000_000);
        assert_eq!(pieces(song, None, 30_000_000).len(), 1);
        let looped = pieces(song, Some(&beats(120.0, song)), length);
        assert_eq!((looped[0].start_us, looped[0].source_us), (0, 0));
        assert!(looped.windows(2).all(|p| p[0].start_us + p[0].length_us == p[1].start_us && p[0].lane == p[1].lane));
        assert_eq!(looped.last().map(|p| p.start_us + p.length_us), Some(length));
        // Each piece starts on the bar the one before would have played next: four bars of 2 s apart.
        let end = looped[0].length_us;
        assert_eq!((end - looped[1].source_us) % 8_000_000, 0, "{looped:?}");
        assert!(end <= song - ENDING_US);
        // Without a beat the song fades into its beginning on the other lane.
        let faded = pieces(song, None, length);
        assert!(faded.windows(2).all(|p| p[0].lane != p[1].lane
            && p[0].start_us + p[0].length_us - p[1].start_us == CROSSFADE_US
            && (p[0].fade_out_us, p[1].fade_in_us) == (CROSSFADE_US, CROSSFADE_US)));
        assert_eq!(faded.last().map(|p| p.start_us + p.length_us), Some(length));
        assert!(faded.iter().all(|p| p.length_us <= song));
    }

    #[test]
    fn a_hit_is_the_attack_of_a_knock_and_the_middle_of_a_whoosh() {
        let block = |level: f32| [level * level, level];
        let knock: Vec<Block> = (0..40).map(|i| block(if i < 3 { 0.0 } else { 0.8f32.powi(i - 3) })).collect();
        assert!((20_000..50_000).contains(&hit(&knock).unwrap().at_us));
        let whoosh: Vec<Block> = (0..70i32).map(|i| block(0.5 * (-((i - 35) as f32 / 10.0).powi(2)).exp())).collect();
        let at = hit(&whoosh).unwrap().at_us;
        assert!((290_000..360_000).contains(&at), "{at}");
        assert!(hit(&[[0.0; 2]; 30]).is_none());
    }

    #[test]
    fn music_stays_audible_in_a_loud_place_and_under_the_voice() {
        let word = |i: i64| TimelineWord {
            start_us: i * 1_000_000,
            end_us: i * 1_000_000 + 400_000,
            text: "word".into(),
            probability: 1.0,
            clip_id: "clip".into(),
            asset_id: "talk".into(),
            source_start_us: i * 1_000_000,
        };
        let words: Vec<TimelineWord> = (0..10).filter(|i| !(4..7).contains(i)).map(word).collect();
        let sound = |said: f64, between: f64| -> Vec<Block> {
            let level = |lufs: f64| 10f64.powf((lufs + 0.691) / 10.0) as f32;
            let spoken = |i: i64| words.iter().any(|word| (word.start_us..word.end_us).contains(&(i * 10_000)));
            (0..1_000).map(|i| [level(if spoken(i) { said } else { between }), 0.0]).collect()
        };
        let voiced = |place: f64| {
            let speech = sound(-18.0, place);
            Voiced::of(&speech, &speech, &words, &[(0, 10_000_000)]).unwrap()
        };
        let (quiet, loud, louder) = (voiced(-60.0), voiced(-26.0), voiced(-20.0));
        assert!((loud.lufs + 18.0).abs() < 0.1 && (loud.place.unwrap() + 26.0).abs() < 0.1, "{loud:?}");
        assert_eq!(quiet.music().1, DUCK_DB);
        assert!((quiet.music().0 - MUSIC_UNDER_LU).abs() < 0.1, "{:?}", quiet.music());
        for place in [loud, louder] {
            let (under, duck) = place.music();
            assert!(under >= 2.0 && under + f64::from(duck) >= 9.9, "{place:?} {under} {duck}");
        }
        assert!(loud.lufs - loud.music().0 > loud.place.unwrap() + 2.0, "{:?}", loud.music());
        let whole = [(0, 10_000_000)];
        let roar = sound(-18.0, -26.0);
        assert_eq!(hides(&roar, &sound(-32.0, -23.0), &words, &whole), None);
        assert!(hides(&roar, &sound(-46.0, -40.0), &words, &whole).unwrap().starts_with("also between"));
        assert!(hides(&roar, &sound(-46.0, -23.0), &words, &whole).unwrap().starts_with("under the words"));
        assert_eq!(Voiced::of(&roar, &roar, &[], &whole).unwrap().place, None);
        let mut intro = sound(-32.0, -23.0);
        intro[600..].fill([0.0; 2]);
        assert_eq!(hides(&roar, &intro, &words, &[(0, 6_000_000)]), None);
        let tight: Vec<TimelineWord> = (0..25)
            .map(|i| TimelineWord { start_us: i * 400_000, end_us: i * 400_000 + 300_000, ..words[0].clone() })
            .collect();
        let cut = |place: f64| -> Vec<Block> {
            let level = |lufs: f64| 10f64.powf((lufs + 0.691) / 10.0) as f32;
            (0..1_000).map(|i| [level(if i % 40 < 30 { -18.0 } else { place }), 0.0]).collect()
        };
        let roaring = Voiced::of(&cut(-26.0), &cut(-26.0), &tight, &whole).unwrap();
        assert!((roaring.place.unwrap() + 26.0).abs() < 0.1, "{roaring:?}");
        assert!(hides(&cut(-26.0), &[roar[50].map(|power| power / 100.0); 1_000], &tight, &whole).is_some());
        assert_eq!(Voiced::of(&cut(-60.0), &cut(-60.0), &tight, &whole).unwrap().music().1, DUCK_DB);
        let mut then_street = sound(-18.0, -60.0);
        then_street.extend([roar[50]; 1_500]);
        let talk = Voiced::of(&then_street, &then_street, &words, &whole).unwrap();
        assert!(talk.place.unwrap() < -50.0, "{talk:?}");
    }

    #[test]
    fn few_moments_get_a_sound_and_the_strongest_win() {
        let moment = |at_us, weight| Moment { at_us, what: String::new(), family: "pop", weight };
        let moments = vec![moment(1_000_000, 1), moment(2_000_000, 4), moment(9_000_000, 1), moment(10_000_000, 2)];
        let times = |there: &[i64], length| -> Vec<i64> {
            chosen(moments.clone(), there, length, 10.0).iter().map(|m| m.at_us).collect()
        };
        assert_eq!(times(&[], 30_000_000), [2_000_000, 10_000_000]);
        assert_eq!(times(&[9_500_000], 30_000_000), [2_000_000]);
        assert_eq!(times(&[], 5_000_000), [2_000_000]);
    }

    #[test]
    fn what_moves_is_a_moment_and_captions_and_dissolves_are_not() {
        let mut project = Project::new("moments");
        let clip = |start_us, content: Value, more: Value| -> Clip {
            let mut clip = json!({"id": new_id(), "startUs": start_us, "durationUs": 2_000_000, "content": content});
            more.as_object().unwrap().iter().for_each(|(name, value)| clip[name] = value.clone());
            serde_json::from_value(clip).unwrap()
        };
        let media = json!({"type": "media", "assetId": "a", "sourceInUs": 0});
        let transition = |kind: &str| json!({"transitionIn": {"kind": kind, "durationUs": 500_000}});
        project.tracks[0].clips = vec![
            clip(0, media.clone(), json!({})),
            clip(2_000_000, media.clone(), transition("whipLeft")),
            clip(4_000_000, media.clone(), transition("dissolve")),
        ];
        let overlay = Track {
            id: "over".into(),
            kind: TrackKind::Video,
            clips: vec![
                clip(1_000_000, media, json!({"animIn": {"kind": "pop", "durationUs": 300_000}})),
                clip(
                    5_000_000,
                    json!({"type": "graphic", "sceneUs": 2_000_000, "scene": {"root": {"type": "stack", "children": [
                        {"type": "text", "enter": "fade"}, {"type": "text", "enter": {"preset": "rise", "at": 0.3, "dur": 0.6}}]}}}),
                    json!({}),
                ),
            ],
            ..project.tracks[0].clone()
        };
        project.tracks.push(overlay);
        let found: Vec<_> = moments(&project).into_iter().map(|m| (m.at_us, m.family)).collect();
        assert_eq!(found, [(1_100_000, "pop"), (2_000_000, "whoosh"), (5_500_000, "swish")]);
    }

    #[test]
    fn a_clean_recording_needs_nothing_and_a_bad_one_the_least_that_helps() {
        let clean = VoiceCheck {
            speech_lufs: -18.0,
            noise_under_lu: None,
            reverb_s: Some(0.3),
            drift_lu: 4.0,
            clipped_per_min: 0.0,
            spectrum: None,
        };
        assert!(needs(&clean, None).0.is_empty() && needs(&clean, None).1.is_empty());
        let (problems, set) =
            needs(&VoiceCheck { noise_under_lu: Some(15.0), reverb_s: Some(0.9), ..clean }, Some(Mono::Left));
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert_eq!(Value::Object(set), json!({"mono": "left", "cleanVoice": true, "dereverb": 0.8}));
    }
}
