//! The worker owns the prepared selection. A reopened desk reads the same
//! choice, and the confirm button is scoped to the exact rundown revision.
use eframe::egui;
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Target {
    revision: u64,
    index: usize,
    pub play: bool,
}

impl Target {
    pub fn command(self, expected: u64) -> Value {
        json!({"command":"script_return","expected":expected,
            "revision":self.revision,"index":self.index,"play":self.play})
    }
}

pub(crate) fn controls(ui: &mut egui::Ui, sheet: &Value) -> Option<Target> {
    let plan = &sheet["handback"];
    if sheet["state"] != "human" || plan["version"] != 1 {
        return None;
    }
    let revision = sheet["revision"].as_u64()?;
    let segments = sheet["segments"].as_array()?;
    if segments.is_empty() {
        return None;
    }
    let selected = plan["index"].as_u64().and_then(|n| usize::try_from(n).ok());
    let state = plan["state"].as_str()?;
    let mut result = None;
    ui.collapsing("选择交还段落", |ui| {
        ui.weak("预备只合成语音，仍由真人主持。普通交还会保留原来的进度和暂停状态。");
        egui::ScrollArea::vertical()
            .max_height(138.)
            .show(ui, |ui| {
                for (index, segment) in segments.iter().enumerate() {
                    let title = segment["title"].as_str().unwrap_or_default();
                    let label = format!("预备第 {} 段 · {title}", index + 1);
                    if ui
                        .add_enabled(
                            selected != Some(index) || state == "failed",
                            egui::Button::new(label),
                        )
                        .clicked()
                    {
                        result = Some(Target {
                            revision,
                            index,
                            play: false,
                        });
                    }
                }
            });
    });
    if let Some(index) = selected
        && let Some(segment) = segments.get(index)
    {
        let title = segment["title"].as_str().unwrap_or_default();
        ui.strong(format!("交还目标 · 第 {} 段 · {title}", index + 1));
        match state {
            "ready" => {
                ui.weak("确认后解除暂停，从所选段落开头播报。麦克风设置不变。");
                if ui
                    .push_id(("return-confirm", revision, index), |ui| {
                        ui.button("交还并从本段开头播出").clicked()
                    })
                    .inner
                {
                    result = Some(Target {
                        revision,
                        index,
                        play: true,
                    });
                }
            }
            "failed" => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "语音预备失败，仍由真人主持。请重新预备或选择其他段落。",
                );
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("正在预备语音，仍由真人主持…");
                });
            }
        }
    }
    result
}

#[test]
fn confirming_a_selection_requires_a_ready_index_on_a_supported_human_snapshot() {
    let ctx = egui::Context::default();
    let shown = |s: &Value| {
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(controls(ui, s).is_none());
            });
        });
        out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text=="交还并从本段开头播出"))
    };
    let sheet = json!({"state":"human","revision":8,"segments":[{"title":"Intro"}],
        "handback":{"version":1,"index":0,"state":"ready"}});
    assert!(shown(&sheet));
    for (path, value) in [
        ("/handback/index", json!(1)),
        ("/handback/state", json!("preparing")),
        ("/handback/state", json!("failed")),
        ("/handback", Value::Null),
        ("/handback/version", json!(2)),
        ("/revision", Value::Null),
        ("/state", json!("paused")),
    ] {
        let mut bad = sheet.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(!shown(&bad), "{path}");
    }
}
