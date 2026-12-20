//! Scene messages refer to immutable image contents, never to sender-supplied file paths.
use super::{Input, Scene};
mod bundle;
mod clips;
use image::{ImageFormat, ImageReader, Limits, RgbaImage};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PIXELS: u64 = 16 * 1024 * 1024;
const TOTAL_PIXELS: u64 = 24 * 1024 * 1024;

pub(super) fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn read_file(path: &Path) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| "图片缺失或无法读取，请重新选择图片")?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("图片文件不能超过 16 MiB");
    }
    Ok(bytes)
}

fn decode(bytes: &[u8], remaining: &mut u64) -> Result<RgbaImage, &'static str> {
    let format = match image::guess_format(bytes) {
        Ok(f @ (ImageFormat::Jpeg | ImageFormat::Png)) => f,
        _ => return Err("仅支持 PNG 或 JPEG 图片"),
    };
    let reader = || {
        let mut r = ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(160 * 1024 * 1024);
        r.limits(limits);
        r
    };
    let (w, h) = reader().into_dimensions().map_err(|_| "图片尺寸无效")?;
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels > MAX_PIXELS || w > 8192 || h > 8192 {
        return Err("图片超过尺寸限制");
    }
    if pixels > *remaining {
        return Err("场景图片像素总量超过限制");
    }
    *remaining -= pixels;
    Ok(reader().decode().map_err(|_| "图片解码失败")?.into_rgba8())
}

#[derive(Clone)]
pub struct ImageStore(PathBuf);
impl ImageStore {
    pub fn new(profile: &Path) -> Self {
        Self(profile.join("scene-images"))
    }
    pub fn import_file(&self, path: &Path) -> Result<String, &'static str> {
        let bytes = read_file(path)?;
        let mut budget = MAX_PIXELS;
        decode(&bytes, &mut budget)?;
        let key = format!("{:x}", Sha256::digest(&bytes));
        self.publish(&key, &bytes)
            .map_err(|_| "无法保存到场景图片库")?;
        Ok(key)
    }
    fn publish(&self, key: &str, bytes: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.0)?;
        let dest = self.0.join(key);
        if read_file(&dest).is_ok_and(|existing| existing == bytes) {
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(&self.0)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dest)?;
        Ok(())
    }
    pub fn load(&self, scene: &Scene) -> Result<Pictures, &'static str> {
        scene.validate()?;
        let mut pictures = Pictures::default();
        let mut remaining = TOTAL_PIXELS;
        for layer in &scene.layers {
            if let Input::Image { digest, .. } = &layer.input
                && (layer.landscape.visible || layer.portrait.visible)
                && !pictures.0.contains_key(digest)
            {
                let bytes = read_file(&self.0.join(digest))?;
                if format!("{:x}", Sha256::digest(&bytes)) != *digest {
                    return Err("图片内容已变化，请重新导入");
                }
                pictures
                    .0
                    .insert(digest.clone(), Arc::new(decode(&bytes, &mut remaining)?));
            }
        }
        Ok(pictures)
    }
}

