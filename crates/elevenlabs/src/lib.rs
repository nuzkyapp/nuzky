//! Sounds, music, voices, dubbing and transcripts made by ElevenLabs on the user's own API key
//! (https://elevenlabs.io/docs/api-reference/introduction). The key lives only in the system keychain and goes only to
//! api.elevenlabs.io; the frontend gets the account, never the key. Every request here costs the user credits but for
//! `connect`, `account` and `voices`, so nothing is sent before they or their agent ask for it.

mod dub;
mod request;
mod scribe;
mod speech;
mod upload;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Result, ensure};
use nuzky_oauth::{Entry, Vault};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use dub::{Dub, DubStep, Dubbed};
pub use scribe::{EXCELLENT, Recording, Scribed, Token, TokenKind};
pub use speech::{Parts, Spoken, SpokenWord, VoiceInfo};
pub use upload::Told;

const API: &str = "https://api.elevenlabs.io";
const NAME: &str = "ElevenLabs";
const EFFECT_MODEL: &str = "eleven_text_to_sound_v3";
const MUSIC_MODEL: &str = "music_v2_5";
/// The best MP3 every plan may ask for.
const MP3: &str = "mp3_44100_128";
/// How long an effect may be.
pub const EFFECT_SECONDS: std::ops::RangeInclusive<f64> = 0.5..=30.0;
/// How long music may be.
pub const MUSIC_SECONDS: std::ops::RangeInclusive<f64> = 3.0..=600.0;

/// What ElevenLabs charges in US dollars on every plan (https://elevenlabs.io/pricing/api, 1 Jan 2027), to say about how
/// much something costs before it is made.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ElevenLabsPrices"))]
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prices {
    pub effect_minute: f64,
    pub music_minute: f64,
    pub speech_thousand_characters: f64,
    pub dub_minute: f64,
    /// Silence counts too, and every second is charged for itself.
    pub transcript_hour: f64,
}

pub const PRICES: Prices = Prices {
    effect_minute: 0.12,
    music_minute: 0.15,
    speech_thousand_characters: 0.08,
    dub_minute: 2.2,
    transcript_hour: 0.2,
};

/// A price in words, such as "about $0.30" or "about 1 cent".
pub fn about(dollars: f64) -> String {
    let cents = (dollars * 100.0).ceil().max(1.0) as u64;
    if cents < 10 {
        format!("about {cents} cent{}", if cents == 1 { "" } else { "s" })
    } else {
        format!("about ${}.{:02}", cents / 100, cents % 100)
    }
}

/// What the app shows of the account behind the key. It never carries the key.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ElevenLabsAccount"))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    /// The key's last characters, so the user can tell which one it is.
    pub hint: String,
    /// None when the key may not read it, or ElevenLabs could not be reached.
    pub credits: Option<Credits>,
    pub prices: Prices,
}

#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(rename = "ElevenLabsCredits"))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Credits {
    /// The plan's name, such as "creator".
    pub plan: String,
    pub used: u64,
    pub limit: u64,
    /// The plan goes on past its limit, for a price.
    #[serde(skip)]
    #[cfg_attr(feature = "ts", ts(skip))]
    pub extends: bool,
}

impl Credits {
    pub fn used_up(&self) -> bool {
        self.used >= self.limit && !self.extends
    }
}

pub struct ElevenLabs {
    api: String,
    /// Names the key in the vault, so another data folder, such as a test's, never finds this one's.
    file: PathBuf,
    vault: Vault,
}

/// What lies in the data folder while an account is connected.
#[derive(Serialize, Deserialize)]
struct Connected {
    id: String,
}

impl ElevenLabs {
    /// The account connected in the data folder `dir`, with its key in the system keychain. Debug builds can talk to a test
    /// server on 127.0.0.1 (`NUZKY_ELEVENLABS_API`) with the key in a file beside `NUZKY_TEST_KEYCHAIN`.
    pub fn new(dir: &Path) -> Self {
        #[cfg(debug_assertions)]
        if let Some(mut file) = std::env::var_os("NUZKY_TEST_KEYCHAIN") {
            file.push(".elevenlabs");
            let api = std::env::var("NUZKY_ELEVENLABS_API").ok().filter(|api| api.starts_with(request::TEST_SERVER));
            return Self::with(api.unwrap_or_else(|| API.into()), dir, Vault::File(file.into()));
        }
        Self::with(API.into(), dir, Vault::Keychain)
    }

    /// Another server and vault, for tests.
    pub fn with(api: String, dir: &Path, vault: Vault) -> Self {
        Self { api, file: dir.join("elevenlabs.json"), vault }
    }

    /// The key, or None without an account. The keychain is asked only once an account was connected here.
    fn kept(&self) -> Result<Option<String>> {
        let Ok(file) = std::fs::read(&self.file) else { return Ok(None) };
        let Ok(Connected { id }) = serde_json::from_slice(&file) else { return Ok(None) };
        self.vault.load(Entry { name: NAME, host_id: &id })
    }

    /// Whether there is a key, without the network.
    pub fn connected(&self) -> Result<bool> {
        Ok(self.kept()?.is_some())
    }

