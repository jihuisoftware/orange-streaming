//! Existing Windows room format and atomic DPAPI file replacement.
use super::{CHANGED, INVALID, LIMIT, Result, Snapshot, Store, WRITE};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub(super) struct File {
    path: PathBuf,
}

impl File {
    pub(super) fn new(path: &Path) -> Self {
        Self {
            path: path.join("publish-targets.dpapi"),
        }
    }
}
impl Store for File {
    fn background(&self) -> bool {
        false
    }
    fn snapshot(&self) -> Result<Option<Snapshot>> {
        if !crate::profile::exists(&self.path, false).map_err(|_| INVALID)? {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        fs::File::open(&self.path)
            .and_then(|f| f.take(LIMIT as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| INVALID)?;
        if bytes.len() > LIMIT {
            return Err("保存的推流目标文件超过 1 MiB，请先核对本机资料。");
        }
        Ok(Some(Snapshot {
            key: String::new(),
            data: Zeroizing::new(bytes),
        }))
    }

    fn decode(&self, saved: &Snapshot) -> Result<Zeroizing<Vec<u8>>> {
        orange_credentials::transform(&saved.data, false)
            .map(Zeroizing::new)
            .map_err(|_| INVALID)
    }

    fn save(&self, plain: &[u8], previous: Option<&Snapshot>) -> Result<()> {
        let bytes = orange_credentials::transform(plain, true)
            .map_err(|_| "当前 Windows 用户无法加密推流目标")?;
        if bytes.len() > LIMIT {
            return Err("加密后的推流目标过大，无法保存");
        }
        let mut temp =
            tempfile::NamedTempFile::new_in(self.path.parent().ok_or(WRITE)?).map_err(|_| WRITE)?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|_| WRITE)?;
        if self.snapshot()?.as_ref() != previous {
            return Err(CHANGED);
        }
        if previous.is_some() {
            temp.persist(&self.path).map_err(|_| WRITE)?;
        } else {
            temp.persist_noclobber(&self.path).map_err(|_| WRITE)?;
        }
        Ok(())
    }

    fn delete(&self, previous: &Snapshot) -> Result<()> {
        if self.snapshot()?.as_ref() != Some(previous) {
            return Err(CHANGED);
        }
        fs::remove_file(&self.path).map_err(|_| "删除失败，请检查本机资料目录权限")
    }
}
