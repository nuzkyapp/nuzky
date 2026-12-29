use crate::flatpak::{on_host, sandbox};
use crate::user_env::{user_command, user_var};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentId {
    Claude,
    Opencode,
    Codex,
    Antigravity,
    /// Runs in Nuzky on the user's ChatGPT sign-in, so there is nothing to install or find.
    #[serde(rename = "chatgpt")]
    ChatGpt,
    /// Runs in Nuzky on the user's OpenRouter API key, on the phone.
    #[serde(rename = "openrouter")]
    OpenRouter,
}

impl AgentId {
    pub fn name(self) -> &'static str {
        match self {
            AgentId::Claude => "Claude Code",
            AgentId::Opencode => "OpenCode",
            AgentId::Codex => "Codex",
            AgentId::Antigravity => "Antigravity CLI",
            AgentId::ChatGpt => "ChatGPT",
            AgentId::OpenRouter => "OpenRouter",
        }
    }

    /// The executable, and the variable that points the panel at another one, such as the fake agent of the E2E tests.
    fn program(self) -> Option<(&'static str, &'static str)> {
        match self {
            AgentId::Claude => Some(("claude", "NUZKY_AGENT_CLAUDE")),
            AgentId::Opencode => Some(("opencode", "NUZKY_AGENT_OPENCODE")),
            AgentId::Codex => Some(("codex", "NUZKY_AGENT_CODEX")),
            AgentId::Antigravity => Some(("agy", "NUZKY_AGENT_AGY")),
            AgentId::ChatGpt | AgentId::OpenRouter => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: AgentId,
    pub name: &'static str,
    /// The executable, or None when it is not installed.
    pub path: Option<PathBuf>,
    pub version: Option<String>,
}

/// Where installers put these CLIs when the app was started without the user's shell `PATH`,
/// e.g. from a desktop launcher.
fn known_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(home) = home {
        for d in [".local/bin", ".claude/local", ".opencode/bin", ".npm-global/bin", ".bun/bin", ".volta/bin"] {
            dirs.push(home.join(d));
        }
    }
    if cfg!(windows) {
        // npm's global folder, where `npm install -g` puts Codex, and where Antigravity CLI's installer puts agy.
        dirs.extend(std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("npm")));
        dirs.extend(std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("agy").join("bin")));
    } else {
        dirs.extend(["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"].map(PathBuf::from));
    }
    dirs
}

pub fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// The `PATH` agents are looked for and run with. An app started from the Dock or Finder gets only
/// launchd's `PATH`, which misses CLIs from version managers such as vite-plus or nvm, and a Node CLI
/// found anyway could not start `node`. The login shell's `PATH` adds the folders the user's terminal has. In a Flatpak it is
/// the login shell's outside the sandbox, where the agents run.
pub fn agent_path() -> &'static OsString {
    static PATH: LazyLock<OsString> = LazyLock::new(|| {
        let current = user_var("PATH").unwrap_or_default();
        if sandbox().is_some() {
            return shell_path("-ilc").unwrap_or_else(|| "/usr/local/bin:/usr/bin".into());
        }
        #[cfg(target_os = "macos")]
        if let Some(shell) = shell_path("-ilc") {
            let mut dirs: Vec<PathBuf> = Vec::new();
            // The app's own come first, so a start from a terminal keeps the terminal's order.
            for dir in std::env::split_paths(&current).chain(std::env::split_paths(&shell)) {
                if !dirs.contains(&dir) {
                    dirs.push(dir);
                }
            }
            if let Ok(joined) = std::env::join_paths(dirs) {
                return joined;
            }
        }
        current
    });
    &PATH
}

/// The `PATH` of a new terminal window, which starts a login shell on macOS only. In a terminal it is this process's own;
/// there a second interactive shell would also stop until the time is up, as it may not take the terminal over.
#[cfg(unix)]
pub fn terminal_path() -> OsString {
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        return user_var("PATH").unwrap_or_default();
    }
    let options = if cfg!(target_os = "macos") { "-ilc" } else { "-ic" };
    shell_path(options).or_else(|| user_var("PATH")).unwrap_or_default()
}

