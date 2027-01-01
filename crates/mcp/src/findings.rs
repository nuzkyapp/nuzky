//! What analyze, find_broll and track_object found, as an agent reads it: each thing once, only what is not as usual,
//! and of a long file as much as one answer can hold, with how to ask for the rest. Plugins and the app read the same
//! findings whole.
use anyhow::{Result, ensure};
use nuzky_analysis::{Attempt, Beats, Filler, ProgramLoudness, Retakes};
use nuzky_vision::scene::Seen;
use serde_json::{Map, Value, json};

use crate::broll::Broll;
use crate::takes::{Part, TakeGroup};

/// Words by get_transcript's numbers, which give their times.
fn said(from: usize, to: usize, text: &str) -> String {
    format!("{from}-{to} {text}")
}

fn attempt(attempt: &Attempt) -> String {
    let mut marks = Vec::new();
    if !attempt.complete {
        marks.push("incomplete".to_owned());
    }
    for (count, what) in [(attempt.fillers, "filler"), (attempt.stutters, "stutter"), (attempt.pauses, "pause")] {
        match count {
            0 => {}
            1 => marks.push(format!("1 {what}")),
            _ => marks.push(format!("{count} {what}s")),
        }
    }
    let marks = if marks.is_empty() { String::new() } else { format!("[{}] ", marks.join(", ")) };
    said(attempt.from, attempt.to, &format!("{marks}{}", attempt.text))
}

fn attempts(sentences: &[Attempt]) -> Vec<String> {
    sentences.iter().map(attempt).collect()
}

pub(crate) fn fillers(found: &[Filler]) -> Vec<String> {
    found.iter().map(|filler| said(filler.from, filler.to, &filler.text)).collect()
}

pub(crate) fn retakes(found: &Retakes) -> Value {
    let groups: Vec<Value> = found
        .groups
        .iter()
        .map(|group| json!({"sentences": attempts(&group.sentences), "keep": group.keep, "why": group.why}))
        .collect();
    let review: Vec<Value> = found
        .review
        .iter()
        .map(|review| json!({"sentences": attempts(&review.sentences), "reason": review.reason}))
        .collect();
    json!({"groups": groups, "fillers": fillers(&found.fillers), "unfinished": fillers(&found.unfinished),
        "review": review, "maybe_fillers": fillers(&found.maybe), "suggested_delete": found.suggested_delete})
}

pub(crate) fn takes(groups: &[TakeGroup]) -> Vec<Value> {
    let take = |take: &crate::takes::Take| {
        let mut words: Vec<[usize; 2]> = Vec::new();
        let mut cut_ids: Vec<&str> = Vec::new();
        for part in &take.parts {
            match part {
                Part::Live { from, to } => words.push([*from, *to]),
                Part::Cut { cut_id, .. } => cut_ids.push(cut_id),
            }
        }
        cut_ids.dedup();
        let mut told = json!({"text": take.text, "at_us": take.at_us, "said_us": take.said_us});
        if !words.is_empty() {
            told["words"] = json!(words);
        }
        if !cut_ids.is_empty() {
            told["cut_ids"] = json!(cut_ids);
        }
        if !take.complete {
            told["complete"] = json!(false);
        }
        for (field, count) in [("fillers", take.fillers), ("stutters", take.stutters), ("pauses", take.pauses)] {
            if count > 0 {
                told[field] = json!(count);
            }
        }
        told
    };
    let group = |group: &TakeGroup| {
        let takes: Vec<Value> = group.takes.iter().map(take).collect();
        json!({"takes": takes, "best": group.best, "why": group.why, "kept": group.kept})
    };
    groups.iter().map(group).collect()
}

/// Levels an answer gives unless the agent asks for a narrower window, and the most it gives.
const USUAL_LEVELS: i64 = 600;
const MOST_LEVELS: i64 = 3_000;
const SHORT_US: i64 = 100_000;
const WINDOWS_US: [i64; 9] =
    [SHORT_US, 200_000, 500_000, 1_000_000, 2_000_000, 5_000_000, 10_000_000, 30_000_000, 60_000_000];
const LOUD_MOMENTS: usize = 5;

/// The part of a file `range_us` asks for, its whole when left out.
pub(crate) fn part(duration_us: i64, range_us: Option<[i64; 2]>) -> Result<(i64, i64)> {
    let [start, end] = range_us.unwrap_or([0, duration_us]);
    ensure!(
        range_us.is_none() || 0 <= start && start < end && end <= duration_us,
        "INVALID_RANGE: range_us is a half-open range of the file's own microseconds inside 0..{duration_us}"
    );
    Ok((start, end))
}

