//! `nuzky gallery`: the looks other people shared, by the rules of the app's Gallery, and the checks their authors run.
use std::path::Path;

use anyhow::{Result, bail};
use nuzky_mcp::{gallery_author, plugin_gallery, plugins};

pub const USAGE: &str =
    "  nuzky gallery                           the effects, transitions and colour looks of the gallery, as JSON
  nuzky gallery install <plugin id>
      adds one to this computer after checking every file; one with a script or in another version than you have is
      installed in the app only
  nuzky gallery prepare <plugin folder> [--picture <image>] [--picture <image>]
      draws the picture of each of its effects, transitions and colour looks, over your picture when given (a
      transition goes from the first to the second), and checks the folder as the gallery does
  nuzky gallery index <gallery repository> <commit>
      checks every plugin of the repository and writes its index.json, whose files are those of the commit
";

pub fn run(args: &[&str]) -> Result<()> {
    match args {
        [] => {
            let looks = plugin_gallery::looks(&plugin_gallery::fetch()?, &plugins::dir()?);
            println!("{}", serde_json::to_string_pretty(&looks)?);
        }
        ["install", id] => {
            let added = plugin_gallery::install_looks(&plugin_gallery::fetch()?, id, &plugins::dir()?, || false)?;
            println!("{}", serde_json::to_string_pretty(&plugin_gallery::brief(&added))?);
        }
        ["prepare", folder, rest @ ..] => {
            let mut pictures = Vec::new();
            for pair in rest.chunks(2) {
                match pair {
                    ["--picture", picture] if pictures.len() < 2 => pictures.push(Path::new(*picture)),
                    _ => bail!("Usage:\n{USAGE}"),
                }
            }
            for made in gallery_author::prepare(Path::new(folder), &pictures)? {
                println!("Wrote {made}");
            }
            println!("The gallery takes this folder.");
        }
        ["index", repo, commit] => {
            let index = gallery_author::index(Path::new(repo), commit)?;
            std::fs::write(Path::new(repo).join("index.json"), index)?;
            println!("Wrote index.json");
        }
        _ => bail!("Usage:\n{USAGE}"),
    }
    Ok(())
}
