//! Runs the spike's measurements on this computer, through the same calls the phone app makes:
//! `bench <data dir> <cache dir> <video> <speech file> <result.json> [models…]`.

use std::ffi::{CStr, CString, c_char};
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

use serde_json::{Value, json};

static DONE: Mutex<Option<Sender<Value>>> = Mutex::new(None);

extern "C" fn listen(kind: *const c_char, json: *const c_char, _: *const u8, _: usize) {
    let kind = unsafe { CStr::from_ptr(kind) }.to_string_lossy();
    if kind != "job" {
        return;
    }
    let value: Value = serde_json::from_str(&unsafe { CStr::from_ptr(json) }.to_string_lossy()).unwrap_or_default();
    if value["kind"] != "bench" {
        return;
    }
    if value["done"] == true {
        DONE.lock().unwrap().as_ref().map(|tx| tx.send(value.clone()));
    } else {
        eprintln!(
            "{:>5.1}% {}",
            value["progress"].as_f64().unwrap_or(0.0) * 100.0,
            value["phase"].as_str().unwrap_or("")
        );
    }
}

fn call(method: &str, args: Value) -> Value {
    let (method, args) = (CString::new(method).unwrap(), CString::new(args.to_string()).unwrap());
    let answer = unsafe { nuzky_mobile::nz_call(method.as_ptr(), args.as_ptr()) };
    let value = serde_json::from_str(&unsafe { CStr::from_ptr(answer) }.to_string_lossy()).unwrap();
    unsafe { nuzky_mobile::nz_free(answer) };
    value
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [data, cache, video, speech, out, models @ ..] = args.as_slice() else {
        eprintln!("bench <data dir> <cache dir> <video> <speech file> <result.json> [models…]");
        std::process::exit(2);
    };
    let (tx, rx) = channel();
    *DONE.lock().unwrap() = Some(tx);
    nuzky_mobile::nz_listen(listen);
    println!("{}", call("setup", json!({ "dataDir": data, "cacheDir": cache })));
    let mut plan = json!({ "video": video, "speech": speech, "out": out });
    if !models.is_empty() {
        plan["models"] = json!(models);
    }
    println!("{}", call("bench", plan));
    let end = rx.recv().unwrap();
    println!("{}", serde_json::to_string_pretty(&end).unwrap());
}
