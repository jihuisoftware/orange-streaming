//! Temporary media files are created beside their final output. Windows
//! native file APIs used by tempfile need an extended path for deep folders.
//! Keep the caller's original path for display, history and scene data.
use std::{borrow::Cow, io, path::Path};

#[cfg(windows)]
fn long(path: &Path, suffix: usize) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    let full = std::path::absolute(path)?;
    Ok(full
        .as_os_str()
        .encode_wide()
        .count()
        .saturating_add(suffix)
        >= 260)
}

/// Allow room for a generated temporary name and its separator.
pub fn directory(dir: &Path) -> io::Result<Cow<'_, Path>> {
    #[cfg(windows)]
    if !dir.as_os_str().is_empty() && long(dir, 48)? {
        return dir.canonicalize().map(Cow::Owned);
    }
    Ok(Cow::Borrowed(dir))
}

/// Keep temporary scene assets in the configured scratch area. With a
/// long TMP, the system temp resolver may fall back to a different folder.
/// Use the explicit absolute directory for that case only.
pub fn scratch() -> io::Result<tempfile::TempDir> {
    #[cfg(windows)]
    if let Some(dir) = ["TMP", "TEMP"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        && dir.is_absolute()
        && long(&dir, 16)?
    {
        return tempfile::tempdir_in(directory(&dir)?);
    }
    tempfile::tempdir()
}

/// Create the temporary file on the destination volume. Use the second
/// return value only for publication, never in a user-visible reference.
pub fn stage_for(path: &Path) -> io::Result<(tempfile::NamedTempFile, Cow<'_, Path>)> {
    let output = destination(path)?;
    let parent = output.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let temp = tempfile::NamedTempFile::new_in(directory(parent)?)?;
    Ok((temp, output))
}

/// Resolve only the existing parent. Resolving the leaf could follow a
/// link, redirecting a replacement or bypassing the collision check.
pub fn destination(path: &Path) -> io::Result<Cow<'_, Path>> {
    #[cfg(windows)]
    if long(path, 0)? {
        let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
        let name = path.file_name().ok_or_else(invalid)?;
        let text = name.to_string_lossy();
        if text.ends_with(['.', ' '])
            || text.contains(':')
            || !path
                .as_os_str()
                .as_encoded_bytes()
                .ends_with(name.as_encoded_bytes())
        {
            return Err(invalid());
        }
        let dir = path.parent().ok_or_else(invalid)?;
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        return Ok(Cow::Owned(dir.canonicalize()?.join(name)));
    }
    Ok(Cow::Borrowed(path))
}
