//! Where a sign-in keeps its tokens: the system keychain, one entry per sign-in and data folder; on Android, a file
//! in the app's data folder, encrypted under a key the Android Keystore guards.
//! Beside Nuzky's data, files written in one step and readable only by their owner, and the lock
//! held while a sign-in is read or changed.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;

#[cfg(target_os = "ios")]
use keyring_core as keyring;

#[cfg(not(target_os = "android"))]
const KEYCHAIN_SERVICE: &str = "Nuzky";

/// Where the tokens live.
pub enum Vault {
    /// The system keychain: Keychain on macOS and iOS, Credential Manager on Windows, the Secret Service
    /// (GNOME Keyring, KWallet) on Linux. On Android, encrypted files in `secrets` in the app's data folder, under the
    /// key the shell gives with `unlock`.
    Keychain,
    /// A file with owner-only access, standing in for the keychain in tests.
    File(PathBuf),
}

/// One sign-in's entry: `name` says whose it is ("ChatGPT"), `host_id` keeps a test or a second
/// data folder from reading another's tokens.
#[derive(Clone, Copy)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub host_id: &'a str,
}

impl Vault {
    /// Fails when there is no keychain to keep a sign-in in, such as Linux without a Secret Service.
    pub fn check(&self, name: &str) -> Result<()> {
        match self {
            #[cfg(not(any(target_os = "ios", target_os = "android")))]
            Vault::Keychain => keyring::Entry::store_status().as_ref().map(|_| ()).map_err(|e| unavailable(name, e)),
            #[cfg(target_os = "ios")]
            Vault::Keychain => keychain_entry(Entry { name, host_id: "check" }).map(|_| ()),
            #[cfg(target_os = "android")]
            Vault::Keychain => key(Entry { name, host_id: "check" }).map(|_| ()),
            Vault::File(_) => Ok(()),
        }
    }

    pub fn load<T: DeserializeOwned>(&self, entry: Entry) -> Result<Option<T>> {
        let text = match self {
            Vault::Keychain => match read_keychain(entry)? {
                Some(text) => text,
                None => return Ok(None),
            },
            Vault::File(path) => match fs::read_to_string(path) {
                Ok(text) => text,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            },
        };
        // Damaged tokens are no sign-in; the next sign-in replaces them.
        Ok(serde_json::from_str(&text)
            .inspect_err(|error| log::warn!("Reading the {} tokens failed: {error}", entry.name))
            .ok())
    }

    pub fn save<T: Serialize>(&self, entry: Entry, tokens: &T) -> Result<()> {
        let text = serde_json::to_string(tokens)?;
        match self {
            Vault::Keychain => write_keychain(entry, &text),
            Vault::File(path) => write_private(path, text.as_bytes()),
        }
    }

