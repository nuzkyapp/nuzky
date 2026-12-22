//! Timelines cut in other editors, read into one neutral model, whichever editor made them, and that
//! model written for other editors to open. Each format reads its files into an `ImportedTimeline`
//! and says in plain words what it did not read; writing says what the format has no place for.
//! A timeline file comes from anyone: reading opens only that file and what lies beside it, never
//! the media it names nor the network, and a broken file is an error, never a crash.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

pub mod capcut;
pub mod fcpxml;
pub mod otio;
mod rate;
pub mod xmeml;
mod xml;

/// A larger file is not a timeline.
const MAX_FILE: u64 = 64 << 20;
/// How far a time written on frames and read back can be off: a microsecond, and half a microsecond per unit of speed.
const READ_BACK_US: f64 = 10.0;

/// The files other editors read a timeline from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// OpenTimelineIO's own JSON (.otio): DaVinci Resolve, Premiere Pro 26.5 and later, Kdenlive, and Nuzky.
    Otio,
    /// Final Cut Pro XML 1.10 (.fcpxml): Final Cut Pro and DaVinci Resolve.
    Fcpxml,
    /// Final Cut Pro 7 XML (.xml), which Premiere Pro reads in every version.
    Xmeml,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Otio => "otio",
            Format::Fcpxml => "fcpxml",
            Format::Xmeml => "xml",
        }
    }

    /// The format a file of this name is written in.
    pub fn of(path: &Path) -> Option<Format> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "otio" => Some(Format::Otio),
            "fcpxml" => Some(Format::Fcpxml),
            "xml" => Some(Format::Xmeml),
            _ => None,
        }
    }
}

/// A timeline written for another editor, and one line for each kind of thing in it the format has no place for.
#[derive(Clone, Debug)]
pub struct Written {
    pub text: String,
    pub unwritten: Vec<String>,
}

/// `timeline` as `format` holds it. Its times land on its frames, as editors keep them.
pub fn write(timeline: &ImportedTimeline, format: Format) -> Result<Written> {
    ensure!(timeline.fps.is_some_and(|f| f.is_finite() && f > 0.0), "A timeline is written at a frame rate");
    match format {
        Format::Otio => otio::write(timeline),
        Format::Fcpxml => Ok(fcpxml::write(timeline)),
        Format::Xmeml => Ok(xmeml::write(timeline)),
    }
}

/// A media file a timeline plays, as an editor needs to know it to find and place the file. Only written:
/// reading a timeline leaves `ImportedTimeline::media` empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Media {
    /// Absolute, or from the timeline file's folder, as clips name it in `MediaClip::path`.
    pub path: PathBuf,
    pub name: String,
    /// 0 for a still picture.
    pub duration_us: i64,
    /// Frames per second of its picture, when it moves.
    pub fps: Option<f64>,
    /// Width and height of its picture as it shows, turned upright; none for sound alone.
    pub size: Option<(u32, u32)>,
    pub still: bool,
    /// Channels of its sound; 0 for none.
    pub channels: u16,
    /// Where its timecode starts, from which editors count its time; 0 without one.
    pub timecode_us: i64,
}

/// A media clip placed on whole frames of the timeline, as writing it needs.
pub(crate) struct Placed<'a> {
    pub clip: &'a MediaClip,
    pub media: Option<&'a Media>,
    /// Frames on the timeline, `end` after the last.
    pub start: i64,
    pub end: i64,
    /// Where it starts in its file, from the file's first frame, exactly as it was cut.
    pub source_in_us: i64,
    /// Where the file's timecode starts, in frames of the timeline's rate.
    pub timecode: i64,
    /// How long the file is, in whole frames of the timeline's rate, one more for a part of one.
    pub media_frames: i64,
}

