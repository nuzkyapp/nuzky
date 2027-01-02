//! The sound library: sound effects and songs built into Nuzky, and music and sounds found online through
//! Openverse, or Freesound with the user's own key. Only CC0 and CC BY ever show, the licences that
//! allow monetized videos. Searching sends the search text; previewing or adding a sound downloads
//! that one file. Nothing from the project leaves the computer. Music from a YouTube link comes through
//! the user's own yt-dlp (`crate::youtube`), and the user answers for its rights. A sound nobody has yet is made by
//! AI from the user's words: on a computer by ChatGPT (`nuzky_agent::make_sound`), on the phone by a model of OpenRouter,
//! on both by ElevenLabs (`nuzky_elevenlabs`). The user's own sound files are copied in and never leave the device.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use nuzky_engine::edit::new_id;
use nuzky_engine::model::{Asset, AssetKind, Credit, License};
use nuzky_session::jobs::check_cancel;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::team_library::{self, Item};

const OPENVERSE: &str = "https://api.openverse.org/v1/";
const FREESOUND: &str = "https://freesound.org/apiv2/";
/// Wikimedia asks for contact details in the User-Agent.
pub(crate) const AGENT: &str = concat!("Nuzky/", env!("CARGO_PKG_VERSION"), " (https://nuzky.app)");
/// Tests serve both APIs and their files from this host through `NUZKY_OPENVERSE_URL` and
/// `NUZKY_FREESOUND_URL`; nothing else replaces the real services.
const TEST_SERVER: &str = "http://127.0.0.1:";
const PAGE_SIZE: u32 = 20;
const MAX_QUERY_CHARS: usize = 200;
const MAX_JSON_BYTES: u64 = 4 << 20;
/// Longer music than anyone puts under a short video.
const MAX_FILE_BYTES: u64 = 60 << 20;
/// A download that sends nothing for this long has stopped. One that keeps sending goes on for up to MAX_DOWNLOAD:
/// Freesound sends a long song for over a minute.
const STALL: Duration = if cfg!(test) { Duration::from_secs(2) } else { Duration::from_secs(30) };
/// Bounds a whole download, and so how long the thread reading a stalled or stopped one stays blocked.
const MAX_DOWNLOAD: Duration = Duration::from_secs(30 * 60);
/// A stop is noticed this quickly even while the connection is silent.
const POLL: Duration = Duration::from_millis(100);
const CC_BY_VERSIONS: &[&str] = &["1.0", "2.0", "2.5", "3.0", "4.0"];
/// Jamendo sells commercial use of its catalogue apart from the tracks' own licences, so its music stays
/// out until that is settled; nearly all of Openverse's CC0 and CC BY music is from there.
const EXCLUDED_SOURCES: &[&str] = &["jamendo"];

#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "SoundKind"))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Music,
    Effect,
}

/// A sound the library offers.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sound {
    /// `nuzky:whoosh` for a built-in sound, `openverse:<uuid>`, `freesound:<number>`, `youtube:<video id>`,
    /// `openai:<id>`, `openrouter:<id>` or `elevenlabs:<id>` for one made by ChatGPT, a model of OpenRouter or
    /// ElevenLabs, or `own:<id>` for a file the user added.
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub author: String,
    /// 0 when the source does not say.
    pub duration_us: i64,
    /// None for music from a YouTube link and the user's own files, whose rights are the user's to check, and for a
    /// sound AI made.
    pub license: Option<License>,
    pub license_version: String,
    pub license_url: String,
    /// The sound's page at its source, where its licence can be checked; empty for built-in sounds.
    pub url: String,
    /// "Built in", "Jamendo", "Freesound", "Wikimedia Commons"…
    pub provider: String,
    /// The group of a built-in sound, such as "Whoosh".
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub category: Option<String>,
    /// What a built-in song feels like, such as "calm".
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mood: Option<String>,
    /// What gets downloaded, or the built-in file's name.
    #[serde(skip)]
    file: String,
    /// The file's type when its address does not end in it, as Jamendo's do not.
    #[serde(skip)]
    filetype: Option<String>,
}

impl Sound {
    /// What export credits; nothing for music without a licence Nuzky knows.
    pub fn credit(&self) -> Option<Credit> {
        let (source, id) = self.id.split_once(':').unwrap_or(("", &self.id));
        Some(Credit {
            source: source.into(),
            id: id.into(),
            title: self.title.clone(),
            author: self.author.clone(),
            license: self.license?,
            license_version: self.license_version.clone(),
            license_url: self.license_url.clone(),
            url: self.url.clone(),
        })
    }
}

/// One page of online results.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "SoundPage"))]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub sounds: Vec<Sound>,
    pub more: bool,
    /// "Openverse" or "Freesound": the service the results come from, which the library names.
    pub service: &'static str,
}

// ---------- Built in ----------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Packed {
    id: String,
    file: String,
    title: String,
    category: String,
    kind: Kind,
    author: String,
    source: String,
    duration_us: i64,
    /// What a song feels like, for choosing it without hearing it.
    mood: Option<String>,
    /// Checked against the embedded file by a test.
    #[cfg_attr(not(test), allow(dead_code))]
    sha256: String,
}

macro_rules! pack {
    ($($file:literal),* $(,)?) => {
        &[$(($file, include_bytes!(concat!("../../../assets/sounds/", $file)) as &[u8])),*]
    };
}

/// Every file of assets/sounds/manifest.json; a test keeps the two lists the same.
const FILES: &[(&str, &[u8])] = pack![
    "whoosh.ogg",
    "swoosh.ogg",
    "swish-short.ogg",
    "swish-tiny.ogg",
    "swish-tiny-2.ogg",
    "riser-retro.ogg",
    "phaser-sweep.ogg",
    "swipe-in.ogg",
    "swipe-out.ogg",
    "glitch.ogg",
    "glitch-2.ogg",
    "bubble-pop.ogg",
    "click.ogg",
    "click-sharp.ogg",
    "tap.ogg",
    "wood-tap.ogg",
    "key-press.ogg",
    "ding.ogg",
    "bell.ogg",
    "bell-long.ogg",
    "notification.ogg",
    "success.ogg",
    "success-chime.ogg",
    "error.ogg",
    "boom.ogg",
    "punch.ogg",
    "soft-hit.ogg",
    "metal-hit.ogg",
    "crunch.ogg",
    "rimshot.ogg",
    "boing.ogg",
    "slime.ogg",
    "power-up.ogg",
    "record-scratch.ogg",
    "sparkle.ogg",
    "laugh.ogg",
    "applause.ogg",
    "camera-shutter.ogg",
    "cash-register.ogg",
    "coins.ogg",
    "typing.ogg",
    "typing-steady.ogg",
    "heartbeat.ogg",
    "scissors-snip.ogg",
    "scissors-snip-2.ogg",
    "scissors-snip-3.ogg",
    "dancing.ogg",
    "into-the-mist.ogg",
    "walking-away.ogg",
    "bouncing.ogg",
    "dangerous-voyage.ogg",
];

fn packed() -> &'static [Packed] {
    static PACKED: std::sync::OnceLock<Vec<Packed>> = std::sync::OnceLock::new();
    PACKED.get_or_init(|| {
        serde_json::from_str(include_str!("../../../assets/sounds/manifest.json")).expect("valid sound manifest")
    })
}

/// The moods there is a built-in song for.
pub fn moods() -> Vec<&'static str> {
    packed().iter().filter_map(|p| p.mood.as_deref()).collect()
}

/// The id of the built-in song that feels like `mood`.
pub fn of_mood(mood: &str) -> Option<String> {
    let song = packed().iter().find(|p| p.mood.as_deref().is_some_and(|m| m.eq_ignore_ascii_case(mood)))?;
    Some(format!("nuzky:{}", song.id))
}

