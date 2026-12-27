//! File-based virtual character assets and offscreen RGBA rendering.
pub mod authoring;
mod bundle;
pub mod layer;
pub use bundle::BUNDLE_LIMIT;
mod credit;
pub use credit::Credit;
mod motion;
mod scene;
mod vrm;
use image::{ImageReader, Rgba, RgbaImage};
use serde::Deserialize;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Cursor, Read};
use std::path::{Component, Path};
use std::sync::{Arc, Mutex};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const LIMIT: usize = 48 * 1024 * 1024;
const CLEAR: Rgba<u8> = Rgba([228, 236, 224, 255]);

#[derive(Clone, Copy, Debug, Default)]
pub struct Pose {
    pub time_ms: u64,
    pub greeting_ms: u32,
    /// Optional weight for a live skeletal or morph binding. Existing
    /// rehearsals keep the authored key pose when the weight is absent.
    pub greeting_strength: Option<u8>,
    pub mouth: u8,
    pub blink: bool,
    pub greeting: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u8,
    pub id: String,
    pub version: String,
    pub name: String,
    pub attribution: String,
    renderer: Renderer,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Renderer {
    Vrm1 {
        file: String,
        #[serde(default)]
        framing: Framing,
    },
    Layers {
        layers: Vec<Layer>,
    },
    Gltf3d {
        file: String,
        bindings: Vec<scene::Binding>,
        #[serde(default)]
        actions: motion::Actions,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Framing {
    Full,
    #[default]
    UpperBody,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    file: String,
    mouth_range: Option<[u8; 2]>,
    blink: Option<bool>,
    greeting: Option<bool>,
}
impl Layer {
    fn visible(&self, pose: Pose) -> bool {
        self.mouth_range
            .is_none_or(|[a, b]| (a..=b).contains(&pose.mouth))
            && self.blink.is_none_or(|b| b == pose.blink)
            && self.greeting.is_none_or(|g| g == pose.greeting)
    }
}

pub struct Pack {
    pub manifest: Vec<u8>,
    pub files: BTreeMap<String, Vec<u8>>,
}

fn parse(bytes: &[u8]) -> Result<Manifest> {
    if bytes.len() > 65536 {
        return Err("character.json exceeds 64 KiB".into());
    }
    let m: Manifest = serde_json::from_slice(bytes)?;
    let valid_id = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if m.schema_version != 1
        || !valid_id(&m.id)
        || !valid_id(&m.version)
        || m.name.trim().is_empty()
        || m.name.chars().count() > 96
        || m.attribution.trim().is_empty()
        || m.attribution.len() > 4096
    {
        return Err("角色包需要版本 1、有效的 id/version、名称和授权记录".into());
    }
    Ok(m)
}
fn safe_path(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['\\', ':'])
        && !name
            .split('/')
            .any(|x| x.is_empty() || x == "." || x == "..")
        && Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}
impl Pack {
    pub fn open(path: &Path, framing: Framing) -> Result<Self> {
        if path.is_dir() {
            return Self::from_directory(path);
        }
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("vrm"))
        {
            return Self::from_vrm(path, framing);
        }
        if path.file_name().and_then(|s| s.to_str()) == Some("character.json") {
            return Self::from_directory(path.parent().ok_or("缺少角色目录")?);
        }
        Err("请选择角色目录、character.json 清单或 .vrm 模型".into())
    }
    pub fn from_vrm(path: &Path, framing: Framing) -> Result<Self> {
        let file = std::fs::File::open(path)?;
        if file.metadata()?.len() > LIMIT as u64 {
            return Err("VRM 超出 48 MiB 素材预算".into());
        }
        let mut bytes = vec![];
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > LIMIT {
            return Err("VRM 超出素材预算".into());
        }
        let glb = gltf::binary::Glb::from_slice(&bytes)?;
        let avatar = vrm::Avatar::parse(&glb.json)?;
        let identity = Sha256::digest(serde_json::to_vec(&(
            &avatar.meta.name,
            &avatar.meta.authors,
        ))?);
        let digest = format!("{:x}", Sha256::digest(&bytes));
        let version = avatar.meta.version.as_str();
        let version = if version.is_empty()
            || version.len() > 40
            || !version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_'))
        {
            "1"
        } else {
            version
        };
        let manifest = serde_json::to_vec(
            &serde_json::json!({"schema_version":1,"id":format!("vrm-{identity:x}").chars().take(36).collect::<String>(),
            "version":format!("{version}-{}-{}",&digest[..12],if framing==Framing::Full{"full"}else{"upper"}),"name":avatar.meta.name,"attribution":avatar.credit(),"renderer":{"kind":"vrm1","file":"model.vrm","framing":framing}}),
        )?;
        Ok(Self {
            manifest,
            files: BTreeMap::from([("model.vrm".into(), bytes)]),
        })
    }
    fn write_files(&self, root: &Path) -> Result<()> {
        for (name, data) in &self.files {
            if !safe_path(name) || name.eq_ignore_ascii_case("character.json") {
                return Err("非法角色文件路径".into());
            }
            let path = root.join(name);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, data)?;
        }
        std::fs::write(root.join("character.json"), &self.manifest)?;
        Ok(())
    }
    pub fn export_new(&self, parent: &Path) -> Result<std::path::PathBuf> {
        let m = parse(&self.manifest)?;
        let dest = parent.join(format!("orange-{}-{}", m.id, m.version));
        if dest.exists() {
            return Err("目标中已存在同名角色版本，请选择其他父目录".into());
        }
        let temp = tempfile::Builder::new()
            .prefix("export-")
            .tempdir_in(parent)?;
        self.write_files(temp.path())?;
        if Self::from_directory(temp.path())?.digest() != self.digest() {
            return Err("导出角色包校验失败".into());
        }
        std::fs::rename(temp.path(), &dest)?;
        Ok(dest)
    }
    /// Store a complete validated pack under its digest; a failed import cannot replace a published version.
    pub fn install(&self, library: &Path) -> Result<String> {
        let digest = self.digest();
        std::fs::create_dir_all(library)?;
        let dest = library.join(&digest);
        if !dest.exists() {
            let staging = tempfile::Builder::new()
                .prefix("import-")
                .tempdir_in(library)?;
            self.write_files(staging.path())?;
            if let Err(err) = std::fs::rename(staging.path(), &dest)
                && !dest.is_dir()
            {
                return Err(err.into());
            }
        }
        if Self::from_directory(&dest)?.digest() != digest {
            return Err("已存储版本与素材校验值不一致".into());
        }
        Ok(digest)
    }
    pub fn from_directory(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let read = |name: &str, limit: usize| -> Result<Vec<u8>> {
            if !safe_path(name) {
                return Err(format!("非法角色文件路径：{name}").into());
            }
            let path = root
                .join(name)
                .canonicalize()
                .map_err(|e| format!("{name}: {e}"))?;
            if !path.starts_with(&root) {
                return Err("角色文件超出素材目录".into());
            }
            let file = std::fs::File::open(path)?;
            if file.metadata()?.len() > limit as u64 {
                return Err(format!("{name} 超出文件预算").into());
            }
            let mut bytes = vec![];
            file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
            if bytes.len() > limit {
                return Err("角色文件超出预算".into());
            }
            Ok(bytes)
        };
        let manifest = read("character.json", 65536)?;
        let m = parse(&manifest)?;
        let names = m.files()?;
        let mut files = BTreeMap::new();
        let mut remaining = LIMIT;
        for name in names {
            if !files.contains_key(name) {
                let data = read(name, remaining)?;
                remaining -= data.len();
                files.insert(name.clone(), data);
            }
        }
        Ok(Self { manifest, files })
    }
    pub fn digest(&self) -> String {
        let mut h = Sha256::new();
        self.write_bundle(&mut h).expect("hash writes cannot fail");
        format!("{:x}", h.finalize())
    }
    pub fn load(&self) -> Result<Character> {
        let manifest = parse(&self.manifest)?;
        let get = |file: &str| {
            self.files.get(file).map(Vec::as_slice).ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, format!("角色包缺少 {file}"))
            })
        };
        let mut report = String::new();
        let mut credit = None;
        let model = match &manifest.renderer {
            Renderer::Vrm1 { file, framing } => {
                let (scene, description, byline) = scene::Scene::vrm(get(file)?, *framing)?;
                report = description;
                credit = byline.map(credit::Credit::new).transpose()?;
                Model::Mesh(Box::new(scene))
            }
            Renderer::Layers { layers } => {
                if layers.is_empty()
                    || layers.len() > 64
                    || !layers.iter().any(|l| l.mouth_range.is_some())
                {
                    return Err("2D 角色需要口型图层".into());
                }
                let mut images = Vec::new();
                let mut size = None;
                let mut pixels = 0;
                for layer in layers {
                    if layer.mouth_range.is_some_and(|[a, b]| a > b || b > 100) {
                        return Err(format!("{} 口型范围错误", layer.file).into());
                    }
                    let data = get(&layer.file)?;
                    let img = decode_image(data, &mut pixels)
                        .map_err(|e| format!("{}：{e}", layer.file))?;
                    if size.is_some_and(|s| s != img.dimensions()) {
                        return Err(format!("{} 的画布尺寸不一致", layer.file).into());
                    }
                    size = Some(img.dimensions());
                    images.push((layer.clone(), img));
                }
                Model::Layers(images)
            }
            Renderer::Gltf3d {
                file,
                bindings,
                actions,
            } => {
                let scene = scene::Scene::read(get(file)?, bindings, actions)
                    .map_err(|e| format!("{file}：{e}"))?;
                report = format!("{}\n{}", scene.report(), manifest.attribution);
                Model::Mesh(Box::new(scene))
            }
        };
        Ok(Character {
            manifest,
            report,
            credit,
            model,
            layer_frames: Default::default(),
        })
    }
}

