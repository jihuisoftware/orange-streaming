use crate::{Pose, Result, decode_image};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};
use image::{Rgba, RgbaImage};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Channel {
    #[serde(skip)]
    Rest,
    Mouth,
    Blink,
    Greet,
}
impl Channel {
    fn value(self, pose: Pose) -> f32 {
        match self {
            Self::Rest => 1.,
            Self::Mouth => f32::from(pose.mouth.min(100)) / 100.,
            Self::Blink => u8::from(pose.blink).into(),
            Self::Greet => {
                if pose.greeting {
                    f32::from(pose.greeting_strength.unwrap_or(100)) / 100.
                } else {
                    0.
                }
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    control: Channel,
    node: String,
    axis: Option<[f32; 3]>,
    degrees: Option<f32>,
    morph_index: Option<usize>,
}
struct Rotation {
    node: usize,
    control: Channel,
    axis: Vec3,
    radians: f32,
}
struct Morph {
    node: usize,
    control: Channel,
    index: usize,
    weight: f32,
    binary: bool,
}
struct Node {
    parent: Option<usize>,
    matrix: Mat4,
    scale: Vec3,
    rotation: Quat,
    translation: Vec3,
}
struct Skin {
    joints: Vec<usize>,
    inverse: Vec<Mat4>,
}
struct Primitive {
    normals: Option<Vec<Vec3>>,
    normal_morphs: Vec<Option<Vec<Vec3>>>,
    fixed_opaque: bool,
    owner: usize,
    pos: Vec<Vec3>,
    uv: Vec<[f32; 2]>,
    indices: Vec<u32>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    skin: Option<usize>,
    morphs: Vec<Option<Vec<Vec3>>>,
    defaults: Vec<f32>,
    color: [u8; 4],
    texture: Option<(usize, [gltf::texture::WrappingMode; 2])>,
    alpha_cutoff: u8,
    blend: bool,
    unlit: bool,
}

pub(crate) struct Scene {
    cache: std::sync::Mutex<std::collections::VecDeque<Background>>,
    cache_static: bool,
    copies: Vec<crate::vrm::RotationCopy>,
    vrm: bool,
    idle: Option<crate::motion::Clip>,
    greet: Option<crate::motion::Clip>,
    nodes: Vec<Node>,
    order: Vec<usize>,
    rotations: Vec<Rotation>,
    morphs: Vec<Morph>,
    skins: Vec<Skin>,
    draws: Vec<Primitive>,
    images: Vec<RgbaImage>,
    camera: Mat4,
    center: Vec2,
    extent: Vec2,
}
struct Background {
    greeting: bool,
    transparent: bool,
    image: RgbaImage,
    depth: Vec<f32>,
}

fn visit(
    node: gltf::Node<'_>,
    parent: Option<usize>,
    prefix: &str,
    paths: &mut [Option<String>],
    nodes: &mut [Node],
    order: &mut Vec<usize>,
    depth: usize,
) -> Result<()> {
    let i = node.index();
    if depth > 128 || paths[i].is_some() {
        return Err("场景节点循环、重复引用或层级过深".into());
    }
    let label = node
        .name()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("#{i}"));
    let path = if prefix.is_empty() {
        label
    } else {
        format!("{prefix}/{label}")
    };
    if path.len() > 4096 {
        return Err("场景节点路径超出 4 KiB".into());
    }
    paths[i] = Some(path.clone());
    nodes[i].parent = parent;
    order.push(i);
    for child in node.children() {
        visit(child, Some(i), &path, paths, nodes, order, depth + 1)?;
    }
    Ok(())
}

struct Layout {
    nodes: Vec<Node>,
    paths: Vec<Option<String>>,
    order: Vec<usize>,
}
fn layout(doc: &gltf::Document) -> Result<Layout> {
    if doc.nodes().count() > 2048 {
        return Err("GLB 节点数超出预算".into());
    }
    let mut nodes: Vec<_> = doc
        .nodes()
        .map(|n| {
            let tr = n.transform();
            let matrix = Mat4::from_cols_array_2d(&tr.clone().matrix());
            let (t, r, s) = tr.decomposed();
            Node {
                parent: None,
                matrix,
                scale: s.into(),
                rotation: Quat::from_array(r),
                translation: t.into(),
            }
        })
        .collect();
    if nodes.iter().any(|n| !n.matrix.is_finite()) {
        return Err("节点变换含非有限值".into());
    }
    let mut paths = vec![None; nodes.len()];
    let mut order = Vec::new();
    for root in doc
        .default_scene()
        .or_else(|| doc.scenes().next())
        .ok_or("GLB 缺少场景")?
        .nodes()
    {
        visit(root, None, "", &mut paths, &mut nodes, &mut order, 0)?;
    }
    Ok(Layout {
        nodes,
        paths,
        order,
    })
}
pub(super) fn paths(doc: &gltf::Document) -> Result<Vec<Option<String>>> {
    Ok(layout(doc)?.paths)
}
impl Scene {
    pub(super) fn report(&self) -> String {
        let joints: std::collections::HashSet<_> = self
            .skins
            .iter()
            .flat_map(|s| s.joints.iter().copied())
            .collect();
        let faces: usize = self.draws.iter().map(|p| p.indices.len() / 3).sum();
        format!(
            "GLB · {} 个图元 · {faces} 个三角形 · {} 个蒙皮关节 · {} 个控制绑定",
            self.draws.len(),
            joints.len(),
            self.morphs.len() + self.rotations.len()
        )
    }
    pub(super) fn gestures(&self) -> crate::Gestures {
        let bound = |channel| {
            self.rotations
                .iter()
                .any(|r| r.control == channel && r.radians != 0.)
                || self
                    .morphs
                    .iter()
                    .any(|m| m.control == channel && m.weight != 0.)
        };
        let greet_ms = match &self.greet {
            Some(clip) if clip.duration > 0. && clip.duration <= 120. => {
                (clip.duration * 1000.).ceil() as u32
            }
            _ if bound(Channel::Greet) => 1000,
            _ => 0,
        };
        crate::Gestures {
            greet_ms,
            blink: bound(Channel::Blink),
            eased: bound(Channel::Greet),
        }
    }
    pub(super) fn idle_cycle_ms(&self) -> Option<u64> {
        self.idle
            .as_ref()
            .map(|c| (c.duration * 1000.).round() as u64)
            .filter(|v| *v > 0)
    }
    pub fn vrm(bytes: &[u8], framing: crate::Framing) -> Result<(Self, String, Option<String>)> {
        let glb = gltf::binary::Glb::from_slice(bytes)?;
        let avatar = crate::vrm::Avatar::parse(&glb.json)?;
        let mut root: gltf::json::Root = serde_json::from_slice(&glb.json)?;
        root.extensions_required.retain(|name| {
            name != "VRMC_vrm"
                && !(name == "VRMC_node_constraint" && avatar.skipped_constraints == 0)
        });
        let doc = gltf::Document::from_json(root)?;
        let mut scene = Self::build(
            &doc,
            glb.bin.as_deref().ok_or("VRM 缺少 BIN")?,
            &[],
            &Default::default(),
            Some(&avatar),
        )?;
        let report = scene.bind_human(&avatar, &doc)?;
        if framing == crate::Framing::UpperBody {
            let world = scene.transforms(Pose::default());
            let in_view = |name| {
                scene.camera.transform_point3(
                    world[avatar.bone(name).expect("validated human bone")]
                        .w_axis
                        .truncate(),
                )
            };
            let head = in_view("head");
            let hips = in_view("hips");
            let torso = head.y - hips.y;
            if torso <= 0.001 {
                return Err("半身构图需要直立的人形骨架，可选全身构图导入".into());
            }
            let top = (scene.center.y + scene.extent.y * 0.5).min(head.y + torso * 0.7);
            let bottom = head.y - torso * 0.90;
            scene.center = Vec2::new(head.x, (top + bottom) * 0.5);
            scene.extent = Vec2::new((top - bottom) * 0.5, top - bottom);
        }
        let credit = (avatar.meta.credit_notation.as_deref() != Some("unnecessary"))
            .then(|| format!("{} · {}", avatar.meta.name, avatar.meta.authors.join(", ")));
        if report.len() > 4000 || credit.as_ref().is_some_and(|v| v.chars().count() > 512) {
            return Err("VRM 元数据超出署名和能力报告的长度预算".into());
        }
        Ok((scene, report, credit))
    }
    pub fn read(
        bytes: &[u8],
        bindings: &[Binding],
        actions: &crate::motion::Actions,
    ) -> Result<Self> {
        let asset = gltf::Gltf::from_slice(bytes)?;
        let buf = asset.blob.as_deref().ok_or("需要带内嵌数据的 GLB 文件")?;
        let doc = &asset.document;
        Self::build(doc, buf, bindings, actions, None)
    }
    fn build(
        doc: &gltf::Document,
        buf: &[u8],
        bindings: &[Binding],
        actions: &crate::motion::Actions,
        avatar: Option<&crate::vrm::Avatar>,
    ) -> Result<Self> {
        if doc
            .extensions_required()
            .any(|name| !matches!(name, "KHR_materials_unlit" | "KHR_texture_transform"))
        {
            return Err("该 GLB 使用未支持的必需扩展".into());
        }
        if doc.buffers().count() != 1
            || doc
                .buffers()
                .any(|b| !matches!(b.source(), gltf::buffer::Source::Bin) || b.length() > buf.len())
        {
            return Err("需要单个内嵌 BIN，禁止外部资源".into());
        }
        for view in doc.views() {
            if view
                .offset()
                .checked_add(view.length())
                .is_none_or(|end| end > buf.len())
            {
                return Err("bufferView 超出 BIN 范围".into());
            }
        }
        if doc.accessors().any(|a| a.count() > 1_000_000)
            || doc.nodes().count() > 2048
            || doc.images().count() > 64
        {
            return Err("GLB 节点、图像或访问器超出预算".into());
        }
        let mut images = Vec::new();
        let mut pixels = 0;
        let used_images: std::collections::HashSet<_> = doc
            .materials()
            .filter_map(|m| {
                m.pbr_metallic_roughness()
                    .base_color_texture()
                    .map(|t| t.texture().source().index())
            })
            .collect();
        for img in doc.images() {
            let gltf::image::Source::View { view, .. } = img.source() else {
                return Err("纹理必须嵌入 GLB".into());
            };
            if !used_images.contains(&img.index()) {
                images.push(RgbaImage::new(0, 0));
                continue;
            }
            images.push(decode_image(
                &buf[view.offset()..view.offset() + view.length()],
                &mut pixels,
            )?);
        }
        let Layout {
            nodes,
            paths,
            order,
        } = layout(doc)?;
        let mut skins = vec![];
        for s in doc.skins() {
            let joints: Vec<_> = s.joints().map(|n| n.index()).collect();
            if joints.len() > 512 || joints.iter().any(|&j| paths[j].is_none()) {
                return Err("蒙皮引用不在选定场景中的骨骼或骨骼数超限".into());
            }
            let inverse = s
                .reader(|_| Some(buf))
                .read_inverse_bind_matrices()
                .map(|i| i.map(|m| Mat4::from_cols_array_2d(&m)).collect())
                .unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
            if inverse.len() != joints.len() || inverse.iter().any(|m| !m.is_finite()) {
                return Err("蒙皮逆绑定矩阵无效".into());
            }
            skins.push(Skin { joints, inverse });
        }
        let mut draws = vec![];
        let mut vertex_budget = 0;
        let mut index_budget = 0;
        let mut morph_budget = 0;
        for n in doc.nodes().filter(|n| paths[n.index()].is_some()) {
            let Some(mesh) = n.mesh() else {
                continue;
            };
            for prim in mesh.primitives() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    return Err("仅支持三角形网格".into());
                }
                let reader = prim.reader(|_| Some(buf));
                let pos_reader = reader.read_positions().ok_or("网格缺少 POSITION")?;
                vertex_budget += pos_reader.len();
                if vertex_budget > 250_000 {
                    return Err("场景顶点超出预算".into());
                }
                let pos: Vec<Vec3> = pos_reader.map(Vec3::from).collect();
                if pos.is_empty() || pos.iter().any(|p| !p.is_finite()) {
                    return Err("顶点为空或含非有限值".into());
                }
                let indices: Vec<u32> = reader
                    .read_indices()
                    .map(|i| i.into_u32().collect())
                    .unwrap_or_else(|| (0..pos.len() as u32).collect());
                index_budget += indices.len();
                if index_budget > 900_000
                    || !indices.len().is_multiple_of(3)
                    || indices.iter().any(|&i| i as usize >= pos.len())
                {
                    return Err("网格索引越界或超出预算".into());
                }
                let skin = n.skin().map(|s| s.index());
                let (joints, weights) = if let Some(s) = skin {
                    let j: Vec<_> = reader
                        .read_joints(0)
                        .ok_or("蒙皮网格缺少 JOINTS_0")?
                        .into_u16()
                        .collect();
                    let w: Vec<_> = reader
                        .read_weights(0)
                        .ok_or("蒙皮网格缺少 WEIGHTS_0")?
                        .into_f32()
                        .collect();
                    if j.len() != pos.len()
                        || w.len() != pos.len()
                        || j.iter()
                            .flatten()
                            .any(|&i| usize::from(i) >= skins[s].joints.len())
                        || w.iter().any(|v| {
                            v.iter().any(|x| !x.is_finite() || *x < 0.)
                                || v.iter().sum::<f32>() < 0.001
                        })
                    {
                        return Err("蒙皮权重或骨骼编号错误".into());
                    }
                    (j, w)
                } else {
                    (vec![], vec![])
                };
                let normals = reader
                    .read_normals()
                    .map(|r| r.map(Vec3::from).collect::<Vec<_>>());
                let valid = |values: &Vec<Vec3>| {
                    values.len() == pos.len() && values.iter().all(|p| p.is_finite())
                };
                if normals.as_ref().is_some_and(|v| !valid(v)) {
                    return Err("网格法线数量或数值无效".into());
                }
                let mut morphs = vec![];
                let mut normal_morphs = vec![];
                for (delta, normals, _) in reader.read_morph_targets() {
                    morph_budget += pos.len();
                    if morph_budget > 2_000_000 {
                        return Err("形态键顶点超出预算".into());
                    }
                    let d = delta.map(|v| v.map(Vec3::from).collect::<Vec<_>>());
                    let normal_delta = normals.map(|r| r.map(Vec3::from).collect::<Vec<_>>());
                    if d.as_ref().is_some_and(|v| !valid(v))
                        || normal_delta.as_ref().is_some_and(|v| !valid(v))
                    {
                        return Err("形态键顶点无效".into());
                    }
                    morphs.push(d);
                    normal_morphs.push(normal_delta);
                }
                let defaults = n
                    .weights()
                    .or_else(|| mesh.weights())
                    .map(<[f32]>::to_vec)
                    .unwrap_or_else(|| vec![0.; morphs.len()]);
                if defaults.len() != morphs.len() || defaults.iter().any(|x| !x.is_finite()) {
                    return Err("初始形态权重无效".into());
                }
                let mat = prim.material();
                let pbr = mat.pbr_metallic_roughness();
                let color = pbr.base_color_factor();
                let color = [
                    linear(color[0]),
                    linear(color[1]),
                    linear(color[2]),
                    (color[3] * 255.) as u8,
                ];
                let (texture, uv) = if let Some(t) = pbr.base_color_texture() {
                    let transform = t.texture_transform();
                    let mut uv: Vec<_> = reader
                        .read_tex_coords(
                            transform
                                .as_ref()
                                .and_then(|t| t.tex_coord())
                                .unwrap_or(t.tex_coord()),
                        )
                        .ok_or("纹理缺少映射坐标")?
                        .into_f32()
                        .collect();
                    if let Some(transform) = transform {
                        let [sx, sy] = transform.scale();
                        let [ox, oy] = transform.offset();
                        let (sin, cos) = transform.rotation().sin_cos();
                        for value in &mut uv {
                            let [x, y] = *value;
                            *value = [
                                ox + cos * x * sx - sin * y * sy,
                                oy + sin * x * sx + cos * y * sy,
                            ];
                        }
                    }
                    if uv.len() != pos.len() || uv.iter().flatten().any(|x| !x.is_finite()) {
                        return Err("UV 数据无效".into());
                    }
                    let sampler = t.texture().sampler();
                    (
                        Some((
                            t.texture().source().index(),
                            [sampler.wrap_s(), sampler.wrap_t()],
                        )),
                        uv,
                    )
                } else {
                    (None, vec![])
                };
                let alpha_cutoff = if mat.alpha_mode() == gltf::material::AlphaMode::Mask {
                    (mat.alpha_cutoff().unwrap_or(0.5) * 255.) as u8
                } else {
                    0
                };
                draws.push(Primitive {
                    normals,
                    normal_morphs,
                    fixed_opaque: false,
                    owner: n.index(),
                    pos,
                    uv,
                    indices,
                    joints,
                    weights,
                    skin,
                    morphs,
                    defaults,
                    color,
                    texture,
                    alpha_cutoff,
                    blend: mat.alpha_mode() == gltf::material::AlphaMode::Blend,
                    unlit: mat.unlit(),
                });
            }
        }
        if draws.is_empty() {
            return Err("选定场景没有可见三角形".into());
        }
        if bindings.len() > 128
            || (avatar.is_none() && !bindings.iter().any(|b| b.control == Channel::Mouth))
        {
            return Err("需要有效的开口绑定".into());
        }
        let mut rotations = vec![];
        let mut morphs = vec![];
        for b in bindings {
            let mut found = paths
                .iter()
                .enumerate()
                .filter(|(_, p)| p.as_deref() == Some(b.node.as_str()));
            let (i, _) = found
                .next()
                .ok_or_else(|| format!("找不到绑定节点 {}", b.node))?;
            if found.next().is_some() {
                return Err(format!("绑定路径不唯一：{}", b.node).into());
            }
            match (b.axis, b.degrees, b.morph_index) {
                (Some(axis), Some(deg), None)
                    if deg.is_finite()
                        && Vec3::from(axis).is_finite()
                        && Vec3::from(axis).length_squared() > 1e-8 =>
                {
                    rotations.push(Rotation {
                        node: i,
                        control: b.control,
                        axis: Vec3::from(axis).normalize(),
                        radians: deg.to_radians(),
                    });
                }
                (None, None, Some(index))
                    if draws.iter().any(|p| {
                        p.owner == i && p.morphs.get(index).is_some_and(Option::is_some)
                    }) =>
                {
                    morphs.push(Morph {
                        weight: 1.,
                        binary: false,
                        node: i,
                        control: b.control,
                        index,
                    });
                }
                _ => return Err(format!("无效的关节或形态键绑定：{}", b.node).into()),
            }
        }
        let mut scene = Self {
            cache: Default::default(),
            cache_static: false,
            copies: vec![],
            vrm: avatar.is_some(),
            idle: crate::motion::Clip::read(doc, buf, actions.idle.as_deref())?,
            greet: crate::motion::Clip::read(doc, buf, actions.greet.as_deref())?,
            nodes,
            order,
            rotations,
            morphs,
            skins,
            draws,
            images,
            camera: Mat4::look_at_rh(
                if avatar.is_some() {
                    Vec3::Z * 6.
                } else {
                    Vec3::new(2.6, 1.15, 6.)
                },
                Vec3::ZERO,
                Vec3::Y,
            ),
            center: Vec2::ZERO,
            extent: Vec2::ONE,
        };
        if avatar.is_none() {
            scene.fit()?;
        }
        Ok(scene)
    }
    fn fit(&mut self) -> Result<()> {
        let world = self.transforms(Pose::default());
        let (mut min, mut max) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for p in &self.draws {
            for v in self.geometry(p, &world, Pose::default(), false).0 {
                if !v.is_finite() {
                    return Err("坐标超出可渲染范围".into());
                }
                min = min.min(v.truncate());
                max = max.max(v.truncate());
            }
        }
        self.center = (min + max) * 0.5;
        self.extent = (max - min).max(Vec2::splat(0.001));
        Ok(())
    }

