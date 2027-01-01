use std::{io::Write, path::PathBuf};

use anyhow::{Context, Result, bail};
use nuzky_analysis::{
    AudioSource, SceneParams, SilenceParams, filler_words, loudness_cancellable, program_loudness_cancellable,
    scene_cuts, silences_cancellable, transcribe_by_region,
};

const USAGE: &str = "nuzky-analyze <media> <loudness|silences|scenes|still|beats|words|fillers> [--lang auto|cs|en] [--model path] [--vad-model path] [--cache path] [--names \"Nůžky, Claude Code\"] [--timing-model path] [--transcript path]";

enum Command {
    Loudness,
    Silences,
    Scenes,
    Still,
    Beats,
    Words,
    Fillers,
}

fn main() -> Result<()> {
    // SAFETY: no other thread exists yet.
    unsafe { nuzky_analysis::keep_vulkan_fp32() };
    let mut args = std::env::args().skip(1);
    let media = PathBuf::from(args.next().context(USAGE)?);
    let command = match args.next().as_deref() {
        Some("loudness") => Command::Loudness,
        Some("silences") => Command::Silences,
        Some("scenes") => Command::Scenes,
        Some("still") => Command::Still,
        Some("beats") => Command::Beats,
        Some("words") => Command::Words,
        Some("fillers") => Command::Fillers,
        _ => bail!(USAGE),
    };
    let mut language = "auto".to_owned();
    let mut model = None;
    let mut vad = None;
    let mut cache = None;
    let mut names = Vec::new();
    let mut timing = None;
    let mut known = None;
    while let Some(arg) = args.next() {
        let value = args.next().with_context(|| format!("Missing value for {arg}"))?;
        match arg.as_str() {
            "--lang" => language = value,
            "--model" => model = Some(PathBuf::from(value)),
            "--vad-model" => vad = Some(PathBuf::from(value)),
            "--cache" => cache = Some(PathBuf::from(value)),
            "--transcript" => known = Some(PathBuf::from(value)),
            "--timing-model" => timing = Some(PathBuf::from(value)),
            "--names" => names = value.split(',').map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).collect(),
            _ => bail!("Unknown argument: {arg}\n{USAGE}"),
        }
    }
    let asset = nuzky_engine::media::probe(&media, cache_id(&media)?).context("Probing media")?;
    let cache = cache.unwrap_or_else(|| std::env::temp_dir().join("nuzky-analysis"));
    let known_times = known.is_some();
    let output = match command {
        Command::Loudness => {
            let program = program_loudness_cancellable(&asset, &cache, || false)?;
            serde_json::json!({
                "window_us": 100_000, "rms_dbfs": loudness_cancellable(&asset, &cache, 100_000, || false)?,
                "integrated_lufs": program.integrated_lufs, "true_peak_dbtp": program.true_peak_dbtp,
            })
        }
        Command::Silences => {
            serde_json::to_value(silences_cancellable(&asset, &cache, SilenceParams::default(), || false)?)?
        }
        Command::Still => serde_json::to_value(nuzky_analysis::still_ranges_cancellable(&asset, || false, |_| ())?)?,
        Command::Scenes => serde_json::to_value(scene_cuts(&asset, SceneParams::default())?)?,
        Command::Beats => serde_json::to_value(nuzky_analysis::beats_cancellable(&asset, &cache, || false)?)?,
        Command::Words | Command::Fillers => {
            let mut transcript = match known {
                Some(path) => serde_json::from_slice(&std::fs::read(path)?).context("Reading the transcript")?,
                None => {
                    let model = model
                        .or_else(|| find_model("ggml-small.bin"))
                        .context("Pass --model with a local Whisper model path")?;
                    let vad = vad
                        .or_else(|| model.parent().map(|p| p.join(nuzky_analysis::VAD_MODEL)).filter(|p| p.is_file()))
                        .or_else(|| find_model(nuzky_analysis::VAD_MODEL))
                        .context("Pass --vad-model with a local Silero model path")?;
                    let (mut transcript, regions) = transcribe_by_region(
                        AudioSource::Asset { asset: &asset, cache: &cache },
                        &model,
                        &vad,
                        language.as_str(),
                        &names,
                        || false,
                        |_| {},
                        |_, _| {},
                    )?;
                    // As the app does, which hears again what recognition left out.
                    if let Some(path) = timing.take() {
                        let aligner = nuzky_analysis::Aligner::load(&path)?;
                        nuzky_analysis::align_transcript(
                            &mut transcript,
                            &regions,
                            &asset,
                            &cache,
                            &aligner,
                            None,
                            &model,
                            &names,
                            &|| false,
                            &mut |_| {},
                        )?;
                    }
                    transcript
                }
            };
            if known_times || timing.is_some() {
                let aligner = timing.map(|path| nuzky_analysis::Aligner::load(&path)).transpose()?;
                let words = &mut transcript.words;
                nuzky_analysis::align_to_sound(words, &asset, &cache, aligner.as_ref(), || false, |_| {})?;
            }
            match command {
                Command::Words => serde_json::to_value(transcript)?,
                _ => serde_json::to_value(filler_words(&transcript, &language))?,
            }
        }
    };
    let mut stdout = std::io::stdout().lock();
    serde_json::to_writer(&mut stdout, &output).context("Writing JSON")?;
    writeln!(stdout).context("Writing JSON newline")?;
    Ok(())
}

fn find_model(name: &str) -> Option<PathBuf> {
    Some(nuzky_analysis::models_dir().join(name)).filter(|p| p.is_file()).or_else(|| {
        let p = PathBuf::from("tmp-test/xdg/data/nuzky/models").join(name);
        p.is_file().then_some(p)
    })
}

fn cache_id(path: &std::path::Path) -> Result<String> {
    use std::hash::{Hash, Hasher};
    let path = dunce::canonicalize(path).context("Resolving media path")?;
    let metadata = path.metadata().context("Reading media metadata")?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hash);
    metadata.len().hash(&mut hash);
    metadata.modified().context("Reading media modification time")?.hash(&mut hash);
    Ok(format!("analysis-{:016x}", hash.finish()))
}
