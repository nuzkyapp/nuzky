//! Whether a newer Nuzky was released, and installing it when the user asks. The check reads only the version from
//! `latest.json` on the newest published GitHub release. Update downloads the package that file names for this kind of
//! install and keeps it only when its signature matches the key built into Nuzky (tauri.conf.json); `restart_to_update`
//! installs it and restarts, when the user chooses Restart to update or left Nuzky alone while it downloaded. Going
//! back to an earlier version takes the same way with the `latest.json` of that version's own release. Nothing is
//! downloaded, installed or restarted without the user's click.
use std::io::Read;
#[cfg(all(target_os = "linux", not(debug_assertions)))]
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
#[cfg(all(target_os = "linux", not(debug_assertions)))]
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Manager, State, ipc::Channel};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::{Error as UpdateError, Update, Updater, UpdaterExt};

use crate::{AppState, CmdResult, err};

/// GitHub serves this from the newest release that is neither a draft nor a prerelease, so
/// publishing a draft is what tells installed copies about it. The installer reads the same file (tauri.conf.json).
const LATEST_JSON: &str = "https://github.com/nuzkyapp/nuzky/releases/latest/download/latest.json";
/// What's new and Download from GitHub open this fixed page, never an address from the file.
const RELEASE_PAGE: &str = "https://github.com/nuzkyapp/nuzky/releases/latest";
/// An earlier version's page: this and its tag.
const TAG_PAGE: &str = "https://github.com/nuzkyapp/nuzky/releases/tag/";
/// Tests serve the file locally through `NUZKY_UPDATE_URL`; no other address replaces GitHub.
const TEST_SERVER: &str = "http://127.0.0.1:";
const TIMEOUT: Duration = Duration::from_secs(10);
/// The file holds a version and a date; anything this big is not it.
const MAX_BYTES: u64 = 64 * 1024;

/// `NUZKY_NO_UPDATE_CHECK=1` keeps update checks off the network, for tests and packagers. Flathub has its own version of
/// each release, some time after GitHub, and updates its copies itself.
pub fn enabled() -> bool {
    std::env::var("NUZKY_NO_UPDATE_CHECK").as_deref() != Ok("1") && way() != Way::Flathub
}

/// How this copy gets another version, where that is not Nuzky's own updater or a build of the user's.
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "UpdateWay"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    /// Nuzky's updater, or the installers on GitHub.
    Nuzky,
    /// Nuzky's updater too, with the .rpm.
    Rpm,
    /// The software app or `flatpak update`.
    Flathub,
    /// The .flatpak of a newer release, installed over this one.
    FlatpakFile,
}

pub fn way() -> Way {
    match nuzky_agent::sandbox() {
        Some(sandbox) if sandbox.flathub => Way::Flathub,
        Some(_) => Way::FlatpakFile,
        None if tauri::utils::platform::bundle_type() == Some(tauri::utils::config::BundleType::Rpm) => Way::Rpm,
        None => Way::Nuzky,
    }
}

#[derive(Deserialize)]
struct Latest {
    version: String,
}

/// The released version when it is newer than `current`. Other fields are ignored, so a later
/// release can add what an in-app installer needs without silencing this version.
fn newer(json: &str, current: &Version) -> Result<Option<Version>> {
    let latest: Latest = serde_json::from_str(json).context("Reading latest.json")?;
    let text = latest.version.strip_prefix('v').unwrap_or(&latest.version);
    ensure!(text.len() <= 32, "Released version is too long");
    let version = Version::parse(text).context("Reading the released version")?;
    Ok(version.cmp_precedence(current).is_gt().then_some(version))
}

fn test_server() -> Option<String> {
    std::env::var("NUZKY_UPDATE_URL").ok().filter(|url| url.starts_with(TEST_SERVER))
}

fn fetch() -> Result<String> {
    let test = test_server();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(test.is_none())
        .max_redirects(5)
        .timeout_global(Some(TIMEOUT))
        .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent.get(test.as_deref().unwrap_or(LATEST_JSON)).call().context("Requesting latest.json")?;
    // The limit counts bytes on the wire; a gzip body unpacks to far more, so the text is capped too.
    let mut text = String::new();
    response.body_mut().with_config().limit(MAX_BYTES).reader().take(MAX_BYTES + 1).read_to_string(&mut text)?;
    ensure!(text.len() as u64 <= MAX_BYTES, "latest.json is too big");
    Ok(text)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    version: String,
    /// This copy can install it itself; otherwise only the installers on GitHub can.
    can_install: bool,
}