/// The windows an agent gets levels of: `first..last`, counted from the start of the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Windows {
    pub us: i64,
    first: i64,
    last: i64,
}

pub(crate) fn windows((start, end): (i64, i64), window_us: Option<i64>) -> Result<Windows> {
    let over = |us: i64| Windows { us, first: start / us, last: (end + us - 1) / us };
    let count = |windows: Windows| windows.last - windows.first;
    let Some(us) = window_us else {
        let usual = WINDOWS_US.into_iter().map(over).find(|windows| count(*windows) <= USUAL_LEVELS);
        return Ok(usual.unwrap_or_else(|| over((end - start) / (USUAL_LEVELS - 1) + 1)));
    };
    ensure!((10_000..=3_600_000_000).contains(&us), "INVALID_ARGUMENTS: loudness window_us must be 10000..=3600000000");
    let windows = over(us);
    ensure!(
        count(windows) <= MOST_LEVELS,
        "INVALID_ARGUMENTS: window_us {us} gives {} values here, at most {MOST_LEVELS} an answer; ask for a part of the \
         file with range_us or give a wider window_us",
        count(windows)
    );
    Ok(windows)
}

/// `levels` are those of the whole file in `windows`, and `short` in windows of a tenth of a second, which show a clap
/// or a shout that a wide window evens out.
pub(crate) fn loudness(
    windows: Windows,
    levels: &[f32],
    short: Option<&[f32]>,
    program: &ProgramLoudness,
    duration_us: i64,
) -> Value {
    let whole = |level: f32| level.round() as i64;
    let within = |last: i64, all: usize| (last.max(0) as usize).min(all);
    let (first, last) = (within(windows.first, levels.len()), within(windows.last, levels.len()));
    let dbfs: Vec<i64> = levels[first..last].iter().copied().map(whole).collect();
    let (start, end) = (windows.first * windows.us, (windows.last * windows.us).min(duration_us));
    let tenth = |level: f32| (f64::from(level) * 10.0).round() / 10.0;
    let mut found = json!({"window_us": windows.us, "range_us": [start, end], "dbfs": dbfs,
        "integrated_lufs": program.integrated_lufs.map(tenth), "true_peak_dbtp": tenth(program.true_peak_dbtp)});
    if let Some(short) = short {
        let (first, last) = (within(start / SHORT_US, short.len()), within(end / SHORT_US, short.len()));
        let mut order: Vec<usize> = (first..last).collect();
        order.sort_by(|a, b| short[*b].total_cmp(&short[*a]).then(a.cmp(b)));
        let mut loudest: Vec<usize> = Vec::new();
        let apart = (windows.us / SHORT_US) as usize;
        for at in order {
            if loudest.len() == LOUD_MOMENTS || short[at] <= -100.0 {
                break;
            }
            if loudest.iter().all(|other| other.abs_diff(at) >= apart) {
                loudest.push(at);
            }
        }
        found["loudest"] =
            json!(loudest.iter().map(|&at| [at as i64 * SHORT_US, whole(short[at])]).collect::<Vec<_>>());
        found["omitted"] = json!("shorter windows: give window_us, with range_us for a part of the file");
    }
    found
}

pub(crate) fn needs_short(windows: Windows) -> bool {
    windows.us > SHORT_US
}

pub(crate) const SHORT_WINDOW_US: i64 = SHORT_US;

/// Beats an answer lists without being asked for them, and the most it lists.
const FEW_BEATS: usize = 64;
const MOST_BEATS: usize = 1_000;

pub(crate) fn beats(found: &Beats, range: Option<(i64, i64)>) -> Value {
    let all = &found.beats_us;
    let mut told = json!({"bpm": found.bpm, "confidence": found.confidence, "beats": all.len(),
        "first_downbeat": found.first_downbeat, "first_downbeat_us": all.get(found.first_downbeat),
        "steady_from_us": found.steady_from_us, "drops": found.drops, "sections": found.sections});
    if range.is_none() && all.len() > FEW_BEATS {
        told["omitted"] = json!("beats_us: ask again with range_us for the times of the beats in a part of the file");
        return told;
    }
    let (start, end) = range.unwrap_or((i64::MIN, i64::MAX));
    let first = all.partition_point(|&at| at < start);
    let last = all.partition_point(|&at| at < end).max(first);
    let listed = last.min(first + MOST_BEATS);
    told["first_listed"] = json!(first);
    told["beats_us"] = json!(all[first..listed]);
    if listed < last {
        told["omitted"] = json!(format!("beats_us from {}: ask again with range_us from there", all[listed]));
    }
    told
}

