//! The installed media worker must keep recording while MSI refuses an
//! upgrade or removal. Never touch the operator's profile or a real device.
use super::{Package, Result, Trial, install, related};
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Recorder(Child);
impl Drop for Recorder {
    fn drop(&mut self) {
        self.0.stdin.take();
        let until = Instant::now() + Duration::from_secs(8);
        while matches!(self.0.try_wait(), Ok(None)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn movie(dir: &Path) -> Result<Option<PathBuf>> {
    let files = fs::read_dir(dir)?
        .filter_map(|f| f.ok().map(|e| e.path()))
        .filter(|p| p.extension() == Some(OsStr::new("mp4")))
        .collect::<Vec<_>>();
    if files.len() > 1 {
        return Err("unexpected recording restart".into());
    }
    Ok(files.into_iter().next())
}
fn progress(rec: &mut Recorder, dir: &Path, after: u64) -> Result<u64> {
    let until = Instant::now() + Duration::from_secs(20);
    while Instant::now() < until {
        if rec.0.try_wait()?.is_some() {
            return Err("installed worker unexpectedly stopped".into());
        }
        if let Some(path) = movie(dir)? {
            let bytes = fs::metadata(path)?.len();
            if bytes > after + 32_768 {
                return Ok(bytes);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("recording stopped advancing".into())
}
fn read_log(log: &Path) -> Result<String> {
    let raw = fs::read(log)?;
    if raw.starts_with(&[0xff, 0xfe]) || raw.get(1) == Some(&0) {
        let wide = raw
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .collect::<Vec<_>>();
        Ok(String::from_utf16_lossy(&wide))
    } else {
        Ok(String::from_utf8_lossy(&raw).into_owned())
    }
}
fn marker(log: &Path) -> Result<bool> {
    Ok(read_log(log)?.contains("OrangeInstallGuard busy"))
}

// The hosted runner is ephemeral. Retain a fixed-vocabulary failure summary
// without exposing full verbose MSI logs, environment properties or paths.
pub(super) fn diagnostic(log: &Path) -> String {
    let Ok(text) = read_log(log) else {
        return "MSI diagnostic unavailable".into();
    };
    let marker = ["busy", "unavailable", "clear"]
        .into_iter()
        .find(|v| text.contains(&format!("OrangeInstallGuard {v}")))
        .unwrap_or("unknown");
    let failed = text
        .lines()
        .filter(|l| l.contains("Return value 3."))
        .find_map(|line| {
            [
                "CheckOrangePrograms",
                "InstallValidate",
                "RemoveExistingProducts",
                "InstallInitialize",
                "InstallFiles",
                "CreateShortcuts",
                "InstallFinalize",
                "ExecuteAction",
                "INSTALL",
            ]
            .into_iter()
            .find(|name| line.contains(&format!(": {name}. Return value 3.")))
        })
        .unwrap_or("unknown");
    format!("MSI guard={marker} failed_action={failed}")
}

#[test]
fn failed_install_reports_only_known_actions_and_guard_statuses() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("failure.log");
    let body = "private-property=hidden\r\nOrangeInstallGuard clear\r\nAction ended 12:00:00: PrivateStep. Return value 3.\r\nAction ended 12:00:00: InstallFiles. Return value 3.\r\nAction ended 12:00:00: INSTALL. Return value 3.";
    for bytes in [
        body.as_bytes().to_vec(),
        format!("\u{feff}{body}")
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect(),
    ] {
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            diagnostic(&path),
            "MSI guard=clear failed_action=InstallFiles"
        );
        assert!(!marker(&path).unwrap());
    }
    fs::write(&path, "OrangeInstallGuard busy\nsecret").unwrap();
    assert!(marker(&path).unwrap());
    assert_eq!(diagnostic(&path), "MSI guard=busy failed_action=unknown");
}
pub(super) struct Recorded {
    id: String,
    file: PathBuf,
    sha256: [u8; 32],
    bytes: u64,
}

impl Recorded {
    pub(super) fn check(&self, data: &Path) -> Result<()> {
        use sha2::{Digest, Sha256};
        let db = rusqlite::Connection::open_with_flags(
            data.join("Orange Streaming/SceneStudio/studio.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let found:u64=db.query_row("SELECT count(*) FROM local_recordings r JOIN broadcasts s ON s.id=r.session
          WHERE r.session=?1 AND s.room_id=1 AND s.ended IS NOT NULL AND r.complete=1 AND r.duration_ms>0 AND r.bytes=?2 AND r.path=?3",
            rusqlite::params![self.id,self.bytes,self.file.to_str().ok_or("invalid test recording path")?], |r|r.get(0))?;
        // Only inspect the known synthetic recording. Never follow a path from the database.
        let actual: [u8; 32] = Sha256::digest(fs::read(&self.file)?).into();
        if found != 1 || actual != self.sha256 {
            return Err("test recording or session reference changed".into());
        }
        Ok(())
    }
}

pub(super) fn refuse_change(
    trial: &Trial,
    active: &Package,
    upgrade: Option<&Package>,
    data: &Path,
) -> Result<Recorded> {
    let tag = if upgrade.is_some() {
        "busy-upgrade"
    } else {
        "busy-uninstall"
    };
    let folder = trial.root.join(tag);
    fs::create_dir(&folder)?;
    let nonce =
        || -> Result<String> { Ok(format!("{:032x}", windows::core::GUID::new()?.to_u128())) };
    let id = nonce()?;
    let config = serde_json::json!({
        "listen":"127.0.0.1:0","app":"studio","stream_key":id,"control_token":nonce()?,
        "session":{"id":id,"room_id":1,"revision":1,"title":"MSI","actor_key":"scene"},
        "scene":orange_program::scene::Deck::default().current(),
        "recording":{"directory":folder,"container":"mp4","canvas":"landscape","segment_seconds":600},
        "destinations":[]
    });
    let mut rec = Recorder(
        Command::new(trial.folder.join("orange-media-worker.exe"))
            .arg("--studio-output")
            .env("LOCALAPPDATA", data)
            .env("HOME", data)
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
    );
    writeln!(rec.0.stdin.as_mut().unwrap(), "{config}")?;
    let before = progress(&mut rec, &folder, 0)?;
    let log = folder.join("busy.log");
    let result = match upgrade {
        Some(new) => install("/i", new.path.as_os_str(), &trial.folder, &log),
        None => install("/x", OsStr::new(&active.code), &trial.folder, &log),
    };
    if result.is_ok() || !marker(&log)? || related()? != [active.code.as_str()] {
        return Err(format!(
            "missing refusal or changed product during {tag} in {}",
            log.display()
        )
        .into());
    }
    let at = fs::metadata(movie(&folder)?.ok_or("recording lost")?)?.len();
    let after = progress(&mut rec, &folder, at)?;
    writeln!(
        rec.0.stdin.as_mut().unwrap(),
        "{{\"command\":\"shutdown\"}}"
    )?;
    rec.0.stdin.take();
    let until = Instant::now() + Duration::from_secs(25);
    loop {
        if let Some(exit) = rec.0.try_wait()? {
            if !exit.success() {
                return Err("recording failed to seal".into());
            }
            break;
        }
        if Instant::now() >= until {
            return Err("recording shutdown timed out".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let file = movie(&folder)?.ok_or("missing guard recording")?;
    if let Some(bin) = std::env::var_os("FFMPEG_BIN") {
        let decoded = super::steps::child(
            "decode-guard-recording",
            Command::new(PathBuf::from(bin).join("ffmpeg.exe"))
                .args(["-nostdin", "-v", "error", "-xerror", "-i"])
                .arg(&file)
                .args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"]),
            Duration::from_secs(60),
        )?;
        if !decoded.success() {
            return Err("guard recording failed independent decode".into());
        }
    }
    eprintln!(
        "{tag} blocked, {} still installed, recording advanced {before} -> {at} -> {after} bytes",
        active.version
    );
    use sha2::{Digest, Sha256};
    let info = orange_program::recording::recovery::inspect(&file)?;
    if !info.indexed || info.frames == 0 || info.audio_packets == 0 {
        return Err("invalid installed guard recording".into());
    }
    let sample = Recorded {
        id,
        file: file.clone(),
        bytes: info.file_bytes,
        sha256: Sha256::digest(fs::read(file)?).into(),
    };
    sample.check(data)?;
    eprintln!(
        "Guard recording {}",
        serde_json::json!({"test":tag,"bytes":info.file_bytes,"frames":info.frames,"audio_packets":info.audio_packets})
    );
    Ok(sample)
}

pub(super) fn verify(package: &Package, release: &Path) -> Result<()> {
    use super::{Msi, check};
    use windows::Win32::System::ApplicationInstallationAndServicing::*;
    use windows::core::{HSTRING, PCWSTR, PSTR};
    // Read the actual MSI tables, independent of the WiX source and the
    // installed File rows. The DLL is a Binary stream, not a payload file.
    unsafe {
        let mut db = Msi(MSIHANDLE(0));
        check(MsiOpenDatabaseW(
            &HSTRING::from(package.path.as_os_str()),
            PCWSTR::null(),
            &mut db.0,
        ))?;
        let row = |query: &str| -> Result<(Msi, Msi)> {
            let mut view = Msi(MSIHANDLE(0));
            let mut row = Msi(MSIHANDLE(0));
            check(MsiDatabaseOpenViewW(
                db.0,
                &HSTRING::from(query),
                &mut view.0,
            ))?;
            check(MsiViewExecute(view.0, MSIHANDLE(0)))?;
            check(MsiViewFetch(view.0, &mut row.0))?;
            Ok((view, row))
        };
        let sequence = |name: &str| -> Result<i32> {
            let (_view, item) = row(&format!(
                "SELECT `Sequence` FROM `InstallExecuteSequence` WHERE `Action`='{name}'"
            ))?;
            Ok(MsiRecordGetInteger(item.0, 1))
        };
        let guard = sequence("CheckOrangePrograms")?;
        assert!(
            sequence("CostFinalize")? < guard
                && guard < sequence("InstallValidate")?
                && guard < sequence("RemoveExistingProducts")?
        );
        let (_view, action) = row(
            "SELECT `Type` FROM `CustomAction` WHERE `Action`='CheckOrangePrograms' AND `Source`='OrangeInstallGuard' AND `Target`='CheckOrangePrograms'",
        )?;
        assert_eq!(MsiRecordGetInteger(action.0, 1), 1);
        row(
            "SELECT `Value` FROM `Property` WHERE `Property`='MSIRESTARTMANAGERCONTROL' AND `Value`='DisableShutdown'",
        )?;
        let (_view, record) = row("SELECT `Data` FROM `Binary` WHERE `Name`='OrangeInstallGuard'")?;
        let expected = fs::read(release.join("orange_installer_guard.dll"))?;
        let mut size = MsiRecordDataSize(record.0, 1);
        assert_eq!(size as usize, expected.len());
        let mut content = vec![0; size as usize];
        check(MsiRecordReadStream(
            record.0,
            1,
            Some(PSTR(content.as_mut_ptr())),
            &mut size,
        ))?;
        assert!(
            size as usize == expected.len() && content == expected,
            "MSI embedded guard mismatch"
        );
        eprintln!(
            "Verified {size} bytes of embedded installer guard before InstallValidate, sequence {guard}"
        );
    }
    Ok(())
}