    fn bind_human(&mut self, avatar: &crate::vrm::Avatar, doc: &gltf::Document) -> Result<String> {
        let mut active = vec![false; self.nodes.len()];
        for &i in &self.order {
            active[i] = true;
        }
        avatar.rig(
            &self.nodes.iter().map(|n| n.parent).collect::<Vec<_>>(),
            &active,
            &self.nodes.iter().map(|n| n.scale).collect::<Vec<_>>(),
        )?;
        let mut used = vec![];
        let mouth = ["aa", "oh", "ou", "ee", "ih"]
            .into_iter()
            .find(|p| avatar.expression(p).is_some());
        let blink: Vec<_> = if avatar.expression("blink").is_some() {
            vec!["blink"]
        } else {
            ["blinkLeft", "blinkRight"]
                .into_iter()
                .filter(|p| avatar.expression(p).is_some())
                .collect()
        };
        for (name, channel) in mouth
            .into_iter()
            .map(|n| (n, Channel::Mouth))
            .chain(blink.into_iter().map(|n| (n, Channel::Blink)))
        {
            let preset = avatar.expression(name).expect("selected expression");
            if preset.override_blink != crate::vrm::Override::None
                || preset.override_mouth != crate::vrm::Override::None
            {
                return Err(format!("表情 {name} 使用了未支持的覆盖规则").into());
            }
            if preset.morph_target_binds.len() > 128 {
                return Err("表情绑定过多".into());
            }
            let mut effective = false;
            for bind in &preset.morph_target_binds {
                if !(0.0..=1.0).contains(&bind.weight)
                    || !self.draws.iter().any(|p| {
                        p.owner == bind.node
                            && p.morphs.get(bind.index).is_some_and(Option::is_some)
                    })
                {
                    return Err(format!(
                        "无效 VRM 表情绑定 {name}: node {} target {}",
                        bind.node, bind.index
                    )
                    .into());
                }
                self.morphs.push(Morph {
                    node: bind.node,
                    control: channel,
                    index: bind.index,
                    weight: bind.weight,
                    binary: preset.is_binary,
                });
                effective |= bind.weight > 0.;
            }
            if !effective {
                return Err(format!("表情 {name} 的绑定权重全部为零").into());
            }
            used.push(name);
        }
        let world = self.transforms(Pose::default());
        let local_axis = |node: usize, axis: Vec3| {
            world[node].to_scale_rotation_translation().1.inverse() * axis
        };
        if mouth.is_none() {
            let jaw = avatar
                .bone("jaw")
                .ok_or("该 VRM 没有可用的元音形变或 jaw 骨骼，无法驱动口型")?;
            self.rotations.push(Rotation {
                node: jaw,
                control: Channel::Mouth,
                axis: local_axis(jaw, Vec3::X),
                radians: 0.26,
            });
            used.push("jaw");
        }
        let head = avatar.bone("head").expect("validated head");
        self.rotations.push(Rotation {
            node: head,
            control: Channel::Greet,
            axis: local_axis(head, Vec3::X),
            radians: 0.25,
        });
        for (upper, lower) in [
            ("leftUpperArm", "leftLowerArm"),
            ("rightUpperArm", "rightLowerArm"),
        ] {
            let arm = avatar.bone(upper).expect("validated arm");
            let elbow = avatar.bone(lower).expect("validated elbow");
            let direction =
                (world[elbow].w_axis.truncate() - world[arm].w_axis.truncate()).normalize_or_zero();
            let axis = direction.cross(Vec3::NEG_Y);
            if axis.length_squared() > 1e-6 {
                self.rotations.push(Rotation {
                    node: arm,
                    control: Channel::Rest,
                    axis: local_axis(arm, axis.normalize()),
                    radians: direction.dot(Vec3::NEG_Y).clamp(-1., 1.).acos() * 0.75,
                });
            }
        }
        self.copies = avatar.copies.clone();
        self.cache_static = mouth.is_some();
        for p in &mut self.draws {
            p.fixed_opaque = !p.blend
                && !self.morphs.iter().any(|m| {
                    m.node == p.owner
                        && (p.morphs.get(m.index).is_some_and(Option::is_some)
                            || p.normal_morphs.get(m.index).is_some_and(Option::is_some))
                });
        }
        self.fit()?;
        let optional: Vec<_> = doc
            .extensions_used()
            .filter(|n| {
                !matches!(
                    *n,
                    "VRMC_vrm" | "KHR_materials_unlit" | "KHR_texture_transform"
                ) && (*n != "VRMC_node_constraint" || avatar.skipped_constraints > 0)
            })
            .collect();
        Ok(format!(
            "VRM 1.0 · 人形骨架 · {} · 点头\n{}\n{}\n基础色材质；未执行的可选扩展：{}",
            used.join(" / "),
            avatar.credit(),
            avatar.terms(),
            if optional.is_empty() {
                "无".into()
            } else {
                optional.join(", ")
            }
        ))
    }

