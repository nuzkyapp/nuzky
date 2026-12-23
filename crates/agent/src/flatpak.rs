//! Nuzky's own Flatpak, whose sandbox hides the programs on the computer and their settings. Agents run outside it, and
//! only once the user lets Nuzky start programs there (`Sandbox::allow_command`), which the Flatpak never asks for itself.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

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

/// `command`, to run outside the sandbox when the user lets Nuzky: with its folder and the variables it sets, and
/// otherwise the user's own environment. Its pipes and process group are set on what this returns.
pub fn on_host(command: Command) -> Command {
    match sandbox() {
        Some(sandbox) if sandbox.reaches_host => outside(&command),
        _ => command,
    }
}

fn outside(command: &Command) -> Command {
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
        let host = outside(&command);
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
