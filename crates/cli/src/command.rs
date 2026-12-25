//! The `nuzky` command in the user's terminal, which starts the installed app as `nuzky-app cli`, so both are always one
//! version. The .deb, the .rpm, the AUR package and Homebrew bring the command themselves and Windows' installer adds its
//! folder to `PATH`. For the rest Settings or `nuzky command add` puts it where terminals look: a link to the launcher in
//! the macOS app, or a small script that starts the AppImage or the Flatpak. Another program called nuzky is never touched.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

/// In every script that starts Nuzky, so Nuzky knows it from another program's.
const MARK: &str = "# Starts Nuzky, the video editor: https://nuzky.app";
const FROM_SOURCE: &str = "This Nuzky was built from source, so it has no command to add";

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "CommandState"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// `nuzky` in a new terminal runs this copy.
    Ready,
    Missing,
    /// It is there, in a folder terminals do not look in.
    NotOnPath,
    /// `nuzky` runs another copy of Nuzky, or one that is gone.
    AnotherNuzky,
    AnotherProgram,
    /// Flatpak: the user runs `Status::by_hand` in a terminal.
    ByHand,
    /// The macOS app runs from its disk image, where a link to it would soon lead nowhere.
    InDiskImage,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub state: State,
    /// The command found, or where it would go.
    pub path: Option<PathBuf>,
    /// Whether `add` would make `nuzky` run this copy.
    pub addable: bool,
    /// Whether `remove` can take it back; what a package brought goes with the package.
    pub removable: bool,
    pub by_hand: Option<Vec<String>>,
}

/// None for a build from source.
pub fn status() -> Option<Status> {
    if let Some(sandbox) = nuzky_agent::sandbox() {
        return Some(Status {
            state: State::ByHand,
            path: None,
            addable: false,
            removable: false,
            by_hand: Some(by_hand(&sandbox.id)),
        });
    }
    let install = Install::of_this()?;
    Some(install.status(&terminal_path()))
}

/// Whether `nuzky` in a terminal would open the window of an earlier Nuzky, from before the command, that took this
/// copy's place: Windows' `PATH` and the script that starts the AppImage stay as they are.
pub fn outlives_this_version() -> bool {
    Install::of_this().is_some_and(|install| install.outlives(terminal_path))
}

pub fn add() -> Result<String> {
    let install = Install::of_this().context(FROM_SOURCE)?;
    if install.in_disk_image() {
        bail!("Move Nuzky to Applications and open it from there, then add the command");
    }
    install.add()?;
    let at = install.at();
    let folder = at.parent().unwrap_or(&at).display();
    Ok(match install.status(&terminal_path()) {
        // Its sandbox does not show the terminal's PATH.
        _ if nuzky_agent::sandbox().is_some() => {
            format!("Added {}. If a new terminal doesn't find nuzky, add {folder} to your PATH.", at.display())
        }
        Status { state: State::Ready, .. } => format!("nuzky runs this Nuzky, from {}.", at.display()),
        Status { state: State::AnotherNuzky | State::AnotherProgram, path: Some(first), .. } => {
            format!("Added {}, but your terminal finds {} first.", at.display(), first.display())
        }
        _ => {
            format!("Added {}. Open a new terminal; if it doesn't find nuzky, add {folder} to your PATH.", at.display())
        }
    })
}

pub fn remove() -> Result<String> {
    let install = Install::of_this().context(FROM_SOURCE)?;
    install.remove()?;
    Ok(format!("Removed {}.", install.at().display()))
}