impl Placed<'_> {
    pub fn duration(&self) -> i64 {
        self.end - self.start
    }

    /// Whether its file has sound it plays: a still or a frozen frame has none.
    pub fn sounds(&self) -> bool {
        self.media.is_some_and(|m| m.channels > 0 && !m.still) && self.clip.speed != 0.0 && !self.clip.still
    }

    pub fn still(&self) -> bool {
        self.clip.still || self.media.is_some_and(|m| m.still)
    }

    /// Where it starts in its file and how fast it plays it, as editors that hold no frame read it: a still from its
    /// start at its own pace, a frozen frame from just after the start of the frame it holds, so slowly that its whole
    /// length stays in the first half of that frame, which an editor showing the frame a time is in and one showing
    /// the nearest frame both show.
    pub fn timing(&self, rate: rate::Rate) -> (f64, f64) {
        if self.still() {
            return (0.0, 1.0);
        }
        if self.clip.speed > 0.0 {
            return (self.source_in_us as f64, self.clip.speed);
        }
        let file = rate::Rate::of(self.media.and_then(|m| m.fps).filter(|f| *f > 0.0).unwrap_or(rate.fps()));
        let frame_us = 1e6 / file.fps();
        let held = file.frame_at(self.source_in_us) as f64 * frame_us;
        let length_us = self.duration() as f64 * 1e6 / rate.fps();
        (held + frame_us * 0.05, frame_us * 0.4 / length_us)
    }

    /// Its linear gain: 0 on a muted track.
    pub fn gain(&self, track: &Track) -> f32 {
        if track.muted { 0.0 } else { self.clip.volume.filter(|v| v.is_finite()).unwrap_or(1.0).max(0.0) }
    }
}

/// The clips of `track` that play a file, in timeline order, each on whole frames of `rate`: a clip shorter than
/// half a frame is left out, and one that would start inside the one before starts where it ends. Where it starts in
/// its file stays as cut. Landing on frames lengthens a clip that ends with its file by less than a frame, which a
/// project allows past a file's end (`Rate::past_end_us`); only a clip asking for more starts earlier in its file.
/// Times read back from frames are off by a few microseconds, which `READ_BACK_US` leaves room for.
pub(crate) fn placed<'a>(timeline: &'a ImportedTimeline, track: &'a Track, rate: rate::Rate) -> Vec<Placed<'a>> {
    let mut clips: Vec<&MediaClip> = track.clips.iter().filter(|c| c.path.is_some()).collect();
    clips.sort_by_key(|c| c.start_us);
    let mut out: Vec<Placed> = Vec::new();
    for clip in clips {
        let start = rate.frames(clip.start_us).max(out.last().map_or(0, |p| p.end));
        let end = rate.frames(clip.end_us());
        if end <= start {
            continue;
        }
        let media = timeline.media_of(clip);
        let length = media.map_or(clip.source_out_us, |m| m.duration_us);
        let media_frames = (length as f64 * rate.fps() / 1e6 - 1e-6).ceil().max(0.0) as i64;
        let still = clip.still || media.is_some_and(|m| m.still);
        let mut source_in_us = if still { 0 } else { clip.source_in_us.max(0) };
        if !still {
            source_in_us = source_in_us.min(length - 1);
        }
        if !still && clip.speed > 0.0 {
            let played = (end - start) as f64 * 1e6 / rate.fps() * clip.speed;
            let room = length as f64 + rate.past_end_us(clip.speed) - READ_BACK_US;
            source_in_us = source_in_us.min((room - played).floor() as i64);
        }
        source_in_us = source_in_us.max(0);
        let timecode = media.map_or(0, |m| rate.frames(m.timecode_us.max(0)));
        out.push(Placed { clip, media, start, end, source_in_us, timecode, media_frames });
    }
    out
}

/// Lines of what was left out, counted by kind.
#[derive(Default)]
pub(crate) struct Tally(BTreeMap<String, usize>);

impl Tally {
    pub fn add(&mut self, what: impl Into<String>) {
        *self.0.entry(what.into()).or_default() += 1;
    }

    pub fn lines(self) -> Vec<String> {
        self.0.into_iter().map(|(what, n)| if n == 1 { what } else { format!("{what} ({n} times)") }).collect()
    }
}

