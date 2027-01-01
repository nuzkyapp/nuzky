//! What the account server keeps for teams: who is in them, what they share and the files of it. Every request says
//! which account it is for (`Account::subject`), so what one account asked for never goes out as another that signed in
//! meanwhile. Files travel as streams a cancel stops within a moment, a download goes on where the last one ended, and
//! it counts only once its SHA-256 is right.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ureq::http::Response;
use ureq::{Agent, Body, SendBody};

use crate::{Account, WHO};

const TEAMS: &str = "/api/auth/teams";
/// All a team's items say is at most 16 MB on the server, before JSON escapes it.
const MAX_LIST: u64 = 64 << 20;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(20);
/// A long list over a slow connection.
const LIST_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// A connection that moves nothing for this long has stopped.
const STALL: Duration = Duration::from_secs(45);
/// The server passes an upload on to its storage before it answers.
const STORING: Duration = Duration::from_secs(5 * 60);
/// Bounds a transfer whose thread was left behind.
const MAX_TRANSFER: Duration = Duration::from_secs(4 * 60 * 60);
const POLL: Duration = Duration::from_millis(100);
const CHUNK: usize = 1 << 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TeamError {
    /// Nobody is signed in, or somebody else than the account the request was for.
    SignedOut,
    /// The server cannot be reached or cannot answer now; the same request may work later.
    Offline(String),
    /// Too much at once; the server takes it again after this many seconds.
    Busy(u64),
    /// The server turned the request down with this code of its own.
    Refused {
        code: String,
        used_bytes: Option<u64>,
        limit_bytes: Option<u64>,
    },
    /// The file that came is not the one asked for.
    Damaged,
    Cancelled,
    /// Something on this device: the keychain, or a file that cannot be read or written.
    Here(String),
}

impl TeamError {
    /// The server's code, when it refused.
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } => Some(code),
            _ => None,
        }
    }
}

/// What a refusal of the server's means, as `CODE: words`.
pub fn explain(code: &str) -> &'static str {
    match code {
        "STORAGE_FULL" => {
            "STORAGE_FULL: The team's storage is full. Delete something and empty the Trash to make room."
        }
        "LAST_ADMIN" => {
            "LAST_ADMIN: You're the team's only admin. Make somebody else an admin first, or delete the team."
        }
        "TOO_MANY_TEAMS" => "TOO_MANY_TEAMS: You already made three teams, the most one account can make.",
        "TOO_MANY_INVITES" => "TOO_MANY_INVITES: Too many invitations today. Try again tomorrow.",
        "TOO_MANY_ITEMS" => "TOO_MANY_ITEMS: The team has as many items as it can. Delete some and empty the Trash.",
        "ALREADY_MEMBER" => "ALREADY_MEMBER: That person is already in the team.",
        "INVALID_EMAIL" => "INVALID_EMAIL: That isn't an email address. Check it and try again.",
        "MAIL_FAILED" => "MAIL_FAILED: The invitation couldn't be sent. Try again in a while.",
        "FILE_GONE" => "FILE_GONE: That version's file is no longer kept.",
        "FORBIDDEN" => "ADMIN_ONLY: Only an admin of the team can do that.",
        "BLOCKED" => "TEAM_BLOCKED: The team can't be used now. Write to support to find out why.",
        "FILES_UNAVAILABLE" => "FILES_UNAVAILABLE: The team's files can't be reached now. Nuzky tries again by itself.",
        "NOT_FOUND" => "TEAM_GONE: It's no longer there, or you're no longer in the team.",
        "NOT_IN_TRASH" => "NOT_IN_TRASH: Somebody took it out of the Trash again, so it stays.",
        "GONE" => "ITEM_GONE: An admin deleted it for good.",
        "TOO_LARGE" => "TEAM_TOO_LARGE: It's too long for a team to keep. Shorten it.",
        "HASH_MISMATCH" => "FILE_CHANGED: The file changed while it was sent. Add it again.",
        "NO_FILE" => "FILE_NOT_SENT: The file is no longer on this device. Add it again.",
        "INVALID_REQUEST" => "TEAM_INVALID: The team can't keep it as it is. Change it and try again.",
        _ => "TEAM_REFUSED: Your account couldn't do that. Try again in a while.",
    }
}