/// The newer version, or None when this one is the latest.
#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> CmdResult<Option<Found>> {
    if !enabled() {
        return Err("UPDATES_OFF: update checks are turned off".into());
    }
    let current = app.package_info().version.clone();
    let found = tauri::async_runtime::spawn_blocking(move || newer(&fetch()?, &current)).await.map_err(err)?;
    let found = found.map_err(|error| {
        log::warn!("Update check failed: {error:#}");
        format!("{error:#}")
    })?;
    Ok(found.map(|version| Found { version: version.to_string(), can_install: can_install() }))
}

/// Where installing an update is. The downloaded package waits here for the restart, so it is never downloaded twice.
#[derive(Default)]
pub struct Updates(Mutex<Stage>);

#[derive(Default)]
enum Stage {
    #[default]
    None,
    /// Stops the download.
    Downloading(Box<dyn Fn() + Send>),
    /// Downloaded, its signature checked.
    Ready(Box<(Update, Vec<u8>)>),
    Installing,
    /// The new version is in place; it runs from the next start.
    Installed,
    /// Quitting, to start the updated AppImage once it has.
    #[cfg(target_os = "linux")]
    Restarting,
}

/// Errors that trying again cannot fix; the installers on GitHub can.
const FINAL: [&str; 4] = ["UPDATE_NO_PACKAGE", "UPDATE_SIGNATURE", "UPDATE_SOURCE", "UPDATE_FOLDER"];
/// latest.json names the package of each kind of install; only the release's own downloads are taken.
const PACKAGES: &str = "https://github.com/nuzkyapp/nuzky/releases/download/";

/// Whether this copy can install another version itself; otherwise only the installers on GitHub can.
#[tauri::command]
pub fn can_install_update() -> bool {
    enabled() && can_install()
}

/// `version` when Nuzky can go back to it from `current`: a version older than this one.
fn earlier(version: &str, current: &Version) -> Option<Version> {
    Version::parse(version).ok().filter(|version| version.cmp_precedence(current).is_lt())
}

/// Downloads the newest release for this kind of install, or with `back_to` that earlier one, and checks its signature
/// against the key built into Nuzky. The package then waits for `restart_to_update`. `progress` gets the percentage
/// downloaded. Returns its version, at once when it is already downloaded.
#[tauri::command]
pub async fn download_update(
    app: AppHandle,
    updates: State<'_, Updates>,
    back_to: Option<String>,
    progress: Channel<u32>,
) -> CmdResult<String> {
    if !enabled() {
        return Err("UPDATES_OFF: update checks are turned off".into());
    }
    let current = app.package_info().version.clone();
    let back_to = match back_to {
        Some(version) => Some(earlier(&version, &current).ok_or("UPDATE_FAILED: That isn't an earlier version.")?),
        None => None,
    };
    let what = Package::of(back_to.as_ref());
    let task = {
        let mut stage = updates.0.lock().unwrap();
        match &*stage {
            Stage::None => {}
            Stage::Ready(ready) if earlier(&ready.0.version, &current) == back_to => {
                return Ok(ready.0.version.clone());
            }
            Stage::Ready(_) => {}
            _ => return Err("UPDATE_BUSY: The update is already being downloaded or installed.".into()),
        }
        if !can_install() {
            return Err(what.no_package());
        }
        let updater = updater(&app, back_to.as_ref()).map_err(|error| what.failure(error))?;
        let what = what.clone();
        let task = tauri::async_runtime::spawn(async move {
            let Some(update) = updater.check().await.map_err(|error| what.failure(error))? else { return Ok(None) };
            if !trusted(update.download_url.as_str()) {
                log::warn!("Update refused: its package is at {}", update.download_url);
                return Err(format!(
                    "UPDATE_SOURCE: {} isn't on Nuzky's GitHub releases, so it wasn't downloaded. Download {} from \
                     GitHub instead.",
                    what.subject(),
                    what.installer()
                ));
            }
            let (mut done, mut shown) = (0, 0);
            let on_chunk = |chunk: usize, total: Option<u64>| {
                done += chunk as u64;
                if let Some(total) = total.filter(|&total| total > 0) {
                    let percent = (done * 100 / total).min(100) as u32;
                    if percent > shown {
                        shown = percent;
                        progress.send(percent).ok();
                    }
                }
            };
            let bytes = update.download(on_chunk, || {}).await.map_err(|error| what.failure(error))?;
            Ok(Some((update, bytes)))
        });
        let stop = task.inner().abort_handle();
        *stage = Stage::Downloading(Box::new(move || stop.abort()));
        task
    };
    let downloaded = task.await;
    let mut stage = updates.0.lock().unwrap();
    *stage = Stage::None;
    match downloaded.map_err(|_| "CANCELLED: the update was stopped")?? {
        Some((update, bytes)) => {
            let version = update.version.clone();
            *stage = Stage::Ready(Box::new((update, bytes)));
            Ok(version)
        }
        // The release's file names another version than the release.
        None if back_to.is_some() => Err(what.failure(UpdateError::ReleaseNotFound)),
        None => Err(format!("UPDATE_LATEST: Nuzky {current} is the latest version.")),
    }
}

