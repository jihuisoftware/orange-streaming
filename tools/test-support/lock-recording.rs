//! Test-only file lock for an MP4 created inside a disposable test folder.
use serde_json::Value;
use std::{
    fs::{self, File},
    path::Path,
};
pub fn lock_patch(folder: &Path, start: &Value, part: u32) -> File {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::LockFile};
    assert_eq!(start["recording"]["parts"], part);
    let path = Path::new(start["recording"]["path"].as_str().unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(path.parent().unwrap(), folder.canonicalize().unwrap());
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let mut header = [0u8; 2048];
    std::io::Read::read_exact(&mut file, &mut header).unwrap();
    let offset = header
        .windows(4)
        .position(|chunk| chunk == b"mehd")
        .unwrap()
        + 8;
    assert_eq!(&header[offset..offset + 4], &[0; 4]);
    // SAFETY: the test owns the file handle until the failed duration patch.
    // Only the duration patch overlaps these bytes. Appends are unaffected.
    unsafe { LockFile(HANDLE(file.as_raw_handle()), offset as u32, 0, 4, 0).unwrap() };
    file
}
