//! Publish a complete version directory in one rename. Never update files
//! in an existing portable directory, even if the version number matches.
use super::{EXECUTABLES, GUIDES, Release, build_release, hash};
use crate::notices;
use serde_json::{Value, json};
use std::{collections::BTreeMap, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const MANIFEST: &str = "portable.json";

fn names() -> impl Iterator<Item = String> {
    EXECUTABLES
        .into_iter()
        .map(|(_, bin)| format!("{bin}.exe"))
        .chain(GUIDES.into_iter().chain(notices::FILES).map(str::to_owned))
}

fn regular(path: &Path) -> Result<u64> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("portable payload must contain non-empty regular files".into());
    }
    Ok(meta.len())
}

fn manifest(dir: &Path) -> Result<Vec<u8>> {
    let mut sums = BTreeMap::new();
    for name in names() {
        let path = dir.join(&name);
        let size = regular(&path)?;
        sums.insert(name, json!({"bytes":size,"sha256":hash(path)?}));
    }
    let index = dir.join("components.json");
    if regular(&index)? > 8 * 1024 * 1024 {
        return Err("oversized component index".into());
    }
    let components: Value = serde_json::from_slice(&fs::read(index)?)?;
    if components["format"] != "orange-components/1"
        || components["release"] != VERSION
        || components["profile"] != "windows"
        || components["target"] != "x86_64-pc-windows-msvc"
        || components["notices_sha256"] != sums["THIRD-PARTY-NOTICES.txt"]["sha256"]
    {
        return Err("portable component index or attributions do not match".into());
    }
    Ok(serde_json::to_vec_pretty(&json!({
        "format":"orange-portable/1","version":VERSION,"architecture":"windows-x64",
        "database_schema":orange_program::team::DATABASE_SCHEMA,"files":sums
    }))?)
}

pub fn verify(dir: &Path) -> Result<()> {
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err("expected a portable directory".into());
    }
    let mut actual = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    actual.sort();
    let mut expected = names()
        .chain(std::iter::once(MANIFEST.into()))
        .map(std::ffi::OsString::from)
        .collect::<Vec<_>>();
    expected.sort();
    if actual != expected {
        return Err("unexpected or missing portable files".into());
    }
    // Never resolve filenames supplied by a manifest. Hash the fixed payload
    // and compare with its canonical manifest instead.
    let record = dir.join(MANIFEST);
    let bytes = manifest(dir)?;
    if regular(&record)? != bytes.len() as u64 || fs::read(&record)? != bytes {
        return Err("portable manifest or file hash mismatch".into());
    }
    println!(
        "Verified {} portable files for {VERSION}",
        expected.len() - 1
    );
    Ok(())
}

pub(super) fn copy_checked(from: &Path, to: &Path) -> Result<()> {
    let size = regular(from)?;
    let digest = hash(from)?;
    if fs::copy(from, to)? != size || hash(to)? != digest {
        return Err("portable input changed during copy".into());
    }
    Ok(())
}

fn publish(release: &Release, make_notices: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let dest = release.target.join(format!("portable-{VERSION}"));
    if dest.try_exists()? {
        return Err(format!("portable version already exists at {}. Select another CARGO_TARGET_DIR or keep using this copy",dest.display()).into());
    }
    let staging = tempfile::Builder::new()
        .prefix("portable-staging-")
        .tempdir_in(&release.target)?;
    let dir = staging.path();
    stage(release, dir, make_notices)?;
    fs::rename(dir, &dest)?;
    let _ = staging.keep();
    println!("Portable workspace: {}", dest.display());
    Ok(())
}

pub(super) fn stage(
    release: &Release,
    dir: &Path,
    make_notices: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    for (_, bin) in EXECUTABLES {
        let src = release.paths.get(bin).ok_or("missing Cargo executable")?;
        copy_checked(Path::new(src), &dir.join(format!("{bin}.exe")))?;
    }
    for name in GUIDES {
        copy_checked(
            &release.root.join("packaging/windows").join(name),
            &dir.join(name),
        )?;
    }
    make_notices(dir)?;
    fs::write(dir.join(MANIFEST), manifest(dir)?)?;
    verify(dir)?;
    Ok(())
}

