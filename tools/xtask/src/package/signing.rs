use super::{
    EXECUTABLES, GUARD, GUARD_FILE, Release, build_msi, build_node, build_release, checksum, hash,
    wix_path,
};
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const CATALOG: &str = "OrangeStreaming.cat";

struct Publisher {
    tool: PathBuf,
    fingerprint: String,
}

fn valid_timestamp(url: &str) -> bool {
    // Only a bare HTTPS DNS endpoint and an optional simple path. Credentials,
    // query tokens and fragments should never end up on the command line.
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-._~".contains(&b))
}

fn powershell() -> Result<Command> {
    let mut cmd = Command::new(
        PathBuf::from(env::var_os("SystemRoot").ok_or("missing SystemRoot")?)
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
    );
    cmd.args(["-NoProfile", "-NonInteractive", "-Command"]);
    Ok(cmd)
}

fn required(name: &str) -> Result<String> {
    env::var(name).map_err(|_| format!("set {name} explicitly").into())
}

fn fingerprint(value: String) -> Result<String> {
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(
            "ORANGE_SIGN_CERT_SHA1 must be the exact 40 hexadecimal digit certificate thumbprint"
                .into(),
        );
    }
    Ok(value.to_ascii_uppercase())
}

impl Publisher {
    fn load() -> Result<Self> {
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return Err("Windows x64 required".into());
        }
        let tool = PathBuf::from(required("ORANGE_SIGNTOOL")?);
        if !tool.is_absolute() || !tool.is_file() {
            return Err("ORANGE_SIGNTOOL must be an absolute path to SDK SignTool".into());
        }
        Ok(Self {
            tool,
            fingerprint: fingerprint(required("ORANGE_SIGN_CERT_SHA1")?)?,
        })
    }

    fn verify(&self, file: &Path) -> Result<()> {
        // /tw emits a warning for a missing timestamp. SignTool warning exits
        // are failures, too. Never select an arbitrary trusted publisher.
        if !Command::new(&self.tool)
            .args(["verify", "/pa", "/all", "/tw", "/sha1", &self.fingerprint])
            .arg(file)
            .status()?
            .success()
        {
            return Err(format!("Authenticode verification failed for {}", file.display()).into());
        }
        Ok(())
    }

    fn sign(&self, file: &Path, timestamp: &str) -> Result<()> {
        if !Command::new(&self.tool)
            .args([
                "sign",
                "/s",
                "My",
                "/sha1",
                &self.fingerprint,
                "/fd",
                "SHA256",
                "/tr",
                timestamp,
                "/td",
                "SHA256",
            ])
            .arg(file)
            .status()?
            .success()
        {
            return Err(format!("signing failed for {}", file.display()).into());
        }
        self.verify(file)
    }
}

// Sign both SHA-256 sidecars. Rust checks the entire MSI and ZIP byte streams
// without Windows file-type-specific exclusions. In particular,
// a swapped ZIP containing the original signed workers must be rejected.
fn catalog(dir: &Path, create: bool) -> Result<()> {
    let script = if create {
        r#"$ErrorActionPreference='Stop'
$checks=(Get-ChildItem -LiteralPath .\files -File -Filter '*.sha256').FullName
if ($checks.Count -ne 2) { exit 1 }
New-FileCatalog -Path $checks -CatalogFilePath .\OrangeStreaming.cat -CatalogVersion 2.0 | Out-Null"#
    } else {
        r#"$ErrorActionPreference='Stop'
$checks=(Get-ChildItem -LiteralPath .\files -File -Filter '*.sha256').FullName
if ($checks.Count -ne 2) { exit 1 }
$report=Test-FileCatalog -Detailed -Path $checks -CatalogFilePath .\OrangeStreaming.cat
if ($report.Status -ne 'Valid' -or $report.HashAlgorithm -ne 'SHA256' -or $report.CatalogItems.Count -ne 2) { exit 1 }"#
    };
    if !powershell()?
        .current_dir(dir)
        .arg(script)
        .status()?
        .success()
        || !dir.join(CATALOG).is_file()
    {
        return Err("release catalog missing, invalid or inconsistent".into());
    }
    Ok(())
}

pub(super) fn packages() -> [String; 2] {
    [
        format!("OrangeStreaming-{VERSION}-x64.msi"),
        format!("OrangeStreaming-Node-{VERSION}-x64.zip"),
    ]
}

fn verify_files(dir: &Path) -> Result<()> {
    let files = dir.join("files");
    if fs::read_dir(dir)?.count() != 2 || fs::read_dir(&files)?.count() != 4 {
        return Err("unexpected release contents".into());
    }
    for name in packages() {
        let expected = format!(
            "{}  {name}\n",
            hash(files.join(&name)).map_err(|e| format!("reading {name}: {e}"))?
        );
        if fs::read_to_string(files.join(format!("{name}.sha256")))? != expected {
            return Err(format!("checksum mismatch for {name}").into());
        }
    }
    Ok(())
}

