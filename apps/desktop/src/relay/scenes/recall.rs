//! Preview a recent programme layout through the normal saved-scene path.
//! This component has no command sender or media-worker handle.
use super::{Editor, Scene, egui};
use orange_program::scene::recall::{LIMIT, Visit};
use serde_json::Value;

fn visits(scene: &Value) -> Option<Vec<Visit>> {
    let raw = scene["recent"].as_array()?;
    if raw.is_empty() || raw.len() > LIMIT {
        return None;
    }
    let mut version = scene["version"].as_u64()?;
    let mut at = scene["sample_48k"].as_u64()?;
    let mut entries: Vec<Visit> = Vec::with_capacity(raw.len());
    for item in raw {
        let v: Visit = serde_json::from_value(item.clone()).ok()?;
        if v.id == 0
            || scene["id"] == v.id
            || v.version >= version
            || v.sample_48k > at
            || entries.iter().any(|p| p.id == v.id)
        {
            return None;
        }
        version = v.version;
        at = v.sample_48k;
        entries.push(v);
    }
    Some(entries)
}

fn find<'a>(saved: &'a [Scene], visit: &Visit) -> Result<&'a Scene, &'static str> {
    let candidate = saved
        .iter()
        .find(|s| s.id == visit.id)
        .ok_or("本机已无此场景")?;
    if !visit.matches(candidate) {
        return Err("布局或来源已变更，请从场景列表重新核对");
    }
    Ok(candidate)
}

fn clock(samples: u64) -> String {
    let ms = samples / 48;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

impl Editor {
    /// Suppress F9 on the open, browse and close frames. Selecting a layout
    /// can start ordinary device preview, so a changed binding is never guessed.
    pub(crate) fn recent_scenes(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        scene: &Value,
        available: bool,
    ) -> bool {
        let was_open = self.recent_session.is_some();
        let (Some(session), Some(visits)) = (session, visits(scene)) else {
            self.recent_session = None;
            return was_open;
        };
        let mut open = self.recent_session.as_deref() == Some(session);
        ui.horizontal_wrapped(|ui| {
            ui.toggle_value(&mut open, "最近播过的场景");
            if open {
                ui.weak("仅选为预览 · 已安排的切场照常执行");
            }
        });
        if !open {
            self.recent_session = None;
            return was_open;
        }
        if self.recent_session.as_deref() != Some(session) {
            self.recent_session = Some(session.to_owned());
        }
        let ready = available
            && scene["pending"] == false
            && !self.pending()
            && self.error.is_empty()
            && !self.media.busy()
            && !self.browsing(ui.ctx());
        let mut selected = None;
        ui.group(|ui| {
            ui.weak("按切出顺序列出最近 6 个不同场景。选中会启动常规预览，可能打开采集设备。");
            ui.weak("使用当时匹配的已保存布局。现场文字、音量和播放位置不会回退。浏览时 F9 暂停。");
            if !ready {
                ui.weak("请等待中控刷新、切换完成或当前编辑保存后再选择。");
            }
            for v in &visits {
                ui.push_id((session, v.version, v.id), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!("{} · 第 {} 版", clock(v.sample_48k), v.version + 1));
                        match find(&self.saved.scenes, v) {
                            Ok(candidate) => {
                                let current = self.deck.selected == v.id;
                                let label = if current {
                                    format!("当前预览 #{}", v.id)
                                } else {
                                    format!("找回预览 #{}", v.id)
                                };
                                if ui
                                    .add_enabled(ready && !current, egui::Button::new(label))
                                    .clicked()
                                {
                                    selected = Some(candidate.clone());
                                }
                                ui.strong(&candidate.name);
                                let inputs = candidate
                                    .layers
                                    .iter()
                                    .filter(|l| l.needs_capture())
                                    .count();
                                if inputs > 0 {
                                    ui.colored_label(
                                        ui.visuals().warn_fg_color,
                                        format!("采集图层 {inputs}"),
                                    );
                                }
                            }
                            Err(why) => {
                                ui.weak(format!("#{} · {why}", v.id));
                            }
                        }
                    });
                });
            }
        });
        if let Some(candidate) = selected {
            match self.preview_saved(&candidate) {
                Ok(()) => {
                    self.recent_session = None;
                    ui.ctx().request_repaint();
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::scene::recall::Recent;
    use serde_json::json;

    #[test]
    fn recalled_layout_requires_consistent_visit_order_and_unchanged_local_content() {
        let a = Scene::new(1, "source".into());
        let b = Scene::new(2, "source".into());
        let mut r = Recent::default();
        r.leave(&a, 0, 0, 2);
        r.leave(&b, 1, 1920, 3);
        let original = json!({"id":3,"version":2,"sample_48k":3840,"recent":r.visits()});
        let history = visits(&original).unwrap();
        assert_eq!(find(&[a.clone(), b.clone()], &history[0]), Ok(&b));
        let mut edited = b;
        edited.tone = !edited.tone;
        assert!(find(&[edited], &history[0]).is_err());
        assert!(find(&[a], &history[0]).is_err());
        for (key, bad) in [
            ("/recent/1/id", 2),
            ("/recent/1/version", 1),
            ("/recent/0/id", 3),
            ("/recent/0/version", 2),
            ("/recent/0/sample_48k", 5000),
            ("/recent/1/sample_48k", 2500),
        ] {
            let mut s = original.clone();
            *s.pointer_mut(key).unwrap() = json!(bad);
            assert!(visits(&s).is_none(), "{key}");
        }
        assert!(visits(&Value::Null).is_none());
        assert_eq!(clock(48 * 3_625_160), "01:00:25.160");
    }
}
