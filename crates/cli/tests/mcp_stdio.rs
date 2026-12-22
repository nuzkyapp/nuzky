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
/// Words of get_transcript by name; an agent reads them as [i, start_us, end_us, text], and p when it is low.
fn with_named_words(tool: &str, mut result: Value) -> Value {
    if tool == "get_transcript" {
        for word in result.get_mut("words").and_then(Value::as_array_mut).into_iter().flatten() {
            *word = json!({"i": word[0], "start_us": word[1], "end_us": word[2], "text": word[3], "p": word[4]});
        }
    }
    result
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
        with_named_words(tool, result["result"]["structuredContent"].clone())
    }
    /// The message of a call that must fail.
    fn error(&mut self, tool: &str, args: Value) -> String {
        let result = self.rpc("tools/call", json!({"name":tool,"arguments":args}));
        assert_eq!(result["result"]["isError"], true, "{result}");
        result["result"]["content"][0]["text"].as_str().unwrap().to_owned()
    }
    fn finish(&mut self) {
        self.input.take();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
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

#[cfg(unix)]
#[test]
fn youtube_links_download_with_mocked_ytdlp_and_require_rights() {
    let root = dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let dir = root.join("tmp-test").join(format!("youtube-mcp-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project.nuzky");
    std::fs::write(&project, serde_json::to_vec(&Project::new("YouTube test")).unwrap()).unwrap();
    let audio = dir.join("tone.m4a");
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "sine=frequency=5000:duration=20", "-c:a", "aac"])
        .arg(&audio)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let fake = root.join("tests/e2e/fake_ytdlp");
    let log = dir.join("ytdlp.jsonl");
    let cache = dir.join("cache");
    let runtime = dir.join("runtime");
    let home = dir.join("home");
    let data = dir.join("data/nuzky");
    let offline = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let unavailable = PathBuf::from(format!("http://{}/", offline.local_addr().unwrap()));
    drop(offline);
    let mut env: [(&str, &std::path::Path); 8] = [
        ("NUZKY_YTDLP", &fake),
        ("NUZKY_FAKE_YTDLP_AUDIO", &audio),
        ("NUZKY_FAKE_YTDLP_LOG", &log),
        ("NUZKY_OPENVERSE_URL", &unavailable),
        ("HOME", &home),
        ("NUZKY_DATA_DIR", &data),
        ("XDG_CACHE_HOME", &cache),
        ("XDG_RUNTIME_DIR", &runtime),
    ];
    let mut c = Client::spawn_at_env(dir, &project, true, Some(None), &env);
    // Before any song from a link, music lists only the built-in ones.
    let ids = |found: &Value| found["sounds"].as_array().unwrap().iter().map(|s| s["id"].clone()).collect::<Vec<_>>();
    assert_eq!(ids(&c.call("search_sounds", json!({"query": "", "kind": "music"}))), BUILT_IN_SONGS);
    for query in ["https://music.youtube.com/watch?v=yt_Song0001&list=RDtest", "https://youtu.be/yt_Song0001?si=test"] {
        let found = c.call("search_sounds", json!({"query": query, "kind": "music"}));
        assert_eq!(found["sounds"].as_array().unwrap().len(), 1, "{found}");
        assert_eq!(found["sounds"][0]["id"], "youtube:yt_Song0001");
        assert_eq!(found["sounds"][0]["title"], "Steady Song");
        assert_eq!(found["sounds"][0]["author"], "Test Artist");
        assert_eq!(found["sounds"][0]["durationUs"], 20_000_000);
        assert_eq!(found["more"], false);
        assert_eq!(found["online"], "YouTube");
        assert_eq!(found["rights_confirmed"], false);
    }
    let before = std::fs::read(&log).unwrap();
    assert!(
        c.error("search_sounds", json!({"query": "https://youtube.com/playlist?list=PLtest", "kind": "music"}))
            .contains("PLAYLIST")
    );
    let run = c.call("begin_run", json!({"label": "Add YouTube music"}))["run_id"].clone();
    let unchanged = c.call("get_state", json!({}));
    assert!(
        c.error("add_sound", json!({"run_id": run, "id": "youtube:yt_Song0001", "at_us": 1_500_000}))
            .contains("RIGHTS_UNCONFIRMED")
    );
    assert_eq!(c.call("get_state", json!({})), unchanged);
    assert_eq!(std::fs::read(&log).unwrap(), before);
    let added = c.call(
        "add_sound",
        json!({"run_id": run, "id": "youtube:yt_Song0001", "at_us": 1_500_000, "rights_confirmed": true}),
    );
    assert_eq!(added["start_us"], 1_500_000, "{added}");
    assert_eq!(added["needs_credit"], false);
    assert_eq!(added["credit"], Value::Null);
    // An id with an underscore names its file in the library, so the song is found again.
    let again = c.call("add_sound", json!({"run_id": run, "id": "youtube:yt_Song0001", "at_us": 4_000_000}));
    assert_eq!(again["asset_id"], added["asset_id"], "{again}");
    let state = c.call("get_state", json!({}));
    assert!(
        c.error("add_sound", json!({"run_id": run, "id": "youtube:ytPrivate01", "at_us": 0}))
            .contains("SOUND_UNAVAILABLE")
    );
    assert_eq!(c.call("get_state", json!({})), state);
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let disk: Value = serde_json::from_slice(&std::fs::read(&project).unwrap()).unwrap();
    assert_eq!(disk["assets"].as_array().unwrap().len(), 1);
    assert!(disk["assets"][0]["credit"].is_null());
    let file = dunce::canonicalize(&c.dir).unwrap().join("data/nuzky/sounds/youtube-yt_Song0001.m4a");
    assert_eq!(PathBuf::from(disk["assets"][0]["path"].as_str().unwrap()), file);
    assert_eq!(std::fs::read(&file).unwrap(), std::fs::read(&audio).unwrap());
    let track = disk["tracks"].as_array().unwrap().iter().find(|t| t["id"] == added["track_id"]).unwrap();
    assert_eq!(track["kind"], "audio");
    assert_eq!(track["clips"][0]["startUs"], 1_500_000);
    assert_eq!(track["clips"][0]["content"]["assetId"], added["asset_id"]);
    let settings: Value =
        serde_json::from_slice(&std::fs::read(c.dir.join("data/nuzky/sound-library.json")).unwrap()).unwrap();
    assert_eq!(settings["youtubeRights"], true);
    assert_eq!(
        c.call("search_sounds", json!({"query": "https://youtu.be/yt_Song0001", "kind": "music"}))["rights_confirmed"],
        true
    );
    for line in std::fs::read_to_string(&log).unwrap().lines() {
        let args: Vec<String> = serde_json::from_str(line).unwrap();
        let url = args.iter().position(|arg| arg == "--").unwrap() + 1;
        assert_eq!(args.len(), url + 1);
        assert!(
            args[url] == "https://www.youtube.com/watch?v=yt_Song0001"
                || args[url] == "https://www.youtube.com/watch?v=ytPrivate01"
        );
    }
    c.finish();
    let dir = std::mem::take(&mut c.dir);
    drop(c);
    let missing = dir.join("not-installed");
    env[0] = ("NUZKY_YTDLP", &missing);
    let second = dir.join("second.nuzky");
    std::fs::write(&second, serde_json::to_vec(&Project::new("Another project")).unwrap()).unwrap();
    let before = std::fs::read(&log).unwrap();
    let mut c = Client::spawn_at_env(dir, &second, true, None, &env);
    let run = c.call("begin_run", json!({"label": "Reuse downloaded music"}))["run_id"].clone();
    c.call("add_sound", json!({"run_id": run, "id": "youtube:yt_Song0001", "at_us": 0}));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    assert_eq!(c.call("get_state", json!({}))["assets"][0]["path"], file.to_str().unwrap());
    for query in ["", "sTEAdY", "test ARTIST"] {
        let mut found = c.call("search_sounds", json!({"query": query, "kind": "music"}));
        if query.is_empty() {
            assert_eq!(ids(&found)[..BUILT_IN_SONGS.len()], BUILT_IN_SONGS);
            found["sounds"].as_array_mut().unwrap().drain(..BUILT_IN_SONGS.len());
            assert_eq!(ids(&found), ["youtube:yt_Song0001"]);
        }
        assert_eq!(found["sounds"].as_array().unwrap().len(), 1, "{found}");
        assert_eq!(found["sounds"][0]["id"], "youtube:yt_Song0001");
        assert_eq!(found["sounds"][0]["title"], "Steady Song");
        assert_eq!(found["sounds"][0]["author"], "Test Artist");
        assert_eq!(found["sounds"][0]["durationUs"], 20_000_000);
        if !query.is_empty() {
            assert!(found["online_error"].as_str().unwrap().contains("OFFLINE"), "{found}");
        }
    }
    assert!(c.error("search_sounds", json!({"query": "unmatched", "kind": "music"})).contains("OFFLINE"));
    assert_eq!(std::fs::read(&log).unwrap(), before);
    assert!(
        c.error("search_sounds", json!({"query": "https://youtu.be/ytSlow00001", "kind": "music"}))
            .contains("YTDLP_MISSING")
    );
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

#[test]
fn clip_sound_settings_apply_and_reject_silent_media_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    place_still(&mut c);
    let image = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    let run = c.call("begin_run", json!({"label": "Sound settings"}))["run_id"].clone();
    let sound = c.call("add_sound", json!({"run_id": run, "id": "nuzky:whoosh", "at_us": 0}))["clip_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "sound", "edits": [
            {"type": "updateClip", "clipId": sound, "dereverb": 0.8, "normalize": true, "leveler": 0.5}
        ]}),
    );
    let before = c.call("get_state", json!({}));
    for (i, settings) in [
        json!({"dereverb": 0.8, "normalize": true, "leveler": 0.5}),
        json!({"cleanVoice": true}),
        json!({"dereverb": 0.8}),
        json!({"normalize": true}),
        json!({"leveler": 0.5}),
        json!({"mono": "left"}),
    ]
    .into_iter()
    .enumerate()
    {
        let mut edit = json!({"type": "updateClip", "clipId": image, "volume": 0.3});
        edit.as_object_mut().unwrap().extend(settings.as_object().unwrap().clone());
        let error =
            c.error("apply_edits", json!({"run_id": run, "request_id": format!("silent-{i}"), "edits": [edit]}));
        assert!(error.contains("no sound"), "{error}");
        assert_eq!(c.call("get_state", json!({})), before);
    }
    c.call("apply_edits", json!({"run_id": run, "request_id": "off", "edits": [
        {"type": "updateClip", "clipId": image, "cleanVoice": false, "dereverb": 0.0, "normalize": false, "leveler": 0.0}
    ]}));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let disk: Project = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    let clip = disk.tracks.iter().flat_map(|t| &t.clips).find(|clip| json!(clip.id) == sound).unwrap();
    assert!(matches!(
        clip.content,
        nuzky_engine::model::ClipContent::Media { dereverb: 0.8, normalize: true, leveler: 0.5, .. }
    ));
    let run = c.call("begin_run", json!({"label": "Clamp strengths"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "clamp", "edits": [
            {"type": "updateClip", "clipId": sound, "dereverb": 2.0, "leveler": -1.0}
        ]}),
    );
    let state = c.call("get_state", json!({}));
    let clip = state["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|t| t["clips"].as_array().unwrap())
        .find(|clip| clip["id"] == sound)
        .unwrap();
    assert_eq!(clip["content"]["dereverb"], 1.0);
    assert!(clip["content"].get("leveler").is_none());
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

/// A video recorded with a microphone on the left only: once its sound is prepared, get_state says so, and the
/// agent plays that side in both ears with updateClip mono, which the saved project keeps.
#[test]
fn a_recording_on_one_side_is_named_and_plays_mono_over_stdio() {
    let mut c = Client::new(true);
    let lav = ffmpeg_media(
        &c,
        "lav.mp4",
        &["testsrc2=s=360x640:r=30:d=2", "aevalsrc=0.25*sin(2*PI*440*t)|0:s=48000:d=2"],
        &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"],
    );
    let run = c.call("begin_run", json!({"label": "Mono"}))["run_id"].clone();
    let id = c.call("import_media", json!({"run_id": run, "paths": [lav]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id": run, "request_id": "place", "edits": [{"type": "addClip", "assetId": id}]}));
    let state = c.call("get_state", json!({}));
    let asset: nuzky_engine::model::Asset = serde_json::from_value(state["assets"][0].clone()).unwrap();
    assert!(state["assets"][0].get("soundOnlyIn").is_none(), "named before the sound is prepared: {state}");
    nuzky_engine::audio::ensure_pcm(&c.dir.join("cache"), &asset, |_| Ok(())).unwrap();
    let state = c.call("get_state", json!({}));
    assert_eq!(state["assets"][0]["soundOnlyIn"], "left", "{state}");
    let clip = state["tracks"][0]["clips"][0]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "mono", "edits": [
            {"type": "updateClip", "clipId": clip, "mono": "left"}
        ]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let disk: Project = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    assert!(matches!(
        disk.tracks[0].clips[0].content,
        nuzky_engine::model::ClipContent::Media { mono: nuzky_engine::model::Mono::Left, .. }
    ));
    c.finish();
}

/// An iPhone video with Apple spatial audio, which FFmpeg cannot decode, beside its stereo sound imports with sound;
/// one whose only sound is spatial imports without, and import_media tells the agent why. The spatial track is a
/// 4-channel PCM track whose sample entry is renamed to `apac`; at 96 kHz, FFmpeg 6 as well as later writes it as `lpcm`.
#[test]
fn a_video_whose_only_sound_is_spatial_audio_imports_without_sound_and_says_why_over_stdio() {
    let mut c = Client::new(true);
    let spatial = |name: &str, extra: &[&str], output: &[&str]| {
        let mut inputs = vec!["testsrc2=s=360x640:r=30:d=2", "aevalsrc=0.25*sin(2*PI*880*t)|0|0|0:s=96000:d=2"];
        inputs.extend(extra);
        let path = ffmpeg_media(&c, name, &inputs, &[output, &["-c:v", "libx264", "-preset", "ultrafast"]].concat());
        let mut bytes = std::fs::read(&path).unwrap();
        let at = bytes.windows(4).position(|w| w == b"lpcm").expect("the 4-channel track is lpcm");
        bytes[at..at + 4].copy_from_slice(b"apac");
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let both = spatial(
        "both.mov",
        &["sine=frequency=440:sample_rate=48000:duration=2"],
        &[
            "-map",
            "0:v",
            "-map",
            "2:a",
            "-map",
            "1:a",
            "-c:a:0",
            "aac",
            "-c:a:1",
            "pcm_s16le",
            "-disposition:a:1",
            "default",
        ],
    );
    let only = spatial("only.mov", &[], &["-map", "0:v", "-map", "1:a", "-c:a", "pcm_s16le"]);
    let run = c.call("begin_run", json!({"label": "Spatial audio"}))["run_id"].clone();
    let imported = c.call("import_media", json!({"run_id": run, "paths": [both, only]}));
    let ids = imported["asset_ids"].as_array().unwrap().clone();
    assert_eq!(
        imported["without_sound"],
        json!([{"asset_id": ids[1], "reason": "Nuzky cannot play Apple spatial audio and there is no other sound. Export again with stereo sound"}]),
        "{imported}"
    );
    let state = c.call("get_state", json!({}));
    assert_eq!(
        (&state["assets"][0]["hasAudio"], &state["assets"][1]["hasAudio"]),
        (&json!(true), &json!(false)),
        "{state}"
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

#[test]
fn initialize_list_state_edit_end_undo_over_stdio() {
    let mut c = Client::new(true);
    let list = c.rpc("tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 63);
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

#[test]
fn get_state_shares_caption_defaults_and_keeps_filtered_clips_full_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"caption state"}))["run_id"].clone();
    let segments: Vec<Value> = (0..150i64)
        .map(|i| {
            json!({"startUs":i * 500_000,"endUs":(i + 1) * 500_000,"text":"read this",
            "words":[{"text":"read","startUs":i * 500_000,"endUs":i * 500_000 + 250_000},
                     {"text":"this","startUs":i * 500_000 + 250_000,"endUs":(i + 1) * 500_000}]})
        })
        .collect();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"captions","edits":[
        {"type":"addCaptions","segments":segments,"style":{"fontSize":64.0,"color":"#ffffff","highlight":"#ffe14d"}}]}),
    );
    let full = c.call("get_state", json!({"range":{"startUs":0,"endUs":75_000_000}}));
    let first = full["tracks"][1]["clips"][0]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"exception","edits":[
        {"type":"updateClip","clipId":first,"style":{"fontSize":64.0,"color":"#ff0000","highlight":"#ffe14d"},
         "transform":{"x":0.0,"y":0.25,"scale":1.0,"rotation":0.0,"opacity":1.0}}]}),
    );
    let full = c.call("get_state", json!({"range":{"startUs":0,"endUs":75_000_000}}));
    let compact = c.call("get_state", json!({}));
    let before = full.to_string().chars().count();
    let after = compact.to_string().chars().count();
    eprintln!("get_state, 150 karaoke captions: full {before}, unfiltered {after} characters");
    let (track, original) = (&compact["tracks"][1], &full["tracks"][1]);
    assert_eq!(track["shared_style"], original["clips"][1]["content"]["style"]);
    assert_eq!(track["shared_transform"], original["clips"][1]["content"]["transform"]);
    assert_eq!(track["words_omitted"], true);
    for (i, clip) in track["clips"].as_array().unwrap().iter().enumerate() {
        assert!(clip["content"].get("words").is_none());
        for field in ["style", "transform"] {
            if i == 0 {
                assert_eq!(clip["content"][field], original["clips"][i]["content"][field]);
            } else {
                assert!(clip["content"].get(field).is_none());
            }
        }
    }
    assert!(after * 2 < before, "{before} -> {after}");
    let ids: Vec<Value> = original["clips"].as_array().unwrap().iter().map(|clip| clip["id"].clone()).collect();
    assert_eq!(c.call("get_state", json!({"clip_ids":ids})), full);
    assert_eq!(compact["tracks"][0], full["tracks"][0]);
    assert_eq!(compact["filtered"], false);
    assert_eq!(full["filtered"], true);
    assert_eq!(original["clips"][0]["content"]["words"].as_array().unwrap().len(), 2);
    assert!(original.get("shared_style").is_none() && original.get("words_omitted").is_none());
    // Unfiltered clips leave out what says nothing; a filtered clip keeps every field, as pasteClips takes it.
    let (short, whole) = (track["clips"][1].as_object().unwrap(), original["clips"][1].as_object().unwrap());
    assert!(whole.contains_key("animIn") && whole.contains_key("keyframes") && whole.contains_key("transitionIn"));
    assert_eq!(short.keys().collect::<Vec<_>>(), ["content", "durationUs", "id", "startUs"]);

    // A long video's captions would pass what Claude Code hands its model, so the longest track gives its count.
    let many: Vec<Value> = (0..1500i64)
        .map(|i| json!({"startUs":i * 500_000,"endUs":(i + 1) * 500_000,"text":format!("caption {i}")}))
        .collect();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"many","edits":[
        {"type":"addCaptions","segments":many,"style":{"fontSize":64.0,"color":"#ffffff"}}]}),
    );
    let long = c.call("get_state", json!({}));
    assert!(long.to_string().len() <= 45_000, "{} characters", long.to_string().len());
    let tracks = long["tracks"].as_array().unwrap();
    let omitted: Vec<_> = tracks.iter().filter(|track| !track["clips_omitted"].is_null()).collect();
    assert_eq!(omitted.len(), 1, "{long}");
    assert_eq!((&omitted[0]["clips_omitted"], &omitted[0]["clips"]), (&json!(1500), &json!([])));
    assert!(tracks.iter().any(|track| track["clips"].as_array().unwrap().len() == 150));
    assert_eq!(long["caption_stats"]["count"], 1650);
    let part = c.call("get_state", json!({"range":{"startUs":0,"endUs":5_000_000}}));
    let read = part["tracks"].as_array().unwrap().iter().find(|track| track["id"] == omitted[0]["id"]).unwrap();
    assert_eq!(read["clips"].as_array().unwrap().len(), 10);
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.finish();
}

#[test]
fn apply_edits_accepts_a_stringified_array_over_stdio() {
    let mut c = Client::new(true);
    let list = c.rpc("tools/list", json!({}));
    let apply = list["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "apply_edits").unwrap();
    assert_eq!(apply["inputSchema"]["properties"]["edits"]["type"], "array");
    let run = c.call("begin_run", json!({"label":"rename"}))["run_id"].clone();
    let edits = json!([{"type":"renameProject","name":"Stringified edits"}]).to_string();
    c.call("apply_edits", json!({"run_id":run,"request_id":"rename","edits":edits}));
    assert_eq!(c.call("get_state", json!({}))["name"], "Stringified edits");
    for edits in ["not JSON", "{}", "[{}]"] {
        let error = c.error("apply_edits", json!({"run_id":run,"request_id":"invalid","edits":edits}));
        assert!(error.contains("INVALID_ARGUMENTS") && error.contains("edits must be a JSON array"), "{error}");
    }
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
}

/// An agent restyled 117 karaoke captions one updateClip each and got back 64 thousand characters it could not
/// read. A batch that big now answers with the ids and how many clips were left out, the same on a retry, while a
/// small batch still shows its clips in full.
#[test]
fn a_restyle_of_every_caption_answers_short_enough_to_read_over_stdio() {
    let mut c = Client::new(true);
    let run = c.call("begin_run", json!({"label":"restyle captions"}))["run_id"].clone();
    let segments: Vec<Value> = (0..117i64)
        .map(|i| {
            let words: Vec<Value> = ["so", "this", "is", "it"]
                .iter()
                .zip(0i64..)
                .map(|(w, j)| json!({"text":w,"startUs":i * 1_000_000 + j * 250_000,"endUs":i * 1_000_000 + (j + 1) * 250_000}))
                .collect();
            json!({"startUs":i * 1_000_000,"endUs":(i + 1) * 1_000_000,"text":"so this is it","words":words})
        })
        .collect();
    let style = json!({"fontSize":64.0,"color":"#ffffff","bold":true});
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"captions","edits":[{"type":"addCaptions","segments":segments,"style":style}]}),
    );
    let tracks = c.call("get_state", json!({}))["tracks"].clone();
    let captions = tracks.as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap();
    let ids: Vec<Value> = captions["clips"].as_array().unwrap().iter().map(|clip| clip["id"].clone()).collect();
    assert_eq!(ids.len(), 117);
    let restyle = |request: &str, ids: &[Value], size: f64| {
        let edits: Vec<Value> = ids
            .iter()
            .map(|id| json!({"type":"updateClip","clipId":id,"style":{"fontSize":size,"color":"#ffcc00","bold":true}}))
            .collect();
        json!({"name":"apply_edits","arguments":{"run_id":run,"request_id":request,"edits":edits}})
    };
    let big = c.rpc("tools/call", restyle("restyle", &ids, 72.0));
    let text = big["result"]["content"][0]["text"].as_str().unwrap();
    eprintln!("apply_edits of 117 updateClip answered {} characters", text.len());
    assert!(text.len() < 4_000, "{} characters", text.len());
    let result = &big["result"]["structuredContent"];
    assert_eq!(result["changed"].as_array().unwrap(), &ids);
    assert!(result.get("clips").is_none(), "{result}");
    assert_eq!(result["clips_omitted"], 117);
    assert_eq!(
        c.rpc("tools/call", restyle("restyle", &ids, 72.0))["result"],
        big["result"],
        "a retry answers the same"
    );

    let small = c.call("apply_edits", restyle("small", &ids[..2], 80.0)["arguments"].clone());
    let clips = small["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0]["content"]["style"]["fontSize"], 80.0);
    assert!(clips[0]["content"]["words"].is_array(), "{}", clips[0]);
    assert!(small.get("clips_omitted").is_none());
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.finish();
}

