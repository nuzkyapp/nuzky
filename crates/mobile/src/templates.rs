//! Templates on the phone (`nuzky_mcp::templates`): the person's own and Nuzky's, with the pictures of their cards, new
//! projects made from one, and projects kept as one. Those of a team are in `crate::teams`. All of it reads the disk, so
//! all of it is jobs.

use std::path::PathBuf;

use anyhow::Result;
use nuzky_core::teams;
use nuzky_engine::Project;
use nuzky_mcp::templates::{self, EmptyClip};
use nuzky_session::store;
use serde_json::{Value, json};

use crate::App;
use crate::account::job;
use crate::args::{Area, Args};

pub const AREA: Area = Area { free, app, project: |_, _, _, _| None };

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    let id = || args.text("id");
    Some(match method {
        "templates" => job(|| Ok(json!(templates::list()))),
        "renameTemplate" => id().and_then(|id| {
            let name = args.text("name")?;
            job(move || Ok(json!(templates::rename(&id, &name)?)))
        }),
        "deleteTemplate" => id().and_then(|id| {
            job(move || {
                for file in templates::files(&id)? {
                    std::fs::remove_file(file)?;
                }
                Ok(Value::Null)
            })
        }),
        "importTemplate" => {
            args.text("path").and_then(|path| job(move || Ok(json!(templates::import(&PathBuf::from(path))?))))
        }
        _ => return None,
    })
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "templatePoster" => args.text("id").and_then(|id| {
            let library = app.library.clone();
            job(move || Ok(json!(nuzky_core::templates::poster(&library, &id)?)))
        }),
        "templateNewProject" => new_project(args, app),
        "templatePlan" => project_at(args, app).and_then(|read| job(move || Ok(json!(templates::plan(&read()?)?)))),
        "saveTemplate" => save(args, app),
        "exportTemplate" => export(args, app),
        _ => return None,
    })
}

/// Reads the project at `path` as it is now, with the open one's latest edits.
fn project_at(args: &Args, app: &App) -> Result<impl FnOnce() -> Result<Project> + Send + 'static> {
    let path = PathBuf::from(args.text("path")?);
    let open = crate::open::at(app, &path).map(|open| open.project()).transpose()?;
    Ok(move || open.map_or_else(|| store::load(&path), Ok))
}

/// Keeps a project as a template with the clips `empty` as its empty shots; TEMPLATE_EXISTS while the name is taken and
/// `replace` is not set.
fn save(args: &Args, app: &App) -> Result<Value> {
    let (read, library) = (project_at(args, app)?, app.library.clone());
    let (name, empty, replace) = (args.text("name")?, args.read::<Vec<EmptyClip>>("empty")?, args.flag("replace"));
    log::info!(target: "action", "save a template");
    job(move || Ok(json!(nuzky_core::templates::save(&library, read()?, &name, &empty, replace)?)))
}

/// Writes a template as `file` into the cache, for the system to hand on, and answers where it is.
fn export(args: &Args, app: &App) -> Result<Value> {
    let (id, file, dir) = (args.text("id")?, args.text("file")?, app.cache.join("templates-out"));
    job(move || {
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir)?;
        let to = dir.join(PathBuf::from(file).file_name().unwrap_or("Template.nuzkytemplate".as_ref()));
        templates::export(&id, &to)?;
        Ok(json!(to))
    })
}

/// Makes a project from a template, of the team the app shows when there is one, and answers its path, to be opened with
/// `open`.
fn new_project(args: &Args, app: &App) -> Result<Value> {
    let (id, cache) = (args.text("id")?, app.cache.clone());
    let owned = |name| args.maybe_text(name).map(str::to_owned);
    let (account, team) = (owned("account"), owned("team"));
    job(move || {
        let mut project = templates::project(templates::timeline_with_songs(&id, &cache, || false)?)?;
        teams::made_for(&mut project, teams::mark(account.as_deref(), team.as_deref())?);
        let path = store::new_project_path();
        store::create(&path, &project)?;
        Ok(json!(path))
    })
}