/// The built-in sound effects and songs whose title, group, mood or id contains `query`, all of them for an empty one.
pub fn built_in(query: &str) -> Vec<Sound> {
    let query = query.trim().to_lowercase();
    packed()
        .iter()
        .filter(|p| {
            query.is_empty()
                || [Some(&p.title), Some(&p.category), Some(&p.id), p.mood.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|t| t.to_lowercase().contains(&query))
        })
        .map(|p| Sound {
            id: format!("nuzky:{}", p.id),
            kind: p.kind,
            title: p.title.clone(),
            author: p.author.clone(),
            duration_us: p.duration_us,
            license: Some(License::Cc0),
            license_version: "1.0".into(),
            license_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
            url: p.source.clone(),
            provider: "Built in".into(),
            category: Some(p.category.clone()),
            mood: p.mood.clone(),
            file: p.file.clone(),
            filetype: None,
        })
        .collect()
}

// ---------- Settings ----------

/// Freesound needs the user's own key; it is kept beside the projects, readable only by the user.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub freesound: bool,
    pub freesound_key: String,
    /// The user read once that the rights to music from YouTube links are theirs to check.
    pub youtube_rights: bool,
}

pub(crate) fn data_dir() -> PathBuf {
    nuzky_engine::data_dir().unwrap_or_else(|| std::env::temp_dir().join("nuzky"))
}

fn settings_path() -> PathBuf {
    data_dir().join("sound-library.json")
}

const SETTINGS: &str = "Your sound library settings";

pub fn settings() -> Settings {
    nuzky_session::read_settings(&settings_path(), SETTINGS).unwrap_or_default()
}

/// Why the settings `settings` returns are the default rather than the user's.
pub fn settings_error() -> Option<String> {
    nuzky_session::read_settings::<Settings>(&settings_path(), SETTINGS).err().map(|error| format!("{error:#}"))
}

pub fn save_settings(settings: &Settings) -> Result<()> {
    let key = settings.freesound_key.trim();
    ensure!(
        key.len() <= 128 && key.chars().all(|c| c.is_ascii_alphanumeric()),
        "INVALID_KEY: a Freesound API key is letters and digits only"
    );
    let path = settings_path();
    // Never over a file that cannot be read; one that is not valid is kept aside first.
    nuzky_session::read_settings::<Settings>(&path, SETTINGS)?;
    std::fs::create_dir_all(data_dir())?;
    let tmp = path.with_extension(format!("{}.tmp", new_id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp).context("Saving sound library settings")?;
    let saved = Settings { freesound_key: key.into(), ..*settings };
    std::io::Write::write_all(&mut file, serde_json::to_string(&saved)?.as_bytes())?;
    drop(file);
    std::fs::rename(&tmp, &path).context("Saving sound library settings")
}

/// The key, when the user turned Freesound on and gave one.
fn freesound_key() -> Option<String> {
    let settings = settings();
    (settings.freesound && !settings.freesound_key.is_empty()).then_some(settings.freesound_key)
}

// ---------- Network ----------

fn test_base(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|url| url.starts_with(TEST_SERVER))
}

fn testing() -> bool {
    test_base("NUZKY_OPENVERSE_URL").is_some() || test_base("NUZKY_FREESOUND_URL").is_some()
}

/// Only web addresses are fetched, and plain http only from the local test server.
fn fetchable(url: &str) -> bool {
    (url.starts_with("https://") || (testing() && url.starts_with(TEST_SERVER))) && !url.contains(char::is_whitespace)
}

fn agent(body_timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(!testing())
        .max_redirects(5)
        .user_agent(AGENT)
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(body_timeout))
        .build()
        .into()
}

/// The coded, plain error the library shows for a failed request to `service`.
pub(crate) fn request_error(service: &str, error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::StatusCode(429) => {
            anyhow!("RATE_LIMITED: {service} gets too many searches from this network. Try again in a minute.")
        }
        ureq::Error::StatusCode(401) => anyhow!("KEY_REJECTED: {service} did not accept your API key."),
        ureq::Error::StatusCode(403) => anyhow!("SOURCE_REFUSED: {service} refused the request. Try again later."),
        ureq::Error::StatusCode(404) => anyhow!("SOUND_UNAVAILABLE: {service} no longer has this sound."),
        ureq::Error::StatusCode(code) => anyhow!("SOURCE_FAILED: {service} answered with an error ({code})."),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed | ureq::Error::Io(_) | ureq::Error::Timeout(_) => {
            anyhow!("OFFLINE: Can't reach {service}. Check your internet connection.")
        }
        error => anyhow!("SOURCE_FAILED: {service}: {error}"),
    }
}

fn get_json<T: serde::de::DeserializeOwned>(service: &str, url: &str, key: Option<&str>) -> Result<T> {
    let mut call = agent(Duration::from_secs(20)).get(url);
    if let Some(key) = key {
        call = call.header("Authorization", format!("Token {key}"));
    }
    let mut response = call.call().map_err(|e| request_error(service, e))?;
    let mut text = String::new();
    response
        .body_mut()
        .with_config()
        .limit(MAX_JSON_BYTES)
        .reader()
        .take(MAX_JSON_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| anyhow!("OFFLINE: Can't reach {service}. Check your internet connection. ({e})"))?;
    serde_json::from_str(&text).with_context(|| format!("SOURCE_FAILED: {service} sent something unexpected"))
}

fn query(pairs: &[(&str, String)]) -> String {
    let encode = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    pairs.iter().map(|(k, v)| format!("{k}={}", encode(v))).collect::<Vec<_>>().join("&")
}

/// Text from a catalogue as one short line, within what a project may hold.
fn line(text: Option<&str>, max: usize) -> String {
    let text: String = text.unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// The licence of a Creative Commons deed URL, when it is CC0 1.0 or a known CC BY.
fn license_of(url: &str) -> Option<(License, String, String)> {
    let path =
        url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?.strip_prefix("creativecommons.org/")?;
    let path = path.trim_end_matches('/');
    if path == "publicdomain/zero/1.0" {
        return Some((License::Cc0, "1.0".into(), "https://creativecommons.org/publicdomain/zero/1.0/".into()));
    }
    // Ported CC BY licences end in a country, such as licenses/by/3.0/us; keep the exact deed.
    let rest = path.strip_prefix("licenses/by/")?;
    let version = rest.split('/').next()?;
    (CC_BY_VERSIONS.contains(&version)
        && rest.split('/').count() <= 2
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '/'))
    .then(|| (License::CcBy, version.into(), format!("https://creativecommons.org/{path}/")))
}

/// Results that came from a search, so preview and add need no second request.
static SEEN: Mutex<Option<HashMap<String, Sound>>> = Mutex::new(None);

fn remember(sounds: &[Sound]) {
    let mut seen = SEEN.lock().unwrap();
    let seen = seen.get_or_insert_with(HashMap::new);
    if seen.len() > 2000 {
        seen.clear();
    }
    for sound in sounds {
        seen.insert(sound.id.clone(), sound.clone());
    }
}

// ---------- Openverse ----------

#[derive(Deserialize)]
struct OpenverseAudio {
    id: String,
    title: Option<String>,
    creator: Option<String>,
    license: String,
    license_version: Option<String>,
    license_url: Option<String>,
    foreign_landing_url: Option<String>,
    url: Option<String>,
    /// Milliseconds.
    duration: Option<i64>,
    source: Option<String>,
    filetype: Option<String>,
}

#[derive(Deserialize)]
struct OpenversePage {
    results: Vec<OpenverseAudio>,
    page_count: u32,
}

fn openverse_base() -> String {
    test_base("NUZKY_OPENVERSE_URL").unwrap_or_else(|| OPENVERSE.into())
}

fn provider_name(source: &str) -> String {
    match source {
        "jamendo" => "Jamendo".into(),
        "freesound" => "Freesound".into(),
        "wikimedia_audio" => "Wikimedia Commons".into(),
        other => line(Some(other), 40),
    }
}

