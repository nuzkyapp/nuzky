//! Videos and sounds from YouTube without yt-dlp, for the phone, where no other program can run: YouTube's own player
//! API names the files of a video, asked as the one app yt-dlp asks as too when it cannot run JavaScript
//! (`visionos` in yt-dlp's `_base.py`). When YouTube turns that app away, `CLIENT` needs the values of a newer yt-dlp.
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use nuzky_engine::edit::new_id;
use nuzky_session::jobs::check_cancel;
use serde::Deserialize;
use serde_json::json;

use super::{MAX_JSON_BYTES, RESOLVE_TIMEOUT, SOUND, Video, watch_url};

const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const CLIENT: Client = Client {
    name: "VISIONOS",
    number: "101",
    version: "1.02",
    make: "Apple",
    model: "RealityDevice17,1",
    os: "visionOS",
    os_version: "26.5.23O471",
    user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
};
/// YouTube slows a file asked for whole down to about its playing speed, but not one asked for in parts.
const PART_BYTES: u64 = 10 << 20;
const POLL: Duration = Duration::from_millis(100);
/// How often in a row a connection may drop without a byte before the download fails.
const DROPS: u32 = 4;

struct Client {
    name: &'static str,
    number: &'static str,
    version: &'static str,
    make: &'static str,
    model: &'static str,
    os: &'static str,
    os_version: &'static str,
    user_agent: &'static str,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Player {
    playability_status: Playability,
    video_details: Option<Details>,
    streaming_data: Option<Streams>,
}

#[derive(Deserialize)]
struct Playability {
    status: String,
    reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    video_id: String,
    title: Option<String>,
    author: Option<String>,
    length_seconds: Option<String>,
    #[serde(default)]
    is_live: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Streams {
    #[serde(default)]
    adaptive_formats: Vec<Format>,
}

/// One file of a video: its picture or its sound.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Format {
    mime_type: String,
    url: Option<String>,
    content_length: Option<String>,
    #[serde(default)]
    bitrate: u64,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    fps: u32,
    #[serde(default)]
    is_drc: bool,
    audio_track: Option<Track>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Track {
    #[serde(default)]
    audio_is_default: bool,
}

impl Format {
    /// Its address and size, when it can be downloaded in parts from YouTube's own servers.
    fn file(&self) -> Option<(&str, u64)> {
        let url = self.url.as_deref()?;
        let host = url.strip_prefix("https://")?.split('/').next()?;
        let size = self.content_length.as_deref()?.parse().ok().filter(|size| *size > 0)?;
        host.ends_with(".googlevideo.com").then_some((url, size))
    }
}

/// The file `format` means: `SOUND` the video's own language in AAC when there is one, `PICTURE` at most 1080p in
/// H.264 when there is one, a vertical video by its width.
fn pick<'a>(formats: &'a [Format], format: &str) -> Option<&'a Format> {
    let files = || formats.iter().filter(|f| f.file().is_some());
    if format == SOUND {
        let own = |f: &Format| f.audio_track.as_ref().is_none_or(|track| track.audio_is_default);
        return files()
            .filter(|f| f.mime_type.starts_with("audio/"))
            .max_by_key(|f| (own(f), !f.is_drc, f.mime_type.starts_with("audio/mp4"), f.bitrate));
    }
    files()
        .filter(|f| f.mime_type.starts_with("video/") && (1..=1080).contains(&f.width.min(f.height)))
        .max_by_key(|f| (f.mime_type.contains("avc1"), f.width.min(f.height), f.fps, f.bitrate))
}

/// The plain error for a video YouTube does not play.
fn refusal(status: &Playability) -> Option<anyhow::Error> {
    if status.status == "OK" {
        return None;
    }
    let reason = status.reason.as_deref().unwrap_or_default().trim();
    let has = |text: &str| reason.to_lowercase().contains(text);
    Some(if has("not a bot") {
        anyhow!(
            "SOURCE_REFUSED: YouTube refused the download from this network. Try again later or on another connection."
        )
    } else if has("private") {
        anyhow!("SOUND_UNAVAILABLE: This video is private. Only videos anyone can watch can be added.")
    } else if status.status == "LIVE_STREAM_OFFLINE" {
        anyhow!("SOUND_UNAVAILABLE: Live streams can't be added. Try again once the stream is over and processed.")
    } else if status.status == "LOGIN_REQUIRED" || has("age") || has("members") {
        anyhow!("SOUND_UNAVAILABLE: YouTube wants you to sign in to play this video, so Nuzky can't add it.")
    } else {
        anyhow!(
            "SOUND_UNAVAILABLE: This video is unavailable. It may be removed or blocked in your country. ({reason})"
        )
    })
}