/// The guide's B-roll over a phrase: a screenshot in a corner window from the first word to the last,
/// then made a round bubble with a border.
#[test]
fn picture_in_picture_over_a_phrase_with_crop_and_shape_over_stdio() {
    let mut c = Client::new(true);
    let (talk, screen) = (c.dir.join("talk.ppm"), c.dir.join("screen.ppm"));
    std::fs::write(&talk, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
    std::fs::write(&screen, [b"P6\n4 2\n255\n".as_slice(), &[200; 24]].concat()).unwrap();
    let run = c.call("begin_run", json!({"label":"b-roll"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[talk, screen]}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},
        {"type":"addPictureInPicture","assetId":ids[1],"startUs":1_000_000,"durationUs":1_500_000}]);
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"place","edits":edits}));
    let pip = c.call("get_state", json!({}))["tracks"][1]["clips"][0].clone();
    assert_eq!((&pip["startUs"], &pip["durationUs"]), (&json!(1_000_000), &json!(1_500_000)));
    assert!((pip["content"]["shape"]["radius"].as_f64().unwrap() - 0.15).abs() < 1e-6, "{pip}");
    let mut transform = pip["content"]["transform"].clone();
    transform["crop"] = json!({"left":0.25,"right":0.25});
    let round = json!({"radius":1.0,"borderWidth":8.0,"borderColor":"#ffffff","shadow":0.5});
    let update = |request: &str, transform: &Value, shape: &Value| {
        json!({"run_id":run["run_id"],"request_id":request,
            "edits":[{"type":"updateClip","clipId":pip["id"],"transform":transform,"shape":shape}]})
    };
    c.call("apply_edits", update("round", &transform, &round));
    let mut wide_open = transform.clone();
    wide_open["crop"] = json!({"left":0.6,"right":0.5});
    assert!(c.error("apply_edits", update("too-much", &wide_open, &round)).contains("crop must leave"));
    let broken = json!({"radius":2});
    assert!(c.error("apply_edits", update("broken", &transform, &broken)).contains("shape of"));
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
    let disk: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    let content = &disk["tracks"][1]["clips"][0]["content"];
    assert_eq!((&content["shape"], &content["transform"]["crop"]["left"]), (&round, &json!(0.25)), "{content}");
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

/// An agent shows a picture only inside a rectangle that slides from its left half to its right half, and
/// `nuzky frame` draws the picture there at the start and at the end.
#[test]
fn an_agent_masks_a_clip_and_moves_the_mask_with_keyframes_over_stdio() {
    let mut c = Client::new(true);
    let picture = c.dir.join("white.ppm");
    std::fs::write(&picture, [b"P6\n64 36\n255\n".as_slice(), &[230; 64 * 36 * 3]].concat()).unwrap();
    let run = c.call("begin_run", json!({"label":"mask"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[picture]}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},{"type":"setCanvas","width":64,"height":36}]);
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"place","edits":edits}));
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0].clone();
    let at = |x: f64| {
        let mask = json!({"kind":"rectangle","x":x,"y":0,"width":0.4,"height":0.9,"rotation":0,"feather":0});
        json!({"x":0,"y":0,"scale":1,"rotation":0,"opacity":1,"mask":mask})
    };
    let edit = |request: &str, edits: Value| json!({"run_id":run["run_id"],"request_id":request,"edits":edits});
    let end = clip["durationUs"].as_i64().unwrap();
    let keys = json!([{"tUs":0,"transform":at(-0.25)},{"tUs":end,"transform":at(0.25)}]);
    c.call("apply_edits", edit("move", json!([{"type":"setKeyframes","clipId":clip["id"],"keyframes":keys}])));
    let mut flat = at(0.0);
    flat["mask"]["width"] = json!(0);
    let refused =
        c.error("apply_edits", edit("flat", json!([{"type":"updateClip","clipId":clip["id"],"transform":flat}])));
    assert!(refused.contains("a mask's centre"), "{refused}");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
    let project = c.dir.join("project.nuzky");
    let disk: Value = serde_json::from_slice(&std::fs::read(&project).unwrap()).unwrap();
    let saved = &disk["tracks"][0]["clips"][0]["keyframes"][1]["transform"]["mask"];
    assert_eq!(
        (&saved["kind"], &saved["x"], saved.get("invert")),
        (&json!("rectangle"), &json!(0.25), None),
        "{saved}"
    );

    // Brightness of each column of the frame at `secs`, read through FFmpeg.
    let columns = |secs: &str| {
        let out = c.dir.join(format!("frame-{secs}.png"));
        let cli = Command::new(env!("CARGO_BIN_EXE_nuzky"))
            .arg("frame")
            .arg(&project)
            .arg(secs)
            .arg(&out)
            .env("HOME", &c.dir)
            .env("NUZKY_DATA_DIR", c.dir.join("data"))
            .env("XDG_CACHE_HOME", c.dir.join("cache"))
            .output()
            .unwrap();
        assert!(cli.status.success(), "{}", String::from_utf8_lossy(&cli.stderr));
        let rgba = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-"])
            .output()
            .unwrap()
            .stdout;
        (0..64).map(|x| rgba[18 * 64 + x]).collect::<Vec<u8>>()
    };
    let (start, last) = (columns("0"), columns(&format!("{}", (end - 1) as f64 / 1e6)));
    // The rectangle is 0.4 of the width: x 3.2 to 28.8 at the start, 35.2 to 60.8 at the end.
    assert!(start[16] > 200 && start[1] < 30 && start[48] < 30, "start {start:?}");
    assert!(last[48] > 200 && last[33] < 30 && last[62] < 30 && last[16] < 30, "end {last:?}");
}

/// Reframe's Stack and Fade need no face model: Stack lays the clip over the top half and a silent copy of it over
/// the bottom half, and Fade then takes the copy away and fits the picture whole over the canvas's blur.
#[test]
fn reframe_stacks_and_fades_a_wide_clip_without_a_model_over_stdio() {
    let mut c = Client::new(true);
    let wide = c.dir.join("wide.ppm");
    std::fs::write(&wide, [b"P6\n16 8\n255\n".as_slice(), &[120; 16 * 8 * 3]].concat()).unwrap();
    let run = c.call("begin_run", json!({"label":"layout"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[wide]}))["asset_ids"].clone();
    let place = json!([{"type":"addClip","assetId":ids[0]},{"type":"setCanvas","width":1920,"height":1080}]);
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"place","edits":place}));
    assert!(c.error("reframe", json!({"run_id":run["run_id"],"format":"9:16","layout":"tile"})).contains("tile"));

    let job = c.call("reframe", json!({"run_id":run["run_id"],"format":"9:16","layout":"stack"}));
    let done = c.call("job", json!({"job_id":job["job_id"],"action":"wait"}));
    assert_eq!((&done["status"], &done["result"]["layout"]), (&json!("done"), &json!("stack")), "{done}");
    let state = c.call("get_state", json!({}));
    assert_eq!((&state["canvas"]["width"], &state["canvas"]["height"]), (&json!(1080), &json!(1920)), "{state}");
    let (clip, copy) = (&state["tracks"][0]["clips"][0], &state["tracks"][1]["clips"][0]);
    assert_eq!(done["result"]["clips"], json!([clip["id"]]), "{done}");
    assert_eq!((&copy["content"]["assetId"], &copy["content"]["volume"]), (&ids[0], &json!(0.0)), "{state}");
    assert_eq!((&copy["startUs"], &copy["durationUs"]), (&clip["startUs"], &clip["durationUs"]), "{state}");
    let y = |c: &Value| c["content"]["transform"]["y"].as_f64().unwrap();
    assert_eq!((y(clip), y(copy)), (-0.25, 0.25), "{state}");

    let job = c.call("reframe", json!({"run_id":run["run_id"],"format":"9:16","layout":"fade"}));
    assert_eq!(c.call("job", json!({"job_id":job["job_id"],"action":"wait"}))["status"], "done");
    let state = c.call("get_state", json!({}));
    let video = state["tracks"].as_array().unwrap().iter().filter(|t| t["kind"] == "video").count();
    assert_eq!(video, 1, "the copy is gone: {state}");
    let content = &state["tracks"][0]["clips"][0]["content"];
    assert_eq!((content.get("transform"), &state["canvas"]["backgroundBlur"]), (None, &json!(0.5)), "{state}");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
}

/// B-roll from a screen recording: "Teď otevřu Claudu Code." names the recording of the Claude Code window in its Czech
/// ending, so find_broll suggests it over that sentence with why and the edit that places it; once placed it is not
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
    assert!(b["reason"].as_str().unwrap().contains("Ghostty · ✳ Claude Code"), "{b}");
    let edit = json!({"type": "addOverlay", "assetId": "claude", "startUs": 200_000, "durationUs": 2_600_000});
    assert_eq!(b["edit"], edit);

    let key = found["transcript_key"].clone();
    let none = c.call("find_broll", json!({"words": [4, 6], "transcript_key": key}));
    assert_eq!(none["suggestions"], json!([]));
    assert!(c.error("find_broll", json!({"words": [0, 3]})).contains("transcript_key"));
    // The whole talk lasts 4.7 s; the 4 s recording covers only its first 4 s, and says so.
    let short = c.call("find_broll", json!({"words": [0, 6], "transcript_key": key}));
    let short = &short["suggestions"][0];
    assert_eq!(
        (&short["duration_us"], &short["edit"]["durationUs"]),
        (&json!(4_000_000), &json!(4_000_000)),
        "{short}"
    );
    assert!(short["reason"].as_str().unwrap().contains("shorter than the 4.7 s said"), "{short}");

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
        assert_eq!((&cut["index"], &cut["start_us"]), (&json!(i), &json!(i * 10_000_000)), "{cut}");
        assert_eq!(cut["words"], json!([i * 100, i * 100 + 99]), "every word, in exactly one cut");
        assert_eq!(cut["text"], (i * 100..i * 100 + 100).map(said).collect::<Vec<_>>().join(" "));
    }

    let written = c.call("get_cuts", json!({"path": "cuts.json"}));
    assert_eq!((&written["count"], written.get("cuts")), (&json!(40), None), "{written}");
    let file: Value = serde_json::from_slice(&std::fs::read(c.dir.join("cuts.json")).unwrap()).unwrap();
    assert_eq!(file["cuts"], json!(cuts));
    assert!(c.error("get_cuts", json!({"path": "cuts.json"})).contains("OUTPUT_EXISTS"));
    assert!(c.error("get_cuts", json!({"path": "project.nuzky.checkpoint.json"})).contains("INVALID_ARGUMENTS"));

    let run = c.call("begin_run", json!({"label": "one more cut"}));
    let split = json!([{"type": "splitClip", "clipId": first, "atUs": 5_000_000}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "split", "edits": split}));
    assert!(c.error("get_cuts", json!({"cursor": pages[0]})).contains("CUTS_CHANGED"));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.finish();
}

/// An agent that captions a video also names it from what is said, but only while it is still "Untitled project":
/// a name the user gave stays, the name saves with the captions and undoing the run brings "Untitled project" back.
#[test]
fn build_captions_names_only_an_untitled_project_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};

    let mut c = Client::start(true, None, Some(None));
    let video = c.dir.join("talk.mp4");
    assert!(
        Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=16x16:r=30:d=3"])
            .args(["-f", "lavfi", "-i", "sine=frequency=330:duration=3", "-c:v", "libx264", "-preset", "ultrafast"])
            .args(["-c:a", "aac"])
            .arg(&video)
            .status()
            .unwrap()
            .success()
    );
    let asset = nuzky_engine::media::probe(&video, "take".into()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let words = ["My", "new", "bike."]
        .iter()
        .enumerate()
        .map(|(i, text)| nuzky_engine::speech::Word {
            start_us: 200_000 + i as i64 * 800_000,
            end_us: 700_000 + i as i64 * 800_000,
            text: (*text).into(),
            probability: 0.9,
        })
        .collect();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "en".into(),
        words,
        segments: vec![],
        alignment: None,
    };
    store.put(&asset, &record).unwrap();
    let saved_name = |c: &Client| {
        let disk: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
        disk["name"].as_str().unwrap().to_string()
    };

    let run = c.call("begin_run", json!({"label": "captions"}));
    let place = json!([{"type": "addAssets", "assets": [asset]}, {"type": "addClip", "assetId": "take"}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "place", "edits": place}));
    let kept = c.call("build_captions", json!({"run_id": run["run_id"], "project_name": "My new bike"}));
    assert!(kept.get("project_named").is_none(), "{kept}");
    assert_eq!(saved_name(&c), "Original", "a name the user gave was replaced");
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));

    let run = c.call("begin_run", json!({"label": "untitled"}));
    let untitled = json!([{"type": "renameProject", "name": "Untitled project"}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "untitled", "edits": untitled}));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));

    let run = c.call("begin_run", json!({"label": "captions again"}));
    let long = c.error("build_captions", json!({"run_id": run["run_id"], "project_name": "a".repeat(81)}));
    assert!(long.contains("project_name"), "{long}");
    assert_eq!(saved_name(&c), "Untitled project");
    let named = c.call("build_captions", json!({"run_id": run["run_id"], "project_name": "  My new bike  "}));
    assert_eq!(named["project_named"], "My new bike", "{named}");
    assert!(named["caption_count"].as_u64().unwrap() > 0, "{named}");
    assert_eq!(saved_name(&c), "My new bike");
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.call("undo_run", json!({"run_id": run["run_id"]}));
    assert_eq!(saved_name(&c), "Untitled project", "undoing the captions left the name");
    c.finish();
}