impl fmt::Display for TeamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignedOut => f.write_str("ACCOUNT_CHANGED: You signed out or into another account meanwhile."),
            Self::Offline(why) => {
                write!(f, "TEAM_OFFLINE: Nuzky can't reach your account. Check your internet connection. ({why})")
            }
            Self::Busy(_) => f.write_str("TEAM_BUSY: Too much at once. Try again in a minute."),
            Self::Refused { code, .. } => f.write_str(explain(code)),
            Self::Damaged => f.write_str("TEAM_FILE_DAMAGED: A file of the team did not arrive whole. Try again."),
            Self::Cancelled => f.write_str("CANCELLED: stopped"),
            Self::Here(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for TeamError {}

type Result<T> = std::result::Result<T, TeamError>;

fn unreachable(error: impl fmt::Display) -> TeamError {
    TeamError::Offline(error.to_string())
}

fn here(error: impl fmt::Display) -> TeamError {
    TeamError::Here(format!("{error:#}"))
}

/// A change of an item over the revision this device last had. `id` stays when it is sent again, so the account takes it
/// once.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Over<'a> {
    pub id: &'a str,
    pub revision: u64,
    pub changed_at: &'a str,
}

/// An item as this device wants it to be.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemChange<'a, K: Serialize> {
    #[serde(flatten)]
    pub over: Over<'a>,
    pub kind: K,
    pub name: &'a str,
    pub meta: &'a Value,
    pub sha256: Option<&'a str>,
}

fn agent(total: Option<Duration>) -> Agent {
    Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent(concat!("Nuzky/", env!("CARGO_PKG_VERSION")))
        .timeout_global(total)
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_send_body(Some(MAX_TRANSFER))
        .timeout_recv_response(Some(STORING))
        .timeout_recv_body(Some(MAX_TRANSFER))
        .build()
        .into()
}

fn refused(mut response: Response<Body>) -> TeamError {
    let status = response.status().as_u16();
    let after = response.headers().get("retry-after").and_then(|after| after.to_str().ok()?.parse().ok());
    let text = response.body_mut().with_config().limit(nuzky_oauth::MAX_BYTES).read_to_string().unwrap_or_default();
    let body: Value = serde_json::from_str(&text).unwrap_or_default();
    let code = body["code"].as_str().map(str::to_owned);
    match (status, code) {
        // An address counts as gone only when the account server itself says so.
        (400..500, Some(code)) if status != 429 && status != 401 => TeamError::Refused {
            code,
            used_bytes: body["usedBytes"].as_u64(),
            limit_bytes: body["limitBytes"].as_u64(),
        },
        (429, Some(code)) if code == "TOO_MANY_INVITES" => {
            TeamError::Refused { code, used_bytes: None, limit_bytes: None }
        }
        (429, _) => TeamError::Busy(after.unwrap_or(60)),
        (503, Some(code)) if code == "FILES_UNAVAILABLE" => {
            TeamError::Refused { code, used_bytes: None, limit_bytes: None }
        }
        (502, Some(code)) if code == "MAIL_FAILED" => TeamError::Refused { code, used_bytes: None, limit_bytes: None },
        _ => TeamError::Offline(format!("{WHO} answered {status}")),
    }
}

/// An answer in place of one that says no more than its status did.
fn nothing() -> Result<Response<Body>> {
    Response::builder().status(204).body(Body::builder().data("")).map_err(here)
}

fn parsed<T: DeserializeOwned>(mut response: Response<Body>) -> Result<T> {
    let text = response.body_mut().with_config().limit(MAX_LIST).read_to_string().map_err(unreachable)?;
    serde_json::from_str(&text).map_err(|error| unreachable(format!("{WHO} answered something else: {error}")))
}

/// The file being sent, counted as the connection takes it.
struct Sending {
    file: File,
    left: u64,
    moved: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Read for Sending {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        let most = into.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let read = self.file.read(&mut into[..most])?;
        if read == 0 && self.left > 0 {
            return Err(std::io::Error::other("the file got shorter"));
        }
        self.left -= read as u64;
        self.moved.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

/// Sets the flag when the transfer it belongs to ends in any way, so a thread left behind ends too.
struct Stops(Arc<AtomicBool>);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn hash_of(path: &Path) -> std::io::Result<String> {
    let (mut file, mut hash, mut chunk) = (File::open(path)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut chunk)? {
            0 => return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            read => hash.update(&chunk[..read]),
        }
    }
}

impl Account {
    /// Who is signed in, by the id that stays when the email changes; none when signed out.
    pub fn subject(&self) -> anyhow::Result<Option<String>> {
        let _lock = crate::lock(&self.dir)?;
        let Some(reg) = crate::Registration::load(&self.dir) else { return Ok(None) };
        let signed_in = self.vault.load::<crate::Tokens>(reg.entry())?.is_some();
        Ok(reg.subject.filter(|_| signed_in))
    }

