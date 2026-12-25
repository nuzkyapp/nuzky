//! Builds and exercises the actual CLI executable over stdio.
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use nuzky_engine::{Project, edit::new_id};
use serde_json::{Value, json};

const LONGER_THAN_THE_MAP_IS_WAITED_FOR: Duration = Duration::from_secs(60);

struct Client {
    init: Value,
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
    dir: PathBuf,
    seq: u64,
}

impl Client {
    fn new(write: bool) -> Self {
        Self::with_checkpoint(write, None)
    }
    fn with_checkpoint(write: bool, checkpoint: Option<Project>) -> Self {
        Self::start(write, checkpoint, None)
    }
    /// `style` is this client's own data directory with that EDIT.md, or `Some(None)` for none at all.
    fn with_style(style: Option<&str>) -> Self {
        Self::start(false, None, Some(style))
    }
    fn start(write: bool, checkpoint: Option<Project>, style: Option<Option<&str>>) -> Self {
        let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.nuzky");
        std::fs::write(&path, serde_json::to_vec(&Project::new("Original")).unwrap()).unwrap();
        if let Some(project) = checkpoint {
            std::fs::write(
                dir.join("project.nuzky.checkpoint.json"),
                serde_json::to_vec(&json!({"project": project})).unwrap(),
            )
            .unwrap();
        }
        Self::spawn(dir, write, style)
    }
    /// An agent started again on the same project once this one quit.
    fn restart(mut self, write: bool) -> Self {
        self.finish();
        let dir = std::mem::take(&mut self.dir);
        drop(self);
        Self::spawn(dir, write, None)
    }
    fn spawn(dir: PathBuf, write: bool, style: Option<Option<&str>>) -> Self {
        let project = dir.join("project.nuzky");
        Self::spawn_at(dir, &project, write, style)
    }
    /// An agent on another project of the same folder, sharing the cache and data directory.
    fn spawn_at(dir: PathBuf, project: &std::path::Path, write: bool, style: Option<Option<&str>>) -> Self {
        Self::spawn_at_env(dir, project, write, style, &[])
    }
    fn spawn_at_env(
        dir: PathBuf,
        project: &std::path::Path,
        write: bool,
        style: Option<Option<&str>>,
        env: &[(&str, &std::path::Path)],
    ) -> Self {
        Self::spawn_binary(env!("CARGO_BIN_EXE_nuzky").as_ref(), dir, project, write, style, env)
    }
    fn spawn_binary(
        binary: &std::path::Path,
        dir: PathBuf,
        project: &std::path::Path,
        write: bool,
        style: Option<Option<&str>>,
        env: &[(&str, &std::path::Path)],
    ) -> Self {
        let mut command = Command::new(binary);
        command.envs(env.iter().copied());
        command.arg("mcp").arg("--project").arg(project).arg("--cache").arg(dir.join("cache"));
        if write {
            command.arg("--allow-write");
        }
        if let Some(style) = style {
            let data = dir.join("data/nuzky");
            std::fs::create_dir_all(&data).unwrap();
            if let Some(text) = style {
                std::fs::write(data.join("EDIT.md"), text).unwrap();
            }
            command.env("NUZKY_DATA_DIR", data);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("Build nuzky-cli first");
        let input = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (tx, output) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let line = line.unwrap();
                let value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("Non-JSON on MCP stdout: {line}"));
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        let mut client = Self { init: Value::Null, child, input, output, dir, seq: 0 };
        let init = client.rpc("initialize", json!({"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"integration-test","version":"1"}}));
        assert_eq!(init["result"]["serverInfo"]["name"], "nuzky");
        client.init = init;
        client.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        client
    }
    fn send(&mut self, value: Value) {
        writeln!(self.input.as_mut().unwrap(), "{value}").unwrap();
        self.input.as_mut().unwrap().flush().unwrap();
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.seq += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.seq,"method":method,"params":params}));
        loop {
            let value = self.output.recv_timeout(LONGER_THAN_THE_MAP_IS_WAITED_FOR).expect("MCP response timed out");
            if value["id"] == self.seq {
                return value;
            }
        }
    }
    fn call(&mut self, tool: &str, args: Value) -> Value {
        let result = self.rpc("tools/call", json!({"name":tool,"arguments":args}));
        assert!(result.get("error").is_none(), "{result}");
        assert_ne!(result["result"]["isError"], true, "{result}");
        crate::named(tool, result["result"]["structuredContent"].clone())
    }
    /// The message of a call that must fail.
    fn error(&mut self, tool: &str, args: Value) -> String {
        let result = self.rpc("tools/call", json!({"name":tool,"arguments":args}));
        assert_eq!(result["result"]["isError"], true, "{result}");
        result["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    }
    fn finish(&mut self) {
        self.input.take();
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(std::time::Instant::now() < deadline, "MCP did not exit on EOF");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const BUILT_IN_SONGS: [&str; 5] =
    ["nuzky:dancing", "nuzky:into-the-mist", "nuzky:walking-away", "nuzky:bouncing", "nuzky:dangerous-voyage"];

/// The built-in sound effects and songs need no network: listing finds each under its kind, and add_sound places
/// one at the time asked as an edit of the run, with its credit saved in the project and its file in Nuzky's library.
#[test]
fn built_in_sounds_are_listed_and_added_with_their_credit() {
    let mut c = Client::start(true, None, Some(None));
    let listed = c.call("search_sounds", json!({"query": "", "kind": "effect"}));
    let sounds = listed["sounds"].as_array().unwrap();
    assert!(sounds.len() >= 40, "{listed}");
    assert!(sounds.iter().all(|s| s["license"] == "cc0" && s["provider"] == "Built in" && s["kind"] == "effect"));
    assert!(sounds.iter().any(|s| s["id"] == "nuzky:whoosh" && s["category"] == "Whoosh"));
    // The built-in songs are music only, and an empty query sends nothing anywhere.
    let music = c.call("search_sounds", json!({"query": " ", "kind": "music"}));
    let songs = music["sounds"].as_array().unwrap();
    assert!(songs.iter().all(|s| s["kind"] == "music" && s["license"] == "cc0"), "{music}");
    assert_eq!(songs.iter().map(|s| s["id"].as_str().unwrap()).collect::<Vec<_>>(), BUILT_IN_SONGS);

    let run = c.call("begin_run", json!({"label": "Add a whoosh"}))["run_id"].clone();
    let added = c.call("add_sound", json!({"run_id": run, "id": "nuzky:whoosh", "at_us": 1_500_000}));
    assert_eq!(added["start_us"], 1_500_000, "{added}");
    assert_eq!(added["needs_credit"], false);
    assert_eq!(added["credit"]["source"], "nuzky");
    // The same sound again is another clip of the same asset.
    let again = c.call("add_sound", json!({"run_id": run, "id": "nuzky:whoosh", "at_us": 4_000_000}));
    assert_eq!(again["asset_id"], added["asset_id"]);
    assert_ne!(again["clip_id"], added["clip_id"]);
    assert!(
        c.error("add_sound", json!({"run_id": run, "id": "https://example.org/x.mp3", "at_us": 0}))
            .contains("SOUND_UNKNOWN")
    );
    let song = c.call("add_sound", json!({"run_id": run, "id": "nuzky:dancing", "at_us": 0}));
    assert_eq!((&song["needs_credit"], &song["credit"]["license"]), (&json!(false), &json!("cc0")), "{song}");
    c.call("end_run", json!({"run_id": run, "action": "keep"}));

    let disk: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    let assets = disk["assets"].as_array().unwrap();
    let titles: Vec<_> = assets.iter().map(|a| (&a["credit"]["title"], &a["credit"]["license"])).collect();
    assert_eq!(titles, [(&json!("Whoosh"), &json!("cc0")), (&json!("Dancing"), &json!("cc0"))]);
    for asset in assets {
        let file = PathBuf::from(asset["path"].as_str().unwrap());
        // The temporary folder is a link on macOS (/var to /private/var); the sound is in its real path.
        assert!(
            file.starts_with(dunce::canonicalize(&c.dir).unwrap().join("data/nuzky/sounds")) && file.is_file(),
            "{file:?}"
        );
    }
    let mut starts: Vec<_> = disk["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|t| t["clips"].as_array().unwrap())
        .map(|c| c["startUs"].as_i64().unwrap())
        .collect();
    starts.sort();
    assert_eq!(starts, [0, 1_500_000, 4_000_000]);
}

#[test]
fn stickers_are_added_by_emoji_and_name_as_one_asset() {
    let mut c = Client::start(true, None, Some(None));
    let listed = c.rpc("tools/list", json!({}));
    let tool = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "add_sticker").unwrap();
    let description = tool["description"].as_str().unwrap();
    for item in &nuzky_mcp::stickers::catalog().groups[0].items {
        assert!(description.contains(&item.key), "{description}");
    }
    assert!(description.contains("single emoji"));
    let run = c.call("begin_run", json!({"label": "Add stickers"}))["run_id"].clone();
    let args = json!({"run_id": run, "sticker": "🔥", "at_us": 1_500_000, "request_id": "fire"});
    let added = c.call("add_sticker", args.clone());
    assert_eq!(added["start_us"], 1_500_000);
    assert_eq!(added["duration_us"], 3_000_000);
    assert_eq!(added["sticker"], json!({"key":"1f525", "emoji":"🔥", "name":"fire"}));
    let transform = &added["transform"];
    assert!((transform["scale"].as_f64().unwrap() - 0.3).abs() < 1e-6);
    for (field, expected) in [("x", 0.0), ("y", 0.0), ("rotation", 0.0), ("opacity", 1.0)] {
        assert_eq!(transform[field], expected);
    }
    let disk =
        |c: &Client| -> Value { serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap() };
    let first = disk(&c);
    let asset = &first["assets"][0];
    let file = PathBuf::from(asset["path"].as_str().unwrap());
    assert!(file.starts_with(dunce::canonicalize(&c.dir).unwrap().join("data/nuzky/stickers")), "{file:?}");
    assert_eq!(asset["kind"], "image");
    assert_eq!(asset["width"], 1024);
    assert_eq!(asset["height"], 1024);
    assert!(asset["credit"].is_null());
    let png = std::fs::read(&file).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 1024);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 1024);
    assert_eq!(first["tracks"][0]["id"], "main");
    assert_eq!(first["tracks"][0]["clips"], json!([]));
    assert_eq!(first["tracks"][1]["kind"], "video");
    assert_eq!(first["tracks"][1]["id"], added["track_id"]);
    assert_eq!(first["tracks"][1]["clips"][0]["content"]["assetId"], added["asset_id"]);
    assert_eq!(
        serde_json::from_value::<nuzky_engine::model::Transform>(
            first["tracks"][1]["clips"][0]["content"]["transform"].clone()
        )
        .unwrap(),
        serde_json::from_value::<nuzky_engine::model::Transform>(transform.clone()).unwrap()
    );
    assert_eq!(c.call("add_sticker", args.clone())["clip_id"], added["clip_id"]);
    assert_eq!(disk(&c), first);
    let conflict =
        c.error("add_sticker", json!({"run_id": run,"sticker":"arrow","at_us":1_500_000,"request_id":"fire"}));
    assert!(conflict.contains("REQUEST_CONFLICT"), "{conflict}");
    let conflict =
        c.error("add_sticker", json!({"run_id": run,"sticker":"fire","at_us":2_000_000,"request_id":"fire"}));
    assert!(conflict.contains("REQUEST_CONFLICT"), "{conflict}");
    for name in ["fire", ":fire:"] {
        let again = c.call("add_sticker", json!({"run_id":run,"sticker":name,"at_us":1_500_000}));
        assert_eq!(again["asset_id"], added["asset_id"]);
        assert_ne!(again["clip_id"], added["clip_id"]);
        assert_ne!(again["track_id"], added["track_id"]);
    }
    for text in ["❤", "❤️"] {
        c.call("add_sticker", json!({"run_id":run,"sticker":text,"at_us":0}));
    }
    let arrow = c.call("add_sticker", json!({"run_id":run,"sticker":"arrow","at_us":0}));
    assert_eq!(arrow["sticker"]["key"], "arrow");
    let error = c.error("add_sticker", json!({"run_id":run,"sticker":"firee","at_us":0}));
    assert!(error.contains("STICKER_UNKNOWN") && error.contains("fire 🔥"), "{error}");
    let before = disk(&c);
    for bad in [
        json!({"at_us":-1}),
        json!({"at_us":0,"duration_us":0}),
        json!({"at_us":0,"transform":{"x":0,"y":0,"scale":0,"rotation":0,"opacity":1}}),
    ] {
        let mut bad = bad.as_object().unwrap().clone();
        bad.insert("run_id".into(), run.clone());
        bad.insert("sticker".into(), json!("👍🏽"));
        let error = c.error("add_sticker", Value::Object(bad));
        assert!(error.contains("INVALID_ARGUMENTS") || error.contains("INVALID_PROJECT"), "{error}");
        assert_eq!(disk(&c), before);
    }
    assert_eq!(before["assets"].as_array().unwrap().len(), 3);
    assert_eq!(
        before["tracks"].as_array().unwrap().iter().map(|t| t["clips"].as_array().unwrap().len()).sum::<usize>(),
        6
    );
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.call("undo_run", json!({"run_id":run}));
    let undone = disk(&c);
    assert_eq!(undone["assets"], json!([]));
    assert!(undone["tracks"].as_array().unwrap().iter().all(|t| t["clips"] == json!([])));
}

#[cfg(unix)]
#[test]
fn youtube_video_parts_download_with_mocked_ytdlp_and_require_rights() {
    use std::os::unix::fs::PermissionsExt;
    let root = dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let dir = root.join("tmp-test").join(format!("youtube-video-mcp-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("YouTube video test")).unwrap()).unwrap();
    let picture = dir.join("picture.mp4");
    let audio = dir.join("sound.m4a");
    for (source, codec, path) in
        [("testsrc2=s=64x64:r=25:d=10", "libx264", &picture), ("sine=frequency=1000:duration=10", "aac", &audio)]
    {
        let out = Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", source, "-c", codec])
            .arg(path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let fake = dir.join("yt-dlp");
    std::fs::write(
        &fake,
        r#"#!/usr/bin/env python3
import json, os, shutil, sys
from pathlib import Path
args = sys.argv[1:]
with open(os.environ['NUZKY_FAKE_YTDLP_LOG'], 'a') as out:
    out.write(json.dumps(args) + '\n')
if args[-2:] == ['--load-info-json', '-']:
    assert json.loads(sys.stdin.read())['id'] == 'ytVideo0001'
else:
    assert args[args.index('--') + 1:] == ['https://www.youtube.com/watch?v=ytVideo0001']
fmt = args[args.index('-f') + 1]
assert fmt in ('bestvideo[height<=1080][vcodec^=avc1]/bestvideo[height<=1080]', 'bestaudio[ext=m4a]/bestaudio'), fmt
source = os.environ['NUZKY_FAKE_YTDLP_PICTURE' if fmt.startswith('bestvideo') else 'NUZKY_FAKE_YTDLP_AUDIO']
if '--skip-download' in args:
    print(json.dumps({'id': 'ytVideo0001', 'webpage_url': 'https://www.youtube.com/watch?v=ytVideo0001',
                      'title': 'Test video', 'duration': 10,
                      'filesize': Path(source).stat().st_size, 'live_status': 'not_live'}))
else:
    shutil.copyfile(source, args[args.index('-o') + 1])
"#,
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700)).unwrap();
    let (log, home, data, cache, runtime) =
        (dir.join("ytdlp.jsonl"), dir.join("home"), dir.join("data"), dir.join("cache"), dir.join("runtime"));
    let env = [
        ("NUZKY_YTDLP", fake.as_path()),
        ("NUZKY_FAKE_YTDLP_PICTURE", &picture),
        ("NUZKY_FAKE_YTDLP_AUDIO", &audio),
        ("NUZKY_FAKE_YTDLP_LOG", &log),
        ("HOME", &home),
        ("XDG_DATA_HOME", &data),
        ("XDG_CACHE_HOME", &cache),
        ("XDG_RUNTIME_DIR", &runtime),
    ];
    let mut c = Client::spawn_at_env(dir, &project, true, Some(None), &env);
    let run = c.call("begin_run", json!({"label": "Add YouTube video"}))["run_id"].clone();
    let args = json!({"run_id": run, "link": "https://youtu.be/ytVideo0001?si=test",
        "start_us": 2_000_000, "end_us": 4_000_000, "at_us": 0, "request_id": "video-part"});
    let unchanged = c.call("get_state", json!({}));
    assert!(c.error("add_youtube_video", args.clone()).contains("RIGHTS_UNCONFIRMED"));
    assert_eq!(c.call("get_state", json!({})), unchanged);
    let mut confirmed = args.clone();
    confirmed["rights_confirmed"] = json!(true);
    let added = c.call("add_youtube_video", confirmed);
    assert_eq!(c.call("add_youtube_video", args.clone()), added);
    assert_eq!(added["start_us"], 0);
    assert_eq!(added["duration_us"], 2_000_000);
    let mut conflict = args.clone();
    conflict["at_us"] = json!(5_000_000);
    assert!(c.error("add_youtube_video", conflict).contains("REQUEST_CONFLICT"));
    assert!(
        c.error("add_youtube_video", json!({"run_id": run, "link": args["link"], "start_us": 2_000_000}))
            .contains("INVALID_ARGUMENTS")
    );
    let whole = c.call("add_youtube_video", json!({"run_id": run, "link": args["link"]}));
    assert!(whole["part"].is_null() && whole["clip_id"].is_null());
    assert_eq!(whole["duration_us"], whole["asset_duration_us"]);
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let disk: Value = serde_json::from_slice(&std::fs::read(&project).unwrap()).unwrap();
    let assets = disk["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 2);
    let asset = assets.iter().find(|a| a["id"] == added["asset_id"]).unwrap();
    let part = &asset["part"];
    let (start, end) = (part["startUs"].as_i64().unwrap(), part["endUs"].as_i64().unwrap());
    assert!(0 <= start && start < end && end <= asset["durationUs"].as_i64().unwrap());
    assert_eq!(added["part"], *part);
    assert_eq!(added["asset_duration_us"], asset["durationUs"]);
    for asset in assets {
        let path = PathBuf::from(asset["path"].as_str().unwrap());
        assert!(path.is_file() && path.starts_with(c.dir.join("data/nuzky/videos")), "{path:?}");
        assert_eq!(asset["hasAudio"], true);
    }
    assert!(assets.iter().find(|a| a["id"] == whole["asset_id"]).unwrap()["part"].is_null());
    let track = disk["tracks"].as_array().unwrap().iter().find(|t| t["id"] == added["track_id"]).unwrap();
    let clip = &track["clips"][0];
    assert_eq!(clip["id"], added["clip_id"]);
    assert_eq!(clip["content"]["assetId"], added["asset_id"]);
    assert_eq!(clip["content"]["sourceInUs"], start);
    assert_eq!(clip["durationUs"], end - start);
    assert_eq!(clip["startUs"], added["start_us"]);
    let calls: Vec<Vec<String>> =
        std::fs::read_to_string(&log).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    for args in &calls {
        if args.contains(&"--skip-download".to_string()) {
            assert_eq!(
                &args[args.iter().position(|a| a == "--").unwrap() + 1..],
                &["https://www.youtube.com/watch?v=ytVideo0001"]
            );
        } else {
            assert_eq!(&args[args.len() - 2..], ["--load-info-json", "-"]);
        }
    }
    assert_eq!(calls.iter().filter(|args| !args.contains(&"--skip-download".to_string())).count(), 2);
    c.call("undo_run", json!({"run_id": run}));
    assert_eq!(c.call("get_state", json!({}))["assets"], json!([]));
    c.finish();
}

fn png_of(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&rgba.repeat((width * height) as usize)).unwrap();
    bytes
}

/// What the web server for import_web_image sends for a path.
fn answer(
    path: &str,
    out: &mut std::net::TcpStream,
    files: &[(&str, &str, Vec<u8>)],
    redirect: u16,
) -> std::io::Result<()> {
    let head = |status: &str, kind: &str, length: Option<usize>| {
        let length = length.map(|n| format!("Content-Length: {n}\r\n")).unwrap_or_default();
        format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\n{length}Connection: close\r\n")
    };
    match (path, files.iter().find(|(name, _, _)| *name == path)) {
        ("/redirect", _) => {
            write!(
                out,
                "{}Location: http://127.0.0.1:{redirect}/logo.png\r\n\r\n",
                head("302 Found", "text/plain", Some(0))
            )
        }
        ("/huge.png", _) => write!(out, "{}\r\n", head("200 OK", "image/png", Some(30 << 20))),
        ("/endless.png", _) => {
            write!(out, "{}\r\n", head("200 OK", "image/png", None))?;
            loop {
                out.write_all(&[0; 1 << 16])?;
            }
        }
        (_, Some((_, kind, body))) => {
            write!(out, "{}\r\n", head("200 OK", kind, Some(body.len())))?;
            out.write_all(body)
        }
        _ => write!(out, "{}\r\n", head("404 Not Found", "text/plain", Some(0))),
    }
}

/// An agent brings a logo from the web. Only the public internet is reached, never this computer or a private
/// network, not by a redirect, another spelling of the address or a proxy; what arrives is judged by its bytes and by
/// the frames FFmpeg decodes from it within the size limit, whatever its header says, an SVG is drawn without the local
/// files it names and never without its text, a save that failed is retried, and the picture undoes with the run.
#[test]
fn a_picture_from_the_web_comes_only_from_the_public_internet_over_stdio() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    let root = dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let dir = root.join("tmp-test").join(format!("web-image-mcp-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Brand deal")).unwrap()).unwrap();
    // A file on this computer that an SVG from the web names; it must never be drawn.
    let secret = dir.join("secret.svg");
    std::fs::write(&secret, r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#ff0000"/></svg>"##).unwrap();
    let logo = png_of(40, 20, [255, 0, 0, 255]);
    let brand = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="100" height="100" fill="#0000ff"/><image x="100" width="100" height="100" href="{}"/></svg>"##,
        secret.display()
    );
    let mut giant = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    giant.extend(60_000u32.to_be_bytes().repeat(2));
    giant.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    // 6000×5000 px, with its pHYs before its IHDR: read where an IHDR belongs, the size is 1×1.
    let lying = {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 6000, 5000);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: 1, yppu: 1, unit: png::Unit::Unspecified }));
        encoder.write_header().unwrap().write_image_data(&vec![0; 750 * 5000]).unwrap();
        let mut chunks = Vec::new();
        let mut at = 8;
        while at < bytes.len() {
            let end = at + 12 + u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            chunks.push(&bytes[at..end]);
            at = end;
        }
        let phys = chunks.iter().position(|chunk| &chunk[4..8] == b"pHYs").unwrap();
        let phys = chunks.remove(phys);
        [&bytes[..8], phys, &chunks.concat()[..]].concat()
    };
    // An animated 1×1 WebP, which the FFmpeg Nuzky links does not decode.
    let chunk =
        |name: &[u8], data: &[u8]| [name, &(data.len() as u32).to_le_bytes(), data, &[0][..data.len() % 2]].concat();
    let frame = chunk(b"VP8L", &[0x2f, 0, 0, 0, 0x10, 0x07, 0x10, 0x11, 0x11, 0x88, 0x88, 0xfe, 0x07]);
    let webp = [
        chunk(b"VP8X", &[0x12, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        chunk(b"ANIM", &[255, 255, 255, 255, 0, 0]),
        chunk(b"ANMF", &[&[0; 12][..], &[100, 0, 0, 0], &frame[..]].concat()),
    ]
    .concat();
    let animated = [&b"RIFF"[..], &(4 + webp.len() as u32).to_le_bytes(), b"WEBP", &webp[..]].concat();
    let mark = png_of(30, 30, [0, 255, 0, 255]);
    let page = "<!DOCTYPE html><html><head><meta property='og:image' content='https://cdn.example.com/share.jpg'>\
        <link rel=\"apple-touch-icon\" href=\"https://cdn.example.com/touch.png\"><link rel=icon href=/favicon.ico></head>\
        <body><img src=\"https://cdn.example.com/hero.jpg\"><img class=site-logo src=\"https://cdn.example.com/brand.svg?v=1&amp;s=2\">\
        <img src=\"data:image/png;base64,AAAA\"></body></html>";
    let files = vec![
        ("/logo.png", "image/png", logo.clone()),
        ("/brand.svg", "image/svg+xml", brand.into_bytes()),
        (
            "/text.svg",
            "image/svg+xml",
            br#"<svg xmlns="http://www.w3.org/2000/svg"><text y="20">Spotify</text></svg>"#.to_vec(),
        ),
        ("/page.html", "text/html; charset=utf-8", page.as_bytes().to_vec()),
        (
            "/prefixed-text.svg",
            "image/svg+xml",
            br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:s="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#0000ff"/><s:text y="8">Spotify</s:text></svg>"##.to_vec(),
        ),
        ("/giant.png", "image/png", giant),
        ("/lying.png", "image/png", lying),
        ("/animated.webp", "image/webp", animated),
        ("/logo.gif", "image/png", b"GIF89a\x01\0\x01\0\0\0\0;".to_vec()),
        ("/mark.png", "image/png", mark.clone()),
    ];
    // Where a redirect points, on this computer.
    let inside = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let inside_port = inside.local_addr().unwrap().port();
    let reached = Arc::new(AtomicUsize::new(0));
    let count = reached.clone();
    std::thread::spawn(move || {
        for _ in inside.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    let web = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = web.local_addr().unwrap().port();
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let (log, files) = (requests.clone(), Arc::new(files));
    std::thread::spawn(move || {
        for mut stream in web.incoming().flatten() {
            let (log, files) = (log.clone(), files.clone());
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut head = String::new();
                while reader.read_line(&mut head).unwrap_or(0) > 2 {}
                let first = head.lines().next().unwrap_or_default().to_owned();
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                log.lock().unwrap().push(first);
                answer(&path, &mut stream, &files, inside_port).ok();
            });
        }
    });
    let base = format!("http://127.0.0.1:{port}");
    let (test_url, proxy) = (PathBuf::from(&base), PathBuf::from(format!("{base}/")));
    let (home, cache, runtime, data) = (dir.join("home"), dir.join("cache"), dir.join("runtime"), dir.join("data"));
    let none = PathBuf::new();
    // A proxy, here the test server itself, would take an address to look up itself; Nuzky never uses one.
    let env: [(&str, &std::path::Path); 11] = [
        ("NUZKY_WEB_TEST_URL", &test_url),
        ("ALL_PROXY", &proxy),
        ("HTTPS_PROXY", &proxy),
        ("HTTP_PROXY", &proxy),
        ("NO_PROXY", &none),
        ("no_proxy", &none),
        ("HOME", &home),
        ("XDG_DATA_HOME", &data),
        ("XDG_CACHE_HOME", &cache),
        ("XDG_RUNTIME_DIR", &runtime),
        ("NUZKY_DATA_DIR", &data.join("nuzky")),
    ];
    let mut c = Client::spawn_at_env(dir, &project, true, None, &env);
    let run = c.call("begin_run", json!({"label": "Add the brand's logo"}))["run_id"].clone();
    let import = |c: &mut Client, url: String| {
        let answer: Value =
            serde_json::from_str(&c.error("import_web_image", json!({"run_id": run, "url": url}))).unwrap();
        answer["error"].as_str().unwrap().to_owned()
    };
    for url in [
        "https://10.0.0.1/x.png".to_owned(),
        format!("https://[::ffff:127.0.0.1]:{port}/logo.png"),
        format!("https://localhost:{port}/logo.png"),
        format!("{base}/redirect"),
    ] {
        let error = import(&mut c, url.clone());
        assert!(error.starts_with("BLOCKED_ADDRESS"), "{url}: {error}");
    }
    assert_eq!(reached.load(Ordering::SeqCst), 0, "the redirect reached this computer");
    for url in ["http://example.com/x.png", "file:///etc/hosts", "https://user:secret@example.com/x.png", "logo.png"] {
        assert!(import(&mut c, url.into()).starts_with("INVALID_URL"), "{url}");
    }
    for (path, code) in [
        ("/huge.png", "TOO_LARGE"),
        ("/endless.png", "TOO_LARGE"),
        ("/giant.png", "TOO_LARGE"),
        ("/lying.png", "NOT_A_PICTURE"),
        ("/animated.webp", "NOT_A_PICTURE"),
        ("/logo.gif", "NOT_A_PICTURE"),
        ("/text.svg", "NOT_A_PICTURE"),
        ("/prefixed-text.svg", "NOT_A_PICTURE"),
        ("/missing.png", "NOT_FOUND"),
    ] {
        let error = import(&mut c, format!("{base}{path}"));
        assert!(error.starts_with(code), "{path}: {error}");
    }
    let unchanged = c.call("get_state", json!({}));
    assert_eq!(unchanged["assets"], json!([]));

    let page = c.call("import_web_image", json!({"run_id": run, "url": format!("{base}/page.html")}));
    assert_eq!(page["asset_id"], Value::Null, "{page}");
    assert_eq!(
        page["pictures"],
        json!([
            "https://cdn.example.com/brand.svg?v=1&s=2",
            "https://cdn.example.com/touch.png",
            format!("{base}/favicon.ico"),
            "https://cdn.example.com/share.jpg",
            "https://cdn.example.com/hero.jpg"
        ])
    );
    assert_eq!(page["revision"], unchanged["revision"]);

    let added = c.call("import_web_image", json!({"run_id": run, "url": format!("{base}/logo.png")}));
    assert_eq!((&added["name"], &added["width"], &added["height"]), (&json!("logo.png"), &json!(40), &json!(20)));
    assert_eq!(added["url"], format!("{base}/logo.png"));
    assert_ne!(added["revision"], unchanged["revision"]);
    let again = c.call("import_web_image", json!({"run_id": run, "url": format!("{base}/logo.png")}));
    assert_eq!((&again["asset_id"], &again["revision"]), (&added["asset_id"], &added["revision"]));
    let svg = c.call("import_web_image", json!({"run_id": run, "url": format!("{base}/brand.svg")}));
    assert_eq!((&svg["name"], &svg["width"], &svg["height"]), (&json!("brand.svg"), &json!(2048), &json!(1024)));

    // The picture stays in the run when the project cannot be saved; asking again saves it.
    std::fs::remove_file(&project).unwrap();
    std::fs::create_dir(&project).unwrap();
    assert!(import(&mut c, format!("{base}/mark.png")).starts_with("SAVE_FAILED"));
    std::fs::remove_dir(&project).unwrap();
    let saved = c.call("import_web_image", json!({"run_id": run, "url": format!("{base}/mark.png")}));
    let disk: Project = serde_json::from_slice(&std::fs::read(&project).unwrap()).unwrap();
    assert!(disk.assets.iter().any(|asset| json!(asset.id) == saved["asset_id"]), "{saved}");

    let state = c.call("get_state", json!({}));
    let assets = state["assets"].as_array().unwrap();
    assert_eq!(assets.len(), 3, "{state}");
    let folder = dunce::canonicalize(&c.dir).unwrap().join("data/nuzky/web-images");
    for asset in assets {
        assert_eq!(asset["kind"], "image");
        assert_eq!(PathBuf::from(asset["path"].as_str().unwrap()).parent(), Some(folder.as_path()));
    }
    assert_eq!(std::fs::read(assets[0]["path"].as_str().unwrap()).unwrap(), logo);
    let (info, rgba) = decode_png(&std::fs::read(assets[1]["path"].as_str().unwrap()).unwrap());
    let at = |x: u32, y: u32| &rgba[((y * info.width + x) * 4) as usize..][..4];
    assert_eq!(at(512, 512), [0, 0, 255, 255]);
    assert_eq!(at(1536, 512)[3], 0, "the SVG drew a file from this computer");
    assert_eq!(std::fs::read(assets[2]["path"].as_str().unwrap()).unwrap(), mark);
    let kept: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(kept.len(), 3, "{kept:?}");
    assert!(kept.iter().all(|name| !name.to_string_lossy().starts_with(".nuzky-part-")), "{kept:?}");
    let requests = requests.lock().unwrap().clone();
    assert!(requests.iter().all(|line| line.starts_with("GET /")), "{requests:?}");

    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.call("undo_run", json!({"run_id": run}));
    assert_eq!(c.call("get_state", json!({}))["assets"], json!([]));
    c.finish();
}

/// A title goes in by its style's name, the user's own before a built-in one, at its place and with its movement.
#[test]
fn a_title_goes_in_by_style_name_placed_and_moving() {
    let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
    std::fs::create_dir_all(dir.join("data/nuzky")).unwrap();
    let mine = json!([{"name": "Poster", "style": {"fontSize": 50, "color": "#123456"}, "animIn": {"kind": "pop", "durationUs": 200_000}}]);
    std::fs::write(dir.join("data/nuzky/caption-styles.json"), mine.to_string()).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Original")).unwrap()).unwrap();
    let mut c = Client::spawn_at(dir, &project, true, Some(None));
    let run = c.call("begin_run", json!({"label": "titles"}))["run_id"].clone();
    let place = json!({"x": 0.1, "y": -0.2, "scale": 1.5, "rotation": 0.0, "opacity": 1.0});
    let title = |name: &str, more: Value| {
        let mut edit =
            json!({"type": "addText", "startUs": 0, "durationUs": 2_000_000, "text": "Hi", "stylePreset": name});
        edit.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        edit
    };
    let edits = json!([
        title("poster", json!({"transform": place, "style": {"maxWidth": 700.0}})),
        title("Rise", json!({"animOut": null})),
    ]);
    let made = c.call("apply_edits", json!({"run_id": run, "request_id": "add", "edits": edits}));
    assert!(made["set_by_nuzky"].is_null(), "what was asked for came back as changed: {made}");
    let ids: Vec<&Value> = made["created"].as_array().unwrap().iter().map(|row| &row[0]).collect();
    let state = c.call("get_state", json!({"clip_ids": ids}));
    let clips: Vec<&Value> =
        state["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).collect();
    let of = |color: &str| *clips.iter().find(|clip| clip["content"]["style"]["color"] == color).unwrap();
    let (own, built_in) = (of("#123456"), of("#ffffff"));
    assert_eq!(own["durationUs"], 2_000_000);
    assert_eq!(own["content"]["style"]["maxWidth"], 700.0);
    assert!((own["content"]["transform"]["y"].as_f64().unwrap() + 0.2).abs() < 1e-6, "{own}");
    assert_eq!((&own["animIn"]["kind"], &own["animOut"]), (&json!("pop"), &Value::Null));
    assert_eq!((&built_in["animIn"]["kind"], &built_in["animOut"]), (&json!("slideUp"), &Value::Null));
    let smaller = json!([
        {"type": "updateClip", "clipId": own["id"], "style": {"maxWidth": 600.0}},
        {"type": "updateClip", "clipId": own["id"], "style": {"fontSize": 40.0}},
    ]);
    c.call("apply_edits", json!({"run_id": run, "request_id": "smaller", "edits": smaller}));
    let state = c.call("get_state", json!({"clip_ids": [own["id"]]}));
    let tracks = state["tracks"].as_array().unwrap();
    let style = &tracks.iter().find_map(|track| track["clips"].get(0)).unwrap()["content"]["style"];
    assert_eq!(
        (&style["fontSize"], &style["maxWidth"], &style["color"]),
        (&json!(40), &json!(600), &json!("#123456")),
        "a size alone keeps the rest of the look"
    );
    let titles = tracks.iter().find(|track| track["clips"].get(0).is_some()).unwrap();
    let red_then_big = json!([
        {"type": "restyleTrack", "trackId": titles["id"], "style": {"color": "#ff0000"}},
        {"type": "updateClip", "clipId": own["id"], "style": {"fontSize": 70.0}},
    ]);
    c.call("apply_edits", json!({"run_id": run, "request_id": "both", "edits": red_then_big}));
    let state = c.call("get_state", json!({"clip_ids": [own["id"]]}));
    let tracks = state["tracks"].as_array().unwrap();
    let style = &tracks.iter().find_map(|track| track["clips"].get(0)).unwrap()["content"]["style"];
    assert_eq!(
        (&style["fontSize"], &style["color"]),
        (&json!(70), &json!("#ff0000")),
        "the earlier edit's colour stays"
    );
    let bare =
        json!({"type": "addText", "startUs": 0, "durationUs": 1_000_000, "text": "Hi", "style": {"maxWidth": 9}});
    let why = c.error("apply_edits", json!({"run_id": run, "request_id": "bare", "edits": [bare]}));
    assert!(why.contains("fontSize and color") && why.contains("stylePreset"), "{why}");
    let unknown = json!({"run_id": run, "request_id": "unknown", "edits": [title("Plakát", json!({}))]});
    let why = c.error("apply_edits", unknown);
    assert!(why.contains("INVALID_ARGUMENTS") && why.contains("Punch in"), "{why}");
    let listed = c.call("text_styles", json!({"kind": "titles"}));
    assert!(listed["my_styles"]["Poster"].is_string() && listed["captions"].is_null(), "{listed}");
    c.finish();
}

#[test]
fn initialize_list_state_edit_end_undo_over_stdio() {
    let mut c = Client::new(true);
    let list = c.rpc("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 71);
    let styles = tools.iter().find(|t| t["name"] == "text_styles").unwrap();
    assert_eq!(styles["annotations"]["readOnlyHint"], true);
    let beats = tools.iter().find(|t| t["name"] == "cut_to_beats").unwrap();
    assert_eq!(
        (&beats["annotations"]["readOnlyHint"], &beats["annotations"]["destructiveHint"]),
        (&json!(false), &json!(true))
    );
    let search = tools.iter().find(|t| t["name"] == "search_sounds").unwrap();
    assert_eq!(search["annotations"]["openWorldHint"], true);
    assert_eq!(search["annotations"]["readOnlyHint"], true);
    let video = tools.iter().find(|t| t["name"] == "add_youtube_video").unwrap();
    assert_eq!(video["annotations"]["openWorldHint"], true);
    assert_eq!(video["annotations"]["readOnlyHint"], false);
    assert_eq!(video["inputSchema"]["required"], json!(["run_id", "link"]));
    let picture = tools.iter().find(|t| t["name"] == "import_web_image").unwrap();
    assert_eq!(picture["annotations"]["openWorldHint"], true);
    assert_eq!(picture["inputSchema"]["required"], json!(["run_id", "url"]));
    let apply = tools.iter().find(|t| t["name"] == "apply_edits").unwrap();
    assert!(apply["inputSchema"]["properties"]["expected_speech_layout_key"].is_object());
    let captions = tools.iter().find(|t| t["name"] == "build_captions").unwrap();
    assert!(!captions["inputSchema"]["required"].as_array().unwrap().contains(&json!("style")));
    assert!(captions["inputSchema"]["properties"]["style_preset"].is_object());
    assert!(captions["inputSchema"]["properties"]["style_preset"].to_string().contains("karaoke"));
    let recovery = tools.iter().find(|t| t["name"] == "resolve_recovery").unwrap();
    assert!(recovery["description"].as_str().unwrap().contains("Ask the user"));
    let before = c.call("get_state", json!({}));
    assert_eq!(before["name"], "Original");
    assert!(before["speech_layout_key"].is_string());
    assert_eq!(before["selection"], json!([]));
    assert_eq!(before["playhead_us"], 0);
    let run = c.call("begin_run", json!({"label":"integration"}));
    let args = json!({"run_id":run["run_id"],"request_id":"rename","expected_revision":run["revision"],"expected_speech_layout_key":before["speech_layout_key"],"edits":[{"type":"renameProject","name":"Edited via MCP"}]});
    let rejected = c.rpc(
        "tools/call",
        json!({"name":"apply_edits", "arguments":{
            "run_id":run["run_id"], "request_id":"wrong-speech", "expected_speech_layout_key":"stale",
            "edits":[{"type":"renameProject","name":"Must not apply"}]
        }}),
    );
    assert_eq!(rejected["result"]["isError"], true);
    assert!(rejected["result"]["content"][0]["text"].as_str().unwrap().contains("SPEECH_CHANGED"));
    let applied = c.call("apply_edits", args.clone());
    assert_eq!(applied, c.call("apply_edits", args));
    assert_eq!(c.call("get_state", json!({}))["name"], "Edited via MCP");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.call("undo_run", json!({"run_id":run["run_id"]}));
    assert_eq!(c.call("get_state", json!({}))["name"], before["name"]);
    c.finish();
    let disk: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    assert_eq!(disk["name"], "Original");
}

/// Pictures whose folder was renamed come back from one: the agent points the first at its new place, the second is
/// found beside it in the same step, and apply_edits leaves relinking to relink_media.
#[test]
fn relink_media_finds_the_rest_of_a_renamed_folder_over_stdio() {
    let mut c = Client::new(true);
    let shots = c.dir.join("Shots");
    std::fs::create_dir_all(&shots).unwrap();
    for name in ["a.ppm", "b.ppm"] {
        std::fs::write(shots.join(name), [b"P6\n2 2\n255\n".as_slice(), &[200; 12]].concat()).unwrap();
    }
    let run = c.call("begin_run", json!({"label":"relink"}));
    let paths = json!([shots.join("a.ppm"), shots.join("b.ppm")]);
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":paths}))["asset_ids"].clone();
    let moved = c.dir.join("Shots 2");
    std::fs::rename(&shots, &moved).unwrap();
    let relink = json!({"run_id":run["run_id"],"asset_id":ids[0],"path":moved.join("a.ppm")});
    assert_eq!(c.call("relink_media", relink)["asset_ids"], ids);
    let assets = c.call("get_state", json!({}))["assets"].clone();
    let paths: Vec<_> = assets.as_array().unwrap().iter().map(|a| a["path"].as_str().unwrap().to_owned()).collect();
    assert!(paths.iter().all(|p| p.contains("Shots 2")), "{paths:?}");
    let asset = json!({"id":ids[0],"name":"a.ppm","path":moved.join("a.ppm"),"kind":"image","durationUs":0,
        "width":2,"height":2,"fps":0.0,"hasAudio":false});
    let edits = json!({"run_id":run["run_id"],"request_id":"r","edits":[{"type":"relinkAssets","assets":[asset]}]});
    let refused = c.error("apply_edits", edits);
    assert!(refused.contains("relink missing media with relink_media"), "{refused}");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
}

/// A screen recording made with Record screen keeps its pointer beside the file: an agent finds its clip, plans a zoom
/// on its one click and applies it as keyframes of the run; a video without a pointer has nothing to zoom on.
#[test]
fn zoom_on_clicks_plans_and_applies_a_recordings_zooms_over_stdio() {
    let mut c = Client::new(true);
    let screen = c.dir.join("screen.mov");
    let made = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=64x36:r=30:d=6", "-c:v", "libx264"])
        .arg(&screen)
        .status()
        .unwrap();
    assert!(made.success());
    let pointer =
        json!({"version": 1, "moves": [[0, 0.5, 0.5], [1_500_000, 0.8, 0.2]], "clicks": [[1_500_000, 0.8, 0.2]]});
    std::fs::write(c.dir.join("screen.mov.pointer.json"), pointer.to_string()).unwrap();
    let asset = nuzky_engine::media::probe(&screen, "screen".into()).unwrap();
    let run = c.call("begin_run", json!({"label": "zoom"}));
    let place = json!([{"type": "addAssets", "assets": [asset]}, {"type": "addClip", "assetId": "screen"}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "place", "edits": place}));

    let planned = c.call("zoom_on_clicks", json!({"dry_run": true}));
    let clip = &planned["clips"][0];
    assert_eq!(
        (clip["clicks"].as_array().unwrap().len(), clip["zooms"].as_array().unwrap().len()),
        (1, 1),
        "{planned}"
    );
    let applied = c.call("zoom_on_clicks", json!({"run_id": run["run_id"]}));
    assert!(applied["revision"].is_u64(), "{applied}");
    let state = c.call("get_state", json!({"clip_ids": [clip["clip_id"]]}));
    let keys = &state["tracks"][0]["clips"][0]["keyframes"];
    assert!(keys.as_array().is_some_and(|k| k.len() >= 3), "{state}");
    std::fs::remove_file(c.dir.join("screen.mov.pointer.json")).unwrap();
    assert!(c.error("zoom_on_clicks", json!({"dry_run": true})).contains("NO_POINTER"));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.finish();
}

/// An agent saves the cut for Final Cut Pro: a new file naming the original picture, never written over, and a
/// file Nuzky does not write for another editor is refused.
#[test]
fn export_timeline_writes_the_cut_for_another_editor_over_stdio() {
    let mut c = Client::new(true);
    let picture = c.dir.join("shot.ppm");
    std::fs::write(&picture, [b"P6\n2 2\n255\n".as_slice(), &[200; 12]].concat()).unwrap();
    let run = c.call("begin_run", json!({"label":"timeline"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[picture]}))["asset_ids"].clone();
    let add = json!({"run_id":run["run_id"],"request_id":"a","edits":[{"type":"addClip","assetId":ids[0]}]});
    c.call("apply_edits", add);
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    let written = c.call("export_timeline", json!({"path":"cut.fcpxml"}));
    assert_eq!(
        (written["editor"].as_str(), written["left_out"].as_array().map(Vec::len)),
        (Some("Final Cut Pro XML"), Some(0))
    );
    let text = std::fs::read_to_string(c.dir.join("cut.fcpxml")).unwrap();
    assert!(text.contains("<fcpxml version=\"1.10\">") && text.contains("/shot.ppm\""), "{text}");
    assert!(
        c.error("export_timeline", json!({"path":"cut.fcpxml"})).contains("OUTPUT_EXISTS: cut.fcpxml already exists")
    );
    assert!(c.error("export_timeline", json!({"path":"cut.edl"})).contains("INVALID_ARGUMENTS"));
    c.finish();
}

/// B-roll from a screen recording: "Teď otevřu Claudu Code." names the recording of the Claude Code window in its Czech
/// ending, so find_broll suggests it over that sentence with the words that name it and where it goes; once placed it is not
/// suggested again, a range that names nothing gets nothing, and a range needs the transcript key.
#[test]
fn find_broll_suggests_the_screen_recording_named_in_a_sentence_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};

    let mut c = Client::start(true, None, Some(None));
    let ffmpeg = |args: &[&str], out: &PathBuf| {
        assert!(
            Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error"])
                .args(args)
                .arg(out)
                .status()
                .unwrap()
                .success()
        );
    };
    let (talk, screen) = (c.dir.join("talk.mp4"), c.dir.join("screen.mov"));
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=s=16x16:r=30:d=6",
            "-f",
            "lavfi",
            "-i",
            "sine=duration=6",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
        ],
        &talk,
    );
    ffmpeg(&["-f", "lavfi", "-i", "color=c=red:s=32x16:r=30:d=4", "-c:v", "libx264", "-an"], &screen);
    let talk = nuzky_engine::media::probe(&talk, "talk".into()).unwrap();
    let mut recording = nuzky_engine::media::probe(&screen, "claude".into()).unwrap();
    recording.name = "Ghostty · ✳ Claude Code".into();
    let mut figma = recording.clone();
    (figma.id, figma.name) = ("figma".into(), "Figma".into());
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let words = ["Teď", "otevřu", "Claudu", "Code.", "Pak", "napíšu", "prompt."]
        .iter()
        .enumerate()
        .map(|(i, text)| nuzky_engine::speech::Word {
            start_us: 200_000 + i as i64 * 700_000,
            end_us: 700_000 + i as i64 * 700_000,
            text: (*text).into(),
            probability: 0.9,
        })
        .collect();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&talk).unwrap(),
        duration_us: talk.duration_us,
        model: "fixture".into(),
        language: "cs".into(),
        words,
        segments: vec![],
        alignment: None,
        heard: None,
    };
    store.put(&talk, &record).unwrap();
    let run = c.call("begin_run", json!({"label": "media"}));
    let place =
        json!([{"type": "addAssets", "assets": [talk, recording, figma]}, {"type": "addClip", "assetId": "talk"}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "place", "edits": place}));

    let found = c.call("find_broll", json!({}));
    assert_eq!(found["recordings"].as_array().unwrap().len(), 2, "{found}");
    let suggestions = found["suggestions"].as_array().unwrap();
    assert_eq!(suggestions.len(), 1, "{found}");
    let b = &suggestions[0];
    assert_eq!(
        (&b["from"], &b["to"], &b["asset_id"], &b["said"]),
        (&json!(0), &json!(3), &json!("claude"), &json!(["Claudu", "Code"]))
    );
    assert_eq!(
        (&b["start_us"], &b["duration_us"], b.get("said_us")),
        (&json!(200_000), &json!(2_600_000), None),
        "{b}"
    );
    let edit = json!({"type": "addOverlay", "assetId": b["asset_id"], "startUs": b["start_us"], "durationUs": b["duration_us"]});

    let key = found["transcript_key"].clone();
    let none = c.call("find_broll", json!({"words": [4, 6], "transcript_key": key}));
    assert_eq!(none["suggestions"], json!([]));
    assert!(c.error("find_broll", json!({"words": [0, 3]})).contains("transcript_key"));
    // The whole talk lasts 4.7 s; the 4 s recording covers only its first 4 s, and says so.
    let short = c.call("find_broll", json!({"words": [0, 6], "transcript_key": key}));
    let short = &short["suggestions"][0];
    assert_eq!((&short["duration_us"], &short["said_us"]), (&json!(4_000_000), &json!(4_700_000)), "{short}");

    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "broll", "edits": [edit]}));
    let overlay = c.call("get_state", json!({}))["tracks"][1]["clips"][0].clone();
    assert_eq!((&overlay["startUs"], &overlay["durationUs"]), (&json!(200_000), &json!(2_600_000)), "{overlay}");
    assert_eq!(c.call("find_broll", json!({}))["suggestions"], json!([]));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.finish();
}