/// A timeline as another editor cut it. Times are microseconds from the timeline's start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedTimeline {
    pub name: String,
    /// Frames per second, when the file says.
    pub fps: Option<f64>,
    /// Width and height in pixels, when the file says.
    pub size: Option<(u32, u32)>,
    /// Bottom to top: the lowest video track is the main one, those above lie over it.
    pub tracks: Vec<Track>,
    pub markers: Vec<Marker>,
    /// The files its clips play, for writing it; empty when read.
    pub media: Vec<Media>,
}

impl ImportedTimeline {
    pub fn media_of(&self, clip: &MediaClip) -> Option<&Media> {
        let path = clip.path.as_deref()?;
        self.media.iter().find(|m| m.path == path)
    }

    pub fn duration_us(&self) -> i64 {
        let ends = self.tracks.iter().flat_map(|t| {
            t.clips.iter().map(MediaClip::end_us).chain(t.texts.iter().map(|c| c.start_us + c.duration_us))
        });
        ends.max().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub name: String,
    pub kind: TrackKind,
    /// Left out of the finished video.
    pub hidden: bool,
    /// Its clips play no sound, whatever their volume.
    pub muted: bool,
    /// In timeline order.
    pub clips: Vec<MediaClip>,
    pub texts: Vec<TextClip>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaClip {
    pub name: String,
    /// The media as the file names it: a path or an address.
    pub media: String,
    /// The local file it names, a relative path from the timeline file's folder; none for anything
    /// else, such as a web address.
    pub path: Option<PathBuf>,
    /// From the start of the media file.
    pub source_in_us: i64,
    pub source_out_us: i64,
    pub start_us: i64,
    pub duration_us: i64,
    /// Media time per timeline time: 2 plays twice as fast, 0 holds a frame.
    pub speed: f64,
    /// Linear gain, when the file says.
    pub volume: Option<f32>,
    /// Where the picture sits, when the file says.
    pub transform: Option<Transform>,
    /// From the clip's start.
    pub keyframes: Vec<Keyframe>,
    /// Into this clip from the one before it, or from nothing.
    pub transition_in: Option<Transition>,
    /// A still picture, such as a photo, shown for the whole clip.
    pub still: bool,
    /// Width and height of the media's picture, when the file says.
    pub media_size: Option<(u32, u32)>,
    /// How long its sound fades in and out.
    pub fade_in_us: i64,
    pub fade_out_us: i64,
}

impl MediaClip {
    pub fn end_us(&self) -> i64 {
        self.start_us + self.duration_us
    }
}

/// As Nuzky has it: scale 1 fits the frame, x and y move the picture by fractions of the frame,
/// down for y, and rotation turns it clockwise in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    pub scale: f32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keyframe {
    pub at_us: i64,
    pub transform: Transform,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    /// As the editor calls it, such as SMPTE_Dissolve.
    pub name: String,
    pub kind: TransitionKind,
    /// How long it plays before the cut and after it.
    pub before_us: i64,
    pub after_us: i64,
}

/// The Nuzky transition one looks like, for the most common ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionKind {
    Dissolve,
    FadeBlack,
    Zoom,
    Slide,
    Circle,
    Split,
    CrossZoom,
    WhipLeft,
    WhipRight,
    Glitch,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextClip {
    pub text: String,
    pub start_us: i64,
    pub duration_us: i64,
    pub transform: Option<Transform>,
    /// How it is drawn, when the file says.
    pub style: Option<TextStyle>,
    /// Words said in the video, as captions made from speech are.
    pub caption: bool,
}

/// As Nuzky draws text; sizes are pixels of the timeline's frame, before the clip's scale.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// None for the editor's default font.
    pub font: Option<String>,
    pub size: f32,
    /// `#rrggbb`
    pub color: String,
    pub bold: bool,
    /// Colour and width.
    pub outline: Option<(String, f32)>,
    /// How wide its lines run before they wrap, when the file says.
    pub wrap: Option<f32>,
    pub shadow: Option<TextShadow>,
    /// Extra space after every letter, as a share of the size.
    pub letter_spacing: f32,
    /// Extra space between lines, as a share of the size, on top of a 1.2 line height.
    pub line_spacing: f32,
}

