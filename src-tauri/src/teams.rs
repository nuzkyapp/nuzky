//! Teams (`nuzky_core::teams`, `nuzky_core::team_sync`) as commands, and the events their syncing sends the window. Each
//! command names the account the window showed, and those that change the open project its epoch too.

use std::path::PathBuf;

use nuzky_core::team_sync::{self, TeamsView};
use nuzky_core::teams::{
    self, Added, Entry, FontChoice, People, Picked, Place, Ready, Revision, Storage, StyleStep, Suggestion,
};
use nuzky_mcp::songs::{self, MissingSong, SongSetup};
use nuzky_mcp::sounds::Kind as SoundKind;
use nuzky_mcp::team_library::{Kind, Role, Team};
use nuzky_mcp::team_looks;
use nuzky_mcp::team_style::{OwnStyle, TeamStyle};
use nuzky_mcp::templates::{ShareChoices, SharePlan, TemplateInfo};
use nuzky_session::Expect;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::sounds::{PreviewStarted, blocking, progress};
use crate::{AppState, CmdResult, Snapshot, err, lock_session};

struct Events(AppHandle);

impl team_sync::Window for Events {
    fn changed(&self, view: &TeamsView) {
        self.0.emit("teams-changed", view).ok();
    }

    fn left(&self, teams: &[Team]) {
        self.0.emit("teams-left", teams).ok();
    }
}

pub fn start(app: AppHandle) {
    team_sync::start(Events(app), nuzky_core::account::account);
}

#[tauri::command]
pub async fn teams_view() -> CmdResult<TeamsView> {
    blocking(|| Ok(team_sync::view())).await
}

#[tauri::command]
pub fn teams_sync_now() {
    team_sync::nudge();
}

#[tauri::command]
pub async fn team_create(account: String, name: String) -> CmdResult<Team> {
    log::info!(target: "action", "make a team");
    blocking(move || teams::create(&account, &name)).await
}

#[tauri::command]
pub async fn team_rename(account: String, team: String, name: String) -> CmdResult<TeamsView> {
    blocking(move || teams::rename(&account, &team, &name)).await
}

#[tauri::command]
pub async fn team_delete(account: String, team: String) -> CmdResult<TeamsView> {
    log::info!(target: "action", "delete a team");
    blocking(move || teams::delete(&account, &team)).await
}

#[tauri::command]
pub async fn team_leave(account: String, team: String) -> CmdResult<TeamsView> {
    log::info!(target: "action", "leave a team");
    blocking(move || teams::leave(&account, &team)).await
}

#[tauri::command]
pub async fn team_people(account: String, team: String) -> CmdResult<People> {
    blocking(move || teams::people(&account, &team)).await
}

#[tauri::command]
pub async fn team_set_role(account: String, team: String, member: String, role: Role) -> CmdResult<People> {
    blocking(move || teams::set_role(&account, &team, &member, role)).await
}

#[tauri::command]
pub async fn team_remove_member(account: String, team: String, member: String) -> CmdResult<People> {
    blocking(move || teams::remove_member(&account, &team, &member)).await
}

#[tauri::command]
pub async fn team_invite(account: String, team: String, email: String) -> CmdResult<People> {
    log::info!(target: "action", "invite to a team");
    blocking(move || teams::invite(&account, &team, &email)).await
}

#[tauri::command]
pub async fn team_withdraw_invite(account: String, team: String, invite: String) -> CmdResult<People> {
    blocking(move || teams::withdraw_invite(&account, &team, &invite)).await
}

#[tauri::command]
pub async fn team_report(account: String, team: String, item: Option<String>, reason: String) -> CmdResult<()> {
    blocking(move || teams::report(&account, &team, item.as_deref(), &reason)).await
}

#[tauri::command]
pub async fn team_items(
    state: State<'_, AppState>,
    account: String,
    team: String,
    kind: Option<Kind>,
    trashed: bool,
) -> CmdResult<Vec<Entry>> {
    let cache = state.cache_dir.clone();
    blocking(move || teams::items(&account, &team, kind, trashed, &cache)).await
}

