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
        [a,b,exe,driver,out,rest @ ..] if a=="avatar" && b=="verify-blender" && rest.len()<=1 =>blender::verify(Path::new(exe),Path::new(driver),Path::new(out),rest.first().map(Path::new)),
        [a,b,parent] if a=="avatar" && b=="export-blender-kit"=>{
            let path=orange_avatar::authoring::export_kit(Path::new(parent)).map_err(|e|e.to_string())?;
            println!("{}",path.display());Ok(())
        }
        [a,b,file] if a=="avatar" && b=="inspect-glb"=>{
            let (src,_)=orange_avatar::authoring::Source::read(Path::new(file)).map_err(|e|e.to_string())?;
            println!("{}",serde_json::to_string_pretty(&src.report)?);Ok(())
        }
        [a,b,dest] if a=="avatar" && b=="fox-source" => fox_source::generate(Path::new(dest)),
        [cmd,profile,out] if cmd=="notices" =>notices::generate(profile.to_str().ok_or("invalid profile")?,Path::new(out)),
        [cmd] if cmd=="package-beta" => package::beta::package(),
        [cmd,dir] if cmd=="verify-beta" => package::beta::verify(Path::new(dir)),
        [cmd] if cmd=="package-windows" => package::windows(),
        [cmd] if cmd=="package-portable" => package::portable::package(),
        [cmd, dir] if cmd=="verify-portable" => package::portable::verify(Path::new(dir)),
        [cmd] if cmd=="package-windows-signed" => package::signing::package(),
        [cmd, dir] if cmd=="verify-windows-signed" => package::signing::verify(Path::new(dir)),
        [cmd] if cmd=="package-node" => package::node(),
        [a,b,root,seconds] if a=="avatar" && b=="bench" => {
            let seconds:u32=seconds.to_str().ok_or("seconds")?.parse()?;
            if !(1..=86_400).contains(&seconds){return Err("duration must be 1..=86400 seconds".into());}
            let pack=orange_avatar::Pack::open(Path::new(root),Default::default()).map_err(|e|e.to_string())?;
            let actor=pack.load().map_err(|e|e.to_string())?;
            let start=std::time::Instant::now();let mut samples=Vec::new();let mut index=0u64;let mut skipped=0u64;
            while index<u64::from(seconds)*25{
                let target=start+std::time::Duration::from_millis(index*40);
                std::thread::sleep(target.saturating_duration_since(std::time::Instant::now()));
                let began=std::time::Instant::now();
                let pose=orange_avatar::Pose{time_ms:index*40,greeting_strength:None,greeting_ms:(index%200*40)as u32,mouth:(index.wrapping_mul(7)%101) as u8,blink:index%90<3,greeting:index%200<35};
                std::hint::black_box(actor.render(pose,1280,720).map_err(|e|e.to_string())?);
                samples.push(began.elapsed().as_micros() as u64);
                let next=(start.elapsed().as_millis() as u64/40).max(index+1).min(u64::from(seconds)*25);
                skipped+=next-index-1;index=next;
            }
            samples.sort_unstable();
            let n=samples.len();
            println!("{}",serde_json::json!({"id":actor.manifest.id,"digest":pack.digest(),"width":1280,"height":720,"seconds":seconds,"frames":n,"skipped":skipped,
                "render_us_p50":samples[(n*50).div_ceil(100)-1],"render_us_p95":samples[(n*95).div_ceil(100)-1],"max_us":samples[n-1]}));
            Ok(())
        }
        [a,b,root] if a=="avatar" && b=="check" => {
            let pack=orange_avatar::Pack::open(Path::new(root),Default::default()).map_err(|e|e.to_string())?;
            let ch=pack.load().map_err(|e|e.to_string())?;
            println!("{} {} {} {}\n{}",ch.manifest.id,ch.manifest.version,ch.manifest.name,pack.digest(),ch.report);
            Ok(())
        }
        [a,b,root,mouth,file] if a=="avatar" && b=="render" =>{
            let mouth:u8=mouth.to_str().ok_or("invalid mouth")?.parse()?;
            if mouth>100 {return Err("mouth must be 0..100".into());}
            let pack=orange_avatar::Pack::open(Path::new(root),Default::default()).map_err(|e|e.to_string())?;
            let pose=orange_avatar::Pose {mouth,..Default::default()};
            pack.load().and_then(|c|c.render(pose,1280,720)).map_err(|e|e.to_string())?.save(Path::new(file))?;
            Ok(())
        }
        [a, b, root] if a == "avatar" && b == "generate-samples" => {
            character_samples::generate(Path::new(root))
        }
        [command, file] if command == "replay" => verify(Path::new(file)),
        _ => Err("usage: cargo xtask notices PROFILE OUTPUT_DIRECTORY | package-beta | verify-beta TARGET_DIRECTORY | package-windows | package-portable | verify-portable DIR | package-node | package-windows-signed | verify-windows-signed DIR | replay FILE | avatar check PACK | avatar inspect-glb MODEL.glb | avatar render PACK MOUTH IMAGE | avatar bench PACK SECONDS | avatar export-blender-kit PARENT | avatar verify-blender BLENDER EXPORT_DRIVER NEW_DIRECTORY | avatar fox-source OUTPUT.glb | avatar generate-samples DIRECTORY".into()),
    }
}
mod blender;
mod character_samples;
mod fox_source;
mod glb;
mod notices;
mod package;
