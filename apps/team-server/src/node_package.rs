//! Offline verification of an extracted Windows node. Only names compiled
//! into this verifier can ever reach the filesystem. No worker is launched.
use orange_program::team::DATABASE_SCHEMA;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
};

#[cfg(test)]
mod tests;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const MANIFEST: &str = "manifest.json";
const BINARIES: [&str; 3] = [
    "orange-avatar-worker.exe",
    "orange-media-worker.exe",
    "orange-team-server.exe",
];
const DOCUMENTS: [&str; 5] = [
    "components.json",
    "THIRD-PARTY-NOTICES.txt",
    "node-quickstart.md",
    "team-service.md",
    "route.example.json",
];
const MIB: u64 = 1024 * 1024;
type Issue = (&'static str, Option<&'static str>);
type Result<T> = std::result::Result<T, Issue>;

fn names() -> impl Iterator<Item = &'static str> {
    BINARIES.into_iter().chain(DOCUMENTS)
}
fn plain(path: &Path, dir: bool) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    if dir {
        meta.is_dir()
    } else {
        meta.is_file() && meta.len() > 0
    }
}
fn read_file(dir: &Path, name: &'static str, limit: u64) -> Result<impl Read> {
    let path = dir.join(name);
    let issue = ("invalid_file", Some(name));
    if !plain(&path, false) {
        return Err(issue);
    }
    let file = fs::File::open(path).map_err(|_| issue)?;
    let len = file.metadata().map_err(|_| issue)?.len();
    if len == 0 || len > limit {
        return Err(issue);
    }
    Ok(file.take(limit + 1))
}
fn digest(dir: &Path, name: &'static str) -> Result<String> {
    let limit = if BINARIES.contains(&name) {
        512 * MIB
    } else {
        8 * MIB
    };
    let mut hasher = Sha256::new();
    let len = io::copy(&mut read_file(dir, name, limit)?, &mut hasher)
        .map_err(|_| ("invalid_file", Some(name)))?;
    if len == 0 || len > limit {
        return Err(("invalid_file", Some(name)));
    }
    Ok(format!("{:x}", hasher.finalize()))
}
fn document(dir: &Path, name: &'static str, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    read_file(dir, name, limit)?
        .read_to_end(&mut bytes)
        .map_err(|_| ("invalid_file", Some(name)))?;
    if bytes.len() as u64 > limit {
        return Err(("invalid_file", Some(name)));
    }
    Ok(bytes)
}

fn check(dir: &Path, local: Option<&Path>) -> Result<String> {
    if !plain(dir, true) {
        return Err(("invalid_directory", None));
    }
    let issue = ("unexpected_contents", None);
    let mut entries = 0;
    for entry in fs::read_dir(dir).map_err(|_| issue)? {
        let name = entry.map_err(|_| issue)?.file_name();
        if name != MANIFEST && !names().any(|fixed| name == fixed) {
            return Err(issue);
        }
        entries += 1;
    }
    if entries != names().count() + 1 {
        return Err(("missing_files", None));
    }
    let bytes = document(dir, MANIFEST, 16 * 1024)?;
    let bad = ("invalid_manifest", Some(MANIFEST));
    let m: Value = serde_json::from_slice(&bytes).map_err(|_| bad)?;
    // The packager writes canonical pretty JSON. Re-encoding also detects
    // duplicate properties instead of silently trusting the last value.
    if serde_json::to_vec_pretty(&m).map_err(|_| bad)? != bytes
        || m.as_object().is_none_or(|v| v.len() != 8)
        || m["name"] != "Orange Streaming Node"
        || m["platform"] != "windows-x64"
    {
        return Err(bad);
    }
    if m["version"] != VERSION
        || m["database_schema"] != DATABASE_SCHEMA
        || m["scene_protocol"] != 1
        || m["lease_protocol"] != 1
        || m["node_capture"] != 1
    {
        return Err(("incompatible_node", Some(MANIFEST)));
    }
    let sums = m["sha256"].as_object().ok_or(bad)?;
    if sums.len() != names().count() || names().any(|n| !sums.contains_key(n)) {
        return Err(bad);
    }
    if let Some(other) = local {
        let err = ("independent_copy_required", None);
        if !plain(other, true)
            || other.canonicalize().map_err(|_| err)? == dir.canonicalize().map_err(|_| err)?
        {
            return Err(err);
        }
    }
    for name in names() {
        let actual = digest(dir, name)?;
        if sums[name] != actual {
            return Err(("checksum_mismatch", Some(name)));
        }
        if let Some(other) = local
            && (BINARIES.contains(&name) || name == "team-service.md")
            && digest(other, name).ok().as_deref() != Some(actual.as_str())
        {
            return Err(("local_mismatch", Some(name)));
        }
    }
    let invalid = ("invalid_components", Some("components.json"));
    let index: Value =
        serde_json::from_slice(&document(dir, "components.json", 8 * MIB)?).map_err(|_| invalid)?;
    if index["format"] != "orange-components/1"
        || index["release"] != VERSION
        || index["profile"] != "node"
        || index["target"] != "x86_64-pc-windows-msvc"
        || index["binaries"]
            != json!([
                "orange-avatar-worker",
                "orange-media-worker",
                "orange-team-server"
            ])
        || index["notices_sha256"] != sums["THIRD-PARTY-NOTICES.txt"]
    {
        return Err(invalid);
    }
    Ok(format!("{:x}", Sha256::digest(&bytes)))
}

pub(super) fn run(dir: &Path, match_local: bool) -> std::result::Result<(), &'static str> {
    let exe = std::env::current_exe().ok();
    let result = if match_local {
        exe.as_deref()
            .and_then(Path::parent)
            .ok_or(("local_unavailable", None))
            .and_then(|local| check(dir, Some(local)))
    } else {
        check(dir, None)
    };
    let (status, component, manifest) = match &result {
        Ok(hash) => ("verified", None, Some(hash)),
        Err((status, component)) => (*status, *component, None),
    };
    println!(
        "{}",
        json!({"version":VERSION,"database_schema":DATABASE_SCHEMA,"status":status,
        "component":component,"manifest_sha256":manifest,"files_verified":if result.is_ok(){9}else{0},
        "matched_local":match_local && result.is_ok()})
    );
    result
        .map(|_| ())
        .map_err(|_| "node package verification failed")
}
