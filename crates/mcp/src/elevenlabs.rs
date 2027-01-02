//! The user's ElevenLabs account (`nuzky_elevenlabs`) as the app, agents and the command line use it. Its voices are kept in
//! a list beside the settings, so listing the voices needs no network; the list goes with the account.

use std::path::PathBuf;

use anyhow::Result;
use nuzky_elevenlabs::VoiceInfo;
pub use nuzky_elevenlabs::{Account, Credits, ElevenLabs};
use nuzky_vision::speak::{ELEVENLABS_VOICE, Engine, Voice};
use serde::{Deserialize, Serialize};

use crate::read_aloud::{remove_if_there, write_whole};

/// The account connected in Nuzky's data folder.
pub fn labs() -> ElevenLabs {
    ElevenLabs::new(&nuzky_session::store::data_dir())
}

/// How many voices of the account an agent hears about, the user's own first.
const TOLD: usize = 20;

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
    crate::online_speech::forget()?;
    remove_if_there(&list())?;
    refresh_voices().inspect_err(|error| log::warn!("Listing the ElevenLabs voices: {error:#}")).ok();
    Ok(account)
}

/// Keeps the key unless ElevenLabs doesn't know it, with what asking about it came to (`ElevenLabs::connect_unless_unknown`).
pub fn connect_unless_unknown(key: &str) -> Result<(Account, Result<Option<Credits>>)> {
    let (account, asked) = labs().connect_unless_unknown(key)?;
    crate::online_speech::forget()?;
    remove_if_there(&list())?;
    if asked.is_ok() {
        refresh_voices().inspect_err(|error| log::warn!("Listing the ElevenLabs voices: {error:#}")).ok();
    }
    Ok((account, asked))
}

pub fn disconnect() -> Result<()> {
    labs().disconnect()?;
    crate::online_speech::forget()?;
    Ok(remove_if_there(&list())?)
}

/// Asks ElevenLabs for the account's voices again.
pub fn refresh_voices() -> Result<()> {
    let labs = labs();
    if !labs.connected()? {
        return Ok(remove_if_there(&list())?);
    }
    let listed = Listed { voices: labs.voices()?, languages: labs.languages()? };
    write_whole(&list(), &serde_json::to_vec(&listed)?)
}

/// What the account reads with, as it is kept on this device.
#[derive(Default, Serialize, Deserialize)]
struct Listed {
    voices: Vec<VoiceInfo>,
    /// Every voice speaks them all: the code and the English name.
    languages: Vec<(String, String)>,
}

fn kept() -> Listed {
    std::fs::read(list()).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default()
}

fn speaking(info: VoiceInfo, language: (String, String)) -> Voice {
    let sounds = match info.sounds.split(", ").next() {
        Some("female") => "Woman",
        Some("male") => "Man",
        _ => "Voice",
    };
    let engine = Engine::ElevenLabs { voice: info.id.clone(), mine: info.own, native: info.native };
    Voice::elevenlabs(&info.id, engine, info.name, sounds, language)
}

/// The languages every voice of the account speaks, by code and English name.
pub fn languages() -> Vec<(String, String)> {
    kept().languages
}

/// The account's voices, each once and in English; `languages` says what else they speak.
pub fn voices() -> Vec<Voice> {
    kept().voices.into_iter().map(|info| speaking(info, ("en".into(), "English".into()))).collect()
}

/// The voice with an id such as `elevenlabs-<voice>-cs`, in the language the id ends with.
pub fn voice(id: &str) -> Option<Voice> {
    let (voice, code) = id.strip_prefix(ELEVENLABS_VOICE)?.rsplit_once('-')?;
    let Listed { voices, languages } = kept();
    let language = languages.into_iter().find(|(known, _)| known == code)?;
    Some(speaking(voices.into_iter().find(|info| info.id == voice)?, language))
}

/// The account's voices in a language by the name the detector gives it (`speak::unspoken`).
pub fn voices_in(language: &str) -> Vec<Voice> {
    let Listed { voices, languages } = kept();
    // The detector calls these otherwise than ElevenLabs.
    let called = match language {
        "Mandarin" => "zh",
        "Slovene" => "sl",
        "Tagalog" => "fil",
        "Bokmal" => "no",
        _ => "",
    };
    let named = |(code, name): &(String, String)| name == language || code == called;
    let Some(language) = languages.into_iter().find(named) else { return Vec::new() };
    voices.into_iter().map(|info| speaking(info, language.clone())).collect()
}

/// The first of them in words, for an agent to choose from.
pub fn choice() -> Option<String> {
    let Listed { voices, languages } = kept();
    let ids = |info: &VoiceInfo| {
        let own = if info.own { ", the user's own" } else { "" };
        let best = info.native.as_ref().map(|code| format!(", best in {code}")).unwrap_or_default();
        format!("elevenlabs-{}-<language> ({}, {}{best}{own})", info.id, info.name, info.sounds)
    };
    let told: Vec<String> = voices.iter().take(TOLD).map(ids).collect();
    let codes: Vec<&str> = languages.iter().map(|(code, _)| code.as_str()).collect();
    (!told.is_empty()).then(|| {
        format!(
            " On the user's ElevenLabs account, which gets the text and charges {} for 1000 characters: {}. Every one of them speaks each <language> of {}.",
            nuzky_elevenlabs::about(nuzky_elevenlabs::PRICES.speech_thousand_characters),
            told.join("; "),
            codes.join(", ")
        )
    })
}

/// Where a recording of the voice can be heard without a charge.
pub fn sample(id: &str) -> Option<String> {
    kept().voices.into_iter().find(|info| info.id == id)?.sample
}