    /// Keeps the key once ElevenLabs knows it. One that may not read the account is a good key too.
    pub fn connect(&self, key: &str) -> Result<Account> {
        let key = self.whole(key)?;
        let credits = self.credits(key)?;
        self.keep(key, credits)
    }

    /// Keeps the key unless ElevenLabs doesn't know it, so one it can't be asked about just now is not lost; also what
    /// asking came to.
    pub fn connect_unless_unknown(&self, key: &str) -> Result<(Account, Result<Option<Credits>>)> {
        let key = self.whole(key)?;
        let asked = match self.credits(key) {
            Err(error) if unknown(&error) => return Err(error),
            asked => asked,
        };
        let credits = asked.as_ref().ok().cloned().flatten();
        Ok((self.keep(key, credits)?, asked))
    }

    /// What ElevenLabs says about the connected key: its credits, or None when it may not read them.
    pub fn check(&self) -> Result<Option<Credits>> {
        self.credits(&self.key()?)
    }

    /// The key without the spaces around it, once it looks like one and there is somewhere to keep it.
    fn whole<'k>(&self, key: &'k str) -> Result<&'k str> {
        let key = key.trim();
        ensure!(
            (20..=256).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic()),
            "INVALID_KEY: That isn't an ElevenLabs API key. Copy the whole key again."
        );
        self.vault.check(NAME)?;
        Ok(key)
    }

    fn keep(&self, key: &str, credits: Option<Credits>) -> Result<Account> {
        self.disconnect()?;
        let id = uuid::Uuid::new_v4().to_string();
        self.vault.save(Entry { name: NAME, host_id: &id }, &key)?;
        nuzky_oauth::write_private(&self.file, &serde_json::to_vec(&Connected { id })?)?;
        Ok(account(key, credits))
    }

    pub fn disconnect(&self) -> Result<()> {
        let Ok(file) = std::fs::read(&self.file) else { return Ok(()) };
        if let Ok(Connected { id }) = serde_json::from_slice(&file) {
            self.vault.delete(Entry { name: NAME, host_id: &id })?;
        }
        Ok(std::fs::remove_file(&self.file)?)
    }

    /// The account behind the key, or None without one. Offline it is still connected, only without its credits; a key
    /// ElevenLabs no longer takes is an error.
    pub fn account(&self) -> Result<Option<Account>> {
        let Some(key) = self.kept()? else { return Ok(None) };
        let credits = match self.credits(&key) {
            Err(error) if !unknown(&error) => None,
            credits => credits?,
        };
        Ok(Some(account(&key, credits)))
    }

    fn credits(&self, key: &str) -> Result<Option<Credits>> {
        #[derive(Deserialize)]
        struct Subscription {
            tier: String,
            character_count: u64,
            character_limit: u64,
            #[serde(default)]
            max_credit_limit_extension: serde_json::Value,
        }
        match request::get::<Subscription>(&self.api, key, "/v1/user/subscription", "read the account") {
            Ok(s) => Ok(Some(Credits {
                plan: s.tier,
                used: s.character_count,
                limit: s.character_limit,
                extends: s.max_credit_limit_extension == "unlimited"
                    || s.max_credit_limit_extension.as_f64().is_some_and(|more| more > 0.0),
            })),
            Err(error) if error.to_string().starts_with("KEY_NOT_ALLOWED") => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn key(&self) -> Result<String> {
        self.kept()?.ok_or_else(|| {
            anyhow::anyhow!("ELEVENLABS_NOT_CONNECTED: Connect ElevenLabs in Settings with your API key.")
        })
    }

    /// A sound effect as an MP3.
    pub fn effect(&self, description: &str, seconds: f64, cancel: &AtomicBool) -> Result<Vec<u8>> {
        ensure!(EFFECT_SECONDS.contains(&seconds), "INVALID_ARGUMENTS: ElevenLabs makes effects of 0.5 to 30 s");
        let body = json!({ "text": description, "duration_seconds": seconds, "model_id": EFFECT_MODEL });
        let path = format!("/v1/sound-generation?output_format={MP3}");
        request::post(&self.api, &self.key()?, &path, body, "make sound effects", cancel)
    }

    /// Music without singing as an MP3.
    pub fn music(&self, description: &str, seconds: f64, cancel: &AtomicBool) -> Result<Vec<u8>> {
        ensure!(MUSIC_SECONDS.contains(&seconds), "INVALID_ARGUMENTS: ElevenLabs makes music of 3 s to 10 min");
        let body = json!({
            "prompt": description,
            "music_length_ms": (seconds * 1000.0).round() as u64,
            "model_id": MUSIC_MODEL,
            "force_instrumental": true,
        });
        let path = format!("/v1/music?output_format={MP3}");
        request::post(&self.api, &self.key()?, &path, body, "make music", cancel)
    }
}

fn unknown(error: &anyhow::Error) -> bool {
    error.to_string().starts_with("ELEVENLABS_KEY")
}

fn account(key: &str, credits: Option<Credits>) -> Account {
    Account { hint: format!("…{}", &key[key.len().saturating_sub(4)..]), credits, prices: PRICES }
}
