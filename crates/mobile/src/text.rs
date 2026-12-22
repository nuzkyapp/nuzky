//! Text and captions beyond what `look` draws: the user's own caption styles, the weights of a font, emoji by name,
//! what the captions leave out, text over faces and captions as files. All of it is the desktop's.

use std::path::Path;

use anyhow::{Context, Error, Result};
use nuzky_core::library::fold;
use nuzky_core::transcript::explain;
use nuzky_engine::model::{Clip, ClipContent, Project, word_ranges};
use nuzky_engine::speech::is_heard;
use nuzky_engine::text::TextRenderer;
use nuzky_mcp::transcript::{Derived, UnavailableKind, derive, spoken_language};
use nuzky_mcp::{caption_styles, stickers};
use nuzky_vision::models::REFRAME;
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::look::TEXT;
use crate::open::Open;
use crate::words::reading;
use crate::{App, jobs, vision};

pub const AREA: Area = Area { free, app, project };

/// How many emoji a search finds, as on the desktop.
const FOUND: usize = 200;

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "captionStyles" => styles(caption_styles::list()),
        "saveCaptionStyle" => args.read("style").and_then(|style| styles(caption_styles::save(style))),
        "renameCaptionStyle" => {
            args.text("from").and_then(|from| args.text("to").and_then(|to| styles(caption_styles::rename(&from, &to))))
        }
        "deleteCaptionStyle" => args.text("name").and_then(|name| styles(caption_styles::delete(&name))),
        "fontWeights" => Ok(font_weights(args.maybe_text("family"))),
        "searchStickers" => args.text("query").map(|query| json!(stickers::search(&query, FOUND))),
        _ => return None,
    })
}

fn app(_: &str, _: &Args, _: &mut App) -> Option<Result<Value>> {
    None
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    Some(match method {
        "captionFacts" => caption_facts(args, open),
        "faceCheck" => face_check(args, open),
        "captionFiles" => caption_files(args, open, cache),
        _ => return None,
    })
}

fn styles(list: Result<Vec<nuzky_engine::edit::CaptionPreset>>) -> Result<Value> {
    Ok(json!(list?))
}

/// The weights a text in `family` can pick; a family the phone lacks gives those of the font drawn instead.
fn font_weights(family: Option<&str>) -> Value {
    json!(TEXT.lock().unwrap().get_or_insert_with(TextRenderer::new).font_weights(family))
}

/// The language of the speech, null when it is not known, the clips with speech that no caption is over, and whether
/// the captions say other words than the transcript.
fn caption_facts(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    reading(open, explain, |host| {
        let project = host.session.state()?.project;
        let derived = derive(&project, &host.transcripts)?;
        Ok(json!({
            "language": spoken_language(&derived),
            "uncaptioned": uncaptioned(&project, &derived),
            "reworded": reworded(&project, &derived),
        }))
    })
}

/// How far the middle of a caption's word may lie outside the word it was made from.
const SAME_WORD_US: i64 = 50_000;

/// Whether a caption of the speech shows another word than the transcript has there: it was made from an earlier
/// transcript, or changed by hand. Where the transcript has no words, as over a lost file, there is nothing to compare.
fn reworded(project: &Project, derived: &Derived) -> bool {
    let mut said: Vec<_> = derived.words.iter().map(|w| (w.start_us, w.end_us, fold(&w.text))).collect();
    said.sort_unstable();
    let longest = said.iter().map(|(start, end, _)| end - start).max().unwrap_or(0) + 2 * SAME_WORD_US;
    let other = |at: i64, text: String| {
        let from = said.partition_point(|(start, ..)| *start < at - longest);
        let mut there = said[from..]
            .iter()
            .take_while(|(start, ..)| *start <= at + SAME_WORD_US)
            .filter(|(_, end, _)| at <= end + SAME_WORD_US)
            .peekable();
        // A long word may be split over captions.
        there.peek().is_some() && !there.any(|(.., word)| word.contains(&text))
    };
    project.tracks.iter().filter(|track| track.is_speech_captions()).flat_map(|track| &track.clips).any(|clip| {
        let ClipContent::Text { text, words, .. } = &clip.content else { return false };
        // Text with a word more or fewer keeps the words it was made with.
        !words.is_empty() && word_ranges(text, words).is_none()
            || words.iter().any(|word| other(clip.start_us + (word.start_us + word.end_us) / 2, fold(&word.text)))
    })
}

