//! Scene messages refer to immutable image contents, never to sender-supplied file paths.
#[cfg(test)]
use super::Input;
use super::{Scene, subtitles::Track};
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

/// Bytes and decoded pixels belong to a single proposed edit. A file picker
/// can be cancelled after review without adding anything to the library.
#[derive(Clone)]
pub struct StagedImage {
    key: String,
    bytes: Arc<[u8]>,
    pixels: Arc<RgbaImage>,
}

impl StagedImage {
    pub fn read(path: &Path) -> Result<Self, &'static str> {
        let bytes = read_file(path)?;
        let mut budget = MAX_PIXELS;
        let pixels = Arc::new(decode(&bytes, &mut budget)?);
        let key = format!("{:x}", Sha256::digest(&bytes));
        Ok(Self {
            key,
            bytes: bytes.into(),
            pixels,
        })
    }
    pub fn digest(&self) -> &str {
        &self.key
    }
    pub fn size(&self) -> (u32, u32) {
        self.pixels.dimensions()
    }
    pub fn save(&self, store: &ImageStore) -> Result<(), &'static str> {
        store
            .publish(&self.key, &self.bytes)
            .map_err(|_| "无法保存到场景图片库")
    }
}

#[derive(Clone)]
pub struct ImageStore(PathBuf);
impl ImageStore {
    pub fn new(profile: &Path) -> Self {
        Self(profile.join("scene-images"))
    }
    pub fn import_file(&self, path: &Path) -> Result<String, &'static str> {
        let staged = StagedImage::read(path)?;
        staged.save(self)?;
        Ok(staged.key)
    }

    pub fn stage_existing(&self, key: &str) -> Result<StagedImage, &'static str> {
        if !valid_digest(key) {
            return Err("图片标识无效");
        }
        let staged = StagedImage::read(&self.0.join(key))?;
        if staged.key != key {
            return Err("图片内容已变化，请重新导入");
        }
        Ok(staged)
    }
    /// Keep selection order and repeated pages. Verify the entire batch
    /// before adding any original to the content-addressed library.
    pub fn import_images(&self, paths: &[PathBuf]) -> Result<Vec<String>, &'static str> {
        if !(1..=super::slideshow::MAX_SLIDES).contains(&paths.len()) {
            return Err("一次可选择 1–24 张图片");
        }
        let staging = crate::local_media::scratch().map_err(|_| "无法建立图片暂存目录")?;
        let mut remaining = TOTAL_PIXELS;
        let mut keys = Vec::with_capacity(paths.len());
        for path in paths {
            let bytes = read_file(path)?;
            let key = format!("{:x}", Sha256::digest(&bytes));
            if !keys.contains(&key) {
                decode(&bytes, &mut remaining)?;
                fs::write(staging.path().join(&key), bytes).map_err(|_| "无法暂存轮播图片")?;
            }
            keys.push(key);
        }
        for key in keys.iter().collect::<std::collections::BTreeSet<_>>() {
            let bytes = read_file(&staging.path().join(key))?;
            if format!("{:x}", Sha256::digest(&bytes)) != *key {
                return Err("暂存图片内容已变化");
            }
            self.publish(key, &bytes)
                .map_err(|_| "无法保存到场景图片库")?;
        }
        Ok(keys)
    }
    fn publish(&self, key: &str, bytes: &[u8]) -> std::io::Result<()> {
        fs::create_dir_all(&self.0)?;
        let dest = self.0.join(key);
        if read_file(&dest).is_ok_and(|existing| existing == bytes) {
            return Ok(());
        }
        let mut tmp = tempfile::NamedTempFile::new_in(crate::local_media::directory(&self.0)?)?;
        tmp.write_all(bytes)?;
        tmp.as_file().sync_all()?;
        tmp.persist(crate::local_media::destination(&dest)?)?;
        Ok(())
    }
    pub fn load(&self, scene: &Scene) -> Result<Pictures, &'static str> {
        self.load_staged(scene, None)
    }
    /// Count the proposed replacement against the same distinct-image budget
    /// as a saved scene. No file needs to be published to render the proposal.
    pub fn load_staged(
        &self,
        scene: &Scene,
        staged: Option<&StagedImage>,
    ) -> Result<Pictures, &'static str> {
        scene.validate()?;
        let mut pictures = Pictures::default();
        let mut remaining = TOTAL_PIXELS;
        for layer in scene
            .layers
            .iter()
            .filter(|l| l.landscape.visible || l.portrait.visible)
        {
            for digest in layer.image_digests() {
                if pictures.images.contains_key(digest) {
                    continue;
                }
                if let Some(proposal) = staged.filter(|s| s.key == digest) {
                    let (w, h) = proposal.size();
                    remaining = remaining
                        .checked_sub(u64::from(w) * u64::from(h))
                        .ok_or("场景图片像素总量超过限制")?;
                    pictures
                        .images
                        .insert(digest.to_owned(), Arc::clone(&proposal.pixels));
                    continue;
                }
                let bytes = read_file(&self.0.join(digest))?;
                if format!("{:x}", Sha256::digest(&bytes)) != digest {
                    return Err("图片内容已变化，请重新导入");
                }
                pictures
                    .images
                    .insert(digest.to_owned(), Arc::new(decode(&bytes, &mut remaining)?));
            }
        }
        for (_, clip) in scene.clips() {
            if let Some(sub) = &clip.subtitles
                && !pictures.subtitles.contains_key(&sub.file.digest)
            {
                pictures.subtitles.insert(
                    sub.file.digest.clone(),
                    Arc::new(self.load_subtitles(&sub.file)?),
                );
            }
        }
        Ok(pictures)
    }
}

