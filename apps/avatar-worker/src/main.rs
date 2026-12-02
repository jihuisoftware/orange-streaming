use orange_avatar::{FrameRequest, Result, Session};
use std::io::{self, BufRead, Read, Write};

fn line(input: &mut impl BufRead) -> Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    let n = input.take(16_385).read_until(b'\n', &mut data)?;
    if n == 0 {
        return Ok(None);
    }
    if n > 16_384 || data.last() != Some(&b'\n') {
        return Err("invalid renderer message".into());
    }
    Ok(Some(data))
}

fn main() -> Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::BufWriter::new(io::stdout().lock());
    let session: Session = serde_json::from_slice(&line(&mut input)?.ok_or("expected session")?)?;
    let character = (|| {
        if session.width == 0
            || session.height == 0
            || u64::from(session.width) * u64::from(session.height) > 4096 * 2160
        {
            return Err("invalid renderer dimensions".into());
        }
        session.asset.read()?.load()
    })();
    let character = match character {
        Ok(ch) => {
            writeln!(
                output,
                "{}",
                serde_json::json!({"ready":ch.manifest.name,"animated":ch.animated(),"format":"RGBA8","version":1})
            )?;
            ch
        }
        Err(e) => {
            writeln!(output, "{}", serde_json::json!({"error":e.to_string()}))?;
            output.flush()?;
            return Err(e);
        }
    };
    output.flush()?;
    while let Some(data) = line(&mut input)? {
        let cmd: FrameRequest = serde_json::from_slice(&data)?;
        let frame = character.render(cmd.pose()?, session.width, session.height)?;
        output.write_all(&cmd.sample_48k.to_le_bytes())?;
        output.write_all(frame.as_raw())?;
        output.flush()?;
    }
    Ok(())
}
