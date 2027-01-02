//! Where transcript words are heard on the timeline. Words belong to media files and are timed
//! in the file's own time; they are placed through the clips that play them, so cuts, speed
//! changes, undo and redo never make a transcript wrong.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::audio::has_audio;
use crate::model::{Asset, AssetKind, Clip, ClipContent, Project, Stem, Track};
use crate::retime::Retime;

/// A recognised word, timed in its media file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    /// Mean probability of the constituent text tokens, not calibrated confidence.
    pub probability: f32,
}

/// A word where it is heard on the timeline.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineWord {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    pub probability: f32,
    pub clip_id: String,
    pub asset_id: String,
    /// Where the word starts in its media file.
    pub source_start_us: i64,
}

/// How long the id is in the name of a file the user added to the sound library.
pub const OWN_ID_CHARS: usize = 32;

/// `own-<id>.mp3`, a song or an effect the user added to the sound library, in whatever folder: a project copied to
/// another device brings the file along under its name.
fn added_to_library(name: &str) -> bool {
    let id = name.strip_prefix("own-").and_then(|rest| rest.split('.').next()).unwrap_or_default();
    id.len() == OWN_ID_CHARS && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The YouTube video a sound file is a song of, by its name: `youtube-<id>.m4a`, or `youtube-<id>-silent.flac`, the
/// silence that keeps the place of a song this device does not have, for which the second is true.
pub fn song_named(name: &str) -> Option<(&str, bool)> {
    const ID_CHARS: usize = 11;
    let named = name.strip_prefix("youtube-")?.split('.').next()?;
    let id = named.get(..ID_CHARS)?;
    let silent = match &named[ID_CHARS..] {
        "" => false,
        "-silent" => true,
        _ => return None,
    };
    id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_').then_some((id, silent))
}

/// The YouTube video the sound is a song of, and whether it is only the silence in its place. A project says so by the
/// file's name alone, in whatever folder, as a project copied to another device keeps the name and no more.
pub fn youtube_song(asset: &Asset) -> Option<(&str, bool)> {
    let name = Path::new(&asset.path).file_name()?.to_str()?;
    (asset.kind == AssetKind::Audio).then(|| song_named(name)).flatten()
}

/// Whether the path is of a sound that is music or an effect: told apart by the folder Nuzky keeps it in or its name.
pub fn is_music(path: &Path) -> bool {
    let folder = path.parent().and_then(Path::file_name).and_then(|n| n.to_str());
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let kept = ["youtube-", "openai-", "openrouter-", "elevenlabs-"].iter().any(|source| name.starts_with(source));
    (folder == Some("sounds") && kept)
        || folder == Some("plugin-files")
        || added_to_library(name)
        || song_named(name).is_some()
}

/// The file may hold speech: a video with sound, or the user's own sound file, such as a recorded
/// voice-over. Sounds from the sound library are music or effects: the credited ones, music from
/// YouTube, those AI made, those the user added there and a plugin's own sounds, read from the path alone since the
/// mix asks for every buffer.
pub fn speaks(asset: &Asset) -> bool {
    has_audio(asset)
        && (asset.kind == AssetKind::Video || (asset.credit.is_none() && !is_music(Path::new(&asset.path))))
}

/// The clip plays speech: a file that `speaks` on an unmuted track, not silenced. Detached sound
/// counts; the silenced video it came from and the background split from a voice do not.
pub fn is_heard(project: &Project, track: &Track, clip: &Clip) -> bool {
    let ClipContent::Media { asset_id, volume, stem, .. } = &clip.content else { return false };
    *stem != Stem::Background && !track.muted && *volume > 0.0 && project.asset(asset_id).is_some_and(speaks)
}

fn heard_clips(project: &Project) -> impl Iterator<Item = &Clip> {
    project.tracks.iter().flat_map(move |t| t.clips.iter().filter(move |c| is_heard(project, t, c)))
}

pub struct ByMiddle<'a> {
    words: &'a [Word],
    in_order: bool,
}

impl<'a> ByMiddle<'a> {
    pub fn new(words: &'a [Word]) -> Self {
        Self { words, in_order: words.is_sorted_by_key(|w| w.start_us + w.end_us) }
    }

