//! `nuzky style`: learn a creator's EDIT.md from recordings and their finished cuts or from
//! timelines they cut in another editor, CapCut drafts among them, and score any cut of a recording against the creator's
//! own. Everything runs on this computer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail, ensure};
use nuzky_analysis::style as learning;
use nuzky_engine::speech::map_words;
use nuzky_mcp::style::{self, Hearing};
use nuzky_mcp::transcript::best_model;
use nuzky_session::transcripts::TranscriptStore;
use serde_json::json;

pub const USAGE: &str = "  nuzky style learn [--out <EDIT.md>] [--replace] [--lang auto|cs|en] [--from <timeline.otio|CapCut draft folder>]... [<recording> <cut>]...
  nuzky style compare [--lang auto|cs|en] <recording> <cut> <project.nuzky>
  nuzky style template [--json] [--leave-out <rule>]... [--add | --project <project.nuzky>] (<finished video> | --link <YouTube link> [--rights-confirmed])
      how a finished video is edited, measured on this computer as numbers only; --add puts it into your style,
      --project makes one project cut like it";

pub fn run(args: &[String], cache: &Path) -> Result<()> {
    if args.first().map(String::as_str) == Some("template") {
        return template(&args[1..], cache);
    }
    let mut language = "auto".to_owned();
    let mut out = None;
    let mut replace = false;
    let mut files = Vec::new();
    let mut timelines = Vec::new();
    let mut rest = args.iter().skip(1);
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--lang" => language = rest.next().context("--lang needs a value")?.clone(),
            "--out" => out = Some(PathBuf::from(rest.next().context("--out needs a path")?)),
            "--replace" => replace = true,
            "--from" => timelines
                .push(PathBuf::from(rest.next().context("--from needs a timeline file or a CapCut draft's folder")?)),
            _ if arg.starts_with("--") => bail!("Unknown option {arg}\n{USAGE}"),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    let store = TranscriptStore::open()?;
    let video = |path: &Path| {
        let mut told = false;
        style::video(path, &language, &Hearing::default(), &store, cache, &AtomicBool::new(false), |_| {
            if !std::mem::replace(&mut told, true) {
                eprintln!("Recognising speech in {} with {}", path.display(), best_model());
            }
        })
    };
    match args.first().map(String::as_str) {
        Some("compare") if files.len() == 3 && out.is_none() && !replace && timelines.is_empty() => {
            let recording = video(&files[0])?;
            let cut = video(&files[1])?;
            let alignment = style::aligned(&recording, &cut, cache, &|| false)?;
            let human: Vec<bool> =
                alignment.places(&recording.record.words, &cut.record.words).iter().map(Option::is_some).collect();
            let agent = project_keeps(&files[2], &recording, &store)?;
            let score = learning::score(&recording.record.words, &human, &agent);
            println!("{}", serde_json::to_string_pretty(&json!({"score": score, "pieces": alignment.pieces}))?);
        }
        Some("learn") if !(files.is_empty() && timelines.is_empty()) && files.len() % 2 == 0 => {
            let default = learning::style_path();
            let out = out.unwrap_or_else(|| default.clone());
            ensure!(
                replace || out.symlink_metadata().is_err(),
                "{} already exists and may hold your own changes. Pass --replace to overwrite it, or --out for another file.",
                out.display()
            );
            let mut lessons = Vec::new();
            for pair in files.chunks(2) {
                let recording = video(&pair[0])?;
                let cut = video(&pair[1])?;
                eprintln!("Comparing {} with {}", pair[1].display(), pair[0].display());
                lessons.push(style::compare(&recording, &cut, &store, cache, &|| false)?);
            }
            for timeline in &timelines {
                let plan = style::plan(timeline);
                if let Some(error) = plan.error {
                    bail!("Cannot learn from {}: {error}", timeline.display());
                }
                for line in &plan.unread {
                    eprintln!("Not read in {}: {line}", timeline.display());
                }
                let taught = style::timeline_lessons(timeline, &store, &|| false, |path| video(path))?;
                for (recording, evidence) in taught {
                    match evidence {
                        Ok(evidence) => {
                            eprintln!("Learning from {recording} as {} cut it", plan.name);
                            lessons.push(evidence);
                        }
                        Err(why) => eprintln!("Not learning from {recording} in {}: {why}", timeline.display()),
                    }
                }
            }
            ensure!(!lessons.is_empty(), "Nothing to learn from: no recording with speech is cut in these timelines");
            let sources: Vec<learning::Source> = lessons.iter().map(style::Evidence::source).collect();
            let learned = learning::learned(&sources);
            // The style the app shows is a version, keeps the creator's own rules and can be undone. What it learned
            // from is kept as the app's learning keeps it, so Your style shows how well the videos back each rule and
            // later learning builds on them. It is kept first: a failure on the way leaves suggestions, never a
            // replaced style without what it was learned from.
            if same_file(&out, &default) {
                let style_store = style::Store::default();
                for evidence in lessons {
                    style_store.keep_evidence(evidence)?;
                }
                style_store.replace(&learned, "Learned with nuzky style learn", None)?;
            } else {
                write_new(&out, learned.document().as_bytes())?;
            }
            eprintln!("Wrote {}", out.display());
        }
        _ => bail!("Usage:\n{USAGE}"),
    }
    Ok(())
}