/// A text shadow in the numbers CapCut shows, as Nuzky keeps one; blur and distance follow the size.
#[derive(Clone, Debug, PartialEq)]
pub struct TextShadow {
    /// `#rrggbb`
    pub color: String,
    /// 0 to 1.
    pub opacity: f32,
    /// Blur, 0 to 100 %.
    pub blur: f32,
    /// Distance, 0 to 100.
    pub distance: f32,
    /// -180 to 180 degrees counterclockwise from the right: -45 falls down and to the right.
    pub angle: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub name: String,
    pub start_us: i64,
    pub duration_us: i64,
    pub color: String,
    pub comment: String,
}

/// A timeline file as read: the timeline, and one line for each kind of thing in it that was not read.
#[derive(Clone, Debug)]
pub struct Read {
    pub timeline: ImportedTimeline,
    pub unread: Vec<String>,
}

impl Read {
    /// Only what the finished video plays sound and picture of from its media: hidden tracks and
    /// stills left out and muted tracks silent, each kind said among what was not read.
    pub fn played(mut self) -> Self {
        let hidden = self.timeline.tracks.iter().filter(|t| t.hidden).count();
        self.timeline.tracks.retain(|t| !t.hidden);
        let mut stills = 0;
        for track in &mut self.timeline.tracks {
            stills += track.clips.iter().filter(|c| c.still).count();
            track.clips.retain(|c| !c.still);
            if track.muted {
                track.clips.iter_mut().for_each(|c| c.volume = Some(0.0));
            }
        }
        for (n, what) in [(hidden, "A hidden track"), (stills, "A photo")] {
            match n {
                0 => {}
                1 => self.unread.push(what.into()),
                n => self.unread.push(format!("{what} ({n} times)")),
            }
        }
        self.unread.sort();
        self
    }
}

impl Read {
    /// A video clip with its sound again, where the editor split them, as editors write picture and sound on tracks
    /// of their own: the clip on an audio track playing the same part of the same file at the same time is its sound.
    /// That clip goes, and its volume, fades and a muted track come to the video clip. A video clip whose sound has
    /// no clip of its own plays none, once the timeline has an audio track at all, unless the file says its volume.
    pub fn sound_joined(mut self) -> Self {
        const SAME_US: i64 = 1_000;
        let any_audio = self.timeline.tracks.iter().any(|t| t.kind == TrackKind::Audio);
        let (video, audio): (Vec<usize>, Vec<usize>) =
            (0..self.timeline.tracks.len()).partition(|&i| self.timeline.tracks[i].kind == TrackKind::Video);
        for v in video {
            for c in 0..self.timeline.tracks[v].clips.len() {
                let clip = &self.timeline.tracks[v].clips[c];
                let same = |other: &MediaClip| {
                    other.path == clip.path
                        && (other.start_us - clip.start_us).abs() < SAME_US
                        && (other.duration_us - clip.duration_us).abs() < SAME_US
                        && (other.source_in_us - clip.source_in_us).abs() < SAME_US
                        && other.speed == clip.speed
                };
                let found = audio.iter().find_map(|&a| {
                    let at = self.timeline.tracks[a].clips.iter().position(same)?;
                    Some((a, at))
                });
                let sound =
                    found.map(|(a, at)| (self.timeline.tracks[a].muted, self.timeline.tracks[a].clips.remove(at)));
                // A muted video track keeps its clips' volume, so turning it back on brings their sound back.
                let track_muted = self.timeline.tracks[v].muted;
                let clip = &mut self.timeline.tracks[v].clips[c];
                match sound {
                    Some((muted, sound)) => {
                        clip.volume = if muted && !track_muted { Some(0.0) } else { sound.volume };
                        (clip.fade_in_us, clip.fade_out_us) = (sound.fade_in_us, sound.fade_out_us);
                    }
                    // Nuzky says each video's own volume; another editor's video without its sound plays none.
                    None if any_audio && clip.volume.is_none() => clip.volume = Some(0.0),
                    None => {}
                }
            }
        }
        self.timeline.tracks.retain(|t| t.kind == TrackKind::Video || !t.clips.is_empty() || !t.texts.is_empty());
        self
    }
}