/// An agent asked for every cut of a long talk with its words as JSON gets all 40 without splitting the work by hand
/// (issue #511): page by page, each short enough for the client to read whole, or all at once in a file it only
/// points the user to.
#[test]
fn get_cuts_gives_forty_cuts_with_every_word_in_pages_and_in_one_file_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};

    let mut c = Client::start(true, None, Some(None));
    let talk = c.dir.join("talk.mp4");
    let encoded = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=16x16:r=30:d=400"])
        .args(["-f", "lavfi", "-i", "sine=duration=400", "-c:v", "libx264", "-c:a", "aac"])
        .arg(&talk)
        .status()
        .unwrap();
    assert!(encoded.success());
    let talk = nuzky_engine::media::probe(&talk, "talk".into()).unwrap();
    let said = |k: usize| format!("spoken{k:04}{}", if k % 10 == 9 { "." } else { "" });
    let words = (0..4000)
        .map(|k| nuzky_engine::speech::Word {
            start_us: k as i64 * 100_000 + 10_000,
            end_us: k as i64 * 100_000 + 90_000,
            text: said(k),
            probability: 0.9,
        })
        .collect();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&talk).unwrap(),
        duration_us: talk.duration_us,
        model: "fixture".into(),
        language: "en".into(),
        words,
        segments: vec![],
        alignment: None,
        heard: None,
    };
    store.put(&talk, &record).unwrap();
    let run = c.call("begin_run", json!({"label": "cuts"}));
    let place = json!([{"type": "addAssets", "assets": [talk]}, {"type": "addClip", "assetId": "talk"}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "place", "edits": place}));
    let first = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    let splits: Vec<_> =
        (1..40).rev().map(|k| json!({"type": "splitClip", "clipId": first, "atUs": k * 10_000_000})).collect();
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "split", "edits": splits}));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));

    let (mut cuts, mut cursor, mut pages) = (Vec::new(), Value::Null, Vec::new());
    loop {
        let answer = c.rpc("tools/call", json!({"name": "get_cuts", "arguments": {"cursor": cursor}}));
        let text = answer["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.len() < 50_000, "Claude Code reads a result whole only under 50,000 characters");
        let page = &answer["result"]["structuredContent"];
        assert_eq!(page["count"], 40, "{page}");
        cuts.extend(page["cuts"].as_array().unwrap().iter().cloned());
        cursor = page["next_cursor"].clone();
        pages.push(cursor.clone());
        if cursor.is_null() {
            break;
        }
    }
    assert!(pages.len() > 1, "40 cuts with 4000 words do not fit one page");
    assert_eq!(cuts.len(), 40);
    for (i, cut) in cuts.iter().enumerate() {
        assert_eq!((&cut[0], &cut[2]), (&json!(i), &json!(i * 10_000_000)), "{cut}");
        assert_eq!(cut[5], json!([i * 100, i * 100 + 99]), "every word, in exactly one cut");
        assert_eq!(cut[6], (i * 100..i * 100 + 100).map(said).collect::<Vec<_>>().join(" "));
    }

    let written = c.call("get_cuts", json!({"path": "cuts.json"}));
    assert_eq!((&written["count"], written.get("cuts")), (&json!(40), None), "{written}");
    let file: Value = serde_json::from_slice(&std::fs::read(c.dir.join("cuts.json")).unwrap()).unwrap();
    let columns = ["index", "clip_id", "start_us", "end_us", "source_in_us", "words", "text"];
    let row = |cut: &Value| Value::from(columns.map(|column| cut[column].clone()).to_vec());
    assert_eq!(file["cuts"].as_array().unwrap().iter().map(row).collect::<Vec<_>>(), cuts);
    assert!(file["cuts"][39]["asset_name"].is_string(), "the user's file names every value of every cut");
    assert!(c.error("get_cuts", json!({"path": "cuts.json"})).contains("OUTPUT_EXISTS"));
    assert!(c.error("get_cuts", json!({"path": "project.nuzky.checkpoint.json"})).contains("INVALID_ARGUMENTS"));

    let run = c.call("begin_run", json!({"label": "one more cut"}));
    let split = json!([{"type": "splitClip", "clipId": first, "atUs": 5_000_000}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "split", "edits": split}));
    assert!(c.error("get_cuts", json!({"cursor": pages[0]})).contains("CUTS_CHANGED"));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.finish();
}

