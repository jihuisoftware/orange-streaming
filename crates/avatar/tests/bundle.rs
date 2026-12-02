use orange_avatar::{BUNDLE_LIMIT, Pack};
use serde_json::json;
use sha2::{Digest, Sha256};
fn encode(fields: &[&[u8]]) -> Vec<u8> {
    let mut bytes = vec![];
    for data in fields {
        bytes.extend((data.len() as u64).to_le_bytes());
        bytes.extend(*data);
    }
    bytes
}
#[test]
fn transport_preserves_old_digests_and_exactly_the_declared_files() {
    for id in ["orange-duck", "studio-fox", "seed-san"] {
        let source = orange_avatar::builtin(id).unwrap();
        let mut bytes = vec![];
        source.write_bundle(&mut bytes).unwrap();
        assert!(bytes.len() <= BUNDLE_LIMIT);
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), source.digest());
        let decoded = Pack::from_bundle(&bytes).unwrap();
        assert_eq!(decoded.files, source.files);
        assert_eq!(decoded.manifest, source.manifest);
        assert!(Pack::from_bundle(&bytes[..bytes.len() - 1]).is_err());
        bytes.push(0);
        assert!(Pack::from_bundle(&bytes).is_err());
    }
}
#[test]
fn transferred_names_and_lengths_are_checked_before_materialization() {
    for names in [
        vec!["../x"],
        vec!["foo\\file"],
        vec!["CON.png"],
        vec!["case.png", "CASE.png"],
        vec!["x", "x/y"],
        vec!["Character.JSON/x"],
        vec!["file."],
    ] {
        let layers: Vec<_> = names
            .iter()
            .map(|f| json!({"file":f,"mouth_range":[0,100]}))
            .collect();
        let m=serde_json::to_vec(&json!({"schema_version":1,"id":"test","version":"1","name":"test","attribution":"test","renderer":{"kind":"layers","layers":layers}})).unwrap();
        let mut parts = vec![m.as_slice()];
        let mut sorted = names;
        sorted.sort();
        for name in sorted {
            parts.extend([name.as_bytes(), b"x".as_slice()]);
        }
        assert!(Pack::from_bundle(&encode(&parts)).is_err());
    }
    assert!(Pack::from_bundle(&u64::MAX.to_le_bytes()).is_err());
}