/// The clips in which someone speaks, or that nobody listened to yet, and over which the captions of the speech have
/// none; empty without captions. A clip whose file cannot be read is left out, as captions cannot be made for it.
fn uncaptioned(project: &Project, derived: &Derived) -> Vec<String> {
    let captions: Vec<&Clip> =
        project.tracks.iter().filter(|t| t.is_speech_captions()).flat_map(|t| &t.clips).collect();
    if captions.is_empty() {
        return Vec::new();
    }
    let lost =
        |id: &String| derived.unavailable.iter().any(|u| u.asset_id == *id && u.kind != UnavailableKind::Changed);
    let speaks = |clip: &Clip| match &clip.content {
        ClipContent::Media { asset_id, .. } if derived.untranscribed.contains(asset_id) => !lost(asset_id),
        _ => derived.words.iter().any(|word| word.clip_id == clip.id),
    };
    project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().filter(move |clip| is_heard(project, track, clip)))
        .filter(|clip| !captions.iter().any(|c| c.start_us < clip.end_us() && clip.start_us < c.end_us()))
        .filter(|clip| speaks(clip))
        .map(|clip| clip.id.clone())
        .collect()
}

/// Looks for captions, texts, stickers and graphics over a face, getting the face model first. The findings hold for
/// `revision` of the project.
fn face_check(args: &Args, open: &Open) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    nuzky_vision::runtime::require()?;
    let view = open.host.session.state()?;
    jobs::spawn("faces", move |cancel, report| {
        vision::get(REFRAME, cancel, report)?;
        let report = &mut |p, phase: Option<&str>| report(p, phase.unwrap_or_default());
        let covered = nuzky_core::vision::face_check(&view.project, cancel, report)?;
        Ok(json!({ "covered": covered, "revision": view.stamp.revision, "sessionEpoch": view.stamp.session_epoch }))
    })
}

/// Writes the captions as `.srt` files named after `name`, one per language, into a folder of the cache that holds only
/// them, and answers where they are.
fn caption_files(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    open.check_epoch(args.epoch())?;
    let dir = cache.join("captions");
    let video = dir.join(format!("{}.mp4", args.text("name")?));
    reading(open, explain, move |host| {
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).context("NOT_WRITABLE: the captions could not be saved")?;
        nuzky_core::export::save_captions(&host.session.state()?.project, &host.transcripts, &video, true)
            .map_err(Error::msg)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use nuzky_engine::edit::{CaptionSegment, EditCmd, caption_presets};
    use nuzky_engine::model::{Asset, AssetKind};
    use nuzky_engine::speech::Word;

    use super::*;

    fn asset(id: &str) -> Asset {
        Asset {
            id: id.into(),
            name: id.into(),
            path: format!("/videos/{id}.mov"),
            kind: AssetKind::Video,
            duration_us: 4_000_000,
            width: 1080,
            height: 1920,
            fps: 30.0,
            has_audio: true,
            rotation: 0,
            mirror: false,
            credit: None,
            part: None,
        }
    }

    #[test]
    fn a_clip_added_after_the_captions_is_named_until_it_has_some() {
        let mut project = Project::new("Captions");
        let ids = ["said", "quiet", "new"];
        project.apply(EditCmd::AddAssets { assets: ids.map(asset).to_vec() }).unwrap();
        let clips = ids.map(|id| {
            let add = EditCmd::AddClip { asset_id: id.into(), start_us: None, track_id: None };
            project.apply(add).unwrap().select[0].clone()
        });
        let word = |start_us| Word { start_us, end_us: start_us + 400_000, text: "hello".into(), probability: 1.0 };
        let heard = HashMap::from([("said".to_owned(), vec![word(1_000_000)]), ("quiet".to_owned(), vec![])]);
        let derived = |project: &Project| Derived::new(project, heard.clone(), vec!["new".into()]);
        assert!(uncaptioned(&project, &derived(&project)).is_empty(), "there are no captions to miss");

        let caption = |start_us: i64| CaptionSegment {
            start_us,
            end_us: start_us + 400_000,
            text: "hello".into(),
            words: Vec::new(),
        };
        let look = &caption_presets()[0];
        let add = |at| EditCmd::AddCaptions {
            segments: vec![caption(at)],
            style: look.style.clone(),
            anim_in: None,
            anim_out: None,
            transform: None,
            translation: None,
        };
        let mut captioned = project.clone();
        captioned.apply(add(1_000_000)).unwrap();
        assert_eq!(uncaptioned(&captioned, &derived(&captioned)), [clips[2].clone()]);

        project.apply(add(9_000_000)).unwrap();
        assert_eq!(uncaptioned(&project, &derived(&project)), [clips[0].clone()]);
    }
}