    fn team_url(&self, path: &[&str]) -> String {
        let path: String = path.iter().map(|part| format!("/{}", nuzky_oauth::encode(part))).collect();
        format!("{}{path}", self.url(TEAMS))
    }

    /// Sends a request of the account `subject`, once more after renewing the sign-in when the server did not take it.
    fn ask(&self, subject: &str, mut send: impl FnMut(&str) -> Result<Response<Body>>) -> Result<Response<Body>> {
        for renew in [false, true] {
            let (signed_in, token) = self.access(renew).map_err(here)?.ok_or(TeamError::SignedOut)?;
            if signed_in != subject {
                return Err(TeamError::SignedOut);
            }
            let response = send(&format!("Bearer {token}"))?;
            match response.status().as_u16() {
                401 if !renew => {}
                200..300 => return Ok(response),
                _ => return Err(refused(response)),
            }
        }
        Err(unreachable(format!("{WHO} did not accept the sign-in")))
    }

    fn get<T: DeserializeOwned>(&self, subject: &str, url: &str) -> Result<T> {
        let http = agent(Some(LIST_TIMEOUT));
        parsed(self.ask(subject, |token| {
            http.get(url)
                .header("Authorization", token)
                .header("Accept", "application/json")
                .call()
                .map_err(unreachable)
        })?)
    }

    fn write(&self, subject: &str, method: &str, url: &str, body: Option<&Value>) -> Result<Response<Body>> {
        let http = agent(Some(ANSWER_TIMEOUT));
        let body = body.map(Value::to_string).unwrap_or_default();
        self.ask(subject, |token| {
            let mut request = ureq::http::Request::builder()
                .method(method)
                .uri(url)
                .header("Authorization", token)
                .header("Accept", "application/json");
            if !body.is_empty() {
                request = request.header("Content-Type", "application/json");
            }
            http.run(request.body(body.clone()).map_err(here)?).map_err(unreachable)
        })
    }

    /// The teams of the account, `{"teams", "maxTeams"}`.
    pub fn teams<T: DeserializeOwned>(&self, subject: &str) -> Result<T> {
        self.get(subject, &self.team_url(&[]))
    }

    pub fn create_team<T: DeserializeOwned>(&self, subject: &str, name: &str) -> Result<T> {
        parsed(self.write(subject, "POST", &self.team_url(&[]), Some(&json!({ "name": name })))?)
    }

    /// A team with its members and, for its admins, the invitations that wait.
    pub fn team<T: DeserializeOwned>(&self, subject: &str, team: &str) -> Result<T> {
        self.get(subject, &self.team_url(&[team]))
    }

    pub fn rename_team(&self, subject: &str, team: &str, name: &str) -> Result<()> {
        self.write(subject, "PUT", &self.team_url(&[team]), Some(&json!({ "name": name }))).map(drop)
    }

    /// Deletes the team with everything in it, for everyone.
    pub fn delete_team(&self, subject: &str, team: &str) -> Result<()> {
        self.write(subject, "DELETE", &self.team_url(&[team]), None).map(drop)
    }

    pub fn set_team_role(&self, subject: &str, team: &str, member: &str, role: impl Serialize) -> Result<()> {
        let url = self.team_url(&[team, "members", member]);
        self.write(subject, "PUT", &url, Some(&json!({ "role": role }))).map(drop)
    }

    /// Takes a member out of the team; with the account's own id it leaves.
    pub fn remove_team_member(&self, subject: &str, team: &str, member: &str) -> Result<()> {
        self.write(subject, "DELETE", &self.team_url(&[team, "members", member]), None).map(drop)
    }

    /// Emails an invitation; the same address again gets a new one in place of the old.
    pub fn invite_to_team(&self, subject: &str, team: &str, email: &str) -> Result<()> {
        self.write(subject, "POST", &self.team_url(&[team, "invites"]), Some(&json!({ "email": email }))).map(drop)
    }

    pub fn withdraw_team_invite(&self, subject: &str, team: &str, invite: &str) -> Result<()> {
        self.write(subject, "DELETE", &self.team_url(&[team, "invites", invite]), None).map(drop)
    }