/// Stops the download, or drops the earlier version that waits for a restart. An update stays: a Stop that comes just
/// as it finished downloading would leave the UI offering a restart into nothing.
#[tauri::command]
pub fn cancel_update(app: AppHandle, updates: State<'_, Updates>) {
    let mut stage = updates.0.lock().unwrap();
    match &*stage {
        Stage::Downloading(stop) => stop(),
        Stage::Ready(ready) if earlier(&ready.0.version, &app.package_info().version).is_some() => *stage = Stage::None,
        _ => {}
    }
}

/// Saves the project, installs the downloaded update and restarts into it; refused while work runs that restarting
/// would cancel. `note` is for the restarted UI (`take_note`). Returns true when work started while it installed: Nuzky
/// then goes on, and the new version starts with the next restart.
#[tauri::command]
pub async fn restart_to_update(app: AppHandle, updates: State<'_, Updates>, note: String) -> CmdResult<bool> {
    let ready = {
        let mut stage = updates.0.lock().unwrap();
        if !matches!(*stage, Stage::Ready(_) | Stage::Installed) {
            return Err("UPDATE_BUSY: The update isn't downloaded yet.".into());
        }
        if let Some(work) = busy(&app) {
            return Err(format!("UPDATE_BUSY: {}", wait_for(work)));
        }
        match std::mem::replace(&mut *stage, Stage::Installing) {
            Stage::Ready(ready) => Some(ready),
            _ => {
                *stage = Stage::Installed;
                None
            }
        }
    };
    if let Some(ready) = ready {
        if let Err(error) = save(&app) {
            *updates.0.lock().unwrap() = Stage::Ready(ready);
            return Err(error);
        }
        // On Windows a started installer ends Nuzky at once, so the note is there before it starts.
        write_note(&note);
        let handle = app.clone();
        let installed =
            tauri::async_runtime::spawn_blocking(move || (install(&handle, &ready.0, &ready.1), ready)).await;
        let mut stage = updates.0.lock().unwrap();
        *stage = Stage::None;
        match installed {
            Ok((Ok(()), _)) => *stage = Stage::Installed,
            Ok((Err(error), ready)) => {
                remove_note();
                let back_to = earlier(&ready.0.version, &app.package_info().version);
                let error = Package::of(back_to.as_ref()).failure(error);
                // Kept for Try again, such as after a closed password prompt.
                if !FINAL.iter().any(|code| error.starts_with(code)) {
                    *stage = Stage::Ready(ready);
                }
                return Err(error);
            }
            Err(error) => {
                remove_note();
                return Err(err(error));
            }
        }
        log::info!(target: "action", "update installed");
    }
    if busy(&app).is_some() {
        remove_note();
        return Ok(true);
    }
    save(&app)?;
    write_note(&note);
    log::info!(target: "action", "restarting to update");
    restart(&app);
    Ok(false)
}

/// Whether an install is under way; the window then stays open, so quitting doesn't cut it short.
pub fn installing(app: &AppHandle) -> bool {
    matches!(*app.state::<Updates>().0.lock().unwrap(), Stage::Installing)
}

fn wait_for(work: &str) -> String {
    format!("Restart when {work} finishes.")
}

fn trusted(url: &str) -> bool {
    url.starts_with(PACKAGES) || (cfg!(debug_assertions) && test_server().is_some() && url.starts_with(TEST_SERVER))
}