/// The picture of an image or a template as a data URL.
#[tauri::command]
pub async fn team_picture(app: AppHandle, account: String, team: String, item: String) -> CmdResult<Option<String>> {
    blocking(move || {
        let state = app.state::<AppState>();
        teams::picture_url(&account, &team, &item, &state.library, &state.cache_dir)
    })
    .await
}

/// Plays a sound of the team as `sound_preview` does, under the id `team:<item>`; `sound_stop` stops it.
#[tauri::command]
pub async fn team_sound_preview(
    app: AppHandle,
    account: String,
    team: String,
    item: String,
) -> CmdResult<PreviewStarted> {
    let id = format!("team:{item}");
    crate::sounds::play(app, id, move |_, _| teams::sound_file(&account, &team, &item)).await
}

#[tauri::command]
pub async fn team_add_files(
    account: String,
    team: String,
    kind: Kind,
    paths: Vec<PathBuf>,
    role: Option<SoundKind>,
    rights: bool,
) -> CmdResult<Added> {
    log::info!(target: "action", "add files to a team");
    let work = teams::Work::start();
    blocking(move || teams::add_files(&account, &team, kind, &paths, role, rights, &work)).await
}

#[tauri::command]
pub async fn team_add_song(account: String, team: String, link: String, rights: bool) -> CmdResult<String> {
    blocking(move || teams::add_song(&account, &team, &link, rights)).await
}

/// The font families the person installed themselves, which a team can share.
#[tauri::command]
pub async fn team_font_choices() -> CmdResult<Vec<FontChoice>> {
    blocking(|| Ok(teams::fonts())).await
}

/// Stops what is being added to a team or put in the project from one.
#[tauri::command]
pub fn team_cancel() {
    teams::Work::stop();
}

#[tauri::command]
pub async fn team_rename_item(account: String, team: String, item: String, name: String) -> CmdResult<()> {
    blocking(move || teams::rename_item(&account, &team, &item, &name)).await
}

/// Puts items into the team's trash, or with `away` off back from it.
#[tauri::command]
pub async fn team_trash_items(account: String, team: String, items: Vec<String>, away: bool) -> CmdResult<()> {
    blocking(move || teams::trash_items(&account, &team, &items, away)).await
}

#[tauri::command]
pub async fn team_purge_item(account: String, team: String, item: String) -> CmdResult<()> {
    log::info!(target: "action", "delete an item of a team for good");
    blocking(move || teams::purge_item(&account, &team, &item)).await
}

#[tauri::command]
pub async fn team_empty_trash(account: String, team: String) -> CmdResult<()> {
    log::info!(target: "action", "empty the trash of a team");
    blocking(move || teams::empty_trash(&account, &team)).await
}

#[tauri::command]
pub async fn team_item_history(account: String, team: String, item: String) -> CmdResult<Vec<Revision>> {
    blocking(move || teams::history(&account, &team, &item)).await
}

#[tauri::command]
pub async fn team_revert_item(account: String, team: String, item: String, revision: u64) -> CmdResult<()> {
    blocking(move || teams::revert(&account, &team, &item, revision)).await
}

/// Tries the changes the account refused once more.
#[tauri::command]
pub async fn team_retry(account: String, team: String) -> CmdResult<()> {
    blocking(move || teams::retry(&account, &team)).await
}

/// Drops the change of an item the account did not take.
#[tauri::command]
pub async fn team_discard_change(account: String, team: String, item: String) -> CmdResult<()> {
    blocking(move || teams::discard(&account, &team, &item)).await
}