/// Reads the timeline file at `path`, by its extension, or the CapCut draft in the folder `path`.
pub fn read(path: &Path) -> Result<Read> {
    let meta = std::fs::metadata(path).with_context(|| format!("Cannot find {}", path.display()))?;
    if meta.is_dir() {
        let file = capcut::timeline_file(path).with_context(|| {
            format!("{} is not a CapCut draft: it has no draft_info.json or draft_content.json", path.display())
        })?;
        return read(&file);
    }
    ensure!(meta.is_file(), "{} is not a file", path.display());
    ensure!(meta.len() <= MAX_FILE, "{} is too large for a timeline", path.display());
    let bytes = std::fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?;
    let folder = std::path::absolute(path)?.parent().map(Path::to_path_buf).unwrap_or_default();
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("otio") => otio::read(&bytes, &folder),
        Some("json") if capcut::is_timeline(path) => capcut::read(&bytes, &folder),
        _ => bail!(
            "{} is not a timeline Nuzky reads. Export the timeline from your editor as OpenTimelineIO (.otio), or choose a CapCut draft's folder.",
            path.display()
        ),
    }
}

/// The local file a media reference names, a relative one from `folder`. Any other address, a
/// web one or a share on another computer above all, names nothing Nuzky opens.
pub fn local_path(target: &str, folder: &Path) -> Option<PathBuf> {
    // One letter before the colon is a Windows drive, not a scheme.
    let scheme = target
        .split_once(':')
        .map(|(s, _)| s)
        .filter(|s| s.len() > 1 && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)));
    let path = match scheme {
        Some(s) if s.eq_ignore_ascii_case("file") => {
            let rest = &target[s.len() + 1..];
            let rest = rest.strip_prefix("//").map_or(rest, |r| r.strip_prefix("localhost").unwrap_or(r));
            // file://host/… is a file on another computer.
            if !rest.starts_with('/') {
                return None;
            }
            let decoded = percent_encoding::percent_decode_str(rest).decode_utf8().ok()?;
            let path = decoded.as_ref();
            // file:///C:/… names C:/… on Windows.
            let drive =
                path.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic) && path.as_bytes().get(2) == Some(&b':');
            PathBuf::from(if cfg!(windows) && drive { &path[1..] } else { path })
        }
        Some(_) => return None,
        None if target.is_empty() => return None,
        None => PathBuf::from(target),
    };
    // Two slashes start a path on another computer on Windows (\\server\share, //server/share or
    // \\?\UNC\…), which even looking at reaches over the network.
    let elsewhere = |text: &str| ["//", r"\\", r"/\", r"\/"].iter().any(|start| text.starts_with(start));
    let text = path.to_string_lossy();
    if elsewhere(&text) {
        return None;
    }
    if path.is_absolute() {
        return Some(path);
    }
    // Some editors write a relative address as it is, others as a URL.
    let beside = folder.join(&path);
    let decoded = percent_encoding::percent_decode_str(&text).decode_utf8().ok();
    let decoded = decoded.filter(|d| !elsewhere(d) && Path::new(d.as_ref()).is_relative() && !beside.exists());
    Some(decoded.map(|d| folder.join(d.as_ref())).filter(|path| path.exists()).unwrap_or(beside))
}

