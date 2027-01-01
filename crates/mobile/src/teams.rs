//! Teams on the phone (`nuzky_core::teams`, `nuzky_core::team_sync`). Every call names the account the app showed, and
//! those that change the open project its epoch too. All of it is jobs: it reads the disk, and the people, the history
//! and what is deleted for good wait for the network.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use anyhow::{Context, Result};
use nuzky_core::team_sync::{self, TeamsView};
use nuzky_core::teams::{self, Picked, Place};
use nuzky_mcp::songs;
use nuzky_mcp::team_library::Team;
use nuzky_mcp::templates::ShareChoices;
use nuzky_session::{Expect, store};
use serde::Serialize;
use serde_json::{Value, json};

use crate::account::job;
use crate::args::{Area, Args};
use crate::open::Open;
use crate::{App, emit, jobs, media};

pub const AREA: Area = Area { free, app, project };

struct Shell;

impl team_sync::Window for Shell {
    fn changed(&self, view: &TeamsView) {
        emit("teams", &json!(view), &[]);
    }

    fn left(&self, teams: &[Team]) {
        emit("teamsLeft", &json!(teams), &[]);
    }
}

pub fn start() {
    team_sync::start(Shell, nuzky_core::account::account);
}

/// The account and the team a call is for.
fn of(args: &Args) -> Result<(String, String)> {
    Ok((args.text("account")?, args.text("team")?))
}

fn on_team<T: Serialize>(args: &Args, work: impl FnOnce(&str, &str) -> Result<T> + Send + 'static) -> Result<Value> {
    let (account, team) = of(args)?;
    job(move || Ok(json!(work(&account, &team)?)))
}

/// `on_team` for a call about what its argument `name` says.
fn with<T: Serialize>(
    args: &Args,
    name: &str,
    work: impl FnOnce(&str, &str, &str) -> Result<T> + Send + 'static,
) -> Result<Value> {
    let what = args.text(name)?;
    on_team(args, move |account, team| work(account, team, &what))
}

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "teamsView" => job(|| Ok(json!(team_sync::view()))),
        "teamsSyncNow" => {
            team_sync::nudge();
            Ok(Value::Null)
        }
        "teamCreate" => args.text("account").and_then(|account| {
            let name = args.text("name")?;
            job(move || Ok(json!(teams::create(&account, &name)?)))
        }),
        "teamRename" => with(args, "name", teams::rename),
        "teamDelete" => on_team(args, teams::delete),
        "teamLeave" => on_team(args, teams::leave),
        "teamPeople" => on_team(args, teams::people),
        "teamSetRole" => args.read("role").and_then(|role| {
            with(args, "member", move |account, team, member| teams::set_role(account, team, member, role))
        }),
        "teamRemoveMember" => with(args, "member", teams::remove_member),
        "teamInvite" => with(args, "email", teams::invite),
        "teamWithdrawInvite" => with(args, "invite", teams::withdraw_invite),
        "teamReport" => {
            let item = args.maybe_text("item").map(str::to_owned);
            with(args, "reason", move |account, team, reason| teams::report(account, team, item.as_deref(), reason))
        }
        "teamAddFiles" => add_files(args),
        "teamAddSong" => {
            let rights = args.flag("rights");
            with(args, "link", move |account, team, link| teams::add_song(account, team, link, rights))
        }
        "teamFontChoices" => job(|| Ok(json!(teams::fonts()))),
        "teamRenameItem" => args.text("name").and_then(|name| {
            with(args, "item", move |account, team, item| teams::rename_item(account, team, item, &name))
        }),
        "teamTrashItems" => args.read::<Vec<String>>("items").and_then(|items| {
            let away = args.flag("away");
            on_team(args, move |account, team| teams::trash_items(account, team, &items, away))
        }),
        "teamPurgeItem" => with(args, "item", teams::purge_item),
        "teamEmptyTrash" => on_team(args, teams::empty_trash),
        "teamItemHistory" => with(args, "item", teams::history),
        "teamRevertItem" => args.read("revision").and_then(|revision| {
            with(args, "item", move |account, team, item| teams::revert(account, team, item, revision))
        }),
        "teamRetry" => on_team(args, teams::retry),
        "teamDiscardChange" => with(args, "item", teams::discard),
        "teamStorage" => on_team(args, teams::storage),
        "teamStyle" => on_team(args, teams::style),
        "teamStyleAct" => args
            .read("action")
            .and_then(|action| on_team(args, move |account, team| teams::change_style(account, team, action))),
        "teamOwnStyle" => job(|| Ok(json!(teams::own_style()?))),
        "teamReadyItem" => with(args, "item", teams::ready),
        "teamSoundFile" => with(args, "item", teams::sound_file),
        "teamTemplates" => on_team(args, teams::team_templates),
        "teamSharePlan" => args.read::<ShareChoices>("choices").and_then(|choices| {
            with(args, "id", move |account, team, id| teams::share_plan(account, team, id, &choices))
        }),
        "teamShareTemplate" => args.read::<ShareChoices>("choices").and_then(|choices| {
            let (rights, replace) = (args.flag("rights"), args.flag("replace"));
            with(args, "id", move |account, team, id| {
                teams::share_template(account, team, id, &choices, rights, replace)
            })
        }),
        "songSetup" => job(|| Ok(json!(songs::setup()))),
        _ => return None,
    })
}

