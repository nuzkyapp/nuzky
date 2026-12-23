//! Nuzky's own Flatpak, whose sandbox hides the programs on the computer and their settings. Agents run outside it, and
//! only once the user lets Nuzky start programs there (`Sandbox::allow_command`), which the Flatpak never asks for itself.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The name through which Flatpak starts a program outside the sandbox.
const HOST: &str = "org.freedesktop.Flatpak";
/// Flathub builds this branch; the file on GitHub's releases is built as another (packaging/flatpak/build.sh).
const FLATHUB_BRANCH: &str = "stable";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sandbox {
    pub id: String,
    /// It came from Flathub, which also updates it.
    pub flathub: bool,
    /// The user lets Nuzky start programs outside the sandbox.
    pub reaches_host: bool,
}

/// The Flatpak this process runs in.
pub fn sandbox() -> Option<&'static Sandbox> {
    static SANDBOX: LazyLock<Option<Sandbox>> = LazyLock::new(|| {
        if !cfg!(target_os = "linux") {
            return None;
        }
        // The UI flows show the Flatpak's messages without one.
        let stand_in = cfg!(debug_assertions).then(|| std::env::var_os("NUZKY_FLATPAK_INFO")).flatten();
        let info = stand_in.map_or_else(|| PathBuf::from("/.flatpak-info"), PathBuf::from);
        parse(&std::fs::read_to_string(info).ok()?)
    });
    SANDBOX.as_ref()
}

fn parse(info: &str) -> Option<Sandbox> {
    let value = |section: &str, key: &str| {
        let mut current = "";
        info.lines().find_map(|line| {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                current = name;
            }
            line.split_once('=').filter(|(name, _)| current == section && *name == key).map(|(_, value)| value)
        })
    };
    Some(Sandbox {
        id: value("Application", "name")?.to_owned(),
        flathub: value("Instance", "branch") == Some(FLATHUB_BRANCH),
        reaches_host: matches!(value("Session Bus Policy", HOST), Some("talk" | "own")),
    })
}

impl Sandbox {
    /// What the user runs in a terminal to let Nuzky start the agents installed on the computer.
    pub fn allow_command(&self) -> String {
        format!("flatpak override --user --talk-name={HOST} {}", self.id)
    }

    /// Nuzky as a program outside the sandbox starts it.
    pub fn run_command(&self) -> Vec<String> {
        vec!["flatpak".into(), "run".into(), "--command=nuzky-app".into(), self.id.clone()]
    }
}

/// The folder for sockets and working files that the user's other programs and another start of Nuzky see too: in a
/// Flatpak the one it shares with them, as the rest of `XDG_RUNTIME_DIR` is each start's own.
pub fn runtime_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from)?;
    Some(match sandbox() {
        Some(sandbox) => dir.join("app").join(&sandbox.id),
        None => dir,
    })
}

/// Whether `path` is a file the user picked in the system's dialog outside the folders the Flatpak sees. Flatpak then
/// shows it in a folder of its own, where only that file reaches the computer.
pub fn one_file_only(path: &Path) -> bool {
    sandbox().is_some() && in_documents(path)
}

/// In `/run/flatpak/doc/<file's own folder>/`, or on older systems under the user's own folder in `/run/user`.
fn in_documents(path: &Path) -> bool {
    let parts: Vec<_> = path.components().skip(1).filter_map(|part| part.as_os_str().to_str()).collect();
    matches!(parts[..], ["run", "flatpak", "doc", _, _] | ["run", "user", _, "doc", _, _])
}

/// Where the user's other programs find `path`: a file picked outside the folders the Flatpak sees is somewhere else for
/// them.
pub fn outside_path(path: PathBuf) -> PathBuf {
    #[cfg(target_os = "linux")]
    if one_file_only(&path)
        && let Some(outside) = portal_path(&path)
    {
        return outside;
    }
    path
}

/// What the document portal says about its file.
#[cfg(target_os = "linux")]
fn portal_path(path: &Path) -> Option<PathBuf> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let path = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut value = vec![0u8; libc::PATH_MAX as usize];
    // SAFETY: both names end in NUL, and the call writes at most the length it is given.
    let length = unsafe {
        let name = c"user.document-portal.host-path".as_ptr();
        libc::getxattr(path.as_ptr(), name, value.as_mut_ptr().cast(), value.len())
    };
    value.truncate(usize::try_from(length).ok()?);
    while value.last() == Some(&0) {
        value.pop();
    }
    (!value.is_empty()).then(|| OsString::from_vec(value).into())
}

/// Why nobody would find a file an agent names at `path`, or puts there: the Flatpak does not see its folder, or has one
/// of its own in that place, which goes when Nuzky quits, or it is the folder of one file picked elsewhere, such as the
/// project's, where another would vanish unseen. None outside a Flatpak.
pub fn hidden(path: &Path) -> Option<String> {
    let sandbox = sandbox()?;
    let folder = path.ancestors().skip(1).find(|folder| folder.exists())?;
    (passing(folder) || in_documents(path)).then(|| {
        format!(
            "FLATPAK_FOLDER: {} is out of reach: Nuzky runs in a Flatpak ({}). Of the user's folders it sees {}: copy a \
             file there before you import it, and export there",
            path.display(),
            sandbox.id,
            videos()
        )
    })
}

/// The user's Videos folder, by the name their system gives it.
pub fn videos() -> String {
    dirs::video_dir().map_or_else(|| "Videos".into(), |videos| videos.display().to_string())
}

