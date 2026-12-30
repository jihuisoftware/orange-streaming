use super::super::super::tests::interact;
use super::*;
use std::sync::atomic::AtomicBool;

static RUN: AtomicBool = AtomicBool::new(false);

#[test]
fn preview_is_inert_and_every_example_reopens_with_its_original_settings() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let original = Studio::new(root).map_err(|e| e.to_string())?;
    let original_deck = original.editor.saved_scenes();
    for (n, example) in Example::ALL.into_iter().enumerate() {
        let install = Preview::load(root, example, &RUN)?;
        let preview = install.preview.as_ref().unwrap();
        assert_eq!(preview.pairs.len(), [4, 3, 2][n]);
        let table = rooms::Catalog::read(root)?;
        assert_eq!(table.ids().count(), n + 1);
        assert_eq!(
            install.header.presenter.sheet.materials.cards.len(),
            [6, 2, 0][n]
        );
        for (i, frame) in preview.pairs.iter().enumerate() {
            assert_eq!(frame.pictures[0].size, [320, 180]);
            assert_eq!(frame.pictures[1].size, [180, 320]);
            for image in &frame.pictures {
                assert!(image.pixels.iter().any(|c| c != &image.pixels[0]));
            }
            if let Some(folder) = std::env::var_os("ORANGE_TEST_STARTER_OUTPUT") {
                for (j, image) in frame.pictures.iter().enumerate() {
                    let bytes = image
                        .pixels
                        .iter()
                        .flat_map(|v| v.to_array())
                        .collect::<Vec<_>>();
                    image::save_buffer(
                        Path::new(&folder).join(format!("example-{n}-{i}-{j}.png")),
                        &bytes,
                        image.width() as u32,
                        image.height() as u32,
                        image::ColorType::Rgba8,
                    )?;
                }
            }
        }
        if n == 0 {
            assert!(!root.join("scene-images").exists());
        }
        let expected = install.header.clone();
        let id = install.install(root, &RUN)?;
        assert_eq!(id, n as i64 + 2);
        let studio = Studio::in_room(root, id).map_err(|e| e.to_string())?;
        assert_eq!(studio.editor.saved_layouts(), &expected.deck.scenes);
        let path = rooms::Catalog::read(root)?.path(root, id)?;
        assert_eq!(Preset::read_room(&path)?, expected.playlist);
        assert!(Plan::load(&path.join("presenter.json"))? == expected.presenter);
        assert!(!studio.production.busy());
        assert!(!studio.production.unsaved_cards() && !studio.production.unsaved_playlist());
        assert_eq!(original.editor.saved_layouts(), original_deck);
    }
    assert_eq!(original.rooms.id, 1);
    assert!(!original.production.busy());
    Ok(())
}

#[test]
fn cancelled_stale_and_repeated_creations_protect_existing_rooms() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let cancel = AtomicBool::new(true);
    assert!(Preview::load(root, Example::Street, &cancel).is_err());
    let a = Preview::load(root, Example::Street, &RUN)?;
    let b = Preview::load(root, Example::Street, &RUN)?;
    assert!(a.install(root, &cancel).is_err());
    assert!(!root.join("rooms.json").exists());
    let old = Preview::load(root, Example::Street, &RUN)?;
    assert_eq!(b.install(root, &RUN)?, 2);
    let previous = fs::read(root.join("rooms/2/draft.json"))?;
    assert!(old.install(root, &RUN).is_err());
    let mut another = Preview::load(root, Example::Street, &RUN)?;
    assert_eq!(another.name, "宠物街 · 午后散步 (2)");
    another.header.title = "Changed".into();
    assert!(another.install(root, &RUN).is_err());
    assert_eq!(rooms::Catalog::read(root)?.ids().count(), 2);
    assert_eq!(previous, fs::read(root.join("rooms/2/draft.json"))?);
    assert!(!root.join("rooms/3").exists());
    Ok(())
}

fn settle(ctx: &egui::Context, desk: &mut Studio) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while desk.handoff.busy() {
        interact(ctx, desk, &[], "");
        assert!(
            std::time::Instant::now() < deadline,
            "template operation hung"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(
        desk.handoff.incoming.is_some() || desk.handoff.installed.is_some(),
        "{}",
        desk.handoff.note
    );
}

#[test]
fn pointer_can_review_back_out_create_and_switch_only_after_confirmation() {
    let tmp = tempfile::tempdir().unwrap();
    let mut desk = Studio::new(tmp.path()).unwrap();
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    interact(&ctx, &mut desk, &["房间管理", "从示例新建…"], "");
    assert!(desk.handoff.visible() && !desk.rooms.visible());
    interact(&ctx, &mut desk, &[], "从内置示例新建");
    interact(&ctx, &mut desk, &[Example::Street.label()], "");
    settle(&ctx, &mut desk);
    interact(&ctx, &mut desk, &["等球的小狗"], "校验并创建新房间");
    assert_eq!(
        desk.handoff
            .incoming
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap()
            .index,
        1
    );
    interact(&ctx, &mut desk, &["返回示例列表"], "从内置示例新建");
    assert!(!tmp.path().join("rooms.json").exists());
    interact(&ctx, &mut desk, &[Example::Product.label()], "");
    settle(&ctx, &mut desk);
    interact(&ctx, &mut desk, &["校验并创建新房间"], "");
    settle(&ctx, &mut desk);
    assert_eq!(desk.rooms.id, 1);
    interact(&ctx, &mut desk, &["在房间管理中打开…"], "");
    assert!(desk.rooms.visible() && !desk.handoff.visible());
    interact(&ctx, &mut desk, &[], "确认切换");
    assert_eq!(desk.rooms.id, 1);
    interact(&ctx, &mut desk, &["确认切换"], "");
    assert_eq!(desk.rooms.id, 2);
    assert_eq!(desk.rooms.current(), Example::Product.label());
    assert!(!desk.production.busy());
}
