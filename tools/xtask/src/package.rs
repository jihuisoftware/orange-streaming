use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub mod beta;
pub mod portable;
pub mod signing;

const GUARD: &str = "orange_installer_guard";
const GUARD_FILE: &str = "orange_installer_guard.dll";
const GUIDES: [&str; 5] = [
    "studio.md",
    "team-service.md",
    "character-formats.md",
    "blender-authoring.md",
    "platforms.md",
];

const EXECUTABLES: [(&str, &str); 4] = [
    ("DesktopExe", "orange-streaming"),
    ("MediaWorkerExe", "orange-media-worker"),
    ("AvatarWorkerExe", "orange-avatar-worker"),
    ("TeamServerExe", "orange-team-server"),
];

fn hash(path: impl AsRef<Path>) -> io::Result<String> {
    let mut h = Sha256::new();
    io::copy(&mut File::open(path)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}

fn checksum(path: &Path) -> Result<(), Box<dyn Error>> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("missing filename")?;
    let digest = hash(path)?;
    fs::write(
        path.with_file_name(format!("{name}.sha256")),
        format!("{digest}  {name}\n"),
    )?;
    println!("{}\nSHA-256 {digest}", path.display());
    Ok(())
}

/// Build and package the executable paths actually emitted by Cargo, including custom target dirs.
struct Release {
    root: PathBuf,
    target: PathBuf,
    paths: BTreeMap<String, String>,
    // Hold through copying, verification and publication so concurrent
    // packaging commands cannot exchange inputs between Cargo invocations.
    _lock: File,
}