#[test]
fn readonly_resources_prompts_and_clear_errors() {
    let mut c = Client::with_style(None);
    assert_eq!(c.call("get_state", json!({}))["read_only"], true);
    let error = c.rpc("tools/call", json!({"name":"begin_run","arguments":{"label":"denied"}}));
    assert_eq!(error["result"]["isError"], true);
    assert!(error["result"]["content"][0]["text"].as_str().unwrap().contains("READ_ONLY"));
    let resources = c.rpc("resources/list", json!({}));
    assert_eq!(resources["result"]["resources"].as_array().unwrap().len(), 3);
    let plugins = c.rpc("resources/read", json!({"uri":"nuzky://plugin-guide"}));
    assert!(plugins["result"]["contents"][0]["text"].as_str().unwrap().contains("# Write a Nuzky plugin"));
    let guide = c.rpc("resources/read", json!({"uri":"nuzky://guide"}));
    let guide = guide["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(
        guide.contains("rippleDeleteRanges") && guide.contains("`duckDb`") && guide.contains(r#""keepPitch":false"#)
    );
    assert!(guide.contains("positive y DOWN") && guide.contains("−(draft y) / 2 is `y`"));
    let schema = c.rpc("resources/read", json!({"uri":"nuzky://schema"}));
    let schema = schema["result"]["contents"][0]["text"].as_str().unwrap();
    for field in ["duckDb", "keepPitch", "dereverb", "normalize", "leveler"] {
        assert!(schema.contains(&format!("\"{field}\"")), "{field}");
    }
    assert!(schema.contains("Positive moves down"), "{schema}");
    let prompt = c.rpc("prompts/get", json!({"name":"edit_selected","arguments":{"goal":"Make a reel"}}));
    assert!(prompt["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("Make a reel"));
    // One prompt starts the whole rough cut; the user's wishes come with it.
    let names: Vec<_> = c.rpc("prompts/list", json!({}))["result"]["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].clone())
        .collect();
    assert_eq!(names, [json!("edit_selected"), json!("thumbnail"), json!("rough_cut")]);
    let rough = c.rpc("prompts/get", json!({"name":"rough_cut","arguments":{"wishes":"keep the call to action"}}));
    let text = rough["result"]["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(
        text.contains("analyze(kind: \"retakes\")")
            && text.contains("rough_cut once")
            && text.contains("preset \"reels\"")
            && text.contains("keep the call to action")
    );
    assert!(
        c.rpc("prompts/get", json!({"name":"rough_cut"}))["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("wishes, which win over the steps: none")
    );
    // One prompt makes both covers, with the text presets and the user's wishes.
    let covers = c.rpc("prompts/get", json!({"name":"thumbnail","arguments":{"wishes":"a red hook"}}));
    let text = covers["result"]["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(
        ["thumbnail_frames", "segment_subject", "setThumbnail", "inspect_thumbnail", "export_thumbnail", "\"Big\""]
            .iter()
            .all(|step| text.contains(step))
            && text.contains("wishes, which win over the steps: a red hook"),
        "{text}"
    );
    let error = c.rpc("tools/call", json!({"name":"inspect_frames","arguments":{"times_us":[0]}}));
    assert_eq!(error["result"]["isError"], true);
    // Offering choices touches nothing, so a read-only client may do it; nonsense is refused with the reason.
    let offer = json!({"question":"Which take?","options":[{"label":"The first one"},{"label":"The last one","detail":"Clearer"}]});
    assert_eq!(c.call("suggest_options", offer)["shown"], 2);
    assert!(c.error("suggest_options", json!({"options":[{"label":"Only one"}]})).contains("2 to 6 options"));
    assert!(
        c.error("suggest_options", json!({"options":[{"label":"Same"},{"label":"same"}]}))
            .contains("labels must differ")
    );
    c.finish();
}

#[test]
fn an_agent_reads_the_style_and_keeps_what_the_creator_agreed_to() {
    let mut c = Client::start(true, None, Some(None));
    let style = c.call("get_style", json!({}));
    assert!(style["learned"].is_null() && style["own"] == json!([]) && style["version"] == 0, "{style}");
    let rule = "Never cut my sign-off.";
    let changed = c.call("change_style", json!({"action": {"type": "setOwn", "text": rule}}));
    assert_eq!(changed["own"], json!([rule]));
    assert_eq!(changed["versions"][0]["label"], "AI: Added your rule");
    let file = std::fs::read_to_string(c.dir.join("data/nuzky/EDIT.md")).unwrap();
    assert!(file.contains(&format!("## Your rules\n\nThe creator's own instructions. A rule holds for every video unless it starts with what it is only for.\n\n- {rule}\n")), "{file}");
    assert_eq!(c.rpc("resources/read", json!({"uri":"nuzky://style"}))["result"]["contents"][0]["text"], file.as_str());
    let whole = c.call("get_style", json!({"whole": true}));
    assert_eq!(whole["text"], file.as_str());
    assert!(changed["text"].is_null(), "an agent that edits does not pay for the whole file: {changed}");
    let edited = file.replace(rule, "Keep my sign-off.");
    let stale = c.error("change_style", json!({"action": {"type": "setText", "text": edited, "baseVersion": 0}}));
    assert!(stale.contains("STYLE_CHANGED"), "{stale}");
    let changed = c.call(
        "change_style",
        json!({"action": {"type": "setText", "text": edited, "baseVersion": changed["version"]}}),
    );
    assert_eq!(changed["own"], json!(["Keep my sign-off."]));
    assert!(c.error("change_style", json!({"action": {"type": "reset"}})).contains("only the creator"));
    // The style is the creator's, not the project's: nothing in the project changed.
    assert_eq!(c.call("get_state", json!({}))["revision"], 0);
    c.finish();
    let mut reader = Client::start(false, None, Some(None));
    assert!(reader.error("change_style", json!({"action": {"type": "setOwn", "text": "x"}})).contains("READ_ONLY"));
    assert!(!reader.dir.join("data/nuzky/EDIT.md").exists());
    reader.finish();
}

/// An agent measures a finished video as a template, uses it for this project as one edit of its run, then puts it
/// into the creator's style as a version; a client that cannot write can measure but not use it.
#[test]
fn an_agent_measures_a_template_and_uses_it_for_the_project_and_the_style() {
    let mut c = Client::start(true, None, Some(None));
    // A silent reel: a pattern, a cut to colour bars for a second, and back to the pattern.
    let video = ffmpeg_media(
        &c,
        "template.mp4",
        &["testsrc2=s=360x640:r=30:d=3", "smptebars=s=360x640:r=30:d=1", "testsrc2=s=360x640:r=30:d=3"],
        &["-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0", "-c:v", "libx264", "-preset", "ultrafast"],
    );
    assert!(c.error("measure_template", json!({})).contains("give one of path, asset_id or link"));
    let mut measured = c.call("measure_template", json!({"path": video}));
    if measured.get("template").is_none() {
        let id = measured["job_id"].clone();
        measured = wait_job(&mut c, &measured, Duration::from_secs(60), |_| false)["result"].clone();
        measured["job_id"] = id;
    }
    let template = &measured["template"];
    let titles: Vec<&str> =
        template["rules"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
    assert!(
        titles.contains(&"Cuts") && titles.contains(&"Zoom") && titles.contains(&"Format and length"),
        "{titles:?}"
    );
    assert_eq!(template["numbers"]["hardCuts"], 2, "{template}");
    assert_eq!(template["numbers"]["cutaways"], 1, "{template}");
    let unmeasured: Vec<&str> =
        template["unmeasured"].as_array().unwrap().iter().map(|u| u["title"].as_str().unwrap()).collect();
    assert!(unmeasured.contains(&"Pauses") && unmeasured.contains(&"Music under the voice"), "{unmeasured:?}");
    let job = measured["job_id"].as_str().expect("an answer at once still names its job").to_owned();

    assert!(c.error("use_template", json!({"job_id": job, "target": "project"})).contains("needs run_id"));
    let run = c.call("begin_run", json!({"label": "template"}))["run_id"].clone();
    let unknown =
        c.error("use_template", json!({"job_id": job, "target": "project", "run_id": run, "leave_out": ["Spelling"]}));
    assert!(unknown.contains("has no rule Spelling"), "{unknown}");
    let used =
        c.call("use_template", json!({"job_id": job, "target": "project", "run_id": run, "leave_out": ["Zoom"]}));
    assert_eq!(used["template"]["name"], "template.mp4");
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let state = c.call("get_state", json!({}));
    let kept = state["template"]["text"].as_str().unwrap();
    assert!(
        kept.starts_with("# Template: template.mp4\n") && kept.contains("## Cuts") && !kept.contains("## Zoom"),
        "{kept}"
    );
    assert!(state["template"]["note"].as_str().unwrap().contains("instead of the creator's style"));

    let style = c.call("use_template", json!({"job_id": job, "target": "style"}));
    assert_eq!(style["versions"][0]["label"], "AI: Learned from template.mp4");
    let file = std::fs::read_to_string(c.dir.join("data/nuzky/EDIT.md")).unwrap();
    assert!(file.contains("## Cuts") && file.contains("| Punch in | none |"), "{file}");
    let style = c.call("get_style", json!({"whole": true}));
    let rule = style["rules"].as_array().unwrap().iter().find(|r| r["title"] == "Zoom").unwrap();
    assert_eq!((rule["state"].as_str(), rule["template"].as_str()), (Some("fromTemplate"), Some("template.mp4")));

    let run = c.call("begin_run", json!({"label": "no template"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "off", "edits": [{"type": "setTemplate", "template": null}]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    assert!(c.call("get_state", json!({}))["template"].is_null());

    // A phone stores a standing video lying down with a rotation; the template is upright, as the video plays.
    let lying =
        ffmpeg_media(&c, "lying.mp4", &["testsrc2=s=640x360:r=30:d=2"], &["-c:v", "libx264", "-preset", "ultrafast"]);
    let standing = c.dir.join("standing.mov");
    let rotated = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-display_rotation:v:0", "-90", "-i"])
        .arg(&lying)
        .args(["-c", "copy"])
        .arg(&standing)
        .status()
        .unwrap();
    assert!(rotated.success());
    let mut upright = c.call("measure_template", json!({"path": standing}));
    if upright.get("template").is_none() {
        upright = wait_job(&mut c, &upright, Duration::from_secs(60), |_| false)["result"].clone();
    }
    assert_eq!((upright["template"]["width"].as_u64(), upright["template"]["height"].as_u64()), (Some(360), Some(640)));
    let shape =
        upright["template"]["rules"].as_array().unwrap().iter().find(|r| r["title"] == "Format and length").unwrap();
    assert!(shape["summary"].as_str().unwrap().starts_with("9:16"), "{shape}");
    c.finish();

    let mut reader = Client::spawn(c.dir.clone(), false, Some(None));
    let read = reader.call("measure_template", json!({"path": video}));
    let job = read["job_id"].as_str().map(str::to_owned).unwrap_or_default();
    assert!(reader.error("use_template", json!({"job_id": job, "target": "style"})).contains("READ_ONLY"));
    reader.finish();
}

/// An agent saves a format as a template and makes the next video by it: the cuts go to the beat of its song, the
/// footage fits its shots, an empty shot holds back the export, and one undo takes it all back.
#[test]
fn an_agent_makes_a_video_by_a_template_and_one_undo_takes_it_back() {
    let mut c = Client::start(true, None, Some(None));
    let listed = c.call("list_templates", json!({}));
    let quick = listed["templates"].as_array().unwrap().iter().find(|t| t["name"] == "Quick cuts").unwrap().clone();
    assert_eq!(
        (quick["shots"].as_array().unwrap().len(), quick["shots"][0]["duration_us"].as_i64()),
        (10, Some(2_000_000))
    );

    // A format of its own, cut a little off the beat and cut like a video the user likes.
    let run = c.call("begin_run", json!({"label": "format"}))["run_id"].clone();
    let made = c.call("use_template", json!({"run_id": run, "template": "quick cuts", "on_beat": false}));
    assert_eq!(made["empty_shots"], 10);
    let first = made["shots"][0]["clip_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "off-beat", "edits": [
            {"type": "trimClip", "clipId": first, "startUs": 0, "durationUs": 2_133_333, "sourceInUs": null},
            {"type": "setTemplate", "template": {"name": "reel.mp4", "summaries": ["Fast"], "text": "# Template: reel.mp4\n"}}
        ]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.call("save_template", json!({"name": "Mine"}));
    assert!(c.error("save_template", json!({"name": "mine"})).contains("TEMPLATE_EXISTS"));
    c.finish();

    // The next video.
    let project = c.dir.join("next.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Next")).unwrap()).unwrap();
    let dir = c.dir.clone();
    // The folder is this client's now, so the first one must not remove it.
    c.dir = PathBuf::from("gone");
    let mut c = Client::spawn_at(dir, &project, true, Some(None));
    let long = tone_video(&c, "long.mov", 6, "hue=h=0", 440, 6);
    let short =
        ffmpeg_media(&c, "short.mp4", &["testsrc2=s=640x360:r=30:d=0.7"], &["-c:v", "libx264", "-preset", "ultrafast"]);
    let run = c.call("begin_run", json!({"label": "by the template"}))["run_id"].clone();
    c.call("import_media", json!({"run_id": run, "paths": [long, short]}));
    let before = c.call("get_state", json!({}));
    let id =
        |name: &str| before["assets"].as_array().unwrap().iter().find(|a| a["name"] == name).unwrap()["id"].clone();
    let (long, short) = (id("long.mov"), id("short.mp4"));
    let shots = json!([{"asset_id": long, "source_in_us": 1_500_000}, {"asset_id": short}]);
    // Used again after a first try, it finds its own music in the project.
    c.call("use_template", json!({"run_id": run, "template": "Mine"}));
    let made = c.call("use_template", json!({"run_id": run, "template": "Mine", "shots": shots}));
    assert_eq!(
        (made["music"]["cuts_moved_to_beat"].as_i64(), made["shots"][0]["duration_us"].as_i64()),
        (Some(1), Some(2_000_000))
    );
    assert_eq!(made["shots"][0]["source_in_us"], 1_500_000);
    assert!((made["shots"][1]["speed"].as_f64().unwrap() - 0.7).abs() < 0.02, "{}", made["shots"][1]);
    assert_eq!(made["empty_shots"], 8);
    let state = c.call("get_state", json!({}));
    assert_eq!(
        (state["template"]["name"].as_str(), state["empty_shots"].as_array().unwrap().len()),
        (Some("reel.mp4"), 8)
    );
    let rest: Vec<Value> = (0..8).map(|n| json!({"asset_id": long, "source_in_us": n * 400_000})).collect();
    let twice = [rest.clone(), rest.clone()].concat();
    assert!(c.error("use_template", json!({"run_id": run, "shots": twice})).contains("TOO_MANY_SHOTS"));
    let filled = c.call("use_template", json!({"run_id": run, "shots": rest}));
    assert_eq!(filled["empty_shots"], 0);
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.call("undo_run", json!({"run_id": run}));
    let state = c.call("get_state", json!({}));
    assert!(
        state["empty_shots"].is_null() && state["duration_us"] == 0 && state["assets"].as_array().unwrap().is_empty(),
        "{state}"
    );
    c.finish();
}

/// The Transcript slider's step starts from the style's pauses, an agent reads it with the transcript and moves it for
/// every project, and a client that cannot write cannot move it.
#[test]
fn an_agent_reads_and_moves_the_transcript_slider() {
    let style = "# Editing style\n\n## Settings\n\n| Setting | Value |\n|---|---|\n| edit_transcript shorten_pauses_us | 200000 |\n";
    let mut c = Client::start(true, None, Some(Some(style)));
    let read = c.call("get_transcript", json!({}))["cut_level"].clone();
    assert_eq!(
        read,
        json!({"level": 5, "source": "style", "tightness": {"pauseUs": 200000, "sentencePauseUs": 200000, "beforeWordUs": 40000, "afterWordUs": 60000}})
    );
    let moved = c.call("set_cut_level", json!({"level": 1}))["cut_level"].clone();
    assert_eq!((moved["level"].as_u64(), moved["source"].as_str()), (Some(1), Some("chosen")));
    assert_eq!(c.call("get_transcript", json!({}))["cut_level"]["tightness"]["sentencePauseUs"], 1_200_000);
    assert!(c.error("set_cut_level", json!({"level": 6})).contains("INVALID_CUT_LEVEL"));
    assert_eq!(c.call("get_state", json!({}))["revision"], 0);
    c.finish();
    let mut reader = Client::start(false, None, Some(None));
    assert!(reader.error("set_cut_level", json!({"level": 2})).contains("READ_ONLY"));
    assert!(!reader.dir.join("data/nuzky/cut-level.json").exists());
    reader.finish();
}

#[test]
fn the_guide_is_read_by_topic_and_every_description_fits_a_client() {
    let mut c = Client::new(false);
    let guide = include_str!("../../../../skills/nuzky-edit/SKILL.md");
    let mut read = |arguments: Value| {
        let result = c.rpc("tools/call", json!({"name":"get_guide","arguments":arguments}));
        (result["result"]["isError"] == true, result["result"]["content"][0]["text"].as_str().unwrap().to_owned())
    };
    let section = |heading: &str| {
        let from = guide.find(&format!("\n## {heading}\n")).unwrap() + 1;
        let rest = &guide[from..];
        rest[3..].find("\n## ").map_or(rest, |end| &rest[..end + 3]).trim_end().to_owned()
    };
    // A topic is its whole section of the guide and nothing else, as text and not as JSON.
    let (failed, cut) = read(json!({"topics":["cut"]}));
    assert!(!failed && cut == section("Cut slips and pauses, then caption"), "{cut}");
    assert!(cut.contains("`rough_cut`") && !cut.contains("\\n"));
    let (failed, steps) = read(json!({"topics":["cut-steps"]}));
    assert!(!failed && steps.contains("`edit_transcript(transcript_key, delete: [[from,to],...]"), "{steps}");
    // Several come in one call, in the guide's order.
    let (_, two) = read(json!({"topics":["speed", "beats"]}));
    assert_eq!(two, format!("{}\n\n{}", section("Beat cuts"), section("Freeze, speed, slow motion and reverse")));
    // Without topics: the rules of every request and what there is to read.
    let (failed, list) = read(json!({}));
    assert!(!failed && list.starts_with("# Edit with Nuzky\n") && list.contains("\n- beats: cutting to the beat\n"));
    let (failed, unknown) = read(json!({"topics":["cuts"]}));
    assert!(failed && unknown.starts_with("INVALID_ARGUMENTS: no topic \"cuts\"; the topics are cut, "), "{unknown}");
    // An edit or a type in full: apply_edits' schema lists their fields without what they mean.
    let (failed, full) = read(json!({"edits": ["trimClip", "TextStyle"]}));
    assert!(
        !failed && full.contains("type: \"trimClip\"") && full.contains("\nTextStyle = {") && full.contains("// "),
        "{full}"
    );
    let (failed, unknown) = read(json!({"edits": ["trimclip"]}));
    assert!(failed && unknown.contains("no edit or type \"trimclip\""), "{unknown}");

    let listed = c.rpc("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    let described = tools.iter().find(|tool| tool["name"] == "get_guide").unwrap();
    assert_eq!(described["annotations"]["readOnlyHint"], true);
    // Every section of the guide is a topic an agent can find in the tool's description.
    let topics = described["description"].as_str().unwrap();
    // Every skill file beside the guide is a topic too.
    let names = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skills/nuzky-edit")).unwrap();
    let names: Vec<String> = names.map(|f| f.unwrap().file_name().to_string_lossy().into_owned()).collect();
    let skills =
        names.iter().filter(|n| n.ends_with(".md") && !["SKILL.md", "AGENTS.md"].contains(&n.as_str())).count();
    assert_eq!(topics.matches("\n- ").count(), guide.matches("\n## ").count() + skills, "{topics}");
    for tool in tools {
        // Claude Code cuts a description it loads at the start at 4,096 characters.
        let length = tool["description"].as_str().unwrap().len();
        assert!(length <= 4096, "{} is described in {length} characters", tool["name"]);
        assert_eq!(tool["_meta"]["anthropic/maxResultSizeChars"], 200_000);
        let schema = tool["inputSchema"].to_string();
        assert!(!schema.contains("\"$schema\"") && !schema.contains("\"format\":\"int64\""), "{schema}");
        assert!(tool["inputSchema"].get("title").is_none() && tool["inputSchema"]["type"] == "object");
    }
    c.finish();
}

/// OpenCode in the panel takes more tools as it works. Each of its messages has a server of its own, and one that lost
/// the conversation's list must not leave the agent without a tool it has read about.
#[test]
fn tools_come_once_an_answer_names_them_and_stay_for_the_next_message_over_stdio() {
    let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Original")).unwrap()).unwrap();
    let list = dir.join("offered");
    std::fs::write(&list, "").unwrap();
    let message = || Client::spawn_at_env(dir.clone(), &project, false, None, &[(nuzky_agent::OFFERED_VAR, &list)]);
    let names = |c: &mut Client| -> Vec<String> {
        let listed = c.rpc("tools/list", json!({}));
        let tools = listed["result"]["tools"].as_array().unwrap();
        tools.iter().map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
    };
    let has = |names: &[String], name: &str| names.iter().any(|known| known == name);
    let mut first = message();
    assert_eq!(first.init["result"]["capabilities"]["tools"]["listChanged"], true);
    let start = names(&mut first);
    assert!(has(&start, "get_guide") && has(&start, "job") && !has(&start, "rough_cut"), "{start:?}");
    first.rpc("tools/call", json!({"name": "get_guide", "arguments": {"topics": ["cut"]}}));
    let more = names(&mut first);
    assert!(has(&more, "rough_cut") && has(&more, "analyze") && !has(&more, "cut_to_beats"), "{more:?}");
    first.finish();
    first.dir = PathBuf::new();
    let mut second = message();
    assert_eq!(names(&mut second), more);
    second.finish();
    second.dir = PathBuf::new();
    std::fs::remove_file(&list).unwrap();
    let mut lost = message();
    assert_eq!(names(&mut lost).len(), nuzky_mcp::tool_list().unwrap().as_array().unwrap().len());
    lost.finish();
}

/// The text an agent gets for a call.
fn said(c: &mut Client, tool: &str, args: Value) -> String {
    let result = c.rpc("tools/call", json!({"name":tool,"arguments":args}));
    result["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{result}")).to_owned()
}

/// Antigravity CLI hands its model an answer of up to 10,240 bytes and keeps a longer one in a file.
#[test]
fn a_client_of_short_answers_reads_a_long_transcript_whole_before_it_edits() {
    let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Original")).unwrap()).unwrap();
    let limit = std::path::Path::new("10240");
    let mut c = Client::spawn_at_env(dir, &project, true, Some(None), &[("NUZKY_ANSWER_BYTES", limit)]);
    let run = c.call("begin_run", json!({"label":"cut"}))["run_id"].clone();
    // Ten minutes of speech.
    let words: Vec<_> = (0..1_500).map(|i| (format!("slovíčko{i}"), i * 400_000, i * 400_000 + 300_000)).collect();
    let words: Vec<_> = words.iter().map(|(text, start, end)| (text.as_str(), *start, *end)).collect();
    place_take(&mut c, 600_000_000, &words, &run);

    let first = said(&mut c, "get_transcript", json!({}));
    let (note, start) = first.split_once("\n\n").unwrap();
    let count: usize = note.strip_prefix("[Nuzky] Part 1 of ").unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(count > 2 && first.len() <= 10_240, "{note}");
    let edit = |key: &Value| json!({"run_id":run,"transcript_key":key,"delete":[[1,2]]});
    let mut whole = start.to_owned();
    for part in 2..=count {
        assert!(c.error("edit_transcript", edit(&json!("unread"))).starts_with("ANSWER_UNREAD"));
        let text = said(&mut c, "read_more", json!({"answer":1,"part":part}));
        assert!(text.len() <= 10_240);
        whole.push_str(text.split_once("\n\n").unwrap().1);
    }
    let transcript = crate::named("get_transcript", serde_json::from_str(&whole).unwrap());
    let read = transcript["words"].as_array().unwrap();
    assert!(read.len() > 500 && read.iter().enumerate().all(|(i, word)| word["i"] == i));
    assert!(c.call("edit_transcript", edit(&transcript["transcript_key"]))["removed_us"].as_i64().unwrap() > 0);
    let tools = c.rpc("tools/list", json!({}))["result"]["tools"].to_string();
    assert!(tools.contains("read_more"));

    let project = c.dir.join("project.nuzky");
    let mut other = Client::spawn_at(std::mem::take(&mut c.dir), &project, false, Some(None));
    assert!(!other.rpc("tools/list", json!({}))["result"]["tools"].to_string().contains("read_more"));
}

/// Every request of an agent sends its tools again, so their size decides most of what a message uses of the user's plan
/// (docs/AI-ARCHITECTURE.md, What a request costs). scripts/token-usage.py measures the tokens of a whole message; this
/// keeps the characters from growing back unnoticed, and keeps every tool the panel's own turns hold back reachable.
#[test]
fn the_tools_every_request_carries_stay_small() {
    let catalog = nuzky_mcp::tool_list().unwrap();
    let tools = catalog.as_array().unwrap();
    let size = |tool: &Value| {
        ["name", "description", "inputSchema"].iter().map(|key| tool[*key].to_string().len()).sum::<usize>()
    };
    let all: usize = tools.iter().map(size).sum();
    let first: usize = tools.iter().filter(|tool| tool["_meta"]["nuzky/always"] == true).map(size).sum();
    let always: Vec<&str> = tools
        .iter()
        .filter(|tool| tool["_meta"]["nuzky/always"] == true)
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for name in ["get_guide", "get_state", "begin_run", "end_run", "get_transcript", "job"] {
        assert!(always.contains(&name), "{name} is not offered from the start: {always:?}");
    }
    assert!(all <= 152_200, "every tool: {all} characters");
    assert!(first <= 36_000, "the tools offered from the start: {first} characters");
    let guide = include_str!("../../../../skills/nuzky-edit/SKILL.md").replace("\r\n", "\n");
    let graphics = include_str!("../../../../skills/nuzky-edit/motion-graphics.md").replace("\r\n", "\n").len();
    assert!(graphics <= 22_900, "the motion-graphics topic: {graphics} characters");
    for (heading, most) in [
        ("Cut slips and pauses, then caption", 6_500),
        ("Captions on the speech", 2_400),
        ("Wide footage for a reel", 3_700),
        ("Crop a picture or show it in a shape", 2_900),
        ("Log footage and LUTs", 1_100),
        ("Blur or replace what is behind a person", 750),
        ("Green and blue screens", 1_400),
        ("Keep or take out one object", 1_800),
    ] {
        let topic = &guide[guide.find(&format!("\n## {heading}\n")).unwrap()..];
        let topic = &topic[..topic[1..].find("\n## ").unwrap()];
        assert!(topic.len() <= most, "the topic {heading:?}: {} characters", topic.len());
        // OpenCode offers a tool once an answer names it.
        assert!(
            !topic.contains("updateClip") || topic.contains("apply_edits"),
            "{heading:?} does not name apply_edits"
        );
    }
    // OpenCode gets a tool once an answer names it, so some topic has to.
    let topics = guide.split_once("\n## ").unwrap().1.to_owned()
        + &std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skills/nuzky-edit"))
            .unwrap()
            .map(|file| file.unwrap().path())
            .filter(|path| path.file_name().unwrap() != "SKILL.md" && path.extension().is_some_and(|x| x == "md"))
            .map(|path| std::fs::read_to_string(path).unwrap())
            .collect::<String>();
    let words: std::collections::HashSet<&str> =
        topics.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).collect();
    for name in tools.iter().filter_map(|tool| tool["name"].as_str()).filter(|name| !always.contains(name)) {
        assert!(words.contains(name), "no topic names {name}");
    }
    // The panel's own turns get a topic's tools with it and any other for the asking.
    let asked = |arguments: Value, name: &str| {
        let call = json!({"type": "function_call", "call_id": "1", "name": name, "arguments": arguments.to_string()});
        nuzky_agent::needed_tools(&catalog, &[call])
    };
    let mut held: Vec<&str> =
        tools.iter().filter_map(|tool| tool["name"].as_str()).filter(|name| !always.contains(name)).collect();
    assert_eq!(asked(json!({"names": held}), "use_tools"), held);
    let cut = asked(json!({"topics": ["cut"]}), "get_guide");
    assert_eq!(cut, ["analyze", "rough_cut"]);
    assert_eq!(asked(json!({"topics": ["captions"]}), "get_guide"), ["build_captions"]);
    assert_eq!(asked(json!({"topics": ["footage", "clips"]}), "get_guide"), ["frame_sheet"]);
    let with_cut: usize = tools.iter().filter(|tool| cut.contains(&tool["name"].as_str().unwrap())).map(size).sum();
    assert!(with_cut <= 8_500, "the tools the cut topic brings: {with_cut} characters");
    held.retain(|name| {
        let tool = tools.iter().find(|tool| tool["name"] == *name).unwrap();
        tool["_meta"]["nuzky/topics"].as_array().unwrap().is_empty()
    });
    assert_eq!(
        held,
        ["relink_media", "activity", "list_speech_models", "transcribe", "describe_clip"],
        "tools no topic brings"
    );
}

#[test]
fn disconnect_keeps_and_removes_checkpoint() {
    let mut c = Client::new(true);
    let run = c.call("begin_run", json!({"label":"disconnect"}));
    c.call(
        "apply_edits",
        json!({"run_id":run["run_id"],"request_id":"rename","edits":[{"type":"renameProject","name":"Kept"}]}),
    );
    c.finish();
    assert!(!c.dir.join("project.nuzky.checkpoint.json").exists());
    let disk: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    assert_eq!(disk["name"], "Kept");
}

#[test]
fn recovery_tool_resolves_both_choices_over_stdio() {
    for (action, name, revision) in [("keep", "Original", 0), ("restore", "Before", 1)] {
        let mut c = Client::with_checkpoint(true, Some(Project::new("Before")));
        assert!(c.call("get_state", json!({}))["recovery_checkpoint"].is_string());
        let stamp = c.call("resolve_recovery", json!({"action": action}));
        assert_eq!(stamp["revision"], revision);
        let state = c.call("get_state", json!({}));
        assert_eq!(state["name"], name);
        assert!(state["recovery_checkpoint"].is_null());
        assert!(!c.dir.join("project.nuzky.checkpoint.json").exists());
        c.call("begin_run", json!({"label": "after recovery"}));
        c.finish();
    }
}

/// rough_cut does the cut topic's steps 5 to 9 in one call: it widens the canvas for YouTube, corrects a misheard word,
/// cuts what the agent decided, a filler and an "eee", captions what is left and keeps it all as one version, then
/// hands over the export's job. A correction of another word than expected refuses it all.
#[test]
fn a_rough_cut_cuts_captions_and_exports_in_one_call_and_one_undo_step() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let mut c = Client::start(true, None, Some(None));
    let mut samples = vec![0i16; 3 * 48_000];
    let mut sound = |from_us: i64, to_us: i64, hz: f64| {
        let first = (from_us * 48 / 1000) as usize;
        for (i, sample) in samples[first..(to_us * 48 / 1000) as usize].iter_mut().enumerate() {
            *sample = (0.4 * (i as f64 * hz / 48_000.0 * std::f64::consts::TAU).sin() * 32_767.0) as i16;
        }
    };
    let said = [
        (" Kamera", 300_000, 700_000),
        (" ehm", 800_000, 1_000_000),
        (" stojí", 1_100_000, 1_500_000),
        (" pevně.", 2_100_000, 2_500_000),
    ];
    for (_, from, to) in said {
        sound(from, to, 440.0);
    }
    sound(1_650_000, 1_950_000, 220.0);
    let words: Vec<Value> = said
        .iter()
        .map(|(text, from, to)| json!({"start_us":from,"end_us":to,"text":text,"probability":0.9}))
        .collect();
    let wav = c.dir.join("speech.wav");
    std::fs::write(&wav, wav_bytes(&samples)).unwrap();
    let video = c.dir.join("talk.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3", "-i"])
        .arg(&wav)
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(&video)
        .status()
        .expect("ffmpeg makes the test video");
    assert!(status.success());
    let run = c.call("begin_run", json!({"label":"place"}))["run_id"].clone();
    let asset_id = c.call("import_media", json!({"run_id":run,"paths":[video]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":asset_id}]}));
    let clip_id = main_clips(&mut c)[0]["id"].clone();
    let framed = |scale: f64| {
        let transform = json!({"x":0.0,"y":0.0,"scale":scale,"rotation":0.0,"opacity":1.0});
        json!([{"type":"updateClip","clipId":clip_id,"transform":transform}])
    };
    c.call("apply_edits", json!({"run_id":run,"request_id":"fill","edits":framed(3.2)}));
    let state = c.call("get_state", json!({}));
    assert_eq!(state["untranscribed"], json!([asset_id]));
    let asset: nuzky_engine::model::Asset = serde_json::from_value(state["assets"][0].clone()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "cs".into(),
        words: serde_json::from_value(json!(words)).unwrap(),
        segments: vec![],
        alignment: None,
        heard: None,
    };
    store.put(&asset, &record).unwrap();
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let busy = c.error("rough_cut", json!({"transcript_key":key}));
    assert!(busy.contains("RUN_ACTIVE"), "{busy}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let zoomed = c.error("rough_cut", json!({"transcript_key":key,"format":"16:9"}));
    assert!(zoomed.contains("FOOTAGE_FRAMED"), "a wide video would keep the crop of the reel: {zoomed}");
    let run = c.call("begin_run", json!({"label":"whole"}))["run_id"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"whole","edits":framed(1.0)}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let versions = c.call("list_history", json!({}))["versions"].as_array().unwrap().len();

    let mut ask = json!({"transcript_key":key,"delete":[[1,1]],"delete_hesitations":[2],"project_name":"Kamera",
        "format":"16:9","corrections":[{"i":2,"text":"stála","expected":"pevně."}],"path":"cut.mp4","preset":"youtube_1080p"});
    let before = c.call("get_state", json!({}))["revision"].clone();
    let refused = c.error("rough_cut", ask.clone());
    assert!(refused.contains("WORD_MISMATCH"), "{refused}");
    assert_eq!(c.call("get_state", json!({}))["revision"], before, "a wrong correction changes nothing");
    ask["corrections"][0]["expected"] = json!("stojí");
    let cut = c.call("rough_cut", ask);
    assert_eq!(cut["words_corrected"], 1, "{cut}");
    let (before, after) =
        (cut["cut"]["duration_us"]["before"].as_i64().unwrap(), cut["cut"]["duration_us"]["after"].as_i64().unwrap());
    assert!(after < before - 400_000, "{cut}");
    assert!(!cut["cuts"]["problems"].to_string().contains("takes part of"), "{cut}");
    let state = c.call("get_state", json!({}));
    assert!(state["open_run"].is_null(), "{state}");
    assert_eq!(state["untranscribed"], json!([]));
    let texts = c.call("get_transcript", json!({"detail": "sentences"}))["sentences"][0]["text"].clone();
    assert_eq!(texts, "Kamera stála pevně.", "{cut}");
    assert!(cut["captions"]["captions"].to_string().contains("stála"), "{cut}");
    assert_eq!((&state["canvas"]["width"], &state["canvas"]["height"]), (&json!(1920), &json!(1080)), "{state}");
    assert!(state["tracks"].as_array().unwrap().iter().any(|t| t["name"] == "Captions"), "{state}");
    let history = c.call("list_history", json!({}));
    assert_eq!(history["versions"].as_array().unwrap().len(), versions + 1, "{history}");
    assert_eq!(history["versions"][0]["label"], "Rough cut", "{history}");
    let export = wait_job(&mut c, &cut["export"], Duration::from_secs(120), |_| false);
    assert_eq!(export["status"], "done", "{export}");
    assert!(c.dir.join("cut.mp4").is_file());
    c.finish();
}

/// A 4 s take whose words are stored as recognised, 0.8 s apart, and placed on the timeline by a
/// run. Words come from the store, so the file is never decoded and any bytes do. The client
/// must have a data directory of its own (`style: Some(..)`).
fn place_transcribed_take(c: &mut Client, said: &[&str], run_id: &Value) {
    let said: Vec<_> = said
        .iter()
        .enumerate()
        .map(|(i, text)| (*text, 200_000 + i as i64 * 800_000, 700_000 + i as i64 * 800_000))
        .collect();
    place_take(c, 4_000_000, &said, run_id);
}

/// A take of `duration_us` whose words (text, start, end) are stored and placed as above.
fn place_take(c: &mut Client, duration_us: i64, said: &[(&str, i64, i64)], run_id: &Value) {
    use nuzky_engine::{model::Asset, model::AssetKind, speech::Word};
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let path = c.dir.join("take.mov");
    std::fs::write(&path, b"take").unwrap();
    let asset = Asset {
        id: "take".into(),
        name: "take.mov".into(),
        path: path.to_string_lossy().into(),
        kind: AssetKind::Video,
        duration_us,
        width: 1080,
        height: 1920,
        fps: 30.0,
        has_audio: true,
        rotation: 0,
        mirror: false,
        credit: None,
        part: None,
        empty_shot: false,
        speech: None,
    };
    let words = said
        .iter()
        .map(|&(text, start_us, end_us)| Word { start_us, end_us, text: text.into(), probability: 0.9 })
        .collect();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "cs".into(),
        words,
        segments: vec![],
        alignment: None,
        heard: None,
    };
    store.put(&asset, &record).unwrap();
    let edits = json!([{"type":"addAssets","assets":[asset]},{"type":"addClip","assetId":"take"}]);
    c.call("apply_edits", json!({"run_id":run_id,"request_id":"place","edits":edits}));
}

fn main_clips(c: &mut Client) -> Vec<Value> {
    let ids = crate::every_clip(&c.call("get_state", json!({})));
    let state = c.call("get_state", ids);
    let main = state["tracks"].as_array().unwrap().iter().find(|t| t["id"] == "main").unwrap();
    main["clips"].as_array().unwrap().clone()
}

/// Each caption clip's id, text, and whether its timed words still spell it, so karaoke highlights it.
fn caption_clips(c: &mut Client) -> Vec<(String, String, bool)> {
    let ids = crate::every_clip(&c.call("get_state", json!({})));
    let state = c.call("get_state", ids);
    let track = state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap().clone();
    track["clips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|clip| {
            let text = clip["content"]["text"].as_str().unwrap().to_owned();
            let words = clip["content"]["words"].as_array().cloned().unwrap_or_default();
            let timed = words.iter().map(|w| w["text"].as_str().unwrap()).collect::<Vec<_>>().join(" ") == text;
            (clip["id"].as_str().unwrap().to_owned(), text, timed)
        })
        .collect()
}

fn caption_texts(c: &mut Client) -> Vec<String> {
    caption_clips(c).into_iter().map(|(_, text, _)| text).collect()
}

/// Czech captions translated into English by the agent become a captions track of their own: timed over the
/// sentences they translate, in a smaller look under the Czech, and out of reach of everything made from the
/// transcript, so making the Czech captions again or correcting a word that English also has leaves them as they
/// are. Translating again replaces them in their own look.
#[test]
fn captions_translate_into_a_track_of_their_own_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"English captions"}))["run_id"].clone();
    place_transcribed_take(&mut c, &["Dneska", "vám", "to", "ukážu.", "Titulky."], &run);
    c.call("build_captions", json!({"run_id": run}));
    let czech = caption_texts(&mut c);

    let read = c.call("translate_captions", json!({"language": "en"}));
    let sentences: Vec<&str> =
        read["sentences"].as_array().unwrap().iter().map(|s| s["text"].as_str().unwrap()).collect();
    assert_eq!(sentences, ["Dneska vám to ukážu.", "Titulky."]);
    assert_eq!(read["translation_track_id"], Value::Null);
    let translations = json!([{"i": 0, "text": "Today I want to show you."}, {"i": 1, "text": "Captions."}]);
    let write = |key: &Value, translations: &Value| json!({"language": "en", "run_id": run, "key": key, "translations": translations});
    assert!(c.error("translate_captions", write(&json!("stale"), &translations)).contains("CAPTIONS_CHANGED"));
    assert!(c.error("translate_captions", write(&read["key"], &json!([translations[0]]))).contains("missing [1]"));
    assert!(c.error("translate_captions", json!({"language": "xx"})).contains("INVALID_LANGUAGE"));
    let length = c.call("get_state", json!({}))["duration_us"].clone();
    let made = c.call("translate_captions", write(&read["key"], &translations));
    assert_eq!(c.call("get_state", json!({}))["duration_us"], length, "the last translation ends with the video");

    let tracks = |c: &mut Client| {
        let ids = crate::every_clip(&c.call("get_state", json!({})));
        c.call("get_state", ids)["tracks"].clone()
    };
    let english =
        |tracks: &Value| tracks.as_array().unwrap().iter().find(|t| t["translation"] == "en").unwrap().clone();
    let state = tracks(&mut c);
    let en = english(&state);
    assert_eq!((&en["id"], &en["name"]), (&made["track_id"], &json!("Captions")));
    let texts = |track: &Value| -> Vec<String> {
        track["clips"].as_array().unwrap().iter().map(|c| c["content"]["text"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(texts(&en), ["Today", "I want to show you.", "Captions."]);
    let first = &read["sentences"][0];
    let clips = en["clips"].as_array().unwrap();
    assert_eq!(clips[0]["startUs"], first["start_us"]);
    assert!(clips.iter().all(|clip| clip["content"]["words"].as_array().is_none_or(Vec::is_empty)));
    let cs = state.as_array().unwrap().iter().find(|t| t["name"] == "Captions" && t["translation"].is_null()).unwrap();
    let (cs_style, en_style) = (&cs["clips"][0]["content"]["style"], &clips[0]["content"]["style"]);
    let size = |style: &Value| style["fontSize"].as_f64().unwrap();
    assert!((size(en_style) - size(cs_style) * 0.7).abs() < 0.01, "{en_style} {cs_style}");
    let y = |clip: &Value| clip["content"]["transform"]["y"].as_f64().unwrap();
    assert!(y(&clips[0]) > y(&cs["clips"][0]), "English sits under the Czech");

    // Czech made again and a corrected Czech "to" leave the English "to" alone.
    c.call("build_captions", json!({"run_id": run}));
    assert_eq!(caption_texts(&mut c), czech);
    let transcript = c.call("get_transcript", json!({}));
    assert_eq!(transcript["words"][2]["text"], "to");
    let fixed = c.call(
        "correct_words",
        json!({"run_id": run, "transcript_key": transcript["transcript_key"],
            "corrections": [{"i": 2, "text": "tohle", "expected": "to"}]}),
    );
    assert_eq!(fixed["captions_changed"].as_array().unwrap().len(), 1);
    assert!(caption_texts(&mut c).iter().any(|t| t.contains("tohle")));
    assert_eq!(texts(&english(&tracks(&mut c))), texts(&en));

    // Translating again replaces the English in the look the user gave it.
    let restyle = json!([{"type": "restyleTrack", "trackId": en["id"], "style": {"color": "#ffd400"}}]);
    c.call("apply_edits", json!({"run_id": run, "request_id": "yellow", "edits": restyle}));
    let read = c.call("translate_captions", json!({"language": "en"}));
    assert_eq!(read["translation_track_id"], en["id"]);
    let again = json!([{"i": 0, "text": "Today I'll show you this."}, {"i": 1, "text": "The captions."}]);
    c.call("translate_captions", write(&read["key"], &again));
    let after = english(&tracks(&mut c));
    assert_eq!(after["id"], en["id"]);
    assert_eq!(texts(&after), ["Today I'll show you this.", "The captions."]);
    assert_eq!(after["clips"][0]["content"]["style"]["color"], "#ffd400");
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

/// An agent off by one word once overwrote "něco" instead of "natchne" with a current
/// transcript_key. `expected` names the word the agent means, so a shifted index changes nothing.
#[test]
fn correct_words_refuses_a_word_that_reads_otherwise_than_expected_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"fix a word"}));
    let run_id = run["run_id"].clone();
    place_transcribed_take(&mut c, &["Mikrofon", "něco", "natchne", "nejblíž."], &run_id);
    c.call("build_captions", json!({"run_id":run_id}));
    let transcript = c.call("get_transcript", json!({}));
    let key = transcript["transcript_key"].clone();
    let before = (c.call("get_state", json!({}))["revision"].clone(), caption_texts(&mut c));
    let unchanged = |c: &mut Client| {
        assert_eq!((c.call("get_state", json!({}))["revision"].clone(), caption_texts(c)), before);
        assert_eq!(c.call("get_transcript", json!({})), transcript);
    };
    let refused = |c: &mut Client, args: Value| {
        let error: Value = serde_json::from_str(&c.error("correct_words", args)).unwrap();
        error["error"].as_str().unwrap().to_owned()
    };

    let shifted =
        json!({"run_id":run_id,"transcript_key":key,"corrections":[{"i":1,"text":"nadchne","expected":"natchne"}]});
    assert_eq!(
        refused(&mut c, shifted),
        r#"WORD_MISMATCH: word 1 reads "něco", expected "natchne"; read get_transcript again"#
    );
    unchanged(&mut c);
    let mixed = json!({"run_id":run_id,"transcript_key":key,"corrections":[
        {"i":0,"text":"Mikrofón","expected":"Mikrofon"},{"i":3,"text":"nejbližší.","expected":"natchne"}]});
    assert!(refused(&mut c, mixed).starts_with("WORD_MISMATCH: word 3"));
    unchanged(&mut c);

    // Compared after trimming; a retry finishes the call although the word reads otherwise now.
    let right = json!({"run_id":run_id,"request_id":"nadchne","transcript_key":key,
        "corrections":[{"i":2,"text":"nadchne","expected":" natchne "}]});
    let fixed = c.call("correct_words", right.clone());
    assert_eq!(fixed["words"], json!([{"i":2,"before":"natchne","after":"nadchne"}]));
    assert_eq!(c.call("correct_words", right), fixed);
    assert!(caption_texts(&mut c).iter().any(|t| t.contains("nadchne")));

    let key = fixed["transcript_key"].clone();
    let original =
        json!({"run_id":run_id,"transcript_key":key,"corrections":[{"i":2,"text":"nadchne!","expected":"natchne"}]});
    assert!(refused(&mut c, original).starts_with(r#"WORD_MISMATCH: word 2 reads "nadchne""#));
    // The first word of a sentence stands for the word expected in it.
    let again =
        json!({"run_id":run_id,"transcript_key":key,"corrections":[{"i":0,"text":"nadchne!","expected":"nadchne"}]});
    let fixed = c.call("correct_words", again);
    assert_eq!(fixed["words"], json!([{"i":2,"before":"nadchne","after":"nadchne!"}]));

    let unchecked =
        json!({"run_id":run_id,"transcript_key":fixed["transcript_key"],"corrections":[{"i":1,"text":"něco,"}]});
    assert_eq!(c.call("correct_words", unchecked)["words"], json!([{"i":1,"before":"něco","after":"něco,"}]));
    let words: Vec<_> = c.call("get_transcript", json!({}))["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(words, ["Mikrofon", "něco,", "nadchne!", "nejblíž."]);
    c.call("end_run", json!({"run_id":run_id,"action":"keep"}));
    c.finish();
}

fn correct_second_word(c: &mut Client, run: &Value, text: &str) -> Value {
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    c.call("correct_words", json!({"run_id":run["run_id"],"transcript_key":key,"corrections":[{"i":1,"text":text}]}))
}

/// "Tak Vzal bys ji? nebo ne." with "Vzal bys ji?" one recognised word, its parts over two captions.
fn split_word_over_two_captions(c: &mut Client) -> (Value, Vec<String>) {
    let run = c.call("begin_run", json!({"label":"fix a word"}));
    place_transcribed_take(c, &["Tak", "vzalbysi", "nebo", "ne."], &run["run_id"]);
    correct_second_word(c, &run, "Vzal bys ji?");
    c.call("build_captions", json!({"run_id":run["run_id"],"max_words":2}));
    assert_eq!(caption_texts(c), ["Tak", "Vzal bys", "ji?", "nebo ne."]);
    (run, caption_clips(c).into_iter().map(|(id, ..)| id).collect())
}

#[test]
fn a_part_typed_over_by_hand_is_never_overwritten_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let (run, built) = split_word_over_two_captions(&mut c);
    let edits = json!([{"type":"updateClip","clipId":built[2],"text":"JI!!!"}]);
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"shout","edits":edits}));
    let fixed = correct_second_word(&mut c, &run, "Vzala bys jí?");
    assert_eq!(fixed["captions_changed"], json!([]));
    let mut kept = vec![built[1].clone(), built[2].clone()];
    kept.sort();
    assert_eq!(fixed["captions_kept"], json!(kept));
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzal bys", "JI!!!", "nebo ne."]);
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
}

/// A 12 s talk of three sentences of four 0.4 s tone "words", the middle sentence 12 dB louder,
/// with its words stored as if recognised.
#[test]
fn emphasis_suggests_and_apply_zooms_punches_in_as_one_undo_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let mut c = Client::start(true, None, Some(None));
    let mut samples = vec![0i16; 12 * 48_000];
    let mut words = Vec::new();
    for sentence in 0..3i64 {
        for word in 0..4i64 {
            let start = 1_000_000 + sentence * 4_000_000 + word * 500_000;
            let level = if sentence == 1 { 0.4 } else { 0.1 };
            let first = (start * 48 / 1000) as usize;
            for (i, sample) in samples[first..first + 19_200].iter_mut().enumerate() {
                *sample = (level * (i as f64 * 440.0 / 48_000.0 * std::f64::consts::TAU).sin() * 32_767.0) as i16;
            }
            let end = if word == 3 { "." } else { "" };
            words.push(json!({"start_us": start, "end_us": start + 400_000, "text": format!(" w{sentence}{word}{end}"), "probability": 0.9}));
        }
    }
    let wav = c.dir.join("speech.wav");
    std::fs::write(&wav, wav_bytes(&samples)).unwrap();
    let video = c.dir.join("talk.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=360x640:r=30:d=12", "-i"])
        .arg(&wav)
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(&video)
        .status()
        .expect("ffmpeg makes the test video");
    assert!(status.success());

    let run = c.call("begin_run", json!({"label":"place"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[video]}))["asset_ids"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run["run_id"],"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}),
    );
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    assert!(c.error("analyze", json!({"kind":"emphasis"})).contains("TRANSCRIPT_MISSING"));
    let asset: nuzky_engine::model::Asset =
        serde_json::from_value(c.call("get_state", json!({}))["assets"][0].clone()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "cs".into(),
        words: serde_json::from_value(json!(words)).unwrap(),
        segments: vec![],
        alignment: None,
        heard: None,
    };
    store.put(&asset, &record).unwrap();

    // Words stored earlier, no sound prepared and no app to prepare it: the call does.
    let found = c.call("analyze", json!({"kind":"emphasis"}));
    assert_eq!(found, c.call("analyze", json!({"kind":"emphasis"})), "the same words and sound gave another result");
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    assert_eq!(found["transcript_key"], key);
    // The loud sentence; the hook is less than 5 s before it, and 12 s allow one zoom.
    let zooms = found["zooms"].as_array().unwrap();
    assert_eq!(zooms.len(), 1, "{found}");
    assert_eq!(
        (zooms[0]["from"].clone(), zooms[0]["to"].clone(), zooms[0]["text"].clone()),
        (json!(4), json!(7), json!("w10 w11 w12 w13."))
    );
    assert_eq!((zooms[0]["score"].clone(), zooms[0]["scale"].clone()), (json!(0.6), json!(1.24)));

    let run = c.call("begin_run", json!({"label":"zoom"}));
    let stale = json!({"run_id":run["run_id"],"transcript_key":"stale","zooms":[{"from":4,"to":7,"scale":1.24}]});
    assert!(c.error("apply_zooms", stale).contains("SPEECH_CHANGED"));
    let args = json!({"run_id":run["run_id"],"request_id":"zoom","transcript_key":key,"zooms":[{"from":4,"to":7,"scale":1.24}]});
    let applied = c.call("apply_zooms", args.clone());
    assert_eq!(applied["ranges"], json!([{"startUs": 4_850_000, "endUs": 7_050_000, "scale": 1.24}]));
    assert_eq!(applied["skipped"], json!([]));
    // A retry gives the same answer without zooming again; other zooms under the same id are refused.
    assert_eq!(c.call("apply_zooms", args.clone()), applied);
    let mut other = args;
    other["zooms"][0]["scale"] = json!(1.3);
    assert!(c.error("apply_zooms", other).contains("REQUEST_CONFLICT"));
    let state = c.call("get_state", json!({}));
    let main: Vec<(i64, f64)> = state["tracks"][0]["clips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|clip| (clip["startUs"].as_i64().unwrap(), clip["content"]["transform"]["scale"].as_f64().unwrap_or(1.0)))
        .collect();
    assert_eq!(main.iter().map(|m| m.0).collect::<Vec<_>>(), [0, 4_850_000, 7_050_000]);
    assert!((main[1].1 - 1.24).abs() < 1e-6 && main[0].1 == 1.0 && main[2].1 == 1.0, "{main:?}");
    assert_eq!(c.call("get_transcript", json!({}))["transcript_key"], applied["transcript_key"]);
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    // One undo takes the whole run back.
    c.call("undo_run", json!({"run_id":run["run_id"]}));
    assert_eq!(c.call("get_state", json!({}))["tracks"][0]["clips"].as_array().unwrap().len(), 1);
    assert!(
        c.error("apply_zooms", json!({"run_id":"none","transcript_key":key,"zooms":[{"from":4,"to":7,"scale":1.2}]}))
            .contains("INVALID_RUN")
    );
    c.finish();
}

