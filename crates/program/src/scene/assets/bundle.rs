//! A portable single scene, never an export of the room database.
//! Magic, length-prefixed UTF-8 scene JSON, then one length-prefixed original
//! per distinct image digest in sorted order. All lengths are little-endian u32.
use super::*;
use std::collections::BTreeSet;
use std::io::{self, BufReader, BufWriter};

const MAGIC: &[u8; 8] = b"ORSCENE1";
const MEDIA_MAGIC: &[u8; 8] = b"ORSCENE2";
const MAX_JSON: usize = 32 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

fn digests(scene: &Scene) -> BTreeSet<&str> {
    scene
        .layers
        .iter()
        .filter_map(|l| match &l.input {
            Input::Image { digest, .. } => Some(digest.as_str()),
            _ => None,
        })
        .collect()
}
fn write_field(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(bytes)
}
fn field(input: &mut impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut count = [0; 4];
    input.read_exact(&mut count).map_err(|_| "场景包不完整")?;
    let n = u32::from_le_bytes(count) as usize;
    if n == 0 || n > limit {
        return Err("场景包数据长度无效");
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data).map_err(|_| "场景包不完整")?;
    Ok(data)
}
fn verify(data: &[u8], key: &str, budget: &mut u64) -> Result<()> {
    if format!("{:x}", Sha256::digest(data)) != key {
        return Err("场景包图片内容与清单不符");
    }
    decode(data, budget)?;
    Ok(())
}

impl ImageStore {
    pub fn export_scene(&self, scene: &Scene, path: &Path) -> Result<()> {
        scene.validate()?;
        let json = serde_json::to_vec(scene).map_err(|_| "场景序列化失败")?;
        if json.len() > MAX_JSON {
            return Err("场景清单过大");
        }
        let dir = path.parent().ok_or("请选择导出目录")?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法创建场景包")?;
        let mut remaining = TOTAL_PIXELS;
        {
            let mut out = BufWriter::new(tmp.as_file_mut());
            let files = scene.media_files();
            out.write_all(if files.is_empty() { MAGIC } else { MEDIA_MAGIC })
                .and_then(|()| write_field(&mut out, &json))
                .map_err(|_| "写入场景清单失败")?;
            for key in digests(scene) {
                let data = read_file(&self.0.join(key))?;
                verify(&data, key, &mut remaining)?;
                write_field(&mut out, &data).map_err(|_| "写入场景图片失败")?;
            }
            let mut left = clips::MAX_PACKAGE_MEDIA;
            for key in files {
                let mut source =
                    File::open(self.media_path(key)?).map_err(|_| "找不到场景媒体文件")?;
                let size = source.metadata().map_err(|_| "无法读取媒体文件大小")?.len();
                if size > clips::MAX_FILE || size > left {
                    return Err("媒体文件超出场景包限制");
                }
                left -= size;
                out.write_all(&(size as u32).to_le_bytes())
                    .map_err(|_| "场景包写入失败")?;
                if clips::transfer(&mut source, &mut out, size, key.format)? != *key {
                    return Err("媒体文件与清单不一致");
                }
            }
            out.flush().map_err(|_| "场景包写入未完成")?;
        }
        tmp.as_file().sync_all().map_err(|_| "场景包写入未完成")?;
        tmp.persist_noclobber(path)
            .map_err(|_| "无法保存场景包，请选择一个新的文件名")?;
        Ok(())
    }

    pub fn import_scene(&self, path: &Path) -> Result<Scene> {
        self.import_scene_from(BufReader::new(
            File::open(path).map_err(|_| "无法打开场景包")?,
        ))
    }