pub fn package() -> Result<()> {
    let release = build_release()?;
    publish(&release, |dir| notices::generate("windows", dir))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub(in crate::package) fn fixture(root: &Path) -> Release {
        let target = root.join("target with spaces");
        let binaries = target.join("packaging");
        let dev = target.join("release");
        let guides = root.join("packaging/windows");
        for dir in [&binaries, &dev, &guides] {
            fs::create_dir_all(dir).unwrap();
        }
        let mut paths = BTreeMap::new();
        for (_, bin) in EXECUTABLES {
            let name = format!("{bin}.exe");
            let path = binaries.join(&name);
            fs::write(&path, bin).unwrap();
            fs::write(dev.join(name), "running").unwrap();
            paths.insert(bin.into(), path.to_str().unwrap().into());
        }
        for name in GUIDES {
            fs::write(guides.join(name), name).unwrap();
        }
        let lock = super::super::package_lock(&target).unwrap();
        Release {
            root: root.into(),
            target,
            paths,
            _lock: lock,
        }
    }
    pub(in crate::package) fn mock_notices(dir: &Path) -> Result<()> {
        let path = dir.join("THIRD-PARTY-NOTICES.txt");
        fs::write(&path, "attributions")?;
        fs::write(
            dir.join("components.json"),
            serde_json::to_vec(&json!({
                "format":"orange-components/1","release":VERSION,"profile":"windows",
                "target":"x86_64-pc-windows-msvc","notices_sha256":hash(path)?
            }))?,
        )?;
        Ok(())
    }
    #[test]
    fn failed_or_repeated_publication_leaves_running_files_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let release = fixture(temp.path());
        let dest = release.target.join(format!("portable-{VERSION}"));
        assert!(publish(&release, |_| Err("test interruption".into())).is_err());
        assert!(!dest.exists());
        assert!(!fs::read_dir(&release.target).unwrap().any(|f| {
            f.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("portable-staging-")
        }));
        publish(&release, mock_notices).unwrap();
        let old = hash(dest.join(MANIFEST)).unwrap();
        fs::write(&release.paths["orange-media-worker"], "new build").unwrap();
        assert!(publish(&release, |_| panic!("existing version must not be touched")).is_err());
        assert_eq!(hash(dest.join(MANIFEST)).unwrap(), old);
        verify(&dest).unwrap();
        for (_, bin) in EXECUTABLES {
            assert_eq!(
                fs::read_to_string(release.target.join("release").join(format!("{bin}.exe")))
                    .unwrap(),
                "running"
            );
        }
        let second = fs::File::options()
            .read(true)
            .write(true)
            .open(release.target.join(".orange-package.lock"))
            .unwrap();
        assert!(matches!(
            second.try_lock(),
            Err(std::fs::TryLockError::WouldBlock)
        ));
        drop(release);
        second.try_lock().unwrap();
    }
    #[test]
    fn reject_unknown_missing_modified_and_mismatched_attributions() {
        let temp = tempfile::tempdir().unwrap();
        let release = fixture(temp.path());
        publish(&release, mock_notices).unwrap();
        let dest = release.target.join(format!("portable-{VERSION}"));
        let unrelated = dest.join("extra.bin");
        fs::write(&unrelated, "private").unwrap();
        assert!(verify(&dest).is_err());
        fs::remove_file(unrelated).unwrap();
        for name in names().chain(std::iter::once(MANIFEST.into())) {
            let file = dest.join(&name);
            let original = fs::read(&file).unwrap();
            fs::remove_file(&file).unwrap();
            assert!(verify(&dest).is_err());
            let mut altered = original.clone();
            altered[0] ^= 1;
            fs::write(&file, altered).unwrap();
            assert!(verify(&dest).is_err());
            fs::write(&file, original).unwrap();
        }
        verify(&dest).unwrap();
    }
}
