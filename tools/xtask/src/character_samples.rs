//! Source artwork for the two redistributable Orange Streaming sample characters.
use serde_json::{Value, json};
use std::error::Error;
use std::fs;
use std::path::Path;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const AUTHOR: &str = "Orange Streaming · 项目原创示例，允许随项目修改、分发和用于播出";

fn fill(pix: &mut Pixmap, path: tiny_skia::Path, rgb: [u8; 3]) {
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255));
    pix.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

fn oval(pix: &mut Pixmap, x: f32, y: f32, rx: f32, ry: f32, c: [u8; 3]) {
    fill(
        pix,
        PathBuilder::from_oval(Rect::from_xywh(x - rx, y - ry, 2.0 * rx, 2.0 * ry).unwrap())
            .unwrap(),
        c,
    );
}

fn shape(pix: &mut Pixmap, start: [f32; 2], curves: &[[f32; 6]], c: [u8; 3]) {
    let mut p = PathBuilder::new();
    p.move_to(start[0], start[1]);
    for &[a, b, c1, d, e, f] in curves {
        p.cubic_to(a, b, c1, d, e, f);
    }
    p.close();
    fill(pix, p.finish().unwrap(), c);
}

fn duck(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let blank = || Pixmap::new(512, 512).unwrap();
    let mut body = blank();
    let gold = [246, 181, 62];
    let cream = [255, 215, 119];
    let orange = [210, 102, 39];
    let dark = [58, 43, 37];
    oval(&mut body, 260., 451., 117., 12., [176, 193, 169]);
    oval(&mut body, 215., 438., 34., 10., orange);
    oval(&mut body, 291., 439., 34., 10., orange);
    shape(
        &mut body,
        [133., 342.],
        &[
            [109., 346., 93., 330., 81., 312.],
            [81., 358., 110., 383., 143., 380.],
        ],
        gold,
    );
    oval(&mut body, 246., 349., 117., 88., gold);
    oval(&mut body, 269., 353., 82., 77., cream);
    oval(&mut body, 285., 232., 87., 95., cream);
    shape(
        &mut body,
        [238., 155.],
        &[
            [233., 129., 245., 108., 259., 98.],
            [251., 122., 261., 135., 270., 139.],
            [272., 118., 286., 105., 298., 100.],
            [289., 123., 295., 139., 304., 146.],
        ],
        cream,
    );
    shape(
        &mut body,
        [195., 289.],
        &[
            [230., 313., 296., 328., 320., 303.],
            [324., 311., 325., 321., 319., 328.],
            [276., 353., 220., 332., 193., 311.],
        ],
        [29, 119, 109],
    );
    shape(
        &mut body,
        [238., 330.],
        &[
            [247., 333., 263., 337., 267., 337.],
            [259., 358., 247., 372., 229., 375.],
            [228., 360., 236., 345., 238., 330.],
        ],
        [23, 100, 96],
    );
    oval(&mut body, 323., 255., 14., 8., [249, 167, 105]);
    body.save_png(dir.join("body.png"))?;
    let mut wing = blank();
    shape(
        &mut wing,
        [157., 332.],
        &[
            [166., 309., 197., 310., 227., 333.],
            [234., 347., 206., 373., 178., 372.],
            [167., 368., 156., 350., 157., 332.],
        ],
        [234, 158, 49],
    );
    wing.save_png(dir.join("wing.png"))?;
    let mut raised = blank();
    shape(
        &mut raised,
        [195., 350.],
        &[
            [172., 351., 115., 310., 103., 268.],
            [117., 267., 135., 281., 145., 293.],
            [139., 276., 145., 271., 151., 279.],
            [175., 301., 201., 319., 195., 350.],
        ],
        [234, 158, 49],
    );
    raised.save_png(dir.join("greet.png"))?;
    let mut eyes = blank();
    oval(&mut eyes, 321., 218., 9., 12., dark);
    oval(&mut eyes, 324., 214., 3., 3., [255, 249, 218]);
    eyes.save_png(dir.join("eyes.png"))?;
    let mut blink = blank();
    oval(&mut blink, 321., 220., 10., 2.8, dark);
    blink.save_png(dir.join("blink.png"))?;
    for (file, gap) in [("closed.png", 0.), ("half.png", 7.), ("open.png", 17.)] {
        let mut mouth = blank();
        oval(
            &mut mouth,
            365.,
            246. + gap * 0.5,
            24.,
            6. + gap * 0.5,
            dark,
        );
        oval(&mut mouth, 367., 251. + gap, 23., 6., orange);
        oval(&mut mouth, 367., 241., 29., 8., [246, 142, 56]);
        mouth.save_png(dir.join(file))?;
    }
    let layers = json!([
        {"file":"body.png"},{"file":"wing.png","greeting":false},{"file":"greet.png","greeting":true},
        {"file":"eyes.png","blink":false},{"file":"blink.png","blink":true},
        {"file":"closed.png","mouth_range":[0,12]},{"file":"half.png","mouth_range":[13,49]},
        {"file":"open.png","mouth_range":[50,100]}
    ]);
    write_manifest(
        dir,
        json!({"schema_version":1,"id":"orange-duck","version":"1","name":"小橘 · 卡通鸭","attribution":AUTHOR,"renderer":{"kind":"layers","layers":layers}}),
    )
}

