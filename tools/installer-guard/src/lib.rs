//! Read-only check for an active local Orange Streaming installation.
//! Never send a shutdown/restart request or access user recordings.
#![cfg(windows)]

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSTALL_FAILURE, ERROR_MORE_DATA, ERROR_SUCCESS},
    Storage::FileSystem::GetDriveTypeW,
    System::{ApplicationInstallationAndServicing::*, RestartManager::*},
};

const PROGRAMS: [&str; 4] = [
    "orange-streaming.exe",
    "orange-avatar-worker.exe",
    "orange-media-worker.exe",
    "orange-team-server.exe",
];
type Result<T> = std::result::Result<T, ()>;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: a Session is constructed only after RmStartSession succeeds.
        unsafe {
            RmEndSession(self.0);
        }
    }
}

fn local(folder: &Path) -> bool {
    let mut parts = folder.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir)
        || !parts.all(|part| matches!(part, Component::Normal(_)))
    {
        return false;
    }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive root is a terminated UTF-16 string. Only fixed,
    // removable and RAM drives are local installation targets.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

fn busy(folders: &[PathBuf]) -> Result<bool> {
    let mut paths = Vec::new();
    for folder in folders {
        if !local(folder) {
            return Err(());
        }
        for name in PROGRAMS {
            let path = folder.join(name);
            match fs::symlink_metadata(&path) {
                Ok(m) if m.is_file() && !m.is_symlink() => paths.push(wide(path.as_os_str())),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                _ => return Err(()),
            }
        }
    }
    if paths.is_empty() {
        return Ok(false);
    }
    let names = paths.iter().map(|p| p.as_ptr()).collect::<Vec<_>>();
    let mut id = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: all strings live across registration. RmGetList is a count-only
    // query with zero available entries. Never enumerate unrelated processes.
    unsafe {
        if RmStartSession(&mut id, 0, key.as_mut_ptr()) != ERROR_SUCCESS {
            return Err(());
        }
        let session = Session(id);
        if RmRegisterResources(
            session.0,
            names.len() as u32,
            names.as_ptr(),
            0,
            null(),
            0,
            null(),
        ) != ERROR_SUCCESS
        {
            return Err(());
        }
        let (mut needed, mut available, mut reasons) = (0, 0, 0);
        match RmGetList(
            session.0,
            &mut needed,
            &mut available,
            null_mut(),
            &mut reasons,
        ) {
            ERROR_MORE_DATA => Ok(true),
            ERROR_SUCCESS => Ok(needed != 0 || reasons != 0),
            _ => Err(()),
        }
    }
}

fn directory(handle: MSIHANDLE, previous: bool) -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let mut capacity = buffer.len() as u32;
    // SAFETY: the custom action runs after costing and receives an MSI
    // session handle. Both APIs write at most capacity UTF-16 units.
    let status = unsafe {
        if previous {
            MsiGetPropertyW(
                handle,
                windows_sys::w!("ORANGEPREVIOUSFOLDER"),
                buffer.as_mut_ptr(),
                &mut capacity,
            )
        } else {
            MsiGetTargetPathW(
                handle,
                windows_sys::w!("INSTALLFOLDER"),
                buffer.as_mut_ptr(),
                &mut capacity,
            )
        }
    };
    if status != ERROR_SUCCESS || capacity as usize >= buffer.len() {
        return Err(());
    }
    Ok(OsString::from_wide(&buffer[..capacity as usize]).into())
}

fn check(handle: MSIHANDLE) -> Result<bool> {
    let mut folders = vec![directory(handle, false)?];
    let previous = directory(handle, true)?;
    if !previous.as_os_str().is_empty() && !folders.contains(&previous) {
        folders.push(previous);
    }
    busy(&folders)
}

fn message(handle: MSIHANDLE, kind: INSTALLMESSAGE, text: &str) {
    let text = wide(OsStr::new(text));
    // SAFETY: field zero supplies a fixed format string without substitutions.
    // The MSI session belongs to the caller. Only our record is closed here.
    unsafe {
        let row = MsiCreateRecord(0);
        if row != 0 {
            if MsiRecordSetStringW(row, 0, text.as_ptr()) == ERROR_SUCCESS {
                MsiProcessMessage(handle, kind, row);
            }
            MsiCloseHandle(row);
        }
    }
}

/// Immediate Windows Installer action. A busy or uncheckable installation
/// returns failure before InstallValidate and removal of the previous version.
#[unsafe(no_mangle)]
pub extern "system" fn CheckOrangePrograms(handle: MSIHANDLE) -> u32 {
    match std::panic::catch_unwind(|| check(handle)) {
        Ok(Ok(false)) => {
            message(handle, INSTALLMESSAGE_INFO, "OrangeInstallGuard clear");
            ERROR_SUCCESS
        }
        Ok(Ok(true)) => {
            message(handle, INSTALLMESSAGE_INFO, "OrangeInstallGuard busy");
            message(
                handle,
                INSTALLMESSAGE_ERROR,
                "Orange Streaming 正在使用。请先结束后台播出和录像，关闭工作台、资料管理及相关服务，再重新运行安装程序。",
            );
            ERROR_INSTALL_FAILURE
        }
        _ => {
            message(
                handle,
                INSTALLMESSAGE_INFO,
                "OrangeInstallGuard unavailable",
            );
            message(
                handle,
                INSTALLMESSAGE_ERROR,
                "无法确认 Orange Streaming 是否仍在运行。请检查本机安装目录和系统重启管理器，稍后重试。",
            );
            ERROR_INSTALL_FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuse_ambiguous_paths() {
        for path in [
            r"relative",
            r"C:relative",
            r"\\example.invalid\share",
            r"C:\local\..\other",
            r"\\?\C:\test",
        ] {
            assert!(!local(Path::new(path)));
        }
    }
    #[test]
    fn absent_folder_is_neither_created_nor_busy() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("空 目录");
        assert_eq!(busy(std::slice::from_ref(&folder)), Ok(false));
        assert!(!folder.exists());
    }

    #[test]
    #[ignore = "Windows Restart Manager using only a temporary copy of the test process"]
    fn checks_loaded_programs_without_closing_them() {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        if std::env::var_os("ORANGE_GUARD_TEST_CHILD").is_some() {
            use std::io::{Read, Write};
            let mut out = io::stdout().lock();
            out.write_all(b"test-ready\n").unwrap();
            out.flush().unwrap();
            let _ = io::stdin().read(&mut [0u8]);
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("原版 程序");
        let new = tmp.path().join("new");
        fs::create_dir(&folder).unwrap();
        let dirs = [new.clone(), folder.clone()];
        for name in PROGRAMS {
            let exe = folder.join(name);
            fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
            assert_eq!(busy(&dirs), Ok(false));
            let mut child = Command::new(&exe)
                .args([
                    "--exact",
                    "tests::checks_loaded_programs_without_closing_them",
                    "--ignored",
                    "--nocapture",
                ])
                .env("ORANGE_GUARD_TEST_CHILD", "1")
                .creation_flags(0x08000000)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut buffer = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            while std::io::BufRead::read_line(&mut buffer, &mut line).unwrap() > 0 {
                if line.contains("test-ready") {
                    break;
                }
                line.clear();
            }
            assert!(line.contains("test-ready"));
            assert_eq!(busy(std::slice::from_ref(&new)), Ok(false));
            assert_eq!(busy(&dirs), Ok(true), "missing {name}");
            assert!(child.try_wait().unwrap().is_none());
            child.stdin.take();
            assert!(child.wait().unwrap().success());
            assert_eq!(busy(&dirs), Ok(false));
            println!("Detected and released {name}");
        }
    }
}
