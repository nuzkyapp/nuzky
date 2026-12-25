use std::io::{BufRead, BufReader, Write};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};

use super::UnixStream;
use crate::limits::MAX_LINE_BYTES;

pub(super) fn send(stream: &mut UnixStream, value: &impl Serialize) -> Result<()> {
    stream.write_all(&encode(value)?).context("IPC_CLOSED: writing message")
}

pub(super) fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(value).context("PROTOCOL_MISMATCH: serializing message")?;
    bytes.push(b'\n');
    ensure!(bytes.len() <= MAX_LINE_BYTES, "RESULT_TOO_LARGE: IPC message exceeds transport limit");
    Ok(bytes)
}

pub(super) fn line(reader: &mut BufReader<UnixStream>, limit: usize, deadline: Option<Instant>) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while bytes.len() < limit {
        if let Some(deadline) = deadline {
            let remaining =
                deadline.checked_duration_since(Instant::now()).context("IPC_UNTRUSTED: hello deadline exceeded")?;
            // macOS refuses socket options once the peer has hung up; what it sent is still readable and reading
            // cannot block then, so the deadline is not needed. Windows takes them.
            if let Err(error) = reader.get_ref().set_read_timeout(Some(remaining))
                && error.raw_os_error() != Some(libc::EINVAL)
            {
                return Err(error.into());
            }
        }
        let buffered = reader.fill_buf().context("IPC_UNTRUSTED: reading IPC message")?;
        ensure!(!buffered.is_empty(), "IPC_CLOSED: peer disconnected");
        let available = buffered.len().min(limit - bytes.len());
        let end = buffered[..available].iter().position(|byte| *byte == b'\n');
        let length = end.map_or(available, |end| end + 1);
        bytes.extend_from_slice(&buffered[..length]);
        reader.consume(length);
        if end.is_some() {
            return Ok(bytes);
        }
    }
    anyhow::bail!("PROTOCOL_MISMATCH: message exceeds line limit")
}

pub(super) fn receive<T: DeserializeOwned>(
    reader: &mut BufReader<UnixStream>,
    limit: usize,
    deadline: Option<Instant>,
) -> Result<T> {
    serde_json::from_slice(&line(reader, limit, deadline)?).context("PROTOCOL_MISMATCH: invalid message")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn hello_deadline_cannot_be_extended_by_dripping_bytes() {
        let (reader, mut sender) = UnixStream::pair().unwrap();
        let writer = std::thread::spawn(move || {
            for _ in 0..20 {
                if sender.write_all(b" ").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
        });
        let began = Instant::now();
        assert!(line(&mut BufReader::new(reader), 4096, Some(began + Duration::from_millis(80))).is_err());
        assert!(began.elapsed() < Duration::from_millis(250));
        writer.join().unwrap();
    }

    #[test]
    fn a_reply_reads_after_the_peer_hung_up() {
        let (reader, mut sender) = UnixStream::pair().unwrap();
        sender.write_all(b"{\"ok\":false}\n").unwrap();
        drop(sender);
        let line = line(&mut BufReader::new(reader), 4096, Some(Instant::now() + Duration::from_secs(1))).unwrap();
        assert_eq!(line, b"{\"ok\":false}\n");
    }
}