#[test]
#[ignore = "Requires tmp-test/speech.wav and installed small, Silero and English word timing models; run with scripts/isolated.sh"]
fn transcribe_edit_and_caption_real_media_over_stdio() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut c = Client::new(true);
    let media = c.dir.join("long-speech.mp4");
    assert!(
        Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(root.join("tmp-test/speech.wav"))
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=s=16x16:r=1",
                "-af",
                "aresample=16000,apad=whole_dur=16,aloop=loop=7:size=256000",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-shortest"
            ])
            .arg(&media)
            .status()
            .unwrap()
            .success()
    );
    let run = c.call("begin_run", json!({"label":"import"}));
    let assets = c.call("import_media", json!({"run_id":run["run_id"],"paths":[media]}));
    let asset_id = &assets["asset_ids"][0];
    c.call(
        "apply_edits",
        json!({"run_id":run["run_id"],"request_id":"place","edits":[{"type":"addClip","assetId":asset_id}]}),
    );
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    let job = c.call("transcribe", json!({"asset_ids":[asset_id],"model":"small"}));
    let deadline = std::time::Instant::now() + Duration::from_secs(600);
    let (mut recognising, mut measuring, mut estimate) = (false, false, false);
    let mut previous = 0.0;
    loop {
        let status = c.call("job", json!({"job_id":job["job_id"],"action":"wait","timeout_s":1}));
        eprintln!("job progress: {status}");
        if status["status"] == "running" {
            let progress = status["progress"].as_f64().unwrap_or(0.0);
            assert!(progress >= previous, "progress went backwards: {status}");
            previous = progress;
            recognising |= status["phase"] == "transcribing" && progress > 0.0 && progress < 0.5;
            measuring |= status["phase"] == "measuring_word_times" && progress > 0.5 && progress < 1.0;
            estimate |= status["remaining_s"].as_u64().is_some();
        }
        if status["status"] == "done" {
            // The English word timing model from scripts/fixtures.sh measured the words.
            assert_eq!(status["result"]["assets"][0]["word_times"], "measured", "{status}");
            break;
        }
        assert_eq!(status["status"], "running", "{status}");
        assert!(std::time::Instant::now() < deadline, "transcription timed out");
    }
    assert!(
        recognising && measuring && estimate,
        "recognising={recognising}, measuring={measuring}, estimate={estimate}"
    );
    let at = std::time::Instant::now();
    assert_eq!(c.call("job", json!({"job_id":job["job_id"],"action":"wait"}))["status"], "done");
    assert!(at.elapsed() < Duration::from_millis(250));
    let transcript = c.call("get_transcript", json!({}));
    assert!(transcript["words"].as_array().unwrap().len() >= 2);
    assert_eq!(transcript["untranscribed"], json!([]));
    let run = c.call("begin_run", json!({"label":"words and captions"}));
    let args =
        json!({"run_id":run["run_id"],"transcript_key":transcript["transcript_key"],"delete":[[0,0]],"dry_run":true});
    let preview = c.call("edit_transcript", args.clone());
    assert_eq!(c.call("get_transcript", json!({}))["transcript_key"], transcript["transcript_key"]);
    let mut args = args;
    args["dry_run"] = json!(false);
    let edited = c.call("edit_transcript", args);
    assert_eq!(preview["duration_us"], edited["duration_us"]);
    let captions = c.call("build_captions", json!({"run_id":run["run_id"]}));
    assert!(captions["caption_count"].as_u64().unwrap() > 0);
    // Rebuilt as karaoke: each caption keeps its spoken words, which spell its text.
    assert!(
        c.error("build_captions", json!({"run_id":run["run_id"],"style_preset":"unknown_caption_package"}))
            .contains("karaoke")
    );
    let karaoke = c.call("build_captions", json!({"run_id":run["run_id"],"style_preset":"karaoke"}));
    // Captions break by the look's width, so their number may differ.
    assert!(karaoke["caption_count"].as_u64().unwrap() > 0);
    let ids = crate::every_clip(&c.call("get_state", json!({})));
    let state = c.call("get_state", ids);
    let track = state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap();
    for clip in track["clips"].as_array().unwrap() {
        let content = &clip["content"];
        assert_eq!(content["style"]["highlight"], "#ffe14d", "{content}");
        let words: Vec<&str> =
            content["words"].as_array().unwrap().iter().map(|w| w["text"].as_str().unwrap()).collect();
        assert_eq!(words.join(" "), content["text"].as_str().unwrap());
    }
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    let slot = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(nuzky_analysis::models_dir().join(".recognition.lock"))
        .unwrap();
    slot.lock().unwrap();
    let job = c.call("transcribe", json!({"asset_ids":[asset_id],"model":"small"}));
    c.send(json!({"jsonrpc":"2.0", "id":99999, "method":"tools/call", "params":{"name":"job", "arguments":{"job_id":job["job_id"],"action":"wait","timeout_s":30}}}));
    std::thread::sleep(Duration::from_millis(50));
    let closed = std::time::Instant::now();
    c.finish();
    // rmcp would otherwise give a call in flight 5 s after its input ends.
    assert!(closed.elapsed() < Duration::from_secs(2), "wait held stdio shutdown open: {:?}", closed.elapsed());
}

