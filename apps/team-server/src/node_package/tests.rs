use super::*;
use tempfile::TempDir;

fn write_manifest(dir: &Path) {
    let sums: std::collections::BTreeMap<_, _> = names()
        .map(|name| (name, digest(dir, name).unwrap()))
        .collect();
    let m = json!({"name":"Orange Streaming Node","platform":"windows-x64","version":VERSION,
        "scene_protocol":1,"node_capture":1,"lease_protocol":1,
        "database_schema":DATABASE_SCHEMA,"sha256":sums});
    fs::write(dir.join(MANIFEST), serde_json::to_vec_pretty(&m).unwrap()).unwrap();
}

fn fixture() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    for name in names() {
        fs::write(dir.join(name), name).unwrap();
    }
    let components = json!({"format":"orange-components/1","release":VERSION,"profile":"node",
        "target":"x86_64-pc-windows-msvc","binaries":["orange-avatar-worker","orange-media-worker","orange-team-server"],
        "notices_sha256":digest(dir,"THIRD-PARTY-NOTICES.txt").unwrap()});
    fs::write(
        dir.join("components.json"),
        serde_json::to_vec(&components).unwrap(),
    )
    .unwrap();
    write_manifest(dir);
    root
}

#[test]
fn offline_scan_distinguishes_a_matching_local_build_from_an_internally_consistent_mix() {
    let node = fixture();
    let dir = node.path();
    let local = fixture();
    assert_eq!(
        check(dir, None).unwrap(),
        check(dir, Some(local.path())).unwrap()
    );
    assert_eq!(
        check(dir, Some(dir)).unwrap_err().0,
        "independent_copy_required"
    );
    for name in BINARIES.into_iter().chain(["team-service.md"]) {
        fs::write(dir.join(name), "other build").unwrap();
        assert_eq!(
            check(dir, None).unwrap_err(),
            ("checksum_mismatch", Some(name))
        );
        write_manifest(dir);
        assert!(check(dir, None).is_ok());
        assert_eq!(
            check(dir, Some(local.path())).unwrap_err(),
            ("local_mismatch", Some(name))
        );
        fs::write(dir.join(name), name).unwrap();
        write_manifest(dir);
    }
}
#[test]
fn reject_incompatible_node_and_ambiguous_or_untrusted_manifest_keys() {
    let node = fixture();
    let dir = node.path();
    let path = dir.join(MANIFEST);
    let original = fs::read_to_string(&path).unwrap();
    for (key, value) in [
        ("version", json!("0.2.191")),
        ("database_schema", json!(DATABASE_SCHEMA - 1)),
        ("scene_protocol", json!(0)),
        ("node_capture", json!(0)),
        ("lease_protocol", json!(0)),
    ] {
        let mut doc: Value = serde_json::from_str(&original).unwrap();
        doc[key] = value;
        fs::write(&path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
        assert_eq!(check(dir, None).unwrap_err().0, "incompatible_node");
    }
    for malformed in [
        original.replace("route.example.json", "../private-key.txt"),
        original.replacen('{', "{\n  \"version\": \"private\",", 1),
        "x".repeat(16385),
    ] {
        fs::write(&path, malformed).unwrap();
        assert!(check(dir, None).is_err());
    }
}

#[test]
fn reject_extra_missing_replaced_or_empty_payloads_without_reporting_foreign_names() {
    let node = fixture();
    let dir = node.path();
    let path = dir.join("route.example.json");
    let extra = dir.join("do-not-print-this-name");
    fs::write(&extra, "secret").unwrap();
    assert_eq!(check(dir, None).unwrap_err(), ("unexpected_contents", None));
    fs::remove_file(extra).unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(check(dir, None).unwrap_err().0, "missing_files");
    fs::create_dir(&path).unwrap();
    assert_eq!(check(dir, None).unwrap_err().0, "invalid_file");
    fs::remove_dir(&path).unwrap();
    fs::write(&path, "").unwrap();
    assert_eq!(check(dir, None).unwrap_err().0, "invalid_file");
}

#[test]
fn refuse_inconsistent_components_even_after_regenerating_the_manifest() {
    let node = fixture();
    let dir = node.path();
    fs::write(dir.join("THIRD-PARTY-NOTICES.txt"), "other release").unwrap();
    write_manifest(dir);
    assert_eq!(check(dir, None).unwrap_err().0, "invalid_components");
}