    fn transforms(&self, pose: Pose) -> Vec<Mat4> {
        let mut world: Vec<_> = self.nodes.iter().map(|n| n.matrix).collect();
        let mut local = self
            .nodes
            .iter()
            .map(|n| crate::motion::Transform {
                scale: n.scale,
                rotation: n.rotation,
                translation: n.translation,
            })
            .collect::<Vec<_>>();
        if let Some(clip) = &self.idle {
            clip.apply(&mut local, pose.time_ms, true);
        }
        if pose.greeting
            && let Some(clip) = &self.greet
        {
            clip.apply(&mut local, u64::from(pose.greeting_ms), false);
        }
        if self.idle.is_some() || (pose.greeting && self.greet.is_some()) {
            for &i in &self.order {
                let n = &local[i];
                world[i] =
                    Mat4::from_scale_rotation_translation(n.scale, n.rotation, n.translation);
            }
        }
        for r in &self.rotations {
            let value = r.control.value(pose);
            if value != 0. {
                let n = &mut local[r.node];
                n.rotation *= Quat::from_axis_angle(r.axis, r.radians * value);
                world[r.node] =
                    Mat4::from_scale_rotation_translation(n.scale, n.rotation, n.translation);
            }
        }
        for c in &self.copies {
            let rest = self.nodes[c.destination].rotation;
            let delta = self.nodes[c.source].rotation.inverse() * local[c.source].rotation;
            let dst = &mut local[c.destination];
            dst.rotation = rest.slerp(rest * delta, c.weight);
            world[c.destination] =
                Mat4::from_scale_rotation_translation(dst.scale, dst.rotation, dst.translation);
        }
        for &i in &self.order {
            if let Some(p) = self.nodes[i].parent {
                world[i] = world[p] * world[i];
            }
        }
        world
    }
    fn geometry(
        &self,
        p: &Primitive,
        world: &[Mat4],
        pose: Pose,
        shade: bool,
    ) -> (Vec<Vec3>, Option<Vec<f32>>) {
        let model = self.camera * world[p.owner];
        let joint_mats = p.skin.map(|s| {
            self.skins[s]
                .joints
                .iter()
                .zip(&self.skins[s].inverse)
                .map(|(&j, inv)| self.camera * world[j] * *inv)
                .collect::<Vec<_>>()
        });
        let mut amounts = if self.vrm {
            vec![0.; p.morphs.len()]
        } else {
            p.defaults.clone()
        };
        for m in &self.morphs {
            if m.node == p.owner && m.index < amounts.len() {
                let v = m.control.value(pose);
                let value = if m.binary {
                    u8::from(v > 0.5) as f32
                } else {
                    v
                };
                if self.vrm {
                    amounts[m.index] += m.weight * value;
                } else {
                    amounts[m.index] = value;
                }
            }
        }
        let active_normals: Vec<_> = p
            .normal_morphs
            .iter()
            .zip(&amounts)
            .filter_map(|(d, &w)| d.as_ref().filter(|_| w != 0.).map(|d| (d, w)))
            .collect();
        let active: Vec<_> = p
            .morphs
            .iter()
            .zip(amounts)
            .filter_map(|(d, w)| d.as_ref().filter(|_| w != 0.).map(|d| (d, w)))
            .collect();
        let normals = p.normals.as_ref().filter(|_| shade && !p.unlit);
        let mut light = normals.map(|_| Vec::with_capacity(p.pos.len()));
        let positions = p
            .pos
            .iter()
            .enumerate()
            .map(|(i, &rest)| {
                let mut x = rest;
                for &(delta, amount) in &active {
                    x += delta[i] * amount;
                }
                let mut linear = Mat3::from_mat4(model);
                let position = if let Some(mats) = &joint_mats {
                    linear = Mat3::ZERO;
                    let mut point = Vec3::ZERO;
                    let sum = p.weights[i].iter().sum::<f32>();
                    for (&j, &w) in p.joints[i].iter().zip(&p.weights[i]) {
                        if w > 0. {
                            let influence = w / sum;
                            let matrix = mats[usize::from(j)];
                            point += matrix.transform_point3(x) * influence;
                            if normals.is_some() {
                                linear += Mat3::from_mat4(matrix) * influence;
                            }
                        }
                    }
                    point
                } else {
                    model.transform_point3(x)
                };
                if let (Some(ns), Some(light)) = (normals, &mut light) {
                    let mut n = ns[i];
                    for &(delta, weight) in &active_normals {
                        n += delta[i] * weight;
                    }
                    let transformed = if linear.determinant().abs() > 1e-12 {
                        (linear.inverse().transpose() * n).normalize_or_zero()
                    } else {
                        Vec3::ZERO
                    };
                    light.push(if transformed.length_squared() > 0. {
                        transformed.dot(Vec3::new(-0.4, 0.65, 0.64))
                    } else {
                        f32::NAN
                    });
                }
                position
            })
            .collect();
        (positions, light)
    }
    pub fn draw(&self, frame: &mut RgbaImage, pose: Pose, transparent: bool) {
        let (w, h) = frame.dimensions();
        let world = self.transforms(pose);
        let mut depth;
        // With morph-driven audio, the opaque torso, clothing and hair have the same
        // geometry for every mouth value. Their depth must also survive composition.
        let bytes = w as usize * h as usize * 8;
        // The static cache only has keys for neutral and full greeting.
        // A partially applied head rotation must recompute its depth too.
        let cached = self.cache_static
            && pose.greeting_strength.is_none_or(|v| v == 100)
            && bytes <= 48 * 1024 * 1024;
        if cached {
            let mut cache = self.cache.lock().expect("static VRM views");
            if let Some(bg) = cache.iter().find(|bg| {
                bg.image.dimensions() == (w, h)
                    && bg.greeting == pose.greeting
                    && bg.transparent == transparent
            }) {
                frame.as_mut().copy_from_slice(bg.image.as_raw());
                depth = bg.depth.clone();
            } else {
                depth = vec![f32::NEG_INFINITY; (w * h) as usize];
                self.draw_group(frame, &mut depth, pose, &world, |p| p.fixed_opaque);
                while cache.len() >= 4
                    || cache.iter().map(|b| b.depth.len() * 8).sum::<usize>() + bytes
                        > 48 * 1024 * 1024
                {
                    cache.pop_front();
                }
                cache.push_back(Background {
                    greeting: pose.greeting,
                    transparent,
                    image: frame.clone(),
                    depth: depth.clone(),
                });
            }
        } else {
            depth = vec![f32::NEG_INFINITY; (w * h) as usize];
        }
        self.draw_group(frame, &mut depth, pose, &world, |p| {
            !cached || !p.fixed_opaque
        });
    }
    fn draw_group(
        &self,
        frame: &mut RgbaImage,
        depth: &mut [f32],
        pose: Pose,
        world: &[Mat4],
        include: impl Fn(&Primitive) -> bool,
    ) {
        let (w, h) = frame.dimensions();
        let scale = 0.83 * (w as f32 / self.extent.x).min(h as f32 / self.extent.y);
        let mut transparent = Vec::new();
        for p in self.draws.iter().filter(|p| include(p)) {
            let (mut vertices, lights) = self.geometry(p, world, pose, true);
            for v in &mut vertices {
                v.x = (v.x - self.center.x) * scale + w as f32 * 0.5;
                v.y = -(v.y - self.center.y) * scale + h as f32 * 0.5;
                v.z *= scale;
            }
            for tri in p.indices.as_chunks::<3>().0 {
                let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                let points = ids.map(|i| vertices[i]);
                let uv = ids.map(|i| p.uv.get(i).copied().unwrap_or_default());
                let diffuse = lights
                    .as_ref()
                    .map(|values| ids.map(|i| values[i]))
                    .filter(|v| v.iter().all(|n| n.is_finite()));
                if p.blend {
                    transparent.push((
                        points[0].z + points[1].z + points[2].z,
                        points,
                        uv,
                        diffuse,
                        p,
                    ));
                } else {
                    triangle(frame, depth, points, uv, diffuse, p, self.images.as_slice());
                }
            }
        }
        transparent.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, points, uv, diffuse, p) in transparent {
            triangle(frame, depth, points, uv, diffuse, p, &self.images);
        }
    }
}

