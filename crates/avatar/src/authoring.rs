use crate::{Pack, Result};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Read,
    path::Path,
};

#[derive(Clone, Serialize)]
pub struct NodeInfo {
    pub path: String,
    pub joint: bool,
    pub shapes: Vec<Shape>,
}
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Shape {
    pub node: String,
    pub index: usize,
    pub name: String,
}
#[derive(Serialize)]
pub struct Report {
    pub skipped_actions: usize,
    pub generator: Option<String>,
    pub copyright: Option<String>,
    pub nodes: Vec<NodeInfo>,
    pub actions: Vec<String>,
    pub materials: Vec<String>,
    pub skins: usize,
    pub primitives: usize,
    pub triangles: usize,
    pub skipped_ambiguous: usize,
}
pub struct Source {
    pub report: Report,
    bytes: Vec<u8>,
}
#[derive(Clone)]
pub enum Mouth {
    Joint {
        node: String,
        axis: [f32; 3],
        degrees: f32,
    },
    Shape(Shape),
}
#[derive(Clone)]
pub struct Settings {
    pub id: String,
    pub version: String,
    pub name: String,
    pub attribution: String,
    pub mouth: Option<Mouth>,
    pub blink: Option<Shape>,
    pub idle: Option<String>,
    pub greet: Option<String>,
}
impl Source {
    pub fn read(path: &Path) -> Result<(Self, Settings)> {
        let file = std::fs::File::open(path)?;
        if file.metadata()?.len() > crate::LIMIT as u64 {
            return Err("GLB 超出 48 MiB 素材预算".into());
        }
        let mut bytes = vec![];
        file.take(crate::LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > crate::LIMIT {
            return Err("GLB 超出素材预算".into());
        }
        let glb = gltf::Gltf::from_slice(&bytes)?;
        let doc = &glb.document;
        if doc
            .extensions_used()
            .any(|s| matches!(s, "VRMC_vrm" | "VRM"))
        {
            return Err("该模型带有 VRM 元数据，请使用 .vrm 格式入口以保留授权和表情信息".into());
        }
        if glb.blob.is_none()
            || doc.buffers().count() != 1
            || doc
                .buffers()
                .any(|b| !matches!(b.source(), gltf::buffer::Source::Bin))
            || doc
                .images()
                .any(|i| matches!(i.source(), gltf::image::Source::Uri { .. }))
        {
            return Err("请在 Blender 中导出内嵌资源的 glTF Binary (.glb)".into());
        }
        let paths = crate::scene::paths(doc)?;
        let mut counts = HashMap::new();
        for p in paths.iter().flatten() {
            *counts.entry(p.as_str()).or_insert(0usize) += 1;
        }
        let joints: HashSet<_> = doc
            .skins()
            .flat_map(|s| s.joints().map(|n| n.index()))
            .collect();
        let mut nodes = vec![];
        let mut primitives = 0;
        let mut triangles = 0usize;
        let mut vertex_count = 0usize;
        let mut skipped_ambiguous = 0;
        for n in doc.nodes() {
            let Some(p) = paths[n.index()].as_deref() else {
                continue;
            };
            let mut indices = std::collections::BTreeSet::new();
            let mut names = vec![];
            if let Some(mesh) = n.mesh() {
                if let Some(extra) = mesh.extras()
                    && let Ok(info) = serde_json::from_str::<Value>(extra.get())
                    && let Some(items) = info["targetNames"].as_array()
                {
                    names = items
                        .iter()
                        .map(|x| x.as_str().unwrap_or("").to_owned())
                        .collect();
                }
                for prim in mesh.primitives() {
                    if prim.mode() != gltf::mesh::Mode::Triangles {
                        return Err("工作台仅支持三角形，请在导出时三角化".into());
                    }
                    primitives += 1;
                    let vertices = prim
                        .get(&gltf::Semantic::Positions)
                        .ok_or("网格缺少 POSITION")?
                        .count();
                    let indices_count = prim.indices().map_or(vertices, |v| v.count());
                    vertex_count = vertex_count
                        .checked_add(vertices)
                        .ok_or("GLB 顶点数量无效")?;
                    if vertex_count > 250_000
                        || indices_count > 900_000
                        || !indices_count.is_multiple_of(3)
                        || triangles + indices_count / 3 > 300_000
                    {
                        return Err("GLB 三角形或顶点超出实时渲染预算".into());
                    }
                    triangles += indices_count / 3;
                    indices.extend(
                        prim.morph_targets()
                            .enumerate()
                            .filter(|(_, m)| m.positions().is_some())
                            .map(|(i, _)| i),
                    );
                }
            }
            if counts[p] != 1 {
                skipped_ambiguous += 1;
                continue;
            }
            let shapes = indices
                .into_iter()
                .map(|i| Shape {
                    node: p.into(),
                    index: i,
                    name: names
                        .get(i)
                        .filter(|s| !s.is_empty())
                        .cloned()
                        .unwrap_or_else(|| format!("形态 #{i}")),
                })
                .collect();
            nodes.push(NodeInfo {
                path: p.into(),
                joint: joints.contains(&n.index()),
                shapes,
            });
        }
        if primitives == 0 {
            return Err("GLB 当前场景没有可用网格".into());
        }
        let mut action_counts = HashMap::new();
        for a in doc.animations() {
            if let Some(name) = a.name() {
                *action_counts.entry(name).or_insert(0usize) += 1;
            }
        }
        let actions: Vec<_> = doc
            .animations()
            .filter(|a| {
                a.channels()
                    .all(|c| c.target().property() != gltf::animation::Property::MorphTargetWeights)
            })
            .filter_map(|a| a.name().map(str::to_owned))
            .filter(|name| action_counts.get(name.as_str()) == Some(&1))
            .collect();
        let materials = doc
            .materials()
            .map(|m| {
                m.name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("材质 #{}", m.index().unwrap_or_default()))
            })
            .collect();
        let report = Report {
            skipped_actions: doc.animations().count() - actions.len(),
            nodes,
            actions,
            materials,
            skins: doc.skins().count(),
            primitives,
            triangles,
            skipped_ambiguous,
            generator: doc.as_json().asset.generator.clone(),
            copyright: doc.as_json().asset.copyright.clone(),
        };
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("角色");
        let source = Self { bytes, report };
        let settings = source.settings(stem);
        Ok((source, settings))
    }
    fn settings(&self, stem: &str) -> Settings {
        let known =
            |name: &str, choices: &[&str]| choices.iter().any(|c| name.eq_ignore_ascii_case(c));
        let shapes = || self.report.nodes.iter().flat_map(|n| n.shapes.iter());
        let mouth = shapes()
            .find(|s| known(&s.name, &["jawOpen", "mouthOpen", "aa", "张嘴"]))
            .cloned()
            .map(Mouth::Shape)
            .or_else(|| {
                self.report
                    .nodes
                    .iter()
                    .find(|n| {
                        known(
                            n.path.rsplit('/').next().unwrap_or(""),
                            &["Jaw", "LowerJaw", "Mandible", "下颌"],
                        )
                    })
                    .map(|n| Mouth::Joint {
                        node: n.path.clone(),
                        axis: [1., 0., 0.],
                        degrees: 28.,
                    })
            });
        let id = if stem.len() <= 54
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            format!("glb-{stem}")
        } else {
            format!("glb-{:x}", Sha256::digest(stem.as_bytes()))[..24].to_owned()
        };
        Settings {
            id,
            name: stem.chars().take(96).collect(),
            version: "1".into(),
            attribution: self.report.copyright.clone().unwrap_or_default(),
            mouth,
            blink: shapes()
                .find(|s| known(&s.name, &["blink", "眨眼"]))
                .cloned(),
            idle: self
                .report
                .actions
                .iter()
                .find(|s| known(s, &["idle", "studioidle", "待机"]))
                .cloned(),
            greet: self
                .report
                .actions
                .iter()
                .find(|s| known(s, &["hello", "greet", "wave", "问候"]))
                .cloned(),
        }
    }
    pub fn pack(&self, s: &Settings) -> Result<Pack> {
        let shape_exists = |v: &Shape| {
            self.report
                .nodes
                .iter()
                .any(|n| n.path == v.node && n.shapes.iter().any(|shape| shape.index == v.index))
        };
        for name in [&s.idle, &s.greet].into_iter().flatten() {
            if !self.report.actions.contains(name) {
                return Err(format!("未找到唯一且可用的动作：{name}").into());
            }
        }
        let mouth = match s.mouth.as_ref().ok_or("请选择张口骨骼或形态键")? {
            Mouth::Joint {
                node,
                axis,
                degrees,
            } => {
                if !self.report.nodes.iter().any(|n| n.path == *node) {
                    return Err("张口关节不在当前场景的唯一节点路径中".into());
                }
                if !degrees.is_finite()
                    || *degrees == 0.
                    || axis.iter().any(|x| !x.is_finite())
                    || glam::Vec3::from(*axis).length_squared() <= 1e-8
                {
                    return Err("请指定有效的局部旋转轴和非零张口角度".into());
                }
                json!({"control":"mouth","node":node,"axis":axis,"degrees":degrees})
            }
            Mouth::Shape(shape) => {
                if !shape_exists(shape) {
                    return Err("张口形态不在当前网格中".into());
                }
                json!({"control":"mouth","node":shape.node,"morph_index":shape.index})
            }
        };
        let mut bindings = vec![mouth];
        if let Some(b) = &s.blink {
            if !shape_exists(b) {
                return Err("眨眼形态不在当前网格中".into());
            }
            if matches!(&s.mouth,Some(Mouth::Shape(m)) if m.node==b.node&&m.index==b.index) {
                return Err("张口和眨眼需要不同形态键".into());
            }
            bindings.push(json!({"control":"blink","node":b.node,"morph_index":b.index}));
        }
        let manifest = serde_json::to_vec_pretty(
            &json!({"schema_version":1,"id":s.id,"version":s.version,"name":s.name,"attribution":s.attribution,
            "renderer":{"kind":"gltf3d","file":"model.glb","bindings":bindings,"actions":{"idle":s.idle,"greet":s.greet}}}),
        )?;
        crate::parse(&manifest)?;
        Ok(Pack {
            manifest,
            files: BTreeMap::from([("model.glb".into(), self.bytes.clone())]),
        })
    }
}
/// Publish a self-contained, editable copy. The model distributed in the MSI stays immutable.
pub fn export_kit(parent: &Path) -> Result<std::path::PathBuf> {
    let dest = parent.join("studio-fox");
    if dest.exists() {
        return Err("目标目录已有 studio-fox，请选择其他父目录或为已有副本重命名".into());
    }
    let temp = tempfile::Builder::new()
        .prefix("orange-blender-kit-")
        .tempdir_in(parent)?;
    let pack = crate::builtin("studio-fox").expect("bundled studio fox");
    std::fs::write(temp.path().join("character.json"), pack.manifest)?;
    for (name, data) in pack.files {
        std::fs::write(temp.path().join(name), data)?;
    }
    std::fs::write(
        temp.path().join("studio-fox.blend"),
        include_bytes!("../../../assets/characters/studio-fox/studio-fox.blend"),
    )?;
    std::fs::write(
        temp.path().join("制作说明.md"),
        include_bytes!("../../../packaging/windows/blender-authoring.md"),
    )?;
    std::fs::rename(temp.path(), &dest)?;
    Ok(dest)
}
