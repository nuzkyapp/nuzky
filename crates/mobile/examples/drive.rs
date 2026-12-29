//! Drives the phone's engine on a computer, without a simulator: each line of standard input is a method and its JSON
//! arguments, as the app sends them, and each answer is printed as a line of JSON.
//!
//!     cargo run -p nuzky-mobile --example drive -- <data folder> <cache folder> [--events] <<'CALLS'
//!     create {"media":["/path/to/talk.mp4"],"format":"original"}
//!     captions {"model":"small","preset":"karaoke","maxWords":2,"look":null}
//!     snapshot
//!     CALLS
//!
//! A call that starts a job is answered when the job ends, with its result. `$epoch` in the arguments stands for the
//! open project's session. After `& ` a call is answered with the job's id at once, and `$job` stands for it, so another
//! line can `cancel` it. What the engine tells the app besides jobs and the preview, such as the address of a sign-in
//! page, goes to standard error.
//!
//! With `--events` it also prints what the AI sheet hears: the AI's answer, its questions about models, what its runs
//! changed and what it exported. `wait {"id":"ai:<turn>"}` waits until the AI answered a message, `sleep {"ms":500}`
//! waits that long, `$question` stands for the last question's id and `$run` for the last run's. A debug build asks a
//! test server on 127.0.0.1 instead of Anthropic or OpenRouter with `NUZKY_ANTHROPIC_API` or `NUZKY_OPENROUTER_API`, and
//! keeps the keys in files beside `NUZKY_TEST_KEYCHAIN` rather than in the keychain.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char};
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use nuzky_mobile::{nz_call, nz_free, nz_listen};
use serde_json::{Value, json};

static ENDED: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
static QUESTION: Mutex<String> = Mutex::new(String::new());
static RUN: Mutex<String> = Mutex::new(String::new());
static EVENTS: AtomicBool = AtomicBool::new(false);

extern "C" fn heard(kind: *const c_char, json: *const c_char, _: *const u8, _: usize) {
    let text = |ptr: *const c_char| unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    let kind = text(kind);
    if matches!(kind.as_str(), "agent" | "modelQuestion" | "runSummary" | "agentExport") {
        let value: Value = serde_json::from_str(&text(json)).unwrap_or(Value::Null);
        for (id, last) in [(&value["question"]["id"], &QUESTION), (&value["runId"], &RUN)] {
            if let Some(id) = id.as_str() {
                id.clone_into(&mut last.lock().unwrap());
            }
        }
        if EVENTS.load(Ordering::Relaxed) {
            println!("  {kind} {value}");
        }
    }
    if kind != "job" {
        if !["frame", "transport"].contains(&kind.as_str()) {
            eprintln!("{kind} {}", text(json));
        }
        return;
    }
    let job: Value = serde_json::from_str(&text(json)).unwrap_or(Value::Null);
    if EVENTS.load(Ordering::Relaxed) && job["kind"] == "ai" {
        println!("  job {job}");
    }
    if let (Some(true), Some(id)) = (job["done"].as_bool(), job["id"].as_str()) {
        ENDED.lock().unwrap().get_or_insert_default().insert(id.to_owned(), job.clone());
        CHANGED.notify_all();
    }
}

fn call(method: &str, args: &Value) -> Value {
    let (method, args) = (CString::new(method).unwrap(), CString::new(args.to_string()).unwrap());
    unsafe {
        let answer = nz_call(method.as_ptr(), args.as_ptr());
        let value = serde_json::from_str(&CStr::from_ptr(answer).to_string_lossy()).unwrap_or(Value::Null);
        nz_free(answer);
        value
    }
}

/// `export:3f2a…`, unlike a path or a text that has a colon in it.
fn job_id(text: &str) -> bool {
    text.contains(':') && !text.contains(|c: char| c.is_whitespace() || c == '/')
}

/// The last state of the job `answer` names, once it ends; anything else as it is.
fn finished(answer: Value) -> Value {
    match answer["ok"].as_str().filter(|id| job_id(id)) {
        Some(id) => ended(id.to_owned()),
        None => answer,
    }
}

fn ended(id: String) -> Value {
    let ended = ENDED.lock().unwrap();
    let (mut ended, _) = CHANGED
        .wait_timeout_while(ended, Duration::from_secs(1800), |jobs| {
            !jobs.as_ref().is_some_and(|jobs| jobs.contains_key(&id))
        })
        .unwrap();
    ended.as_mut().and_then(|jobs| jobs.remove(&id)).unwrap_or(json!({ "error": "the job did not end in 30 minutes" }))
}

fn main() {
    EVENTS.store(std::env::args().any(|arg| arg == "--events"), Ordering::Relaxed);
    let mut folders = std::env::args().skip(1).filter(|arg| arg != "--events");
    let (Some(data), Some(cache)) = (folders.next(), folders.next()) else {
        eprintln!("usage: drive <data folder> <cache folder> [--events] < calls");
        std::process::exit(2);
    };
    nz_listen(heard);
    println!(
        "{}",
        call("setup", &json!({ "dataDir": data, "cacheDir": cache, "phone": std::env::var("NUZKY_TEST_PHONE").ok() }))
    );
    let mut job = String::new();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let (goes_on, line) = line.strip_prefix("& ").map_or((false, line), |line| (true, line));
        let (method, args) = line.split_once(' ').unwrap_or((line, "{}"));
        let epoch = if args.contains("$epoch") {
            call("snapshot", &json!({}))["ok"]["sessionEpoch"].clone()
        } else {
            Value::Null
        };
        let args = args
            .replace("$epoch", epoch.as_str().unwrap_or_default())
            .replace("$job", &job)
            .replace("$question", &QUESTION.lock().unwrap())
            .replace("$run", &RUN.lock().unwrap());
        let args: Value = serde_json::from_str(&args).unwrap_or_else(|e| panic!("{method}: {e}"));
        let answer = match method {
            "wait" => ended(args["id"].as_str().unwrap_or_default().to_owned()),
            "sleep" => {
                std::thread::sleep(Duration::from_millis(args["ms"].as_u64().unwrap_or_default()));
                Value::Null
            }
            _ if goes_on => {
                let answer = call(method, &args);
                answer["ok"].as_str().unwrap_or_default().clone_into(&mut job);
                answer
            }
            _ => finished(call(method, &args)),
        };
        println!("{method} {answer}");
    }
}