fn request_error(error: ureq::Error) -> anyhow::Error {
    match error {
        ureq::Error::StatusCode(429) => {
            anyhow!("RATE_LIMITED: YouTube gets too many requests from this network. Try again in a few minutes.")
        }
        ureq::Error::StatusCode(403) => anyhow!("SOURCE_REFUSED: YouTube refused the download. Try again later."),
        ureq::Error::StatusCode(code) => {
            anyhow!("SOURCE_FAILED: YouTube answered with an error ({code}). A newer Nuzky may be needed.")
        }
        error => anyhow!("OFFLINE: Can't reach YouTube. Check your internet connection. ({error})"),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(5)
        .user_agent(CLIENT.user_agent)
        .timeout_resolve(Some(Duration::from_secs(10)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_recv_body(Some(Duration::from_secs(120)))
        .build()
        .into()
}

fn ask(id: &str) -> Result<Vec<u8>> {
    let body = json!({
        "context": { "client": {
            "clientName": CLIENT.name, "clientVersion": CLIENT.version, "deviceMake": CLIENT.make,
            "deviceModel": CLIENT.model, "osName": CLIENT.os, "osVersion": CLIENT.os_version,
            "hl": "en", "timeZone": "UTC", "utcOffsetMinutes": 0,
        } },
        "videoId": id, "contentCheckOk": true, "racyCheckOk": true,
    });
    let mut response = agent()
        .post(PLAYER)
        .header("Content-Type", "application/json")
        .header("Origin", "https://www.youtube.com")
        .header("X-Youtube-Client-Name", CLIENT.number)
        .header("X-Youtube-Client-Version", CLIENT.version)
        .send(body.to_string())
        .map_err(request_error)?;
    response.body_mut().with_config().limit(MAX_JSON_BYTES).read_to_vec().map_err(request_error)
}

fn read(id: &str, answer: &[u8]) -> Result<Player> {
    let player: Player = serde_json::from_slice(answer)
        .map_err(|e| anyhow!("SOURCE_FAILED: YouTube sent something unexpected. A newer Nuzky may be needed. ({e})"))?;
    if let Some(error) = refusal(&player.playability_status) {
        return Err(error);
    }
    let details = player.video_details.as_ref().context("SOURCE_FAILED: YouTube said nothing about this video")?;
    ensure!(details.video_id == id, "SOURCE_FAILED: YouTube answered about another video");
    ensure!(
        !details.is_live,
        "SOUND_UNAVAILABLE: Live streams can't be added. Try again once the stream is over and processed."
    );
    Ok(player)
}

fn chosen<'a>(player: &'a Player, format: &str, max_bytes: u64) -> Result<(&'a Format, &'a str, u64)> {
    let formats = player.streaming_data.as_ref().map_or(&[][..], |streams| &streams.adaptive_formats);
    let format = pick(formats, format)
        .context("SOURCE_FAILED: YouTube gave no file of this video to download. A newer Nuzky may be needed.")?;
    let (url, size) = format.file().context("SOURCE_FAILED: YouTube gave no file of this video to download")?;
    ensure!(size <= max_bytes, "SOUND_UNAVAILABLE: this video is too long to download");
    Ok((format, url, size))
}

pub fn video(id: &str, format: &str, max_bytes: u64, cancel: &AtomicBool) -> Result<Video> {
    let (tx, rx) = mpsc::channel();
    let asked = id.to_owned();
    std::thread::spawn(move || tx.send(ask(&asked)).ok());
    let deadline = Instant::now() + RESOLVE_TIMEOUT;
    let answer = loop {
        check_cancel(cancel)?;
        match rx.recv_timeout(POLL) {
            Ok(answer) => break answer?,
            Err(RecvTimeoutError::Timeout) => ensure!(
                Instant::now() < deadline,
                "OFFLINE: YouTube did not answer within half a minute. Check your internet connection."
            ),
            Err(RecvTimeoutError::Disconnected) => bail!("SOURCE_FAILED: the lookup stopped unexpectedly"),
        }
    };
    let player = read(id, &answer)?;
    let (file, _, size) = chosen(&player, format, max_bytes)?;
    let ext = match (format == SOUND, file.mime_type.contains("/mp4")) {
        (true, true) => "m4a",
        (false, true) => "mp4",
        (_, false) => "webm",
    };
    let details = player.video_details.as_ref();
    Ok(Video {
        id: id.to_owned(),
        title: details.and_then(|d| d.title.clone()),
        artist: None,
        channel: details.and_then(|d| d.author.clone()),
        uploader: None,
        duration: details.and_then(|d| d.length_seconds.as_deref()?.parse().ok()),
        ext: Some(ext.into()),
        filesize: Some(size),
        filesize_approx: None,
        live_status: None,
        webpage_url: Some(watch_url(id)),
        info: answer,
    })
}

pub fn download(
    id: &str,
    format: &str,
    path: &Path,
    info: Option<&[u8]>,
    max_bytes: u64,
    cancel: &AtomicBool,
    progress: &mut impl FnMut(f32),
) -> Result<()> {
    let info = match info {
        Some(info) => info.to_vec(),
        None => video(id, format, max_bytes, cancel)?.info,
    };
    let player = read(id, &info)?;
    let (_, url, size) = chosen(&player, format, max_bytes)?;
    let dir = path.parent().context("The download needs a directory")?;
    std::fs::create_dir_all(dir)?;
    // What was downloaded is then written once more into the project's own file.
    if let Some(free) = crate::model_download::free_bytes(dir) {
        ensure!(
            free / 2 > size,
            "NO_SPACE: This video needs {} MB of free space. Free some up, then try again.",
            size.div_ceil(1 << 19)
        );
    }
    let part = dir.join(format!(".nuzky-part-{}", new_id()));
    let result = save(url, size, &part, cancel, progress)
        .and_then(|()| std::fs::rename(&part, path).context("Saving the download"));
    if result.is_err() {
        std::fs::remove_file(&part).ok();
    }
    result
}

fn save(url: &str, size: u64, part: &Path, cancel: &AtomicBool, progress: &mut impl FnMut(f32)) -> Result<()> {
    let mut file = std::fs::File::create(part)?;
    let (tx, rx) = mpsc::sync_channel(8);
    let url = url.to_owned();
    // A silent connection waits on a thread of its own, which ends once nobody listens.
    std::thread::spawn(move || {
        if let Err(error) = send_file(&url, size, &tx) {
            tx.send(Err(error)).ok();
        }
    });
    let mut done = 0;
    while done < size {
        check_cancel(cancel)?;
        match rx.recv_timeout(POLL) {
            Ok(bytes) => {
                let bytes: Vec<u8> = bytes?;
                file.write_all(&bytes).context("Writing the download")?;
                done += bytes.len() as u64;
                progress(done as f32 / size as f32);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => bail!("SOURCE_FAILED: the download stopped unexpectedly"),
        }
    }
    file.sync_all().context("Saving the download")
}

/// Sends the file's `size` bytes in order; a connection that drops, as on the move, goes on where it stopped.
fn send_file(url: &str, size: u64, to: &mpsc::SyncSender<Result<Vec<u8>>>) -> Result<()> {
    let agent = agent();
    let (mut done, mut drops) = (0, 0);
    while done < size {
        let from = done;
        let end = (from + PART_BYTES).min(size);
        let dropped = match agent.get(url).header("Range", format!("bytes={from}-{}", end - 1)).call() {
            Err(error @ ureq::Error::StatusCode(_)) => return Err(request_error(error)),
            Err(error) => Some(request_error(error)),
            Ok(response) => {
                ensure!(response.status().as_u16() == 206, "SOURCE_FAILED: YouTube did not send a part of the file");
                let mut reader = response.into_body().into_reader().take(end - from);
                loop {
                    let mut buffer = vec![0; 1 << 16];
                    match reader.read(&mut buffer) {
                        Ok(0) => break None,
                        Ok(read) => {
                            buffer.truncate(read);
                            done += read as u64;
                            if to.send(Ok(buffer)).is_err() {
                                return Ok(());
                            }
                        }
                        Err(error) => {
                            break Some(anyhow!(
                                "OFFLINE: The connection to YouTube dropped. Check your internet connection. ({error})"
                            ));
                        }
                    }
                }
            }
        };
        if done > from {
            drops = 0;
            continue;
        }
        drops += 1;
        if drops >= DROPS {
            return Err(dropped.unwrap_or_else(|| anyhow!("SOURCE_FAILED: YouTube stopped sending the file")));
        }
        std::thread::sleep(Duration::from_secs(drops.into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::PICTURE;
    use super::*;

    #[test]
    fn the_chosen_files_play_everywhere_and_speak_the_videos_own_language() {
        let format = |mime: &str, size: (u32, u32), bitrate: u32, own: Option<bool>, host: &str| {
            json!({"mimeType": mime, "url": format!("https://{host}/{mime}/{bitrate}"), "contentLength": "9",
                "width": size.0, "height": size.1, "bitrate": bitrate,
                "audioTrack": own.map(|own| json!({"audioIsDefault": own}))})
        };
        let youtube = "rr3---sn-4g5ednsl.googlevideo.com";
        let formats: Vec<Format> = serde_json::from_value(json!([
            format("video/webm; codecs=\"vp9\"", (2160, 3840), 9000, None, youtube),
            format("video/webm; codecs=\"vp9\"", (1080, 1920), 3000, None, youtube),
            format("video/mp4; codecs=\"avc1.640028\"", (1080, 1920), 4000, None, youtube),
            format("video/mp4; codecs=\"avc1.4D401F\"", (720, 1280), 2000, None, youtube),
            format("video/mp4; codecs=\"avc1.640028\"", (1080, 1920), 8000, None, "googlevideo.com.evil.example"),
            format("audio/mp4; codecs=\"mp4a.40.2\"", (0, 0), 130, Some(false), youtube),
            format("audio/mp4; codecs=\"mp4a.40.2\"", (0, 0), 128, Some(true), youtube),
            format("audio/webm; codecs=\"opus\"", (0, 0), 160, Some(true), youtube),
        ]))
        .unwrap();
        assert_eq!(pick(&formats, PICTURE).unwrap().bitrate, 4000);
        assert_eq!(pick(&formats, SOUND).unwrap().bitrate, 128);
    }
}
