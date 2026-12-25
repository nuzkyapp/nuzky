use crate::qa_support::*;
use nuzky_engine::{
    edit::{EditCmd, Editor, TimeRange},
    media::probe,
    model::*,
    recap::{Recap, RecapCut, RecapOptions, RecapWord, render},
};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const S: i64 = 1_000_000;

fn sound(id: &str) -> Asset {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sounds").join(format!("{id}.ogg"));
    probe(&path, id.into()).unwrap()
}

/// The first `length` of a 20 s vertical talking-head take with a 440 Hz tone, without `cuts`, with the built-in swish.
fn recap(dir: &Path, length: i64, cuts: &[(i64, i64)]) -> Recap {
    let take = dir.join("take.mp4");
    if !take.exists() {
        let face = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../site/public/media/ugc.jpg");
        ff(
            &[
                "-loop",
                "1",
                "-framerate",
                "30",
                "-i",
                face.to_str().unwrap(),
                "-f",
                "lavfi",
                "-i",
                "sine=f=440:r=48000:d=20",
                "-vf",
                "scale=270:480",
                "-t",
                "20",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
            ],
            &take,
        );
    }
    let mut before = Project::new("Recap QA");
    before.assets.push(probe(&take, "take".into()).unwrap());
    before.tracks[0].clips.push(clip("take-clip", "take", 0, length));
    let mut editor = Editor::new(before.clone());
    editor
        .apply(
            EditCmd::RippleDeleteRanges {
                ranges: cuts.iter().map(|&(start_us, end_us)| TimeRange { start_us, end_us }).collect(),
                keep_track_ids: None,
            },
            None,
        )
        .unwrap();
    let text = "Dneska vám ukážu jak natočit video na mobil za deset minut potřebujete jen telefon a okno \
                Okno je vaše nejlepší světlo postavte se k němu čelem a kameru dejte do výšky očí";
    let words: Vec<RecapWord> = text
        .split(' ')
        .enumerate()
        .take_while(|&(i, _)| i as i64 * 600_000 + 400_000 <= length)
        .map(|(i, text)| {
            let start_us = i as i64 * 600_000;
            let middle = start_us + 200_000;
            RecapWord {
                start_us,
                end_us: start_us + 400_000,
                text: text.into(),
                removed: cuts.iter().any(|&(a, b)| a <= middle && middle < b),
            }
        })
        .collect();
    let in_cut = |(a, b): (i64, i64)| {
        words.iter().filter(|w| w.removed && a <= w.start_us + 200_000 && w.start_us + 200_000 < b).count()
    };
    Recap {
        cuts: cuts
            .iter()
            .map(|&(start_us, end_us)| RecapCut { start_us, end_us, words: in_cut((start_us, end_us)), retakes: 0 })
            .collect(),
        before,
        after: editor.project,
        words,
        transcribed: true,
        swish: Some(sound("swish-tiny")),
        whoosh: None,
        land: None,
    }
}

#[test]
fn recap_replaces_files_only_when_asked_and_stops_when_cancelled() {
    let d = dir("recap-refuse");
    let long = recap(&d, 20 * S, &[(2 * S, 4 * S), (10 * S, 12_500_000)]);
    let out = d.join("existing.mp4");
    std::fs::write(&out, b"someone's video").unwrap();
    let options = RecapOptions::default();
    let error = render(&long, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap_err();
    assert!(error.to_string().contains("OUTPUT_EXISTS"), "{error:#}");
    assert_eq!(std::fs::read(&out).unwrap(), b"someone's video");

    let cancel = AtomicBool::new(false);
    let fresh = d.join("cancelled.mp4");
    let error = render(&long, &d.join("cache"), &fresh, &options, &cancel, |p| {
        if p > 0.1 {
            cancel.store(true, Ordering::Relaxed);
        }
    })
    .unwrap_err();
    assert!(error.to_string().starts_with("CANCELLED"), "{error:#}");
    assert!(!fresh.exists());
    assert!(
        !std::fs::read_dir(&d).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".nuzky-part-"))
    );

    let credits = d.join("existing.credits.txt");
    std::fs::write(&credits, b"someone's notes").unwrap();
    let mut credited = recap(&d, 2 * S, &[(S / 2, S)]);
    credited.after.assets.iter_mut().find(|a| a.id == "take").unwrap().credit = Some(Credit {
        source: "youtube".into(),
        id: "take".into(),
        title: "Take".into(),
        author: "Someone".into(),
        license: License::CcBy,
        license_version: "4.0".into(),
        license_url: "https://creativecommons.org/licenses/by/4.0/".into(),
        url: String::new(),
    });
    let again =
        |options: &RecapOptions| render(&credited, &d.join("cache"), &out, options, &AtomicBool::new(false), |_| {});
    let options = RecapOptions { replace_existing: true, ..Default::default() };
    let error = again(&options).unwrap_err();
    assert!(error.to_string().contains("OUTPUT_EXISTS"), "{error:#}");
    assert_eq!(std::fs::read(&credits).unwrap(), b"someone's notes");
    again(&RecapOptions { replace_credits: true, ..options }).unwrap();
    assert!(std::fs::read_to_string(&credits).unwrap().contains("Someone"));
}