    /// What changed in the team's library after the change `since`: `{"seq", "reset", "items", "gone"}`.
    pub fn team_items<T: DeserializeOwned>(&self, subject: &str, team: &str, since: u64) -> Result<T> {
        let since = since.to_string();
        self.get(subject, &nuzky_oauth::with_query(&self.team_url(&[team, "items"]), &[("since", &since)]))
    }

    /// Writes an item: `{"item", "made"}`, the item as it is now and the revision the change made, which is null when
    /// a later change of somebody else's stays.
    pub fn put_team_item<T: DeserializeOwned>(
        &self,
        subject: &str,
        team: &str,
        item: &str,
        change: &ItemChange<impl Serialize>,
    ) -> Result<T> {
        let change = serde_json::to_value(change).map_err(here)?;
        parsed(self.write(subject, "PUT", &self.team_url(&[team, "items", item]), Some(&change))?)
    }

    /// Deletes an item in the trash with its history for good, which only an admin may.
    pub fn purge_team_item(&self, subject: &str, team: &str, item: &str) -> Result<()> {
        let url = nuzky_oauth::with_query(&self.team_url(&[team, "items", item]), &[("forever", "1")]);
        self.write(subject, "DELETE", &url, None).map(drop)
    }

    /// Puts an item into the team's trash: `{"item"}`.
    pub fn trash_team_item<T: DeserializeOwned>(&self, subject: &str, team: &str, item: &str, over: Over) -> Result<T> {
        let revision = over.revision.to_string();
        let over = [("id", over.id), ("revision", &revision), ("changedAt", over.changed_at)];
        let url = nuzky_oauth::with_query(&self.team_url(&[team, "items", item]), &over);
        parsed(self.write(subject, "DELETE", &url, None)?)
    }

    /// Takes an item back out of the trash: `{"item"}`.
    pub fn restore_team_item<T: DeserializeOwned>(
        &self,
        subject: &str,
        team: &str,
        item: &str,
        over: Over,
    ) -> Result<T> {
        let url = self.team_url(&[team, "items", item, "restore"]);
        let over = serde_json::to_value(over).map_err(here)?;
        parsed(self.write(subject, "POST", &url, Some(&over))?)
    }

    pub fn empty_team_trash(&self, subject: &str, team: &str) -> Result<()> {
        self.write(subject, "DELETE", &self.team_url(&[team, "trash"]), None).map(drop)
    }

    /// The versions of an item, newest first: `{"revisions"}`.
    pub fn team_item_history<T: DeserializeOwned>(&self, subject: &str, team: &str, item: &str) -> Result<T> {
        self.get(subject, &self.team_url(&[team, "items", item, "history"]))
    }

    /// Makes an earlier version the newest one: `{"item"}`.
    pub fn revert_team_item<T: DeserializeOwned>(
        &self,
        subject: &str,
        team: &str,
        item: &str,
        revision: u64,
    ) -> Result<T> {
        let url = self.team_url(&[team, "items", item, "revert"]);
        parsed(self.write(subject, "POST", &url, Some(&json!({ "revision": revision })))?)
    }

    /// Tells Nuzky's author of a team or an item of it that should not be there.
    pub fn report_team(&self, subject: &str, team: &str, item: Option<&str>, reason: &str) -> Result<()> {
        let mut report = json!({ "reason": reason });
        if let Some(item) = item {
            report["itemId"] = item.into();
        }
        self.write(subject, "POST", &self.team_url(&[team, "reports"]), Some(&report)).map(drop)
    }

    /// Whether the team has the file with this SHA-256.
    pub fn has_team_file(&self, subject: &str, team: &str, sha256: &str) -> Result<bool> {
        let http = agent(Some(ANSWER_TIMEOUT));
        let url = self.team_url(&[team, "files", sha256]);
        let mut there = true;
        self.ask(subject, |token| {
            let response = http.head(&url).header("Authorization", token).call().map_err(unreachable)?;
            match response.status().as_u16() {
                404 => {
                    there = false;
                    nothing()
                }
                // An answer to HEAD has no body to say that the server has no files.
                503 => {
                    Err(TeamError::Refused { code: "FILES_UNAVAILABLE".into(), used_bytes: None, limit_bytes: None })
                }
                _ => Ok(response),
            }
        })?;
        Ok(there)
    }

