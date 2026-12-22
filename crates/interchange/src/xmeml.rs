//! Final Cut Pro 7 XML (.xml), the timeline Premiere Pro reads in every version, written as Premiere writes it.
//! Picture and sound go on tracks of their own and are linked: a stereo file's sound is two tracks, its left on
//! one and its right on the other, a mono file's one track. `in` and `out` count frames of the file after its
//! speed change, the ticks before it. A frozen frame plays so slowly that it stays on its frame, silent. A clip
//! fits its picture in the frame, as Nuzky does at scale 1. Transitions are not written.

use std::collections::HashMap;
use std::path::Path;

use crate::rate::Rate;
use crate::xml::{Xml, file_url};
use crate::{ImportedTimeline, Placed, Tally, Track, TrackKind, Written, placed};

/// Premiere's unit of time.
const TICKS_PER_SECOND: f64 = 254_016_000_000.0;
/// Premiere's loudest level, +12 dB.
const LOUDEST: f32 = 3.98109;

/// Clips placed with the ids they are written under.
struct Item<'a> {
    p: &'a Placed<'a>,
    id: String,
    /// The clips linked to it, itself among them, as they appear in the file.
    group: usize,
}

struct Link {
    id: String,
    audio: bool,
    track: usize,
    clip: usize,
}

/// A clip whose sound is written, and the group of linked clips of its video, if it has one.
type Sound<'a> = (&'a Placed<'a>, Option<usize>);

struct AudioTrack<'a> {
    items: Vec<Item<'a>>,
    /// Which side of a stereo file it plays: 0 left, 1 right; None for a mono file.
    side: Option<u8>,
    on: bool,
}

