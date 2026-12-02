//! Original four-legged puppet in glTF units. Blender's importer turns the skin into an editable armature.
use glam::{Mat4, Quat, Vec3};
use serde_json::{Value, json};
use std::{error::Error, path::Path};

#[derive(Default)]
struct Surface {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    joints: Vec<[u16; 4]>,
    weights: Vec<[u8; 4]>,
    blink: Vec<[f32; 3]>,
    indices: Vec<u32>,
}
const MATERIALS: [(&str, [f32; 3]); 7] = [
    ("Copper coat", [0.75, 0.19, 0.036]),
    ("Warm ivory", [0.97, 0.82, 0.60]),
    ("Charcoal", [0.054, 0.032, 0.032]),
    ("Deep jade", [0.018, 0.22, 0.19]),
    ("Brass", [0.88, 0.48, 0.10]),
    ("Inner ear", [0.46, 0.14, 0.095]),
    ("Eye light", [1., 0.97, 0.87]),
];
const FUR: usize = 0;
const CREAM: usize = 1;
const DARK: usize = 2;
const JADE: usize = 3;
const GOLD: usize = 4;
const ROSE: usize = 5;
const LIGHT: usize = 6;
struct Bone {
    name: String,
    parent: Option<usize>,
    pos: Vec3,
}
struct Ring {
    at: Vec3,
    r: f32,
    joints: [u16; 4],
    weights: [u8; 4],
}
fn ring(at: Vec3, r: f32, a: usize, b: usize, mix: f32) -> Ring {
    let w = (mix * 255.).round() as u8;
    Ring {
        at,
        r,
        joints: [a as u16, b as u16, 0, 0],
        weights: [255 - w, w, 0, 0],
    }
}
#[derive(Default)]
struct Puppet {
    bones: Vec<Bone>,
    surfaces: [Surface; 7],
}
impl Puppet {
    fn bone(&mut self, name: &str, parent: Option<usize>, pos: Vec3) -> usize {
        self.bones.push(Bone {
            name: name.into(),
            parent,
            pos,
        });
        self.bones.len() - 1
    }
    fn oval(
        &mut self,
        j: usize,
        mat: usize,
        center: Vec3,
        size: Vec3,
        rotation: Quat,
        eyelid: bool,
    ) {
        let s = &mut self.surfaces[mat];
        let base = s.positions.len() as u32;
        let (rings, sides) = (12u32, 20u32);
        for row in 0..=rings {
            let lat = std::f32::consts::PI * row as f32 / rings as f32;
            for col in 0..=sides {
                let lon = std::f32::consts::TAU * col as f32 / sides as f32;
                let unit = Vec3::new(lat.sin() * lon.cos(), lat.cos(), lat.sin() * lon.sin());
                let offset = rotation * (unit * size);
                s.positions.push((center + offset).into());
                s.normals
                    .push((rotation * (unit / size).normalize()).into());
                s.joints.push([j as u16, 0, 0, 0]);
                s.weights.push([255, 0, 0, 0]);
                s.blink
                    .push([0., if eyelid { -0.94 * offset.y } else { 0. }, 0.]);
            }
        }
        for r in 0..rings {
            for c in 0..sides {
                let a = base + r * (sides + 1) + c;
                let b = a + sides + 1;
                if r != 0 {
                    s.indices.extend([a, a + 1, b]);
                }
                if r + 1 != rings {
                    s.indices.extend([a + 1, b + 1, b]);
                }
            }
        }
    }
    fn ball(&mut self, j: usize, mat: usize, p: Vec3, s: [f32; 3]) {
        self.oval(j, mat, p, s.into(), Quat::IDENTITY, false);
    }
    fn limb(&mut self, j: usize, mat: usize, a: Vec3, b: Vec3, r: f32) {
        self.oval(
            j,
            mat,
            (a + b) * 0.5,
            Vec3::new(r, (b - a).length() * 0.5 + r * 0.48, r),
            Quat::from_rotation_arc(Vec3::Y, (b - a).normalize()),
            false,
        );
    }
    fn ear(&mut self, j: usize, mat: usize, pts: [Vec3; 4]) {
        let s = &mut self.surfaces[mat];
        for [a, b, c] in [[0, 1, 2], [2, 1, 3], [0, 2, 3], [1, 0, 3]] {
            let normal = (pts[b] - pts[a]).cross(pts[c] - pts[a]).normalize();
            for p in [pts[a], pts[b], pts[c]] {
                s.indices.push(s.positions.len() as u32);
                s.positions.push(p.into());
                s.normals.push(normal.into());
                s.joints.push([j as u16, 0, 0, 0]);
                s.weights.push([255, 0, 0, 0]);
                s.blink.push([0.; 3]);
            }
        }
    }
    fn tube(&mut self, rings: &[Ring], materials: &[usize], thickness: f32) {
        assert_eq!(materials.len() + 1, rings.len());
        let sides = 20u32;
        for (i, &material) in materials.iter().enumerate() {
            let surface = &mut self.surfaces[material];
            let base = surface.positions.len() as u32;
            for idx in [i, i + 1] {
                let r = &rings[idx];
                let prev = &rings[idx.saturating_sub(1)];
                let next = &rings[(idx + 1).min(rings.len() - 1)];
                let segment = next.at - prev.at;
                let tangent = segment.normalize();
                let u = Vec3::Z.cross(tangent).normalize();
                let v = tangent.cross(u);
                let slope = (next.r - prev.r) / segment.length();
                for n in 0..sides {
                    let (sin, cos) = (std::f32::consts::TAU * n as f32 / sides as f32).sin_cos();
                    let position = r.at + (u * cos + v * sin * thickness) * r.r;
                    surface.positions.push(position.into());
                    surface.normals.push(
                        (u * cos + v * sin / thickness - tangent * slope)
                            .normalize()
                            .into(),
                    );
                    surface.joints.push(r.joints);
                    surface.weights.push(r.weights);
                    surface.blink.push([0.; 3]);
                }
            }
            for n in 0..sides {
                let a = base + n;
                let b = base + (n + 1) % sides;
                surface
                    .indices
                    .extend([a, b, a + sides, b, b + sides, a + sides]);
            }
        }
    }
}
fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}
#[derive(Default)]
struct Buffer {
    bin: Vec<u8>,
    views: Vec<Value>,
    access: Vec<Value>,
}
impl Buffer {
    fn accessor(&mut self, bytes: Vec<u8>, component: u32, kind: &str, count: usize) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let idx = self.views.len();
        self.views
            .push(json!({"buffer":0,"byteOffset":self.bin.len(),"byteLength":bytes.len()}));
        self.bin.extend(bytes);
        self.access
            .push(json!({"bufferView":idx,"componentType":component,"type":kind,"count":count}));
        self.access.len() - 1
    }
    fn vectors<const N: usize>(&mut self, data: &[[f32; N]], kind: &str) -> usize {
        self.accessor(
            data.iter()
                .flatten()
                .flat_map(|x| x.to_le_bytes())
                .collect(),
            5126,
            kind,
            data.len(),
        )
    }
    fn bounds(&mut self, index: usize, data: &[[f32; 3]]) {
        let (mut lo, mut hi) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
        for p in data {
            let p = Vec3::from(*p);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        self.access[index]["min"] = json!(lo.to_array());
        self.access[index]["max"] = json!(hi.to_array());
    }
    fn primitive(&mut self, mat: usize, s: &Surface) -> Value {
        let positions = self.vectors(&s.positions, "VEC3");
        self.bounds(positions, &s.positions);
        let normals = self.vectors(&s.normals, "VEC3");
        let delta = self.vectors(&s.blink, "VEC3");
        self.bounds(delta, &s.blink);
        let count = s.positions.len();
        let joints = self.accessor(
            s.joints
                .iter()
                .flatten()
                .flat_map(|j| j.to_le_bytes())
                .collect(),
            5123,
            "VEC4",
            count,
        );
        let weights = self.accessor(
            s.weights.iter().flatten().copied().collect(),
            5121,
            "VEC4",
            count,
        );
        self.access[weights]["normalized"] = true.into();
        let idx = self.accessor(
            s.indices.iter().flat_map(|x| x.to_le_bytes()).collect(),
            5125,
            "SCALAR",
            s.indices.len(),
        );
        json!({"attributes":{"POSITION":positions,"NORMAL":normals,"JOINTS_0":joints,"WEIGHTS_0":weights},"indices":idx,"targets":[{"POSITION":delta}],"material":mat})
    }
    fn clip(&mut self, name: &str, times: &[f32], tracks: &[(usize, Vec3, &[f32])]) -> Value {
        let input = self.accessor(
            times.iter().flat_map(|t| t.to_le_bytes()).collect(),
            5126,
            "SCALAR",
            times.len(),
        );
        self.access[input]["min"] = json!([times[0]]);
        self.access[input]["max"] = json!([times.last()]);
        let mut samplers = vec![];
        let mut channels = vec![];
        for (joint, axis, degrees) in tracks {
            assert_eq!(degrees.len(), times.len());
            let keys: Vec<_> = degrees
                .iter()
                .map(|a| Quat::from_axis_angle(axis.normalize(), a.to_radians()).to_array())
                .collect();
            let output = self.vectors(&keys, "VEC4");
            channels.push(
                json!({"sampler":samplers.len(),"target":{"node":joint+1,"path":"rotation"}}),
            );
            samplers.push(json!({"input":input,"output":output,"interpolation":"LINEAR"}));
        }
        json!({"name":name,"channels":channels,"samplers":samplers})
    }
}
pub fn generate(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut p = Puppet::default();
    let hips = p.bone("Hips", None, v(-0.49, 0.93, 0.));
    let spine = p.bone("Spine", Some(hips), v(-0.17, 0.97, 0.));
    let chest = p.bone("Chest", Some(spine), v(0.37, 1., 0.));
    let neck = p.bone("Neck", Some(chest), v(0.52, 1.21, 0.));
    let skull = v(0.67, 1.46, 0.025);
    let head = p.bone("Head", Some(neck), skull);
    let f = v(0.82, 0., 0.57).normalize();
    let side = v(-f.z, 0., f.x);
    let face = |x: f32, y: f32, z: f32| skull + f * x + Vec3::Y * y + side * z;
    let yaw = Quat::from_rotation_y(-f.z.atan2(f.x));
    let jaw = p.bone("Jaw", Some(head), face(0.11, -0.11, 0.));
    p.ball(hips, FUR, v(-0.46, 0.91, 0.), [0.49, 0.36, 0.305]);
    p.ball(spine, FUR, v(-0.05, 0.96, 0.), [0.72, 0.335, 0.29]);
    p.ball(chest, FUR, v(0.38, 1.02, 0.), [0.36, 0.36, 0.295]);
    p.limb(neck, CREAM, v(0.47, 1.04, 0.), face(0., -0.09, 0.), 0.235);
    p.oval(head, FUR, skull, v(0.355, 0.305, 0.34), yaw, false);
    for sign in [-1., 1.] {
        p.oval(
            head,
            CREAM,
            face(0.12, -0.07, sign * 0.229),
            v(0.19, 0.137, 0.127),
            yaw,
            false,
        );
        let tips = |a, b, c| face(a, b, c * sign);
        p.ear(
            head,
            DARK,
            [
                tips(-0.17, 0.15, 0.095),
                tips(0.07, 0.16, 0.3),
                tips(-0.14, 0.50, 0.29),
                tips(-0.26, 0.13, 0.28),
            ],
        );
        p.ear(
            head,
            FUR,
            [
                tips(-0.14, 0.14, 0.08),
                tips(0.10, 0.15, 0.305),
                tips(-0.11, 0.43, 0.28),
                tips(-0.24, 0.14, 0.29),
            ],
        );
        p.ear(
            head,
            ROSE,
            [
                tips(-0.098, 0.22, 0.14),
                tips(0.039, 0.23, 0.269),
                tips(-0.095, 0.385, 0.265),
                tips(-0.14, 0.19, 0.25),
            ],
        );
        p.oval(
            head,
            DARK,
            face(0.218, 0.055, sign * 0.245),
            v(0.054, 0.076, 0.043),
            yaw,
            true,
        );
        p.oval(
            head,
            LIGHT,
            face(0.24, 0.079, sign * 0.273),
            v(0.019, 0.022, 0.016),
            yaw,
            true,
        );
    }
    p.oval(
        head,
        CREAM,
        face(0.31, -0.067, 0.),
        v(0.23, 0.091, 0.14),
        yaw,
        false,
    );
    p.oval(
        head,
        DARK,
        face(0.50, -0.033, 0.),
        v(0.072, 0.055, 0.085),
        yaw,
        false,
    );
    p.oval(
        jaw,
        DARK,
        face(0.325, -0.133, 0.),
        v(0.177, 0.038, 0.129),
        yaw,
        false,
    );
    p.oval(
        jaw,
        CREAM,
        face(0.307, -0.159, 0.),
        v(0.176, 0.048, 0.121),
        yaw,
        false,
    );
    p.oval(
        neck,
        JADE,
        v(0.48, 1.22, 0.),
        v(0.261, 0.085, 0.244),
        Quat::from_rotation_z(-0.31),
        false,
    );
    p.ball(neck, GOLD, v(0.54, 1.19, 0.23), [0.047, 0.049, 0.019]);
    let mut front = 0;
    for (label, x, z, parent) in [
        ("Fore.L", 0.39, 0.19, chest),
        ("Fore.R", 0.39, -0.19, chest),
        ("Hind.L", -0.53, 0.19, hips),
        ("Hind.R", -0.53, -0.19, hips),
    ] {
        let back = x < 0.;
        let top = v(x, 0.90, z);
        let knee = v(x + if back { 0.13 } else { -0.07 }, 0.51, z);
        let ankle = v(x + if back { -0.12 } else { -0.036 }, 0.14, z);
        let upper = p.bone(label, Some(parent), top);
        let lower = p.bone(&format!("{label}.Shin"), Some(upper), knee);
        let paw = p.bone(&format!("{label}.Paw"), Some(lower), ankle);
        if label == "Fore.L" {
            front = upper;
        }
        p.tube(
            &[
                ring(
                    top + v(0., 0.12, 0.),
                    if back { 0.14 } else { 0.09 },
                    upper,
                    lower,
                    0.,
                ),
                ring(
                    top.lerp(knee, 0.36),
                    if back { 0.17 } else { 0.11 },
                    upper,
                    lower,
                    0.,
                ),
                ring(knee, if back { 0.11 } else { 0.083 }, upper, lower, 0.5),
                ring(knee.lerp(ankle, 0.45), 0.072, upper, lower, 1.),
                ring(ankle, 0.063, lower, paw, 0.35),
            ],
            &[FUR, FUR, FUR, DARK],
            0.92,
        );
        p.ball(
            paw,
            DARK,
            ankle + v(0.053, -0.055, 0.),
            [0.146, 0.091, 0.085],
        );
    }
    let base = v(-0.78, 0.99, 0.);
    let mid = v(-1.05, 0.78, 0.05);
    let tip = v(-1.39, 0.79, 0.12);
    let end = v(-1.69, 1.09, 0.19);
    let tail = p.bone("Tail", Some(hips), base);
    let tail2 = p.bone("Tail.Mid", Some(tail), mid);
    let tail3 = p.bone("Tail.Tip", Some(tail2), tip);
    p.tube(
        &[
            ring(base + v(0.12, 0., 0.), 0.08, hips, tail, 0.45),
            ring(base, 0.105, hips, tail, 0.85),
            ring(base.lerp(mid, 0.55), 0.151, tail, tail2, 0.10),
            ring(mid, 0.196, tail, tail2, 0.5),
            ring(
                mid.lerp(tip, 0.55) - v(0., 0.032, 0.),
                0.222,
                tail2,
                tail3,
                0.1,
            ),
            ring(tip, 0.198, tail2, tail3, 0.55),
            ring(tip.lerp(end, 0.55), 0.128, tail2, tail3, 0.94),
            ring(end, 0.019, tail3, tail3, 0.),
            ring(end + v(-0.035, 0.055, 0.01), 0.002, tail3, tail3, 0.),
        ],
        &[FUR, FUR, FUR, FUR, FUR, CREAM, CREAM, CREAM],
        0.87,
    );
    let mut data = Buffer::default();
    let primitives: Vec<_> = p
        .surfaces
        .iter()
        .enumerate()
        .map(|(i, s)| data.primitive(i, s))
        .collect();
    let idle = data.clip(
        "StudioIdle",
        &[0., 1., 2., 3., 4.],
        &[
            (chest, Vec3::Z, &[0., 2., 0., -1., 0.]),
            (tail2, Vec3::Y, &[0., 4., 0., -4., 0.]),
        ],
    );
    let greet = data.clip(
        "Hello",
        &[0., 0.32, 0.65, 0.98, 1.3],
        &[
            (front, Vec3::Z, &[0., 24., 34., 18., 0.]),
            (neck, Vec3::Z, &[0., -7., -10., -4., 0.]),
            (tail, Vec3::Y, &[0., -19., 21., -16., 0.]),
        ],
    );
    let mesh_node = p.bones.len() + 1;
    let mut nodes = vec![json!({"name":"StudioFox","children":[1,mesh_node]})];
    for (i, b) in p.bones.iter().enumerate() {
        let t = b.pos - b.parent.map_or(Vec3::ZERO, |j| p.bones[j].pos);
        let mut node = json!({"name":b.name,"translation":t.to_array()});
        let children: Vec<_> = p
            .bones
            .iter()
            .enumerate()
            .filter(|(_, v)| v.parent == Some(i))
            .map(|(j, _)| j + 1)
            .collect();
        if !children.is_empty() {
            node["children"] = children.into();
        }
        nodes.push(node);
    }
    nodes.push(json!({"name":"FoxSkin","mesh":0,"skin":0}));
    // Production helpers are separate scene roots; the Blender glTF export omits cameras and lights.
    let mut roots = vec![0usize];
    let focus = v(-0.18, 0.95, 0.);
    let eye = focus + v(2.6, 1.15, 6.);
    let orientation = |eye: Vec3| {
        Mat4::look_at_rh(eye, focus, Vec3::Y)
            .inverse()
            .to_scale_rotation_translation()
            .1
            .to_array()
    };
    roots.push(nodes.len());
    nodes.push(json!({"name":"StudioCamera","camera":0,"translation":eye.to_array(),"rotation":orientation(eye)}));
    let mut lights = vec![];
    for (name, at, color, brightness) in [
        ("Key", v(3., 5., 4.), [1., 0.92, 0.82], 1550.),
        ("Fill", v(-3., 2., 3.), [0.78, 0.88, 1.], 620.),
        ("Rim", v(-2., 3., -4.), [1., 0.74, 0.47], 920.),
    ] {
        roots.push(nodes.len());
        nodes.push(json!({"name":name,"translation":at.to_array(),"rotation":orientation(at),"extensions":{"KHR_lights_punctual":{"light":lights.len()}}}));
        lights.push(json!({"name":name,"type":"directional","color":color,"intensity":brightness}));
    }
    let inverses: Vec<_> = p
        .bones
        .iter()
        .map(|b| Mat4::from_translation(-b.pos).to_cols_array())
        .collect();
    let ibm = data.vectors(&inverses, "MAT4");
    let materials:Vec<_>=MATERIALS.iter().map(|(name,c)|json!({"name":name,"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[c[0],c[1],c[2],1.],"metallicFactor":0.,"roughnessFactor":0.85}})).collect();
    let doc = json!({"asset":{"version":"2.0","generator":"Orange Streaming Rust authoring tools","copyright":"Orange Streaming original sample"},
        "scene":0,"scenes":[{"nodes":roots}],"nodes":nodes,"meshes":[{"name":"FoxSkin","primitives":primitives,"weights":[0.],"extras":{"targetNames":["Blink"]}}],
        "cameras":[{"name":"StudioCamera","type":"orthographic","orthographic":{"xmag":2.12,"ymag":1.1925,"znear":0.01,"zfar":100.}}],
        "extensionsUsed":["KHR_lights_punctual"],"extensions":{"KHR_lights_punctual":{"lights":lights}},
        "skins":[{"name":"StudioRig","joints":(1..mesh_node).collect::<Vec<_>>(),"skeleton":1,"inverseBindMatrices":ibm}],"animations":[idle,greet],
        "materials":materials,"bufferViews":data.views,"accessors":data.access,"buffers":[{"byteLength":data.bin.len()}]});
    crate::glb::write(path, &doc, data.bin)?;
    Ok(())
}