/// One decoded copy per distinct image or subtitle track for all canvases of the frozen scene.
#[derive(Default, Clone)]
pub struct Pictures {
    images: HashMap<String, Arc<RgbaImage>>,
    subtitles: HashMap<String, Arc<Track>>,
}
impl Pictures {
    pub(super) fn subtitles(&self, key: &str) -> Result<Arc<Track>, &'static str> {
        self.subtitles.get(key).cloned().ok_or("字幕尚未载入")
    }
    pub fn subtitle_count(&self, key: &str) -> Option<usize> {
        self.subtitle_cues(key).map(|c| c.len())
    }
    pub fn subtitle_cues(&self, key: &str) -> Option<&[super::subtitles::Cue]> {
        self.subtitles.get(key).map(|t| t.cues.as_slice())
    }
    pub(super) fn get(&self, key: &str) -> Result<Arc<RgbaImage>, &'static str> {
        self.images.get(key).cloned().ok_or("图片尚未载入")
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

#[cfg(test)]
mod subtitle_tests {
    use super::*;
    use crate::canvas::Canvas;
    use crate::scene::Deck;
    use crate::scene::{
        Compositor,
        capture::Frames,
        media::{Clip, Format},
        subtitles::Subtitles,
    };
    use image::Rgba;

    fn setup(folder: &Path) -> (ImageStore, Scene) {
        let store = ImageStore::new(folder);
        let video = folder.join("test.mp4");
        let sidecar = folder.join("source-private.SRT");
        fs::write(&video, b"0000ftyp00000000").unwrap();
        fs::write(
            &sidecar,
            "1\r\n00:00:00,040 --> 00:00:00,120\r\n橘子\r\nOrange\r\n",
        )
        .unwrap();
        let mut clip = Clip::new(store.import_clip(&video).unwrap());
        clip.stretch = true;
        let mut t = Subtitles::new(store.import_subtitles(&sidecar).unwrap());
        t.shift_ms = 40;
        t.landscape.centre = 18;
        t.portrait.centre = 82;
        clip.subtitles = Some(Box::new(t));
        let mut scene = Scene::new(1, "Subtitles".into());
        scene.add(Input::Media { clip }).unwrap();
        (store, scene)
    }