/// Windows finds the empty vulkan-1.dll beside this copy of the CLI before the graphics driver's and cannot load it,
/// as on a computer without a Vulkan driver. Nuzky still starts and recognises speech, on the processor.
#[cfg(windows)]
#[test]
#[ignore = "Requires tmp-test/talk.mp4 and the small, Silero and English word timing models from scripts/fixtures.sh"]
fn recognises_speech_without_a_vulkan_loader() {
    let root = dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let fixtures = root.join("tmp-test/xdg/data/nuzky/models");
    let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
    let models = dir.join("data/nuzky/models");
    std::fs::create_dir_all(&models).unwrap();
    for file in ["ggml-small.bin", nuzky_analysis::VAD_MODEL, "wav2vec2-base-960h.gguf"] {
        std::fs::hard_link(fixtures.join(file), models.join(file))
            .or_else(|_| std::fs::copy(fixtures.join(file), models.join(file)).map(|_| ()))
            .unwrap();
    }
    let binary = dir.join("nuzky.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_nuzky"), &binary).unwrap();
    std::fs::write(dir.join("vulkan-1.dll"), b"").unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Original")).unwrap()).unwrap();
    let mut c = Client::spawn_binary(&binary, dir, &project, true, Some(None), &[]);
    let run = c.call("begin_run", json!({"label":"import"}));
    let ids =
        c.call("import_media", json!({"run_id":run["run_id"],"paths":[root.join("tmp-test/talk.mp4")]}))["asset_ids"]
            .clone();
    c.call(
        "apply_edits",
        json!({"run_id":run["run_id"],"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}),
    );
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    let job = c.call("transcribe", json!({"asset_ids":ids,"model":"small","language":"en"}));
    let done = wait_job(&mut c, &job, Duration::from_secs(600), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let transcript = c.call("get_transcript", json!({}));
    let words: Vec<String> = transcript["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["text"].as_str().unwrap().trim().trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .collect();
    assert!(words.contains(&"channel".into()) && words.contains(&"captions".into()), "{words:?}");
    c.finish();
}

#[test]
fn get_waveform_shows_what_a_cut_threw_away_over_stdio() {
    use base64::Engine as _;
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let mut c = Client::start(true, None, Some(None));
    let mut samples = vec![0i16; 4 * 48_000];
    let mut words = Vec::new();
    for (word, start) in [1_000_000i64, 1_600_000, 2_100_000, 3_000_000].into_iter().enumerate() {
        let first = (start * 48 / 1000) as usize;
        for (i, sample) in samples[first..first + 19_200].iter_mut().enumerate() {
            *sample = (0.5 * (i as f64 * 440.0 / 48_000.0 * std::f64::consts::TAU).sin() * 32_767.0) as i16;
        }
        words.push(json!({"start_us":start,"end_us":start + 400_000,"text":format!(" w{word}"),"probability":0.9}));
    }
    let wav = c.dir.join("speech.wav");
    std::fs::write(&wav, wav_bytes(&samples)).unwrap();
    let video = c.dir.join("talk.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=360x640:r=30:d=4", "-i"])
        .arg(&wav)
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(&video)
        .status()
        .expect("ffmpeg makes the test video");
    assert!(status.success());
    let run = c.call("begin_run", json!({"label":"place"}))["run_id"].clone();
    let asset_id = c.call("import_media", json!({"run_id":run,"paths":[video]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":asset_id}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let asset: nuzky_engine::model::Asset =
        serde_json::from_value(c.call("get_state", json!({}))["assets"][0].clone()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    store
        .put(
            &asset,
            &Record {
                version: VERSION,
                fingerprint: store.fingerprint(&asset).unwrap(),
                duration_us: asset.duration_us,
                model: "fixture".into(),
                language: "cs".into(),
                words: serde_json::from_value(json!(words)).unwrap(),
                segments: vec![],
                alignment: None,
                heard: None,
            },
        )
        .unwrap();
    let run = c.call("begin_run", json!({"label":"cut and change speed"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"cut","edits":[
        {"type":"rippleDeleteRanges","ranges":[{"startUs":1_200_000,"endUs":1_800_000}]}]}),
    );
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][1]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"split","edits":[
        {"type":"splitClip","clipId":clip,"atUs":1_950_000}]}),
    );
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][2]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"speed","edits":[
        {"type":"updateClip","clipId":clip,"speed":2.0}]}),
    );
    c.call("end_run", json!({"run_id":run,"action":"keep"}));

    let args = json!({"range_us":[500_000,2_000_000],"width":800});
    let result = c.rpc("tools/call", json!({"name":"get_waveform","arguments":args}));
    assert_ne!(result["result"]["isError"], true, "{result}");
    let content = &result["result"]["content"];
    let info: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(info["cuts"], json!([{"t_us":1_200_000,"split_words":["w0","w1"]}]), "{info}");
    assert_eq!(info["untranscribed"], json!([]));
    assert_eq!(info["range_us"], json!([500_000, 2_000_000]));
    assert_eq!(content[1]["mimeType"], "image/png");
    let bytes = base64::prelude::BASE64_STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
    let (frame, rgba) = decode_png(&bytes);
    assert_eq!((frame.width, frame.height), (800, 216));
    let each = c.rpc("tools/call", json!({"name":"get_waveform","arguments":{"each_cut":true}}));
    let pictures = each["result"]["content"].as_array().unwrap();
    let listed: Value = serde_json::from_str(pictures[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(listed["cuts"][0], json!({"t_us":1_200_000,"range_us":[200_000,2_200_000],"split_words":["w0","w1"]}));
    assert_eq!(listed["next_from_us"], Value::Null, "{listed}");
    assert_eq!(pictures.len(), listed["cuts"].as_array().unwrap().len() + 1);
    let first = base64::prelude::BASE64_STANDARD.decode(pictures[1]["data"].as_str().unwrap()).unwrap();
    assert_eq!(decode_png(&first).0.width, 600);
    assert!(c.error("get_waveform", json!({})).contains("INVALID_ARGUMENTS"));

    // 1.5 s heard plus the 0.6 s skipped source, shown once between the two cut lines.
    let x = |offset_us: i64| (offset_us as f64 / 2_100_000.0 * f64::from(frame.width)).round() as u32;
    let (left, right) = (x(700_000), x(1_300_000));
    for expected in [left, right] {
        assert!(
            (expected - 2..=expected + 2)
                .any(|x| (16..156).all(|y| pixel(&rgba, frame.width, x, y) == [0xff, 0x9f, 0x0a])),
            "no solid cut line near x={expected}"
        );
    }
    for y in [86 - 40, 86, 86 + 40] {
        assert_eq!(pixel(&rgba, frame.width, left - 10, y), [0x29, 0x97, 0xff], "heard w0 at y={y}");
        assert_eq!(pixel(&rgba, frame.width, left + 10, y), [0x6e, 0x6e, 0x75], "thrown w0 at y={y}");
    }
    assert!(
        [[0x0c, 0x0c, 0x0e], [0x2c, 0x2c, 0x30]].contains(&pixel(&rgba, frame.width, left + 10, 20)),
        "shade above the thrown waveform"
    );
    let silence = x(1_000_000);
    assert_eq!(pixel(&rgba, frame.width, silence, 86), [0x6e, 0x6e, 0x75]);
    assert!(
        (16u32..156)
            .filter(|y| y.abs_diff(86) > 2)
            .all(|y| pixel(&rgba, frame.width, silence, y) != [0x6e, 0x6e, 0x75]),
        "the discarded silence between w0 and w1 has a tall waveform"
    );
    c.finish();
}

/// 14 s of known pictures: three still patterns cut at 4 s and 8 s, moving footage from 12 s, and
/// silence with a loud tone from 6 s to 7 s; music on its own track sounds from 12.5 s to 13.5 s.
#[test]
fn activity_and_changes_find_what_happens_and_page_without_repeats_over_stdio() {
    let mut c = Client::new(true);
    let video = c.dir.join("scenes.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i", "smptebars=s=360x640:r=30:d=4"])
        .args(["-f", "lavfi", "-i", "rgbtestsrc=s=360x640:r=30:d=4"])
        .args(["-f", "lavfi", "-i", "colorchart=r=30:d=4"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=360x640:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "aevalsrc=if(between(t\\,6\\,7)\\,0.5*sin(2*PI*1000*t)\\,0):s=48000:d=14"])
        .args(["-filter_complex", "[0:v]setsar=1[a];[1:v]setsar=1[b];[2:v]scale=360:640,setsar=1[c];[3:v]setsar=1[d];[a][b][c][d]concat=n=4,format=yuv420p[v]"])
        .args(["-map", "[v]", "-map", "4:a", "-c:v", "libx264", "-preset", "ultrafast", "-g", "30", "-c:a", "aac"])
        .arg(&video)
        .status()
        .expect("ffmpeg makes the test video");
    assert!(status.success());
    let music = c.dir.join("music.wav");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=1"])
        .arg(&music)
        .status()
        .expect("ffmpeg makes the music");
    assert!(status.success());
    let run = c.call("begin_run", json!({"label":"place"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[video, music]}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},{"type":"addClip","assetId":ids[1],"startUs":12_500_000}]);
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"place","edits":edits}));
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));

    // One point per 0.25 s, so every cut lands on a point.
    let mut activity = c.call("activity", json!({"points": 56}));
    if activity["status"] == "running" {
        activity = wait_job(&mut c, &activity, Duration::from_secs(120), |_| false)["result"].clone();
    }
    assert_eq!((activity["points"].clone(), activity["step_us"].clone()), (json!(56), json!(250_000)), "{activity}");
    let peaks = |signal: &str| -> Vec<(i64, f64)> {
        activity["peaks"][signal]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p["t_us"].as_i64().unwrap(), p["value"].as_f64().unwrap()))
            .collect()
    };
    let mut cuts = peaks("change");
    cuts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut strongest: Vec<i64> = cuts.iter().take(3).map(|p| p.0).collect();
    strongest.sort();
    assert_eq!(strongest, [4_000_000, 8_000_000, 12_000_000], "{activity}");
    assert!(cuts[2].1 >= 18.0, "a cut scores like a scene cut: {activity}");
    let change = activity["change"].as_array().unwrap();
    assert!(
        change[1..16].iter().chain(&change[17..32]).all(|v| v.as_f64().unwrap() < 1.0),
        "stills do not change: {activity}"
    );
    let moving = peaks("motion");
    assert!(!moving.is_empty() && moving.iter().all(|p| p.0 >= 12_000_000), "{activity}");
    // The tone in the video and the music, whose sound the call prepares itself.
    let loud: Vec<bool> = peaks("loudness_db").iter().map(|p| (6_000_000..7_000_000).contains(&p.0)).collect();
    assert_eq!(loud, [true, false], "{activity}");
    assert!(peaks("loudness_db")[1].0 >= 12_500_000 && peaks("loudness_db")[1].0 < 13_500_000, "{activity}");
    assert!(activity["loudness_db"][4].as_f64().unwrap() < -60.0, "{activity}");

    // A frame per still and one after each cut; the rest looks the same and is skipped.
    let frames = |c: &mut Client, args: Value| {
        let result = c.rpc("tools/call", json!({"name":"inspect_frames","arguments":args}));
        assert_ne!(result["result"]["isError"], true, "{result}");
        let content = result["result"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2, "one sheet with the frames: {result}");
        assert_eq!(content[1]["mimeType"], "image/png");
        serde_json::from_str::<Value>(content[0]["text"].as_str().unwrap()).unwrap()
    };
    let stills = frames(&mut c, json!({"sample":"changes","range_us":[0, 12_000_000],"width":96}));
    assert_eq!(stills["times_us"], json!([0, 4_000_000, 8_000_000]), "{stills}");
    assert_eq!((stills["skipped"].clone(), stills["next"].clone()), (json!(45), Value::Null), "{stills}");
    // One frame a page: the cursor carries the kept frames, so no page repeats the one before.
    let mut pages =
        vec![frames(&mut c, json!({"sample":"changes","range_us":[0, 12_000_000],"max_frames":1,"width":96}))];
    while let Some(next) = pages.last().unwrap()["next"].as_str().map(str::to_owned) {
        assert!(pages.len() < 5, "{pages:?}");
        pages.push(frames(&mut c, json!({"sample":"changes","cursor":next,"max_frames":1,"width":96})));
    }
    let paged: Vec<Value> = pages.iter().flat_map(|p| p["times_us"].as_array().unwrap().clone()).collect();
    assert_eq!(json!(paged), stills["times_us"]);
    assert_eq!(pages.iter().map(|p| p["skipped"].as_u64().unwrap()).sum::<u64>(), 45);
    // Given times still render exactly those frames.
    let given = frames(&mut c, json!({"times_us":[0, 4_500_000],"width":96}));
    assert_eq!(given["times_us"], json!([0, 4_500_000]));
    assert!(given.get("next").is_none() && given.get("skipped").is_none());

    let cursor = pages[0]["next"].as_str().unwrap().to_owned();
    let mixed = c.error("inspect_frames", json!({"sample":"changes","cursor":cursor,"range_us":[0, 1_000_000]}));
    assert!(mixed.contains("INVALID_ARGUMENTS"), "{mixed}");
    assert!(c.error("inspect_frames", json!({"times_us":[0],"range_us":[0, 1_000_000]})).contains("INVALID_ARGUMENTS"));
    assert!(c.error("activity", json!({"range_us":[20_000_000, 30_000_000]})).contains("INVALID_RANGE"));
    let run = c.call("begin_run", json!({"label":"rename"}));
    c.call(
        "apply_edits",
        json!({"run_id":run["run_id"],"request_id":"rename","edits":[{"type":"renameProject","name":"Renamed"}]}),
    );
    let stale = c.error("inspect_frames", json!({"sample":"changes","cursor":cursor}));
    assert!(stale.contains("STALE_REVISION"), "{stale}");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
}

/// 16-bit mono WAV at 48 kHz: the RIFF header, the format chunk and the samples.
fn wav_bytes(samples: &[i16]) -> Vec<u8> {
    let mut bytes = b"RIFF".to_vec();
    bytes.extend_from_slice(&(36 + samples.len() as u32 * 2).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    for field in [16u32, 1 | (1 << 16), 48_000, 96_000, 2 | (16 << 16)] {
        bytes.extend_from_slice(&field.to_le_bytes());
    }
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(samples.len() as u32 * 2).to_le_bytes());
    bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    bytes
}

/// Polls a job until `done` says it is finished or `timeout` passes; returns the last state.
fn wait_job(c: &mut Client, job: &Value, timeout: Duration, done: impl Fn(&Value) -> bool) -> Value {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let status = c.call("job", json!({"job_id": job["job_id"], "action": "get"}));
        if done(&status) || status["status"] != "running" {
            return status;
        }
        assert!(std::time::Instant::now() < deadline, "job took too long: {status}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A still on the main track, so the timeline has a picture.
fn place_still(c: &mut Client) {
    let image = c.dir.join("still.ppm");
    std::fs::write(&image, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
    let run = c.call("begin_run", json!({"label":"still"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[image]}))["asset_ids"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run["run_id"],"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}),
    );
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
}

/// A push-in on one clip and one over a "sentence" across a cut, with no keyframes to work out:
/// clips that already move are named, not changed, and one undo takes the run back.
#[test]
fn apply_motion_moves_clips_on_a_smooth_curve_and_skips_keyed_ones_over_stdio() {
    let mut c = Client::new(true);
    let tools = c.rpc("tools/list", json!({}));
    let tool = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "apply_motion").unwrap();
    assert_eq!(tool["inputSchema"]["required"], json!(["run_id", "kind", "strength"]));
    let image = c.dir.join("still.ppm");
    std::fs::write(&image, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
    let run = c.call("begin_run", json!({"label":"motion"}))["run_id"].clone();
    let asset = c.call("import_media", json!({"run_id":run,"paths":[image]}))["asset_ids"][0].clone();
    let edits = json!([{"type":"addClip","assetId":asset},{"type":"addClip","assetId":asset}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    let clips = |c: &mut Client| c.call("get_state", json!({}))["tracks"][0]["clips"].as_array().unwrap().clone();
    let (first, second) = {
        let placed = clips(&mut c);
        (placed[0]["id"].clone(), placed[1]["id"].clone())
    };

    let pushed = c.call("apply_motion", json!({"run_id":run,"clip_id":first,"kind":"pushIn","strength":0.1}));
    assert_eq!((&pushed["changed"], &pushed["skipped"]), (&json!([first]), &json!([])));
    let keys = clips(&mut c)[0]["keyframes"].clone();
    assert_eq!(
        keys.as_array().unwrap().iter().map(|k| (k["tUs"].clone(), k["ease"].clone())).collect::<Vec<_>>(),
        [(json!(0), json!("smooth")), (json!(3_000_000), json!("smooth"))]
    );
    assert_eq!(keys[0]["transform"]["scale"], 1.0);
    assert!((keys[1]["transform"]["scale"].as_f64().unwrap() - 1.1).abs() < 1e-6, "{keys}");

    // The same move on a curve of its own, one that overshoots; a curve that turns back in time is refused.
    let curved = |curve: Value| {
        let mut keys = keys.clone();
        keys[0]["ease"] = json!({"curve": curve});
        json!([{"type":"setKeyframes","clipId":first,"keyframes":keys}])
    };
    let refused =
        c.error("apply_edits", json!({"run_id":run,"request_id":"back","edits":curved(json!([1.2, 0, 0.5, 1]))}));
    assert!(refused.contains("x from 0 to 1 and y from -0.6 to 1.6"), "{refused}");
    let overshoot = json!([0.25, 1.5, 0.5, 1]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"curve","edits":curved(overshoot.clone())}));
    assert_eq!(clips(&mut c)[0]["keyframes"][0]["ease"], json!({"curve": overshoot}));
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"smooth","edits":[
        {"type":"setKeyframes","clipId":first,"keyframes":keys}]}),
    );

    let pushed_keys = keys;
    // A "sentence" from 2.5 s to 3.5 s: the first clip already moves; the second gets the move
    // from the start of the range, before the clip, so it starts halfway into it at the cut.
    let sentence = c
        .call("apply_motion", json!({"run_id":run,"range_us":[2_500_000, 3_500_000],"kind":"kenBurns","strength":0.1}));
    assert_eq!((&sentence["changed"], &sentence["skipped"]), (&json!([second]), &json!([first])));
    let keys = clips(&mut c)[1]["keyframes"].clone();
    assert_eq!((&keys[0]["tUs"], &keys[1]["tUs"]), (&json!(-500_000), &json!(500_000)));
    assert!((keys[1]["transform"]["scale"].as_f64().unwrap() - 1.1).abs() < 1e-6, "{keys}");
    assert_eq!(clips(&mut c)[0]["keyframes"], pushed_keys, "the clip that already moved keeps its motion");

    let wrong = c.error("apply_motion", json!({"run_id":run,"clip_id":first,"kind":"pushIn","strength":10}));
    assert!(wrong.contains("strength"), "{wrong}");
    let outside = c.error(
        "apply_motion",
        json!({"run_id":run,"range_us":[9_000_000, 10_000_000],"kind":"pullOut","strength":0.1}),
    );
    assert!(outside.contains("No video or image clip"), "{outside}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.call("undo_run", json!({"run_id":run}));
    assert!(clips(&mut c).is_empty());
    c.finish();
}

#[test]
fn reframe_names_missing_models_without_changing_the_project_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    place_still(&mut c);
    let run = c.call("begin_run", json!({"label":"reframe"}))["run_id"].clone();
    let before = std::fs::read(c.dir.join("project.nuzky")).unwrap();
    let revision = c.call("get_state", json!({}))["revision"].clone();
    let error = c.error("reframe", json!({"run_id":run,"format":"9:16"}));
    assert!(error.contains("MODEL_MISSING") && error.contains("yunet-2026may.onnx"), "{error}");
    let invalid = c.error("reframe", json!({"run_id":run,"format":"16:9"}));
    assert!(invalid.contains("INVALID_ARGUMENTS"), "{invalid}");
    assert_eq!(c.call("get_state", json!({}))["revision"], revision);
    assert_eq!(std::fs::read(c.dir.join("project.nuzky")).unwrap(), before);
    assert!(!c.dir.join("data/nuzky/models").exists());
    c.finish();
}

/// A 160 px test pattern crossing a textured wide picture, followed onto a vertical canvas inside a run: the clip fills
/// the canvas and moves with keyframes, the whole change undoes with the run, and a picture that just fills its canvas
/// or a box off the picture is refused without touching the project.
#[test]
fn follow_object_keeps_a_crossing_pattern_in_a_vertical_frame_and_undoes_with_the_run_over_stdio() {
    let mut c = Client::new(true);
    let wide = c.dir.join("crossing.mp4");
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=gray:s=640x360:r=30:d=4,geq=lum='128+50*sin(X/9)*cos(Y/13)':cb=128:cr=128")
        .args(["-f", "lavfi", "-i", "testsrc2=s=80x80:r=30:d=4", "-filter_complex", "[0][1]overlay=x='60+100*t':y=140"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
        .arg(&wide)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let import = c.call("begin_run", json!({"label":"import"}))["run_id"].clone();
    let asset = c.call("import_media", json!({"run_id":import,"paths":[wide]}))["asset_ids"][0].clone();
    c.call(
        "apply_edits",
        json!({"run_id":import,"request_id":"place","edits":[
            {"type":"setCanvas","width":640,"height":360}, {"type":"addClip","assetId":asset}
        ]}),
    );
    c.call("end_run", json!({"run_id":import,"action":"keep"}));
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    // At 1 s the pattern's corner is at (160, 140) of the 640×360 picture.
    let at_one = json!([0.25, 140.0 / 360.0, 0.125, 80.0 / 360.0]);

    let run = c.call("begin_run", json!({"label":"follow"}))["run_id"].clone();
    let before = std::fs::read(c.dir.join("project.nuzky")).unwrap();
    let job = c.call("follow_object", json!({"run_id":run,"clip_id":clip,"at_us":1_000_000,"box":at_one}));
    let done = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    assert_eq!(done["status"], "failed", "a picture that just fills its canvas has no room: {done}");
    assert!(done["error"].as_str().unwrap().contains("NO_ROOM"), "{done}");
    let job =
        c.call("follow_object", json!({"run_id":run,"clip_id":clip,"at_us":1_000_000,"box":[1.2, 0.2, 0.1, 0.1]}));
    let done = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    assert!(done["error"].as_str().unwrap().contains("INVALID_ARGUMENTS"), "{done}");
    assert_eq!(std::fs::read(c.dir.join("project.nuzky")).unwrap(), before);

    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"tall","edits":[{"type":"setCanvas","width":360,"height":640}]}),
    );
    let job = c.call("follow_object", json!({"run_id":run,"clip_id":clip,"at_us":1_000_000,"box":at_one}));
    let done = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let state = c.call("get_state", json!({}));
    let followed = &state["tracks"][0]["clips"][0];
    assert_eq!(done["result"]["clip_id"], clip);
    assert_eq!(done["result"]["lost_us"], 0, "{done}");
    assert_eq!(done["result"]["revision"], state["revision"]);
    assert!(followed["content"]["transform"]["scale"].as_f64().unwrap() > 3.0, "it fills the tall canvas: {followed}");
    let keys = followed["keyframes"].as_array().unwrap();
    assert!(keys.len() >= 2 && done["result"]["keyframes"] == keys.len(), "{done} {followed}");
    let xs: Vec<f64> = keys.iter().map(|k| k["transform"]["x"].as_f64().unwrap()).collect();
    assert!(xs.first() > xs.last(), "the picture moves left as the pattern moves right: {xs:?}");

    // The agent goes to another timeline before the job ends: the clip is still placed on its own.
    let first = "timeline-1";
    let open = |c: &mut Client, id: &str, to: &str| {
        let edits = json!([{"type":"openTimeline","timelineId":to}]);
        c.call("apply_edits", json!({"run_id":run,"request_id":id,"edits":edits}))
    };
    let copy = json!([{"type":"duplicateTimeline","timelineId":first,"name":"Short"}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"copy","edits":copy}));
    let short = c.call("get_state", json!({}))["timeline"]["id"].as_str().unwrap().to_owned();
    open(&mut c, "back", first);
    let job = c.call("follow_object", json!({"run_id":run,"clip_id":clip,"at_us":1_000_000,"box":at_one}));
    open(&mut c, "away", &short);
    let done = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.call("undo_run", json!({"run_id":run}));
    assert_eq!(std::fs::read(c.dir.join("project.nuzky")).unwrap(), before);
    c.finish();
}

#[test]
fn cover_tools_name_missing_models_and_never_download_them() {
    // Its own empty data directory: no models installed.
    let mut c = Client::start(true, None, Some(None));
    place_still(&mut c);
    let frames = c.error("analyze", json!({"kind":"thumbnail_frames"}));
    assert!(frames.contains("MODEL_MISSING: face detector") && frames.contains("nuzky vision-models"), "{frames}");
    let mask = c.error("segment_subject", json!({"time_us": 0}));
    assert!(mask.contains("MODEL_MISSING") && mask.contains("birefnet-lite.onnx"), "{mask}");
    assert!(!c.dir.join("data/nuzky/models").exists(), "nothing was downloaded");
    let format = c.error("analyze", json!({"kind":"thumbnail_frames","params":{"format":"4:3"}}));
    assert!(format.contains("INVALID_ARGUMENTS"), "{format}");
    let outside = c.error("segment_subject", json!({"time_us": 60_000_000}));
    assert!(outside.contains("INVALID_RANGE"), "{outside}");
    // An outline needs the person's mask, so the thumbnail cannot be drawn without the model.
    let run = c.call("begin_run", json!({"label":"cover"}))["run_id"].clone();
    let cover = json!({"format":"cover_9x16","timeUs":0,"outline":{"color":"#ffffff","width":8}});
    c.call("apply_edits", json!({"run_id":run,"request_id":"c","edits":[{"type":"setThumbnail","thumbnail":cover}]}));
    for (tool, args) in [
        ("inspect_thumbnail", json!({"format":"cover_9x16"})),
        ("export_thumbnail", json!({"format":"cover_9x16","path":"cover.png"})),
    ] {
        let error = c.error(tool, args);
        assert!(error.contains("MODEL_MISSING") && error.contains("birefnet-lite.onnx"), "{tool}: {error}");
    }
    assert!(!c.dir.join("cover.png").exists());
    // Splitting sound names its own model, and only a clip with sound gets that far.
    let still = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    let silent = c.error("split_voice", json!({"run_id":run,"clip_ids":[still]}));
    assert!(silent.contains("INVALID_ARGUMENTS"), "{silent}");
    let wav = c.dir.join("tone.wav");
    let sine = Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=1"]).arg(&wav).status();
    assert!(sine.unwrap().success());
    let sound = c.call("import_media", json!({"run_id":run,"paths":[wav]}))["asset_ids"][0].clone();
    let add = json!([{"type":"addClip","assetId":sound}]);
    let placed = c.call("apply_edits", json!({"run_id":run,"request_id":"s","edits":add}))["created"][0][0].clone();
    let before = c.call("get_state", json!({}))["revision"].clone();
    let split = c.error("split_voice", json!({"run_id":run,"clip_ids":[placed]}));
    assert!(split.contains("MODEL_MISSING") && split.contains("nuzky vision-models separation"), "{split}");
    // So does enhancing, only for a picture and only inside a run unless it compares.
    let sound = c.error("enhance_clip", json!({"run_id":run,"clip_id":placed}));
    assert!(sound.contains("CANNOT_ENHANCE"), "{sound}");
    let loose = c.error("enhance_clip", json!({"clip_id":still}));
    assert!(loose.contains("INVALID_ARGUMENTS"), "{loose}");
    let sharper = c.error("enhance_clip", json!({"clip_id":still,"compare_at_us":0}));
    assert!(sharper.contains("MODEL_MISSING") && sharper.contains("nuzky vision-models enhance"), "{sharper}");
    let nowhere = c.error("mark_object", json!({"clip_id":still,"at_us":0,"object":[[0.5,0.5]]}));
    assert!(nowhere.contains("pass run_id"), "{nowhere}");
    let marked = c.error("mark_object", json!({"clip_id":still,"at_us":0,"object":[[0.5,0.5]],"dry_run":true}));
    assert!(marked.contains("MODEL_MISSING") && marked.contains("nuzky vision-models object"), "{marked}");
    // A voice is named, reads only what it speaks, and only a clip read aloud says another text.
    let speech = json!({"run_id":run,"text":"Hello.","voice":"en-heart","start_us":0});
    let voice = c.error("add_speech", speech);
    assert!(voice.contains("MODEL_MISSING") && voice.contains("nuzky voices download en-heart"), "{voice}");
    let unknown = c.error("add_speech", json!({"run_id":run,"text":"Hello.","voice":"cs-jirka"}));
    assert!(unknown.contains("UNKNOWN_VOICE") && unknown.contains("en-heart (English (US), woman, light"), "{unknown}");
    // A voice of the creator's own is theirs to make, in the app.
    let own = c.error("add_speech", json!({"run_id":run,"text":"Hello.","voice":"own","start_us":0}));
    assert!(own.contains("NO_OWN_VOICE") && own.contains("Only they can"), "{own}");
    let czech = json!({"run_id":run,"text":"Ahoj, dneska vám ukážu novou věc.","voice":"en-heart","start_us":0});
    let czech = c.error("add_speech", czech);
    assert!(czech.contains("LANGUAGE_NOT_SPOKEN") && czech.contains("cs-klara (Czech)"), "{czech}");
    let optional = json!({"run_id":run,"text":"Ahoj, dneska vám ukážu novou věc.","voice":"cs-marek","start_us":0});
    let optional = c.error("add_speech", optional);
    assert!(optional.contains("MODEL_MISSING") && optional.contains("only the user decides"), "{optional}");
    let tone = c.error("add_speech", json!({"run_id":run,"text":"Hello.","clip_id":placed}));
    assert!(tone.contains("NOT_READ_ALOUD"), "{tone}");
    assert_eq!(c.call("get_state", json!({}))["revision"], before);
    assert!(!c.dir.join("data/nuzky/models").exists(), "nothing was downloaded");
    c.finish();
}