/// A cut as Nuzky exports it, for the writers' tests: a talk on the main track at 30 frames per second with a
/// quieter start that fades in, a sped up part a dissolve leads into and a frozen frame; B-roll and a photo
/// above it, and music under it that fades out.
#[cfg(test)]
pub(crate) fn sample() -> ImportedTimeline {
    let media = |path: &str, duration_us, fps, size, still, channels, timecode_us| Media {
        path: path.into(),
        name: Path::new(path).file_name().unwrap().to_string_lossy().into_owned(),
        duration_us,
        fps,
        size,
        still,
        channels,
        timecode_us,
    };
    let clip = |path: &str, start_us, duration_us, source_in_us, speed: f64| MediaClip {
        name: Path::new(path).file_name().unwrap().to_string_lossy().into_owned(),
        media: path.into(),
        path: Some(path.into()),
        source_in_us,
        source_out_us: source_in_us + (duration_us as f64 * speed) as i64,
        start_us,
        duration_us,
        speed,
        volume: None,
        transform: None,
        keyframes: Vec::new(),
        transition_in: None,
        still: false,
        media_size: None,
        fade_in_us: 0,
        fade_out_us: 0,
    };
    let track = |name: &str, kind, clips| Track {
        name: name.into(),
        kind,
        hidden: false,
        muted: false,
        clips,
        texts: Vec::new(),
    };
    let mut quiet = clip("/m/talk.mov", 0, 2_000_000, 10_000_000, 1.0);
    (quiet.volume, quiet.fade_in_us) = (Some(0.5), 500_000);
    let mut fast = clip("/m/talk.mov", 2_000_000, 1_000_000, 20_000_000, 2.0);
    fast.transition_in = Some(Transition {
        name: "dissolve".into(),
        kind: TransitionKind::Dissolve,
        before_us: 250_000,
        after_us: 250_000,
    });
    let frozen = clip("/m/talk.mov", 3_000_000, 1_000_000, 30_000_000, 0.0);
    let photo = MediaClip { still: true, ..clip("/m/photo.jpg", 2_500_000, 1_000_000, 0, 1.0) };
    let mut song = clip("/m/song.mp3", 0, 4_000_000, 5_000_000, 1.0);
    (song.volume, song.fade_out_us) = (Some(0.25), 1_000_000);
    ImportedTimeline {
        name: "Talk & <music>".into(),
        fps: Some(30.0),
        size: Some((1080, 1920)),
        tracks: vec![
            track("Main", TrackKind::Video, vec![quiet, fast, frozen]),
            track("Overlay", TrackKind::Video, vec![clip("/m/broll.mov", 1_000_000, 1_000_000, 0, 1.0), photo]),
            track("Music", TrackKind::Audio, vec![song]),
        ],
        markers: Vec::new(),
        media: vec![
            media("/m/talk.mov", 60_000_000, Some(29.97), Some((1920, 1080)), false, 2, 0),
            media("/m/broll.mov", 10_000_000, Some(30.0), Some((1080, 1920)), false, 0, 0),
            media("/m/photo.jpg", 0, None, Some((4032, 3024)), true, 0, 0),
            media("/m/song.mp3", 120_000_000, None, None, false, 2, 0),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_files_are_media() {
        let folder = Path::new("/home/me/edits");
        assert_eq!(local_path("file:///home/me/My%20Talk.mov", folder), Some("/home/me/My Talk.mov".into()));
        assert_eq!(local_path("file://localhost/home/me/a.mov", folder), Some("/home/me/a.mov".into()));
        assert_eq!(local_path("FILE:/home/me/a.mov", folder), Some("/home/me/a.mov".into()));
        assert_eq!(local_path("media/a.mov", folder), Some("/home/me/edits/media/a.mov".into()));
        assert_eq!(local_path("/abs/a.mov", folder), Some("/abs/a.mov".into()));
        #[cfg(windows)]
        assert_eq!(local_path("file:///C:/Users/me/My%20Talk.mov", folder), Some("C:/Users/me/My Talk.mov".into()));
        for foreign in [
            "http://example.com/a.mov",
            "https://x/a.mov",
            "smb://nas/a.mov",
            "file://nas/a.mov",
            "file:////nas/share/a.mov",
            "file:///%2Fnas/share/a.mov",
            r"\\nas\share\a.mov",
            r"\\?\UNC\nas\share\a.mov",
            "//nas/share/a.mov",
            "ftp:a",
            "",
        ] {
            assert_eq!(local_path(foreign, folder), None, "{foreign}");
        }
    }

    #[test]
    fn a_relative_address_names_the_file_beside_the_timeline() {
        let folder = std::env::temp_dir().join(format!("nuzky-relative-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Media")).unwrap();
        for name in ["My Talk.mov", "50%25.mov"] {
            std::fs::write(folder.join("Media").join(name), b"").unwrap();
        }
        let named = |target| local_path(target, &folder);
        assert_eq!(named("Media/My%20Talk.mov"), Some(folder.join("Media/My Talk.mov")));
        assert_eq!(named("Media/50%25.mov"), Some(folder.join("Media/50%25.mov")), "a file of that very name");
        assert_eq!(named("Media/gone%20.mov"), Some(folder.join("Media/gone%20.mov")));
        assert_eq!(
            named("%2F%2Fnas/share/a.mov"),
            Some(folder.join("%2F%2Fnas/share/a.mov")),
            "never another computer"
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "writes the sample timeline into NUZKY_TIMELINE_OUT to validate it outside the tests"]
    fn write_the_sample_for_validation() {
        let dir = PathBuf::from(std::env::var("NUZKY_TIMELINE_OUT").unwrap());
        let mut timeline = sample();
        // Media where the validation keeps real files of the sample's shape.
        if let Ok(media) = std::env::var("NUZKY_TIMELINE_MEDIA") {
            let moved = |path: &Path| Path::new(&media).join(path.file_name().unwrap());
            timeline.media.iter_mut().for_each(|m| m.path = moved(&m.path));
            for clip in timeline.tracks.iter_mut().flat_map(|t| &mut t.clips) {
                clip.path = clip.path.as_deref().map(moved);
            }
        }
        for format in [Format::Otio, Format::Fcpxml, Format::Xmeml] {
            let written = write(&timeline, format).unwrap();
            std::fs::write(dir.join(format!("sample.{}", format.extension())), written.text).unwrap();
        }
    }

    #[test]
    fn a_video_gets_its_sound_back_from_the_track_an_editor_split_it_onto() {
        let written = write(&sample(), Format::Otio).unwrap();
        let read = otio::read(written.text.as_bytes(), Path::new("/")).unwrap().sound_joined();
        let tracks: Vec<_> = read.timeline.tracks.iter().map(|t| (t.name.as_str(), t.kind, t.clips.len())).collect();
        assert_eq!(
            tracks,
            [("Main", TrackKind::Video, 3), ("Overlay", TrackKind::Video, 2), ("Music", TrackKind::Audio, 1)]
        );
        let main: Vec<_> = read.timeline.tracks[0].clips.iter().map(|c| (c.volume, c.fade_in_us)).collect();
        assert_eq!(main, [(Some(0.5), 500_000), (Some(1.0), 0), (Some(0.0), 0)], "the frozen frame has no sound");
        assert_eq!(read.timeline.tracks[1].clips[0].volume, Some(0.0), "the B-roll's sound was never on the timeline");
    }

    #[test]
    fn a_frozen_frame_holds_the_frame_nuzky_shows_and_a_clip_keeps_its_start_at_its_files_end() {
        let mut timeline = sample();
        // A 60 fps file played at 2x and frozen at 133333 µs of the timeline: 266666 µs of the file, where Nuzky
        // shows frame 15, as frame 16's time rounds to 266667.
        timeline.media[0].fps = Some(60.0);
        timeline.tracks[0].clips[2].source_in_us = 266_666;
        // The first clip runs to the end of its 60 s file; landing on 30 fps frames lengthens it by 10 ms.
        let last = &mut timeline.tracks[0].clips[0];
        (last.source_in_us, last.start_us, last.duration_us) = (58_010_000, 10_000, 1_990_000);
        let rate = rate::Rate::of(30.0);
        let main = placed(&timeline, &timeline.tracks[0], rate);
        let (held, speed) = main[2].timing(rate);
        assert_eq!(((held / (1e6 / 60.0)).floor(), speed > 0.0), (15.0, true));
        assert_eq!((main[0].start, main[0].end, main[0].source_in_us), (0, 60, 58_010_000));
    }
}