fn shell_path(options: &str) -> Option<OsString> {
    // Between markers, since an interactive shell's startup files may print too; `printenv`, since fish
    // joins its "$PATH" with spaces.
    let script = "printf '<nuzky-path>'; printenv PATH; printf '</nuzky-path>'";
    let args: &[&str] = &[options, script];
    let output = if sandbox().is_some() {
        // The sandbox has a shell of its own; only the system outside knows the user's.
        let shell = r#"shell=$(getent passwd "$(id -u)" | cut -d: -f7); exec "${shell:-/bin/sh}" "$@""#;
        let args = [&["-c", shell, "sh"], args].concat();
        run_in(Path::new("/bin/sh"), &args, &[], None, None, Duration::from_secs(5), None)
    } else {
        run_in(Path::new(&std::env::var_os("SHELL")?), args, &[], None, None, Duration::from_secs(5), None)
    };
    let output = output.ok()??;
    let text = String::from_utf8_lossy(&output.stdout);
    let (_, rest) = text.rsplit_once("<nuzky-path>")?;
    Some(rest.split_once("</nuzky-path>")?.0.trim_end().into())
}

fn locate(id: AgentId) -> Option<PathBuf> {
    let (program, override_var) = id.program()?;
    if sandbox().is_some_and(|sandbox| !sandbox.reaches_host) {
        return None;
    }
    if let Some(path) = std::env::var_os(override_var) {
        return Some(PathBuf::from(path)).filter(|p| executable(p));
    }
    // npm installs a CLI on Windows as a .cmd that runs it with Node.
    let names =
        if cfg!(windows) { vec![format!("{program}.exe"), format!("{program}.cmd")] } else { vec![program.to_owned()] };
    let path = std::env::split_paths(agent_path()).collect::<Vec<_>>();
    #[cfg(unix)]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(windows)]
    let home = std::env::home_dir();
    let mut places = path
        .into_iter()
        .chain(known_dirs(home.as_deref()))
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)));
    if sandbox().is_some() { first_on_host(places) } else { places.find(|p| executable(p)) }
}

/// The first of `places` with a program, outside the Flatpak's sandbox, which does not show them.
fn first_on_host(places: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let find = r#"for p; do if [ -f "$p" ] && [ -x "$p" ]; then printf %s "$p"; exit; fi; done"#;
    let places: Vec<String> = places.filter_map(|place| place.into_os_string().into_string().ok()).collect();
    let args: Vec<&str> = ["-c", find, "sh"].into_iter().chain(places.iter().map(String::as_str)).collect();
    let output = run_in(Path::new("/bin/sh"), &args, &[], None, None, Duration::from_secs(5), None).ok()??;
    let found = String::from_utf8(output.stdout).ok()?;
    (!found.is_empty()).then(|| found.into())
}

/// The first version-looking word of `--version`: "2.1.292 (Claude Code)", "codex-cli 0.160.1", "opencode v2.6.6".
fn version_of(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|w| w.strip_prefix('v').unwrap_or(w))
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()) && w.contains('.'))
        .map(str::to_owned)
}

/// Runs a short CLI query, draining both pipes while it runs; None means it timed out.
pub fn run(
    program: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    cwd: Option<&Path>,
    timeout: Duration,
) -> std::io::Result<Option<Output>> {
    run_with_input(program, args, env, cwd, None, timeout)
}

/// `run` without a `PATH`, so the program finds no other program by name.
pub fn run_without_path(program: &Path, args: &[&str], timeout: Duration) -> std::io::Result<Option<Output>> {
    run_in(program, args, &[], None, None, timeout, Some(&OsString::new()))
}

/// `run` with `input` on its stdin, which then closes.
pub fn run_with_input(
    program: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    cwd: Option<&Path>,
    input: Option<&[u8]>,
    timeout: Duration,
) -> std::io::Result<Option<Output>> {
    run_in(program, args, env, cwd, input, timeout, Some(agent_path()))
}