    /// Built-in examples are validated and installed exactly like imported files.
    pub fn import_scene_from(&self, mut input: impl Read) -> Result<Scene> {
        let mut header = [0; 8];
        if input.read_exact(&mut header).is_err() || (&header != MAGIC && &header != MEDIA_MAGIC) {
            return Err("场景包格式或版本不支持");
        }
        let scene: Scene = serde_json::from_slice(&field(&mut input, MAX_JSON)?)
            .map_err(|_| "场景清单格式错误")?;
        scene.validate()?;
        let files = scene.media_files();
        if files.is_empty() != (&header == MAGIC) {
            return Err("媒体清单与场景包版本不符");
        }
        // Validate every field before publishing to the profile. Staging keeps
        // peak memory independent of how many compressed images are included.
        let dir = tempfile::tempdir().map_err(|_| "无法创建临时目录")?;
        let mut remaining = TOTAL_PIXELS;
        let keys = digests(&scene);
        for key in &keys {
            let data = field(&mut input, MAX_BYTES as usize)?;
            verify(&data, key, &mut remaining)?;
            fs::write(dir.path().join(key), data).map_err(|_| "暂存场景图片失败")?;
        }
        let mut staged = Vec::new();
        let mut left = clips::MAX_PACKAGE_MEDIA;
        for key in files {
            let mut raw = [0; 4];
            input.read_exact(&mut raw).map_err(|_| "缺少媒体文件长度")?;
            let size = u64::from(u32::from_le_bytes(raw));
            if size > left {
                return Err("场景媒体总量超限");
            }
            left -= size;
            let mut file = self.staging()?;
            if clips::transfer(&mut input, &mut file, size, key.format)? != *key {
                return Err("场景包媒体与清单不符");
            }
            staged.push((key, file));
        }
        if !matches!(input.read(&mut [0]), Ok(0)) {
            return Err("场景包末尾包含额外数据");
        }
        for (key, file) in staged {
            self.publish_clip(key, file)?;
        }
        for key in keys {
            let data = read_file(&dir.path().join(key))?;
            self.publish(key, &data).map_err(|_| "无法保存场景图片")?;
        }
        Ok(scene)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_bundle_pins_originals_and_rejects_corruption_without_installing() {
        use crate::scene::media::Clip;
        let tmp = tempfile::tempdir().unwrap();
        let store = ImageStore::new(&tmp.path().join("editor"));
        let recipient = ImageStore::new(&tmp.path().join("other"));
        let source = tmp.path().join("private-recording-name.wav");
        let mut bytes = b"RIFF\0\0\0\0WAVE".to_vec();
        bytes.resize(270000, 3);
        fs::write(&source, &bytes).unwrap();
        let key = store.import_clip(&source).unwrap();
        let mut scene = Scene::new(7, "配乐".into());
        for i in 0..2 {
            let mut clip = Clip::new(key.clone());
            clip.sends.stream = i == 0;
            clip.sends.recording = i == 1;
            scene.add(Input::Media { clip }).unwrap();
        }
        let path = tmp.path().join("music.orange-scene");
        store.export_scene(&scene, &path).unwrap();
        let good = fs::read(&path).unwrap();
        assert_eq!(&good[..8], MEDIA_MAGIC);
        assert_eq!(
            good.len(),
            8 + 4 + serde_json::to_vec(&scene).unwrap().len() + 4 + bytes.len()
        );
        assert!(!String::from_utf8_lossy(&good).contains("private-recording-name"));
        for mut bad in [good.clone(), good[..good.len() - 1].to_vec()] {
            *bad.last_mut().unwrap() ^= 1;
            fs::write(&path, bad).unwrap();
            assert!(recipient.import_scene(&path).is_err());
            assert!(!recipient.media_path(&key).unwrap().exists());
        }
        fs::write(&path, good).unwrap();
        assert_eq!(recipient.import_scene(&path).unwrap(), scene);
        assert_eq!(
            fs::read(recipient.media_path(&key).unwrap()).unwrap(),
            bytes
        );
    }
    #[test]
    fn exported_capture_is_layout_only_never_a_live_permission() {
        use crate::scene::capture::{Kind, Target};
        let dir = tempfile::tempdir().unwrap();
        let store = ImageStore::new(dir.path());
        let mut scene = Scene::new(1, "演示".into());
        scene
            .add(Input::Capture {
                standby_on_loss: true,
                source: Kind::Display,
                stretch: false,
                target: Some(Target::Display {
                    handle: 987654321,
                    device: "monitor-private".into(),
                }),
            })
            .unwrap();
        scene.layers[0].landscape.bounds.w = 650;
        let path = dir.path().join("capture.orange-scene");
        store.export_scene(&scene, &path).unwrap();
        let bytes = fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("monitor-private") && !text.contains("987654321"));
        let mut restored = store.import_scene(&path).unwrap();
        assert_eq!(restored.layers[0].landscape.bounds.w, 650);
        assert!(matches!(
            restored.layers[0].input,
            Input::Capture {
                standby_on_loss: true,
                target: None,
                ..
            }
        ));
        assert!(restored.bindings().is_empty());
        assert!(restored.bind(Default::default()).is_err());
    }
    use crate::scene::Deck;
    #[test]
    fn portable_roundtrip_deduplicates_and_rejects_bad_bundles_before_installing() {
        let dir = tempfile::tempdir().unwrap();
        let a = ImageStore::new(&dir.path().join("A"));
        let b = ImageStore::new(&dir.path().join("B"));
        let file = dir.path().join("original-secret-name.png");
        image::RgbaImage::from_pixel(32, 16, image::Rgba([100, 20, 90, 120]))
            .save(&file)
            .unwrap();
        let digest = a.import_file(&file).unwrap();
        let image = Input::Image {
            digest: digest.clone(),
            stretch: false,
        };
        let mut scene = Deck::default().current().clone();
        scene.add(image.clone()).unwrap();
        scene.add(image).unwrap();
        scene
            .add(Input::Text {
                text: "中文场景".into(),
                rgb: [10, 20, 30],
                size: 50,
            })
            .unwrap();
        scene.layers[1].portrait.bounds.h = 320;
        scene.layers[2].landscape.opacity = 40;
        let path = dir.path().join("演播室.orange-scene");
        a.export_scene(&scene, &path).unwrap();
        assert!(a.export_scene(&scene, &path).is_err());
        let original = fs::read(&path).unwrap();
        assert_eq!(
            original.len(),
            8 + 4 + serde_json::to_vec(&scene).unwrap().len() + 4 + fs::read(file).unwrap().len()
        );
        assert!(!String::from_utf8_lossy(&original).contains("original-secret-name"));
        let mut corrupt = original.clone();
        *corrupt.last_mut().unwrap() ^= 1;
        let mut oversized = original.clone();
        oversized[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        for bad in [
            corrupt,
            oversized,
            original[..original.len() - 1].to_vec(),
            [&original[..], b"trailing"].concat(),
        ] {
            fs::write(&path, bad).unwrap();
            assert!(b.import_scene(&path).is_err());
            assert!(!b.0.join(&digest).exists());
        }
        fs::write(&path, original).unwrap();
        let imported = b.import_scene(&path).unwrap();
        assert_eq!(imported, scene);
        let mut deck = Deck::default();
        deck.append(imported).unwrap();
        assert_eq!(deck.selected, 3);
        assert_eq!(deck.scenes[0], Deck::default().scenes[0]);
        deck.scenes[2].name = "返程".into();
        let back = dir.path().join("返回.orange-scene");
        b.export_scene(deck.current(), &back).unwrap();
        fs::remove_file(a.0.join(&digest)).unwrap();
        assert_eq!(a.import_scene(&back).unwrap(), *deck.current());
        assert!(a.load(deck.current()).is_ok());
    }
}