    pub fn within(&self, from: f64, to: f64) -> impl Iterator<Item = &'a Word> + use<'a> {
        let middle = |w: &Word| (w.start_us + w.end_us) as f64 / 2.0;
        let words = if self.in_order {
            let rest = &self.words[self.words.partition_point(|w| middle(w) < from)..];
            &rest[..rest.partition_point(|w| middle(w) < to)]
        } else {
            self.words
        };
        words.iter().filter(move |w| (from..to).contains(&middle(w)))
    }
}

/// Words of every heard clip in timeline order, from transcripts keyed by asset id. A word
/// belongs to the clip whose source range holds its midpoint, so a word cut in two stays with
/// the side that has most of it; its times are clamped to that clip. A clip played backwards says no
/// words, and one on a speed ramp places them where the ramp plays them.
pub fn map_words(project: &Project, transcripts: &HashMap<String, Vec<Word>>) -> Vec<TimelineWord> {
    let transcripts: HashMap<&str, ByMiddle> =
        transcripts.iter().map(|(asset, words)| (asset.as_str(), ByMiddle::new(words))).collect();
    let mut out = Vec::new();
    for clip in heard_clips(project) {
        let ClipContent::Media { asset_id, source_in_us, speed, .. } = &clip.content else { continue };
        let Some(words) = transcripts.get(asset_id.as_str()) else { continue };
        let Some(map) = Retime::of(clip).filter(|map| !map.reverse()) else { continue };
        let source_end = *source_in_us as f64 + clip.duration_us as f64 * *speed as f64;
        let to_timeline = |t: i64| clip.start_us + map.offset_of(t as f64).round() as i64;
        for word in words.within(*source_in_us as f64, source_end) {
            out.push(TimelineWord {
                start_us: to_timeline(word.start_us).max(clip.start_us),
                end_us: to_timeline(word.end_us).min(clip.end_us()),
                text: word.text.clone(),
                probability: word.probability,
                clip_id: clip.id.clone(),
                asset_id: asset_id.clone(),
                source_start_us: word.start_us,
            });
        }
    }
    // Stable, so words heard at the same moment keep the order of their tracks.
    out.sort_by_key(|w| (w.start_us, w.end_us));
    out
}

