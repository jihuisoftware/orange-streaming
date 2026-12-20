//! Read-only inspection and recovery into a separate, newly created file.
mod remux;
use super::{Container, mp4};
pub use remux::flv_to_mp4;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Inspection {
    pub container: Container,
    pub file_bytes: u64,
    pub valid_bytes: u64,
    pub frames: u64,
    pub audio_packets: u64,
    pub indexed: bool,
}
impl Inspection {
    pub fn discarded(&self) -> u64 {
        self.file_bytes - self.valid_bytes
    }
}
pub struct Copy {
    pub path: PathBuf,
    pub bytes: u64,
    pub source: Inspection,
}
struct Plan {
    duration: mp4::DurationPatch,
    report: Inspection,
    prefix: u64,
    seek_points: Vec<(u64, u64)>,
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "未找到可恢复的完整视频片段，或文件不是本软件支持的录像格式",
    )
}
fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Do not run recovery against an actively written recording.
        options.share_mode(1);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    #[cfg(unix)]
    file.try_lock_shared()
        .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "录像正在写入或无法锁定"))?;
    Ok(file)
}
fn number(p: &[u8]) -> u32 {
    u32::from_be_bytes(p[..4].try_into().unwrap())
}
fn three(p: &[u8]) -> u32 {
    u32::from_be_bytes([0, p[0], p[1], p[2]])
}
fn read_at<const N: usize>(file: &mut File, at: u64) -> io::Result<[u8; N]> {
    file.seek(SeekFrom::Start(at))?;
    let mut buf = [0; N];
    file.read_exact(&mut buf)?;
    Ok(buf)
}
fn scan_flv(file: &mut File, plan: &mut Plan) -> io::Result<()> {
    if &read_at::<13>(file, 0)? != b"FLV\x01\x05\0\0\0\x09\0\0\0\0" {
        return Err(invalid());
    }
    let mut pos = 13;
    let mut avc = false;
    let mut aac = false;
    let info = &mut plan.report;
    while info.file_bytes - pos >= 17 {
        let tag = read_at::<13>(file, pos)?;
        let size = three(&tag[1..]);
        if !(2..=2 * 1024 * 1024).contains(&size) || tag[8..11] != [0; 3] {
            break;
        }
        let end = pos + 15 + u64::from(size);
        if end > info.file_bytes || number(&read_at::<4>(file, end - 4)?) != size + 11 {
            break;
        }
        match (tag[0], tag[11], tag[12]) {
            (9, 0x17, 0) if size >= 12 => avc = true,
            (8, byte, 0) if byte >> 4 == 10 && size >= 4 => aac = true,
            (9, 0x17 | 0x27, 1)
                if avc && aac && size > 5 && (info.frames > 0 || tag[11] == 0x17) =>
            {
                info.frames += 1
            }
            (8, byte, 1) if aac && byte >> 4 == 10 && size > 2 => info.audio_packets += 1,
            _ => break,
        }
        pos = end;
    }
    plan.prefix = pos;
    info.valid_bytes = pos;
    Ok(())
}

