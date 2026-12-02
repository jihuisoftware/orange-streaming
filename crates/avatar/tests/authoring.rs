use orange_avatar::{
    Pack, Pose,
    authoring::{self, Mouth, Source},
};
use std::fs;

#[test]
fn editable_kit_and_imported_versions_round_trip_without_overwriting_artist_files() {
    let root = tempfile::tempdir().unwrap();
    let kit = authoring::export_kit(root.path()).unwrap();
    let native = kit.join("studio-fox.blend");
    assert!(fs::metadata(&native).unwrap().len() > 100_000);
    let original = fs::read(&native).unwrap();
    assert!(authoring::export_kit(root.path()).is_err());
    assert_eq!(original, fs::read(native).unwrap());
    let file = kit.join("studio-fox.glb");
    let (src, mut cfg) = Source::read(&file).unwrap();
    assert_eq!(src.report.nodes.iter().filter(|n| n.joint).count(), 21);
    assert_eq!(src.report.actions, ["Hello", "StudioIdle"]);
    assert_eq!(src.report.triangles, 10224);
    assert!(
        src.report
            .generator
            .as_deref()
            .unwrap()
            .contains("Khronos glTF Blender I/O")
    );
    let joint = cfg.mouth.clone().unwrap();
    cfg.attribution = "Original test model".into();
    cfg.mouth = None;
    assert!(src.pack(&cfg).is_err());
    let blink = cfg.blink.clone().unwrap();
    cfg.mouth = Some(Mouth::Shape(blink));
    assert!(src.pack(&cfg).is_err());
    cfg.mouth = Some(joint);
    if let Some(Mouth::Joint { axis, .. }) = &mut cfg.mouth {
        *axis = [0.; 3];
    }
    assert!(src.pack(&cfg).is_err());
    if let Some(Mouth::Joint { axis, degrees, .. }) = &mut cfg.mouth {
        *axis = [0.57, 0., -0.82];
        *degrees = 34.;
    }
    let bytes = fs::read(&file).unwrap();
    fs::write(&file, b"edited after inspection").unwrap();
    let pack = src.pack(&cfg).unwrap();
    assert_eq!(pack.files["model.glb"], bytes);
    let published = pack.export_new(root.path()).unwrap();
    assert!(pack.export_new(root.path()).is_err());
    let actor = Pack::from_directory(&published).unwrap().load().unwrap();
    assert_eq!(actor.idle_cycle_ms(), Some(4000));
    let reference = orange_avatar::builtin("studio-fox")
        .unwrap()
        .load()
        .unwrap();
    for pose in [
        Pose::default(),
        Pose {
            mouth: 73,
            blink: true,
            time_ms: 880,
            ..Default::default()
        },
        Pose {
            greeting: true,
            greeting_ms: 650,
            ..Default::default()
        },
    ] {
        assert_eq!(
            actor.render(pose, 256, 144).unwrap(),
            reference.render(pose, 256, 144).unwrap()
        );
    }
}