/// The updater tauri.conf.json configures. In debug builds the UI flows give the address of their own release on this
/// computer (`NUZKY_UPDATE_URL`) and the public key of their test packages (`NUZKY_UPDATE_PUBKEY`). With `back_to` it
/// reads the file of that version's release instead and takes that version alone, which its signature has to name too
/// (`requireSignedVersion`).
fn updater(app: &AppHandle, back_to: Option<&Version>) -> tauri_plugin_updater::Result<Updater> {
    let handle = app.clone();
    let builder = app.updater_builder().on_before_exit(move || before_installer(&handle));
    let builder = match back_to.cloned() {
        Some(version) => builder
            .endpoints(vec![format!("{PACKAGES}v{version}/latest.json").parse()?])?
            .version_comparator(move |_, release| release.version == version),
        None => builder,
    };
    #[cfg(debug_assertions)]
    let builder = {
        let mut builder = builder;
        if let Some(url) = test_server() {
            let url =
                back_to.map_or(url.clone(), |version| url.replace("/latest.json", &format!("/v{version}/latest.json")));
            builder = builder.endpoints(vec![url.parse()?])?;
        }
        if let Ok(key) = std::env::var("NUZKY_UPDATE_PUBKEY") {
            builder = builder.pubkey(key);
        }
        builder
    };
    builder.build()
}

/// Only Windows runs this: its installer starts while Nuzky ends with `std::process::exit`, which skips quitting. It
/// only saves, so when Windows refuses to start the installer, Nuzky goes on as it was.
fn before_installer(app: &AppHandle) {
    if let Err(error) = save(app) {
        log::error!("{error}");
    }
}

fn can_install() -> bool {
    packaged() || fake_install().is_some()
}

/// In debug builds a folder stands in for the installed copy (`NUZKY_UPDATE_INSTALL`), so the UI flows install and
/// restart without replacing the build. This copy can install while the folder exists.
#[cfg(debug_assertions)]
fn fake_install() -> Option<std::path::PathBuf> {
    test_server()?;
    Some(std::path::PathBuf::from(std::env::var_os("NUZKY_UPDATE_INSTALL")?)).filter(|dir| dir.is_dir())
}

#[cfg(not(debug_assertions))]
fn fake_install() -> Option<std::path::PathBuf> {
    None
}

#[cfg_attr(not(debug_assertions), allow(unused_variables))]
fn install(app: &AppHandle, update: &Update, bytes: &[u8]) -> tauri_plugin_updater::Result<()> {
    // A debug build never replaces itself.
    #[cfg(debug_assertions)]
    {
        let Some(dir) = fake_install() else { return Err(UpdateError::InvalidUpdaterFormat) };
        update.verify(bytes)?;
        // While `hold` exists the install goes on, so a flow can start work meanwhile.
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while dir.join("hold").exists() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        // What happens on Windows when it refuses to start the installer.
        if dir.join("refuse").exists() {
            before_installer(app);
            return Err(UpdateError::Io(std::io::Error::other("ShellExecuteW failed with code 5")));
        }
        Ok(std::fs::write(dir.join("installed"), bytes)?)
    }
    #[cfg(all(target_os = "linux", not(debug_assertions)))]
    match tauri::utils::platform::bundle_type() {
        Some(BundleType::Deb) => {
            update.verify(bytes)?;
            // Waits for updates the system installs by itself, and never takes away a package of the user's.
            let apt = ["apt-get", "install", "-y", "--allow-downgrades", "--no-remove", "-o", "DPkg::Lock::Timeout=60"];
            match install_package(bytes, "nuzky.deb", &apt) {
                // A desktop without a password window of its own, or without pkexec; the updater brings one.
                Err(UpdateError::PackageInstallFailed) => {}
                Err(UpdateError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
                installed => return installed,
            }
        }
        Some(BundleType::Rpm) => {
            update.verify(bytes)?;
            return install_package(bytes, "nuzky.rpm", &["dnf", "install", "-y"]);
        }
        _ => {}
    }
    #[cfg(not(debug_assertions))]
    update.install(bytes)
}

/// Installs with the system's package manager, which also installs a library that only the new version needs; the
/// updater's own `dpkg -i` and `rpm -U` fail there. `PackageInstallFailed`: the password was never asked for, or was
/// wrong.
#[cfg(all(target_os = "linux", not(debug_assertions)))]
fn install_package(bytes: &[u8], name: &str, command: &[&str]) -> tauri_plugin_updater::Result<()> {
    let dir = std::env::temp_dir().join(format!("nuzky-update-{}", uuid::Uuid::new_v4()));
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(&dir)?;
    let package = dir.join(name);
    let installed = std::fs::write(&package, bytes)
        .and_then(|()| nuzky_agent::user_command("pkexec").args(command).arg(&package).stdin(Stdio::null()).output());
    std::fs::remove_dir_all(&dir).ok();
    let output = installed?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(126) => Err(UpdateError::AuthenticationFailed),
        Some(127) => Err(UpdateError::PackageInstallFailed),
        _ => Err(UpdateError::Io(std::io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()))),
    }
}