/// `nuzky style template`: measures a finished video, says what it teaches and, when asked, puts it into the style
/// or into one project.
fn template(args: &[String], cache: &Path) -> Result<()> {
    let (mut json, mut add, mut rights) = (false, false, false);
    let (mut project, mut link, mut video) = (None, None, None);
    let mut leave_out = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--add" => add = true,
            "--rights-confirmed" => rights = true,
            "--project" => project = Some(PathBuf::from(rest.next().context("--project needs a project file")?)),
            "--link" => link = Some(rest.next().context("--link needs a YouTube link")?.clone()),
            "--leave-out" => leave_out.push(rest.next().context("--leave-out needs a rule's title")?.clone()),
            _ if arg.starts_with("--") => bail!("Unknown option {arg}\n{USAGE}"),
            _ if video.is_none() => video = Some(PathBuf::from(arg)),
            _ => bail!("Give one finished video\n{USAGE}"),
        }
    }
    ensure!(video.is_some() != link.is_some(), "Give a finished video or --link, one of them\n{USAGE}");
    ensure!(!(add && project.is_some()), "Use --add or --project, not both");
    if rights {
        nuzky_mcp::sounds::confirm_youtube_rights()?;
    }
    let cancel = AtomicBool::new(false);
    let (path, name, fetched) = match (video, link) {
        (Some(video), _) => (video, None, false),
        (None, Some(link)) => {
            eprintln!("Downloading the video into Nuzky's cache");
            let (path, title) = style::fetch_link(&link, cache, &cancel, |_| {})?;
            (path, Some(title), true)
        }
        (None, None) => unreachable!("one of them was given"),
    };
    let mut told = false;
    let measured = style::measure(
        &path,
        name.as_deref(),
        &Hearing::default(),
        cache,
        &cancel,
        |_| {
            if !std::mem::replace(&mut told, true) {
                eprintln!("Recognising speech in {} with {}", path.display(), best_model());
            }
        },
        &mut |_| {},
    );
    if fetched {
        std::fs::remove_file(&path).ok();
    }
    let template = measured?;
    for title in &leave_out {
        ensure!(template.rules.iter().any(|r| &r.title == title), "The template has no rule {title}");
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&template)?);
    } else {
        let shape = template.rules.iter().find(|r| r.title == "Format and length").map(|r| r.summary.as_str());
        println!("{} ({})", template.name, shape.unwrap_or("measured"));
        for rule in template.kept(&leave_out) {
            println!("  {}: {}", rule.title, rule.summary);
        }
        if !template.unmeasured.is_empty() {
            println!("Not measured:");
            for gap in &template.unmeasured {
                println!("  {}: {}", gap.title, gap.why);
            }
        }
    }
    if add {
        let view = style::Store::default().add_template(&template, &leave_out, "", None)?;
        eprintln!(
            "Added to your style as \"{}\"; Versions in Your style bring the style before back",
            view.versions[0].label
        );
    }
    if let Some(project) = project {
        let session = nuzky_session::ProjectSession::open(&project, nuzky_session::Mode::Write, None)
            .with_context(|| format!("Cannot open {} for writing; close it in Nuzky first", project.display()))?;
        let kept = style::project_template(&template, &leave_out)?;
        session.edit(
            vec![nuzky_engine::edit::EditCmd::SetTemplate { template: Some(kept) }],
            None,
            nuzky_session::Expect::default(),
        )?;
        session.flush()?;
        session.disconnect()?;
        eprintln!(
            "{} is cut like {} now; Versions in Nuzky bring back the project as it was",
            project.display(),
            template.name
        );
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    let canonical = |p: &Path| {
        let parent = p.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        dunce::canonicalize(parent).ok().map(|dir| dir.join(p.file_name().unwrap_or_default()))
    };
    a == b || canonical(a).is_some_and(|a| canonical(b).is_some_and(|b| a == b))
}

/// Which recording words a project plays: a word counts when the middle of it is heard.
fn project_keeps(path: &Path, recording: &style::Video, store: &TranscriptStore) -> Result<Vec<bool>> {
    let project = crate::load(path.to_str().context("Project path must be UTF-8")?)?;
    let fingerprint = store.fingerprint(&recording.asset)?;
    let transcripts: HashMap<String, Vec<_>> = project
        .assets
        .iter()
        .filter(|a| store.fingerprint(a).is_ok_and(|f| f == fingerprint))
        .map(|a| (a.id.clone(), recording.record.words.clone()))
        .collect();
    ensure!(!transcripts.is_empty(), "{} does not use {}", path.display(), recording.asset.path);
    let heard: HashSet<i64> = map_words(&project, &transcripts).iter().map(|w| w.source_start_us).collect();
    Ok(recording.record.words.iter().map(|w| heard.contains(&w.start_us)).collect())
}

/// Writes beside the target first, so a failure never leaves half a file.
fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("Cannot create {}", parent.display()))?;
    }
    let tmp = path
        .with_file_name(format!(".{}.part", path.file_name().context("Output needs a file name")?.to_string_lossy()));
    std::fs::write(&tmp, bytes)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
        .with_context(|| format!("Cannot write {}", path.display()))
}