/// Puts an image, a sound or a song of the team in the open project as one undo step: at `start_us`, or in place of
/// what `clip_id` plays. A song from YouTube is downloaded first, with `sound-progress` under the item's id.
#[tauri::command]
pub async fn team_use_item(
    app: AppHandle,
    account: String,
    team: String,
    item: String,
    start_us: i64,
    clip_id: Option<String>,
    expected_epoch: String,
) -> CmdResult<Snapshot> {
    let state = app.state::<AppState>();
    let (here, assets) = {
        let current = lock_session(&state.session, Some(&expected_epoch))?;
        let now = current.host.session.state().map_err(err)?;
        (now.same_timeline(), now.project.assets)
    };
    let place = clip_id.map_or(Place::At(start_us), Place::Clip);
    let (cache, app2, work, expected) = (state.cache_dir.clone(), app.clone(), teams::Work::start(), account.clone());
    let cmds = blocking(move || {
        let progress = progress(&app2, "sound-progress", &item);
        let picked = Picked { account: &expected, team: &team, item: &item };
        teams::use_edits(&picked, &assets, place, &cache, || work.stopped(), progress)
    })
    .await?;
    teams::still(&account).map_err(err)?;
    let snap = state.apply_batch(cmds, None, here, Some(&expected_epoch))?;
    crate::jobs::prepare_media(&state, &snap.project);
    Ok(snap)
}

/// Makes a LUT or a caption style of the team ready for an edit that names it.
#[tauri::command]
pub async fn team_ready_item(account: String, team: String, item: String) -> CmdResult<Ready> {
    blocking(move || teams::ready(&account, &team, &item)).await
}

/// A new project of the team made from one of its templates, opened at once with its shots empty.
#[tauri::command]
pub async fn team_new_project(app: AppHandle, account: String, team: String, item: String) -> CmdResult<Snapshot> {
    log::info!(target: "action", "new project from a team's template");
    let (expected, cache, work) = (account.clone(), app.state::<AppState>().cache_dir.clone(), teams::Work::start());
    let project =
        blocking(move || teams::project_from_template(&account, &team, &item, &cache, || work.stopped())).await?;
    teams::still(&expected).map_err(err)?;
    crate::open_created(&app, crate::store::new_project_path(), &project)
}

/// Makes the open video one of `team`, or a personal one without it. Nothing on the timeline changes and it is no undo
/// step; the way back is the same command with the team it was in. RUN_ACTIVE while AI edits.
#[tauri::command]
pub fn set_project_team(
    state: State<'_, AppState>,
    account: Option<String>,
    team: Option<String>,
    expected_epoch: String,
) -> CmdResult<Snapshot> {
    let mark = teams::mark(account.as_deref(), team.as_deref()).map_err(err)?;
    let current = lock_session(&state.session, Some(&expected_epoch))?;
    current.host.session.set_team(mark, Expect::default()).map_err(err)?;
    current.snapshot(Vec::new())
}

#[tauri::command]
pub async fn team_suggestions(
    state: State<'_, AppState>,
    account: String,
    team: Option<String>,
) -> CmdResult<Vec<Suggestion>> {
    let cache = state.cache_dir.clone();
    blocking(move || teams::suggestions(&account, team.as_deref(), &cache)).await
}

/// The small pictures entries and suggestions name by `thumbnail`, as data URLs in the order asked.
#[tauri::command]
pub async fn team_thumbnails(state: State<'_, AppState>, paths: Vec<PathBuf>) -> CmdResult<Vec<Option<String>>> {
    let cache = state.cache_dir.clone();
    blocking(move || Ok(paths.iter().map(|path| teams::thumbnail_url(&cache, path)).collect())).await
}

/// Gives an image, a sound, a font or a LUT of the team another file.
#[tauri::command]
pub async fn team_replace_file(
    account: String,
    team: String,
    item: String,
    path: PathBuf,
    rights: bool,
) -> CmdResult<()> {
    blocking(move || teams::replace_file(&account, &team, &item, &path, rights)).await
}

/// The person's videos that use an image, a sound or a song of the team, by name.
#[tauri::command]
pub async fn team_item_videos(account: String, team: String, item: String) -> CmdResult<Vec<String>> {
    blocking(move || teams::used_in(&account, &team, &item)).await
}

/// Adds things the person has, by the ids `team_suggestions` gives them.
#[tauri::command]
pub async fn team_add_own(
    state: State<'_, AppState>,
    account: String,
    team: String,
    ids: Vec<String>,
    rights: bool,
    replace: bool,
) -> CmdResult<Added> {
    let (cache, work) = (state.cache_dir.clone(), teams::Work::start());
    blocking(move || teams::add_own(&account, &team, &ids, rights, replace, &cache, &work)).await
}