/// A result the library may show: CC0 1.0 or CC BY, the licence's own deed, a web page to check it
/// on and a file to download, and for CC BY an author to credit.
fn from_openverse(audio: OpenverseAudio, kind: Kind) -> Option<Sound> {
    let (license, version, license_url) = license_of(audio.license_url.as_deref()?)?;
    let expected = match license {
        License::Cc0 => "cc0",
        License::CcBy => "by",
    };
    if audio.license != expected
        || audio.license_version.as_deref() != Some(version.as_str())
        || audio.source.as_deref().is_some_and(|source| EXCLUDED_SOURCES.contains(&source))
    {
        return None;
    }
    let (url, file) = (audio.foreign_landing_url?, audio.url?);
    let author = line(audio.creator.as_deref(), 300);
    if !url.starts_with("https://") || !fetchable(&file) || (license == License::CcBy && author.is_empty()) {
        return None;
    }
    let id = audio.id.to_ascii_lowercase();
    if id.len() != 36 || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    Some(Sound {
        id: format!("openverse:{id}"),
        kind,
        title: Some(line(audio.title.as_deref(), 300)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into()),
        author: if author.is_empty() { "Unknown".into() } else { author },
        duration_us: audio.duration.unwrap_or(0).max(0) * 1000,
        license: Some(license),
        license_version: version,
        license_url,
        url: line(Some(&url), 2048),
        provider: provider_name(audio.source.as_deref().unwrap_or("Openverse")),
        category: None,
        mood: None,
        file,
        filetype: audio.filetype,
    })
}

fn openverse(text: &str, kind: Kind, license: Option<License>, page: u32) -> Result<Page> {
    let licenses = match license {
        Some(License::Cc0) => "cc0",
        Some(License::CcBy) => "by",
        None => "cc0,by",
    };
    // Without Jamendo almost nothing is filed as music, so music is found by its words, mostly on Freesound.
    let text = match kind {
        Kind::Music if !text.to_lowercase().contains("music") => format!("{text} music"),
        _ => text.to_owned(),
    };
    let mut pairs = vec![
        ("q", text),
        ("license", licenses.to_owned()),
        ("page", page.to_string()),
        ("page_size", PAGE_SIZE.to_string()),
        ("mature", "false".to_owned()),
        ("filter_dead", "true".to_owned()),
    ];
    // Sound effects come from Freesound, where most have no category. Openverse refuses a source together with
    // excluded sources.
    pairs.push(match kind {
        Kind::Effect => ("source", "freesound".to_owned()),
        Kind::Music => ("excluded_source", EXCLUDED_SOURCES.join(",")),
    });
    let url = format!("{}audio/?{}", openverse_base(), query(&pairs));
    let found: OpenversePage = get_json("Openverse", &url, None)?;
    let sounds: Vec<Sound> = found.results.into_iter().filter_map(|a| from_openverse(a, kind)).collect();
    remember(&sounds);
    Ok(Page { sounds, more: page < found.page_count, service: "Openverse" })
}

fn openverse_sound(id: &str) -> Result<Sound> {
    let audio: OpenverseAudio = get_json("Openverse", &format!("{}audio/{id}/", openverse_base()), None)?;
    from_openverse(audio, Kind::Effect)
        .context("UNLICENSED: the sound library does not offer this sound; it offers only CC0 and CC BY")
}

// ---------- Freesound ----------

#[derive(Deserialize)]
struct FreesoundSound {
    id: u64,
    name: Option<String>,
    username: Option<String>,
    /// Seconds.
    duration: Option<f64>,
    url: Option<String>,
    license: String,
    previews: Option<HashMap<String, String>>,
}

#[derive(Deserialize)]
struct FreesoundPage {
    results: Vec<FreesoundSound>,
    next: Option<String>,
}

fn freesound_base() -> String {
    test_base("NUZKY_FREESOUND_URL").unwrap_or_else(|| FREESOUND.into())
}

const FREESOUND_FIELDS: &str = "id,name,username,duration,url,license,previews";

/// Its previews need no account to download; originals would.
fn from_freesound(sound: FreesoundSound) -> Option<Sound> {
    let (license, license_version, license_url) = license_of(&sound.license)?;
    let url = sound.url.filter(|url| url.starts_with("https://"))?;
    let file = sound.previews?.remove("preview-hq-ogg").filter(|file| fetchable(file))?;
    let author = line(sound.username.as_deref(), 300);
    if author.is_empty() {
        return None;
    }
    Some(Sound {
        id: format!("freesound:{}", sound.id),
        kind: Kind::Effect,
        title: Some(line(sound.name.as_deref(), 300)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into()),
        author,
        duration_us: (sound.duration.unwrap_or(0.0).max(0.0) * 1e6) as i64,
        license: Some(license),
        license_version,
        license_url,
        url: line(Some(&url), 2048),
        provider: "Freesound".into(),
        category: None,
        mood: None,
        file,
        filetype: None,
    })
}

fn freesound(key: &str, text: &str, license: Option<License>, page: u32) -> Result<Page> {
    let filter = match license {
        Some(License::Cc0) => r#"license:"Creative Commons 0""#,
        Some(License::CcBy) => r#"license:"Attribution""#,
        None => r#"license:("Creative Commons 0" OR "Attribution")"#,
    };
    let pairs = [
        ("query", text.to_owned()),
        ("filter", filter.to_owned()),
        ("fields", FREESOUND_FIELDS.to_owned()),
        ("page", page.to_string()),
        ("page_size", PAGE_SIZE.to_string()),
    ];
    let found: FreesoundPage =
        get_json("Freesound", &format!("{}search/?{}", freesound_base(), query(&pairs)), Some(key))?;
    let sounds: Vec<Sound> = found.results.into_iter().filter_map(from_freesound).collect();
    remember(&sounds);
    Ok(Page { sounds, more: found.next.is_some(), service: "Freesound" })
}

/// Checks the kept Freesound key, also while effects are searched elsewhere, with a search for one fixed word.
pub fn check_freesound() -> Result<()> {
    let key = settings().freesound_key;
    ensure!(!key.is_empty(), "KEY_MISSING: There is no Freesound API key.");
    let url = format!("{}search/?query=rain&fields=id&page_size=1", freesound_base());
    get_json::<serde_json::Value>("Freesound", &url, Some(&key)).map(drop)
}

fn freesound_sound(id: &str) -> Result<Sound> {
    let key = freesound_key().context("KEY_MISSING: turn on Freesound and add your API key in the sound library")?;
    let url = format!("{}sounds/{id}/?fields={FREESOUND_FIELDS}", freesound_base());
    from_freesound(get_json("Freesound", &url, Some(&key))?)
        .context("UNLICENSED: the sound library does not offer this sound; it offers only CC0 and CC BY")
}

// ---------- YouTube ----------

const YOUTUBE: &str = "YouTube";

#[derive(Serialize, Deserialize)]
struct Downloaded {
    title: String,
    author: String,
    duration_us: i64,
    file: String,
    /// Music when it is not said, as every song from YouTube is.
    #[serde(default)]
    kind: Option<Kind>,
}

fn details_of(source: &str, id: &str) -> Option<Downloaded> {
    serde_json::from_slice(&std::fs::read(library_dir().join(format!("{source}-{id}.json"))).ok()?).ok()
}

fn saved_youtube(id: &str) -> Option<Sound> {
    if !crate::youtube::valid_id(id) {
        return None;
    }
    let details = details_of("youtube", id)?;
    let sound = Sound {
        id: format!("youtube:{id}"),
        kind: Kind::Music,
        title: line(Some(&details.title), 300),
        author: line(Some(&details.author), 300),
        duration_us: details.duration_us,
        license: None,
        license_version: String::new(),
        license_url: String::new(),
        url: crate::youtube::watch_url(id),
        provider: YOUTUBE.into(),
        category: None,
        mood: None,
        file: crate::youtube::watch_url(id),
        filetype: Path::new(&details.file).extension().and_then(|e| e.to_str()).map(str::to_owned),
    };
    (file_name(&sound) == details.file && library_dir().join(&details.file).is_file()).then_some(sound)
}

/// Whether the song of this YouTube video is in the library.
pub(crate) fn has_song(video_id: &str) -> bool {
    saved_youtube(video_id).is_some()
}