    pub fn delete(&self, entry: Entry) -> Result<()> {
        match self {
            Vault::Keychain => delete_keychain(entry),
            Vault::File(path) => match fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
                _ => Ok(()),
            },
        }
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn keychain_entry(entry: Entry) -> Result<keyring::Entry> {
    keyring::Entry::new(KEYCHAIN_SERVICE, &format!("{} {}", entry.name, entry.host_id))
        .map_err(|error| unavailable(entry.name, &error))
}

#[cfg(target_os = "ios")]
fn keychain_entry(entry: Entry) -> Result<keyring::Entry> {
    use keyring_core::api::CredentialStoreApi;
    apple_native_keyring_store::protected::Store::new()
        .and_then(|store| store.build(KEYCHAIN_SERVICE, &format!("{} {}", entry.name, entry.host_id), None))
        .map_err(|error| unavailable(entry.name, &error))
}

#[cfg(not(any(windows, target_os = "android")))]
fn read_keychain(entry: Entry) -> Result<Option<String>> {
    match keychain_entry(entry)?.get_password() {
        Ok(text) => Ok(Some(text)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(unavailable(entry.name, &error)),
    }
}

#[cfg(not(any(windows, target_os = "android")))]
fn write_keychain(entry: Entry, text: &str) -> Result<()> {
    keychain_entry(entry)?.set_password(text).map_err(|error| unavailable(entry.name, &error))
}

#[cfg(not(any(windows, target_os = "android")))]
fn delete_keychain(entry: Entry) -> Result<()> {
    match keychain_entry(entry)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(unavailable(entry.name, &error)),
    }
}

/// Credential Manager keeps at most 2560 bytes in an entry, fewer than the tokens take, so on Windows they are
/// split over the entry and numbered ones after it, never more than a sign-in takes many times over.
#[cfg(windows)]
const PART_BYTES: usize = 2560;
#[cfg(windows)]
const MAX_PARTS: usize = 16;

#[cfg(windows)]
fn part(entry: Entry, index: usize) -> Result<keyring::Entry> {
    match index {
        0 => keychain_entry(entry),
        _ => keyring::Entry::new(KEYCHAIN_SERVICE, &format!("{} {} part {}", entry.name, entry.host_id, index + 1))
            .map_err(|error| unavailable(entry.name, &error)),
    }
}

#[cfg(windows)]
fn read_keychain(entry: Entry) -> Result<Option<String>> {
    let mut bytes = Vec::new();
    for index in 0.. {
        match part(entry, index)?.get_secret() {
            Ok(chunk) => bytes.extend(chunk),
            Err(keyring::Error::NoEntry) if index == 0 => return Ok(None),
            Err(keyring::Error::NoEntry) => break,
            Err(error) => return Err(unavailable(entry.name, &error)),
        }
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

#[cfg(windows)]
fn write_keychain(entry: Entry, text: &str) -> Result<()> {
    let parts: Vec<&[u8]> = text.as_bytes().chunks(PART_BYTES).collect();
    anyhow::ensure!(
        parts.len() <= MAX_PARTS,
        "KEYCHAIN_UNAVAILABLE: the {} sign-in is too large for Credential Manager",
        entry.name
    );
    for (index, bytes) in parts.iter().enumerate() {
        part(entry, index)?.set_secret(bytes).map_err(|error| unavailable(entry.name, &error))?;
    }
    // Parts a longer sign-in left behind would read as the end of this one.
    delete_parts(entry, parts.len())
}

#[cfg(windows)]
fn delete_keychain(entry: Entry) -> Result<()> {
    delete_parts(entry, 0)
}

/// Every part from `from` on, also past a gap a removal cut short left.
#[cfg(windows)]
fn delete_parts(entry: Entry, from: usize) -> Result<()> {
    for index in from..MAX_PARTS {
        match part(entry, index)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => return Err(unavailable(entry.name, &error)),
        }
    }
    Ok(())
}

/// The key of the files in `secrets`, once the shell gave it.
#[cfg(target_os = "android")]
static KEY: std::sync::Mutex<Option<[u8; 32]>> = std::sync::Mutex::new(None);

/// Gives the key sign-ins are encrypted under for the life of the process, 32 bytes in base64. The shell keeps it
/// wrapped by a key that never leaves the Android Keystore; the engine reaches no keychain itself.
#[cfg(target_os = "android")]
pub fn unlock(key: &str) -> Result<()> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(key).context("The key is not base64")?;
    let key = bytes.try_into().map_err(|_| anyhow::anyhow!("The key is not 32 bytes"))?;
    *KEY.lock().unwrap() = Some(key);
    Ok(())
}

#[cfg(target_os = "android")]
fn key(entry: Entry) -> Result<[u8; 32]> {
    KEY.lock().unwrap().with_context(|| {
        format!(
            "KEYCHAIN_UNAVAILABLE: Nuzky keeps your {} sign-in under the Android Keystore, which it could not use",
            entry.name
        )
    })
}

#[cfg(any(test, target_os = "android"))]
mod sealed {
    use anyhow::{Result, anyhow};
    use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
    use ring::rand::{SecureRandom, SystemRandom};

    /// What an encrypted file starts with; one kept before sign-ins were encrypted starts with JSON.
    const MARK: &[u8] = b"nuzky1";

    fn cipher(key: &[u8; 32]) -> Result<LessSafeKey> {
        Ok(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow!("The key does not fit"))?))
    }

    /// `text` encrypted under `key` for the entry `name`, which `open` must name again.
    pub fn seal(key: &[u8; 32], name: &str, text: &str) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).map_err(|_| anyhow!("The system gives no random numbers"))?;
        let mut sealed = text.as_bytes().to_vec();
        cipher(key)?
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(name), &mut sealed)
            .map_err(|_| anyhow!("Encrypting failed"))?;
        Ok([MARK, &nonce, &sealed].concat())
    }

    /// What `seal` encrypted, or `None` when it was under another key, for another entry, or is damaged.
    pub fn open(key: &[u8; 32], name: &str, file: &[u8]) -> Option<String> {
        let (nonce, sealed) = file.strip_prefix(MARK)?.split_at_checked(NONCE_LEN)?;
        let mut sealed = sealed.to_vec();
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let text = cipher(key).ok()?.open_in_place(nonce, Aad::from(name), &mut sealed).ok()?;
        String::from_utf8(text.to_vec()).ok()
    }

    /// Whether a file was kept before sign-ins were encrypted.
    pub fn plain(file: &[u8]) -> bool {
        !file.starts_with(MARK)
    }
}