/// The PNG of an inspect_thumbnail answer, with the answer's text.
fn inspect_thumbnail(c: &mut Client, args: Value) -> (Value, png::OutputInfo, Vec<u8>) {
    use base64::Engine as _;
    let result = c.rpc("tools/call", json!({"name":"inspect_thumbnail","arguments":args}));
    assert_ne!(result["result"]["isError"], true, "{result}");
    let content = &result["result"]["content"];
    let info: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    let bytes = base64::prelude::BASE64_STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
    let (frame, rgba) = decode_png(&bytes);
    (info, frame, rgba)
}

fn decode_png(bytes: &[u8]) -> (png::OutputInfo, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut rgba).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    (frame, rgba)
}

/// Width and height from a JPEG's start-of-frame segment.
fn jpeg_size(bytes: &[u8]) -> (u16, u16) {
    assert_eq!(&bytes[..2], [0xff, 0xd8], "not a JPEG");
    let mut at = 2;
    loop {
        let (marker, length) = (bytes[at + 1], u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]) as usize);
        if (0xc0..=0xc2).contains(&marker) {
            let word = |i: usize| u16::from_be_bytes([bytes[at + i], bytes[at + i + 1]]);
            return (word(7), word(5));
        }
        at += 2 + length;
    }
}

fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * width + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2]]
}

