//! No user profile, network or real streaming key.
use super::*;
use std::path::Path;

const NAME: &str = "publish-targets.dpapi";
const SECRET: &str = "alpha-stream-credential?sig=private%2Ftoken&n=5";

pub(super) fn reopen(
    dir: &Path,
    mut scene: Editor,
    mut panel: Panel,
    protected: &[&str],
) -> (Editor, Panel) {
    let ctx = egui::Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    panel.open = true;
    let video = panel.profile.clone();
    panel.bind_room(1, dir);
    let before = panel.destinations.clone();
    for button in ["保存当前目标", "确认加密保存"] {
        preload::click_in(&ctx, &mut panel, &mut scene, button, protected);
    }
    let exe = panel.exe.clone();
    let recording = panel.recording.take();
    drop(panel);
    drop(scene);
    let mut scene = editor(dir);
    let mut restored = Panel::new(&mut scene).unwrap();
    restored.open = true;
    restored.bind_room(1, dir);
    restored.profile = video;
    restored.exe = exe;
    restored.recording = recording;
    assert!(restored.destinations.is_empty());
    preload::click_in(&ctx, &mut restored, &mut scene, "读取已存目标", protected);
    assert!(restored.destinations.is_empty() && restored.review.is_none());
    preload::click_in(
        &ctx,
        &mut restored,
        &mut scene,
        "确认载入所选目标",
        protected,
    );
    assert!(before == restored.destinations && !restored.busy() && restored.review.is_none());
    (scene, restored)
}

impl Panel {
    pub(crate) fn save_test_target_for_export(&mut self, scene: &mut Editor) {
        self.open = true;
        self.destinations = vec![Destination {
            server: "rtmps://export-test.invalid/live".into(),
            key: SECRET.into(),
            ..Default::default()
        }];
        let ctx = egui::Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        for button in ["保存当前目标", "确认加密保存"] {
            preload::click_in(&ctx, self, scene, button, &[SECRET]);
        }
        assert!(self.note.contains("加密保存"));
    }
}

struct Window {
    editor: Editor,
    panel: Panel,
    ctx: egui::Context,
}
impl Window {
    fn open(folder: &Path, id: i64) -> Self {
        let mut editor = editor(folder);
        let mut panel = Panel::new(&mut editor).unwrap();
        panel.open = true;
        panel.bind_room(id, folder);
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self { editor, panel, ctx }
    }
    fn click(&mut self, label: &str) {
        preload::click_in(
            &self.ctx,
            &mut self.panel,
            &mut self.editor,
            label,
            &["alpha-stream-credential", "private%2Ftoken", "studio-check"],
        );
        assert!(!self.panel.note.contains(SECRET));
        assert!(!self.panel.busy());
    }
    fn pair(&mut self) {
        self.panel.destinations = vec![
            Destination {
                server: "rtmps://first.test/live".into(),
                key: SECRET.into(),
                canvas: Canvas::Portrait,
                platform: Platform::Bilibili,
                ..Default::default()
            },
            destination("second.test", Canvas::Landscape),
        ];
    }
    fn save(&mut self) {
        self.pair();
        self.click("保存当前目标");
        self.click("确认加密保存");
        assert!(self.panel.note.contains("加密保存"));
    }
    fn load(&mut self) {
        self.click("读取已存目标");
        self.click("确认载入所选目标");
        assert!(self.panel.note.contains("已载入"));
    }
}

#[test]
fn encrypted_targets_require_explicit_selection_and_fresh_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(NAME);
    let mut w = Window::open(dir.path(), 1);
    w.pair();
    let expected = w.panel.destinations.clone();
    w.click("保存当前目标");
    assert!(!file.exists());
    w.click("取消操作");
    assert!(!file.exists());
    w.save();
    let sealed = fs::read(&file).unwrap();
    assert!(!sealed.is_empty());
    for word in [
        "first.test",
        "studio-check",
        "alpha-stream-credential",
        "bilibili",
    ] {
        assert!(
            !sealed
                .windows(word.len())
                .any(|chunk| chunk == word.as_bytes())
        );
    }
    drop(w);

    let mut w = Window::open(dir.path(), 1);
    assert!(w.panel.destinations.is_empty());
    w.panel.recording = Some(default_recording(dir.path().into()));
    let frozen = w.panel.config(&w.editor, &nonce().unwrap()).unwrap();
    assert_eq!(frozen["destinations"], json!([]));
    w.panel.review = Some(Review {
        frozen,
        rx: mpsc::channel().1,
        report: Some(Report::default()),
    });
    w.click("读取已存目标");
    assert!(w.panel.destinations.is_empty() && w.panel.review.is_none());
    assert!(w.panel.config(&w.editor, &nonce().unwrap()).is_err());
    w.click("目标 2 · 自定义 · 横屏 16:9 · RTMP · second.test:1935");
    w.click("确认载入所选目标");
    assert!(w.panel.destinations == expected[..1]);
    assert!(w.panel.confirm(&w.editor, &w.ctx).is_err());
    w.click("读取已存目标");
    w.click("仅录不推，保留目标");
    assert!(!w.panel.saved_targets.pending() && w.panel.rehearsing());
    let cfg = w.panel.config(&w.editor, &nonce().unwrap()).unwrap();
    assert_eq!(cfg["destinations"], json!([]));
    assert!(!cfg.to_string().contains(SECRET));
    w.click("恢复推流设置");
    assert!(w.panel.destinations == expected[..1]);
    w.load();
    assert!(w.panel.destinations == expected);
    w.click("外部 RTMP 转推");
    w.load();
    let cfg = w.panel.config(&w.editor, &nonce().unwrap()).unwrap();
    assert!(cfg["destinations"][0]["canvas"].is_null());
    assert!(cfg["destinations"][0]["stream_key"] == SECRET);
    assert!(cfg["stream_key"] != SECRET);
    assert!(fs::read(&file).unwrap() == sealed);
    w.click("删除已存目标");
    w.click("取消操作");
    assert!(file.exists());
    w.click("删除已存目标");
    w.click("确认删除已存目标");
    assert!(!file.exists());
    assert!(w.panel.destinations == expected);
    w.click("读取已存目标");
    assert!(w.panel.note.contains("没有已保存"));
}

