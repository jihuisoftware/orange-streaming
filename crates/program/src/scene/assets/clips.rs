use super::{Digest, File, ImageStore, Path, PathBuf, Read, Sha256, Write, fs};
use crate::scene::media::{Format, MediaFile};
use std::io::{self, Seek};

pub(super) const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
pub(super) const MAX_PACKAGE_MEDIA: u64 = 4 * 1024 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

fn check_header(format: Format, head: &[u8]) -> Result<()> {
    let valid = match format {
        Format::Mp4 | Format::M4a => head.get(4..8) == Some(b"ftyp"),
        Format::Mp3 => head.starts_with(b"ID3") || (head[0] == 0xff && head[1] & 0xe0 == 0xe0),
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

impl ImageStore {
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
        tempfile::NamedTempFile::new_in(folder).map_err(|_| "无法写入媒体库")
    }
    pub(super) fn publish_clip(&self, key: &MediaFile, tmp: tempfile::NamedTempFile) -> Result<()> {
        let path = self.media_path(key)?;
        if path.exists() && self.open_clip(key).is_ok() {
            return Ok(());
        }
        tmp.as_file().sync_all().map_err(|_| "媒体文件写入未完成")?;
        tmp.persist(path).map_err(|_| "无法保存媒体文件")?;
        Ok(())
    }
    pub fn import_clip(&self, path: &Path) -> Result<MediaFile> {
        let format = Format::from_path(path)?;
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