/// The Reel agent's restyle: captions built where it wants them, one rewritten by hand, then made bigger and moved
/// with one command that keeps every caption, its id and its text; undoing that run brings the look back.
#[test]
fn restyle_track_changes_every_caption_in_place_over_stdio() {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};

    let mut c = Client::start(true, None, Some(None));
    let video = c.dir.join("talk.mp4");
    assert!(
        Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=16x16:r=30:d=4"])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=4", "-c:v", "libx264", "-preset", "ultrafast"])
            .args(["-c:a", "aac"])
            .arg(&video)
            .status()
            .unwrap()
            .success()
    );
    let asset = nuzky_engine::media::probe(&video, "take".into()).unwrap();
    let store = TranscriptStore::at(c.dir.join("data/nuzky/transcripts")).unwrap();
    let words = ["Save", "450", "every", "month."]
        .iter()
        .enumerate()
        .map(|(i, text)| nuzky_engine::speech::Word {
            start_us: 200_000 + i as i64 * 800_000,
            end_us: 700_000 + i as i64 * 800_000,
            text: (*text).into(),
            probability: 0.9,
        })
        .collect();
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "en".into(),
        words,
        segments: vec![],
        alignment: None,
    };
    store.put(&asset, &record).unwrap();
    let captions = |c: &mut Client| {
        let state = c.call("get_state", json!({"range":{"startUs":0,"endUs":i64::MAX}}));
        state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap().clone()
    };

    let run = c.call("begin_run", json!({"label": "captions"}));
    let place = json!([{"type": "addAssets", "assets": [asset]}, {"type": "addClip", "assetId": "take"}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "place", "edits": place}));
    c.call(
        "build_captions",
        json!({"run_id": run["run_id"], "max_words": 2, "transform": {"y": 0.125, "scale": 1.25}}),
    );
    let built = captions(&mut c);
    assert!(built["clips"].as_array().unwrap().len() > 1, "{built}");
    for clip in built["clips"].as_array().unwrap() {
        let transform = &clip["content"]["transform"];
        assert_eq!((&transform["x"], &transform["y"], &transform["scale"]), (&json!(0.0), &json!(0.125), &json!(1.25)));
    }
    let first = built["clips"][0]["id"].clone();
    let last = built["clips"].as_array().unwrap().last().unwrap()["id"].clone();
    let rise = json!([{"tUs": 0, "transform": {"x": 0.0, "y": 0.25, "scale": 1.0, "rotation": 0.0, "opacity": 1.0}},
        {"tUs": 300_000, "transform": {"x": 0.0, "y": 0.2, "scale": 1.0, "rotation": 0.0, "opacity": 1.0}}]);
    let by_hand = json!([{"type": "updateClip", "clipId": first, "text": "Keep 450"},
        {"type": "setKeyframes", "clipId": last, "keyframes": rise}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "by-hand", "edits": by_hand}));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    let before = captions(&mut c);

    let run = c.call("begin_run", json!({"label": "bigger and higher"}));
    let restyle = |request: &str, track: &Value, style: Value, transform: Value| {
        json!({"run_id": run["run_id"], "request_id": request,
            "edits": [{"type": "restyleTrack", "trackId": track, "style": style, "transform": transform}]})
    };
    let main = json!("main");
    let wrong = c.error("apply_edits", restyle("main", &main, json!({"fontSize": 140.0}), Value::Null));
    assert!(wrong.contains("text track"), "{wrong}");
    let tiny = c.error("apply_edits", restyle("tiny", &before["id"], json!({"fontSize": -1.0}), Value::Null));
    assert!(tiny.contains("text style"), "{tiny}");
    let typo = c.error("apply_edits", restyle("typo", &before["id"], json!({"fontsize": 140.0}), Value::Null));
    assert!(typo.contains("fontsize"), "{typo}");
    let style = json!({"fontSize": 140.0, "background": "#000000aa"});
    let applied = c.call("apply_edits", restyle("restyle", &before["id"], style, json!({"y": -0.25})));
    assert_eq!((&applied["created"], &applied["removed"]), (&json!([]), &json!([])), "{applied}");
    assert_eq!(applied["skipped"], json!([last]), "the keyed caption keeps its place");
    let after = captions(&mut c);
    assert_eq!(after["id"], before["id"]);
    let (old, new) = (before["clips"].as_array().unwrap(), after["clips"].as_array().unwrap());
    assert_eq!(old.len(), new.len());
    for (old, new) in old.iter().zip(new) {
        let (was, now) = (&old["content"], &new["content"]);
        assert_eq!(
            (&new["id"], &new["startUs"], &new["durationUs"]),
            (&old["id"], &old["startUs"], &old["durationUs"])
        );
        assert_eq!((&now["text"], &now["words"], &new["keyframes"]), (&was["text"], &was["words"], &old["keyframes"]));
        assert_eq!((&now["style"]["fontSize"], &now["style"]["background"]), (&json!(140.0), &json!("#000000aa")));
        assert_eq!(now["style"]["color"], was["style"]["color"]);
        let y = if new["id"] == last { 0.125 } else { -0.25 };
        assert_eq!((&now["transform"]["y"], &now["transform"]["scale"]), (&json!(y), &json!(1.25)));
    }
    assert_eq!(new[0]["content"]["text"], "Keep 450");
    // A CapCut look: a shadow, capitals and spacing on every caption, the words as typed.
    let shadow = json!({"color": "#000000", "opacity": 0.5, "blur": 7.0, "distance": 3.0, "angle": -45.0});
    let look = json!({"shadow": shadow, "letterCase": "upper", "letterSpacing": 0.25, "lineSpacing": 0.5, "align": "left", "boxRadius": 1.0});
    c.call("apply_edits", restyle("capcut", &before["id"], look, Value::Null));
    for clip in captions(&mut c)["clips"].as_array().unwrap() {
        let style = &clip["content"]["style"];
        assert_eq!((&style["shadow"], &style["letterCase"]), (&shadow, &json!("upper")), "{style}");
        assert_eq!((&style["letterSpacing"], &style["lineSpacing"]), (&json!(0.25), &json!(0.5)), "{style}");
        assert_eq!((&style["align"], &style["boxRadius"]), (&json!("left"), &json!(1.0)), "{style}");
    }
    let rounder = c.error("apply_edits", restyle("rounder", &before["id"], json!({"boxRadius": 2.0}), Value::Null));
    assert!(rounder.contains("corner radius"), "{rounder}");
    assert_eq!(captions(&mut c)["clips"][0]["content"]["text"], "Keep 450");
    let glaring = json!({"shadow": {"color": "#000000", "opacity": 2.0, "blur": 0.0, "distance": 0.0, "angle": 0.0}});
    let glaring = c.error("apply_edits", restyle("glaring", &before["id"], glaring, Value::Null));
    assert!(glaring.contains("shadow"), "{glaring}");
    c.call("apply_edits", restyle("no-box", &before["id"], json!({"background": null}), Value::Null));
    let boxed = captions(&mut c)["clips"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| !c["content"]["style"]["background"].is_null())
        .count();
    assert_eq!(boxed, 0, "null clears the box");
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.call("undo_run", json!({"run_id": run["run_id"]}));
    assert_eq!(captions(&mut c), before);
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
    assert!(style["text"].is_null() && style["own"] == json!([]) && style["version"] == 0, "{style}");
    let rule = "Never cut my sign-off.";
    let changed = c.call("change_style", json!({"action": {"type": "setOwn", "text": rule}}));
    assert_eq!(changed["own"], json!([rule]));
    assert_eq!(changed["versions"][0]["label"], "AI: Added your rule");
    let file = std::fs::read_to_string(c.dir.join("data/nuzky/EDIT.md")).unwrap();
    assert!(file.contains(&format!("## Your rules\n\nThe creator's own instructions. They win over every rule below and over the guide.\n\n- {rule}\n")), "{file}");
    assert_eq!(c.rpc("resources/read", json!({"uri":"nuzky://style"}))["result"]["contents"][0]["text"], file.as_str());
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
fn a_creator_style_reaches_the_agent_and_without_one_nothing_changes() {
    let guide = include_str!("../../../skills/nuzky-edit/SKILL.md");
    let mut plain = Client::with_style(None);
    // Claude Code keeps 4,096 characters of a server's instructions: the rules of every request and where the
    // rest of the guide is, not the 77,000 characters of the guide.
    let rules = plain.init["result"]["instructions"].as_str().unwrap().to_owned();
    assert!(rules.starts_with("# Edit with Nuzky\n") && rules.len() <= 4096 && !rules.contains("\n## "), "{rules}");
    assert!(rules.contains("`begin_run` once per request") && rules.contains("MODEL_DECLINED"), "{rules}");
    assert!(rules.ends_with("read it with get_guide(topics), several in one call: cut, cut-steps, caption-looks, restore, translate, capcut, footage, clips, cut-list, reframe, cover, reels, chapters, hooks, moment, editors, zoom, titles, transitions, broll, shapes, layout, brand, music, beats, headless, voiceover, edits, plugins, style, template, ask, copy, sound, look, speed, fit-length, asides, speed-through-waits, cold-open, punch-in, choosing-transitions, color-match, frame-screen, sponsor-segue, motion-graphics, graphics-3d, visual-plan."), "{rules}");
    assert_eq!(plain.rpc("resources/list", json!({}))["result"]["resources"].as_array().unwrap().len(), 3);
    assert_eq!(plain.rpc("resources/read", json!({"uri":"nuzky://guide"}))["result"]["contents"][0]["text"], guide);
    assert!(
        plain.rpc("resources/read", json!({"uri":"nuzky://style"}))["error"]["message"]
            .as_str()
            .unwrap()
            .contains("nuzky style learn")
    );
    plain.finish();

    let file = "# Editing style\n\nKeep pauses under 120 ms.\n";
    let style = file.trim_end();
    let mut styled = Client::with_style(Some(file));
    let at = |text: &str, part: &str| text.find(part).unwrap_or_else(|| panic!("{part:?} is missing from {text}"));
    // What a client that cuts instructions short keeps: that there is a style and how to read it whole, the
    // rules and the topics. The style's own text follows them.
    let instructions = styled.init["result"]["instructions"].as_str().unwrap().to_owned();
    assert!(instructions.starts_with("This creator has their own editing style"), "{instructions}");
    assert!(at(&instructions, "read it whole with get_style") < at(&instructions, "# Edit with Nuzky"));
    assert!(
        at(&instructions, "sponsor-segue, motion-graphics, graphics-3d, visual-plan.") < at(&instructions, style)
            && at(&instructions, style) < 4096
    );
    assert!(instructions.ends_with(style) && !instructions.contains("\n## "), "{instructions}");
    let resources = styled.rpc("resources/list", json!({}));
    let uris: Vec<&str> =
        resources["result"]["resources"].as_array().unwrap().iter().map(|r| r["uri"].as_str().unwrap()).collect();
    assert_eq!(uris, ["nuzky://guide", "nuzky://schema", "nuzky://plugin-guide", "nuzky://style"]);
    assert_eq!(styled.rpc("resources/read", json!({"uri":"nuzky://style"}))["result"]["contents"][0]["text"], file);
    // The resource is the style before the whole guide.
    let read = styled.rpc("resources/read", json!({"uri":"nuzky://guide"}));
    let whole = read["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(at(whole, style) < at(whole, "# Edit with Nuzky") && whole.contains(guide), "{whole}");
    // A prompt carries the style and only the sections it works by, each once.
    for (name, arguments, sections, without) in [
        ("edit_selected", json!({"goal":"Make a reel"}), vec![], "\n## "),
        (
            "rough_cut",
            json!({}),
            vec![
                "## Cut slips and pauses, then caption\n",
                "## Cut step by step\n",
                "## Make it dynamic, when asked or the style zooms\n",
            ],
            "## Beat cuts",
        ),
        ("thumbnail", json!({}), vec!["## Pick a cover frame\n"], "## Cut slips and pauses"),
    ] {
        let prompt = styled.rpc("prompts/get", json!({"name": name, "arguments": arguments}));
        let text = prompt["result"]["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.contains(style) && !text.contains(without), "{name}: {text}");
        for section in sections {
            assert!(at(text, style) < at(text, section) && text.matches(section).count() == 1, "{name}: {text}");
        }
        assert!(text.len() < 30_000, "{name} is {} characters", text.len());
    }
    styled.finish();
}

#[test]
fn the_guide_is_read_by_topic_and_every_description_fits_a_client() {
    let mut c = Client::new(false);
    let guide = include_str!("../../../skills/nuzky-edit/SKILL.md");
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

/// Every request of an agent sends its tools again, so their size decides most of what a message uses of the user's plan
/// (docs/AI-ARCHITECTURE.md, What a request costs). scripts/token-usage.sh measures the tokens of a whole message; this
/// keeps the characters from growing back unnoticed, and keeps every tool the panel's own turns hold back reachable.
#[test]
fn the_tools_every_request_carries_stay_small() {
    let tools = nuzky_mcp::tool_list().unwrap();
    let tools = tools.as_array().unwrap();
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
    assert!(all <= 150_000, "every tool: {all} characters");
    assert!(first <= 36_000, "the tools offered from the start: {first} characters");
    let guide = include_str!("../../../skills/nuzky-edit/SKILL.md");
    let cut = &guide[guide.find("\n## Cut slips").unwrap()..];
    let cut = &cut[..cut[1..].find("\n## ").unwrap()];
    assert!(cut.len() <= 6_500, "the cut topic: {} characters", cut.len());
    let topics = guide.split_once("\n## ").unwrap().1.to_owned()
        + &std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skills/nuzky-edit"))
            .unwrap()
            .map(|file| file.unwrap().path())
            .filter(|path| path.file_name().unwrap() != "SKILL.md" && path.extension().is_some_and(|x| x == "md"))
            .map(|path| std::fs::read_to_string(path).unwrap())
            .collect::<String>();
    let words: std::collections::HashSet<&str> =
        topics.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).collect();
    for tool in tools.iter().filter(|tool| tool["_meta"]["nuzky/always"] != true) {
        assert!(words.contains(tool["name"].as_str().unwrap()), "no topic names {}", tool["name"]);
    }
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

#[test]
fn retakes_answer_at_once_even_for_read_only_clients() {
    let mut c = Client::with_style(None);
    let tools = c.rpc("tools/list", json!({}));
    let analyze = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "analyze").unwrap();
    assert_eq!(analyze["inputSchema"]["required"], json!(["kind"]));
    let retakes = c.call("analyze", json!({"kind":"retakes"}));
    assert_eq!(retakes["time_basis"], "timeline");
    assert_eq!(retakes["transcript_key"], c.call("get_transcript", json!({}))["transcript_key"]);
    for list in ["groups", "fillers", "review", "suggested_delete"] {
        assert_eq!(retakes[list], json!([]), "{retakes}");
    }
    // So do the fillers of the whole timeline.
    let fillers = c.call("analyze", json!({"kind":"fillers"}));
    assert_eq!(fillers["transcript_key"], retakes["transcript_key"]);
    assert_eq!((&fillers["fillers"], &fillers["hesitations"]), (&json!([]), &json!([])), "{fillers}");
    // The other kinds still need an asset and start a job, which a read-only client cannot.
    assert!(c.error("analyze", json!({"kind":"retakes","asset_id":"a"})).contains("omit asset_id"));
    assert!(c.error("analyze", json!({"kind":"silences","asset_id":"a"})).contains("READ_ONLY"));
    assert!(c.error("analyze", json!({"kind":"fillers","asset_id":"a"})).contains("READ_ONLY"));
    c.finish();
    let mut writer = Client::start(true, None, Some(None));
    assert!(writer.error("analyze", json!({"kind":"silences"})).contains("asset_id is required"));
    writer.finish();
}

/// rough_cut does the cut topic's steps 5 to 9 in one call: it cuts what the agent decided, a filler and an "eee",
/// captions what is left and keeps it all as one version, then hands over the export's job.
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
    };
    store.put(&asset, &record).unwrap();
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let busy = c.error("rough_cut", json!({"transcript_key":key}));
    assert!(busy.contains("RUN_ACTIVE"), "{busy}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let versions = c.call("list_history", json!({}))["versions"].as_array().unwrap().len();

    let cut = c.call(
        "rough_cut",
        json!({"transcript_key":key,"delete":[[1,1]],"delete_hesitations":[2],"project_name":"Kamera",
               "path":"cut.mp4","preset":"reels"}),
    );
    let (before, after) =
        (cut["cut"]["duration_us"]["before"].as_i64().unwrap(), cut["cut"]["duration_us"]["after"].as_i64().unwrap());
    assert!(after < before - 400_000, "{cut}");
    assert!(!cut["cuts"]["problems"].to_string().contains("takes part of"), "{cut}");
    let state = c.call("get_state", json!({}));
    assert!(state["open_run"].is_null(), "{state}");
    let texts = c.call("get_transcript", json!({}))["sentences"][0]["text"].clone();
    assert_eq!(texts, "Kamera stojí pevně.", "{cut}");
    assert!(state["tracks"].as_array().unwrap().iter().any(|t| t["name"] == "Captions"), "{state}");
    let history = c.call("list_history", json!({}));
    assert_eq!(history["versions"].as_array().unwrap().len(), versions + 1, "{history}");
    assert_eq!(history["versions"][0]["label"], "Rough cut", "{history}");
    let export = wait_job(&mut c, &cut["export"], Duration::from_secs(120), |_| false);
    assert_eq!(export["status"], "done", "{export}");
    assert!(c.dir.join("cut.mp4").is_file());
    c.finish();
}

/// An "eee" recognition did not write lies between two words; analyze fillers names it by the
/// word before it, beside a filler word inside the sentence, and edit_transcript cuts it.
#[test]
fn fillers_and_hesitations_reach_agents_over_stdio() {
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
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=360x640:r=30:d=3", "-i"])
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
    let record = Record {
        version: VERSION,
        fingerprint: store.fingerprint(&asset).unwrap(),
        duration_us: asset.duration_us,
        model: "fixture".into(),
        language: "cs".into(),
        words: serde_json::from_value(json!(words)).unwrap(),
        segments: vec![],
        alignment: None,
    };
    store.put(&asset, &record).unwrap();

    until_heard(&mut c, "analyze", json!({"kind":"fillers"}), "");
    let found = c.call("analyze", json!({"kind":"fillers"}));
    assert_eq!(found["time_basis"], "timeline");
    assert_eq!(found["fillers"], json!([{"from":1,"to":1,"text":"ehm"}]), "{found}");
    let hesitation = &found["hesitations"][0];
    assert_eq!((found["hesitations"].as_array().unwrap().len(), &hesitation["after_word"]), (1, &json!(2)), "{found}");
    let (start, end) = (hesitation["start_us"].as_i64().unwrap(), hesitation["end_us"].as_i64().unwrap());
    assert!((1_600_000..=1_700_000).contains(&start) && (1_900_000..=2_000_000).contains(&end), "{found}");

    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let plan = c.call(
        "edit_transcript",
        json!({"transcript_key":key,"delete":[[1,1]],"delete_hesitations":[2],"dry_run":true}),
    );
    let cuts: Vec<(i64, i64)> = plan["ranges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["startUs"].as_i64().unwrap(), r["endUs"].as_i64().unwrap()))
        .collect();
    assert!(cuts.iter().any(|&(a, b)| a <= start && end <= b), "{plan}");
    let kept = [0, 2, 3].map(|i| (said[i].1, said[i].2));
    assert!(
        cuts.iter().all(|&(a, b)| kept.iter().all(|&(from, to)| b <= from || a >= to)),
        "a cut takes a kept word: {plan}"
    );
    let error = c.error("edit_transcript", json!({"transcript_key":key,"delete_hesitations":[0],"dry_run":true}));
    assert!(error.contains("INVALID_HESITATION"), "{error}");
    c.finish();
}

#[test]
fn headless_transcribe_without_models_points_to_transcript_tab_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let video = c.dir.join("talk.mp4");
    assert!(
        Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=16x16:r=30:d=1"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
            ])
            .arg(&video)
            .status()
            .unwrap()
            .success()
    );
    let run = c.call("begin_run", json!({"label": "Import speech"}))["run_id"].clone();
    let assets = c.call("import_media", json!({"run_id": run, "paths": [video]}));
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "place", "edits": [{"type": "addClip", "assetId": assets["asset_ids"][0]}]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let error = c.error("transcribe", json!({}));
    assert!(error.contains("MODEL_MISSING") && error.contains("Transcript tab"), "{error}");
    let models = c.dir.join("data/nuzky/models");
    assert!(!models.exists() || std::fs::read_dir(models).unwrap().next().is_none());
    c.finish();
}

/// A 4 s take whose transcript, "Save 450 every month.", is in the data directory of `c`.
fn transcribed_take(c: &Client) -> nuzky_engine::model::Asset {
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};

    let video = c.dir.join("talk.mp4");
    assert!(
        Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=s=16x16:r=30:d=4"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=4",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac"
            ])
            .arg(&video)
            .status()
            .unwrap()
            .success()
    );
    let asset = nuzky_engine::media::probe(&video, "take".into()).unwrap();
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
                words: ["Save", "450", "every", "month."]
                    .iter()
                    .enumerate()
                    .map(|(i, text)| nuzky_engine::speech::Word {
                        start_us: 200_000 + i as i64 * 800_000,
                        end_us: 700_000 + i as i64 * 800_000,
                        text: (*text).into(),
                        probability: 0.9,
                    })
                    .collect(),
                segments: vec![],
                alignment: None,
            },
        )
        .unwrap();
    asset
}

#[test]
fn caption_style_packages_over_stdio() {
    use nuzky_engine::edit::caption_preset;

    let mut c = Client::start(true, None, Some(None));
    let asset = transcribed_take(&c);
    let mut own = caption_preset("neon_blue").unwrap().clone();
    own.name = "My neon".into();
    own.anim_out = own.anim_in;
    let same_name = nuzky_engine::edit::CaptionPreset { name: "Nuzky".into(), ..own.clone() };
    let saved = serde_json::to_vec(&vec![&own, &same_name]).unwrap();
    std::fs::write(c.dir.join("data/nuzky/caption-styles.json"), saved).unwrap();
    let run = c.call("begin_run", json!({"label": "caption packages"}));
    c.call(
        "apply_edits",
        json!({"run_id": run["run_id"], "request_id": "place",
        "edits": [{"type": "addAssets", "assets": [asset]}, {"type": "addClip", "assetId": "take"}]}),
    );
    for (name, preset) in [("hormozi", caption_preset("hormozi").unwrap()), ("MY-NEON", &own), ("nuzky", &same_name)] {
        let made = c.call("build_captions", json!({"run_id": run["run_id"], "style_preset": name}));
        assert!(made["caption_count"].as_u64().unwrap() > 0);
        let state = c.call("get_state", json!({"range":{"startUs":0,"endUs":i64::MAX}}));
        let clips = state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap()["clips"]
            .as_array()
            .unwrap();
        for clip in clips {
            assert_eq!(clip["content"]["style"]["fontFamily"], json!(preset.style.font_family));
            assert_eq!(clip["content"]["style"]["keywords"], json!(preset.style.keywords));
            assert_eq!(clip["animIn"], json!(preset.anim_in));
            assert_eq!(clip["animOut"], json!(preset.anim_out));
        }
        assert!(
            clips
                .iter()
                .flat_map(|clip| clip["content"]["words"].as_array().unwrap())
                .any(|word| word["text"] == "450" && word["key"] == true)
        );
    }
    let unknown = c.error("build_captions", json!({"run_id": run["run_id"], "style_preset": "missing_package"}));
    assert!(unknown.contains("My neon") && unknown.contains("hormozi") && unknown.contains("typewriter"), "{unknown}");
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.finish();
}

#[test]
fn text_styles_over_stdio() {
    use nuzky_engine::edit::{text_preset, text_presets};

    let mut c = Client::start(true, None, Some(None));
    std::fs::write(c.dir.join("data/nuzky/caption-styles.json"), b"{damaged").unwrap();
    let run = c.call("begin_run", json!({"label": "text styles"}));
    let wide = json!([{"type": "setCanvas", "width": 3840, "height": 2160}]);
    c.call("apply_edits", json!({"run_id": run["run_id"], "request_id": "4k", "edits": wide}));
    let listed = c.call("text_styles", json!({}));
    let titles = listed["titles"].as_array().unwrap();
    assert_eq!(titles.len(), text_presets().len());
    assert_eq!(titles[0]["name"], "Classic");
    assert!(listed["captions"].as_array().unwrap().iter().any(|p| p["name"] == "Lilac"));
    assert_eq!(listed["my_styles"], json!([]));
    assert!(listed["my_styles_error"].as_str().unwrap().starts_with("STORE_UNREADABLE"), "{listed}");
    // An agent started on its own, which nobody watches, leaves a damaged file where it is, and hears why.
    assert_eq!(std::fs::read(c.dir.join("data/nuzky/caption-styles.json")).unwrap(), b"{damaged");
    std::fs::write(c.dir.join("data/nuzky/glossary.json"), b"{damaged").unwrap();
    let transcript = c.call("get_transcript", json!({}));
    assert_eq!(transcript["names"], json!([]));
    assert!(transcript["names_error"].as_str().unwrap().starts_with("NAMES_UNREADABLE"), "{transcript}");
    assert_eq!(std::fs::read(c.dir.join("data/nuzky/glossary.json")).unwrap(), b"{damaged");
    // A 4K canvas has twice a 1080p preset's sizes, so the style goes on as listed.
    let mut own = nuzky_engine::edit::caption_preset("neon_blue").unwrap().clone();
    own.name = "My neon".into();
    std::fs::write(c.dir.join("data/nuzky/caption-styles.json"), serde_json::to_vec(&vec![&own]).unwrap()).unwrap();
    let mine = c.call("text_styles", json!({}));
    assert_eq!(mine["my_styles"][0]["style"]["fontSize"], json!(own.style.font_size * 2.0), "{mine}");
    let rise = titles.iter().find(|p| p["name"] == "Rise").unwrap();
    let preset = text_preset("rise").unwrap();
    assert_eq!(rise["style"]["fontSize"], json!(preset.style.font_size * 2.0));
    let added = c.call(
        "apply_edits",
        json!({"run_id": run["run_id"], "request_id": "title",
        "edits": [{"type": "addText", "startUs": 0, "text": "Rise up", "style": rise["style"]}]}),
    );
    let id = added["select"][0].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run["run_id"], "request_id": "animate", "edits": [
            {"type": "setAnimation", "clipId": id, "slot": "in", "animation": rise["animIn"]},
            {"type": "setAnimation", "clipId": id, "slot": "out", "animation": rise["animOut"]}]}),
    );
    let state = c.call("get_state", json!({"clip_ids": [id]}));
    let clip = state["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).next().unwrap();
    assert_eq!(clip["content"]["style"], rise["style"]);
    assert_eq!(clip["animIn"], json!(preset.anim_in));
    assert_eq!(clip["animOut"], json!(preset.anim_out));
    c.call("end_run", json!({"run_id": run["run_id"], "action": "keep"}));
    c.finish();
}

const MISSING_FONT: &str = "Nuzky Test Font That Is Not Installed";

fn missing_font_warning() -> Value {
    json!([format!(
        "Font \"{MISSING_FONT}\" is not installed on this computer; its text is drawn in Inter. Install it or pick an installed font."
    )])
}

fn font_style(family: &str) -> Value {
    json!({"fontFamily": family, "fontSize": 80.0, "color": "#ffffff"})
}

/// A font this computer lacks is named once by the edits that give it to text, also when they are retried, and
/// get_state lists it; a bundled font and moving text in a missing one are not named.
#[test]
fn fonts_this_computer_lacks_are_named_over_stdio() {
    let mut c = Client::start(true, None, None);
    let run = c.call("begin_run", json!({"label": "fonts"}))["run_id"].clone();
    let bundled = c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "inter", "edits": [
            {"type": "addText", "startUs": 0, "text": "Hook", "style": font_style("Inter")}]}),
    );
    assert!(bundled.get("warnings").is_none(), "{bundled}");
    assert_eq!(c.call("get_state", json!({}))["missing_fonts"], json!([]));

    let titles = json!({"run_id": run, "request_id": "titles", "edits": [
        {"type": "addText", "startUs": 1_000_000, "text": "One", "style": font_style(MISSING_FONT)},
        {"type": "addText", "startUs": 2_000_000, "text": "Two", "style": font_style(MISSING_FONT)}]});
    let added = c.call("apply_edits", titles.clone());
    assert_eq!(added["warnings"], missing_font_warning());
    // A retry, as after a failed save or a lost answer, answers the same, warning included.
    assert_eq!(c.call("apply_edits", titles), added);
    let state = c.call("get_state", json!({}));
    assert_eq!(state["missing_fonts"], json!([MISSING_FONT]));
    let text = |state: &Value, text: &str| {
        state["tracks"].as_array().unwrap().iter().find_map(|track| {
            let clip = track["clips"].as_array().unwrap().iter().find(|clip| clip["content"]["text"] == text)?;
            Some(json!({"clip": clip, "trackId": track["id"], "trackKind": track["kind"],
                "keepInPlace": track["keepInPlace"]}))
        })
    };
    let (hook, one) = (text(&state, "Hook").unwrap(), text(&state, "One").unwrap());

    let moved = c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "move", "edits": [
            {"type": "moveClip", "clipId": one["clip"]["id"], "startUs": 3_000_000}]}),
    );
    assert!(moved.get("warnings").is_none(), "{moved}");
    let pasted = c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "paste", "edits": [
            {"type": "pasteAttributes", "source": one, "clipIds": [hook["clip"]["id"]]}]}),
    );
    assert_eq!(pasted["warnings"], missing_font_warning());
    let restyled = c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "restyle", "edits": [
            {"type": "restyleTrack", "trackId": hook["trackId"], "style": {"fontFamily": MISSING_FONT}}]}),
    );
    assert_eq!(restyled["warnings"], missing_font_warning());
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