fn child<'a>(src: &mut &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    if src.get(4..8)? != kind {
        return None;
    }
    let size = number(src) as usize;
    let data = src.get(8..size)?;
    *src = &src[size..];
    Some(data)
}
#[derive(Default)]
struct Fragment {
    millis: u64,
    video: u64,
    audio: u64,
    data_len: u64,
    key_time: Option<u64>,
}
// Only accept the bounded single-run tracks emitted by our recorder.
// Check all offsets and sample sizes before committing a moof/mdat pair.
fn fragment(mut src: &[u8], sequence: u32, rate: u32) -> Option<Fragment> {
    let data_start = src.len() as u64 + 16;
    let mfhd = child(&mut src, b"mfhd")?;
    if mfhd.len() != 8 || number(&mfhd[4..]) != sequence {
        return None;
    }
    let mut f = Fragment::default();
    while !src.is_empty() {
        let mut traf = child(&mut src, b"traf")?;
        let head = child(&mut traf, b"tfhd")?;
        let time = child(&mut traf, b"tfdt")?;
        let run = child(&mut traf, b"trun")?;
        if !traf.is_empty()
            || head.len() != 8
            || time.len() != 12
            || run.len() < 12
            || number(head) != 0x20000
            || number(time) != 1 << 24
        {
            return None;
        }
        let id = number(&head[4..]);
        let count = number(&run[4..]) as usize;
        if !(1..=256).contains(&count) || u64::from(number(&run[8..])) != data_start + f.data_len {
            return None;
        }
        let stride = match (id, number(run)) {
            (1, 0x01000f01) if f.video == 0 && f.audio == 0 => {
                f.video = count as u64;
                16
            }
            (2, 0x701) if f.audio == 0 => {
                f.audio = count as u64;
                12
            }
            _ => return None,
        };
        if run.len() != 12 + stride * count {
            return None;
        }
        let mut dts = u64::from_be_bytes(time[4..].try_into().ok()?);
        let scale = if id == 1 { 90000 } else { u64::from(rate) };
        for (i, item) in run[12..].chunks_exact(stride).enumerate() {
            let size = number(&item[4..]);
            if number(item) == 0 || size == 0 || size > 2 * 1024 * 1024 {
                return None;
            }
            f.data_len += u64::from(size);
            dts = dts.checked_add(u64::from(number(item)))?;
            let cts = if id == 1 {
                number(&item[12..]) as i32
            } else {
                0
            };
            let end = dts.saturating_add_signed(i64::from(cts));
            let ms = end.checked_mul(1000)?.div_ceil(scale);
            if ms > u64::from(u32::MAX) {
                return None;
            }
            f.millis = f.millis.max(ms);
            if i == 0 && id == 1 && number(&item[8..]) == 0x02000000 {
                f.key_time = Some(u64::from_be_bytes(time[4..].try_into().ok()?));
            }
        }
    }
    (f.data_len > 0).then_some(f)
}
fn sample_description(mut track: &[u8], video: bool) -> Option<&[u8]> {
    child(&mut track, b"tkhd")?;
    let mut mdia = child(&mut track, b"mdia")?;
    child(&mut mdia, b"mdhd")?;
    child(&mut mdia, b"hdlr")?;
    let mut minf = child(&mut mdia, b"minf")?;
    child(&mut minf, if video { b"vmhd" } else { b"smhd" })?;
    child(&mut minf, b"dinf")?;
    let mut stbl = child(&mut minf, b"stbl")?;
    let mut stsd = child(&mut stbl, b"stsd")?.get(8..)?;
    if video {
        let mut entry = child(&mut stsd, b"avc1")?.get(78..)?;
        child(&mut entry, b"avcC")
    } else {
        let mut entry = child(&mut stsd, b"mp4a")?.get(28..)?;
        let esds = child(&mut entry, b"esds")?;
        esds.get(26..26 + usize::from(*esds.get(25)?))
    }
}
fn valid_header(header: &[u8]) -> Option<(usize, u32)> {
    let mut data = header;
    child(&mut data, b"ftyp")?;
    let mut moov = child(&mut data, b"moov")?;
    child(&mut moov, b"mvhd")?;
    let avcc = sample_description(child(&mut moov, b"trak")?, true)?;
    let asc = sample_description(child(&mut moov, b"trak")?, false)?;
    mp4::matches_header(header, avcc, asc)
}
fn scan_mp4(file: &mut File, plan: &mut Plan) -> io::Result<()> {
    let info = &mut plan.report;
    let head = read_at::<40>(file, 0)?;
    let moov = number(&head[32..]) as u64;
    if number(&head) != 32
        || &head[4..12] != b"ftypiso6"
        || &head[36..] != b"moov"
        || !(400..=131072).contains(&moov)
        || 32 + moov > info.file_bytes
    {
        return Err(invalid());
    }
    let mut pos = 32 + moov;
    let mut seq = 1;
    let mut body = vec![0; pos as usize];
    file.rewind()?;
    file.read_exact(&mut body)?;
    let (offset, rate) = valid_header(&body).ok_or_else(invalid)?;
    plan.duration.offset = offset;
    while info.file_bytes - pos >= 8 {
        let header = read_at::<8>(file, pos)?;
        let size = u64::from(number(&header));
        if &header[4..] == b"mfra" {
            let mut expected = Vec::new();
            mp4::boxes::index(&plan.seek_points, &mut expected);
            if size == expected.len() as u64 && pos + size <= info.file_bytes {
                body.resize(expected.len(), 0);
                file.seek(SeekFrom::Start(pos))?;
                file.read_exact(&mut body)?;
                info.indexed = body == expected;
                if info.indexed {
                    info.valid_bytes = pos + size;
                }
            }
            break;
        }
        if &header[4..] != b"moof"
            || !(16..=8192).contains(&size)
            || pos + size + 8 > info.file_bytes
        {
            break;
        }
        body.resize(size as usize - 8, 0);
        file.read_exact(&mut body)?;
        let Some(f) = fragment(&body, seq, rate) else {
            break;
        };
        let data = read_at::<8>(file, pos + size)?;
        let end = pos + size + 8 + f.data_len;
        if &data[4..] != b"mdat"
            || u64::from(number(&data)) != 8 + f.data_len
            || end > info.file_bytes
        {
            break;
        }
        if info.frames == 0 && f.key_time.is_none() {
            break;
        }
        if let Some(t) = f.key_time
            && plan.seek_points.len() < mp4::MAX_INDEX
        {
            plan.seek_points.push((t, pos));
        }
        info.frames += f.video;
        plan.duration.millis = plan.duration.millis.max(f.millis);
        info.audio_packets += f.audio;
        pos = end;
        info.valid_bytes = end;
        let Some(next) = seq.checked_add(1) else {
            break;
        };
        seq = next;
    }
    plan.prefix = pos;
    Ok(())
}
fn plan(file: &mut File) -> io::Result<Plan> {
    let file_bytes = file.metadata()?.len();
    if file_bytes < 40 {
        return Err(invalid());
    }
    let header = read_at::<8>(file, 0)?;
    let container = if header.starts_with(b"FLV") {
        Container::Flv
    } else if &header[4..] == b"ftyp" {
        Container::Mp4
    } else {
        return Err(invalid());
    };
    let mut plan = Plan {
        duration: Default::default(),
        report: Inspection {
            file_bytes,
            container,
            valid_bytes: 0,
            frames: 0,
            audio_packets: 0,
            indexed: false,
        },
        prefix: 0,
        seek_points: vec![],
    };
    match container {
        Container::Flv => scan_flv(file, &mut plan)?,
        Container::Mp4 => scan_mp4(file, &mut plan)?,
    }
    if plan.report.frames == 0 {
        return Err(invalid());
    }
    Ok(plan)
}
/// Pin an Orange recording and check the header and completed seek index
/// without scanning a multi-hour file. Full structural checks use inspect().
pub fn open_review(path: &Path) -> io::Result<File> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
    {
        return Err(invalid());
    }
    let mut file = open(path)?;
    let size = file.metadata()?.len();
    if size < 64 {
        return Err(invalid());
    }
    let header = read_at::<40>(&mut file, 0)?;
    let tail = read_at::<16>(&mut file, size - 16)?;
    let index = u64::from(number(&tail[12..]));
    if number(&header) != 32
        || &header[4..12] != b"ftypiso6"
        || &header[36..] != b"moov"
        || &tail[4..8] != b"mfro"
        || index < 24
        || index > size - 40
        || &read_at::<8>(&mut file, size - index)?[4..] != b"mfra"
    {
        return Err(invalid());
    }
    Ok(file)
}

