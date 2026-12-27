use orange_avatar::{Framing, Pack, Pose};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{borrow::Cow, path::PathBuf};

fn sample() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/characters/seed-san/Seed-san.vrm")
}
fn altered(change: impl FnOnce(&mut Value)) -> Pack {
    let mut pack = orange_avatar::builtin("seed-san").unwrap();
    let bytes = pack.files.get_mut("Seed-san.vrm").unwrap();
    let mut glb = gltf::binary::Glb::from_slice(bytes).unwrap();
    let mut root: Value = serde_json::from_slice(&glb.json).unwrap();
    change(&mut root);
    glb.json = Cow::Owned(serde_json::to_vec(&root).unwrap());
    *bytes = glb.to_vec().unwrap();
    pack
}
#[test]
fn direct_vrm_import_keeps_model_bytes_and_versions_both_camera_choices() {
    let full = Pack::open(&sample(), Framing::Full).unwrap();
    let upper = Pack::open(&sample(), Framing::UpperBody).unwrap();
    assert_eq!(full.files, upper.files);
    assert_eq!(full.files["model.vrm"], std::fs::read(sample()).unwrap());
    assert_eq!(
        format!("{:x}", Sha256::digest(&full.files["model.vrm"])),
        "624d0d554bc205bbdc33e22a68a2c3c20edebb3e573011ead8878a65e5329b23",
        "review the upstream model, attribution and license when changing the bundled VRM"
    );
    assert_ne!(full.digest(), upper.digest());
    let root = tempfile::tempdir().unwrap();
    let key = upper.install(root.path()).unwrap();
    let actor = Pack::from_directory(&root.path().join(key))
        .unwrap()
        .load()
        .unwrap();
    assert!(
        actor.report.contains("VirtualCast")
            && actor.report.contains("aa")
            && actor.report.contains("blink")
    );
    for (w, h) in [(320, 180), (180, 320)] {
        let neutral = actor.render(Pose::default(), w, h).unwrap();
        let mut changes = vec![];
        for pose in [
            Pose {
                mouth: 100,
                ..Default::default()
            },
            Pose {
                blink: true,
                ..Default::default()
            },
            Pose {
                greeting: true,
                ..Default::default()
            },
        ] {
            let posed = actor.render(pose, w, h).unwrap();
            let changed: Vec<_> = neutral
                .pixels()
                .zip(posed.pixels())
                .enumerate()
                .filter(|(_, (a, b))| a != b)
                .map(|(i, _)| i)
                .collect();
            assert!(changed.len() > 15);
            changes.push(changed);
            assert_eq!(*neutral, *actor.render(Pose::default(), w, h).unwrap());
        }
        // The half-strength nod must not reuse either cached end pose.
        let full = actor
            .render(
                Pose {
                    greeting: true,
                    ..Default::default()
                },
                w,
                h,
            )
            .unwrap();
        let half = actor
            .render(
                Pose {
                    greeting: true,
                    greeting_strength: Some(50),
                    ..Default::default()
                },
                w,
                h,
            )
            .unwrap();
        assert!(*half != *full && *half != *neutral);
        let rest = actor
            .render(
                Pose {
                    greeting: true,
                    greeting_strength: Some(0),
                    ..Default::default()
                },
                w,
                h,
            )
            .unwrap();
        assert!(*rest == *neutral);
        assert!(
            *full
                == *actor
                    .render(
                        Pose {
                            greeting: true,
                            ..Default::default()
                        },
                        w,
                        h
                    )
                    .unwrap()
        );
        let max_eye_y = *changes[1].last().unwrap() / w as usize;
        let min_mouth_y = changes[0][0] / w as usize;
        assert!(max_eye_y < min_mouth_y, "separate eyes and mouth");
    }
}
#[test]
fn respects_binary_and_weighted_expressions_and_rejects_broken_human_rigs() {
    let changed = altered(|root| {
        let aa = &mut root["extensions"]["VRMC_vrm"]["expressions"]["preset"]["aa"];
        aa["isBinary"] = true.into();
        aa["morphTargetBinds"][0]["weight"] = 0.5.into();
    })
    .load()
    .unwrap();
    let base = orange_avatar::builtin("seed-san").unwrap().load().unwrap();
    let draw = |c: &orange_avatar::Character, mouth| {
        c.render(
            Pose {
                mouth,
                ..Default::default()
            },
            320,
            180,
        )
        .unwrap()
    };
    assert_eq!(draw(&changed, 50), draw(&base, 0));
    assert_eq!(draw(&changed, 51), draw(&base, 50));
    for (mode, part) in [
        (0, "必需骨骼"),
        (1, "唯一节点"),
        (2, "表情绑定"),
        (3, "VRM 0.x"),
        (4, "循环"),
    ] {
        let invalid = altered(|r| {
            let e = &mut r["extensions"]["VRMC_vrm"];
            match mode {
                0 => {
                    e["humanoid"]["humanBones"]
                        .as_object_mut()
                        .unwrap()
                        .remove("head");
                }
                1 => {
                    e["humanoid"]["humanBones"]["head"] =
                        e["humanoid"]["humanBones"]["hips"].clone();
                }
                2 => {
                    e["expressions"]["preset"]["aa"]["morphTargetBinds"][0]["index"] = 99999.into();
                }
                3 => {
                    r["extensions"].as_object_mut().unwrap().remove("VRMC_vrm");
                }
                _ => {
                    r["nodes"][0]["extensions"]["VRMC_node_constraint"] =
                        json!({"specVersion":"1.0","constraint":{"rotation":{"source":0}}});
                }
            }
        });
        assert!(invalid.load().err().unwrap().to_string().contains(part));
    }
}
