//! Pushes preview frames to the webview over a loopback WebSocket.
//!
//! Tauri IPC routes large payloads through the GTK main thread on Linux, so frames take
//! this side channel instead. The socket is send-only, bound to 127.0.0.1 on a random
//! port, and only accepts the app's own origin with a per-launch secret path.

use std::io::Write as _;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use ring::digest;

use crate::remote::read_head;

const ALLOWED_ORIGINS: &[&str] = &["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"];

fn allowed_origin(origin: &str) -> bool {
    #[cfg(debug_assertions)]
    if origin == crate::dev_port::origin() {
        return true;
    }
    ALLOWED_ORIGINS.contains(&origin)
}

/// Header layout (little endian): magic "CPF2", width u32, height u32, flags u32, time i64, the microseconds on this
/// process's clock when the frame was sent and when it is due on screen, each i64, and the transport's generation u32.
pub const HEADER_LEN: usize = 44;

static CLOCK: LazyLock<Instant> = LazyLock::new(Instant::now);

fn clock_us(at: Instant) -> i64 {
    at.saturating_duration_since(*CLOCK).as_micros() as i64
}

#[derive(Default)]
struct Slot {
    frame: Mutex<(u64, Option<Arc<Vec<u8>>>)>,
    cv: Condvar,
}

pub struct PreviewServer {
    pub url: String,
    slot: Arc<Slot>,
}

impl PreviewServer {
    pub fn start() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
        let slot = Arc::new(Slot::default());
        let (s, path) = (slot.clone(), format!("/{token}"));
        thread::Builder::new().name("preview-accept".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                let (s, path) = (s.clone(), path.clone());
                thread::Builder::new().name("preview-ws".into()).spawn(move || serve(stream, &path, s)).ok();
            }
        })?;
        Ok(Self { url: format!("ws://127.0.0.1:{port}/{token}"), slot })
    }

    /// The one server of a preview that opens again and again, as its accept thread never ends, without the last
    /// frame of what it showed before.
    pub fn shared(slot: &OnceLock<Arc<Self>>) -> anyhow::Result<Arc<Self>> {
        let server = match slot.get() {
            Some(server) => server.clone(),
            None => {
                let server = Arc::new(Self::start()?);
                slot.get_or_init(|| server).clone()
            }
        };
        server.clear();
        Ok(server)
    }

    /// The newest frame with its number, which grows with every frame.
    pub fn latest(&self) -> (u64, Option<Arc<Vec<u8>>>) {
        self.slot.frame.lock().unwrap().clone()
    }

    /// Forgets the newest frame, so a client that connects next waits for the next one.
    pub fn clear(&self) {
        self.slot.frame.lock().unwrap().1 = None;
    }

    /// Replaces the pending frame. Slow clients skip straight to the newest one. A frame played ahead of time
    /// says when it is `due`, so the webview shows it then rather than when it arrives.
    #[allow(clippy::too_many_arguments)]
    pub fn publish(&self, width: u32, height: u32, flags: u32, t_us: i64, due: Instant, generation: u32, rgba: &[u8]) {
        let sent = Instant::now();
        let mut buf = Vec::with_capacity(HEADER_LEN + rgba.len());
        buf.extend_from_slice(b"CPF2");
        buf.extend_from_slice(&width.to_le_bytes());
        buf.extend_from_slice(&height.to_le_bytes());
        buf.extend_from_slice(&flags.to_le_bytes());
        buf.extend_from_slice(&t_us.to_le_bytes());
        buf.extend_from_slice(&clock_us(sent).to_le_bytes());
        buf.extend_from_slice(&clock_us(due.max(sent)).to_le_bytes());
        buf.extend_from_slice(&generation.to_le_bytes());
        buf.extend_from_slice(rgba);
        let mut f = self.slot.frame.lock().unwrap();
        f.0 += 1;
        f.1 = Some(Arc::new(buf));
        self.slot.cv.notify_all();
    }
}