/// A cover and a YouTube thumbnail are set in a run, drawn, written to new files and undone with the run.
/// Their background is the frame as it is and no text is behind anyone, so no mask is needed.
#[test]
fn thumbnails_are_set_drawn_exported_and_undone_over_stdio() {
    let mut c = Client::new(true);
    let image = c.dir.join("grey.ppm");
    let mut ppm = b"P6\n64 64\n255\n".to_vec();
    ppm.extend([128u8; 64 * 64 * 3]);
    std::fs::write(&image, ppm).unwrap();
    let run = c.call("begin_run", json!({"label":"covers"}))["run_id"].clone();
    let asset = c.call("import_media", json!({"run_id":run,"paths":[image]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":asset}]}));
    let missing = c.error("inspect_thumbnail", json!({"format":"cover_9x16"}));
    assert!(missing.contains("THUMBNAIL_MISSING"), "{missing}");

    let hook = |y: f64| {
        json!({"text":"HOOK","style":{"fontSize":200,"color":"#00ff00","strokeWidth":0},
            "transform":{"x":0,"y":y,"scale":1,"rotation":0,"opacity":1}})
    };
    let set = |format: &str, texts: Value| json!({"type":"setThumbnail","thumbnail":{"format":format,"timeUs":1_000_000,"texts":texts}});
    let blurry =
        json!([{"type":"setThumbnail","thumbnail":{"format":"cover_9x16","timeUs":0,"background":{"blur":2}}}]);
    let bad = c.error("apply_edits", json!({"run_id":run,"request_id":"bad","edits":blurry}));
    assert!(bad.contains("INVALID_PROJECT") && bad.contains("blur"), "{bad}");
    let edits = json!([set("cover_9x16", json!([hook(-0.25)])), set("youtube_16x9", json!([hook(0.0)]))]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"covers","edits":edits}));
    let state = c.call("get_state", json!({}));
    assert_eq!(state["thumbnails"].as_array().unwrap().len(), 2, "{state}");

    let (info, frame, rgba) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":270}));
    assert_eq!((frame.width, frame.height, &info["width"], &info["height"]), (270, 480, &json!(270), &json!(480)));
    assert_eq!(info["texts"], json!([{"text":"HOOK","behind":false,"hidden":0.0}]));
    // The hook a quarter of the height above the middle, the grey frame elsewhere.
    let green = |rgba: &[u8], width: u32, rows: std::ops::Range<u32>| {
        rows.flat_map(|y| (0..width).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(rgba, width, x, y) == [0, 255, 0])
            .count()
    };
    assert!(green(&rgba, 270, 100..140) > 300, "{}", green(&rgba, 270, 100..140));
    assert_eq!(green(&rgba, 270, 0..90) + green(&rgba, 270, 150..480), 0);
    assert_eq!(pixel(&rgba, 270, 135, 300), [128, 128, 128]);
    // The like and comment rail on the right is tinted red, the middle not.
    let (_, _, zones) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":270,"safe_zones":true}));
    let tinted = pixel(&zones, 270, 260, 240);
    assert!(tinted[0] > 150 && tinted[2] < 140, "{tinted:?}");
    assert_eq!(pixel(&zones, 270, 135, 300), [128, 128, 128]);

    let job = c.call("export_thumbnail", json!({"format":"youtube_16x9","path":"thumb.jpg"}));
    let done = wait_job(&mut c, &job, Duration::from_secs(30), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let jpeg = std::fs::read(c.dir.join("thumb.jpg")).unwrap();
    assert_eq!(jpeg_size(&jpeg), (1280, 720));
    assert!(jpeg.len() < 2 * 1024 * 1024 && done["result"]["bytes"] == jpeg.len(), "{done}");
    let taken = c.error("export_thumbnail", json!({"format":"youtube_16x9","path":"thumb.jpg"}));
    assert!(taken.contains("OUTPUT_EXISTS"), "{taken}");
    assert_eq!(std::fs::read(c.dir.join("thumb.jpg")).unwrap(), jpeg, "the first file is untouched");
    let wrong = c.error("export_thumbnail", json!({"format":"cover_9x16","path":"cover.gif"}));
    assert!(wrong.contains("INVALID_ARGUMENTS"), "{wrong}");
    let job = c.call("export_thumbnail", json!({"format":"cover_9x16","path":"cover.png"}));
    assert_eq!(wait_job(&mut c, &job, Duration::from_secs(30), |_| false)["status"], "done");
    let (cover, rgba) = decode_png(&std::fs::read(c.dir.join("cover.png")).unwrap());
    assert_eq!((cover.width, cover.height), (1080, 1920));
    assert!(green(&rgba, 1080, 400..560) > 16 * 300, "the cover at full size has the same hook");

    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let saved: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    assert_eq!(saved["thumbnails"].as_array().unwrap().len(), 2);
    assert!(saved["thumbnails"][0].get("overlays").is_none(), "a cover without images saves no overlays");
    c.call("undo_run", json!({"run_id":run}));
    let state = c.call("get_state", json!({}));
    assert_eq!((state["thumbnails"].clone(), state["tracks"][0]["clips"].clone()), (json!([]), json!([])));
    c.finish();
}

/// inspect_image names a logo's exact colour from the file with its transparency, which the picture shows black,
/// and marks the white it sits on as the backdrop.
#[test]
fn inspect_image_names_a_logos_colours_over_stdio() {
    use base64::Engine as _;
    let mut c = Client::new(true);
    let logo = |name: &str, around: [u8; 4]| {
        let (w, h) = (400, 200);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let shape = (60..240).contains(&x) && (50..150).contains(&y);
                rgba.extend(if shape { [0xe5, 0x09, 0x14, 255] } else { around });
            }
        }
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
        let path = c.dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let paths = [logo("logo.png", [0; 4]), logo("card.png", [255; 4])];
    let run = c.call("begin_run", json!({"label":"brand"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":paths}))["asset_ids"].clone();
    let mut inspect = |id: &Value| {
        let shown = c.rpc("tools/call", json!({"name":"inspect_image","arguments":{"asset_id":id}}));
        let content = &shown["result"]["content"];
        let info: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
        let png = base64::prelude::BASE64_STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
        (info, decode_png(&png))
    };

    let (info, (image, rgba)) = inspect(&ids[0]);
    assert_eq!((&info["width"], &info["height"]), (&json!(400), &json!(200)), "{info}");
    assert_eq!((pixel(&rgba, image.width, 5, 5), pixel(&rgba, image.width, 150, 100)), ([0; 3], [0xe5, 0x09, 0x14]));
    // Only the logo's red: no black from the transparency and no darker shades of its edges.
    assert_eq!(info["colors"], json!([{"hex": "#e50914", "share": 1.0}]), "{info}");
    assert_eq!(info["visible"], 0.23, "the transparency does not show: {info}");

    let (info, _) = inspect(&ids[1]);
    assert_eq!(info["visible"], 1.0, "{info}");
    let (white, red) = (&info["colors"][0], &info["colors"][1]);
    assert_eq!((&white["hex"], &white["background"]), (&json!("#ffffff"), &json!(true)), "{info}");
    assert!((0.72..0.8).contains(&white["share"].as_f64().unwrap()), "{info}");
    assert_eq!(red["hex"], "#e50914", "{info}");
    assert!(red.get("background").is_none(), "{info}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.finish();
}

fn long_talk(c: &mut Client) -> Vec<Value> {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let video = c.dir.join("long-talk.mp4");
    let status = Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=s=192x108:r=2",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=8000:cl=stereo",
            "-t",
            "1060",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&video)
        .status()
        .expect("ffmpeg makes the long test video");
    assert!(status.success());
    let run = c.call("begin_run", json!({"label": "Place long talk"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id": run, "paths": [video]}))["asset_ids"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "place", "edits": [{"type": "addClip", "assetId": ids[0]}]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let mut words = Vec::new();
    let mut start = 0i64;
    for i in 0..2200 {
        let end = if i % 10 == 9 { "." } else { "" };
        let text = ["a", "story", "continues", "here"][i % 4];
        words.push(json!({"start_us": start, "end_us": start + 300_000,
            "text": format!(" {text}{end}"), "probability": 0.9}));
        start += 300_000 + if i % 10 == 9 { 700_000 } else { 100_000 };
    }
    let asset: nuzky_engine::model::Asset =
        serde_json::from_value(c.call("get_state", json!({}))["assets"][0].clone()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    store
        .put(
            &asset,
            &Record {
                version: VERSION,
                fingerprint: store.fingerprint(&asset).unwrap(),
                duration_us: asset.duration_us,
                model: "fixture".into(),
                language: "en".into(),
                words: serde_json::from_value(json!(words)).unwrap(),
                segments: vec![],
                alignment: None,
                heard: None,
            },
        )
        .unwrap();
    words
}

/// A long talk becomes reels: proposals out of bounds are refused, three picked ones become projects beside it
/// with only their words on a 9:16 canvas, the talk and its video stay as they were, and undo takes it all back.
#[test]
fn reels_are_proposed_and_made_beside_a_long_talk_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let words = long_talk(&mut c);
    let at = |i: u64, field: &str| words[i as usize][field].as_i64().unwrap();
    let transcript = c.call("get_transcript", json!({"detail": "sentences"}));
    let key = transcript["transcript_key"].clone();
    let sentences = transcript["sentences"].as_array().unwrap().clone();
    let first = |k: usize| sentences[k]["from"].as_u64().unwrap();
    let last = |k: usize| sentences[k]["to"].as_u64().unwrap();
    let reel = |a: usize, b: usize, title: &str| json!({"from": first(a), "to": last(b), "title": title, "why": "One idea and its payoff.", "score": 0.7});

    let run = c.call("begin_run", json!({"label": "Reels"}))["run_id"].clone();
    let propose = |candidates: Value| json!({"run_id": run, "transcript_key": key, "candidates": candidates});
    for (candidates, code) in [
        (json!([reel(0, 19, "Twenty sentences")]), "REEL_TOO_LONG"),
        (json!([reel(0, 4, "One"), reel(4, 8, "Two")]), "REEL_OVERLAP"),
        (
            json!([{"from": 2190, "to": 2209, "title": "Past the end", "why": "", "score": 0.5}]),
            "REEL_OUTSIDE_TRANSCRIPT",
        ),
        (
            json!([{"from": first(2), "to": last(6) - 1, "title": "Mid sentence", "why": "", "score": 0.5}]),
            "REEL_BOUNDARY",
        ),
    ] {
        let error = c.error("propose_reels", propose(candidates));
        assert!(error.contains(code), "{code}: {error}");
    }
    assert_eq!(c.call("get_state", json!({}))["reel_candidates"], json!([]));
    let picks = [(2, 6, "Sleep"), (40, 45, "Money"), (100, 113, "Fear")];
    let mut candidates: Vec<Value> = picks.iter().map(|&(a, b, t)| reel(a, b, t)).collect();
    candidates.push(reel(150, 152, "Habits"));
    let proposed = c.call("propose_reels", propose(json!(candidates)))["candidates"].as_array().unwrap().clone();
    assert_eq!(proposed.len(), 4);
    for (candidate, &(a, b, title)) in proposed.iter().zip(&picks) {
        let (from, to) = (first(a), last(b));
        assert_eq!((candidate["title"].as_str(), candidate["status"].as_str()), (Some(title), Some("proposed")));
        assert_eq!(
            (candidate["startUs"].as_i64(), candidate["endUs"].as_i64()),
            (Some(at(from, "start_us")), Some(at(to, "end_us")))
        );
        assert_eq!(candidate["hook"], sentences[a]["text"]);
        // 80 ms before the first word, 120 ms after the last, and the 700 ms pauses between sentences down to 300 ms.
        let expected = at(to, "end_us") - at(from, "start_us") + 200_000 - (b - a) as i64 * 400_000;
        assert!((candidate["durationUs"].as_i64().unwrap() - expected).abs() <= 1_000, "{candidate} {expected}");
    }
    assert!(proposed[2]["durationUs"].as_i64().unwrap() <= 60_000_000);
    c.call("end_run", json!({"run_id": run, "action": "keep"}));

    let source_path = c.dir.join("project.nuzky");
    let video = c.dir.join("long-talk.mp4");
    let source: Project = serde_json::from_slice(&std::fs::read(&source_path).unwrap()).unwrap();
    let video_bytes = std::fs::read(&video).unwrap();
    let run2 = c.call("begin_run", json!({"label": "Make reels"}))["run_id"].clone();
    let ids: Vec<Value> = proposed[..3].iter().map(|c| c["id"].clone()).collect();
    let args = json!({"run_id": run2, "request_id": "make", "ids": ids});
    let made = c.call("make_reels", args.clone());
    // A retry answers the same and writes nothing new.
    assert_eq!(c.call("make_reels", args), made);
    let reels = made["reels"].as_array().unwrap();
    assert_eq!(reels.len(), 3);
    let blurred = c.call("make_reels", json!({"run_id": run2, "ids": [proposed[3]["id"]], "canvas": "blur"}));
    assert!(c.error("make_reels", json!({"run_id": run2, "ids": [ids[0]]})).contains("REEL_MADE"));
    c.call("end_run", json!({"run_id": run2, "action": "keep"}));
    let names: Vec<_> = std::fs::read_dir(&c.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".nuzky"))
        .collect();
    assert_eq!(names.len(), 5, "{names:?}");

    for (i, made) in reels.iter().chain(blurred["reels"].as_array().unwrap()).enumerate() {
        let path = PathBuf::from(made["path"].as_str().unwrap());
        assert_eq!(path, dunce::canonicalize(&c.dir).unwrap().join(format!("project-reel-{}.nuzky", i + 1)));
        let reel: Project = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        nuzky_session::validate(&reel).unwrap();
        assert_eq!((reel.canvas.width, reel.canvas.height), (1080, 1920));
        assert_eq!(reel.duration_us(), proposed[i]["durationUs"].as_i64().unwrap());
        assert_eq!(made["durationUs"], proposed[i]["durationUs"]);
        assert_eq!(reel.name, proposed[i]["title"].as_str().unwrap());
        assert_eq!(reel.assets, source.assets);
        assert!(reel.reel_candidates.is_empty());
        let nuzky_engine::model::ClipContent::Media { transform, .. } = &reel.tracks[0].clips[0].content else {
            panic!()
        };
        // Crop fills the frame with the middle of the 16:9 picture; blur fits the whole of it.
        let (scale, blur) = if i < 3 { ((1920.0 / 108.0) / (1080.0 / 192.0), 0.0) } else { (1.0, 0.5) };
        assert!((transform.scale - scale).abs() < 1e-4 && reel.canvas.background_blur == blur, "{transform:?}");
    }
    // The reel holds exactly its sentences, for an agent working in it.
    let mut first_reel =
        Client::spawn_at(c.dir.clone(), &PathBuf::from(reels[0]["path"].as_str().unwrap()), false, Some(None));
    let inside = first_reel.call("get_transcript", json!({"detail": "sentences"}));
    assert_eq!(
        inside["sentences"].as_array().unwrap().iter().map(|s| &s["text"]).collect::<Vec<_>>(),
        sentences[2..=6].iter().map(|s| &s["text"]).collect::<Vec<_>>()
    );
    first_reel.finish();
    first_reel.dir = PathBuf::new();

    // The talk changed only in which candidates are made and where.
    let after: Project = serde_json::from_slice(&std::fs::read(&source_path).unwrap()).unwrap();
    let mut expected = source.clone();
    for (candidate, made) in
        expected.reel_candidates.iter_mut().zip(reels.iter().chain(blurred["reels"].as_array().unwrap()))
    {
        assert_eq!(candidate.id, made["id"].as_str().unwrap());
        candidate.status = nuzky_engine::model::ReelStatus::Made;
        candidate.project_path = Some(made["path"].as_str().unwrap().to_owned());
    }
    assert_eq!(after, expected);
    assert!(std::fs::read(&video).unwrap() == video_bytes, "the talk's video changed");

    // Undo takes the made marks back, then the proposals; the reels' projects stay on disk.
    c.call("undo_run", json!({"run_id": run2}));
    assert_eq!(
        serde_json::from_value::<Vec<nuzky_engine::model::ReelCandidate>>(
            c.call("get_state", json!({}))["reel_candidates"].clone()
        )
        .unwrap(),
        source.reel_candidates
    );
    c.call("undo_run", json!({"run_id": run}));
    assert_eq!(c.call("get_state", json!({}))["reel_candidates"], json!([]));
    assert!(c.dir.join("project-reel-3.nuzky").is_file());
    c.finish();
}

/// Makes `name` beside the client's project with ffmpeg from lavfi `inputs` and the given output arguments.
fn ffmpeg_media(c: &Client, name: &str, inputs: &[&str], output: &[&str]) -> PathBuf {
    let path = c.dir.join(name);
    let mut command = Command::new("ffmpeg");
    command.args(["-hide_banner", "-loglevel", "error", "-y"]);
    for input in inputs {
        command.args(["-f", "lavfi", "-i", input]);
    }
    let status = command.args(output).arg(&path).status().expect("ffmpeg makes the test media");
    assert!(status.success(), "ffmpeg failed to make {name}");
    path
}

/// A moving picture of `seconds` with a tone of `hz` for `sound_seconds`, in a MOV whose PCM sound is exactly that
/// long, so clips land on whole frames.
fn tone_video(c: &Client, name: &str, seconds: u32, look: &str, hz: u32, sound_seconds: u32) -> PathBuf {
    ffmpeg_media(
        c,
        name,
        &[
            &format!("testsrc2=s=360x640:r=30:d={seconds},{look}"),
            &format!("sine=frequency={hz}:sample_rate=48000:duration={sound_seconds}"),
        ],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
    )
}

fn sheet_of(c: &mut Client, args: Value) -> (Value, png::OutputInfo, Vec<u8>) {
    use base64::Engine as _;
    let result = c.rpc("tools/call", json!({"name":"inspect_frames","arguments":args}));
    assert_ne!(result["result"]["isError"], true, "{result}");
    let content = &result["result"]["content"];
    let info: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    let bytes = base64::prelude::BASE64_STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
    let (frame, rgba) = decode_png(&bytes);
    (info, frame, rgba)
}

/// Defects planted on purpose come back as findings and look-alikes the project makes on purpose do not: a title
/// running past the last clip leaves a black tail, a clip whose picture ends before its sound holds its last frame,
/// and a broken sound cache exports silence where the file has sound. A second of black in the footage, a fade through
/// black and a still image are intended. inspect_frames then shows the exported file, not the timeline changed since.
#[test]
fn an_export_is_checked_for_black_frozen_and_silent_stretches_over_stdio() {
    let mut c = Client::new(true);
    let dark = "drawbox=t=fill:c=black:enable='between(n,30,59)'";
    let a = tone_video(&c, "a.mov", 3, dark, 440, 3);
    let b = tone_video(&c, "b.mov", 2, "hue=h=120", 660, 2);
    let d = tone_video(&c, "d.mov", 1, "hue=h=240", 550, 2);
    let still = ffmpeg_media(&c, "still.png", &["testsrc2=s=360x640:d=1"], &["-frames:v", "1"]);
    let run = c.call("begin_run", json!({"label":"plant"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[a, b, still, d]}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},{"type":"addClip","assetId":ids[1]},
        {"type":"addClip","assetId":ids[2]},
        {"type":"addText","startUs":0,"text":"Check","style":{"fontSize":40.0,"color":"#ffffff"}}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    let state = c.call("get_state", json!({}));
    let main = state["tracks"][0]["clips"].clone();
    let title =
        state["tracks"].as_array().unwrap().iter().find(|t| t["kind"] == "text").unwrap()["clips"][0]["id"].clone();
    let edits = json!([
        {"type":"setTransition","clipId":main[1]["id"],"transition":{"kind":"fadeBlack","durationUs":600_000}},
        {"type":"trimClip","clipId":main[2]["id"],"startUs":5_000_000,"durationUs":1_000_000},
        {"type":"trimClip","clipId":title,"startUs":0,"durationUs":9_000_000}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"shape","edits":edits}));
    c.call("apply_edits", json!({"run_id":run,"request_id":"held","edits":[{"type":"addClip","assetId":ids[3]}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let state = c.call("get_state", json!({}));
    let starts: Vec<_> = state["tracks"][0]["clips"].as_array().unwrap().iter().map(|c| c["startUs"].clone()).collect();
    assert_eq!(json!(starts), json!([0, 3_000_000, 5_000_000, 6_000_000]), "{state}");
    assert_eq!(state["duration_us"], 9_000_000);

    // A's sound is prepared, then a second of its cache is zeroed, as a broken cache once left it.
    let asset: nuzky_engine::model::Asset = serde_json::from_value(state["assets"][0].clone()).unwrap();
    let pcm = nuzky_engine::audio::ensure_pcm(&c.dir.join("cache"), &asset, |_| Ok(())).unwrap();
    let mut samples = std::fs::read(&pcm).unwrap();
    let second = 48_000 * 2 * 4;
    samples[second..2 * second].fill(0);
    std::fs::write(&pcm, samples).unwrap();

    let out = c.dir.join("checked.mp4");
    let job = c.call("export_video", json!({"path":out,"resolution":360,"fps":30}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let check = &done["result"]["check"];
    assert!(check.get("skipped").is_none(), "{check}");
    let found: Vec<(String, Value, i64, i64)> = check["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["kind"].as_str().unwrap().into(),
                f["cause"].clone(),
                f["start_us"].as_i64().unwrap(),
                f["end_us"].as_i64().unwrap(),
            )
        })
        .collect();
    // Silence is measured in blocks of 1024 samples, 21.3 ms, so its edges land up to a block inside the cause.
    let block = 21_334;
    let expected: [(&str, Value, i64, i64, i64); 5] = [
        ("silent", Value::Null, 1_000_000, 2_000_000, block),
        ("silent", json!("nothing_heard"), 5_000_000, 6_000_000, block),
        ("frozen", json!("held_last_frame"), 6_966_667, 8_000_000, 0),
        ("black", json!("uncovered"), 8_000_000, 9_000_000, 0),
        ("silent", json!("nothing_heard"), 8_000_000, 9_000_000, block),
    ];
    assert_eq!(found.len(), expected.len(), "{check}");
    for ((kind, cause, start, end), (want_kind, want_cause, want_start, want_end, slack)) in found.iter().zip(&expected)
    {
        assert!(
            kind == want_kind
                && cause == want_cause
                && (*want_start..=want_start + slack).contains(start)
                && (want_end - slack..=*want_end).contains(end),
            "{kind} {cause} {start}..{end} is not {want_kind} {want_cause} {want_start}..{want_end}: {check}"
        );
    }
    assert_eq!(check["more_findings"], 0);
    assert_eq!(check["explained"], json!({"dark_source": 1, "fade_transition": 1, "image": 1}), "{check}");
    let pages = check["frame_time_us"].as_array().unwrap();
    assert!(pages.iter().all(|p| (1..=16).contains(&p.as_array().unwrap().len())), "{check}");
    let looks: Vec<i64> =
        pages.iter().flat_map(|p| p.as_array().unwrap().iter().map(|t| t.as_i64().unwrap())).collect();
    for cut in [3_000_000, 5_000_000, 6_000_000, 8_000_000] {
        assert!(
            looks.contains(&(cut - 33_333)) && looks.contains(&cut),
            "the frames around the cut at {cut}: {looks:?}"
        );
    }
    assert!(looks.contains(&8_966_667) && looks.windows(2).all(|w| w[0] < w[1]), "{looks:?}");

    // The canvas turns red after the export: the timeline shows it in the tail, the file still has black there.
    let run = c.call("begin_run", json!({"label":"red"}))["run_id"].clone();
    let edits = json!([{"type":"setCanvas","width":1080,"height":1920,"background":"#ff0000"}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"red","edits":edits}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let corner = |rgba: &[u8], width: u32, tile: u32| pixel(rgba, width, tile * 96 + 8, 8);
    let (_, timeline, rgba) = sheet_of(&mut c, json!({"times_us":[8_500_000],"width":96}));
    assert_eq!(corner(&rgba, timeline.width, 0), [255, 0, 0]);
    let args = json!({"export_job_id":job["job_id"],"times_us":[8_500_000, 500_000, 7_500_000],"width":96});
    let (info, file, rgba) = sheet_of(&mut c, args);
    assert_eq!(info["path"], json!(dunce::canonicalize(&out).unwrap()), "{info}");
    assert_eq!(info["times_us"], json!([8_500_000, 500_000, 7_500_000]));
    assert_eq!((file.width, file.height), (3 * 96, 170 + 24));
    assert!(
        corner(&rgba, file.width, 0).iter().all(|v| *v < 24),
        "the file's tail is black: {:?}",
        corner(&rgba, file.width, 0)
    );
    for tile in [1, 2] {
        let [r, g, b] = corner(&rgba, file.width, tile);
        assert!(r.max(g).max(b) > 60 && !(r > 200 && g < 40 && b < 40), "tile {tile} shows the clip: {:?}", [r, g, b]);
    }
    let error = c.error("inspect_frames", json!({"export_job_id":job["job_id"],"times_us":[0],"safe_area":true}));
    assert!(error.contains("INVALID_ARGUMENTS"), "{error}");
    let error = c.error("inspect_frames", json!({"export_job_id":job["job_id"],"sample":"changes"}));
    assert!(error.contains("INVALID_ARGUMENTS"), "{error}");
    let error = c.error("inspect_frames", json!({"export_job_id":job["job_id"],"times_us":[9_100_000]}));
    assert!(error.contains("inside the exported video"), "{error}");
    let error = c.error("inspect_frames", json!({"export_job_id":"nope","times_us":[0]}));
    assert!(error.contains("UNKNOWN_JOB"), "{error}");
    c.finish();
}

/// Stopping an export while it renders stops it within seconds; stopping it while the finished file is checked
/// leaves the export done, with a check that says it did not complete.
#[test]
fn stopping_an_export_while_it_is_checked_keeps_the_video_over_stdio() {
    let mut c = Client::new(true);
    // A minute of one still picture: checking it decodes the whole minute of its file.
    let still = ffmpeg_media(
        &c,
        "still.mp4",
        &["color=c=gray:s=1920x1080:r=30:d=60"],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"],
    );
    let run = c.call("begin_run", json!({"label":"still"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[still]}))["asset_ids"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));

    let stop_in = |c: &mut Client, path: &PathBuf, phase: &str| {
        let job = c.call("export_video", json!({"path":path,"resolution":360,"fps":30}));
        // Polled often: the check of this minute takes about 0.4 s.
        let deadline = std::time::Instant::now() + Duration::from_secs(300);
        let seen = loop {
            let status = c.call("job", json!({"job_id": job["job_id"], "action": "get"}));
            if status["phase"] == phase || status["status"] != "running" || std::time::Instant::now() > deadline {
                break status;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(seen["phase"], phase, "{seen}");
        let at = std::time::Instant::now();
        c.call("job", json!({"job_id":job["job_id"],"action":"cancel"}));
        let done = wait_job(c, &job, Duration::from_secs(10), |_| false);
        (done, at.elapsed())
    };
    let rendering = c.dir.join("rendering.mp4");
    let (stopped, took) = stop_in(&mut c, &rendering, "exporting");
    assert_eq!(stopped["status"], "cancelled", "{stopped}");
    assert!(took < Duration::from_secs(3), "the export stopped after {took:?}");
    assert!(!rendering.exists());

    let checked = c.dir.join("checked.mp4");
    let (done, took) = stop_in(&mut c, &checked, "checking_export");
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["result"]["check"], json!({"skipped": "the check was stopped"}), "{done}");
    assert!(took < Duration::from_secs(3), "the check stopped after {took:?}");
    assert!(checked.is_file());
    c.finish();
}

fn plugin_error(text: String) -> String {
    serde_json::from_str::<Value>(&text).unwrap()["error"].as_str().unwrap().to_owned()
}

fn save_plugin(c: &mut Client, id: &str, script: &str, inputs: Value) -> Value {
    c.call(
        "save_plugin",
        json!({"manifest": {"nuzkyPlugin": 1, "id": id, "name": format!("Test {id}"), "description": "A test plugin",
            "version": "1.0.0", "inputs": inputs}, "script": script}),
    )
}

/// The gallery's repository with the guide's paper-tear in it, served as GitHub does, and its address.
fn local_gallery(dir: &std::path::Path) -> String {
    let commit = "c0ffee".repeat(7)[..40].to_owned();
    let example =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/nuzky-plugin/examples/paper-tear");
    let repo = dir.join("gallery");
    std::fs::create_dir_all(repo.join("plugins/paper-tear/effects")).unwrap();
    for file in ["plugin.json", "effects/paper-tear.wgsl", "effects/paper-tear.jpg"] {
        std::fs::copy(example.join(file), repo.join("plugins/paper-tear").join(file)).unwrap();
    }
    let indexed = Command::new(env!("CARGO_BIN_EXE_nuzky")).args(["gallery", "index"]).arg(&repo).arg(&commit).output();
    let indexed = indexed.unwrap();
    assert!(indexed.status.success(), "{}", String::from_utf8_lossy(&indexed.stderr));
    let web = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", web.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut stream in web.incoming().flatten() {
            let mut request = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
            let path = request.next().and_then(|line| Some(line.split(' ').nth(1)?.to_owned())).unwrap_or_default();
            request.take_while(|line| !line.is_empty()).for_each(drop);
            let path = path.trim_start_matches("/main/").trim_start_matches(&format!("/{commit}/")).to_owned();
            let body = std::fs::read(repo.join(path)).unwrap_or_default();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(&[head.into_bytes(), body].concat()).ok();
        }
    });
    address
}

#[test]
fn an_agent_finds_a_transition_in_the_gallery_and_adds_it() {
    let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("Original")).unwrap()).unwrap();
    let address = local_gallery(&dir);
    let env = [("NUZKY_GALLERY_URL", std::path::Path::new(&address))];
    let mut c = Client::spawn_at_env(dir, &project, true, Some(None), &env);
    let found = c.call("plugin_gallery", json!({}))["plugins"].take();
    assert_eq!(found.as_array().unwrap().len(), 1, "{found}");
    assert_eq!((&found[0]["state"], &found[0]["license"]), (&json!("available"), &json!("GPL-3.0-or-later")));
    let added = c.call("plugin_gallery", json!({"install": "paper-tear"}));
    assert_eq!(added["installed"]["state"], "installed", "{added}");
    assert_eq!(
        added["use"],
        json!([{"look": {"plugin": "paper-tear", "effect": "paper-tear", "name": "Paper tear", "version": "1.0.0"}}])
    );
    assert_eq!(c.call("list_plugins", json!({}))["plugins"][0]["effects"][0]["status"], "ok");
    let gone = plugin_error(c.error("plugin_gallery", json!({"install": "no-such-look"})));
    assert!(gone.starts_with("GALLERY_GONE"), "{gone}");
    c.finish();
}

/// The way an agent makes a plugin: save, fix the syntax error it reports, try it with a dry run, then run it in its
/// own run, whose single undo step takes the plugin's edits back with its own.
#[test]
fn a_plugin_is_saved_listed_tried_run_and_undone_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let typo = plugin_error(c.error(
        "save_plugin",
        json!({"manifest": {"nuzkyPlugin": 1, "id": "rename", "name": "Rename", "description": "Renames",
            "version": "1.0.0"}, "script": "function run(ctx) {\n  return [\n}\n"}),
    ));
    assert!(typo.starts_with("PLUGIN_BROKEN: plugin.js:3:1: SyntaxError"), "{typo}");
    let rename = r#"function run(ctx) {
  nuzky.log("renaming", ctx.project.name, ctx.inputs);
  return {edits: [{type: "renameProject", name: ctx.inputs.name + " " + ctx.inputs.times}], message: "Renamed"};
}"#;
    let saved = save_plugin(
        &mut c,
        "rename",
        rename,
        json!([{"type": "text", "id": "name", "label": "Name", "default": "Renamed"},
            {"type": "number", "id": "times", "label": "Times", "min": 0, "max": 10, "step": 1, "default": 5}]),
    );
    assert_eq!(saved["plugin"]["status"], "ok", "{saved}");
    let folder = c.dir.join("data/nuzky/plugins");
    for (id, manifest) in [
        ("broken", json!({"nuzkyPlugin": 1, "id": "broken"})),
        ("future", json!({"nuzkyPlugin": 5, "id": "future", "somethingNew": true})),
        (
            "old-beats",
            json!({"nuzkyPlugin": 1, "id": "old-beats", "name": "Old beats", "description": "Reads beats",
            "version": "1", "needs": ["beats"]}),
        ),
    ] {
        std::fs::create_dir_all(folder.join(id)).unwrap();
        std::fs::write(folder.join(id).join("plugin.json"), manifest.to_string()).unwrap();
    }
    let list = c.call("list_plugins", json!({"guide": true}));
    let plugin = |id: &str| list["plugins"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
    assert_eq!(plugin("rename")["status"], "ok");
    assert_eq!(plugin("rename")["manifest"]["action"], "Run");
    assert_eq!(plugin("rename")["manifest"]["inputs"][1]["max"], 10.0);
    assert_eq!(plugin("broken")["status"], "broken");
    let broken = plugin("broken")["error"].as_str().unwrap().to_owned();
    assert!(broken.starts_with("PLUGIN_BROKEN: plugin.json: missing field `name`"), "{broken}");
    assert!(
        plugin("future")["error"].as_str().unwrap().starts_with("PLUGIN_API_NEWER: This plugin needs a newer Nuzky.")
    );
    // An older Nuzky would call it broken, so it must say it needs API 2.
    let old = plugin("old-beats")["error"].as_str().unwrap().to_owned();
    assert!(
        old.starts_with("PLUGIN_BROKEN: plugin.json: needs silences, loudness or beats only with nuzkyPlugin 2"),
        "{old}"
    );
    assert_eq!(list["api"], 4);
    assert!(list["guide"].as_str().unwrap().contains("function run(ctx)"));
    let out_of_range =
        plugin_error(c.error("run_plugin", json!({"id": "rename", "dry_run": true, "inputs": {"times": 11}})));
    assert!(out_of_range.starts_with("INVALID_INPUT: times must be a number from 0 to 10"), "{out_of_range}");
    save_plugin(
        &mut c,
        "throws",
        "function run(ctx) {\n  nuzky.log('looking');\n  return ctx.nothing.here;\n}\n",
        json!([]),
    );
    let thrown = plugin_error(c.error("run_plugin", json!({"id": "throws", "dry_run": true})));
    assert!(thrown.starts_with("PLUGIN_FAILED: plugin.js:3:"), "{thrown}");
    assert!(
        thrown.ends_with("TypeError: cannot read property 'here' of undefined\nLast lines of its log:\nlooking"),
        "{thrown}"
    );
    let before = c.call("get_state", json!({}));
    let dry = c.call("run_plugin", json!({"id": "rename", "dry_run": true, "inputs": {"name": "Plugged"}}));
    assert_eq!(dry["valid"], true, "{dry}");
    assert_eq!(dry["edits"], json!([{"type": "renameProject", "name": "Plugged 5"}]));
    assert_eq!(
        (&dry["message"], &dry["logs"]),
        (&json!("Renamed"), &json!([r#"renaming Original {"name":"Plugged","times":5}"#]))
    );
    assert_eq!(c.call("get_state", json!({})), before);

    let run = c.call("begin_run", json!({"label": "Agent"}))["run_id"].clone();
    let square = json!([{"type": "setCanvas", "width": 1080, "height": 1080}]);
    c.call("apply_edits", json!({"run_id": run, "request_id": "square", "edits": square}));
    let ran = c.call("run_plugin", json!({"id": "rename", "run_id": run}));
    assert_eq!((&ran["applied"], &ran["message"]), (&json!(1), &json!("Renamed")), "{ran}");
    let after = c.call("get_state", json!({}));
    assert_eq!((&after["name"], &after["canvas"]["height"]), (&json!("Renamed 5"), &json!(1080)));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.call("undo_run", json!({"run_id": run}));
    let undone = c.call("get_state", json!({}));
    assert_eq!((&undone["name"], &undone["canvas"]), (&before["name"], &before["canvas"]));
    c.finish();
}

/// An agent may write a plugin with full access and see its preview, which reaches nothing, but only the user runs
/// it, so no agent gets the user's files, network or programs through a plugin.
#[test]
fn an_agent_cannot_run_a_plugin_with_full_access() {
    let mut c = Client::start(true, None, Some(None));
    let touched = c.dir.join("touched.txt");
    let manifest = json!({"nuzkyPlugin": 3, "id": "toucher", "name": "Toucher", "description": "Writes a file",
        "version": "1.0.0", "fullAccess": true});
    let script = format!("function run(ctx) {{ nuzky.fs.write({:?}, 'x'); return []; }}", touched.to_string_lossy());
    let saved = c.call("save_plugin", json!({"manifest": manifest, "script": script}));
    assert_eq!(saved["plugin"]["status"], "ok", "{saved}");
    assert_eq!(saved["plugin"]["allowed"], false, "{saved}");
    let preview = plugin_error(c.error("run_plugin", json!({"id": "toucher", "dry_run": true})));
    assert!(preview.contains("PLUGIN_PREVIEW: nuzky.fs.write does not run in a preview"), "{preview}");
    let run = c.call("begin_run", json!({"label": "Agent"}))["run_id"].clone();
    let refused = plugin_error(c.error("run_plugin", json!({"id": "toucher", "run_id": run})));
    assert!(refused.starts_with("PLUGIN_FULL_ACCESS: Toucher has full access"), "{refused}");
    c.call("end_run", json!({"run_id": run, "action": "discard"}));
    // Asking for a file needs full access, and only API 3 knows either.
    let asks = json!({"nuzkyPlugin": 3, "id": "asks", "name": "Asks", "description": "Asks", "version": "1",
        "actions": [{"id": "go", "label": "Go", "ask": {"kind": "save"}}]});
    let broken =
        plugin_error(c.error("save_plugin", json!({"manifest": asks, "script": "function run() { return []; }"})));
    assert!(broken.starts_with("PLUGIN_BROKEN: plugin.json: ask of action go needs \"fullAccess\": true"), "{broken}");
    let old =
        json!({"nuzkyPlugin": 2, "id": "old", "name": "Old", "description": "Old", "version": "1", "fullAccess": true});
    let broken =
        plugin_error(c.error("save_plugin", json!({"manifest": old, "script": "function run() { return []; }"})));
    assert!(broken.starts_with("PLUGIN_BROKEN: plugin.json: fullAccess needs nuzkyPlugin 3"), "{broken}");
    assert!(!touched.exists());
    c.finish();
}

/// A plugin that tries to add a file changes nothing, and one stuck in a loop stops at once when cancelled.
#[test]
fn a_plugin_cannot_add_a_file_and_a_stuck_one_stops_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let adds_file = r#"function run(ctx) {
  return [{type: "renameProject", name: "Changed"}, {type: "addAssets", assets: [{id: "x", name: "x",
    path: "/etc/hostname", kind: "image", durationUs: 0, width: 1, height: 1, fps: 0, hasAudio: false, rotation: 0,
    mirror: false}]}];
}"#;
    save_plugin(&mut c, "adds-file", adds_file, json!([]));
    save_plugin(&mut c, "spin", "function run(ctx) {\n  while (true) {}\n}\n", json!([]));
    let before = c.call("get_state", json!({}));
    let dry = c.call("run_plugin", json!({"id": "adds-file", "dry_run": true}));
    assert_eq!(dry["valid"], false);
    assert!(dry["error"].as_str().unwrap().starts_with("PLUGIN_FORBIDDEN_EDIT: edit 1 (addAssets)"), "{dry}");
    let run = c.call("begin_run", json!({"label": "Agent"}))["run_id"].clone();
    let refused = plugin_error(c.error("run_plugin", json!({"id": "adds-file", "run_id": run})));
    assert!(refused.starts_with("PLUGIN_FORBIDDEN_EDIT: edit 1 (addAssets)"), "{refused}");
    assert_eq!((&c.call("get_state", json!({}))["name"], &before["assets"]), (&before["name"], &json!([])));

    let job = c.call("run_plugin", json!({"id": "spin", "run_id": run}));
    assert_eq!(job["status"], "running", "{job}");
    let stopping = std::time::Instant::now();
    c.call("job", json!({"job_id": job["job_id"], "action": "cancel"}));
    let stopped = wait_job(&mut c, &job, Duration::from_secs(2), |_| false);
    assert_eq!(stopped["status"], "cancelled", "{stopped}");
    assert!(stopping.elapsed() < Duration::from_secs(2), "stopped after {:?}", stopping.elapsed());
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let after = c.call("get_state", json!({}));
    assert_eq!(
        (&after["name"], &after["assets"], &after["tracks"]),
        (&before["name"], &before["assets"], &before["tracks"])
    );
    c.finish();
}

/// The frame index whose time `t_us` is, at 30 fps, as export draws frames.
fn frame_at_30(t_us: i64) -> i64 {
    (t_us as f64 * 30.0 / 1e6).round() as i64
}

/// A user's red and blue takes, a song with a beat on a music track and a title: an agent recuts the takes to the
/// beat. The plan reads the same for a read-only client, every cut lands on the frame export draws, the takes take
/// turns without sound, the title and song keep their time, a retry changes nothing and one undo takes it back.
#[test]
fn cut_to_beats_recuts_the_main_track_on_frames_and_undoes_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let red = ffmpeg_media(
        &c,
        "red.mov",
        &["color=red:s=180x320:r=30:d=80", "sine=frequency=440:sample_rate=48000:duration=80"],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
    );
    let blue = ffmpeg_media(
        &c,
        "blue.mov",
        &["color=blue:s=180x320:r=30:d=80", "sine=frequency=660:sample_rate=48000:duration=80"],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
    );
    // 128 BPM: quiet ticks, then from 7.5 s (beat 16, the first of a bar) a kick on every beat, louder on each bar.
    let beat = "mod(t,0.46875)";
    let song = ffmpeg_media(
        &c,
        "song.wav",
        &[&format!(
            "aevalsrc='if(lt(t,7.5), 0.03*exp(-200*{beat})*sin(2*PI*2000*t), \
             if(eq(mod(floor(t/0.46875+1e-9),4),0),0.9,0.45)*(exp(-20*{beat})*sin(2*PI*60*{beat})+0.3*exp(-300*{beat})*sin(2*PI*3000*{beat})))':s=48000:d=130"
        )],
        &["-ac", "2", "-c:a", "pcm_s16le"],
    );
    let run = c.call("begin_run", json!({"label":"place"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[red, blue, song]}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},{"type":"addClip","assetId":ids[1]},
        {"type":"addClip","assetId":ids[2],"startUs":0},
        {"type":"addText","startUs":5_000_000,"text":"Summer","style":{"fontSize":60.0,"color":"#ffffff"}}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let before = c.call("get_state", json!({}));
    let clip_on = |state: &Value, kind: &str| {
        state["tracks"].as_array().unwrap().iter().find(|t| t["kind"] == kind).unwrap()["clips"][0].clone()
    };
    let (title, music) = (clip_on(&before, "text"), clip_on(&before, "audio"));

    // Nothing prepared the song's sound yet: the call does.
    c.call("cut_to_beats", json!({"dry_run":true}));
    let whole = json!({"range_us": [0, c.call("get_state", json!({}))["assets"][2]["durationUs"]]});
    let job = c.call("analyze", json!({"kind":"beats","asset_id":ids[2],"params":whole}));
    let found = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    let beats = &found["result"]["analysis"];
    assert!((beats["bpm"].as_f64().unwrap() - 128.0).abs() <= 0.1, "{beats}");
    let beats_us: Vec<i64> = serde_json::from_value(beats["beats_us"].clone()).unwrap();
    let steady = beats_us.iter().position(|&b| json!(b) == beats["steady_from_us"]).unwrap();
    let down = beats["first_downbeat"].as_u64().unwrap() as usize;
    assert_eq!(steady % 4, down % 4, "{beats}");

    // Every beat from where it is steady; the video ends on the last bar line of the 130 s song.
    let frame_time = |f: i64| (f as f64 * 1e6 / 30.0).round() as i64;
    let end =
        frame_time(frame_at_30(beats_us.iter().skip(down).step_by(4).copied().rfind(|&b| b <= 130_000_000).unwrap()));
    let mut expected = vec![0];
    expected.extend(beats_us[steady..].iter().map(|&b| frame_time(frame_at_30(b))).filter(|&t| t < end));

    let args = json!({"every":"beat"});
    let mut reader = Client::spawn_at(c.dir.clone(), &c.dir.join("project.nuzky"), false, Some(None));
    let mut dry = args.clone();
    dry["dry_run"] = json!(true);
    let planned = reader.call("cut_to_beats", dry.clone());
    reader.finish();
    reader.dir = PathBuf::new();
    assert_eq!(planned["cut_us"], json!(expected), "{planned}");
    assert_eq!(planned["end_us"], json!(end));
    assert!(expected.iter().any(|&t| t > 120_000_000));
    assert_eq!(planned["repeated"], 0);
    assert_eq!(c.call("get_state", json!({}))["revision"], before["revision"]);

    let run = c.call("begin_run", json!({"label":"beat cut"}))["run_id"].clone();
    let mut apply = args.clone();
    apply["run_id"] = run.clone();
    apply["request_id"] = json!("cut");
    let applied = c.call("cut_to_beats", apply.clone());
    assert_eq!(applied["cut_us"], planned["cut_us"]);
    // So many cuts would stay in the conversation for good, so the state only counts them and a range reads them.
    let whole = c.call("get_state", json!({}));
    assert_eq!(whole["tracks"][0]["clips_omitted"], expected.len());
    assert_eq!(whole["tracks"][0]["clips_between_us"], json!([0, end]));
    let after = c.call("get_state", json!({"range":{"startUs":0,"endUs":end}}));
    let main = after["tracks"][0]["clips"].as_array().unwrap();
    assert_eq!(
        main.iter().map(|m| m["startUs"].clone()).collect::<Vec<_>>(),
        expected.iter().map(|&t| json!(t)).collect::<Vec<_>>()
    );
    let takes: Vec<&Value> = main.iter().map(|m| &m["content"]["assetId"]).collect();
    assert!(takes.iter().enumerate().all(|(i, &take)| take == &ids[i % 2]), "the takes do not take turns");
    assert!(main.iter().all(|m| m["content"]["volume"] == 0.0));
    let (title_after, music_after) = (clip_on(&after, "text"), clip_on(&after, "audio"));
    assert_eq!((&title_after["startUs"], &title_after["durationUs"]), (&title["startUs"], &title["durationUs"]));
    assert_eq!(
        (&music_after["startUs"], &music_after["content"]["sourceInUs"]),
        (&music["startUs"], &music["content"]["sourceInUs"])
    );
    assert_eq!(music_after["startUs"].as_i64().unwrap() + music_after["durationUs"].as_i64().unwrap(), end);
    assert_eq!(applied["music"]["fade_out_us"], 1_875_000);
    // A retry finds the cut already made; other arguments under the same id are refused.
    let revision = after["revision"].clone();
    assert_eq!(c.call("cut_to_beats", apply.clone())["cut_us"], applied["cut_us"]);
    assert_eq!(c.call("get_state", json!({}))["revision"], revision);
    let mut other = apply.clone();
    other["every"] = json!("bar");
    assert!(c.error("cut_to_beats", other).contains("REQUEST_CONFLICT"));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));

    // The exported picture changes colour exactly on the frame of each cut.
    let out = c.dir.join("beats.mp4");
    let job = c.call("export_video", json!({"path":out,"resolution":360,"fps":30}));
    assert_eq!(wait_job(&mut c, &job, Duration::from_secs(300), |_| false)["status"], "done");
    let decoded = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&out)
        .args(["-vf", "scale=4:4", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    let colour = |f: i64| {
        let p = &decoded.stdout[f as usize * 48 + 21..f as usize * 48 + 24];
        match (p[0] > 150 && p[2] < 100, p[2] > 150 && p[0] < 100) {
            (true, false) => "red",
            (false, true) => "blue",
            _ => "other",
        }
    };
    assert_eq!(decoded.stdout.len() as i64 / 48, frame_at_30(end));
    for (i, &cut) in expected.iter().enumerate() {
        let f = frame_at_30(cut);
        let (now, was) = (if i % 2 == 0 { "red" } else { "blue" }, if i % 2 == 0 { "blue" } else { "red" });
        assert_eq!(colour(f), now, "frame {f} at the cut {cut} us");
        if f > 0 {
            assert_eq!(colour(f - 1), was, "frame {} before the cut {cut} us", f - 1);
        }
    }

    c.call("undo_run", json!({"run_id":run}));
    let undone = c.call("get_state", json!({}));
    assert_eq!(undone["tracks"], before["tracks"]);
    c.finish();
}

/// An agent saves a plugin's effect, is told the line of its mistake, puts the fixed effect on a clip, and learns from
/// get_state what the project is drawn without once the plugin is gone.
#[test]
fn a_plugin_effect_is_saved_checked_and_put_on_a_clip_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    place_still(&mut c);
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    let manifest = json!({"nuzkyPlugin": 2, "id": "vhs", "name": "VHS", "description": "A tape look",
        "version": "1.0.0", "effects": [{"id": "vhs", "name": "VHS", "params": [
            {"type": "number", "id": "amount", "label": "Amount", "min": 0, "max": 1, "step": 0.1, "default": 0.5}]}]});
    let looped = "fn effect(p: Pixel) -> vec4<f32> {\n    var c = p.color;\n    for (var i = 0; i < 3; i++) { c *= 0.9; }\n    return c;\n}\n";
    let error = plugin_error(c.error("save_plugin", json!({"manifest": manifest, "effects": {"vhs": looped}})));
    assert!(error.starts_with("PLUGIN_BROKEN: effects/vhs.wgsl:3:5: an effect cannot use loops"), "{error}");
    let dim =
        "fn effect(p: Pixel) -> vec4<f32> {\n    return vec4<f32>(p.color.rgb * (1.0 - p.params[0]), p.color.a);\n}\n";
    // Without a script nothing would read a button or a file or call a tool, so a manifest naming one is refused.
    let refused = [
        ("actions", json!([{"id": "go", "label": "Go"}])),
        ("files", json!(["logo.png"])),
        ("tools", json!(["apply_motion"])),
    ];
    for (field, value) in refused {
        let mut runs = manifest.clone();
        runs[field] = value;
        let error = plugin_error(c.error("save_plugin", json!({"manifest": runs, "effects": {"vhs": dim}})));
        assert!(error.starts_with(&format!("PLUGIN_BROKEN: plugin.json: {field} needs a plugin.js")), "{error}");
    }
    let mut old = manifest.clone();
    old["nuzkyPlugin"] = json!(1);
    let error = plugin_error(c.error("save_plugin", json!({"manifest": old, "effects": {"vhs": dim}})));
    assert!(error.starts_with("PLUGIN_BROKEN: plugin.json: effects needs nuzkyPlugin 2"), "{error}");
    let saved = c.call("save_plugin", json!({"manifest": manifest, "effects": {"vhs": dim}}));
    assert_eq!(saved["plugin"]["status"], "ok", "{saved}");
    assert_eq!(saved["plugin"]["runs"], false, "{saved}");
    assert_eq!(saved["plugin"]["effects"], json!([{"id": "vhs", "status": "ok", "error": null}]), "{saved}");
    let listed = c.call("list_plugins", json!({}));
    assert_eq!(listed["plugins"][0]["manifest"]["effects"][0]["params"][0]["id"], "amount", "{listed}");
    let script = plugin_error(c.error("run_plugin", json!({"id": "vhs", "dry_run": true})));
    assert!(script.starts_with("PLUGIN_NO_SCRIPT"), "{script}");

    let run = c.call("begin_run", json!({"label": "VHS look"}))["run_id"].clone();
    let effect =
        json!({"plugin": "vhs", "effect": "vhs", "name": "VHS", "version": "1.0.0", "params": {"amount": 0.8}});
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "vhs", "edits": [
        {"type": "setEffects", "clipId": clip, "effects": [effect]}]}),
    );
    let five = json!({"type": "setEffects", "clipId": clip, "effects": [effect, effect, effect, effect, effect]});
    assert!(
        c.error("apply_edits", json!({"run_id": run, "request_id": "five", "edits": [five]})).contains("at most 4")
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let state = c.call("get_state", json!({}));
    assert_eq!(state["tracks"][0]["clips"][0]["effects"], json!([effect]));
    assert!(state.get("effect_issues").is_none(), "{state}");

    std::fs::remove_dir_all(c.dir.join("data/nuzky/plugins/vhs")).unwrap();
    let state = c.call("get_state", json!({}));
    assert_eq!(
        state["effect_issues"],
        json!([{"plugin": "vhs", "effect": "vhs", "version": "1.0.0", "clip_ids": [clip],
            "message": "VHS is not installed on this computer, so the clip is drawn without it."}])
    );
    c.finish();
}

/// A phone video lying on its side, with the iPhone's QuickTime tags of when and where, and sound: a voice (a tone
/// with harmonics) for 1 s, 0.4 s of only the room, the voice again, all over 50 Hz mains hum with harmonics and a
/// 15 kHz whine.
fn phone_take(c: &Client) -> PathBuf {
    let flat = ffmpeg_media(
        c,
        "flat.mov",
        &[
            "testsrc2=s=320x180:r=30:d=3",
            "aevalsrc='if(between(t,1,1.4),0,0.3*sin(2*PI*220*t)+0.15*sin(2*PI*440*t)+0.1*sin(2*PI*660*t))\
             +0.02*sin(2*PI*50*t)+0.012*sin(2*PI*100*t)+0.008*sin(2*PI*150*t)+0.004*sin(2*PI*15000*t)':s=48000:d=3",
        ],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
    );
    let path = c.dir.join("IMG_0042.MOV");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-display_rotation", "90", "-i"])
        .arg(&flat)
        .args(["-c", "copy", "-movflags", "use_metadata_tags"])
        .args(["-metadata", "com.apple.quicktime.creationdate=2024-05-12T14:03:22+0200"])
        .args(["-metadata", "com.apple.quicktime.location.ISO6709=+50.0755+014.4378+250.000/"])
        .args(["-metadata", "com.apple.quicktime.make=Apple", "-metadata", "com.apple.quicktime.model=iPhone 15 Pro"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

/// The frame of `path` at `t_us` as FFmpeg shows it, upright, at `width`×`height`.
fn ffmpeg_frame(path: &std::path::Path, t_us: i64, width: u32, height: u32) -> Vec<u8> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", &format!("{:.6}", t_us as f64 / 1e6), "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:{height}:flags=area"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    out.stdout
}

#[test]
fn agents_read_when_where_frames_quiet_and_hum_of_a_clip_over_stdio() {
    // Its own data folder, so no scene model is installed whatever this computer has.
    let mut c = Client::start(true, None, Some(None));
    let take = phone_take(&c);
    let tone = ffmpeg_media(&c, "song.wav", &["sine=frequency=440:sample_rate=48000:duration=2"], &[]);
    let silent =
        ffmpeg_media(&c, "silent.mp4", &["testsrc2=s=160x90:r=30:d=1"], &["-c:v", "libx264", "-preset", "ultrafast"]);
    let run = c.call("begin_run", json!({"label":"inputs"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[take, tone, silent]}))["asset_ids"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let state = c.call("get_state", json!({}));
    let clip = state["tracks"][0]["clips"][0]["id"].clone();

    // When, where and on what, as the file says; the file without tags says nothing.
    let meta = c.call("clip_metadata", json!({}));
    let rows = meta["assets"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{meta}");
    assert_eq!(rows[0]["recorded_at"], "2024-05-12T14:03:22+02:00", "{meta}");
    assert_eq!(rows[0]["time_basis"], "local");
    assert_eq!(rows[0]["location"], json!({"latitude": 50.0755, "longitude": 14.4378, "altitude_m": 250}));
    assert_eq!(rows[0]["device"], "Apple iPhone 15 Pro");
    assert!(rows[1]["recorded_at"].is_null() && rows[1]["location"].is_null(), "{meta}");

    // The file's own frames, upright as FFmpeg shows them, labelled with file and timeline times.
    let result = c.rpc("tools/call", json!({"name":"frame_sheet","arguments":{"clip_id":clip,"count":4,"width":180}}));
    assert_ne!(result["result"]["isError"], true, "{result}");
    let content = &result["result"]["content"];
    let info: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(info["times_us"], json!([375_000, 1_125_000, 1_875_000, 2_625_000]), "{info}");
    assert_eq!(info["timeline_us"], json!([375_000, 1_125_000, 1_875_000, 2_625_000]), "{info}");
    use base64::Engine as _;
    let bytes = base64::prelude::BASE64_STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
    let (sheet, rgba) = decode_png(&bytes);
    // Turned a quarter: 180 wide shows a 180×320 picture, four in a row, each over its 24 px label.
    assert_eq!((sheet.width, sheet.height), (720, 344));
    let reference = ffmpeg_frame(&take, 1_125_000, 180, 320);
    let tile: Vec<u8> = (0..320).flat_map(|y| rgba[(y * 720 + 180) * 4..(y * 720 + 360) * 4].to_vec()).collect();
    let mae = tile.iter().zip(&reference).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / tile.len() as f64;
    assert!(mae < 6.0, "the second frame differs from FFmpeg's by {mae:.1} levels");
    let sideways = ffmpeg_frame(&take, 2_625_000, 180, 320);
    let other = tile.iter().zip(&sideways).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / tile.len() as f64;
    assert!(other > 2.0 * mae, "frames at other times look the same: {other:.1} against {mae:.1}");
    assert!(c.error("frame_sheet", json!({"asset_id":ids[1]})).contains("NO_PICTURE"));
    assert!(c.error("frame_sheet", json!({"asset_id":ids[0],"range_us":[0, 9_000_000]})).contains("INVALID_RANGE"));

    // The quiet place near a cut is in the room's 0.4 s, on a frame, and the voice's middle has none.
    let quiet = c.call("quiet_point", json!({"time_us": 1_150_000}));
    let at = quiet["quiet_us"].as_i64().unwrap();
    assert!((1_000_000..1_400_000).contains(&at) && quiet["pause"] == true, "{quiet}");
    assert_eq!(at * 30 % 1_000_000 / 30, 0, "not on a frame: {quiet}");
    let voice = c.call("quiet_point", json!({"time_us": 2_200_000, "within_us": 100_000}));
    assert_eq!(voice["pause"], false, "{voice}");
    let both = c.call("quiet_point", json!({"times_us": [1_150_000, 2_200_000], "within_us": 100_000}));
    let alone = c.call("quiet_point", json!({"time_us": 1_150_000, "within_us": 100_000}));
    let answer = |mut one: Value| {
        one.as_object_mut().unwrap().retain(|key, _| key != "revision");
        one
    };
    assert_eq!(both["points"], json!([answer(alone), answer(voice)]));
    assert!(c.error("quiet_point", json!({})).contains("INVALID_ARGUMENTS"));

    // Without a run the mix only listens, and names the hum and the whine recorded with the voice.
    let heard = c.call("mix_sound", json!({}))["voice"][0].clone();
    let problems = heard["problems"].as_str().unwrap();
    assert!(problems.contains("50 Hz mains hum") && problems.contains("whine at 15000 Hz"), "{heard}");
    assert_eq!(heard["set"], json!({"cleanVoice": true}));

    // Without the scene model, describing and following say how to get it.
    for (tool, args) in
        [("describe_clip", json!({"clip_id": clip})), ("track_object", json!({"clip_id": clip, "words": "dog"}))]
    {
        let missing = c.error(tool, args);
        assert!(
            missing.contains("MODEL_MISSING") && missing.contains("nuzky vision-models scene"),
            "{tool}: {missing}"
        );
    }
    assert!(c.error("track_object", json!({"clip_id": clip, "words": "  "})).contains("INVALID_ARGUMENTS"));
    // An 11 minute file is looked at 60 times, 11 s apart, by default; only an every_us the agent gives has a limit.
    let long =
        ffmpeg_media(&c, "long.mp4", &["testsrc2=s=64x36:r=1:d=660"], &["-c:v", "libx264", "-preset", "ultrafast"]);
    let run = c.call("begin_run", json!({"label":"long"}))["run_id"].clone();
    let long = c.call("import_media", json!({"run_id":run,"paths":[long]}))["asset_ids"][0].clone();
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let default = c.error("track_object", json!({"asset_id": long, "words": "dog"}));
    assert!(default.contains("MODEL_MISSING"), "{default}");
    let wide = c.error("track_object", json!({"asset_id": long, "words": "dog", "every_us": 11_000_000}));
    assert!(wide.contains("INVALID_ARGUMENTS"), "{wide}");
    assert!(c.error("describe_clip", json!({"asset_id": ids[1]})).contains("NO_PICTURE"));

    // Each only reads: a read-only agent gets the same.
    let mut c = c.restart(false);
    assert_eq!(c.call("clip_metadata", json!({"asset_ids": [ids[0]]}))["assets"][0]["device"], "Apple iPhone 15 Pro");
    assert_eq!(c.call("mix_sound", json!({}))["voice"][0], heard);
    c.finish();
}

/// One call listens to the sample's clean voice, lays a song under all of it that ends with the video and goes down
/// under the speech, and puts the hit of each effect on the picture's change, as one edit the run takes back.
#[test]
fn an_agent_mixes_the_sound_of_a_whole_video_in_one_call() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sample = dunce::canonicalize(root.join("assets/sample/spotlight-effect.mp4")).unwrap();
    let mut c = Client::new(true);
    let run = c.call("begin_run", json!({"label":"sample"}))["run_id"].clone();
    let id = c.call("import_media", json!({"run_id":run,"paths":[sample]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":id}]}));
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"cut","edits":[
            {"type":"trimClip","clipId":clip,"startUs":0,"durationUs":20_000_000,"sourceInUs":0},
            {"type":"splitClip","clipId":clip,"atUs":8_000_000}]}),
    );
    let before = c.call("get_state", json!({}));
    let second = &before["tracks"][0]["clips"][1];
    let (cut, length) = (second["startUs"].as_i64().unwrap(), before["duration_us"].as_i64().unwrap());
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"move","edits":[
            {"type":"setTransition","clipId":second["id"],"transition":{"kind":"whipLeft","durationUs":400_000}}]}),
    );
    let heard = c.call("mix_sound", json!({}));
    assert_eq!(
        (&heard["voice"], &heard["speech"]),
        (&json!("clean, nothing to set"), &json!("every word is clear")),
        "{heard}"
    );
    // A song somebody cut to an intro stays one, also with the volume it came with.
    let intro = c.call("add_sound", json!({"run_id":run,"id":"nuzky:into-the-mist","at_us":0}))["clip_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"intro","edits":[
            {"type":"trimClip","clipId":intro,"startUs":0,"durationUs":6_000_000},
            {"type":"updateClip","clipId":intro,"fadeOutUs":2_000_000}]}),
    );
    let kept = c.call("mix_sound", json!({"run_id":run}))["music"].clone();
    assert_eq!((&kept["kept"], &kept["range_us"]), (&json!(true), &json!([0, 6_000_000])), "{kept}");
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"no-intro","edits":[{"type":"deleteClips","clipIds":[intro]}]}),
    );
    let revision = c.call("get_state", json!({}))["revision"].as_i64().unwrap();
    let asked = json!({"run_id":run,"music":"upbeat","auto_effects":10,"effects":[{"at_us":14_000_000,"sound":"pop"}]});
    let mixed = c.call("mix_sound", asked);
    assert_eq!((&mixed["voice"], &mixed["speech"]), (&heard["voice"], &heard["speech"]), "{mixed}");
    assert_eq!(mixed["revision"], revision + 1, "one edit: {mixed}");
    let effects = mixed["effects"].as_array().unwrap();
    assert_eq!(effects.iter().map(|e| e["at_us"].as_i64().unwrap()).collect::<Vec<_>>(), [cut, 14_000_000], "{mixed}");
    let state = c.call("get_state", json!({}));
    let audio: Vec<&Value> = state["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|track| track["kind"] == "audio")
        .flat_map(|track| track["clips"].as_array().unwrap())
        .collect();
    let (songs, hits): (Vec<&Value>, Vec<&Value>) =
        audio.iter().partition(|clip| clip["content"]["duckDb"].as_f64().unwrap_or(0.0) >= 10.0);
    assert_eq!(songs.first().unwrap()["startUs"], 0, "{state}");
    let end = |clip: &Value| clip["startUs"].as_i64().unwrap() + clip["durationUs"].as_i64().unwrap();
    assert_eq!(songs.iter().map(|clip| end(clip)).max(), Some(length), "{state}");
    assert!(hits.len() == 2 && hits[0]["startUs"].as_i64().unwrap() < cut, "a whoosh starts before its hit: {state}");
    // Music louder than the voice is what the user asked for: it stays so when the sound is mixed again, and the answer
    // warns; the effects already there are not laid a second time.
    let sounds = |c: &mut Client| -> Vec<Value> {
        let state = c.call("get_state", json!({}));
        let tracks = state["tracks"].as_array().unwrap().iter().filter(|track| track["kind"] == "audio");
        tracks.flat_map(|track| track["clips"].as_array().unwrap().clone()).collect()
    };
    let loud = c.call("mix_sound", json!({"run_id":run,"voice":[],"music_under_db":-10,"duck_db":0}));
    assert_eq!((&loud["music"]["under_db"], &loud["music"]["duck_db"]), (&json!(-10), &json!(0)), "{loud}");
    let before = sounds(&mut c);
    let effects = json!([{"at_us":14_000_000,"sound":"pop"}]);
    let again = c.call("mix_sound", json!({"run_id":run,"auto_effects":10,"effects":effects}));
    assert_eq!(sounds(&mut c), before, "{again}");
    assert!([&loud, &again].iter().all(|mixed| mixed["speech"]["hard_to_understand"].is_array()), "{loud} {again}");
    // A passage the music was cut out of stays bare.
    let song = before.iter().find(|clip| clip["startUs"] == 0).unwrap()["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"bare","edits":[{"type":"trimClip","clipId":song,"startUs":0,"durationUs":5_000_000}]}),
    );
    let bare = sounds(&mut c);
    assert_eq!(c.call("mix_sound", json!({"run_id":run}))["music"]["kept"], true);
    assert_eq!(sounds(&mut c), bare);
    let unknown = c.error("mix_sound", json!({"run_id":run,"music":"loud"}));
    assert!(unknown.contains("MUSIC_UNKNOWN") && unknown.contains("calm"), "{unknown}");
    c.finish();
}