#[tauri::command]
pub async fn team_storage(account: String, team: String) -> CmdResult<Storage> {
    blocking(move || teams::storage(&account, &team)).await
}

#[tauri::command]
pub async fn team_style(account: String, team: String) -> CmdResult<TeamStyle> {
    blocking(move || teams::style(&account, &team)).await
}

/// One change of the team's style by the person. Answers all of it as it is then.
#[tauri::command]
pub async fn team_style_act(account: String, team: String, action: StyleStep) -> CmdResult<TeamStyle> {
    blocking(move || teams::change_style(&account, &team, action)).await
}

/// What of the person's own style can go to a team, for them to look at first.
#[tauri::command]
pub async fn team_own_style() -> CmdResult<OwnStyle> {
    blocking(teams::own_style).await
}

/// The team's templates as the templates page lists them, each with the id `team:<item>`.
#[tauri::command]
pub async fn team_templates(account: String, team: String) -> CmdResult<Vec<TemplateInfo>> {
    blocking(move || teams::team_templates(&account, &team)).await
}

/// What sharing the person's own template takes, once they chose as `choices` say.
#[tauri::command]
pub async fn team_share_plan(account: String, team: String, id: String, choices: ShareChoices) -> CmdResult<SharePlan> {
    blocking(move || teams::share_plan(&account, &team, &id, &choices)).await
}

#[tauri::command]
pub async fn team_share_template(
    account: String,
    team: String,
    id: String,
    choices: ShareChoices,
    rights: bool,
    replace: bool,
) -> CmdResult<String> {
    log::info!(target: "action", "share a template with a team");
    blocking(move || teams::share_template(&account, &team, &id, &choices, rights, replace)).await
}

/// What stands between the person and songs from YouTube: the rights they confirm once and yt-dlp.
#[tauri::command]
pub async fn song_setup() -> CmdResult<SongSetup> {
    blocking(|| Ok(songs::setup())).await
}

/// The songs of the open project with silence in their place.
#[tauri::command]
pub fn missing_songs(state: State<'_, AppState>, expected_epoch: String) -> CmdResult<Vec<MissingSong>> {
    let current = lock_session(&state.session, Some(&expected_epoch))?;
    Ok(songs::missing(&current.host.session.state().map_err(err)?.project))
}

/// Puts a song in place of the silence `asset_id` as one undo step, every clip as it was. It is downloaded first when
/// this computer lacks it, with `sound-progress` under `asset_id`; `team_cancel` stops it.
#[tauri::command]
pub async fn bring_back_song(app: AppHandle, asset_id: String, expected_epoch: String) -> CmdResult<Snapshot> {
    let state = app.state::<AppState>();
    let (here, project) = {
        let current = lock_session(&state.session, Some(&expected_epoch))?;
        let now = current.host.session.state().map_err(err)?;
        (now.same_timeline(), now.project)
    };
    let (cache, app2, work) = (state.cache_dir.clone(), app.clone(), teams::Work::start());
    let edit = blocking(move || {
        let progress = progress(&app2, "sound-progress", &asset_id);
        songs::bring_back(&project, &asset_id, &cache, || work.stopped(), progress)
    })
    .await?;
    let snap = state.apply_batch(vec![edit], None, here, Some(&expected_epoch))?;
    crate::jobs::prepare_media(&state, &snap.project);
    Ok(snap)
}

/// The font families of the open project of which this computer keeps another version than its team's.
#[tauri::command]
pub fn other_font_versions(state: State<'_, AppState>, expected_epoch: String) -> CmdResult<Vec<String>> {
    let current = lock_session(&state.session, Some(&expected_epoch))?;
    Ok(team_looks::other_version(&current.host.session.state().map_err(err)?.project))
}

/// The bytes of a font the team shares, for the font picker to show it in its own face.
#[tauri::command]
pub async fn team_font(account: String, team: String, item: String) -> CmdResult<tauri::ipc::Response> {
    let read = move || Ok(std::fs::read(teams::font_file(&account, &team, &item)?)?);
    blocking(read).await.map(tauri::ipc::Response::new)
}
