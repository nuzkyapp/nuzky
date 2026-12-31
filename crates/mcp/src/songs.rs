//! Songs from YouTube that a project names but this device does not have. Nuzky never hands their sound on: a shared
//! template carries only the video's id, and in the song's place plays silence of the same length, which cuts, previews
//! and exports as any sound does. On a computer the song is downloaded again and takes the place of the silence, with
//! every clip and trim as it was.

use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use nuzky_engine::Project;
use nuzky_engine::edit::EditCmd;
use nuzky_engine::model::Asset;
use nuzky_engine::speech::{song_named, youtube_song};
use serde::Serialize;

const RATE: u64 = 48_000;
const BLOCK: u64 = 16_384;
const LONGEST_US: i64 = 12 * 60 * 60 * 1_000_000;

/// A song of the project with silence in its place.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingSong {
    pub asset_id: String,
    pub video_id: String,
    pub title: String,
    /// This device has the song from another project, so it comes back without a download or a question.
    pub here: bool,
}

/// What downloads songs from YouTube here.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SongTool {
    Ready,
    /// yt-dlp is not here; Nuzky offers to download it.
    Download,
    /// yt-dlp is not here and the person has to install it.
    Install,
    /// This is a phone: songs come only on a computer.
    OnComputer,
}

/// What to ask the person, in one question, before the first song of a template downloads.
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SongSetup {
    /// They agreed already that the rights to the music are theirs to check (`sounds::confirm_youtube_rights`).
    pub rights: bool,
    pub tool: SongTool,
}

impl SongSetup {
    pub fn ready(self) -> bool {
        self.rights && self.tool == SongTool::Ready
    }
}

pub fn setup() -> SongSetup {
    SongSetup { rights: crate::sounds::settings().youtube_rights, tool: crate::youtube::tool() }
}

/// The songs of `project` with silence in their place, each once.
pub fn missing(project: &Project) -> Vec<MissingSong> {
    let songs = project.assets.iter().filter_map(|asset| {
        let (video_id, silent) = youtube_song(asset)?;
        silent.then(|| MissingSong {
            asset_id: asset.id.clone(),
            video_id: video_id.to_owned(),
            title: asset.name.clone(),
            here: crate::sounds::has_song(video_id),
        })
    });
    songs.collect()
}

/// The edit that puts the song in place of the silence `asset_id`, once it is downloaded or found among those this
/// device has. All its clips stay as they are, so a song too short for them is refused and the silence stays.
pub fn bring_back(
    project: &Project,
    asset_id: &str,
    cache_dir: &Path,
    cancelled: impl Fn() -> bool,
    progress: impl FnMut(f32),
) -> Result<EditCmd> {
    let song = missing(project).into_iter().find(|song| song.asset_id == asset_id);
    let song = song.context("SONG_NOT_MISSING: no silence keeps the place of this song")?;
    ensure!(
        song.here || setup().tool != SongTool::OnComputer,
        "SONG_ON_COMPUTER: {} comes from YouTube, and only Nuzky on a computer downloads from there. Choose other music here.",
        song.title
    );
    let found = crate::sounds::asset(&format!("youtube:{}", song.video_id), cache_dir, cancelled, progress)?;
    let edit = EditCmd::RelinkAssets { assets: vec![Asset { id: song.asset_id, ..found }] };
    project.clone().apply(edit.clone()).map_err(|error| anyhow!("SONG_DOES_NOT_FIT: {error}. The silence stays."))?;
    Ok(edit)
}

/// The YouTube video the sound file at `path` is a song of: by its name, or as it is the same as one Nuzky downloaded.
pub fn origin(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    if let Some((id, _)) = song_named(name) {
        return Some(id.to_owned());
    }
    let size = path.metadata().ok()?.len();
    let mut hash = None;
    std::fs::read_dir(crate::sounds::library_dir()).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name();
        let (id, silent) = song_named(name.to_str()?)?;
        if silent || entry.metadata().ok()?.len() != size {
            return None;
        }
        if hash.is_none() {
            hash = crate::team_library::hash_of(path).ok();
        }
        (hash.is_some() && crate::team_library::hash_of(&entry.path()).ok() == hash).then(|| id.to_owned())
    })
}

pub fn silent_name(video_id: &str) -> String {
    format!("youtube-{video_id}-silent.flac")
}

/// Silence at least `duration_us` long as a FLAC file, which names the song it stands for, so the silences of two
/// songs are never the same file. The same song and length always give the same bytes.
pub fn silence(video_id: &str, duration_us: i64) -> Result<Vec<u8>> {
    ensure!((1..=LONGEST_US).contains(&duration_us), "INVALID_ARGUMENTS: a song lasts at most 12 hours");
    let samples = (duration_us as u64 * RATE).div_ceil(1_000_000);
    let mut out = b"fLaC".to_vec();
    out.extend([0, 0, 0, 34]);
    out.extend((BLOCK as u16).to_be_bytes().repeat(2));
    out.extend([0; 6]);
    let (channels, bits) = (2, 16);
    out.extend((RATE << 44 | (channels - 1) << 41 | (bits - 1) << 36 | samples).to_be_bytes());
    out.extend([0; 16]);
    let text = |text: &str| [&(text.len() as u32).to_le_bytes()[..], text.as_bytes()].concat();
    let comment =
        [text("Nuzky"), 1u32.to_le_bytes().to_vec(), text(&format!("NUZKY_SONG=youtube:{video_id}"))].concat();
    out.push(0x84);
    out.extend(&(comment.len() as u32).to_be_bytes()[1..]);
    out.extend(comment);
    for number in 0..samples.div_ceil(BLOCK) {
        let length = BLOCK.min(samples - number * BLOCK);
        let start = out.len();
        let whole = length == BLOCK;
        out.extend([0xff, 0xf8, if whole { 0xea } else { 0x7a }, 0x18]);
        let mut utf8 = [0; 4];
        out.extend(char::from_u32(number as u32).context("a frame number")?.encode_utf8(&mut utf8).as_bytes());
        if !whole {
            out.extend(((length - 1) as u16).to_be_bytes());
        }
        out.push(crc(&out[start..], 0x07, 8) as u8);
        out.extend([0; 6]);
        out.extend((crc(&out[start..], 0x8005, 16) as u16).to_be_bytes());
    }
    Ok(out)
}

fn crc(bytes: &[u8], polynomial: u32, width: u32) -> u32 {
    bytes.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte) << (width - 8), |crc, _| {
            let out = crc >> (width - 1) & 1;
            ((crc << 1) ^ (out * polynomial)) & ((1 << width) - 1)
        })
    })
}