fn restart(app: &AppHandle) {
    // A debug build is never started again; the UI flows reload the page in its place.
    if cfg!(debug_assertions) {
        return;
    }
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_some()
        && tauri::utils::platform::bundle_type() == Some(tauri::utils::config::BundleType::AppImage)
    {
        *app.state::<Updates>().0.lock().unwrap() = Stage::Restarting;
        return app.exit(0);
    }
    app.request_restart();
}

/// Once Nuzky has quit, starts the updated AppImage as `request_restart` would, but without what tied it to this
/// AppImage's mount, which kept the replaced file mounted, and on disk, until the new Nuzky quit: the entries AppRun put
/// in front of PATH, XDG_DATA_DIRS and the like, and the pipe whose open end keeps the AppImage runtime mounting it.
#[cfg(target_os = "linux")]
pub fn start_again(app: &AppHandle) {
    use std::os::unix::process::CommandExt;
    if !matches!(*app.state::<Updates>().0.lock().unwrap(), Stage::Restarting) {
        return;
    }
    let Some(appimage) = std::env::var_os("APPIMAGE") else { return };
    let mut command = nuzky_agent::user_command(appimage);
    command.args(std::env::args_os().skip(1)).current_dir("/");
    // Only a system call between fork and exec. Without close_range (Linux before 5.11) the pipe stays, as before.
    unsafe {
        command.pre_exec(|| {
            libc::syscall(libc::SYS_close_range, 3, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC);
            Ok(())
        })
    };
    if let Err(error) = command.spawn() {
        log::error!("Cannot start the updated Nuzky: {error}");
    }
}

/// Left by the Nuzky that restarted to update, for the one it started. Its project is saved, and its view, the version
/// it updated from and the AI panel's draft go to the new one.
fn note_path() -> std::path::PathBuf {
    crate::store::data_dir().join("update-note.json")
}

fn write_note(note: &str) {
    if let Err(error) = std::fs::write(note_path(), note) {
        log::warn!("Cannot keep what the restarted Nuzky shows: {error}");
    }
}

fn remove_note() {
    std::fs::remove_file(note_path()).ok();
}

/// The note the Nuzky before this one left when it restarted to update. It ended for the update, not by a crash; on
/// Windows its installer ended it without quitting.
pub fn take_note() -> Option<String> {
    let note = std::fs::read_to_string(note_path()).ok()?;
    remove_note();
    crate::diagnostics::ended_for_update();
    Some(note)
}

/// Whether this copy came from a release package that the updater can replace. A build from source has none: on macOS
/// the updater would replace the folder holding the binary, on Windows install a second copy.
fn packaged() -> bool {
    use tauri::utils::{config::BundleType, platform};
    let exe = platform::current_exe().unwrap_or_default();
    !cfg!(debug_assertions)
        && match platform::bundle_type() {
            // Every macOS build says App, so the binary must be inside one.
            Some(BundleType::App) => {
                exe.parent().is_some_and(|dir| dir.ends_with("Contents/MacOS"))
                    && exe.ancestors().nth(3).is_some_and(|app| app.extension().is_some_and(|ext| ext == "app"))
            }
            // The AppImage file is what gets replaced and started again, not the binary unpacked from it.
            Some(BundleType::AppImage) => std::env::var_os("APPIMAGE").is_some(),
            bundle => bundle.is_some(),
        }
}

/// What restarting would cut short, in the words the UI uses (`restartBlocker` in src/lib/updates.ts).
fn busy(app: &AppHandle) -> Option<&'static str> {
    let state = app.state::<AppState>();
    let host = state.session.lock().unwrap().host.clone();
    if host.session.state().is_ok_and(|s| s.open_run.is_some())
        || app.state::<crate::agent_panel::AgentPanel>().working()
    {
        return Some("an AI edit");
    }
    work_of(&state.running_kinds())
}