#[test]
fn room_ciphertext_stays_local_while_video_profile_survives_backup() {
    use crate::scene_studio::rooms::Catalog;
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("profile");
    let root = profile.join("SceneStudio");
    fs::create_dir_all(&root).unwrap();
    let (catalog, id) = Catalog::edit(&root, None, "第二房间").unwrap();
    let other = catalog.path(&root, id).unwrap();
    fs::create_dir_all(&other).unwrap();
    let mut w = Window::open(&other, id);
    w.save();
    save_video(&other.join("video.json"), &w.panel.profile).unwrap();
    drop(w);
    let mut first = Window::open(&root, 1);
    first.click("读取已存目标");
    assert!(first.panel.note.contains("没有已保存"));
    fs::copy(other.join(NAME), root.join(NAME)).unwrap();
    first.click("读取已存目标");
    assert!(first.panel.note.contains("无法读取"));
    assert!(first.panel.destinations.is_empty());
    drop(first);
    let backup = dir.path().join("backup");
    let restored = dir.path().join("restored");
    for (action, path) in [
        ("--backup-profile", &profile),
        ("--verify-backup", &profile),
        ("--restore-profile", &restored),
    ] {
        crate::profile::run(action, path, &backup).unwrap();
    }
    for base in [&backup, &restored] {
        let home = base.join("SceneStudio");
        let second = catalog.path(&home, id).unwrap();
        assert!(second.join("video.json").exists());
        assert!(!home.join(NAME).exists() && !second.join(NAME).exists());
    }
    let mut original = Window::open(&other, id);
    original.load();
    assert_eq!(original.panel.destinations.len(), 2);
}

#[test]
fn stale_confirmation_invalid_draft_and_corrupt_file_preserve_current_routes() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(NAME);
    let mut w = Window::open(dir.path(), 1);
    w.save();
    let original = fs::read(&file).unwrap();
    w.panel.destinations[0].combined = "rtmps://not-ready.test/live/stream".into();
    w.click("保存当前目标");
    assert!(!w.panel.saved_targets.pending());
    w.pair();
    w.panel.destinations[1] = w.panel.destinations[0].clone();
    w.click("保存当前目标");
    assert!(!w.panel.saved_targets.pending());
    assert!(w.panel.note.contains("不能发送两次"));
    w.pair();
    w.click("保存当前目标");
    w.panel.destinations.pop();
    let _ = w.ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            assert!(!w.panel.manage_saved_targets(ui));
        });
    });
    assert!(w.panel.note.contains("取消"));
    assert!(fs::read(&file).unwrap() == original);
    w.click("保存当前目标");
    w.click("确认覆盖已存目标");
    let replaced = fs::read(&file).unwrap();
    assert!(replaced != original);
    w.pair();
    let draft = w.panel.destinations.clone();
    for (start, confirm) in [
        ("读取已存目标", "确认载入所选目标"),
        ("删除已存目标", "确认删除已存目标"),
        ("保存当前目标", "确认覆盖已存目标"),
    ] {
        fs::write(&file, &replaced).unwrap();
        w.click(start);
        fs::write(&file, &original).unwrap();
        w.click(confirm);
        assert!(w.panel.note.contains("变化"));
        assert!(w.panel.destinations == draft && fs::read(&file).unwrap() == original);
    }
    fs::write(&file, &replaced[..replaced.len() / 2]).unwrap();
    w.click("读取已存目标");
    assert!(w.panel.note.contains("无法读取"));
    assert!(w.panel.destinations == draft && !w.panel.saved_targets.pending());
    w.click("删除已存目标");
    w.click("确认删除已存目标");
    assert!(!file.exists());
}