/// Answers the request that opens a WebSocket (RFC 6455, 4.2); None when there is nobody to send frames to.
fn accept(stream: &mut TcpStream, path: &str) -> Option<()> {
    let request = read_head(stream)?;
    let asks = |header: &str, value: &str| {
        request.header(header).is_some_and(|v| v.split([' ', ',']).any(|part| part.eq_ignore_ascii_case(value)))
    };
    let key = request.header("sec-websocket-key")?;
    if request.method != "GET"
        || !asks("connection", "upgrade")
        || !asks("upgrade", "websocket")
        || !asks("sec-websocket-version", "13")
    {
        return None;
    }
    let origin = request.header("origin").unwrap_or("");
    if request.path != path || !allowed_origin(origin) {
        log::warn!("Rejected preview connection from origin {origin:?}");
        stream.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").ok();
        return None;
    }
    // Not for security: the hash the protocol has a server prove with that it speaks WebSocket.
    let proof = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let proof = BASE64_STANDARD.encode(digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, proof.as_bytes()));
    let answer =
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept";
    stream.write_all(format!("{answer}: {proof}\r\n\r\n").as_bytes()).ok()
}

const BINARY: u8 = 2;
const PING: u8 = 9;

/// Sends `payload` as one whole message (RFC 6455, 5.2).
fn send(stream: &mut TcpStream, kind: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut head = vec![0x80 | kind];
    match payload.len() {
        len @ ..126 => head.push(len as u8),
        len @ 126..=0xffff => {
            head.push(126);
            head.extend_from_slice(&(len as u16).to_be_bytes());
        }
        len => {
            head.push(127);
            head.extend_from_slice(&(len as u64).to_be_bytes());
        }
    }
    stream.write_all(&head)?;
    stream.write_all(payload)
}

fn serve(mut stream: TcpStream, path: &str, slot: Arc<Slot>) {
    stream.set_nodelay(true).ok();
    if accept(&mut stream, path).is_none() {
        return;
    }
    let mut sent = 0;
    loop {
        let frame = {
            let mut g = slot.frame.lock().unwrap();
            while g.0 == sent {
                let (next, timeout) = slot.cv.wait_timeout(g, Duration::from_secs(2)).unwrap();
                g = next;
                if timeout.timed_out() && g.0 == sent {
                    drop(g);
                    // Detects closed clients so their threads end.
                    if send(&mut stream, PING, &[]).is_err() {
                        return;
                    }
                    g = slot.frame.lock().unwrap();
                }
            }
            sent = g.0;
            g.1.clone()
        };
        if let Some(f) = frame
            && send(&mut stream, BINARY, &f).is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without it the editor shows no picture. The key and its proof are the example of RFC 6455.
    #[test]
    fn a_page_of_the_app_gets_whole_frames_and_others_nothing() {
        use std::io::Read;
        let server = PreviewServer::start().unwrap();
        let (host, path) = server.url.strip_prefix("ws://").unwrap().split_once('/').unwrap();
        let open = |origin: &str, path: &str| {
            let mut stream = TcpStream::connect(host).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
            let asks = "Connection: keep-alive, Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13";
            let key = BASE64_STANDARD.encode("the sample nonce");
            write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\n{asks}\r\n").unwrap();
            write!(stream, "Sec-WebSocket-Key: {key}\r\n\r\n").unwrap();
            stream
        };
        for (origin, path) in [("https://example.com", path), ("tauri://localhost", "guess")] {
            let mut answer = String::new();
            open(origin, path).read_to_string(&mut answer).unwrap();
            assert_eq!(answer, "HTTP/1.1 403 Forbidden\r\n\r\n", "{origin} /{path}");
        }
        for pixels in [1, 100, 40_000] {
            let rgba: Vec<u8> = (0..pixels * 4).map(|i| i as u8).collect();
            server.publish(pixels, 1, 0, 0, Instant::now(), 0, &rgba);
            let mut stream = open("tauri://localhost", path);
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            let head = String::from_utf8(head).unwrap();
            assert!(head.starts_with("HTTP/1.1 101 ") && head.contains(": s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"), "{head}");
            let len = HEADER_LEN + rgba.len();
            let mut expected = vec![0x82];
            match len {
                ..126 => expected.push(len as u8),
                126..=0xffff => expected.extend([126, (len >> 8) as u8, len as u8]),
                _ => expected.extend([127, 0, 0, 0, 0, 0, (len >> 16) as u8, (len >> 8) as u8, len as u8]),
            }
            let mut frame = vec![0; expected.len() + len];
            stream.read_exact(&mut frame).unwrap();
            assert!(frame.starts_with(&expected) && frame.ends_with(&rgba), "{pixels} pixels");
        }
    }

    #[test]
    fn dev_server_origin_is_allowed_only_in_debug_builds() {
        assert!(allowed_origin("tauri://localhost"));
        assert_eq!(allowed_origin("http://localhost:1420"), cfg!(debug_assertions));
        assert!(!allowed_origin("http://localhost:1421") && !allowed_origin(""));
    }
}