/// Preparing sound, a preview copy, a person outline or what an agent reads of the picture starts again after the
/// restart.
fn work_of(kinds: &[String]) -> Option<&'static str> {
    let any = |names: &[&str]| kinds.iter().any(|kind| names.contains(&kind.as_str()));
    if any(&["export", "cover-export"]) {
        Some("the export")
    } else if any(&["captions", "transcript", "transcription"]) {
        Some("speech recognition")
    } else if any(&["speech-model", "vision-models", "scene-model", "separation-model", "enhance-model"])
        || any(&["object-model", "voice-model"])
    {
        Some("the model download")
    } else if any(&["style"]) {
        Some("learning your style")
    } else if any(&["voiceover"]) {
        Some("the voiceover recording")
    } else {
        let restarts = [
            "audio",
            "split",
            "voice",
            "dereverb",
            "level",
            "proxy",
            "matte",
            "glance",
            "eyes",
            "stabilize",
            "enhance",
            "object",
            "object-look",
            "map",
        ];
        kinds.iter().any(|kind| !restarts.contains(&kind.as_str())).then_some("the analysis")
    }
}

fn save(app: &AppHandle) -> CmdResult<()> {
    let host = app.state::<AppState>().session.lock().unwrap().host.clone();
    host.session.disconnect().map_err(|error| {
        log::error!("Cannot save the project before updating: {error:#}");
        "UPDATE_SAVE: Nuzky didn't update, as it couldn't save your project. Check that the disk has free space, then \
         try again."
            .into()
    })
}

/// The package that is downloaded and installed, as messages name it: the update, or the earlier version to go back to.
#[derive(Clone)]
struct Package(Option<String>);

impl Package {
    fn of(back_to: Option<&Version>) -> Self {
        Self(back_to.map(|version| format!("Nuzky {version}")))
    }

    fn name(&self) -> &str {
        self.0.as_deref().unwrap_or("the update")
    }

    fn subject(&self) -> &str {
        self.0.as_deref().unwrap_or("The update")
    }

    /// What GitHub has the installers of.
    fn installer(&self) -> &str {
        self.0.as_deref().unwrap_or("the new version")
    }

    /// For a build from source, a debug build, or a release without a package for this kind of install.
    fn no_package(&self) -> String {
        let cannot = if self.0.is_some() { "replace" } else { "update" };
        format!(
            "UPDATE_NO_PACKAGE: Nuzky can't {cannot} this copy by itself. Download {} from GitHub.",
            self.installer()
        )
    }

    fn folder(&self) -> String {
        let place = if cfg!(target_os = "macos") {
            "Nuzky can't replace itself where it is. Move it to Applications"
        } else {
            "Nuzky can't replace itself in its folder. Move the AppImage to a folder of yours, such as your home folder"
        };
        format!("UPDATE_FOLDER: {place}, or download {} from GitHub.", self.installer())
    }

    /// What happened, as the UI shows it, with the details only in the log. The code says whether trying again can help
    /// (`UPDATE_NETWORK`, `UPDATE_PASSWORD`, `UPDATE_FAILED`) or only the installer from GitHub (`FINAL`).
    fn failure(&self, error: UpdateError) -> String {
        use UpdateError::*;
        let (name, subject) = (self.name(), self.subject());
        log::warn!("Installing {name} failed: {error}");
        match error {
            Minisign(_) | Base64(_) | SignatureUtf8(_) | SignedVersionMismatch { .. } | MissingSignedVersion => {
                format!(
                    "UPDATE_SIGNATURE: {subject}'s signature doesn't match, so Nuzky didn't install it. Your copy is \
                 unchanged."
                )
            }
            TargetNotFound(_) | TargetsNotFound(_) | InvalidUpdaterFormat | BinaryNotFoundInArchive => {
                self.no_package()
            }
            Reqwest(ref error) if error.is_connect() || error.is_timeout() => {
                format!("UPDATE_NETWORK: Couldn't download {name}. Check your internet connection and try again.")
            }
            // GitHub answered with an error, or the answer broke off.
            Reqwest(_) | Network(_) | ReleaseNotFound => {
                format!("UPDATE_NETWORK: Couldn't download {name}. Try again later.")
            }
            AuthenticationFailed | PackageInstallFailed | DebInstallFailed => {
                format!("UPDATE_PASSWORD: {subject} wasn't installed. It needs your password; try again and enter it.")
            }
            // An AppImage in a folder the user can't change, or a macOS app the user can't replace.
            Io(ref io) if io.kind() == std::io::ErrorKind::PermissionDenied && cfg!(unix) => self.folder(),
            TempDirNotOnSameMountPoint => self.folder(),
            PreviousAppNotRestored(path) => format!(
                "UPDATE_FOLDER: {subject} wasn't installed, and the previous Nuzky is now at {}. Download {} from \
                 GitHub.",
                path.display(),
                self.installer()
            ),
            _ => format!("UPDATE_FAILED: Couldn't install {name}. Try again."),
        }
    }
}