    #[test]
    fn scenes_and_decks_preserve_one_verified_sidecar_without_source_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let (store, scene) = setup(tmp.path());
        let path = tmp.path().join("transfer.orange-scene");
        let target = ImageStore::new(&tmp.path().join("other"));
        assert_eq!(scene.media_files().len(), 2);
        store.export_scene(&scene, &path).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("source-private"));
        assert_eq!(target.import_scene(&path).unwrap(), scene);
        let key = scene
            .media_files()
            .into_iter()
            .find(|file| file.format == Format::Srt)
            .unwrap();
        assert_eq!(
            target.load(&scene).unwrap().subtitle_count(&key.digest),
            Some(1)
        );
        let mut deck = Deck::default();
        deck.scenes[0] = scene.clone();
        deck.append(scene.clone()).unwrap();
        let mut assets = Vec::new();
        store.write_deck_assets(&deck, &mut assets).unwrap();
        assert_eq!(assets.windows(6).filter(|s| *s == b"Orange").count(), 1);
        let deck_target = ImageStore::new(&tmp.path().join("deck"));
        deck_target.read_deck_assets(&deck, &assets[..]).unwrap();
        assert!(deck_target.load(&scene).is_ok());
        let mut corrupt = bytes;
        let i = corrupt.windows(6).position(|s| s == b"Orange").unwrap();
        corrupt[i] = b'X';
        let bad = ImageStore::new(&tmp.path().join("bad"));
        assert!(bad.import_scene_from(&corrupt[..]).is_err());
        assert!(!bad.media_path(key).unwrap().exists());
        fs::write(
            target.media_path(key).unwrap(),
            "00:00:00,001 --> 00:00:03,030\nOther",
        )
        .unwrap();
        assert!(target.load(&scene).is_err());
        assert!(
            target
                .export_scene(&scene, &tmp.path().join("changed.orange-scene"))
                .is_err()
        );
        assert!(Clip::new(key.clone()).validate().is_err());
        let mut invalid = scene.clone();
        if let Input::Media { clip } = &mut invalid.layers[0].input {
            clip.file.format = Format::Wav
        }
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn invalid_subtitle_files_are_never_published() {
        let tmp = tempfile::tempdir().unwrap();
        let store = ImageStore::new(tmp.path());
        let path = tmp.path().join("invalid.srt");
        fs::write(&path, "00:00:00,100 --> 00:00:00,030\ninvalid").unwrap();
        assert!(store.import_subtitles(&path).is_err());
        fs::write(&path, vec![b'0'; crate::scene::subtitles::MAX_BYTES + 1]).unwrap();
        assert!(store.import_subtitles(&path).is_err());
        assert_eq!(fs::read_dir(store.0.join("media")).unwrap().count(), 0);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn a_static_texture_repaints_at_cue_boundaries_in_each_layout_and_respects_occlusion() {
        let tmp = tempfile::tempdir().unwrap();
        let (store, mut scene) = setup(tmp.path());
        let pictures = store.load(&scene).unwrap();
        let frames = Frames::from([(
            1,
            Arc::new(RgbaImage::from_pixel(32, 18, Rgba([24, 42, 68, 255]))),
        )]);
        for canvas in [Canvas::Landscape, Canvas::Portrait] {
            for preview in [false, true] {
                let mut mixer =
                    Compositor::with_pictures(&scene, canvas, preview, &pictures).unwrap();
                let [w, h] = mixer.size();
                let mut pixels = vec![0; w * h * 4];
                mixer.render_timed(0, &mut pixels, &frames, |_| Some(80 * 48 - 1));
                let clean = pixels.clone();
                mixer.render_timed(1920, &mut pixels, &frames, |_| Some(80 * 48));
                let glyphs = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p[0] > 150)
                    .map(|(i, _)| i / w)
                    .collect::<Vec<_>>();
                assert!(!glyphs.is_empty());
                assert!(
                    glyphs
                        .iter()
                        .all(|&y| (y < h / 2) == (canvas == Canvas::Landscape))
                );
                let still = pixels.clone();
                mixer.render_media(1920, &mut pixels, &frames, |_| (Some(80 * 48), 0));
                assert!(
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[..3] == scene.background)
                );
                mixer.render_media(1920, &mut pixels, &frames, |_| (Some(80 * 48), 5000));
                assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[0] < 150));
                mixer.render_timed(48_000, &mut pixels, &frames, |_| Some(80 * 48));
                assert_eq!(still, pixels);
                mixer.render_timed(50_000, &mut pixels, &frames, |_| Some(160 * 48));
                assert_eq!(clean, pixels);
                mixer.render_timed(52_000, &mut pixels, &frames, |_| Some(80 * 48));
                assert_eq!(still, pixels);
                mixer.render_timed(54_000, &mut pixels, &frames, |_| None);
                assert_eq!(clean, pixels);
            }
        }
        scene.add(Input::Solid { rgb: [4, 5, 6] }).unwrap();
        let mut mixer =
            Compositor::with_pictures(&scene, Canvas::Landscape, true, &pictures).unwrap();
        let mut pixels = vec![0; 320 * 180 * 4];
        mixer.render_timed(0, &mut pixels, &frames, |_| Some(100 * 48));
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p == &[4, 5, 6, 255])
        );
    }
}
