//! Final Cut Pro XML 1.10 (.fcpxml), which Final Cut Pro 10.6 and later and DaVinci Resolve 18 and later read.
//! The lowest video track is the primary storyline, its holes gaps; every other clip is connected to the part of
//! the storyline playing where it starts, video above it and sound alone below it. A clip plays its file's
//! picture and sound together; a photo is a clip of its picture. Speed is a time map, which both editors read; a
//! frozen frame plays so slowly that it stays on its frame, as Resolve reads no hold from a time map. Transitions
//! are not written.

use std::collections::HashMap;
use std::path::Path;

use crate::rate::{Rate, Time};
use crate::xml::{Xml, file_url};
use crate::{ImportedTimeline, Media, Placed, Tally, Track, TrackKind, Written, placed};

/// The quietest volume both editors take, where a clip is silent.
const SILENT_DB: f32 = -96.0;
/// The loudest.
const LOUDEST_DB: f32 = 12.0;

struct Item<'a> {
    /// None for a gap.
    clip: Option<(&'a Placed<'a>, &'a Track)>,
    offset: i64,
    duration: i64,
    connected: Vec<(&'a Placed<'a>, &'a Track, i32)>,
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
    let end = tracks.iter().flat_map(|(_, clips)| clips.iter().map(|p| p.end)).max().unwrap_or(0);
    let main = tracks.iter().position(|(t, clips)| t.kind == TrackKind::Video && !clips.is_empty());

    // The storyline: the main track's clips, with gaps between them and after them to the end.
    let mut spine: Vec<Item> = Vec::new();
    let mut at = 0;
    if let Some((track, clips)) = main.map(|i| &tracks[i]) {
        for p in clips {
            if p.start > at {
                spine.push(Item { clip: None, offset: at, duration: p.start - at, connected: Vec::new() });
            }
            spine.push(Item { clip: Some((p, track)), offset: p.start, duration: p.duration(), connected: Vec::new() });
            at = p.end;
        }
    }
    if end > at || spine.is_empty() {
        spine.push(Item { clip: None, offset: at, duration: (end - at).max(1), connected: Vec::new() });
    }
    let (mut above, mut below) = (0, 0);
    for (i, (track, clips)) in tracks.iter().enumerate() {
        if Some(i) == main || clips.is_empty() {
            continue;
        }
        let lane = if track.kind == TrackKind::Audio {
            below -= 1;
            below
        } else {
            above += 1;
            above
        };
        for p in clips {
            let item = spine.iter().rposition(|item| item.offset <= p.start).unwrap_or(0);
            spine[item].connected.push((p, track, lane));
        }
    }

    // Each file once, with its picture's own format.
    let mut media: Vec<&Media> = Vec::new();
    for (_, clips) in &tracks {
        for m in clips.iter().filter_map(|p| p.media) {
            if !media.iter().any(|known| known.path == m.path) {
                media.push(m);
            }
        }
    }
    let (width, height) = timeline.size.unwrap_or((1920, 1080));
    let mut xml = Xml::new("fcpxml");
    xml.open("fcpxml", &[("version", "1.10")]);
    xml.open("resources", &[]);
    xml.empty(
        "format",
        &[
            ("id", "r1"),
            ("frameDuration", &rate.time(1)),
            ("width", &width.to_string()),
            ("height", &height.to_string()),
        ],
    );
    let mut assets: HashMap<&Path, String> = HashMap::new();
    for (i, m) in media.iter().enumerate() {
        let (format, asset) = (format!("r{}", 2 * i + 2), format!("r{}", 2 * i + 3));
        if let Some((w, h)) = m.size {
            // A still has no frame rate of its own; the timeline's stands in, as readers want one.
            let frame = Rate::of(m.fps.filter(|_| !m.still).unwrap_or(rate.fps())).time(1);
            let (w, h) = (w.to_string(), h.to_string());
            xml.empty(
                "format",
                &[
                    ("id", format.as_str()),
                    ("frameDuration", frame.as_str()),
                    ("width", w.as_str()),
                    ("height", h.as_str()),
                ],
            );
        }
        let (start, duration) = if m.still {
            ("0s".to_owned(), "0s".to_owned())
        } else {
            let frames = (m.duration_us as f64 * rate.fps() / 1e6 - 1e-6).ceil().max(1.0) as i64;
            (timecode(Some(m), rate).to_string(), rate.time(frames))
        };
        let sound = m.channels > 0 && !m.still;
        let channels = m.channels.to_string();
        let mut attrs =
            vec![("id", asset.as_str()), ("name", m.name.as_str()), ("start", &start), ("duration", &duration)];
        if m.size.is_some() {
            attrs.extend([("hasVideo", "1"), ("format", format.as_str()), ("videoSources", "1")]);
        }
        if sound {
            attrs.extend([("hasAudio", "1"), ("audioSources", "1"), ("audioChannels", channels.as_str())]);
        }
        xml.open("asset", &attrs);
        xml.empty("media-rep", &[("kind", "original-media"), ("src", &file_url(&m.path))]);
        xml.close();
        assets.insert(m.path.as_path(), asset);
    }
    xml.close();

    xml.open("library", &[]);
    xml.open("event", &[("name", "Nuzky")]);
    let name = if timeline.name.trim().is_empty() { "Nuzky" } else { timeline.name.as_str() };
    xml.open("project", &[("name", name)]);
    let total = spine.last().map_or(0, |i| i.offset + i.duration);
    xml.open(
        "sequence",
        &[
            ("format", "r1"),
            ("duration", &rate.time(total)),
            ("tcStart", "0s"),
            ("tcFormat", "NDF"),
            ("audioLayout", "stereo"),
            ("audioRate", "48k"),
        ],
    );
    xml.open("spine", &[]);
    for item in &spine {
        // A connected clip's offset is in its parent's own time, which starts at the parent's start.
        let connected = |xml: &mut Xml, local: Time| {
            for (p, track, lane) in &item.connected {
                clip(xml, rate, &assets, p, track, Some(*lane), local + rate.at(p.start - item.offset), &|_| {});
            }
        };
        match item.clip {
            Some((p, track)) => clip(&mut xml, rate, &assets, p, track, None, rate.at(p.start), &|xml| {
                connected(xml, local_start(p, rate))
            }),
            None if item.connected.is_empty() => {
                xml.empty("gap", &[("offset", &rate.time(item.offset)), ("duration", &rate.time(item.duration))])
            }
            None => {
                xml.open("gap", &[("offset", &rate.time(item.offset)), ("duration", &rate.time(item.duration))]);
                connected(&mut xml, rate.at(0));
                xml.close();
            }
        }
    }
    xml.close();
    xml.close();
    xml.close();
    xml.close();
    xml.close();
    xml.close();
    Written { text: xml.finish(), unwritten: unwritten.lines() }
}

/// How fast a clip plays its file: a frozen frame so slowly that its whole length stays inside one frame.
fn speed(p: &Placed) -> f64 {
    match p.clip.speed {
        s if s > 0.0 => s,
        _ => 1.0 / (p.duration() + 1) as f64,
    }
}

/// Where a file's time starts: at its timecode, exactly, in frames of its own rate.
fn timecode(media: Option<&Media>, rate: Rate) -> Time {
    let Some(m) = media.filter(|m| m.timecode_us > 0 && !m.still) else { return rate.at(0) };
    let own = m.fps.map_or(rate, Rate::of);
    own.at(own.frames(m.timecode_us))
}

/// Where the clip starts in its own time: from its file's timecode, the part of the file before it slowed or sped
/// as the time map, anchored at the timecode, plays it.
fn local_start(p: &Placed, rate: Rate) -> Time {
    if p.still() {
        return rate.at(0);
    }
    timecode(p.media, rate) + rate.at((p.source_in as f64 / speed(p)).round() as i64)
}

#[allow(clippy::too_many_arguments)]
fn clip(
    xml: &mut Xml,
    rate: Rate,
    assets: &HashMap<&Path, String>,
    p: &Placed,
    track: &Track,
    lane: Option<i32>,
    offset: Time,
    inside: &dyn Fn(&mut Xml),
) {
    let Some(asset) = p.clip.path.as_deref().and_then(|path| assets.get(path)) else { return };
    let name = if p.clip.name.is_empty() { p.media.map_or("", |m| m.name.as_str()) } else { p.clip.name.as_str() };
    let (offset, start, duration) = (offset.to_string(), local_start(p, rate).to_string(), rate.time(p.duration()));
    let lane = lane.map(|l| l.to_string());
    let mut attrs = vec![("ref", asset.as_str()), ("name", name)];
    if let Some(lane) = &lane {
        attrs.push(("lane", lane));
    }
    attrs.extend([("offset", offset.as_str()), ("start", start.as_str()), ("duration", duration.as_str())]);
    let picture = p.media.is_none_or(|m| m.size.is_some()) && (track.kind == TrackKind::Video && !track.hidden);
    // A frozen frame is silent, as is a clip on a muted track.
    let has_sound = p.media.is_some_and(|m| m.channels > 0) && !p.still();
    match (picture, p.sounds()) {
        (false, false) => attrs.push(("enabled", "0")),
        (false, true) if p.media.is_some_and(|m| m.size.is_some()) => attrs.push(("srcEnable", "audio")),
        _ => {}
    }
    xml.open("asset-clip", &attrs);
    let s = speed(p);
    if s != 1.0 && !p.still() {
        let t = ((p.media_frames as f64 / s).round() as i64).max(1);
        xml.open("timeMap", &[]);
        let tc = timecode(p.media, rate);
        let at = |frames: i64| (tc + rate.at(frames)).to_string();
        let value = |frames: f64| (tc + rate.between(frames)).to_string();
        xml.empty("timept", &[("time", &at(0)), ("value", &value(0.0)), ("interp", "smooth2")]);
        xml.empty("timept", &[("time", &at(t)), ("value", &value(t as f64 * s)), ("interp", "smooth2")]);
        xml.close();
    }
    if has_sound {
        volume(xml, rate, p, if p.sounds() { p.gain(track) } else { 0.0 });
    }
    inside(xml);
    xml.close();
}

/// The clip's volume and sound fades; nothing when it plays as recorded.
fn volume(xml: &mut Xml, rate: Rate, p: &Placed, gain: f32) {
    let half = p.duration() / 2;
    let fade = |us: i64| rate.frames(us.max(0)).min(half);
    let (fade_in, fade_out) = if gain > 0.0 { (fade(p.clip.fade_in_us), fade(p.clip.fade_out_us)) } else { (0, 0) };
    if gain == 1.0 && fade_in == 0 && fade_out == 0 {
        return;
    }
    let db = if gain > 0.0 { (20.0 * gain.log10()).clamp(SILENT_DB, LOUDEST_DB) } else { SILENT_DB };
    let amount = format!("{}dB", (db * 100.0).round() / 100.0);
    if fade_in == 0 && fade_out == 0 {
        xml.empty("adjust-volume", &[("amount", &amount)]);
        return;
    }
    xml.open("adjust-volume", &[("amount", &amount)]);
    xml.open("param", &[("name", "amount")]);
    if fade_in > 0 {
        xml.empty("fadeIn", &[("type", "linear"), ("duration", &rate.time(fade_in))]);
    }
    if fade_out > 0 {
        xml.empty("fadeOut", &[("type", "linear"), ("duration", &rate.time(fade_out))]);
    }
    xml.close();
    xml.close();
}
