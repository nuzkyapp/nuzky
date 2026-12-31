//! Templates on the phone (`nuzky_mcp::templates`): the person's own and Nuzky's, with the pictures of their cards, and
//! new projects made from one. Those of a team are in `crate::teams`. All of it reads the disk, so all of it is jobs.

use anyhow::Result;
use nuzky_core::teams;
use nuzky_mcp::templates;
use nuzky_session::store;
use serde_json::{Value, json};

use crate::App;
use crate::account::job;
use crate::args::{Area, Args};

pub const AREA: Area = Area { free, app, project: |_, _, _, _| None };

fn free(method: &str, _: &Args) -> Option<Result<Value>> {
    (method == "templates").then(|| job(|| Ok(json!(templates::list()))))
}

fn app(method: &str, args: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "templatePoster" => args.text("id").and_then(|id| {
            let library = app.library.clone();
            job(move || Ok(json!(nuzky_core::templates::poster(&library, &id)?)))
        }),
        "templateNewProject" => new_project(args, app),
        _ => return None,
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