/// Songs added from YouTube in any project, the sounds AI made and the user's own, newest first, without a
/// network lookup.
pub fn downloaded() -> Vec<Sound> {
    let mut found: Vec<_> = std::fs::read_dir(library_dir())
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name();
            let (source, id) = name.to_str()?.strip_suffix(".json")?.split_once('-')?;
            let sound = match source {
                "youtube" => saved_youtube(id)?,
                OWN => saved_own(id)?,
                _ => saved_made(MakerName::of(source)?, id)?,
            };
            Some((entry.metadata().ok()?.modified().ok()?, sound))
        })
        .collect();
    found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    let sounds: Vec<_> = found.into_iter().map(|(_, sound)| sound).collect();
    remember(&sounds);
    sounds
}

/// The video a YouTube or YouTube Music link points at, as a sound to preview and add.
pub fn link(url: &str) -> Result<Sound> {
    youtube_sound(&crate::youtube::video_id(url)?)
}

fn youtube_sound(id: &str) -> Result<Sound> {
    if let Some(sound) = saved_youtube(id) {
        remember(std::slice::from_ref(&sound));
        return Ok(sound);
    }
    let mut video = crate::youtube::video(id, crate::youtube::SOUND, MAX_FILE_BYTES, &AtomicBool::new(false))?;
    crate::videos::keep_info(id, std::mem::take(&mut video.info));
    let author = [&video.artist, &video.channel, &video.uploader].into_iter().find_map(|a| a.as_deref());
    let sound = Sound {
        id: format!("youtube:{id}"),
        kind: Kind::Music,
        title: Some(line(video.title.as_deref(), 300)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into()),
        author: Some(line(author, 300)).filter(|a| !a.is_empty()).unwrap_or_else(|| "Unknown".into()),
        duration_us: (video.duration.unwrap_or(0.0).max(0.0) * 1e6) as i64,
        license: None,
        license_version: String::new(),
        license_url: String::new(),
        url: crate::youtube::watch_url(id),
        provider: YOUTUBE.into(),
        category: None,
        mood: None,
        file: crate::youtube::watch_url(id),
        filetype: video.ext,
    };
    remember(std::slice::from_ref(&sound));
    Ok(sound)
}

/// Remembers that the user read the notice about the rights to music from YouTube links.
pub fn confirm_youtube_rights() -> Result<()> {
    save_settings(&Settings { youtube_rights: true, ..settings() })
}

// ---------- Made by AI ----------

/// Who makes a sound from words.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "SoundMaker"))]
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum MakerName {
    ChatGpt,
    OpenRouter,
    ElevenLabs,
}

impl MakerName {
    const ALL: [Self; 3] = [Self::ChatGpt, Self::OpenRouter, Self::ElevenLabs];

    pub fn name(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::OpenRouter => "OpenRouter",
            Self::ElevenLabs => "ElevenLabs",
        }
    }

    /// The start of its sounds' ids and file names.
    fn source(self) -> &'static str {
        match self {
            Self::ChatGpt => "openai",
            Self::OpenRouter => "openrouter",
            Self::ElevenLabs => "elevenlabs",
        }
    }

    fn of(source: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|maker| maker.source() == source)
    }
}

/// Who makes a sound, with what it takes to ask them.
pub enum Maker {
    /// ChatGPT, on the user's plan through their Codex on a computer.
    ChatGpt,
    /// A model of OpenRouter, on the user's API key on the phone.
    OpenRouter(nuzky_agent::OpenRouter),
    /// ElevenLabs, on the user's account there.
    ElevenLabs,
}

impl Maker {
    pub fn who(&self) -> MakerName {
        match self {
            Self::ChatGpt => MakerName::ChatGpt,
            Self::OpenRouter(_) => MakerName::OpenRouter,
            Self::ElevenLabs => MakerName::ElevenLabs,
        }
    }

    /// How long a sound of the kind it makes in one go.
    fn seconds(&self, kind: Kind) -> std::ops::RangeInclusive<f64> {
        match (self, kind) {
            (Self::OpenRouter(_), Kind::Effect) => 0.5..=nuzky_agent::LONGEST_EFFECT_SECONDS,
            (Self::ChatGpt | Self::OpenRouter(_), _) => 0.5..=180.0,
            (Self::ElevenLabs, Kind::Effect) => nuzky_elevenlabs::EFFECT_SECONDS,
            (Self::ElevenLabs, Kind::Music) => nuzky_elevenlabs::MUSIC_SECONDS,
        }
    }

    /// About what the sound costs in US dollars; None on a plan already paid for.
    fn price(&self, kind: Kind, seconds: f64) -> Option<f64> {
        match self {
            Self::ChatGpt => None,
            Self::OpenRouter(_) => Some(nuzky_agent::sound_dollars(kind == Kind::Music, seconds)),
            Self::ElevenLabs => Some(elevenlabs_price(kind, seconds)),
        }
    }
}

pub fn elevenlabs_price(kind: Kind, seconds: f64) -> f64 {
    let prices = nuzky_elevenlabs::PRICES;
    let minute = if kind == Kind::Music { prices.music_minute } else { prices.effect_minute };
    minute * seconds / 60.0
}

/// Who the user has set up on a computer to make sounds.
pub fn makers_here() -> Vec<Maker> {
    let mut makers = Vec::new();
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    if nuzky_agent::makes_sounds() {
        makers.push(Maker::ChatGpt);
    }
    if crate::elevenlabs::connected() {
        makers.push(Maker::ElevenLabs);
    }
    makers
}

/// An agent asks the user again before something that costs more than this, in US dollars.
const ASK_ABOVE: f64 = 0.25;

/// Has an agent ask the user before it spends more than a few cents of theirs at `who`.
pub(crate) fn ask_before(who: MakerName, dollars: f64, agreed: bool) -> Result<()> {
    ensure!(
        dollars <= ASK_ABOVE || agreed,
        "PRICE_UNCONFIRMED: {} charges the user {} for this. Say so, ask with suggest_options, and only when they agree call again with price_agreed true.",
        who.name(),
        nuzky_elevenlabs::about(dollars)
    );
    Ok(())
}

/// Who of `makers` makes the sound an agent asked for: the one the user chose, else the only one set up. With several, and
/// before a sound that costs more than a few cents, the agent has to ask the user.
pub fn maker_for_agent(
    asked: Option<MakerName>,
    mut makers: Vec<Maker>,
    kind: Kind,
    seconds: f64,
    price_agreed: bool,
) -> Result<Maker> {
    if let Some(asked) = asked {
        makers.retain(|maker| maker.who() == asked);
        ensure!(
            !makers.is_empty(),
            "NO_MAKER: {} is not set up here. The user sets it up in the app: Audio, Make a new sound.",
            asked.name()
        );
    }
    if makers.len() > 1 {
        let named = makers.iter().map(|maker| {
            let costs = maker.price(kind, seconds).map(nuzky_elevenlabs::about);
            format!("{} ({})", maker.who().name(), costs.unwrap_or("uses their plan".into()))
        });
        bail!(
            "WHICH_MAKER: the user has several. Ask with suggest_options who should make sounds in this chat, with what this one costs: {}. Then pass maker, here and for every later sound in this chat, without asking again.",
            named.collect::<Vec<_>>().join(" or ")
        );
    }
    let maker = makers.pop().context(
        "NO_MAKER: nothing makes sounds yet. The user sets one up in the app: Audio, Make a new sound. Until then take a sound from search_sounds.",
    )?;
    ask_before(maker.who(), maker.price(kind, seconds).unwrap_or_default(), price_agreed)?;
    Ok(maker)
}

const MAX_DESCRIPTION_CHARS: usize = 1000;
/// OpenAI keeps the files its tools make on hosts under this one.
const MADE_HOST: &str = ".oaiusercontent.com";

fn made(maker: MakerName, id: &str, title: String, kind: Kind, filetype: &str, file: String) -> Sound {
    Sound {
        id: format!("{}:{id}", maker.source()),
        kind,
        title,
        author: "Made by AI".into(),
        duration_us: 0,
        license: None,
        license_version: String::new(),
        license_url: String::new(),
        url: String::new(),
        provider: maker.name().into(),
        category: None,
        mood: None,
        file,
        filetype: Some(filetype.into()),
    }
}