fn linear(x: f32) -> u8 {
    ((if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }) * 255.0)
        .round() as u8
}

fn triangle(
    out: &mut RgbaImage,
    depth: &mut [f32],
    v: [Vec3; 3],
    uv: [[f32; 2]; 3],
    diffuse: Option<[f32; 3]>,
    p: &Primitive,
    images: &[RgbaImage],
) {
    let a = v[0];
    let u = v[1] - a;
    let t = v[2] - a;
    let normal = u.cross(t);
    if !normal.is_finite() || normal.z.abs() < 1e-5 {
        return;
    }
    let n = normal.normalize() * normal.z.signum();
    let flat = if p.unlit {
        1.
    } else {
        0.70 + 0.30 * n.dot(Vec3::new(-0.4, -0.65, 0.64)).max(0.)
    };
    let min = v[0].min(v[1]).min(v[2]);
    let max = v[0].max(v[1]).max(v[2]);
    let x0 = (min.x.floor() as u32).min(out.width());
    let x1 = (max.x.ceil() as u32).min(out.width());
    let y0 = (min.y.floor() as u32).min(out.height());
    let y1 = (max.y.ceil() as u32).min(out.height());
    let tex = p.texture.map(|(i, wrap)| (&images[i], wrap));
    let inv = 1. / normal.z;
    let stride = out.width() as usize;
    for y in y0..y1 {
        let dy = y as f32 + 0.5 - a.y;
        for x in x0..x1 {
            let dx = x as f32 + 0.5 - a.x;
            let b = (dx * t.y - dy * t.x) * inv;
            let c = (dy * u.x - dx * u.y) * inv;
            if b < 0. || c < 0. || b + c > 1. {
                continue;
            }
            let z = a.z + b * u.z + c * t.z;
            let idx = y as usize * stride + x as usize;
            if z <= depth[idx] {
                continue;
            }
            let mut color = p.color;
            if let Some((img, wrap)) = tex {
                let sample = |axis: usize, size: u32| {
                    let q = uv[0][axis] * (1. - b - c) + uv[1][axis] * b + uv[2][axis] * c;
                    let coord = match wrap[axis] {
                        gltf::texture::WrappingMode::ClampToEdge => q.clamp(0., 1.),
                        gltf::texture::WrappingMode::Repeat => q.rem_euclid(1.),
                        gltf::texture::WrappingMode::MirroredRepeat => {
                            1. - (q.rem_euclid(2.) - 1.).abs()
                        }
                    };
                    ((coord * size as f32) as u32).min(size - 1)
                };
                let value = img.get_pixel(sample(0, img.width()), sample(1, img.height()));
                for i in 0..4 {
                    color[i] = (u16::from(value[i]) * u16::from(color[i]) / 255) as u8;
                }
            }
            if color[3] < p.alpha_cutoff {
                continue;
            }
            let light = diffuse.map_or(flat, |[l0, l1, l2]| {
                0.70 + 0.30 * ((l0 * (1. - b - c) + l1 * b + l2 * c) * -normal.z.signum()).max(0.)
            });
            for channel in &mut color[..3] {
                *channel = (f32::from(*channel) * light) as u8;
            }
            if p.blend {
                let dst = out.get_pixel(x, y);
                color = over(color, dst.0);
            } else {
                depth[idx] = z;
                color[3] = 255;
            }
            out.put_pixel(x, y, Rgba(color));
        }
    }
}

pub(crate) fn over(mut src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let a = u32::from(src[3]);
    let under = u32::from(dst[3]) * (255 - a);
    let coverage = a * 255 + under;
    if coverage == 0 {
        return [0; 4];
    }
    for i in 0..3 {
        src[i] = ((u32::from(src[i]) * a * 255 + u32::from(dst[i]) * under + coverage / 2)
            / coverage) as u8;
    }
    src[3] = ((coverage + 127) / 255) as u8;
    src
}

#[test]
fn straight_alpha_preserves_translucent_hair_and_layered_coverage() {
    assert_eq!(over([210, 20, 40, 128], [0; 4]), [210, 20, 40, 128]);
    assert_eq!(over([255, 0, 0, 128], [0, 0, 255, 128]), [170, 0, 85, 192]);
    assert_eq!(over([255, 0, 0, 128], [0, 0, 255, 255]), [128, 0, 127, 255]);
    assert_eq!(over([255, 0, 0, 0], [0; 4]), [0; 4]);
}