fn verify_release(dir: &Path, publisher: &Publisher) -> Result<()> {
    publisher.verify(&dir.join(CATALOG))?;
    verify_files(dir)?;
    catalog(dir, false)?;
    publisher.verify(&dir.join("files").join(&packages()[0]))
}

pub fn verify(dir: &Path) -> Result<()> {
    let publisher = Publisher::load()?;
    // Keep ordinary Windows paths for SDK tools and Windows PowerShell 5.1.
    let dir = std::path::absolute(dir)?;
    verify_release(&dir, &publisher)?;
    println!("Verified publisher, timestamps and both Windows packages for {VERSION}");
    Ok(())
}

pub(super) fn check_embedded(release: &Release, msi: &Path, portable: Option<&Path>) -> Result<()> {
    let work = tempfile::tempdir_in(msi.parent().ok_or("missing MSI directory")?)?;
    if !Command::new(wix_path(&release.root, &release.target))
        .current_dir(work.path())
        .args(["msi", "decompile", "-x", "cab", "-o", "product.wxs"])
        .arg(msi)
        .status()?
        .success()
    {
        return Err("unable to extract embedded cabinet".into());
    }
    if hash(work.path().join("cab/Binary/OrangeInstallGuard"))?
        != hash(
            release
                .paths
                .get(GUARD)
                .ok_or("missing staged installer guard")?,
        )?
    {
        return Err("installer changed its embedded guard".into());
    }
    let extracted = work.path().join("cab/File");
    if fs::read_dir(&extracted)?.count() != 9 + crate::notices::FILES.len() {
        return Err("unexpected cabinet contents".into());
    }
    if let Some(portable) = portable {
        for (id, name) in [
            ("StudioGuide", "studio.md"),
            ("TeamGuide", "team-service.md"),
            ("CharacterGuide", "character-formats.md"),
            ("BlenderGuide", "blender-authoring.md"),
            ("PlatformGuide", "platforms.md"),
            ("NoticeText", "THIRD-PARTY-NOTICES.txt"),
            ("ComponentIndex", "components.json"),
        ] {
            super::beta::same_file(&extracted.join(id), &portable.join(name))?;
        }
    }
    let expected = work.path().join("expected");
    crate::notices::generate("windows", &expected)?;
    for (id, name) in ["NoticeText", "ComponentIndex"]
        .into_iter()
        .zip(crate::notices::FILES)
    {
        if hash(extracted.join(id))? != hash(expected.join(name))? {
            return Err(format!("installer changed {name}").into());
        }
    }
    for (id, bin) in EXECUTABLES {
        if hash(extracted.join(id))?
            != hash(release.paths.get(bin).ok_or("missing staged binary")?)?
        {
            return Err(format!("installer changed {bin}").into());
        }
    }
    Ok(())
}

fn stage(
    release: &mut Release,
    dir: &Path,
    mut sign: impl FnMut(&Path) -> Result<()>,
) -> Result<()> {
    for (_, bin) in EXECUTABLES {
        let file = dir.join(format!("{bin}.exe"));
        let source = release.paths.get_mut(bin).ok_or("missing Cargo binary")?;
        fs::copy(&*source, &file)?;
        sign(&file)?;
        *source = file.to_str().ok_or("invalid staging directory")?.to_owned();
    }
    let file = dir.join(GUARD_FILE);
    let source = release
        .paths
        .get_mut(GUARD)
        .ok_or("missing installer guard")?;
    fs::copy(&*source, &file)?;
    sign(&file)?;
    *source = file.to_str().ok_or("invalid staging directory")?.to_owned();
    Ok(())
}

