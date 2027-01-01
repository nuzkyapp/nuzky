//! `nuzky template`: the saved templates, their files, and new projects of them with the shots already filled.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use nuzky_engine::edit::{EditCmd, new_id};
use nuzky_engine::model::ProjectTeam;
use nuzky_mcp::templates::{self, EmptyClip, ShareChoices, SharePlan, SoundOrigin};
use nuzky_mcp::{songs, team_library};

pub const USAGE: &str =
    "  nuzky template list [--team <id>]       the user's templates and those made by Nuzky, or those the team shares, with
      their shots, as JSON
  nuzky template save <project.nuzky> <name> [--replace]
      keeps the project as a template: its texts, caption look, animations, transitions, music and layout stay, and its
      footage becomes empty shots; what does not go in is listed
  nuzky template use <name | file.nuzkytemplate> <out.nuzky> [<video or picture>...] [--off-beat]
      a new project of the template with the files in its shots, in order, each trimmed or slowed to its shot; the cuts
      go to the beat of its song unless --off-beat; a team's template goes by its id in the list
  nuzky template songs <project.nuzky>
      downloads the songs from YouTube the project holds only silence in place of, with every clip and trim as it was
  nuzky template export <name> <out.nuzkytemplate>
  nuzky template import <file.nuzkytemplate>
      a template as one file with its media, to use on another computer; import says what this one lacks
  nuzky template share <name> <team id> [--empty-videos] [--not-from-youtube] [--replace]
      gives the template to the team with the fonts and LUTs it needs; a song from YouTube goes as a link and never as
      sound, and a video only as an empty shot, which --empty-videos makes of it; --not-from-youtube says that sounds
      Nuzky can't place are none of YouTube's
";

pub fn run(args: &[String], cache: &Path) -> Result<()> {
    const FLAGS: [&str; 5] = ["--replace", "--off-beat", "--team", "--empty-videos", "--not-from-youtube"];
    let flag = |name: &str| args.iter().any(|a| a == name);
    let words: Vec<&str> = args.iter().map(String::as_str).filter(|a| !a.starts_with("--")).collect();
    let unknown = args.iter().find(|a| a.starts_with("--") && !FLAGS.contains(&a.as_str()));
    if let Some(unknown) = unknown {
        bail!("Unknown option {unknown}\n{USAGE}");
    }
    match words.as_slice() {
        ["list", team] if flag("--team") => {
            println!("{}", serde_json::to_string_pretty(&templates::list_team(team)?)?)
        }
        ["list"] if !flag("--team") => println!("{}", serde_json::to_string_pretty(&templates::list())?),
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
        ["songs", project] => bring_songs(Path::new(project), cache)?,
        ["share", which, team] => {
            let id = templates::find(which)?.id;
            let mut choices = ShareChoices::default();
            let plan = templates::share_plan(team, &id, &choices)?;
            if flag("--empty-videos") {
                let clips = plan.videos.iter().filter_map(|video| video.clip_ids.first());
                choices.empty = clips.map(|clip| EmptyClip { clip_id: clip.clone(), name: None }).collect();
            }
            if flag("--not-from-youtube") {
                let sounds = plan.unsure.iter().map(|sound| sound.asset_id.clone());
                choices.origins = sounds.map(|asset_id| SoundOrigin { asset_id, youtube: None }).collect();
            }
            let shared = templates::share(team, &id, &choices, flag("--replace"))?;
            for line in told(&plan) {
                eprintln!("{line}");
            }
            println!("{shared}");
        }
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

fn told(plan: &SharePlan) -> Vec<String> {
    let fonts = plan.fonts.iter().map(|font| font.file_name.clone()).collect::<Vec<_>>();
    let luts = plan.luts.iter().map(|lut| lut.name.clone()).collect::<Vec<_>>();
    let lines = [
        ("Goes as a link, with silence in its place", &plan.songs),
        ("Goes along, so the team needs the rights to it", &[&plan.sounds[..], &fonts].concat()),
        ("Goes along", &luts),
        ("A font of this system that others may lack", &plan.system_fonts),
        ("From a plugin, which does not go along", &plan.effects),
    ];
    let lines = lines.into_iter().flat_map(|(what, names)| names.iter().map(move |name| format!("{what}: {name}")));
    lines.collect()
}

fn bring_songs(path: &Path, cache: &Path) -> Result<()> {
    let session = crate::open_to_edit(path, nuzky_session::Mode::Write)?;
    let songs = songs::missing(&session.state()?.project);
    ensure!(!songs.is_empty(), "No song from YouTube is missing in {}", path.display());
    let mut failed = 0;
    for song in &songs {
        let project = session.state()?.project;
        let put = songs::bring_back(&project, &song.asset_id, cache, || false, |_| {})
            .and_then(|edit| session.edit(vec![edit], None, nuzky_session::Expect::default()));
        match put {
            Ok(_) => eprintln!("{} plays again", song.title),
            Err(error) => {
                failed += 1;
                eprintln!("{} stays silent: {error:#}", song.title);
            }
        }
    }
    session.disconnect()?;
    ensure!(failed == 0, "{failed} of {} songs did not come", songs.len());
    Ok(())
}

fn make(which: &str, out: &Path, files: &[&str], beat: bool, cache: &Path) -> Result<()> {
    let (timeline, team) = if which.ends_with(&format!(".{}", templates::EXTENSION)) {
        (templates::timeline_in(Path::new(which))?, None)
    } else {
        let found = templates::find(which)?;
        (templates::timeline(&found.id)?, found.team)
    };
    let mut project = templates::project(timeline)?;
    if let Some(team) = team.map(|team| team_library::team(&team)).transpose()?.flatten() {
        project.team = Some(ProjectTeam { id: team.id, name: team.name });
        project.version = project.format();
    }
    templates::download_songs(&mut project, cache, || false)?;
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
