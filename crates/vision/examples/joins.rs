use std::sync::atomic::AtomicBool;
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let project: nuzky_engine::Project = serde_json::from_slice(&std::fs::read(&args[1])?)?;
    let mut times: Vec<i64> = args[3..].iter().map(|t| t.parse().unwrap()).collect();
    if times.is_empty() {
        times = project.tracks[0].clips.iter().skip(1).map(|c| c.start_us).collect();
    }
    let started = std::time::Instant::now();
    let joins = nuzky_vision::joins::joins(&project, &times, args[2].as_ref(), &AtomicBool::new(false), &mut |_| {})?;
    eprintln!("{} joins {:?}", joins.len(), started.elapsed());
    println!("{}", serde_json::to_string(&joins)?);
    Ok(())
}