pub(crate) fn broll(found: &Broll) -> Value {
    let mut told = json!({"from": found.from, "to": found.to, "text": found.text, "said": found.said,
        "asset_id": found.asset_id, "start_us": found.start_us, "duration_us": found.duration_us});
    if found.duration_us < found.end_us - found.start_us {
        told["said_us"] = json!(found.end_us - found.start_us);
    }
    told
}

/// Rows `[t_us, timeline_us, box]`, with what is not as asked last: a look that shows something else, or other
/// regions. `seen_as` are the names of what the looks that match show.
pub(crate) fn track(seen: &[Seen], timeline: impl Fn(i64) -> Value) -> Map<String, Value> {
    let mut names: Vec<&str> = Vec::new();
    let mut rows = Vec::new();
    for look in seen {
        let mut row = vec![json!(look.t_us), timeline(look.t_us), json!(look.region)];
        let mut other = Map::new();
        if !look.matches {
            other.insert("matches".into(), json!(false));
            other.insert("seen".into(), json!(look.seen));
        } else if !names.contains(&look.seen.as_str()) {
            names.push(&look.seen);
        }
        if look.others > 0 {
            other.insert("others".into(), json!(look.others));
        }
        if !other.is_empty() {
            row.push(Value::Object(other));
        }
        rows.push(Value::Array(row));
    }
    Map::from_iter([("seen_as".to_owned(), json!(names)), ("track".to_owned(), Value::Array(rows))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_file_gives_few_numbers_and_a_part_of_it_gives_them_all() {
        let hour = 3_600_000_000;
        for (duration, window) in
            [(30_000_000, 100_000), (75_000_000, 200_000), (600_000_000, 1_000_000), (hour, 10_000_000)]
        {
            let windows = windows((0, duration), None).unwrap();
            assert_eq!(windows.us, window, "{duration}");
            assert!(windows.last - windows.first <= USUAL_LEVELS);
        }
        assert!(windows((0, 60 * hour), None).is_ok_and(|w| w.last - w.first <= USUAL_LEVELS));
        assert!(windows((0, 600_000_000), Some(10_000)).unwrap_err().to_string().contains("range_us"));

        let mut short = vec![-30.0_f32; 6_000];
        short[4_321] = -3.4;
        let levels = vec![-29.6_f32; 600];
        let program = ProgramLoudness { integrated_lufs: Some(-23.0), true_peak_dbtp: -3.0 };
        let all = loudness(windows((0, 600_000_000), None).unwrap(), &levels, Some(&short), &program, 600_000_000);
        assert_eq!((all["dbfs"].as_array().unwrap().len(), &all["dbfs"][0]), (600, &json!(-30)));
        assert_eq!(all["loudest"][0], json!([432_100_000, -3]), "a clap a wide window evens out");
        let part = windows((432_050_000, 432_250_000), Some(100_000)).unwrap();
        let part = loudness(part, &short, None, &program, 600_000_000);
        assert_eq!((&part["range_us"], &part["dbfs"]), (&json!([432_000_000, 432_300_000]), &json!([-30, -3, -30])));

        let song = Beats {
            bpm: 120.0,
            confidence: 0.9,
            beats_us: (0..7_200).map(|beat| beat * 500_000).collect(),
            first_downbeat: 2,
            steady_from_us: 1_000_000,
            drops: vec![],
            sections: vec![],
        };
        let told = beats(&song, None);
        assert_eq!((&told["beats"], &told["first_downbeat_us"]), (&json!(7_200), &json!(1_000_000)));
        assert!(told.get("beats_us").is_none() && told["omitted"].as_str().unwrap().contains("range_us"), "{told}");
        let told = beats(&song, Some((10_000_000, 11_000_000)));
        assert_eq!((&told["first_listed"], &told["beats_us"]), (&json!(20), &json!([10_000_000, 10_500_000])));
        let told = beats(&song, Some((0, hour)));
        assert_eq!(told["beats_us"].as_array().unwrap().len(), MOST_BEATS);
        assert!(told["omitted"].as_str().unwrap().contains("500000000"), "{told}");
    }
}