/// One decoded copy per distinct image for all canvases of the frozen scene.
#[derive(Default, Clone)]
pub struct Pictures(HashMap<String, Arc<RgbaImage>>);
impl Pictures {
    pub(super) fn get(&self, key: &str) -> Result<Arc<RgbaImage>, &'static str> {
        self.0.get(key).cloned().ok_or("图片尚未载入")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        canvas::Canvas,
        scene::{Compositor, Rect},
    };
    use image::Rgba;

    fn make_png(path: &Path) {
        RgbaImage::from_fn(2, 2, |x, y| {
            Rgba(match (x, y) {
                (0, 0) => [200, 100, 50, 255],
                (1, 0) => [255, 255, 255, 128],
                (0, 1) => [255, 0, 0, 0],
                _ => [16, 190, 80, 255],
            })
        })
        .save(path)
        .unwrap();
    }

    #[test]
    fn images_are_pinned_and_composite_per_pixel_with_layer_opacity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("角标.png");
        make_png(&path);
        let store = ImageStore::new(dir.path());
        let digest = store.import_file(&path).unwrap();
        assert_eq!(store.import_file(&path).unwrap(), digest);
        fs::remove_file(&path).unwrap();
        let mut scene = Scene::new(1, "图层".into());
        scene.background = [0, 0, 0];
        scene
            .add(Input::Image {
                digest: digest.clone(),
                stretch: true,
            })
            .unwrap();
        scene.layers[0].landscape.opacity = 50;
        scene.layers[0].portrait.crop = Rect {
            x: 500,
            y: 500,
            w: 500,
            h: 500,
        };
        let images = store.load(&scene).unwrap();
        let mut wide = Compositor::with_pictures(&scene, Canvas::Landscape, true, &images).unwrap();
        let mut tall = Compositor::with_pictures(&scene, Canvas::Portrait, true, &images).unwrap();
        fs::write(store.0.join(&digest), b"broken").unwrap();
        assert!(store.load(&scene).is_err());
        let mut pixels = vec![0; 320 * 180 * 4];
        wide.render(0, &mut pixels);
        let px = |x: usize, y: usize| &pixels[4 * (y * 320 + x)..4 * (y * 320 + x + 1)];
        assert_eq!(px(0, 0), [100, 50, 25, 255]);
        assert_eq!(px(319, 0), [64, 64, 64, 255]);
        assert_eq!(px(0, 179), [0, 0, 0, 255]);
        assert_eq!(px(319, 179), [8, 95, 40, 255]);
        tall.render(0, &mut pixels);
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|px| *px == [16, 190, 80, 255])
        );
        make_png(&path);
        assert_eq!(store.import_file(&path).unwrap(), digest);
        assert!(store.load(&scene).is_ok());
        fs::remove_file(store.0.join(&digest)).unwrap();
        assert!(store.load(&scene).is_err());
    }

    #[test]
    fn no_paths_or_unverified_image_data_enter_scenes() {
        let mut scene = Scene::new(1, "测试".into());
        scene
            .add(Input::Image {
                digest: "../secret".into(),
                stretch: false,
            })
            .unwrap();
        assert!(scene.validate().is_err());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("not-image.png");
        fs::write(&file, b"not a png").unwrap();
        assert!(ImageStore::new(dir.path()).import_file(&file).is_err());
        make_png(&file);
        assert!(decode(&fs::read(file).unwrap(), &mut 3).is_err());
    }

    #[test]
    fn changing_pattern_behind_a_translucent_image_leaves_no_ghosts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("overlay.png");
        let store = ImageStore::new(dir.path());
        make_png(&path);
        let digest = store.import_file(&path).unwrap();
        let mut scene = Scene::new(1, "组合".into());
        scene.add(Input::Pattern).unwrap();
        scene
            .add(Input::Image {
                digest,
                stretch: false,
            })
            .unwrap();
        scene.layers[1].landscape.opacity = 60;
        let images = store.load(&scene).unwrap();
        let mut wide = Compositor::with_pictures(&scene, Canvas::Landscape, true, &images).unwrap();
        let mut pixels = vec![0; 320 * 180 * 4];
        wide.render(0, &mut pixels);
        let first = pixels.clone();
        assert_eq!(first[..4], [225, 225, 225, 255]); // outside the fitted square
        wide.render(24960, &mut pixels);
        assert_ne!(
            pixels[4 * (320 * 140 + 170)..4 * (320 * 140 + 171)],
            first[4 * (320 * 140 + 170)..4 * (320 * 140 + 171)]
        );
        wide.render(48000, &mut pixels);
        assert!(first == pixels);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn chinese_title_has_ink_and_transparent_background_on_each_canvas() {
        let mut scene = Scene::new(1, "标题".into());
        scene.background = [0, 0, 0];
        scene
            .add(Input::Text {
                text: "橙子直播\n中文标题".into(),
                rgb: [230, 76, 30],
                size: 80,
            })
            .unwrap();
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            let mut renderer = Compositor::prepare(&scene, canvas, true).unwrap();
            let mut pixels = vec![0; 320 * 180 * 4];
            renderer.render(0, &mut pixels);
            let pixels = pixels.as_chunks::<4>().0;
            assert_eq!(pixels[0], [0, 0, 0, 255]);
            assert!(pixels.iter().filter(|p| p[0] > 160).count() > 50);
            assert!(pixels.iter().any(|p| p[0] > 0 && p[0] < 230));
        }
    }
}