/// An AppImage of another version is often another file, so the command follows the one that was started last.
#[cfg(target_os = "linux")]
pub fn follow_this_appimage() -> Result<()> {
    if nuzky_agent::sandbox().is_some() || std::env::var_os("APPIMAGE").is_none() {
        return Ok(());
    }
    let Some(install @ Install::Script { .. }) = Install::of_this() else { return Ok(()) };
    let at = install.at();
    let runs_an_appimage = script(&at).is_some_and(|text| text.trim_end().ends_with(r#"' cli "$@""#));
    if runs_an_appimage && install.owner(&at) == Owner::AnotherNuzky { install.add() } else { Ok(()) }
}

fn by_hand(id: &str) -> Vec<String> {
    ["flatpak", "run", "--filesystem=~/.local/bin:create", "--command=nuzky", id, "command", "add"]
        .map(str::to_owned)
        .to_vec()
}

#[derive(Debug)]
enum Install {
    Package {
        command: PathBuf,
    },
    Link {
        launcher: PathBuf,
        at: PathBuf,
    },
    Script {
        text: String,
        at: PathBuf,
    },
    #[cfg(windows)]
    Folder(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Nobody,
    ThisNuzky,
    AnotherNuzky,
    AnotherProgram,
}

impl Install {
    fn of_this() -> Option<Self> {
        let exe = std::env::current_exe().and_then(dunce::canonicalize).ok()?;
        if let Some((at, _)) = stand_in() {
            return Some(Self::Script { text: starts(&[&exe.to_string_lossy(), "cli"]), at: at.join("nuzky") });
        }
        #[cfg(windows)]
        if let folder = exe.parent()?.join("bin")
            && folder.join("nuzky.exe").is_file()
        {
            return Some(Self::Folder(folder));
        }
        if cfg!(target_os = "macos") {
            let launcher = exe.parent()?.parent()?.join("Resources/bin/nuzky");
            return launcher.is_file().then(|| Self::Link { launcher, at: "/usr/local/bin/nuzky".into() });
        }
        let at = std::env::home_dir()?.join(".local/bin/nuzky");
        if let Some(sandbox) = nuzky_agent::sandbox() {
            // The command reads and writes the files the user names, as every other install's does.
            let text = format!(
                "#!/bin/sh\n{MARK}\nexec flatpak run --filesystem=host --filesystem=/tmp --command=nuzky {} \"$@\"\n",
                sandbox.id
            );
            return Some(Self::Script { text, at });
        }
        if exe.starts_with("/usr") || exe.starts_with("/opt") {
            let command = PathBuf::from("/usr/bin/nuzky");
            return script(&command).map(|_| Self::Package { command });
        }
        // Children inherit both, so only a program inside APPDIR is that AppImage's own.
        let inside = std::env::var_os("APPDIR").is_some_and(|dir| !dir.is_empty() && exe.starts_with(dir));
        let appimage = std::env::var("APPIMAGE").ok().filter(|_| inside)?;
        Some(Self::Script { text: starts(&[&appimage, "cli"]), at })
    }

    /// Where the command is or goes.
    fn at(&self) -> PathBuf {
        match self {
            Self::Package { command } => command.clone(),
            Self::Link { at, .. } | Self::Script { at, .. } => at.clone(),
            #[cfg(windows)]
            Self::Folder(folder) => folder.join("nuzky.exe"),
        }
    }

    fn owner(&self, file: &Path) -> Owner {
        if file.symlink_metadata().is_err() {
            return Owner::Nobody;
        }
        // A link that leads nowhere any more still names the copy it was made for.
        let target = dunce::canonicalize(file).or_else(|_| std::fs::read_link(file)).unwrap_or_else(|_| file.into());
        let this = match self {
            Self::Link { launcher, .. } => dunce::canonicalize(launcher).is_ok_and(|launcher| launcher == target),
            Self::Script { text, .. } => script(file).as_ref() == Some(text),
            Self::Package { command } => dunce::canonicalize(command).is_ok_and(|command| command == target),
            #[cfg(windows)]
            Self::Folder(folder) => target.parent() == Some(folder),
        };
        if this {
            Owner::ThisNuzky
        } else if target.ends_with("Contents/Resources/bin/nuzky") || script(file).is_some() {
            Owner::AnotherNuzky
        } else {
            Owner::AnotherProgram
        }
    }

    fn status(&self, path: &OsStr) -> Status {
        let at = self.at();
        #[cfg(windows)]
        let placed = match self {
            Self::Folder(folder) if !user_path::has(folder) => Owner::Nobody,
            _ => self.owner(&at),
        };
        #[cfg(not(windows))]
        let placed = self.owner(&at);
        let found = first_on(path);
        let state = match (found.as_deref().map(|found| self.owner(found)), placed) {
            (Some(Owner::ThisNuzky), _) => State::Ready,
            (Some(Owner::AnotherNuzky), _) | (None, Owner::AnotherNuzky) => State::AnotherNuzky,
            (Some(Owner::AnotherProgram), _) | (None, Owner::AnotherProgram) => State::AnotherProgram,
            (_, Owner::ThisNuzky) => State::NotOnPath,
            _ if self.in_disk_image() => State::InDiskImage,
            _ => State::Missing,
        };
        let package = matches!(self, Self::Package { .. });
        let elsewhere = found.as_ref().is_some_and(|found| *found != at);
        Status {
            state,
            addable: match state {
                State::Missing => !package,
                State::AnotherNuzky => !package && !elsewhere && placed == Owner::AnotherNuzky && !self.in_disk_image(),
                _ => false,
            },
            removable: !package && placed == Owner::ThisNuzky && state != State::AnotherProgram,
            path: Some(found.unwrap_or(at)),
            by_hand: None,
        }
    }

    fn outlives(&self, path: impl FnOnce() -> std::ffi::OsString) -> bool {
        !matches!(self, Self::Package { .. } | Self::Link { .. })
            && self.owner(&self.at()) == Owner::ThisNuzky
            && self.status(&path()).removable
    }

    fn add(&self) -> Result<()> {
        #[cfg(windows)]
        if let Self::Folder(folder) = self {
            return user_path::add(folder);
        }
        let at = self.at();
        let replace = match self.owner(&at) {
            Owner::ThisNuzky => return Ok(()),
            Owner::AnotherProgram => bail!("Another program is already at {}. Nuzky left it as it was", at.display()),
            Owner::AnotherNuzky => true,
            Owner::Nobody => false,
        };
        match self {
            Self::Script { text, .. } => put_script(text, &at, replace),
            Self::Link { launcher, .. } => put_link(launcher, &at, replace),
            _ => Ok(()),
        }
        .with_context(|| format!("Cannot add {}", at.display()))
    }

    fn remove(&self) -> Result<()> {
        #[cfg(windows)]
        if let Self::Folder(folder) = self {
            return user_path::remove(folder);
        }
        let at = self.at();
        if matches!(self, Self::Package { .. }) {
            bail!("{} came with the package Nuzky was installed from and goes with it", at.display());
        }
        match self.owner(&at) {
            Owner::Nobody => Ok(()),
            Owner::ThisNuzky | Owner::AnotherNuzky => {
                take_away(&at).with_context(|| format!("Cannot remove {}", at.display()))
            }
            Owner::AnotherProgram => bail!("{} is another program. Nuzky left it as it was", at.display()),
        }
    }

    /// A disk image and the place macOS runs a quarantined app from cannot be written to.
    fn in_disk_image(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Self::Link { launcher, .. } = self {
            use std::os::unix::ffi::OsStrExt;
            let Ok(launcher) = std::ffi::CString::new(launcher.as_os_str().as_bytes()) else { return false };
            // SAFETY: statfs fills the structure it is given for a path that ends in NUL.
            return unsafe {
                let mut about: libc::statfs = std::mem::zeroed();
                libc::statfs(launcher.as_ptr(), &mut about) == 0 && about.f_flags & libc::MNT_RDONLY as u32 != 0
            };
        }
        false
    }
}

/// In a debug build, `NUZKY_COMMAND_DIRS` names the folder the command goes to and, after it, the terminal's `PATH`,
/// which is that folder when nothing follows. The UI flows use it, so they never touch the user's own.
fn stand_in() -> Option<(PathBuf, std::ffi::OsString)> {
    let dirs = cfg!(debug_assertions).then(|| std::env::var_os("NUZKY_COMMAND_DIRS")).flatten()?;
    let mut dirs = std::env::split_paths(&dirs);
    let at = dirs.next()?;
    let mut path: Vec<_> = dirs.collect();
    if path.is_empty() {
        path.push(at.clone());
    }
    Some((at, std::env::join_paths(path).ok()?))
}

/// What a new terminal looks for programs in.
fn terminal_path() -> std::ffi::OsString {
    if let Some((_, path)) = stand_in() {
        return path;
    }
    #[cfg(windows)]
    return user_path::whole();
    #[cfg(not(windows))]
    nuzky_agent::terminal_path()
}

fn first_on(path: &OsStr) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["nuzky.exe", "nuzky.cmd", "nuzky.bat"] } else { &["nuzky"] };
    std::env::split_paths(path).flat_map(|dir| names.iter().map(move |name| dir.join(name))).find(|file| {
        #[cfg(unix)]
        return file.metadata().is_ok_and(|about| {
            about.is_file() && std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o111 != 0
        });
        #[cfg(not(unix))]
        file.is_file()
    })
}

/// The text of a script that starts Nuzky; None for any other file.
fn script(file: &Path) -> Option<String> {
    const LONGEST: u64 = 4096;
    if file.metadata().ok()?.len() > LONGEST {
        return None;
    }
    std::fs::read_to_string(file).ok().filter(|text| text.lines().nth(1) == Some(MARK))
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn starts(program: &[&str]) -> String {
    let (program, args) = program.split_first().unwrap();
    let args: String = args.iter().map(|arg| format!("{arg} ")).collect();
    format!("#!/bin/sh\n{MARK}\nexec {} {args}\"$@\"\n", quoted(program))
}

fn put_script(text: &str, at: &Path, replace: bool) -> Result<()> {
    let folder = at.parent().context("no folder")?;
    std::fs::create_dir_all(folder)?;
    let new = folder.join(format!(".nuzky-{}", nuzky_engine::edit::new_id()));
    let put = || -> std::io::Result<()> {
        std::fs::write(&new, text)?;
        #[cfg(unix)]
        std::fs::set_permissions(&new, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        // A hard link fails where a file came to be in the meantime; renaming would replace it.
        if replace { std::fs::rename(&new, at) } else { std::fs::hard_link(&new, at) }
    };
    let result = put();
    std::fs::remove_file(&new).ok();
    Ok(result?)
}

#[cfg(unix)]
fn put_link(launcher: &Path, at: &Path, replace: bool) -> Result<()> {
    let direct = || -> std::io::Result<()> {
        if replace {
            std::fs::remove_file(at)?;
        }
        std::os::unix::fs::symlink(launcher, at)
    };
    match direct() {
        Ok(()) => Ok(()),
        // /usr/local/bin belongs to the administrator, and a new Mac does not have it at all.
        Err(error) if matches!(error.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::NotFound) => {
            let (folder, launcher, at) = (
                quoted(&at.parent().context("no folder")?.to_string_lossy()),
                quoted(&launcher.to_string_lossy()),
                quoted(&at.to_string_lossy()),
            );
            let link = if replace {
                format!("[ -L {at} ] && ln -sfh {launcher} {at}")
            } else {
                format!("mkdir -p {folder} && [ ! -e {at} ] && ln -s {launcher} {at}")
            };
            as_administrator(&link, "Nuzky wants to add the nuzky command, so you can use it in Terminal.")
        }
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(unix))]
fn put_link(_: &Path, _: &Path, _: bool) -> Result<()> {
    bail!("only the macOS app has a link")
}

fn take_away(at: &Path) -> Result<()> {
    match std::fs::remove_file(at) {
        #[cfg(unix)]
        Err(error) if cfg!(target_os = "macos") && error.kind() == std::io::ErrorKind::PermissionDenied => {
            let at = quoted(&at.to_string_lossy());
            as_administrator(&format!("[ -L {at} ] && rm {at}"), "Nuzky wants to remove the nuzky command.")
        }
        result => Ok(result?),
    }
}

/// Runs a shell command once macOS has asked for the password, in its own dialog.
#[cfg(unix)]
fn as_administrator(command: &str, why: &str) -> Result<()> {
    const ASK: [&str; 3] =
        ["on run {what, why}", "do shell script what with prompt why with administrator privileges", "end run"];
    const CLOSED: &str = "(-128)";
    let output = nuzky_agent::user_command("/usr/bin/osascript")
        .args(ASK.iter().flat_map(|line| ["-e", line]))
        .args([command, why])
        .output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        Ok(())
    } else if said.contains(CLOSED) {
        bail!("macOS needs your password for it, and the question was closed")
    } else {
        bail!("{}", said.trim())
    }
}

/// The installer has put this copy in place. A folder the user took out of `PATH` since an earlier install stays out.
#[cfg(windows)]
pub fn installed() -> Result<()> {
    let Some(Install::Folder(folder)) = Install::of_this() else { return Ok(()) };
    if user_path::added_before(&folder) { Ok(()) } else { user_path::add(&folder) }
}

#[cfg(windows)]
pub fn uninstalling() -> Result<()> {
    let Some(Install::Folder(folder)) = Install::of_this() else { return Ok(()) };
    user_path::remove(&folder)?;
    user_path::forget();
    Ok(())
}

/// `path` with `folder` at its end, so a program that is there already keeps its name; None when it is in it.
#[cfg(any(windows, test))]
fn with_folder(path: &str, folder: &str) -> Option<String> {
    if path.split(';').any(|dir| same_folder(dir, folder)) {
        return None;
    }
    Some(if path.is_empty() { folder.into() } else { format!("{path};{folder}") })
}

/// `path` without `folder`, every other part as it was; None when it is not in it.
#[cfg(any(windows, test))]
fn without_folder(path: &str, folder: &str) -> Option<String> {
    let kept: Vec<&str> = path.split(';').filter(|dir| !same_folder(dir, folder)).collect();
    let kept = kept.join(";");
    (kept != path).then_some(kept)
}

#[cfg(any(windows, test))]
fn same_folder(a: &str, b: &str) -> bool {
    let plain = |dir: &str| dir.trim().trim_matches('"').trim_end_matches('\\').to_lowercase();
    plain(a) == plain(b)
}

/// The user's own `PATH`, which Windows keeps in the registry and every new terminal reads.
#[cfg(windows)]
mod user_path {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    use anyhow::{Context, Result, bail};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_EXPAND_SZ, REG_SZ, RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ,
        RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };

    const USER: (HKEY, &str) = (HKEY_CURRENT_USER, "Environment");
    const SYSTEM: (HKEY, &str) = (HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    /// Remembers the folder Nuzky added, so an update does not add again what the user took out.
    const ADDED: (HKEY, &str, &str) = (HKEY_CURRENT_USER, r"Software\app.nuzky", "CommandFolder");

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// The value as it is written, with its type; None when there is none.
    fn read((root, key): (HKEY, &str), name: &str) -> Result<Option<(String, u32)>> {
        let (key, name) = (wide(key), wide(name));
        let mut bytes = 0u32;
        let mut text: Vec<u16> = Vec::new();
        loop {
            let mut kind = 0;
            let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
            let into = if text.is_empty() { std::ptr::null_mut() } else { text.as_mut_ptr().cast() };
            // SAFETY: the names end with a zero, and `into` has room for `bytes` bytes.
            let code = unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), flags, &mut kind, into, &mut bytes) };
            match code {
                ERROR_FILE_NOT_FOUND => return Ok(None),
                ERROR_SUCCESS if !into.is_null() => {
                    text.truncate(bytes as usize / 2);
                    let text = String::from_utf16(text.strip_suffix(&[0]).unwrap_or(&text))?;
                    return Ok(Some((text, kind)));
                }
                ERROR_SUCCESS | ERROR_MORE_DATA => text = vec![0; bytes as usize / 2 + 1],
                code => bail!("Windows did not give the PATH: {}", std::io::Error::from_raw_os_error(code as i32)),
            }
            bytes = text.len() as u32 * 2;
        }
    }

    fn write((root, key): (HKEY, &str), name: &str, text: &str, kind: u32) -> Result<()> {
        let (key, name, text) = (wide(key), wide(name), wide(text));
        // SAFETY: the names end with a zero and the value is as long as it says.
        let code = unsafe {
            RegSetKeyValueW(root, key.as_ptr(), name.as_ptr(), kind, text.as_ptr().cast(), text.len() as u32 * 2)
        };
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(code as i32)).context("Windows did not save the PATH")
        }
    }

    /// Terminals opened from now on get the new `PATH`.
    fn tell_windows() {
        let what = wide("Environment");
        // SAFETY: the text ends with a zero and outlives the call, which waits for no window longer than a second.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                what.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                1000,
                std::ptr::null_mut(),
            )
        };
    }

    pub fn has(folder: &Path) -> bool {
        let folder = folder.to_string_lossy();
        read(USER, "Path").ok().flatten().is_some_and(|(path, _)| super::with_folder(&path, &folder).is_none())
    }

    pub fn add(folder: &Path) -> Result<()> {
        let folder = folder.to_string_lossy();
        let (path, kind) = read(USER, "Path")?.unwrap_or((String::new(), REG_EXPAND_SZ));
        if let Some(path) = super::with_folder(&path, &folder) {
            write(USER, "Path", &path, kind)?;
            tell_windows();
        }
        write((ADDED.0, ADDED.1), ADDED.2, &folder, REG_SZ)
    }

    pub fn remove(folder: &Path) -> Result<()> {
        if let Some((path, kind)) = read(USER, "Path")?
            && let Some(path) = super::without_folder(&path, &folder.to_string_lossy())
        {
            write(USER, "Path", &path, kind)?;
            tell_windows();
        }
        Ok(())
    }

    pub fn added_before(folder: &Path) -> bool {
        let added = read((ADDED.0, ADDED.1), ADDED.2).ok().flatten();
        added.is_some_and(|(added, _)| super::same_folder(&added, &folder.to_string_lossy()))
    }

    pub fn forget() {
        // SAFETY: the names end with a zero.
        unsafe { RegDeleteKeyValueW(ADDED.0, wide(ADDED.1).as_ptr(), wide(ADDED.2).as_ptr()) };
    }

    /// The system's folders, then the user's, as a new terminal gets them.
    pub fn whole() -> OsString {
        let parts =
            [SYSTEM, USER].map(|key| read(key, "Path").ok().flatten().map(|(path, _)| path).unwrap_or_default());
        let path: Vec<u16> = OsString::from(parts.join(";")).encode_wide().chain([0]).collect();
        // SAFETY: the text ends with a zero; the first call only asks for the length of the answer.
        unsafe {
            let mut expanded = vec![0u16; ExpandEnvironmentStringsW(path.as_ptr(), std::ptr::null_mut(), 0) as usize];
            ExpandEnvironmentStringsW(path.as_ptr(), expanded.as_mut_ptr(), expanded.len() as u32);
            OsString::from_wide(expanded.strip_suffix(&[0]).unwrap_or(&expanded))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_path_keeps_everything_else() {
        const OURS: &str = r"C:\Users\Jana\AppData\Local\Nuzky\bin";
        let theirs = r"%USERPROFILE%\.cargo\bin;;C:\Tools\";
        let added = with_folder(theirs, OURS).unwrap();
        assert_eq!(added, format!("{theirs};{OURS}"));
        assert_eq!(with_folder(&added, &OURS.to_uppercase()), None);
        assert_eq!(without_folder(&added, &format!("{OURS}\\")).as_deref(), Some(theirs));
        assert_eq!(without_folder(theirs, OURS), None);
        assert_eq!(with_folder("", OURS).as_deref(), Some(OURS));
    }

    #[cfg(unix)]
    #[test]
    fn another_program_called_nuzky_stays_and_nuzkys_own_script_moves_on() {
        let dir = std::env::temp_dir().join(format!("nuzky-command-{}", nuzky_engine::edit::new_id()));
        let at = dir.join("bin/nuzky");
        let install = |program: &str| Install::Script { text: starts(&[program, "cli"]), at: at.clone() };
        let (old, new) = (install("/home/me/It's 1.AppImage"), install("/home/me/2.AppImage"));
        let path = at.parent().unwrap().as_os_str();
        let state = |install: &Install| install.status(path).state;

        assert_eq!(state(&old), State::Missing);
        assert!(!old.outlives(|| path.into()));
        old.add().unwrap();
        assert!(old.outlives(|| path.into()));
        assert_eq!((state(&old), state(&new)), (State::Ready, State::AnotherNuzky));
        assert_eq!(old.status("/usr/bin".as_ref()).state, State::NotOnPath);
        new.add().unwrap();
        assert_eq!((state(&old), state(&new)), (State::AnotherNuzky, State::Ready));
        new.remove().unwrap();
        assert!(!at.exists());

        let theirs = "#!/bin/sh\necho mine\n";
        std::fs::write(&at, theirs).unwrap();
        std::fs::set_permissions(&at, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        assert_eq!(state(&new), State::AnotherProgram);
        assert!(new.add().is_err() && new.remove().is_err());
        assert_eq!(std::fs::read_to_string(&at).unwrap(), theirs);
        assert_eq!(std::fs::read_dir(at.parent().unwrap()).unwrap().count(), 1, "nothing is left beside it");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
