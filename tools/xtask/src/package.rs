use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Build and package the executable paths actually emitted by Cargo, including custom target dirs.
pub fn windows() -> Result<(), Box<dyn Error>> {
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
    let mut build = Command::new(cargo)
        .current_dir(&root)
        .args([
            "build",
            "--locked",
            "--release",
            "--message-format=json-render-diagnostics",
            "-p",
            "orange-streaming",
            "-p",
            "orange-avatar-worker",
            "-p",
            "orange-media-worker",
            "-p",
            "orange-team-server",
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
        }
    }
    if !build.wait()?.success() {
        return Err("release build failed".into());
    }
    let version = env!("CARGO_PKG_VERSION");
    let dir = target.join("installer");
    fs::create_dir_all(&dir)?;
    // WiX reads inputs separately for the FileHash table and for the cabinet.
    // Use private copies so an editor save or another Cargo build cannot change
    // an input between the two reads.
    let inputs = tempfile::Builder::new()
        .prefix("wix-inputs-")
        .tempdir_in(&dir)?;
    let layout = Path::new("packaging/windows");
    fs::create_dir_all(inputs.path().join(layout))?;
    for file in [
        "product.wxs",
        "team-service.md",
        "character-formats.md",
        "blender-authoring.md",
        "platforms.md",
    ] {
        fs::copy(
            root.join(layout).join(file),
            inputs.path().join(layout).join(file),
        )?;
    }
    let name = format!("OrangeStreaming-{version}-x64.msi");
    let path = dir.join(&name);
    let wix = if wix.is_relative() && wix.components().count() > 1 {
        root.join(wix)
    } else {
        wix
    };
    let mut package = Command::new(wix);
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
    for (define, bin) in [
        ("DesktopExe", "orange-streaming"),
        ("MediaWorkerExe", "orange-media-worker"),
        ("AvatarWorkerExe", "orange-avatar-worker"),
        ("TeamServerExe", "orange-team-server"),
    ] {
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
    let mut hash = Sha256::new();
    io::copy(&mut File::open(&path)?, &mut hash)?;
    let digest = hash.finalize();
    fs::write(
        dir.join(format!("{name}.sha256")),
        format!("{digest:x}  {name}\n"),
    )?;
    println!("{}\nSHA-256 {digest:x}", path.display());
    Ok(())
}
