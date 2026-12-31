//! The optional Nuzky account on the phone, and what the person sends its author: signing in, syncing and its history
//! (`nuzky_core::account`, `nuzky_core::sync`), Help improve Nuzky, and the reports of a crash and of an AI answer
//! (`nuzky_core::telemetry`). The shell gets who is signed in, never a token. What reaches the network is a job, as the
//! engine answers one call at a time.

use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Result, ensure};
use nuzky_account::{Provider, Status};
use nuzky_core::account::account;
use nuzky_core::style::Changed;
use nuzky_core::sync::{self, SyncStatus};
use nuzky_core::{style, telemetry};
use serde_json::{Value, json};

use crate::args::{Area, Args};
use crate::{App, emit, home, jobs};

pub const AREA: Area = Area { free, app, project: |_, _, _, _| None };

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Before anything logs, as an error at start counts.
pub fn init(phone: &str) {
    nuzky_core::account::on_phone(phone);
    telemetry::init(VERSION.into());
}

/// Syncs, follows the style's changes and sends what the person allowed, from now on while Nuzky is in front.
pub fn start() {
    style::watch(|changed| match changed {
        Changed::Style => emit("styleChanged", &Value::Null, &[]),
        Changed::TeamStyle => emit("teamStyleChanged", &Value::Null, &[]),
        Changed::CutLevel => {}
    });
    sync::start(Shell, account);
    crate::teams::start();
    telemetry::start(home::computer);
}

/// The user left Nuzky or came back.
pub fn in_front(on: bool) {
    nuzky_core::rest::rest(!on);
    if on {
        sync::came_to_front();
        nuzky_core::team_sync::came_to_front();
        if let Some(nearby) = nuzky_core::nearby::nearby() {
            nearby.back();
        }
    } else {
        telemetry::quit();
    }
}

struct Shell;

impl sync::Window for Shell {
    fn status_changed(&self, status: &SyncStatus) {
        emit("sync", &json!(status), &[]);
    }

    fn captions_changed(&self) {
        emit("captionStyles", &Value::Null, &[]);
    }
}

fn free(method: &str, args: &Args) -> Option<Result<Value>> {
    Some(match method {
        "accountStatus" => {
            let renew = args.flag("renew");
            job(move || Ok(json!(nuzky_core::account::status(renew)?)))
        }
        "accountSignIn" => args.read("provider").and_then(|provider| sign_in(provider, args.flag("anotherAccount"))),
        "accountOptions" => job(|| Ok(json!(account().options()?))),
        "accountReadCode" => args.text("code").and_then(|code| job(move || Ok(json!(account().read_code(&code)?)))),
        "accountSignInWithCode" => args.text("code").and_then(|code| {
            job(move || {
                let status = nuzky_core::account::sign_in_with_code(&code)?;
                Ok(json!(status))
            })
        }),
        "accountPage" => page(args.maybe_text("part").unwrap_or_default().to_owned()),
        "accountSignOut" => job(|| Ok(json!(nuzky_core::account::sign_out()?))),
        "syncStatus" => Ok(json!(sync::status())),
        "syncNow" => {
            sync::nudge();
            Ok(Value::Null)
        }
        "syncHistory" => args.text("kind").and_then(|kind| job(move || Ok(json!(sync::history(&kind)?)))),
        "syncRevision" => with_revision(args, |kind, revision, _| Ok(json!(sync::revision(&kind, revision)?))),
        "syncRestore" => with_revision(args, |kind, revision, seen| {
            log::info!(target: "action", "restore a synced version");
            Ok(json!(sync::restore(&kind, revision, &seen, || sync::Window::captions_changed(&Shell))?))
        }),
        "syncUndoRestore" => args.read::<u64>("number").and_then(|number| {
            job(move || {
                sync::undo_restore(number, || sync::Window::captions_changed(&Shell))?;
                Ok(Value::Null)
            })
        }),
        "telemetryStatus" => Ok(json!(telemetry::status())),
        "setTelemetry" => telemetry::set(args.flag("problems"), args.flag("conversations")).map(|status| json!(status)),
        "telemetryNotNow" => telemetry::not_now().map(|()| json!(telemetry::status())),
        "deleteTelemetry" => job(|| Ok(json!(telemetry::delete()?))),
        "telemetrySent" => job(sent),
        "reportAnswer" => args.text("text").and_then(|text| {
            let (reason, model) = (args.text("reason")?, args.maybe_text("model").unwrap_or("unknown").to_owned());
            job(move || report_answer(&text, &reason, &model))
        }),
        _ => return None,
    })
}