/// Whether what is written in `folder` stays in the Flatpak's memory.
fn passing(folder: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(folder) = std::ffi::CString::new(folder.as_os_str().as_bytes()) else { return false };
        // SAFETY: statfs fills the structure it is given for a path that ends in NUL.
        unsafe {
            let mut about: libc::statfs = std::mem::zeroed();
            libc::statfs(folder.as_ptr(), &mut about) == 0 && about.f_type == libc::TMPFS_MAGIC
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = folder;
        false
    }
}

/// The agent's processes outside the sandbox, which Nuzky does not see: the systemd scope they run in, where one that
/// makes a process group of its own stays too.
#[derive(Clone, Debug)]
pub(crate) struct Scope(String);

impl Scope {
    /// Kills whatever is left of the agent.
    pub(crate) fn kill(&self) {
        let unit = format!("{}.scope", self.0);
        let _ = Command::new("flatpak-spawn")
            .args(["--host", "systemctl", "--user", "--quiet", "kill", "--signal=SIGKILL", &unit])
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// `on_host` for an agent that works a while, with the scope to end it by where the system has systemd.
pub(crate) fn on_host_in_scope(command: Command) -> (Command, Option<Scope>) {
    static SYSTEMD: LazyLock<bool> = LazyLock::new(|| {
        let found = Command::new("flatpak-spawn").args(["--host", "sh", "-c", "command -v systemd-run"]).output();
        found.is_ok_and(|output| output.status.success())
    });
    static COUNT: AtomicU32 = AtomicU32::new(0);
    if !sandbox().is_some_and(|sandbox| sandbox.reaches_host) || !*SYSTEMD {
        return (on_host(command), None);
    }
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let scope = Scope(format!("nuzky-agent-{started}-{count}"));
    // systemd-run becomes the program itself, so its pipes and signals stay the same.
    let mut scoped = Command::new("systemd-run");
    scoped.args(["--user", "--scope", "--quiet", "--collect", &format!("--unit={}", scope.0), "--"]);
    (outside(&command, Some(scoped)), Some(scope))
}

/// `command`, to run outside the sandbox when the user lets Nuzky: with its folder and the variables it sets, and
/// otherwise the user's own environment. Its pipes and process group are set on what this returns.
pub fn on_host(command: Command) -> Command {
    match sandbox() {
        Some(sandbox) if sandbox.reaches_host => outside(&command, None),
        _ => command,
    }
}

/// `through`: a program outside that starts the command.
fn outside(command: &Command, through: Option<Command>) -> Command {
    let option = |name: &str, value: &std::ffi::OsStr| {
        let mut option = OsString::from(name);
        option.push(value);
        option
    };
    let mut host = Command::new("flatpak-spawn");
    // The program ends with Nuzky's own process of it, also when Nuzky kills that.
    host.args(["--host", "--watch-bus"]);
    if let Some(dir) = command.get_current_dir() {
        host.arg(option("--directory=", dir.as_os_str()));
    }
    // What the command goes without, which the user's environment outside may still have.
    let mut without = Vec::new();
    for (name, value) in command.get_envs() {
        match value {
            Some(value) => {
                let mut set = option("--env=", name);
                set.push("=");
                set.push(value);
                host.arg(set);
            }
            None => without.push(option("--unset=", name)),
        }
    }
    if let Some(through) = through {
        host.arg(through.get_program()).args(through.get_args());
    }
    if !without.is_empty() {
        host.arg("/usr/bin/env").args(without);
    }
    host.arg(command.get_program()).args(command.get_args());
    host
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flatpak_says_where_it_came_from_and_what_it_may() {
        let info = |branch: &str, policy: &str| {
            parse(&format!(
                "[Application]\nname=app.nuzky.Nuzky\nruntime=runtime/org.gnome.Platform/x86_64/51\n\n\
                 [Instance]\nbranch={branch}\n\n[Session Bus Policy]\norg.freedesktop.secrets=talk\n{policy}"
            ))
            .unwrap()
        };
        let flathub = info("stable", "");
        assert!(flathub.flathub && !flathub.reaches_host);
        let file = info("github", "org.freedesktop.Flatpak=talk\n");
        assert!(!file.flathub && file.reaches_host);
        assert!(!info("github", "org.freedesktop.Flatpak=none\n").reaches_host);
    }

    #[test]
    fn only_a_file_picked_outside_the_shared_folders_stands_alone() {
        assert!(in_documents(Path::new("/run/flatpak/doc/_rzz9pSea0tJjSh9xPwjMw/reel.mp4")));
        assert!(in_documents(Path::new("/run/user/1000/doc/a1b2c3/reel.mp4")));
        // A folder the user picked takes other files too.
        assert!(!in_documents(Path::new("/run/flatpak/doc/a1b2c3/Exports/reel.mp4")));
        assert!(!in_documents(Path::new("/home/me/Videos/reel.mp4")));
    }

    #[test]
    fn a_program_outside_the_sandbox_keeps_its_folder_variables_and_arguments() {
        let mut command = Command::new("/home/me/.local/bin/claude");
        command.args(["-p", "a b"]).env("PATH", "/usr/bin").env_remove("CLAUDECODE").current_dir("/run/user/1000");
        let host = outside(&command, None);
        assert_eq!(host.get_program(), "flatpak-spawn");
        let args: Vec<_> = host.get_args().map(|arg| arg.to_str().unwrap()).collect();
        assert_eq!(
            args,
            [
                "--host",
                "--watch-bus",
                "--directory=/run/user/1000",
                "--env=PATH=/usr/bin",
                "/usr/bin/env",
                "--unset=CLAUDECODE",
                "/home/me/.local/bin/claude",
                "-p",
                "a b"
            ]
        );
    }
}