/// Captions and reels in a font this computer lacks name it, a retried make_reels too.
#[test]
fn captions_and_reels_name_fonts_this_computer_lacks_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let asset = transcribed_take(&c);
    let run = c.call("begin_run", json!({"label": "fonts"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "take", "edits": [
            {"type": "addAssets", "assets": [asset]}, {"type": "addClip", "assetId": "take"}]}),
    );
    let inter = c.call("build_captions", json!({"run_id": run, "style": font_style("Inter")}));
    assert!(inter.get("warnings").is_none(), "{inter}");
    let captions = c.call("build_captions", json!({"run_id": run, "style": font_style(MISSING_FONT)}));
    assert!(captions["caption_count"].as_u64().unwrap() > 0);
    assert_eq!(captions["warnings"], missing_font_warning());

    let key = c.call("get_transcript", json!({"detail": "sentences"}))["transcript_key"].clone();
    let proposed = c.call(
        "propose_reels",
        json!({"run_id": run, "transcript_key": key, "candidates": [
            {"from": 0, "to": 3, "title": "Save", "why": "The whole take.", "score": 0.5}]}),
    );
    let args = json!({"run_id": run, "request_id": "make", "ids": [proposed["candidates"][0]["id"]]});
    let made = c.call("make_reels", args.clone());
    assert_eq!(made["warnings"], missing_font_warning());
    assert_eq!(c.call("make_reels", args), made);
    let reel: Project =
        serde_json::from_slice(&std::fs::read(made["reels"][0]["path"].as_str().unwrap()).unwrap()).unwrap();
    assert!(reel.tracks.iter().flat_map(|track| &track.clips).any(|clip| matches!(&clip.content,
        nuzky_engine::model::ClipContent::Text { style, .. } if style.font_family.as_deref() == Some(MISSING_FONT))));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

/// A learned style whose Settings give edit_transcript, build_captions and the reels' cut their values.
const SETTINGS_STYLE: &str = "# Editing style\n\nLearned from one video.\n\n## Settings\n\n| Setting | Value |\n|---|---|\n| edit_transcript shorten_pauses_us | 530000 |\n| Cuts per minute | 15.5 |\n| build_captions max_words | 3 |\n| build_captions max_chars | 30 |\n| build_captions style | {\"fontSize\":120,\"color\":\"#ffe14d\",\"bold\":true,\"strokeWidth\":0} |\n\n## Pauses\n\nShorten every pause longer than 530 ms to that length.\n\n";

/// Two sentences 2 s apart, with 0.1 s between their words and 1 s of silence after them, on a 720x1280 canvas, in
/// a run.
fn two_sentences(c: &mut Client) -> Value {
    let run = c.call("begin_run", json!({"label": "reel"}))["run_id"].clone();
    let said = [
        ("Everybody", 200_000, 600_000),
        ("saves", 700_000, 1_000_000),
        ("money", 1_100_000, 1_500_000),
        ("every", 1_600_000, 1_900_000),
        ("month.", 2_000_000, 2_400_000),
        ("Then", 4_400_000, 4_700_000),
        ("spend", 4_800_000, 5_100_000),
        ("it.", 5_200_000, 5_500_000),
    ];
    place_take(c, 6_500_000, &said, &run);
    let canvas = json!([{"type": "setCanvas", "width": 720, "height": 1280}]);
    c.call("apply_edits", json!({"run_id": run, "request_id": "canvas", "edits": canvas}));
    run
}

fn plan_cut(c: &mut Client, pause: Option<i64>) -> Value {
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let mut args = json!({"transcript_key": key, "dry_run": true});
    if let Some(pause) = pause {
        args["shorten_pauses_us"] = json!(pause);
    }
    c.call("edit_transcript", args)
}

#[test]
fn transcript_cut_padding_uses_style_and_argument_overrides_over_stdio() {
    let style = "## Settings\n\n| Setting | Value |\n|---|---|\n| edit_transcript keep_before_word_us | 30000 |\n| edit_transcript keep_after_word_us | 40000 |\n";
    let mut c = Client::start(true, None, Some(Some(style)));
    let run = c.call("begin_run", json!({"label": "padding"}))["run_id"].clone();
    place_take(
        &mut c,
        4_000_000,
        &[
            ("One", 500_000, 800_000),
            ("gone", 1_100_000, 1_400_000),
            ("two", 1_700_000, 2_000_000),
            ("three.", 3_000_000, 3_300_000),
        ],
        &run,
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let args = json!({"transcript_key": key, "delete": [[1, 1]], "shorten_pauses_us": 190001, "dry_run": true});
    let planned = c.call("edit_transcript", args.clone());
    assert_eq!(
        planned["ranges"],
        json!([
        {"startUs": 0, "endUs": 470_000},
        {"startUs": 840_000, "endUs": 1_670_000},
        {"startUs": 2_040_000, "endUs": 2_970_000},
        {"startUs": 3_340_000, "endUs": 4_000_000}])
    );
    assert_eq!(planned["from_style"], json!({"keep_before_word_us": 30_000, "keep_after_word_us": 40_000}));
    let mut slower = args.clone();
    slower["shorten_pauses_us"] = json!(800_000);
    assert_eq!(c.call("edit_transcript", slower)["ranges"], planned["ranges"]);
    let mut explicit = args.clone();
    explicit["keep_before_word_us"] = json!(20_000);
    assert_eq!(c.call("edit_transcript", explicit.clone())["from_style"], json!({"keep_after_word_us": 40_000}));
    explicit["keep_after_word_us"] = json!(1_000_000);
    let overridden = c.call("edit_transcript", explicit.clone());
    assert_eq!(overridden["ranges"][1], json!({"startUs": 950_000, "endUs": 1_680_000}));
    assert_eq!(overridden["ranges"][2], json!({"startUs": 2_095_000, "endUs": 2_980_000}));
    assert!(overridden.get("from_style").is_none());
    explicit["keep_before_word_us"] = json!(0);
    assert_eq!(c.call("edit_transcript", explicit.clone())["ranges"][1]["endUs"], 1_700_000);
    for invalid in [json!(-1), json!(1_000_001), json!(1.5)] {
        for field in ["keep_before_word_us", "keep_after_word_us"] {
            let mut invalid_args = explicit.clone();
            invalid_args[field] = invalid.clone();
            c.error("edit_transcript", invalid_args);
        }
    }
    std::fs::write(c.dir.join("data/nuzky/EDIT.md"), style.replace("30000", "fast").replace("40000", "1000001"))
        .unwrap();
    let warned = c.call("edit_transcript", args.clone());
    let warnings = warned["style_warnings"].to_string();
    assert!(warnings.contains("keep_before_word_us") && warnings.contains("keep_after_word_us"), "{warned}");
    assert!(warned.get("from_style").is_none());
    std::fs::remove_file(c.dir.join("data/nuzky/EDIT.md")).unwrap();
    assert_eq!(warned["ranges"], c.call("edit_transcript", args.clone())["ranges"]);
    std::fs::write(c.dir.join("data/nuzky/EDIT.md"), style).unwrap();
    let run = c.call("begin_run", json!({"label": "join"}))["run_id"].clone();
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "split", "edits": [
        {"type": "splitClip", "clipId": clip, "atUs": 3_000_000}]}),
    );
    let mut args = args;
    args["transcript_key"] = c.call("get_transcript", json!({}))["transcript_key"].clone();
    assert_eq!(c.call("edit_transcript", args)["ranges"][2], json!({"startUs": 2_040_000, "endUs": 3_000_000}));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

/// The reel of both sentences, proposed and made.
fn whole_reel(c: &mut Client, run: &Value) -> (Value, Value) {
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let candidates = json!([{"from": 0, "to": 7, "title": "Money", "why": "All of it.", "score": 0.5}]);
    let proposed = c.call("propose_reels", json!({"run_id": run, "transcript_key": key, "candidates": candidates}));
    let made = c.call("make_reels", json!({"run_id": run, "ids": [proposed["candidates"][0]["id"]]}));
    let reel: Project =
        serde_json::from_slice(&std::fs::read(made["reels"][0]["path"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(json!(reel.duration_us()), proposed["candidates"][0]["durationUs"]);
    (proposed, made)
}

/// A reel is made with the pause length it was proposed with, whatever EDIT.md says by then: the style's when the
/// agent left it out, and the one the agent gave, such as a creator's rule for reels that overrides the style.
#[test]
fn a_reel_keeps_the_pause_it_was_proposed_with_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = two_sentences(&mut c);
    let (plain, _) = whole_reel(&mut c, &run);
    let length = |reel: &Value| reel["candidates"][0]["durationUs"].as_i64().unwrap();
    let edit_md = c.dir.join("data/nuzky/EDIT.md");
    let mut propose_then_make = |pause: Option<i64>, style_then: &str| {
        std::fs::write(&edit_md, SETTINGS_STYLE).unwrap();
        let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
        let candidates = json!([{"from": 0, "to": 7, "title": "Money", "why": "All of it.", "score": 0.5}]);
        let mut args = json!({"run_id": run, "transcript_key": key, "candidates": candidates});
        if let Some(pause) = pause {
            args["shorten_pauses_us"] = json!(pause);
        }
        let proposed = c.call("propose_reels", args);
        std::fs::write(&edit_md, SETTINGS_STYLE.replace("530000", style_then)).unwrap();
        let stored = c.call("get_state", json!({}))["reel_candidates"].clone();
        let made = c.call("make_reels", json!({"run_id": run, "ids": [proposed["candidates"][0]["id"]]}));
        assert!(made.get("from_style").is_none() && made.get("style_warnings").is_none(), "{made}");
        let reel: Project =
            serde_json::from_slice(&std::fs::read(made["reels"][0]["path"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(json!(reel.duration_us()), proposed["candidates"][0]["durationUs"], "{proposed} {stored}");
        (proposed, stored)
    };

    let (styled, stored) = propose_then_make(None, "900000");
    assert_eq!(length(&styled) - length(&plain), 230_000, "the 2 s pause shortens to 530 ms, not 300 ms");
    assert_eq!(styled["from_style"], json!({"shorten_pauses_us": 530_000}));
    let id = &styled["candidates"][0]["id"];
    let kept = stored.as_array().unwrap().iter().find(|c| &c["id"] == id).unwrap();
    assert_eq!(kept["shortenPausesUs"], 530_000, "{stored}");

    let (rule, _) = propose_then_make(Some(300_000), "fast");
    assert_eq!(length(&rule), length(&plain), "the pause the agent gave wins over the style's");
    assert!(rule.get("from_style").is_none() && rule.get("style_warnings").is_none(), "{rule}");
    assert_eq!(rule["candidates"][0]["shortenPausesUs"], 300_000);
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    c.finish();
}

/// Each caption's text and style.
fn captions_of(tracks: &Value) -> Vec<(String, Value)> {
    let track = tracks.as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap();
    let clips = track["clips"].as_array().unwrap().iter();
    clips
        .map(|clip| {
            (
                clip["content"]["text"].as_str().unwrap().to_owned(),
                clip["content"].get("style").unwrap_or(&track["shared_style"]).clone(),
            )
        })
        .collect()
}

/// Whether a caption has the Reel preset's 95 px, which is for a 1080 px short side, scaled to the canvas.
fn sized(state: &Value, style: &Value, size: f64) -> bool {
    let (width, height) = (state["canvas"]["width"].as_f64().unwrap(), state["canvas"]["height"].as_f64().unwrap());
    (style["fontSize"].as_f64().unwrap() - size * width.min(height) / 1080.0).abs() < 0.01
}

fn most_words(captions: &[(String, Value)]) -> usize {
    captions.iter().map(|(text, _)| text.split(' ').count()).max().unwrap()
}

fn most_chars(captions: &[(String, Value)]) -> usize {
    captions.iter().map(|(text, _)| text.chars().count()).max().unwrap()
}

/// An agent that never reads EDIT.md and leaves the arguments out cuts with the creator's pause, captions with their
/// limits and look, and cuts reels with their pause. Arguments it gives win one by one, a row its tool cannot take
/// is skipped with a warning, and without the style every answer stays as it was.
#[test]
fn the_creators_settings_fill_in_what_an_agent_leaves_out_over_stdio() {
    let mut plain = Client::start(true, None, Some(None));
    let plain_run = two_sentences(&mut plain);
    let (plain_reel, plain_made) = whole_reel(&mut plain, &plain_run);
    assert!(plain_reel.get("from_style").is_none() && plain_made.get("from_style").is_none(), "{plain_made}");
    let after = |plan: &Value| plan["duration_us"]["after"].as_i64().unwrap();
    // The pause after the first sentence keeps 420 ms, the end 350 ms after the last word; a length given is the same
    // everywhere.
    let by_meaning = |c: &mut Client| after(&plan_cut(c, None)) - after(&plan_cut(c, Some(300_000)));
    assert_eq!(by_meaning(&mut plain), 350_000);
    let key = plain.call("get_transcript", json!({}))["transcript_key"].clone();
    plain.call("edit_transcript", json!({"run_id": plain_run, "transcript_key": key}));
    let built = plain.call("build_captions", json!({"run_id": plain_run}));
    let mut fields: Vec<&String> = built.as_object().unwrap().keys().collect();
    fields.sort();
    assert_eq!(fields, ["caption_count", "captions", "revision", "session_epoch"]);
    let state = plain.call("get_state", json!({}));
    let captions = captions_of(&state["tracks"]);
    assert_eq!((most_words(&captions), most_chars(&captions) <= 26), (3, true), "{captions:?}");
    assert!(
        captions.iter().all(|(_, style)| sized(&state, style, 80.0) && style["color"] == "#ffffff"),
        "{captions:?}"
    );
    plain.call("end_run", json!({"run_id": plain_run, "action": "keep"}));
    plain.finish();

    let mut styled = Client::start(true, None, Some(Some(SETTINGS_STYLE)));
    let run = two_sentences(&mut styled);
    let planned = plan_cut(&mut styled, None);
    let tight = plan_cut(&mut styled, Some(300_000));
    // The style's 530 ms are 742 after a sentence, and the end keeps 230 ms more.
    assert_eq!(after(&planned) - after(&tight), 442_000 + 230_000, "the 2 s pause shortens to 742 ms, not 300 ms");
    assert_eq!(planned["from_style"], json!({"shorten_pauses_us": 530_000}));
    let given = plan_cut(&mut styled, Some(530_000));
    assert!(given.get("from_style").is_none(), "an explicit pause names nothing from the style: {given}");
    assert_eq!(after(&given) - after(&tight), 230_000);
    let (reel, made) = whole_reel(&mut styled, &run);
    let length = |reel: &Value| reel["candidates"][0]["durationUs"].as_i64().unwrap();
    assert_eq!(length(&reel) - length(&plain_reel), 230_000);
    assert_eq!(reel["from_style"], planned["from_style"]);
    assert!(made.get("from_style").is_none(), "the reel keeps the pause it was proposed with: {made}");

    let key = styled.call("get_transcript", json!({}))["transcript_key"].clone();
    let cut = styled.call("edit_transcript", json!({"run_id": run, "transcript_key": key}));
    assert_eq!(cut["duration_us"], planned["duration_us"]);

    // Rows a tool cannot take are skipped with a warning; EDIT.md is read again on every call.
    let edit_md = styled.dir.join("data/nuzky/EDIT.md");
    let broken = SETTINGS_STYLE.replace("| 530000 |", "| fast |").replace("| 3 |", "| 0 |").replace("120", "-1");
    std::fs::write(&edit_md, broken).unwrap();
    let mut warned = plan_cut(&mut styled, None);
    let warning = warned.as_object_mut().unwrap().remove("style_warnings").unwrap();
    assert!(warning[0].as_str().unwrap().contains("edit_transcript shorten_pauses_us"), "{warning}");
    assert_eq!(after(&warned) - after(&plan_cut(&mut styled, Some(300_000))), 350_000);
    let rebuilt = styled.call("build_captions", json!({"run_id": run}));
    assert_eq!(rebuilt["from_style"], json!({"max_chars": 30}));
    let warnings = rebuilt["style_warnings"].to_string();
    assert!(warnings.contains("build_captions max_words") && warnings.contains("build_captions style"), "{warnings}");
    let state = styled.call("get_state", json!({}));
    let captions = captions_of(&state["tracks"]);
    assert_eq!(most_words(&captions), 3, "{captions:?}");
    assert!(
        captions.iter().all(|(_, style)| sized(&state, style, 80.0) && style["color"] == "#ffffff"),
        "{captions:?}"
    );
    // An EDIT.md that is there but cannot be read gives the defaults with a warning, and only when they are used.
    std::fs::write(&edit_md, b"\xff\xfe").unwrap();
    let mut unreadable = plan_cut(&mut styled, None);
    let warning = unreadable.as_object_mut().unwrap().remove("style_warnings").unwrap();
    assert!(warning[0].as_str().unwrap().starts_with("EDIT.md could not be read"), "{warning}");
    assert_eq!(after(&unreadable) - after(&plan_cut(&mut styled, Some(300_000))), 350_000);
    std::fs::write(&edit_md, SETTINGS_STYLE).unwrap();

    // A preset replaces the learned look as a whole, and a limit given replaces only itself.
    let karaoke = styled.call("build_captions", json!({"run_id": run, "style_preset": "karaoke", "max_chars": 14}));
    assert_eq!(karaoke["from_style"], json!({"max_words": 3}));
    let state = styled.call("get_state", json!({}));
    let captions = captions_of(&state["tracks"]);
    assert_eq!((most_words(&captions), most_chars(&captions)), (3, 14), "{captions:?}");
    assert!(
        captions.iter().all(|(_, style)| sized(&state, style, 95.0) && style["highlight"] == "#ffe14d"),
        "{captions:?}"
    );

    let again = styled.call("build_captions", json!({"run_id": run}));
    assert!(again["from_style"].get("style").is_none(), "{again}");
    let state = styled.call("get_state", json!({}));
    assert!(captions_of(&state["tracks"]).iter().all(|(_, style)| style["highlight"] == "#ffe14d"));
    let track = state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap();
    let ids: Vec<&Value> = track["clips"].as_array().unwrap().iter().map(|c| &c["id"]).collect();
    let gone = json!([{"type": "deleteClips", "clipIds": ids}]);
    styled.call("apply_edits", json!({"run_id": run, "request_id": "no-captions", "edits": gone}));
    let built = styled.call("build_captions", json!({"run_id": run}));
    assert_eq!((&built["from_style"]["max_words"], &built["from_style"]["max_chars"]), (&json!(3), &json!(30)));
    assert_eq!(built["from_style"]["style"]["fontSize"], 80.0, "120 px for 1080 across is 80 px for 720");
    assert!(built.get("style_warnings").is_none(), "{built}");
    styled.call("end_run", json!({"run_id": run, "action": "keep"}));
    styled.finish();
    let saved: Value = serde_json::from_slice(&std::fs::read(styled.dir.join("project.nuzky")).unwrap()).unwrap();
    let project: Project = serde_json::from_value(saved.clone()).unwrap();
    assert_eq!(json!(project.duration_us()), planned["duration_us"]["after"]);
    let captions = captions_of(&saved["tracks"]);
    assert_eq!(most_words(&captions), 3, "{captions:?}");
    assert!(most_chars(&captions) > 15, "{captions:?}");
    for (_, style) in &captions {
        assert_eq!(
            (&style["fontSize"], &style["color"], &style["bold"], &style["strokeWidth"]),
            (&json!(80.0), &json!("#ffe14d"), &json!(true), &json!(0.0)),
            "{style}"
        );
    }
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
    };
    store.put(&asset, &record).unwrap();
    let edits = json!([{"type":"addAssets","assets":[asset]},{"type":"addClip","assetId":"take"}]);
    c.call("apply_edits", json!({"run_id":run_id,"request_id":"place","edits":edits}));
}

/// Each caption clip's id, text, and whether its timed words still spell it, so karaoke highlights it.
fn caption_clips(c: &mut Client) -> Vec<(String, String, bool)> {
    let state = c.call("get_state", json!({"range":{"startUs":0,"endUs":i64::MAX}}));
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

#[test]
fn build_captions_for_selected_clips_keeps_other_captions_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"caption selected clips"}))["run_id"].clone();
    place_transcribed_take(&mut c, &["First", "clip.", "Second", "clip."], &run);
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"split","edits":[
        {"type":"splitClip","clipId":clip,"atUs":2_000_000}]}),
    );
    let state = c.call("get_state", json!({}));
    let second = state["tracks"][0]["clips"][1]["id"].clone();
    c.call("build_captions", json!({"run_id":run}));
    let captions = |c: &mut Client, first: bool| {
        let state = c.call("get_state", json!({}));
        state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap()["clips"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|clip| (clip["startUs"].as_i64().unwrap() < 2_000_000) == first)
            .cloned()
            .collect::<Vec<_>>()
    };
    let first = captions(&mut c, true);
    let old_second = captions(&mut c, false);
    assert!(!first.is_empty() && !old_second.is_empty());
    c.call("build_captions", json!({"run_id":run,"clip_ids":[second],"max_words":1}));
    assert_eq!(captions(&mut c, true), first);
    let rebuilt = captions(&mut c, false);
    assert!(!rebuilt.is_empty() && rebuilt != old_second);
    let script = format!(
        "function run(ctx) {{ return {{edits: [], tools: {}}}; }}",
        json!([{"tool":"build_captions","args":{"clip_ids":[second]}}])
    );
    c.call(
        "save_plugin",
        json!({"manifest":{"nuzkyPlugin":2,"id":"selected-captions","name":"Selected captions",
        "description":"Caption selected clips","version":"1","needs":["words"],"tools":["build_captions"],"inputs":[]},
        "script":script}),
    );
    c.call("run_plugin", json!({"run_id":run,"id":"selected-captions"}));
    assert_eq!(captions(&mut c, true), first);
    assert_ne!(captions(&mut c, false), rebuilt);
    let mut missing = state["assets"][0].clone();
    let path = c.dir.join("untranscribed.mov");
    std::fs::write(&path, b"untranscribed").unwrap();
    missing["id"] = json!("untranscribed");
    missing["path"] = json!(path);
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"untranscribed","edits":[
        {"type":"addAssets","assets":[missing]},{"type":"addClip","assetId":"untranscribed"}]}),
    );
    assert!(c.error("build_captions", json!({"run_id":run})).contains("TRANSCRIPT_MISSING"));
    c.call("build_captions", json!({"run_id":run,"clip_ids":[second]}));
    assert_eq!(captions(&mut c, true), first);
    for (ids, code) in [(json!([]), "NO_CLIPS"), (json!(["missing"]), "CLIP_NOT_FOUND")] {
        assert!(c.error("build_captions", json!({"run_id":run,"clip_ids":ids})).contains(code));
    }
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"mute","edits":[
        {"type":"updateClip","clipId":clip,"volume":0}]}),
    );
    assert!(c.error("build_captions", json!({"run_id":run,"clip_ids":[clip]})).contains("NO_CAPTIONS"));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.finish();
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

    let tracks =
        |c: &mut Client| c.call("get_state", json!({"range": {"startUs": 0, "endUs": i64::MAX}}))["tracks"].clone();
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

