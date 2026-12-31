//! Preserve encoded packets. Only write a user-requested MP4 copy after
//! reading the entire FLV and successfully finalizing its fragment index.
use super::*;

pub fn flv_to_mp4(source: &Path, directory: &Path) -> io::Result<Copy> {
    let input = open(source)?;
    let total = input.metadata()?.len();
    let mut reader = io::BufReader::new(input);
    let mut header = [0; 13];
    reader.read_exact(&mut header)?;
    if &header != b"FLV\x01\x05\0\0\0\x09\0\0\0\0" {
        return Err(invalid());
    }
    let mut left = total.checked_sub(13).ok_or_else(invalid)?;
    let mut result = Inspection {
        container: Container::Flv,
        file_bytes: total,
        valid_bytes: total,
        frames: 0,
        audio_packets: 0,
        indexed: false,
        legacy_aac_timing: false,
        timing: Timing::default(),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(crate::local_media::directory(directory)?)?;
    let (mut video, mut audio) = (Vec::new(), Vec::new());
    let mut mux = None;
    let mut scan = timing::Scan::default();
    let mut data = vec![];
    let mut output = vec![];
    while left > 0 {
        let mut tag = [0; 11];
        reader.read_exact(&mut tag)?;
        let n = three(&tag[1..4]);
        left = left.checked_sub(u64::from(n) + 15).ok_or_else(invalid)?;
        if !(2..=2 * 1024 * 1024).contains(&n) || tag[8..] != [0, 0, 0] {
            return Err(invalid());
        }
        let time = u32::from_be_bytes([tag[7], tag[4], tag[5], tag[6]]);
        data.resize(n as usize, 0);
        reader.read_exact(&mut data)?;
        let mut trailer = [0; 4];
        reader.read_exact(&mut trailer)?;
        if number(&trailer) != n + 11 {
            return Err(invalid());
        }
        match (tag[0], data[1]) {
            (9, 0) if video.is_empty() && n <= 65536 => video.clone_from(&data),
            (8, 0) if audio.is_empty() && n <= 65536 => audio.clone_from(&data),
            (kind @ (8 | 9), 1) => {
                if mux.is_none() {
                    scan.configure(mp4::audio_format(&audio).ok().map(|f| f.0));
                    mux = Some(
                        mp4::Mux::open(&video, &audio, &mut output).map_err(io::Error::other)?,
                    );
                }
                mux.as_mut()
                    .ok_or_else(invalid)?
                    .packet(kind, time, &data, &mut output)
                    .map_err(io::Error::other)?;
                scan.flv(kind, time, &data);
                if kind == 9 {
                    result.frames += 1;
                } else {
                    result.audio_packets += 1;
                }
                tmp.write_all(&output)?;
                output.clear();
            }
            _ => return Err(invalid()),
        }
    }
    if result.frames == 0
        || result.audio_packets == 0
        || reader.get_ref().metadata()?.len() != total
    {
        return Err(invalid());
    }
    result.timing = scan.finish(true);
    let patch = mux.ok_or_else(invalid)?.finish(&mut output);
    tmp.write_all(&output)?;
    patch.apply(tmp.as_file_mut())?;
    tmp.as_file().sync_all()?;
    let bytes = tmp.as_file().metadata()?.len();
    let stem = source.file_stem().ok_or_else(invalid)?.to_string_lossy();
    for i in 1..=1000 {
        let path = directory.join(format!("{stem}-review-{i}.mp4"));
        match tmp.persist_noclobber(crate::local_media::destination(&path)?) {
            Ok(_) => {
                return Ok(Copy {
                    path,
                    bytes,
                    source: result,
                });
            }
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(e.error),
        }
    }
    Err(io::Error::other("回放副本重名过多，请更换目录"))
}