/// Changes whenever `map_words` could place a word differently, and stays the same through edits
/// that leave the heard clips alone, such as text, transforms, grading or volume above zero.
/// Comparable within one process only.
pub fn speech_layout_key(project: &Project) -> String {
    let mut hasher = DefaultHasher::new();
    for clip in heard_clips(project) {
        if let ClipContent::Media { asset_id, source_in_us, speed, reverse, ramp, .. } = &clip.content {
            (asset_id, clip.start_us, clip.end_us(), source_in_us, speed.to_bits(), reverse).hash(&mut hasher);
            ramp.iter().for_each(|p| (p.at.to_bits(), p.speed.to_bits()).hash(&mut hasher));
        }
    }
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{EditCmd, TimeRange};
    use crate::model::{BOX_RADIUS, TextAlign, TextStyle, Transform};

    const S: i64 = 1_000_000;

    fn asset(id: &str, kind: AssetKind) -> Asset {
        Asset {
            id: id.into(),
            name: id.into(),
            path: format!("/tmp/{id}"),
            kind,
            duration_us: 10 * S,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            ..Asset::default()
        }
    }

    /// A 10 s talking-head video with a word every second ("w0" at 0.2–0.6 s, "w1" at 1.2–1.6 s…).
    fn talk() -> (Project, HashMap<String, Vec<Word>>) {
        let mut p = Project::new("speech");
        // Music from YouTube, kept in the sound library.
        let song = Asset { path: "/data/nuzky/sounds/youtube-song.m4a".into(), ..asset("song", AssetKind::Audio) };
        p.apply(EditCmd::AddAssets { assets: vec![asset("v", AssetKind::Video), song] }).unwrap();
        p.apply(EditCmd::AddClip { asset_id: "v".into(), start_us: None, track_id: None }).unwrap();
        let words = (0..10)
            .map(|i| Word {
                start_us: i * S + 200_000,
                end_us: i * S + 600_000,
                text: format!("w{i}"),
                probability: 1.0,
            })
            .collect();
        (p, HashMap::from([("v".to_string(), words)]))
    }

    fn placed(p: &Project, words: &HashMap<String, Vec<Word>>) -> Vec<(String, i64)> {
        map_words(p, words).into_iter().map(|w| (w.text, w.start_us)).collect()
    }

    fn ripple(p: &mut Project, start_us: i64, end_us: i64) {
        p.apply(EditCmd::RippleDeleteRanges {
            ranges: vec![TimeRange { start_us, end_us }],
            keep_track_ids: Some(vec![]),
        })
        .unwrap();
    }

    fn main_id(p: &Project, i: usize) -> String {
        p.tracks[0].clips[i].id.clone()
    }

    #[test]
    fn detached_sound_is_heard_once_and_moves_its_words() {
        let (mut p, words) = talk();
        let video = main_id(&p, 0);
        let sound = p.apply(EditCmd::DetachAudio { clip_id: video }).unwrap().select[0].clone();
        assert_eq!(placed(&p, &words).len(), 10);
        let before = speech_layout_key(&p);
        p.apply(EditCmd::MoveClip { clip_id: sound.clone(), track_id: None, start_us: S, new_track: None }).unwrap();
        assert_eq!(placed(&p, &words)[0], ("w0".into(), 1_200_000));
        assert_ne!(speech_layout_key(&p), before);
        assert!(map_words(&p, &words).iter().all(|w| w.clip_id == sound));
    }

    #[test]
    fn muted_silenced_and_music_clips_say_nothing() {
        let (mut p, words) = talk();
        p.apply(EditCmd::AddClip { asset_id: "song".into(), start_us: Some(0), track_id: None }).unwrap();
        let song_words = HashMap::from([("song".to_string(), words["v"].clone())]);
        assert!(map_words(&p, &song_words).is_empty());
        // The user's own song in a project copied from their phone.
        let own = format!("/data/nuzky/media/a1/own-{}.mp3", "0a".repeat(OWN_ID_CHARS / 2));
        assert!(!speaks(&Asset { path: own, ..asset("own", AssetKind::Audio) }));
        for (name, music) in [
            ("youtube-dQw4w9WgXcQ.m4a", true),
            ("youtube-dQw4w9WgXcQ-silent.flac", true),
            ("youtube-interview.wav", false),
            ("youtube-dQw4w9WgXcQ-part2.wav", false),
        ] {
            let path = format!("/data/nuzky/media/a1/{name}");
            assert_eq!(speaks(&Asset { path: path.clone(), ..asset("s", AssetKind::Audio) }), !music, "{name}");
            assert!(speaks(&Asset { path, ..asset("s", AssetKind::Video) }), "a video of that name");
        }
        p.apply(EditCmd::UpdateTrack {
            track_id: "main".into(),
            muted: Some(true),
            hidden: None,
            keep_in_place: None,
            locked: None,
        })
        .unwrap();
        assert!(map_words(&p, &words).is_empty());
    }

    #[test]
    fn the_key_changes_only_when_speech_moves() {
        let (mut p, _) = talk();
        let key = speech_layout_key(&p);
        let style = TextStyle {
            font_family: None,
            font_size: 64.0,
            color: "#ffffff".into(),
            bold: false,
            font_weight: None,
            stroke_width: 0.0,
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
            language: None,
            arrive_from: None,
            word_fade: false,
        };
        p.apply(EditCmd::AddText {
            start_us: 0,
            text: "Title".into(),
            style,
            duration_us: None,
            transform: None,
            anim_in: None,
            anim_out: None,
        })
        .unwrap();
        let video = main_id(&p, 0);
        let zoom = Transform { scale: 1.2, ..Transform::default() };
        p.apply(EditCmd::UpdateClip {
            clip_id: video,
            transform: Some(zoom),
            volume: Some(0.5),
            text: None,
            style: None,
            speed: None,
            keep_pitch: None,
            reverse: None,
            ramp: None,
            adjust: None,
            fade_in_us: None,
            fade_out_us: None,
            clean_voice: None,
            dereverb: None,
            normalize: None,
            leveler: None,
            voice_effect: None,
            equalizer: None,
            room: None,
            shape: None,
            duck_db: None,
            mono: None,
            background: None,
            eye_contact: None,
            stabilize: None,
            enhance: None,
            chroma_key: None,
            cutout: None,
            log: None,
            lut: None,
            shape_style: None,
            flip_horizontal: None,
            flip_vertical: None,
        })
        .unwrap();
        assert_eq!(speech_layout_key(&p), key);
        ripple(&mut p, 0, S);
        assert_ne!(speech_layout_key(&p), key);
    }
}