#[tauri::command]
pub fn open_release_page(app: AppHandle, version: Option<String>) -> CmdResult<()> {
    match version {
        Some(version) => open(&app, &format!("{TAG_PAGE}v{}", Version::parse(&version).map_err(err)?)),
        None => open(&app, RELEASE_PAGE),
    }
}

/// Opens a web page or a folder. In debug builds with `NUZKY_OPENED_URLS` set it only writes down what it would open,
/// so the UI flows open nothing.
pub(crate) fn open(app: &AppHandle, target: &str) -> CmdResult<()> {
    if cfg!(debug_assertions)
        && let Some(path) = std::env::var_os("NUZKY_OPENED_URLS")
    {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(err)?;
        return writeln!(file, "{target}").map_err(err);
    }
    open_outside(app, target).map_err(err)
}

/// Opens a web page or a folder in the user's own program for it.
pub(crate) fn open_outside(app: &AppHandle, target: &str) -> anyhow::Result<()> {
    let page = target.starts_with("https://");
    // The opener would give the program the AppImage's environment.
    #[cfg(target_os = "linux")]
    if nuzky_agent::in_appimage() && (page || std::path::Path::new(target).exists()) {
        use std::process::Stdio;
        let mut command = nuzky_agent::user_command("xdg-open");
        command.arg(target).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        if let Ok(mut child) = command.spawn() {
            std::thread::spawn(move || child.wait());
            return Ok(());
        }
    }
    if page {
        app.opener().open_url(target, None::<&str>)?
    } else {
        app.opener().open_path(target, None::<&str>)?
    }
    Ok(())
}

/// Shows a file in the system's file manager.
#[tauri::command]
pub async fn show_in_folder(app: AppHandle, path: std::path::PathBuf) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || reveal(&app, &path)).await.map_err(err)?.map_err(err)
}

pub(crate) fn reveal(app: &AppHandle, path: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    if nuzky_agent::sandbox().is_some() {
        return crate::portal::show_in_folder(path);
    }
    Ok(app.opener().reveal_item_in_dir(path)?)
}

/// Opens a prefilled issue form or the X profile in the browser; the person reads and submits the issue there.
#[tauri::command]
pub fn open_feedback(app: AppHandle, kind: nuzky_core::feedback::FeedbackKind) -> CmdResult<()> {
    open(&app, &nuzky_core::feedback::feedback_url(kind, &app.package_info().version.to_string()))
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum WebPage {
    ChatGptUsage,
    ClaudeCodeSetup,
    CodexSetup,
    OpenCodeSetup,
    AntigravitySetup,
    SupertonicTerms,
}

fn web_page_url(page: WebPage) -> &'static str {
    match page {
        WebPage::ChatGptUsage => "https://chatgpt.com/settings/usage",
        WebPage::ClaudeCodeSetup => "https://code.claude.com/docs/en/setup",
        WebPage::CodexSetup => "https://learn.chatgpt.com/docs/codex/cli",
        WebPage::OpenCodeSetup => "https://opencode.ai/docs",
        WebPage::AntigravitySetup => "https://antigravity.google/docs/getting-started",
        WebPage::SupertonicTerms => nuzky_vision::speak::SUPERTONIC_TERMS.url,
    }
}