/// A freeze frame an agent puts between two words holds the picture silently: no word or caption lands on it, the
/// words after it move on with their picture, and it refuses a speed that would make it play.
#[test]
fn an_agent_freezes_a_frame_and_no_word_lands_on_it_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"hold the reaction"}));
    place_transcribed_take(&mut c, &["Mikrofon", "vejte", "co", "nejblíž."], &run["run_id"]);
    let take = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    let freeze = json!([{"type":"freezeFrame","clipId":take,"atUs":1_600_000,"durationUs":2_000_000}]);
    let done = c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"freeze","edits":freeze}));
    let still = done["clips"].as_array().unwrap().iter().find(|c| c["content"]["speed"] == 0.0).unwrap().clone();
    assert_eq!((&still["startUs"], &still["durationUs"]), (&json!(1_600_000), &json!(2_000_000)), "{done}");
    assert_eq!((&still["content"]["sourceInUs"], &still["content"]["volume"]), (&json!(1_600_000), &json!(0.0)));
    let words = c.call("get_transcript", json!({}))["words"].clone();
    let starts: Vec<_> = words.as_array().unwrap().iter().map(|w| w["start_us"].as_i64().unwrap()).collect();
    assert_eq!(starts, [200_000, 1_000_000, 3_800_000, 4_600_000], "{words}");
    c.call("build_captions", json!({"run_id":run["run_id"]}));
    let state = c.call("get_state", json!({}));
    let captions =
        state["tracks"].as_array().unwrap().iter().find(|t| t["name"] == "Captions").unwrap()["clips"].clone();
    let over = |clip: &Value| {
        let start = clip["startUs"].as_i64().unwrap();
        start < 3_600_000 && start + clip["durationUs"].as_i64().unwrap() > 1_600_000
    };
    assert!(!captions.as_array().unwrap().iter().any(over), "no caption over the freeze: {captions}");
    let faster = json!([{"type":"updateClip","clipId":still["id"],"speed":2.0}]);
    let refused = c.error("apply_edits", json!({"run_id":run["run_id"],"request_id":"faster","edits":faster}));
    assert!(refused.contains("trim it"), "{refused}");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
    let disk: Project = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    assert_eq!(disk.tracks[0].clips.iter().filter(|clip| clip.is_freeze()).count(), 1);
}

/// An agent ramps a take into slow motion and plays it backwards through apply_edits: the clip keeps its part of the
/// file, its words move to where the ramp plays them, played backwards it has none, and discarding the run takes it
/// all back at once.
#[test]
fn an_agent_ramps_and_reverses_a_clip_and_its_words_follow_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"place the take"}));
    place_transcribed_take(&mut c, &["jedna", "dva", "tři", "čtyři"], &run["run_id"]);
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    let take = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    let starts = |c: &mut Client| -> Vec<i64> {
        let words = c.call("get_transcript", json!({}))["words"].clone();
        words.as_array().unwrap().iter().map(|w| w["start_us"].as_i64().unwrap()).collect()
    };
    assert_eq!(starts(&mut c), [200_000, 1_000_000, 1_800_000, 2_600_000]);

    let run = c.call("begin_run", json!({"label":"slow motion"}))["run_id"].clone();
    // From 2x down to 0.5x, an average of 1.25x: the 4 s take plays in 3.2 s, and its second word, 1 s into the
    // file, is heard once 3.2·(2x − 0.75x²) = 1, at x = 1/6, 533 ms in.
    let ramp = json!([{"at":0.0,"speed":2.0},{"at":1.0,"speed":0.5}]);
    let edits = json!([{"type":"updateClip","clipId":take,"ramp":ramp}]);
    let done = c.call("apply_edits", json!({"run_id":run,"request_id":"ramp","edits":edits}));
    let clip = &done["clips"][0];
    assert_eq!((&clip["durationUs"], &clip["content"]["speed"]), (&json!(3_200_000), &json!(1.25)), "{done}");
    assert_eq!(clip["content"]["ramp"], ramp);
    let ramped = starts(&mut c);
    assert!((ramped[1] - 533_333).abs() <= 1 && ramped.windows(2).all(|w| w[0] < w[1]), "{ramped:?}");

    let both = json!([{"type":"updateClip","clipId":take,"speed":2.0,"ramp":ramp}]);
    let refused = c.error("apply_edits", json!({"run_id":run,"request_id":"both","edits":both}));
    assert!(refused.contains("not both at once"), "{refused}");
    let backwards = json!([{"type":"updateClip","clipId":take,"reverse":true}]);
    let done = c.call("apply_edits", json!({"run_id":run,"request_id":"back","edits":backwards}));
    assert_eq!(
        (&done["clips"][0]["content"]["reverse"], &done["clips"][0]["durationUs"]),
        (&json!(true), &json!(3_200_000))
    );
    assert_eq!(starts(&mut c), Vec::<i64>::new(), "a take played backwards says no words");

    c.call("end_run", json!({"run_id":run,"action":"discard"}));
    let content = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["content"].clone();
    let usual = ["reverse", "ramp", "speed"].iter().all(|field| content.get(field).is_none());
    assert!(usual, "a clip's usual speed is left out: {content}");
    assert_eq!(starts(&mut c), [200_000, 1_000_000, 1_800_000, 2_600_000]);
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
    let again =
        json!({"run_id":run_id,"transcript_key":key,"corrections":[{"i":2,"text":"nadchne!","expected":"nadchne"}]});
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

#[test]
fn a_correction_with_more_words_than_a_caption_splits_and_its_parts_follow_corrections_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"fix a word"}));
    place_transcribed_take(&mut c, &["Tak", "vzalbysi", "nebo", "ne."], &run["run_id"]);
    let correct = |c: &mut Client, text: &str| {
        let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
        let args = json!({"run_id":run["run_id"],"transcript_key":key,"corrections":[{"i":1,"text":text}]});
        c.call("correct_words", args)["captions_changed"].as_array().unwrap().len()
    };
    correct(&mut c, "Vzal bys ji?");
    c.call("build_captions", json!({"run_id":run["run_id"],"max_words":2}));
    let captions = caption_clips(&mut c);
    assert!(captions.iter().all(|(_, t, _)| t.split_whitespace().count() <= 2), "{captions:?}");
    assert_eq!(caption_texts(&mut c).join(" "), "Tak Vzal bys ji? nebo ne.");
    assert!(captions.iter().all(|(.., timed)| *timed), "every part keeps its karaoke time: {captions:?}");
    let transcript = c.call("get_transcript", json!({}));
    assert_eq!(transcript["words"].as_array().unwrap().len(), 4, "the transcript keeps one word");
    assert_eq!(transcript["words"][1]["text"], "Vzal bys ji?");

    assert_eq!(correct(&mut c, "Vzala bys jí?"), 2);
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzala bys", "jí?", "nebo ne."]);
    let captions = caption_clips(&mut c);
    assert!(captions.iter().all(|(.., timed)| *timed), "{captions:?}");
    correct(&mut c, "Vzal by sis ji?");
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzal by", "sis ji?", "nebo ne."]);
    correct(&mut c, "Vzalbysji");
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzalbysji", "nebo ne."]);
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
    let disk: Value = serde_json::from_slice(&std::fs::read(c.dir.join("project.nuzky")).unwrap()).unwrap();
    assert_eq!(
        disk["wordCorrections"],
        json!([{"assetId":"take","sourceStartUs":1_000_000,"original":"vzalbysi","text":"Vzalbysji"}])
    );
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
fn a_part_left_by_a_shorter_correction_still_takes_the_next_one_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let run = c.call("begin_run", json!({"label":"fix a word"}));
    place_transcribed_take(&mut c, &["Tak", "vzalbysi", "nebo", "ne."], &run["run_id"]);
    correct_second_word(&mut c, &run, "Vzal bys ji?");
    c.call("build_captions", json!({"run_id":run["run_id"],"max_words":1}));
    correct_second_word(&mut c, &run, "Vzalbysji");
    // The part kept is the first, which ends before the middle of the word.
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzalbysji", "nebo", "ne."]);
    let fixed = correct_second_word(&mut c, &run, "Vzala");
    assert_eq!(fixed["captions_changed"].as_array().unwrap().len(), 1, "{fixed}");
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzala", "nebo", "ne."]);
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
}

#[test]
fn a_deleted_part_leaves_the_others_as_they_are_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let (run, built) = split_word_over_two_captions(&mut c);
    let edits = json!([{"type":"deleteClips","clipIds":[built[2]]}]);
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"delete","edits":edits}));
    let fixed = correct_second_word(&mut c, &run, "Vzala bys jí?");
    assert_eq!(fixed["captions_changed"], json!([]));
    assert_eq!(fixed["captions_kept"], json!([built[1]]));
    assert!(fixed["note"].as_str().unwrap().contains("build_captions"), "{fixed}");
    assert_eq!(caption_texts(&mut c), ["Tak", "Vzal bys", "nebo ne."]);
    assert_eq!(c.call("get_transcript", json!({}))["words"][1]["text"], "Vzala bys jí?");
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    c.finish();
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
    };
    store.put(&asset, &record).unwrap();

    // Words stored earlier and no app to prepare the sound: a job does, then it answers.
    until_heard(&mut c, "analyze", json!({"kind":"emphasis"}), "talk.mp4");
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
        let progress = status["progress"].as_f64().unwrap_or(0.0);
        assert!(progress >= previous, "progress went backwards: {status}");
        previous = progress;
        if status["status"] == "running" {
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
    assert_eq!(karaoke["caption_count"], captions["caption_count"]);
    let state = c.call("get_state", json!({"range":{"startUs":0,"endUs":i64::MAX}}));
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
#[ignore = "Requires tmp-test/reel-1..3.mp4 from scripts/fixtures.sh and large-v3-turbo-q5_0 + Silero in tmp-test/xdg/data/nuzky/models"]
fn retakes_of_three_czech_takes_over_stdio() {
    let root = dunce::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let model = root.join("tmp-test/xdg/data/nuzky/models/ggml-large-v3-turbo-q5_0.bin");
    let takes: Vec<PathBuf> = (1..=3).map(|n| root.join(format!("tmp-test/reel-{n}.mp4"))).collect();
    // Its own data directory, so no transcript stored by an earlier run is found, with the
    // Czech word timing model of scripts/fixtures.sh so recognition does not download it.
    let mut c = Client::start(true, None, Some(None));
    let models = c.dir.join("data/nuzky/models");
    std::fs::create_dir_all(&models).unwrap();
    let aligner = "wav2vec2-xls-r-300m-cs-250-q8_0.gguf";
    std::fs::hard_link(root.join("tmp-test/xdg/data/nuzky/models").join(aligner), models.join(aligner))
        .or_else(|_| {
            std::fs::copy(root.join("tmp-test/xdg/data/nuzky/models").join(aligner), models.join(aligner)).map(|_| ())
        })
        .unwrap();
    let run = c.call("begin_run", json!({"label":"takes"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":takes}))["asset_ids"].clone();
    let place: Vec<Value> = ids.as_array().unwrap().iter().map(|id| json!({"type":"addClip","assetId":id})).collect();
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"place","edits":place}));
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));
    assert!(c.error("analyze", json!({"kind":"retakes"})).contains("TRANSCRIPT_MISSING"));

    let job = c.call("transcribe", json!({"language":"cs","model":model}));
    let deadline = std::time::Instant::now() + Duration::from_secs(900);
    loop {
        let status = c.call("job", json!({"job_id":job["job_id"],"action":"get"}));
        if status["status"] == "done" {
            break;
        }
        assert_eq!(status["status"], "running", "{status}");
        assert!(std::time::Instant::now() < deadline, "transcription timed out");
        std::thread::sleep(Duration::from_secs(2));
    }
    let transcript = c.call("get_transcript", json!({}));
    let analysis = c.call("analyze", json!({"kind":"retakes"}));
    eprintln!("{}", serde_json::to_string_pretty(&analysis).unwrap());
    assert_eq!(analysis, c.call("analyze", json!({"kind":"retakes"})), "the same words gave another analysis");
    assert_eq!(analysis["transcript_key"], transcript["transcript_key"]);
    assert_eq!(analysis["time_basis"], "timeline");
    let words: Vec<&str> =
        transcript["words"].as_array().unwrap().iter().map(|w| w["text"].as_str().unwrap().trim()).collect();
    let said =
        |from: &Value, to: &Value| words[from.as_u64().unwrap() as usize..=to.as_u64().unwrap() as usize].join(" ");
    let plain =
        |text: &str| text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect::<String>();

    // Exactly two restarted sentences, each keeping its last attempt.
    let groups = analysis["groups"].as_array().unwrap();
    let attempts: Vec<Vec<String>> = groups
        .iter()
        .map(|g| g["sentences"].as_array().unwrap().iter().map(|s| plain(&said(&s["from"], &s["to"]))).collect())
        .collect();
    assert_eq!(attempts.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2], "{attempts:?}");
    // Recognition hears the first "Kamera musí stát" differently from run to run, e.g. "start".
    assert!(attempts[0].iter().all(|a| a.starts_with("dneska vám ukážu")), "{attempts:?}");
    assert!(attempts[1].iter().all(|a| a.starts_with("kamera musí st")), "{attempts:?}");
    assert_eq!(groups.iter().map(|g| g["keep"].as_u64().unwrap()).collect::<Vec<_>>(), [2, 1]);
    assert!(attempts[0][2].ends_with("za 10 minut"), "{attempts:?}");
    assert_eq!(attempts[1][1], "kamera musí stát pevně na stativu");
    // Only the filler words that start a sentence.
    let fillers: Vec<String> =
        analysis["fillers"].as_array().unwrap().iter().map(|f| plain(&said(&f["from"], &f["to"]))).collect();
    assert_eq!(fillers, ["ehm", "jakoby", "prostě"]);
    assert_eq!(analysis["review"], json!([]), "{analysis}");

    // suggested_delete plans as is, leaving each kept sentence once and no filler.
    let plan = c.call(
        "edit_transcript",
        json!({"transcript_key":transcript["transcript_key"],"delete":analysis["suggested_delete"],"dry_run":true}),
    );
    let text = plain(plan["preview_text"].as_str().unwrap());
    assert!(text.starts_with("dneska vám ukážu jak natočit video za 10 minut nejd"), "{text}");
    assert_eq!(text.matches("dneska").count(), 1, "{text}");
    assert_eq!(text.matches("kamera musí stát").count(), 1, "{text}");
    assert!(["ehm", "jakoby", "prostě"].iter().all(|f| !text.contains(f)), "{text}");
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
    until_heard(&mut c, "get_waveform", args.clone(), "talk.mp4");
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
    let activity = c.call("activity", json!({"points": 56}));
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

/// Waits until a tool that listens has its sound. The video map, started by get_state, may have prepared it already;
/// otherwise the tool must say so, name `file` and the job that prepares it.
fn until_heard(c: &mut Client, tool: &str, args: Value, file: &str) {
    let result = c.rpc("tools/call", json!({"name": tool, "arguments": args}));
    if result["result"]["isError"] != true {
        assert!(result.get("error").is_none(), "{result}");
        return;
    }
    let waiting = result["result"]["content"][0]["text"].as_str().unwrap();
    assert!(waiting.contains("AUDIO_NOT_READY") && waiting.contains(file), "{waiting}");
    let job_id = waiting.split("as job ").nth(1).and_then(|rest| rest.split(';').next()).unwrap();
    let done = wait_job(c, &json!({"job_id": job_id}), Duration::from_secs(60), |_| false);
    assert_eq!(done["status"], "done", "{done}");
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
fn covered_faces_skips_missing_models_without_changing_the_project_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    place_still(&mut c);
    let run = c.call("begin_run", json!({"label":"text"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"text","edits":[
            {"type":"addText","startUs":0,"text":"Hook","style":{"fontSize":80.0,"color":"#ffffff"}}
        ]}),
    );
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let before = std::fs::read(c.dir.join("project.nuzky")).unwrap();
    let revision = c.call("get_state", json!({}))["revision"].clone();
    let result = c.call("analyze", json!({"kind":"covered_faces"}));
    assert_eq!(result["kind"], "covered_faces");
    let reason = result["skipped"].as_str().unwrap();
    assert!(reason.contains("MODEL_MISSING") && reason.contains("yunet-2026may.onnx"), "{reason}");
    assert!(reason.contains("nuzky vision-models"), "{reason}");
    assert_eq!(c.call("get_state", json!({}))["revision"], revision);
    assert_eq!(std::fs::read(c.dir.join("project.nuzky")).unwrap(), before);
    assert!(!c.dir.join("data/nuzky/models").exists());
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

#[test]
#[ignore = "Requires tmp-test/wide-head.mp4 and the face model from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn reframe_follows_a_wide_head_and_undoes_with_the_run_over_stdio() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let media = dunce::canonicalize(root.join("tmp-test/wide-head.mp4")).unwrap();
    let mut c = Client::new(true);
    let import = c.call("begin_run", json!({"label":"import"}))["run_id"].clone();
    let asset = c.call("import_media", json!({"run_id":import,"paths":[media]}))["asset_ids"][0].clone();
    c.call(
        "apply_edits",
        json!({"run_id":import,"request_id":"place","edits":[
            {"type":"setCanvas","width":1920,"height":1080}, {"type":"addClip","assetId":asset}
        ]}),
    );
    c.call("end_run", json!({"run_id":import,"action":"keep"}));
    let before = std::fs::read(c.dir.join("project.nuzky")).unwrap();
    let run = c.call("begin_run", json!({"label":"reframe"}))["run_id"].clone();
    let job = c.call("reframe", json!({"run_id":run,"format":"9:16"}));
    let done = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let state = c.call("get_state", json!({}));
    assert_eq!((&state["canvas"]["width"], &state["canvas"]["height"]), (&json!(1080), &json!(1920)));
    let clip = &state["tracks"][0]["clips"][0];
    assert!(clip["content"]["transform"]["scale"].as_f64().unwrap() > 3.0, "{clip}");
    assert_eq!(done["result"]["followed"], json!([clip["id"]]));
    assert_eq!(done["result"]["centred"], json!([]));
    assert_eq!(done["result"]["revision"], state["revision"]);
    assert_eq!(
        (&done["result"]["format"], &done["result"]["width"], &done["result"]["height"]),
        (&json!("9:16"), &json!(1080), &json!(1920))
    );
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.call("undo_run", json!({"run_id":run}));
    assert_eq!(std::fs::read(c.dir.join("project.nuzky")).unwrap(), before);

    let run = c.call("begin_run", json!({"label":"concurrent edit"}))["run_id"].clone();
    let job = c.call("reframe", json!({"run_id":run,"format":"4:5","clip_ids":[clip["id"]]}));
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"change","edits":[
            {"type":"setCanvas","width":1440,"height":1080}
        ]}),
    );
    let done = wait_job(&mut c, &job, Duration::from_secs(60), |_| false);
    assert_eq!(done["status"], "failed", "{done}");
    assert!(done["error"].as_str().unwrap().contains("Call reframe again"), "{done}");
    let changed = std::fs::read(c.dir.join("project.nuzky")).unwrap();
    let saved: Value = serde_json::from_slice(&changed).unwrap();
    assert_eq!(saved["canvas"]["width"], 1440);
    let job = c.call("reframe", json!({"run_id":run,"format":"1:1"}));
    c.call("job", json!({"job_id":job["job_id"],"action":"cancel"}));
    let done = wait_job(&mut c, &job, Duration::from_secs(10), |_| false);
    assert_eq!(done["status"], "cancelled", "{done}");
    assert_eq!(std::fs::read(c.dir.join("project.nuzky")).unwrap(), changed);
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
    assert!(!c.dir.join("cover.png").exists() && !c.dir.join("data/nuzky/models").exists());
    c.finish();
}

