use super::{Checked, Result};
use eframe::egui;
use orange_avatar::authoring::{Mouth, Settings, Shape, Source};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub struct Mapping {
    pub source: Arc<Source>,
    pub settings: Settings,
}
impl Mapping {
    pub fn read(path: &Path) -> Result<Self> {
        let (src, settings) = Source::read(path)?;
        Ok(Self {
            source: Arc::new(src),
            settings,
        })
    }
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let report = &self.source.report;
        let s = &mut self.settings;
        ui.heading("GLB 角色绑定");
        ui.label(format!(
            "{} 个蒙皮 · {} 个图元 · {} 个三角形",
            report.skins, report.primitives, report.triangles
        ));
        if let Some(g) = &report.generator {
            ui.label(format!("导出器：{g}"));
        }
        if report.skipped_actions > 0 {
            ui.label(format!(
                "{} 个未命名、重名或含形变权重轨道的动作未列入动作选择",
                report.skipped_actions
            ));
        }
        ui.collapsing(
            format!("导出材质（{}）", report.materials.len()),
            |ui| {
                for name in &report.materials {
                    ui.label(name);
                }
            },
        );
        if report.skipped_ambiguous > 0 {
            ui.label(format!(
                "有 {} 个重复路径节点，请在 Blender 中重命名后再绑定这些节点",
                report.skipped_ambiguous
            ));
        }
        for (label, field) in [
            ("角色标识", &mut s.id),
            ("发布版本", &mut s.version),
            ("显示名称", &mut s.name),
            ("作者及使用授权", &mut s.attribution),
        ] {
            ui.horizontal(|ui| {
                ui.label(label);
                ui.text_edit_singleline(field);
            });
        }
        let selection = match &s.mouth {
            None => "选择张口控制".into(),
            Some(Mouth::Joint { node, .. }) => format!("关节 · {node}"),
            Some(Mouth::Shape(v)) => format!("形态 · {} / {}", v.node, v.name),
        };
        egui::ComboBox::from_label("开口")
            .selected_text(selection)
            .show_ui(ui, |ui| {
                for n in &report.nodes {
                    for shape in &n.shapes {
                        let selected = matches!(&s.mouth,Some(Mouth::Shape(v))if v==shape);
                        if ui
                            .selectable_label(
                                selected,
                                format!("形态 · {} / {}", n.path, shape.name),
                            )
                            .clicked()
                        {
                            s.mouth = Some(Mouth::Shape(shape.clone()));
                        }
                    }
                }
                for n in &report.nodes {
                    let selected = matches!(&s.mouth,Some(Mouth::Joint{node,..})if node==&n.path);
                    if ui
                        .selectable_label(
                            selected,
                            format!("{} · {}", if n.joint { "骨骼" } else { "节点" }, n.path),
                        )
                        .clicked()
                        && !selected
                    {
                        s.mouth = Some(Mouth::Joint {
                            node: n.path.clone(),
                            axis: [1., 0., 0.],
                            degrees: 28.,
                        });
                    }
                }
            });
        if let Some(Mouth::Joint { axis, degrees, .. }) = &mut s.mouth {
            ui.horizontal_wrapped(|ui| {
                ui.label("局部旋转轴");
                for (name, v) in ["X", "Y", "Z"].into_iter().zip(axis) {
                    ui.label(name);
                    ui.add(egui::DragValue::new(v).speed(0.01).range(-1.0..=1.0));
                }
                ui.label("完全张口");
                ui.add(
                    egui::DragValue::new(degrees)
                        .speed(0.5)
                        .range(-180.0..=180.0)
                        .suffix("°"),
                );
            });
        }
        let shape_name = |v: &Shape| format!("{} / {}", v.node, v.name);
        egui::ComboBox::from_label("眨眼")
            .selected_text(
                s.blink
                    .as_ref()
                    .map(&shape_name)
                    .unwrap_or_else(|| "无".into()),
            )
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut s.blink, None, "无");
                for n in &report.nodes {
                    for shape in &n.shapes {
                        ui.selectable_value(&mut s.blink, Some(shape.clone()), shape_name(shape));
                    }
                }
            });
        for (label, slot) in [("待机动作", &mut s.idle), ("问候动作", &mut s.greet)] {
            egui::ComboBox::from_label(label)
                .selected_text(slot.as_deref().unwrap_or("无"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(slot, None, "无");
                    for name in &report.actions {
                        ui.selectable_value(slot, Some(name.clone()), name);
                    }
                });
        }
    }
    pub fn prepare(&self) -> impl FnOnce() -> Result<Checked> + Send + 'static {
        let src = self.source.clone();
        let settings = self.settings.clone();
        move || Checked::from_pack(src.pack(&settings)?)
    }
}

#[derive(Default)]
pub struct Kit {
    path: Option<PathBuf>,
    saving: Option<std::sync::mpsc::Receiver<Result<PathBuf>>>,
}
impl Kit {
    pub fn show(&mut self, ui: &mut egui::Ui, status: &mut String) {
        if let Some(rx) = &self.saving {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err("制作包保存任务已结束".into()))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.saving = None;
                match result {
                    Ok(folder) => {
                        *status = format!("制作包已保存到 {}", folder.display());
                        self.path = Some(folder.join("studio-fox.blend"));
                    }
                    Err(e) => *status = e.to_string(),
                }
            }
        }
        if ui
            .add_enabled(
                self.saving.is_none(),
                egui::Button::new("保存 Blender 制作包"),
            )
            .clicked()
            && let Some(parent) = rfd::FileDialog::new()
                .set_title("选择制作包的父目录")
                .pick_folder()
        {
            let (tx, rx) = std::sync::mpsc::channel();
            self.saving = Some(rx);
            *status = "正在保存可编辑的 Blender 工程…".into();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(orange_avatar::authoring::export_kit(&parent));
                ctx.request_repaint();
            });
        }
        if let Some(path) = &self.path
            && ui.button("用 Blender 打开已保存的副本").clicked()
        {
            let exe = installed_blender().or_else(|| {
                rfd::FileDialog::new()
                    .add_filter("Blender 程序", &["exe"])
                    .set_file_name("blender.exe")
                    .pick_file()
            });
            if let Some(exe) = exe
                && let Err(e) = std::process::Command::new(exe)
                    .arg("--disable-autoexec")
                    .arg(path)
                    .spawn()
            {
                *status = format!("无法打开 Blender：{e}");
            }
        }
    }
}
fn installed_blender() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ORANGE_BLENDER_BIN")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let root = PathBuf::from(std::env::var_os("ProgramFiles")?).join("Blender Foundation");
    std::fs::read_dir(root)
        .ok()?
        .filter_map(|e| {
            let entry = e.ok()?;
            let exe = entry.path().join("blender.exe");
            let version: Vec<u32> = entry
                .file_name()
                .to_str()?
                .strip_prefix("Blender ")?
                .split('.')
                .map(str::parse)
                .collect::<std::result::Result<_, _>>()
                .ok()?;
            exe.is_file().then_some((version, exe))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, exe)| exe)
}