fn saved_made(maker: MakerName, id: &str) -> Option<Sound> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let details = details_of(maker.source(), id)?;
    let (title, kind) = (line(Some(&details.title), 300), details.kind.unwrap_or(Kind::Effect));
    let filetype = Path::new(&details.file).extension()?.to_str()?;
    let duration_us = details.duration_us;
    let sound = Sound { duration_us, ..made(maker, id, title, kind, filetype, String::new()) };
    (file_name(&sound) == details.file && library_dir().join(&details.file).is_file()).then_some(sound)
}

fn from_openai(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default();
    fetchable(url)
        && (testing()
            || host.ends_with(MADE_HOST) && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')))
}

/// Of ten 3 s effects made on 27 Dec 2026, two of the four asked for in a few words came out silent and none of the six
/// with this after the same words.
const AUDIBLE: &str = "Clearly audible throughout, at a normal recording level.";

/// Whether a 16-bit WAV, as Sound makes them, holds nothing above -60 dBFS. Now and then one comes out silent, while the
/// same description makes a normal sound the next time.
fn silent(wav: &[u8]) -> bool {
    const HEARD: u16 = 33;
    let Some(data) = wav.windows(4).take(4096).position(|chunk| chunk == b"data") else { return false };
    let sixteen_bit = wav.get(34..36) == Some(&[16, 0]);
    let (samples, _) = wav.get(data + 8..).unwrap_or_default().as_chunks::<2>();
    sixteen_bit && samples.iter().all(|s| i16::from_le_bytes(*s).unsigned_abs() < HEARD)
}

/// Has `maker` make the sound `description` asks for and keeps it in the library, as it cost the user some of their plan
/// or credit. The maker gets only the description and the length; Codex sends the user's global AGENTS.md with them, which
/// no setting turns off.
pub fn make(description: &str, kind: Kind, seconds: f64, maker: &Maker, cancel: &AtomicBool) -> Result<Sound> {
    let description = description.trim();
    ensure!(!description.is_empty(), "INVALID_ARGUMENTS: describe the sound to make");
    ensure!(
        description.chars().count() <= MAX_DESCRIPTION_CHARS,
        "INVALID_ARGUMENTS: describe the sound in at most {MAX_DESCRIPTION_CHARS} characters"
    );
    let lengths = maker.seconds(kind);
    ensure!(
        lengths.contains(&seconds),
        "INVALID_ARGUMENTS: {} makes this in one go {} to {} s long",
        maker.who().name(),
        lengths.start(),
        lengths.end()
    );
    let seconds = (seconds * 10.0).round() / 10.0;
    let stopped = || cancel.load(Ordering::Relaxed);
    let (id, title) = (new_id(), line(Some(description), 80));
    let keep = |file: Vec<u8>, filetype: &str| -> Result<(Sound, PathBuf)> {
        let sound = made(maker.who(), &id, title.clone(), kind, filetype, String::new());
        let path = library_dir().join(file_name(&sound));
        publish(&path, |out| Ok(std::io::Write::write_all(out, &file)?))?;
        Ok((sound, path))
    };
    let (mut sound, path) = match maker {
        Maker::ChatGpt => {
            let what = if kind == Kind::Music { "Instrumental music: " } else { "" };
            let asked = format!("{what}{}. {AUDIBLE}", description.trim_end_matches('.'));
            let url = nuzky_agent::make_sound(&asked, seconds, &stopped)?;
            ensure!(from_openai(&url), "SOUND_FAILED: ChatGPT answered with an address Nuzky does not download from");
            let sound = made(MakerName::ChatGpt, &id, title.clone(), kind, "wav", url);
            let path = library_dir().join(file_name(&sound));
            download(&sound, &path, cancel, |_| {})?;
            (sound, path)
        }
        Maker::OpenRouter(account) => {
            let (file, filetype) = account.make_sound(description, kind == Kind::Music, seconds, &stopped)?;
            keep(file, filetype)?
        }
        Maker::ElevenLabs => {
            let labs = crate::elevenlabs::labs();
            let file = match kind {
                Kind::Effect => labs.effect(description, seconds, cancel),
                Kind::Music => labs.music(description, seconds, cancel),
            }?;
            keep(file, "mp3")?
        }
    };
    let kept = nuzky_engine::media::probe(&path, new_id())
        .and_then(|asset| {
            ensure!(asset.kind == AssetKind::Audio, "not a sound");
            sound.duration_us = asset.duration_us;
            Ok(())
        })
        .map_err(|e| anyhow!("SOUND_FAILED: {} sent a file Nuzky can't play ({e:#})", sound.provider))
        .and_then(|()| {
            ensure!(
                !silent(&std::fs::read(&path)?),
                "SOUND_SILENT: {} sent a silent sound. Try again.",
                sound.provider
            );
            Ok(())
        })
        .and_then(|()| save_details(&sound, &path));
    if kept.is_err() {
        std::fs::remove_file(&path).ok();
    }
    kept?;
    sound.file = String::new();
    remember(std::slice::from_ref(&sound));
    Ok(sound)
}

fn save_details(sound: &Sound, path: &Path) -> Result<()> {
    let details = Downloaded {
        title: sound.title.clone(),
        author: sound.author.clone(),
        duration_us: sound.duration_us,
        file: file_name(sound),
        kind: Some(sound.kind),
    };
    publish(&path.with_extension("json"), |file| Ok(serde_json::to_writer(file, &details)?))
}

// ---------- The user's own files ----------

const OWN: &str = "own";
/// An hour of uncompressed stereo fits.
const MAX_OWN_BYTES: u64 = 1 << 30;

/// What adding the user's own files came to.
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "SoundImport"))]
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Import {
    /// The added sounds in the order the files were given, which the library lists them in too.
    pub sounds: Vec<Sound>,
    /// A sentence for each file that is no sound Nuzky can add.
    pub failed: Vec<String>,
}