fn assemble(
    mut release: Release,
    dest: &Path,
    mut sign: impl FnMut(&Path) -> Result<()>,
    verify: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    if dest.try_exists()? {
        return Err("signed output already exists".into());
    }
    let work = tempfile::tempdir_in(dest.parent().ok_or("missing output directory")?)?;
    stage(&mut release, work.path(), &mut sign)?;
    let staging = tempfile::tempdir_in(dest.parent().ok_or("missing output directory")?)?;
    let bundle = staging.path();
    let files = bundle.join("files");
    fs::create_dir_all(&files)?;
    // Keep WiX symbols outside the directory that will be published.
    let msi = build_msi(&release, work.path())?;
    sign(&msi)?;
    check_embedded(&release, &msi, None)?;
    let installer = files.join(&packages()[0]);
    fs::rename(msi, &installer)?;
    checksum(&installer)?;
    checksum(&build_node(&release, &files)?)?;
    catalog(bundle, true)?;
    sign(&bundle.join(CATALOG))?;
    verify(bundle)?;
    // Windows can briefly hold files open after scanning a new archive.
    // Only retry the same directory rename, never copy a partial release.
    let start = std::time::Instant::now();
    loop {
        match fs::rename(bundle, dest) {
            Ok(()) => {
                let _ = staging.keep();
                return Ok(());
            }
            Err(e)
                if cfg!(windows)
                    && matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && start.elapsed() < std::time::Duration::from_secs(12)
                    && !dest.try_exists()? =>
            {
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(e) => return Err(format!("publishing signed release: {e}").into()),
        }
    }
}

pub fn package() -> Result<()> {
    let publisher = Publisher::load()?;
    let timestamp = required("ORANGE_TIMESTAMP_URL")?;
    if !valid_timestamp(&timestamp) {
        return Err("use a credential-free HTTPS timestamp endpoint".into());
    }
    let release = build_release()?;
    let dir = release.target.join("installer");
    fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("signed-{VERSION}-x64"));
    assemble(
        release,
        &dest,
        |file| publisher.sign(file, &timestamp),
        |dir| verify_release(dir, &publisher),
    )?;
    println!("Verified signed Windows release: {}", dest.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_identity_and_credential_free_timestamp() {
        assert!(valid_timestamp("https://timestamp.example.org/rfc3161"));
        assert!(valid_timestamp("https://timestamp.example.org"));
        for value in [
            "http://example.org",
            "https:///a.b",
            "https://x..y",
            "https://u:p@a.b",
            "https://a.b?token=secret",
            "https://a.b/#q",
            "https://a.b\\file",
            "https://a.b /debug",
        ] {
            assert!(!valid_timestamp(value));
        }
        assert_eq!(fingerprint("ab".repeat(20)).unwrap(), "AB".repeat(20));
        for value in [
            "".to_owned(),
            "1".repeat(39),
            "0".repeat(41),
            "zz".repeat(20),
        ] {
            assert!(fingerprint(value).is_err());
        }
    }

    fn fixture(dir: &Path) -> Release {
        let mut paths = std::collections::BTreeMap::new();
        for (_, bin) in EXECUTABLES {
            let file = dir.join(bin);
            fs::write(&file, bin).unwrap();
            paths.insert(bin.to_owned(), file.to_str().unwrap().to_owned());
        }
        let guard = dir.join(GUARD_FILE);
        fs::write(&guard, "guard").unwrap();
        paths.insert(GUARD.into(), guard.to_str().unwrap().to_owned());
        Release {
            root: dir.into(),
            target: dir.into(),
            paths,
            _lock: super::super::package_lock(dir).unwrap(),
        }
    }

    #[test]
    fn signing_failure_keeps_originals_and_publishes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let dest = dir.join("signed");
        let mut count = 0;
        let result = assemble(
            fixture(dir),
            &dest,
            |path| {
                fs::write(path, "changed")?;
                count += 1;
                if count == 3 {
                    return Err("test refusal".into());
                }
                Ok(())
            },
            |_| panic!("unexpected publication"),
        );
        assert!(result.is_err());
        assert_eq!(count, 3);
        assert!(dir.join(".orange-package.lock").is_file());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 6);
        for (_, bin) in EXECUTABLES {
            assert_eq!(fs::read_to_string(dir.join(bin)).unwrap(), bin);
        }
        fs::create_dir(&dest).unwrap();
        assert!(assemble(fixture(dir), &dest, |_| panic!(), |_| panic!()).is_err());
    }

    #[test]
    fn sidecars_bind_exact_names_and_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let files = root.join("files");
        fs::create_dir(&files).unwrap();
        fs::write(root.join(CATALOG), "dummy").unwrap();
        for name in packages() {
            fs::write(files.join(&name), "payload").unwrap();
            checksum(&files.join(name)).unwrap();
        }
        verify_files(root).unwrap();
        fs::write(files.join("extra"), "unexpected").unwrap();
        assert!(verify_files(root).is_err());
        fs::remove_file(files.join("extra")).unwrap();
        fs::write(files.join(&packages()[1]), "changed").unwrap();
        assert!(verify_files(root).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "builds actual unsigned packages and a disposable local catalog, without any certificate"]
    fn offline_catalog_roundtrip() -> Result<()> {
        let release = build_release()?;
        let tmp = tempfile::tempdir_in(&release.target)?;
        let dest = tmp.path().join("test only");
        let mut order = Vec::new();
        assemble(
            release,
            &dest,
            |p| {
                order.push(p.extension().unwrap().to_owned());
                Ok(())
            },
            |dir| {
                verify_files(dir)?;
                catalog(dir, false)
            },
        )?;
        assert_eq!(order, ["exe", "exe", "exe", "exe", "dll", "msi", "cat"]);
        let zip = dest.join("files").join(&packages()[1]);
        fs::write(&zip, "replacement").map_err(|e| format!("replacing test ZIP: {e}"))?;
        checksum(&zip)?;
        verify_files(&dest)?;
        assert!(catalog(&dest, false).is_err());
        Ok(())
    }
}
