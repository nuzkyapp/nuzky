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

/// A 20 s vertical talking-head take with a 440 Hz tone, cut at 2–4 s and 10–12.5 s, with the built-in swish.
fn recap(dir: &Path) -> Recap {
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
    before.tracks[0].clips.push(clip("take-clip", "take", 0, 20 * S));
    let mut editor = Editor::new(before.clone());
    let cut = |a: i64, b: i64| TimeRange { start_us: a, end_us: b };
    editor
        .apply(
            EditCmd::RippleDeleteRanges {
                ranges: vec![cut(2 * S, 4 * S), cut(10 * S, 12_500_000)],
                keep_track_ids: None,
            },
            None,
        )
        .unwrap();
    let text = "Dneska vám ukážu jak natočit video na mobil za deset minut potřebujete jen telefon a okno \
                Okno je vaše nejlepší světlo postavte se k němu čelem a kameru dejte do výšky očí";
    let cuts = [(2 * S, 4 * S), (10 * S, 12_500_000)];
    let words: Vec<RecapWord> = text
        .split(' ')
        .enumerate()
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
        cuts: vec![
            RecapCut { start_us: 2 * S, end_us: 4 * S, words: in_cut(cuts[0]), retakes: 1 },
            RecapCut { start_us: 10 * S, end_us: 12_500_000, words: in_cut(cuts[1]), retakes: 0 },
        ],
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
    let recap = recap(&d);
    let out = d.join("existing.mp4");
    std::fs::write(&out, b"someone's video").unwrap();
    let options = RecapOptions::default();
    let error = render(&recap, &d.join("cache"), &out, &options, &AtomicBool::new(false), |_| {}).unwrap_err();
    assert!(error.to_string().contains("OUTPUT_EXISTS"), "{error:#}");
    assert_eq!(std::fs::read(&out).unwrap(), b"someone's video");

    let cancel = AtomicBool::new(false);
    let fresh = d.join("cancelled.mp4");
    let error = render(&recap, &d.join("cache"), &fresh, &options, &cancel, |p| {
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
    let mut credited = recap;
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
