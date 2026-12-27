//! Keep a local copy of the exact approved preview, including transient device
//! bindings. A failed or stale preload never falls back to a fresh take on F9.
use super::{nonce, worker};
use eframe::egui;
use orange_program::scene::Scene;
use serde_json::{Value, json};

/// The independent studio and Windows room share intent validation and
/// the command payloads. Each desk owns its own asynchronous transport.
pub(crate) enum Control<'a> {
    Studio(&'a worker::Run),
    #[cfg(windows)]
    Room(&'a mut Option<Value>),
}
impl Control<'_> {
    fn try_command(&mut self, cmd: Value) -> bool {
        match self {
            Self::Studio(run) => run.try_command(cmd),
            #[cfg(windows)]
            Self::Room(out) if out.is_none() => {
                **out = Some(cmd);
                true
            }
            #[cfg(windows)]
            Self::Room(_) => false,
        }
    }
    pub(super) fn preload(&mut self, id: &str, cmd: Value) -> bool {
        match self {
            Self::Studio(run) => run.preload(id, cmd),
            #[cfg(windows)]
            Self::Room(_) => self.try_command(cmd),
        }
    }
    pub(crate) fn send(&mut self, cmd: Value) {
        match self {
            Self::Studio(run) => run.send(cmd),
            #[cfg(windows)]
            Self::Room(_) => {
                let _ = self.try_command(cmd);
            }
        }
    }
}

struct Intent {
    id: String,
    version: u64,
    gate: u64,
    scene: Scene,
}
#[derive(Default)]
pub(crate) struct Panel {
    intent: Option<Intent>,
    error: Option<&'static str>,
}

impl Intent {
    fn matches(&self, preview: Option<&Scene>, slot: &Value, gate: u64) -> bool {
        preview == Some(&self.scene)
            && gate == self.gate
            && slot["id"] == self.id
            && slot["ready"] == true
            && slot["expected"] == self.version
            && slot["gate"] == gate
            && slot["remaining_ms"].as_u64().is_some_and(|ms| ms > 500)
    }
}

pub(crate) enum Take {
    Disabled,
    Direct,
    Loaded(String),
}

impl Panel {
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        run: &mut Control<'_>,
        snapshot: &Value,
        loading_slot: Option<&str>,
        preview: Option<&Scene>,
        enabled: bool,
    ) -> Take {
        let scene = &snapshot["scene"];
        let slot = &scene["preload"];
        let Some(version) = scene["version"].as_u64() else {
            return Take::Disabled;
        };
        let Some(gate) = snapshot["standby"]["revision"].as_u64() else {
            return Take::Direct;
        };
        if self
            .intent
            .as_ref()
            .is_some_and(|intent| intent.version != version)
            || scene["pending"] == true
        {
            *self = Self::default();
        }
        let mut result = Take::Disabled;
        if self.intent.is_none() && slot.is_null() {
            if loading_slot.is_some() {
                ui.label("正在结束上一次预载…");
                return result;
            }
            if let Some(next) = preview {
                if ui.add_enabled(enabled,egui::Button::new("预载预览素材")).on_hover_text(
                    "提前在媒体进程载入图片、文字、音视频首帧与角色。保留 60 秒。不会改变节目，采集设备在切入时复检。").clicked(){
                    match nonce(){
                        Ok(id)=>{
                            let cmd=json!({"command":"preload_scene","expected":version,"gate":gate,
                                "slot":id,"scene":next,"captures":next.bindings()});
                            if run.preload(&id,cmd){
                                self.error=None;
                                self.intent=Some(Intent{id,version,gate,scene:next.clone()});
                            }else{
                                self.error=Some("操作繁忙，请稍后重试");
                            }
                        }
                        Err(e)=>self.error=Some(e)
                    }
                }else{result=Take::Direct;}
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                if let Some(intent) = &self.intent {
                    if loading_slot == Some(intent.id.as_str()) {
                        ui.spinner();
                        ui.label(if slot["activating"] == true {
                            "正在接入待切来源，原节目继续…"
                        } else {
                            "正在预载素材，原节目继续…"
                        });
                    } else if intent.matches(preview, slot, gate) {
                        let secs = slot["remaining_ms"].as_u64().unwrap_or(0).div_ceil(1000);
                        ui.strong(format!("素材已预载 · 还剩 {secs} 秒"));
                        result = Take::Loaded(intent.id.clone());
                    } else {
                        let message = if gate != intent.gate
                            || slot["id"] != intent.id
                            || slot["ready"] != true
                            || slot["remaining_ms"].as_u64().unwrap_or(0) <= 500
                        {
                            "预载已失效，请取消后重试"
                        } else {
                            "预览已变化，请回到原预览或取消预载"
                        };
                        ui.colored_label(ui.visuals().warn_fg_color, message);
                    }
                } else {
                    ui.label("另有预载素材，请先取消");
                }
                if ui.button("取消预载").clicked() {
                    // A stale desk may still hold an intent when a different
                    // operator has already reserved the slot. Cancel our own
                    // ticket first, never a replacement by accident.
                    let id = self
                        .intent
                        .as_ref()
                        .map(|v| v.id.as_str())
                        .or_else(|| slot["id"].as_str());
                    if let Some(id) = id
                        && run.try_command(json!({"command":"release_preload","slot":id}))
                    {
                        *self = Self::default();
                    } else {
                        self.error = Some("未能取消预载，请稍后重试");
                    }
                    result = Take::Disabled;
                }
            });
        }
        if let Some(e) = self.error {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
        result
    }
}
