use super::{Digest, File, ImageStore, Path, PathBuf, Read, Sha256, Write, fs};
use crate::scene::media::{Format, MediaFile};
use crate::scene::subtitles::{MAX_BYTES, Track};
use std::io::{self, Seek};

pub(super) const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
pub(super) const MAX_PACKAGE_MEDIA: u64 = 4 * 1024 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

fn check_header(format: Format, head: &[u8]) -> Result<()> {
    let valid = match format {
        Format::Mp4 | Format::M4a => head.get(4..8) == Some(b"ftyp"),
        Format::Mp3 => head.starts_with(b"ID3") || (head[0] == 0xff && head[1] & 0xe0 == 0xe0),
        Format::Srt => false,
        Format::Wav => head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WAVE"),
    };
    valid.then_some(()).ok_or("文件头与媒体格式不符")
}

// Stream to the destination while hashing. No whole-file buffer even on import.
pub(super) fn transfer(
    src: &mut impl Read,
    dst: &mut impl Write,
    size: u64,
    format: Format,
) -> Result<MediaFile> {
    if !(12..=MAX_FILE).contains(&size) {
        return Err("媒体文件过小或超过 2 GiB");
    }
    if format == Format::Srt {
        let (data, _) = read_srt(src, size)?;
        dst.write_all(&data).map_err(|_| "写入字幕文件失败")?;
        return Ok(MediaFile {
            digest: format!("{:x}", Sha256::digest(&data)),
            format,
        });
    }
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    let mut left = size;
    while left != 0 {
        let n = left.min(buf.len() as u64) as usize;
        src.read_exact(&mut buf[..n])
            .map_err(|_| "媒体文件不完整")?;
        if left == size {
            check_header(format, &buf[..n])?;
        }
        hash.update(&buf[..n]);
        dst.write_all(&buf[..n])
            .map_err(|_| "写入媒体失败，请检查磁盘空间")?;
        left -= n as u64;
    }
    Ok(MediaFile {
        digest: format!("{:x}", hash.finalize()),
        format,
    })
}

fn read_srt(src: &mut impl Read, size: u64) -> Result<(Vec<u8>, Track)> {
    if size > MAX_BYTES as u64 {
        return Err("SRT 字幕不能超过 1 MiB");
    }
    let mut data = vec![0; size as usize];
    src.read_exact(&mut data)
        .map_err(|_| "无法完整读取字幕文件")?;
    let track = Track::parse(&data)?;
    Ok((data, track))
}
impl ImageStore {
    pub(super) fn load_subtitles(&self, file: &MediaFile) -> Result<Track> {
        if file.format != Format::Srt {
            return Err("字幕文件格式无效");
        }
        let mut input =
            File::open(self.media_path(file)?).map_err(|_| "缺少字幕文件，请重新选择字幕")?;
        let size = input.metadata().map_err(|_| "无法读取字幕大小")?.len();
        let (data, track) = read_srt(&mut input, size)?;
        if format!("{:x}", Sha256::digest(&data)) != file.digest
            || !matches!(input.read(&mut [0]), Ok(0))
        {
            return Err("字幕内容已变化，请重新导入");
        }
        Ok(track)
    }
    pub fn import_subtitles(&self, path: &Path) -> Result<MediaFile> {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("srt"))
        {
            return Err("请选择 SRT 字幕文件");
        }
        self.import_asset(path, Format::Srt)
    }
    pub fn media_path(&self, key: &MediaFile) -> Result<PathBuf> {
        key.validate()?;
        Ok(self
            .0
            .join("media")
            .join(format!("{}.{}", key.digest, key.format.extension())))
    }
    pub(super) fn staging(&self) -> Result<tempfile::NamedTempFile> {
        let folder = self.0.join("media");
        fs::create_dir_all(&folder).map_err(|_| "无法创建媒体库")?;
        crate::local_media::directory(&folder)
            .and_then(tempfile::NamedTempFile::new_in)
            .map_err(|_| "无法写入媒体库")
    }
    pub(super) fn publish_clip(&self, key: &MediaFile, tmp: tempfile::NamedTempFile) -> Result<()> {
        let path = self.media_path(key)?;
        if path.exists() && self.open_clip(key).is_ok() {
            return Ok(());
        }
        tmp.as_file().sync_all().map_err(|_| "媒体文件写入未完成")?;
        let dest = crate::local_media::destination(&path).map_err(|_| "无法定位媒体库")?;
        tmp.persist(dest).map_err(|_| "无法保存媒体文件")?;
        Ok(())
    }
    pub fn import_clip(&self, path: &Path) -> Result<MediaFile> {
        self.import_asset(path, Format::from_path(path)?)
    }
    fn import_asset(&self, path: &Path, format: Format) -> Result<MediaFile> {
        let mut src = File::open(path).map_err(|_| "无法打开媒体文件")?;
        let size = src.metadata().map_err(|_| "无法读取媒体文件大小")?.len();
        let mut tmp = self.staging()?;
        let key = transfer(&mut src, &mut tmp, size, format)?;
        if !matches!(src.read(&mut [0]), Ok(0)) {
            return Err("导入期间文件发生变化");
        }
        self.publish_clip(&key, tmp)?;
        Ok(key)
    }
    /// Hold the checked file open throughout playback to keep the same bytes
    /// available for looping and restarting, even if the draft is edited.
    pub fn open_clip(&self, key: &MediaFile) -> Result<File> {
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            opts.share_mode(1); // FILE_SHARE_READ
        }
        let mut src = opts
            .open(self.media_path(key)?)
            .map_err(|_| "媒体素材缺失，请重新选择文件")?;
        let size = src.metadata().map_err(|_| "无法读取媒体文件大小")?.len();
        if transfer(&mut src, &mut io::sink(), size, key.format)? != *key {
            return Err("媒体内容已变化，请重新导入");
        }
        src.rewind().map_err(|_| "无法定位文件起点")?;
        Ok(src)
    }
}
