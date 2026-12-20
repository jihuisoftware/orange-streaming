//! Unix-domain stream endpoints live in a per-user private directory. A
//! nonblocking file lock elects the only process allowed to replace a stale
//! socket. A busy socket, foreign owner or ordinary file is never removed.
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io,
    os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tokio::net::{UnixListener, UnixStream};
pub(super) type Server = UnixStream;
pub(super) type Client = UnixStream;

fn uid() -> u32 {
    unsafe { libc::geteuid() }
}
fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}
fn directory() -> io::Result<PathBuf> {
    // macOS sockaddr_un.sun_path has 104 bytes. A user-specific TMPDIR can
    // be longer than that before adding the opaque source name.
    let root = PathBuf::from(format!("/tmp/orange-sc-{}", uid()));
    match DirBuilder::new().mode(0o700).create(&root) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = root.symlink_metadata()?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o077 != 0 {
        return Err(denied());
    }
    Ok(root)
}
fn path(name: &str) -> io::Result<PathBuf> {
    if name.len() != 64 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(directory()?.join(name))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity(u64, u64);
fn identity(m: &fs::Metadata) -> Identity {
    Identity(m.dev(), m.ino())
}
fn same(path: &Path, id: Identity) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| identity(&m) == id && m.uid() == uid())
}
struct Lease {
    path: PathBuf,
    id: Identity,
    _file: File,
}
impl Lease {
    fn new(path: PathBuf) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        file.try_lock().map_err(|_| io::ErrorKind::AddrInUse)?;
        let meta = file.metadata()?;
        let id = identity(&meta);
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.mode() & 0o077 != 0
            || meta.len() != 0
            || !same(&path, id)
        {
            return Err(denied());
        }
        Ok(Self {
            path,
            id,
            _file: file,
        })
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if same(&self.path, self.id) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
pub(super) struct Listener {
    socket: UnixListener,
    path: PathBuf,
    id: Identity,
    _lease: Lease,
}
impl Listener {
    pub async fn bind(name: &str) -> io::Result<Self> {
        let path = path(name)?;
        let lease = Lease::new(path.with_extension("lock"))?;
        match path.symlink_metadata() {
            Ok(m) if m.file_type().is_socket() && m.uid() == uid() && m.nlink() == 1 => {
                // Only reclaim an endpoint that positively refused a local
                // connection. A timeout or an unrecognised error is not proof
                // that the listener has stopped.
                let connection = tokio::time::timeout(
                    std::time::Duration::from_millis(250),
                    UnixStream::connect(&path),
                )
                .await;
                if !matches!(connection,Ok(Err(ref e)) if e.kind()==io::ErrorKind::ConnectionRefused)
                    || !same(&path, identity(&m))
                {
                    return Err(io::ErrorKind::AddrInUse.into());
                }
                fs::remove_file(&path)?;
            }
            Ok(_) => return Err(denied()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let socket = UnixListener::bind(&path)?;
        let id = identity(&path.symlink_metadata()?);
        let listener = Self {
            socket,
            path,
            id,
            _lease: lease,
        };
        fs::set_permissions(&listener.path, fs::Permissions::from_mode(0o600))?;
        Ok(listener)
    }
    pub async fn accept(&mut self) -> io::Result<Option<Server>> {
        let (pipe, _) = self.socket.accept().await?;
        Ok(pipe
            .peer_cred()
            .is_ok_and(|cred| cred.uid() == uid())
            .then_some(pipe))
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        if same(&self.path, self.id) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
pub(super) async fn open(name: &str) -> io::Result<Client> {
    let socket = path(name)?;
    let m = socket.symlink_metadata()?;
    if !m.file_type().is_socket() || m.uid() != uid() {
        return Err(denied());
    }
    let pipe = UnixStream::connect(socket).await.map_err(|e| {
        if e.kind() == io::ErrorKind::ConnectionRefused {
            io::Error::from(io::ErrorKind::NotFound)
        } else {
            e
        }
    })?;
    if pipe.peer_cred()?.uid() != uid() {
        return Err(denied());
    }
    Ok(pipe)
}
pub(super) fn busy(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::WouldBlock
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    fn name() -> String {
        let key = super::super::nonce().unwrap();
        key.into_iter().map(|v| format!("{v:02x}")).collect()
    }
    #[tokio::test]
    async fn socket_is_private_recovers_stale_nodes_and_removes_its_own_endpoint() {
        let name = name();
        let addr = path(&name).unwrap();
        assert!(addr.as_os_str().len() < 104);
        assert_eq!(addr.parent().unwrap().metadata().unwrap().mode() & 0o077, 0);
        // A dropped Unix listener normally leaves its socket on disk.
        let stale = UnixListener::bind(&addr).unwrap();
        drop(stale);
        let mut owner = Listener::bind(&name).await.unwrap();
        assert_eq!(addr.symlink_metadata().unwrap().mode() & 0o077, 0);
        assert!(Listener::bind(&name).await.is_err());
        let client = open(&name).await.unwrap();
        let peer = owner.accept().await.unwrap().unwrap();
        assert_eq!(peer.peer_cred().unwrap().uid(), uid());
        drop((client, peer, owner));
        assert!(!addr.exists());
        assert!(!addr.with_extension("lock").exists());
    }
    #[tokio::test]
    async fn an_existing_live_socket_is_never_displaced() {
        let name = name();
        let addr = path(&name).unwrap();
        let original = UnixListener::bind(&addr).unwrap();
        let id = identity(&addr.symlink_metadata().unwrap());
        assert!(Listener::bind(&name).await.is_err());
        assert!(same(&addr, id));
        drop(original);
        fs::remove_file(addr).unwrap();
    }
    #[tokio::test]
    async fn never_follow_links_or_replace_data_at_an_endpoint() {
        let name = name();
        let addr = path(&name).unwrap();
        let sentinel = b"retain this file";
        let mut file = File::create_new(&addr).unwrap();
        std::io::Write::write_all(&mut file, sentinel).unwrap();
        assert!(Listener::bind(&name).await.is_err());
        assert!(open(&name).await.is_err());
        assert_eq!(fs::read(&addr).unwrap(), sentinel);
        drop(file);
        fs::remove_file(&addr).unwrap();
        let data = tempfile::NamedTempFile::new().unwrap();
        for entry in [&addr, &addr.with_extension("lock")] {
            symlink(data.path(), entry).unwrap();
            assert!(Listener::bind(&name).await.is_err());
            assert!(entry.symlink_metadata().unwrap().is_symlink());
            fs::remove_file(entry).unwrap();
        }
        assert!(data.path().exists());
        assert!(path("../invalid").is_err());
    }
    #[tokio::test]
    async fn shutdown_does_not_remove_replaced_socket_path() {
        let name = name();
        let addr = path(&name).unwrap();
        let old = Listener::bind(&name).await.unwrap();
        fs::remove_file(&addr).unwrap();
        let replacement = File::create_new(&addr).unwrap();
        drop(old);
        assert!(addr.is_file());
        drop(replacement);
        fs::remove_file(addr).unwrap();
    }
}
