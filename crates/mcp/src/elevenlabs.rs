//! The user's ElevenLabs account (`nuzky_elevenlabs`) as the app, agents and the command line use it. Its voices are kept in
//! a list beside the settings, so listing the voices needs no network; the list goes with the account.

use std::path::PathBuf;

use anyhow::Result;
use nuzky_elevenlabs::VoiceInfo;
pub use nuzky_elevenlabs::{Account, ElevenLabs};
use nuzky_vision::speak::Voice;

use crate::read_aloud::{remove_if_there, write_whole};

/// The account connected in Nuzky's data folder.
pub fn labs() -> ElevenLabs {
    ElevenLabs::new(&nuzky_session::store::data_dir())
}

/// The languages Read aloud offers; every ElevenLabs voice speaks both.
const LANGUAGES: [&str; 2] = ["en", "cs"];
/// How many voices of the account an agent hears about, the user's own first.
const TOLD: usize = 8;

fn list() -> PathBuf {
    nuzky_session::store::data_dir().join("elevenlabs-voices.json")
}

/// Whether an account is connected, without the network.
pub fn connected() -> bool {
    labs().connected().unwrap_or(false)
}

/// Keeps the key once ElevenLabs accepts it, and its voices. A key that may not list them still makes sounds.
pub fn connect(key: &str) -> Result<Account> {
    let account = labs().connect(key)?;
    remove_if_there(&list())?;
    refresh_voices().inspect_err(|error| log::warn!("Listing the ElevenLabs voices: {error:#}")).ok();
    Ok(account)
}

pub fn disconnect() -> Result<()> {
    labs().disconnect()?;
    Ok(remove_if_there(&list())?)
}

/// Asks ElevenLabs for the account's voices again.
pub fn refresh_voices() -> Result<()> {
    let labs = labs();
    if !labs.connected()? {
        return Ok(remove_if_there(&list())?);
    }
    write_whole(&list(), &serde_json::to_vec(&labs.voices()?)?)
}

fn kept() -> Vec<VoiceInfo> {
    std::fs::read(list()).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn voice(info: VoiceInfo, language: &'static str) -> Voice {
    let sounds = match info.sounds.split(", ").next() {
        Some("female") => "Woman",
        Some("male") => "Man",
        _ => "Voice",
    };
    Voice::elevenlabs(&info.id, info.name, sounds, language)
}

/// The account's voices, once for each language Read aloud offers.
pub fn voices() -> Vec<Voice> {
    let kept = kept();
    LANGUAGES.into_iter().flat_map(|language| kept.iter().cloned().map(move |info| voice(info, language))).collect()
}

/// The first of them in words, for an agent to choose from.
pub fn choice() -> Option<String> {
    let kept = kept();
    let ids = |info: &VoiceInfo| {
        let own = if info.own { ", the user's own" } else { "" };
        format!("elevenlabs-{}-en or -cs ({}, {}{own})", info.id, info.name, info.sounds)
    };
    let told: Vec<String> = kept.iter().take(TOLD).map(ids).collect();
    (!told.is_empty()).then(|| {
        format!(
            " On the user's ElevenLabs account, which gets the text and charges {} for 1000 characters: {}.",
            nuzky_elevenlabs::about(nuzky_elevenlabs::PRICES.speech_thousand_characters),
            told.join("; ")
        )
    })
}

/// Where a recording of the voice can be heard without a charge.
pub fn sample(id: &str) -> Option<String> {
    kept().into_iter().find(|info| info.id == id)?.sample
}