fn run_in(
    program: &Path,
    args: &[&str],
    env: &[(&str, &str)],
    cwd: Option<&Path>,
    input: Option<&[u8]>,
    timeout: Duration,
    path: Option<&OsString>,
) -> std::io::Result<Option<Output>> {
    let mut command = user_command(program);
    match path {
        Some(path) if path.is_empty() => {
            command.env_remove("PATH");
        }
        Some(path) => {
            command.env("PATH", path);
        }
        None => {}
    }
    command.args(args).envs(env.iter().copied());
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    finish(command, input, timeout)
}

/// Runs `command` to its end like `run`.
pub(crate) fn finish(command: Command, input: Option<&[u8]>, timeout: Duration) -> std::io::Result<Option<Output>> {
    finish_unless(command, input, timeout, &|| false)
}

/// `finish` that also ends the command once `stopped` says so; None then too.
pub(crate) fn finish_unless(
    command: Command,
    input: Option<&[u8]>,
    timeout: Duration,
    stopped: &dyn Fn() -> bool,
) -> std::io::Result<Option<Output>> {
    let mut command = on_host(command);
    command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    no_window(&mut command);
    let mut child = command.spawn()?;
    #[cfg(windows)]
    let job = Job::around(&child);
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // A CLI that exits without reading closes the pipe; its output says what went wrong.
        let _ = std::io::Write::write_all(&mut stdin, input);
    }
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).map(|_| bytes)
        })
    };
    let stdout = read(Box::new(child.stdout.take().unwrap()));
    let stderr = read(Box::new(child.stderr.take().unwrap()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(Some(status)),
            Ok(None) if Instant::now() < deadline && !stopped() => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => break Ok(None),
            Err(error) => break Err(error),
        }
    };
    // A CLI's server can still hold its pipes open after the CLI exits.
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL)
    };
    #[cfg(windows)]
    match job {
        Some(job) => drop(job),
        // Without a job only a tree whose top still runs can be found.
        None if matches!(status, Ok(None)) => kill_tree(child.id()),
        None => {}
    }
    let _ = child.kill();
    let _ = child.wait();
    let stdout = stdout.join().unwrap()?;
    let stderr = stderr.join().unwrap()?;
    Ok(status?.map(|status| Output { status, stdout, stderr }))
}

/// A console program started from the app would otherwise open a terminal window of its own.
#[cfg(windows)]
pub fn no_window(command: &mut Command) {
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000);
}

/// Ends the process and everything it starts once dropped, as killing its process group does on Unix, also after the
/// process itself has exited and its helpers hold on to its output.
#[cfg(windows)]
struct Job {
    _handle: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
impl Job {
    fn around(child: &std::process::Child) -> Option<Job> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        // SAFETY: a job without a name or attributes; OwnedHandle closes the handle CreateJobObjectW returns.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return None;
        }
        let job = Job { _handle: unsafe { OwnedHandle::from_raw_handle(handle) } };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: limits is the structure this information class names, and both handles are open.
        let set = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) != 0
                && AssignProcessToJobObject(handle, child.as_raw_handle()) != 0
        };
        set.then_some(job)
    }
}

/// The process groups, other than its own, of everything `pid` started, directly or through another process.
#[cfg(unix)]
pub(crate) fn process_groups(pid: u32) -> Vec<i32> {
    let processes = processes();
    let (mut tree, mut groups) = (vec![pid as i32], Vec::new());
    let mut next = 0;
    while let Some(&parent) = tree.get(next) {
        next += 1;
        for &(child, _, group) in processes.iter().filter(|(child, of, _)| *of == parent && *child != parent) {
            if !tree.contains(&child) {
                tree.push(child);
            }
            if group > 1 && group != pid as i32 && !groups.contains(&group) {
                groups.push(group);
            }
        }
    }
    // A group led from outside the tree, such as Nuzky's own, is not the agent's to end.
    groups.retain(|group| tree.contains(group));
    groups
}

