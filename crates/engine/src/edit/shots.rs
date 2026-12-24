//! A template's timeline and its empty shots: putting the template in place of the timeline, and footage in the shots.

use std::collections::HashSet;

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use super::{MAX_SPEED, MIN_SPEED, min_duration, source_span};
use crate::audio::has_audio;
use crate::model::{
    Asset, AssetKind, Canvas, CaptionLook, Clip, ClipContent, Crop, Mono, Project, ProjectTemplate, Stabilize, Stem,
    Thumbnail, Track, TrackKind, Transform, same_time,
};

/// The slowest a shot shorter than its place plays to fill it; slower than this looks like a mistake.
pub const MIN_FILL_SPEED: f32 = 0.5;

/// What a template puts in place of a project's timeline. Its media has ids of its own.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateTimeline {
    pub canvas: Canvas,
    pub assets: Vec<Asset>,
    pub tracks: Vec<Track>,
    pub thumbnails: Vec<Thumbnail>,
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub template: Option<ProjectTemplate>,
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub caption_look: Option<CaptionLook>,
    pub unlinked: bool,
}

impl Project {
    pub(super) fn use_template(&mut self, timeline: TemplateTimeline) -> Result<()> {
        let elsewhere: HashSet<String> =
            self.assets.iter().map(|a| a.id.clone()).filter(|id| self.used_on_closed(id)).collect();
        self.assets.retain(|a| !a.empty_shot || elsewhere.contains(&a.id));
        // A template keeps the ids of its media, so used again it finds them here.
        for asset in timeline.assets {
            if self.asset(&asset.id).is_none() {
                self.assets.push(asset);
            }
        }
        self.canvas = timeline.canvas;
        self.tracks = timeline.tracks;
        self.thumbnails = timeline.thumbnails;
        self.template = timeline.template.or(self.template.take());
        self.caption_look = timeline.caption_look;
        self.unlinked = timeline.unlinked;
        self.reel_candidates.clear();
        self.chapters.clear();
        self.speech_cuts.clear();
        self.imported = None;
        self.tell_clips_apart();
        Ok(())
    }

    /// Puts `asset` in the empty shot of the clip at `(ti, ci)` and of the copies over it. The clip keeps its time: a
    /// longer shot plays from `source_in_us`, or from its start, for as long as the clip is, and a shorter one plays
    /// slower, down to `MIN_FILL_SPEED`. The new picture covers what the empty one covered.
    pub(super) fn fill_shot(&mut self, ti: usize, ci: usize, asset: &Asset, source_in_us: Option<i64>) -> Result<()> {
        let shot = self.tracks[ti].clips[ci].clone();
        let ClipContent::Media { asset_id: empty, speed, .. } = &shot.content else {
            unreachable!("an empty shot is a picture")
        };
        let place = self.asset(empty).expect("a clip's media").clone();
        ensure!(asset.kind != AssetKind::Audio, "{} is a sound; an empty shot takes a video or a picture", asset.name);
        ensure!(!asset.empty_shot, "Choose a video or a picture for {}", place.name);
        let frame = min_duration(self) as f64;
        let mut plays = (0, 1.0);
        if asset.kind == AssetKind::Video {
            let length = asset.duration_us as f64;
            let needed = shot.duration_us as f64 * f64::from(*speed);
            let slower = if needed <= length + frame * f64::from(*speed) {
                *speed
            } else {
                (length / shot.duration_us as f64) as f32
            };
            ensure!(
                slower == *speed || slower >= MIN_FILL_SPEED.min(*speed).max(MIN_SPEED),
                "{} is {:.1} s and {} needs {:.1} s. Pick a longer shot.",
                asset.name,
                length / 1e6,
                place.name,
                needed / 1e6
            );
            let covered = (shot.duration_us as f64 * f64::from(slower)).ceil() as i64;
            let from = source_in_us.unwrap_or(source_span(asset).0);
            plays = (from.min(asset.duration_us - covered).max(0), slower);
        }
        let sound = has_audio(asset);
        let canvas = self.canvas.clone();
        for clip in self.tracks.iter_mut().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &mut t.clips) {
            if !same_time(clip, &shot)
                || !matches!(&clip.content, ClipContent::Media { asset_id, .. } if asset_id == empty)
            {
                continue;
            }
            frame_as(&canvas, (place.width, place.height), (asset.width, asset.height), clip);
            let ClipContent::Media {
                asset_id,
                source_in_us,
                speed,
                keep_pitch,
                reverse,
                ramp,
                stem,
                stabilize,
                enhance,
                cutout,
                clean_voice,
                dereverb,
                normalize,
                leveler,
                voice_effect,
                equalizer,
                room,
                mono,
                ..
            } = &mut clip.content
            else {
                unreachable!("matched above")
            };
            *asset_id = asset.id.clone();
            // Whether footage needs it is up to the footage.
            *enhance = false;
            *cutout = Default::default();
            *keep_pitch |= plays.1 != 1.0;
            for point in ramp.iter_mut() {
                point.speed = (point.speed * plays.1 / *speed).clamp(MIN_SPEED, MAX_SPEED);
            }
            (*source_in_us, *speed, *stem) = (plays.0, plays.1, Stem::Full);
            if asset.kind == AssetKind::Image {
                (*reverse, *stabilize) = (false, Stabilize::None);
                ramp.clear();
            }
            if !sound {
                (*mono, *clean_voice, *dereverb, *normalize, *leveler) = (Mono::Off, false, 0.0, false, 0.0);
                (*voice_effect, *equalizer, *room) = Default::default();
            }
        }
        // A transcript cut may bring back a piece that shows it.
        let cut = self.speech_cuts.iter().flat_map(|c| &c.tracks).flat_map(|t| &t.track.clips);
        let used = self.tracks.iter().flat_map(|t| &t.clips).chain(cut);
        let shown = |c: &Clip| matches!(&c.content, ClipContent::Media { asset_id, .. } if asset_id == empty);
        if !used.into_iter().any(shown) && !self.used_on_closed(empty) {
            self.assets.retain(|a| a.id != *empty);
        }
        Ok(())
    }
}

