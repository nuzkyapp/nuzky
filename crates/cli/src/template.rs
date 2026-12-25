//! `nuzky template`: the saved templates, their files, and new projects of them with the shots already filled.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_mcp::templates;

pub const USAGE: &str =
    "  nuzky template list                     the user's templates and those made by Nuzky, with their shots, as JSON
  nuzky template save <project.nuzky> <name> [--replace]
      keeps the project as a template: its texts, caption look, animations, transitions, music and layout stay, and its
      footage becomes empty shots; what does not go in is listed
  nuzky template use <name | file.nuzkytemplate> <out.nuzky> [<video or picture>...] [--off-beat]
      a new project of the template with the files in its shots, in order, each trimmed or slowed to its shot; the cuts
      go to the beat of its song unless --off-beat
  nuzky template export <name> <out.nuzkytemplate>
  nuzky template import <file.nuzkytemplate>
      a template as one file with its media, to use on another computer; import says what this one lacks
";

pub fn run(args: &[String], cache: &Path) -> Result<()> {
    let flag = |name: &str| args.iter().any(|a| a == name);
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    let unknown = args.iter().find(|a| a.starts_with("--") && !["--replace", "--off-beat"].contains(&a.as_str()));
    if let Some(unknown) = unknown {
        bail!("Unknown option {unknown}\n{USAGE}");
    }
    match words.as_slice() {
        ["list"] => println!("{}", serde_json::to_string_pretty(&templates::list())?),
        ["save", project, name] => {
            let project = crate::load(project)?;
            let plan = templates::plan(&project)?;
            let info = templates::save(&project, name, None, flag("--replace"))?;
            for line in plan.left_out {
                eprintln!("Not in the template: {line}");
            }
            println!("{}", serde_json::to_string_pretty(&info)?);
        }
        ["use", which, out, files @ ..] => make(which, Path::new(out), files, !flag("--off-beat"), cache)?,
        ["export", which, out] => {
            let out = Path::new(out);
            ensure!(out.symlink_metadata().is_err(), "{} already exists", out.display());
            templates::export(&templates::find(which)?.id, out)?;
            eprintln!("Wrote {}", out.display());
        }
        ["import", file] => {
            let info = templates::import(Path::new(file))?;
            for line in &info.missing {
                eprintln!("{line}");
            }
            println!("{}", serde_json::to_string_pretty(&info)?);
        }
        _ => bail!("Usage:\n{USAGE}"),
    }
    Ok(())
}

fn make(which: &str, out: &Path, files: &[&str], beat: bool, cache: &Path) -> Result<()> {
    let timeline = if which.ends_with(&format!(".{}", templates::EXTENSION)) {
        templates::timeline_in(Path::new(which))?
    } else {
        templates::timeline(&templates::find(which)?.id)?
    };
    let mut project = templates::project(timeline)?;
    for line in templates::missing(&project) {
        eprintln!("{line}");
    }
    if beat {
        let (_, song) = templates::to_beat(&mut project, cache, || false)?;
        if let Some(song) = song {
            eprintln!("{} cuts moved to the beat of {} ({:.0} a minute)", song.cuts_moved_to_beat, song.name, song.bpm);
        }
    }
    let shots: Vec<(String, String)> = project
        .empty_shots()
        .iter()
        .map(|c| (c.id.clone(), format!("{:.1} s at {:.1} s", c.duration_us as f64 / 1e6, c.start_us as f64 / 1e6)))
        .collect();
    ensure!(files.len() <= shots.len(), "The template has {} shots and {} files were given", shots.len(), files.len());
    for (file, (clip_id, at)) in files.iter().zip(&shots) {
        let asset = nuzky_engine::media::probe(Path::new(file), new_id())?;
        nuzky_session::network::allow_picked(std::slice::from_ref(&asset))?;
        let asset_id = asset.id.clone();
        project.apply(EditCmd::AddAssets { assets: vec![asset] })?;
        project
            .apply(EditCmd::ReplaceClip { clip_id: clip_id.clone(), asset_id, source_in_us: None })
            .with_context(|| format!("The shot of {at}"))?;
    }
    for (_, at) in shots.iter().skip(files.len()) {
        eprintln!("Still empty: the shot of {at}");
    }
    let _lock = nuzky_session::lock_project(out, true)?;
    ensure!(out.symlink_metadata().is_err(), "Project already exists: {}", out.display());
    nuzky_session::publish_new(out, &project)?;
    eprintln!("Wrote {}", out.display());
    Ok(())
}
