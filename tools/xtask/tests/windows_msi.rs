//! Opt-in, real per-user Windows Installer smoke. Refuses any existing Orange Streaming install.
#![cfg(windows)]
#[path = "windows_msi/guard.rs"]
mod guard;
#[path = "windows_msi/profile.rs"]
mod profile;
#[path = "windows_msi/steps.rs"]
mod steps;
use sha2::{Digest, Sha256};
use std::error::Error;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::*;
use windows::Win32::System::ApplicationInstallationAndServicing::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const FAMILY: &str = "{725F3963-3872-46E4-8AC3-CD6EF62133C4}";
const STUDIO_ARGS: &str = "--scene-studio --output";
const STUDIO_LINK: &str = "Orange Streaming 独立工作台.lnk";
fn has_shortcut(primary: &Path) -> bool {
    primary.exists()
        || primary.with_file_name(STUDIO_LINK).exists()
        || primary
            .with_file_name("Orange Streaming 资料管理.lnk")
            .exists()
}
struct Msi(MSIHANDLE);
impl Drop for Msi {
    fn drop(&mut self) {
        unsafe { MsiCloseHandle(self.0) };
    }
}
fn check(code: u32) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32).into())
    }
}
fn related() -> Result<Vec<String>> {
    let mut codes = vec![];
    for index in 0.. {
        let mut value = [0u16; 39];
        let code = unsafe {
            MsiEnumRelatedProductsW(
                &HSTRING::from(FAMILY),
                None,
                index,
                PWSTR(value.as_mut_ptr()),
            )
        };
        if code == ERROR_NO_MORE_ITEMS.0 {
            break;
        }
        check(code)?;
        codes.push(String::from_utf16(&value[..38])?);
    }
    Ok(codes)
}
struct Package {
    path: PathBuf,
    code: String,
    version: String,
    files: Vec<(&'static str, [u32; 4])>,
}
impl Package {
    fn read(variable: &str) -> Result<Self> {
        let path = std::path::absolute(std::env::var_os(variable).ok_or(variable.to_owned())?)?;
        let mut hash = Sha256::new();
        io::copy(&mut File::open(&path)?, &mut hash)?;
        let sidecar = path.with_extension("msi.sha256");
        let record = fs::read_to_string(sidecar)?;
        if record.split_whitespace().next() != Some(&format!("{:x}", hash.finalize())) {
            return Err("MSI checksum mismatch".into());
        }
        unsafe {
            let mut db = Msi(MSIHANDLE(0));
            check(MsiOpenDatabaseW(
                &HSTRING::from(path.as_os_str()),
                PCWSTR::null(),
                &mut db.0,
            ))?;
            let property = |name: &str| -> Result<String> {
                let mut view = Msi(MSIHANDLE(0));
                let mut row = Msi(MSIHANDLE(0));
                check(MsiDatabaseOpenViewW(
                    db.0,
                    &HSTRING::from(format!(
                        "SELECT `Value` FROM `Property` WHERE `Property`='{name}'"
                    )),
                    &mut view.0,
                ))?;
                check(MsiViewExecute(view.0, MSIHANDLE(0)))?;
                check(MsiViewFetch(view.0, &mut row.0))?;
                let mut text = [0; 128];
                let mut n = text.len() as u32;
                check(MsiRecordGetStringW(
                    row.0,
                    1,
                    Some(PWSTR(text.as_mut_ptr())),
                    Some(&mut n),
                ))?;
                Ok(String::from_utf16(&text[..n as usize])?)
            };
            if property("ProductName")? != "Orange Streaming"
                || !property("UpgradeCode")?.eq_ignore_ascii_case(FAMILY)
            {
                return Err("unexpected product family".into());
            }
            let mut files = Vec::new();
            let version = property("ProductVersion")?;
            let parts = version
                .split('.')
                .map(str::parse::<u32>)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let check_shortcut = |id: &str, column: &str, expected: &str| -> Result<()> {
                let mut view = Msi(MSIHANDLE(0));
                let mut row = Msi(MSIHANDLE(0));
                let query = format!("SELECT `{column}` FROM `Shortcut` WHERE `Shortcut`='{id}'");
                check(MsiDatabaseOpenViewW(
                    db.0,
                    &HSTRING::from(query),
                    &mut view.0,
                ))?;
                check(MsiViewExecute(view.0, MSIHANDLE(0)))?;
                check(MsiViewFetch(view.0, &mut row.0))?;
                let mut buf = [0u16; 100];
                let mut n = buf.len() as u32;
                check(MsiRecordGetStringW(
                    row.0,
                    1,
                    Some(PWSTR(buf.as_mut_ptr())),
                    Some(&mut n),
                ))?;
                let raw = String::from_utf16(&buf[..n as usize])?;
                let actual = if column == "Name" {
                    raw.rsplit('|').next().unwrap_or_default()
                } else {
                    raw.as_str()
                };
                if actual != expected {
                    return Err(format!("invalid {id} shortcut {column}").into());
                }
                Ok(())
            };
            if parts.as_slice() >= [0, 2, 57].as_slice() {
                check_shortcut("ProfileShortcut", "Target", "[#DesktopExe]")?;
                check_shortcut("ProfileShortcut", "Arguments", "--profile-manager")?;
            }
            if parts.as_slice() >= [0, 2, 182].as_slice() {
                for (id, name, args) in [
                    ("StartMenuShortcut", "Orange Streaming", ""),
                    (
                        "ProfileShortcut",
                        "Orange Streaming 资料管理",
                        "--profile-manager",
                    ),
                    (
                        "StudioOutputShortcut",
                        "Orange Streaming 独立工作台",
                        STUDIO_ARGS,
                    ),
                ] {
                    for (column, expected) in [
                        ("Target", "[#DesktopExe]"),
                        ("Arguments", args),
                        ("Name", name),
                        ("Directory_", "ProgramMenuFolder"),
                        ("WkDir", "INSTALLFOLDER"),
                    ] {
                        check_shortcut(id, column, expected)?;
                    }
                }
            }
            let mut expected = vec![
                ("DesktopExe", "orange-streaming.exe"),
                ("AvatarWorkerExe", "orange-avatar-worker.exe"),
                ("MediaWorkerExe", "orange-media-worker.exe"),
            ];
            if parts.as_slice() >= [0, 2, 55].as_slice() {
                expected.extend([
                    ("NoticeText", "THIRD-PARTY-NOTICES.txt"),
                    ("ComponentIndex", "components.json"),
                ]);
            }
            if parts.as_slice() >= [0, 2, 0].as_slice() {
                expected.push(("StudioGuide", "studio.md"));
            }
            if parts.as_slice() >= [0, 1, 15].as_slice() {
                expected.push(("BlenderGuide", "blender-authoring.md"));
            }
            if parts.as_slice() >= [0, 1, 11].as_slice() {
                expected.push(("CharacterGuide", "character-formats.md"));
            }
            if parts.as_slice() >= [0, 1, 13].as_slice() {
                expected.push(("PlatformGuide", "platforms.md"));
            }
            if parts.as_slice() >= [0, 1, 9].as_slice() {
                expected.extend([
                    ("TeamServerExe", "orange-team-server.exe"),
                    ("TeamGuide", "team-service.md"),
                ]);
            }
            for (key, name) in expected {
                let mut view = Msi(MSIHANDLE(0));
                let mut row = Msi(MSIHANDLE(0));
                let query = format!(
                    "SELECT `HashPart1`,`HashPart2`,`HashPart3`,`HashPart4` FROM `MsiFileHash` WHERE `File_`='{key}'"
                );
                check(MsiDatabaseOpenViewW(
                    db.0,
                    &HSTRING::from(query),
                    &mut view.0,
                ))?;
                check(MsiViewExecute(view.0, MSIHANDLE(0)))?;
                check(MsiViewFetch(view.0, &mut row.0))?;
                files.push((
                    name,
                    std::array::from_fn(|i| MsiRecordGetInteger(row.0, i as u32 + 1) as u32),
                ));
            }
            Ok(Self {
                path,
                files,
                code: property("ProductCode")?,
                version,
            })
        }
    }
}

fn install(action: &str, package: &OsStr, folder: &Path, log: &Path) -> Result<()> {
    let phase = match (action, log.file_name().and_then(OsStr::to_str)) {
        ("/x", Some("busy.log")) => "refuse-removal",
        ("/x", _) => "uninstall",
        (_, Some("busy.log")) => "refuse-upgrade",
        (_, Some("install-old.log")) => "baseline-install",
        (_, Some("upgrade.log")) => "upgrade",
        (_, Some("reinstall.log")) => "reinstall",
        (_, Some("rollback.log")) => "rollback",
        (_, Some("reupgrade.log")) => "reupgrade",
        _ => "install",
    };
    steps::observe(phase, || {
        installer_transaction(action, package, folder, log)
    })
}

fn installer_transaction(action: &str, package: &OsStr, folder: &Path, log: &Path) -> Result<()> {
    // Use the Installer API directly so its property parser receives literal quotation marks.
    // Both the package path and the INSTALLFOLDER property can contain spaces or non-ASCII text.
    let properties = HSTRING::from(format!(
        "REBOOT=ReallySuppress INSTALLFOLDER=\"{}\"",
        folder.display()
    ));
    let item = HSTRING::from(package);
    let code = unsafe {
        check(MsiEnableLogW(
            INSTALLLOGMODE(
                INSTALLLOGMODE_VERBOSE.0
                    | INSTALLLOGMODE_ACTIONSTART.0
                    | INSTALLLOGMODE_ACTIONDATA.0
                    | INSTALLLOGMODE_INFO.0
                    | INSTALLLOGMODE_WARNING.0
                    | INSTALLLOGMODE_ERROR.0,
            ),
            &HSTRING::from(log.as_os_str()),
            0,
        ))?;
        let previous = MsiSetInternalUI(INSTALLUILEVEL_NONE, None);
        let code = if action == "/i" {
            MsiInstallProductW(&item, &properties)
        } else {
            MsiConfigureProductExW(
                &item,
                INSTALLLEVEL_DEFAULT,
                INSTALLSTATE_ABSENT,
                &HSTRING::from("REBOOT=ReallySuppress"),
            )
        };
        MsiSetInternalUI(previous, None);
        MsiEnableLogW(INSTALLLOGMODE(0), PCWSTR::null(), 0);
        code
    };
    check(code).map_err(|e| {
        let summary = guard::diagnostic(log);
        format!(
            "Windows Installer {action}: {e}; {summary}; see {}",
            log.display()
        )
        .into()
    })
}

struct Trial {
    owned: [String; 2],
    root: PathBuf,
    folder: PathBuf,
}
impl Trial {
    fn cleanup(&self) -> Result<()> {
        let codes = related()?;
        if codes.iter().any(|c| !self.owned.contains(c)) {
            return Err("a different registered product was detected; leaving it alone".into());
        }
        for code in codes {
            install(
                "/x",
                OsStr::new(&code),
                &self.folder,
                &self.root.join(format!("uninstall-{code}.log")),
            )?;
        }
        if !related()?.is_empty() {
            return Err("test product is still registered".into());
        }
        Ok(())
    }
}

// The test only closes a window belonging to its own child process.
struct Find {
    pid: u32,
    hwnd: Option<HWND>,
    manager: bool,
}
unsafe extern "system" fn find_window(hwnd: HWND, param: LPARAM) -> BOOL {
    let find = unsafe { &mut *(param.0 as *mut Find) };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == find.pid {
        let mut title = [0; 128];
        let n = unsafe { GetWindowTextW(hwnd, &mut title) };
        let title = String::from_utf16_lossy(&title[..n as usize]);
        if title.starts_with("Orange Streaming") && (!find.manager || title.contains("资料管理"))
        {
            find.hwnd = Some(hwnd);
        }
    }
    true.into()
}
struct App(HANDLE);
impl Drop for App {
    fn drop(&mut self) {
        unsafe {
            if WaitForSingleObject(self.0, 0) == WAIT_TIMEOUT {
                let _ = TerminateProcess(self.0, 1);
                let _ = WaitForSingleObject(self.0, 5000);
            }
            let _ = CloseHandle(self.0);
        }
    }
}

fn launch(exe: &Path, data: &Path, studio: bool) -> Result<()> {
    window(
        exe,
        data,
        if studio { Some("--scene-studio") } else { None },
        false,
    )
}

fn window(exe: &Path, data: &Path, arg: Option<&str>, manager: bool) -> Result<()> {
    let phase = match arg {
        Some(STUDIO_ARGS) => "studio-output-window",
        Some("--scene-studio") => "scene-window",
        Some("--profile-manager") => "manager-window",
        _ if manager => "restore-recovery-window",
        _ => "rooms-window",
    };
    steps::observe(phase, || check_window(exe, data, arg, manager))
}

fn check_window(exe: &Path, data: &Path, arg: Option<&str>, manager: bool) -> Result<()> {
    let studio = matches!(arg, Some("--scene-studio" | STUDIO_ARGS));
    let mut variables: Vec<_> = std::env::vars_os()
        .filter(|(key, _)| !key.eq_ignore_ascii_case("LOCALAPPDATA"))
        .collect();
    variables.push(("LOCALAPPDATA".into(), data.as_os_str().to_owned()));
    variables.sort_by_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut env = Vec::<u16>::new();
    for (k, v) in variables {
        env.extend(k.encode_wide());
        env.push('=' as u16);
        env.extend(v.encode_wide());
        env.push(0);
    }
    env.push(0);
    let mut child = PROCESS_INFORMATION::default();
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_HIDE.0 as u16,
        ..Default::default()
    };
    let mut command: Vec<_> = OsStr::new(&format!("\"{}\" {}", exe.display(), arg.unwrap_or("")))
        .encode_wide()
        .chain([0])
        .collect();
    unsafe {
        CreateProcessW(
            &HSTRING::from(exe.as_os_str()),
            arg.map(|_| PWSTR(command.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_UNICODE_ENVIRONMENT,
            Some(env.as_ptr().cast()),
            PCWSTR::null(),
            &startup,
            &mut child,
        )?;
        CloseHandle(child.hThread)?;
    }
    let app = App(child.hProcess);
    let deadline = Instant::now() + Duration::from_secs(20);
    // The title and database can exist while the first frame is still being
    // initialised. Do not post WM_CLOSE to a partially constructed window.
    let mut ready_since = None;
    loop {
        let mode = arg.unwrap_or("rooms");
        if unsafe { WaitForSingleObject(app.0, 0) } != WAIT_TIMEOUT {
            let mut code = 0;
            unsafe {
                GetExitCodeProcess(app.0, &mut code)?;
            }
            return Err(
                format!("installed desktop exited before {mode} was ready (0x{code:08X})").into(),
            );
        }
        if Instant::now() > deadline {
            return Err(format!("timed out waiting for installed {mode} window").into());
        }
        let mut window = Find {
            pid: child.dwProcessId,
            manager,
            hwnd: None,
        };
        unsafe {
            EnumWindows(Some(find_window), LPARAM(&mut window as *mut Find as isize))?;
        }
        if let Some(hwnd) = window.hwnd
            && (manager
                || data
                    .join(if studio {
                        "Orange Streaming/SceneStudio/draft.lock"
                    } else {
                        "Orange Streaming/studio.sqlite3"
                    })
                    .is_file())
        {
            // A continuously repainting preview need never become idle.
            // Check that this very window can dispatch a harmless message.
            let (candidate, since) = ready_since.get_or_insert_with(|| (hwnd, Instant::now()));
            if *candidate != hwnd {
                *candidate = hwnd;
                *since = Instant::now();
            }
            if since.elapsed() < Duration::from_secs(1)
                || unsafe {
                    SendMessageTimeoutW(
                        hwnd,
                        WM_NULL,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG,
                        500,
                        None,
                    )
                }
                .0 == 0
            {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            unsafe {
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid != child.dwProcessId {
                    return Err("test window changed owner".into());
                }
                eprintln!("Installed {mode} window ready, requesting normal close");
                PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0))?;
            }
            if unsafe { WaitForSingleObject(app.0, 5000) } != WAIT_OBJECT_0 {
                return Err("installed desktop failed to close gracefully".into());
            }
            let mut code = 0;
            unsafe {
                GetExitCodeProcess(app.0, &mut code)?;
            }
            if code != 0 {
                return Err(format!("installed {mode} exited with 0x{code:08X}").into());
            }
            return Ok(());
        } else {
            ready_since = None;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

// The hosted Windows VM may lack the OpenGL driver used by the two legacy
// windows. Only the pinned 0.2.62 fixture uses Mesa's per-app WGL runtime.
// No system driver is installed. The current desktop must run unassisted.
fn legacy_renderer(trial: &Trial, version: &str) -> Result<Vec<tempfile::TempPath>> {
    let mut files = Vec::new();
    if version != "0.2.62"
        || std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted")
        || std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true")
    {
        return Ok(files);
    }
    let source = PathBuf::from(std::env::var_os("RUNNER_TEMP").ok_or("missing runner temp")?)
        .join("orange-legacy-mesa");
    if !source.is_dir() {
        return Ok(files);
    }
    for name in ["libgallium_wgl.dll", "opengl32.dll"] {
        let target = trial.folder.join(name);
        let mut file = File::create_new(&target)?;
        files.push(tempfile::TempPath::try_from_path(target)?);
        io::copy(&mut File::open(source.join(name))?, &mut file)?;
    }
    eprintln!("Using software OpenGL for the hosted 0.2.62 baseline");
    Ok(files)
}

fn verify_installed(package: &Package, trial: &Trial, shortcut: &Path, data: &Path) -> Result<()> {
    if related()? != [package.code.clone()] || !shortcut.is_file() {
        return Err("incorrect product registration or missing Start menu shortcut".into());
    }
    for (name, expected) in &package.files {
        let path = trial.folder.join(name);
        let mut info = MSIFILEHASHINFO {
            dwFileHashInfoSize: size_of::<MSIFILEHASHINFO>() as u32,
            ..Default::default()
        };
        check(unsafe { MsiGetFileHashW(&HSTRING::from(path.as_os_str()), 0, &mut info) })?;
        if &info.dwData != expected {
            return Err(format!(
                "installed {name} differs from MSI payload ({})",
                package.version
            )
            .into());
        }
    }
    let graphics = legacy_renderer(trial, &package.version)?;
    launch(&trial.folder.join("orange-streaming.exe"), data, false)?;
    let parts = package
        .version
        .split('.')
        .map(str::parse::<u32>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if parts.as_slice() >= [0, 2, 182].as_slice() && !shortcut.with_file_name(STUDIO_LINK).is_file()
    {
        return Err("missing independent studio shortcut".into());
    }
    if parts.as_slice() >= [0, 2, 57].as_slice() {
        if !shortcut
            .with_file_name("Orange Streaming 资料管理.lnk")
            .is_file()
        {
            return Err("missing profile manager shortcut".into());
        }
        window(
            &trial.folder.join("orange-streaming.exe"),
            data,
            Some("--profile-manager"),
            true,
        )?;
    }
    for file in graphics {
        file.close()?;
    }
    if parts.as_slice() >= [0, 2, 50].as_slice() {
        let path = trial.root.join(format!(
            "试录 {}-{}.json",
            package.version,
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
        ));
        let status = steps::child(
            "installed-programme",
            std::process::Command::new(trial.folder.join("orange-streaming.exe"))
                .arg("--check-programme")
                .arg(&path)
                .env("LOCALAPPDATA", data),
            Duration::from_secs(180),
        )?;
        let report: serde_json::Value = serde_json::from_slice(&fs::read(path)?)?;
        if !status.success()
            || report["version"] != package.version
            || report["passed"] != true
            || report["target_count"] != 0
            || report["sync"]["abs_p95_ms"]
                .as_f64()
                .is_none_or(|ms| ms > 100.)
        {
            return Err("installed programme recording check failed".into());
        }
    }
    eprintln!(
        "Installed desktop {} started and closed under an isolated data profile",
        package.version
    );
    Ok(())
}

#[test]
#[ignore = "read-only check of built MSI hash, metadata and file hashes against the release artifacts"]
fn verify_packaged_release_without_installing() -> Result<()> {
    let package = Package::read("ORANGE_TEST_MSI_CURRENT")?;
    assert_eq!(package.version, env!("CARGO_PKG_VERSION"));
    let release = package
        .path
        .parent()
        .and_then(Path::parent)
        .ok_or("missing target directory")?
        .join("packaging");
    guard::verify(&package, &release)?;
    let guides = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows");
    let generated = tempfile::tempdir()?;
    if !std::process::Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["notices", "windows"])
        .arg(generated.path())
        .status()?
        .success()
    {
        return Err("could not reproduce release attributions".into());
    }
    for (name, expected) in &package.files {
        let path = if name.ends_with(".exe") {
            release.join(name)
        } else if matches!(*name, "THIRD-PARTY-NOTICES.txt" | "components.json") {
            generated.path().join(name)
        } else {
            guides.join(name)
        };
        let mut hash = MSIFILEHASHINFO {
            dwFileHashInfoSize: size_of::<MSIFILEHASHINFO>() as u32,
            ..Default::default()
        };
        check(unsafe { MsiGetFileHashW(&HSTRING::from(path.as_os_str()), 0, &mut hash) })?;
        assert_eq!(&hash.dwData, expected, "MSI file hash mismatch for {name}");
    }
    eprintln!(
        "Verified {} payload hashes for {}",
        package.files.len(),
        package.version
    );
    Ok(())
}

#[test]
#[ignore = "temporarily registers, upgrades, uninstalls and reinstalls two verified per-user MSIs"]
fn per_user_install_upgrade_and_reinstall() -> Result<()> {
    if std::env::var("ORANGE_TEST_PER_USER_INSTALL").as_deref() != Ok("1") {
        return Err("explicit install test opt-in required".into());
    }
    let old = Package::read("ORANGE_TEST_MSI_PREVIOUS")?;
    let new = Package::read("ORANGE_TEST_MSI_CURRENT")?;
    let numbers = |s: &str| {
        s.split('.')
            .map(str::parse::<u32>)
            .collect::<std::result::Result<Vec<_>, _>>()
    };
    if old.code == new.code || numbers(&old.version)? >= numbers(&new.version)? {
        return Err("expected two distinct ascending releases".into());
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("missing LOCALAPPDATA")?);
    let roaming = PathBuf::from(std::env::var_os("APPDATA").ok_or("missing APPDATA")?);
    let shortcut = roaming.join("Microsoft/Windows/Start Menu/Programs/Orange Streaming.lnk");
    if !related()?.is_empty()
        || has_shortcut(&shortcut)
        || local.join("Programs/Orange Streaming").exists()
    {
        return Err(
            "existing user installation or shortcut; refusing to run lifecycle test".into(),
        );
    }
    let root = old.path.parent().unwrap().join(format!(
        "msi-lifecycle-{}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()
    ));
    fs::create_dir(&root)?;
    let data = root.join("测试用户数据");
    fs::create_dir(&data)?;
    let trial = Trial {
        owned: [old.code.clone(), new.code.clone()],
        folder: root.join("试播 程序"),
        root,
    };
    eprintln!("Installer evidence: {}", trial.root.display());
    let scenario = (|| -> Result<()> {
        install(
            "/i",
            old.path.as_os_str(),
            &trial.folder,
            &trial.root.join("install-old.log"),
        )?;
        verify_installed(&old, &trial, &shortcut, &data)?;
        let previous_server = trial.root.join("previous-team-server.exe");
        if std::env::var_os("ORANGE_TEST_INSTALLED_TEAM_TRIAL").is_some()
            && trial.folder.join("orange-team-server.exe").is_file()
        {
            fs::copy(
                trial.folder.join("orange-team-server.exe"),
                &previous_server,
            )?;
        }
        let fixture = if numbers(&old.version)? >= vec![0, 2, 33]
            && numbers(&new.version)? >= vec![0, 2, 34]
        {
            let fixture = profile::Fixture::seed(&data, numbers(&new.version)? >= vec![0, 2, 98])?;
            launch(&trial.folder.join("orange-streaming.exe"), &data, true)?;
            fixture.check(&data)?;
            Some(fixture)
        } else {
            None
        };
        let db = data.join("Orange Streaming/studio.sqlite3");
        let marker = "升级验收：保留用户的中文开场词";
        rusqlite::Connection::open(&db)?.execute(
            "UPDATE rooms SET opening=?1,revision=revision+1 WHERE id=1",
            [marker],
        )?;
        let mut samples = Vec::new();
        if numbers(&new.version)? >= vec![0, 2, 63] && numbers(&old.version)? >= vec![0, 2, 50] {
            samples.push(guard::refuse_change(&trial, &old, Some(&new), &data)?);
        }
        install(
            "/i",
            new.path.as_os_str(),
            &trial.folder,
            &trial.root.join("upgrade.log"),
        )?;
        verify_installed(&new, &trial, &shortcut, &data)?;
        if let Some(fixture) = &fixture {
            fixture.check(&data)?;
            for sample in &samples {
                sample.check(&data)?;
            }
            fixture.check_local_targets(&data.join("Orange Streaming"))?;
            profile::recover(
                &trial,
                &data,
                numbers(&new.version)? >= vec![0, 2, 93],
                samples.len(),
            )?;
            for sample in &samples {
                sample.check(&data)?;
            }
            fixture.check_local_targets(&trial.root.join("original-profile"))?;
            eprintln!(
                "Local-only studio targets survived upgrade and stayed in the preserved original"
            );
            fixture.check(&data)?;
            launch(&trial.folder.join("orange-streaming.exe"), &data, true)?;
        }
        let mut artist_pack = None;
        if let Some(blender) = std::env::var_os("ORANGE_TEST_BLENDER") {
            let evidence = trial.root.join("blender");
            fs::create_dir(&evidence)?;
            let status = std::process::Command::new(trial.folder.join("orange-streaming.exe"))
                .arg("--export-blender-kit")
                .arg(&evidence)
                .env("LOCALAPPDATA", &data)
                .status()?;
            if !status.success() {
                return Err("installed desktop could not export its authoring kit".into());
            }
            let checked = evidence.join("comparison");
            let driver = std::env::var_os("ORANGE_TEST_BLENDER_EXPORT_DRIVER")
                .ok_or("set ORANGE_TEST_BLENDER_EXPORT_DRIVER")?;
            let status = std::process::Command::new(env!("CARGO_BIN_EXE_xtask"))
                .args(["avatar", "verify-blender"])
                .arg(blender)
                .arg(driver)
                .arg(&checked)
                .arg(evidence.join("studio-fox"))
                .status()?;
            if !status.success() {
                return Err("Blender could not reproduce the installed model".into());
            }
            let artist = std::env::var_os("ORANGE_TEST_BLENDER_PANEL")
                .ok_or("set ORANGE_TEST_BLENDER_PANEL")?;
            let published = evidence.join("artist");
            let status = std::process::Command::new(artist)
                .args([
                    "artist_publishes_blender_reexport_and_recovers_previous_selection",
                    "--ignored",
                    "--nocapture",
                ])
                .env("LOCALAPPDATA", evidence.join("artist-data"))
                .env(
                    "ORANGE_TEST_BLENDER_GLB",
                    checked.join("reexport/studio-fox.glb"),
                )
                .env("ORANGE_TEST_ARTIST_EXPORT", &published)
                .status()?;
            if !status.success() {
                return Err("desktop artist publication trial failed".into());
            }
            artist_pack = Some(published.join("orange-artist-puppet-2"));
        }
        if let Some(test) = std::env::var_os("ORANGE_TEST_INSTALLED_RTMPS_TRIAL") {
            let status = std::process::Command::new(test)
                .args([
                    "scoped_tls_rejects_untrusted_peers_and_recovers_on_a_keyframe",
                    "--ignored",
                    "--nocapture",
                ])
                .env(
                    "ORANGE_TEST_PROGRAM_WORKER",
                    trial.folder.join("orange-media-worker.exe"),
                )
                .status()?;
            if !status.success() {
                return Err("installed RTMPS output failed playback validation".into());
            }
        }
        if let Some(test) = std::env::var_os("ORANGE_TEST_INSTALLED_AVATAR_TRIAL") {
            let mut command = std::process::Command::new(test);
            if let Some(pack) = &artist_pack {
                command
                    .env_remove("ORANGE_TEST_VRM_FILE")
                    .env("ORANGE_TEST_GLB_PACK", pack);
            }
            let status = command
                .args([
                    "landscape_and_portrait_keep_the_same_spoken_programme",
                    "--ignored",
                    "--nocapture",
                ])
                .env(
                    "ORANGE_TEST_PROGRAM_WORKER",
                    trial.folder.join("orange-media-worker.exe"),
                )
                .status()?;
            if !status.success() {
                return Err(
                    "installed VRM media programme did not pass receiver validation".into(),
                );
            }
        }
        if let Some(test) = std::env::var_os("ORANGE_TEST_INSTALLED_RUNDOWN_TRIAL") {
            if std::env::var_os("ORANGE_TEST_DESKTOP_MONITOR").is_some() {
                let status = std::process::Command::new(&test)
                    .args([
                        "local_monitor_is_independent_of_broadcast_audio",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env(
                        "ORANGE_TEST_PROGRAM_WORKER",
                        trial.folder.join("orange-media-worker.exe"),
                    )
                    .status()?;
                if !status.success() {
                    return Err(
                        "installed local audio monitor did not pass receiver validation".into(),
                    );
                }
            }
            let status = std::process::Command::new(test)
                .args([
                    "frozen_loop_pauses_inserts_and_resumes_at_the_encoded_sample",
                    "--ignored",
                    "--nocapture",
                ])
                .env(
                    "ORANGE_TEST_PROGRAM_WORKER",
                    trial.folder.join("orange-media-worker.exe"),
                )
                .status()?;
            if !status.success() {
                return Err("installed scripted presenter failed receiver validation".into());
            }
        }
        if let Some(test) = std::env::var_os("ORANGE_TEST_INSTALLED_TEAM_TRIAL") {
            let mut command = std::process::Command::new(test);
            if previous_server.exists() {
                command.env("ORANGE_TEST_OLD_TEAM_SERVER", &previous_server);
            }
            let status = command
                .args([
                    "postgres_membership_revocation_and_draft_isolation",
                    "--ignored",
                    "--nocapture",
                ])
                .env(
                    "ORANGE_TEST_TEAM_SERVER",
                    trial.folder.join("orange-team-server.exe"),
                )
                .status()?;
            if !status.success() {
                return Err("installed team service failed the PostgreSQL lifecycle".into());
            }
        }
        let retained = |samples: &[guard::Recorded]| -> Result<()> {
            for sample in samples {
                sample.check(&data)?;
            }
            let actual: String = rusqlite::Connection::open(&db)?.query_row(
                "SELECT opening FROM rooms WHERE id=1",
                [],
                |r| r.get(0),
            )?;
            if let Some(fixture) = &fixture {
                fixture.check(&data)?;
            }
            if actual != marker {
                return Err("user room was not retained".into());
            }
            Ok(())
        };
        retained(&samples)?;
        if numbers(&new.version)? >= vec![0, 2, 63] {
            samples.push(guard::refuse_change(&trial, &new, None, &data)?);
            retained(&samples)?;
        }
        trial.cleanup()?;
        if has_shortcut(&shortcut) || trial.folder.join("orange-streaming.exe").exists() {
            return Err("uninstall left installed program or shortcut".into());
        }
        retained(&samples)?;
        install(
            "/i",
            new.path.as_os_str(),
            &trial.folder,
            &trial.root.join("reinstall.log"),
        )?;
        verify_installed(&new, &trial, &shortcut, &data)?;
        retained(&samples)?;
        if fixture.is_some() {
            trial.cleanup()?;
            install(
                "/i",
                old.path.as_os_str(),
                &trial.folder,
                &trial.root.join("rollback.log"),
            )?;
            verify_installed(&old, &trial, &shortcut, &data)?;
            launch(&trial.folder.join("orange-streaming.exe"), &data, true)?;
            retained(&samples)?;
            install(
                "/i",
                new.path.as_os_str(),
                &trial.folder,
                &trial.root.join("reupgrade.log"),
            )?;
            verify_installed(&new, &trial, &shortcut, &data)?;
            retained(&samples)?;
            eprintln!(
                "Rollback and second upgrade retained room, DPAPI identity, scene libraries, actor and independent presenter"
            );
            eprintln!("Retained recording entries {}", samples.len());
            if numbers(&new.version)? >= vec![0, 2, 98] && fixture.is_some() {
                eprintln!(
                    "Retained playlist 3 entries and 2 rounds through rollback and second upgrade"
                );
            }
        }
        Ok(())
    })();
    let cleanup = trial.cleanup();
    cleanup?;
    if has_shortcut(&shortcut) || trial.folder.join("orange-streaming.exe").exists() {
        return Err("test uninstall incomplete".into());
    }
    scenario
}

#[test]
#[ignore = "compares two unsigned packages without installing either"]
fn verify_staged_upgrade_without_installing() -> Result<()> {
    let old = Package::read("ORANGE_TEST_MSI_PREVIOUS")?;
    let new = Package::read("ORANGE_TEST_MSI_CURRENT")?;
    let version = |text: &str| {
        text.split('.')
            .map(str::parse::<u32>)
            .collect::<std::result::Result<Vec<_>, _>>()
    };
    assert_eq!(new.version, env!("CARGO_PKG_VERSION"));
    assert!(version(&old.version)? < version(&new.version)?);
    assert!(!old.code.eq_ignore_ascii_case(&new.code));
    eprintln!(
        "Checked upgrade family and product codes for {} to {}",
        old.version, new.version
    );
    Ok(())
}

#[test]
#[ignore = "starts an extracted desktop under isolated application data"]
fn extracted_studio_start_menu_arguments() -> Result<()> {
    let exe = PathBuf::from(
        std::env::var_os("ORANGE_TEST_PROFILE_EXE").ok_or("missing desktop executable")?,
    );
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("独立制作 测试");
    fs::create_dir(&data)?;
    window(&exe, &data, Some(STUDIO_ARGS), false)?;
    let root = data.join("Orange Streaming");
    assert!(root.join("SceneStudio/draft.lock").is_file());
    assert!(!root.join("studio.sqlite3").exists());
    launch(&exe, &data, false)?;
    assert!(root.join("studio.sqlite3").is_file());
    Ok(())
}

#[test]
#[ignore = "opens the extracted profile manager under a disposable local application data directory"]
fn extracted_profile_manager_and_offline_upgrade() -> Result<()> {
    let exe = PathBuf::from(
        std::env::var_os("ORANGE_TEST_PROFILE_EXE").ok_or("missing profile manager executable")?,
    );
    let old = std::env::var_os("ORANGE_TEST_OLD_PROFILE_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| exe.clone());
    let temp = tempfile::tempdir()?;
    let data = temp.path().join("演练 用户");
    fs::create_dir(&data)?;
    let root = data.join("Orange Streaming");
    let held = data.join(".orange-streaming-restore-previous");
    let folder = temp.path().join("完整 备份");
    window(&exe, &data, Some("--profile-manager"), true)?;
    assert!(!root.exists());
    fs::create_dir(&held)?;
    fs::write(held.join("marker"), b"preserve")?;
    window(&exe, &data, None, true)?;
    assert!(!root.exists());
    assert_eq!(fs::read(held.join("marker"))?, b"preserve");
    fs::rename(&held, &root)?;
    let studio = root.join("SceneStudio");
    fs::create_dir(&studio)?;
    let draft = serde_json::to_vec(&orange_program::scene::Deck::default())?;
    fs::write(studio.join("draft.json"), &draft)?;
    let command = |app: &Path, op: &str| -> Result<bool> {
        Ok(steps::child(
            "extracted-transfer",
            std::process::Command::new(app)
                .arg(op)
                .arg(&folder)
                .env("LOCALAPPDATA", &data),
            Duration::from_secs(90),
        )?
        .success())
    };
    assert!(command(&old, "--backup-profile")?);
    assert!(command(&exe, "--verify-backup")?);
    assert!(!command(&exe, "--restore-profile")?);
    assert_eq!(fs::read(root.join("marker"))?, b"preserve");
    fs::rename(&root, temp.path().join("original"))?;
    assert!(command(&exe, "--restore-profile")?);
    assert_eq!(fs::read(studio.join("draft.json"))?, draft);
    assert!(!root.join("marker").exists());
    fs::write(folder.join("SceneStudio/draft.json"), b"{}")?;
    assert!(!command(&exe, "--verify-backup")?);
    assert_eq!(fs::read(studio.join("draft.json"))?, draft);
    eprintln!(
        "Profile manager startup, interrupted-start guard, backup verification, no-overwrite, CLI restore and damage rejection passed"
    );
    Ok(())
}