/// Named by what is in the file, so the same song added twice is one sound.
fn valid_own_id(id: &str) -> bool {
    id.len() == nuzky_engine::speech::OWN_ID_CHARS && id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

fn own(id: &str, title: String, kind: Kind, duration_us: i64, ext: String) -> Sound {
    Sound {
        id: format!("{OWN}:{id}"),
        kind,
        title,
        author: String::new(),
        duration_us,
        license: None,
        license_version: String::new(),
        license_url: String::new(),
        url: String::new(),
        provider: "Your file".into(),
        category: None,
        mood: None,
        file: String::new(),
        filetype: Some(ext),
    }
}

fn extension_of(path: &Path) -> String {
    path.extension().map(|ext| ext.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn saved_own(id: &str) -> Option<Sound> {
    if !valid_own_id(id) {
        return None;
    }
    let details = details_of(OWN, id)?;
    let kind = details.kind.unwrap_or(Kind::Music);
    let title = line(Some(&details.title), 300);
    let sound = own(id, title, kind, details.duration_us, extension_of(Path::new(&details.file)));
    (file_name(&sound) == details.file && library_dir().join(&details.file).is_file()).then_some(sound)
}

/// Copies the user's own sound files into the library as `kind`, so every project offers them and they stay when the
/// originals go. A file that cannot be added is told in `failed` and does not stop the others.
pub fn import(paths: &[PathBuf], kind: Kind, cancel: &AtomicBool) -> Result<Import> {
    let mut done = Import::default();
    for path in paths.iter().rev() {
        let added = import_file(path, kind, cancel);
        check_cancel(cancel)?;
        match added {
            Ok(sound) => {
                done.sounds.retain(|s| s.id != sound.id);
                done.sounds.push(sound);
            }
            Err(why) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                done.failed.push(format!("{name} {why}."));
            }
        }
    }
    done.sounds.reverse();
    done.failed.reverse();
    remember(&done.sounds);
    Ok(done)
}

fn import_file(path: &Path, kind: Kind, cancel: &AtomicBool) -> std::result::Result<Sound, String> {
    let failed = |error: anyhow::Error| format!("could not be added: {}", error.root_cause());
    let unplayable = "is not a sound file Nuzky can play";
    nuzky_session::local_media_path(&path.to_string_lossy()).map_err(failed)?;
    let size = std::fs::metadata(path).map_err(|e| failed(e.into()))?.len();
    if size > MAX_OWN_BYTES {
        return Err("is over 1 GB, too big for a sound".into());
    }
    let asset = nuzky_engine::media::probe(path, new_id()).map_err(|_| unplayable)?;
    if asset.kind == AssetKind::Video {
        return Err("is a video, not a sound".into());
    }
    if asset.kind != AssetKind::Audio || asset.duration_us <= 0 {
        return Err(unplayable.into());
    }
    let title = line(path.file_stem().map(|stem| stem.to_string_lossy()).as_deref(), 300);
    let title = if title.is_empty() { "Untitled".into() } else { title };
    let id = content_id(path, cancel).map_err(failed)?;
    let sound = own(&id, title, kind, asset.duration_us, extension_of(path));
    keep_own(&sound, path, cancel).map_err(failed)?;
    Ok(sound)
}

fn keep_own(sound: &Sound, from: &Path, cancel: &AtomicBool) -> Result<()> {
    let kept = library_dir().join(file_name(sound));
    if !kept.is_file() {
        publish(&kept, |file| copy(from, file, cancel))?;
    }
    save_details(sound, &kept)?;
    std::fs::remove_file(removed_details(&kept)).ok();
    Ok(())
}

fn content_id(path: &Path, cancel: &AtomicBool) -> Result<String> {
    struct Hashing(Sha256);
    impl std::io::Write for Hashing {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut hashing = Hashing(Sha256::new());
    copy(path, &mut hashing, cancel)?;
    let hash: String = hashing.0.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(hash[..nuzky_engine::speech::OWN_ID_CHARS].to_owned())
}

fn copy(from: &Path, to: &mut impl std::io::Write, cancel: &AtomicBool) -> Result<()> {
    let mut from = std::fs::File::open(from)?;
    let mut buffer = vec![0; 1 << 20];
    loop {
        check_cancel(cancel)?;
        match from.read(&mut buffer)? {
            0 => return Ok(()),
            n => to.write_all(&buffer[..n])?,
        }
    }
}

fn removed_details(kept: &Path) -> PathBuf {
    kept.with_extension("removed")
}

/// Takes the user's own sound off the library's list, or with `listed` puts it back. Its file stays, since projects
/// play it from there.
pub fn list_own(id: &str, listed: bool) -> Result<()> {
    let own = id.strip_prefix("own:").filter(|own| valid_own_id(own));
    let own = own.with_context(|| format!("SOUND_UNKNOWN: {id:?} is not a sound the user added"))?;
    let details = library_dir().join(format!("{OWN}-{own}.json"));
    let removed = removed_details(&details);
    let (from, to) = if listed { (&removed, &details) } else { (&details, &removed) };
    if !from.exists() && to.exists() {
        return Ok(());
    }
    std::fs::rename(from, to).context("Changing the sound library")
}

// ---------- What a team shares ----------

/// The team's sound with the id `own` in the first of the account's teams that has it.
fn team_item(own: &str) -> Option<(String, Item)> {
    let teams = team_library::teams().ok()?;
    teams.into_iter().find_map(|team| {
        let items = team_library::items(&team.id, Some(team_library::Kind::Sound)).ok()?;
        let named = |item: &Item| item.sha256.as_deref().and_then(|hash| hash.get(..own.len())) == Some(own);
        items.into_iter().find(named).map(|item| (team.id, item))
    })
}

fn team_credit(item: &Item) -> Option<Credit> {
    serde_json::from_value(item.meta.get("credit")?.clone()).ok()
}

fn team_sound(item: &Item) -> Option<Sound> {
    let meta = |field: &str| item.meta.get(field).and_then(|value| value.as_str());
    let duration_us = item.meta.get("durationUs").and_then(|value| value.as_i64()).unwrap_or(0).max(0);
    let title = line(Some(&item.name), 300);
    if item.kind == team_library::Kind::YoutubeSong {
        let id = meta("videoId").filter(|id| crate::youtube::valid_id(id))?;
        return Some(Sound {
            id: format!("youtube:{id}"),
            author: line(meta("artist"), 300),
            url: crate::youtube::watch_url(id),
            provider: YOUTUBE.into(),
            file: crate::youtube::watch_url(id),
            ..own("", title, Kind::Music, duration_us, String::new())
        });
    }
    let id = item.sha256.as_deref()?.get(..nuzky_engine::speech::OWN_ID_CHARS)?;
    let kind = if meta("role") == Some("effect") { Kind::Effect } else { Kind::Music };
    let mut sound = own(id, title, kind, duration_us, item.extension().unwrap_or_default());
    sound.provider = "Your team".into();
    if let Some(credit) = team_credit(item) {
        sound.author = credit.author;
        sound.license = Some(credit.license);
        sound.license_version = credit.license_version;
        sound.license_url = credit.license_url;
        sound.url = credit.url;
    }
    Some(sound)
}

/// The music and effects a team shares, as the library offers its own: files by an `own:` id and songs from YouTube by a
/// `youtube:` one, which `asset` turns into media of a project.
pub fn of_team(team: &str) -> Result<Vec<Sound>> {
    let mut items = team_library::items(team, None)?;
    items.retain(|item| matches!(item.kind, team_library::Kind::Sound | team_library::Kind::YoutubeSong));
    Ok(items.iter().filter_map(team_sound).collect())
}

// ---------- Search and download ----------

/// One page of online results. Sound effects come from Freesound when the user turned it on with a key,
/// otherwise everything comes from Openverse.
pub fn search(text: &str, kind: Kind, license: Option<License>, page: u32) -> Result<Page> {
    let text = text.trim();
    ensure!(!text.is_empty(), "INVALID_ARGUMENTS: type what to search for");
    ensure!(text.chars().count() <= MAX_QUERY_CHARS, "INVALID_ARGUMENTS: the search text is too long");
    ensure!((1..=12).contains(&page), "INVALID_ARGUMENTS: page is 1 to 12");
    match (kind, freesound_key()) {
        (Kind::Effect, Some(key)) => freesound(&key, text, license, page),
        _ => openverse(text, kind, license, page),
    }
}

/// The sound behind an id from `search` or `built_in`, checked again at its source when it was not
/// found in this session.
pub fn sound(id: &str) -> Result<Sound> {
    if let Some(sound) = SEEN.lock().unwrap().as_ref().and_then(|seen| seen.get(id)) {
        return Ok(sound.clone());
    }
    let unknown = || anyhow!("SOUND_UNKNOWN: {id:?} is not a sound id from search_sounds");
    let (source, name) = id.split_once(':').ok_or_else(unknown)?;
    match (source, name) {
        ("nuzky", name) => built_in("").into_iter().find(|s| s.id == id && !name.is_empty()).ok_or_else(unknown),
        ("openverse", uuid) if uuid.len() == 36 && uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') => {
            openverse_sound(uuid)
        }
        ("freesound", number)
            if !number.is_empty() && number.len() < 20 && number.chars().all(|c| c.is_ascii_digit()) =>
        {
            freesound_sound(number)
        }
        ("youtube", video) => youtube_sound(video),
        (OWN, own) if valid_own_id(own) => {
            saved_own(own).or_else(|| team_sound(&team_item(own)?.1)).ok_or_else(unknown)
        }
        (source, made) => MakerName::of(source).and_then(|maker| saved_made(maker, made)).ok_or_else(unknown),
    }
}

/// Where downloaded and built-in sounds live once a project uses them: not a cache, since the
/// projects point at these files.
pub fn library_dir() -> PathBuf {
    data_dir().join("sounds")
}

/// A safe file name for the sound, keeping the extension of what was downloaded.
/// Where a sound this device has is kept.
pub fn kept_at(sound: &Sound) -> PathBuf {
    library_dir().join(file_name(sound))
}

fn file_name(sound: &Sound) -> String {
    let stem: String =
        sound.id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let ext = sound
        .file
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase());
    let known = |ext: &String| {
        matches!(
            ext.as_str(),
            "mp3" | "ogg" | "opus" | "wav" | "flac" | "m4a" | "aac" | "webm" | "aif" | "aiff" | "caf" | "wma" | "amr"
        )
    };
    // Openverse calls Jamendo's MP3s "mp32".
    let named = sound.filetype.as_ref().map(|t| t.to_ascii_lowercase().replace("mp32", "mp3"));
    let ext = ext.filter(known).or(named.filter(known)).unwrap_or("audio".into());
    format!("{stem}.{ext}")
}

/// Writes through a temporary file beside `path`, so a file there is always whole.
pub fn publish(path: &Path, write: impl FnOnce(&mut std::fs::File) -> Result<()>) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("A file needs a directory")?)?;
    let tmp = path.with_file_name(format!(".nuzky-part-{}", new_id()));
    let result = std::fs::File::create(&tmp)
        .context("Saving the file")
        .and_then(|mut file| write(&mut file).and_then(|()| file.sync_all().context("Saving the file")))
        .and_then(|()| std::fs::rename(&tmp, path).context("Saving the file"));
    if result.is_err() {
        std::fs::remove_file(&tmp).ok();
    }
    result
}

