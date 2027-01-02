use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::*;

/// A stand-in for ElevenLabs: answers each request with what `reply` says for its first line, and keeps what came.
fn server(reply: impl Fn(&str, &str) -> (u16, Vec<u8>) + Send + 'static) -> (ElevenLabs, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (log, home) = (seen.clone(), api.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut bytes, mut buffer) = (Vec::new(), [0; 4096]);
            loop {
                let n = stream.read(&mut buffer).unwrap_or(0);
                bytes.extend(&buffer[..n]);
                let text = String::from_utf8_lossy(&bytes).to_lowercase();
                let length = text.split("content-length: ").nth(1).and_then(|l| l.lines().next()?.trim().parse().ok());
                let whole = text.find("\r\n\r\n").is_some_and(|end| bytes.len() >= end + 4 + length.unwrap_or(0));
                if n == 0 || whole {
                    break;
                }
            }
            let request = String::from_utf8_lossy(&bytes).into_owned();
            let (status, body) = reply(request.lines().next().unwrap_or_default(), &home);
            log.lock().unwrap().push(request);
            let head = format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&body)).ok();
        }
    });
    let dir = std::env::temp_dir().join(format!("nuzky-elevenlabs-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    (ElevenLabs::with(api, &dir, Vault::File(dir.join("key"))), seen)
}

const GOOD: &str = "sk_0123456789abcdef4f2a";

fn refusal(code: &str) -> Vec<u8> {
    json!({"detail": {"code": code, "message": "No."}}).to_string().into_bytes()
}

#[test]
fn a_key_is_kept_only_once_elevenlabs_knows_it() {
    let (unknown, _) = server(|_, _| (400, refusal("invalid_api_key")));
    let error = unknown.connect(GOOD).unwrap_err().to_string();
    assert!(error.starts_with("ELEVENLABS_KEY"), "{error}");
    assert!(!unknown.connected().unwrap());

    let (restricted, _) = server(|_, _| (403, refusal("insufficient_permissions")));
    assert_eq!(restricted.connect(GOOD).unwrap(), account(GOOD, None));
    assert!(restricted.connected().unwrap());
    restricted.disconnect().unwrap();
    assert_eq!(restricted.account().unwrap(), None);

    let (down, _) = server(|_, _| (503, Vec::new()));
    let (kept, asked) = down.connect_unless_unknown(GOOD).unwrap();
    assert!(kept == account(GOOD, None) && asked.is_err() && down.connected().unwrap(), "an outage loses the key");
    assert!(unknown.connect_unless_unknown(GOOD).is_err() && !unknown.connected().unwrap());
}

#[test]
fn a_dub_is_told_before_the_wait_and_its_files_are_fetched_without_the_key() {
    let (labs, seen) = server(|line, home| {
        let body = match line.split(' ').take(2).collect::<Vec<_>>()[..] {
            ["GET", "/v1/user/subscription"] => json!({"tier": "creator", "character_count": 1, "character_limit": 9}),
            ["POST", "/v1/dubbing/project"] => json!({"project_id": "p1", "status": "queued"}),
            ["GET", "/v1/dubbing/project/p1"] => json!({"project_id": "p1", "status": "ready", "language_ids": ["l1"]}),
            ["GET", "/v1/dubbing/project/p1/language/l1"] => json!({"status": "completed",
                "warnings": [{"type": "voices_not_permitted", "speaker_ids": ["s1"], "message": "No."}],
                "outputs": {"lossless_audio": format!("{home}/files/a"), "subtitles": format!("{home}/files/b")}}),
            _ => return (200, b"file".to_vec()),
        };
        (200, body.to_string().into_bytes())
    });
    labs.connect(GOOD).unwrap();
    let sound = std::env::temp_dir().join(format!("nuzky-dub-{}.flac", uuid::Uuid::new_v4()));
    std::fs::write(&sound, vec![7; 100_000]).unwrap();
    let into = sound.with_extension("dub.flac");
    let mut steps = Vec::new();
    let dub = Dub { sound: &sound, from: Some("cs"), to: "en", same_voice: true };
    let done = labs.dub(&dub, &into, &AtomicBool::new(false), &mut |step| steps.push(step)).unwrap();
    assert_eq!((std::fs::read(&done.sound).unwrap(), done.subtitles.as_deref()), (b"file".to_vec(), Some("file")));
    assert!(done.replaced, "nobody is told that somebody else speaks");
    assert!(steps.contains(&DubStep::Sent("p1".into())), "{steps:?}");
    let seen = seen.lock().unwrap();
    assert!(seen.iter().any(|r| r.contains("name=\"target_language\"\r\n\r\nen\r\n")));
    for request in seen.iter() {
        assert_eq!(request.contains(GOOD), !request.contains("/files/"), "{}", request.lines().next().unwrap());
    }
    [sound, into].iter().for_each(|file| std::fs::remove_file(file).unwrap());
}

#[test]
fn a_long_text_is_read_in_parts_with_every_word_in_its_time() {
    let part = json!({"audio_base64": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, vec![1u8; 48_000]),
        "alignment": {"characters": ["A", "h", "o", "j", " ", "!"],
            "character_start_times_seconds": [0.0, 0.1, 0.2, 0.3, 0.4, 0.5],
            "character_end_times_seconds": [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]}});
    let (labs, seen) = server(move |line, _| {
        let models = json!([{"model_id": "eleven_v3", "can_do_text_to_speech": true, "maximum_text_length_per_request": 500,
            "languages": [{"language_id": "cs", "name": "Czech"}, {"language_id": "pt-br", "name": "Portuguese"}]},
            {"model_id": "eleven_multilingual_v2", "can_do_text_to_speech": true, "maximum_text_length_per_request": 500,
            "languages": [{"language_id": "ar", "name": "Arabic"}, {"language_id": "pt", "name": "Portuguese"}]},
            {"model_id": "eleven_v4", "can_do_text_to_speech": true, "requires_alpha_access": true,
            "maximum_text_length_per_request": 500, "languages": [{"language_id": "ga", "name": "Irish"}]}]);
        let account = json!({"tier": "free", "character_count": 0, "character_limit": 9});
        let body: &Value = match line {
            line if line.contains("/v1/models") => &models,
            line if line.contains("/v1/user") => &account,
            _ => &part,
        };
        (200, body.to_string().into_bytes())
    });
    labs.connect(GOOD).unwrap();
    let languages = labs.languages().unwrap();
    let languages: Vec<(&str, &str)> = languages.iter().map(|(code, name)| (&**code, &**name)).collect();
    assert_eq!(languages, [("ar", "Arabic"), ("cs", "Czech"), ("pt", "Portuguese")]);
    let text = "Tohle je jedna věta. ".repeat(40);
    let folder = std::env::temp_dir().join(format!("nuzky-parts-{}", uuid::Uuid::new_v4()));
    let speak = |kept: &mut Parts| labs.speak("abc", &text, "cs", kept, &AtomicBool::new(false), &mut |_| {}).unwrap();
    speak(&mut Parts::new(&folder));
    let mut kept = Parts::new(&folder);
    let spoken = speak(&mut kept);
    let paid = seen.lock().unwrap().iter().filter(|request| request.starts_with("POST")).count();
    assert_eq!(paid, 2, "a part that was read is paid for again");
    kept.clear();
    std::fs::remove_dir(&folder).unwrap();
    assert_eq!(spoken.samples.len(), 48_000);
    let starts: Vec<i64> = spoken.words.iter().map(|w| w.start_us).collect();
    assert_eq!(starts, [0, 500_000, 1_000_000, 1_500_000]);
    let said = "昨日は公園で、大きな犬に会いました。とても楽しかった！";
    let at = |i: usize| i as f64 / 10.0;
    let letters: Vec<String> = said.chars().map(String::from).collect();
    let times = json!({"characters": letters, "character_start_times_seconds": (0..letters.len()).map(at).collect::<Vec<_>>(),
        "character_end_times_seconds": (1..=letters.len()).map(at).collect::<Vec<_>>()});
    let words = speech::words(&serde_json::from_value(times).unwrap(), 0);
    let said_at: Vec<(&str, i64)> = words.iter().map(|w| (&*w.text, w.start_us)).collect();
    let parts = [
        ("昨日は公園で、", 0),
        ("大きな犬に", 700_000),
        ("会いました。", 1_200_000),
        ("とても楽しかった！", 1_800_000),
    ];
    assert_eq!(said_at, parts);
    assert_eq!(speech::split(said, 20), ["昨日は公園で、大きな犬に会いました。", "とても楽しかった！"]);
    assert!(speech::split(&text, 500).iter().all(|part| part.ends_with('.') && part.chars().count() <= 500));
}
