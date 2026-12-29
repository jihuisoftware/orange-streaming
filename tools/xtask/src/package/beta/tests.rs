use super::*;
use crate::package::portable::tests::{fixture, mock_notices};

fn build(root: &Path) -> Result<(Release, PathBuf)> {
    let release = fixture(root);
    let stage = release.target.join("staging");
    fs::create_dir_all(stage.join("installer"))?;
    fs::create_dir(release.target.join("installer"))?;
    let dir = portable_dir(&stage);
    fs::create_dir(&dir)?;
    portable::stage(&release, &dir, mock_notices)?;
    for name in signing::packages() {
        let file = installer(&stage)?.join(&name);
        fs::write(&file, name)?;
        checksum(&file)?;
    }
    Ok((release, stage))
}

#[test]
fn a_complete_beta_binds_the_two_archives_and_portable_manifest() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let (release, stage) = build(temp.path())?;
    let root = &release.target;
    let out = installer(root)?;
    fs::write(out.join("previous.msi"), "previous version")?;
    publish(&stage, root)?;
    verify(root)?;
    assert!(available(root).is_err());
    assert_eq!(fs::read(out.join("previous.msi"))?, b"previous version");
    let receipt_path = out.join(receipt_name());
    let bytes = fs::read(&receipt_path)?;
    assert!(!String::from_utf8_lossy(&bytes).contains("target with spaces"));
    for name in signing::packages() {
        let archive = out.join(&name);
        fs::write(&archive, "another build")?;
        assert!(verify(root).is_err());
        checksum(&archive)?;
        assert!(verify(root).is_err());
        fs::write(&archive, name)?;
        checksum(&archive)?;
    }
    verify(root)?;
    fs::write(&receipt_path, br#"{"archive":"../not-a-package"}"#)?;
    assert!(verify(root).is_err());
    fs::write(receipt_path, bytes)?;
    fs::write(portable_dir(root).join("studio.md"), b"changed guide")?;
    assert!(verify(root).is_err());
    Ok(())
}

#[test]
fn existing_or_incomplete_artifacts_never_get_a_receipt() -> Result<()> {
    for conflict in payloads().chain([receipt_name()]) {
        let temp = tempfile::tempdir()?;
        let (release, stage) = build(temp.path())?;
        let dir = installer(&release.target)?;
        let occupied = dir.join(conflict);
        fs::write(&occupied, b"keep")?;
        assert!(publish(&stage, &release.target).is_err());
        assert_eq!(fs::read(occupied)?, b"keep");
        assert_eq!(fs::read_dir(dir)?.count(), 1);
        assert!(!portable_dir(&release.target).exists());
    }
    let temp = tempfile::tempdir()?;
    let (release, stage) = build(temp.path())?;
    let node = installer(&stage)?.join(&signing::packages()[1]);
    fs::write(node, b"incomplete")?;
    assert!(publish(&stage, &release.target).is_err());
    assert_eq!(fs::read_dir(installer(&release.target)?)?.count(), 0);
    assert!(!portable_dir(&release.target).exists());
    Ok(())
}

#[test]
fn guard_against_mixed_executable_and_guide_copies() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let a = temp.path().join("copy");
    let b = temp.path().join("original");
    fs::write(&a, "abc")?;
    fs::write(&b, "abc")?;
    same_file(&a, &b)?;
    fs::write(&a, "abd")?;
    assert!(same_file(&a, &b).is_err());
    fs::write(&a, "")?;
    assert!(same_file(&a, &b).is_err());
    Ok(())
}