fn download(sound: &Sound, path: &Path, cancel: &AtomicBool, mut progress: impl FnMut(f32)) -> Result<()> {
    let service = sound.provider.clone();
    ensure!(fetchable(&sound.file), "SOUND_UNAVAILABLE: {service} gave no file to download");
    let response = agent(MAX_DOWNLOAD).get(&sound.file).call().map_err(|e| request_error(&service, e))?;
    let total = response.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    ensure!(total.is_none_or(|t| t <= MAX_FILE_BYTES), "SOUND_UNAVAILABLE: this file is too big for a sound");
    let chunks = read_chunks(response.into_body().into_reader())?;
    publish(path, |file| {
        let mut done = 0u64;
        let mut heard = Instant::now();
        loop {
            check_cancel(cancel)?;
            let bytes = match chunks.recv_timeout(POLL) {
                Ok(Ok(bytes)) => bytes,
                Ok(Err(e)) => bail!("OFFLINE: The download from {service} stopped. ({e})"),
                Err(RecvTimeoutError::Timeout) if heard.elapsed() < STALL => continue,
                Err(RecvTimeoutError::Timeout) => {
                    bail!("OFFLINE: {service} stopped sending the sound. Check your internet connection and try again.")
                }
                Err(RecvTimeoutError::Disconnected) => bail!("SOURCE_FAILED: the download stopped unexpectedly"),
            };
            if bytes.is_empty() {
                return Ok(());
            }
            heard = Instant::now();
            done += bytes.len() as u64;
            ensure!(done <= MAX_FILE_BYTES, "SOUND_UNAVAILABLE: this file is too big for a sound");
            std::io::Write::write_all(file, &bytes)?;
            if let Some(total) = total {
                progress((done as f32 / total.max(1) as f32).min(1.0));
            }
        }
    })
}

/// Reads on a thread of its own, so a connection that goes silent is noticed while the read stays blocked.
/// An empty chunk is the end.
fn read_chunks(mut reader: impl Read + Send + 'static) -> Result<Receiver<std::io::Result<Vec<u8>>>> {
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::Builder::new().name("sound-download-read".into()).spawn(move || {
        loop {
            let mut buffer = vec![0; 1 << 16];
            let read = reader.read(&mut buffer).map(|n| {
                buffer.truncate(n);
                buffer
            });
            let end = !matches!(&read, Ok(bytes) if !bytes.is_empty());
            if tx.send(read).is_err() || end {
                return;
            }
        }
    })?;
    Ok(rx)
}

/// What the download thread reports.
enum Step {
    Progress(f32),
    Done(Box<Result<(PathBuf, Sound)>>),
}

/// The sound as a local file: a built-in one in the library, a downloaded one in `cache_dir` until
/// a project uses it. A file already there is used again. The network work runs on its own thread, so
/// `cancelled` stops this within 100 ms even while a server keeps silent; the thread then drops its part.
pub fn fetch(
    id: &str,
    cache_dir: &Path,
    cancelled: impl Fn() -> bool,
    mut progress: impl FnMut(f32),
) -> Result<(PathBuf, Sound)> {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let (id, cache_dir, worker_stop) = (id.to_owned(), cache_dir.to_owned(), stop.clone());
    std::thread::Builder::new().name("sound-download".into()).spawn(move || {
        let steps = tx.clone();
        let result = fetch_here(&id, &cache_dir, &worker_stop, |p| drop(steps.send(Step::Progress(p))));
        tx.send(Step::Done(Box::new(result))).ok();
    })?;
    loop {
        match rx.recv_timeout(POLL) {
            Ok(Step::Progress(p)) => progress(p),
            Ok(Step::Done(result)) => return *result,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => bail!("SOURCE_FAILED: the download stopped unexpectedly"),
        }
        if cancelled() {
            stop.store(true, Ordering::Relaxed);
            bail!("CANCELLED: the download stopped");
        }
    }
}

fn fetch_here(id: &str, cache_dir: &Path, cancel: &AtomicBool, progress: impl FnMut(f32)) -> Result<(PathBuf, Sound)> {
    let sound = sound(id)?;
    if sound.provider == "Built in" {
        let path = library_dir().join("nuzky").join(&sound.file);
        let (_, bytes) = FILES.iter().find(|(file, _)| *file == sound.file).context("Built-in sound missing")?;
        if std::fs::read(&path).ok().as_deref() != Some(*bytes) {
            publish(&path, |file| Ok(std::io::Write::write_all(file, bytes)?))?;
        }
        return Ok((path, sound));
    }
    let library = library_dir().join(file_name(&sound));
    if library.is_file() {
        return Ok((library, sound));
    }
    if let Some(own) = sound.id.strip_prefix("own:") {
        let (team, item) = team_item(own).context("SOUND_UNAVAILABLE: the team no longer has this sound")?;
        return Ok((team_library::keep_for_project(&team, &item)?, sound));
    }
    let path = cache_dir.join("sounds").join(file_name(&sound));
    if path.is_file() {
        return Ok((path, sound));
    }
    if let Some(video) = sound.id.strip_prefix("youtube:") {
        ensure!(
            settings().youtube_rights,
            "RIGHTS_UNCONFIRMED: before the first song from a YouTube link, the user must agree that they are responsible for the rights to the music and for following YouTube's terms"
        );
        let info = crate::videos::fresh_info(video);
        let info = info.as_deref().map(Vec::as_slice);
        crate::youtube::download(video, crate::youtube::SOUND, &path, info, MAX_FILE_BYTES, cancel, progress)?;
    } else {
        download(&sound, &path, cancel, progress)?;
    }
    Ok((path, sound))
}

/// The sound as a project asset, its file moved from the cache into the library first, since a cache
/// may be emptied while the project still needs the file.
pub fn asset(id: &str, cache_dir: &Path, cancelled: impl Fn() -> bool, progress: impl FnMut(f32)) -> Result<Asset> {
    let (fetched, sound) = fetch(id, cache_dir, &cancelled, progress)?;
    ensure!(!cancelled(), "CANCELLED: the download stopped");
    let path = if fetched.starts_with(library_dir()) || fetched.starts_with(team_library::media_dir()) {
        fetched
    } else {
        let kept = library_dir().join(file_name(&sound));
        if !kept.is_file() {
            publish(&kept, |file| Ok(std::io::copy(&mut std::fs::File::open(&fetched)?, file).map(drop)?))?;
        }
        kept
    };
    let mut asset = nuzky_engine::media::probe(&path, new_id())
        .map_err(|e| anyhow!("SOUND_UNAVAILABLE: {} is not a sound file Nuzky can play ({e:#})", sound.title))?;
    ensure!(asset.kind == AssetKind::Audio, "SOUND_UNAVAILABLE: {} is not a sound file", sound.title);
    if sound.id.starts_with("youtube:") {
        save_details(&sound, &path)?;
    }
    asset.name = sound.title.clone();
    asset.credit = match sound.id.strip_prefix("own:") {
        Some(own) => {
            team_item(own).filter(|_| path.starts_with(team_library::media_dir())).and_then(|(_, i)| team_credit(&i))
        }
        None => sound.credit(),
    };
    Ok(asset)
}