fn package_lock(target: &Path) -> io::Result<File> {
    fs::create_dir_all(target)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(target.join(".orange-package.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn build_release() -> Result<Release, Box<dyn Error>> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err("Windows x64 packaging requires an x64 Windows build host".into());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?;
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let meta = Command::new(&cargo)
        .current_dir(&root)
        .args(["metadata", "--no-deps", "--locked", "--format-version=1"])
        .output()?;
    if !meta.status.success() {
        return Err("cargo metadata failed".into());
    }
    let metadata: Value = serde_json::from_slice(&meta.stdout)?;
    let target = PathBuf::from(
        metadata["target_directory"]
            .as_str()
            .ok_or("missing Cargo target directory")?,
    );
    let lock = package_lock(&target)?;
    let mut build = Command::new(cargo)
        .current_dir(&root)
        .args([
            "build",
            "--locked",
            "--profile",
            "packaging",
            "--message-format=json-render-diagnostics",
            "-p",
            "orange-streaming",
            "-p",
            "orange-avatar-worker",
            "-p",
            "orange-media-worker",
            "-p",
            "orange-team-server",
            "-p",
            "orange-installer-guard",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut paths = BTreeMap::new();
    for line in BufReader::new(build.stdout.take().ok_or("missing Cargo build pipe")?).lines() {
        let item: Value = serde_json::from_str(&line?)?;
        if item["reason"] == "compiler-artifact"
            && let (Some(name), Some(exe)) =
                (item["target"]["name"].as_str(), item["executable"].as_str())
        {
            paths.insert(name.to_owned(), exe.to_owned());
        } else if item["reason"] == "compiler-artifact"
            && item["target"]["name"] == GUARD
            && let Some(file) = item["filenames"].as_array().and_then(|files| {
                files
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|f| Path::new(f).ends_with(GUARD_FILE))
            })
        {
            paths.insert(GUARD.into(), file.to_owned());
        }
    }
    if !build.wait()?.success() {
        return Err("release build failed".into());
    }
    // Check the actual service binary before publishing any of the three
    // Windows packages. A version label alone missed a prior schema mismatch.
    let probe = Command::new(
        paths
            .get("orange-team-server")
            .ok_or("missing team service")?,
    )
    .arg("--version")
    .env_remove("ORANGE_DATABASE_URL")
    .output()?;
    let team: Value = serde_json::from_slice(&probe.stdout)?;
    if !probe.status.success()
        || team["version"] != env!("CARGO_PKG_VERSION")
        || team["database_schema"] != orange_program::team::DATABASE_SCHEMA
    {
        return Err("team service version or schema mismatch".into());
    }
    Ok(Release {
        root,
        target,
        paths,
        _lock: lock,
    })
}

pub fn windows() -> Result<(), Box<dyn Error>> {
    let release = build_release()?;
    let dir = release.target.join("installer");
    checksum(&build_msi(&release, &dir)?)
}

fn wix_path(root: &Path, target: &Path) -> PathBuf {
    let wix = env::var_os("WIX_EXE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let local = target.join("packaging-tools/wix.exe");
            if local.is_file() {
                local
            } else {
                PathBuf::from("wix.exe")
            }
        });
    if wix.is_relative() && wix.components().count() > 1 {
        root.join(wix)
    } else {
        wix
    }
}

fn build_msi(release: &Release, dir: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let Release {
        root,
        target,
        paths,
        ..
    } = release;
    let version = env!("CARGO_PKG_VERSION");
    fs::create_dir_all(dir)?;
    // WiX reads inputs separately for the FileHash table and for the cabinet.
    // Use private copies so an editor save or another Cargo build cannot change
    // an input between the two reads.
    let inputs = tempfile::Builder::new()
        .prefix("wix-inputs-")
        .tempdir_in(dir)?;
    crate::notices::generate("windows", inputs.path())?;
    let layout = Path::new("packaging/windows");
    fs::create_dir_all(inputs.path().join(layout))?;
    for file in std::iter::once("product.wxs").chain(GUIDES) {
        fs::copy(
            root.join(layout).join(file),
            inputs.path().join(layout).join(file),
        )?;
    }
    fs::copy(
        paths.get(GUARD).ok_or("missing installer guard DLL")?,
        inputs.path().join(GUARD_FILE),
    )?;
    let name = format!("OrangeStreaming-{version}-x64.msi");
    let path = dir.join(&name);
    let mut package = Command::new(wix_path(root, target));
    package
        .current_dir(inputs.path())
        .args([
            "build",
            "packaging/windows/product.wxs",
            "-arch",
            "x64",
            "-d",
        ])
        .arg(format!("ProductVersion={version}"));
    for (define, bin) in EXECUTABLES {
        let file = paths
            .get(bin)
            .ok_or_else(|| format!("missing Cargo artifact {bin}"))?;
        let staged_name = format!("{bin}.exe");
        fs::copy(file, inputs.path().join(&staged_name))?;
        package.arg("-d").arg(format!("{define}={staged_name}"));
    }
    if !package.arg("-o").arg(&path).status()?.success() {
        return Err("WiX build failed".into());
    }
    Ok(path)
}

/// Archive only explicitly staged files, then check the actual extracted bytes.
pub fn node() -> Result<(), Box<dyn Error>> {
    let release = build_release()?;
    let dir = release.target.join("installer");
    checksum(&build_node(&release, &dir)?)
}

fn build_node(release: &Release, dir: &Path) -> Result<PathBuf, Box<dyn Error>> {
    node_archive(release, dir, None)
}

fn node_archive(
    release: &Release,
    dir: &Path,
    portable: Option<&Path>,
) -> Result<PathBuf, Box<dyn Error>> {
    let Release { root, paths, .. } = release;
    let version = env!("CARGO_PKG_VERSION");
    fs::create_dir_all(dir)?;
    let stage = tempfile::tempdir_in(dir)?;
    let inputs = stage.path();
    let mut sums = BTreeMap::new();
    crate::notices::generate("node", inputs)?;
    for file in crate::notices::FILES {
        sums.insert(file.to_owned(), hash(inputs.join(file))?);
    }
    for &(_, bin) in &EXECUTABLES[1..] {
        let path = paths.get(bin).ok_or("missing release binary")?;
        let name = format!("{bin}.exe");
        let file = inputs.join(&name);
        fs::copy(path, &file)?;
        sums.insert(name, hash(file)?);
    }
    for name in [
        "node-quickstart.md",
        "team-service.md",
        "route.example.json",
    ] {
        let file = inputs.join(name);
        fs::copy(root.join("packaging/windows").join(name), &file)?;
        sums.insert(name.to_string(), hash(file)?);
    }
    let probe = Command::new(inputs.join("orange-media-worker.exe"))
        .arg("--scene-protocol")
        .output()?;
    let value: Value = serde_json::from_slice(&probe.stdout)?;
    if !probe.status.success()
        || value["version"] != version
        || value["protocol"] != 1
        || value["node_capture"] != 1
        || value["lease_protocol"] != 1
        || value["publish_lease_ms"] != orange_program::team::PUBLISH_LEASE_MS
    {
        return Err("incorrect scene protocol or release version".into());
    }
    fs::write(
        inputs.join("manifest.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "name":"Orange Streaming Node","platform":"windows-x64","version":version,"scene_protocol":1,"node_capture":1,"lease_protocol":1,
            "database_schema":orange_program::team::DATABASE_SCHEMA,"sha256":sums
        }))?,
    )?;
    sums.insert("manifest.json".into(), hash(inputs.join("manifest.json"))?);
    let name = format!("OrangeStreaming-Node-{version}-x64.zip");
    let path = dir.join(&name);
    let tar = PathBuf::from(env::var_os("SystemRoot").ok_or("missing SystemRoot")?)
        .join("System32/tar.exe");
    let temp = tempfile::tempdir_in(dir)?;
    let zip = temp.path().join(&name);
    if !Command::new(&tar)
        .current_dir(inputs)
        .args(["-a", "-cf"])
        .arg(&zip)
        .args(sums.keys())
        .status()?
        .success()
    {
        return Err("could not create node archive".into());
    }
    let check = tempfile::tempdir_in(dir)?;
    if !Command::new(&tar)
        .current_dir(check.path())
        .arg("-xf")
        .arg(&zip)
        .status()?
        .success()
        || fs::read_dir(check.path())?.count() != sums.len()
    {
        return Err("node archive payload incomplete".into());
    }
    for (file, expected) in &sums {
        if hash(check.path().join(file))? != *expected {
            return Err(format!("node archive hash mismatch for {file}").into());
        }
    }
    if let Some(portable) = portable {
        for name in EXECUTABLES[1..]
            .iter()
            .map(|(_, bin)| format!("{bin}.exe"))
            .chain(["team-service.md".to_owned()])
        {
            beta::same_file(&check.path().join(&name), &portable.join(&name))?;
        }
    }
    // Verify the extracted result through the same offline entry point
    // available on a deployment host, without launching a staged worker.
    let mut verifier = Command::new(
        paths
            .get("orange-team-server")
            .ok_or("missing team service")?,
    );
    verifier
        .arg("check-node-package")
        .arg(check.path())
        .env_remove("ORANGE_DATABASE_URL");
    if portable.is_some() {
        verifier.arg("--match-local");
    }
    let report = verifier.output()?;
    let checked: Value = serde_json::from_slice(&report.stdout)?;
    if !report.status.success()
        || checked["status"] != "verified"
        || checked["version"] != version
        || checked["database_schema"] != orange_program::team::DATABASE_SCHEMA
        || checked["matched_local"] != portable.is_some()
        || checked["files_verified"] != sums.len()
        || checked["manifest_sha256"] != sums["manifest.json"]
    {
        return Err("extracted node failed offline verification".into());
    }
    fs::rename(zip, &path)?;
    println!("Verified {} node files", sums.len());
    Ok(path)
}