/// Where each beep of `hz` starts in the sound of `video`, found 5 ms at a time with the Goertzel filter.
fn beeps(video: &std::path::Path, hz: f64) -> Vec<i64> {
    let decoded = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(video)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    let samples: Vec<f64> =
        decoded.stdout.as_chunks::<2>().0.iter().map(|b| f64::from(i16::from_le_bytes(*b)) / 32768.0).collect();
    let window = 240;
    let k = 2.0 * (2.0 * std::f64::consts::PI * hz / 48_000.0).cos();
    let mut onsets = Vec::new();
    let mut on = false;
    for (i, chunk) in samples.chunks(window).enumerate() {
        let (mut s1, mut s2) = (0.0, 0.0);
        for x in chunk {
            let s = x + k * s1 - s2;
            s2 = s1;
            s1 = s;
        }
        let amplitude = (s1 * s1 + s2 * s2 - k * s1 * s2).max(0.0).sqrt() * 2.0 / chunk.len() as f64;
        if amplitude > 0.1 && !on {
            onsets.push(i as i64 * 5_000);
        }
        on = amplitude > 0.05;
    }
    onsets
}

/// A minute of talk with a word every 2 s, the three that open its chapters said at 880 Hz and the rest at 440 Hz. The
/// agent cuts 6 s out and speeds the rest up by half, then proposes chapters: Nuzky times them on the cut video,
/// refuses lists YouTube would not show, and export_video chapters: true writes the list beside the MP4, where each
/// chapter's time is the second its first word is heard in the file.
#[test]
fn chapters_are_timed_on_the_cut_and_sped_up_video_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let mut c = Client::start(true, None, Some(None));
    let opening = [0usize, 10, 20];
    let at = |k: usize| 500_000 + k as i64 * 2_000_000;
    let tone = |k: usize| if opening.contains(&k) { 880 } else { 440 };
    let sound: Vec<String> = (0..30)
        .map(|k| {
            format!(
                r"between(t\,{:.1}\,{:.1})*sin(2*PI*{}*t)",
                at(k) as f64 / 1e6,
                (at(k) + 300_000) as f64 / 1e6,
                tone(k)
            )
        })
        .collect();
    let video = ffmpeg_media(
        &c,
        "talk.mov",
        &["color=c=gray:s=320x180:r=30:d=60", &format!("aevalsrc=0.5*({}):s=48000:d=60", sound.join("+"))],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
    );
    let asset = nuzky_engine::media::probe(&video, "talk".into()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let words = (0..30)
        .map(|k| nuzky_engine::speech::Word {
            start_us: at(k),
            end_us: at(k) + 300_000,
            text: format!("w{k}."),
            probability: 0.9,
        })
        .collect();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "cs".into(),
        words,
        segments: vec![],
        alignment: None,
        heard: None,
    };
    store.put(&asset, &record).unwrap();

    let run = c.call("begin_run", json!({"label": "chapters"}))["run_id"].clone();
    let edits = json!([{"type":"addAssets","assets":[asset]},{"type":"addClip","assetId":"talk"},
        {"type":"setCanvas","width":320,"height":180}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    let cut = json!([{"type":"rippleDeleteRanges","ranges":[{"startUs":10_000_000,"endUs":16_000_000}]}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"cut","edits":cut}));
    let rest = c.call("get_state", json!({}))["tracks"][0]["clips"][1]["id"].clone();
    let faster = json!([{"type":"updateClip","clipId":rest,"speed":1.5,"keepPitch":true}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"speed","edits":faster}));
    let transcript = c.call("get_transcript", json!({}));
    let key = transcript["transcript_key"].clone();
    // Words 5 to 7 were cut, so source word k is word k - 3 of the transcript from then on.
    let index = |k: usize| if k < 5 { k } else { k - 3 };
    assert_eq!(transcript["words"][index(10)]["text"], "w10.");
    let propose = |c: &mut Client, chapters: Value| {
        let args = json!({"run_id": run, "transcript_key": key, "chapters": chapters});
        c.rpc("tools/call", json!({"name": "propose_chapters", "arguments": args}))
    };
    let refused = |c: &mut Client, chapters: Value| {
        let result = propose(c, chapters);
        assert_eq!(result["result"]["isError"], true, "{result}");
        let text: Value = serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        text["error"].as_str().unwrap().to_owned()
    };
    let chapter = |k: usize, title: &str| json!({"from": index(k), "title": title});
    let revision = c.call("get_state", json!({}))["revision"].clone();
    let close =
        refused(&mut c, json!([chapter(0, "Úvod"), chapter(10, "Proč"), chapter(11, "Hned"), chapter(20, "Jak")]));
    assert!(close.starts_with("CHAPTERS_INVALID") && close.contains(r#"chapter 3 "Hned" at 00:14"#), "{close}");
    let two = refused(&mut c, json!([chapter(0, "Úvod"), chapter(20, "Jak")]));
    assert!(two.starts_with("CHAPTERS_INVALID") && two.contains("3 or more"), "{two}");
    assert!(
        refused(&mut c, json!([chapter(0, "Úvod"), chapter(20, "Jak"), chapter(10, "Proč")]))
            .starts_with("CHAPTER_ORDER")
    );
    assert!(
        refused(&mut c, json!([chapter(0, "Úvod"), chapter(10, "Pro\nč"), chapter(20, "Jak")]))
            .starts_with("CHAPTER_TITLE")
    );
    assert!(
        refused(&mut c, json!([chapter(0, "A"), chapter(10, "B"), {"from": 99, "title": "C"}]))
            .starts_with("CHAPTER_OUTSIDE_TRANSCRIPT")
    );
    assert_eq!(c.call("get_state", json!({}))["revision"], revision, "a refused list changes nothing");
    assert_eq!(c.call("get_chapters", json!({}))["chapters"], json!([]));

    let proposed =
        propose(&mut c, json!([chapter(0, "Úvod"), chapter(10, " Proč to dělat "), chapter(20, "Jak na to")]));
    let proposed = proposed["result"]["structuredContent"].clone();
    // Word 10 is 20.5 s into the file and 16 s of it play from 10 s at 1.5x: 10 + 4.5 / 1.5 = 13 s. Word 20 at 40.5 s
    // plays at 10 + 24.5 / 1.5 = 26.33 s.
    let starts: Vec<_> = proposed["chapters"].as_array().unwrap().iter().map(|c| c["startUs"].clone()).collect();
    assert_eq!(starts, [json!(0), json!(13_000_000), json!(26_333_333)], "{proposed}");
    assert_eq!(proposed["text"], "00:00 Úvod\n00:13 Proč to dělat\n00:26 Jak na to", "{proposed}");
    assert_eq!(proposed["problem"], Value::Null);
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let listed = c.call("get_chapters", json!({}));
    assert_eq!((&listed["text"], &listed["duration_us"]), (&proposed["text"], &json!(39_333_333)), "{listed}");

    let out = c.dir.join("talk export.mp4");
    let job = c.call("export_video", json!({"path": out, "resolution": 180, "fps": 30, "chapters": true}));
    let done = wait_job(&mut c, &job, Duration::from_secs(180), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let file = done["result"]["chapters_path"].as_str().unwrap();
    assert_eq!(file.replace(".chapters.txt", ".mp4"), done["result"]["path"].as_str().unwrap(), "beside the video");
    let text = std::fs::read_to_string(c.dir.join("talk export.chapters.txt")).unwrap();
    assert_eq!(text, "00:00 Úvod\n00:13 Proč to dělat\n00:26 Jak na to\n");

    // In the exported file, the words that open the chapters are heard where the chapters say.
    let heard = beeps(&out, 880.0);
    assert_eq!(heard.len(), 3, "{heard:?}");
    for (chapter, onset) in proposed["chapters"].as_array().unwrap().iter().zip(&heard).skip(1) {
        let start = chapter["startUs"].as_i64().unwrap();
        assert!((start - onset).abs() <= 25_000, "{chapter} starts at {start}, its word is heard at {onset}");
        let seconds = onset / 1_000_000;
        assert_eq!(chapter["time"], format!("00:{seconds:02}"), "{chapter} vs {onset}");
    }
    assert!(heard[0] <= 1_000_000, "the first chapter's word opens the video: {heard:?}");

    let args = json!({"path": c.dir.join("other.mp4"), "resolution": 180, "fps": 30, "chapters": true,
        "leave_out_us": [[2_000_000, 7_000_000]]});
    let again = c.error("export_video", args);
    assert!(again.contains("CHAPTERS_INVALID"), "leaving out 5 s brings the chapters too close: {again}");
    c.finish();
}

/// A project a newer Nuzky saved with what this one does not know: an agent may read it, never save it.
#[test]
fn an_agent_reads_a_project_a_newer_nuzky_saved_and_never_saves_it() {
    let dir = std::env::temp_dir().join(format!("nuzky-mcp-{}", new_id()));
    std::fs::create_dir_all(dir.join("runtime")).unwrap();
    let project = dir.join("project.nuzky");
    let mut file = serde_json::to_value(nuzky_engine::format::Saved::new(&Project::new("From the future"))).unwrap();
    file["savedBy"] = "9.0.0".into();
    file["grade"] = json!({"look": "warm"});
    let bytes = serde_json::to_vec_pretty(&file).unwrap();
    std::fs::write(&project, &bytes).unwrap();

    let nuzky = |args: &[&std::ffi::OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_nuzky"))
            .args(args)
            .env("HOME", dir.join("home"))
            .env("XDG_DATA_HOME", dir.join("data"))
            .env("XDG_CACHE_HOME", dir.join("cache"))
            .env("XDG_RUNTIME_DIR", dir.join("runtime"))
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    let refused = nuzky(&["mcp".as_ref(), "--project".as_ref(), project.as_os_str(), "--allow-write".as_ref()]);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(!refused.status.success(), "{said}");
    assert!(
        said.contains("NEWER_PROJECT: “From the future” was saved by Nuzky 9.0.0 with things this Nuzky"),
        "{said}"
    );
    assert!(said.contains("Without --allow-write it opens to read"), "{said}");

    let mut c = Client::spawn_at(dir.clone(), &project, false, Some(None));
    assert_eq!(c.call("get_state", json!({}))["name"], "From the future");
    assert!(c.error("begin_run", json!({"label": "edit"})).contains("READ_ONLY"));
    c.finish();

    let out = dir.join("frame.png");
    let frame = nuzky(&["frame".as_ref(), project.as_os_str(), "0".as_ref(), out.as_os_str(), "64".as_ref()]);
    let said = String::from_utf8_lossy(&frame.stderr);
    assert!(said.contains("was saved by Nuzky 9.0.0 with what this Nuzky"), "{said}");
    assert_eq!(std::fs::read(&project).unwrap(), bytes);
}

/// An agent sees the takes of a sentence said twice, the cut one too, and keeps another with choose_take: first the
/// take cut short, cutting the whole one, then the whole one again, which comes back while the short one goes.
#[test]
fn choose_take_keeps_another_take_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let mut c = Client::start(true, None, Some(None));
    let video = c.dir.join("talk.mp4");
    let status = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=360x640:r=30:d=10"])
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "10"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"])
        .arg(&video)
        .status()
        .expect("ffmpeg makes the test video");
    assert!(status.success());
    let run = c.call("begin_run", json!({"label":"place"}))["run_id"].clone();
    let asset_id = c.call("import_media", json!({"run_id":run,"paths":[video]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":asset_id}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let asset: nuzky_engine::model::Asset =
        serde_json::from_value(c.call("get_state", json!({}))["assets"][0].clone()).unwrap();
    let mut words = Vec::new();
    let mut t = 500_000;
    for sentence in ["Kamera musí stát.", "Kamera musí stát pevně na stativu.", "Celé to zabere deset minut."] {
        for text in sentence.split(' ') {
            words.push(json!({"start_us":t,"end_us":t + 300_000,"text":format!(" {text}"),"probability":0.9}));
            t += 400_000;
        }
        t += 800_000;
    }
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    store
        .put(
            &asset,
            &Record {
                version: VERSION,
                fingerprint: store.fingerprint(&asset).unwrap(),
                duration_us: asset.duration_us,
                model: "fixture".into(),
                language: "cs".into(),
                words: serde_json::from_value(json!(words)).unwrap(),
                segments: vec![],
                alignment: None,
                heard: None,
            },
        )
        .unwrap();
    let said = |c: &mut Client| {
        let transcript = c.call("get_transcript", json!({}));
        let words: Vec<String> = transcript["words"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| w["text"].as_str().unwrap().trim().to_owned())
            .collect();
        words.join(" ")
    };

    let retakes = c.call("analyze", json!({"kind":"retakes"}));
    assert!(retakes["takes"].is_null(), "before any cut the groups are the takes: {retakes}");
    assert_eq!(retakes["groups"][0]["keep"], 1, "{retakes}");
    assert!(retakes["groups"][0]["sentences"][0].as_str().unwrap().contains(" [incomplete] "), "{retakes}");
    assert_eq!(retakes["groups"][0]["why"], "only whole take");

    let run = c.call("begin_run", json!({"label":"keep the short take"}))["run_id"].clone();
    let stale = retakes["takes_key"].clone();
    let short = c.call("choose_take", json!({"run_id":run,"takes_key":retakes["takes_key"],"group":0,"take":0}));
    assert_eq!(short["restored_us"], 0, "{short}");
    assert!(short["removed_us"].as_i64().unwrap() > 0, "{short}");
    assert_eq!(said(&mut c), "Kamera musí stát. Celé to zabere deset minut.");
    let again = c.error("choose_take", json!({"run_id":run,"takes_key":stale,"group":0,"take":1}));
    assert!(again.contains("INVALID_TAKE"), "the takes changed, so the old key is refused: {again}");
    let retakes = c.call("analyze", json!({"kind":"retakes"}));
    assert_eq!(retakes["transcript_key"], short["transcript_key"]);
    let group = &retakes["takes"][0];
    assert_eq!(group["kept"], 0, "{retakes}");
    assert_eq!(
        (&group["takes"][1]["words"], group["takes"][1]["cut_ids"].as_array().unwrap().len()),
        (&json!(null), 1)
    );

    let whole = c.call("choose_take", json!({"run_id":run,"takes_key":retakes["takes_key"],"group":0,"take":1}));
    assert!(whole["restored_us"].as_i64().unwrap() > 0, "{whole}");
    assert_eq!(said(&mut c), "Kamera musí stát pevně na stativu. Celé to zabere deset minut.");
    let retakes = c.call("analyze", json!({"kind":"retakes"}));
    assert_eq!(retakes["takes"][0]["kept"], 1, "{retakes}");
    let kept = c.error("choose_take", json!({"run_id":run,"takes_key":retakes["takes_key"],"group":0,"take":1}));
    assert!(kept.contains("TAKE_KEPT"), "{kept}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.finish();
}