/// Adds files the person picked; `cancel` with the job's id stops it.
fn add_files(args: &Args) -> Result<Value> {
    let (account, team) = of(args)?;
    let (kind, paths, role) = (args.read("kind")?, args.read::<Vec<PathBuf>>("paths")?, args.read("role")?);
    let rights = args.flag("rights");
    jobs::spawn("teamAdd", move |cancel, _| {
        Ok(json!(teams::add_files(&account, &team, kind, &paths, role, rights, cancel)?))
    })
}

/// Makes a project of the team from one of its templates and answers its path, to be opened with `open`.
fn new_project(account: &str, team: &str, item: &str, cache: &Path) -> Result<PathBuf> {
    let project = teams::project_from_template(account, team, item, cache, || false)?;
    teams::still(account)?;
    let path = store::new_project_path();
    store::create(&path, &project)?;
    Ok(path)
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    let cache = app.cache.clone();
    Some(match method {
        "teamItems" => args.read("kind").and_then(|kind| {
            let trashed = args.flag("trashed");
            on_team(args, move |account, team| teams::items(account, team, kind, trashed, &cache))
        }),
        "teamNewProject" => with(args, "item", move |account, team, item| new_project(account, team, item, &cache)),
        "teamPicture" => {
            let library = app.library.clone();
            with(args, "item", move |account, team, item| teams::picture(account, team, item, &library, &cache))
        }
        "teamSuggestions" => on_team(args, move |account, team| teams::suggestions(account, Some(team), &cache)),
        "teamAddOwn" => of(args).and_then(|(account, team)| {
            let (ids, rights) = (args.read::<Vec<String>>("ids")?, args.flag("rights"));
            let replace = args.flag("replace");
            jobs::spawn("teamAdd", move |cancel, _| {
                Ok(json!(teams::add_own(&account, &team, &ids, rights, replace, &cache, cancel)?))
            })
        }),
        _ => return None,
    })
}

fn project(method: &str, args: &Args, open: &Open, cache: &Path) -> Option<Result<Value>> {
    let work = match method {
        "teamUseItem" => use_item,
        "setProjectTeam" => set_team,
        "missingSongs" => missing_songs,
        "bringBackSong" => bring_back_song,
        "otherFontVersions" => other_font_versions,
        _ => return None,
    };
    let epoch = args.epoch().context("epoch is missing").map(drop);
    Some(epoch.and_then(|()| open.check_epoch(args.epoch())).and_then(|()| work(args, open, cache)))
}

/// Puts an image or a sound of the team in the project as one undo step, at `startUs` or in the clip `clipId` in place
/// of what it plays. The job ends with the project after it.
fn use_item(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let ((account, team), item) = (of(args)?, args.text("item")?);
    let place = match args.maybe_text("clipId") {
        Some(clip) => Place::Clip(clip.to_owned()),
        None => Place::At(args.int("startUs")?),
    };
    let (host, epoch, cache) = (open.host.clone(), args.epoch().map(str::to_owned), cache.to_path_buf());
    let there = host.session.state()?.same_timeline();
    jobs::spawn("teamUse", move |cancel, report| {
        let assets = host.session.state()?.project.assets;
        let stopped = || cancel.load(Ordering::Relaxed);
        let progress = |part| report(part, "Downloading");
        let picked = Picked { account: &account, team: &team, item: &item };
        let cmds = teams::use_edits(&picked, &assets, place, &cache, stopped, progress)?;
        jobs::check(cancel)?;
        teams::still(&account)?;
        media::place(&host, epoch.as_deref(), cmds, there)
    })
}

/// Makes the open video one of `team`, or a personal one without it, which is no undo step.
fn set_team(args: &Args, open: &Open, _: &Path) -> Result<Value> {
    let mark = teams::mark(args.maybe_text("account"), args.maybe_text("team"))?;
    open.host.session.set_team(mark, Expect::default())?;
    open.snapshot()
}

/// The songs of the project with silence in their place.
fn missing_songs(_: &Args, open: &Open, _: &Path) -> Result<Value> {
    Ok(json!(songs::missing(&open.project()?)))
}

/// Puts a song this phone has in place of the silence `assetId` as one undo step. Only a computer downloads one.
fn bring_back_song(args: &Args, open: &Open, cache: &Path) -> Result<Value> {
    let (host, epoch, asset) = (open.host.clone(), args.epoch().map(str::to_owned), args.text("assetId")?);
    let (project, there, cache) = (open.project()?, host.session.state()?.same_timeline(), cache.to_path_buf());
    jobs::spawn("teamUse", move |cancel, report| {
        let stopped = || cancel.load(Ordering::Relaxed);
        let edit = songs::bring_back(&project, &asset, &cache, stopped, |part| report(part, "Downloading"))?;
        jobs::check(cancel)?;
        media::place(&host, epoch.as_deref(), vec![edit], there)
    })
}

/// The font families of the project of which this phone keeps another version than its team's.
fn other_font_versions(_: &Args, open: &Open, _: &Path) -> Result<Value> {
    Ok(json!(nuzky_mcp::team_looks::other_version(&open.project()?)))
}