pub fn write(timeline: &ImportedTimeline) -> Written {
    let rate = Rate::of(timeline.fps.unwrap_or(30.0));
    let mut unwritten = Tally::default();
    let tracks: Vec<(&Track, Vec<Placed>)> = timeline.tracks.iter().map(|t| (t, placed(timeline, t, rate))).collect();
    for (track, clips) in &tracks {
        if !track.texts.is_empty() {
            unwritten.add("Texts");
        }
        for _ in clips.iter().filter(|p| p.clip.transition_in.is_some()) {
            unwritten.add("Transitions");
        }
    }
    // A stereo track pair takes a file's first two channels.
    let mut wide: Vec<&str> = tracks
        .iter()
        .flat_map(|(_, clips)| clips.iter().filter(|p| p.sounds()).filter_map(|p| p.media))
        .filter(|m| m.channels > 2)
        .map(|m| m.name.as_str())
        .collect();
    wide.sort();
    wide.dedup();
    for name in wide {
        unwritten.add(format!("Sound channels after the first two: {name}"));
    }
    let mut groups: Vec<Vec<Link>> = Vec::new();
    let mut next = 0;
    let mut id = || {
        next += 1;
        format!("clipitem-{next}")
    };

    // Picture: each video track as it is.
    let mut video: Vec<(&Track, Vec<Item>)> = Vec::new();
    for (track, clips) in tracks.iter().filter(|(t, clips)| t.kind == TrackKind::Video && !clips.is_empty()) {
        let items = clips
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let item = Item { p, id: id(), group: groups.len() };
                groups.push(vec![Link { id: item.id.clone(), audio: false, track: video.len() + 1, clip: i + 1 }]);
                item
            })
            .collect();
        video.push((track, items));
    }

    // Sound: the sound of each video track's clips, then each audio track, stereo and mono files apart.
    let mut audio: Vec<AudioTrack> = Vec::new();
    // Each track's clips with sound, each with the clips it is linked to when it is a video's sound.
    let mut layers: Vec<(&Track, Vec<Sound>)> = Vec::new();
    for (track, items) in &video {
        layers.push((track, items.iter().filter(|i| i.p.sounds()).map(|i| (i.p, Some(i.group))).collect()));
    }
    for (track, clips) in tracks.iter().filter(|(t, _)| t.kind == TrackKind::Audio) {
        layers.push((track, clips.iter().filter(|p| p.sounds()).map(|p| (p, None)).collect()));
    }
    for (track, clips) in layers {
        for stereo in [true, false] {
            let clips: Vec<_> =
                clips.iter().filter(|(p, _)| (p.media.map_or(2, |m| m.channels) >= 2) == stereo).collect();
            if clips.is_empty() {
                continue;
            }
            // A clip of an audio track links its two sides.
            let own: Vec<usize> = clips
                .iter()
                .map(|(_, group)| {
                    group.unwrap_or_else(|| {
                        groups.push(Vec::new());
                        groups.len() - 1
                    })
                })
                .collect();
            for side in if stereo { vec![Some(0), Some(1)] } else { vec![None] } {
                let number = audio.len() + 1;
                let items = clips
                    .iter()
                    .zip(&own)
                    .enumerate()
                    .map(|(i, ((p, _), group))| {
                        let item = Item { p, id: id(), group: *group };
                        groups[*group].push(Link { id: item.id.clone(), audio: true, track: number, clip: i + 1 });
                        item
                    })
                    .collect();
                audio.push(AudioTrack { items, side, on: !track.muted });
            }
        }
    }

    let total = tracks.iter().flat_map(|(_, clips)| clips.iter().map(|p| p.end)).max().unwrap_or(0);
    let (width, height) = timeline.size.unwrap_or((1920, 1080));
    let mut files: HashMap<&Path, (String, bool)> = HashMap::new();
    let mut xml = Xml::new("xmeml");
    xml.open("xmeml", &[("version", "5")]);
    xml.open("sequence", &[("id", "sequence-1"), ("explodedTracks", "true")]);
    xml.text("name", if timeline.name.trim().is_empty() { "Nuzky" } else { timeline.name.as_str() });
    xml.text("duration", total);
    rate_element(&mut xml, rate);
    timecode(&mut xml, rate, 0);
    xml.open("media", &[]);
    xml.open("video", &[]);
    xml.open("format", &[]);
    xml.open("samplecharacteristics", &[]);
    rate_element(&mut xml, rate);
    picture_facts(&mut xml, width, height);
    xml.close();
    xml.close();
    for (track, items) in &video {
        xml.open("track", &[]);
        for item in items {
            clipitem(&mut xml, rate, item, None, &groups, &mut files, (width, height));
        }
        xml.text("enabled", if track.hidden { "FALSE" } else { "TRUE" });
        xml.text("locked", "FALSE");
        xml.close();
    }
    xml.close();
    xml.open("audio", &[]);
    xml.text("numOutputChannels", 2);
    xml.open("format", &[]);
    xml.open("samplecharacteristics", &[]);
    xml.text("depth", 16);
    xml.text("samplerate", 48000);
    xml.close();
    xml.close();
    for track in &audio {
        let attrs: Vec<(&str, &str)> = match track.side {
            Some(side) => vec![
                ("currentExplodedTrackIndex", if side == 0 { "0" } else { "1" }),
                ("totalExplodedTrackCount", "2"),
                ("premiereTrackType", "Stereo"),
            ],
            None => vec![
                ("currentExplodedTrackIndex", "0"),
                ("totalExplodedTrackCount", "1"),
                ("premiereTrackType", "Mono"),
            ],
        };
        xml.open("track", &attrs);
        for item in &track.items {
            clipitem(&mut xml, rate, item, Some(track.side), &groups, &mut files, (width, height));
        }
        xml.text("enabled", if track.on { "TRUE" } else { "FALSE" });
        xml.text("locked", "FALSE");
        if let Some(side) = track.side {
            xml.text("outputchannelindex", side + 1);
        }
        xml.close();
    }
    xml.close();
    xml.close();
    xml.close();
    xml.close();
    Written { text: xml.finish(), unwritten: unwritten.lines() }
}

