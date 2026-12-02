use crate::{Pose, Result, decode_image};
use glam::{Mat4, Quat, Vec2, Vec3};
use image::{Rgba, RgbaImage};
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Channel {
    Mouth,
    Blink,
    Greet,
}
impl Channel {
    fn value(self, pose: Pose) -> f32 {
        match self {
            Self::Mouth => f32::from(pose.mouth.min(100)) / 100.,
            Self::Blink => u8::from(pose.blink).into(),
            Self::Greet => u8::from(pose.greeting).into(),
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
}

pub(crate) struct Scene {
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
    paths[i] = Some(path.clone());
    nodes[i].parent = parent;
    order.push(i);
    for child in node.children() {
        visit(child, Some(i), &path, paths, nodes, order, depth + 1)?;
    }
    Ok(())
}

impl Scene {
    pub fn read(
        bytes: &[u8],
        bindings: &[Binding],
        actions: &crate::motion::Actions,
    ) -> Result<Self> {
        let asset = gltf::Gltf::from_slice(bytes)?;
        let buf = asset.blob.as_deref().ok_or("需要带内嵌数据的 GLB 文件")?;
        let doc = &asset.document;
        if doc.extensions_required().next().is_some() {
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
        for img in doc.images() {
            let gltf::image::Source::View { view, .. } = img.source() else {
                return Err("纹理必须嵌入 GLB".into());
            };
            images.push(decode_image(
                &buf[view.offset()..view.offset() + view.length()],
                &mut pixels,
            )?);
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
                let mut morphs = vec![];
                for (delta, _, _) in reader.read_morph_targets() {
                    morph_budget += pos.len();
                    if morph_budget > 2_000_000 {
                        return Err("形态键顶点超出预算".into());
                    }
                    let d = delta.map(|v| v.map(Vec3::from).collect::<Vec<_>>());
                    if d.as_ref()
                        .is_some_and(|v| v.len() != pos.len() || v.iter().any(|p| !p.is_finite()))
                    {
                        return Err("形态键顶点无效".into());
                    }
                    morphs.push(d);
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
                if mat.alpha_mode() == gltf::material::AlphaMode::Blend {
                    return Err("请将半透明材质烘焙为不透明或 Alpha Mask".into());
                }
                let pbr = mat.pbr_metallic_roughness();
                let color = pbr.base_color_factor();
                let color = [
                    linear(color[0]),
                    linear(color[1]),
                    linear(color[2]),
                    (color[3] * 255.) as u8,
                ];
                let (texture, uv) = if let Some(t) = pbr.base_color_texture() {
                    let uv: Vec<_> = reader
                        .read_tex_coords(t.tex_coord())
                        .ok_or("纹理缺少映射坐标")?
                        .into_f32()
                        .collect();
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
                });
            }
        }
        if draws.is_empty() {
            return Err("选定场景没有可见三角形".into());
        }
        if bindings.len() > 128 || !bindings.iter().any(|b| b.control == Channel::Mouth) {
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
                        node: i,
                        control: b.control,
                        index,
                    });
                }
                _ => return Err(format!("无效的关节或形态键绑定：{}", b.node).into()),
            }
        }
        let mut scene = Self {
            idle: crate::motion::Clip::read(doc, buf, actions.idle.as_deref())?,
            greet: crate::motion::Clip::read(doc, buf, actions.greet.as_deref())?,
            nodes,
            order,
            rotations,
            morphs,
            skins,
            draws,
            images,
            camera: Mat4::look_at_rh(Vec3::new(2.6, 1.15, 6.), Vec3::ZERO, Vec3::Y),
            center: Vec2::ZERO,
            extent: Vec2::ONE,
        };
        let world = scene.transforms(Pose::default());
        let (mut min, mut max) = (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY));
        for p in &scene.draws {
            for v in scene.view_positions(p, &world, Pose::default()) {
                if !v.is_finite() {
                    return Err("坐标超出可渲染范围".into());
                }
                min = min.min(v.truncate());
                max = max.max(v.truncate());
            }
        }
        scene.center = (min + max) * 0.5;
        scene.extent = (max - min).max(Vec2::splat(0.001));
        Ok(scene)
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
        for &i in &self.order {
            if let Some(p) = self.nodes[i].parent {
                world[i] = world[p] * world[i];
            }
        }
        world
    }
    fn view_positions(&self, p: &Primitive, world: &[Mat4], pose: Pose) -> Vec<Vec3> {
        let model = self.camera * world[p.owner];
        let joint_mats = p.skin.map(|s| {
            self.skins[s]
                .joints
                .iter()
                .zip(&self.skins[s].inverse)
                .map(|(&j, inv)| self.camera * world[j] * *inv)
                .collect::<Vec<_>>()
        });
        let mut amounts = p.defaults.clone();
        for m in &self.morphs {
            if m.node == p.owner && m.index < amounts.len() {
                amounts[m.index] = m.control.value(pose);
            }
        }
        p.pos
            .iter()
            .enumerate()
            .map(|(i, &rest)| {
                let mut x = rest;
                for (delta, &amount) in p.morphs.iter().zip(&amounts) {
                    if amount != 0.
                        && let Some(d) = delta
                    {
                        x += d[i] * amount;
                    }
                }
                if let Some(mats) = &joint_mats {
                    let mut point = Vec3::ZERO;
                    let sum = p.weights[i].iter().sum::<f32>();
                    for (&j, &w) in p.joints[i].iter().zip(&p.weights[i]) {
                        if w > 0. {
                            point += mats[usize::from(j)].transform_point3(x) * (w / sum);
                        }
                    }
                    point
                } else {
                    model.transform_point3(x)
                }
            })
            .collect()
    }
    pub fn draw(&self, frame: &mut RgbaImage, pose: Pose) {
        let (w, h) = frame.dimensions();
        let scale = 0.83 * (w as f32 / self.extent.x).min(h as f32 / self.extent.y);
        let mut depth = vec![f32::NEG_INFINITY; (w * h) as usize];
        let world = self.transforms(pose);
        for p in &self.draws {
            let mut vertices = self.view_positions(p, &world, pose);
            for v in &mut vertices {
                v.x = (v.x - self.center.x) * scale + w as f32 * 0.5;
                v.y = -(v.y - self.center.y) * scale + h as f32 * 0.5;
                v.z *= scale;
            }
            for tri in p.indices.as_chunks::<3>().0 {
                let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
                let points = ids.map(|i| vertices[i]);
                let uv = ids.map(|i| p.uv.get(i).copied().unwrap_or_default());
                triangle(frame, &mut depth, points, uv, p, self.images.as_slice());
            }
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
    let light = 0.70 + 0.30 * n.dot(Vec3::new(-0.4, -0.65, 0.64)).max(0.);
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
            for channel in &mut color[..3] {
                *channel = (f32::from(*channel) * light) as u8;
            }
            color[3] = 255;
            out.put_pixel(x, y, Rgba(color));
            depth[idx] = z;
        }
    }
}