fn write_manifest(dir: &Path, manifest: Value) -> Result<()> {
    fs::write(
        dir.join("character.json"),
        serde_json::to_string_pretty(&manifest)? + "\n",
    )?;
    Ok(())
}

struct Geometry {
    pos: Vec<[f32; 3]>,
    indices: Vec<u16>,
}
fn ball() -> Geometry {
    let (mut pos, mut indices) = (Vec::new(), Vec::new());
    let (rings, slices) = (14, 24);
    for r in 0..=rings {
        let a = std::f32::consts::PI * r as f32 / rings as f32;
        for s in 0..=slices {
            let b = std::f32::consts::TAU * s as f32 / slices as f32;
            pos.push([a.sin() * b.cos(), a.cos(), a.sin() * b.sin()]);
        }
    }
    for r in 0..rings {
        for s in 0..slices {
            let a = r * (slices + 1) + s;
            let b = a + slices + 1;
            indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    Geometry { pos, indices }
}
fn ear() -> Geometry {
    // A triangular ear with depth, including its rear surface.
    Geometry {
        pos: vec![
            [-1., -1., 0.],
            [1., -1., 0.],
            [0., 1., 0.2],
            [0., -0.6, -0.8],
        ],
        indices: vec![0, 1, 2, 1, 0, 3, 2, 1, 3, 0, 2, 3],
    }
}

struct Glb {
    bin: Vec<u8>,
    views: Vec<Value>,
    access: Vec<Value>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
}
impl Glb {
    fn view(&mut self, data: Vec<u8>, target: u32) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.views.push(
            json!({"buffer":0,"byteOffset":self.bin.len(),"byteLength":data.len(),"target":target}),
        );
        self.bin.extend(data);
        self.views.len() - 1
    }
    fn geometry(&mut self, g: &Geometry) -> (usize, usize) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in &g.pos {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        let v = self.view(
            g.pos
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect(),
            34962,
        );
        let i = self.view(
            g.indices.iter().flat_map(|v| v.to_le_bytes()).collect(),
            34963,
        );
        let first = self.access.len();
        self.access.push(json!({"bufferView":v,"componentType":5126,"count":g.pos.len(),"type":"VEC3","min":lo,"max":hi}));
        self.access.push(
            json!({"bufferView":i,"componentType":5123,"count":g.indices.len(),"type":"SCALAR"}),
        );
        (first, first + 1)
    }
    fn mesh(&mut self, geom: (usize, usize), mat: usize) -> usize {
        self.meshes.push(json!({"primitives":[{"attributes":{"POSITION":geom.0},"indices":geom.1,"material":mat}]}));
        self.meshes.len() - 1
    }
    fn node(&mut self, name: &str, mesh: usize, t: [f32; 3], s: [f32; 3]) -> usize {
        self.nodes
            .push(json!({"name":name,"mesh":mesh,"translation":t,"scale":s}));
        self.nodes.len() - 1
    }
}

fn fox(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    let mut g = Glb {
        bin: vec![],
        views: vec![],
        access: vec![],
        meshes: vec![],
        nodes: vec![json!({"name":"Fox"})],
    };
    let sphere = g.geometry(&ball());
    let triangle = g.geometry(&ear());
    let fur = g.mesh(sphere, 0);
    let white = g.mesh(sphere, 1);
    let dark = g.mesh(sphere, 2);
    let scarf = g.mesh(sphere, 3);
    let outer = g.mesh(triangle, 0);
    let inner = g.mesh(triangle, 2);
    g.node("Body", fur, [0., 0.64, 0.], [0.54, 0.63, 0.60]);
    g.node("Chest", white, [0., 0.70, 0.40], [0.37, 0.40, 0.26]);
    g.node("Head", fur, [0., 1.50, 0.12], [0.71, 0.56, 0.53]);
    g.node("LeftEar", outer, [-0.43, 1.99, 0.09], [0.27, 0.42, 0.27]);
    g.node("RightEar", outer, [0.43, 1.99, 0.09], [0.27, 0.42, 0.27]);
    for (i, x) in [-0.43, 0.43].into_iter().enumerate() {
        g.node(
            &format!("EarPatch{i}"),
            inner,
            [x, 2.01, 0.16],
            [0.17, 0.27, 0.14],
        );
        g.node(
            &format!("Eye{i}"),
            dark,
            [x * 0.70, 1.60, 0.586],
            [0.059, 0.080, 0.046],
        );
        g.node(
            &format!("EyeLight{i}"),
            white,
            [x * 0.70 - 0.009, 1.621, 0.622],
            [0.018, 0.020, 0.016],
        );
        g.node(
            &format!("Foot{i}"),
            dark,
            [x * 0.65, 0.14, 0.32],
            [0.17, 0.13, 0.23],
        );
    }
    g.node("Scarf", scarf, [0., 1.05, 0.13], [0.49, 0.14, 0.43]);
    g.node("Muzzle", white, [0., 1.40, 0.60], [0.31, 0.15, 0.27]);
    g.node("Nose", dark, [0., 1.47, 0.83], [0.105, 0.07, 0.07]);
    let jaw = g.nodes.len();
    g.nodes
        .push(json!({"name":"LowerJaw","translation":[0.0,1.34,0.38]}));
    let chin = g.node("Chin", white, [0., -0.065, 0.21], [0.25, 0.08, 0.24]);
    let lips = g.node("Mouth", dark, [0., -0.016, 0.24], [0.24, 0.037, 0.23]);
    g.nodes[jaw]["children"] = json!([chin, lips]);
    let tail = g.nodes.len();
    g.nodes.push(json!({"name":"Tail","translation":[-0.32,0.28,-0.25],"rotation":[0.0,0.0,0.38268343,0.9238795]}));
    let plume = g.node("Plume", fur, [-0.14, 0.49, 0.], [0.28, 0.56, 0.29]);
    let tip = g.node("TailTip", white, [-0.14, 0.89, 0.], [0.22, 0.25, 0.23]);
    g.nodes[tail]["children"] = json!([plume, tip]);
    g.nodes[0]["children"] = json!(
        (1..g.nodes.len())
            .filter(|i| ![chin, lips, plume, tip].contains(i))
            .collect::<Vec<_>>()
    );
    let materials:Vec<_>=[[0.84,0.23,0.049,1.0],[1.0,0.81,0.57,1.0],[0.043,0.032,0.033,1.0],[0.025,0.24,0.22,1.0]].into_iter().map(|color|json!({"doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":color,"metallicFactor":0,"roughnessFactor":1}})).collect();
    let doc = json!({"asset":{"version":"2.0","generator":"Orange Streaming Rust asset tools","copyright":AUTHOR},"scene":0,"scenes":[{"nodes":[0]}],
        "nodes":g.nodes,"meshes":g.meshes,"materials":materials,"accessors":g.access,"bufferViews":g.views,"buffers":[{"byteLength":g.bin.len()}]});
    let mut header = serde_json::to_vec(&doc)?;
    while !header.len().is_multiple_of(4) {
        header.push(b' ');
    }
    while !g.bin.len().is_multiple_of(4) {
        g.bin.push(0);
    }
    let mut glb = b"glTF".to_vec();
    glb.extend(2u32.to_le_bytes());
    glb.extend(((28 + header.len() + g.bin.len()) as u32).to_le_bytes());
    glb.extend((header.len() as u32).to_le_bytes());
    glb.extend(b"JSON");
    glb.extend(header);
    glb.extend((g.bin.len() as u32).to_le_bytes());
    glb.extend(b"BIN\0");
    glb.extend(g.bin);
    fs::write(dir.join("fox.glb"), glb)?;
    write_manifest(
        dir,
        json!({"schema_version":1,"id":"copper-fox","version":"1","name":"赤栗 · 3D 狐狸","attribution":AUTHOR,
        "renderer":{"kind":"gltf3d","file":"fox.glb","bindings":[
            {"control":"mouth","node":"Fox/LowerJaw","axis":[1,0,0],"degrees":32},
            {"control":"greet","node":"Fox/Tail","axis":[0,0,1],"degrees":25}
        ]}}),
    )
}

pub fn generate(root: &Path) -> Result<()> {
    duck(&root.join("orange-duck"))?;
    fox(&root.join("copper-fox"))
}