fn app(method: &str, _: &Args, app: &mut App) -> Option<Result<Value>> {
    Some(match method {
        "sendCrashReport" => {
            let (host, cache) = (app.open.as_ref().map(|open| open.host.clone()), app.cache.clone());
            job(move || {
                telemetry::send_report(&home::report(host.as_deref(), &cache).full, "")?;
                Ok(Value::Null)
            })
        }
        _ => return None,
    })
}

/// Work that may wait for the network or for a renewal of the sign-in on another thread. The app's calls run one after
/// another, so in a call of its own playing, seeking and edits would wait for it too.
pub fn job(work: impl FnOnce() -> Result<Value> + Send + 'static) -> Result<Value> {
    jobs::spawn("account", move |_, _| work())
}

fn with_revision(args: &Args, work: fn(String, u64, String) -> Result<Value>) -> Result<Value> {
    let (kind, revision) = (args.text("kind")?, args.read("revision")?);
    let seen = args.maybe_text("seen").unwrap_or_default().to_owned();
    job(move || work(kind, revision, seen))
}

/// Signs in as a job on the page the shell shows for `signIn` and closes on `signInDone`, as ChatGPT's does.
fn sign_in(provider: Provider, another_account: bool) -> Result<Value> {
    jobs::spawn("signIn", move |cancel, _| {
        let status = shown("Nuzky account", |show| account().sign_in(provider, another_account, cancel, show))?;
        if matches!(status, Status::SignedIn { .. }) {
            nuzky_core::account::signed_in();
        }
        Ok(json!(status))
    })
}

/// How long the account's page may stay open.
const PAGE_OPEN: Duration = Duration::from_secs(30 * 60);
const LOOK_EVERY: Duration = Duration::from_millis(200);

/// Shows the account's page, where the user changes the password or deletes the account, as a job that ends when they
/// close it; `part` is the section it opens at, as `#delete`. Then the server says whether the account is still there, and
/// the address of one that is not is forgotten.
fn page(part: String) -> Result<Value> {
    jobs::spawn("signIn", move |cancel, _| {
        let account = account();
        shown("", |show| {
            show(&(account.manage_url() + &part))?;
            let opened = std::time::Instant::now();
            while !cancel.load(Ordering::Relaxed) && opened.elapsed() < PAGE_OPEN {
                std::thread::sleep(LOOK_EVERY);
            }
            Ok(())
        })?;
        let documents = account.documents(&[]).inspect_err(|error| {
            log::warn!("looking for the Nuzky account after its page closed: {error:#}");
        });
        sync::nudge();
        // The server knows the sign-in no more, as after deleting the account on the page.
        let status = if matches!(documents, Ok(None)) { account.forget()? } else { account.status(false)? };
        nuzky_core::team_sync::account_changed(&account);
        Ok(json!(status))
    })
}

/// Runs `work` with what shows an address in the app's sign-in page, and closes the page after it. Android keeps Nuzky
/// running behind the page to hear the answer, in a notification that says `name`; without one nothing is awaited.
fn shown<T>(name: &str, work: impl FnOnce(&dyn Fn(&str) -> Result<()>) -> Result<T>) -> Result<T> {
    let result = work(&|url| {
        emit("signIn", &json!({ "url": url, "name": name }), &[]);
        Ok(())
    });
    emit("signInDone", &Value::Null, &[]);
    result
}

/// The newest batches sent, as they went, the last one first.
fn sent() -> Result<Value> {
    let mut files: Vec<_> = std::fs::read_dir(telemetry::sent_dir()?).into_iter().flatten().flatten().collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.file_name()));
    let read = |file: &std::fs::DirEntry| serde_json::from_slice::<Value>(&std::fs::read(file.path()).ok()?).ok();
    Ok(files.iter().filter_map(read).collect())
}

/// The most of an answer a report takes, as `send_report` cuts what it says.
const ANSWER_CHARS: usize = 4000;

/// Sends the part of an AI answer the person left in the report, exactly as they saw it.
fn report_answer(text: &str, reason: &str, model: &str) -> Result<Value> {
    ensure!(!text.trim().is_empty(), "Leave the part of the answer you want to report.");
    ensure!(text.chars().count() <= ANSWER_CHARS, "Shorten the answer to {ANSWER_CHARS} characters to send it.");
    telemetry::send_report(&format!("Report of an AI answer\nWhy: {reason}\nModel: {model}"), text)?;
    Ok(Value::Null)
}
