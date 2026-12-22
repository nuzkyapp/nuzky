//! The user's environment for programs Nuzky starts that are not its own. An AppImage's start scripts point Python, Perl,
//! GTK, the loader and more into the AppImage's mount for the app itself; with those a Python program finds no standard
//! library and others load the wrong libraries.

use std::ffi::{OsStr, OsString};
use std::process::Command;

/// `program`, to run with the environment as it was before the AppImage's start scripts changed it; without an AppImage,
/// with the environment as it is. Every program that is not Nuzky itself starts from here.
pub fn user_command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut, reason = "only Linux has AppImages")]
    let mut command = Command::new(program);
    #[cfg(target_os = "linux")]
    if let Some(mount) = mount() {
        restore(&mut command, std::env::vars_os(), &mount);
    }
    command
}

/// The user's value of the variable `name`, as `user_command` gives it to programs.
pub fn user_var(name: &str) -> Option<OsString> {
    let value = std::env::var_os(name)?;
    #[cfg(target_os = "linux")]
    if let Some(mount) = mount() {
        return users(OsStr::new(name), &value, &mount);
    }
    Some(value)
}

/// Whether this process is the app of an AppImage.
#[cfg(target_os = "linux")]
pub fn in_appimage() -> bool {
    mount().is_some()
}

/// Where the AppImage this process runs from is mounted. Children inherit APPDIR, so only a process inside it is that
/// AppImage's own.
#[cfg(target_os = "linux")]
fn mount() -> Option<String> {
    let mount = std::env::var("APPDIR").ok()?;
    let mount = mount.trim_end_matches('/');
    let inside = !mount.is_empty() && std::env::current_exe().is_ok_and(|exe| exe.starts_with(mount));
    inside.then(|| mount.to_owned())
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn restore(command: &mut Command, vars: impl Iterator<Item = (OsString, OsString)>, mount: &str) {
    for (name, value) in vars {
        match users(&name, &value, mount) {
            Some(kept) if kept == value => {}
            Some(kept) => _ = command.env(name, kept),
            None => _ = command.env_remove(name),
        }
    }
}

/// Set by the AppImage's runtime and start scripts whatever the user had, and of no use outside it.
#[cfg(any(target_os = "linux", test))]
const APPIMAGES_OWN: [&str; 6] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD", "GTK_THEME", "PYTHONDONTWRITEBYTECODE"];

/// What the user had in a variable: its paths without those in `mount`, None when none is left.
#[cfg(any(target_os = "linux", test))]
fn users(name: &OsStr, value: &OsStr, mount: &str) -> Option<OsString> {
    if APPIMAGES_OWN.iter().any(|own| name == *own) {
        return None;
    }
    let Some(text) = value.to_str().filter(|text| text.contains(mount)) else { return Some(value.to_owned()) };
    // The start script puts the system's folder between its own and the user's.
    let text = if name == "XDG_DATA_DIRS" {
        text.replacen(&format!("{mount}/usr/share:/usr/share:"), "", 1)
    } else {
        text.to_owned()
    };
    let inside = |path: &str| path.strip_prefix(mount).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let kept: Vec<&str> = text.split(':').filter(|path| !path.is_empty() && !inside(path)).collect();
    (!kept.is_empty()).then(|| kept.join(":").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOUNT: &str = "/tmp/.mount_NuzkyAB";

    fn left(name: &str, value: &str) -> Option<String> {
        users(OsStr::new(name), OsStr::new(value), MOUNT).map(|value| value.into_string().unwrap())
    }

    /// The variables as the AppRun and GTK hook of Nuzky 0.1.21's AppImage set them.
    #[test]
    fn programs_get_the_users_environment_back() {
        let appimage = [
            ("APPDIR", MOUNT),
            ("APPIMAGE", "/home/me/Nuzky.AppImage"),
            ("GTK_THEME", "Adwaita:light"),
            ("GTK_PATH", "/tmp/.mount_NuzkyAB//usr/lib/gtk-3.0"),
            ("PYTHONHOME", "/tmp/.mount_NuzkyAB/usr/"),
            ("PYTHONPATH", "/tmp/.mount_NuzkyAB/usr/share/pyshared/:"),
            ("PYTHONDONTWRITEBYTECODE", "1"),
            ("PERLLIB", "/tmp/.mount_NuzkyAB/usr/share/perl5/:/tmp/.mount_NuzkyAB/usr/lib/perl5/:"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_NuzkyAB/usr/lib/:/tmp/.mount_NuzkyAB/lib64/:"),
            ("XDG_DATA_DIRS", "/tmp/.mount_NuzkyAB/usr/share/:/tmp/.mount_NuzkyAB/usr/share:/usr/share:"),
        ];
        for (name, value) in appimage {
            assert_eq!(left(name, value), None, "{name}");
        }
        assert_eq!(
            left("PATH", "/tmp/.mount_NuzkyAB/usr/bin/:/home/me/bin:/usr/bin").as_deref(),
            Some("/home/me/bin:/usr/bin")
        );
        assert_eq!(
            left("PYTHONPATH", "/tmp/.mount_NuzkyAB/usr/share/pyshared/:/home/me/py").as_deref(),
            Some("/home/me/py")
        );
        assert_eq!(left("LD_LIBRARY_PATH", "/tmp/.mount_NuzkyAB/usr/lib/:/opt/cuda").as_deref(), Some("/opt/cuda"));
        let dirs = "/tmp/.mount_NuzkyAB/usr/share/:/tmp/.mount_NuzkyAB/usr/share:/usr/share:/home/me/share:/usr/share";
        assert_eq!(left("XDG_DATA_DIRS", dirs).as_deref(), Some("/home/me/share:/usr/share"));
        for (name, value) in
            [("HOME", "/home/me"), ("PATH", "/tmp/.mount_NuzkyABC/usr/bin"), ("LESSOPEN", "| lesspipe %s:")]
        {
            assert_eq!(left(name, value).as_deref(), Some(value), "{name} is the user's own");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_starts_without_the_appimages_python() {
        let vars = [
            ("PYTHONHOME", "/tmp/.mount_NuzkyAB/usr/"),
            ("PYTHONPATH", "/tmp/.mount_NuzkyAB/usr/share/pyshared/:/mine"),
        ];
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo \"${PYTHONHOME-none} $PYTHONPATH\""]).envs(vars);
        restore(&mut command, vars.into_iter().map(|(name, value)| (name.into(), value.into())), MOUNT);
        assert_eq!(String::from_utf8(command.output().unwrap().stdout).unwrap(), "none /mine\n");
    }
}
