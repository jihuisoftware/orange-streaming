//! Rebuild old Orange MP4 headers when saving a separate recovery copy.
//! Media data stays byte-for-byte identical, including DTS gaps, signed
//! composition offsets and short final fragments. Never edit the input.
use super::*;

fn grow(body: &mut [u8], pos: usize, extra: u32) -> io::Result<()> {
    let field = body.get_mut(pos..pos + 4).ok_or_else(invalid)?;
    let value = number(field).checked_add(extra).ok_or_else(invalid)?;
    field.copy_from_slice(&value.to_be_bytes());
    Ok(())
}

pub(super) fn upgrade(input: &mut File, source: &Plan, out: &mut File) -> io::Result<()> {
    let (old, mut body) = read_init(input, source.prefix)?;
    if !old.legacy {
        return Err(invalid());
    }
    let mut pos = body.len() as u64;
    let (video, audio) = descriptions(&body).ok_or_else(invalid)?;
    let (new, init) = mp4::header_for(video, audio, false).ok_or_else(invalid)?;
    out.write_all(&init)?;
    let mut index = Vec::with_capacity(source.seek_points.len());
    let mut sequence = 1_u32;
    let mut scan = timing::Scan::default();
    scan.configure(Some(old.rate));
    while pos < source.prefix {
        let head = read_at::<8>(input, pos)?;
        let size = number(&head);
        if &head[4..] != b"moof" || !(16..=8192).contains(&size) {
            return Err(invalid());
        }
        body.resize(size as usize - 8, 0);
        input.read_exact(&mut body)?;
        let f = fragment(&body, sequence, &old, &mut scan, |_| {}).ok_or_else(invalid)?;
        let data = pos + u64::from(size);
        let len = 8 + f.data_len;
        if data + len > source.prefix {
            return Err(invalid());
        }
        let mdat = read_at::<8>(input, data)?;
        if &mdat[4..] != b"mdat" || u64::from(number(&mdat)) != len {
            return Err(invalid());
        }
        if let Some(time) = f.key_time
            && index.len() < mp4::MAX_INDEX
        {
            index.push((time, out.stream_position()?));
        }
        if f.audio > 0 {
            // The validated audio traf is always last. Appending a box
            // moves the payload of *both* runs relative to the moof base.
            let group = mp4::boxes::audio_group(f.audio as u32);
            let extra = group.len() as u32;
            grow(&mut body, f.audio_traf, extra)?;
            for field in f.data_offsets.into_iter().flatten() {
                grow(&mut body, field, extra)?;
            }
            body.extend_from_slice(&group);
        }
        out.write_all(&(8 + body.len() as u32).to_be_bytes())?;
        out.write_all(b"moof")?;
        out.write_all(&body)?;
        out.write_all(&mdat)?;
        if io::copy(&mut Read::by_ref(input).take(f.data_len), out)? != f.data_len {
            return Err(invalid());
        }
        pos = data + len;
        sequence = sequence.checked_add(1).ok_or_else(invalid)?;
    }
    body.clear();
    mp4::boxes::index(&index, &mut body);
    out.write_all(&body)?;
    mp4::DurationPatch {
        offset: new.duration,
        millis: source.duration.millis,
    }
    .apply(out)?;
    let check = plan(out, &mut || false)?;
    if check.report.legacy_aac_timing
        || !check.report.indexed
        || check.report.discarded() != 0
        || check.report.frames != source.report.frames
        || check.report.audio_packets != source.report.audio_packets
        || check.report.timing != source.report.timing
    {
        return Err(invalid());
    }
    Ok(())
}
