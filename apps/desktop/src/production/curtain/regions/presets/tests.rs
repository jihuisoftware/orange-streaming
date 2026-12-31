use super::*;
use orange_program::canvas::Canvas;
use serde_json::json;

#[test]
fn opening_masks_files_are_bounded_content_only_and_never_overwrite() {
    let preset = decode(EXAMPLE).unwrap();
    assert_eq!(preset.rows(Canvas::Landscape)[0].x, 0);
    assert_eq!(preset.rows(Canvas::Portrait)[0].x, 750);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("课堂演示.orange-masks");
    write(&path.with_extension(""), &preset).unwrap();
    assert_eq!(read(&path).unwrap(), preset);
    assert!(write(&path, &preset).is_err());
    assert!(write(&path.with_extension("txt"), &preset).is_err());
    assert!(write(&temp.path().join("empty"), &Masks::default()).is_err());
    assert_eq!(read(&path).unwrap(), preset);
    let template: serde_json::Value = serde_json::from_slice(EXAMPLE).unwrap();
    for (pointer, value) in [
        ("/version", json!(2)),
        ("/masks/portrait/0/w", json!(0)),
        ("/masks/landscape/0/y", json!(1)),
        (
            "/masks/portrait",
            json!(vec![template["masks"]["portrait"][0].clone(); 9]),
        ),
        ("/masks/landscape", json!(null)),
    ] {
        let mut invalid = template.clone();
        *invalid.pointer_mut(pointer).unwrap() = value;
        assert!(decode(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    for scope in ["", "/masks", "/masks/landscape/0"] {
        let mut invalid = template.clone();
        invalid.pointer_mut(scope).unwrap()["scene"] = json!("private");
        assert!(decode(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
    let oversized = temp.path().join("large.orange-masks");
    std::fs::write(&oversized, vec![b' '; BYTES as usize + 1]).unwrap();
    assert!(read(&oversized).is_err());
}
