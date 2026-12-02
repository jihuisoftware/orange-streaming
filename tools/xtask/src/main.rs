use orange_program::{Performance, Replay};
use std::error::Error;
use std::path::Path;

fn verify(path: &Path) -> Result<(), Box<dyn Error>> {
    let replay: Replay =
        serde_json::from_reader(std::io::BufReader::new(std::fs::File::open(path)?))?;
    replay.validate()?;
    let encoded = serde_json::to_vec(&replay)?;
    let decoded: Replay = serde_json::from_slice(&encoded)?;
    if decoded != replay {
        return Err("replay changed during serialization".into());
    }
    let mut pose = Performance::default();
    for event in &decoded.events {
        pose.apply(event);
        println!(
            "sample={} active={:?} mouth={}%",
            event.sample,
            pose.active_turn(),
            pose.openness()
        );
    }
    println!(
        "{} samples at {} Hz",
        decoded.duration_samples, decoded.sample_rate
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [command, file] if command == "replay" => verify(Path::new(file)),
        _ => Err("usage: cargo xtask replay <file.json>".into()),
    }
}