pub fn inspect(source: &Path) -> io::Result<Inspection> {
    Ok(plan(&mut open(source)?)?.report)
}

/// Preserve the original even if the destination fills up or an existing
/// recovery name collides. Only publish a fully synced file.
pub fn save_copy(source: &Path, directory: &Path) -> io::Result<Copy> {
    let mut input = open(source)?;
    let plan = plan(&mut input)?;
    input.rewind()?;
    let mut tmp = tempfile::NamedTempFile::new_in(directory)?;
    if io::copy(
        &mut Read::by_ref(&mut input).take(plan.prefix),
        tmp.as_file_mut(),
    )? != plan.prefix
        || input.metadata()?.len() != plan.report.file_bytes
    {
        return Err(io::Error::other("录像仍在变化，请等录制停止后重试"));
    }
    if plan.report.container == Container::Mp4 {
        let mut index = Vec::new();
        mp4::boxes::index(&plan.seek_points, &mut index);
        tmp.write_all(&index)?;
        plan.duration.apply(tmp.as_file_mut())?;
    }
    tmp.as_file().sync_all()?;
    let bytes = tmp.as_file().metadata()?.len();
    let stem = source.file_stem().ok_or_else(invalid)?.to_string_lossy();
    for i in 1..=1000 {
        let path = directory.join(format!(
            "{stem}-recovered-{i}.{}",
            plan.report.container.extension()
        ));
        match tmp.persist_noclobber(&path) {
            Ok(_) => {
                return Ok(Copy {
                    path,
                    bytes,
                    source: plan.report,
                });
            }
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(e.error),
        }
    }
    Err(io::Error::other("恢复副本重名过多，请更换目录"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::mp4::Mux;
    // AVC configuration from the worker's synthetic 720x1280, 30 fps signal.
    const AVC: &[u8] = &[
        0x17, 0, 0, 0, 0, 1, 0x42, 0xc0, 0x1f, 0xff, 0xe1, 0, 26, 0x67, 0x42, 0xc0, 0x1f, 0x95,
        0xa0, 0x2d, 0x02, 0x86, 0xc0, 0x44, 0, 0, 3, 0, 4, 0, 0, 3, 0, 0xf0, 0x36, 0x82, 0x21,
        0x1a, 0x80, 1, 0, 4, 0x68, 0xce, 0x3c, 0x80,
    ];
    const AAC: &[u8] = &[0xaf, 0, 0x11, 0x88];
    const IDR: &[u8] = &[0x17, 1, 0, 0, 0, 0, 0, 0, 2, 0x65, 1];

    #[test]
    fn flv_review_preserves_original_and_only_publishes_complete_copies() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("横屏.flv");
        let prior = tmp.path().join("横屏-review-1.mp4");
        std::fs::write(&prior, b"original").unwrap();
        let mut flv = b"FLV\x01\x05\0\0\0\x09\0\0\0\0".to_vec();
        for (kind, payload) in [(9, AVC), (8, AAC), (9, IDR), (8, &[0xaf, 1, 1])] {
            flv.extend([kind, 0, 0, payload.len() as u8, 0, 0, 0, 0, 0, 0, 0]);
            flv.extend(payload);
            flv.extend(((payload.len() + 11) as u32).to_be_bytes());
        }
        for n in [10, flv.len() - 1] {
            std::fs::write(&source, &flv[..n]).unwrap();
            assert!(flv_to_mp4(&source, tmp.path()).is_err());
            assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 2);
        }
        std::fs::write(&source, &flv).unwrap();
        let copy = flv_to_mp4(&source, tmp.path()).unwrap();
        let report = inspect(&copy.path).unwrap();
        assert!(report.indexed);
        assert_eq!((report.frames, report.audio_packets), (1, 1));
        assert!(open_review(&copy.path).is_ok());
        assert!(open_review(&source).is_err());
        assert_eq!(std::fs::read(prior).unwrap(), b"original");
        assert_eq!(std::fs::read(source).unwrap(), flv);
    }

    #[test]
    fn truncated_media_or_index_does_not_promote_any_partial_box() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("切断.mp4");
        let mut data = vec![];
        let mut mux = Mux::open(AVC, AAC, &mut data).unwrap();
        let header = data.len();
        mux.packet(9, 0, IDR, &mut data).unwrap();
        mux.packet(8, 0, &[0xaf, 1, 1], &mut data).unwrap();
        mux.packet(9, 200, IDR, &mut data).unwrap();
        let first = data.len();
        mux.packet(8, 200, &[0xaf, 1, 1], &mut data).unwrap();
        let duration = mux.finish(&mut data);
        duration.apply(&mut io::Cursor::new(&mut data)).unwrap();
        let index = data.windows(4).rposition(|w| w == b"mfra").unwrap() - 4;
        for n in [
            header,
            first - 1,
            first,
            first + 4,
            index - 1,
            index,
            index + 5,
            data.len() - 1,
            data.len(),
        ] {
            std::fs::write(&file, &data[..n]).unwrap();
            if n < first {
                assert!(inspect(&file).is_err());
                continue;
            }
            let state = inspect(&file).unwrap();
            assert_eq!(state.indexed, n == data.len());
            assert_eq!(state.frames, if n < index { 1 } else { 2 });
            assert_eq!(
                state.valid_bytes as usize,
                if state.indexed {
                    n
                } else if n < index {
                    first
                } else {
                    index
                }
            );
            let copy = save_copy(&file, tmp.path()).unwrap();
            assert!(inspect(&copy.path).unwrap().indexed);
            assert_eq!(std::fs::read(&file).unwrap(), data[..n]);
        }
        let mut bad = data.clone();
        bad[48] ^= 1;
        std::fs::write(&file, &bad).unwrap();
        assert!(inspect(&file).is_err());
        let trun = data.windows(4).position(|w| w == b"trun").unwrap();
        data[trun + 8..trun + 12].fill(255);
        std::fs::write(&file, &data).unwrap();
        assert!(inspect(&file).is_err());
    }
    #[test]
    fn rejects_incompatible_headers_truncated_nals_and_duplicate_dts() {
        let mut output = vec![];
        for len in 0..AVC.len() {
            assert!(Mux::open(&AVC[..len], AAC, &mut output).is_err());
        }
        for audio in [
            &[0xaf, 0, 0, 0],
            &[0xaf, 0, 0x11, 0x80],
            &[0xaf, 0, 0x11, 0x8c],
        ] {
            assert!(Mux::open(AVC, audio, &mut output).is_err());
        }
        assert!(output.is_empty());
        let mut mux = Mux::open(AVC, AAC, &mut output).unwrap();
        assert!(
            mux.packet(9, 0, &IDR[..IDR.len() - 1], &mut output)
                .is_err()
        );
        mux.packet(9, 0, IDR, &mut output).unwrap();
        assert!(mux.packet(9, 0, IDR, &mut output).is_err());
    }
}
