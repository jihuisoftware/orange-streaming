use orange_avatar::{Pack, Pose};

#[test]
fn missing_layers_and_unbound_3d_nodes_identify_the_bad_reference() {
    let mut duck = orange_avatar::builtin("orange-duck").unwrap();
    duck.files.remove("body.png");
    assert!(duck.load().err().unwrap().to_string().contains("body.png"));
    let mut fox = orange_avatar::builtin("copper-fox").unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(&fox.manifest).unwrap();
    m["renderer"]["bindings"][0]["node"] = "Fox/DoesNotExist".into();
    fox.manifest = serde_json::to_vec(&m).unwrap();
    assert!(
        fox.load()
            .err()
            .unwrap()
            .to_string()
            .contains("Fox/DoesNotExist")
    );
}

#[test]
fn imported_version_survives_loss_of_authoring_folder_and_detects_asset_changes() {
    let pack = orange_avatar::builtin("orange-duck").unwrap();
    let root = tempfile::tempdir().unwrap();
    let hash = pack.install(root.path()).unwrap();
    let dir = root.path().join(&hash);
    let installed = Pack::from_directory(&dir).unwrap();
    assert_eq!(installed.digest(), hash);
    assert_eq!(
        installed
            .load()
            .unwrap()
            .render(Pose::default(), 128, 72)
            .unwrap()
            .as_raw(),
        pack.load()
            .unwrap()
            .render(Pose::default(), 128, 72)
            .unwrap()
            .as_raw()
    );
    std::fs::write(dir.join("eyes.png"), b"modified").unwrap();
    assert!(pack.install(root.path()).is_err());
}

#[test]
fn layer_paths_cannot_escape_pack_directory() {
    let root = tempfile::tempdir().unwrap();
    let mut pack = orange_avatar::builtin("orange-duck").unwrap();
    let mut m: serde_json::Value = serde_json::from_slice(&pack.manifest).unwrap();
    m["renderer"]["layers"][0]["file"] = "../outside.png".into();
    pack.manifest = serde_json::to_vec(&m).unwrap();
    std::fs::write(root.path().join("character.json"), pack.manifest).unwrap();
    assert!(
        Pack::from_directory(root.path())
            .err()
            .unwrap()
            .to_string()
            .contains("非法角色文件路径")
    );
}
