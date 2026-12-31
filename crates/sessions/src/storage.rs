//! Shared recording directory checks. May block on removable media. Always
//! run off the UI and encoding threads.
use orange_program::recording::{Fault, Recording};
#[cfg(windows)]
pub fn available(dir: &std::path::Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let dir = orange_program::local_media::directory(dir).ok()?;
    let mut free = 0;
    unsafe {
        GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut free), None, None).ok()?;
    }
    Some(free)
}
#[cfg(target_os = "macos")]
pub fn available(dir: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // statvfs initializes the structure only on success.
    if unsafe { libc::statvfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    let stat = unsafe { stat.assume_init() };
    stat.f_frsize.checked_mul(stat.f_bavail as u64)
}
#[cfg(not(any(windows, target_os = "macos")))]
pub fn available(_: &std::path::Path) -> Option<u64> {
    None
}
pub fn check_directory(spec: &Recording) -> Result<Option<u64>, &'static str> {
    use std::io::Write;
    let path = &spec.directory;
    if !path.is_dir() {
        return Err("录像目录不存在，请重新选择目录");
    }
    let free = available(path);
    spec.check_space(free).map_err(Fault::label)?;
    let mut probe = tempfile::Builder::new()
        .prefix(".orange-check-")
        .tempfile_in(orange_program::local_media::directory(path).map_err(|_| "无法定位录像目录")?)
        .map_err(|_| "录像目录不可写，请检查目录权限")?;
    probe
        .write_all(b"Orange Streaming")
        .and_then(|()| probe.as_file().sync_all())
        .map_err(|_| "录像目录试写失败，请检查磁盘空间与权限")?;
    probe
        .close()
        .map_err(|_| "无法清理录像目录中的临时检查文件，请检查目录权限")?;
    Ok(free)
}