/// Every process as its id, its parent's and its group's.
#[cfg(target_os = "linux")]
fn processes() -> Vec<(i32, i32, i32)> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
    entries
        .filter_map(|entry| {
            let pid = entry.ok()?.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // The program's name, in brackets, may hold spaces and brackets of its own.
            let mut fields = stat.rsplit_once(')')?.1.split_whitespace().skip(1);
            Some((pid, fields.next()?.parse().ok()?, fields.next()?.parse().ok()?))
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "linux")))]
fn processes() -> Vec<(i32, i32, i32)> {
    let Ok(output) = user_command("/bin/ps").args(["-axo", "pid=,ppid=,pgid="]).stdin(Stdio::null()).output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace().map(|field| field.parse().ok());
            Some((fields.next()??, fields.next()??, fields.next()??))
        })
        .collect()
}

/// Ends a process with everything it started, as killing its process group does on Unix.
#[cfg(windows)]
pub fn kill_tree(pid: u32) {
    let mut taskkill = Command::new("taskkill");
    taskkill.args(["/T", "/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null());
    no_window(&mut taskkill);
    let _ = taskkill.status();
}

fn version(path: &Path) -> Option<String> {
    let output = run(path, &["--version"], &[], None, Duration::from_secs(5)).ok()??;
    version_of(&String::from_utf8_lossy(&output.stdout))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignIn {
    SignedIn,
    SignedOut,
    Unknown,
}

pub fn signed_in(id: AgentId, path: &Path) -> SignIn {
    let asked = |args: &[&str]| run(path, args, &[], None, Duration::from_secs(5)).ok().flatten();
    let logged_in = match id {
        AgentId::Claude => asked(&["auth", "status", "--json"])
            .and_then(|output| serde_json::from_slice::<serde_json::Value>(&output.stdout).ok())
            .and_then(|value| value["loggedIn"].as_bool()),
        AgentId::Codex => match asked(&["login", "status"]).and_then(|output| output.status.code()) {
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        },
        AgentId::Opencode | AgentId::ChatGpt | AgentId::OpenRouter | AgentId::Antigravity => None,
    };
    match logged_in {
        Some(true) => SignIn::SignedIn,
        Some(false) => SignIn::SignedOut,
        None => SignIn::Unknown,
    }
}

/// Finds the installed agent and its version; a missing one has no path.
pub fn find(id: AgentId) -> AgentInfo {
    let path = locate(id);
    let version = path.as_deref().and_then(version);
    AgentInfo { id, name: id.name(), path, version }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_helper_in_a_group_of_its_own_is_found_through_what_started_it() {
        use std::os::unix::process::CommandExt;
        // As OpenCode 2 starts its server and that the bridge: `set -m` gives each background job its own
        // group, in dash (Ubuntu's sh) only with a terminal.
        let mut agent = user_command("bash")
            .args(["-c", "set -m; bash -c 'set -m; sleep 30 & echo $!; wait' & echo $!; wait"])
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let lines = std::io::BufRead::lines(std::io::BufReader::new(agent.stdout.take().unwrap()));
        let mut started: Vec<i32> = lines.take(2).map(|line| line.unwrap().parse().unwrap()).collect();
        let mut groups = process_groups(agent.id());
        for group in groups.iter().copied().chain([agent.id() as i32]) {
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        agent.wait().unwrap();
        started.sort_unstable();
        groups.sort_unstable();
        assert_eq!(groups, started);
    }

    #[cfg(windows)]
    #[test]
    fn a_probe_ends_what_the_cli_left_holding_its_output() {
        let cmd = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("cmd.exe");
        let started = Instant::now();
        // cmd exits at once and leaves ping writing to its output for half a minute, as a CLI's server may.
        let output =
            run(&cmd, &["/c", "start /b ping -n 30 127.0.0.1 & exit 0"], &[], None, Duration::from_secs(5)).unwrap();
        assert!(output.is_some_and(|output| output.status.success()));
        assert!(started.elapsed() < Duration::from_secs(10), "the probe waited {:?}", started.elapsed());
    }
}