    /// Sends the file at `path`, whose SHA-256 is `sha256`, to the team. Nothing of it counts until all of it is there.
    /// `cancelled` is asked several times a second.
    pub fn upload_team_file(
        &self,
        subject: &str,
        team: &str,
        sha256: &str,
        path: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        let url = self.team_url(&[team, "files", sha256]);
        let size = std::fs::metadata(path).map_err(here)?.len();
        self.ask(subject, |token| {
            let (moved, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
            let _stops = Stops(stop.clone());
            let file = File::open(path).map_err(here)?;
            let body = Sending { file, left: size, moved: moved.clone(), stop };
            let request = agent(None)
                .put(&url)
                .header("Authorization", token)
                .header("Accept", "application/json")
                .header("Content-Type", "application/octet-stream")
                .header("Content-Length", size.to_string());
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("team-upload".into())
                .spawn(move || tx.send(request.send(SendBody::from_owned_reader(body))).ok())
                .map_err(here)?;
            let (mut seen, mut since) = (0, Instant::now());
            loop {
                match rx.recv_timeout(POLL) {
                    Ok(answer) => return answer.map_err(unreachable),
                    Err(RecvTimeoutError::Disconnected) => return Err(unreachable("the upload stopped")),
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if cancelled() {
                    return Err(TeamError::Cancelled);
                }
                let now = moved.load(Ordering::Relaxed);
                if now != seen {
                    (seen, since) = (now, Instant::now());
                }
                if since.elapsed() > if seen == size { STORING } else { STALL } {
                    return Err(unreachable("the upload stopped"));
                }
            }
        })
        .map(drop)
    }

    /// Brings a file of the team into `part`, going on after what is in it already, and checks its SHA-256. A file that
    /// came out as another one is removed. `cancelled` is asked several times a second.
    pub fn download_team_file(
        &self,
        subject: &str,
        team: &str,
        sha256: &str,
        part: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        let url = self.team_url(&[team, "files", sha256]);
        let http = agent(None);
        let have = std::fs::metadata(part).map_or(0, |meta| meta.len());
        let response = self.ask(subject, |token| {
            let mut request = http.get(&url).header("Authorization", token).header("Accept-Encoding", "identity");
            if have > 0 {
                request = request.header("Range", format!("bytes={have}-"));
            }
            let response = request.call().map_err(unreachable)?;
            if response.status().as_u16() != 416 {
                return Ok(response);
            }
            // All of it is there already, or what is there belongs to nothing: its hash below says which.
            nothing()
        })?;
        let status = response.status().as_u16();
        if status != 204 {
            let from = response
                .headers()
                .get("content-range")
                .and_then(|range| range.to_str().ok()?.strip_prefix("bytes ")?.split('-').next()?.parse::<u64>().ok());
            let goes_on = status == 206 && from == Some(have);
            if status == 206 && !goes_on {
                std::fs::remove_file(part).ok();
                return Err(TeamError::Damaged);
            }
            let mut options = OpenOptions::new();
            options.create(true).write(true).truncate(!goes_on).append(goes_on);
            receive(response, options.open(part).map_err(here)?, cancelled)?;
        }
        if hash_of(part).map_err(here)? != sha256 {
            std::fs::remove_file(part).ok();
            return Err(TeamError::Damaged);
        }
        Ok(())
    }
}

/// Writes what comes to `file`. The connection is read on a thread of its own, so one that went silent is noticed.
fn receive(response: Response<Body>, mut file: File, cancelled: &dyn Fn() -> bool) -> Result<()> {
    let mut reader = response.into_body().into_reader();
    let (tx, rx) = mpsc::sync_channel::<std::io::Result<Vec<u8>>>(8);
    std::thread::Builder::new()
        .name("team-download".into())
        .spawn(move || {
            loop {
                let mut chunk = vec![0; CHUNK];
                let read = reader.read(&mut chunk).map(|read| {
                    chunk.truncate(read);
                    chunk
                });
                let last = !matches!(&read, Ok(chunk) if !chunk.is_empty());
                if tx.send(read).is_err() || last {
                    return;
                }
            }
        })
        .map_err(here)?;
    let mut heard = Instant::now();
    loop {
        if cancelled() {
            return Err(TeamError::Cancelled);
        }
        match rx.recv_timeout(POLL) {
            Ok(Ok(chunk)) if chunk.is_empty() => return file.sync_all().map_err(here),
            Ok(Ok(chunk)) => {
                file.write_all(&chunk).map_err(here)?;
                heard = Instant::now();
            }
            Ok(Err(error)) => return Err(unreachable(error)),
            Err(RecvTimeoutError::Timeout) if heard.elapsed() < STALL => {}
            Err(_) => return Err(unreachable("the download stopped")),
        }
    }
}