#[cfg(target_os = "android")]
fn secret_file(entry: Entry) -> Result<PathBuf> {
    let dir = Path::new(&std::env::var_os("NUZKY_DATA_DIR").context("The app has not named its data folder")?)
        .join("secrets");
    fs::create_dir_all(&dir).with_context(|| format!("Creating {}", dir.display()))?;
    Ok(dir.join(format!("{} {}.json", entry.name, entry.host_id)))
}

/// A file under a key that is gone, as after the Keystore lost it, is no sign-in: the next one replaces it.
#[cfg(target_os = "android")]
fn read_keychain(entry: Entry) -> Result<Option<String>> {
    let file = match fs::read(secret_file(entry)?) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if sealed::plain(&file) {
        let text = String::from_utf8(file).context("The kept sign-in is damaged")?;
        write_keychain(entry, &text)?;
        return Ok(Some(text));
    }
    let text = sealed::open(&key(entry)?, entry.name, &file);
    if text.is_none() {
        log::warn!("The {} sign-in was kept under another key", entry.name);
    }
    Ok(text)
}

#[cfg(target_os = "android")]
fn write_keychain(entry: Entry, text: &str) -> Result<()> {
    write_private(&secret_file(entry)?, &sealed::seal(&key(entry)?, entry.name, text)?)
}

#[cfg(target_os = "android")]
fn delete_keychain(entry: Entry) -> Result<()> {
    match fs::remove_file(secret_file(entry)?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(not(target_os = "android"))]
fn unavailable(name: &str, error: &keyring::Error) -> anyhow::Error {
    anyhow::anyhow!(
        "KEYCHAIN_UNAVAILABLE: Nuzky keeps your {name} sign-in in the system keychain, which it could not use ({error})"
    )
}

/// Held while the sign-in is read or changed, so two windows never refresh the same rotating token.
/// `file` is the lock's name in `dir`, `name` whose sign-in it guards.
pub fn lock(dir: &Path, file: &str, name: &str) -> Result<File> {
    fs::create_dir_all(dir).with_context(|| format!("Creating {}", dir.display()))?;
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir.join(file))?;
    lock.lock().with_context(|| format!("Locking the {name} sign-in"))?;
    Ok(lock)
}

/// Replaces the file in one step, readable only by its owner.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let result = (|| {
        let mut file = options.open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("Saving {}", path.display()))
}

#[cfg(test)]
mod sealed_tests {
    use super::sealed::{open, plain, seal};

    #[test]
    fn an_encrypted_sign_in_opens_only_under_its_key_and_name() {
        let (key, other) = ([7; 32], [8; 32]);
        let file = seal(&key, "Claude", "\"sk-ant-secret\"").unwrap();
        assert!(!file.windows(6).any(|part| part == b"sk-ant"));
        assert_eq!(open(&key, "Claude", &file).as_deref(), Some("\"sk-ant-secret\""));
        assert_ne!(file, seal(&key, "Claude", "\"sk-ant-secret\"").unwrap(), "a nonce of its own each time");
        assert_eq!(open(&other, "Claude", &file), None);
        assert_eq!(open(&key, "ChatGPT", &file), None);
        assert_eq!(open(&key, "Claude", &file[..file.len() - 1]), None);
        assert!(!plain(&file) && plain(br#"{"tokens":"kept before"}"#));
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn credential_manager_keeps_a_sign_in_longer_than_one_entry() {
        let host = format!("test-{}", uuid::Uuid::new_v4().simple());
        let entry = Entry { name: "ChatGPT", host_id: &host };
        let long = format!("{{\"tokens\":\"{}\"}}", "x".repeat(6000));
        write_keychain(entry, &long).unwrap();
        let read = read_keychain(entry);
        let shorter = r#"{"tokens":"short"}"#;
        let replaced = write_keychain(entry, shorter).and_then(|()| read_keychain(entry));
        let deleted = delete_keychain(entry).and_then(|()| read_keychain(entry));
        // A sign-out cut short after the first part: signing out again still removes the rest.
        write_keychain(entry, &long).unwrap();
        part(entry, 0).unwrap().delete_credential().unwrap();
        let left =
            delete_keychain(entry).and_then(|()| part(entry, 1)?.get_secret().map_err(|e| unavailable(entry.name, &e)));
        assert_eq!(read.unwrap().as_deref(), Some(long.as_str()));
        assert_eq!(replaced.unwrap().as_deref(), Some(shorter));
        assert_eq!(deleted.unwrap(), None);
        assert!(left.is_err(), "a part outlived signing out");
    }
}
