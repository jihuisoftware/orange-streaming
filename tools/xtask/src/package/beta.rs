//! Assemble an unsigned Windows beta from one locked build. A receipt is
//! published last, only after all final paths reproduce the staged hashes.
use super::{
    EXECUTABLES, GUARD, GUARD_FILE, Release, build_msi, build_release, checksum, hash,
    node_archive, portable, signing,
};
use serde_json::json;
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

const VERSION: &str = env!("CARGO_PKG_VERSION");
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn portable_dir(target: &Path) -> PathBuf {
    target.join(format!("portable-{VERSION}"))
}
fn receipt_name() -> String {
    format!("OrangeStreaming-{VERSION}-x64.beta.json")
}
fn regular(path: &Path) -> Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("expected a nonempty regular beta file".into());
    }
    Ok(meta.len())
}

pub(super) fn same_file(actual: &Path, expected: &Path) -> Result<()> {
    if regular(actual)? != regular(expected)? || hash(actual)? != hash(expected)? {
        return Err(format!(
            "beta payload differs for {}",
            expected.file_name().unwrap_or_default().to_string_lossy()
        )
        .into());
    }
    Ok(())
}

fn exact(path: &Path, expected: &[u8]) -> Result<()> {
    if regular(path)? != expected.len() as u64 || fs::read(path)? != expected {
        return Err(format!("unexpected beta file contents at {}", path.display()).into());
    }
    Ok(())
}
fn installer(target: &Path) -> Result<PathBuf> {
    let dir = target.join("installer");
    if !fs::symlink_metadata(&dir)?.is_dir() {
        return Err("expected installer directory".into());
    }
    Ok(dir)
}

// Derive every path from the compiled version. A copied receipt is data,
// never a source of executable names, commands or paths to open.
fn receipt(target: &Path) -> Result<Vec<u8>> {
    let dir = installer(target)?;
    let portable = portable_dir(target);
    portable::verify(&portable)?;
    let mut archives = std::collections::BTreeMap::new();
    for name in signing::packages() {
        let file = dir.join(&name);
        let size = regular(&file)?;
        let digest = hash(file)?;
        exact(
            &dir.join(format!("{name}.sha256")),
            format!("{digest}  {name}\n").as_bytes(),
        )?;
        archives.insert(name, json!({"bytes":size,"sha256":digest}));
    }
    Ok(serde_json::to_vec_pretty(&json!({
        "format":"orange-windows-beta/1","version":VERSION,"architecture":"windows-x64",
        "database_schema":orange_program::team::DATABASE_SCHEMA,
        "portable_manifest_sha256":hash(portable.join("portable.json"))?,
        "archives":archives
    }))?)
}

pub fn verify(target: &Path) -> Result<()> {
    let index = installer(target)?.join(receipt_name());
    let expected = receipt(target)?;
    exact(&index, &expected)?;
    println!("Verified Windows beta {VERSION}, including portable files, MSI and node archive");
    Ok(())
}

fn payloads() -> impl Iterator<Item = String> {
    signing::packages()
        .into_iter()
        .flat_map(|name| [name.clone(), format!("{name}.sha256")])
}

fn available(target: &Path) -> Result<()> {
    let dir = installer(target)?;
    for path in payloads()
        .chain([receipt_name()])
        .map(|name| dir.join(name))
        .chain([portable_dir(target)])
    {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
            Ok(_) => {
                return Err(format!(
                    "beta output already exists at {}. Choose a new CARGO_TARGET_DIR",
                    path.display()
                )
                .into());
            }
        }
    }
    Ok(())
}

fn publish(stage: &Path, target: &Path) -> Result<()> {
    let expected = receipt(stage)?;
    let prepared = installer(stage)?;
    let index = prepared.join(receipt_name());
    fs::write(&index, &expected)?;
    available(target)?;
    let out = installer(target)?;
    // Hard links cannot replace an existing file. Staging is on the target
    // volume and drops after publication, leaving one copy per artifact.
    for name in payloads() {
        fs::hard_link(prepared.join(&name), out.join(name))?;
    }
    fs::rename(portable_dir(stage), portable_dir(target))?;
    if receipt(target)? != expected {
        return Err("beta changed during publication".into());
    }
    fs::hard_link(index, out.join(receipt_name()))?;
    Ok(())
}

pub fn package() -> Result<()> {
    let mut release = build_release()?;
    fs::create_dir_all(release.target.join("installer"))?;
    available(&release.target)?;
    let stage = tempfile::Builder::new()
        .prefix("beta-staging-")
        .tempdir_in(&release.target)?;
    assemble(&mut release, stage.path())?;
    publish(stage.path(), &release.target)?;
    verify(&release.target)?;
    println!(
        "Beta receipt: {}",
        installer(&release.target)?.join(receipt_name()).display()
    );
    Ok(())
}

fn assemble(release: &mut Release, stage: &Path) -> Result<()> {
    let dir = stage.join("installer");
    let standalone = portable_dir(stage);
    fs::create_dir(&dir)?;
    fs::create_dir(&standalone)?;
    portable::stage(release, &standalone, |dir| {
        crate::notices::generate("windows", dir)
    })?;

    // Use the verified copies as the sole source of executables for both
    // archives. A later Cargo invocation cannot swap a worker mid-package.
    for (_, bin) in EXECUTABLES {
        let src = standalone.join(format!("{bin}.exe"));
        release.paths.insert(
            bin.into(),
            src.to_str().ok_or("invalid beta staging path")?.into(),
        );
    }
    let guard = stage.join(GUARD_FILE);
    portable::copy_checked(
        Path::new(release.paths.get(GUARD).ok_or("missing guard")?),
        &guard,
    )?;
    release.paths.insert(
        GUARD.into(),
        guard.to_str().ok_or("invalid guard path")?.into(),
    );
    let msi = build_msi(release, &dir)?;
    signing::check_embedded(release, &msi, Some(&standalone))?;
    checksum(&msi)?;
    checksum(&node_archive(release, &dir, Some(&standalone))?)?;
    Ok(())
}