/// Places a picture of the size `to` in `clip` so that it covers what a picture of the size `from` covered: the whole
/// frame, as far zoomed in as before, or the same box on it, cut evenly to its shape.
fn frame_as(canvas: &Canvas, from: (u32, u32), to: (u32, u32), clip: &mut Clip) {
    let ClipContent::Media { transform, .. } = &mut clip.content else { return };
    let mut places: Vec<&mut Transform> =
        std::iter::once(transform).chain(clip.keyframes.iter_mut().map(|k| &mut k.transform)).collect();
    let (cw, ch) = (canvas.width as f32, canvas.height as f32);
    // Shares of the canvas a picture takes at scale 1.
    let fitted = |(w, h): (u32, u32)| {
        let (w, h) = (w.max(1) as f32, h.max(1) as f32);
        let fit = (cw / w).min(ch / h);
        (w * fit / cw, h * fit / ch)
    };
    let (old, new) = (fitted(from), fitted(to));
    let cover = |(w, h): (f32, f32)| (1.0 / w).max(1.0 / h);
    let whole = places.iter().all(|t| {
        let (w, h) = (old.0 * t.scale, old.1 * t.scale);
        t.crop.is_none()
            && t.rotation.abs() < 0.01
            && t.x.abs() <= (w - 1.0) / 2.0 + 0.002
            && t.y.abs() <= (h - 1.0) / 2.0 + 0.002
    });
    for t in &mut places {
        if whole {
            t.scale *= cover(new) / cover(old);
            let slack = |shown: f32| ((shown - 1.0) / 2.0).max(0.0);
            let (x, y) = (slack(new.0 * t.scale), slack(new.1 * t.scale));
            (t.x, t.y) = (t.x.clamp(-x, x), t.y.clamp(-y, y));
            continue;
        }
        let [left, top, right, bottom] = Crop::visible(t.crop);
        // The box the picture showed and how far its middle was from the picture's, in shares of the canvas.
        let (w, h) = (old.0 * t.scale * (right - left), old.1 * t.scale * (bottom - top));
        let off =
            (old.0 * t.scale * (left + right - 1.0) / 2.0 * cw, old.1 * t.scale * (top + bottom - 1.0) / 2.0 * ch);
        let (sin, cos) = t.rotation.to_radians().sin_cos();
        t.x += (off.0 * cos - off.1 * sin) / cw;
        t.y += (off.0 * sin + off.1 * cos) / ch;
        t.scale = (w / new.0).max(h / new.1);
        let cut = |shown: f32, kept: f32| Some((1.0 - kept / shown) / 2.0).filter(|c| *c > 1e-4).unwrap_or(0.0);
        let (x, y) = (cut(new.0 * t.scale, w), cut(new.1 * t.scale, h));
        t.crop = (x > 0.0 || y > 0.0).then_some(Crop { left: x, top: y, right: x, bottom: y });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{EditCmd, SpeechCutRange, cell_transform, media, new_id};
    use crate::model::CutKind;

    fn picture(name: &str, kind: AssetKind, (width, height): (u32, u32), duration_us: i64) -> Asset {
        Asset {
            id: new_id(),
            name: name.into(),
            path: format!("/{name}"),
            kind,
            duration_us,
            width,
            height,
            fps: 30.0,
            has_audio: kind == AssetKind::Video,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
            empty_shot: false,
            speech: None,
        }
    }

    /// A vertical project with an empty shot of 2 s placed by `transform`, and the footage given.
    fn project(place: (u32, u32), transform: Transform, footage: &Asset) -> (Project, String) {
        let empty = Asset { empty_shot: true, has_audio: false, ..picture("Shot 1", AssetKind::Image, place, 0) };
        let mut project = Project::new("template");
        let clip = Clip::new(new_id(), 0, 2_000_000, media(&empty, transform, None));
        let id = clip.id.clone();
        project.tracks[0].clips.push(clip);
        project.assets = vec![empty, footage.clone()];
        (project, id)
    }

    fn fill(project: &mut Project, clip_id: &str, footage: &Asset, at: Option<i64>) -> Result<Clip> {
        project.apply(EditCmd::ReplaceClip {
            clip_id: clip_id.into(),
            asset_id: footage.id.clone(),
            source_in_us: at,
        })?;
        Ok(project.tracks[0].clips[0].clone())
    }

    /// Filling a shot on a copy of the timeline once took its picture from the first one, whose project then never opened.
    #[test]
    fn a_shot_another_timeline_still_waits_for_keeps_its_place() {
        let footage = picture("a.mp4", AssetKind::Video, (1080, 1920), 5_000_000);
        let (mut project, _) = project((1080, 1920), Transform::default(), &footage);
        let first = project.open_timeline().0.to_owned();
        let empty = project.assets[0].id.clone();
        let copy = EditCmd::DuplicateTimeline { timeline_id: first.clone(), name: None, width: None, height: None };
        project.apply(copy).unwrap();
        let clip = project.tracks[0].clips[0].id.clone();
        fill(&mut project, &clip, &footage, None).unwrap();
        assert!(project.asset(&empty).is_some(), "the first timeline still shows it");
        project.open(&first).unwrap();
        let clip = project.tracks[0].clips[0].id.clone();
        fill(&mut project, &clip, &footage, None).unwrap();
        assert!(project.asset(&empty).is_none(), "nothing shows it any more");
    }

    /// What the picture shows on the canvas, as left, top, right and bottom shares of it.
    fn shown(clip: &Clip, size: (u32, u32)) -> [f32; 4] {
        let ClipContent::Media { transform: t, .. } = &clip.content else { panic!("media") };
        let fit = (1080.0 / size.0 as f32).min(1920.0 / size.1 as f32) * t.scale;
        let (w, h) = (size.0 as f32 * fit / 1080.0, size.1 as f32 * fit / 1920.0);
        let [l, top, r, b] = Crop::visible(t.crop);
        let (x, y) = (0.5 + t.x - w / 2.0, 0.5 + t.y - h / 2.0);
        [x + l * w, y + top * h, x + r * w, y + b * h].map(|v| (v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0)
    }

    #[test]
    fn a_shot_fits_its_time_and_one_too_short_is_refused() {
        let whole = Transform::default();
        let long = picture("long.mp4", AssetKind::Video, (1080, 1920), 9_000_000);
        let (mut p, id) = project((1080, 1920), whole.clone(), &long);
        let clip = fill(&mut p, &id, &long, Some(8_500_000)).unwrap();
        let ClipContent::Media { source_in_us, speed, .. } = clip.content else { panic!() };
        assert_eq!(
            (clip.duration_us, source_in_us, speed),
            (2_000_000, 7_000_000, 1.0),
            "the last 2 s, not past the end"
        );
        assert!(p.empty_shots().is_empty() && p.assets.len() == 1, "the empty picture is gone");
        assert_eq!(p.format(), 1);

        let short = picture("short.mp4", AssetKind::Video, (1080, 1920), 1_200_000);
        let (mut p, id) = project((1080, 1920), whole.clone(), &short);
        let clip = fill(&mut p, &id, &short, None).unwrap();
        let ClipContent::Media { speed, keep_pitch, .. } = clip.content else { panic!() };
        assert_eq!(clip.duration_us, 2_000_000, "the rhythm of the template stays");
        assert!((speed - 0.6).abs() < 1e-3 && keep_pitch, "{speed}");

        let flash = picture("flash.mp4", AssetKind::Video, (1080, 1920), 700_000);
        let (mut p, id) = project((1080, 1920), whole, &flash);
        let refused = fill(&mut p, &id, &flash, None).unwrap_err().to_string();
        assert_eq!(refused, "flash.mp4 is 0.7 s and Shot 1 needs 2.0 s. Pick a longer shot.");
    }

    /// A pause cut under an overlay's empty shot keeps a piece of that shot to restore.
    #[test]
    fn a_shot_a_transcript_cut_went_through_still_fills() {
        let sea = picture("sea.mp4", AssetKind::Video, (1080, 1920), 9_000_000);
        let (mut p, _) = project((1080, 1920), Transform::default(), &sea);
        let over = std::mem::take(&mut p.tracks[0].clips);
        p.tracks[0].clips.push(Clip::new(new_id(), 0, 2_000_000, media(&sea, Transform::default(), None)));
        p.tracks.push(Track { id: "over".into(), name: "Overlay".into(), clips: over, ..p.tracks[0].clone() });
        let cut = SpeechCutRange { start_us: 500_000, end_us: 1_000_000, kind: CutKind::Pause };
        p.apply(EditCmd::CutSpeech { cuts: vec![cut], keep_track_ids: Vec::new() }).unwrap();
        for id in p.empty_shots().iter().map(|c| c.id.clone()).collect::<Vec<_>>() {
            fill(&mut p, &id, &sea, None).unwrap();
        }
        assert!(p.empty_shots().is_empty());
        let restore = p.speech_cuts.iter().map(|c| c.id.clone()).collect();
        p.apply(EditCmd::RestoreSpeechCuts { ids: restore }).unwrap();
        for clip in p.tracks.iter().flat_map(|t| &t.clips) {
            let ClipContent::Media { asset_id, .. } = &clip.content else { panic!("media") };
            assert!(p.asset(asset_id).is_some(), "a clip lost its media");
        }
    }

    #[test]
    fn footage_of_another_shape_covers_what_the_shot_covered() {
        let wide = (1920, 1080);
        let landscape = picture("wide.mp4", AssetKind::Video, wide, 9_000_000);
        let portrait = picture("tall.mp4", AssetKind::Video, (1080, 1920), 9_000_000);
        let (mut p, id) = project((1080, 1920), Transform::default(), &landscape);
        let clip = fill(&mut p, &id, &landscape, None).unwrap();
        assert_eq!(shown(&clip, wide), [0.0, 0.0, 1.0, 1.0], "no black bars");

        // Footage once reframed out of a landscape video, zoomed in by a fifth: the zoom stays, the side offset cannot.
        let zoomed = Transform { x: 0.3, scale: 1920.0 / 607.5 * 1.2, ..Transform::default() };
        let (mut p, id) = project(wide, zoomed, &portrait);
        let clip = fill(&mut p, &id, &portrait, None).unwrap();
        let ClipContent::Media { transform, .. } = &clip.content else { panic!() };
        assert!((transform.scale - 1.2).abs() < 0.01 && (transform.x - 0.1).abs() < 0.01, "{transform:?}");
        assert_eq!(shown(&clip, (1080, 1920)), [0.0, 0.0, 1.0, 1.0]);

        // The top half of a split screen stays the top half.
        let empty = picture("place", AssetKind::Image, (1080, 1920), 0);
        let half = cell_transform(&p.canvas, &empty, [0.0, 0.0, 1.0, 0.5], 1.0);
        let (mut p, id) = project((1080, 1920), half, &landscape);
        let clip = fill(&mut p, &id, &landscape, None).unwrap();
        assert_eq!(shown(&clip, wide), [0.0, 0.0, 1.0, 0.5]);
    }
}