/// First line of a rendering session. Accepted frame dimensions are fixed for its lifetime.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum Asset {
    Builtin {
        id: String,
    },
    Directory {
        path: std::path::PathBuf,
        digest: String,
    },
}
impl Asset {
    /// The same content addresses a built-in character and its copy in a team library.
    pub fn content_digest(&self) -> Result<&str> {
        match self {
            Self::Directory { digest, .. } => Ok(digest),
            Self::Builtin { id } => {
                const IDS: [&str; 4] = ["orange-duck", "copper-fox", "studio-fox", "seed-san"];
                static DIGESTS: [std::sync::OnceLock<String>; 4] =
                    [const { std::sync::OnceLock::new() }; 4];
                let index = IDS
                    .iter()
                    .position(|known| *known == id)
                    .ok_or("未知内置角色")?;
                Ok(
                    DIGESTS[index]
                        .get_or_init(|| builtin(id).expect("registered builtin").digest()),
                )
            }
        }
    }
    pub fn read(&self) -> Result<Pack> {
        match self {
            Self::Builtin { id } => builtin(id).ok_or_else(|| format!("未知内置角色：{id}").into()),
            Self::Directory { path, digest } => {
                let pack = Pack::from_directory(path)?;
                if pack.digest() != *digest {
                    return Err("角色包校验失败".into());
                }
                Ok(pack)
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    /// Further canvases for the same pose, following the primary frame on the wire.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional: Vec<[u32; 2]>,
    pub asset: Asset,
    pub width: u32,
    pub height: u32,
}
impl Session {
    pub fn canvases(&self) -> Result<Vec<[u32; 2]>> {
        let mut dimensions = vec![[self.width, self.height]];
        if self.additional.len() > 1 {
            return Err("最多支持两种同时渲染的画幅".into());
        }
        for &extra in &self.additional {
            if dimensions.contains(&extra) {
                return Err("重复的渲染画幅".into());
            }
            dimensions.push(extra);
        }
        if dimensions
            .iter()
            .any(|&[w, h]| w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4096 * 2160)
        {
            return Err("渲染尺寸不合法".into());
        }
        Ok(dimensions)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameRequest {
    pub sample_48k: u64,
    pub mouth: u8,
    pub blink: bool,
    pub greeting: bool,
    #[serde(default)]
    pub greeting_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub greeting_strength: Option<u8>,
}
impl FrameRequest {
    pub fn pose(self) -> Result<Pose> {
        if self
            .greeting_strength
            .is_some_and(|n| n > 100 || !self.greeting)
        {
            return Err("invalid greeting strength".into());
        }
        if self.mouth > 100 {
            return Err("mouth must be in 0..=100".into());
        }
        Ok(Pose {
            time_ms: self.sample_48k / 48,
            greeting_ms: self.greeting_ms,
            greeting_strength: self.greeting_strength,
            mouth: self.mouth,
            blink: self.blink,
            greeting: self.greeting,
        })
    }
}

pub(crate) fn decode_image(bytes: &[u8], pixels: &mut u64) -> Result<RgbaImage> {
    let r = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let (w, h) = r.into_dimensions()?;
    *pixels += u64::from(w) * u64::from(h);
    if w == 0 || h == 0 || w > 4096 || h > 4096 || *pixels > 16 * 1024 * 1024 {
        return Err("纹理超出尺寸或总像素预算".into());
    }
    Ok(image::load_from_memory(bytes)?.into_rgba8())
}

enum Model {
    Layers(Vec<(Layer, RgbaImage)>),
    Mesh(Box<scene::Scene>),
}
/// Derived from loaded layers, effective bone bindings and animation clips.
#[derive(Default, Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Gestures {
    pub greet_ms: u32,
    pub blink: bool,
    pub eased: bool,
}
pub struct Character {
    credit: Option<credit::Credit>,
    pub report: String,
    pub manifest: Manifest,
    model: Model,
    layer_frames: Mutex<VecDeque<(u64, bool, Arc<RgbaImage>)>>,
}
impl Character {
    pub fn gestures(&self) -> Gestures {
        match &self.model {
            Model::Layers(layers) => Gestures {
                greet_ms: if layers.iter().any(|(l, _)| l.greeting == Some(true)) {
                    1200
                } else {
                    0
                },
                blink: layers.iter().any(|(l, _)| l.blink == Some(true)),
                eased: false,
            },
            Model::Mesh(scene) => scene.gestures(),
        }
    }
    pub fn idle_cycle_ms(&self) -> Option<u64> {
        match &self.model {
            Model::Mesh(s) => s.idle_cycle_ms(),
            Model::Layers(_) => None,
        }
    }
    pub fn animated(&self) -> bool {
        matches!(&self.manifest.renderer,Renderer::Gltf3d{actions,..} if actions.idle.is_some() || actions.greet.is_some())
    }
    pub fn render(&self, pose: Pose, w: u32, h: u32) -> Result<Arc<RgbaImage>> {
        self.draw(pose, w, h, false)
    }

    /// Straight RGBA for composition. The scene output paints the required
    /// credit separately, so cropping the subject cannot crop the attribution.
    pub fn render_layer(&self, pose: Pose, w: u32, h: u32) -> Result<Arc<RgbaImage>> {
        self.draw(pose, w, h, true)
    }
    pub fn required_credit(&self) -> Option<&str> {
        self.credit.as_ref().map(|c| c.text())
    }
    fn draw(&self, pose: Pose, w: u32, h: u32, transparent: bool) -> Result<Arc<RgbaImage>> {
        if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 4096 * 2160 {
            return Err("无效的渲染尺寸".into());
        }
        let clear = if transparent {
            Rgba([0, 0, 0, 0])
        } else {
            CLEAR
        };
        match &self.model {
            Model::Layers(layers) => {
                let mask = layers
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.0.visible(pose))
                    .fold(0u64, |mask, (i, _)| mask | (1u64 << i));
                let mut cache = self.layer_frames.lock().map_err(|_| "图层缓存已失效")?;
                if let Some(i) = cache.iter().position(|(m, layer, img)| {
                    *m == mask && *layer == transparent && img.dimensions() == (w, h)
                }) {
                    let entry = cache.remove(i).unwrap();
                    let image = Arc::clone(&entry.2);
                    cache.push_front(entry);
                    return Ok(image);
                }
                let mut frame = RgbaImage::from_pixel(w, h, clear);
                let (iw, ih) = layers[0].1.dimensions();
                let mut combined = RgbaImage::from_pixel(iw, ih, clear);
                for (layer, img) in layers {
                    if layer.visible(pose) {
                        image::imageops::overlay(&mut combined, img, 0, 0);
                    }
                }
                let scale = (w as f32 / iw as f32).min(h as f32 / ih as f32);
                // Interpolate covered colours, not the invisible RGB values
                // around the sprite. The compositor expects straight alpha.
                if transparent {
                    for px in combined.pixels_mut() {
                        let alpha = u16::from(px[3]);
                        for c in &mut px.0[..3] {
                            *c = ((u16::from(*c) * alpha + 127) / 255) as u8;
                        }
                    }
                }
                let mut scaled = image::imageops::resize(
                    &combined,
                    ((iw as f32 * scale).round() as u32).max(1),
                    ((ih as f32 * scale).round() as u32).max(1),
                    image::imageops::FilterType::Triangle,
                );
                if transparent {
                    for px in scaled.pixels_mut() {
                        let a = u16::from(px[3]);
                        if a != 0 && a != 255 {
                            for c in &mut px.0[..3] {
                                *c = ((u16::from(*c) * 255 + a / 2) / a).min(255) as u8;
                            }
                        }
                    }
                }
                image::imageops::overlay(
                    &mut frame,
                    &scaled,
                    (i64::from(w) - i64::from(scaled.width())) / 2,
                    (i64::from(h) - i64::from(scaled.height())) / 2,
                );
                let image = Arc::new(frame);
                while !cache.is_empty()
                    && (cache
                        .iter()
                        .map(|(_, _, img)| img.as_raw().len())
                        .sum::<usize>()
                        + image.as_raw().len()
                        > 24 * 1024 * 1024
                        || cache.len() >= 32)
                {
                    cache.pop_back();
                }
                if image.as_raw().len() <= 24 * 1024 * 1024 {
                    cache.push_front((mask, transparent, Arc::clone(&image)));
                }
                Ok(image)
            }
            Model::Mesh(scene) => {
                let mut frame = RgbaImage::from_pixel(w, h, clear);
                scene.draw(&mut frame, pose, transparent);
                if !transparent && let Some(credit) = &self.credit {
                    credit.paint(&mut frame)?;
                }
                Ok(Arc::new(frame))
            }
        }
    }
}

pub fn builtin(id: &str) -> Option<Pack> {
    macro_rules! assets {($dir:literal, $($f:literal),+)=>{Pack{
        manifest:include_bytes!(concat!("../../../assets/characters/",$dir,"/character.json")).to_vec(),
        files:BTreeMap::from([$((String::from($f), include_bytes!(concat!("../../../assets/characters/",$dir,"/",$f)).to_vec())),+]),
    }};}
    match id {
        "orange-duck" => Some(assets!(
            "orange-duck",
            "body.png",
            "wing.png",
            "greet.png",
            "eyes.png",
            "blink.png",
            "closed.png",
            "half.png",
            "open.png"
        )),
        "copper-fox" => Some(assets!("copper-fox", "fox.glb")),
        "studio-fox" => Some(assets!("studio-fox", "studio-fox.glb")),
        "seed-san" => Some(assets!("seed-san", "Seed-san.vrm")),
        _ => None,
    }
}
