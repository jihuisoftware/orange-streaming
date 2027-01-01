//! The room directory holds only a random lookup token. The full bundle
//! lives in one generic password item. No endpoint is used as an attribute.
use super::{CHANGED, INVALID, LIMIT, Result, Snapshot, Store, WRITE};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use zeroize::Zeroizing;

pub(super) const FILE: &str = "publish-targets.keychain";
pub(super) const DENIED: &str = "无法访问本机钥匙串。请检查系统授权、钥匙串状态和目标大小后重试。";
static COMMIT: Mutex<()> = Mutex::new(());

pub(super) trait Vault: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>>;
    fn put(&self, key: &str, data: &[u8]) -> Result<()>;
    fn remove(&self, key: &str) -> Result<()>;
}

#[cfg(target_os = "macos")]
const SERVICE: &str = "Orange Streaming Studio Publish Targets";
#[cfg(target_os = "macos")]
pub(super) struct System;
#[cfg(target_os = "macos")]
impl Vault for System {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        use security_framework::passwords::{PasswordOptions, generic_password};
        match generic_password(PasswordOptions::new_generic_password(SERVICE, key)) {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.code() == security_framework_sys::base::errSecItemNotFound => Ok(None),
            Err(_) => Err(DENIED),
        }
    }
    fn put(&self, key: &str, data: &[u8]) -> Result<()> {
        security_framework::passwords::set_generic_password(SERVICE, key, data).map_err(|_| DENIED)
    }
    fn remove(&self, key: &str) -> Result<()> {
        security_framework::passwords::delete_generic_password(SERVICE, key).map_err(|_| DENIED)
    }
}

pub(super) struct Entry<V> {
    root: PathBuf,
    id: i64,
    vault: V,
}

impl<V: Vault> Entry<V> {
    pub(super) fn new(root: &Path, id: i64, vault: V) -> Self {
        Self {
            root: root.into(),
            id,
            vault,
        }
    }

    fn account(&self, create: bool) -> Result<Option<String>> {
        let path = self.root.join(FILE);
        let mut token = [0u8; 32];
        if crate::profile::exists(&path, false).map_err(|_| INVALID)? {
            let mut file = fs::File::open(&path).map_err(|_| INVALID)?;
            file.read_exact(&mut token).map_err(|_| INVALID)?;
            if file.read(&mut [0u8; 1]).map_err(|_| INVALID)? != 0 {
                return Err(INVALID);
            }
        } else if create {
            getrandom::fill(&mut token).map_err(|_| WRITE)?;
            let mut temp = tempfile::NamedTempFile::new_in(&self.root).map_err(|_| WRITE)?;
            temp.write_all(&token)
                .and_then(|_| temp.as_file().sync_all())
                .map_err(|_| WRITE)?;
            temp.persist_noclobber(&path).map_err(|_| CHANGED)?;
        } else {
            return Ok(None);
        }
        let root = self.root.canonicalize().map_err(|_| INVALID)?;
        let digest = Sha256::new()
            .chain_update(b"orange.studio.publish.mac.v1")
            .chain_update(token)
            .chain_update(self.id.to_le_bytes())
            .chain_update(root.as_os_str().as_encoded_bytes())
            .finalize();
        Ok(Some(format!("{digest:x}")))
    }

    fn read_item(&self, key: &str) -> Result<Option<Snapshot>> {
        let saved = self.vault.get(key)?.map(Zeroizing::new);
        // A system prompt may outlive the room or a restored profile.
        if self.account(false)?.as_deref() != Some(key) {
            return Err(CHANGED);
        }
        let Some(data) = saved else {
            return Ok(None);
        };
        if data.len() > LIMIT {
            return Err(INVALID);
        }
        Ok(Some(Snapshot {
            key: key.to_owned(),
            data,
        }))
    }
}

impl<V: Vault> Store for Entry<V> {
    fn background(&self) -> bool {
        true
    }
    fn snapshot(&self) -> Result<Option<Snapshot>> {
        match self.account(false)? {
            Some(key) => self.read_item(&key),
            None => Ok(None),
        }
    }
    fn decode(&self, saved: &Snapshot) -> Result<Zeroizing<Vec<u8>>> {
        Ok(saved.data.clone())
    }
    fn save(&self, plain: &[u8], previous: Option<&Snapshot>) -> Result<()> {
        let _guard = COMMIT.lock().map_err(|_| CHANGED)?;
        let key = self.account(previous.is_none())?.ok_or(CHANGED)?;
        if self.read_item(&key)?.as_ref() != previous {
            return Err(CHANGED);
        }
        self.vault.put(&key, plain)
    }
    fn delete(&self, previous: &Snapshot) -> Result<()> {
        let _guard = COMMIT.lock().map_err(|_| CHANGED)?;
        if self.snapshot()?.as_ref() != Some(previous) {
            return Err(CHANGED);
        }
        // The non-secret token remains usable after an explicit deletion.
        self.vault.remove(&previous.key)
    }
}