/// `side`: None for a picture, Some(None) for a mono sound, Some(Some(0 or 1)) for a side of a stereo one.
#[allow(clippy::too_many_arguments)]
fn clipitem<'a>(
    xml: &mut Xml,
    rate: Rate,
    item: &Item<'a>,
    side: Option<Option<u8>>,
    groups: &[Vec<Link>],
    files: &mut HashMap<&'a Path, (String, bool)>,
    frame: (u32, u32),
) {
    let p = item.p;
    let Some(path) = p.clip.path.as_deref() else { return };
    let name = if p.clip.name.is_empty() { p.media.map_or("", |m| m.name.as_str()) } else { p.clip.name.as_str() };
    let (source_us, s) = p.timing(rate);
    // `in` counts frames of the file after its speed change, the nearest Premiere has; the ticks are exact.
    let first = rate.frames((source_us / s).round() as i64);
    let (first, last) = (first, first + p.duration());
    let ticks = |us: f64| ((us / 1e6 * TICKS_PER_SECOND).round() as i64).to_string();
    let length_us = p.duration() as f64 * 1e6 / rate.fps();
    let mut attrs = vec![("id", item.id.as_str())];
    if let Some(side) = side {
        attrs.push(("premiereChannelType", if side.is_some() { "stereo" } else { "mono" }));
    }
    xml.open("clipitem", &attrs);
    xml.text("name", name);
    xml.text("enabled", "TRUE");
    rate_element(xml, rate);
    xml.text("start", p.start);
    xml.text("end", p.end);
    xml.text("in", first);
    xml.text("out", last);
    xml.text("pproTicksIn", ticks(source_us));
    xml.text("pproTicksOut", ticks(source_us + length_us * s));
    let count = files.len();
    let (file, written) = files.entry(path).or_insert_with(|| (format!("file-{}", count + 1), false));
    if *written {
        xml.empty("file", &[("id", file.as_str())]);
    } else {
        *written = true;
        let file = file.clone();
        file_element(xml, rate, p, path, &file);
    }
    if let Some(side) = side {
        xml.open("sourcetrack", &[]);
        xml.text("mediatype", "audio");
        xml.text("trackindex", side.map_or(1, |s| s + 1));
        xml.close();
    }
    if side.is_none()
        && let Some((w, h)) = p.media.and_then(|m| m.size).filter(|(w, h)| *w > 0 && *h > 0)
    {
        let fit = (frame.0 as f64 / w as f64).min(frame.1 as f64 / h as f64);
        if (fit - 1.0).abs() > 1e-4 {
            filter(xml, "Basic Motion", "basic", "motion", "video", |xml| {
                parameter(xml, "scale", "Scale", Some((0.0, 1000.0)), Some(&format!("{}", (fit * 1e5).round() / 1e3)));
            });
        }
    }
    if s != 1.0 && !p.still() {
        xml.open("filter", &[]);
        xml.open("effect", &[]);
        xml.text("name", "Time Remap");
        xml.text("effectid", "timeremap");
        parameter(xml, "variablespeed", "variablespeed", Some((0.0, 1.0)), Some("0"));
        parameter(xml, "speed", "speed", Some((-100_000.0, 100_000.0)), Some(&format!("{}", (s * 1e8).round() / 1e6)));
        parameter(xml, "reverse", "reverse", None, Some("FALSE"));
        parameter(xml, "frameblending", "frameblending", None, Some("FALSE"));
        xml.close();
        xml.close();
    }
    if side.is_some() {
        levels(xml, rate, p, first, last);
    }
    let group = &groups[item.group];
    if group.len() > 1 {
        for link in group {
            xml.open("link", &[]);
            xml.text("linkclipref", &link.id);
            xml.text("mediatype", if link.audio { "audio" } else { "video" });
            xml.text("trackindex", link.track);
            xml.text("clipindex", link.clip);
            if link.audio {
                xml.text("groupindex", 1);
            }
            xml.close();
        }
    }
    xml.close();
}

/// The clip's volume as Premiere's Audio Levels, linear, its sound fades as keyframes from silence and back.
fn levels(xml: &mut Xml, rate: Rate, p: &Placed, first: i64, last: i64) {
    let gain = p.clip.volume.filter(|v| v.is_finite()).unwrap_or(1.0).clamp(0.0, LOUDEST);
    let half = p.duration() / 2;
    let fade = |us: i64| if gain > 0.0 { rate.frames(us.max(0)).min(half) } else { 0 };
    let (fade_in, fade_out) = (fade(p.clip.fade_in_us), fade(p.clip.fade_out_us));
    if gain == 1.0 && fade_in == 0 && fade_out == 0 {
        return;
    }
    let value = format!("{}", (gain * 1e5).round() / 1e5);
    filter(xml, "Audio Levels", "audiolevels", "audiolevels", "audio", |xml| {
        xml.open("parameter", &[("authoringApp", "PremierePro")]);
        xml.text("parameterid", "level");
        xml.text("name", "Level");
        xml.text("valuemin", 0);
        xml.text("valuemax", LOUDEST);
        if fade_in == 0 && fade_out == 0 {
            xml.text("value", &value);
        }
        if fade_in > 0 || fade_out > 0 {
            let mut keys = vec![(first, if fade_in > 0 { "0" } else { value.as_str() })];
            if fade_in > 0 {
                keys.push((first + fade_in, value.as_str()));
            }
            if fade_out > 0 {
                keys.push((last - 1 - fade_out, value.as_str()));
            }
            keys.push((last - 1, if fade_out > 0 { "0" } else { value.as_str() }));
            for (when, value) in keys {
                xml.open("keyframe", &[]);
                xml.text("when", when);
                xml.text("value", value);
                xml.close();
            }
        }
        xml.close();
    });
}

