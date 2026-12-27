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
    let layer =
        std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--transparent"));
    let mut input = io::stdin().lock();
    let mut output = io::BufWriter::new(io::stdout().lock());
    let session: Session = serde_json::from_slice(&line(&mut input)?.ok_or("expected session")?)?;
    let character = (|| {
        session.canvases()?;
        session.asset.read()?.load()
    })();
    let character = match character {
        Ok(ch) => {
            writeln!(
                output,
                "{}",
                serde_json::json!({"ready":ch.manifest.name,"gestures":ch.gestures(),"animated":ch.animated(),"format":"RGBA8","report":if ch.report.is_empty(){ch.manifest.attribution.as_str()}else{ch.report.as_str()},
                    "version":if session.additional.is_empty(){1}else{2},"canvases":session.canvases()?,
                    "alpha":if layer{"straight"}else{"opaque"},"credit":ch.required_credit()})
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
    let views = session.canvases()?;
    while let Some(data) = line(&mut input)? {
        let cmd: FrameRequest = serde_json::from_slice(&data)?;
        let pose = cmd.pose()?;
        output.write_all(&cmd.sample_48k.to_le_bytes())?;
        for &[w, h] in &views {
            let frame = if layer {
                character.render_layer(pose, w, h)?
            } else {
                character.render(pose, w, h)?
            };
            output.write_all(frame.as_raw())?;
        }
        output.flush()?;
    }
    Ok(())
}
