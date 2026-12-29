//! A launch time belongs only to the current review and worker session.
//! Never include the time in a saved room list or a portable playlist.
use super::{Panel, Value, egui};
use crate::production::automation::clock;
use orange_program::scene::automation::Trigger;

pub(super) struct Choice {
    session: String,
    picker: clock::Picker,
}
impl Panel {
    pub(super) fn reset_stale_start(&mut self, live: Option<&Value>) {
        if let Some(choice) = &self.start
            && live.is_none_or(|s| {
                s["session_id"] != choice.session || s["scene"]["playlist_clock"] != true
            })
        {
            self.start = None;
            self.clear_review();
        }
    }
    pub(super) fn choose_start(&mut self, ui: &mut egui::Ui, s: &Value) {
        let Some(session) = s["session_id"].as_str() else {
            return;
        };
        if s["scene"]["playlist_clock"] != true || self.entries.is_empty() {
            return;
        }
        let mut timed = self.start.is_some();
        if ui.checkbox(&mut timed, "定时开始轮播").changed() {
            self.start = timed.then(|| Choice {
                session: session.to_owned(),
                picker: Default::default(),
            });
        }
        if let Some(choice) = &mut self.start {
            choice.picker.show(ui);
            ui.weak("仅安排本次轮播的第一项。后续切场时间从实际切入开始计算。");
        }
    }
    pub(super) fn start_time(&self, s: &Value) -> Result<Option<Trigger>, &'static str> {
        let Some(choice) = &self.start else {
            return Ok(None);
        };
        if s["session_id"] != choice.session || s["scene"]["playlist_clock"] != true {
            return Err("本场定时轮播不可用，请重新核对。");
        }
        choice.picker.trigger().map(Some)
    }
    pub(super) fn describe_start(&self, ui: &mut egui::Ui) {
        if let Some(at) = self.review.as_ref().and_then(|r| {
            serde_json::from_value::<Trigger>(r.payload["playlist"]["start_at"].clone()).ok()
        }) {
            ui.strong(format!("首项开始 · {}", clock::label(at)));
            ui.weak("确认后立即准备首项，可能提前接入采集设备。请为加载和合成留足时间。错过超过 2 秒或时钟大幅跳变会取消轮播和本次自动下播。");
        } else {
            ui.weak("第一项就绪后立即切入。");
        }
        ui.weak("预览修改不影响已确认内容。后台继续执行，进入备用将停止轮播。");
    }
}

pub(super) fn waiting(event: super::Event) -> Option<String> {
    event
        .start
        .filter(|launch| launch.fired_unix_ms.is_none())
        .map(|launch| clock::label(launch.at))
}

#[cfg(test)]
mod tests {
    use super::super::Entry;
    use super::*;
    #[test]
    fn stale_review_does_not_launch_and_preset_does_not_authorise_a_clock() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("example.orange-playlist");
        let scenes = orange_program::scene::Deck::default().scenes;
        let mut panel = Panel {
            entries: vec![Entry::new(1)],
            ..Default::default()
        };
        let mut s = serde_json::json!({"session_id":"current","source":"publishing","mode":"scene","scene":{"pending":false,"media_pending":false,"version":4},"standby":{"active":false,"pending":false,"revision":3}});
        let mut picker = clock::Picker::default();
        let now = chrono::Local::now();
        picker.set((now + chrono::Duration::hours(4)).naive_local());
        panel.start = Some(Choice {
            session: "current".into(),
            picker,
        });
        assert!(panel.freeze(&scenes, &s).is_err());
        s["scene"]["playlist_clock"] = true.into();
        panel.review = Some(panel.freeze(&scenes, &s).unwrap());
        panel.save(&file, &scenes).unwrap();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("start_at"));
        let mut fresh = Panel::default();
        fresh.load(&file, &scenes).unwrap();
        assert!(
            fresh.freeze(&scenes, &s).unwrap().payload["playlist"]
                .get("start_at")
                .is_none()
        );
        panel
            .start
            .as_mut()
            .unwrap()
            .picker
            .set((now + chrono::Duration::hours(5)).naive_local());
        assert!(
            panel
                .submit(&scenes, &s, |_| panic!("sent a different time"))
                .is_err()
        );
        panel.review = Some(panel.freeze(&scenes, &s).unwrap());
        s["session_id"] = "another".into();
        assert!(
            panel
                .submit(&scenes, &s, |_| panic!("submitted stale approval"))
                .is_err()
        );
        panel.reset_stale_start(Some(&s));
        assert!(panel.start.is_none() && panel.review.is_none());
    }
}