fn filter(xml: &mut Xml, name: &str, id: &str, category: &str, media: &str, inside: impl FnOnce(&mut Xml)) {
    xml.open("filter", &[]);
    xml.open("effect", &[]);
    xml.text("name", name);
    xml.text("effectid", id);
    xml.text("effectcategory", category);
    xml.text("effecttype", category);
    xml.text("mediatype", media);
    inside(xml);
    xml.close();
    xml.close();
}

fn parameter(xml: &mut Xml, id: &str, name: &str, range: Option<(f64, f64)>, value: Option<&str>) {
    xml.open("parameter", &[("authoringApp", "PremierePro")]);
    xml.text("parameterid", id);
    xml.text("name", name);
    if let Some((min, max)) = range {
        xml.text("valuemin", min);
        xml.text("valuemax", max);
    }
    if let Some(value) = value {
        xml.text("value", value);
    }
    xml.close();
}

fn rate_element(xml: &mut Xml, rate: Rate) {
    let (timebase, ntsc) = rate.timebase();
    xml.open("rate", &[]);
    xml.text("timebase", timebase);
    xml.text("ntsc", if ntsc { "TRUE" } else { "FALSE" });
    xml.close();
}

fn timecode(xml: &mut Xml, rate: Rate, frames: i64) {
    xml.open("timecode", &[]);
    rate_element(xml, rate);
    xml.text("string", rate.timecode(frames));
    xml.text("frame", frames);
    xml.text("displayformat", "NDF");
    xml.close();
}

fn picture_facts(xml: &mut Xml, width: u32, height: u32) {
    xml.text("width", width);
    xml.text("height", height);
    xml.text("anamorphic", "FALSE");
    xml.text("pixelaspectratio", "square");
    xml.text("fielddominance", "none");
}

/// Premiere names this computer in the address of a file on it; one on a network drive names the server.
fn pathurl(path: &Path) -> String {
    file_url(path).replacen("file:///", "file://localhost/", 1)
}

fn file_element(xml: &mut Xml, rate: Rate, p: &Placed, path: &Path, id: &str) {
    xml.open("file", &[("id", id)]);
    xml.text("name", p.media.map_or_else(|| p.clip.name.clone(), |m| m.name.clone()));
    xml.text("pathurl", pathurl(path));
    rate_element(xml, rate);
    // Premiere holds a still for the length it is given.
    xml.text("duration", if p.still() { p.duration() } else { p.media_frames });
    timecode(xml, rate, p.timecode);
    xml.open("media", &[]);
    if let Some((w, h)) = p.media.and_then(|m| m.size) {
        xml.open("video", &[]);
        xml.open("samplecharacteristics", &[]);
        rate_element(xml, rate);
        picture_facts(xml, w, h);
        xml.close();
        xml.close();
    }
    if let Some(channels) = p.media.map(|m| m.channels).filter(|c| *c > 0 && !p.still()) {
        xml.open("audio", &[]);
        xml.open("samplecharacteristics", &[]);
        xml.text("depth", 16);
        xml.text("samplerate", 48000);
        xml.close();
        xml.text("channelcount", channels);
        xml.close();
    }
    xml.close();
    xml.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_on_this_computer_is_on_localhost() {
        assert_eq!(pathurl(Path::new("/Users/me/a b.mov")), "file://localhost/Users/me/a%20b.mov");
        assert_eq!(pathurl(Path::new(r"C:\Users\me\a.mov")), "file://localhost/C:/Users/me/a.mov");
        assert_eq!(pathurl(Path::new(r"\\nas\footage\a.mov")), "file://nas/footage/a.mov");
        assert_eq!(pathurl(Path::new("Media/a.mov")), "Media/a.mov");
    }
}