/// Opens one of the pages Nuzky's buttons name in the browser. The page asks by name, never by address, so nothing a
/// project or an agent puts on the page can open another site. When the browser does not open, the error is the
/// page's address, for the person to open themselves.
#[tauri::command]
pub fn open_web_page(app: AppHandle, page: WebPage) -> Result<(), &'static str> {
    let url = web_page_url(page);
    open(&app, url).map_err(|error| {
        log::warn!("Opening {url}: {error}");
        url
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The key in tauri.conf.json is the one the release job signs with (`TAURI_SIGNING_PRIVATE_KEY`), so installed
    /// copies accept its packages. The signature was made with that key over the text below.
    #[test]
    fn the_built_in_key_accepts_what_the_release_key_signed() {
        use base64::Engine as _;
        const SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUZHgvakd3NWk0VVlqVEhNZ003WVg3QUs3VzJiWjNGbFRqSmRmTktPVWE4TmNHa3U4MDFXUklpbDR6aXBGR2VXYis2VUpvbTlnSUNrdURrei9GYnc5bWNFOEs4NnlKNFFRPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzkyNDk5MDQ3CWZpbGU6cHJvb2YudHh0CXZlcnNpb246MC4xLjAtYWxwaGEKUVh0RDczVDE0eXZuV3hYT2JrOWF4bHExNENyOHVvajdGQzdFdDhMYWdjMWNPbHl1b3lZalNEWVQzKzJ2cmtUVnNtRnF0dmRiM2JBSjJXWlcwbXhlRGc9PQo=";
        let decode =
            |text: &str| String::from_utf8(base64::engine::general_purpose::STANDARD.decode(text).unwrap()).unwrap();
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &config["plugins"]["updater"];
        assert_eq!(updater["endpoints"], serde_json::json!([LATEST_JSON]));
        let key = minisign_verify::PublicKey::decode(&decode(updater["pubkey"].as_str().unwrap())).unwrap();
        let signature = minisign_verify::Signature::decode(&decode(SIGNATURE)).unwrap();
        key.verify(b"Nuzky update packages are signed with this key.\n", &signature, false).unwrap();
        assert!(key.verify(b"Nuzky update packages are signed with another key.\n", &signature, false).is_err());
    }

    /// latest.json could name any address for a package; only the release's own downloads are fetched.
    #[test]
    fn takes_packages_only_from_the_release_downloads() {
        let url = |text: &str| tauri::Url::parse(text).unwrap().to_string();
        assert!(trusted(&url("https://github.com/nuzkyapp/nuzky/releases/download/v0.2.0/Nuzky_0.2.0_amd64.AppImage")));
        for other in [
            "https://github.com/someone/nuzky/releases/download/v0.2.0/Nuzky.AppImage",
            "https://github.com/nuzkyapp/nuzky/releases/download/../../../someone/x/releases/download/v1/a",
            "https://github.com.example.com/nuzkyapp/nuzky/releases/download/v0.2.0/a",
            "http://github.com/nuzkyapp/nuzky/releases/download/v0.2.0/a",
            "https://example.com/nuzkyapp/nuzky/releases/download/v0.2.0/a",
        ] {
            assert!(!trusted(&url(other)), "{other}");
        }
    }

    fn check(json: &str, current: &str) -> Option<String> {
        newer(json, &Version::parse(current).unwrap()).unwrap().map(|v| v.to_string())
    }

    #[test]
    fn offers_only_a_newer_version() {
        assert_eq!(check(r#"{"version":"0.2.0"}"#, "0.1.0").as_deref(), Some("0.2.0"));
        assert_eq!(check(r#"{"version":"0.1.10"}"#, "0.1.9").as_deref(), Some("0.1.10"));
        assert_eq!(check(r#"{"version":"0.1.0"}"#, "0.1.0"), None);
        assert_eq!(check(r#"{"version":"0.1.0"}"#, "0.2.0"), None);
        // A prerelease comes before its release; build metadata says nothing about which is newer.
        assert_eq!(check(r#"{"version":"0.2.0-beta.1"}"#, "0.2.0"), None);
        assert_eq!(check(r#"{"version":"0.2.0"}"#, "0.2.0-beta.1").as_deref(), Some("0.2.0"));
        assert_eq!(check(r#"{"version":"0.1.0+ci.7"}"#, "0.1.0"), None);
    }

    #[test]
    fn goes_back_only_to_an_earlier_version() {
        let back = |to: &str| earlier(to, &Version::parse("0.1.21-alpha").unwrap()).map(|v| v.to_string());
        assert_eq!(back("0.1.20-alpha").as_deref(), Some("0.1.20-alpha"));
        for other in ["0.1.21-alpha", "0.1.21", "0.2.0", "0.1.20-alpha/../v9", "../0.1.20", "latest", ""] {
            assert_eq!(back(other), None, "{other}");
        }
    }

    /// The release tag must be `v` plus tauri.conf.json's version (release.yml), which latest.json then announces
    /// to installed copies; the crates report Cargo.toml's and the website package.json's.
    #[test]
    fn every_package_has_the_same_version() {
        let parse = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap();
        let tauri = parse(include_str!("../tauri.conf.json"));
        let npm = parse(include_str!("../../package.json"));
        let lock = parse(include_str!("../../package-lock.json"));
        let cargo = env!("CARGO_PKG_VERSION");
        for (file, version) in [
            ("src-tauri/tauri.conf.json", &tauri["version"]),
            ("package.json", &npm["version"]),
            ("package-lock.json", &lock["version"]),
            ("package-lock.json", &lock["packages"][""]["version"]),
        ] {
            assert_eq!(version.as_str(), Some(cargo), "{file} has version {version}, Cargo.toml has {cargo}");
        }
    }
}