#[test]
#[ignore = "Requires tmp-test/face-thumb.mp4 and the vision models from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn cover_frames_and_subject_mask_of_a_face_over_stdio() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let media = dunce::canonicalize(root.join("tmp-test/face-thumb.mp4")).unwrap();
    let mut c = Client::new(true);
    let run = c.call("begin_run", json!({"label":"import"}));
    let ids = c.call("import_media", json!({"run_id":run["run_id"],"paths":[media]}))["asset_ids"].clone();
    // The 12 s face five times: long enough that a stop has work left to skip.
    let place: Vec<Value> = (0..5).map(|_| json!({"type":"addClip","assetId":ids[0]})).collect();
    c.call("apply_edits", json!({"run_id":run["run_id"],"request_id":"place","edits":place}));
    c.call("end_run", json!({"run_id":run["run_id"],"action":"keep"}));

    // Stopped while it looks at the timeline, the job ends at once.
    let job = c.call("analyze", json!({"kind":"thumbnail_frames"}));
    wait_job(&mut c, &job, Duration::from_secs(30), |s| s["phase"] == "looking" && s["progress"].as_f64() > Some(0.05));
    let asked = std::time::Instant::now();
    c.call("job", json!({"job_id": job["job_id"], "action": "cancel"}));
    let stopped = wait_job(&mut c, &job, Duration::from_secs(10), |_| false);
    assert_eq!(stopped["status"], "cancelled", "{stopped}");
    assert!(asked.elapsed() < Duration::from_secs(1), "cancelling took {:?}", asked.elapsed());

    let job = c.call("analyze", json!({"kind":"thumbnail_frames","params":{"format":"16:9"}}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let result = &done["result"];
    assert_eq!((result["format"].clone(), result["time_basis"].clone()), (json!("16:9"), json!("timeline")));
    let best = &result["candidates"][0];
    // [6,12) s of every 12 s holds the sharp open eyes; the blur and the blink come before.
    assert!(best["time_us"].as_i64().unwrap() % 12_000_000 >= 6_000_000, "{result}");
    assert!(best["parts"]["eyes_open"].as_f64().unwrap() > 0.9, "{result}");
    assert_eq!(best["faces"].as_array().unwrap().len(), 1, "{result}");
    assert!(best["subject_box"].is_array() && best["crops"]["16:9"].is_array(), "{result}");

    // A second mask waits for the first instead of adding up in memory.
    let job = c.call("segment_subject", json!({"time_us": 1_500_000}));
    wait_job(&mut c, &job, Duration::from_secs(30), |s| s["phase"] == "loading_model");
    let second = c.call("segment_subject", json!({"time_us": 4_500_000}));
    let waiting = wait_job(&mut c, &second, Duration::from_secs(10), |s| s["phase"] == "waiting_for_other_mask");
    assert_eq!(waiting["phase"], "waiting_for_other_mask", "{waiting}");
    // Stopped in the middle of the mask model, the job ends within a few seconds.
    wait_job(&mut c, &job, Duration::from_secs(30), |s| s["phase"] == "segmenting");
    std::thread::sleep(Duration::from_millis(300));
    let asked = std::time::Instant::now();
    c.call("job", json!({"job_id": job["job_id"], "action": "cancel"}));
    c.call("job", json!({"job_id": second["job_id"], "action": "cancel"}));
    for job in [&job, &second] {
        let stopped = wait_job(&mut c, job, Duration::from_secs(10), |_| false);
        assert_eq!(stopped["status"], "cancelled", "{stopped}");
    }
    // The model runs for over 2 s; stopping it mid-run takes a fraction of that.
    assert!(asked.elapsed() < Duration::from_secs(1), "cancelling took {:?}", asked.elapsed());

    let job = c.call("segment_subject", json!({"time_us": 7_500_000}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let mask = &done["result"];
    assert_eq!(
        (mask["width"].clone(), mask["height"].clone(), mask["person"].clone()),
        (json!(1080), json!(1920), json!(true))
    );
    let share = mask["subject_share"].as_f64().unwrap();
    assert!((0.6..0.8).contains(&share), "{mask}");
    assert!(
        PathBuf::from(mask["mask_path"].as_str().unwrap()).starts_with(&c.dir),
        "the mask is in this client's cache"
    );
    // The same frame of the same edit comes from the cache.
    let again = c.call("segment_subject", json!({"time_us": 7_500_000}));
    let again = wait_job(&mut c, &again, Duration::from_secs(30), |_| false);
    assert_eq!(
        (again["result"]["cached"].clone(), again["result"]["mask_path"].clone()),
        (json!(true), mask["mask_path"].clone())
    );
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

/// A cover made from an image of the project, such as one an agent generated, shows the image instead of the
/// frame in the look, the export and inspect_image, and goes back to the frame when the image leaves the project.
#[test]
fn a_cover_is_made_from_an_image_over_stdio() {
    let mut c = Client::new(true);
    let ppm = |name: &str, (w, h): (usize, usize), rgb: [u8; 3]| {
        let path = c.dir.join(name);
        let mut bytes = format!("P6\n{w} {h}\n255\n").into_bytes();
        bytes.extend(rgb.repeat(w * h));
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let (grey, red) = (ppm("grey.ppm", (64, 64), [128; 3]), ppm("red.ppm", (30, 60), [255, 0, 0]));
    let run = c.call("begin_run", json!({"label":"generated cover"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[grey, red]}))["asset_ids"].clone();
    let (grey, red) = (ids[0].clone(), ids[1].clone());
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":grey}]}));
    let cover = |image: &Value| {
        json!([{"type":"setThumbnail","thumbnail":{"format":"cover_9x16","timeUs":0,"image":image,
            "frame":{"x":0,"y":0,"scale":1.125,"rotation":0,"opacity":1}}}])
    };
    let bad = c.error("apply_edits", json!({"run_id":run,"request_id":"bad","edits":cover(&json!("nope"))}));
    assert!(bad.contains("INVALID_PROJECT") && bad.contains("image"), "{bad}");
    c.call("apply_edits", json!({"run_id":run,"request_id":"cover","edits":cover(&red)}));

    let reddish = |p: [u8; 3]| p[0] > 230 && p[1] < 30 && p[2] < 30;
    let (info, frame, rgba) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":270}));
    assert_eq!(info["image"], red, "{info}");
    for (x, y) in [(135, 240), (5, 5), (265, 475)] {
        assert!(reddish(pixel(&rgba, frame.width, x, y)), "the image fills the cover at {x},{y}");
    }
    let job = c.call("export_thumbnail", json!({"format":"cover_9x16","path":"cover.png"}));
    assert_eq!(wait_job(&mut c, &job, Duration::from_secs(30), |_| false)["status"], "done");
    let (exported, rgba) = decode_png(&std::fs::read(c.dir.join("cover.png")).unwrap());
    assert!(reddish(pixel(&rgba, exported.width, 540, 960)), "the export draws the image too");

    use base64::Engine as _;
    let shown = c.rpc("tools/call", json!({"name":"inspect_image","arguments":{"asset_id":red}}));
    let content = &shown["result"]["content"];
    let info: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
    assert_eq!((&info["width"], &info["height"]), (&json!(30), &json!(60)), "{info}");
    let (image, rgba) =
        decode_png(&base64::prelude::BASE64_STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap());
    assert!(reddish(pixel(&rgba, image.width, 15, 30)));
    let not_image = c.error("inspect_image", json!({"asset_id":"nope"}));
    assert!(not_image.contains("UNKNOWN_ASSET"), "{not_image}");

    c.call("apply_edits", json!({"run_id":run,"request_id":"remove","edits":[{"type":"removeAsset","assetId":red}]}));
    let (info, frame, rgba) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":270}));
    assert!(info["image"].is_null(), "{info}");
    assert_eq!(pixel(&rgba, frame.width, 135, 240), [128, 128, 128], "the cover is the frame again");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    c.finish();
}

/// A logo with transparency goes on a cover made from a frame: the frame shows around it, its soft edge is never
/// darker than what is behind it, and the look, the export and the CLI draw it in the same place. A missing logo file
/// says so, and the logo leaves the cover with its asset.
#[test]
fn a_logo_goes_on_a_cover_over_stdio_and_the_cli() {
    let mut c = Client::new(true);
    // Grey in the cover's shape, so it fills the cover.
    let grey = c.dir.join("grey.ppm");
    let mut ppm = b"P6\n54 96\n255\n".to_vec();
    ppm.extend([128u8; 54 * 96 * 3]);
    std::fs::write(&grey, ppm).unwrap();
    // A transparent 400 px image with a magenta square in its middle half and, above it, thin magenta lines a pixel
    // wide, whose edges a shrink that ignores transparency would darken.
    let logo = c.dir.join("logo.png");
    let mut rgba = vec![0u8; 400 * 400 * 4];
    for y in 20..300 {
        for x in (100..300).filter(|x| y >= 100 || x % 4 == 0) {
            rgba[(y * 400 + x) * 4..][..4].copy_from_slice(&[255, 0, 255, 255]);
        }
    }
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 400, 400);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
    std::fs::write(&logo, bytes).unwrap();

    let run = c.call("begin_run", json!({"label":"logo"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[grey, logo]}))["asset_ids"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}));
    let cover = |asset: &Value| {
        json!([{"type":"setThumbnail","thumbnail":{"format":"cover_9x16","timeUs":0,
            "overlays":[{"assetId":asset,"transform":{"x":0.21,"y":-0.3,"scale":0.2,"rotation":0,"opacity":1}}]}}])
    };
    let bad = c.error("apply_edits", json!({"run_id":run,"request_id":"bad","edits":cover(&json!("nope"))}));
    assert!(bad.contains("INVALID_PROJECT") && bad.contains("image on a thumbnail"), "{bad}");
    c.call("apply_edits", json!({"run_id":run,"request_id":"cover","edits":cover(&ids[1])}));

    // The logo is 216 px with its square 108 px across, centred at 0.71 and 0.2 of the cover.
    let check = |rgba: &[u8], width: u32, what: &str| {
        let k = width as f64 / 1080.0;
        let (cx, cy) = (0.71 * 1080.0 * k, 0.2 * 1920.0 * k);
        let height = width * 16 / 9;
        let mut magenta = (0usize, 0.0, 0.0);
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = pixel(rgba, width, x, y);
                // The square's rows but its edge ones, which the lines above it reach.
                if r > 240 && g < 15 && b > 240 && (y as f64 + 0.5 - cy).abs() < 54.0 * k - 1.0 {
                    magenta = (magenta.0 + 1, magenta.1 + x as f64 + 0.5, magenta.2 + y as f64 + 0.5);
                }
                // Over the grey frame a transparent edge only lightens red and blue.
                assert!(r >= 126 && b >= 126, "{what}: {r},{g},{b} at {x},{y} is darker than the frame");
            }
        }
        let side = 108.0 * k;
        let (n, x, y) = (magenta.0 as f64, magenta.1 / magenta.0 as f64, magenta.2 / magenta.0 as f64);
        assert!((n - side * (side - 2.0)).abs() < side * 4.0, "{what}: {n} magenta pixels, {side} px across");
        assert!((x - cx).abs() < 1.5 && (y - cy).abs() < 1.5, "{what}: centred at {x},{y}, not {cx},{cy}");
        let margin = ((cx - side * 0.75) as u32, cy as u32);
        assert_eq!(
            pixel(rgba, width, margin.0, margin.1),
            [128, 128, 128],
            "{what}: the frame shows around the square"
        );
    };
    let (_, frame, look) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":270}));
    check(&look, frame.width, "the look");
    let job = c.call("export_thumbnail", json!({"format":"cover_9x16","path":"cover.png"}));
    assert_eq!(wait_job(&mut c, &job, Duration::from_secs(30), |_| false)["status"], "done");
    let (_, exported) = decode_png(&std::fs::read(c.dir.join("cover.png")).unwrap());
    check(&exported, 1080, "the export");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));

    let out = c.dir.join("cli.png");
    let cli = Command::new(env!("CARGO_BIN_EXE_nuzky"))
        .args(["thumbnail".as_ref(), c.dir.join("project.nuzky").as_os_str(), "cover_9x16".as_ref(), out.as_os_str()])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{}", String::from_utf8_lossy(&cli.stderr));
    let (_, drawn) = decode_png(&std::fs::read(&out).unwrap());
    let off = drawn.iter().zip(&exported).filter(|(a, b)| a.abs_diff(**b) > 2).count();
    assert!(off < 1080 * 1920 / 1000, "{off} values differ between the CLI and MCP");

    let away = c.dir.join("away.png");
    std::fs::rename(&logo, &away).unwrap();
    let missing = c.error("inspect_thumbnail", json!({"format":"cover_9x16"}));
    assert!(missing.contains("MEDIA_MISSING") && missing.contains("logo.png"), "{missing}");
    let missing = c.error("export_thumbnail", json!({"format":"cover_9x16","path":"again.png"}));
    assert!(missing.contains("MEDIA_MISSING") && missing.contains("logo.png"), "{missing}");
    std::fs::rename(&away, &logo).unwrap();

    let run = c.call("begin_run", json!({"label":"no logo"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"remove","edits":[{"type":"removeAsset","assetId":ids[1]}]}),
    );
    let state = c.call("get_state", json!({}));
    assert!(state["thumbnails"][0].get("overlays").is_none(), "{state}");
    let (_, frame, rgba) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":270}));
    assert_eq!(pixel(&rgba, frame.width, 192, 96), [128, 128, 128], "the logo left the cover with its asset");

    // An image larger than Nuzky decodes it, white lines a pixel wide between transparent ones: shrunk, half of each
    // pixel is white, never a grey that hides them.
    let lines = c.dir.join("lines.png");
    let rgba: Vec<u8> = (0..64 * 4096).flat_map(|i| if i % 2 == 0 { [255; 4] } else { [0; 4] }).collect();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 4096, 64);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
    std::fs::write(&lines, bytes).unwrap();
    let id = c.call("import_media", json!({"run_id":run,"paths":[lines]}))["asset_ids"][0].clone();
    let wide = json!([{"type":"setThumbnail","thumbnail":{"format":"cover_9x16","timeUs":0,
        "overlays":[{"assetId":id,"transform":{"x":0,"y":0,"scale":1,"rotation":0,"opacity":1}}]}}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"lines","edits":wide}));
    let (_, frame, rgba) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":1080}));
    let row: Vec<u32> = (100..980).map(|x| pixel(&rgba, frame.width, x, 960)[1] as u32).collect();
    let mean = row.iter().sum::<u32>() as f64 / row.len() as f64;
    assert!((mean - 191.5).abs() < 8.0, "the lines over the grey frame average {mean}, not about 191");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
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

/// Text behind a real face: where the mask has the person the picture shows, beside them the text. The cover
/// is saved with the project and draws the same after reopening, through MCP and the CLI.
#[test]
#[ignore = "Requires tmp-test/face-thumb.mp4 and the vision models from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn text_behind_a_face_over_stdio_and_the_cli() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let media = dunce::canonicalize(root.join("tmp-test/face-thumb.mp4")).unwrap();
    let mut c = Client::new(true);
    let run = c.call("begin_run", json!({"label":"cover"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[media]}))["asset_ids"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}));
    // Pure green over the top of the head, wider than the head.
    let cover = |behind: bool| {
        json!([{"type":"setThumbnail","thumbnail":{"format":"cover_9x16","timeUs":7_500_000,"texts":[{"text":"VESMÍR",
            "style":{"fontFamily":"Anton","fontSize":300,"color":"#00ff00","strokeWidth":0},
            "transform":{"x":0,"y":-0.3,"scale":1,"rotation":0,"opacity":1},"behind":behind}]}}])
    };
    c.call("apply_edits", json!({"run_id":run,"request_id":"front","edits":cover(false)}));
    let (info, _, front) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":1080}));
    assert_eq!(info["texts"][0]["hidden"], 0.0, "{info}");
    c.call("apply_edits", json!({"run_id":run,"request_id":"behind","edits":cover(true)}));
    // The mask of this frame is not made yet: inspecting starts it as a job.
    let waiting = c.error("inspect_thumbnail", json!({"format":"cover_9x16","width":1080}));
    assert!(waiting.contains("MASK_NOT_READY"), "{waiting}");
    let job = serde_json::from_str::<Value>(&waiting).unwrap()["error"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .skip_while(|w| *w != "job")
        .nth(1)
        .unwrap()
        .trim_end_matches(';')
        .to_owned();
    let done = wait_job(&mut c, &json!({"job_id": job}), Duration::from_secs(120), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let (info, _, behind) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":1080}));
    let hidden = info["texts"][0]["hidden"].as_f64().unwrap();
    assert!((0.1..0.9).contains(&hidden), "{info}");

    let mask = decode_gray(&std::fs::read(done["result"]["mask_path"].as_str().unwrap()).unwrap());
    let ink: Vec<usize> = (0..1080 * 1920).filter(|&i| front[i * 4..i * 4 + 3] == [0, 255, 0]).collect();
    let (person, beside): (Vec<usize>, Vec<usize>) =
        ink.iter().filter(|&&i| mask[i] == 255 || mask[i] == 0).partition(|&&i| mask[i] == 255);
    assert!(person.len() > 5_000 && beside.len() > 5_000, "{} {}", person.len(), beside.len());
    let green = |pixels: &[usize]| pixels.iter().filter(|&&i| behind[i * 4..i * 4 + 3] == [0, 255, 0]).count();
    assert_eq!(green(&person), 0, "the person covers the text");
    assert_eq!(green(&beside), beside.len(), "beside the person the text shows");
    let share = person.len() as f64 / ink.len() as f64;
    assert!((hidden - share).abs() < 0.05, "hidden {hidden}, measured {share}");
    c.call("end_run", json!({"run_id":run,"action":"keep"}));

    // Reopened, the saved cover draws the same, and the CLI draws it the same as well.
    let mut c = c.restart(false);
    let (_, _, again) = inspect_thumbnail(&mut c, json!({"format":"cover_9x16","width":1080}));
    assert_eq!(again, behind);
    let out = c.dir.join("cover.png");
    let cli = Command::new(env!("CARGO_BIN_EXE_nuzky"))
        .args(["thumbnail".as_ref(), c.dir.join("project.nuzky").as_os_str(), "cover_9x16".as_ref(), out.as_os_str()])
        .output()
        .unwrap();
    assert!(cli.status.success(), "{}", String::from_utf8_lossy(&cli.stderr));
    let (frame, drawn) = decode_png(&std::fs::read(&out).unwrap());
    assert_eq!((frame.width, frame.height), (1080, 1920));
    let off = drawn.iter().zip(&behind).filter(|(a, b)| a.abs_diff(**b) > 2).count();
    assert!(off < 1080 * 1920 / 1000, "{off} values differ between the CLI and MCP");
    c.finish();
}

fn decode_gray(bytes: &[u8]) -> Vec<u8> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
    let mut gray = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut gray).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Grayscale);
    gray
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
            },
        )
        .unwrap();
    words
}

#[test]
fn transcript_sentences_and_pages_preserve_long_talk_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let stored = long_talk(&mut c);
    // 2200 words are 110,000 characters, more than Claude Code hands its model: they come in pages under 45,000.
    let first = c.call("get_transcript", json!({}));
    assert_eq!(
        first.as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "cut_level",
            "cuts",
            "map",
            "names",
            "next_cursor",
            "pauses",
            "revision",
            "sentences",
            "session_epoch",
            "transcript_key",
            "unavailable",
            "untranscribed",
            "words"
        ]
    );
    assert_eq!(c.call("get_transcript", json!({"detail": "full"})), first);
    let mut full = json!({"words": [], "sentences": [], "pauses": []});
    let (mut page, mut pages, mut full_bytes) = (first, 0, 0);
    loop {
        let mut read = page.clone();
        for word in read["words"].as_array_mut().unwrap() {
            *word = json!([word["i"], word["start_us"], word["end_us"], word["text"]]);
        }
        let bytes = serde_json::to_vec(&read).unwrap().len();
        assert!(bytes <= 46_000, "a page of {bytes} bytes");
        (pages, full_bytes) = (pages + 1, full_bytes + bytes);
        let last = page["sentences"].as_array().unwrap().last().unwrap()["to"].clone();
        assert_eq!(page["words"].as_array().unwrap().last().unwrap()["i"], last);
        for field in ["words", "sentences", "pauses"] {
            full[field].as_array_mut().unwrap().extend(page[field].as_array().unwrap().iter().cloned());
        }
        if page["next_cursor"].is_null() {
            break;
        }
        page = c.call("get_transcript", json!({"cursor": page["next_cursor"], "limit": 500}));
    }
    assert!((2..=4).contains(&pages), "{pages} pages");
    assert_eq!(full["words"].as_array().unwrap().len(), 2200);
    for (i, word) in full["words"].as_array().unwrap().iter().enumerate() {
        assert_eq!(word["i"], i);
        assert_eq!(word["text"], stored[i]["text"].as_str().unwrap().trim());
        assert_eq!(word["start_us"], stored[i]["start_us"]);
        assert_eq!(word["end_us"], stored[i]["end_us"]);
        let p = f64::from(stored[i]["probability"].as_f64().unwrap() as f32);
        assert_eq!(word["p"], if p < 0.6 { json!((p * 100.0).round() / 100.0) } else { Value::Null });
    }
    assert_eq!(full["sentences"].as_array().unwrap().len(), 220);
    let sentences = c.call("get_transcript", json!({"detail": "sentences"}));
    assert_eq!(sentences["sentences"], full["sentences"]);
    assert!(sentences.get("words").is_none() && sentences.get("pauses").is_none());
    assert!(sentences["next_cursor"].is_null());
    let sentence_bytes = serde_json::to_vec(&sentences).unwrap().len();
    eprintln!("Transcript JSON bytes: full={full_bytes} in {pages} pages, sentences={sentence_bytes}");
    assert!(sentence_bytes * 2 <= full_bytes);

    let mut collected = Vec::new();
    let mut cursor = Value::Null;
    loop {
        let page = c.call("get_transcript", json!({"detail": "sentences", "limit": 37, "cursor": cursor}));
        let batch = page["sentences"].as_array().unwrap();
        assert!(!batch.is_empty() && batch.len() <= 37);
        assert!(page.get("words").is_none() && page.get("pauses").is_none());
        collected.extend(batch.iter().cloned());
        cursor = page["next_cursor"].clone();
        assert!(cursor.is_string() || cursor.is_null());
        if cursor.is_null() {
            break;
        }
        assert!(collected.len() <= 220);
    }
    assert_eq!(collected.len(), 220);
    assert_eq!(json!(collected), full["sentences"]);
    collected.clear();
    cursor = Value::Null;
    loop {
        let page = c.call("get_transcript", json!({"limit": 50, "cursor": cursor}));
        let batch = page["sentences"].as_array().unwrap();
        assert!(!batch.is_empty() && batch.len() <= 50);
        let from = batch.first().unwrap()["from"].as_u64().unwrap();
        let to = batch.last().unwrap()["to"].as_u64().unwrap();
        assert!(
            page["pauses"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| { (from..=to).contains(&p["after_word"].as_u64().unwrap()) })
        );
        collected.extend(page["words"].as_array().unwrap().iter().cloned());
        cursor = page["next_cursor"].clone();
        if cursor.is_null() {
            break;
        }
        assert!(collected.len() <= 2200);
    }
    assert_eq!(collected.len(), 2200);
    assert_eq!(json!(collected), full["words"]);
    let first = c.call("get_transcript", json!({"detail": "sentences", "limit": 37}));
    let next = c.call("get_transcript", json!({"detail": "sentences", "cursor": first["next_cursor"]}));
    assert_eq!(next["sentences"], json!(full["sentences"].as_array().unwrap()[37..137]));
    let range = [150_000, 25_150_000];
    let ranged = c.call("get_transcript", json!({"range_us": range}));
    let page = c.call("get_transcript", json!({"range_us": range, "limit": 500}));
    for field in ["words", "sentences", "pauses"] {
        assert_eq!(page[field], ranged[field]);
    }
    assert!(page["next_cursor"].is_null());
    assert!(c.error("get_transcript", json!({"cursor": "garbage"})).contains("INVALID_ARGUMENTS"));
    assert!(c.error("get_transcript", json!({"limit": 0})).contains("INVALID_ARGUMENTS"));
    assert!(c.error("get_transcript", json!({"limit": 501})).contains("INVALID_ARGUMENTS"));
    assert!(c.error("get_transcript", json!({"cursor": "370.stale"})).contains("SPEECH_CHANGED"));
}