/// The asset of a project that already holds this sound, so adding it again places another clip.
pub fn existing<'a>(assets: &'a [Asset], id: &str) -> Option<&'a Asset> {
    let (source, id) = id.split_once(':')?;
    // Music from YouTube, a sound AI made and the user's own have no credit: they are the files named after them. A song
    // and the user's own keep the name in whatever folder, as a team's or one of a project from another device.
    let name = format!("{source}-{id}");
    let linked = |a: &Asset| {
        let path = Path::new(&a.path);
        // Asset paths are canonical, as probe stores them.
        let in_library = || path.parent().map(Path::to_path_buf) == dunce::canonicalize(library_dir()).ok();
        path.file_stem().is_some_and(|s| *s == *name)
            && (matches!(source, "youtube" | OWN) || (MakerName::of(source).is_some() && in_library()))
    };
    // Footage credits its source too, such as a video from YouTube.
    assets.iter().find(|a| {
        a.kind == AssetKind::Audio
            && (a.credit.as_ref().is_some_and(|c| c.source == source && c.id == id) || linked(a))
            && Path::new(&a.path).is_file()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    fn checksum(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn every_built_in_sound_is_embedded_as_its_manifest_says() {
        let files: Vec<&str> = FILES.iter().map(|(file, _)| *file).collect();
        let listed: Vec<&str> = packed().iter().map(|p| p.file.as_str()).collect();
        assert_eq!(files, listed);
        for (p, (_, bytes)) in packed().iter().zip(FILES) {
            assert_eq!(checksum(bytes), p.sha256, "{} differs from its manifest", p.file);
        }
        assert_eq!(built_in("").len(), FILES.len());
        assert!(
            built_in("WHOOSH").iter().all(|s| s.category.as_deref() == Some("Whoosh") || s.title.contains("hoosh"))
        );
        let songs: Vec<_> = built_in("").into_iter().filter(|s| s.kind == Kind::Music).map(|s| s.id).collect();
        assert_eq!(songs.len(), moods().len());
        assert_eq!(moods(), ["upbeat", "calm", "inspiring", "playful", "tense"]);
        assert_eq!(of_mood("Calm").as_deref(), Some("nuzky:into-the-mist"));
    }

    fn audio(license: &str, version: &str, deed: &str) -> OpenverseAudio {
        serde_json::from_value(json!({
            "id": "b386828e-b628-45f6-b900-6441a49cc977", "title": "Lofy", "creator": "macouno",
            "license": license, "license_version": version, "license_url": deed,
            "foreign_landing_url": "https://www.jamendo.com/track/317391",
            "url": "https://prod-1.storage.jamendo.com/?trackid=317391&format=mp32", "duration": 160000, "source": "wikimedia_audio", "filetype": "mp32"
        }))
        .unwrap()
    }

    /// Whatever the catalogue claims, only CC0 1.0 and CC BY with its own deed ever show.
    #[test]
    fn only_cc0_and_cc_by_pass() {
        let ok =
            from_openverse(audio("by", "3.0", "https://creativecommons.org/licenses/by/3.0/"), Kind::Music).unwrap();
        assert_eq!(
            (ok.license, ok.license_version.as_str(), ok.duration_us),
            (Some(License::CcBy), "3.0", 160_000_000)
        );
        assert_eq!(ok.provider, "Wikimedia Commons");
        let mut jamendo = audio("by", "3.0", "https://creativecommons.org/licenses/by/3.0/");
        jamendo.source = Some("jamendo".into());
        assert!(from_openverse(jamendo, Kind::Music).is_none(), "Jamendo stays out");
        assert_eq!(file_name(&ok), "openverse-b386828e-b628-45f6-b900-6441a49cc977.mp3");
        assert!(
            from_openverse(audio("cc0", "1.0", "https://creativecommons.org/publicdomain/zero/1.0/"), Kind::Effect)
                .is_some()
        );
        for (license, version, deed) in [
            ("by-nc", "3.0", "https://creativecommons.org/licenses/by-nc/3.0/"),
            ("by-nd", "4.0", "https://creativecommons.org/licenses/by-nd/4.0/"),
            ("by-sa", "4.0", "https://creativecommons.org/licenses/by-sa/4.0/"),
            ("sampling+", "1.0", "https://creativecommons.org/licenses/sampling+/1.0/"),
            ("pdm", "1.0", "https://creativecommons.org/publicdomain/mark/1.0/"),
            // A label that disagrees with the deed it links.
            ("by", "4.0", "https://creativecommons.org/licenses/by-nc/4.0/"),
            ("cc0", "1.0", "https://creativecommons.org/licenses/by-nc/4.0/"),
            ("by", "4.0", "https://example.org/licenses/by/4.0/"),
            ("by", "9.9", "https://creativecommons.org/licenses/by/9.9/"),
            ("by", "3.0", "https://creativecommons.org/licenses/by/4.0/"),
        ] {
            assert!(from_openverse(audio(license, version, deed), Kind::Music).is_none(), "{license} {deed}");
        }
        // CC BY needs someone to credit.
        let mut nobody = audio("by", "4.0", "https://creativecommons.org/licenses/by/4.0/");
        nobody.creator = None;
        assert!(from_openverse(nobody, Kind::Music).is_none());
        // Links the app would open or download must be web addresses.
        let mut local = audio("by", "4.0", "https://creativecommons.org/licenses/by/4.0/");
        local.url = Some("file:///etc/passwd".into());
        assert!(from_openverse(local, Kind::Music).is_none());
    }

    /// Neither a server that accepts and then says nothing nor one that keeps sending holds up a stop, and nothing is
    /// left behind.
    #[test]
    fn a_server_never_holds_up_a_stop() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for connection in listener.incoming() {
                let mut connection = connection.unwrap();
                std::thread::spawn(move || {
                    let mut request = [0; 1024];
                    let read = connection.read(&mut request).unwrap();
                    if !request[..read].starts_with(b"GET /steady") {
                        std::thread::sleep(Duration::from_secs(60));
                        return;
                    }
                    let head = b"HTTP/1.1 200 OK\r\nContent-Length: 1024000\r\n\r\n";
                    let mut sent = connection.write_all(head);
                    while sent.is_ok() {
                        std::thread::sleep(Duration::from_millis(20));
                        sent = connection.write_all(&[0; 1024]);
                    }
                });
            }
        });
        // Only this module reads the test server's address.
        unsafe { std::env::set_var("NUZKY_OPENVERSE_URL", format!("http://127.0.0.1:{port}/v1/")) };
        for name in ["silent", "steady"] {
            let id = format!("openverse:{name}");
            let mut sound = built_in("whoosh").remove(0);
            (sound.id, sound.provider, sound.file) =
                (id.clone(), "Jamendo".into(), format!("http://127.0.0.1:{port}/{name}.mp3"));
            remember(&[sound]);
            let cache = std::env::temp_dir().join(format!("nuzky-{name}-{}", new_id()));
            let started = std::time::Instant::now();
            let error = fetch(&id, &cache, || started.elapsed() > Duration::from_millis(300), |_| {}).unwrap_err();
            assert!(error.to_string().starts_with("CANCELLED"), "{name}: {error:#}");
            assert!(started.elapsed() < Duration::from_secs(1), "{name}: {:?}", started.elapsed());
            std::thread::sleep(Duration::from_millis(200));
            assert!(std::fs::read_dir(cache.join("sounds")).map_or(true, |mut d| d.next().is_none()), "{name}");
            std::fs::remove_dir_all(cache).ok();
        }
    }
}
