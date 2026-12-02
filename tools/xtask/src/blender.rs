use image::{GrayImage, Luma, RgbaImage};
use orange_avatar::{Pack, Pose, authoring};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const DRIVER_HASH: &str = "f8e0d3fc815ef163388eb33ccaed9b3fbde68e35168c20b5df196710e3eef1c9";
fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn run(mut command: Command, log: &Path) -> Result<()> {
    let result = command.stdin(Stdio::null()).output()?;
    let mut file = fs::File::create(log)?;
    file.write_all(&result.stdout)?;
    file.write_all(&result.stderr)?;
    if !result.status.success() {
        return Err(format!("Blender 返回 {}，见 {}", result.status, log.display()).into());
    }
    Ok(())
}
struct Mask<'a> {
    image: &'a GrayImage,
    center: [f64; 2],
    width: f64,
}
impl<'a> Mask<'a> {
    fn new(image: &'a GrayImage) -> Result<Self> {
        let mut low = [image.width(), image.height()];
        let mut high = [0, 0];
        for (x, y, p) in image.enumerate_pixels() {
            if p[0] >= 128 {
                low = [low[0].min(x), low[1].min(y)];
                high = [high[0].max(x), high[1].max(y)];
            }
        }
        if high[0] <= low[0] || high[1] <= low[1] {
            return Err("参考图或角色帧缺少前景".into());
        }
        let center = [
            f64::from(high[0] + low[0]) / 2.,
            f64::from(high[1] + low[1]) / 2.,
        ];
        Ok(Self {
            image,
            center,
            width: f64::from((high[0] - low[0] + 1).max(high[1] - low[1] + 1)),
        })
    }
    fn at(&self, x: u32, y: u32) -> bool {
        let pos = |v: u32, i: usize| {
            (self.center[i] + ((f64::from(v) + 0.5) / 256. - 0.5) * self.width).round() as i64
        };
        let (x, y) = (pos(x, 0), pos(y, 1));
        x >= 0
            && y >= 0
            && self
                .image
                .get_pixel_checked(x as u32, y as u32)
                .is_some_and(|p| p[0] >= 128)
    }
}
fn silhouette(a: &GrayImage, b: &GrayImage) -> Result<f64> {
    let (a, b) = (Mask::new(a)?, Mask::new(b)?);
    let (mut intersection, mut union) = (0u32, 0u32);
    for y in 0..256 {
        for x in 0..256 {
            let (a, b) = (a.at(x, y), b.at(x, y));
            intersection += u32::from(a && b);
            union += u32::from(a || b);
        }
    }
    Ok(f64::from(intersection) / f64::from(union.max(1)))
}
fn changed(a: &RgbaImage, b: &RgbaImage) -> usize {
    a.pixels()
        .zip(b.pixels())
        .filter(|(p, q)| (0..3).map(|i| u32::from(p[i].abs_diff(q[i]))).sum::<u32>() > 40)
        .count()
}
pub fn verify(exe: &Path, driver: &Path, output: &Path, kit: Option<&Path>) -> Result<()> {
    let exe = exe.canonicalize()?;
    let driver = driver.canonicalize()?;
    if sha(&fs::read(&driver)?) != DRIVER_HASH {
        return Err("官方 export_gltf.py 摘要与验收版本不符".into());
    }
    let output = std::path::absolute(output)?;
    fs::create_dir(&output)?;
    let env = output.join("blender-environment");
    fs::create_dir(&env)?;
    let kit = match kit {
        Some(kit) => kit.canonicalize()?,
        None => authoring::export_kit(&output).map_err(|e| e.to_string())?,
    };
    let blend = kit.join("studio-fox.blend");
    let base = || {
        let mut cmd = Command::new(&exe);
        cmd.env("BLENDER_USER_RESOURCES", &env)
            .env("TMP", &env)
            .env("TEMP", &env)
            .current_dir(&output)
            .args([
                "--background",
                "--factory-startup",
                "--disable-autoexec",
                "--offline-mode",
            ])
            .arg(&blend);
        cmd
    };
    let version = Command::new(&exe).arg("--version").output()?;
    let export = output.join("reexport");
    fs::create_dir(&export)?;
    let mut command = base();
    command
        .args(["--python-exit-code", "5", "--python"])
        .arg(driver)
        .arg("--")
        .arg(&export)
        .arg("--glb");
    run(command, &output.join("export.log"))?;
    let mut render = base();
    render
        .args(["-t", "4", "-o"])
        .arg(output.join("reference-####"))
        .args(["-F", "PNG", "-f", "0"]);
    run(render, &output.join("render.log"))?;
    let file = export.join("studio-fox.glb");
    fs::copy(kit.join("character.json"), export.join("character.json"))?;
    let (source, _) = authoring::Source::read(&file).map_err(|e| e.to_string())?;
    let actor = Pack::from_directory(&export)
        .and_then(|p| p.load())
        .map_err(|e| e.to_string())?;
    let released = Pack::from_directory(&kit)
        .and_then(|p| p.load())
        .map_err(|e| e.to_string())?;
    let poses = [
        ("neutral", Pose::default()),
        (
            "speaking",
            Pose {
                mouth: 100,
                ..Default::default()
            },
        ),
        (
            "blink",
            Pose {
                blink: true,
                ..Default::default()
            },
        ),
        (
            "idle",
            Pose {
                time_ms: 1000,
                ..Default::default()
            },
        ),
        (
            "greeting",
            Pose {
                greeting: true,
                greeting_ms: 650,
                ..Default::default()
            },
        ),
    ];
    let mut metrics = vec![];
    for (w, h) in [(960, 540), (540, 960)] {
        let neutral = actor
            .render(Pose::default(), w, h)
            .map_err(|e| e.to_string())?;
        for (name, pose) in poses {
            let actual = actor.render(pose, w, h).map_err(|e| e.to_string())?;
            let shipped = released.render(pose, w, h).map_err(|e| e.to_string())?;
            let delta = changed(&neutral, &actual);
            let drift = changed(&actual, &shipped);
            if name != "neutral" && delta < 15 {
                return Err(format!("{w}×{h} 的 {name} 姿态未产生足够的可见变化").into());
            }
            if drift > (w * h / 500) as usize {
                return Err(format!("重导出的 {name} 画面偏离发行模型：{drift} 像素").into());
            }
            actual.save(output.join(format!("{name}-{w}x{h}.png")))?;
            metrics.push(json!({"pose":name,"width":w,"height":h,"changed_from_neutral_px":delta,"changed_from_release_px":drift}));
        }
        let reset = actor
            .render(Pose::default(), w, h)
            .map_err(|e| e.to_string())?;
        if reset != neutral {
            return Err("动作结束后未复原".into());
        }
    }
    let reference = image::open(output.join("reference-0000.png"))?.into_rgba8();
    let programme = image::open(output.join("neutral-960x540.png"))?.into_rgba8();
    if reference.get_pixel(0, 0)[3] != 0 {
        return Err("Blender 参考图需启用 Film Transparent，保留角色遮罩".into());
    }
    let (w, h) = programme.dimensions();
    if reference.dimensions() != (w, h) {
        return Err("制作包参考相机应输出 960×540".into());
    }
    let bg = *programme.get_pixel(0, 0);
    let blender_mask = GrayImage::from_fn(w, h, |x, y| Luma([reference.get_pixel(x, y)[3]]));
    let programme_mask = GrayImage::from_fn(w, h, |x, y| {
        Luma([if *programme.get_pixel(x, y) == bg {
            0
        } else {
            255
        }])
    });
    let iou = silhouette(&blender_mask, &programme_mask)?;
    let mut comparison = RgbaImage::from_pixel(w * 2, h, bg);
    image::imageops::overlay(&mut comparison, &reference, 0, 0);
    image::imageops::overlay(&mut comparison, &programme, i64::from(w), 0);
    comparison.save(output.join("Blender-Orange.png"))?;
    if iou < 0.90 {
        return Err(format!("Blender 与直播帧的轮廓重合度过低：{iou:.4}").into());
    }
    let report = json!({"blender":String::from_utf8_lossy(&version.stdout).lines().next(),"export_driver_sha256":DRIVER_HASH,
        "source_blend_sha256":sha(&fs::read(&blend)?),"shipped_glb_sha256":sha(&fs::read(kit.join("studio-fox.glb"))?),
        "exported_glb_sha256":sha(&fs::read(file)?),"blender_to_programme_silhouette_iou":iou,
        "idle_cycle_ms":actor.idle_cycle_ms(),"model":source.report,"frames":metrics});
    fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    println!(
        "{} · Blender 轮廓重合度 {iou:.4} · {}",
        actor.manifest.name,
        output.display()
    );
    Ok(())
}