/// A long video with its own hard cuts: a proposed reel whose first word is said in the last moment of a shot starts
/// after the cut, also when the next shot differs as little as another framing of one camera, a made reel drops the
/// silent frames of the next shot at its end and of the video's first shot at its start, and a shot that changes
/// while a word is said stays, so no word is cut.
#[test]
fn reels_start_and_end_on_the_videos_own_cuts_over_stdio() {
    use nuzky_engine::{edit::MAIN_TRACK, model::ClipContent};
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};
    let mut c = Client::start(true, None, Some(None));
    let video = c.dir.join("shots.mp4");
    let mut filter = "color=c=red:s=192x108:r=30:d=40".to_owned();
    for (frame, color) in
        [(3, "0x0055ff"), (309, "blue"), (598, "lime"), (807, "yellow"), (834, "magenta"), (900, "white")]
    {
        filter.push_str(&format!(",drawbox=color={color}:t=fill:enable='gte(n,{frame})'"));
    }
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", &filter])
        .args(["-f", "lavfi", "-i", "anullsrc=r=8000:cl=stereo", "-t", "40"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
        .args(["-g", "250", "-sc_threshold", "0", "-c:a", "aac"])
        .arg(&video)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let run = c.call("begin_run", json!({"label": "Place talk"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id": run, "paths": [video]}))["asset_ids"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "place",
        "edits": [{"type": "addClip", "assetId": ids[0]}]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let words: Vec<_> = [
        (200_000, 500_000, " Hello"),
        (600_000, 1_000_000, " there."),
        (10_000_000, 10_250_000, " Money"),
        (10_400_000, 10_600_000, " is"),
        (10_700_000, 10_900_000, " not"),
        (11_000_000, 11_500_000, " everything."),
        (12_000_000, 12_200_000, " It"),
        (12_300_000, 12_600_000, " buys"),
        (12_700_000, 13_000_000, " time."),
        (15_000_000, 15_400_000, " Later"),
        (15_500_000, 16_000_000, " on."),
        (18_000_000, 18_300_000, " Fear"),
        (18_400_000, 18_600_000, " is"),
        (18_700_000, 18_800_000, " a"),
        (19_500_000, 19_920_000, " liar."),
        (22_000_000, 22_500_000, " Anyway."),
        (25_000_000, 25_300_000, " Habits"),
        (25_400_000, 26_000_000, " stick."),
        (27_000_000, 27_300_000, " Small"),
        (27_400_000, 28_000_000, " wins."),
        (31_000_000, 31_500_000, " Bye."),
    ]
    .into_iter()
    .map(|(start, end, text)| json!({"start_us": start, "end_us": end, "text": text, "probability": 0.9}))
    .collect();
    let asset = serde_json::from_value(c.call("get_state", json!({}))["assets"][0].clone()).unwrap();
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
            },
        )
        .unwrap();
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let run = c.call("begin_run", json!({"label": "Reels at picture cuts"}))["run_id"].clone();
    let candidates: Vec<_> = [(2, 8, "A"), (11, 14, "B"), (16, 19, "C"), (0, 1, "D")]
        .into_iter()
        .map(|(from, to, title)| json!({"from": from, "to": to, "title": title, "why": "One idea.", "score": 0.9}))
        .collect();
    let proposed = c.call("propose_reels", json!({"run_id": run, "transcript_key": key, "candidates": candidates}));
    let proposed = proposed["candidates"].as_array().unwrap();
    let ids: Vec<_> = proposed.iter().map(|p| p["id"].clone()).collect();
    let made = c.call("make_reels", json!({"run_id": run, "ids": ids}));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let state = c.call("get_state", json!({}));
    let made = made["reels"].as_array().unwrap();
    assert_eq!((proposed.len(), made.len()), (4, 4));
    let projects: Vec<Project> = made
        .iter()
        .map(|r| serde_json::from_slice(&std::fs::read(r["path"].as_str().unwrap()).unwrap()).unwrap())
        .collect();
    let clips: Vec<Vec<_>> = projects
        .iter()
        .map(|p| {
            p.tracks
                .iter()
                .find(|t| t.id == MAIN_TRACK)
                .unwrap()
                .clips
                .iter()
                .map(|clip| {
                    let ClipContent::Media { source_in_us, speed, .. } = clip.content else { panic!("expected video") };
                    (clip.start_us, source_in_us, clip.duration_us, speed)
                })
                .collect()
        })
        .collect();
    let source_end = |clip: &(i64, i64, i64, f32)| clip.1 + (clip.2 as f64 * f64::from(clip.3)).round() as i64;
    assert_eq!(proposed[0]["from"], 3);
    assert_eq!(proposed[0]["startUs"], 10_400_000);
    assert_eq!(proposed[0]["hook"], "is not everything.");
    let duration = |i: usize| projects[i].duration_us();
    for (i, reel) in made.iter().enumerate() {
        assert_eq!(reel["durationUs"], duration(i));
    }
    let shorter = proposed[1]["durationUs"].as_i64().unwrap() - duration(1);
    assert!((shorter - 106_667).abs() <= 2_000, "B shortened by {shorter} us");
    let saved = state["reel_candidates"].as_array().unwrap().iter().find(|r| r["id"] == ids[1]).unwrap();
    assert_eq!(saved["durationUs"], duration(1));
    assert!((source_end(clips[1].last().unwrap()) - 19_933_333).abs() <= 1_000, "{:?}", clips[1]);
    assert_eq!(duration(2), proposed[2]["durationUs"].as_i64().unwrap());
    assert_eq!(source_end(clips[2].last().unwrap()), 28_120_000);
    assert_eq!((proposed[3]["from"].as_i64(), clips[3][0].1), (Some(0), 100_000));
    assert_eq!(duration(3), proposed[3]["durationUs"].as_i64().unwrap() - 100_000);
    let frame = |i: usize, time_us: i64, expected: [u8; 3]| {
        let out = c.dir.join(format!("reel-{i}-{time_us}.png"));
        let output = Command::new(env!("CARGO_BIN_EXE_nuzky"))
            .arg("frame")
            .arg(made[i]["path"].as_str().unwrap())
            .arg((time_us as f64 / 1_000_000.0).to_string())
            .arg(&out)
            .arg("270")
            .env("NUZKY_DATA_DIR", c.dir.join("data/nuzky"))
            .env("HOME", c.dir.join("home"))
            .env("XDG_DATA_HOME", c.dir.join("data"))
            .env("XDG_CACHE_HOME", c.dir.join("cache"))
            .env("XDG_RUNTIME_DIR", c.dir.join("runtime"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let (info, rgba) = decode_png(&std::fs::read(out).unwrap());
        assert_eq!((info.width, info.height), (270, 480));
        let at = ((info.height / 2 * info.width + info.width / 2) * 4) as usize;
        let actual = &rgba[at..at + 3];
        assert!(
            actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 30),
            "reel {i} at {time_us} us: {actual:?} != {expected:?}"
        );
    };
    frame(0, 0, [0, 0, 255]);
    frame(1, duration(1) - 10_000, [0, 0, 255]);
    frame(2, duration(2) - 10_000, [255, 0, 255]);
    frame(3, 0, [0, 85, 255]);
    // Speech on a track kept in place does not move with the picture, so no cut of the picture moves the reel.
    let tracks = |c: &mut Client| c.call("get_state", json!({}))["tracks"].as_array().unwrap().clone();
    let clip = tracks(&mut c).iter().find(|t| t["id"] == MAIN_TRACK).unwrap()["clips"][0]["id"].clone();
    let run = c.call("begin_run", json!({"label": "Speech in place"}))["run_id"].clone();
    let edit = |c: &mut Client, edit: Value| {
        c.call("apply_edits", json!({"run_id": run, "request_id": edit["type"], "edits": [edit]}));
    };
    edit(&mut c, json!({"type": "detachAudio", "clipId": clip}));
    let sound = tracks(&mut c).iter().find(|t| t["kind"] == "audio").unwrap()["id"].clone();
    edit(&mut c, json!({"type": "updateTrack", "trackId": sound, "keepInPlace": true}));
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let whole = json!([{"from": 0, "to": 20, "title": "E", "why": "All of it.", "score": 0.9}]);
    let proposed = c.call("propose_reels", json!({"run_id": run, "transcript_key": key, "candidates": whole}));
    let made = c.call("make_reels", json!({"run_id": run, "ids": [proposed["candidates"][0]["id"]]}));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let reel: Project =
        serde_json::from_slice(&std::fs::read(made["reels"][0]["path"].as_str().unwrap()).unwrap()).unwrap();
    let main = reel.tracks.iter().find(|t| t.id == MAIN_TRACK).unwrap();
    let ClipContent::Media { source_in_us, .. } = main.clips[0].content else { panic!("expected video") };
    assert_eq!(source_in_us, 0);
    c.finish();
}

/// A reel made with finish loses the earlier attempt of a restarted sentence, which only the second's pause in the
/// recording sets apart, and gets captions of the words it keeps.
#[test]
fn made_reels_finish_cleans_retakes_and_builds_captions_over_stdio() {
    use nuzky_engine::model::{ClipContent, TrackKind};
    use nuzky_session::transcripts::{Record, TranscriptStore, VERSION};

    let mut c = Client::start(true, None, Some(None));
    let video = c.dir.join("restart.mp4");
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-f", "lavfi", "-i", "color=s=192x108:r=30:d=20"])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=20"])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&video)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let run = c.call("begin_run", json!({"label": "Place restarted talk"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id": run, "paths": [video]}))["asset_ids"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "place", "edits": [{"type": "addClip", "assetId": ids[0]}]}),
    );
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let said = "Dneska natáčíme video doma. Kamera musí Kamera musí stát pevně na stativu. Celé to zabere deset minut.";
    let words: Vec<_> = said
        .split_whitespace()
        .enumerate()
        .map(|(i, text)| {
            let at = 200_000 + i as i64 * 1_000_000 + if i >= 6 { 1_000_000 } else { 0 };
            json!({"start_us": at, "end_us": at + 700_000, "text": text, "probability": 0.9})
        })
        .collect();
    let asset = serde_json::from_value(c.call("get_state", json!({}))["assets"][0].clone()).unwrap();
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
            },
        )
        .unwrap();
    nuzky_engine::audio::ensure_pcm(&c.dir.join("cache"), &asset, |_| Ok(())).unwrap();
    let key = c.call("get_transcript", json!({}))["transcript_key"].clone();
    let retakes = c.call("analyze", json!({"kind": "retakes"}));
    assert_eq!(retakes["suggested_delete"], json!([[4, 5]]), "{retakes}");
    let mut projects = Vec::new();
    for finish in [false, true] {
        let run = c.call("begin_run", json!({"label": "Make reel"}))["run_id"].clone();
        let proposed = c.call(
            "propose_reels",
            json!({"run_id": run, "transcript_key": key, "candidates": [{"from": 0, "to": words.len() - 1,
                "title": "Keep the camera steady", "why": "One filming tip.", "score": 0.9}]}),
        );
        let mut args = json!({"run_id": run, "ids": [proposed["candidates"][0]["id"]]});
        if finish {
            args["finish"] = json!({"clean": true, "captions": true});
        }
        let made = c.call("make_reels", args);
        c.call("end_run", json!({"run_id": run, "action": "keep"}));
        assert_eq!(made["reels"][0]["skipped"], json!([]), "{made}");
        let reel: Project =
            serde_json::from_slice(&std::fs::read(made["reels"][0]["path"].as_str().unwrap()).unwrap()).unwrap();
        assert_eq!(made["reels"][0]["durationUs"], reel.duration_us());
        projects.push(reel);
    }
    let (plain, finished) = (&projects[0], &projects[1]);
    assert!(finished.duration_us() < plain.duration_us(), "finish did not shorten the restarted sentence");
    for (project, earlier_attempt_present) in [(plain, true), (finished, false)] {
        let main = project.tracks.iter().find(|t| t.id == nuzky_engine::edit::MAIN_TRACK).unwrap();
        for word in &words[4..6] {
            let start = word["start_us"].as_i64().unwrap();
            let end = word["end_us"].as_i64().unwrap();
            let present = main.clips.iter().any(|clip| {
                let ClipContent::Media { source_in_us, speed, .. } = clip.content else { return false };
                source_in_us < end && source_in_us + (clip.duration_us as f64 * f64::from(speed)) as i64 > start
            });
            assert_eq!(present, earlier_attempt_present, "earlier attempt word {word}");
        }
    }
    assert!(!plain.tracks.iter().any(|t| t.name == "Captions"));
    let captions = finished.tracks.iter().find(|t| t.name == "Captions").expect("finished reel has captions");
    assert_eq!(captions.kind, TrackKind::Text);
    let text = captions
        .clips
        .iter()
        .map(|clip| {
            let ClipContent::Text { text, .. } = &clip.content else { panic!("expected caption text") };
            text.as_str()
        })
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(text, "Dneska natáčíme video doma. Kamera musí stát pevně na stativu. Celé to zabere deset minut.");
    c.finish();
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
        serde_json::to_value(&c.call("get_state", json!({}))["reel_candidates"]).unwrap(),
        json!(source.reel_candidates)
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
fn tone_video(c: &Client, name: &str, seconds: u32, hue: u32, hz: u32, sound_seconds: u32) -> PathBuf {
    ffmpeg_media(
        c,
        name,
        &[
            &format!("testsrc2=s=360x640:r=30:d={seconds},hue=h={hue}"),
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
/// and a broken sound cache exports silence where the file has sound. A fade through black and a still image are
/// intended. inspect_frames then shows the exported file, not the timeline changed since.
#[test]
fn an_export_is_checked_for_black_frozen_and_silent_stretches_over_stdio() {
    let mut c = Client::new(true);
    let a = tone_video(&c, "a.mov", 3, 0, 440, 3);
    let b = tone_video(&c, "b.mov", 2, 120, 660, 2);
    let d = tone_video(&c, "d.mov", 1, 240, 550, 2);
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
    assert_eq!(check["explained"], json!({"fade_transition": 1, "image": 1}), "{check}");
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

/// export_video audio_only writes the timeline's sound alone, a WAV as long as the timeline whose check looks only for
/// silence; a .wav path needs it, it takes no picture settings, and inspect_frames has no picture of it to show.
#[test]
fn audio_only_export_writes_the_timeline_sound_as_wav_over_stdio() {
    let mut c = Client::new(true);
    let a = tone_video(&c, "a.mov", 2, 0, 440, 2);
    let run = c.call("begin_run", json!({"label":"place"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[a]}))["asset_ids"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":ids[0]}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let out = c.dir.join("sound.wav");
    for args in [
        json!({"path":out,"resolution":360,"fps":30}),
        json!({"path":out,"audio_only":true,"preset":"reels"}),
        json!({"path":c.dir.join("sound.mp4"),"audio_only":true}),
        json!({"path":c.dir.join("sound.ogg"),"audio_only":true}),
        json!({"path":c.dir.join("video.mp4"),"resolution":360,"fps":30,"loudness":"podcast"}),
    ] {
        let error = c.error("export_video", args);
        assert!(error.contains("INVALID_ARGUMENTS"), "{error}");
    }
    assert!(!out.exists());

    let job = c.call("export_video", json!({"path":out,"audio_only":true}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    let result = &done["result"];
    assert_eq!((&result["audio_only"], &result["duration_us"]), (&json!(true), &json!(2_000_000)), "{done}");
    assert_eq!((&result["check"]["findings"], &result["check"]["frame_time_us"]), (&json!([]), &json!([])), "{done}");
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name,sample_rate,channels,duration_ts", "-of", "json"])
        .arg(&out)
        .output()
        .unwrap();
    let probe: Value = serde_json::from_slice(&probe.stdout).unwrap();
    assert_eq!(
        probe["streams"],
        json!([{"codec_name":"pcm_s24le","sample_rate":"48000","channels":2,"duration_ts":96_000}]),
        "two seconds of 48 kHz stereo"
    );
    let error = c.error("inspect_frames", json!({"export_job_id":job["job_id"],"times_us":[0]}));
    assert!(error.contains("NO_PICTURE"), "{error}");

    // The format follows the path, and a podcast's loudness levels it.
    let shared = c.dir.join("sound.m4a");
    let job = c.call("export_video", json!({"path":shared,"audio_only":true,"loudness":"podcast"}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!((&done["status"], &done["result"]["loudness"]), (&json!("done"), &json!("podcast")), "{done}");
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name,sample_rate,channels", "-of", "json"])
        .arg(&shared)
        .output()
        .unwrap();
    let probe: Value = serde_json::from_slice(&probe.stdout).unwrap();
    assert_eq!(probe["streams"], json!([{"codec_name":"aac","sample_rate":"48000","channels":2}]));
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
        ("future", json!({"nuzkyPlugin": 4, "id": "future", "somethingNew": true})),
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
    assert_eq!(list["api"], 3);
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

/// A plugin with a panel of API 2: its buttons as actions the script tells apart, checkboxes, and rows it finds in
/// the project, which a run checks again, so a row deleted since the preview changes nothing. A manifest that would
/// put markup in the panel never saves.
#[test]
fn a_plugin_panel_runs_its_actions_and_rows_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let manifest = json!({"nuzkyPlugin": 2, "id": "cards", "name": "Cards", "description": "Names after a text",
        "version": "1.0.0", "actions": [{"id": "name", "label": "Name"}, {"id": "clear", "label": "Clear"}],
        "inputs": [{"type": "choice", "id": "clip", "label": "Text", "options": "dynamic"},
            {"type": "toggle", "id": "styled", "label": "Styled", "default": false},
            {"type": "multi", "id": "look", "label": "Look", "default": ["bold"], "when": {"input": "styled", "equals": true},
                "options": [{"value": "bold", "label": "Bold"}, {"value": "shadow", "label": "Shadow"}]}],
        "sections": [{"label": "Style", "inputs": ["styled", "look"]}]});
    let script = r#"function run(ctx) {
  const texts = ctx.project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === "text");
  const items = {clip: texts.map((c) => ({value: c.id, label: c.content.text}))};
  if (ctx.action === "clear") return {edits: [{type: "renameProject", name: "Cleared"}], items};
  return {edits: [{type: "renameProject", name: (ctx.inputs.clip || "none") + " " + ctx.inputs.look.join("+")}], items};
}"#;
    let save = |c: &mut Client, manifest: &Value| {
        plugin_error(c.error("save_plugin", json!({"manifest": manifest, "script": script})))
    };
    let mut html = manifest.clone();
    html["html"] = json!("<img src=x onerror=alert(1)>");
    assert!(save(&mut c, &html).starts_with("PLUGIN_BROKEN: plugin.json: unknown field `html`"));
    let mut html = manifest.clone();
    html["actions"][1]["html"] = json!("<b>Clear</b>");
    assert!(save(&mut c, &html).contains("unknown field `html`"));
    let mut old = manifest.clone();
    old["nuzkyPlugin"] = json!(1);
    assert!(save(&mut c, &old).contains("need nuzkyPlugin 2"));
    let mut later = manifest.clone();
    later["inputs"][1]["when"] = json!({"input": "look", "equals": "bold"});
    assert!(save(&mut c, &later).contains("which is not an input before it"));
    let saved = c.call("save_plugin", json!({"manifest": manifest, "script": script}));
    assert_eq!(saved["plugin"]["status"], "ok", "{saved}");
    assert_eq!(saved["plugin"]["manifest"]["action"], "Name");

    let run = c.call("begin_run", json!({"label": "Texts"}))["run_id"].clone();
    let text =
        json!({"type": "addText", "startUs": 0, "text": "Intro", "style": {"fontSize": 80.0, "color": "#ffffff"}});
    c.call("apply_edits", json!({"run_id": run, "request_id": "intro", "edits": [text]}));
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let state = c.call("get_state", json!({}));
    let id = state["tracks"][1]["clips"][0]["id"].as_str().unwrap().to_owned();

    let dry =
        |c: &mut Client, args: Value| c.call("run_plugin", json!({"id": "cards", "dry_run": true, "inputs": args}));
    let first = dry(&mut c, json!({}));
    assert_eq!(first["items"], json!({"clip": [{"value": id, "label": "Intro"}]}), "{first}");
    assert_eq!(first["edits"][0]["name"], "none bold");
    let chosen = dry(&mut c, json!({"clip": id, "look": ["bold", "shadow"]}));
    assert_eq!(chosen["edits"][0]["name"], format!("{id} bold+shadow"));
    let clear = c.call("run_plugin", json!({"id": "cards", "dry_run": true, "action": "clear"}));
    assert_eq!(clear["edits"][0]["name"], "Cleared");
    let unknown = plugin_error(c.error("run_plugin", json!({"id": "cards", "dry_run": true, "action": "nope"})));
    assert!(unknown.starts_with("INVALID_INPUT: nope is not an action of this plugin; its actions are name, clear"));
    let glow =
        plugin_error(c.error("run_plugin", json!({"id": "cards", "dry_run": true, "inputs": {"look": ["glow"]}})));
    assert!(glow.starts_with("INVALID_INPUT: look must be a list of distinct values from bold, shadow"), "{glow}");

    let run = c.call("begin_run", json!({"label": "Agent"}))["run_id"].clone();
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "gone", "edits": [{"type": "deleteClips", "clipIds": [id]}]}),
    );
    let before = c.call("get_state", json!({}));
    let stale = plugin_error(c.error("run_plugin", json!({"id": "cards", "run_id": run, "inputs": {"clip": id}})));
    assert_eq!(stale, "INVALID_INPUT: \"Text\": the one you chose is gone. Choose another.");
    assert_eq!(c.call("get_state", json!({}))["name"], before["name"]);
    let cleared = c.call("run_plugin", json!({"id": "cards", "run_id": run, "action": "clear"}));
    assert_eq!(cleared["applied"], 1, "{cleared}");
    assert_eq!(c.call("get_state", json!({}))["name"], "Cleared");
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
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

/// Two hooks, red and green, before a blue body, with a white caption box over hook A and over the body: each
/// export leaves the other hook out, its caption with it, the body follows the hook it keeps with its caption on it,
/// and the project does not change.
#[test]
fn an_export_per_hook_leaves_the_other_hooks_out_over_stdio() {
    let mut c = Client::new(true);
    let take = |c: &Client, name: &str, colour: &str, seconds: u32, hz: u32| {
        ffmpeg_media(
            c,
            name,
            &[
                &format!("color=c={colour}:s=360x640:r=30:d={seconds}"),
                &format!("sine=frequency={hz}:sample_rate=48000:duration={seconds}"),
            ],
            &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
        )
    };
    let hook_a = take(&c, "hook-a.mov", "red", 1, 440);
    let hook_b = take(&c, "hook-b.mov", "lime", 1, 660);
    let body = take(&c, "body.mov", "blue", 2, 550);
    let run = c.call("begin_run", json!({"label":"hooks"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[hook_a, hook_b, body]}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},{"type":"addClip","assetId":ids[1]},
        {"type":"addClip","assetId":ids[2]}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    let caption = |c: &mut Client, id: &str, start_us: i64, duration_us: i64| {
        let style = json!({"fontSize":400.0,"color":"#ffffff","background":"#ffffff"});
        let edits = json!([{"type":"addText","startUs":start_us,"text":"WWW","style":style}]);
        let added = c.call("apply_edits", json!({"run_id":run,"request_id":id,"edits":edits}));
        let clip = added["created"][0].clone();
        let edits = json!([{"type":"trimClip","clipId":clip,"startUs":start_us,"durationUs":duration_us}]);
        c.call("apply_edits", json!({"run_id":run,"request_id":format!("{id}-trim"),"edits":edits}));
    };
    caption(&mut c, "a", 0, 1_000_000);
    caption(&mut c, "body", 2_000_000, 2_000_000);
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let before = c.call("get_state", json!({}));
    assert_eq!(before["duration_us"], 4_000_000, "{before}");

    let export = |c: &mut Client, name: &str, leave_out: Value| {
        let out = c.dir.join(name);
        let job = c.call("export_video", json!({"path":out,"resolution":360,"fps":30,"leave_out_us":leave_out}));
        let done = wait_job(c, &job, Duration::from_secs(120), |_| false);
        assert_eq!(done["status"], "done", "{done}");
        assert_eq!(done["result"]["duration_us"], 3_000_000, "{done}");
        let decoded = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(&out)
            .args(["-vf", "scale=4:4", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        assert!(decoded.status.success());
        // The colour of the top-left corner and whether the middle shows the white box.
        decoded
            .stdout
            .chunks(48)
            .map(|f| {
                let colour = match [f[0] > 150, f[1] > 150, f[2] > 150] {
                    [true, false, false] => "red",
                    [false, true, false] => "green",
                    [false, false, true] => "blue",
                    _ => "other",
                };
                let middle = &f[5 * 3..5 * 3 + 3];
                (colour, middle.iter().all(|&v| v > 100))
            })
            .collect::<Vec<_>>()
    };
    let expect = |hook: &'static str, captioned: bool| {
        let mut frames = vec![(hook, captioned); 30];
        frames.extend(vec![("blue", true); 60]);
        frames
    };
    assert_eq!(export(&mut c, "reel - hook 1.mp4", json!([[1_000_000, 2_000_000]])), expect("red", true));
    assert_eq!(export(&mut c, "reel - hook 2.mp4", json!([[0, 1_000_000]])), expect("green", false));

    let after = c.call("get_state", json!({}));
    assert_eq!((&after["revision"], &after["tracks"]), (&before["revision"], &before["tracks"]));
    for leave_out in [json!([[3_000_000, 5_000_000]]), json!([[1_000_000, 1_000_000]]), json!([[0, 4_000_000]])] {
        let out = c.dir.join("refused.mp4");
        let args = json!({"path":out,"resolution":360,"fps":30,"leave_out_us":leave_out});
        let error = c.error("export_video", args);
        assert!(error.contains("INVALID_ARGUMENTS"), "{leave_out}: {error}");
    }
    c.finish();
}

/// Red, green and blue clips with a white caption box over the blue one: an export of 1.5 s to 3 s holds half a second
/// of green and the captioned blue second, is 1.5 s long, its check looks at the frames around the cut in the file's
/// own time, the project does not change, and a range outside the video or with leave_out_us or chapters is refused.
#[test]
fn an_export_of_a_part_holds_only_that_part_over_stdio() {
    let mut c = Client::new(true);
    let take = |c: &Client, name: &str, colour: &str, seconds: u32, hz: u32| {
        ffmpeg_media(
            c,
            name,
            &[
                &format!("color=c={colour}:s=360x640:r=30:d={seconds}"),
                &format!("sine=frequency={hz}:sample_rate=48000:duration={seconds}"),
            ],
            &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-c:a", "pcm_s16le"],
        )
    };
    let clips = [
        take(&c, "red.mov", "red", 1, 440),
        take(&c, "green.mov", "lime", 1, 660),
        take(&c, "blue.mov", "blue", 2, 550),
    ];
    let run = c.call("begin_run", json!({"label":"part"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":clips}))["asset_ids"].clone();
    let edits = json!([{"type":"addClip","assetId":ids[0]},{"type":"addClip","assetId":ids[1]},
        {"type":"addClip","assetId":ids[2]}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    let style = json!({"fontSize":400.0,"color":"#ffffff","background":"#ffffff"});
    let added = c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"caption","edits":[{"type":"addText","startUs":2_000_000,"text":"WWW","style":style}]}),
    );
    let edits = json!([{"type":"trimClip","clipId":added["created"][0],"startUs":2_000_000,"durationUs":2_000_000}]);
    c.call("apply_edits", json!({"run_id":run,"request_id":"caption-trim","edits":edits}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let before = c.call("get_state", json!({}));
    assert_eq!(before["duration_us"], 4_000_000, "{before}");

    let out = c.dir.join("part.mp4");
    let job = c.call("export_video", json!({"path":out,"resolution":360,"fps":30,"range_us":[1_500_000, 3_000_000]}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["result"]["duration_us"], 1_500_000, "{done}");
    let decoded = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(&out)
        .args(["-vf", "scale=4:4", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    // The colour of the top-left corner and whether the middle shows the white box.
    let frames: Vec<(&str, bool)> = decoded
        .stdout
        .chunks(48)
        .map(|f| {
            let colour = match [f[0] > 150, f[1] > 150, f[2] > 150] {
                [true, false, false] => "red",
                [false, true, false] => "green",
                [false, false, true] => "blue",
                _ => "other",
            };
            (colour, f[5 * 3..5 * 3 + 3].iter().all(|&v| v > 100))
        })
        .collect();
    let mut want = vec![("green", false); 15];
    want.extend(vec![("blue", true); 30]);
    assert_eq!(frames, want);
    let check = &done["result"]["check"];
    let looks: Vec<i64> = check["frame_time_us"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|page| page.as_array().unwrap())
        .map(|t| t.as_i64().unwrap())
        .collect();
    assert!(
        looks.contains(&466_667) && looks.contains(&500_000),
        "the frames around the cut at 0.5 s of the file: {check}"
    );
    assert!(looks.iter().all(|t| (0..1_500_000).contains(t)), "{check}");
    for finding in check["findings"].as_array().unwrap() {
        assert!(
            finding["start_us"].as_i64().unwrap() >= 0 && finding["end_us"].as_i64().unwrap() <= 1_500_000,
            "{check}"
        );
    }
    c.call("inspect_frames", json!({"export_job_id":job["job_id"],"times_us":[0, 1_466_667]}));

    let after = c.call("get_state", json!({}));
    assert_eq!((&after["revision"], &after["tracks"]), (&before["revision"], &before["tracks"]));
    for args in [
        json!({"range_us":[3_000_000, 5_000_000]}),
        json!({"range_us":[1_000_000, 1_000_000]}),
        json!({"range_us":[0, 1_000_000],"leave_out_us":[[2_000_000, 3_000_000]]}),
        json!({"range_us":[0, 1_000_000],"chapters":true}),
    ] {
        let mut args = args;
        args["path"] = json!(c.dir.join("refused.mp4"));
        (args["resolution"], args["fps"]) = (json!(360), json!(30));
        let error = c.error("export_video", args.clone());
        assert!(error.contains("INVALID_ARGUMENTS"), "{args}: {error}");
    }
    c.finish();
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

    // A job prepares the song's sound, then the plan answers.
    until_heard(&mut c, "cut_to_beats", json!({"dry_run":true}), "song.wav");
    let job = c.call("analyze", json!({"kind":"beats","asset_id":ids[2]}));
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
    // Without what every clip starts with, the unfiltered state holds a cut on every beat too.
    let whole = c.call("get_state", json!({}));
    assert_eq!(whole["tracks"][0]["clips"].as_array().unwrap().len(), expected.len());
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

/// The built-in song under eleven 12 s phone takes, cut with the default rhythm: Dancing builds for 18 s before its
/// beat comes in, longer than any take, and comes in loud at once, then fades out from 127 s. The intro changes on
/// bar lines with a warning instead of failing, the beat coming in is no drop to cut every beat from, so the rest
/// changes every bar, and the video ends where the fade starts.
#[test]
fn cut_to_beats_fits_short_takes_to_the_built_in_song_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let take = |c: &Client, name: &str, colour: &str| {
        ffmpeg_media(
            c,
            name,
            &[&format!("color={colour}:s=180x320:r=30:d=12")],
            &["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"],
        )
    };
    let (red, blue) = (take(&c, "red.mov", "red"), take(&c, "blue.mov", "blue"));
    let run = c.call("begin_run", json!({"label":"place"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[red, blue]}))["asset_ids"].clone();
    let edits: Vec<Value> = (0..11).map(|i| json!({"type":"addClip","assetId":ids[i % 2]})).collect();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":edits}));
    let song = c.call("add_sound", json!({"run_id":run,"id":"nuzky:dancing","at_us":0}))["asset_id"].clone();
    c.call("end_run", json!({"run_id":run,"action":"keep"}));

    let job = c.call("analyze", json!({"kind":"beats","asset_id":song}));
    let found = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    let beats = &found["result"]["analysis"];
    let beats_us: Vec<i64> = serde_json::from_value(beats["beats_us"].clone()).unwrap();
    let steady = beats_us.iter().position(|&b| json!(b) == beats["steady_from_us"]).unwrap();
    let down = beats["first_downbeat"].as_u64().unwrap() as usize;
    assert_eq!(beats["drops"][0]["beat"], json!(steady), "{beats}");
    let fade = beats["sections"].as_array().unwrap().last().unwrap()["at_us"].as_i64().unwrap();

    let planned = c.call("cut_to_beats", json!({"dry_run":true}));
    let cuts: Vec<i64> = serde_json::from_value(planned["cut_us"].clone()).unwrap();
    let end = planned["end_us"].as_i64().unwrap();
    // Measured on the decoded file: -18 dBFS in the bar before 127.03 s, -36 in the bar from it.
    assert!((fade - 127_030_000).abs() < 300_000, "{beats}");
    assert!(end <= fade && fade - end < 1_000_000 / 30, "end {end}, fade {fade}");
    let frame_time = |t: i64| (frame_at_30(t) as f64 * 1e6 / 30.0).round() as i64;
    let bar_lines: Vec<i64> = beats_us.iter().skip(down).step_by(4).map(|&b| frame_time(b)).collect();
    let steady_at = frame_time(beats_us[steady]);
    let (intro, rest): (Vec<i64>, Vec<i64>) = cuts.iter().partition(|&&t| t < steady_at);
    let every_bar: Vec<i64> = bar_lines.iter().copied().filter(|&t| t >= steady_at && t < end).collect();
    assert_eq!(rest, every_bar, "{planned}");
    assert!(intro.len() > 1 && intro[1..].iter().all(|t| bar_lines.contains(t)), "{planned}");
    let bounds: Vec<i64> = intro.iter().copied().chain([steady_at]).collect();
    let pieces: Vec<i64> = bounds.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(pieces.iter().all(|&p| p <= 12_000_000), "{pieces:?}");
    let warnings = planned["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|w| w.as_str().unwrap().contains("the intro")), "{warnings:?}");
    assert_eq!(planned["music"]["trimmed_to_us"], json!(end));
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
        json!([{"plugin": "vhs", "effect": "vhs", "clip_ids": [clip],
            "message": "VHS is not installed on this computer, so the clip is drawn without it."}])
    );
    c.finish();
}

/// An agent picks Nuzky's own effects without any plugin, the newer transitions and a keyframe curve, all of them in
/// the schema it reads; a plugin may not take the id of Nuzky's own effects.
#[test]
fn agents_use_nuzkys_own_effects_more_transitions_and_keyframe_curves_over_stdio() {
    let mut c = Client::start(true, None, Some(None));
    let tools = c.rpc("tools/list", json!({}));
    let apply = tools["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "apply_edits").unwrap();
    let schema = apply["inputSchema"]["properties"]["edits"]["description"].as_str().unwrap();
    for name in
        ["\"easeIn\"", "\"easeOut\"", "\"spin\"", "\"wipeDown\"", "\"zoomOut\"", "\"crossZoom\"", "\"whipRight\""]
    {
        assert!(schema.contains(name), "apply_edits names {name}");
    }
    let image = c.dir.join("still.ppm");
    std::fs::write(&image, b"P6\n2 2\n255\nabcdefghijkl").unwrap();
    let run = c.call("begin_run", json!({"label": "looks"}))["run_id"].clone();
    let asset = c.call("import_media", json!({"run_id": run, "paths": [image]}))["asset_ids"][0].clone();
    let edits = json!([{"type": "addClip", "assetId": asset}, {"type": "addClip", "assetId": asset}]);
    c.call("apply_edits", json!({"run_id": run, "request_id": "place", "edits": edits}));
    let clips = c.call("get_state", json!({}))["tracks"][0]["clips"].clone();
    let (first, second) = (clips[0]["id"].clone(), clips[1]["id"].clone());
    let glitch =
        json!({"plugin": "nuzky", "effect": "glitch", "name": "Glitch", "version": "1", "params": {"amount": 0.8}});
    let still = json!({"x": 0, "y": 0, "scale": 1, "rotation": 0, "opacity": 1});
    let keyframes = json!([
        {"tUs": 0, "transform": still, "ease": "easeOut"},
        {"tUs": 1_000_000, "transform": {"x": 0.2, "y": 0, "scale": 1.3, "rotation": 0, "opacity": 1}, "ease": "linear"}
    ]);
    c.call(
        "apply_edits",
        json!({"run_id": run, "request_id": "looks", "edits": [
            {"type": "setEffects", "clipId": first, "effects": [glitch]},
            {"type": "setTransition", "clipId": second, "transition": {"kind": "spin", "durationUs": 400_000}},
            {"type": "setKeyframes", "clipId": first, "keyframes": keyframes}]}),
    );
    let bounce = json!([{"tUs": 0, "transform": still, "ease": "bounce"}]);
    let error = c.error(
        "apply_edits",
        json!({"run_id": run, "request_id": "bounce", "edits": [{"type": "setKeyframes", "clipId": first, "keyframes": bounce}]}),
    );
    assert!(error.contains("bounce"), "{error}");
    c.call("end_run", json!({"run_id": run, "action": "keep"}));
    let state = c.call("get_state", json!({}));
    let clips = &state["tracks"][0]["clips"];
    assert_eq!(clips[0]["effects"], json!([glitch]));
    assert_eq!(clips[0]["keyframes"][0]["ease"], "easeOut");
    assert_eq!(clips[1]["transitionIn"], json!({"kind": "spin", "durationUs": 400_000}));
    assert!(state.get("effect_issues").is_none(), "Nuzky's own effects need no plugin: {state}");

    let manifest = json!({"nuzkyPlugin": 2, "id": "nuzky", "name": "Mine", "description": "Takes Nuzky's id",
        "version": "1.0.0", "effects": [{"id": "glitch", "name": "Glitch"}]});
    let effect = "fn effect(p: Pixel) -> vec4<f32> {\n    return p.color;\n}\n";
    let error = plugin_error(c.error("save_plugin", json!({"manifest": manifest, "effects": {"glitch": effect}})));
    assert!(error.starts_with("PLUGIN_BROKEN: plugin.json: id nuzky is Nuzky's own effects"), "{error}");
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
    assert_eq!(rows[0]["location"], json!({"latitude": 50.0755, "longitude": 14.4378, "altitude_m": 250.0}));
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
    until_heard(&mut c, "quiet_point", json!({"time_us": 1_150_000}), "");
    let quiet = c.call("quiet_point", json!({"time_us": 1_150_000}));
    let at = quiet["quiet_us"].as_i64().unwrap();
    assert!((1_000_000..1_400_000).contains(&at) && quiet["pause"] == true, "{quiet}");
    assert_eq!(at * 30 % 1_000_000 / 30, 0, "not on a frame: {quiet}");
    let voice = c.call("quiet_point", json!({"time_us": 2_200_000, "within_us": 100_000}));
    assert_eq!(voice["pause"], false, "{voice}");
    let both = c.call("quiet_point", json!({"times_us": [1_150_000, 2_200_000], "within_us": 100_000}));
    let alone = c.call("quiet_point", json!({"time_us": 1_150_000, "within_us": 100_000}));
    let answer = |mut one: Value| {
        one.as_object_mut().unwrap().retain(|key, _| key != "revision" && key != "session_epoch");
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
        audio.iter().partition(|clip| clip["content"]["duckDb"].as_f64().unwrap_or(0.0) >= 12.0);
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
    assert_eq!((&loud["music"]["under_db"], &loud["music"]["duck_db"]), (&json!(-10.0), &json!(0.0)), "{loud}");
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

#[test]
#[ignore = "Requires the scene model from scripts/fixtures.sh; run with scripts/isolated.sh"]
fn agents_describe_the_sample_and_follow_its_dog_over_stdio() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let sample = dunce::canonicalize(root.join("assets/sample/spotlight-effect.mp4")).unwrap();
    let mut c = Client::new(true);
    let run = c.call("begin_run", json!({"label":"sample"}))["run_id"].clone();
    let id = c.call("import_media", json!({"run_id":run,"paths":[sample]}))["asset_ids"][0].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"place","edits":[{"type":"addClip","assetId":id}]}));
    let clip = c.call("get_state", json!({}))["tracks"][0]["clips"][0]["id"].clone();
    // 8 s of it from 10 s into the file, at the start of the timeline.
    c.call(
        "apply_edits",
        json!({"run_id":run,"request_id":"trim","edits":[
            {"type":"trimClip","clipId":clip,"startUs":0,"durationUs":8_000_000,"sourceInUs":10_000_000}]}),
    );
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let done = |c: &mut Client, answer: Value| -> Value {
        if answer.get("job_id").is_some() && answer.get("status").is_some() {
            let finished = wait_job(c, &answer, Duration::from_secs(180), |_| false);
            assert_eq!(finished["status"], "done", "{finished}");
            finished["result"].clone()
        } else {
            answer
        }
    };
    let answer = c.call("describe_clip", json!({"clip_id": clip, "max_shots": 2}));
    let described = done(&mut c, answer);
    let shots = described["shots"].as_array().unwrap();
    assert!(!shots.is_empty() && shots.len() <= 2, "{described}");
    let text = shots[0]["description"].as_str().unwrap().to_lowercase();
    assert!(text.contains("dog") && text.contains("woman"), "{described}");
    assert_eq!(shots[0]["start_us"], 10_000_000, "{described}");
    assert_eq!(shots[0]["timeline_us"], 0, "{described}");

    let answer = c.call("track_object", json!({"clip_id": clip, "words": "dog", "every_us": 2_000_000}));
    let tracked = done(&mut c, answer);
    let track = tracked["track"].as_array().unwrap();
    assert_eq!(track.len(), 4, "{tracked}");
    assert_eq!(tracked["found"], 1.0, "{tracked}");
    for (i, look) in track.iter().enumerate() {
        assert_eq!(look["t_us"], 11_000_000 + 2_000_000 * i as i64, "{tracked}");
        assert_eq!(look["timeline_us"], 1_000_000 + 2_000_000 * i as i64, "{tracked}");
        let b: Vec<f64> = look["box"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let (x, y) = (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0);
        assert!((0.35..0.65).contains(&x) && (0.6..0.95).contains(&y), "{look}");
    }
    let answer = c.call("track_object", json!({"clip_id": clip, "words": "elephant", "every_us": 4_000_000}));
    let absent = done(&mut c, answer);
    assert_eq!(absent["found"], 0.0, "{absent}");
    c.finish();
}

/// An agent asked to keep a phone's HDR: clip_metadata says which footage is HDR, export_video hdr: true refuses a
/// video without it and writes 10-bit HEVC in HLG once the HDR clip is on the timeline.
#[test]
fn agents_export_hdr_only_for_hdr_footage_over_stdio() {
    let encoders = Command::new("ffmpeg").args(["-hide_banner", "-encoders"]).output().unwrap();
    if !String::from_utf8_lossy(&encoders.stdout).contains("libx265") {
        eprintln!("SKIP: ffmpeg without libx265");
        return;
    }
    let mut c = Client::new(true);
    let sdr =
        ffmpeg_media(&c, "screen.mp4", &["testsrc2=s=180x320:r=30:d=1"], &["-c:v", "libx264", "-preset", "ultrafast"]);
    let x265 = "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc";
    let hlg = ffmpeg_media(
        &c,
        "IMG_0007.MOV",
        &["testsrc2=s=180x320:r=30:d=1"],
        &["-vf", "format=yuv420p10le", "-c:v", "libx265", "-x265-params", x265, "-tag:v", "hvc1"],
    );
    let run = c.call("begin_run", json!({"label":"hdr"}))["run_id"].clone();
    let ids = c.call("import_media", json!({"run_id":run,"paths":[sdr, hlg]}))["asset_ids"].clone();
    c.call("apply_edits", json!({"run_id":run,"request_id":"sdr","edits":[{"type":"addClip","assetId":ids[0]}]}));
    let meta = c.call("clip_metadata", json!({}));
    assert_eq!((&meta["assets"][0]["hdr"], &meta["assets"][1]["hdr"]), (&json!(false), &json!(true)), "{meta}");

    let out = c.dir.join("hdr.mp4");
    let error: Value =
        serde_json::from_str(&c.error("export_video", json!({"path":out,"resolution":320,"fps":30,"hdr":true})))
            .unwrap();
    assert_eq!(error["error"], "HDR_UNAVAILABLE: No clip in this video was filmed in HDR. Export in SDR.");
    assert!(!out.exists());

    c.call("apply_edits", json!({"run_id":run,"request_id":"hlg","edits":[{"type":"addClip","assetId":ids[1]}]}));
    c.call("end_run", json!({"run_id":run,"action":"keep"}));
    let job = c.call("export_video", json!({"path":out,"resolution":320,"fps":30,"hdr":true}));
    let done = wait_job(&mut c, &job, Duration::from_secs(120), |_| false);
    assert_eq!((&done["status"], &done["result"]["hdr"]), (&json!("done"), &json!(true)), "{done}");
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v",
            "-show_entries",
            "stream=codec_name,color_transfer",
            "-of",
            "csv=p=0",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "hevc,arib-std-b67");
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
    assert_eq!(retakes["groups"][0]["sentences"][0]["complete"], false);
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
    assert_eq!((&group["takes"][1]["words"], group["takes"][1]["cut_ids"].as_array().unwrap().len()), (&json!([]), 1));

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
