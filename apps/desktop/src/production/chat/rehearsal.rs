//! An in-memory inbox for a local scene recording. No OAuth, connection,
//! platform-status reader or outbound destination is created.
use super::{Desk, Source, Value, egui, now};
use orange_youtube::Event;

#[cfg(test)]
mod tests;
const LIMIT: usize = 200;
const EXAMPLES: [(&str, &str); 3] = [
    ("试播杯", "试播杯是什么颜色？"),
    ("小猫", "可以带我去看看小猫吗？"),
    ("小狗", "小狗最喜欢玩什么？"),
];

pub(super) struct Practice {
    link: i64,
    next: u64,
    viewer: u8,
    text: String,
}

pub(super) fn link(s: &Value) -> Option<i64> {
    if s["mode"] != "scene"
        || s["source"] != "publishing"
        || !s["session_id"].is_string()
        || s["standby"]["active"] != false
        || s["standby"]["pending"] != false
        || !s["destinations"].as_array()?.is_empty()
    {
        return None;
    }
    s["card"]["practice"]["link"].as_i64().filter(|&n| n > 0)
}

pub(super) fn label(target: usize) -> String {
    if target == 0 {
        "模拟评论".into()
    } else {
        format!("目标 {target}")
    }
}

impl Source {
    pub(super) fn connected(&self) -> bool {
        if self.target == 0 {
            self.practice.is_some()
        } else {
            self.feed.is_some()
        }
    }
    pub(super) fn simulate(&mut self, question: &str) -> Result<(), &'static str> {
        let practice = self.practice.as_mut().ok_or("当前录像已变化。")?;
        let question = question.trim();
        if question.is_empty()
            || question.chars().count() > LIMIT
            || question.chars().any(char::is_control)
        {
            return Err("请输入 1 至 200 字的模拟问题。");
        }
        if self.inbox.full {
            return Err("本场模拟评论索引已满。");
        }
        practice.next = practice
            .next
            .checked_add(1)
            .ok_or("本场模拟评论编号已用完。")?;
        let accepted = self.inbox.accepted;
        self.inbox.apply(
            vec![Event::Text {
                id: format!("practice-{}-{}", practice.link, practice.next),
                author_id: format!("practice-{}", practice.viewer),
                author: format!("模拟观众 {}", practice.viewer),
                text: question.into(),
                at: chrono::Utc::now(),
            }],
            self.start,
            now(),
        );
        if self.inbox.accepted == accepted {
            return Err("模拟评论未入队，请核对本地屏蔽或账号限频。");
        }
        Ok(())
    }
    fn controls(&mut self, ui: &mut egui::Ui) {
        let Some(practice) = self.practice.as_mut() else {
            return;
        };
        ui.weak("仅本机录像，不连接平台。问题按本路规则进入待选或暂存列表。确认上屏或批准播报后才进入节目。请用虚构内容排练。");
        ui.horizontal_wrapped(|ui| {
            ui.label("模拟观众");
            for n in 1..=3 {
                ui.selectable_value(&mut practice.viewer, n, format!("{n} 号"));
            }
        });
        let mut question = None;
        ui.horizontal_wrapped(|ui| {
            for (example, text) in EXAMPLES {
                if ui.button(format!("模拟提问 · {example}")).clicked() {
                    question = Some(text.to_owned());
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut practice.text)
                    .desired_width(188.)
                    .char_limit(LIMIT)
                    .hint_text("输入模拟问题"),
            );
            if ui
                .add_enabled(
                    !practice.text.trim().is_empty(),
                    egui::Button::new("加入模拟评论"),
                )
                .clicked()
            {
                question = Some(std::mem::take(&mut practice.text));
            }
        });
        if let Some(text) = question {
            self.note = self.simulate(&text).err().unwrap_or("").into();
            ui.ctx().request_repaint();
        }
        if ui.button("撤回全部模拟评论").clicked() {
            self.inbox.clear();
            self.note = "已清空模拟问题，关联上屏和选答将请求撤回。".into();
            ui.ctx().request_repaint();
        }
        self.muted_viewers(ui);
        if !self.note.is_empty() {
            ui.weak(&self.note);
        }
    }
}

impl Desk {
    pub(crate) fn selection_label(comment: &Value) -> Option<String> {
        let number = comment["number"].as_u64()?;
        Some(match comment["target"].as_u64() {
            Some(0) => format!("模拟选答 #{number} · 仅本机录像"),
            Some(target) => format!("目标 {target} · 观众选答 #{number}"),
            None => format!("观众选答 #{number}"),
        })
    }
    pub(super) fn sync_practice(&mut self, s: &Value, stopping: bool) {
        let token = if stopping { None } else { link(s) };
        if let Some(source) = self.sources.get_mut(&0) {
            if source
                .practice
                .as_ref()
                .is_some_and(|p| Some(p.link) != token)
            {
                source.stop("模拟评论已结束");
                self.mute_review = None;
                self.note.clear();
            }
            if source.inbox.withdraw.is_some() {
                return;
            }
            if source.practice.is_none() {
                self.sources.remove(&0);
            }
        }
        let Some(token) = token else {
            return;
        };
        self.number = self
            .number
            .max(s["card"]["practice"]["last"].as_u64().unwrap_or_default());
        if self.sources.contains_key(&0)
            || self
                .sources
                .values()
                .any(|s| s.connected() || s.inbox.withdraw.is_some())
        {
            return;
        }
        // Offline rehearsal may have suppressed saved destinations. The worker
        // is authoritative for whether this session reserved any of them.
        self.sources.clear();
        self.sources.insert(
            0,
            Source {
                practice: Some(Practice {
                    link: token,
                    next: 0,
                    viewer: 1,
                    text: String::new(),
                }),
                reading: true,
                poll_epoch: token as u64,
                ..Default::default()
            },
        );
        self.focused = 0;
        self.page = 0;
        self.only_focused = false;
        self.only_shortlist = false;
        self.topics = Default::default();
        self.filter.clear();
    }
    pub(super) fn practice_controls(&mut self, ui: &mut egui::Ui, s: &Value) {
        if let Some(source) = self.sources.get_mut(&0)
            && source
                .practice
                .as_ref()
                .is_some_and(|p| Some(p.link) == link(s))
        {
            ui.push_id(("practice-inbox", source.poll_epoch), |ui| {
                source.controls(ui)
            });
        }
    }
}
